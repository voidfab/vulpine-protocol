//! The `vulpine` binary's exit codes and JSON report. Its own test binary, so it never runs beside the
//! kit's fixture tests: spawning `vulpine` from one test thread while another spawns a fixture stalled that
//! fixture's spawn for about 2 s on one Mac (cause not proven; the kit itself spawns from one thread, one call at a
//! time). Every executable is a fixture in the test's temp folder, run by absolute path.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Stdio;

use serde_json::Value;
use vulpine_cli::runner::{file_digest, spawn_serialized};

#[path = "support/isolated.rs"]
mod isolated;

fn vulpine(args: &[&str]) -> (i32, String) {
    let home = tempfile::tempdir().unwrap();
    let mut cmd = isolated::command(isolated::VULPINE, home.path());
    cmd.args(args)
        .env("VULPINE_BUN", "/nonexistent/bun")
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let child = spawn_serialized(|| cmd.spawn()).unwrap();
    let out = child.wait_with_output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

const COUNTER: &str = "#!/bin/sh\nread line\necho '{\"ok\":true,\"data\":{\"count\":2}}'\n";

/// A one-action cli tool whose `list` answers a count, with one golden call that expects it.
fn counter_tool(root: &Path) -> std::path::PathBuf {
    let dir = root.join("count_fixture");
    let exec = dir.join("bin/countctl");
    fs::create_dir_all(exec.parent().unwrap()).unwrap();
    fs::write(&exec, COUNTER).unwrap();
    fs::set_permissions(&exec, fs::Permissions::from_mode(0o755)).unwrap();
    let digest = file_digest(&exec).unwrap();
    let manifest = format!(
        "schema = \"vulpine.tool.v1\"\nname = \"count_fixture\"\nversion = \"1.0.0\"\npurpose = \"Count the fixture's things\"\nlatency_budget_ms = 800\n\n[handler]\nkind = \"cli\"\nexec = \"bin/countctl\"\ntimeout_ms = 2000\nenv = []\ndigest = \"{digest}\"\n\n[actions.list]\nsummary = \"every thing\"\napproval = \"free\"\n"
    );
    fs::write(dir.join("tool.toml"), manifest).unwrap();
    fs::create_dir_all(dir.join("golden")).unwrap();
    fs::write(
        dir.join("golden/list.json"),
        r#"{"call": {"action": "list", "args": {}}, "expect": {"ok": true, "data": {"count": 2}}}"#,
    )
    .unwrap();
    dir
}

#[test]
fn the_binary_answers_its_exit_codes() {
    assert_eq!(vulpine(&[]).0, 64);
    assert_eq!(vulpine(&["tool", "check"]).0, 64);
    assert_eq!(vulpine(&["tool", "check", "x", "--bogus"]).0, 64);
    assert_eq!(vulpine(&["tool", "check", "/nonexistent/tool"]).0, 2);
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/pi-tools/lint-corpus/purpose_long");
    let (code, stdout) = vulpine(&["tool", "check", corpus.to_str().unwrap(), "--json"]);
    assert_eq!(code, 1);
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["schema"], "vulpine.tool-check.v1");
    assert!(report["lint"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l["rule"] == "purpose_long"));

    let tmp = tempfile::tempdir().unwrap();
    let dir = counter_tool(tmp.path());
    let (code, stdout) = vulpine(&["tool", "check", dir.to_str().unwrap(), "--json"]);
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(code, 0, "{report}");
    assert_eq!(report["golden"]["runner"], "cli");
    assert_eq!(
        report["golden"]["ran"],
        "the tool folder's own program, as you and not sandboxed"
    );
    assert!(report["price"]["slim_tokens"].as_u64().unwrap() > 0);
    assert!(
        !stdout.contains(dir.to_str().unwrap()),
        "the report names no path"
    );
}

/// The read verbs answer through the binary, JSON on a pipe, and a fake `vulpine-fake` on the test's
/// own PATH (one absolute temp folder) is listed and never run.
#[test]
fn the_read_verbs_answer_json_on_a_pipe() {
    let tmp = tempfile::tempdir().unwrap();
    let marker = tmp.path().join("ran");
    let fake = tmp.path().join("vulpine-fake");
    fs::write(&fake, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    let index = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tool_index/index.json");
    let mut cmd = isolated::command(isolated::VULPINE, &tmp.path().join("home"));
    cmd.args(["tool", "list", "--index", index.to_str().unwrap()])
        .env("PATH", tmp.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let child = spawn_serialized(|| cmd.spawn()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let list: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(list["found_on_path"][0]["program"], "vulpine-fake");
    assert_eq!(list["found_on_path"][0]["runnable"], false);
    assert!(!marker.exists(), "a PATH find was run");
    assert_eq!(
        vulpine(&["tool", "doctor", "--index", index.to_str().unwrap()]).0,
        1
    );
    let (code, stdout) = vulpine(&[
        "tool",
        "prune",
        "--index",
        index.to_str().unwrap(),
        "--receipts",
        tmp.path().join("no-receipts.jsonl").to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "{stdout}");
    let prune_doc: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(prune_doc["schema"], "vulpine.tool-prune.v1");
    assert_eq!(vulpine(&["tool", "bogus"]).0, 64);
}
