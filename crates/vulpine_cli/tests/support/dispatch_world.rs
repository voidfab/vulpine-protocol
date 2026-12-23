//! The world the dispatch tests run `vulpine <word>` in (tests/dispatch.rs).

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use vulpine_cli::runner::spawn_serialized;

#[path = "isolated.rs"]
mod isolated;

pub struct World {
    _tmp: tempfile::TempDir,
    pub root: PathBuf,
    vulpine: PathBuf,
}

impl World {
    pub fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        for dir in ["beside", "home/.local/state/vulpine/bin", "path"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        let vulpine = root.join("beside/vulpine");
        fs::copy(isolated::VULPINE, &vulpine).unwrap();
        World {
            _tmp: tmp,
            root,
            vulpine,
        }
    }

    pub fn dir(&self, place: &str) -> PathBuf {
        match place {
            "beside" => self.root.join("beside"),
            "state" => self.root.join("home/.local/state/vulpine/bin"),
            "path" => self.root.join("path"),
            other => panic!("{other}"),
        }
    }

    /// A stub `vulpine-<word>` that prints where it is, each argument on its own line, and VULPINE_TEST_PROBE, then exits.
    pub fn stub(&self, place: &str, word: &str, code: u8) -> PathBuf {
        let path = self.dir(place).join(format!("vulpine-{word}"));
        let body = format!(
            "#!/bin/sh\necho \"ran {place}\"\nfor a in \"$@\"; do echo \"arg $a\"; done\necho \"probe $VULPINE_TEST_PROBE\"\nexit {code}\n"
        );
        fs::write(&path, body).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    pub fn run(&self, args: &[&str]) -> (i32, String, String) {
        self.run_home(args, &self.root.join("home"))
    }

    /// As `run`, with `HOME` given (relative to the temp root, the folder the binary runs in).
    pub fn run_home(&self, args: &[&str], home: &Path) -> (i32, String, String) {
        let mut cmd = isolated::command(&self.vulpine, home);
        cmd.args(args)
            .current_dir(&self.root)
            .env("PATH", self.dir("path"))
            .env("VULPINE_TEST_PROBE", "kept")
            .env("VULPINE_BUN", "/nonexistent/bun")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let child = spawn_serialized(|| cmd.spawn()).unwrap();
        let out = child.wait_with_output().unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }
}
