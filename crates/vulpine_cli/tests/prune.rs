//! `vulpine tool prune`: non-bundled tools with no receipt or stale receipts are
//! listed as prune candidates (and removed only with --apply), while recent-receipt tools and bundled tools are
//! never listed or pruned.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use vulpine_cli::runner::file_digest;
use vulpine_cli::tool_index::{read_index, write_index, Provenance, ToolIndex, INDEX_SCHEMA};
use vulpine_cli::tool_prune::{prune, prune_verb, PruneOptions, PRUNE_SCHEMA};
use vulpine_cli::tool_verbs::Env;

const DAY_MS: u64 = 86_400 * 1_000;
const NOW_MS: u64 = 1_796_256_000_000; // 2026-12-03T00:00:00Z

fn make_tool(root: &Path, folder: &str, name: &str, origin: &str, in_adopted: bool) -> Provenance {
    let dir = if in_adopted {
        root.join("cfg/adopted").join(name)
    } else {
        root.join(folder).join(name)
    };
    fs::create_dir_all(&dir).unwrap();
    let manifest_path = dir.join("tool.toml");
    let manifest = format!(
        "schema = \"vulpine.tool.v1\"\nname = \"{name}\"\nversion = \"1.0.0\"\npurpose = \"Fixture tool {name}\"\nlatency_budget_ms = 500\n\n[handler]\nkind = \"pi_extension\"\n\n[actions.list]\nsummary = \"list\"\napproval = \"free\"\n"
    );
    fs::write(&manifest_path, manifest).unwrap();
    let digest = file_digest(&manifest_path).unwrap();
    Provenance {
        name: name.into(),
        version: "1.0.0".into(),
        summary: format!("Fixture tool {name}"),
        kind: "pi_extension".into(),
        manifest: manifest_path.display().to_string(),
        manifest_sha256: digest.clone(),
        origin: origin.into(),
        signer: "none".into(),
        path: manifest_path.display().to_string(),
        sha256: digest,
        installed_at: "2026-10-01T00:00:00Z".into(),
        installed_by: "cli".into(),
        requires: vec![],
        doors: vec!["gateway".into(), "pi".into(), "cli".into(), "mcp".into()],
        invocable: true,
        last_used: None,
        calls_30d: None,
        loadouts: vec![],
    }
}

fn write_receipts(path: &Path, rows: &[(&str, u64)]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let mut lines = String::new();
    for (tool, at) in rows {
        let row = json!({
            "schema": 1,
            "at": at,
            "tool": tool,
            "ok": true,
            "ms": 5,
            "fields": {},
        });
        lines.push_str(&row.to_string());
        lines.push('\n');
    }
    fs::write(path, lines).unwrap();
}

fn setup_fixture(root: &Path) -> (PathBuf, PathBuf) {
    setup_fixture_at(root, NOW_MS)
}

/// The fixture with its receipts relative to `now_ms`: a test that runs the verb gives the clock the verb reads.
fn setup_fixture_at(root: &Path, now_ms: u64) -> (PathBuf, PathBuf) {
    let index_path = root.join("cfg/tool-index.json");
    let spool_path = root.join("state/tool-receipts.jsonl");
    let tools = vec![
        make_tool(root, "catalog", "bundled_unused", "bundled", false),
        make_tool(root, "local", "local_never", "local", false),
        make_tool(root, "adopted", "adopted_stale", "adopted", true),
        make_tool(root, "pack", "pack_recent", "pack", false),
    ];
    let index = ToolIndex {
        schema: INDEX_SCHEMA.into(),
        written_at: "2026-11-01T00:00:00Z".into(),
        written_by: "fixture".into(),
        tools,
    };
    write_index(&index_path, &index).unwrap();
    write_receipts(
        &spool_path,
        &[
            ("adopted_stale", now_ms - 45 * DAY_MS),
            ("pack_recent", now_ms - 5 * DAY_MS),
            ("pack_recent", now_ms - 2 * DAY_MS),
        ],
    );
    (index_path, spool_path)
}

#[test]
fn dry_run_lists_unused_and_stale_non_bundled_tools_and_never_lists_bundled_or_recent() {
    let tmp = tempfile::tempdir().unwrap();
    let (index_path, spool_path) = setup_fixture(tmp.path());

    let report = prune(&PruneOptions {
        index: index_path.clone(),
        receipts: Some(spool_path),
        unused_window: "30d".into(),
        apply: false,
        clean_policy: false,
        policy: None,
        now_ms: NOW_MS,
    })
    .unwrap();

    assert!(!report.applied);
    assert_eq!(report.bundled_skipped, 1);
    assert_eq!(report.kept, 1);
    let names: Vec<&str> = report.candidates.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["local_never", "adopted_stale"]);
    assert_eq!(report.candidates[0].reason, "never_used");
    assert_eq!(report.candidates[1].reason, "stale");

    // Dry run must leave the index and adopted directory untouched.
    let view = read_index(&index_path).unwrap();
    assert_eq!(view.entries.len(), 4);
    assert!(tmp
        .path()
        .join("cfg/adopted/adopted_stale/tool.toml")
        .is_file());
}

#[test]
fn apply_removes_pruned_registrations_updates_usage_stats_and_keeps_workspace_source() {
    let tmp = tempfile::tempdir().unwrap();
    // The verb below reads the real clock, so the receipts are as old as they say on any day this runs.
    let now_ms = vulpine_cli::receipt::now_ms();
    let (index_path, spool_path) = setup_fixture_at(tmp.path(), now_ms);

    let report = prune(&PruneOptions {
        index: index_path.clone(),
        receipts: Some(spool_path.clone()),
        unused_window: "30d".into(),
        apply: true,
        clean_policy: false,
        policy: None,
        now_ms,
    })
    .unwrap();

    assert!(report.applied);
    assert!(report.candidates.iter().all(|c| c.pruned));
    let view = read_index(&index_path).unwrap();
    let remaining: Vec<&str> = view
        .entries
        .iter()
        .map(|e| e.record.name.as_str())
        .collect();
    assert_eq!(remaining, ["bundled_unused", "pack_recent"]);

    let bundled = view.entry("bundled_unused").unwrap();
    assert_eq!(bundled.record.last_used, None);
    assert_eq!(bundled.record.calls_30d, Some(0));

    let recent = view.entry("pack_recent").unwrap();
    assert!(recent.record.last_used.is_some());
    assert_eq!(recent.record.calls_30d, Some(2));

    // Adopted staging copy is cleaned up, while local workspace source is preserved.
    assert!(!tmp.path().join("cfg/adopted/adopted_stale").exists());
    assert!(tmp.path().join("local/local_never/tool.toml").is_file());

    // CLI verb returns JSON with schema and respects --unused window.
    let out = prune_verb(
        &[
            "--index".into(),
            index_path.to_str().unwrap().into(),
            "--receipts".into(),
            spool_path.to_str().unwrap().into(),
            "--unused".into(),
            "30d".into(),
            "--json".into(),
        ],
        &Env::default(),
    );
    assert_eq!(out.code, 0, "{}", out.stderr);
    let parsed: Value = serde_json::from_str(&out.stdout).unwrap();
    assert_eq!(parsed["schema"], PRUNE_SCHEMA);
    assert_eq!(parsed["candidates"].as_array().unwrap().len(), 0);

    // Custom --unused 1d window drops pack_recent (2d old) into candidates in dry-run text output.
    let narrow = prune_verb(
        &[
            "--index".into(),
            index_path.to_str().unwrap().into(),
            "--receipts".into(),
            spool_path.to_str().unwrap().into(),
            "--unused".into(),
            "1d".into(),
        ],
        &Env {
            tty: true,
            ..Env::default()
        },
    );
    assert_eq!(narrow.code, 0, "{}", narrow.stderr);
    assert!(
        narrow.stdout.contains("dry run") && narrow.stdout.contains("pack_recent"),
        "{}",
        narrow.stdout
    );
}

#[test]
fn clean_policy_removes_pruned_from_enabled_preserving_comments_and_disabled() {
    let tmp = tempfile::tempdir().unwrap();
    let (index_path, spool_path) = setup_fixture_at(tmp.path(), vulpine_cli::receipt::now_ms());
    let policy_path = tmp.path().join("cfg/tools.toml");
    let original = "\
# operator header comment
schema = \"vulpine.tools-policy.v1\"
path_discovery = \"off\" # keep inline comment
allowed_origins = [\"bundled\", \"pack\"]
# enabled tools comment
enabled = [
    \"local_never\",
    \"pack_recent\", # keep recent tool comment
    \"adopted_stale\",
]
# disabled tools must stay untouched
disabled = [
    \"local_never\", # keep disabled entry even when pruned
    \"other_disabled\",
]
";
    fs::write(&policy_path, original).unwrap();

    // Dry run with --clean-policy must not touch tools.toml.
    let dry = prune_verb(
        &[
            "--index".into(),
            index_path.to_str().unwrap().into(),
            "--receipts".into(),
            spool_path.to_str().unwrap().into(),
            "--unused".into(),
            "30d".into(),
            "--clean-policy".into(),
            "--policy".into(),
            policy_path.to_str().unwrap().into(),
            "--json".into(),
        ],
        &Env::default(),
    );
    assert_eq!(dry.code, 0, "{}", dry.stderr);
    assert_eq!(fs::read_to_string(&policy_path).unwrap(), original);

    // --apply --clean-policy removes pruned tools from enabled[] only.
    let applied = prune_verb(
        &[
            "--index".into(),
            index_path.to_str().unwrap().into(),
            "--receipts".into(),
            spool_path.to_str().unwrap().into(),
            "--unused".into(),
            "30d".into(),
            "--apply".into(),
            "--clean-policy".into(),
            "--policy".into(),
            policy_path.to_str().unwrap().into(),
            "--json".into(),
        ],
        &Env::default(),
    );
    assert_eq!(applied.code, 0, "{}", applied.stderr);
    let doc: Value = serde_json::from_str(&applied.stdout).unwrap();
    assert_eq!(doc["clean_policy"], json!(true));
    assert_eq!(
        doc["policy_removed"],
        json!(["local_never", "adopted_stale"])
    );

    let after = fs::read_to_string(&policy_path).unwrap();
    assert!(after.contains("# operator header comment"), "{after}");
    assert!(after.contains("# keep inline comment"), "{after}");
    assert!(after.contains("# enabled tools comment"), "{after}");
    assert!(after.contains("# keep recent tool comment"), "{after}");
    assert!(
        after.contains("# disabled tools must stay untouched"),
        "{after}"
    );
    assert!(
        after.contains("# keep disabled entry even when pruned"),
        "{after}"
    );
    let parsed = vulpine_cli::tool_policy::read_policy(&policy_path).unwrap();
    assert!(parsed.enabled.contains("pack_recent"));
    assert!(!parsed.enabled.contains("local_never"));
    assert!(!parsed.enabled.contains("adopted_stale"));
    assert!(parsed.disabled.contains("local_never"));
    assert!(parsed.disabled.contains("other_disabled"));
}

/// A linked tools.toml is read. When the prune would have to write through the link it is refused by name, and the index
/// is as it was.
#[test]
fn a_linked_policy_is_read_and_a_write_through_it_changes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let (index_path, spool_path) = setup_fixture(tmp.path());
    let real = tmp.path().join("dotfiles.toml");
    let link = tmp.path().join("cfg/tools.toml");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let linked_spool = tmp.path().join("receipts.jsonl");
    std::os::unix::fs::symlink(&spool_path, &linked_spool).unwrap();
    let run = || {
        prune(&PruneOptions {
            index: index_path.clone(),
            receipts: Some(linked_spool.clone()),
            unused_window: "30d".into(),
            apply: true,
            clean_policy: true,
            policy: Some(link.clone()),
            now_ms: NOW_MS,
        })
    };

    let policy =
        |name: &str| format!("schema = \"vulpine.tools-policy.v1\"\nenabled = [\"{name}\"]\n");
    fs::write(&real, policy("local_never")).unwrap();
    let before = fs::read(&index_path).unwrap();
    let why = run().unwrap_err().to_string();
    assert!(why.contains("it is a symbolic link"), "{why}");
    assert_eq!(fs::read(&index_path).unwrap(), before);
    assert_eq!(fs::read_to_string(&real).unwrap(), policy("local_never"));

    // Nothing in it to take out: the prune goes through and the link stays.
    fs::write(&real, policy("pack_recent")).unwrap();
    assert!(run().unwrap().applied);
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(fs::read_to_string(&real).unwrap(), policy("pack_recent"));
}

/// The day a tool was installed counts as its first use, so a new tool nobody has called yet is kept; so is one whose
/// date does not read, because nothing says it is old.
#[test]
fn a_tool_installed_inside_the_window_is_kept_before_its_first_call() {
    let tmp = tempfile::tempdir().unwrap();
    let index_path = tmp.path().join("cfg/tool-index.json");
    let at = |name: &str, origin: &str, installed_at: &str| {
        let mut tool = make_tool(tmp.path(), "tools", name, origin, origin == "adopted");
        tool.installed_at = installed_at.into();
        tool
    };
    let index = ToolIndex {
        schema: INDEX_SCHEMA.into(),
        written_at: "2026-12-02T00:00:00Z".into(),
        written_by: "fixture".into(),
        tools: vec![
            at("new_adopted", "adopted", "2026-12-02T23:59:00Z"),
            at("new_local", "local", "2026-11-20T00:00:00Z"),
            at("odd_date", "local", "yesterday"),
            at("old_local", "local", "2026-10-01T00:00:00Z"),
        ],
    };
    write_index(&index_path, &index).unwrap();
    let run = |window: &str, apply: bool| {
        prune(&PruneOptions {
            index: index_path.clone(),
            // No spool, as on a new machine.
            receipts: Some(tmp.path().join("state/none.jsonl")),
            unused_window: window.into(),
            apply,
            clean_policy: false,
            policy: None,
            now_ms: NOW_MS,
        })
        .unwrap()
    };
    let names = |r: &vulpine_cli::tool_prune::PruneReport| {
        let names: Vec<String> = r.candidates.iter().map(|c| c.name.clone()).collect();
        names
    };
    // A shorter window reaches the one installed 13 days ago, and nothing else changes.
    assert_eq!(names(&run("7d", false)), ["new_local", "old_local"]);
    let applied = run("30d", true);
    assert_eq!(names(&applied), ["old_local"]);
    assert_eq!(applied.candidates[0].reason, "never_used");
    assert!(tmp
        .path()
        .join("cfg/adopted/new_adopted/tool.toml")
        .is_file());
    let view = read_index(&index_path).unwrap();
    assert_eq!(view.entries.len(), 3);
    let kept = view.entry("new_adopted").unwrap();
    assert_eq!(kept.record.last_used, None, "a date of install is no use");
}
