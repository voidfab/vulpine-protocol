//! `vulpine mcp serve`: the MCP stdio door over the tool index, tools policy, and
//! runtime decode. Fail-closed unless `--enable` or `VULPINE_MCP_DOOR=1` is set.

use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, ErrorKind, Write};
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::check::read_folder;
use crate::price::{manifest_line, manifest_parameters};
use crate::receipt::{self, ReceiptInput};
use crate::runner::{bind, CallTrace};
use crate::tool_index::{default_index_path, read_index, Entry, IndexError, IndexView};
use crate::tool_policy::{read_policy, PathDiscovery, ToolPolicy};
use crate::tool_run::{refusal_envelope, RunAnswer};
use crate::tool_verbs::{path_finds, Outcome, PATH_PREFIX};

pub const RUN_DOOR: &str = "mcp";
pub const RUN_ORIGIN: &str = "mcp";
pub const MCP_DOOR_ENV: &str = "VULPINE_MCP_DOOR";
pub const SERVER_NAME: &str = "vulpine-mcp";
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_PROTOCOL_VERSION: &str = "2025-03-26";
/// The protocol versions this door speaks: it only lists and calls tools, which are the same in all three.
const PROTOCOL_VERSIONS: [&str; 3] = ["2024-11-05", DEFAULT_PROTOCOL_VERSION, "2025-06-18"];

pub const USAGE: &str =
    "usage: vulpine mcp serve [--enable] [--index <path>] [--policy <tools.toml>] [--receipts <path>] [--json]

  Start the stdio MCP JSON-RPC 2.0 server over the tool index and tools policy.
  Fail-closed (exit 1, door_disabled) unless --enable or VULPINE_MCP_DOOR=1 is set.
  Exit codes: 0 ok, 1 refused (door_disabled), 2 I/O, 64 usage.";

#[derive(Clone, Debug, Default)]
pub struct McpEnv {
    pub path_var: Option<OsString>,
    pub tty: bool,
    pub policy: Option<PathBuf>,
    pub mcp_door: Option<String>,
}

#[derive(Clone, Debug)]
pub struct McpOptions {
    pub index: PathBuf,
    pub policy: Option<PathBuf>,
    pub receipts: Option<PathBuf>,
    pub path_var: Option<OsString>,
}

struct Answered {
    envelope: Value,
    trace: Option<CallTrace>,
    receipt_fields: Vec<String>,
    egress: Option<String>,
    ms: f64,
    resolved_action: Option<String>,
}

impl Answered {
    fn refused(code: &str, reason: &str, hint: &str) -> Self {
        Self {
            envelope: refusal_envelope(code, reason, hint),
            trace: None,
            receipt_fields: Vec::new(),
            egress: None,
            ms: 0.0,
            resolved_action: None,
        }
    }
}

pub fn door_enabled(enable_flag: bool, env_val: Option<&str>) -> bool {
    enable_flag || env_val == Some("1")
}

fn door_refusal(entry: &Entry) -> Option<(&'static str, &'static str, String)> {
    let r = &entry.record;
    let name = &r.name;
    if r.requires.iter().any(|q| q == "gateway") {
        return Some((
            "refused",
            "requires_gateway",
            format!("{name} answers only inside the gateway; ask the voice brain instead."),
        ));
    }
    if !r.invocable {
        return Some((
            "refused",
            "not_invocable",
            format!("{name} is listed only; nothing can call it."),
        ));
    }
    if !r.doors.iter().any(|d| d == RUN_DOOR) {
        return Some((
            "refused",
            "door_not_allowed",
            format!("{name} is not callable from the {RUN_DOOR} door."),
        ));
    }
    if let Some(problem) = entry.problems.first() {
        return Some((
            "unavailable",
            problem.as_str(),
            format!(
                "{name} is unavailable ({}); see vulpine tool doctor.",
                problem.as_str()
            ),
        ));
    }
    if r.kind != "cli" {
        return Some((
            "refused",
            "handler_unsupported",
            format!(
                "{name} has a {} handler; call it through the pi door, not vulpine mcp serve.",
                r.kind
            ),
        ));
    }
    None
}

fn same_file(a: &Path, b: &Path) -> bool {
    let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    real(a) == real(b)
}

fn reason_of(envelope: &Value) -> Option<String> {
    envelope
        .get("error")?
        .get("reason")?
        .as_str()
        .map(str::to_string)
}

fn unregistered(
    view: &IndexView,
    opts: &McpOptions,
    policy: Option<&ToolPolicy>,
    name: &str,
) -> RunAnswer {
    let prefixed = format!("{PATH_PREFIX}{name}");
    let scan = policy.is_none_or(|p| p.path_discovery == PathDiscovery::List);
    let path_var = if scan { opts.path_var.as_ref() } else { None };
    let found = path_finds(path_var, Some(view))
        .into_iter()
        .any(|f| f.program == name || f.program == prefixed);
    let (reason, hint) = if found {
        (
            "found_on_path",
            format!("{name} is a program found on PATH, not a registered tool; it is never run (adopt it first)."),
        )
    } else {
        (
            "not_registered",
            format!("{name} is not a registered tool; see vulpine tool list."),
        )
    };
    RunAnswer {
        envelope: refusal_envelope("refused", reason, &hint),
        receipt: None,
        refusal: Some(reason.to_string()),
    }
}

fn resolve_call_args(
    manifest: &crate::manifest::ToolManifest,
    arguments: &Map<String, Value>,
) -> Result<(String, Value), (&'static str, String)> {
    let args_value = || match arguments.get("args") {
        Some(Value::Null) | None => None,
        Some(v) => Some(v.clone()),
    };
    if let Some(raw_action) = arguments.get("action") {
        let Some(action) = raw_action.as_str() else {
            let names: Vec<&str> = manifest.actions.iter().map(|(n, _)| n.as_str()).collect();
            return Err((
                "unknown_action",
                format!("Give action as one of: {}.", names.join(", ")),
            ));
        };
        let args = if let Some(explicit) = args_value() {
            explicit
        } else {
            let rest: Map<String, Value> = arguments
                .iter()
                .filter(|(k, _)| k.as_str() != "action" && k.as_str() != "args")
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            Value::Object(rest)
        };
        return Ok((action.to_string(), args));
    }
    if manifest.actions.len() == 1 {
        let action = manifest.actions[0].0.clone();
        let args = args_value().unwrap_or_else(|| Value::Object(arguments.clone()));
        return Ok((action, args));
    }
    let names: Vec<&str> = manifest.actions.iter().map(|(n, _)| n.as_str()).collect();
    Err((
        "unknown_action",
        format!("Use one of: {}.", names.join(", ")),
    ))
}

fn call_entry(entry: &Entry, name: &str, arguments: &Map<String, Value>) -> Answered {
    let Some(dir) = entry.manifest_path.parent() else {
        return Answered::refused(
            "unavailable",
            "manifest_invalid",
            &format!("{name} has no manifest folder."),
        );
    };
    let folder = dir.file_name().and_then(|n| n.to_str());
    let Some(manifest) = read_folder(dir, folder).ok().and_then(|v| v.manifest) else {
        return Answered::refused(
            "unavailable",
            "manifest_invalid",
            &format!("{name}'s manifest does not lint; run vulpine tool check on it."),
        );
    };
    if manifest.name != name {
        return Answered::refused(
            "unavailable",
            "manifest_invalid",
            &format!("the manifest the index pins for {name} names another tool."),
        );
    }
    let receipt_fields = manifest.receipt_fields.clone();
    let egress = manifest.egress.first().cloned();
    let (action, args) = match resolve_call_args(&manifest, arguments) {
        Ok(pair) => pair,
        Err((code, hint)) => {
            return Answered {
                receipt_fields,
                egress,
                envelope: json!({"ok": false, "error": {"code": code, "hint": hint}}),
                ..Answered::refused(code, code, &hint)
            };
        }
    };
    let tool = match bind(&manifest, dir) {
        Ok(tool) => tool,
        Err(e) => {
            let (code, reason) = match e.rule {
                "handler_digest_mismatch" => ("refused", "digest_mismatch"),
                _ => ("not_set_up", "missing"),
            };
            return Answered {
                receipt_fields,
                egress,
                resolved_action: Some(action),
                ..Answered::refused(code, reason, &format!("{name} cannot run: {}.", e.message))
            };
        }
    };
    if !same_file(&tool.exec, &entry.exec_path) {
        return Answered {
            receipt_fields,
            egress,
            resolved_action: Some(action),
            ..Answered::refused(
                "unavailable",
                "path_mismatch",
                &format!("{name}'s manifest names another program than the index pinned."),
            )
        };
    }
    let call_id = format!("mcp-{}", receipt::now_ms());
    let answer = tool.call(&call_id, &action, &args);
    Answered {
        envelope: answer.envelope,
        trace: Some(answer.trace),
        receipt_fields,
        egress,
        ms: answer.ms,
        resolved_action: Some(action),
    }
}

pub fn list_tools(opts: &McpOptions) -> Result<Vec<Value>, String> {
    let view = read_index(&opts.index).map_err(|e| e.to_string())?;
    let policy = match &opts.policy {
        Some(path) => Some(read_policy(path).map_err(|e| e.to_string())?),
        None => None,
    };
    let mut tools = Vec::new();
    for entry in &view.entries {
        if entry.record.requires.iter().any(|q| q == "gateway") || !entry.invocable_at(RUN_DOOR) {
            continue;
        }
        if policy.as_ref().is_some_and(|p| {
            p.refusal(&entry.record.name, Some(&entry.record.origin), RUN_DOOR)
                .is_some()
        }) {
            continue;
        }
        let Some(dir) = entry.manifest_path.parent() else {
            continue;
        };
        let folder = dir.file_name().and_then(|n| n.to_str());
        let Some(manifest) = read_folder(dir, folder).ok().and_then(|v| v.manifest) else {
            continue;
        };
        if manifest.name != entry.record.name {
            continue;
        }
        tools.push(json!({
            "name": entry.record.name,
            "description": manifest_line(&manifest),
            "inputSchema": manifest_parameters(&manifest),
        }));
    }
    Ok(tools)
}

pub fn call_tool(
    opts: &McpOptions,
    name: &str,
    arguments: &Map<String, Value>,
) -> Result<RunAnswer, IndexError> {
    let view = read_index(&opts.index)?;
    let at_ms = receipt::now_ms();
    let policy = match &opts.policy {
        Some(path) => read_policy(path).map(Some),
        None => Ok(None),
    };
    let Some(entry) = view.entry(name) else {
        return Ok(unregistered(
            &view,
            opts,
            policy.as_ref().ok().and_then(Option::as_ref),
            name,
        ));
    };
    let policy_refusal = match &policy {
        Err(e) => Some((
            "policy_unreadable",
            format!("{name} is not run: {e}; fix or delete the file."),
        )),
        Ok(Some(p)) => p
            .refusal(name, Some(&entry.record.origin), RUN_DOOR)
            .map(|r| (r.reason(), r.hint(name, RUN_DOOR))),
        Ok(None) => None,
    };
    let answered = match (door_refusal(entry), policy_refusal) {
        (Some((code, reason, hint)), _) => Answered::refused(code, reason, &hint),
        (None, Some((reason, hint))) => Answered::refused("refused", reason, &hint),
        (None, None) => call_entry(entry, name, arguments),
    };
    let raw_action = answered
        .resolved_action
        .as_deref()
        .or_else(|| arguments.get("action").and_then(Value::as_str))
        .unwrap_or("");
    let raw_args = arguments
        .get("args")
        .filter(|v| v.is_object())
        .cloned()
        .unwrap_or_else(|| Value::Object(arguments.clone()));
    let receipt = receipt::receipt_for(&ReceiptInput {
        tool: name,
        receipt_fields: &answered.receipt_fields,
        egress: answered.egress.as_deref(),
        action: raw_action,
        args: &raw_args,
        envelope: &answered.envelope,
        trace: answered.trace.as_ref(),
        ms: answered.ms,
        at_ms,
        origin: RUN_ORIGIN,
    });
    if let Some(spool) = &opts.receipts {
        // REASON: a receipt failure never fails the tool call, matching tool_run.rs / receipts.ts.
        let _written = receipt::append(&receipt, spool);
    }
    Ok(RunAnswer {
        refusal: if answered.trace.is_none() {
            reason_of(&answered.envelope)
        } else {
            None
        },
        envelope: answered.envelope,
        receipt: Some(receipt),
    })
}

fn ok_rpc(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn err_rpc(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

pub fn handle_message(opts: &McpOptions, msg: &Value) -> Option<Value> {
    let Some(obj) = msg.as_object() else {
        return Some(err_rpc(Value::Null, -32600, "invalid request"));
    };
    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        let id = obj.get("id").cloned().unwrap_or(Value::Null);
        return Some(err_rpc(id, -32600, "invalid request"));
    };
    let id = obj.get("id").cloned()?;
    if id.is_null() && method.starts_with("notifications/") {
        return None;
    }
    let params = obj.get("params");
    match method {
        "initialize" => {
            // A version it does not speak is answered with one it does; the client then decides.
            let version = params
                .and_then(|p| p.get("protocolVersion"))
                .and_then(Value::as_str)
                .filter(|asked| PROTOCOL_VERSIONS.contains(asked))
                .unwrap_or(DEFAULT_PROTOCOL_VERSION);
            Some(ok_rpc(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": SERVER_NAME, "version": SERVER_VERSION},
                }),
            ))
        }
        "ping" => Some(ok_rpc(id, json!({}))),
        "tools/list" => match list_tools(opts) {
            Ok(tools) => Some(ok_rpc(id, json!({"tools": tools}))),
            Err(e) => Some(err_rpc(id, -32603, &e)),
        },
        "tools/call" => {
            let Some(name) = params.and_then(|p| p.get("name")).and_then(Value::as_str) else {
                return Some(err_rpc(id, -32602, "invalid params: missing tool name"));
            };
            let empty = Map::new();
            let args_map = match params.and_then(|p| p.get("arguments")) {
                None | Some(Value::Null) => &empty,
                Some(Value::Object(map)) => map,
                Some(_) => {
                    return Some(err_rpc(
                        id,
                        -32602,
                        "invalid params: arguments must be an object",
                    ))
                }
            };
            match call_tool(opts, name, args_map) {
                Ok(answer) => {
                    let printed = answer.printed();
                    let text = serde_json::to_string(&printed).unwrap_or_else(|_| "{}".into());
                    let is_error = answer.exit_code() != 0;
                    Some(ok_rpc(
                        id,
                        json!({
                            "content": [{"type": "text", "text": text}],
                            "structuredContent": printed,
                            "isError": is_error,
                        }),
                    ))
                }
                Err(e) => Some(err_rpc(id, -32603, &e.to_string())),
            }
        }
        other => Some(err_rpc(id, -32601, &format!("method not found: {other}"))),
    }
}

const MAX_MCP_LINE_BYTES: usize = 4 * 1024 * 1024;

pub fn serve_stdio<R: BufRead, W: Write>(
    opts: &McpOptions,
    mut reader: R,
    writer: &mut W,
) -> io::Result<()> {
    use std::io::Read as _;
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let n = (&mut reader)
            .take(MAX_MCP_LINE_BYTES as u64 + 1)
            .read_until(b'\n', &mut buf)?;
        if n == 0 {
            return Ok(());
        }
        let reply = if buf.len() > MAX_MCP_LINE_BYTES {
            if buf.last() != Some(&b'\n') {
                let mut discard = Vec::new();
                while (&mut reader).take(8192).read_until(b'\n', &mut discard)? > 0 {
                    if discard.last() == Some(&b'\n') {
                        break;
                    }
                    discard.clear();
                }
            }
            Some(err_rpc(
                Value::Null,
                -32600,
                "invalid request: line exceeds maximum size",
            ))
        } else {
            let line = match std::str::from_utf8(&buf) {
                Ok(s) => s,
                Err(_) => {
                    let resp = err_rpc(Value::Null, -32700, "parse error");
                    let serialized = serde_json::to_string(&resp)
                        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
                    if let Err(e) = writeln!(writer, "{serialized}").and_then(|()| writer.flush()) {
                        if e.kind() == ErrorKind::BrokenPipe {
                            return Ok(());
                        }
                        return Err(e);
                    }
                    continue;
                }
            };
            if line.trim().is_empty() {
                continue;
            }
            match serde_json::from_str::<Value>(line) {
                Ok(msg) => handle_message(opts, &msg),
                Err(_) => Some(err_rpc(Value::Null, -32700, "parse error")),
            }
        };
        if let Some(resp) = reply {
            let serialized = serde_json::to_string(&resp)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            if let Err(e) = writeln!(writer, "{serialized}").and_then(|()| writer.flush()) {
                if e.kind() == ErrorKind::BrokenPipe {
                    return Ok(());
                }
                return Err(e);
            }
        }
    }
}

fn usage(message: &str) -> Outcome {
    Outcome {
        code: 64,
        stdout: String::new(),
        stderr: format!("{message}\n{USAGE}\n"),
    }
}

pub fn run_with_stdio<R: BufRead, W: Write>(
    argv: &[String],
    env: &McpEnv,
    reader: R,
    writer: &mut W,
) -> Outcome {
    match argv {
        [] => return usage("vulpine mcp: name a verb (serve)"),
        [flag] if flag == "--help" || flag == "-h" => {
            return Outcome {
                code: 0,
                stdout: format!("{USAGE}\n"),
                stderr: String::new(),
            };
        }
        [verb, ..] if verb != "serve" => {
            return usage(&format!("vulpine mcp: unknown verb {verb}"));
        }
        _ => {}
    }
    let rest = &argv[1..];
    let mut enable_flag = false;
    let mut index = None;
    let mut policy = env.policy.clone();
    let mut receipts = None;
    let mut as_json = !env.tty;
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                return Outcome {
                    code: 0,
                    stdout: format!("{USAGE}\n"),
                    stderr: String::new(),
                };
            }
            "--enable" => enable_flag = true,
            "--json" => as_json = true,
            "--index" => match it.next() {
                Some(v) => index = Some(PathBuf::from(v)),
                None => return usage("vulpine mcp serve: --index needs a path"),
            },
            "--policy" => match it.next() {
                Some(v) => policy = Some(PathBuf::from(v)),
                None => return usage("vulpine mcp serve: --policy needs a path"),
            },
            "--receipts" => match it.next() {
                Some(v) => receipts = Some(PathBuf::from(v)),
                None => return usage("vulpine mcp serve: --receipts needs a path"),
            },
            other => return usage(&format!("vulpine mcp serve: unexpected argument {other}")),
        }
    }
    if !door_enabled(enable_flag, env.mcp_door.as_deref()) {
        let hint = "the MCP door is disabled; pass --enable or set VULPINE_MCP_DOOR=1.";
        if as_json {
            return Outcome {
                code: 1,
                stdout: format!("{}\n", refusal_envelope("refused", "door_disabled", hint)),
                stderr: String::new(),
            };
        }
        return Outcome {
            code: 1,
            stdout: String::new(),
            stderr: format!("vulpine mcp serve: refused (door_disabled): {hint}\n"),
        };
    }
    let opts = McpOptions {
        index: index.unwrap_or_else(default_index_path),
        policy,
        receipts: receipts.or_else(receipt::spool_path),
        path_var: env.path_var.clone(),
    };
    match serve_stdio(&opts, reader, writer) {
        Ok(()) => Outcome {
            code: 0,
            stdout: String::new(),
            stderr: String::new(),
        },
        Err(e) => Outcome {
            code: 2,
            stdout: String::new(),
            stderr: format!("vulpine mcp serve: {e}\n"),
        },
    }
}

pub fn run(argv: &[String], env: &McpEnv) -> Outcome {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out_lock = stdout.lock();
    run_with_stdio(argv, env, stdin.lock(), &mut out_lock)
}
