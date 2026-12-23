//! `vulpine tool run <name> <action> --args '{…}'` (the cli door): one call to a
//! registered tool through the same decode and the same cli handler the runtime uses, answering the tool.v1 envelope
//! and writing the same receipt.
//!
//! What runs is decided by the index alone (tool-index.v1): a tool must be registered, invocable at the `cli` door
//! (a `brain_*` tool's doors are `["gateway"]`), free of `requires = ["gateway"]`, and available (both pinned files
//! on the disk with the sha256 the index recorded at install). A program found on PATH is never run: a name that
//! matches only a `vulpine-*` find is refused `found_on_path`. Every refusal is the envelope's `refused` (or
//! `unavailable`) with a typed `error.reason`, so an agent can tell why without reading prose.
//!
//! The call itself is the kit's runner (`runner.rs`): the manifest's decode first (an unknown action or bad args never
//! reaches the child), `handler.digest` checked again at bind, the env scrubbed to the manifest's `env` names with no
//! PATH, the call on stdin, one result object of at most 64 KiB, `handler.timeout_ms` as the deadline. A golden call
//! answers through `run` byte for byte what it answers through `vulpine tool check` (tests/run.rs).
//!
//! The tools policy (`tools.toml`) is read on every run: a tool it switches off, keeps from the
//! `cli` door or whose origin it does not allow is refused (`tool_disabled`, `door_not_allowed`,
//! `origin_not_allowed`), a policy that does not read refuses every call (`policy_unreadable`), and
//! `path_discovery = "off"` names no PATH find. An absent file refuses nothing.
//!
//! Only the `cli` handler runs here. A `pi_extension` or `mcp` tool answers through the pi door (or, later, the MCP
//! door); `run` refuses it `handler_unsupported`, and a `native` tool needs the gateway.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::check::read_folder;
use crate::receipt::{self, Receipt, ReceiptInput};
use crate::runner::{bind, CallTrace};
use crate::tool_index::{default_index_path, read_index, Entry, IndexError, IndexView};
use crate::tool_policy::{read_policy, PathDiscovery, ToolPolicy};
use crate::tool_verbs::{path_finds, Env, Outcome};

pub const RUN_DOOR: &str = "cli";
/// The receipt's `fields.origin` for a call from this door.
pub const RUN_ORIGIN: &str = "cli";

pub const USAGE: &str =
    "usage: vulpine tool run <name> <action> [--args '<json object>'] [--index <path>] [--policy <tools.toml>] [--json]

  One call to a registered tool through the runtime's decode and cli handler (PATH dropped, the
  pinned sha256 checked); prints the tool.v1 envelope with its receipt and appends the receipt to
  the spool. Refused, with a typed error.reason: a tool that is not registered or only found on
  PATH, a brain_* or requires=gateway tool, an unavailable one, and a non-cli handler.
  The tools policy (--policy, default tools.toml in the vulpine config folder) can switch a tool
  off, keep it from the cli door or refuse its origin.
  Exit codes: 0 ok, 1 the tool answered ok=false or was refused, 2 I/O, 64 usage.";

/// What one run is told.
#[derive(Clone, Debug)]
pub struct RunOptions {
    pub index: PathBuf,
    /// Where the receipt is appended; `None` writes none.
    pub receipts: Option<PathBuf>,
    /// The PATH whose `vulpine-*` finds are named (never run) when a name is not registered.
    pub path_var: Option<OsString>,
    /// The tools policy file; `None` reads none (the absent policy).
    pub policy: Option<PathBuf>,
}

/// One run's answer: the envelope (without its receipt), the receipt when the tool is registered, and the typed
/// refusal when the door refused it.
#[derive(Clone, Debug, PartialEq)]
pub struct RunAnswer {
    pub envelope: Value,
    pub receipt: Option<Receipt>,
    /// The door's typed reason when the door (not the tool) answered.
    pub refusal: Option<String>,
}

impl RunAnswer {
    /// What `run` prints: the envelope with its receipt last, as the brain's tool result carries it.
    pub fn printed(&self) -> Value {
        let mut out = self.envelope.clone();
        if let (Value::Object(map), Some(receipt)) = (&mut out, &self.receipt) {
            map.insert(
                "receipt".into(),
                serde_json::to_value(receipt).unwrap_or(Value::Null),
            );
        }
        out
    }

    pub fn exit_code(&self) -> u8 {
        u8::from(self.envelope.get("ok") != Some(&Value::Bool(true)))
    }
}

/// A door refusal's envelope: a shared code, a typed reason, and a hint that names no path.
pub fn refusal_envelope(code: &str, reason: &str, hint: &str) -> Value {
    json!({"ok": false, "error": {"code": code, "hint": hint, "reason": reason}})
}

/// Why the cli door refuses a registered entry before anything runs, or `None`.
pub fn door_refusal(entry: &Entry) -> Option<(&'static str, &'static str, String)> {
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
            format!("{name} is not callable from the cli door."),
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
                "{name} has a {} handler; call it through the pi door, not vulpine tool run.",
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

struct Call<'a> {
    name: &'a str,
    action: &'a str,
    args: &'a Value,
}

/// What a door-admitted call answered, with what its receipt needs from the manifest.
struct Answered {
    envelope: Value,
    trace: Option<CallTrace>,
    receipt_fields: Vec<String>,
    egress: Option<String>,
    ms: f64,
}

impl Answered {
    fn refused(code: &str, reason: &str, hint: &str) -> Self {
        Self {
            envelope: refusal_envelope(code, reason, hint),
            trace: None,
            receipt_fields: Vec::new(),
            egress: None,
            ms: 0.0,
        }
    }
}

/// A registered, door-admitted cli tool's call: its manifest read and linted, bound (digest checked), then called.
fn call_entry(entry: &Entry, call: &Call<'_>) -> Answered {
    let name = call.name;
    let Some(dir) = entry.manifest_path.parent() else {
        return Answered::refused(
            "unavailable",
            "manifest_invalid",
            &format!("{name} has no manifest folder."),
        );
    };
    let folder = dir.file_name().and_then(|n| n.to_str());
    let Some(manifest) = read_folder(dir, folder).ok().and_then(|v| v.manifest) else {
        let hint = format!("{name}'s manifest does not lint; run vulpine tool check on it.");
        return Answered::refused("unavailable", "manifest_invalid", &hint);
    };
    if manifest.name != name {
        let hint = format!("the manifest the index pins for {name} names another tool.");
        return Answered::refused("unavailable", "manifest_invalid", &hint);
    }
    let receipt_fields = manifest.receipt_fields.clone();
    let egress = manifest.egress.first().cloned();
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
                ..Answered::refused(code, reason, &format!("{name} cannot run: {}.", e.message))
            };
        }
    };
    if !same_file(&tool.exec, &entry.exec_path) {
        let hint = format!("{name}'s manifest names another program than the index pinned.");
        return Answered::refused("unavailable", "path_mismatch", &hint);
    }
    let call_id = format!("cli-{}", receipt::now_ms());
    let answer = tool.call(&call_id, call.action, call.args);
    Answered {
        envelope: answer.envelope,
        trace: Some(answer.trace),
        receipt_fields,
        egress,
        ms: answer.ms,
    }
}

/// The typed reason a refusal envelope carries.
fn reason_of(envelope: &Value) -> Option<String> {
    envelope
        .get("error")?
        .get("reason")?
        .as_str()
        .map(str::to_string)
}

/// The refusal for a name the index does not register: a PATH find is named as one (and never run).
fn unregistered(
    view: &IndexView,
    opts: &RunOptions,
    policy: Option<&ToolPolicy>,
    name: &str,
) -> RunAnswer {
    let prefixed = format!("{}{name}", crate::tool_verbs::PATH_PREFIX);
    let scan = policy.is_none_or(|p| p.path_discovery == PathDiscovery::List);
    let path_var = if scan { opts.path_var.as_ref() } else { None };
    let found = path_finds(path_var, Some(view))
        .into_iter()
        .any(|f| f.program == name || f.program == prefixed);
    let (reason, hint) = if found {
        ("found_on_path", format!("{name} is a program found on PATH, not a registered tool; it is never run (adopt it first)."))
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

/// One call through the cli door against an already-read index.
pub fn run_in(
    view: &IndexView,
    opts: &RunOptions,
    name: &str,
    action: &str,
    args: &Value,
) -> RunAnswer {
    let at_ms = receipt::now_ms();
    let policy = match &opts.policy {
        Some(path) => read_policy(path).map(Some),
        None => Ok(None),
    };
    let Some(entry) = view.entry(name) else {
        return unregistered(
            view,
            opts,
            policy.as_ref().ok().and_then(Option::as_ref),
            name,
        );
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
        (None, None) => call_entry(entry, &Call { name, action, args }),
    };
    let receipt = receipt::receipt_for(&ReceiptInput {
        tool: name,
        receipt_fields: &answered.receipt_fields,
        egress: answered.egress.as_deref(),
        action,
        args,
        envelope: &answered.envelope,
        trace: answered.trace.as_ref(),
        ms: answered.ms,
        at_ms,
        origin: RUN_ORIGIN,
    });
    if let Some(spool) = &opts.receipts {
        // REASON: a receipt failure never reaches the caller (receipts.ts's rule); the envelope still prints it.
        let _written = receipt::append(&receipt, spool);
    }
    RunAnswer {
        refusal: if answered.trace.is_none() {
            reason_of(&answered.envelope)
        } else {
            None
        },
        envelope: answered.envelope,
        receipt: Some(receipt),
    }
}

/// One call: read the index, then [`run_in`].
pub fn run_call(
    opts: &RunOptions,
    name: &str,
    action: &str,
    args: &Value,
) -> Result<RunAnswer, IndexError> {
    let view = read_index(&opts.index)?;
    Ok(run_in(&view, opts, name, action, args))
}

fn usage(message: &str) -> Outcome {
    Outcome {
        code: 64,
        stdout: String::new(),
        stderr: format!("{message}\n{USAGE}\n"),
    }
}

/// `vulpine tool run …` (`argv` starts after `run`).
pub fn run_verb(argv: &[String], env: &Env) -> Outcome {
    let (mut positional, mut args_text, mut index, mut as_json) =
        (Vec::new(), None, None, !env.tty);
    let mut policy = env.policy.clone();
    let mut it = argv.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--json" => as_json = true,
            "--args" => match it.next() {
                Some(v) => args_text = Some(v.clone()),
                None => return usage("vulpine tool run: --args needs a JSON object"),
            },
            "--index" => match it.next() {
                Some(v) => index = Some(PathBuf::from(v)),
                None => return usage("vulpine tool run: --index needs a path"),
            },
            "--policy" => match it.next() {
                Some(v) => policy = Some(PathBuf::from(v)),
                None => return usage("vulpine tool run: --policy needs a path"),
            },
            // Everything after it is a name, never a flag.
            "--" => positional.extend(it.by_ref().cloned()),
            flag if flag.starts_with('-') => {
                return usage(&format!("vulpine tool run: unknown flag {flag}"))
            }
            word => positional.push(word.to_string()),
        }
    }
    let [name, action] = positional.as_slice() else {
        return usage("vulpine tool run: name the tool and the action");
    };
    let args: Value = match args_text.as_deref().map(serde_json::from_str::<Value>) {
        None => json!({}),
        Some(Ok(v @ Value::Object(_))) => v,
        Some(_) => return usage("vulpine tool run: --args is one JSON object"),
    };
    let opts = RunOptions {
        index: index.unwrap_or_else(default_index_path),
        receipts: receipt::spool_path(),
        path_var: env.path_var.clone(),
        policy,
    };
    match run_call(&opts, name, action, &args) {
        Ok(answer) => {
            let printed = answer.printed();
            let stdout = if as_json {
                format!("{printed}\n")
            } else {
                format!("{printed:#}\n")
            };
            Outcome {
                code: answer.exit_code(),
                stdout,
                stderr: String::new(),
            }
        }
        Err(e) => Outcome {
            code: 2,
            stdout: String::new(),
            stderr: format!("vulpine tool run: {e}\n"),
        },
    }
}
