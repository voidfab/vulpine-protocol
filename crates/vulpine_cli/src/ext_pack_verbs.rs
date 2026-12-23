//! `vulpine pack check` and `vulpine pack build` (docs/contracts/extension-pack.v1.md): the
//! offline half of the extension-pack verbs, over the `extension_pack` crate's one validator. The gateway-backed verbs
//! (`list`, `plan`, `install`, …) are in `ext_pack_gateway.rs`, through the admin socket. JSON when stdout is not
//! a terminal or `--json` is given, as every `vulpine tool` verb. Exit codes: 0 ok, 1 refused, 2 I/O, 64 usage.

use std::path::{Path, PathBuf};

use extension_pack::record::{bundled_ids_from_repo, check_loaded, find_repo, load, LoadError};
use extension_pack::{build, BuildError, BuildOptions, Facts, Mode, Report};
use serde_json::{json, Value};

use crate::ext_pack_gateway as gateway;
use crate::tool_verbs::Outcome;

pub const USAGE: &str = "usage: vulpine pack check <dir|extension-pack.toml|extension-pack.json> [--catalog <repo>] [--json]
       vulpine pack build <dir> [--out <folder>] [--url-base <url>] [--catalog <repo>] [--json]

  check validates an extension pack (vulpine.extension-pack.v1) offline with the validator the
  gateway runs at install: the manifest's fields, contract ranges against what this build speaks,
  the closed step set, the trust rules (audio_in local only, consented voices, no pi extension in
  a local pack, no bundled id reused), and every inline file's sha256 and size. It lists the
  components this build installs as held, and why.
  build fills every hash it can compute, checks the result as a record and writes a self-contained
  folder (default <dir>/dist): extension-pack.json, each inline file and each archive present. The
  same source gives the same bytes. It prints the packs[] entry CI signs into the tools index.
  The bundled catalog comes from --catalog, else VULPINE_REPO, else the checkout holding <dir>. Without
  one, no bundled id is known here and a reused id passes; the gateway still refuses it at install.
  Exit codes: 0 ok, 1 refused, 2 I/O, 64 usage.";

/// What the verbs read from the process.
pub struct PackEnv {
    pub tty: bool,
    pub repo: Option<PathBuf>,
    /// The Admin socket's folder for the gateway-backed verbs; `None` is the default (`<state>/admin`).
    pub admin_dir: Option<PathBuf>,
}

fn usage(message: &str) -> Outcome {
    Outcome {
        code: 64,
        stdout: String::new(),
        stderr: format!("{message}\n{USAGE}\n"),
    }
}

fn printed(code: u8, json: bool, value: &Value, text: String) -> Outcome {
    Outcome {
        code,
        stdout: if json { format!("{value}\n") } else { text },
        stderr: String::new(),
    }
}

fn facts(catalog: Option<PathBuf>, env: &PackEnv, target: &Path) -> Facts {
    let repo = catalog.or_else(|| env.repo.clone()).or_else(|| {
        find_repo(if target.is_dir() {
            target
        } else {
            target.parent().unwrap_or(target)
        })
    });
    match repo.and_then(|r| bundled_ids_from_repo(&r)) {
        Some(ids) => Facts::with_bundled(ids),
        None => Facts::default(),
    }
}

fn report_text(head: &str, report: &Report) -> String {
    let mut out = format!("{head}\n");
    for r in &report.refusals {
        out.push_str(&format!("  refused  {r}\n"));
    }
    for h in &report.held {
        out.push_str(&format!("  held     {h}\n"));
    }
    for n in &report.notes {
        out.push_str(&format!("  note     {n}\n"));
    }
    out
}

fn report_json(verb: &str, ok: bool, report: &Report) -> Value {
    json!({
        "schema": format!("vulpine.extension-pack-{verb}.v1"),
        "ok": ok,
        "refusals": report.refusals,
        "held": report.held,
        "notes": report.notes,
    })
}

/// A gateway-backed verb over the real admin socket (`--admin-dir` or the default folder).
fn gateway_verb(verb: &str, rest: &[String], env: &PackEnv) -> Outcome {
    let flag = rest
        .iter()
        .take_while(|a| *a != "--")
        .position(|a| a == "--admin-dir")
        .and_then(|at| rest.get(at + 1))
        .map(PathBuf::from);
    if flag
        .as_deref()
        .is_some_and(|dir| !crate::safe_io::safe_dir_arg(dir))
    {
        return usage("vulpine pack: --admin-dir contains control characters");
    }
    let admin_dir = flag.or_else(|| env.admin_dir.clone()).or_else(|| {
        admin_markers::socket::default_admin_socket_path()
            .parent()
            .map(Path::to_path_buf)
    });
    let Some(admin_dir) = admin_dir else {
        return Outcome {
            code: 2,
            stdout: String::new(),
            stderr: format!("vulpine pack {verb}: no Admin socket folder\n"),
        };
    };
    let genv = gateway::GatewayEnv {
        tty: env.tty,
        admin_dir: admin_dir.clone(),
        poll: std::time::Duration::from_millis(500),
    };
    gateway::run(verb, rest, &genv, &gateway::SocketLink { admin_dir })
}

/// Run a pack verb (`argv` after `pack`): `check` and `build` offline, the rest through the gateway.
pub fn run(argv: &[String], env: &PackEnv) -> Outcome {
    let Some((verb, rest)) = argv.split_first() else {
        return usage(&format!(
            "vulpine pack: name a verb (check, build, {})",
            gateway::VERBS.join(", ")
        ));
    };
    if gateway::VERBS.contains(&verb.as_str()) {
        return gateway_verb(verb, rest, env);
    }
    if verb != "check" && verb != "build" {
        return usage(&format!(
            "vulpine pack {verb}: the verbs are check, build, {}",
            gateway::VERBS.join(", ")
        ));
    }
    let mut positional = Vec::new();
    let mut flags: Vec<(String, String)> = Vec::new();
    let mut json = !env.tty;
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--json" => json = true,
            // Everything after it is a path, never a flag.
            "--" => positional.extend(it.by_ref().map(PathBuf::from)),
            flag if flag.starts_with("--") => match it.next() {
                Some(value) => flags.push((flag.to_string(), value.clone())),
                None => return usage(&format!("{flag} needs a value")),
            },
            flag if flag.starts_with('-') => return usage(&format!("unknown flag {flag}")),
            path => positional.push(PathBuf::from(path)),
        }
    }
    let allowed: &[&str] = if verb == "build" {
        &["--out", "--url-base", "--catalog"]
    } else {
        &["--catalog"]
    };
    if let Some((k, _)) = flags.iter().find(|(k, _)| !allowed.contains(&k.as_str())) {
        return usage(&format!("vulpine pack {verb}: unknown flag {k}"));
    }
    let get = |name: &str| {
        flags
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| PathBuf::from(v))
    };
    let [target] = positional.as_slice() else {
        return usage(&format!("vulpine pack {verb}: name one pack folder"));
    };
    let facts = facts(get("--catalog"), env, target);
    if verb == "check" {
        return check_verb(target, &facts, json);
    }
    let opts = BuildOptions {
        out_dir: get("--out"),
        url_base: flags
            .iter()
            .find(|(k, _)| k == "--url-base")
            .map(|(_, v)| v.clone()),
    };
    match build(target, &facts, &opts) {
        Ok(built) => {
            let mut text = format!(
                "{} {}: built ({} bytes) into {}\n  {}\n",
                built.record.id,
                built.record.version,
                built.record_bytes.len(),
                built.out_dir.display(),
                built.sha256
            );
            for p in &built.pending {
                text.push_str(&format!("  pending  {p}\n"));
            }
            for h in &built.report.held {
                text.push_str(&format!("  held     {h}\n"));
            }
            printed(0, json, &built.to_json(), text)
        }
        Err(BuildError::Refused(report)) => printed(
            1,
            json,
            &report_json("build", false, &report),
            report_text("build refused", &report),
        ),
        Err(BuildError::Parse(e)) => printed(
            1,
            json,
            &json!({"schema": "vulpine.extension-pack-build.v1", "ok": false, "refusals": [{"reason": "parse", "subject": e}]}),
            format!("build refused: the manifest does not parse: {e}\n"),
        ),
        Err(BuildError::Io(e)) => Outcome {
            code: 2,
            stdout: String::new(),
            stderr: format!("vulpine pack build: {e}\n"),
        },
    }
}

fn check_verb(target: &Path, facts: &Facts, json: bool) -> Outcome {
    let loaded = match load(target) {
        Ok(l) => l,
        Err(LoadError::Io(e)) => {
            return Outcome {
                code: 2,
                stdout: String::new(),
                stderr: format!("vulpine pack check: {e}\n"),
            }
        }
        Err(LoadError::Parse(e)) => {
            return printed(
                1,
                json,
                &json!({"schema": "vulpine.extension-pack-check.v1", "ok": false, "refusals": [{"reason": "parse", "subject": e}]}),
                format!("refused: the manifest does not parse: {e}\n"),
            )
        }
    };
    let report = check_loaded(&loaded, facts);
    let what = if loaded.mode == Mode::Record {
        "record"
    } else {
        "source"
    };
    let head = format!(
        "{} {} ({what}): {}",
        loaded.pack.id,
        loaded.pack.version,
        if report.ok() { "ok" } else { "refused" }
    );
    let mut value = report_json("check", report.ok(), &report);
    value["id"] = json!(loaded.pack.id);
    value["version"] = json!(loaded.pack.version);
    value["mode"] = json!(what);
    printed(
        u8::from(!report.ok()),
        json,
        &value,
        report_text(&head, &report),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACK: &str = r#"schema = "vulpine.extension-pack.v1"
id = "plant-skills"
version = "1.0.0"
title = "Plant skills"
summary = "One skill."
category = "skills"
publisher = "local"
license = "MIT"
min_gateway = "0.1.0"
targets = ["gateway"]
[contracts]
"skill" = ">= 1.0, < 2"
[permissions]
approval = "confirm_before_write"
model_load = "ask"
[steps]
install = ["verify", "stage", "register_disabled"]
[[component]]
id = "water-the-plants"
kind = "skill"
contract = "skill >= 1.0, < 2"
carrier = "inline"
files = { "SKILL.md" = "pending:ci" }
"#;

    fn env() -> PackEnv {
        PackEnv {
            tty: false,
            repo: None,
            admin_dir: None,
        }
    }

    fn folder(root: &Path, pack: &str) -> PathBuf {
        let dir = root.join("plant-skills");
        std::fs::create_dir_all(dir.join("water-the-plants")).unwrap();
        std::fs::write(dir.join("extension-pack.toml"), pack).unwrap();
        std::fs::write(dir.join("water-the-plants/SKILL.md"), "# water\n").unwrap();
        dir
    }

    fn argv(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| (*w).to_string()).collect()
    }

    #[test]
    fn check_then_build_then_check_the_record() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = folder(tmp.path(), PACK);
        let d = dir.to_str().unwrap();
        let out = run(&argv(&["check", d]), &env());
        assert_eq!(out.code, 0, "{}", out.stdout);
        let v: Value = serde_json::from_str(&out.stdout).unwrap();
        assert_eq!(v["mode"], "source");
        let dist = tmp.path().join("dist");
        let out = run(
            &argv(&["build", d, "--out", dist.to_str().unwrap()]),
            &env(),
        );
        assert_eq!(out.code, 0, "{}", out.stdout);
        let v: Value = serde_json::from_str(&out.stdout).unwrap();
        assert_eq!(
            v["index_entry"]["url"],
            "plant-skills/1.0.0/extension-pack.json"
        );
        let out = run(&argv(&["check", dist.to_str().unwrap()]), &env());
        assert_eq!(out.code, 0, "{}", out.stdout);
        let v: Value = serde_json::from_str(&out.stdout).unwrap();
        assert_eq!(v["mode"], "record");
    }

    #[test]
    fn a_refusal_exits_one_with_its_reason() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = folder(
            tmp.path(),
            &PACK.replace(
                "\"register_disabled\"]",
                "\"register_disabled\", \"run_script\"]",
            ),
        );
        let out = run(&argv(&["check", dir.to_str().unwrap()]), &env());
        assert_eq!(out.code, 1);
        let v: Value = serde_json::from_str(&out.stdout).unwrap();
        assert_eq!(v["refusals"][0]["reason"], "step_not_allowed");
        assert_eq!(v["refusals"][0]["subject"], "install:run_script");
    }

    #[test]
    fn the_tools_index_lists_packs_as_a_minor_revision() {
        use crate::pack::{ToolsIndex, INDEX_SCHEMA};
        let tmp = tempfile::tempdir().unwrap();
        let dir = folder(tmp.path(), &PACK.replace("\"local\"", "\"first_party\""));
        let dist = tmp.path().join("dist");
        let out = run(
            &argv(&[
                "build",
                dir.to_str().unwrap(),
                "--out",
                dist.to_str().unwrap(),
            ]),
            &env(),
        );
        assert_eq!(out.code, 0, "{}", out.stdout);
        let entry = serde_json::from_str::<Value>(&out.stdout).unwrap()["index_entry"].clone();
        let doc = |packs: Vec<Value>| {
            serde_json::to_vec(
                &json!({"schema": INDEX_SCHEMA, "generated_at": "x", "channel": "stable",
                "tools": [], "packs": packs}),
            )
            .unwrap()
        };
        let index = ToolsIndex::decode(&doc(vec![entry.clone()])).unwrap();
        assert_eq!(index.packs[0].id, "plant-skills");
        assert!(ToolsIndex::decode(&doc(vec![entry.clone(), entry.clone()])).is_err());
        let mut local = entry;
        local["publisher"] = json!("local");
        assert!(ToolsIndex::decode(&doc(vec![local])).is_err());
        // An index without the array still reads (the revision is additive).
        let old =
            json!({"schema": INDEX_SCHEMA, "generated_at": "x", "channel": "stable", "tools": []});
        assert!(ToolsIndex::decode(&serde_json::to_vec(&old).unwrap())
            .unwrap()
            .packs
            .is_empty());
    }

    #[test]
    fn usage_and_io_have_their_codes() {
        assert_eq!(run(&argv(&[]), &env()).code, 64);
        assert_eq!(run(&argv(&["frobnicate", "x"]), &env()).code, 64);
        assert_eq!(run(&argv(&["install"]), &env()).code, 64);
        assert_eq!(run(&argv(&["check", "x", "--out", "y"]), &env()).code, 64);
        let tmp = tempfile::tempdir().unwrap();
        let missing = tmp.path().join("nope");
        assert_eq!(
            run(&argv(&["check", missing.to_str().unwrap()]), &env()).code,
            2
        );
    }
}
