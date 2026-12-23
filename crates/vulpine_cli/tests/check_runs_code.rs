//! `vulpine tool check` runs the folder's own program. It says so, and the TypeScript runner it starts for a
//! `pi_extension` tool is only ever one the tool folder holds or the repository around it holds, never a file some
//! other ancestor or the current folder happens to have.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde_json::Value;
use vulpine_cli::runner::spawn_serialized;

#[path = "support/isolated.rs"]
mod isolated;

const RUNNER: &str = "catalog/pi/extensions/vulpine-tools/tool_golden.ts";

/// A folder tree with a `bun` that records each start and answers an empty passing report.
struct Tree {
    _tmp: tempfile::TempDir,
    root: PathBuf,
}

impl Tree {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let tree = Tree { _tmp: tmp, root };
        let bun = tree.root.join("bin/bun");
        fs::create_dir_all(bun.parent().unwrap()).unwrap();
        fs::write(
            &bun,
            format!(
                "#!/bin/sh\npwd -P >> '{}'\necho '{{\"verdicts\":[]}}'\n",
                tree.root.join("started").display()
            ),
        )
        .unwrap();
        fs::set_permissions(&bun, fs::Permissions::from_mode(0o755)).unwrap();
        tree
    }

    /// The runner's file under `dir`.
    fn plant(&self, dir: &str) {
        let runner = self.root.join(dir).join(RUNNER);
        fs::create_dir_all(runner.parent().unwrap()).unwrap();
        fs::write(runner, "// a runner\n").unwrap();
    }

    fn tool(&self, dir: &str) -> PathBuf {
        let from =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pi-tools/pi_tool_search");
        let to = self.root.join(dir).join("pi_tool_search");
        fs::create_dir_all(&to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            if entry.path().is_file() {
                fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
            }
        }
        to
    }

    fn check(&self, tool: &Path, cwd: &Path, repo: Option<&Path>) -> Value {
        let mut cmd = isolated::command(isolated::VULPINE, &self.root.join("home"));
        cmd.args(["tool", "check", "--json"])
            .arg(tool)
            .current_dir(cwd)
            .env("VULPINE_BUN", self.root.join("bin/bun"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(repo) = repo {
            cmd.env("VULPINE_REPO", repo);
        }
        let child = spawn_serialized(|| cmd.spawn()).unwrap();
        let out = child.wait_with_output().unwrap();
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn started(&self) -> Vec<PathBuf> {
        fs::read_to_string(self.root.join("started"))
            .unwrap_or_default()
            .lines()
            .map(PathBuf::from)
            .collect()
    }
}

#[test]
fn a_runner_in_an_ancestor_that_is_not_the_tools_repository_never_starts() {
    let t = Tree::new();
    t.plant("downloads");
    let loose = t.tool("downloads/loose");
    let report = t.check(&loose, &t.root, None);
    let error = report["golden"]["error"].as_str().unwrap_or_default();
    assert!(error.contains("VULPINE_REPO"), "{report}");
    assert_eq!(t.started(), Vec::<PathBuf>::new());

    // Nor one above the repository that does hold the tool.
    let inner = t.tool("downloads/theirs/tools");
    fs::create_dir_all(t.root.join("downloads/theirs/.git")).unwrap();
    t.check(&inner, &t.root, None);
    // Nor the current folder's.
    t.check(&loose, &t.root.join("downloads"), None);
    assert_eq!(t.started(), Vec::<PathBuf>::new());
}

#[test]
fn the_repository_around_the_tool_its_own_folder_and_a_named_checkout_are_used() {
    let t = Tree::new();
    t.plant("repo");
    // A linked worktree's `.git` is a file.
    fs::write(t.root.join("repo/.git"), "gitdir: elsewhere\n").unwrap();
    let owned = t.tool("repo/tools");
    t.check(&owned, &t.root, None);
    assert_eq!(t.started(), [t.root.join("repo")]);

    let own = t.tool("alone");
    t.plant("alone/pi_tool_search");
    t.check(&own, &t.root, None);
    assert_eq!(t.started()[1..], [own]);

    let loose = t.tool("loose");
    t.check(&loose, &t.root, Some(&t.root.join("repo")));
    assert_eq!(t.started()[2..], [t.root.join("repo")]);
}

#[test]
fn a_runner_that_links_out_of_the_repository_never_starts() {
    let t = Tree::new();
    t.plant("elsewhere");
    fs::create_dir_all(t.root.join("repo/.git")).unwrap();
    let link = t.root.join("repo").join(RUNNER);
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(t.root.join("elsewhere").join(RUNNER), &link).unwrap();
    let tool = t.tool("repo/tools");
    t.check(&tool, &t.root, None);
    assert_eq!(t.started(), Vec::<PathBuf>::new());
}

#[test]
fn the_help_says_that_the_folders_code_runs() {
    let home = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        let mut cmd = isolated::command(isolated::VULPINE, home.path());
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let child = spawn_serialized(|| cmd.spawn()).unwrap();
        String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
    };
    let help = run(&["--help"]);
    assert!(help.contains("check runs the folder's own code"), "{help}");
    assert!(help.contains("vulpine tool verify"), "{help}");
}
