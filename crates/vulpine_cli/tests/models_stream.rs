//! The `vulpine models fetch` progress stream, the dry run, the source folder and the catalog's
//! `requires` / `redistributable` / held rows, against fixtures only: a loopback HTTP server written here and files of
//! a few hundred KB in a temp folder. No real model is fetched and nothing is loaded.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};
use vulpine_cli::best_effort::note;
use vulpine_cli::models::{hex, partial_path, HeldWhy, Kind, Layout, Manifest, Pin, Requires};
use vulpine_cli::models_fetch::{fetch_all, FetchOptions, FetchState, Outcome, Progress};
use vulpine_cli::models_verbs::{self, ModelsEnv};

const SIZE: usize = 300_000;

fn body() -> Vec<u8> {
    (0..SIZE).map(|i| (i * 13 % 241) as u8).collect()
}

fn sha(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// How the fixture server answers request number `n` (from 0).
#[derive(Clone, Copy)]
enum Mode {
    /// Honour `Range: bytes=N-` with a 206.
    Ranges,
    /// The first response sends this many bytes and closes; every later one is a 503.
    CutThenDown(usize),
}

fn read_head(stream: &mut TcpStream) -> String {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        match stream.read(&mut byte) {
            Ok(1) => head.push(byte[0]),
            _ => break,
        }
    }
    String::from_utf8_lossy(&head).into_owned()
}

/// A loopback server for `content`; returns its URL and the request heads it saw.
fn serve(content: Vec<u8>, mode: Mode) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/blob.bin", listener.local_addr().unwrap());
    let heads = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&heads);
    std::thread::spawn(move || {
        for (n, stream) in listener.incoming().enumerate() {
            let Ok(mut stream) = stream else { continue };
            let head = read_head(&mut stream);
            let offset = head
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("range: bytes=")
                        .map(str::to_string)
                })
                .and_then(|r| r.trim_end_matches('-').parse::<usize>().ok())
                .unwrap_or(0);
            seen.lock().unwrap().push(head);
            let (status, cut) = match mode {
                Mode::CutThenDown(_) if n > 0 => {
                    note(
                        "write the fake 503",
                        stream.write_all(
                            b"HTTP/1.1 503 Service Unavailable\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                        ),
                    );
                    continue;
                }
                Mode::CutThenDown(at) => ("200 OK", at),
                Mode::Ranges => (
                    if offset > 0 {
                        "206 Partial Content"
                    } else {
                        "200 OK"
                    },
                    usize::MAX,
                ),
            };
            let rest = &content[offset..];
            let range = if offset > 0 {
                format!(
                    "content-range: bytes {offset}-{}/{}\r\n",
                    content.len() - 1,
                    content.len()
                )
            } else {
                String::new()
            };
            note(
                "write the fake response head",
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\ncontent-length: {}\r\n{range}connection: close\r\n\r\n",
                    rest.len()
                ),
            );
            note(
                "write the fake body",
                stream.write_all(&rest[..cut.min(rest.len())]),
            );
            note("flush the fake body", stream.flush());
            note(
                "close the fake connection",
                stream.shutdown(std::net::Shutdown::Both),
            );
        }
    });
    (url, heads)
}

fn pin(url: &str, sha256: &str) -> Pin {
    Pin {
        id: "tiny/blob.bin".into(),
        group: "tiny".into(),
        file: "blob.bin".into(),
        url: url.into(),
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
        allow_loopback_http: true,
        retry_delay: Duration::ZERO,
        free_space: |_| Ok(u64::MAX),
        hf_cache: None,
        ..FetchOptions::default()
    }
}

fn run(p: &Pin, root: &Path, opts: &FetchOptions) -> (Outcome, Vec<Progress>) {
    let mut events = Vec::new();
    let mut sink = |e: &Progress| events.push(e.clone());
    let out = fetch_all(&[p], &Layout::Root(root.to_path_buf()), opts, &mut sink).unwrap();
    (out.into_iter().next().unwrap().1, events)
}

fn states(events: &[Progress]) -> Vec<FetchState> {
    let mut out: Vec<FetchState> = Vec::new();
    for e in events {
        if out.last() != Some(&e.state) {
            out.push(e.state);
        }
    }
    out
}

#[test]
fn models_stream_reports_queued_downloading_verifying_done() {
    let tmp = tempfile::tempdir().unwrap();
    let content = body();
    let (url, _) = serve(content.clone(), Mode::Ranges);
    let (outcome, events) = run(&pin(&url, &sha(&content)), tmp.path(), &opts());
    assert!(matches!(outcome, Outcome::Fetched { .. }), "{outcome:?}");
    assert_eq!(
        states(&events),
        [
            FetchState::Queued,
            FetchState::Downloading,
            FetchState::Verifying,
            FetchState::Done
        ]
    );
    let done = events.last().unwrap();
    assert_eq!((done.got, done.total), (SIZE as u64, SIZE as u64));
    assert_eq!(
        (done.group.as_str(), done.file.as_str()),
        ("tiny", "blob.bin")
    );
    let line = done.to_json();
    assert_eq!(line["state"], "done");
    assert_eq!(line["bytes_done"], SIZE as u64);
    assert_eq!(line["model"], "tiny");
    // Downloading never goes backwards.
    let got: Vec<u64> = events
        .iter()
        .filter(|e| e.state == FetchState::Downloading)
        .map(|e| e.got)
        .collect();
    assert!(got.windows(2).all(|w| w[0] <= w[1]), "{got:?}");

    // A second run finds it at its pin: verifying (the hash), then done; nothing is queued.
    let (outcome, events) = run(&pin(&url, &sha(&content)), tmp.path(), &opts());
    assert!(matches!(outcome, Outcome::Present { .. }));
    assert_eq!(states(&events), [FetchState::Verifying, FetchState::Done]);
}

#[test]
fn models_stream_resumes_after_a_cut_in_the_next_run() {
    let tmp = tempfile::tempdir().unwrap();
    let content = body();
    let p0 = pin("", &sha(&content));
    let dest = Layout::Root(tmp.path().to_path_buf()).dest(&p0);

    let (cut_url, _) = serve(content.clone(), Mode::CutThenDown(120_000));
    let o = FetchOptions {
        attempts: 2,
        ..opts()
    };
    let (outcome, events) = run(&pin(&cut_url, &sha(&content)), tmp.path(), &o);
    assert!(
        matches!(
            outcome,
            Outcome::Failed {
                partial_bytes: 120_000,
                ..
            }
        ),
        "{outcome:?}"
    );
    let last = events.last().unwrap();
    assert_eq!((last.state, last.got), (FetchState::Failed, 120_000));
    let words = last.error.as_deref().unwrap();
    assert!(words.contains("rerun to resume"), "{words}");
    assert_eq!(fs::metadata(partial_path(&dest)).unwrap().len(), 120_000);
    assert!(!dest.exists());

    let (url, heads) = serve(content.clone(), Mode::Ranges);
    let (outcome, events) = run(&pin(&url, &sha(&content)), tmp.path(), &opts());
    assert!(
        matches!(
            outcome,
            Outcome::Fetched {
                resumed_from: 120_000,
                ..
            }
        ),
        "{outcome:?}"
    );
    let queued = &events[0];
    assert_eq!((queued.state, queued.got), (FetchState::Queued, 120_000));
    assert!(heads.lock().unwrap()[0]
        .to_ascii_lowercase()
        .contains("range: bytes=120000-"));
    assert_eq!(fs::read(&dest).unwrap(), content);
    assert!(!partial_path(&dest).exists());
}

#[test]
fn models_stream_refuses_a_wrong_sha256_with_words() {
    let tmp = tempfile::tempdir().unwrap();
    let content = body();
    let (url, _) = serve(content, Mode::Ranges);
    let p = pin(&url, &"0".repeat(64));
    let (outcome, events) = run(&p, tmp.path(), &opts());
    assert!(matches!(outcome, Outcome::Refused { .. }), "{outcome:?}");
    let last = events.last().unwrap();
    assert_eq!(last.state, FetchState::Failed);
    assert!(last
        .error
        .as_deref()
        .unwrap()
        .contains("does not match the pin"));
    assert!(states(&events).contains(&FetchState::Verifying));
    let dest = Layout::Root(tmp.path().to_path_buf()).dest(&p);
    assert!(!dest.exists() && !partial_path(&dest).exists());
}

#[test]
fn models_source_folder_is_read_under_the_same_sha256_rule() {
    let tmp = tempfile::tempdir().unwrap();
    let content = body();
    let folder = tmp.path().join("paired 100%");
    let mut p = pin("https://example.invalid/never-dialled.bin", &sha(&content));
    p.dir = Some("models/tiny".into());
    let root = tmp.path().join("root");
    let o = FetchOptions {
        source_folder: Some(folder.clone()),
        ..opts()
    };

    // Missing from the folder: failed, with where it looked.
    let (outcome, events) = run(&p, &root, &o);
    let Outcome::Failed { reason, .. } = &outcome else {
        panic!("{outcome:?}")
    };
    assert!(reason.contains("is not in the source folder"), "{reason}");
    assert!(events.last().unwrap().error.as_deref() == Some(reason.as_str()));

    // In the app's layout (<family>/<file>): fetched and verified.
    fs::create_dir_all(folder.join("tiny")).unwrap();
    fs::write(folder.join("tiny/blob.bin"), &content).unwrap();
    let (outcome, _) = run(&p, &root, &o);
    assert!(matches!(outcome, Outcome::Fetched { .. }), "{outcome:?}");
    assert_eq!(fs::read(root.join("tiny/blob.bin")).unwrap(), content);

    // Wrong bytes in the folder (the manifest's layout, <dir>/<file>): refused, nothing lands.
    let other = tmp.path().join("other");
    fs::create_dir_all(other.join("models/tiny")).unwrap();
    fs::write(other.join("models/tiny/blob.bin"), b"not the pinned bytes").unwrap();
    let root2 = tmp.path().join("root2");
    let o2 = FetchOptions {
        source_folder: Some(other),
        ..opts()
    };
    let mut short = p.clone();
    short.bytes = 20;
    let (outcome, _) = run(&short, &root2, &o2);
    assert!(matches!(outcome, Outcome::Refused { .. }), "{outcome:?}");
    assert!(!root2.join("tiny/blob.bin").exists());
}

fn verbs(args: &[&str]) -> (u8, Value, String) {
    let env = ModelsEnv {
        tty: false,
        stderr_tty: false,
        home: PathBuf::from("/nonexistent-home"),
        vars: Default::default(),
    };
    let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let mut progress = String::new();
    let out = models_verbs::run(&argv, &env, &mut |l: &str| progress.push_str(l));
    let value = serde_json::from_str(&out.stdout).unwrap_or(Value::Null);
    (out.code, value, progress)
}

/// A manifest of one fetchable `file://` row, one row whose sha256 waits for the operator and one that is not
/// redistributable; `source` holds the fetchable row's bytes.
fn manifest(dir: &Path, content: &[u8]) -> PathBuf {
    let source = dir.join("source.bin");
    fs::write(&source, content).unwrap();
    let text = format!(
        r#"[tiny]
[[tiny.models]]
file = "nested/blob.bin"
url = "file://{src}"
sha256 = "{sha}"
bytes = {n}
license = "MIT (fixture)"
requires = "required"
redistributable = true

[[tiny.models]]
file = "nested/meta.json"
url = "https://example.invalid/meta.json"
sha256 = "pending"
git_blob_sha1 = "{blob}"
bytes = 99
license = "MIT (fixture)"
requires = "required"
redistributable = true

[[model]]
name = "detector"
path = "detector/weights.bin"
sha256 = "{sha}"
bytes = 7
origin = "a fixture (CC-BY-NC-SA-4.0, not redistributed)"
requires = "optional"
redistributable = false
redistributable_reason = "convert it yourself"
"#,
        src = source.display(),
        sha = sha(content),
        n = content.len(),
        blob = "a".repeat(40),
    );
    let path = dir.join("models.toml");
    fs::write(&path, text).unwrap();
    path
}

#[test]
fn models_dry_run_lists_sizes_and_the_floor_and_moves_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let content = body();
    let m = manifest(tmp.path(), &content);
    let m = m.to_str().unwrap();
    let root = tmp.path().join("root");
    let r = root.to_str().unwrap();

    let (code, plan, _) = verbs(&[
        "fetch",
        "--requires",
        "required",
        "--dry-run",
        "--manifest",
        m,
        "--root",
        r,
    ]);
    assert_eq!(code, 0, "{plan}");
    assert_eq!(plan["schema"], "vulpine.models-plan.v1");
    assert_eq!(plan["dry_run"], true);
    assert_eq!(plan["models"][0]["id"], "tiny/nested/blob.bin");
    assert_eq!(plan["models"][0]["state"], "missing");
    assert_eq!(plan["models"][0]["bytes_to_fetch"], SIZE as u64);
    assert_eq!(plan["bytes_to_fetch"], SIZE as u64);
    assert_eq!(plan["held"][0]["state"], "pending");
    assert_eq!(
        plan["held"].as_array().unwrap().len(),
        1,
        "the optional row is not required"
    );
    assert!(plan["free_bytes"].as_u64().unwrap() > 0);
    assert!(!root.exists(), "a dry run writes nothing");

    // A partial download counts only what is left.
    let dest = root.join("tiny/nested/blob.bin");
    fs::create_dir_all(dest.parent().unwrap()).unwrap();
    fs::write(partial_path(&dest), &content[..100_000]).unwrap();
    let (_, plan, _) = verbs(&[
        "fetch",
        "tiny/nested/blob.bin",
        "--dry-run",
        "--manifest",
        m,
        "--root",
        r,
    ]);
    assert_eq!(plan["models"][0]["state"], "partial");
    assert_eq!(plan["bytes_to_fetch"], (SIZE - 100_000) as u64);

    // Under the floor the plan says so in words (and still moves nothing).
    let (code, plan, _) = verbs(&[
        "fetch",
        "tiny",
        "--dry-run",
        "--min-free-gib",
        "1048576",
        "--manifest",
        m,
        "--root",
        r,
    ]);
    assert_eq!(code, 0);
    assert_eq!(plan["floor_ok"], false);
    assert!(plan["reason"].as_str().unwrap().starts_with("disk floor:"));
    assert_eq!(fs::metadata(partial_path(&dest)).unwrap().len(), 100_000);
}

#[test]
fn models_held_rows_are_listed_with_words_and_a_pending_one_fails_the_fetch() {
    let tmp = tempfile::tempdir().unwrap();
    let content = body();
    let m = manifest(tmp.path(), &content);
    let m = m.to_str().unwrap();
    let r = tmp.path().join("root");
    let r = r.to_str().unwrap();

    let (code, list, _) = verbs(&["list", "--manifest", m, "--root", r]);
    assert_eq!(code, 0);
    assert_eq!(list["models"][0]["requires"], "required");
    let held: Vec<(&str, &str)> = list["held"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| (h["id"].as_str().unwrap(), h["state"].as_str().unwrap()))
        .collect();
    assert_eq!(
        held,
        [
            ("detector/weights.bin", "not_redistributable"),
            ("tiny/nested/meta.json", "pending")
        ]
    );

    let (code, fetched, stream) = verbs(&[
        "fetch",
        "tiny",
        "--manifest",
        m,
        "--root",
        r,
        "--no-hf-cache",
    ]);
    assert_eq!(code, 1, "a pending row leaves the bundle incomplete");
    assert_eq!(fetched["models"][0]["outcome"], "fetched");
    assert_eq!(fetched["held"][0]["id"], "tiny/nested/meta.json");
    let lines: Vec<Value> = stream
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let failed = lines
        .iter()
        .find(|l| l["file"] == "nested/meta.json")
        .unwrap();
    assert_eq!(failed["state"], "failed");
    assert!(failed["error"].as_str().unwrap().contains("not known yet"));
    assert_eq!(lines.last().unwrap()["state"], "done");

    // A not-redistributable row selected by its level is reported, not a failure.
    let (code, fetched, _) = verbs(&[
        "fetch",
        "--requires",
        "optional",
        "--manifest",
        m,
        "--root",
        r,
    ]);
    assert_eq!(code, 0, "{fetched}");
    assert_eq!(fetched["held"][0]["state"], "not_redistributable");
    assert_eq!(
        verbs(&["fetch", "--requires", "sometimes", "--manifest", m]).0,
        64
    );
    assert_eq!(
        verbs(&["verify", "--requires", "required", "--manifest", m]).0,
        64
    );
    assert_eq!(
        verbs(&["fetch", "--source", "drive", "--manifest", m]).0,
        64
    );
    let (code, missing, _) = verbs(&[
        "fetch",
        "tiny",
        "--source",
        "folder",
        "/nonexistent-folder",
        "--manifest",
        m,
    ]);
    assert_eq!(code, 1);
    assert!(missing["error"].as_str().unwrap().contains("not a folder"));
}

#[test]
fn models_manifest_refuses_a_dot_dot_path_a_bad_level_and_a_reasonless_refusal() {
    let text = "[x]\n[[x.models]]\nfile = \"a/../b.bin\"\nurl = \"https://example.invalid/b\"\nsha256 = \"pending\"\nbytes = 1\nlicense = \"MIT\"\nrequires = \"maybe\"\nredistributable = false\n";
    let err = Manifest::parse(text).unwrap_err().0;
    for needle in [
        "plain path segments",
        "required, optional, shadow or first_use",
        "needs a redistributable_reason",
    ] {
        assert!(err.contains(needle), "{needle} in {err}");
    }
}

#[test]
fn models_embedded_catalog_pins_the_parakeet_bundle_and_the_staged_models() {
    let m = Manifest::embedded().unwrap();
    let parakeet: Vec<&Pin> = m.pins.iter().filter(|p| p.group == "parakeet").collect();
    let pending: Vec<_> = m
        .held
        .iter()
        .filter(|h| h.why == HeldWhy::Pending)
        .collect();
    // The Parakeet bundle, every file pinned (none held), the folders directly in the bundle dir.
    assert_eq!(parakeet.len(), 20);
    assert!(pending.is_empty(), "{pending:?}");
    assert!(m.unpinned.iter().all(|u| u.group != "parakeet"));
    let weight = m
        .pins
        .iter()
        .find(|p| p.id == "parakeet/encoder.mlmodelc/weights/weight.bin")
        .unwrap();
    assert_eq!(weight.bytes, 594_211_328);
    assert!(weight
        .url
        .ends_with("/Encoder_v2.mlmodelc/weights/weight.bin"));
    let home = Path::new("/h");
    // `<bundle_dir>/encoder.mlmodelc/weights/weight.bin`, where the gateway loads it.
    assert_eq!(
        Layout::Manifest { prefix: home.into() }.dest(weight),
        PathBuf::from("/h/Library/Application Support/Foxline/models/parakeet-v3-coreml/encoder.mlmodelc/weights/weight.bin")
    );

    let cuelight = m.pins.iter().find(|p| p.group == "cuelight-nano").unwrap();
    assert_eq!(cuelight.requires, Requires::Required);
    assert_eq!(
        Layout::Manifest {
            prefix: home.into()
        }
        .dest(cuelight),
        PathBuf::from(
            "/h/Library/Application Support/Foxline/models/cuelight-nano/cuelight-nano.onnx"
        )
    );
    let detector: Vec<_> = m
        .held
        .iter()
        .filter(|h| h.group == "sound-detector")
        .collect();
    assert_eq!(detector.len(), 3);
    assert!(detector
        .iter()
        .all(|h| h.why == HeldWhy::NotRedistributable && h.reason.contains("convert it yourself")));

    let required = m.choose(&[], Some(Requires::Required)).unwrap();
    let groups: std::collections::BTreeSet<&str> =
        required.pins.iter().map(|p| p.group.as_str()).collect();
    assert_eq!(
        groups.into_iter().collect::<Vec<_>>(),
        ["cuelight-nano", "tts"],
        "setup fetches CueLight and the voice; Parakeet waits for the first spoken turn"
    );
    let first_use = m.choose(&[], Some(Requires::FirstUse)).unwrap();
    let late: std::collections::BTreeSet<&str> =
        first_use.pins.iter().map(|p| p.group.as_str()).collect();
    // The stock Phonon voice's files are fetched at the gateway's first run too.
    assert_eq!(
        late.into_iter().collect::<Vec<_>>(),
        ["parakeet", "xn-ptts-phonon"]
    );
    assert!(m
        .choose(&[], Some(Requires::Shadow))
        .unwrap()
        .pins
        .iter()
        .all(|p| p.group == "decision"));
}
