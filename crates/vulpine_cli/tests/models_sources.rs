//! `vulpine models fetch` when a model has no source this build can reach (an `archive:` pin with no archive set up): a
//! fetch that names no model skips it in one line and takes the rest, naming the model fails with the reason, and a
//! fetch with nothing left to take fails. Fixtures only: `file://` rows of a few bytes.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use sha2::{Digest, Sha256};
use vulpine_cli::models::hex;
use vulpine_cli::models_verbs::{self, ModelsEnv};

const RUN: &str = "decision/run.tar.gz";

struct World {
    tmp: tempfile::TempDir,
    archive: Option<PathBuf>,
}

/// A manifest with a `tts` row at a `file://` URL (when `tts`) and the decision run at an `archive:` source.
fn world(tts: bool) -> World {
    let tmp = tempfile::tempdir().unwrap();
    let voice = tmp.path().join("voice.bin");
    fs::write(&voice, b"voice").unwrap();
    fs::create_dir_all(tmp.path().join("archive/runs")).unwrap();
    fs::write(tmp.path().join("archive/runs/run.tar.gz"), b"run").unwrap();
    let sha = |b: &[u8]| hex(&Sha256::digest(b));
    let mut text = format!(
        "[decision.run]\nname = \"run\"\nsource = \"archive:runs/run.tar.gz\"\nsha256 = \"{}\"\nbytes = 3\n\
         license = \"MIT (fixture)\"\nrequires = \"shadow\"\n\n[tts]\nport = 1\n",
        sha(b"run")
    );
    if tts {
        text.push_str(&format!(
            "[[tts.models]]\nfile = \"voice.bin\"\nurl = \"file://{}\"\nsha256 = \"{}\"\nbytes = 5\n\
             license = \"MIT (fixture)\"\n",
            voice.display(),
            sha(b"voice")
        ));
    }
    fs::write(tmp.path().join("models.toml"), text).unwrap();
    World { tmp, archive: None }
}

impl World {
    fn path(&self, name: &str) -> PathBuf {
        self.tmp.path().join(name)
    }

    /// `vulpine models fetch <args>`: the code, stdout and the progress lines.
    fn fetch(&self, tty: bool, args: &[&str]) -> (u8, String, String) {
        let mut vars = BTreeMap::new();
        if let Some(archive) = &self.archive {
            vars.insert("VULPINE_ARCHIVE".to_string(), archive.display().to_string());
        }
        let env = ModelsEnv {
            tty,
            stderr_tty: false,
            home: self.path("home"),
            vars,
        };
        let mut argv: Vec<String> = vec!["fetch".into()];
        argv.extend(args.iter().map(|a| (*a).to_string()));
        for (flag, name) in [("--manifest", "models.toml"), ("--root", "root")] {
            argv.push(flag.into());
            argv.push(self.path(name).display().to_string());
        }
        argv.extend(["--no-hf-cache", "--min-free-gib", "0"].map(String::from));
        let mut progress = String::new();
        let out = models_verbs::run(&argv, &env, &mut |l: &str| progress.push_str(l));
        (out.code, out.stdout, progress)
    }

    fn json(&self, args: &[&str]) -> (u8, Value) {
        let (code, stdout, _) = self.fetch(false, args);
        (code, serde_json::from_str(&stdout).unwrap())
    }
}

fn ids(value: &Value, key: &str) -> Vec<String> {
    let rows = value[key]
        .as_array()
        .unwrap_or_else(|| panic!("no {key}: {value}"));
    rows.iter()
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn models_a_plain_fetch_skips_a_model_with_no_reachable_source_and_takes_the_rest() {
    let w = world(true);
    let (code, got) = w.json(&[]);
    assert_eq!(code, 0, "{got}");
    assert_eq!(got["ok"], true);
    assert_eq!(ids(&got, "models"), ["tts/voice.bin"]);
    assert_eq!(ids(&got, "skipped"), [RUN]);
    let reason = got["skipped"][0]["reason"].as_str().unwrap();
    assert!(reason.contains("archive"), "{reason}");
    assert!(w.path("root/tts/voice.bin").is_file());

    // The text says it in one line; the progress stream carries no failure for it.
    let (code, text, progress) = w.fetch(true, &[]);
    assert_eq!(code, 0, "{text}");
    let lines: Vec<&str> = text.lines().filter(|l| l.contains(RUN)).collect();
    assert_eq!(lines.len(), 1, "{text}");
    assert!(lines[0].starts_with("skipped") && lines[0].contains("archive"));
    assert!(!progress.contains("failed"), "{progress}");
}

#[test]
fn models_naming_a_model_with_no_reachable_source_still_fails_with_the_reason() {
    let w = world(true);
    for name in ["decision", RUN] {
        let (code, got) = w.json(&["tts", name]);
        assert_eq!(code, 1, "{got}");
        assert_eq!(got["ok"], false);
        assert_eq!(ids(&got, "models"), ["tts/voice.bin", RUN]);
        assert_eq!(got["models"][1]["outcome"], "failed");
        let reason = got["models"][1]["reason"].as_str().unwrap();
        assert!(reason.contains("archive"), "{reason}");
        assert_eq!(got["skipped"], serde_json::json!([]));
    }
}

#[test]
fn models_a_fetch_with_every_model_skipped_fails() {
    let (code, got) = world(false).json(&["--requires", "shadow"]);
    assert_eq!(code, 1, "{got}");
    assert_eq!(got["ok"], false);
    assert_eq!(ids(&got, "models"), Vec::<String>::new());
    assert_eq!(ids(&got, "skipped"), [RUN]);
}

#[test]
fn models_a_dry_run_lists_the_skipped_model_and_counts_nothing_for_it() {
    let (code, got) = world(true).json(&["--dry-run"]);
    assert_eq!(code, 0, "{got}");
    assert_eq!(ids(&got, "models"), ["tts/voice.bin"]);
    assert_eq!(ids(&got, "skipped"), [RUN]);
    assert_eq!(got["bytes_to_fetch"], 5);
    let (_, text, _) = world(true).fetch(true, &["--dry-run"]);
    assert!(text.contains(RUN) && text.contains("skipped:"), "{text}");
}

#[test]
fn models_a_plain_fetch_takes_every_model_when_every_source_is_there() {
    let expect = |w: &World, args: &[&str]| {
        let (code, got) = w.json(args);
        assert_eq!(code, 0, "{got}");
        assert_eq!(ids(&got, "models"), ["tts/voice.bin", RUN]);
        assert_eq!(got["models"][1]["outcome"], "fetched");
        assert_eq!(got["skipped"], serde_json::json!([]));
    };
    let w = world(true);
    let run = w.path("archive/runs/run.tar.gz").display().to_string();
    expect(&w, &["--decision-run-source", &run]);
    // A `%` in the path is a character of the name, not an escape (`file://` sources are percent-decoded).
    let named = world(true);
    let odd = named.path("run%41.tar.gz");
    copy(&named.path("archive/runs/run.tar.gz"), &odd);
    expect(
        &named,
        &["--decision-run-source", &odd.display().to_string()],
    );
    // Already here at its pin: kept, with no source needed.
    let (code, got) = w.json(&[]);
    assert_eq!((code, &got["models"][1]["outcome"]), (0, &"present".into()));

    // A source folder stands in for every URL, so nothing is skipped.
    let w = world(true);
    let folder = w.path("folder");
    fs::create_dir_all(&folder).unwrap();
    copy(&w.path("voice.bin"), &folder.join("voice.bin"));
    copy(
        &w.path("archive/runs/run.tar.gz"),
        &folder.join("run.tar.gz"),
    );
    expect(&w, &["--source", "folder", &folder.display().to_string()]);

    // An archive setting is read only by a Gateway install's build.
    if vulpine_cli::gateway_verbs::PRESENT {
        let mut w = world(true);
        w.archive = Some(w.path("archive"));
        expect(&w, &[]);
        // Set up but not there (an unmounted drive): a failure, never a quiet skip.
        w.archive = Some(w.path("unmounted"));
        fs::rename(w.path("root"), w.path("root-before")).unwrap();
        let (code, got) = w.json(&[]);
        assert_eq!(code, 1, "{got}");
        assert_eq!(got["models"][1]["outcome"], "failed");
    }
}

fn copy(from: &Path, to: &Path) {
    fs::copy(from, to).unwrap();
}
