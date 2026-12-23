//! `vulpine models fetch --source reach`, models from a paired gateway. The reach transfer is
//! faked here (it writes the pack and its receipt as `vulpine-reach blobs fetch` does); the real transfer is
//! tested in the reach library. Tiny generated fixture files only: no real model, nothing loaded, no network.
//!
//! The case that matters: `a_reach_fetched_model_with_the_right_blake3_but_the_wrong_sha256_is_refused`: the transport's
//! BLAKE3 says the bytes arrived as the gateway sent them, and that is not the trust anchor; the manifest's sha256 is.

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;
use sha2::{Digest, Sha256};
use vulpine_cli::models::{hex, Kind, Layout, Pin, Requires};
use vulpine_cli::models_fetch::{FetchOptions, FetchState, Outcome, Progress};
use vulpine_cli::models_reach::{
    fetch_over_reach, receipt_path, staging, ReachProgress, ReachTransfer, PACK_ID,
};

const SIZE: usize = 1000;

/// The bytes the gateway sends: `(i * 7) % 251`.
fn sent() -> Vec<u8> {
    (0..SIZE).map(|i| (i * 7 % 251) as u8).collect()
}

/// BLAKE3 of [`sent`], read once with a reference implementation checked against the official BLAKE3 test vectors
/// (inputs of 0, 1 and 1023 bytes); the receipt carries it as `vulpine-reach` writes it.
const SENT_BLAKE3: &str = "90efbe734bb8adacfe512443dc45cae7efdde5d1848157b29cf1489d25af0933";

fn sha(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn pin(sha256: &str) -> Pin {
    Pin {
        id: "tiny/blob.bin".into(),
        group: "tiny".into(),
        file: "blob.bin".into(),
        url: "https://example.invalid/blob.bin".into(),
        sha256: sha256.into(),
        bytes: SIZE as u64,
        license: "MIT (fixture)".into(),
        dir: None,
        kind: Kind::File,
        requires: Requires::Required,
        redistributable: true,
        redistributable_reason: None,
    }
}

fn opts() -> FetchOptions {
    FetchOptions {
        free_space: |_| Ok(u64::MAX),
        hf_cache: None,
        ..FetchOptions::default()
    }
}

/// A transfer that writes `files` into the pack folder with a receipt, as `vulpine-reach blobs fetch` does.
struct Fake {
    files: Vec<(String, Vec<u8>, String)>,
    calls: Cell<u32>,
    fail: Option<String>,
}

impl Fake {
    fn sending(files: Vec<(&str, Vec<u8>, &str)>) -> Fake {
        Fake {
            files: files
                .into_iter()
                .map(|(n, b, h)| (n.to_string(), b, h.to_string()))
                .collect(),
            calls: Cell::new(0),
            fail: None,
        }
    }
}

impl ReachTransfer for Fake {
    fn fetch(
        &self,
        ticket: &str,
        into: &Path,
        progress: &mut dyn FnMut(ReachProgress),
    ) -> Result<PathBuf, String> {
        assert_eq!(ticket, "blobfixtureticket");
        self.calls.set(self.calls.get() + 1);
        if let Some(why) = &self.fail {
            return Err(why.clone());
        }
        let total: u64 = self.files.iter().map(|(_, b, _)| b.len() as u64).sum();
        progress(ReachProgress { done: 0, total });
        for (name, bytes, _) in &self.files {
            let path = into.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        progress(ReachProgress { done: total, total });
        let receipt = json!({
            "schema": "vulpine.reach.blobs-receipt.v1",
            "label": "models",
            "root": "f".repeat(64),
            "files": self.files.iter().map(|(n, b, h)| json!({"name": n, "bytes": b.len(), "blake3": h})).collect::<Vec<_>>(),
            "bytes": total,
            "seconds": 0.01,
            "transferred_bytes": total,
            "resumed_bytes": 0,
        });
        let path = receipt_path(into);
        fs::write(&path, receipt.to_string()).unwrap();
        Ok(path)
    }
}

fn run(p: &Pin, root: &Path, fake: &Fake) -> (Outcome, Vec<Progress>) {
    let mut events = Vec::new();
    let mut out = fetch_over_reach(
        &[p],
        &Layout::Root(root.to_path_buf()),
        &opts(),
        "blobfixtureticket",
        fake,
        &mut |e| events.push(e.clone()),
    )
    .expect("the floor passes");
    (out.remove(0).1, events)
}

#[test]
fn a_reach_fetched_model_with_the_right_blake3_but_the_wrong_sha256_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    // The manifest pins other bytes of the same size: what the gateway holds is not what the manifest names.
    let pinned: Vec<u8> = sent().iter().map(|b| b ^ 0x5a).collect();
    let p = pin(&sha(&pinned));
    let fake = Fake::sending(vec![("tiny/blob.bin", sent(), SENT_BLAKE3)]);
    let (outcome, events) = run(&p, &root, &fake);
    match &outcome {
        Outcome::Refused { reason } => {
            assert!(reason.contains(&sha(&sent())), "{reason}");
            assert!(reason.contains(&p.sha256), "{reason}");
            assert!(reason.contains("BLAKE3"), "{reason}");
            assert!(reason.contains(SENT_BLAKE3), "{reason}");
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    assert!(
        !root.join("tiny/blob.bin").exists(),
        "nothing lands at the dest"
    );
    assert!(
        !staging(&Layout::Root(root.clone())).exists(),
        "the pack folder is removed"
    );
    assert!(!receipt_path(&staging(&Layout::Root(root.clone()))).exists());
    let last = events.last().unwrap();
    assert_eq!(
        (last.id.as_str(), last.state),
        ("tiny/blob.bin", FetchState::Failed)
    );
}

#[test]
fn a_reach_fetched_model_at_its_pin_moves_into_place_with_progress() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    let p = pin(&sha(&sent()));
    let fake = Fake::sending(vec![
        ("tiny/blob.bin", sent(), SENT_BLAKE3),
        ("other/extra.bin", vec![1, 2, 3], "0".repeat(64).as_str()),
    ]);
    let (outcome, events) = run(&p, &root, &fake);
    assert!(matches!(outcome, Outcome::Fetched { .. }), "{outcome:?}");
    assert_eq!(fs::read(root.join("tiny/blob.bin")).unwrap(), sent());
    assert!(
        !root.join("other/extra.bin").exists(),
        "only selected pins land"
    );
    assert!(!staging(&Layout::Root(root.clone())).exists());
    let pack: Vec<&Progress> = events.iter().filter(|e| e.id == PACK_ID).collect();
    assert!(
        pack.iter()
            .any(|e| e.state == FetchState::Downloading && e.got == e.total && e.total > 0),
        "{pack:?}"
    );
    let mine: Vec<FetchState> = events
        .iter()
        .filter(|e| e.id == p.id)
        .map(|e| e.state)
        .collect();
    assert_eq!(mine.first(), Some(&FetchState::Queued));
    assert!(mine.contains(&FetchState::Verifying));
    assert_eq!(mine.last(), Some(&FetchState::Done));
    // A second run finds it present and starts no transfer.
    let (again, _) = run(&p, &root, &fake);
    assert!(matches!(again, Outcome::Present { .. }), "{again:?}");
    assert_eq!(fake.calls.get(), 1);
}

#[test]
fn a_pack_left_by_an_interrupted_run_is_used_before_a_new_transfer() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    let p = pin(&sha(&sent()));
    let layout = Layout::Root(root.clone());
    let left = staging(&layout);
    fs::create_dir_all(left.join("tiny")).unwrap();
    fs::write(left.join("tiny/blob.bin"), sent()).unwrap();
    let fake = Fake::sending(Vec::new());
    let (outcome, _) = run(&p, &root, &fake);
    assert!(matches!(outcome, Outcome::Fetched { .. }), "{outcome:?}");
    assert_eq!(fake.calls.get(), 0, "no transfer was needed");
    assert!(!left.exists());
}

#[test]
fn a_cut_reach_transfer_fails_the_missing_files_and_keeps_nothing_at_the_dest() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    let p = pin(&sha(&sent()));
    let mut fake = Fake::sending(Vec::new());
    fake.fail = Some("blobs fetch: transfer: cut after 512 bytes".into());
    let (outcome, _) = run(&p, &root, &fake);
    match &outcome {
        Outcome::Failed { reason, .. } => {
            assert!(reason.contains("cut after 512 bytes"), "{reason}");
            assert!(reason.contains("rerun"), "{reason}");
        }
        other => panic!("expected a failure, got {other:?}"),
    }
    assert!(!root.join("tiny/blob.bin").exists());
}

#[test]
fn the_reach_floor_counts_the_transfer_twice() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    let p = pin(&sha(&sent()));
    let fake = Fake::sending(vec![("tiny/blob.bin", sent(), SENT_BLAKE3)]);
    let tight = FetchOptions {
        free_space: |_| Ok(2 * SIZE as u64 - 1),
        min_free_bytes: 0,
        hf_cache: None,
        ..FetchOptions::default()
    };
    let refused = fetch_over_reach(
        &[&p],
        &Layout::Root(root.clone()),
        &tight,
        "blobfixtureticket",
        &fake,
        &mut |_| {},
    )
    .expect_err("the floor refuses");
    assert_eq!(refused.needed, 2 * SIZE as u64);
    assert_eq!(fake.calls.get(), 0, "nothing moved");
}

/// A one-row manifest: `tiny/blob.bin` pinned at `sha256`.
fn one_row_manifest(dir: &Path, sha256: &str) -> PathBuf {
    let text = format!(
        r#"[tiny]
[[tiny.models]]
file = "blob.bin"
url = "https://example.invalid/blob.bin"
sha256 = "{sha256}"
bytes = {SIZE}
license = "MIT (fixture)"
requires = "required"
redistributable = true
"#
    );
    let path = dir.join("models.toml");
    fs::write(&path, text).unwrap();
    path
}

/// A fake `vulpine-reach` at an absolute path in its own folder (never a bare name on PATH): it reads the ticket from
/// stdin, copies `source` into the pack as `tiny/blob.bin`, prints one progress line and the receipt's path; or, with
/// `refuse`, exits 1 with the helper's words.
fn fake_helper(dir: &Path, source: &Path, refuse: Option<&str>) -> PathBuf {
    let body = match refuse {
        Some(words) => format!("echo 'vulpine-reach: {words}' >&2\nexit 1\n"),
        None => format!(
            r#"read ticket
[ "$ticket" = "blobfixtureticket" ] || {{ echo "vulpine-reach: blobs fetch: not a ticket" >&2; exit 2; }}
[ "$1 $2 $3 $4 $6" = "blobs fetch - --into --progress-json" ] || {{ echo "vulpine-reach: bad argv $*" >&2; exit 64; }}
into="$5"
mkdir -p "$into/tiny"
cp '{src}' "$into/tiny/blob.bin"
echo '{{"event":"reach_progress","bytes_done":{SIZE},"bytes_total":{SIZE}}}' >&2
echo '{{"schema":"vulpine.reach.blobs-receipt.v1","label":"models","files":[{{"name":"tiny/blob.bin","bytes":{SIZE},"blake3":"{SENT_BLAKE3}"}}]}}' > "$into.blobs-receipt.json"
echo "vulpine-reach: fetched models: 1 files" >&2
echo "$into.blobs-receipt.json"
"#,
            src = source.display()
        ),
    };
    let path = dir.join("vulpine-reach");
    fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
    let mut perms = fs::metadata(&path).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
    fs::set_permissions(&path, perms).unwrap();
    path
}

fn verbs_fetch(manifest: &Path, root: &Path, helper: &Path) -> (u8, serde_json::Value, String) {
    let env = vulpine_cli::models_verbs::ModelsEnv {
        tty: false,
        stderr_tty: false,
        home: PathBuf::from("/nonexistent-home"),
        vars: Default::default(),
    };
    let argv: Vec<String> = [
        "fetch",
        "tiny",
        "--manifest",
        &manifest.to_string_lossy(),
        "--root",
        &root.to_string_lossy(),
        "--source",
        "reach",
        "blobfixtureticket",
        "--reach-helper",
        &helper.to_string_lossy(),
        "--min-free-gib",
        "0",
        "--json",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let mut progress = String::new();
    let out = vulpine_cli::models_verbs::run(&argv, &env, &mut |l: &str| progress.push_str(l));
    let value = serde_json::from_str(&out.stdout).unwrap_or(serde_json::Value::Null);
    (out.code, value, progress)
}

#[test]
fn models_fetch_source_reach_runs_the_helper_and_streams_its_progress() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("sent.bin");
    fs::write(&source, sent()).unwrap();
    let bin = tmp.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let helper = fake_helper(&bin, &source, None);
    let root = tmp.path().join("models");

    let manifest = one_row_manifest(tmp.path(), &sha(&sent()));
    let (code, value, progress) = verbs_fetch(&manifest, &root, &helper);
    assert_eq!(code, 0, "{value} {progress}");
    assert_eq!(value["source"], "reach", "the ticket is never echoed");
    assert_eq!(value["models"][0]["outcome"], "fetched");
    assert_eq!(fs::read(root.join("tiny/blob.bin")).unwrap(), sent());
    let lines: Vec<serde_json::Value> = progress
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(
        lines
            .iter()
            .any(|l| l["id"] == PACK_ID && l["state"] == "downloading" && l["bytes_done"] == SIZE),
        "{progress}"
    );
    assert!(!progress.contains("blobfixtureticket"));

    // The same pack against a manifest pinning other bytes: refused, nothing lands.
    let other = tmp.path().join("models2");
    let pinned: Vec<u8> = sent().iter().map(|b| b ^ 1).collect();
    let manifest = one_row_manifest(tmp.path(), &sha(&pinned));
    let (code, value, _) = verbs_fetch(&manifest, &other, &helper);
    assert_eq!(code, 1, "{value}");
    assert_eq!(value["models"][0]["outcome"], "refused");
    assert!(!other.join("tiny/blob.bin").exists());

    // The helper's refusal (blobs off on this machine) reaches the outcome in its own words.
    let off = fake_helper(
        &bin,
        &source,
        Some("blobs fetch: [reach] blobs is not true on this machine"),
    );
    let manifest = one_row_manifest(tmp.path(), &sha(&sent()));
    let (code, value, _) = verbs_fetch(&manifest, &tmp.path().join("models3"), &off);
    assert_eq!(code, 1, "{value}");
    let reason = value["models"][0]["reason"].as_str().unwrap();
    assert!(reason.contains("[reach] blobs is not true"), "{reason}");
}

/// A helper that fills its stdout before it says anything on stderr is read on both pipes at once: the fetch answers
/// (here with a refusal, the receipt's path being lost in the noise) and never waits on a full pipe.
#[test]
fn models_a_helper_that_fills_stdout_first_does_not_hang_the_fetch() {
    use vulpine_cli::models_reach::{HelperTransfer, ReachTransfer};
    let tmp = tempfile::tempdir().unwrap();
    let helper = tmp.path().join("vulpine-reach");
    fs::write(
        &helper,
        "#!/bin/sh\nread ticket\ni=0\nwhile [ $i -lt 4000 ]; do\n  echo \"0123456789012345678901234567890123456789012345678901234567890123456789\"\n  i=$((i+1))\ndone\necho 'vulpine-reach: too much to say' >&2\nexit 1\n",
    )
    .unwrap();
    let mut perms = fs::metadata(&helper).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
    fs::set_permissions(&helper, perms).unwrap();
    let into = tmp.path().join("pack");
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let got = HelperTransfer { binary: helper }.fetch("blobfixtureticket", &into, &mut |_| {});
        let _sent = tx.send(got);
    });
    let got = rx
        .recv_timeout(std::time::Duration::from_secs(60))
        .expect("the fetch waits on a full pipe");
    assert_eq!(got.unwrap_err(), "too much to say");
}
