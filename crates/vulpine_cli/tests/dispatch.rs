//! `vulpine <word>` through the real binary: the lookup order, a PATH extension, a
//! shadowing attempt, `vulpine help`, the exit code and the words passed through, and the unknown word.
//!
//! Its own test binary (spawns serialise through `runner::spawn_serialized`, as tests/binary.rs does). Every program
//! is a stub in the test's temp folder: the binary is copied into `<tmp>/beside` (so beside-the-command is a folder
//! the test owns), `HOME` is `<tmp>/home` (the state root's bin), and `PATH` is one absolute temp folder.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use vulpine_cli::dispatch::{BUILTINS, RESERVED};

#[path = "support/dispatch_world.rs"]
mod world;
use world::World;

#[test]
fn an_extension_is_found_beside_then_in_the_state_bin_then_on_path() {
    let w = World::new();
    w.stub("path", "garden", 0);
    assert!(w.run(&["garden"]).1.starts_with("ran path\n"));
    w.stub("state", "garden", 0);
    assert!(w.run(&["garden"]).1.starts_with("ran state\n"));
    w.stub("beside", "garden", 0);
    assert!(w.run(&["garden"]).1.starts_with("ran beside\n"));
}

#[test]
fn a_path_extension_gets_the_rest_of_the_words_the_environment_and_gives_its_exit_code() {
    let w = World::new();
    w.stub("path", "garden", 7);
    let (code, stdout, stderr) = w.run(&["garden", "water", "--help", "two words", "-h"]);
    assert_eq!(code, 7, "{stderr}");
    assert_eq!(
        stdout, "ran path\narg water\narg --help\narg two words\narg -h\nprobe kept\n",
        "--help after the word belongs to the extension"
    );
    w.stub("path", "garden", 0);
    assert_eq!(w.run(&["garden"]).0, 0);
}

#[test]
fn a_path_program_cannot_shadow_a_builtin_or_an_installed_first_party_command() {
    let w = World::new();
    let marker = w.root.join("shadow-ran");
    for word in ["tool", "help", "models", "doctor"] {
        let path = w.dir("path").join(format!("vulpine-{word}"));
        fs::write(&path, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    assert_eq!(w.run(&["tool", "bogus"]).0, 64, "the built-in answered");
    assert_eq!(w.run(&["help"]).0, 0);
    let (code, _, stderr) = w.run(&["doctor"]);
    assert_eq!(code, 64);
    assert!(stderr.contains("reserved"), "{stderr}");
    assert!(
        !marker.exists(),
        "a PATH program ran in place of a built-in"
    );

    w.stub("path", "home", 3);
    w.stub("state", "home", 0);
    let (code, stdout, _) = w.run(&["home", "status"]);
    assert_eq!((code, stdout.lines().next()), (0, Some("ran state")));
    w.stub("beside", "home", 0);
    assert_eq!(w.run(&["home"]).1.lines().next(), Some("ran beside"));
}

#[test]
fn an_unknown_word_refuses_with_the_near_words() {
    let w = World::new();
    w.stub("path", "garden", 0);
    let (code, stdout, stderr) = w.run(&["hom"]);
    assert_eq!(code, 64);
    assert!(stdout.is_empty());
    assert!(stderr.contains("Did you mean: home?"), "{stderr}");
    let (code, _, stderr) = w.run(&["gardn"]);
    assert_eq!(code, 64);
    assert!(stderr.contains("Did you mean: garden?"), "{stderr}");
    let (code, _, stderr) = w.run(&["../beside/vulpine"]);
    assert_eq!(code, 64);
    assert!(stderr.contains("not a command word"), "{stderr}");
    let (code, _, stderr) = w.run(&["wechat"]);
    assert_eq!(
        code, 127,
        "a first-party word whose program is not installed"
    );
    assert!(stderr.contains("first-party command"), "{stderr}");
}

/// Every built-in answers its own word, a bogus verb included: no `vulpine-<built-in>` on any search folder runs, and
/// the refusal is the built-in's, never the dispatch's. Ties main.rs's families to `BUILTINS`.
#[test]
fn every_builtin_answers_itself_and_no_program_of_its_name_runs() {
    let w = World::new();
    let marker = w.root.join("shadow-ran");
    for word in BUILTINS
        .iter()
        .map(|(w, _)| *w)
        .chain(RESERVED.iter().copied())
    {
        for place in ["beside", "state", "path"] {
            let path = w.dir(place).join(format!("vulpine-{word}"));
            fs::write(&path, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    for (word, _) in BUILTINS {
        let (code, _, stderr) = w.run(&[word, "zz-not-a-verb"]);
        assert!(
            !marker.exists(),
            "vulpine-{word} ran in place of the built-in"
        );
        assert!(!stderr.contains("not a built-in"), "{word}: {stderr}");
        // The public build answers a gateway built-in with 69 before reading its words.
        let gateway_stub = vulpine_cli::dispatch::GATEWAY_BUILTINS.contains(word) && code == 69;
        assert!(
            code == 64 || (*word == "help" && code == 0) || gateway_stub,
            "{word}: exit {code}: {stderr}"
        );
    }
}

#[test]
fn a_relative_home_never_makes_a_relative_state_bin() {
    let w = World::new();
    let rel = w.root.join("relhome/.local/state/vulpine/bin");
    fs::create_dir_all(&rel).unwrap();
    let marker = w.root.join("relative-ran");
    let stub = rel.join("vulpine-garden");
    fs::write(&stub, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
    fs::set_permissions(&stub, fs::Permissions::from_mode(0o755)).unwrap();
    let (code, _, stderr) = w.run_home(&["garden"], Path::new("relhome"));
    assert_eq!(code, 64, "{stderr}");
    assert!(
        !marker.exists(),
        "a state bin under a relative HOME was searched"
    );
}

#[test]
fn an_application_name_refuses_and_a_broken_program_says_why() {
    let w = World::new();
    w.stub("beside", "admin-app", 0);
    let (code, stdout, stderr) = w.run(&["admin-app"]);
    assert_eq!((code, stdout.as_str()), (64, ""), "{stderr}");
    assert!(stderr.contains("vulpine open <app>"), "{stderr}");

    let plain = w.dir("path").join("vulpine-plain");
    fs::write(&plain, "echo no shebang\n").unwrap();
    fs::set_permissions(&plain, fs::Permissions::from_mode(0o755)).unwrap();
    // execvp runs a script without a #! line under /bin/sh (its ENOEXEC fallback), as a shell would; the 126
    // "no #! line?" refusal is for what even that cannot run (dispatch_tests.rs covers the mapping).
    let (code, stdout, stderr) = w.run(&["plain"]);
    assert_eq!((code, stdout.as_str()), (0, "no shebang\n"), "{stderr}");

    let lost = w.dir("path").join("vulpine-lost");
    fs::write(&lost, "#!/nonexistent/interpreter\n").unwrap();
    fs::set_permissions(&lost, fs::Permissions::from_mode(0o755)).unwrap();
    let (code, _, stderr) = w.run(&["lost"]);
    assert_eq!(code, 127, "{stderr}");
}

#[test]
fn audio_view_verbs_run_builtin_while_device_verbs_dispatch_to_vulpine_audio() {
    let w = World::new();
    w.stub("path", "audio", 0);
    let (code, stdout, stderr) = w.run(&["audio", "list"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.starts_with("ran path\narg list\n"), "{stdout}");

    let words_path = w.root.join("words.json");
    fs::write(
        &words_path,
        r#"[{"word":"Hi","start_ms":0,"end_ms":250},{"word":"there.","start_ms":260,"end_ms":700}]"#,
    )
    .unwrap();
    let (code, stdout, stderr) = w.run(&[
        "audio",
        "cues",
        "--input",
        &words_path.display().to_string(),
        "--format",
        "vtt",
    ]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.starts_with("WEBVTT\n\n"), "{stdout}");

    let takes_path = w.root.join("takes.json");
    fs::write(
        &takes_path,
        r#"[{"take_id":"t1","path":"clip.wav","duration_s":1.0}]"#,
    )
    .unwrap();
    let (code, stdout, stderr) = w.run(&[
        "audio",
        "nle-export",
        "--input",
        &takes_path.display().to_string(),
        "--fps",
        "29.97",
        "--drop-frame",
        "--format",
        "edl",
    ]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("FCM: DROP FRAME"), "{stdout}");
    assert!(stdout.contains("00:00:00;00"), "{stdout}");
}
