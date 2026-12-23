//! The tool.v1 receipt `vulpine tool run` writes: a port of receipts.ts's `toolReceiptFor` and
//! `appendToolReceipt` for a manifest tool, so a call from the cli door leaves the same spool row a call
//! from the brain does and the gateway's `tool_receipts.rs` tails it into the `tool_receipt` trace unchanged.
//!
//! A receipt says which tool ran, on what action, whether it worked, how long it took and which host it reached;
//! never the content. Its field values are the closed subset the manifest's `receipt.fields` names (read from the
//! envelope's `data`), the call's `action`, the door it came through (`origin`), the handler's trace (`cli_*`) and
//! `op` / `view`. Every string is bounded and refused when it looks like a URL, a path or markup. The write never
//! fails the call.

use std::fs;
use std::io::Write as _;
use std::os::unix::fs::DirBuilderExt as _;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value};

use crate::manifest::{is_tool_name, js_len};
use crate::runner::CallTrace;

pub const RECEIPT_SCHEMA: u64 = 1;
/// The spool override, read as receipts.ts and the gateway read it.
pub const RECEIPTS_PATH_ENV: &str = "VULPINE_TOOL_RECEIPTS_PATH";
pub const SPOOL_FILE: &str = "tool-receipts.jsonl";
/// What a row says for a tool whose name is not a tool name.
const INVALID_NAME: &str = "invalid_name";
const MAX_STRING: usize = 80;
const MAX_FIELDS: usize = 12;
const MAX_LINE: usize = 1_500;
/// Past this the spool is rotated to `<path>.1` (one generation kept).
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// One spool row (receipts.ts `ToolReceipt`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Receipt {
    pub schema: u64,
    /// Milliseconds since the epoch.
    pub at: u64,
    pub tool: String,
    pub ok: bool,
    pub ms: u64,
    pub fields: Map<String, Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub egress_host: Option<String>,
}

/// What a receipt is built from: the tool's closed lists, the call, its answer and its trace.
#[derive(Clone, Copy, Debug)]
pub struct ReceiptInput<'a> {
    pub tool: &'a str,
    /// The manifest's `receipt.fields` (empty when the manifest was never read, as for a refusal).
    pub receipt_fields: &'a [String],
    /// The manifest's first egress host.
    pub egress: Option<&'a str>,
    pub action: &'a str,
    pub args: &'a Value,
    pub envelope: &'a Value,
    pub trace: Option<&'a CallTrace>,
    pub ms: f64,
    pub at_ms: u64,
    /// The door the call came through (`cli`), receipts.ts's `fields.origin`.
    pub origin: &'a str,
}

fn is_word(s: &str, max: usize, extra: &[u8]) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || extra.contains(&b))
}

/// Whether `text` reads as a file's path: a word that starts at the root, a `..` part, or more than one `/`. One `/`
/// between two words (`audio/wav`, `km/h`) is no path.
fn looks_like_path(text: &str) -> bool {
    text.split_whitespace().any(|word| word.starts_with('/'))
        || text.split(['/', ' ']).any(|part| part == "..")
        || text.matches('/').count() > 1
}

/// receipts.ts `receiptSafeString`: trimmed, bounded, and refused when it looks like a URL, a path, markup or prose. Its
/// path rule is wider than that one's, which sees a path only at the start.
pub fn safe_string(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.contains("://")
        || trimmed.contains(['?', '#', '<', '>', '~', '\\'])
        || looks_like_path(trimmed)
    {
        return None;
    }
    let lower = trimmed.to_lowercase();
    if lower.contains("/users/") || lower.contains("/home/") {
        return None;
    }
    if trimmed.split_whitespace().count() > 6 {
        return None;
    }
    if js_len(trimmed) > MAX_STRING {
        let kept: String = trimmed.chars().take(MAX_STRING - 1).collect();
        return Some(format!("{kept}…"));
    }
    Some(trimmed.to_string())
}

/// receipts.ts `receiptValue`: a safe string, a finite number, a boolean, or a list's length.
fn receipt_value(value: &Value) -> Option<Value> {
    match value {
        Value::String(s) => safe_string(s).map(Value::String),
        Value::Number(n) if n.as_f64().is_some_and(f64::is_finite) => Some(value.clone()),
        Value::Bool(_) => Some(value.clone()),
        Value::Array(items) => Some(Value::from(items.len())),
        _ => None,
    }
}

/// Copy the closed keys (`source:renamed`, `counts` expanded to `counts_<k>`) from `source` into `fields`, up to `room`
/// fields in all.
fn take_fields(
    fields: &mut Map<String, Value>,
    source: &Map<String, Value>,
    keys: &[String],
    room: usize,
) {
    for spec in keys {
        if fields.len() >= room {
            return;
        }
        let (source_key, key) = spec.split_once(':').unwrap_or((spec, spec));
        let Some(raw) = source.get(source_key) else {
            continue;
        };
        if key == "counts" {
            if let Value::Object(counts) = raw {
                for (k, v) in counts {
                    if fields.len() >= room {
                        return;
                    }
                    if v.as_f64().is_some_and(f64::is_finite) && is_word(k, 24, b"_") {
                        fields.insert(format!("counts_{k}"), v.clone());
                    }
                }
                continue;
            }
        }
        if let Some(value) = receipt_value(raw) {
            fields.insert(key.to_string(), value);
        }
    }
}

/// tool_v1.ts `spoolCode`: the code upper-cased, or `TOOL_ERROR`.
pub fn spool_code(code: &str) -> String {
    let upper = code.to_uppercase();
    if (1..=40).contains(&upper.len()) && upper.bytes().all(|b| b.is_ascii_uppercase() || b == b'_')
    {
        upper
    } else {
        "TOOL_ERROR".to_string()
    }
}

fn object(value: Option<&Value>) -> Map<String, Value> {
    match value {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    }
}

/// Shape one receipt (receipts.ts `toolReceiptFor`, for a manifest tool's v1 envelope).
pub fn receipt_for(input: &ReceiptInput<'_>) -> Receipt {
    let mut fields = Map::new();
    let mut params = object(Some(input.args));
    params.insert("action".into(), Value::String(input.action.to_string()));
    take_fields(&mut fields, &params, &["action".to_string()], MAX_FIELDS);
    // The call's own words: the door it came through, `op` and `view`. The answer's fields leave them their places.
    let mut own: Vec<(&str, Value)> = Vec::new();
    if is_word(input.origin, 24, b"_") {
        own.push(("origin", Value::String(input.origin.to_string())));
    }
    for (key, arg) in [("op", "op"), ("view", "what")] {
        if let Some(Value::String(s)) = input.args.get(arg).and_then(receipt_value) {
            own.push((key, Value::String(s)));
        }
    }
    let ok = input.envelope.get("ok") == Some(&Value::Bool(true));
    let mut details = object(input.envelope.get("data"));
    details.insert("ok".into(), Value::Bool(ok));
    let room = MAX_FIELDS.saturating_sub(own.len());
    take_fields(&mut fields, &details, input.receipt_fields, room);
    for (key, value) in own {
        fields.insert(key.into(), value);
    }
    if let Some(trace) = input.trace {
        let traced = [
            ("cli_path", trace.path.map(Value::from)),
            ("cli_exit_code", trace.exit_code.map(Value::from)),
            ("cli_bytes_out", trace.bytes_out.map(Value::from)),
        ];
        for (key, value) in traced {
            if let (Some(value), true) = (value, fields.len() < MAX_FIELDS) {
                fields.insert(key.into(), value);
            }
        }
    }
    let code = (!ok).then(|| {
        let raw = input
            .envelope
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(Value::as_str)
            .unwrap_or("tool_error");
        spool_code(raw)
    });
    let egress_host = input
        .egress
        .filter(|h| is_word(h, 120, b".-"))
        .map(str::to_string);
    Receipt {
        schema: RECEIPT_SCHEMA,
        at: input.at_ms,
        // The row is kept for a name that is no tool's, without the words of it.
        tool: if is_tool_name(input.tool) {
            input.tool
        } else {
            INVALID_NAME
        }
        .to_string(),
        ok,
        ms: crate::float_cast::to_u64(input.ms.max(0.0).round()),
        fields,
        action: is_word(input.action, 40, b"_").then(|| input.action.to_string()),
        code,
        egress_host,
    }
}

/// The spool: the env override, else `<the vulpine state folder>/tool-receipts.jsonl`. `None` without a home, or on
/// a volume (the gateway refuses a `/Volumes` spool, so a row written there would never be read).
pub fn spool_path() -> Option<PathBuf> {
    let from_env = std::env::var(RECEIPTS_PATH_ENV)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(|v| PathBuf::from(v.trim()));
    let path = match from_env {
        Some(path) if crate::safe_io::safe_dir_arg(&path) => path,
        Some(_) => return None,
        None => admin_markers::roots::state_dir_from_env()?.join(SPOOL_FILE),
    };
    (!path.starts_with("/Volumes")).then_some(path)
}

/// Append one receipt line, rotating the spool past its cap; false when anything failed (never an error).
pub fn append(receipt: &Receipt, file: &Path) -> bool {
    let line = serde_json::to_string(receipt).unwrap_or_default();
    let line = if line.len() > MAX_LINE {
        let bare = Receipt {
            fields: Map::new(),
            ..receipt.clone()
        };
        serde_json::to_string(&bare).unwrap_or_default()
    } else {
        line
    };
    let write = || -> std::io::Result<()> {
        if let Some(parent) = file.parent() {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(parent)?;
        }
        if let Ok(meta) = fs::symlink_metadata(file) {
            if !meta.file_type().is_file() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "refusing non-regular receipt spool",
                ));
            }
            if meta.len() > MAX_FILE_BYTES {
                let mut rotated = file.as_os_str().to_owned();
                rotated.push(".1");
                if fs::symlink_metadata(&rotated).is_ok_and(|m| m.file_type().is_symlink()) {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "refusing symlink rotated receipt spool",
                    ));
                }
                fs::rename(file, rotated)?;
            }
        }
        let mut out = crate::safe_io::open_write_nofollow(file, true, false, 0o600)?;
        out.write_all(format!("{line}\n").as_bytes())
    };
    write().is_ok()
}

/// Now in milliseconds since the epoch.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn strings_are_bounded_and_refused_as_receipts_ts_refuses_them() {
        assert_eq!(safe_string("  fern "), Some("fern".into()));
        for bad in [
            "https://x.example",
            "/etc/passwd",
            "a?b",
            "x/Users/y",
            "see /etc/passwd",
            "../x/y",
            "x/../y",
            "Library/Application Support/x",
            "one two three four five six seven",
            "  ",
        ] {
            assert_eq!(safe_string(bad), None, "{bad}");
        }
        let long = "x".repeat(90);
        let cut = safe_string(&long).unwrap();
        assert_eq!(cut.chars().count(), 80);
        assert!(cut.ends_with('…'));
        // One slash between two words is no path.
        assert_eq!(safe_string("audio/wav"), Some("audio/wav".into()));
        assert_eq!(spool_code("unknown_plant"), "UNKNOWN_PLANT");
        assert_eq!(spool_code("bad-code"), "TOOL_ERROR");
    }

    #[test]
    fn a_receipt_carries_the_closed_fields_the_door_and_the_trace() {
        let fields = vec![
            "count".to_string(),
            "plants".to_string(),
            "secret_path".to_string(),
        ];
        let trace = CallTrace {
            path: Some("ok"),
            exit_code: Some(0),
            bytes_out: Some(51),
        };
        let envelope = json!({"ok": true, "data": {"count": 2, "plants": ["fern", "ivy"], "secret_path": "/Users/x", "other": 1}});
        let r = receipt_for(&ReceiptInput {
            tool: "plant_fixture",
            receipt_fields: &fields,
            egress: Some("sensors.example.net"),
            action: "act",
            args: &json!({"op": "water"}),
            envelope: &envelope,
            trace: Some(&trace),
            ms: 12.6,
            at_ms: 1_793_642_400_000,
            origin: "cli",
        });
        let want = json!({"action": "act", "count": 2, "plants": 2, "origin": "cli", "cli_path": "ok", "cli_exit_code": 0, "cli_bytes_out": 51, "op": "water"});
        assert_eq!(Value::Object(r.fields.clone()), want);
        assert_eq!((r.ok, r.ms, r.code.as_deref()), (true, 13, None));
        assert_eq!(r.egress_host.as_deref(), Some("sensors.example.net"));
        let failed = receipt_for(&ReceiptInput {
            envelope: &json!({"ok": false, "error": {"code": "unknown_plant", "hint": "h"}}),
            trace: None,
            ..ReceiptInput {
                tool: "plant_fixture",
                receipt_fields: &[],
                egress: None,
                action: "get",
                args: &json!({}),
                envelope: &Value::Null,
                trace: None,
                ms: 0.0,
                at_ms: 0,
                origin: "cli",
            }
        });
        assert_eq!(failed.code.as_deref(), Some("UNKNOWN_PLANT"));
        // A name that is no tool's keeps the call's row and leaves the words out.
        let odd = receipt_for(&ReceiptInput {
            tool: "../see https://x.example/?token=abc",
            receipt_fields: &[],
            egress: None,
            action: "get",
            args: &json!({}),
            envelope: &json!({"ok": false, "error": {"code": "refused", "hint": "h"}}),
            trace: None,
            ms: 1.0,
            at_ms: 7,
            origin: "cli",
        });
        assert_eq!(
            (odd.tool.as_str(), odd.at, odd.ok),
            ("invalid_name", 7, false)
        );
        // `counts` stops at the row's bound, and the last keys never pass it.
        let many: Map<String, Value> = (0..40).map(|i| (format!("k{i}"), json!(i))).collect();
        let wide = receipt_for(&ReceiptInput {
            tool: "plant_fixture",
            receipt_fields: &["counts".to_string()],
            egress: None,
            action: "act",
            args: &json!({"op": "water", "what": "all"}),
            envelope: &json!({"ok": true, "data": {"counts": many}}),
            trace: Some(&trace),
            ms: 1.0,
            at_ms: 7,
            origin: "cli",
        });
        assert_eq!(wide.fields.len(), MAX_FIELDS);
        assert_eq!(wide.fields["origin"], "cli");
        assert_eq!(wide.fields["op"], "water");
        let tmp = tempfile::tempdir().unwrap();
        let spool = tmp.path().join("state/tool-receipts.jsonl");
        assert!(append(&failed, &spool));
        assert!(append(&r, &spool));
        let text = fs::read_to_string(&spool).unwrap();
        assert_eq!(text.lines().count(), 2);
        let row: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
        assert_eq!(row["schema"], 1);
        assert_eq!(row["tool"], "plant_fixture");
        let victim = tmp.path().join("victim.txt");
        fs::write(&victim, "keep").unwrap();
        let link = tmp.path().join("spool-link.jsonl");
        std::os::unix::fs::symlink(&victim, &link).unwrap();
        assert!(!append(&r, &link));
        assert_eq!(fs::read_to_string(&victim).unwrap(), "keep");
    }
}
