//! The crate's tests read only the crate, plus the decision.v1 fixtures that are public with it
//! (`benchmarks/fixtures/decision.v1/`). A test that needs vulpine's real question pack, its tools or its private
//! corpora lives in a `vulpine_*` file, which the public export leaves out; this guard keeps every other file honest.

use std::fs;
use std::path::{Path, PathBuf};

fn files_under(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files_under(&path, out);
        } else {
            out.push(path);
        }
    }
}

/// The crate's shared test files: everything under `tests/` whose name does not start with `vulpine_`, minus this
/// guard (it names the needles it looks for).
fn carried_test_files() -> Vec<PathBuf> {
    let mut all = Vec::new();
    files_under(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests"),
        &mut all,
    );
    all.retain(|path| {
        let name = path.file_name().unwrap().to_string_lossy();
        !name.starts_with("vulpine_") && name != "self_contained.rs"
    });
    all
}

#[test]
fn no_carried_test_file_reads_vulpines_verb_data_or_tools() {
    let needles = [
        ["benchmarks", "verbs"].join("/"),
        ["tools", "verbs"].join("/"),
        ["benchmarks", "fixtures", "parity"].join("/"),
    ];
    let files = carried_test_files();
    assert!(files.len() > 10, "the guard found no test files");
    for path in files {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        for needle in &needles {
            assert!(
                !text.contains(needle.as_str()),
                "{} reads {needle}: move it to a vulpine_* file or give it a copy in tests/fixtures",
                path.display()
            );
        }
    }
}

#[test]
fn a_carried_test_reaches_outside_the_crate_only_for_the_decision_fixtures() {
    let allowed = "../../benchmarks/fixtures/decision.v1/";
    for path in carried_test_files() {
        if path.extension().is_none_or(|ext| ext != "rs") {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap();
        for (number, line) in text.lines().enumerate() {
            let Some(at) = line.find("../../") else {
                continue;
            };
            assert!(
                line[at..].starts_with(allowed),
                "{}:{} reaches outside the crate beyond {allowed}",
                path.display(),
                number + 1
            );
        }
    }
}
