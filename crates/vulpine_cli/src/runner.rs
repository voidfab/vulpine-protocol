//! The handlers the kit runs golden calls through.
//!
//! - `cli`: the kit runs the executable itself, per the contract's "Handlers" table: the runtime's decode first (an
//!   unknown action or bad args never reaches the child), the sha256 checked against `handler.digest` at bind, the
//!   env scrubbed to the manifest's `env` names with no PATH, the call on stdin, one result object of at most 64 KiB
//!   on stdout, `handler.timeout_ms` as the deadline. A non-zero exit, a timeout, a second object or bytes that are
//!   not JSON answer `handler_failed`.
//! - `pi_extension`: `bun` on the gateway's own runner ([`TS_RUNNER`]) from the repo root, whose
//!   report is parsed as it is (the TypeScript runner loads the extension on an in-memory pi that runs nothing).

use std::fs;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::child_run::{self, Limits};
use crate::decode::decode_call;
use crate::golden::{judge, GoldenCase, GoldenVerdict};
use crate::lint::exec_leaves_folder;
use crate::manifest::ToolManifest;

/// A cli handler's stdout ceiling.
pub const STDOUT_MAX: usize = 64 * 1024;
/// The TypeScript runner's path under the repo root.
pub const TS_RUNNER: &str = "catalog/pi/extensions/vulpine-tools/tool_golden.ts";
/// How [`run_pi_extension`]'s error begins when nothing ran.
pub const BUN_NOT_STARTED: &str = "bun could not be started";
/// How long the TypeScript runner may take for one folder.
const TS_RUNNER_TIMEOUT: Duration = Duration::from_secs(120);
/// The TypeScript runner's report ceiling.
const TS_REPORT_MAX: usize = 4 * 1024 * 1024;

/// How one bounded child run ended.
#[derive(Debug)]
pub struct Outcome {
    pub status: Option<ExitStatus>,
    pub stdout: Vec<u8>,
    pub timed_out: bool,
    /// The child wrote more than the ceiling.
    pub overflow: bool,
    pub ms: f64,
}

fn round_ms(d: Duration) -> f64 {
    (d.as_secs_f64() * 100_000.0).round() / 100.0
}

/// One spawn at a time in this process. Where a pipe's close-on-exec flag is set after the pipe is made (macOS has
/// no `pipe2`), a child spawned by another thread in that window can inherit a concurrent call's pipe and hold it
/// open. Serializing the spawn (not the run) closes that window; every spawn in the kit and its tests goes through
/// here. It is a guard, not a proven fix: the kit's own run spawns from one thread.
pub fn spawn_serialized<T>(spawn: impl FnOnce() -> T) -> T {
    static SPAWN: Mutex<()> = Mutex::new(());
    let _guard = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
    spawn()
}

/// Spawn `cmd` in a process group of its own, write `stdin` and read its stdout. It ends by `timeout` whoever still
/// holds the pipes; a timeout, a status other than 0 and more than `max` bytes of stdout kill the group (child_run.rs).
pub fn run_bounded(
    cmd: &mut Command,
    stdin: &[u8],
    timeout: Duration,
    max: usize,
) -> std::io::Result<Outcome> {
    run_heard(cmd, stdin, timeout, max, None).map(|(outcome, _)| outcome)
}

/// [`run_bounded`], with the first `keep_stderr` bytes of what the program said on stderr.
fn run_heard(
    cmd: &mut Command,
    stdin: &[u8],
    timeout: Duration,
    max: usize,
    keep_stderr: Option<usize>,
) -> std::io::Result<(Outcome, Vec<u8>)> {
    let started = Instant::now();
    let ran = child_run::run(
        cmd,
        Some(stdin),
        &Limits {
            timeout,
            keep_stdout: max.saturating_add(1),
            keep_stderr,
            stop_past: Some(max),
        },
    )?;
    let outcome = Outcome {
        status: (!ran.timed_out).then_some(ran.status),
        overflow: ran.stdout.len() > max,
        stdout: ran.stdout,
        timed_out: ran.timed_out,
        ms: round_ms(started.elapsed()),
    };
    Ok((outcome, ran.stderr))
}

/// What a failed program said on stderr, as the end of an error: its first words on one line, or nothing.
fn said(stderr: &[u8]) -> String {
    const SHOWN: usize = 400;
    let text = crate::safe_io::redact_secrets(&String::from_utf8_lossy(stderr));
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match words.char_indices().nth(SHOWN) {
        _ if words.is_empty() => String::new(),
        Some((end, _)) => format!("; bun said: {}...", &words[..end]),
        None => format!("; bun said: {words}"),
    }
}

/// The hex sha256 of a file, as `sha256:<hex>`.
pub fn file_digest(path: &Path) -> std::io::Result<String> {
    let mut file = crate::safe_io::open_regular(path, true)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let hex: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(format!("sha256:{hex}"))
}

/// A bound cli tool: its executable, digest-checked.
#[derive(Debug)]
pub struct CliTool<'a> {
    pub manifest: &'a ToolManifest,
    pub dir: PathBuf,
    pub exec: PathBuf,
}

/// Why a cli tool could not be bound: a named finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindError {
    pub rule: &'static str,
    pub message: String,
}

/// Resolve and digest-check a cli tool's executable (manifest-relative or absolute).
pub fn bind<'a>(manifest: &'a ToolManifest, dir: &Path) -> Result<CliTool<'a>, BindError> {
    let exec_name = manifest.handler.exec.as_deref().unwrap_or("");
    let exec = if Path::new(exec_name).is_absolute() {
        PathBuf::from(exec_name)
    } else {
        let exec = dir.join(exec_name);
        // By its words, then after its links are followed (one that does not resolve is unreadable below).
        let linked_out = match (fs::canonicalize(dir), fs::canonicalize(&exec)) {
            (Ok(dir), Ok(exec)) => !exec.starts_with(&dir),
            _ => false,
        };
        if exec_leaves_folder(exec_name) || linked_out {
            return Err(BindError {
                rule: "handler_exec_outside",
                message: "handler.exec leaves the tool's folder; give it a path inside, or an absolute one"
                    .into(),
            });
        }
        exec
    };
    let digest = file_digest(&exec).map_err(|error| BindError {
        rule: "handler_exec_unreadable",
        message: format!("the cli handler's executable cannot be read ({error})"),
    })?;
    if Some(digest.as_str()) != manifest.handler.digest.as_deref() {
        return Err(BindError {
            rule: "handler_digest_mismatch",
            message:
                "the executable's sha256 is not handler.digest; the runtime refuses it at bind"
                    .into(),
        });
    }
    Ok(CliTool {
        manifest,
        dir: dir.to_path_buf(),
        exec,
    })
}

fn failure(code: &str, hint: &str) -> Value {
    json!({"ok": false, "error": {"code": code, "hint": hint}})
}

/// Read one result object from a cli handler's stdout: exactly one JSON object, nothing after it.
fn parse_answer(stdout: &[u8]) -> Option<Value> {
    let mut stream = serde_json::Deserializer::from_slice(stdout).into_iter::<Value>();
    let first = stream.next()?.ok()?;
    if !first.is_object() || stream.next().is_some() {
        return None;
    }
    Some(first)
}

/// The child's environment: each named variable that is set here, and never PATH, even when named (the gateway's runtime
/// drops it the same way).
pub fn child_env(names: &[String]) -> Vec<(String, std::ffi::OsString)> {
    names
        .iter()
        .filter(|n| n.as_str() != "PATH")
        .filter_map(|n| std::env::var_os(n).map(|v| (n.clone(), v)))
        .collect()
}

/// The shared error codes (contract "The result"): every tool may answer these beside its own `errors.codes`.
pub const SHARED_CODES: [&str; 8] = [
    "unknown_action",
    "args_invalid",
    "not_set_up",
    "refused",
    "timeout",
    "handler_failed",
    "unavailable",
    "aborted",
];

/// An incur `cta`: a string, an object's `description` or `command`, or the first of a list.
fn cta_text(cta: &Value) -> Option<String> {
    match cta {
        Value::String(s) => Some(s.clone()),
        Value::Object(o) => ["description", "command"]
            .iter()
            .find_map(|k| o.get(*k).and_then(Value::as_str))
            .map(str::to_string),
        Value::Array(items) => items.first().and_then(cta_text),
        _ => None,
    }
}

/// The incur dialect: `{ok, data, error{code, message, cta?, retryable?}, meta{cta?}}`. The code is lower-cased and
/// `hint` is `message`, then the cta (`error.cta`, else `meta.cta`), as the gateway's runtime maps it.
fn incur(mut answer: Value, tool: &str) -> (Value, bool) {
    let meta_cta = answer
        .get("meta")
        .and_then(|m| m.get("cta"))
        .and_then(cta_text);
    let mut silent = false;
    if let Some(error) = answer.get_mut("error").and_then(Value::as_object_mut) {
        if let Some(code) = error
            .get("code")
            .and_then(Value::as_str)
            .map(str::to_lowercase)
        {
            error.insert("code".into(), Value::String(code));
        }
        let cta = error.get("cta").and_then(cta_text).or(meta_cta);
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_string);
        // An incur `hint` is ignored: the hint is always the message and the cta, trimmed, empty parts dropped.
        let parts: Vec<String> = message
            .into_iter()
            .chain(cta)
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        silent = parts.is_empty();
        let hint = if silent {
            silent_hint(tool)
        } else {
            parts.join(" ")
        };
        error.insert("hint".into(), Value::String(hint));
    }
    (answer, silent)
}

/// The hint for a failure that says nothing (the gateway runtime's words).
fn silent_hint(tool: &str) -> String {
    format!("{tool} failed without saying why. Say plainly that it did not work.")
}

/// One call's answer through a cli tool.
#[derive(Debug, Clone, PartialEq)]
pub struct CallAnswer {
    /// The envelope the runtime answers the brain.
    pub envelope: Value,
    pub ms: f64,
    /// The tool failed without a hint (or without an error object), and the runtime filled the fallback hint.
    pub silent: bool,
    /// What the call did, as tool_cli_handler.ts's trace names it (`vulpine tool run`'s receipt reads it).
    pub trace: CallTrace,
}

/// A cli call's trace: the receipt's `cli_path`, `cli_exit_code` and `cli_bytes_out`. `path` is `None`
/// when the decode refused the call before any child ran.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CallTrace {
    pub path: Option<&'static str>,
    pub exit_code: Option<i32>,
    pub bytes_out: Option<usize>,
}

fn loud(envelope: Value) -> (Value, bool) {
    (envelope, false)
}

/// The trace word for a checked answer (tool_cli_handler.ts's `path`).
fn answer_path(envelope: &Value) -> &'static str {
    if envelope.get("ok") == Some(&Value::Bool(true)) {
        if envelope.get("ask_back").is_some_and(|a| !a.is_null()) {
            "ask_back"
        } else {
            "ok"
        }
    } else {
        "tool_error"
    }
}

impl CliTool<'_> {
    /// One call through the runtime's decode and the executable: the envelope the runtime answers, the ms it took,
    /// and whether the tool failed silently (the runtime filled its hint).
    pub fn call(&self, call_id: &str, action: &str, args: &Value) -> CallAnswer {
        let started = Instant::now();
        if let Err(e) = decode_call(self.manifest, action, args) {
            return CallAnswer {
                envelope: failure(e.code, &e.hint),
                ms: round_ms(started.elapsed()),
                silent: false,
                trace: CallTrace::default(),
            };
        }
        let timeout_ms = self.manifest.handler.timeout_ms.unwrap_or(1.0).max(1.0);
        let stdin = json!({
            "schema": "vulpine.tool-call.v1",
            "tool": self.manifest.name,
            "action": action,
            "args": args,
            "call_id": call_id,
            "deadline_ms": crate::price::js_number(timeout_ms),
        });
        let mut cmd = Command::new(&self.exec);
        cmd.current_dir(&self.dir).env_clear();
        for (name, value) in child_env(self.manifest.handler.env.as_deref().unwrap_or(&[])) {
            cmd.env(name, value);
        }
        let line = format!("{stdin}\n");
        let outcome = run_bounded(
            &mut cmd,
            line.as_bytes(),
            Duration::from_millis(crate::float_cast::to_u64(timeout_ms)),
            STDOUT_MAX,
        );
        let mut trace = CallTrace::default();
        if let Ok(o) = &outcome {
            trace.exit_code = o.status.and_then(|s| s.code());
            trace.bytes_out = Some(o.stdout.len());
        }
        let (path, (envelope, silent)) = match outcome {
            Err(_) => (
                "spawn_failed",
                loud(failure(
                    "handler_failed",
                    "The tool's program could not be started.",
                )),
            ),
            Ok(o) if o.overflow => (
                "oversized",
                loud(failure(
                    "handler_failed",
                    "The tool answered more than 64 KiB; ask for less.",
                )),
            ),
            Ok(o) if o.timed_out => (
                "timeout",
                loud(failure(
                    "handler_failed",
                    "The tool did not answer in time; try again or ask for less.",
                )),
            ),
            Ok(o) if !o.status.is_some_and(|s| s.success()) => (
                "exit_nonzero",
                loud(failure("handler_failed", "The tool's program failed.")),
            ),
            Ok(o) => match parse_answer(&o.stdout) {
                None => (
                    "malformed",
                    loud(failure(
                        "handler_failed",
                        "The tool answered something that is not one JSON object.",
                    )),
                ),
                Some(a) => {
                    let checked = self.checked(a);
                    (answer_path(&checked.0), checked)
                }
            },
        };
        trace.path = Some(path);
        CallAnswer {
            envelope,
            ms: round_ms(started.elapsed()),
            silent,
            trace,
        }
    }

    /// A parsed answer, through the dialect and the contract: `ok` must be a boolean, and a failure's code must be
    /// the manifest's or a shared one. A failure that says nothing keeps its declared code and gets the runtime's
    /// fallback hint (as the gateway's runtime answers), and is marked silent so the judge still grades it down.
    fn checked(&self, answer: Value) -> (Value, bool) {
        let tool = &self.manifest.name;
        let (mut answer, silent) = if self.manifest.handler.dialect.as_deref() == Some("incur") {
            incur(answer, tool)
        } else {
            (answer, false)
        };
        match answer.get("ok") {
            Some(Value::Bool(true)) => (answer, false),
            Some(Value::Bool(false)) if !answer.get("error").is_some_and(Value::is_object) => {
                (failure("handler_failed", &silent_hint(tool)), true)
            }
            Some(Value::Bool(false)) => {
                let code = answer
                    .get("error")
                    .and_then(|e| e.get("code"))
                    .and_then(Value::as_str);
                let declared = code.is_some_and(|c| {
                    SHARED_CODES.contains(&c) || self.manifest.error_codes.iter().any(|d| d == c)
                });
                if !declared {
                    return loud(failure(
                        "handler_failed",
                        "The tool answered an error code it does not declare.",
                    ));
                }
                let error = answer.get_mut("error").and_then(Value::as_object_mut);
                let hinted = error
                    .as_ref()
                    .and_then(|e| e.get("hint"))
                    .and_then(Value::as_str)
                    .is_some_and(|h| !h.trim().is_empty());
                if let (Some(error), false) = (error, hinted) {
                    error.insert("hint".into(), Value::String(silent_hint(tool)));
                    return (answer, true);
                }
                (answer, silent)
            }
            _ => loud(failure("handler_failed", "The tool answered no ok.")),
        }
    }

    /// Run cases through the tool, timing each.
    pub fn run(&self, cases: &[GoldenCase]) -> Vec<GoldenVerdict> {
        cases
            .iter()
            .map(|c| {
                let answer = self.call(&format!("golden-{}", c.name), &c.action, &c.args);
                let why = judge(&c.expect, &answer.envelope).or_else(|| {
                    answer
                        .silent
                        .then(|| "a failure answered no hint".to_string())
                });
                GoldenVerdict {
                    name: c.name.clone(),
                    pass: why.is_none(),
                    ms: answer.ms,
                    why,
                    generated: c.generated,
                }
            })
            .collect()
    }
}

/// The TypeScript runner's report for one folder.
#[derive(Debug, Clone, PartialEq)]
pub struct TsReport {
    pub verdicts: Vec<GoldenVerdict>,
    pub error: Option<String>,
    pub ms: f64,
}

fn verdict_from(value: &Value) -> Option<GoldenVerdict> {
    Some(GoldenVerdict {
        name: value.get("name")?.as_str()?.to_string(),
        pass: value.get("pass")?.as_bool()?,
        ms: value.get("ms").and_then(Value::as_f64).unwrap_or(0.0),
        why: value.get("why").and_then(Value::as_str).map(str::to_string),
        generated: value
            .get("generated")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

/// Run a `pi_extension` tool's goldens through `bun tool_golden.ts <dir> --json` from `repo_root`.
pub fn run_pi_extension(bun: &Path, repo_root: &Path, dir: &Path) -> Result<TsReport, String> {
    let mut cmd = Command::new(bun);
    cmd.current_dir(repo_root)
        .arg(TS_RUNNER)
        .arg(dir)
        .arg("--json");
    let (outcome, stderr) = run_heard(
        &mut cmd,
        b"",
        TS_RUNNER_TIMEOUT,
        TS_REPORT_MAX,
        Some(16 * 1024),
    )
    .map_err(|e| format!("{BUN_NOT_STARTED}: {e}"))?;
    if outcome.timed_out {
        return Err(format!(
            "the TypeScript runner took over {} s{}",
            TS_RUNNER_TIMEOUT.as_secs(),
            said(&stderr)
        ));
    }
    let report: Value = serde_json::from_slice(&outcome.stdout).map_err(|error| {
        format!(
            "the TypeScript runner printed no JSON report ({error}){}",
            said(&stderr)
        )
    })?;
    let verdicts = report
        .get("verdicts")
        .and_then(Value::as_array)
        .ok_or("the TypeScript report has no verdicts")?;
    let verdicts = verdicts
        .iter()
        .map(verdict_from)
        .collect::<Option<Vec<_>>>()
        .ok_or("a TypeScript verdict is malformed")?;
    let error = report
        .get("error")
        .and_then(Value::as_str)
        .map(str::to_string);
    Ok(TsReport {
        verdicts,
        error,
        ms: outcome.ms,
    })
}

/// The folder whose TypeScript runner may run for the tool in `dir`: the tool folder itself when it holds one, else
/// the repository around it (the nearest ancestor with a `.git`), when that holds one. Running a file is not looking
/// one up: another ancestor's runner (a shared or a downloads folder's) is never picked, nor one that links out of
/// the repository or belongs to another user than the tool folder does.
pub fn owning_repo_root(dir: &Path) -> Option<PathBuf> {
    let root = if dir.join(TS_RUNNER).is_file() {
        dir
    } else {
        dir.ancestors().find(|p| p.join(".git").exists())?
    };
    let root = fs::canonicalize(root).ok()?;
    let runner = fs::canonicalize(root.join(TS_RUNNER)).ok()?;
    let owner = fs::metadata(dir).ok()?.uid();
    let same_owner = [&root, &runner]
        .iter()
        .all(|p| fs::metadata(p).is_ok_and(|m| m.uid() == owner));
    (runner.starts_with(&root) && same_owner).then_some(root)
}

/// The nearest ancestor of `start` holding the TypeScript runner: where a checkout's folders are looked up. Never a
/// reason to run what is there ([`owning_repo_root`]).
pub fn find_repo_root(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find(|p| p.join(TS_RUNNER).is_file())
        .map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incur_maps_code_and_hint_as_the_runtime_does() {
        let (a, _) = incur(
            json!({"ok": false, "error": {"code": "UNKNOWN_PLANT", "message": " No such plant. ", "cta": {"command": "plantctl list"}, "hint": "ignored"}}),
            "plant_fixture",
        );
        assert_eq!(a["error"]["code"], "unknown_plant");
        assert_eq!(a["error"]["hint"], "No such plant. plantctl list");
        let (b, _) = incur(
            json!({"ok": false, "error": {"code": "x_y", "message": "Try again."}, "meta": {"cta": [{"description": "Wait a minute."}]}}),
            "plant_fixture",
        );
        assert_eq!(b["error"]["hint"], "Try again. Wait a minute.");
        let (c, silent) = incur(
            json!({"ok": false, "error": {"code": "x_y", "message": "  ", "cta": ""}}),
            "plant_fixture",
        );
        assert_eq!(
            c["error"]["hint"],
            "plant_fixture failed without saying why. Say plainly that it did not work."
        );
        assert!(silent);
    }

    #[test]
    fn the_child_env_never_carries_path() {
        let names = vec!["PATH".to_string()];
        assert!(child_env(&names).is_empty());
    }

    /// A bun that fails used to say only "printed no JSON report".
    #[test]
    fn a_failed_typescript_runner_says_what_bun_said() {
        use std::os::unix::fs::PermissionsExt as _;
        let tmp = tempfile::tempdir().unwrap();
        let bun = tmp.path().join("bun");
        fs::write(
            &bun,
            "#!/bin/sh\necho 'error: Cannot find module' >&2\nexit 1\n",
        )
        .unwrap();
        fs::set_permissions(&bun, fs::Permissions::from_mode(0o755)).unwrap();
        let why = run_pi_extension(&bun, tmp.path(), tmp.path()).unwrap_err();
        assert!(why.contains("printed no JSON report"), "{why}");
        assert!(
            why.ends_with("bun said: error: Cannot find module"),
            "{why}"
        );
        assert_eq!(said(b" \n"), "");
        assert!(said(&[b'x'; 900]).ends_with("x..."));
    }

    #[test]
    fn run_bounded_saturates_usize_max_without_overflow() {
        let mut cmd = Command::new("/bin/echo");
        cmd.arg("ok");
        let out = run_bounded(&mut cmd, b"", Duration::from_secs(5), usize::MAX).unwrap();
        assert!(!out.overflow);
        assert_eq!(out.stdout, b"ok\n");
    }
}
