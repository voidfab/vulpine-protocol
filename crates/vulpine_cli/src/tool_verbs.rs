//! `vulpine tool list | why | describe | doctor` and `vulpine tool index --write`:
//! read-only verbs over tool-index.v1, plus the registration step that writes it.
//!
//! Every verb writes JSON when stdout is not a terminal or `--json` is given. Nothing here runs a tool: `list` finds
//! `vulpine-*` executables on PATH by their directory entries alone (never `--vulpine-manifest`, which is
//! what `adopt` asks for), and reports them `found_on_path, not registered, not runnable`. A PATH find is never in the index, so it
//! is in no door's tool set.
//!
//! The reading door is `cli` unless `--door` names another: a `brain_*` tool (doors `["gateway"]`) is listed
//! everywhere and is `invocable: false` outside the gateway.

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use serde_json::{json, Value};

use crate::check::read_folder;
use crate::price::{manifest_line, manifest_parameters, price, tool_body, BYTES_PER_TOKEN_JSON};
use crate::tool_index::{
    build_index, default_index_path, now_rfc3339, now_secs, read_index, write_index, Entry,
    IndexError, IndexView, WriteOptions, DOORS, STALE_WINDOW_SECS,
};
use crate::tool_policy::{read_policy, PathDiscovery};

pub const LIST_SCHEMA: &str = "vulpine.tool-list.v1";
pub const WHY_SCHEMA: &str = "vulpine.tool-why.v1";
pub const DESCRIBE_SCHEMA: &str = "vulpine.tool-describe.v1";
pub const DOCTOR_SCHEMA: &str = "vulpine.tool-doctor.v1";
/// The prefix a program on PATH carries to say it plugs into vulpine (a hint only).
pub const PATH_PREFIX: &str = "vulpine-";

/// What the verbs read from their process: the PATH to list, whether stdout is a terminal, and the tools policy file
/// (`None`: no policy is read, as in a test; the binary passes the config folder's `tools.toml`).
#[derive(Clone, Debug, Default)]
pub struct Env {
    pub path_var: Option<OsString>,
    pub tty: bool,
    pub policy: Option<PathBuf>,
}

/// A verb's answer: the exit code (0 ok, 1 findings, 2 I/O, 64 usage) and what it prints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub code: u8,
    pub stdout: String,
    pub stderr: String,
}

impl Outcome {
    fn out(code: u8, stdout: String) -> Self {
        Self {
            code,
            stdout,
            stderr: String::new(),
        }
    }
    fn err(code: u8, stderr: String) -> Self {
        Self {
            code,
            stdout: String::new(),
            stderr,
        }
    }
}

/// One `vulpine-*` executable found on PATH that the index does not register.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathFind {
    /// The program's file name (`vulpine-fake`).
    pub program: String,
    pub path: PathBuf,
}

/// The `vulpine-*` executables on `path_var`, first find per name wins (as a PATH lookup would), minus any whose
/// file is a registered tool's pinned path. Directory entries and their mode bits only: nothing is run or opened.
pub fn path_finds(path_var: Option<&OsString>, view: Option<&IndexView>) -> Vec<PathFind> {
    let registered: Vec<PathBuf> = view
        .map(|v| {
            v.entries
                .iter()
                .map(|e| fs::canonicalize(&e.exec_path).unwrap_or_else(|_| e.exec_path.clone()))
                .collect()
        })
        .unwrap_or_default();
    let mut out: Vec<PathFind> = Vec::new();
    for dir in path_var.map(std::env::split_paths).into_iter().flatten() {
        if !dir.is_absolute() {
            continue;
        }
        let Ok(read) = fs::read_dir(&dir) else {
            continue;
        };
        let mut here: Vec<PathFind> = read
            .filter_map(Result::ok)
            .filter_map(|d| {
                let program = d.file_name().into_string().ok()?;
                let rest = program.strip_prefix(PATH_PREFIX)?;
                if rest.is_empty() {
                    return None;
                }
                let meta = fs::metadata(d.path()).ok()?;
                (meta.is_file() && meta.permissions().mode() & 0o111 != 0).then(|| PathFind {
                    program,
                    path: d.path(),
                })
            })
            .collect();
        here.sort_by(|a, b| a.program.cmp(&b.program));
        for find in here {
            let real = fs::canonicalize(&find.path).unwrap_or_else(|_| find.path.clone());
            if registered.contains(&real) || out.iter().any(|f| f.program == find.program) {
                continue;
            }
            out.push(find);
        }
    }
    out
}

fn record_json_at(entry: &Entry, door: &str, now: u64) -> Value {
    let mut value = serde_json::to_value(&entry.record).unwrap_or(Value::Null);
    if let Value::Object(map) = &mut value {
        map.insert("status".into(), json!(entry.status()));
        map.insert(
            "problems".into(),
            json!(entry
                .problems
                .iter()
                .map(|p| p.as_str())
                .collect::<Vec<_>>()),
        );
        map.insert("door".into(), json!(door));
        // The record's `invocable` as the reading door sees it.
        map.insert("invocable".into(), json!(entry.invocable_at(door)));
        map.insert("registered_invocable".into(), json!(entry.record.invocable));
        map.insert(
            "stale".into(),
            json!(entry.is_stale_at(now, STALE_WINDOW_SECS)),
        );
    }
    value
}

fn record_json(entry: &Entry, door: &str) -> Value {
    record_json_at(entry, door, now_secs())
}

/// `vulpine tool list` as one JSON object at an explicit UTC epoch second.
pub fn list_json_at(view: &IndexView, finds: &[PathFind], door: &str, now: u64) -> Value {
    let stale_count = view
        .entries
        .iter()
        .filter(|e| e.is_stale_at(now, STALE_WINDOW_SECS))
        .count();
    let tools: Vec<Value> = view
        .entries
        .iter()
        .map(|e| record_json_at(e, door, now))
        .collect();
    let found: Vec<Value> = finds
        .iter()
        .map(|f| {
            json!({
                "program": f.program,
                "path": f.path.display().to_string(),
                "status": "found_on_path",
                "registered": false,
                "runnable": false,
                "invocable": false,
                "doors": [],
                "note": "found_on_path, not registered, not runnable",
            })
        })
        .collect();
    json!({
        "schema": LIST_SCHEMA,
        "index": view.path.display().to_string(),
        "door": door,
        "counts": {
            "registered": view.entries.len(),
            "available": view.entries.iter().filter(|e| e.available()).count(),
            "invocable_here": view.door_tools(door).len(),
            "stale": stale_count,
            "found_on_path": finds.len(),
        },
        "door_tools": view.door_tools(door),
        "tools": tools,
        "found_on_path": found,
    })
}

/// `vulpine tool list` as one JSON object.
pub fn list_json(view: &IndexView, finds: &[PathFind], door: &str) -> Value {
    list_json_at(view, finds, door, now_secs())
}

fn list_text_at(view: &IndexView, finds: &[PathFind], door: &str, now: u64) -> String {
    let stale_count = view
        .entries
        .iter()
        .filter(|e| e.is_stale_at(now, STALE_WINDOW_SECS))
        .count();
    let stale_hdr = if stale_count > 0 {
        format!(", {stale_count} stale")
    } else {
        String::new()
    };
    let mut out = format!(
        "registered tools: {} ({} available, {} invocable from the {door} door{stale_hdr}), index {}\n",
        view.entries.len(),
        view.entries.iter().filter(|e| e.available()).count(),
        view.door_tools(door).len(),
        view.path.display()
    );
    for e in &view.entries {
        let r = &e.record;
        let call = if e.invocable_at(door) {
            "invocable"
        } else {
            "not invocable here"
        };
        let last_used = r.last_used.as_deref().unwrap_or("never");
        let calls_30d = r
            .calls_30d
            .map_or_else(|| "-".to_string(), |n| n.to_string());
        let stale_tag = if e.is_stale_at(now, STALE_WINDOW_SECS) {
            "; stale"
        } else {
            ""
        };
        out.push_str(&format!(
            "  {} {} [{}; {}; {}; last_used={last_used}; calls_30d={calls_30d}{stale_tag}] {}\n",
            r.name,
            r.version,
            e.status(),
            call,
            r.origin,
            r.summary
        ));
    }
    if stale_count > 0 {
        out.push_str(&format!(
            "hint: {stale_count} stale tool(s); review with `vulpine tool prune`\n"
        ));
    }
    out.push_str(&format!(
        "found on PATH: {} (found_on_path, not registered, not runnable)\n",
        finds.len()
    ));
    for f in finds {
        out.push_str(&format!("  {} {}\n", f.program, f.path.display()));
    }
    out
}

/// `vulpine tool why <name>`: the record, its loadouts and how the reading door sees it.
pub fn why_json(entry: &Entry, door: &str) -> Value {
    json!({
        "schema": WHY_SCHEMA,
        "tool": record_json(entry, door),
        "enabled_by": {"loadouts": entry.record.loadouts},
        "manifest_path": entry.manifest_path.display().to_string(),
        "exec_path": entry.exec_path.display().to_string(),
    })
}

/// `vulpine tool describe <name> --form slim|full`: the declaration a manifest gives pi, and its prefill price.
///
/// slim is `{name, description: the one line, parameters}`; full carries the guide (else the purpose) as its
/// description. Both are built from the manifest with the kit's price module, so an agent outside the gateway reads
/// the words and pays the tokens the brain does for a manifest-declared tool.
pub fn describe_json(entry: &Entry, form: &str) -> Result<Value, String> {
    let dir = entry
        .manifest_path
        .parent()
        .ok_or("the manifest has no folder")?;
    let folder = dir.file_name().and_then(|n| n.to_str());
    let verdict = read_folder(dir, folder).map_err(|e| e.0)?;
    let manifest = verdict
        .manifest
        .ok_or("the manifest does not lint; run vulpine tool check on its folder")?;
    let priced = price(&manifest);
    let description = match form {
        "slim" => manifest_line(&manifest),
        _ => manifest
            .guide
            .clone()
            .unwrap_or_else(|| manifest.purpose.clone()),
    };
    let parameters = manifest_parameters(&manifest);
    let body = tool_body(&manifest.name, &description, &parameters);
    let declaration_tokens =
        crate::float_cast::to_u64((body.len() as f64 / BYTES_PER_TOKEN_JSON + 0.5).floor());
    let declaration: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    Ok(json!({
        "schema": DESCRIBE_SCHEMA,
        "tool": manifest.name,
        "status": entry.status(),
        "form": form,
        "declaration": declaration,
        "price": {
            "declaration_tokens": declaration_tokens,
            "slim_tokens": priced.slim_tokens,
            "guide_tokens": priced.guide_tokens,
        },
    }))
}

/// `vulpine tool doctor`: every registered tool that is unavailable, and why.
pub fn doctor_json(view: &IndexView) -> Value {
    let broken: Vec<Value> = view
        .entries
        .iter()
        .filter(|e| !e.available())
        .map(|e| {
            json!({
                "name": e.record.name,
                "problems": e.problems.iter().map(|p| p.as_str()).collect::<Vec<_>>(),
                "manifest_path": e.manifest_path.display().to_string(),
                "exec_path": e.exec_path.display().to_string(),
            })
        })
        .collect();
    json!({
        "schema": DOCTOR_SCHEMA,
        "ok": broken.is_empty(),
        "index": view.path.display().to_string(),
        "counts": {"registered": view.entries.len(), "unavailable": broken.len()},
        "unavailable": broken,
    })
}

fn doctor_text(doc: &Value) -> String {
    let mut out = format!(
        "tool doctor: {} registered, {} unavailable\n",
        doc["counts"]["registered"], doc["counts"]["unavailable"]
    );
    for row in doc["unavailable"].as_array().into_iter().flatten() {
        let problems: Vec<&str> = row["problems"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        out.push_str(&format!(
            "  {}: {}\n",
            row["name"].as_str().unwrap_or(""),
            problems.join(", ")
        ));
    }
    out
}

pub const USAGE: &str = "usage: vulpine tool <verb> ...

  list [--index <path>] [--door gateway|pi|cli|mcp] [--policy <tools.toml>] [--json]
      the registered tools, then the vulpine-* programs on PATH (found_on_path, not registered, not runnable);
      none when the tools policy says path_discovery = off
  why <name> [--index <path>] [--door ...] [--json]      the provenance record and the loadouts that enable it
  describe <name> [--form slim|full] [--index <path>] [--json]
      the declaration pi sees and its prefill price
  doctor [--index <path>] [--json]                       what is registered but unavailable (exit 1 when any)
  adopt <program> ...                                    register a program pinned by path and sha256
  prune [--unused <window>] [--apply] [--clean-policy] [--policy <tools.toml>] [--index <path>] [--receipts <path>] [--json]
      list (or with --apply remove) non-bundled tools without receipts in the window (default 30d);
      --clean-policy with --apply also removes pruned names from enabled[] in tools.toml
  index --write <path> [--tools <dir>] [--catalog <tool-catalog.json>] [--origin bundled|pack|local|adopted]
        [--signer <id>] [--installed-by admin|cli|agent|installer]
      register every manifest under --tools. The origin is local unless you say otherwise: under a tools policy a
      local tool runs only once `vulpine tool enable <name>` names it; bundled and pack are for tools that shipped
  check <dir> ...                                        the conformance kit
  run <name> <action> ...                                one call to a registered tool
  enable|disable <name> ...                              switch a tool on or off in the tools policy
  pack <dir> ...                                         check a folder and build a tool pack from it
  verify <archive> ...                                   check a tool pack

  The index defaults to tool-index.json in the vulpine config folder. JSON when stdout is not a terminal.
  run runs a tool; check and pack run the folder's golden calls; adopt starts the program once to ask for its
  manifest. The other verbs run nothing of a tool's. Exit codes: 0 ok, 1 findings, 2 I/O, 64 usage.";

#[derive(Default)]
struct Flags {
    positional: Vec<String>,
    index: Option<PathBuf>,
    door: Option<String>,
    form: Option<String>,
    json: bool,
    write: Option<PathBuf>,
    tools: Option<PathBuf>,
    catalog: Option<PathBuf>,
    origin: Option<String>,
    signer: Option<String>,
    installed_by: Option<String>,
    policy: Option<PathBuf>,
}

fn parse_flags(rest: &[String]) -> Result<Flags, String> {
    let mut f = Flags::default();
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        let mut value = |flag: &str| -> Result<String, String> {
            it.next().cloned().ok_or(format!("{flag} needs a value"))
        };
        match arg.as_str() {
            "--json" => f.json = true,
            "--index" => f.index = Some(value("--index")?.into()),
            "--door" => f.door = Some(value("--door")?),
            "--form" => f.form = Some(value("--form")?),
            "--write" => f.write = Some(value("--write")?.into()),
            "--tools" => f.tools = Some(value("--tools")?.into()),
            "--catalog" => f.catalog = Some(value("--catalog")?.into()),
            "--origin" => f.origin = Some(value("--origin")?),
            "--signer" => f.signer = Some(value("--signer")?),
            "--installed-by" => f.installed_by = Some(value("--installed-by")?),
            "--policy" => f.policy = Some(value("--policy")?.into()),
            // Everything after it is a name, never a flag.
            "--" => f.positional.extend(it.by_ref().cloned()),
            flag if flag.starts_with('-') => return Err(format!("unknown flag {flag}")),
            word => f.positional.push(word.to_string()),
        }
    }
    if let Some(door) = &f.door {
        if !DOORS.contains(&door.as_str()) {
            return Err(format!("--door is one of {DOORS:?}"));
        }
    }
    if let Some(form) = &f.form {
        if form != "slim" && form != "full" {
            return Err("--form is slim or full".into());
        }
    }
    Ok(f)
}

fn render(value: &Value, as_json: bool, text: impl FnOnce() -> String) -> String {
    if as_json {
        format!("{value}\n")
    } else {
        text()
    }
}

fn open(f: &Flags) -> Result<IndexView, Outcome> {
    let path = f.index.clone().unwrap_or_else(default_index_path);
    read_index(&path).map_err(|e| {
        let hint = match e {
            IndexError::Unreadable(_) => " (write one with `vulpine tool index --write <path>`)",
            IndexError::Invalid(_) => "",
        };
        Outcome::err(2, format!("vulpine tool: {e}{hint}\n"))
    })
}

fn usage(message: &str) -> Outcome {
    Outcome::err(64, format!("{message}\n{USAGE}\n"))
}

/// Run one verb (`argv` starts at the verb: `["list", "--json"]`). `check` is not handled here.
pub fn run(argv: &[String], env: &Env) -> Outcome {
    let Some((verb, rest)) = argv.split_first() else {
        return usage("vulpine tool: name a verb");
    };
    let f = match parse_flags(rest) {
        Ok(f) => f,
        Err(message) => return usage(&format!("vulpine tool {verb}: {message}")),
    };
    let as_json = f.json || !env.tty;
    let door = f.door.clone().unwrap_or_else(|| "cli".into());
    match (verb.as_str(), f.positional.as_slice()) {
        ("list", []) => match open(&f) {
            Ok(view) => {
                // `path_discovery = "off"` scans no PATH; an unreadable policy lists, as `list` always
                // did (listing never runs anything).
                let policy = f.policy.as_ref().or(env.policy.as_ref());
                let scan = policy
                    .and_then(|p| read_policy(p).ok())
                    .is_none_or(|p| p.path_discovery == PathDiscovery::List);
                let path_var = if scan { env.path_var.as_ref() } else { None };
                let finds = path_finds(path_var, Some(&view));
                let now = now_secs();
                let mut value = list_json_at(&view, &finds, &door, now);
                value["path_discovery"] = json!(if scan { "list" } else { "off" });
                Outcome::out(
                    0,
                    render(&value, as_json, || list_text_at(&view, &finds, &door, now)),
                )
            }
            Err(o) => o,
        },
        ("why", [name]) | ("describe", [name]) => {
            let view = match open(&f) {
                Ok(view) => view,
                Err(o) => return o,
            };
            let Some(entry) = view.entry(name) else {
                return Outcome::err(
                    1,
                    format!("vulpine tool {verb}: {name} is not registered\n"),
                );
            };
            if verb == "why" {
                let value = why_json(entry, &door);
                return Outcome::out(0, render(&value, as_json, || format!("{value:#}\n")));
            }
            let form = f.form.as_deref().unwrap_or("slim");
            match describe_json(entry, form) {
                Ok(value) => Outcome::out(0, render(&value, as_json, || format!("{value:#}\n"))),
                Err(why) => Outcome::err(1, format!("vulpine tool describe: {name}: {why}\n")),
            }
        }
        ("doctor", []) => match open(&f) {
            Ok(view) => {
                let value = doctor_json(&view);
                let code = u8::from(value["ok"] != json!(true));
                Outcome::out(code, render(&value, as_json, || doctor_text(&value)))
            }
            Err(o) => o,
        },
        ("index", []) => write_verb(&f, as_json),
        ("list" | "doctor" | "index", _) => usage(&format!("vulpine tool {verb} takes no name")),
        ("why" | "describe", _) => usage(&format!("vulpine tool {verb} takes one tool name")),
        (other, _) => usage(&format!("vulpine tool: unknown verb {other}")),
    }
}

fn write_verb(f: &Flags, as_json: bool) -> Outcome {
    let Some(path) = f.write.clone() else {
        return usage("vulpine tool index: --write <path> names the index to write");
    };
    let tools_dir = match f.tools.clone().or_else(|| {
        let cwd = std::env::current_dir().ok()?;
        crate::runner::find_repo_root(&cwd).map(|r| r.join("catalog/pi/tools"))
    }) {
        Some(dir) => dir,
        None => return usage("vulpine tool index: --tools <dir> (no checkout found from here)"),
    };
    let catalog = f.catalog.clone().or_else(|| {
        let guess = tools_dir.parent()?.join("tool-catalog.json");
        guess.is_file().then_some(guess)
    });
    let opts = WriteOptions {
        tools_dir,
        catalog,
        origin: f.origin.clone().unwrap_or_else(|| "local".into()),
        signer: f.signer.clone().unwrap_or_else(|| "none".into()),
        installed_by: f.installed_by.clone().unwrap_or_else(|| "cli".into()),
        now: now_rfc3339(),
    };
    let previous = read_index(&path).ok().map(|v| v.index);
    // The default was once `bundled`: say what a rewrite without --origin takes away.
    let demoted = previous
        .iter()
        .flat_map(|p| &p.tools)
        .filter(|t| f.origin.is_none() && t.origin != opts.origin)
        .count();
    let built = match build_index(&opts, previous.as_ref()) {
        Ok(built) => built,
        Err(e) => return Outcome::err(2, format!("vulpine tool index: {e}\n")),
    };
    if let Err(e) = write_index(&path, &built.index) {
        return Outcome::err(2, format!("vulpine tool index: {e}\n"));
    }
    let skipped: Vec<Value> = built
        .skipped
        .iter()
        .map(|(folder, rules)| json!({"folder": folder, "rules": rules}))
        .collect();
    let value = json!({
        "schema": "vulpine.tool-index-write.v1",
        "index": path.display().to_string(),
        "origin": opts.origin,
        "registered": built.index.tools.len(),
        "skipped": skipped,
    });
    let stderr = if demoted > 0 {
        format!(
            "vulpine tool index: {demoted} tool(s) had another origin and are now {}; pass --origin bundled (or pack, adopted) to keep it\n",
            opts.origin
        )
    } else {
        String::new()
    };
    Outcome {
        code: u8::from(!built.skipped.is_empty()),
        stdout: render(&value, as_json, || {
            format!(
                "wrote {} ({} tools registered as {}, {} folders skipped)\n",
                path.display(),
                built.index.tools.len(),
                opts.origin,
                built.skipped.len()
            )
        }),
        stderr,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn fixture_index() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tool_index/index.json")
    }

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| (*w).to_string()).collect()
    }

    /// `vulpine tool` alone prints this usage: every verb has a line, and it says which verbs start a program.
    #[test]
    fn the_usage_lists_every_verb_and_says_which_start_a_program() {
        for verb in [
            "list", "why", "describe", "doctor", "adopt", "prune", "index", "check", "run",
            "enable", "disable", "pack", "verify",
        ] {
            let listed = USAGE.lines().any(|l| {
                l.strip_prefix("  ")
                    .and_then(|l| l.split([' ', '|']).find(|w| *w == verb))
                    .is_some()
                    && !l.starts_with("   ")
            });
            assert!(listed, "{verb}:\n{USAGE}");
        }
        assert!(!USAGE.contains("Nothing here runs a tool"));
        assert!(USAGE.contains("adopt starts the program once"), "{USAGE}");
    }

    /// A test PATH: one absolute temp dir holding an executable `vulpine-fake` (never run), a non-executable
    /// `vulpine-notes` and an unrelated program.
    fn fake_path() -> (tempfile::TempDir, OsString) {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        // If anything ever ran it, it would leave this marker beside itself.
        let marker = bin.join("ran");
        let script = format!("#!/bin/sh\ntouch '{}'\n", marker.display());
        for (name, mode) in [
            ("vulpine-fake", 0o755),
            ("vulpine-notes", 0o644),
            ("other", 0o755),
        ] {
            fs::write(bin.join(name), &script).unwrap();
            fs::set_permissions(bin.join(name), fs::Permissions::from_mode(mode)).unwrap();
        }
        let path_var = std::env::join_paths([bin.as_path(), Path::new("relative/bin")]).unwrap();
        (tmp, path_var)
    }

    #[test]
    fn a_vulpine_program_on_path_is_listed_not_runnable_and_absent_from_every_door() {
        let (tmp, path_var) = fake_path();
        let env = Env {
            path_var: Some(path_var),
            tty: false,
            policy: None,
        };
        let out = run(
            &args(&["list", "--index", fixture_index().to_str().unwrap()]),
            &env,
        );
        assert_eq!(out.code, 0, "{}", out.stderr);
        let list: Value = serde_json::from_str(&out.stdout).unwrap();
        assert_eq!(list["schema"], LIST_SCHEMA);
        let found = list["found_on_path"].as_array().unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0]["program"], "vulpine-fake");
        assert_eq!(
            found[0]["note"],
            "found_on_path, not registered, not runnable"
        );
        assert_eq!(
            (found[0]["runnable"].clone(), found[0]["registered"].clone()),
            (json!(false), json!(false))
        );
        let view = read_index(&fixture_index()).unwrap();
        for door in DOORS {
            let tools = view.door_tools(door);
            assert!(
                !tools.iter().any(|t| t.contains("fake")),
                "{door}: {tools:?}"
            );
            let out = run(
                &args(&[
                    "list",
                    "--door",
                    door,
                    "--index",
                    fixture_index().to_str().unwrap(),
                ]),
                &env,
            );
            let list: Value = serde_json::from_str(&out.stdout).unwrap();
            assert!(!list["door_tools"].to_string().contains("fake"), "{door}");
        }
        assert!(!tmp.path().join("bin/ran").exists(), "a PATH find was run");
    }

    #[test]
    fn brain_tools_are_listed_and_invocable_only_at_the_gateway() {
        let env = Env::default();
        let index = fixture_index();
        let at = |door: &str| -> Value {
            let out = run(
                &args(&[
                    "why",
                    "brain_fix",
                    "--json",
                    "--door",
                    door,
                    "--index",
                    index.to_str().unwrap(),
                ]),
                &env,
            );
            serde_json::from_str::<Value>(&out.stdout).unwrap()["tool"]["invocable"].clone()
        };
        assert_eq!(at("gateway"), json!(true));
        for door in ["pi", "cli", "mcp"] {
            assert_eq!(at(door), json!(false), "{door}");
        }
        let out = run(&args(&["list", "--index", index.to_str().unwrap()]), &env);
        assert!(out.stdout.contains("brain_fix"), "text form lists it too");
    }

    #[test]
    fn doctor_names_the_drifted_and_the_missing_and_fails() {
        // A terminal gets the text form; a pipe gets JSON.
        let tty = Env {
            path_var: None,
            tty: true,
            policy: None,
        };
        let out = run(
            &args(&["doctor", "--index", fixture_index().to_str().unwrap()]),
            &tty,
        );
        assert_eq!(out.code, 1);
        assert!(
            out.stdout
                .contains("fix_drift: manifest_sha256_mismatch, sha256_mismatch"),
            "{}",
            out.stdout
        );
        assert!(out
            .stdout
            .contains("fix_gone: manifest_missing, missing_file"));
        let missing = run(
            &args(&["doctor", "--index", "/nonexistent/tool-index.json"]),
            &Env::default(),
        );
        assert_eq!(missing.code, 2);
    }

    #[test]
    fn describe_prints_the_declaration_and_its_price() {
        let env = Env::default();
        let index = fixture_index();
        let out = run(
            &args(&[
                "describe",
                "fix_cli",
                "--json",
                "--index",
                index.to_str().unwrap(),
            ]),
            &env,
        );
        assert_eq!(out.code, 0, "{}", out.stderr);
        let d: Value = serde_json::from_str(&out.stdout).unwrap();
        assert_eq!(d["declaration"]["name"], "fix_cli");
        assert_eq!(
            d["declaration"]["description"],
            "Count the fixture's things (list)"
        );
        assert_eq!(d["price"]["declaration_tokens"], d["price"]["slim_tokens"]);
        let full = run(
            &args(&[
                "describe",
                "fix_cli",
                "--form",
                "full",
                "--json",
                "--index",
                index.to_str().unwrap(),
            ]),
            &env,
        );
        let f: Value = serde_json::from_str(&full.stdout).unwrap();
        assert_eq!(
            f["declaration"]["description"],
            "Count the fixture's things"
        );
        assert_eq!(
            run(
                &args(&["describe", "nope", "--index", index.to_str().unwrap()]),
                &env
            )
            .code,
            1
        );
        assert_eq!(
            run(&args(&["describe", "fix_cli", "--form", "huge"]), &env).code,
            64
        );
    }

    #[test]
    fn the_registration_step_writes_an_index_the_readers_accept() {
        let tmp = tempfile::tempdir().unwrap();
        let at = tmp.path().join("cfg/tool-index.json");
        let tools = fixture_index().parent().unwrap().join("tools");
        let out = run(
            &args(&[
                "index",
                "--write",
                at.to_str().unwrap(),
                "--tools",
                tools.to_str().unwrap(),
                "--origin",
                "local",
            ]),
            &Env::default(),
        );
        assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
        let doctor = run(
            &args(&["doctor", "--index", at.to_str().unwrap()]),
            &Env::default(),
        );
        assert_eq!(doctor.code, 0, "{}", doctor.stdout);
        assert_eq!(run(&args(&["index"]), &Env::default()).code, 64);
    }

    #[test]
    fn list_shows_last_used_calls_30d_and_stale_in_text_and_json() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("tools");
        let make = |name: &str,
                    origin: &str,
                    installed_at: &str,
                    last_used: Option<&str>,
                    calls_30d: Option<u64>| {
            let td = dir.join(name);
            fs::create_dir_all(&td).unwrap();
            let mp = td.join("tool.toml");
            fs::write(
                &mp,
                format!(
                    "schema = \"vulpine.tool.v1\"\nname = \"{name}\"\nversion = \"1.0.0\"\npurpose = \"Tool {name}\"\nlatency_budget_ms = 500\n\n[handler]\nkind = \"pi_extension\"\n\n[actions.list]\nsummary = \"list\"\napproval = \"free\"\n"
                ),
            )
            .unwrap();
            let digest = crate::runner::file_digest(&mp).unwrap();
            crate::tool_index::Provenance {
                name: name.into(),
                version: "1.0.0".into(),
                summary: format!("Tool {name}"),
                kind: "pi_extension".into(),
                manifest: mp.display().to_string(),
                manifest_sha256: digest.clone(),
                origin: origin.into(),
                signer: "none".into(),
                path: mp.display().to_string(),
                sha256: digest,
                installed_at: installed_at.into(),
                installed_by: "cli".into(),
                requires: vec![],
                doors: vec!["gateway".into(), "pi".into(), "cli".into(), "mcp".into()],
                invocable: true,
                last_used: last_used.map(str::to_string),
                calls_30d,
                loadouts: vec![],
            }
        };
        let recent_ts = crate::tool_index::now_rfc3339();
        let idx = crate::tool_index::ToolIndex {
            schema: crate::tool_index::INDEX_SCHEMA.into(),
            written_at: recent_ts.clone(),
            written_by: "test".into(),
            tools: vec![
                make(
                    "active_pack",
                    "pack",
                    "2025-01-01T00:00:00Z",
                    Some(&recent_ts),
                    Some(7),
                ),
                make(
                    "old_local",
                    "local",
                    "2025-01-01T00:00:00Z",
                    Some("2025-02-01T00:00:00Z"),
                    Some(0),
                ),
                make(
                    "bundled_idle",
                    "bundled",
                    "2025-01-01T00:00:00Z",
                    None,
                    Some(0),
                ),
            ],
        };
        let index_path = tmp.path().join("tool-index.json");
        write_index(&index_path, &idx).unwrap();

        let json_out = run(
            &args(&["list", "--json", "--index", index_path.to_str().unwrap()]),
            &Env::default(),
        );
        assert_eq!(json_out.code, 0, "{}", json_out.stderr);
        let doc: Value = serde_json::from_str(&json_out.stdout).unwrap();
        assert_eq!(doc["counts"]["stale"], json!(1));
        let tools = doc["tools"].as_array().unwrap();
        assert_eq!(tools[0]["name"], "active_pack");
        assert_eq!(tools[0]["last_used"], json!(recent_ts));
        assert_eq!(tools[0]["calls_30d"], json!(7));
        assert_eq!(tools[0]["stale"], json!(false));
        assert_eq!(tools[1]["name"], "old_local");
        assert_eq!(tools[1]["last_used"], json!("2025-02-01T00:00:00Z"));
        assert_eq!(tools[1]["calls_30d"], json!(0));
        assert_eq!(tools[1]["stale"], json!(true));
        assert_eq!(tools[2]["name"], "bundled_idle");
        assert_eq!(tools[2]["stale"], json!(false));

        let tty = Env {
            tty: true,
            ..Env::default()
        };
        let text_out = run(
            &args(&["list", "--index", index_path.to_str().unwrap()]),
            &tty,
        );
        assert_eq!(text_out.code, 0, "{}", text_out.stderr);
        assert!(
            text_out.stdout.contains(&recent_ts) && text_out.stdout.contains("calls_30d=7"),
            "{}",
            text_out.stdout
        );
        assert!(
            text_out.stdout.contains("2025-02-01T00:00:00Z") && text_out.stdout.contains("stale"),
            "{}",
            text_out.stdout
        );
    }
}
