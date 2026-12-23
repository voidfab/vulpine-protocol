//! The dispatch's lookups, without a process: the order, the word rule, the near words and the list.

use super::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;

fn program(dir: &Path, name: &str, mode: u32) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    path
}

fn search(root: &Path) -> Search {
    Search {
        beside: Some(root.join("beside")),
        state_bin: Some(root.join("state/bin")),
        path_var: Some(std::env::join_paths([root.join("path1"), root.join("path2")]).unwrap()),
    }
}

#[test]
fn beside_then_the_state_bin_then_path_in_its_order() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let s = search(root);
    program(&root.join("path2"), "vulpine-garden", 0o755);
    assert_eq!(s.find("garden").unwrap().place, Place::Path);
    let first_on_path = program(&root.join("path1"), "vulpine-garden", 0o755);
    assert_eq!(s.find("garden").unwrap().program, first_on_path);
    program(&root.join("state/bin"), "vulpine-garden", 0o755);
    assert_eq!(s.find("garden").unwrap().place, Place::StateBin);
    program(&root.join("beside"), "vulpine-garden", 0o755);
    assert_eq!(s.find("garden").unwrap().place, Place::Beside);
}

#[test]
fn a_file_that_is_not_executable_and_a_relative_path_entry_are_skipped() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    program(&root.join("beside"), "vulpine-garden", 0o644);
    let s = Search {
        beside: Some(root.join("beside")),
        state_bin: None,
        path_var: Some(OsString::from("relative/bin")),
    };
    assert_eq!(s.dirs().len(), 1, "the relative PATH entry is not searched");
    assert_eq!(s.find("garden"), None);
    assert_eq!(resolve("garden", &s), Resolved::Unknown(vec![]));
}

#[test]
fn a_builtin_or_reserved_word_never_resolves_to_a_program() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for word in ["tool", "help", "doctor", "messages"] {
        program(&root.join("beside"), &format!("vulpine-{word}"), 0o755);
    }
    let s = search(root);
    assert_eq!(resolve("tool", &s), Resolved::Builtin);
    assert_eq!(resolve("help", &s), Resolved::Builtin);
    assert_eq!(resolve("messages", &s), Resolved::Builtin);
    assert_eq!(resolve("doctor", &s), Resolved::Reserved);
    let help = help_text(&s);
    assert!(help.contains("Ignored:"), "{help}");
    assert!(help.contains("vulpine tool never runs it"), "{help}");
}

#[test]
fn path_cannot_shadow_a_first_party_command_installed_beside_or_in_the_state_bin() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    program(&root.join("path1"), "vulpine-home", 0o755);
    let installed = program(&root.join("state/bin"), "vulpine-home", 0o755);
    let s = search(root);
    match resolve("home", &s) {
        Resolved::Run(found) => {
            assert_eq!((found.program, found.place), (installed, Place::StateBin))
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_first_party_word_not_installed_says_so() {
    let tmp = tempfile::tempdir().unwrap();
    let s = search(tmp.path());
    assert_eq!(resolve("roll", &s), Resolved::NotInstalled);
    let (text, code) = refusal("roll", &Resolved::NotInstalled, &s).unwrap();
    assert_eq!(code, 127);
    assert!(text.contains("first-party command"), "{text}");
}

#[test]
fn an_unknown_word_gets_the_near_words() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    program(&root.join("path1"), "vulpine-garden", 0o755);
    let s = search(root);
    assert_eq!(resolve("hom", &s), Resolved::Unknown(vec!["home".into()]));
    assert_eq!(resolve("hmoe", &s), Resolved::Unknown(vec!["home".into()]));
    assert_eq!(
        resolve("gardne", &s),
        Resolved::Unknown(vec!["garden".into()])
    );
    assert_eq!(resolve("tol", &s), Resolved::Unknown(vec!["tool".into()]));
    assert_eq!(resolve("zzzzzz", &s), Resolved::Unknown(vec![]));
    let (text, code) = refusal("hom", &resolve("hom", &s), &s).unwrap();
    assert_eq!(code, 64);
    assert!(text.contains("Did you mean: home?"), "{text}");
}

#[test]
fn a_word_is_never_a_path_or_a_flag() {
    for good in ["home", "stt-mynah-shim", "x2"] {
        assert!(is_word(good), "{good}");
    }
    for bad in ["", "../home", "a/b", "-h", "Home", "home!", "~x"] {
        assert!(!is_word(bad), "{bad}");
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    program(&root.join("beside"), "vulpine-..", 0o755);
    assert!(matches!(resolve("..", &search(root)), Resolved::Unknown(_)));
}

#[test]
fn help_lists_first_and_third_party_and_hides_helpers_and_apps() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    program(&root.join("beside"), "vulpine-home", 0o755);
    program(&root.join("beside"), "vulpine-gateway", 0o755);
    program(&root.join("beside"), "vulpine-stt-mynah-shim", 0o755);
    program(&root.join("beside"), "vulpine-admin-app", 0o755);
    program(&root.join("path2"), "vulpine-garden", 0o755);
    let help = help_text_for(&search(root), true);
    let line = |word: &str| {
        help.lines()
            .find(|l| l.trim_start().starts_with(&format!("{word} ")))
            .map(str::to_string)
    };
    assert!(line("tool").unwrap().contains("built-in"), "{help}");
    assert!(line("home").unwrap().contains("first-party"), "{help}");
    assert!(line("home").unwrap().contains("beside vulpine"), "{help}");
    assert!(line("garden").unwrap().contains("third-party"), "{help}");
    assert!(line("garden").unwrap().contains("PATH"), "{help}");
    for hidden in ["gateway", "stt-mynah-shim", "admin-app"] {
        assert!(line(hidden).is_none(), "{hidden} listed:\n{help}");
    }
    assert!(
        help.contains("First-party, not installed here: audio, brain"),
        "{help}"
    );
}

#[test]
fn a_relative_beside_or_state_bin_is_never_searched() {
    let s = Search {
        beside: Some(PathBuf::from("relative/beside")),
        state_bin: Some(PathBuf::from("home/.local/state/vulpine/bin")),
        path_var: None,
    };
    assert!(s.dirs().is_empty(), "{:?}", s.dirs());
    let empty = Search {
        beside: Some(PathBuf::new()),
        state_bin: Some(PathBuf::new()),
        path_var: Some(OsString::new()),
    };
    assert!(empty.dirs().is_empty(), "{:?}", empty.dirs());
}

#[test]
fn an_application_name_refuses_and_points_at_vulpine_open() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    program(&root.join("beside"), "vulpine-admin-app", 0o755);
    let s = search(root);
    assert_eq!(resolve("admin-app", &s), Resolved::Application);
    let (text, code) = refusal("admin-app", &Resolved::Application, &s).unwrap();
    assert_eq!(code, 64);
    assert!(text.contains("vulpine open <app>"), "{text}");
    assert_eq!(refusal("tool", &Resolved::Builtin, &s), None);
}

#[test]
fn a_name_that_is_not_a_word_is_odd_and_a_long_word_gets_no_suggestions() {
    use std::os::unix::ffi::OsStrExt;
    assert_eq!(
        classify(OsStr::new("vulpine-home")),
        Name::Word("home".into())
    );
    assert_eq!(classify(OsStr::from_bytes(b"vulpine-\xff\xfe")), Name::Odd);
    assert_eq!(classify(OsStr::new("vulpine-Garden")), Name::Odd);
    assert_eq!(classify(OsStr::new("ls")), Name::NotOurs);
    let long = "h".repeat(MAX_WORD + 1);
    assert!(!is_word(&long) && is_word(&"h".repeat(MAX_WORD)));
    assert!(suggest(&format!("{long}ome"), ["home"]).is_empty());
}

#[test]
fn help_lists_an_odd_name_as_ignored_and_marks_a_first_party_word_found_on_path() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    program(&root.join("path1"), "vulpine-Garden", 0o755);
    program(&root.join("path1"), "vulpine-room", 0o755);
    let help = help_text(&search(root));
    assert!(
        help.contains("vulpine-Garden (not a command word"),
        "{help}"
    );
    let room = help
        .lines()
        .find(|l| l.trim_start().starts_with("room "))
        .unwrap();
    assert!(room.contains("first-party (PATH)"), "{help}");
    // The search is git's, so a first-party word found only on PATH runs, in every build.
    match resolve("room", &search(root)) {
        Resolved::Run(found) => assert_eq!(found.place, Place::Path),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_missing_program_or_interpreter_is_127_and_no_shebang_is_named() {
    let p = Path::new("/x/vulpine-garden");
    let noent = std::io::Error::from_raw_os_error(rustix::io::Errno::NOENT.raw_os_error());
    assert_eq!(exec_failure(p, &noent).1, 127);
    let noexec = std::io::Error::from_raw_os_error(rustix::io::Errno::NOEXEC.raw_os_error());
    let (text, code) = exec_failure(p, &noexec);
    assert_eq!(code, 126);
    assert!(text.contains("no #! line?"), "{text}");
    let acces = std::io::Error::from_raw_os_error(rustix::io::Errno::ACCESS.raw_os_error());
    assert_eq!(exec_failure(p, &acces).1, 126);
}

/// The public build's help (no gateway verbs) marks the gateway built-ins as stubs; the first-party
/// words are not listed when no program answers them.
#[test]
fn the_public_help_marks_the_gateway_builtins_as_stubs_and_lists_no_first_party_word_not_installed()
{
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    program(&root.join("path2"), "vulpine-garden", 0o755);
    let s = search(root);
    let help = help_text_for(&s, false);
    let line = |word: &str| {
        help.lines()
            .find(|l| l.trim_start().starts_with(&format!("{word} ")))
            .map(str::to_string)
    };
    for word in GATEWAY_BUILTINS {
        assert!(line(word).unwrap().contains(" stub "), "{help}");
        assert_eq!(resolve(word, &s), Resolved::Builtin);
    }
    let voice = line("voice").unwrap();
    assert!(
        voice.contains("validate") && voice.contains("serve comes with a Vulpine Gateway install"),
        "{help}"
    );
    assert!(line("audio").unwrap().contains("built-in"), "{help}");
    for (word, _) in FIRST_PARTY.iter().filter(|(w, _)| *w != "audio") {
        assert!(line(word).is_none(), "{word} listed:\n{help}");
    }
    assert!(!help.contains("not installed here"), "{help}");
    assert!(line("garden").unwrap().contains("third-party"), "{help}");
    assert!(line("tool").unwrap().contains("built-in"), "{help}");
    assert_eq!(resolve("roll", &s), Resolved::NotInstalled);
    let full = help_text_for(&s, true);
    assert!(
        full.contains("setup ") && full.contains("not installed here"),
        "{full}"
    );
}
