//! `vulpine tool run`: the cli door answers a registered cli tool's call exactly as the
//! kit's runner does (every golden call and generated negative, byte for byte), refuses what the door
//! must not run with a typed reason, and writes the receipt the brain's calls write.
//!
//! Every executable is a fixture in the test's own temp folder, run by absolute path; the tool-index fixture's tools
//! are only hashed, never run. Nothing reaches a network or a real tool.

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use vulpine_cli::check::read_folder;
use vulpine_cli::golden::{generated_negatives, judge, read_goldens};
use vulpine_cli::runner::{bind, file_digest};
use vulpine_cli::tool_index::{build_index, read_index, write_index, WriteOptions};
use vulpine_cli::tool_run::{run_call, run_in, RunOptions};

/// A handler that needs no PATH: `list` answers two plants, `get` an unknown plant, `act` whether HOME leaked (the
/// manifest names only PATH, which the runtime never passes).
const PLANTCTL: &str = r#"#!/bin/sh
read line
case "$line" in
  *'"action":"list"'*) echo '{"ok":true,"data":{"count":2,"plants":["fern","ivy"]}}' ;;
  *'"action":"act"'*) if [ -n "$HOME" ]; then echo '{"ok":true,"data":{"env":"leaked"}}'; else echo '{"ok":true,"data":{"env":"scrubbed"}}'; fi ;;
  *) echo '{"ok":false,"error":{"code":"unknown_plant","hint":"Name a plant from list."}}' ;;
esac
"#;

fn manifest(digest: &str) -> String {
    format!(
        r#"schema = "vulpine.tool.v1"
name = "plant_fixture"
version = "1.0.0"
purpose = "Soil moisture of the fixture plants"
latency_budget_ms = 800

[errors]
codes = ["unknown_plant"]

[receipt]
fields = ["count"]

[handler]
kind = "cli"
exec = "bin/plantctl"
timeout_ms = 2000
env = ["PATH"]
digest = "{digest}"

[actions.list]
summary = "every plant"
approval = "free"

[actions.get]
summary = "one plant"
approval = "free"
args.plant = {{ type = "string", required = true, max = 40 }}

[actions.act]
summary = "water one plant"
ops = ["water"]
approval = "free"
args.seconds = {{ type = "integer", min = 1, max = 60 }}
"#
    )
}

const GOLDENS: [(&str, &str); 4] = [
    (
        "list_ok",
        r#"{"call": {"action": "list", "args": {}}, "expect": {"ok": true, "data": {"count": 2, "plants": ["fern"]}}}"#,
    ),
    (
        "get_unknown",
        r#"{"call": {"action": "get", "args": {"plant": "oak"}}, "expect": {"ok": false, "error": {"code": "unknown_plant"}}}"#,
    ),
    (
        "env_scrubbed",
        r#"{"call": {"action": "act", "args": {"op": "water"}}, "expect": {"ok": true, "data": {"env": "scrubbed"}}}"#,
    ),
    (
        "extra_arg",
        r#"{"call": {"action": "list", "args": {"plant": "fern"}}, "expect": {"ok": false, "error": {"code": "args_invalid"}}}"#,
    ),
];

/// A registered plant tool: its folder under `<tmp>/tools`, and an index over that folder.
struct Registered {
    tmp: tempfile::TempDir,
    dir: PathBuf,
    index: PathBuf,
}

fn registered() -> Registered {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("tools/plant_fixture");
    let exec = dir.join("bin/plantctl");
    fs::create_dir_all(exec.parent().unwrap()).unwrap();
    fs::write(&exec, PLANTCTL).unwrap();
    fs::set_permissions(&exec, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(
        dir.join("tool.toml"),
        manifest(&file_digest(&exec).unwrap()),
    )
    .unwrap();
    fs::create_dir_all(dir.join("golden")).unwrap();
    for (name, body) in GOLDENS {
        fs::write(dir.join("golden").join(format!("{name}.json")), body).unwrap();
    }
    let built = build_index(
        &WriteOptions {
            tools_dir: tmp.path().join("tools"),
            catalog: None,
            origin: "local".into(),
            signer: "none".into(),
            installed_by: "cli".into(),
            now: "2026-11-02T20:00:00Z".into(),
        },
        None,
    )
    .unwrap();
    assert!(built.skipped.is_empty(), "{:?}", built.skipped);
    let index = tmp.path().join("cfg/tool-index.json");
    write_index(&index, &built.index).unwrap();
    Registered { tmp, dir, index }
}

fn opts(index: &Path, spool: Option<PathBuf>, path_var: Option<OsString>) -> RunOptions {
    RunOptions {
        index: index.to_path_buf(),
        receipts: spool,
        path_var,
        policy: None,
    }
}

#[test]
fn the_kits_golden_calls_pass_through_run_byte_for_byte() {
    let r = registered();
    let m = read_folder(&r.dir, Some("plant_fixture"))
        .unwrap()
        .manifest
        .unwrap();
    let kit = bind(&m, &r.dir).unwrap();
    let mut cases = read_goldens(&r.dir).unwrap();
    cases.extend(generated_negatives(&m));
    assert!(cases.len() >= 8, "{} cases", cases.len());
    let view = read_index(&r.index).unwrap();
    let o = opts(&r.index, None, None);
    for case in &cases {
        let through_kit = kit.call("golden", &case.action, &case.args).envelope;
        let through_run = run_in(&view, &o, "plant_fixture", &case.action, &case.args);
        assert_eq!(
            serde_json::to_string(&through_run.envelope).unwrap(),
            serde_json::to_string(&through_kit).unwrap(),
            "{}",
            case.name
        );
        assert_eq!(
            judge(&case.expect, &through_run.envelope),
            None,
            "{}",
            case.name
        );
        assert_eq!(through_run.refusal, None, "{}", case.name);
        let printed = through_run.printed();
        assert_eq!(printed["receipt"]["tool"], "plant_fixture", "{}", case.name);
    }
}

#[test]
fn a_call_writes_the_receipt_the_brains_calls_write() {
    let r = registered();
    let spool = r.tmp.path().join("state/tool-receipts.jsonl");
    let o = opts(&r.index, Some(spool.clone()), None);
    let ok = run_call(&o, "plant_fixture", "list", &json!({})).unwrap();
    assert_eq!(ok.exit_code(), 0);
    let failed = run_call(&o, "plant_fixture", "get", &json!({"plant": "oak"})).unwrap();
    assert_eq!(failed.exit_code(), 1);
    let rows: Vec<Value> = fs::read_to_string(&spool)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(rows.len(), 2);
    let first = &rows[0];
    assert_eq!(
        (
            &first["schema"],
            &first["tool"],
            &first["action"],
            &first["ok"]
        ),
        (
            &json!(1),
            &json!("plant_fixture"),
            &json!("list"),
            &json!(true)
        )
    );
    assert_eq!(first["fields"]["count"], 2);
    assert_eq!(first["fields"]["origin"], "cli");
    assert_eq!(first["fields"]["cli_path"], "ok");
    assert_eq!(first["fields"]["cli_exit_code"], 0);
    assert!(first.get("code").is_none());
    assert_eq!(rows[1]["code"], "UNKNOWN_PLANT");
    assert_eq!(rows[1]["fields"]["cli_path"], "tool_error");
    assert_eq!(serde_json::to_value(ok.receipt.unwrap()).unwrap(), rows[0]);
}

fn fixture_index() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tool_index/index.json")
}

#[test]
fn the_door_refuses_what_it_must_not_run_with_a_typed_reason() {
    let tmp = tempfile::tempdir().unwrap();
    let bin = tmp.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let marker = bin.join("ran");
    fs::write(
        bin.join("vulpine-fake"),
        format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
    )
    .unwrap();
    fs::set_permissions(bin.join("vulpine-fake"), fs::Permissions::from_mode(0o755)).unwrap();
    let spool = tmp.path().join("tool-receipts.jsonl");
    let o = opts(
        &fixture_index(),
        Some(spool.clone()),
        Some(bin.into_os_string()),
    );
    let refused = |name: &str| {
        let a = run_call(&o, name, "list", &json!({})).unwrap();
        assert_eq!(a.envelope["ok"], false, "{name}");
        assert_eq!(a.exit_code(), 1, "{name}");
        let hint = a.envelope["error"]["hint"].as_str().unwrap_or_default();
        assert!(!hint.is_empty() && !hint.contains('/'), "{name}: {hint}");
        (
            a.envelope["error"]["code"].as_str().unwrap().to_string(),
            a.refusal.clone().unwrap_or_default(),
        )
    };
    let want = [
        ("brain_fix", "refused", "requires_gateway"),
        ("fix_drift", "unavailable", "manifest_sha256_mismatch"),
        ("fix_gone", "unavailable", "manifest_missing"),
        ("fix_ok", "refused", "handler_unsupported"),
        ("vulpine-fake", "refused", "found_on_path"),
        ("fake", "refused", "found_on_path"),
        ("nope", "refused", "not_registered"),
    ];
    for (name, code, reason) in want {
        assert_eq!(
            refused(name),
            (code.to_string(), reason.to_string()),
            "{name}"
        );
    }
    assert!(!marker.exists(), "a PATH find was run");
    // A receipt for each registered tool the door refused; none for a name it does not know.
    let tools: Vec<String> = fs::read_to_string(&spool)
        .unwrap()
        .lines()
        .map(|l| {
            serde_json::from_str::<Value>(l).unwrap()["tool"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(tools, ["brain_fix", "fix_drift", "fix_gone", "fix_ok"]);
}

#[test]
fn a_rebuilt_executable_is_unavailable_until_it_is_registered_again() {
    let r = registered();
    let exec = r.dir.join("bin/plantctl");
    fs::write(&exec, format!("{PLANTCTL}\n# rebuilt\n")).unwrap();
    let a = run_call(
        &opts(&r.index, None, None),
        "plant_fixture",
        "list",
        &json!({}),
    )
    .unwrap();
    assert_eq!(a.envelope["error"]["code"], "unavailable");
    assert_eq!(a.refusal.as_deref(), Some("sha256_mismatch"));
}

// ---------------------------------------------------------------------------------------------------------------
// The tools policy, over the shared fixture.
// ---------------------------------------------------------------------------------------------------------------

fn policy_fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tool_policy/tools.toml")
}

#[test]
fn a_tool_disabled_in_the_policy_is_refused_by_run() {
    let o = RunOptions {
        policy: Some(policy_fixture()),
        ..opts(&fixture_index(), None, None)
    };
    let a = run_call(&o, "fix_cli", "list", &json!({})).unwrap();
    assert_eq!(a.envelope["error"]["code"], "refused");
    assert_eq!(a.refusal.as_deref(), Some("tool_disabled"));
    assert_eq!(a.receipt.as_ref().unwrap().code.as_deref(), Some("REFUSED"));
    // The index's own refusals still come first; the policy narrows what is left and never widens.
    let brain = run_call(&o, "brain_fix", "list", &json!({})).unwrap();
    assert_eq!(brain.refusal.as_deref(), Some("requires_gateway"));
}

#[test]
fn the_policy_narrows_by_origin_and_an_unreadable_one_refuses_every_call() {
    let r = registered();
    let policy = r.tmp.path().join("cfg/tools.toml");
    let o = RunOptions {
        policy: Some(policy.clone()),
        ..opts(&r.index, None, None)
    };
    // No file: today's behaviour.
    assert_eq!(
        run_call(&o, "plant_fixture", "list", &json!({}))
            .unwrap()
            .exit_code(),
        0
    );
    // A file with the default origins refuses a local tool until it is opted in.
    fs::write(&policy, "schema = \"vulpine.tools-policy.v1\"\n").unwrap();
    let a = run_call(&o, "plant_fixture", "list", &json!({})).unwrap();
    assert_eq!(a.refusal.as_deref(), Some("origin_not_allowed"));
    vulpine_cli::tool_policy::set_enabled(&policy, "plant_fixture", true).unwrap();
    assert_eq!(
        run_call(&o, "plant_fixture", "list", &json!({}))
            .unwrap()
            .exit_code(),
        0
    );
    vulpine_cli::tool_policy::set_enabled(&policy, "plant_fixture", false).unwrap();
    let a = run_call(&o, "plant_fixture", "list", &json!({})).unwrap();
    assert_eq!(a.refusal.as_deref(), Some("tool_disabled"));
    fs::write(&policy, "path_discovery = \"run\"\n").unwrap();
    let a = run_call(&o, "plant_fixture", "list", &json!({})).unwrap();
    assert_eq!(a.refusal.as_deref(), Some("policy_unreadable"));
}

#[test]
fn path_discovery_off_names_no_path_find() {
    let tmp = tempfile::tempdir().unwrap();
    let bin = tmp.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join("vulpine-fake"), "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(bin.join("vulpine-fake"), fs::Permissions::from_mode(0o755)).unwrap();
    let policy = tmp.path().join("tools.toml");
    fs::write(&policy, "path_discovery = \"off\"\n").unwrap();
    let o = RunOptions {
        policy: Some(policy.clone()),
        ..opts(&fixture_index(), None, Some(bin.clone().into_os_string()))
    };
    let a = run_call(&o, "vulpine-fake", "list", &json!({})).unwrap();
    assert_eq!(a.refusal.as_deref(), Some("not_registered"));
    let env = vulpine_cli::tool_verbs::Env {
        path_var: Some(bin.into_os_string()),
        tty: false,
        policy: Some(policy),
    };
    let index = fixture_index();
    let words: Vec<String> = ["list", "--index", index.to_str().unwrap()]
        .iter()
        .map(|w| (*w).to_string())
        .collect();
    let out = vulpine_cli::tool_verbs::run(&words, &env);
    let list: Value = serde_json::from_str(&out.stdout).unwrap();
    assert_eq!(list["path_discovery"], "off");
    assert_eq!(list["found_on_path"], json!([]));
}

#[test]
fn enable_and_disable_write_the_policy_file() {
    let tmp = tempfile::tempdir().unwrap();
    let policy = tmp.path().join("cfg/tools.toml");
    let env = vulpine_cli::tool_verbs::Env {
        policy: Some(policy.clone()),
        ..Default::default()
    };
    let verb =
        |v: &str, name: &str| vulpine_cli::tool_policy::policy_verb(v, &[name.to_string()], &env);
    let off = verb("disable", "fix_cli");
    assert_eq!(off.code, 0, "{}", off.stderr);
    let written: Value = serde_json::from_str(&off.stdout).unwrap();
    assert_eq!(written["state"]["disabled"], json!(["fix_cli"]));
    let on = verb("enable", "fix_cli");
    let written: Value = serde_json::from_str(&on.stdout).unwrap();
    assert_eq!(written["state"]["enabled"], json!(["fix_cli"]));
    assert_eq!(written["state"]["disabled"], json!([]));
    assert_eq!(verb("disable", "Not A Name").code, 1);
    assert_eq!(
        vulpine_cli::tool_policy::policy_verb("disable", &[], &env).code,
        64
    );
}
