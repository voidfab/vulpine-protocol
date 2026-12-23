//! `vulpine models` against fixtures only: a loopback HTTP server written here (Range, a dropped
//! connection, a server that ignores Range) and `file://` files of a few hundred KB. No real model is fetched and
//! nothing is loaded.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};
use vulpine_cli::best_effort::note;
use vulpine_cli::models::{
    hex, partial_path, Kind, Layout, Manifest, Pin, Requires, State, EMBEDDED_MANIFEST,
};
use vulpine_cli::models_fetch::{fetch_all, FetchOptions, Outcome, Progress};
use vulpine_cli::models_plan::plan;
use vulpine_cli::models_verbs::{self, ModelsEnv};
use vulpine_cli::runner::spawn_serialized;

#[path = "support/isolated.rs"]
mod isolated;

const SIZE: usize = 600_000;

fn body() -> Vec<u8> {
    (0..SIZE).map(|i| (i * 7 % 251) as u8).collect()
}

fn sha(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

#[derive(Clone, Copy)]
enum Mode {
    /// Honour `Range: bytes=N-` with a 206.
    Ranges,
    /// Answer every request with the whole body (200).
    IgnoreRange,
    /// The first response promises the whole body and closes after this many bytes; later ones honour Range.
    DropFirstAt(usize),
    /// Every response promises the whole body (200) and closes after this many bytes.
    AlwaysCutAt(usize),
}

struct Fixture {
    url: String,
    requests: Arc<Mutex<Vec<String>>>,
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

fn serve(content: Vec<u8>, mode: Mode) -> Fixture {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/blob.bin", listener.local_addr().unwrap());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);
    std::thread::spawn(move || {
        for (n, stream) in listener.incoming().enumerate() {
            let Ok(mut stream) = stream else { continue };
            let head = read_head(&mut stream);
            let range = head
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("range: bytes=")
                        .map(str::to_string)
                })
                .and_then(|r| r.trim_end_matches('-').parse::<usize>().ok());
            seen.lock().unwrap().push(head);
            let honour = match mode {
                Mode::Ranges => true,
                Mode::IgnoreRange | Mode::AlwaysCutAt(_) => false,
                Mode::DropFirstAt(_) => n > 0,
            };
            let start = if honour { range.unwrap_or(0) } else { 0 };
            let (status, extra) = if honour && range.is_some() {
                (
                    "206 Partial Content",
                    format!(
                        "Content-Range: bytes {start}-{}/{}\r\n",
                        content.len() - 1,
                        content.len()
                    ),
                )
            } else {
                ("200 OK", String::new())
            };
            let rest = &content[start..];
            note(
                "write the fake response head",
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n",
                    rest.len()
                ),
            );
            let cut = match mode {
                Mode::DropFirstAt(at) if n == 0 => at,
                Mode::AlwaysCutAt(at) => at,
                _ => rest.len(),
            };
            note("write the fake body", stream.write_all(&rest[..cut]));
            note("flush the fake body", stream.flush());
            note(
                "close the fake connection",
                stream.shutdown(std::net::Shutdown::Both),
            );
        }
    });
    Fixture { url, requests }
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

fn run_fetch(p: &Pin, root: &Path, opts: &FetchOptions) -> (Outcome, Vec<Progress>) {
    let mut events = Vec::new();
    let mut sink = |e: &Progress| events.push(e.clone());
    let out = fetch_all(&[p], &Layout::Root(root.to_path_buf()), opts, &mut sink).unwrap();
    (out.into_iter().next().unwrap().1, events)
}

#[test]
fn models_bad_digest_is_refused_and_the_partial_removed() {
    let tmp = tempfile::tempdir().unwrap();
    let fixture = serve(body(), Mode::Ranges);
    let p = pin(&fixture.url, &"0".repeat(64));
    let (outcome, _) = run_fetch(&p, tmp.path(), &opts());
    let Outcome::Refused { reason } = &outcome else {
        panic!("{outcome:?}")
    };
    assert!(reason.contains("does not match the pin"), "{reason}");
    let dest = Layout::Root(tmp.path().into()).dest(&p);
    assert!(!dest.exists());
    assert!(!partial_path(&dest).exists(), "the partial is removed");
}

#[test]
fn models_resumed_download_completes_from_a_kept_partial() {
    let tmp = tempfile::tempdir().unwrap();
    let content = body();
    let fixture = serve(content.clone(), Mode::Ranges);
    let p = pin(&fixture.url, &sha(&content));
    let dest = Layout::Root(tmp.path().into()).dest(&p);
    fs::create_dir_all(dest.parent().unwrap()).unwrap();
    fs::write(partial_path(&dest), &content[..250_000]).unwrap();
    let (outcome, events) = run_fetch(&p, tmp.path(), &opts());
    assert_eq!(
        outcome,
        Outcome::Fetched {
            path: dest.clone(),
            resumed_from: 250_000
        }
    );
    assert_eq!(fs::read(&dest).unwrap(), content);
    assert!(!partial_path(&dest).exists());
    let requests = fixture.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert!(requests[0]
        .to_ascii_lowercase()
        .contains("range: bytes=250000-"));
    assert!(requests[0].contains("vulpine-models/"), "the User-Agent");
    assert_eq!(events.first().unwrap().got, 250_000);
    assert_eq!(events.last().unwrap().got, SIZE as u64);
}

#[test]
fn models_dropped_connection_is_resumed_in_the_same_run() {
    let tmp = tempfile::tempdir().unwrap();
    let content = body();
    let fixture = serve(content.clone(), Mode::DropFirstAt(100_000));
    let p = pin(&fixture.url, &sha(&content));
    let (outcome, _) = run_fetch(&p, tmp.path(), &opts());
    assert!(matches!(outcome, Outcome::Fetched { .. }), "{outcome:?}");
    let requests = fixture.requests.lock().unwrap();
    assert_eq!(requests.len(), 2, "{requests:?}");
    assert!(requests[1]
        .to_ascii_lowercase()
        .contains("range: bytes=100000-"));
}

#[test]
fn models_server_ignoring_range_starts_over() {
    let tmp = tempfile::tempdir().unwrap();
    let content = body();
    let fixture = serve(content.clone(), Mode::IgnoreRange);
    let p = pin(&fixture.url, &sha(&content));
    let dest = Layout::Root(tmp.path().into()).dest(&p);
    fs::create_dir_all(dest.parent().unwrap()).unwrap();
    fs::write(partial_path(&dest), &content[..1000]).unwrap();
    let (outcome, _) = run_fetch(&p, tmp.path(), &opts());
    assert_eq!(
        outcome,
        Outcome::Fetched {
            path: dest.clone(),
            resumed_from: 0
        }
    );
    assert_eq!(fs::read(&dest).unwrap(), content);
}

#[test]
fn models_disk_floor_refuses_before_any_byte_moves() {
    let tmp = tempfile::tempdir().unwrap();
    let content = body();
    let fixture = serve(content.clone(), Mode::Ranges);
    let p = pin(&fixture.url, &sha(&content));
    let o = FetchOptions {
        free_space: |_| Ok(3 << 30),
        min_free_bytes: 3 << 30,
        ..opts()
    };
    let mut sink = |_: &Progress| {};
    let refused = fetch_all(
        &[&p],
        &Layout::Root(tmp.path().join("models")),
        &o,
        &mut sink,
    )
    .unwrap_err();
    assert_eq!(refused.needed, SIZE as u64);
    assert_eq!(refused.free, 3 << 30);
    assert_eq!(refused.folder, tmp.path(), "the nearest existing folder");
    assert!(refused.message().starts_with("disk floor:"));
    assert!(fixture.requests.lock().unwrap().is_empty());
    assert!(!tmp.path().join("models").exists());
}

#[test]
fn models_present_file_is_kept_and_a_wrong_one_never_replaced() {
    let tmp = tempfile::tempdir().unwrap();
    let content = body();
    let fixture = serve(content.clone(), Mode::Ranges);
    let p = pin(&fixture.url, &sha(&content));
    let dest = Layout::Root(tmp.path().into()).dest(&p);
    fs::create_dir_all(dest.parent().unwrap()).unwrap();
    fs::write(&dest, &content).unwrap();
    let (outcome, _) = run_fetch(&p, tmp.path(), &opts());
    assert_eq!(outcome, Outcome::Present { path: dest.clone() });
    fs::write(&dest, b"someone else's file").unwrap();
    let (outcome, _) = run_fetch(&p, tmp.path(), &opts());
    assert!(
        matches!(&outcome, Outcome::Refused { reason } if reason.contains("never replaced")),
        "{outcome:?}"
    );
    assert_eq!(fs::read(&dest).unwrap(), b"someone else's file");
    assert!(fixture.requests.lock().unwrap().is_empty());
}

#[test]
fn models_reuse_a_hugging_face_cache_file_in_place() {
    let tmp = tempfile::tempdir().unwrap();
    let content = body();
    let rev = "c".repeat(40);
    let url = format!("https://huggingface.co/Org/Repo/resolve/{rev}/blob.bin");
    let cache = tmp.path().join("hub");
    let cached = cache.join(format!("models--Org--Repo/snapshots/{rev}/blob.bin"));
    fs::create_dir_all(cached.parent().unwrap()).unwrap();
    fs::write(&cached, &content).unwrap();
    let before = fs::metadata(&cached).unwrap().modified().unwrap();
    let p = pin(&url, &sha(&content));
    let root = tmp.path().join("models");
    // Never the network: a miss would read this absent file instead of the pinned https URL.
    let absent = format!("file://{}", tmp.path().join("absent.bin").display());
    let sources: std::collections::BTreeMap<String, String> =
        [("tiny/blob.bin".to_string(), absent.clone())].into();
    let o = FetchOptions {
        hf_cache: Some(cache.clone()),
        sources: sources.clone(),
        ..opts()
    };
    let (outcome, _) = run_fetch(&p, &root, &o);
    assert_eq!(
        outcome,
        Outcome::Reused {
            path: cached.clone()
        }
    );
    let layout = Layout::Root(root.clone());
    let state = State::read(&layout.state_file());
    assert_eq!(state.reused["tiny/blob.bin"].path, cached);
    assert_eq!(
        vulpine_cli::models::effective_path(&p, &layout, &state),
        cached
    );
    assert!(!layout.dest(&p).exists(), "no second copy");
    assert_eq!(fs::read(&cached).unwrap(), content);
    assert_eq!(fs::metadata(&cached).unwrap().modified().unwrap(), before);
    // A cache file at another digest is not reused: the fetch falls through to the (absent) source.
    let wrong = tmp.path().join("hub2");
    let wrong_file = wrong.join(format!("models--Org--Repo/snapshots/{rev}/blob.bin"));
    fs::create_dir_all(wrong_file.parent().unwrap()).unwrap();
    fs::write(&wrong_file, vec![0u8; SIZE]).unwrap();
    let root2 = tmp.path().join("models2");
    let o2 = FetchOptions {
        hf_cache: Some(wrong),
        sources,
        ..opts()
    };
    let (outcome, _) = run_fetch(&p, &root2, &o2);
    assert!(matches!(outcome, Outcome::Failed { .. }), "{outcome:?}");
    assert!(State::read(&Layout::Root(root2).state_file())
        .reused
        .is_empty());
}

#[test]
fn models_embedded_manifest_pins_every_fetchable_model_with_a_license() {
    let manifest = Manifest::parse(EMBEDDED_MANIFEST).unwrap();
    let ids: Vec<&str> = manifest.pins.iter().map(|p| p.id.as_str()).collect();
    for id in [
        "tts/qwen-talker-0.6b-base-Q8_0.gguf",
        "tts/qwen-tokenizer-12hz-Q8_0.gguf",
        "tts-bank/qwen-talker-1.7b-customvoice-Q8_0.gguf",
        "wyoming-kokoro/kokoro-v1.0.onnx",
        "wyoming-kokoro/voices-v1.0.bin",
    ] {
        assert!(ids.contains(&id), "{id} in {ids:?}");
    }
    assert!(manifest.pins.iter().all(|p| !p.license.is_empty()));
    let unpinned: Vec<&str> = manifest.unpinned.iter().map(|u| u.group.as_str()).collect();
    assert_eq!(unpinned, ["decision"]);
    let default: Vec<&str> = manifest
        .select(&[])
        .unwrap()
        .iter()
        .map(|p| p.id.as_str())
        .collect();
    assert_eq!(
        default[..2],
        [
            "tts/qwen-talker-0.6b-base-Q8_0.gguf",
            "tts/qwen-tokenizer-12hz-Q8_0.gguf"
        ]
    );
    // The default is every pin of the default groups and no other.
    let of_groups: Vec<&str> = manifest
        .pins
        .iter()
        .filter(|p| vulpine_cli::models::DEFAULT_GROUPS.contains(&p.group.as_str()))
        .map(|p| p.id.as_str())
        .collect();
    assert_eq!(default, of_groups);
    // The manifest layout is the pin's exact dir.
    let talker = &manifest.pins[0];
    let home = Path::new("/h");
    assert_eq!(
        Layout::Manifest {
            prefix: home.into()
        }
        .dest(talker),
        PathBuf::from("/h/.local/state/vulpine/models/qwentts/qwen-talker-0.6b-base-Q8_0.gguf")
    );
    assert_eq!(
        Layout::Root(vulpine_cli::models::default_root(home)).dest(talker),
        PathBuf::from(
            "/h/Library/Application Support/Vulpine/models/qwentts/qwen-talker-0.6b-base-Q8_0.gguf"
        )
    );
}

#[test]
fn models_manifest_refuses_a_pin_without_license_or_full_digest() {
    let text = "[x]\n[[x.models]]\nfile = \"a.bin\"\nurl = \"http://example.invalid/a.bin\"\nsha256 = \"abc\"\nbytes = 0\n";
    let err = Manifest::parse(text).unwrap_err().0;
    for needle in [
        "no license line",
        "full lowercase sha256",
        "positive count",
        "https:// or file://",
    ] {
        assert!(err.contains(needle), "{needle} in {err}");
    }
}

/// Each answer starts from zero and ends at the same byte: bytes move, and the download gets nowhere.
#[test]
fn models_a_server_that_restarts_and_cuts_every_body_is_given_up_on() {
    let tmp = tempfile::tempdir().unwrap();
    let content = body();
    let fixture = serve(content.clone(), Mode::AlwaysCutAt(SIZE / 2));
    let p = pin(&fixture.url, &sha(&content));
    let (done, finished) = std::sync::mpsc::channel();
    let root = tmp.path().to_path_buf();
    std::thread::spawn(move || {
        let (outcome, _) = run_fetch(&p, &root, &opts());
        note("say how it ended", done.send(outcome));
    });
    let outcome = finished
        .recv_timeout(Duration::from_secs(20))
        .expect("the download never ends");
    let Outcome::Failed { reason, .. } = &outcome else {
        panic!("{outcome:?}")
    };
    assert!(reason.contains("got no further"), "{reason}");
    let asked = fixture.requests.lock().unwrap().len();
    assert!(asked <= 12, "{asked} requests");
}

/// A `--manifest` file is not ours: its `dir` and its group name get the path rule its `file` has, in both layouts.
#[test]
fn models_a_manifest_cannot_name_a_folder_outside_the_models_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let content = body();
    let digest = sha(&content);
    let source = tmp.path().join("blob.bin");
    fs::write(&source, &content).unwrap();
    let outside = tmp.path().join("outside");
    let base = tmp.path().join("base");
    let row = |group: &str, dir: Option<&str>| {
        let dir = dir.map_or(String::new(), |d| format!("dir = \"{d}\"\n"));
        format!(
            "[\"{group}\"]\n[[\"{group}\".models]]\nfile = \"blob.bin\"\nurl = \"file://{}\"\nsha256 = \"{digest}\"\nbytes = {}\nlicense = \"MIT (fixture)\"\n{dir}",
            source.display(),
            content.len()
        )
    };
    let absolute = outside.display().to_string();
    let bad = [
        ("an absolute dir", row("tiny", Some(&absolute))),
        ("a dot-dot dir", row("tiny", Some("../outside"))),
        (
            "a dot-dot inside a dir",
            row("tiny", Some("a/.././../outside")),
        ),
        ("a dot dir", row("tiny", Some("./a"))),
        ("an empty segment", row("tiny", Some("a//b"))),
        ("an empty dir", row("tiny", Some(""))),
        ("a dot-dot group", row("../outside", None)),
        ("a dot-dot group with a dir", row("../outside", Some("a"))),
        ("an absolute group", row(&absolute, None)),
        ("an empty group", row("", None)),
    ];
    for (what, text) in &bad {
        let manifest = tmp.path().join("models.toml");
        fs::write(&manifest, text).unwrap();
        for layout in ["--root", "--prefix"] {
            let mut args = vec!["fetch", "--requires", "optional", "--no-hf-cache"];
            args.extend(["--manifest", manifest.to_str().unwrap()]);
            if layout == "--prefix" {
                args.extend(["--layout", "manifest"]);
            }
            args.extend([layout, base.to_str().unwrap()]);
            let (code, got, _) = verbs(&args);
            assert_ne!(code, 0, "{what} ({layout}): {got}");
            assert!(!outside.exists(), "{what} ({layout}) wrote outside");
            assert!(!base.exists(), "{what} ({layout}) wrote before refusing");
        }
        let err = Manifest::parse(text).unwrap_err().0;
        assert!(err.contains("plain path segments"), "{what}: {err}");
    }
    // The staged list spells its group in `path`.
    for path in [
        "../blob.bin",
        "../x/y",
        "a/.././../y",
        "/a/b",
        "a/b\\\\c",
        "a/b\\u0007",
    ] {
        let staged = format!("[[model]]\nname = \"x\"\npath = \"{path}\"\nurl = \"https://example.invalid/b\"\nsha256 = \"{digest}\"\nbytes = 1\norigin = \"MIT\"\n");
        assert!(Manifest::parse(&staged).is_err(), "{path}");
    }

    // A nested dir and a folder that starts with a dot are what the shipped pins use.
    for dir in [
        ".local/state/vulpine/models/x",
        "Library/Application Support/x",
    ] {
        assert!(Manifest::parse(&row("tiny", Some(dir))).is_ok(), "{dir}");
    }
}

/// The shipped pins fit the closed list of models folders, and no other folder under the home does: a file put in
/// one of these would run at the next login or shell.
#[test]
fn models_the_manifest_layout_writes_only_in_the_models_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let prefix = tmp.path().join("home");
    let layout = Layout::Manifest {
        prefix: prefix.clone(),
    };
    let shipped = Manifest::embedded().unwrap();
    for pin in &shipped.pins {
        assert_eq!(layout.refusal(pin), None, "{}", pin.id);
    }

    let content = body();
    let manifest = file_manifest(tmp.path(), &content, &sha(&content));
    let text = fs::read_to_string(&manifest).unwrap();
    for dir in [
        "Library/LaunchAgents",
        ".config/fish/conf.d",
        ".local/state/vulpine",
        ".local/state/vulpine/bin",
        ".local/state/vulpine/models-too",
        "Library/Application Support/Vulpine",
    ] {
        fs::write(
            &manifest,
            text.replace(".local/state/vulpine/models/tiny", dir),
        )
        .unwrap();
        let mut args = vec!["fetch", "tiny", "--no-hf-cache", "--manifest"];
        args.push(manifest.to_str().unwrap());
        args.extend(["--layout", "manifest", "--prefix", prefix.to_str().unwrap()]);
        let (code, got, _) = verbs(&args);
        assert_eq!(code, 1, "{dir}: {got}");
        let reason = got["models"][0]["reason"].as_str().unwrap();
        assert!(reason.contains("not a models folder"), "{reason}");
        assert!(!prefix.join(dir).exists(), "{dir}");
        args.push("--dry-run");
        let (_, plan, _) = verbs(&args);
        assert!(plan["models"][0]["refused"].is_string(), "{plan}");
        assert_eq!(plan["bytes_to_fetch"], 0);
        // A file of the right size there changes neither answer.
        fs::create_dir_all(prefix.join(dir)).unwrap();
        fs::write(prefix.join(dir).join("blob.bin"), &content).unwrap();
        let (_, plan, _) = verbs(&args);
        assert!(plan["models"][0]["refused"].is_string(), "{plan}");
        args.pop();
        assert_eq!(verbs(&args).0, 1, "{dir}");
    }
}

/// The models folder may be a link to another disk: the floor reads that disk, not the home folder's.
#[test]
fn models_the_floor_reads_the_disk_the_files_go_to() {
    let tmp = tempfile::tempdir().unwrap();
    let models = ".local/state/vulpine/models";
    fs::create_dir_all(tmp.path().join(models)).unwrap();
    let content = body();
    let mut p = pin("https://example.invalid/a", &sha(&content));
    p.dir = Some(format!("{models}/tiny"));
    let layout = Layout::Manifest {
        prefix: tmp.path().to_path_buf(),
    };
    let full_models: fn(&Path) -> std::io::Result<u64> =
        |at| Ok(if at.ends_with("models") { 1 } else { u64::MAX });
    let full_home: fn(&Path) -> std::io::Result<u64> =
        |at| Ok(if at.ends_with("models") { u64::MAX } else { 1 });
    assert!(!plan(&[&p], &layout, 1 << 30, full_models).floor_ok());
    assert!(plan(&[&p], &layout, 1 << 30, full_home).floor_ok());
    let opts = FetchOptions {
        free_space: full_models,
        ..opts()
    };
    let refused = fetch_all(&[&p], &layout, &opts, &mut |_| {}).unwrap_err();
    assert_eq!(refused.folder, tmp.path().join(models));
}

/// The models folder may be a link, by the user's choice. A link below it that leads out takes no file, in either
/// layout, and a file already there at its pin still counts.
#[test]
fn models_a_link_below_the_models_folder_leads_no_file_out() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let content = body();
    let manifest = file_manifest(tmp.path(), &content, &sha(&content));
    let real = tmp.path().join("drive");
    let outside = tmp.path().join("outside");
    fs::create_dir_all(&real).unwrap();
    fs::create_dir_all(&outside).unwrap();
    let prefix = tmp.path().join("home");
    let nested = prefix.join(".local/state/vulpine/models");
    fs::create_dir_all(nested.parent().unwrap()).unwrap();
    symlink(&real, &nested).unwrap();
    let root = tmp.path().join("root");
    symlink(&real, &root).unwrap();
    symlink(&outside, real.join("tiny")).unwrap();

    let m = manifest.to_str().unwrap();
    let base = ["fetch", "tiny", "--no-hf-cache", "--manifest", m];
    let layouts = [
        vec!["--root", root.to_str().unwrap()],
        vec!["--layout", "manifest", "--prefix", prefix.to_str().unwrap()],
    ];
    let fetch = |layout: &[&str]| verbs(&[&base[..], layout].concat());
    for layout in &layouts {
        let (code, got, _) = fetch(layout);
        assert_eq!(code, 1, "{got}");
        let reason = got["models"][0]["reason"].as_str().unwrap();
        assert!(reason.contains("symbolic link"), "{reason}");
        assert!(reason.contains("--root"), "{reason}");
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    }
    fs::write(outside.join("blob.bin"), &content).unwrap();
    for layout in &layouts {
        assert_eq!(fetch(layout).0, 0);
    }

    // Without the inner link, the linked models folder itself takes the file.
    fs::rename(real.join("tiny"), tmp.path().join("aside")).unwrap();
    for layout in &layouts {
        assert_eq!(fetch(layout).0, 0);
    }
    assert!(real.join("tiny/blob.bin").is_file());
}

/// A free space that cannot be read refuses the fetch and says why; it used to read as "0.0 MiB is free".
#[test]
fn models_a_free_space_that_cannot_be_read_is_said() {
    let tmp = tempfile::tempdir().unwrap();
    let content = body();
    let p = pin("https://example.invalid/a", &sha(&content));
    let opts = FetchOptions {
        free_space: |_| Err(std::io::Error::other("no such volume")),
        ..opts()
    };
    let layout = Layout::Root(tmp.path().to_path_buf());
    let refused = fetch_all(&[&p], &layout, &opts, &mut |_| {}).unwrap_err();
    assert!(refused
        .message()
        .contains("cannot be read (no such volume)"));
    assert_eq!(refused.to_json()["free_unread"], "no such volume");
}

/// The default groups are the shipped manifest's: one that pins no decision model fetches the voice alone.
#[test]
fn models_the_default_fetch_skips_a_default_group_the_manifest_does_not_pin() {
    let row = |group: &str| {
        format!(
            "[{group}]\n[[{group}.models]]\nfile = \"a.bin\"\nurl = \"https://example.invalid/a\"\nsha256 = \"{}\"\nbytes = 1\nlicense = \"MIT\"\n",
            "a".repeat(64)
        )
    };
    let manifest = Manifest::parse(&row("tts")).unwrap();
    let ids: Vec<&str> = manifest
        .select(&[])
        .unwrap()
        .iter()
        .map(|p| p.id.as_str())
        .collect();
    assert_eq!(ids, ["tts/a.bin"]);
    // Naming the group still says it is not there, and so does a manifest with neither default group.
    assert!(manifest.select(&["decision".into()]).is_err());
    assert!(Manifest::parse(&row("tiny")).unwrap().select(&[]).is_err());
}

fn file_manifest(dir: &Path, content: &[u8], sha256: &str) -> PathBuf {
    let source = dir.join("source blob.bin");
    fs::write(&source, content).unwrap();
    let manifest = dir.join("models.toml");
    fs::write(
        &manifest,
        format!(
            "[tiny]\n[[tiny.models]]\nfile = \"blob.bin\"\nurl = \"file://{}\"\nsha256 = \"{sha256}\"\nbytes = {}\nlicense = \"MIT (fixture)\"\ndir = \".local/state/vulpine/models/tiny\"\n",
            source.display().to_string().replace(' ', "%20"),
            content.len()
        ),
    )
    .unwrap();
    manifest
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

#[test]
fn models_verbs_fetch_list_verify_and_path_over_a_file_url() {
    let tmp = tempfile::tempdir().unwrap();
    let content = body();
    let manifest = file_manifest(tmp.path(), &content, &sha(&content));
    let m = manifest.to_str().unwrap();
    let root = tmp.path().join("root");
    let r = root.to_str().unwrap();

    let (code, list, _) = verbs(&["list", "--manifest", m, "--root", r]);
    assert_eq!(code, 0);
    assert_eq!(list["schema"], "vulpine.models-list.v1");
    assert_eq!(list["models"][0]["state"], "missing");
    assert_eq!(list["models"][0]["license"], "MIT (fixture)");

    let (code, verify, _) = verbs(&["verify", "--manifest", m, "--root", r]);
    assert_eq!((code, verify["ok"].clone()), (1, Value::Bool(false)));

    let (code, fetched, progress) = verbs(&[
        "fetch",
        "tiny",
        "--manifest",
        m,
        "--root",
        r,
        "--no-hf-cache",
    ]);
    assert_eq!(code, 0, "{fetched}");
    assert_eq!(fetched["models"][0]["outcome"], "fetched");
    let last: Value = serde_json::from_str(progress.lines().last().unwrap()).unwrap();
    assert_eq!(
        (last["event"].as_str(), last["percent"].as_u64()),
        (Some("progress"), Some(100))
    );
    let dest = root.join("tiny/blob.bin");
    assert_eq!(fs::read(&dest).unwrap(), content);

    let (code, verify, _) = verbs(&["verify", "--manifest", m, "--root", r]);
    assert_eq!(
        (code, verify["models"][0]["result"].as_str()),
        (0, Some("ok"))
    );
    let (code, path, _) = verbs(&["path", "tiny/blob.bin", "--manifest", m, "--root", r]);
    assert_eq!(code, 0);
    assert_eq!(path["paths"][0]["path"], dest.to_str().unwrap());

    // The manifest layout writes the manifest's dir under the prefix.
    let prefix = tmp.path().join("prefix");
    let p = prefix.to_str().unwrap();
    let (code, _, _) = verbs(&[
        "fetch",
        "tiny",
        "--manifest",
        m,
        "--layout",
        "manifest",
        "--prefix",
        p,
        "--no-hf-cache",
    ]);
    assert_eq!(code, 0);
    assert!(prefix
        .join(".local/state/vulpine/models/tiny/blob.bin")
        .is_file());

    assert_eq!(
        verbs(&["fetch", "--manifest", m, "--root", r, "--bogus"]).0,
        64
    );
    assert_eq!(
        verbs(&["list", "--min-free-gib", "1", "--manifest", m]).0,
        64
    );
    assert_eq!(verbs(&["path", "--manifest", m]).0, 64);
    // The flag names another place for a row this manifest does not have: refused, not ignored.
    let (code, _, _) = verbs(&[
        "fetch",
        "tiny",
        "--manifest",
        m,
        "--root",
        r,
        "--decision-run-source",
        "/x",
    ]);
    assert_eq!(code, 64);
    // After `--` a word is a name.
    assert_eq!(
        verbs(&["path", "--manifest", m, "--root", r, "--", "tiny/blob.bin"]).0,
        0
    );
    assert_eq!(verbs(&["path", "--manifest", m, "--", "--json"]).0, 1);
    assert_eq!(verbs(&["fetch", "nope", "--manifest", m, "--root", r]).0, 1);
}

#[test]
fn models_binary_refuses_under_the_disk_floor() {
    let tmp = tempfile::tempdir().unwrap();
    let content = body();
    let manifest = file_manifest(tmp.path(), &content, &sha(&content));
    let mut cmd = isolated::command(isolated::VULPINE, tmp.path());
    cmd.args([
        "models",
        "fetch",
        "tiny",
        "--json",
        "--no-hf-cache",
        "--min-free-gib",
        "1048576",
    ])
    .arg("--manifest")
    .arg(&manifest)
    .arg("--root")
    .arg(tmp.path().join("root"))
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    let child = spawn_serialized(|| cmd.spawn()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["refused"], "disk_floor");
    assert_eq!(report["schema"], "vulpine.models-fetch.v1");
    assert!(!tmp.path().join("root").exists());
    assert!(String::from_utf8_lossy(&out.stderr).contains("disk floor"));
}
