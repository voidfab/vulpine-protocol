//! Golden calls: `golden/<case>.json` is one call and what it must answer. A port of tool_golden.ts's
//! format, its judge (`subsetMatch`, `judge`) and its generated negatives (`generatedNegatives`), so the kit and
//! the TypeScript runner agree on what a case means.

use std::fs;
use std::path::Path;

use serde_json::{json, Map, Value};

use crate::manifest::{ArgSpec, ArgType, ToolManifest, TOOL_V1_ACTIONS};

/// One case: its name, the call, and the expected answer (`{ok?, data?, error?: {code?}, ask_back?}`).
#[derive(Clone, Debug, PartialEq)]
pub struct GoldenCase {
    pub name: String,
    pub action: String,
    pub args: Value,
    pub expect: Value,
    pub generated: bool,
}

/// One case's verdict, with its time.
#[derive(Clone, Debug, PartialEq)]
pub struct GoldenVerdict {
    pub name: String,
    pub pass: bool,
    pub ms: f64,
    pub why: Option<String>,
    pub generated: bool,
}

impl GoldenVerdict {
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("name".into(), json!(self.name));
        out.insert("pass".into(), json!(self.pass));
        out.insert("ms".into(), crate::price::js_number(self.ms));
        if let Some(why) = &self.why {
            out.insert("why".into(), json!(why));
        }
        if self.generated {
            out.insert("generated".into(), json!(true));
        }
        Value::Object(out)
    }
}

fn numbers_equal(a: &serde_json::Number, b: &serde_json::Number) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => x == y,
        _ => a == b,
    }
}

/// `actual` contains `expected`: objects by key (deep), arrays by index, scalars by equality.
pub fn subset_match(expected: &Value, actual: Option<&Value>) -> bool {
    match expected {
        Value::Object(map) => match actual {
            Some(Value::Object(got)) => map.iter().all(|(k, v)| subset_match(v, got.get(k))),
            _ => false,
        },
        Value::Array(items) => match actual {
            Some(Value::Array(got)) => items
                .iter()
                .enumerate()
                .all(|(i, v)| subset_match(v, got.get(i))),
            _ => false,
        },
        Value::Number(n) => matches!(actual, Some(Value::Number(m)) if numbers_equal(n, m)),
        scalar => actual == Some(scalar),
    }
}

fn shown(value: Option<&Value>) -> String {
    match value {
        None => "undefined".into(),
        Some(Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
    }
}

/// Judge one answer against one expectation; the reason names the first difference.
pub fn judge(expect: &Value, answer: &Value) -> Option<String> {
    let ok = answer.get("ok");
    if let Some(want) = expect.get("ok") {
        if ok != Some(want) {
            return Some(format!(
                "ok is {}, expected {}",
                shown(ok),
                shown(Some(want))
            ));
        }
    }
    let code = answer.get("error").and_then(|e| e.get("code"));
    if let Some(want) = expect.get("error").and_then(|e| e.get("code")) {
        if code != Some(want) {
            return Some(format!(
                "error.code is {}, expected {}",
                shown(code),
                shown(Some(want))
            ));
        }
    }
    let hint = answer.get("error").and_then(|e| e.get("hint"));
    let hinted = matches!(hint, Some(Value::String(h)) if !h.is_empty());
    if ok == Some(&Value::Bool(false)) && !hinted {
        return Some("a failure answered no hint".into());
    }
    if let Some(data) = expect.get("data") {
        if !subset_match(data, answer.get("data")) {
            return Some("data does not contain the expected subset".into());
        }
    }
    if let Some(ask_back) = expect.get("ask_back") {
        if !subset_match(ask_back, answer.get("ask_back")) {
            return Some("ask_back does not contain the expected subset".into());
        }
    }
    None
}

const MAX_GOLDEN_STR_LEN: usize = (crate::manifest::STRING_MAX_CEILING as usize) + 1;
const MAX_GOLDEN_LIST_LEN: usize = (crate::manifest::LIST_MAX_CEILING as usize) + 1;
const MAX_GOLDEN_FILE_BYTES: usize = 1024 * 1024;

fn repeat_x(n: f64) -> String {
    if !n.is_finite() || n <= 0.0 {
        return String::new();
    }
    "x".repeat(crate::float_cast::to_usize(n.floor()).min(MAX_GOLDEN_STR_LEN))
}

fn oversized(spec: &ArgSpec) -> Option<Value> {
    match &spec.ty {
        ArgType::String { max, .. } => {
            if !max.is_finite() || *max < 0.0 {
                return None;
            }
            Some(json!(repeat_x(*max + 1.0)))
        }
        ArgType::Integer { max, .. } | ArgType::Number { max, .. } => {
            if !max.is_finite() {
                return None;
            }
            Some(crate::price::js_number(*max + 1.0))
        }
        ArgType::List { max_items, .. } => {
            if !max_items.is_finite() || *max_items < 0.0 {
                return None;
            }
            let len =
                crate::float_cast::to_usize((*max_items + 1.0).floor()).min(MAX_GOLDEN_LIST_LEN);
            Some(Value::Array(vec![Value::Null; len]))
        }
        ArgType::Enum { values } => values
            .first()
            .map(|first| json!(format!("{first}_not_a_value"))),
        ArgType::Boolean | ArgType::Object { .. } => None,
    }
}

fn minimal(spec: &ArgSpec) -> Value {
    match &spec.ty {
        ArgType::String { min, .. } => {
            let n = min.filter(|v| v.is_finite()).unwrap_or(1.0).max(1.0);
            json!(repeat_x(n))
        }
        ArgType::Integer { min, .. } | ArgType::Number { min, .. } => crate::price::js_number(*min),
        ArgType::Boolean => json!(false),
        ArgType::Enum { values } => values.first().map_or_else(|| json!(""), |v| json!(v)),
        ArgType::List { .. } => json!([]),
        ArgType::Object { .. } => json!({}),
    }
}

fn negative(name: String, action: &str, args: Value, code: &str) -> GoldenCase {
    GoldenCase {
        name,
        action: action.into(),
        args,
        expect: json!({"ok": false, "error": {"code": code}}),
        generated: true,
    }
}

/// The kit's generated negatives for a manifest: an unknown action, and per action a missing required argument and an
/// oversized one. Each must answer a typed error with a hint.
pub fn generated_negatives(manifest: &ToolManifest) -> Vec<GoldenCase> {
    let unknown = TOOL_V1_ACTIONS
        .iter()
        .find(|a| manifest.action(a).is_none())
        .copied()
        .unwrap_or("describe");
    let mut cases = vec![negative(
        "negative_unknown_action".into(),
        unknown,
        json!({}),
        "unknown_action",
    )];
    for (action_name, action) in &manifest.actions {
        if let Some((arg, _)) = action.args.iter().find(|(_, spec)| spec.required) {
            cases.push(negative(
                format!("negative_missing_{action_name}_{arg}"),
                action_name,
                json!({}),
                "args_invalid",
            ));
        }
        let big = action
            .args
            .iter()
            .find_map(|(name, spec)| oversized(spec).map(|v| (name, v)));
        if let Some((big_name, big_value)) = big {
            let mut args = Map::new();
            for (name, spec) in action
                .args
                .iter()
                .filter(|(n, s)| s.required && n != big_name)
            {
                args.insert(name.clone(), minimal(spec));
            }
            args.insert(big_name.clone(), big_value);
            cases.push(negative(
                format!("negative_oversized_{action_name}_{big_name}"),
                action_name,
                Value::Object(args),
                "args_invalid",
            ));
        }
    }
    cases
}

/// Every recorded case in `<dir>/golden/`, by file name. A tool with no golden folder has none.
pub fn read_goldens(dir: &Path) -> Result<Vec<GoldenCase>, String> {
    let golden = dir.join("golden");
    let Ok(entries) = fs::read_dir(&golden) else {
        return Ok(Vec::new());
    };
    let mut files: Vec<String> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|f| f.ends_with(".json"))
        .collect();
    files.sort();
    let mut out = Vec::with_capacity(files.len());
    for file in files {
        let name = file.strip_suffix(".json").unwrap_or(&file).to_string();
        let text = crate::safe_io::read_regular_string_bounded(
            &golden.join(&file),
            MAX_GOLDEN_FILE_BYTES,
            false,
        )
        .map_err(|e| format!("golden {name}: {e}"))?;
        let parsed: Value =
            serde_json::from_str(&text).map_err(|e| format!("golden {name}: not JSON ({e})"))?;
        let call = parsed
            .get("call")
            .ok_or_else(|| format!("golden {name}: no call"))?;
        let action = call
            .get("action")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("golden {name}: call.action is not a string"))?;
        let args = call.get("args").cloned().unwrap_or_else(|| json!({}));
        let expect = parsed.get("expect").cloned().unwrap_or_else(|| json!({}));
        out.push(GoldenCase {
            name,
            action: action.into(),
            args,
            expect,
            generated: false,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_judge_matches_subsets_and_wants_a_hint() {
        let expect = json!({"ok": true, "data": {"found": 1, "tools": [{"name": "a"}]}});
        assert_eq!(
            judge(
                &expect,
                &json!({"ok": true, "data": {"found": 1.0, "tools": [{"name": "a", "x": 2}]}})
            ),
            None
        );
        assert_eq!(
            judge(&expect, &json!({"ok": true, "data": {"found": 2}})).as_deref(),
            Some("data does not contain the expected subset")
        );
        let failure = json!({"ok": false, "error": {"code": "unknown_action"}});
        assert_eq!(
            judge(&json!({"ok": false}), &failure).as_deref(),
            Some("a failure answered no hint")
        );
    }

    #[test]
    fn golden_handles_empty_enum_infinite_bounds_and_rejects_symlinks() {
        let empty_enum = ArgSpec {
            ty: ArgType::Enum { values: Vec::new() },
            required: true,
            doc: None,
        };
        assert_eq!(oversized(&empty_enum), None);
        assert_eq!(minimal(&empty_enum), json!(""));

        let inf_str = ArgSpec {
            ty: ArgType::String {
                max: f64::INFINITY,
                min: Some(f64::INFINITY),
            },
            required: true,
            doc: None,
        };
        assert_eq!(oversized(&inf_str), None);
        assert_eq!(minimal(&inf_str), json!("x"));

        let huge_list = ArgSpec {
            ty: ArgType::List {
                of: Box::new(empty_enum),
                max_items: f64::INFINITY,
            },
            required: false,
            doc: None,
        };
        assert_eq!(oversized(&huge_list), None);

        let tmp = tempfile::tempdir().unwrap();
        let golden = tmp.path().join("golden");
        fs::create_dir_all(&golden).unwrap();
        let target = tmp.path().join("outside.json");
        fs::write(&target, r#"{"call":{"action":"a"}}"#).unwrap();
        std::os::unix::fs::symlink(&target, golden.join("bad.json")).unwrap();
        let why = read_goldens(tmp.path()).unwrap_err();
        assert!(why.contains("refused: it is a symbolic link"), "{why}");

        let twice = tempfile::tempdir().unwrap();
        let golden = twice.path().join("golden");
        fs::create_dir_all(&golden).unwrap();
        let body = r#"{"call":{"action":"a"},"expect":{"ok":true}}"#;
        fs::write(golden.join("one.json.json"), body).unwrap();
        let names: Vec<String> = read_goldens(twice.path())
            .unwrap()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(names, ["one.json"], "one ending is taken off, not each");
    }
}
