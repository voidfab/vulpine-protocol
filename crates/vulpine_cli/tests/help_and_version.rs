//! What a person sees first: `vulpine`, `vulpine help`, `vulpine --help` and `vulpine --version`, in either build.

use std::path::Path;
use std::process::Stdio;

use vulpine_cli::dispatch::{BUILTINS, GATEWAY_BUILTINS};
use vulpine_cli::env_help;
use vulpine_cli::runner::spawn_serialized;

#[path = "support/isolated.rs"]
mod isolated;

fn vulpine(args: &[&str]) -> (i32, String, String) {
    let home = tempfile::tempdir().unwrap();
    let mut cmd = isolated::command(isolated::VULPINE, home.path());
    cmd.args(args)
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

fn row<'a>(text: &'a str, word: &str) -> &'a str {
    text.lines()
        .find(|l| l.starts_with(&format!("  {word} ")))
        .unwrap_or_else(|| panic!("no row for {word}:\n{text}"))
}

#[test]
fn the_version_is_one_line_however_it_is_asked() {
    let want = format!("vulpine {}\n", env!("CARGO_PKG_VERSION"));
    for ask in ["--version", "-V", "version"] {
        let (code, stdout, stderr) = vulpine(&[ask]);
        assert_eq!(
            (code, stdout.as_str()),
            (0, want.as_str()),
            "{ask}: {stderr}"
        );
    }
    assert_eq!(vulpine(&["version", "extra"]).0, 64);
}

#[test]
fn bare_vulpine_help_and_the_help_flag_list_every_family_of_this_build() {
    let (bare_code, bare_out, bare_err) = vulpine(&[]);
    assert_eq!(bare_code, 64, "no command is still a usage error");
    assert!(bare_out.is_empty());
    let (help_code, help, _) = vulpine(&["help"]);
    let (flag_code, flag, _) = vulpine(&["--help"]);
    assert_eq!((help_code, flag_code), (0, 0));
    for text in [&bare_err, &help, &flag] {
        for (word, _) in BUILTINS {
            let line = row(text, word);
            let stub = GATEWAY_BUILTINS.contains(word);
            assert_eq!(line.contains(" stub "), stub, "{line}");
            assert_eq!(
                line.contains("Vulpine Gateway install"),
                stub || *word == "voice",
                "{line}"
            );
        }
        assert!(row(text, "audio").contains("spectrogram"), "{text}");
        assert!(row(text, "mcp").contains("serve"), "{text}");
    }
    assert!(
        help.contains("vulpine --help"),
        "help points at the reference:\n{help}"
    );
}

/// After `--` a word is a text, a name or a path, also when it looks like a flag.
#[test]
fn a_word_after_two_dashes_is_never_a_flag() {
    let (_, help, _) = vulpine(&["--help"]);
    for words in [
        &["messages", "send", "kitchen", "--", "--help"][..],
        &["messages", "send", "kitchen", "--", "-h"],
        &["tool", "check", "--", "--help"],
        &["tool", "check", "--", "--helper"],
        &["tool", "describe", "--", "--help"],
        &["tool", "run", "--", "--help"],
        &["tool", "verify", "--", "--help"],
        &["models", "path", "--", "--help"],
        &["audio", "cues", "--", "--help"],
        &["audio", "spectrogram", "--", "--help"],
    ] {
        let (code, stdout, stderr) = vulpine(words);
        assert_ne!(code, 0, "{words:?}: {stdout}");
        assert_ne!(stdout, help, "{words:?}");
        assert!(!stderr.contains("unknown flag"), "{words:?}: {stderr}");
    }
}

#[test]
fn a_family_with_no_verb_names_its_own_verbs() {
    let (code, _, stderr) = vulpine(&["tool"]);
    assert_eq!(code, 64);
    for verb in ["list", "index --write", "doctor", "check <dir>"] {
        assert!(stderr.contains(verb), "{verb} missing:\n{stderr}");
    }
    let (code, _, stderr) = vulpine(&["audio"]);
    assert_eq!(code, 64);
    assert!(stderr.contains("vulpine audio spectrogram"), "{stderr}");
    let (code, _, stderr) = vulpine(&["--no-such-flag"]);
    assert_eq!(code, 64);
    assert!(stderr.contains("unknown flag --no-such-flag"), "{stderr}");
    assert!(stderr.contains("vulpine help"), "{stderr}");
}

/// The words between quotes in `text` that are spelled like an environment variable, whatever their prefix.
fn env_names(text: &str) -> Vec<String> {
    // The words of that shape nobody sets: a receipt's error codes, and the version cargo compiles in.
    const NOT_VARIABLES: [&str; 3] = ["TOOL_ERROR", "UNKNOWN_PLANT", "CARGO_PKG_VERSION"];
    text.split('"')
        .filter(|w| {
            w.contains('_')
                && w.starts_with(|c: char| c.is_ascii_uppercase())
                && w.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
                && !NOT_VARIABLES.contains(w)
        })
        .map(str::to_string)
        .collect()
}

#[test]
fn the_help_flag_names_every_variable_the_command_reads() {
    let (_, flag, _) = vulpine(&["--help"]);
    assert!(flag.contains(env_help::USAGE), "{flag}");
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut seen = 0;
    for file in ["main.rs", "receipt.rs", "mcp_serve.rs", "models_verbs.rs"] {
        for name in env_names(&std::fs::read_to_string(src.join(file)).unwrap()) {
            seen += 1;
            assert!(env_help::USAGE.contains(&name), "{file} reads {name}");
        }
    }
    assert!(seen >= 10, "the scan found {seen} names");
}
