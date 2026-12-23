//! The declaration and its price: what pi declares for a manifest tool, and the estimated prompt tokens
//! of the slim declaration and of the guide.
//!
//! Ports of tool_manifest.ts `manifestLine` / `manifestParameters` and schema_tokens.ts: the UTF-8 bytes of the
//! compact JSON `{name, description, parameters}` over 4.7 bytes per token, and a guide's bytes over 4.2. The ratios
//! are fixed, so a price is an estimate.

use serde_json::{json, Map, Value};

use crate::manifest::{ArgSpec, ArgType, ToolManifest, PURPOSE_MAX};

/// Bytes per provider token for tool JSON (schema_tokens.ts `BYTES_PER_TOKEN_JSON`).
pub const BYTES_PER_TOKEN_JSON: f64 = 4.7;
/// Bytes per provider token for prose (schema_tokens.ts `BYTES_PER_TOKEN_PROSE`).
pub const BYTES_PER_TOKEN_PROSE: f64 = 4.2;

/// A JavaScript number as JSON: an integral value prints without a fraction (`100`, not `100.0`), as
/// `JSON.stringify` prints it.
pub fn js_number(n: f64) -> Value {
    if n.is_finite() && n.fract() == 0.0 && n.abs() < 9.007_199_254_740_992e15 {
        Value::from(n as i64)
    } else {
        serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number)
    }
}

/// JavaScript's `Math.round` for the non-negative values priced here.
fn js_round(x: f64) -> u64 {
    crate::float_cast::to_u64((x + 0.5).floor().max(0.0))
}

/// The tool's one-line description: its purpose plus its actions when both fit in 100 characters, else the purpose.
pub fn manifest_line(manifest: &ToolManifest) -> String {
    let names: Vec<&str> = manifest.actions.iter().map(|(n, _)| n.as_str()).collect();
    let with_actions = format!("{} ({})", manifest.purpose, names.join(", "));
    if crate::manifest::js_len(&with_actions) <= PURPOSE_MAX {
        with_actions
    } else {
        manifest.purpose.clone()
    }
}

fn arg_json_schema(spec: &ArgSpec) -> Map<String, Value> {
    let mut out = Map::new();
    match &spec.ty {
        ArgType::String { max, min } => {
            out.insert("type".into(), json!("string"));
            out.insert("maxLength".into(), js_number(*max));
            if let Some(min) = min {
                out.insert("minLength".into(), js_number(*min));
            }
        }
        ArgType::Integer { min, max } | ArgType::Number { min, max } => {
            out.insert("type".into(), json!(spec.ty.name()));
            out.insert("minimum".into(), js_number(*min));
            out.insert("maximum".into(), js_number(*max));
        }
        ArgType::Boolean => {
            out.insert("type".into(), json!("boolean"));
        }
        ArgType::Enum { values } => {
            out.insert("type".into(), json!("string"));
            out.insert("enum".into(), json!(values));
        }
        ArgType::List { of, max_items } => {
            out.insert("type".into(), json!("array"));
            out.insert("items".into(), Value::Object(arg_json_schema(of)));
            out.insert("maxItems".into(), js_number(*max_items));
        }
        ArgType::Object { fields } => {
            let properties: Map<String, Value> = fields
                .iter()
                .map(|(k, v)| (k.clone(), Value::Object(arg_json_schema(v))))
                .collect();
            out.insert("type".into(), json!("object"));
            out.insert("properties".into(), Value::Object(properties));
        }
    }
    if let Some(doc) = &spec.doc {
        out.insert("description".into(), json!(doc));
    }
    out
}

/// The parameters pi declares for a tool.v1 tool: `action` as an enum and `args` as one object holding every
/// action's arguments, each tagged with the actions that take it (`[get, act]`).
pub fn manifest_parameters(manifest: &ToolManifest) -> Value {
    let mut properties: Vec<(String, Map<String, Value>)> = Vec::new();
    for (action_name, spec) in &manifest.actions {
        for (arg_name, arg) in &spec.args {
            let index = match properties.iter().position(|(n, _)| n == arg_name) {
                Some(i) => i,
                None => {
                    properties.push((arg_name.clone(), arg_json_schema(arg)));
                    properties.len() - 1
                }
            };
            let prop = &mut properties[index].1;
            let used = prop
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let tagged = if used.contains('[') {
                match used.strip_suffix(']') {
                    Some(head) => format!("{head}, {action_name}]"),
                    None => used,
                }
            } else if used.is_empty() {
                format!("[{action_name}]")
            } else {
                format!("{used} [{action_name}]")
            };
            prop.insert("description".into(), Value::String(tagged));
        }
    }
    let actions: Vec<&str> = manifest.actions.iter().map(|(n, _)| n.as_str()).collect();
    let properties: Map<String, Value> = properties
        .into_iter()
        .map(|(k, v)| (k, Value::Object(v)))
        .collect();
    json!({
        "type": "object",
        "required": ["action"],
        "properties": {
            "action": {"type": "string", "enum": actions},
            "args": {"type": "object", "properties": properties},
        },
    })
}

/// What pi hands the provider for one tool: name, description and parameters, compact JSON (`toolBody`).
pub fn tool_body(name: &str, description: &str, parameters: &Value) -> String {
    json!({"name": name, "description": description, "parameters": parameters}).to_string()
}

/// One manifest's price.
#[derive(Clone, Debug, PartialEq)]
pub struct Price {
    /// The one-line description a slim declaration carries.
    pub line: String,
    /// Estimated prompt tokens of the slim declaration.
    pub slim_tokens: u64,
    /// Estimated prompt tokens of the guide (0 when the manifest names none).
    pub guide_tokens: u64,
}

/// The slim declaration's and the guide's estimated tokens.
pub fn price(manifest: &ToolManifest) -> Price {
    let line = manifest_line(manifest);
    let body = tool_body(&manifest.name, &line, &manifest_parameters(manifest));
    let slim_tokens = js_round(body.len() as f64 / BYTES_PER_TOKEN_JSON);
    let guide_tokens = manifest
        .guide
        .as_ref()
        .map_or(0, |g| js_round(g.len() as f64 / BYTES_PER_TOKEN_PROSE));
    Price {
        line,
        slim_tokens,
        guide_tokens,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_print_as_javascript_prints_them() {
        assert_eq!(js_number(100.0).to_string(), "100");
        assert_eq!(js_number(-0.0).to_string(), "0");
        assert_eq!(js_number(0.5).to_string(), "0.5");
        assert_eq!(js_round(2.5), 3);
    }
}
