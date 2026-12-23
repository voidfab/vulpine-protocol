//! The call's decode, as the runtime does it before any handler runs (tool_v1.ts `runV1` over tool_manifest.ts
//! `actionArgsSchema`): the action must be declared, and `args` must match the action's typed arguments, with extra
//! keys refused. A failure is the shared code `unknown_action` or `args_invalid`, with a hint naming the argument.

use serde_json::Value;

use crate::manifest::{js_len, ArgSpec, ArgType, ToolManifest};

/// A decode failure: the shared error code and its hint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodeError {
    pub code: &'static str,
    pub hint: String,
}

fn invalid(hint: String) -> DecodeError {
    DecodeError {
        code: "args_invalid",
        hint,
    }
}

fn check_value(at: &str, spec: &ArgSpec, value: &Value) -> Result<(), DecodeError> {
    match (&spec.ty, value) {
        (ArgType::String { max, min }, Value::String(s)) => {
            let len = js_len(s) as f64;
            if len > *max || len < min.unwrap_or(0.0) {
                return Err(invalid(match min {
                    Some(min) if len < *min => {
                        format!("Give {at} as text of {min} to {max} characters.")
                    }
                    _ => format!("Give {at} as text of at most {max} characters."),
                }));
            }
            Ok(())
        }
        (ArgType::Integer { min, max }, Value::Number(n)) => {
            let x = n.as_f64().unwrap_or(f64::NAN);
            if x.fract() != 0.0 || x < *min || x > *max {
                return Err(invalid(format!(
                    "Give {at} as a whole number from {min} to {max}."
                )));
            }
            Ok(())
        }
        (ArgType::Number { min, max }, Value::Number(n)) => {
            let x = n.as_f64().unwrap_or(f64::NAN);
            if !(x.is_finite() && x >= *min && x <= *max) {
                return Err(invalid(format!(
                    "Give {at} as a number from {min} to {max}."
                )));
            }
            Ok(())
        }
        (ArgType::Boolean, Value::Bool(_)) => Ok(()),
        (ArgType::Enum { values }, Value::String(s)) if values.contains(s) => Ok(()),
        (ArgType::Enum { values }, _) => Err(invalid(format!(
            "Give {at} as one of: {}.",
            values.join(", ")
        ))),
        (ArgType::List { of, max_items }, Value::Array(items)) => {
            if items.len() as f64 > *max_items {
                return Err(invalid(format!(
                    "Give {at} as a list of at most {max_items} items."
                )));
            }
            items
                .iter()
                .enumerate()
                .try_for_each(|(i, item)| check_value(&format!("{at}[{i}]"), of, item))
        }
        (ArgType::Object { fields }, Value::Object(_)) => check_fields(at, fields, value),
        (ty, _) => Err(invalid(format!("Give {at} as a {}.", ty.name()))),
    }
}

/// Check one object against typed fields: every required field present, every present field valid, no extra key.
fn check_fields(at: &str, fields: &[(String, ArgSpec)], value: &Value) -> Result<(), DecodeError> {
    let Value::Object(map) = value else {
        return Err(invalid(format!("Give {at} as an object.")));
    };
    if let Some(extra) = map.keys().find(|k| !fields.iter().any(|(n, _)| n == *k)) {
        return Err(invalid(format!(
            "Leave out {at}.{extra}: it is not an argument here."
        )));
    }
    for (name, spec) in fields {
        let path = format!("{at}.{name}");
        match map.get(name) {
            Some(v) => check_value(&path, spec, v)?,
            None if spec.required => return Err(invalid(format!("Give {path}: it is required."))),
            None => {}
        }
    }
    Ok(())
}

/// Decode one call against a compiled manifest.
pub fn decode_call(manifest: &ToolManifest, action: &str, args: &Value) -> Result<(), DecodeError> {
    let Some(spec) = manifest.action(action) else {
        let names: Vec<&str> = manifest.actions.iter().map(|(n, _)| n.as_str()).collect();
        return Err(DecodeError {
            code: "unknown_action",
            hint: format!("Use one of: {}.", names.join(", ")),
        });
    };
    check_fields("args", &spec.args, args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_that_is_too_short_is_told_the_least_length() {
        let spec = ArgSpec {
            ty: ArgType::String {
                max: 20.0,
                min: Some(3.0),
            },
            required: true,
            doc: None,
        };
        let short = check_value("args.q", &spec, &Value::from("ab")).unwrap_err();
        assert_eq!(short.hint, "Give args.q as text of 3 to 20 characters.");
        assert!(check_value("args.q", &spec, &Value::from("abc")).is_ok());
    }
}
