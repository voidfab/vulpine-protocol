//! `vulpine pack build`'s library half on real folders. A pack builds reproducibly, fills what it can
//! hash, reads a `from` source's files where they live and writes a self-contained folder that checks as a record.

use std::fs;
use std::path::Path;

use extension_pack::record::{check_loaded, load};
use extension_pack::{build, BuildError, BuildOptions, Facts, Mode};

const SOURCE: &str = r#"schema = "vulpine.extension-pack.v1"
id = "plant-skills"
version = "1.2.0"
title = "Plant skills"
summary = "A skill and a hardpoint for the build test."
category = "skills"
publisher = "first_party"
license = "MIT"
min_gateway = "0.1.0"
targets = ["gateway"]
requires = []

[contracts]
"skill" = ">= 1.0, < 2"
"hardpoint.tts" = ">= 1.0, < 2"

[permissions]
capabilities = []
egress = []
fetch_hosts = []
approval = "free"
memory_peak_mb = 0
model_load = "ask"

[steps]
install = ["verify", "stage", "register_disabled"]
enable = []
remove = ["drain", "retire"]

[[component]]
id = "water-the-plants"
kind = "skill"
contract = "skill >= 1.0, < 2"
carrier = "inline"
files = { "SKILL.md" = "pending:ci" }

[[component]]
id = "plant-voice"
kind = "hardpoint"
contract = "hardpoint.tts >= 1.0, < 2"
carrier = "inline"
from = "../../catalog/hardpoints/plant-voice"
files = { "hardpoint.toml" = "pending:ci" }
"#;

/// `<root>/packs/plant-skills/` with the skill beside it and the hardpoint where it "lives" in the catalog.
fn tree(root: &Path) -> std::path::PathBuf {
    let dir = root.join("packs/plant-skills");
    fs::create_dir_all(dir.join("water-the-plants")).unwrap();
    fs::write(dir.join("extension-pack.toml"), SOURCE).unwrap();
    fs::write(
        dir.join("water-the-plants/SKILL.md"),
        "# water the plants\n",
    )
    .unwrap();
    let hp = root.join("catalog/hardpoints/plant-voice");
    fs::create_dir_all(&hp).unwrap();
    fs::write(hp.join("hardpoint.toml"), "id = \"plant-voice\"\n").unwrap();
    dir
}

#[test]
fn a_pack_builds_reproducibly_into_a_folder_that_checks_as_a_record() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tree(tmp.path());
    let facts = Facts::with_bundled([]);
    let a = tmp.path().join("out-a");
    let b = tmp.path().join("out-b");
    let built_a = build(
        &dir,
        &facts,
        &BuildOptions {
            out_dir: Some(a.clone()),
            url_base: Some("https://packs.example/stable/".into()),
        },
    )
    .unwrap();
    let built_b = build(
        &dir,
        &facts,
        &BuildOptions {
            out_dir: Some(b.clone()),
            url_base: None,
        },
    )
    .unwrap();
    let bytes_a = fs::read(a.join("extension-pack.json")).unwrap();
    assert_eq!(bytes_a, fs::read(b.join("extension-pack.json")).unwrap());
    assert_eq!(built_a.sha256, built_b.sha256);
    assert!(built_a.pending.is_empty());
    assert_eq!(
        built_a.index_entry.url,
        "https://packs.example/stable/plant-skills/1.2.0/extension-pack.json"
    );
    assert_eq!(
        built_b.index_entry.url,
        "plant-skills/1.2.0/extension-pack.json"
    );
    assert!(built_a.index_entry.check().is_ok());
    let record = String::from_utf8(bytes_a).unwrap();
    assert!(!record.contains("from"), "{record}");
    assert!(!record.contains("pending"), "{record}");
    // The copies landed at their canonical places, and the built folder checks as a record.
    assert!(a.join("plant-voice/hardpoint.toml").is_file());
    let loaded = load(&a).unwrap();
    assert_eq!(loaded.mode, Mode::Record);
    let report = check_loaded(&loaded, &facts);
    assert!(report.ok(), "{:?}", report.refusal_lines());
}

#[test]
fn the_default_out_folder_is_dist_beside_the_source() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tree(tmp.path());
    let built = build(&dir, &Facts::with_bundled([]), &BuildOptions::default()).unwrap();
    assert_eq!(built.out_dir, dir.join("dist"));
    assert!(dir.join("dist/extension-pack.json").is_file());
    assert!(!dir.join("plant-voice").exists());
}

#[test]
fn a_build_refuses_a_missing_inline_file_and_writes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tree(tmp.path());
    fs::remove_file(dir.join("water-the-plants/SKILL.md")).unwrap();
    let out = tmp.path().join("out");
    let err = build(
        &dir,
        &Facts::with_bundled([]),
        &BuildOptions {
            out_dir: Some(out.clone()),
            url_base: None,
        },
    )
    .unwrap_err();
    let BuildError::Refused(report) = err else {
        panic!("refused expected");
    };
    assert_eq!(
        report.refusal_lines(),
        vec!["file_missing:water-the-plants/SKILL.md"]
    );
    assert!(!out.join("extension-pack.json").exists());
}

#[test]
fn a_check_of_the_source_notes_pending_files_and_refuses_a_stated_hash_that_differs() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tree(tmp.path());
    let facts = Facts::with_bundled([]);
    let report = check_loaded(&load(&dir).unwrap(), &facts);
    assert!(report.ok(), "{:?}", report.refusal_lines());
    let stated = SOURCE.replacen(
        "\"SKILL.md\" = \"pending:ci\"",
        &format!("\"SKILL.md\" = \"sha256:{}\"", "1".repeat(64)),
        1,
    );
    fs::write(dir.join("extension-pack.toml"), stated).unwrap();
    let report = check_loaded(&load(&dir).unwrap(), &facts);
    assert_eq!(
        report.refusal_lines(),
        vec!["file_sha256_mismatch:water-the-plants/SKILL.md"]
    );
}

#[test]
fn a_record_may_not_carry_from() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tree(tmp.path());
    let out = tmp.path().join("out");
    build(
        &dir,
        &Facts::with_bundled([]),
        &BuildOptions {
            out_dir: Some(out.clone()),
            url_base: None,
        },
    )
    .unwrap();
    let path = out.join("extension-pack.json");
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    json["component"][1]["from"] = serde_json::json!("../elsewhere");
    fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
    let report = check_loaded(&load(&out).unwrap(), &Facts::with_bundled([]));
    assert_eq!(report.refusal_lines(), vec!["from_in_record:plant-voice"]);
}
