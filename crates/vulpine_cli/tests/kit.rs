//! The kit's own tests over fixture folders: the lint corpus (a clean manifest passes, one
//! folder per rule trips that rule), the price pinned to the TypeScript side, a cli tool's golden calls (a case
//! whose expected data differs fails), a pi_extension tool through a fake bun, and `--against`.
//!
//! Every executable is a fixture written into the test's own temp folder and run by absolute path; nothing reaches
//! a network, a real bun or a real tool.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde_json::Value;
use vulpine_cli::bump::Bump;
use vulpine_cli::check::{check, read_folder, CheckOptions};
use vulpine_cli::manifest::Severity;
use vulpine_cli::price::price;
use vulpine_cli::runner::{bind, file_digest};

/// The crate's copies of the lint corpus and of three of vulpine's tool folders.
fn tools() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pi-tools")
}

fn opts() -> CheckOptions {
    CheckOptions {
        bun: PathBuf::from("/nonexistent/bun"),
        ..CheckOptions::default()
    }
}

#[test]
fn every_lint_corpus_folder_trips_its_rule_and_clean_passes() {
    let corpus = tools().join("lint-corpus");
    let mut folders: Vec<PathBuf> = fs::read_dir(&corpus)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
        .collect();
    folders.sort();
    assert!(
        folders.len() >= 25,
        "the corpus has {} folders",
        folders.len()
    );
    for dir in folders {
        let folder = dir.file_name().unwrap().to_string_lossy().into_owned();
        let expect: Value =
            serde_json::from_str(&fs::read_to_string(dir.join("expect.json")).unwrap()).unwrap();
        let verdict = read_folder(&dir, Some(&folder)).unwrap();
        let errors: Vec<&str> = verdict.errors().map(|l| l.rule).collect();
        if let Some(warning) = expect["warning"].as_str() {
            assert!(
                verdict
                    .lint
                    .iter()
                    .any(|l| l.severity == Severity::Warning && l.rule == warning),
                "{folder}: expected the warning {warning}"
            );
        }
        match expect["rule"].as_str() {
            None => assert!(
                errors.is_empty() && verdict.manifest.is_some(),
                "{folder}: {errors:?}"
            ),
            Some(rule) => assert!(
                errors.contains(&rule),
                "{folder}: expected {rule}, got {errors:?}"
            ),
        }
    }
}

#[test]
fn the_repo_manifests_pass_the_lint() {
    for name in ["pi_tool_search", "pi_calendar_today"] {
        let verdict = read_folder(&tools().join(name), Some(name)).unwrap();
        assert!(
            verdict.lint.iter().all(|l| l.severity != Severity::Error),
            "{name}: {:?}",
            verdict.lint
        );
    }
}

/// The TypeScript side's numbers for the same manifests, from `manifestLine`, `toolBody(name, line,
/// manifestParameters(m))` over 4.7 and the guide over 4.2.
#[test]
fn the_price_matches_the_typescript_side() {
    let cases = [
        (
            "pi_tool_search",
            "Find and load a tool not loaded yet, or read a tool's guide (get, search)",
            129,
            0,
        ),
        (
            "pi_calendar_today",
            "The operator's own calendar: today, tomorrow or the next seven days (get)",
            80,
            136,
        ),
        (
            "lint-corpus/clean",
            "Soil moisture of the house plants (list, get, act)",
            103,
            0,
        ),
    ];
    for (folder, line, slim, guide) in cases {
        let dir = tools().join(folder);
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        let manifest = read_folder(&dir, Some(&name)).unwrap().manifest.unwrap();
        let p = price(&manifest);
        assert_eq!(
            (p.line.as_str(), p.slim_tokens, p.guide_tokens),
            (line, slim, guide),
            "{folder}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// A cli tool, built in a temp folder.
// ---------------------------------------------------------------------------------------------------------------

/// A shell handler that needs no PATH: `list` answers two plants, `get` an unknown plant, and `act` reports whether
/// HOME leaked into its env.
const PLANTCTL: &str = r#"#!/bin/sh
read line
case "$line" in
  *'"action":"list"'*) echo '{"ok":true,"data":{"count":2,"plants":["fern","ivy"]}}' ;;
  *'"action":"act"'*) if [ -n "$HOME" ]; then echo '{"ok":true,"data":{"home":"set"}}'; else echo '{"ok":true,"data":{"home":"unset"}}'; fi ;;
  *'"action":"search"'*) echo 'not json' ;;
  *'"action":"delete"'*) echo '{"ok":false}' ;;
  *'"action":"update"'*) echo '{"ok":false,"error":{"code":"unknown_plant"}}' ;;
  *'"action":"watch"'*) case "$line" in *'"deadline_ms":2000'*) d=rel ;; *) d=other ;; esac
    if [ -f tool.toml ]; then w=folder; else w=elsewhere; fi
    echo "{\"ok\":true,\"data\":{\"cwd\":\"$w\",\"deadline\":\"$d\"}}" ;;
  *) echo '{"ok":false,"error":{"code":"unknown_plant","hint":"Name a plant from list."}}' ;;
esac
"#;

const SLEEPER: &str = "#!/bin/sh\nread line\nwhile :; do :; done\n";
/// A sleeper whose grandchild holds stdout open: only a process-group kill ends the call at the timeout.
const FORKER: &str = "#!/bin/sh\nread line\n/bin/sleep 30 &\nwhile :; do :; done\n";

fn manifest_toml(digest: &str, extra: &str) -> String {
    format!(
        r#"schema = "vulpine.tool.v1"
name = "plant_fixture"
version = "1.1.0"
purpose = "Soil moisture of the fixture plants"
latency_budget_ms = 800

[errors]
codes = ["unknown_plant"]

[handler]
kind = "cli"
exec = "bin/plantctl"
timeout_ms = 2000
env = []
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
{extra}"#
    )
}

struct Fixture {
    _tmp: tempfile::TempDir,
    dir: PathBuf,
}

fn write_exec(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn cli_fixture(script: &str, extra: &str, goldens: &[(&str, &str)]) -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("plant_fixture");
    let exec = dir.join("bin/plantctl");
    write_exec(&exec, script);
    let digest = file_digest(&exec).unwrap();
    fs::write(dir.join("tool.toml"), manifest_toml(&digest, extra)).unwrap();
    fs::create_dir_all(dir.join("golden")).unwrap();
    for (name, body) in goldens {
        fs::write(dir.join("golden").join(format!("{name}.json")), body).unwrap();
    }
    Fixture { _tmp: tmp, dir }
}

const LIST_OK: &str = r#"{"call": {"action": "list", "args": {}}, "expect": {"ok": true, "data": {"count": 2, "plants": ["fern"]}}}"#;
const LIST_WRONG: &str =
    r#"{"call": {"action": "list", "args": {}}, "expect": {"ok": true, "data": {"count": 3}}}"#;
const GET_UNKNOWN: &str = r#"{"call": {"action": "get", "args": {"plant": "oak"}}, "expect": {"ok": false, "error": {"code": "unknown_plant"}}}"#;
const ENV_SCRUBBED: &str = r#"{"call": {"action": "act", "args": {"op": "water"}}, "expect": {"ok": true, "data": {"home": "unset"}}}"#;

#[test]
fn a_cli_tool_passes_its_goldens_and_the_generated_negatives() {
    let f = cli_fixture(
        PLANTCTL,
        "",
        &[
            ("list_ok", LIST_OK),
            ("get_unknown", GET_UNKNOWN),
            ("env_scrubbed", ENV_SCRUBBED),
        ],
    );
    let report = check(&f.dir, &opts()).unwrap();
    assert!(report.ok(), "{}", report.to_text());
    assert_eq!(report.golden.runner, Some("cli"));
    let names: Vec<&str> = report
        .golden
        .verdicts
        .iter()
        .map(|v| v.name.as_str())
        .collect();
    for want in [
        "negative_unknown_action",
        "negative_missing_get_plant",
        "negative_oversized_get_plant",
        "negative_missing_act_op",
        "negative_oversized_act_seconds",
    ] {
        assert!(names.contains(&want), "{want} missing from {names:?}");
    }
    assert!(report.golden.verdicts.iter().all(|v| v.ms >= 0.0));
}

#[test]
fn a_golden_call_whose_expected_data_differs_fails() {
    let f = cli_fixture(PLANTCTL, "", &[("list_wrong", LIST_WRONG)]);
    let report = check(&f.dir, &opts()).unwrap();
    assert!(!report.ok());
    let v = report
        .golden
        .verdicts
        .iter()
        .find(|v| v.name == "list_wrong")
        .unwrap();
    assert_eq!(
        v.why.as_deref(),
        Some("data does not contain the expected subset")
    );
}

#[test]
fn bytes_that_are_not_json_answer_handler_failed() {
    let goldens = [(
        "search",
        r#"{"call": {"action": "search", "args": {}}, "expect": {"ok": false, "error": {"code": "handler_failed"}}}"#,
    )];
    let extra = "\n[actions.search]\nsummary = \"find\"\napproval = \"free\"\n";
    let f = cli_fixture(PLANTCTL, extra, &goldens);
    let report = check(&f.dir, &opts()).unwrap();
    assert!(report.ok(), "{}", report.to_text());
}

#[test]
fn a_sleeper_hits_the_timeout() {
    let goldens = [(
        "list",
        r#"{"call": {"action": "list", "args": {}}, "expect": {"ok": false, "error": {"code": "handler_failed"}}}"#,
    )];
    let f = cli_fixture(SLEEPER, "", &goldens);
    let toml = fs::read_to_string(f.dir.join("tool.toml"))
        .unwrap()
        .replace("timeout_ms = 2000", "timeout_ms = 150");
    fs::write(f.dir.join("tool.toml"), toml).unwrap();
    let report = check(&f.dir, &opts()).unwrap();
    let v = report
        .golden
        .verdicts
        .iter()
        .find(|v| v.name == "list")
        .unwrap();
    assert!(v.pass, "{}", report.to_text());
    assert!(v.ms >= 150.0 && v.ms < 5_000.0, "{} ms", v.ms);
}

#[test]
fn an_undeclared_error_code_answers_handler_failed() {
    let goldens = [(
        "get",
        r#"{"call": {"action": "get", "args": {"plant": "oak"}}, "expect": {"ok": false, "error": {"code": "handler_failed"}}}"#,
    )];
    let f = cli_fixture(PLANTCTL, "", &goldens);
    let toml = fs::read_to_string(f.dir.join("tool.toml"))
        .unwrap()
        .replace("codes = [\"unknown_plant\"]", "codes = []");
    fs::write(f.dir.join("tool.toml"), toml).unwrap();
    let report = check(&f.dir, &opts()).unwrap();
    assert!(report.ok(), "{}", report.to_text());
}

#[test]
fn a_failure_without_an_error_object_answers_handler_failed_and_is_graded_down() {
    let goldens = [(
        "delete",
        r#"{"call": {"action": "delete", "args": {}}, "expect": {"ok": false, "error": {"code": "handler_failed"}}}"#,
    )];
    let extra = "\n[actions.delete]\nsummary = \"forget\"\napproval = \"free\"\n";
    let f = cli_fixture(PLANTCTL, extra, &goldens);
    let report = check(&f.dir, &opts()).unwrap();
    let v = report
        .golden
        .verdicts
        .iter()
        .find(|v| v.name == "delete")
        .unwrap();
    assert_eq!(
        v.why.as_deref(),
        Some("a failure answered no hint"),
        "{}",
        report.to_text()
    );
}

#[test]
fn a_declared_code_without_a_hint_keeps_its_code_and_is_graded_down() {
    let goldens = [(
        "update",
        r#"{"call": {"action": "update", "args": {}}, "expect": {"ok": false, "error": {"code": "unknown_plant"}}}"#,
    )];
    let extra = "\n[actions.update]\nsummary = \"rename\"\napproval = \"free\"\n";
    let f = cli_fixture(PLANTCTL, extra, &goldens);
    let manifest = read_folder(&f.dir, Some("plant_fixture"))
        .unwrap()
        .manifest
        .unwrap();
    let tool = bind(&manifest, &f.dir).unwrap();
    let answer = tool.call("t1", "update", &serde_json::json!({}));
    assert!(answer.silent);
    assert_eq!(answer.envelope["error"]["code"], "unknown_plant");
    assert_eq!(
        answer.envelope["error"]["hint"],
        "plant_fixture failed without saying why. Say plainly that it did not work."
    );
    let report = check(&f.dir, &opts()).unwrap();
    let v = report
        .golden
        .verdicts
        .iter()
        .find(|v| v.name == "update")
        .unwrap();
    assert_eq!(v.why.as_deref(), Some("a failure answered no hint"));
}

#[test]
fn a_timeout_kills_the_whole_process_group() {
    let goldens = [(
        "list",
        r#"{"call": {"action": "list", "args": {}}, "expect": {"ok": false, "error": {"code": "handler_failed"}}}"#,
    )];
    let f = cli_fixture(FORKER, "", &goldens);
    let toml = fs::read_to_string(f.dir.join("tool.toml"))
        .unwrap()
        .replace("timeout_ms = 2000", "timeout_ms = 200");
    fs::write(f.dir.join("tool.toml"), toml).unwrap();
    let report = check(&f.dir, &opts()).unwrap();
    let v = report
        .golden
        .verdicts
        .iter()
        .find(|v| v.name == "list")
        .unwrap();
    assert!(v.pass, "{}", report.to_text());
    assert!(
        v.ms >= 200.0 && v.ms < 5_000.0,
        "{} ms: the grandchild kept stdout open",
        v.ms
    );
}

#[test]
fn the_child_runs_in_the_manifest_folder_with_a_relative_deadline() {
    // PLANTCTL's own `watch` branch, not a script of its own: on macOS the first exec of a new script's bytes is
    // slow under load (seen once: over 2 s in the parallel suite, 0.3 s alone), and every quick-answer test
    // shares PLANTCTL's bytes so that cost is paid once.
    let goldens = [(
        "watch",
        r#"{"call": {"action": "watch", "args": {}}, "expect": {"ok": true, "data": {"cwd": "folder", "deadline": "rel"}}}"#,
    )];
    let extra = "\n[actions.watch]\nsummary = \"report where it runs\"\napproval = \"free\"\n";
    let f = cli_fixture(PLANTCTL, extra, &goldens);
    // The first exec of a fresh script's bytes on macOS can pass 2 s on a busy Mac (the note above), and the deadline
    // must stay 2000 ms (the script reports it back). Pay that first exec once, untimed, before the timed check.
    std::process::Command::new(f.dir.join("bin/plantctl"))
        .current_dir(&f.dir)
        .stdin(std::process::Stdio::null())
        .output()
        .expect("the untimed warm-up exec starts the fixture's plantctl");
    let report = check(&f.dir, &opts()).unwrap();
    assert!(report.ok(), "{}", report.to_text());
}

#[test]
fn a_digest_mismatch_refuses_the_tool() {
    let f = cli_fixture(PLANTCTL, "", &[("list_ok", LIST_OK)]);
    fs::write(
        f.dir.join("bin/plantctl"),
        format!("{PLANTCTL}\n# changed\n"),
    )
    .unwrap();
    let report = check(&f.dir, &opts()).unwrap();
    assert!(!report.ok());
    assert!(report
        .golden
        .error
        .as_deref()
        .unwrap()
        .starts_with("handler_digest_mismatch"));
    assert!(report.golden.verdicts.is_empty());
}

#[test]
fn a_network_tool_runs_only_its_negatives_without_net() {
    let extra = "\n[capabilities]\nset = [\"network\"]\negress = [\"sensors.example.net\"]\n";
    let f = cli_fixture(PLANTCTL, extra, &[("list_wrong", LIST_WRONG)]);
    let report = check(&f.dir, &opts()).unwrap();
    assert!(report.ok(), "{}", report.to_text());
    assert!(report.golden.skipped.is_some());
    assert!(report.golden.verdicts.iter().all(|v| v.generated));
    let with_net = check(
        &f.dir,
        &CheckOptions {
            net: true,
            ..opts()
        },
    )
    .unwrap();
    assert!(!with_net.ok());
}

// ---------------------------------------------------------------------------------------------------------------
// A pi_extension tool, through a fake bun.
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn a_pi_extension_tool_reads_the_typescript_runners_report() {
    let tmp = tempfile::tempdir().unwrap();
    let bun = tmp.path().join("fake-bin/bun");
    let report = r#"{"tool":"pi_tool_search","verdicts":[{"name":"get_known","pass":true,"ms":2.5},{"name":"negative_unknown_action","pass":false,"ms":0.4,"why":"a failure answered no hint","generated":true}]}"#;
    write_exec(&bun, &format!("#!/bin/sh\n[ \"$1\" = catalog/pi/extensions/vulpine-tools/tool_golden.ts ] || exit 9\n[ \"$3\" = --json ] || exit 9\necho '{report}'\nexit 1\n"));
    let o = CheckOptions {
        bun,
        repo_root: Some(tmp.path().to_path_buf()),
        ..CheckOptions::default()
    };
    let r = check(&tools().join("pi_tool_search"), &o).unwrap();
    assert_eq!(r.golden.runner, Some("pi_extension"));
    assert_eq!(r.golden.verdicts.len(), 2, "{}", r.to_text());
    assert!(!r.ok());
    assert_eq!(
        r.golden.verdicts[1].why.as_deref(),
        Some("a failure answered no hint")
    );
}

/// tool.v1: a `native` brain tool goes through the same TypeScript runner.
#[test]
fn a_native_tool_reads_the_typescript_runners_report() {
    let tmp = tempfile::tempdir().unwrap();
    let bun = tmp.path().join("fake-bin/bun");
    let report = r#"{"tool":"brain_alarm_list","verdicts":[{"name":"list_gateway_unreachable","pass":true,"ms":0.9}]}"#;
    write_exec(&bun, &format!("#!/bin/sh\n[ \"$1\" = catalog/pi/extensions/vulpine-tools/tool_golden.ts ] || exit 9\necho '{report}'\n"));
    let o = CheckOptions {
        bun,
        repo_root: Some(tmp.path().to_path_buf()),
        ..CheckOptions::default()
    };
    let r = check(&tools().join("brain_alarm_list"), &o).unwrap();
    assert_eq!(r.golden.runner, Some("native"));
    assert!(r.golden.skipped.is_none(), "{}", r.to_text());
    assert_eq!(r.golden.verdicts.len(), 1, "{}", r.to_text());
}

// ---------------------------------------------------------------------------------------------------------------
// --against.
// ---------------------------------------------------------------------------------------------------------------

fn old_manifest(tmp: &Path, body: &str) -> PathBuf {
    let path = tmp.join("old/tool.toml");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, body).unwrap();
    path
}

#[test]
fn against_flags_a_removed_action_as_major() {
    let f = cli_fixture(PLANTCTL, "", &[]);
    let digest = file_digest(&f.dir.join("bin/plantctl")).unwrap();
    let old = manifest_toml(
        &digest,
        "\n[actions.delete]\nsummary = \"forget one plant\"\napproval = \"free\"\n",
    )
    .replace("1.1.0", "1.0.0");
    let old = old_manifest(f._tmp.path(), &old);
    let report = check(
        &f.dir,
        &CheckOptions {
            against: Some(old),
            ..opts()
        },
    )
    .unwrap();
    let a = report.against.as_ref().unwrap();
    assert_eq!(a.required, Bump::Major);
    assert_eq!(a.declared, Some(Bump::Minor));
    assert!(
        a.reasons
            .iter()
            .any(|r| r == "major: action delete removed"),
        "{:?}",
        a.reasons
    );
    assert!(!a.pass && !report.ok());
}

#[test]
fn against_accepts_an_added_action_on_a_minor_and_flags_an_unbumped_change() {
    let f = cli_fixture(PLANTCTL, "", &[]);
    let digest = file_digest(&f.dir.join("bin/plantctl")).unwrap();
    let base = manifest_toml(&digest, "");
    let without_act = base
        .split("[actions.act]")
        .next()
        .unwrap()
        .replace("1.1.0", "1.0.0");
    let old = old_manifest(f._tmp.path(), &without_act);
    let report = check(
        &f.dir,
        &CheckOptions {
            against: Some(old),
            ..opts()
        },
    )
    .unwrap();
    let a = report.against.as_ref().unwrap();
    assert_eq!(
        (a.required, a.declared, a.pass),
        (Bump::Minor, Some(Bump::Minor), true),
        "{:?}",
        a.reasons
    );

    let summary_only = base.replace("summary = \"every plant\"", "summary = \"all plants\"");
    let old = old_manifest(f._tmp.path(), &summary_only);
    let report = check(
        &f.dir,
        &CheckOptions {
            against: Some(old),
            ..opts()
        },
    )
    .unwrap();
    let a = report.against.as_ref().unwrap();
    assert_eq!(
        (a.required, a.declared, a.pass),
        (Bump::Patch, Some(Bump::None), false)
    );
}

#[test]
fn against_names_a_tightened_bound_and_a_stricter_approval_major() {
    let f = cli_fixture(PLANTCTL, "", &[]);
    let digest = file_digest(&f.dir.join("bin/plantctl")).unwrap();
    let old = manifest_toml(&digest, "")
        .replace("max = 40", "max = 80")
        .replace("version = \"1.1.0\"", "version = \"1.0.9\"");
    let old = old_manifest(f._tmp.path(), &old);
    let a = check(
        &f.dir,
        &CheckOptions {
            against: Some(old),
            ..opts()
        },
    )
    .unwrap()
    .against
    .unwrap();
    assert_eq!(a.required, Bump::Major);
    assert!(
        a.reasons
            .iter()
            .any(|r| r.contains("actions.get.args.plant: max tightened")),
        "{:?}",
        a.reasons
    );
}

/// The runtime's rule (`resolveCliExec`): a relative `handler.exec` stays in the manifest's folder, by its words and
/// after its links are followed. An absolute path is the user's own choice and is pinned by its digest alone.
#[test]
fn a_relative_exec_that_leaves_its_folder_is_refused_at_bind() {
    let f = cli_fixture(PLANTCTL, "", &[]);
    let outside = f.dir.parent().unwrap().join("outside");
    write_exec(&outside, PLANTCTL);
    std::os::unix::fs::symlink(&outside, f.dir.join("bin/linked")).unwrap();
    let text = fs::read_to_string(f.dir.join("tool.toml")).unwrap();
    let bound = |exec: &str| {
        let folder = Some("plant_fixture");
        let mut manifest = vulpine_cli::check::read_folder(&f.dir, folder)
            .unwrap()
            .manifest
            .unwrap();
        manifest.handler.exec = Some(exec.to_string());
        vulpine_cli::runner::bind(&manifest, &f.dir)
            .map(|_| ())
            .map_err(|e| e.rule)
    };
    assert_eq!(bound("bin/plantctl"), Ok(()));
    assert_eq!(bound("./bin/../bin/plantctl"), Ok(()));
    assert_eq!(bound(outside.to_str().unwrap()), Ok(()));
    for exec in ["../outside", "bin/.././../outside", "bin/linked"] {
        assert_eq!(bound(exec), Err("handler_exec_outside"), "{exec}");
    }
    // The lint reads the words alone: it has no folder to look in.
    fs::write(
        f.dir.join("tool.toml"),
        text.replace("bin/plantctl", "../outside"),
    )
    .unwrap();
    let verdict = read_folder(&f.dir, Some("plant_fixture")).unwrap();
    let rules: Vec<&str> = verdict.errors().map(|l| l.rule).collect();
    assert_eq!(rules, ["handler_exec_outside"]);
}
