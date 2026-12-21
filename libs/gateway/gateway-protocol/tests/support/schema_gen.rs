//! A JSON Schema instance generator for property tests, driven by a choice tape.
//!
//! It reads the draft-07 keywords schemars 0.8 emits (the set `tests/schema_validates.rs` checks, plus the
//! annotations it ignores) and builds one instance of a schema from a tape of choices: each choice (a branch of an
//! `anyOf`, an optional member, an array length, a number) is the next value on the tape, and an empty tape picks
//! the simplest instance. proptest generates the tape as a `Vec<u64>` and shrinks it (shorter, smaller), so a failing
//! frame shrinks towards the first variant with the fewest members. One generator serves every wire: the frontend,
//! Admin and decision.v1 schemas here, and the gateway's config schema (the gateway, by `#[path]`).
//!
//! Values stay inside what JSON can carry: finite numbers within the declared `format` and bounds, strings that
//! include mixed case, quotes, escapes and non-ASCII, map keys of mixed case. `unknown`-typed members get small
//! JSON of any kind.

use serde_json::{Map, Number, Value};

/// The choices one instance is built from; past the end every choice is 0 (the simplest).
pub struct Tape<'a> {
    choices: &'a [u64],
    at: usize,
}

impl<'a> Tape<'a> {
    pub fn new(choices: &'a [u64]) -> Self {
        Self { choices, at: 0 }
    }

    pub fn draw(&mut self) -> u64 {
        let choice = self.choices.get(self.at).copied().unwrap_or(0);
        self.at += 1;
        choice
    }

    /// A choice in `0..n` (0 when `n` is 0 or 1).
    pub fn below(&mut self, n: u64) -> u64 {
        if n <= 1 {
            0
        } else {
            self.draw() % n
        }
    }

    pub fn coin(&mut self) -> bool {
        self.below(2) == 1
    }
}

/// Strings a member may hold: the empty string, case, spaces, JSON escapes, non-ASCII, a control character.
const STRINGS: &[&str] = &[
    "",
    "a",
    "Mixed_Case",
    "with space",
    "quote \" and back\\slash",
    "\u{e9}t\u{e9} \u{fc}ber \u{1f98a}",
    "line\nbreak\ttab",
    "UPPER",
    "dot.and-dash",
    "\u{7}bell",
];

/// Map keys: the names a person writes (case kept), and keys that look like paths.
const KEYS: &[&str] = &[
    "key",
    "HomeTown",
    "UPPER",
    "camelCase",
    "with space",
    "dot.key",
    "\u{fc}mlaut",
    "a",
    "B",
    "x-1",
];

/// The integer range a schemars `format` names.
fn format_range(format: Option<&str>) -> (i128, i128) {
    match format {
        Some("uint8") => (0, u8::MAX as i128),
        Some("uint16") => (0, u16::MAX as i128),
        Some("uint32") => (0, u32::MAX as i128),
        Some("uint64" | "uint") => (0, u64::MAX as i128),
        Some("int8") => (i8::MIN as i128, i8::MAX as i128),
        Some("int16") => (i16::MIN as i128, i16::MAX as i128),
        Some("int32") => (i32::MIN as i128, i32::MAX as i128),
        _ => (i64::MIN as i128, i64::MAX as i128),
    }
}

pub struct Generator<'a> {
    root: &'a Value,
    /// Past this depth every choice takes its simplest branch: no optional member, no extra key, the shortest array.
    pub max_depth: usize,
    /// The largest integer to write: TOML carries at most `i64::MAX`, JSON a whole `u64`.
    pub integer_max: i128,
}

impl<'a> Generator<'a> {
    pub fn new(root: &'a Value) -> Self {
        Self {
            root,
            max_depth: 6,
            integer_max: i128::MAX,
        }
    }

    pub fn resolve(&self, reference: &str) -> &'a Value {
        let name = reference
            .strip_prefix("#/definitions/")
            .unwrap_or_else(|| panic!("unsupported $ref {reference}"));
        let found = &self.root["definitions"][name];
        assert!(found.is_object(), "{reference} is not defined");
        found
    }

    pub fn value(&self, schema: &Value, tape: &mut Tape<'_>, depth: usize) -> Value {
        let object = match schema {
            Value::Bool(true) => return self.anything(tape, depth),
            Value::Bool(false) => return Value::Null,
            Value::Object(object) => object,
            other => panic!("a schema must be an object or a bool, got {other}"),
        };
        if let Some(Value::String(reference)) = object.get("$ref") {
            return self.value(self.resolve(reference), tape, depth + 1);
        }
        if let Some(constant) = object.get("const") {
            return constant.clone();
        }
        if let Some(Value::Array(options)) = object.get("enum") {
            return options[tape.below(options.len() as u64) as usize].clone();
        }
        let mut out = self.typed(object, tape, depth);
        if let Some(Value::Array(all)) = object.get("allOf") {
            for sub in all {
                out = merge(out, self.value(sub, tape, depth + 1));
            }
        }
        for keyword in ["anyOf", "oneOf"] {
            if let Some(Value::Array(branches)) = object.get(keyword) {
                let pick = if depth >= self.max_depth {
                    branches
                        .iter()
                        .position(|b| b.get("type") == Some(&Value::from("null")))
                        .unwrap_or(0)
                } else {
                    tape.below(branches.len() as u64) as usize
                };
                out = merge(out, self.value(&branches[pick], tape, depth + 1));
            }
        }
        out.unwrap_or_else(|| self.anything(tape, depth))
    }

    /// The instance a `type` (or bare `properties`) asks for; `None` when the schema names neither.
    fn typed(
        &self,
        schema: &Map<String, Value>,
        tape: &mut Tape<'_>,
        depth: usize,
    ) -> Option<Value> {
        let kinds: Vec<&str> = match schema.get("type") {
            Some(Value::String(one)) => vec![one.as_str()],
            Some(Value::Array(many)) => many.iter().filter_map(Value::as_str).collect(),
            Some(other) => panic!("bad type {other}"),
            None if schema.contains_key("properties") => vec!["object"],
            None => return None,
        };
        let kind = if depth >= self.max_depth && kinds.contains(&"null") {
            "null"
        } else {
            kinds[tape.below(kinds.len() as u64) as usize]
        };
        Some(match kind {
            "null" => Value::Null,
            "boolean" => Value::Bool(tape.coin()),
            "integer" => self.integer(schema, tape),
            "number" => self.number(schema, tape),
            "string" => self.string(schema, tape),
            "array" => self.array(schema, tape, depth),
            "object" => self.object(schema, tape, depth),
            other => panic!("unknown JSON Schema type {other}"),
        })
    }

    fn integer(&self, schema: &Map<String, Value>, tape: &mut Tape<'_>) -> Value {
        let (mut low, mut high) = format_range(schema.get("format").and_then(Value::as_str));
        if let Some(min) = schema.get("minimum").and_then(Value::as_f64) {
            low = low.max(min.ceil() as i128);
        }
        if let Some(max) = schema.get("maximum").and_then(Value::as_f64) {
            high = high.min(max.floor() as i128);
        }
        high = high.min(self.integer_max);
        let span = u128::try_from(high - low).unwrap_or(0) + 1; // high >= low: the format range, then clamped
        let near_zero = 0i128.clamp(low, high);
        let n = match tape.below(6) {
            0 => near_zero,
            1 => (near_zero + 1).min(high),
            2 => low,
            3 => high,
            _ => {
                low + ((tape.draw() as u128 * 0x9e37_79b9_7f4a_7c15 + tape.draw() as u128) % span)
                    as i128
            }
        };
        match u64::try_from(n) {
            Ok(unsigned) => Value::from(unsigned),
            Err(_negative) => Value::from(n as i64),
        }
    }

    fn number(&self, schema: &Map<String, Value>, tape: &mut Tape<'_>) -> Value {
        let single = schema.get("format").and_then(Value::as_str) == Some("float");
        let low = schema.get("minimum").and_then(Value::as_f64);
        let high = schema.get("maximum").and_then(Value::as_f64);
        let mut n = match tape.below(7) {
            0 => 0.0,
            1 => 0.5,
            2 => -1.25,
            3 => (tape.draw() % 10_001) as f64 / 100.0,
            4 => (tape.draw() % 1_000_001) as f64 / 1_000_000.0,
            // Any finite bit pattern: the values whose shortest form has 17 digits.
            _ => {
                let bits = tape.draw();
                let x = if single {
                    f32::from_bits(bits as u32) as f64
                } else {
                    f64::from_bits(bits)
                };
                if x.is_finite() {
                    x
                } else {
                    1.0
                }
            }
        };
        if single {
            n = n as f32 as f64;
        }
        if let (Some(low), Some(high)) = (low, high) {
            if !(low..=high).contains(&n) {
                let unit = (n.abs().fract()).clamp(0.0, 1.0);
                n = low + unit * (high - low);
            }
        } else if let Some(low) = low {
            if n < low {
                n = low + (low - n).abs().min(1e9);
            }
        } else if let Some(high) = high {
            if n > high {
                n = high - (n - high).abs().min(1e9);
            }
        }
        if single {
            n = n as f32 as f64;
            if low.is_some_and(|l| n < l) || high.is_some_and(|h| n > h) {
                n = low.or(high).unwrap_or(0.0);
            }
        }
        Number::from_f64(n).map_or(Value::from(0), Value::Number)
    }

    fn string(&self, schema: &Map<String, Value>, tape: &mut Tape<'_>) -> Value {
        if let Some(Value::String(pattern)) = schema.get("pattern") {
            assert_eq!(
                pattern, "^(0|[1-9][0-9]{0,19})$",
                "the generator knows only AdminDecimalU64's pattern"
            );
            return Value::from(tape.draw().to_string());
        }
        let text = match tape.below(STRINGS.len() as u64 + 2) as usize {
            i if i < STRINGS.len() => STRINGS[i].to_string(),
            _ => {
                let len = tape.below(13);
                (0..len)
                    .map(|_| {
                        let c = tape.below(64) as u8;
                        match c {
                            0..=25 => (b'a' + c) as char,
                            26..=51 => (b'A' + c - 26) as char,
                            52..=61 => (b'0' + c - 52) as char,
                            62 => '_',
                            _ => '\u{3bb}',
                        }
                    })
                    .collect()
            }
        };
        Value::from(text)
    }

    fn array(&self, schema: &Map<String, Value>, tape: &mut Tape<'_>, depth: usize) -> Value {
        if let Some(Value::Array(tuple)) = schema.get("items") {
            return Value::Array(
                tuple
                    .iter()
                    .map(|sub| self.value(sub, tape, depth + 1))
                    .collect(),
            );
        }
        let min = schema.get("minItems").and_then(Value::as_u64).unwrap_or(0);
        let max = schema
            .get("maxItems")
            .and_then(Value::as_u64)
            .unwrap_or(u64::MAX)
            .min(min + 3);
        let len = if depth >= self.max_depth {
            min
        } else {
            min + tape.below(max - min + 1)
        };
        let item = schema.get("items").cloned().unwrap_or(Value::Bool(true));
        let unique = schema.get("uniqueItems") == Some(&Value::Bool(true));
        let mut items: Vec<Value> = Vec::new();
        for _ in 0..len {
            let next = self.value(&item, tape, depth + 1);
            if !(unique && items.contains(&next)) {
                items.push(next);
            }
        }
        Value::Array(items)
    }

    fn object(&self, schema: &Map<String, Value>, tape: &mut Tape<'_>, depth: usize) -> Value {
        let required: Vec<&str> = schema
            .get("required")
            .and_then(Value::as_array)
            .map(|r| r.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let mut out = Map::new();
        let properties = schema.get("properties").and_then(Value::as_object);
        for (key, sub) in properties.into_iter().flatten() {
            let include =
                required.contains(&key.as_str()) || (depth < self.max_depth && tape.coin());
            if include {
                out.insert(key.clone(), self.value(sub, tape, depth + 1));
            }
        }
        let extra = schema.get("additionalProperties");
        let is_map = properties.is_none_or(|p| p.is_empty());
        if let (true, Some(extra)) = (is_map, extra) {
            if extra != &Value::Bool(false) && depth < self.max_depth {
                for _ in 0..tape.below(4) {
                    let key = KEYS[tape.below(KEYS.len() as u64) as usize];
                    let value = self.value(extra, tape, depth + 1);
                    out.insert(key.to_string(), value);
                }
            }
        }
        Value::Object(out)
    }

    /// Small JSON of any kind, for an `unknown` member.
    fn anything(&self, tape: &mut Tape<'_>, depth: usize) -> Value {
        match tape.below(if depth >= self.max_depth { 5 } else { 7 }) {
            0 => Value::Null,
            1 => Value::Bool(tape.coin()),
            2 => Value::from(tape.below(1_000) as i64 - 500),
            3 => Number::from_f64((tape.draw() % 10_001) as f64 / 100.0)
                .map_or(Value::Null, Value::Number),
            4 => Value::from(STRINGS[tape.below(STRINGS.len() as u64) as usize]),
            5 => Value::Array(
                (0..tape.below(3))
                    .map(|_| self.anything(tape, depth + 1))
                    .collect(),
            ),
            _ => {
                let mut map = Map::new();
                for _ in 0..tape.below(3) {
                    let key = KEYS[tape.below(KEYS.len() as u64) as usize];
                    map.insert(key.to_string(), self.anything(tape, depth + 1));
                }
                Value::Object(map)
            }
        }
    }
}

/// Two partial instances of one schema (an `allOf` part, an enum branch beside shared members) as one.
fn merge(base: Option<Value>, next: Value) -> Option<Value> {
    match (base, next) {
        (None, next) => Some(next),
        (Some(Value::Object(mut a)), Value::Object(b)) => {
            for (key, value) in b {
                a.entry(key).or_insert(value);
            }
            Some(Value::Object(a))
        }
        (Some(_), next) => Some(next),
    }
}
