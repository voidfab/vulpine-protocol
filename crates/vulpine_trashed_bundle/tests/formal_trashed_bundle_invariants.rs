//! The crate's promises, checked over many inputs: what a plan does for each state of a bundle, which folders count as
//! the Trash, what the log keeps, and how the watch paces itself.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use vulpine_trashed_bundle::watch::{app_of, look, Look, Pace, EVERY, FAILED_READS, SLOWEST};
use vulpine_trashed_bundle::{
    append_log, commands, log_line, plan, reap_with, trashed_app, vet, Identity, Plan, When,
    LABELS, LOG,
};

struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn range(&mut self, bound: usize) -> usize {
        (self.next_u64() as usize) % bound
    }
}

#[test]
fn formal_trash_detection_traversal_and_non_utf8_invariants() {
    let mut rng = SplitMix64::new(0x5452_4153_0001);
    let trash_names = [".Trash", ".Trashes"];
    let decoys = [".Trashy", "Trash", ".Trash2", "My.Trash", ".Trashes2"];

    for _ in 0..512 {
        let user = format!("u{}", rng.range(100));
        let app_name = format!("App {}.app", rng.range(50));
        let trash = trash_names[rng.range(trash_names.len())];

        // Genuine trashed bundle
        let mut p = PathBuf::from("/");
        p.push("Users");
        p.push(&user);
        p.push(trash);
        if trash == ".Trashes" {
            p.push(format!("{}", 500 + rng.range(100)));
        }
        p.push(&app_name);
        let want_app = p.clone();
        p.push("Contents/Helpers/vulpine");
        assert_eq!(trashed_app(&p), Some(want_app.clone()));
        assert_eq!(app_of(&p), Some(want_app));

        // Traversal escape out of Trash MUST be refused
        let escaped = PathBuf::from(format!(
            "/Users/{user}/{trash}/../Applications/{app_name}/Contents/MacOS/vulpine"
        ));
        assert_eq!(
            trashed_app(&escaped),
            None,
            "traversal escaped: {escaped:?}"
        );
        assert_eq!(app_of(&escaped), None);
        assert!(matches!(
            look(Path::new("/Applications/Live.app"), Ok(escaped)),
            Look::Elsewhere(_)
        ));

        // Traversal escape out of live app MUST NOT report Look::Here
        let live_escape = PathBuf::from("/Applications/Live.app/../../usr/bin/evil");
        assert!(matches!(
            look(Path::new("/Applications/Live.app"), Ok(live_escape)),
            Look::Elsewhere(_)
        ));

        // Decoy folder names MUST NOT trigger trash detection
        let decoy = decoys[rng.range(decoys.len())];
        let decoy_p = PathBuf::from(format!("/Users/{user}/{decoy}/{app_name}/Contents/MacOS/v"));
        assert_eq!(trashed_app(&decoy_p), None);

        // Empty-stem `.app` MUST NOT match
        let empty_stem = PathBuf::from(format!("/Users/{user}/{trash}/.app/Contents/MacOS/v"));
        assert_eq!(trashed_app(&empty_stem), None);
        assert_eq!(app_of(&empty_stem), None);
    }

    // Non-UTF8 bytes inside path components
    let mut raw = b"/Users/x/.Trash/weird-".to_vec();
    raw.push(0xff);
    raw.extend_from_slice(b".app/Contents/MacOS/v");
    let non_utf8 = PathBuf::from(OsStr::from_bytes(&raw));
    let found = trashed_app(&non_utf8).expect("valid non-utf8 app name in trash");
    assert!(found.as_os_str().as_encoded_bytes().ends_with(b".app"));
}

#[test]
fn formal_commands_and_reap_with_ordering_invariants() {
    let mut rng = SplitMix64::new(0x5452_4153_0002);
    for _ in 0..512 {
        let label = LABELS[rng.range(LABELS.len())];
        let uid = format!("{}", 500 + rng.range(1000));
        let exe = PathBuf::from(format!(
            "/Users/x/.Trash/Vulpine {}.app/Contents/Helpers/h",
            rng.range(100)
        ));
        let p = plan(&exe, Some(label)).unwrap();
        let steps = commands(&p, &uid);
        assert_eq!(steps.len(), 1 + LABELS.len());
        assert_eq!(steps[0][1..], ["--login-item", "all", "unregister"]);
        assert_eq!(steps.last().unwrap()[2], format!("gui/{uid}/{label}"));
        for &l in &LABELS {
            assert!(steps[1..].iter().any(|s| s[2] == format!("gui/{uid}/{l}")));
        }

        let mut seen = Vec::new();
        assert!(reap_with(&exe, Some(label), Some(&uid), |s| seen.push(s.to_vec())));
        assert_eq!(seen.len(), 1 + LABELS.len());

        let mut seen_no_uid = Vec::new();
        assert!(reap_with(&exe, Some(label), None, |s| seen_no_uid.push(s.to_vec())));
        assert_eq!(seen_no_uid.len(), 1);

        let mut seen_other = Vec::new();
        assert!(!reap_with(
            &exe,
            Some("com.example.other"),
            Some(&uid),
            |s| { seen_other.push(s.to_vec()) }
        ));
        assert!(seen_other.is_empty());
    }
}

#[test]
fn formal_log_sanitization_symlink_refusal_and_identity_vet() {
    let mut rng = SplitMix64::new(0x5452_4153_0003);
    let alphabet = [b'a', b' ', b'\n', b'\r', b'\t', b'/', b'=', b'9'];

    for _ in 0..512 {
        let mut answer = String::new();
        let mut app_name = String::from("/Users/x/.Trash/");
        for _ in 0..(1 + rng.range(24)) {
            answer.push(alphabet[rng.range(alphabet.len())] as char);
            app_name.push(alphabet[rng.range(alphabet.len())] as char);
        }
        app_name.push_str(".app");
        let p = Plan::for_app(LABELS[rng.range(LABELS.len())], PathBuf::from(app_name));
        let when = if rng.range(2) == 0 {
            When::Started
        } else {
            When::Dragged
        };
        let line = log_line(rng.next_u64(), &p, when, &answer);
        assert!(
            !line.contains('\n'),
            "newline leaked into log line: {line:?}"
        );
        assert!(!line.contains('\r'), "CR leaked into log line: {line:?}");
    }

    let root = std::env::temp_dir().join(format!("vtb-formal-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let victim = root.join("victim.txt");
    fs::create_dir_all(&root).unwrap();
    fs::write(&victim, "original\n").unwrap();

    // Symlink at login-items.log
    let home1 = root.join("h1");
    let log_dir = home1.join(Path::new(LOG).parent().unwrap());
    fs::create_dir_all(&log_dir).unwrap();
    symlink(&victim, home1.join(LOG)).unwrap();
    assert!(
        !append_log(&home1, "forged"),
        "symlinked log must be refused"
    );
    assert_eq!(fs::read_to_string(&victim).unwrap(), "original\n");

    // Symlink at home/Library/Logs
    let home2 = root.join("h2");
    fs::create_dir_all(home2.join("Library")).unwrap();
    let victim_dir = root.join("victim-dir");
    fs::create_dir_all(&victim_dir).unwrap();
    symlink(&victim_dir, home2.join("Library/Logs")).unwrap();
    assert!(
        !append_log(&home2, "forged"),
        "symlinked parent dir must be refused"
    );
    assert!(!victim_dir.join("Vulpine").exists());

    // Identity::of refuses symlinks and directories
    let file_path = root.join("real.bin");
    fs::write(&file_path, b"bin").unwrap();
    let link_path = root.join("link.bin");
    symlink(&file_path, &link_path).unwrap();
    assert!(Identity::of(&file_path).is_some());
    assert!(Identity::of(&link_path).is_none());
    assert!(Identity::of(&victim_dir).is_none());

    let app = root.join("Vulpine.app");
    fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    let p = Plan::for_app(LABELS[0], app);
    symlink(&file_path, &p.unregister).unwrap();
    let expected = Identity::of(&file_path);
    assert!(vet(&p, expected, |_| Ok(())).is_err());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn formal_pace_backoff_and_overflow_safety() {
    let mut rng = SplitMix64::new(0x5452_4153_0004);
    for _ in 0..512 {
        let mut pace = Pace::default();
        let mut fails = 0u32;
        for _ in 0..40 {
            let look = match rng.range(10) {
                0..=2 => Look::Here,
                3..=6 => Look::Elsewhere(PathBuf::from("/Other")),
                7..=8 => Look::Failed("err".into()),
                _ => Look::Trashed(PathBuf::from("/Users/x/.Trash/A.app")),
            };
            let next = pace.next(&look);
            match look {
                Look::Here => {
                    fails = 0;
                    assert_eq!(next, Some(EVERY));
                }
                Look::Elsewhere(_) => {
                    fails = 0;
                    let d = next.unwrap();
                    assert!(d >= EVERY && d <= SLOWEST);
                }
                Look::Failed(_) => {
                    fails = fails.saturating_add(1);
                    if fails < FAILED_READS {
                        let d = next.unwrap();
                        assert!(d >= EVERY && d <= SLOWEST);
                    } else {
                        assert_eq!(next, None);
                    }
                }
                Look::Trashed(_) => assert_eq!(next, None),
            }
        }
    }
    let mut pace = Pace::default();
    for i in 0..1024 {
        let res = pace.next(&Look::Failed("io".into()));
        assert_eq!(res.is_some(), i + 1 < FAILED_READS);
    }
}

#[test]
fn formal_append_log_refuses_fifo_symlink_home_and_sanitizes_newlines() {
    use std::process::Command;
    use std::time::{Duration, Instant};

    let root = std::env::temp_dir().join(format!("vtb-fifo-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();

    // 1. FIFO at login-items.log must return false immediately without hanging.
    let home_fifo = root.join("h-fifo");
    fs::create_dir_all(home_fifo.join(Path::new(LOG).parent().unwrap())).unwrap();
    assert!(Command::new("mkfifo")
        .arg(home_fifo.join(LOG))
        .status()
        .unwrap()
        .success());
    let start = Instant::now();
    assert!(!append_log(&home_fifo, "entry"));
    assert!(start.elapsed() < Duration::from_secs(2));

    // 2. Symlinked home directory must be refused.
    let real_home = root.join("real-home");
    fs::create_dir_all(&real_home).unwrap();
    let sym_home = root.join("sym-home");
    symlink(&real_home, &sym_home).unwrap();
    assert!(!append_log(&sym_home, "entry"));
    assert!(!real_home.join(LOG).exists());

    // 3. Direct call to append_log with embedded newlines/NUL writes one sanitized line.
    let clean_home = root.join("clean-home");
    fs::create_dir_all(&clean_home).unwrap();
    assert!(append_log(&clean_home, "a\nb\rc\0d"));
    let written = fs::read_to_string(clean_home.join(LOG)).unwrap();
    assert_eq!(written.lines().count(), 1);
    assert_eq!(written.trim_end(), "a b cd");

    let _ = fs::remove_dir_all(&root);
}
