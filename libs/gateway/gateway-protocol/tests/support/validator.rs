//! The draft-07 validator `tests/schema_validates.rs` runs, shared with the property
//! tests (`tests/wire_properties.rs`). It covers only the keywords schemars emits; `every_keyword_is_understood`
//! fails when a schema uses one it does not know.

use serde_json::Value;

pub struct Validator<'a> {
    pub root: &'a Value,
}

impl Validator<'_> {
    pub fn errors(&self, schema: &Value, value: &Value, at: &str) -> Vec<String> {
        let mut out = Vec::new();
        self.check(schema, value, at, &mut out);
        out
    }

    fn resolve(&self, reference: &str) -> &Value {
        let name = reference
            .strip_prefix("#/definitions/")
            .unwrap_or_else(|| panic!("unsupported $ref {reference}"));
        &self.root["definitions"][name]
    }

    fn check(&self, schema: &Value, value: &Value, at: &str, out: &mut Vec<String>) {
        let schema = match schema {
            Value::Bool(true) => return,
            Value::Bool(false) => return out.push(format!("{at}: nothing is allowed here")),
            Value::Object(schema) => schema,
            other => panic!("{at}: a schema must be an object or a bool, got {other}"),
        };
        if let Some(Value::String(reference)) = schema.get("$ref") {
            self.check(self.resolve(reference), value, at, out);
        }
        if let Some(kind) = schema.get("type") {
            let kinds: Vec<&str> = match kind {
                Value::String(one) => vec![one.as_str()],
                Value::Array(many) => many.iter().filter_map(Value::as_str).collect(),
                other => panic!("{at}: bad type {other}"),
            };
            if !kinds.iter().any(|kind| type_matches(kind, value)) {
                out.push(format!("{at}: expected {kinds:?}, got {value}"));
                return;
            }
        }
        if let Some(Value::Array(options)) = schema.get("enum") {
            if !options.contains(value) {
                out.push(format!("{at}: {value} is not one of {options:?}"));
            }
        }
        if let Some(constant) = schema.get("const") {
            if constant != value {
                out.push(format!("{at}: {value} is not {constant}"));
            }
        }
        if let (Some(min), Some(number)) = (
            schema.get("minimum").and_then(Value::as_f64),
            value.as_f64(),
        ) {
            if number < min {
                out.push(format!("{at}: {number} is under {min}"));
            }
        }
        if let (Some(max), Some(number)) = (
            schema.get("maximum").and_then(Value::as_f64),
            value.as_f64(),
        ) {
            if number > max {
                out.push(format!("{at}: {number} is over {max}"));
            }
        }
        if let (Some(Value::String(pattern)), Value::String(text)) = (schema.get("pattern"), value)
        {
            assert_eq!(
                pattern, "^(0|[1-9][0-9]{0,19})$",
                "{at}: the validator knows only AdminDecimalU64's pattern"
            );
            let canonical = text == "0"
                || (!text.starts_with('0')
                    && text.len() <= 20
                    && text.bytes().all(|b| b.is_ascii_digit()));
            if !canonical || text.is_empty() {
                out.push(format!("{at}: {text:?} is not a canonical decimal"));
            }
        }
        if let Value::Array(items) = value {
            self.check_array(schema, items, at, out);
        }
        if let Value::Object(members) = value {
            self.check_object(schema, members, at, out);
        }
        if let Some(Value::Array(all)) = schema.get("allOf") {
            for sub in all {
                self.check(sub, value, at, out);
            }
        }
        if let Some(Value::Array(any)) = schema.get("anyOf") {
            if !any.iter().any(|sub| self.errors(sub, value, at).is_empty()) {
                out.push(format!("{at}: matches no anyOf branch"));
            }
        }
        if let Some(Value::Array(one)) = schema.get("oneOf") {
            let matched = one
                .iter()
                .filter(|sub| self.errors(sub, value, at).is_empty())
                .count();
            if matched != 1 {
                out.push(format!(
                    "{at}: matches {matched} oneOf branches, not exactly one"
                ));
            }
        }
    }

    fn check_array(
        &self,
        schema: &serde_json::Map<String, Value>,
        items: &[Value],
        at: &str,
        out: &mut Vec<String>,
    ) {
        if let Some(min) = schema.get("minItems").and_then(Value::as_u64) {
            if (items.len() as u64) < min {
                out.push(format!("{at}: fewer than {min} items"));
            }
        }
        if let Some(max) = schema.get("maxItems").and_then(Value::as_u64) {
            if items.len() as u64 > max {
                out.push(format!("{at}: more than {max} items"));
            }
        }
        match schema.get("items") {
            Some(Value::Array(tuple)) => {
                for (index, (sub, item)) in tuple.iter().zip(items).enumerate() {
                    self.check(sub, item, &format!("{at}[{index}]"), out);
                }
            }
            Some(sub) => {
                for (index, item) in items.iter().enumerate() {
                    self.check(sub, item, &format!("{at}[{index}]"), out);
                }
            }
            None => {}
        }
    }

    fn check_object(
        &self,
        schema: &serde_json::Map<String, Value>,
        members: &serde_json::Map<String, Value>,
        at: &str,
        out: &mut Vec<String>,
    ) {
        if let Some(Value::Array(required)) = schema.get("required") {
            for key in required.iter().filter_map(Value::as_str) {
                if !members.contains_key(key) {
                    out.push(format!("{at}: missing required `{key}`"));
                }
            }
        }
        let properties = schema.get("properties").and_then(Value::as_object);
        for (key, member) in members {
            let path = format!("{at}.{key}");
            match properties.and_then(|properties| properties.get(key)) {
                Some(sub) => self.check(sub, member, &path, out),
                None => {
                    if let Some(extra) = schema.get("additionalProperties") {
                        self.check(extra, member, &path, out);
                    }
                }
            }
        }
    }
}

fn type_matches(kind: &str, value: &Value) -> bool {
    match kind {
        "null" => value.is_null(),
        "boolean" => value.is_boolean(),
        "string" => value.is_string(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        "number" => value.is_number(),
        "integer" => {
            value.is_i64() || value.is_u64() || value.as_f64().is_some_and(|n| n.fract() == 0.0)
        }
        other => panic!("unknown JSON Schema type {other}"),
    }
}
