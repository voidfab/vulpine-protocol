//! No test writes into the state of whoever runs the suite: every start of the `vulpine` binary goes through
//! `support/isolated.rs`, which gives it the test's own `HOME` and none of the caller's environment.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use vulpine_cli::runner::spawn_serialized;

#[path = "support/isolated.rs"]
mod isolated;

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn only_the_isolated_helper_names_the_binary() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut files = Vec::new();
    rust_files(&tests, &mut files);
    assert!(files.len() > 10, "the scan found {} files", files.len());
    let needle = ["CARGO_BIN", "_EXE_"].concat();
    let offenders: Vec<String> = files
        .iter()
        .filter(|p| !p.ends_with("support/isolated.rs"))
        .filter(|p| fs::read_to_string(p).unwrap().contains(&needle))
        .map(|p| p.strip_prefix(&tests).unwrap().display().to_string())
        .collect();
    assert!(
        offenders.is_empty(),
        "start vulpine through support/isolated.rs (a test's own HOME), not directly: {offenders:?}"
    );
}

#[test]
fn what_the_binary_writes_by_default_lands_in_the_tests_own_home() {
    let home = tempfile::tempdir().unwrap();
    let mut cmd = isolated::command(isolated::VULPINE, home.path());
    cmd.args(["tool", "enable", "plant_fixture"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let child = spawn_serialized(|| cmd.spawn()).unwrap();
    let out = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(home.path().join(".config/vulpine/tools.toml").is_file());
}
