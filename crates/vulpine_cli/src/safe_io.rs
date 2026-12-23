//! The CLI's file and text safety: every read of a file it did not write goes through a bounded reader, every write
//! refuses to follow a link at the path it was given, and what a stranger wrote is cleaned before a terminal shows it.
//!
//! - Reading: [`open_regular`], [`read_regular_bounded`], [`read_regular_string_bounded`]. A FIFO, a device and a
//!   folder are refused, and the open never waits for a writer.
//! - Writing: [`write_atomic_nofollow`] (a whole file, by rename) and [`open_write_nofollow`] (a handle).
//! - Showing: [`sanitize_terminal`] and [`redact_secrets`].
//! - [`run_command_bounded`] runs a system tool to a deadline.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Command, ExitStatus};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use rustix::fs::{open, Mode, OFlags};

use crate::child_run::{self, Limits};

static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// The system's error for an open that must not follow a link, in words: a link there is `ELOOP`, which reads as "Too
/// many levels of symbolic links" and says neither what was refused nor why.
fn nofollow_error(path: &Path, error: rustix::io::Errno, why: &str) -> io::Error {
    let linked = std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());
    if error == rustix::io::Errno::LOOP && linked {
        return io::Error::new(io::ErrorKind::InvalidInput, why);
    }
    error.into()
}

const LINK_READ: &str =
    "refused: it is a symbolic link, and this file must be a plain one in its own folder";
const LINK_WRITE: &str =
    "refused: it is a symbolic link, and nothing is written through one; name the file it points to";

/// Refuse to write at `path` when it is a link: for a caller that has something to do before its write.
pub fn refuse_link(path: &Path) -> io::Result<()> {
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, LINK_WRITE));
    }
    Ok(())
}

/// Open a file to read, only if it is a regular one. `follow_symlinks` is about the last part of the path; a link in a
/// folder above it is always followed.
pub fn open_regular(path: &Path, follow_symlinks: bool) -> io::Result<File> {
    let mut flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC;
    if !follow_symlinks {
        flags |= OFlags::NOFOLLOW;
    }
    let fd = open(path, flags, Mode::empty()).map_err(|e| {
        if follow_symlinks {
            io::Error::from(e)
        } else {
            nofollow_error(path, e, LINK_READ)
        }
    })?;
    let file = File::from(fd);
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    Ok(file)
}

/// All of a regular file's bytes; `InvalidData` when there are more than `limit`.
pub fn read_regular_bounded(
    path: &Path,
    limit: usize,
    follow_symlinks: bool,
) -> io::Result<Vec<u8>> {
    let file = open_regular(path, follow_symlinks)?;
    let mut bytes = Vec::new();
    file.take((limit as u64).saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("file exceeds maximum size ({limit} bytes)"),
        ));
    }
    Ok(bytes)
}

/// [`read_regular_bounded`] as text; `InvalidData` when it is not UTF-8.
pub fn read_regular_string_bounded(
    path: &Path,
    limit: usize,
    follow_symlinks: bool,
) -> io::Result<String> {
    let bytes = read_regular_bounded(path, limit, follow_symlinks)?;
    String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Write a whole file: a new one beside `path` with `mode`, synced, then renamed over it, so a reader sees the old bytes
/// or the new ones. The folders above it are made. A link at `path` is refused.
pub fn write_atomic_nofollow(path: &Path, bytes: &[u8], mode: u32) -> io::Result<()> {
    refuse_link(path)?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid target filename"))?;
    let seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let temp = parent.join(format!(".{name}.tmp.{}.{seq}", std::process::id()));
    let mut file = open_write_nofollow(&temp, false, true, mode)?;
    let write_res = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&temp);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(e);
    }
    Ok(())
}

/// Run a system tool (`ssh-keygen`, `codesign`) with `stdin_data` on its stdin, or an empty stdin, and answer its
/// status, stdout and stderr, each cut at `max_output_bytes`. It ends by `timeout` with `TimedOut`, whoever still holds
/// the tool's pipes; a status other than 0 is an answer, not an error (child_run.rs).
pub fn run_command_bounded(
    cmd: &mut Command,
    stdin_data: Option<&[u8]>,
    timeout: Duration,
    max_output_bytes: usize,
) -> io::Result<(ExitStatus, Vec<u8>, Vec<u8>)> {
    let ran = child_run::run(
        cmd,
        stdin_data,
        &Limits {
            timeout,
            keep_stdout: max_output_bytes,
            keep_stderr: Some(max_output_bytes),
            stop_past: None,
        },
    )?;
    if ran.timed_out {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "subprocess timed out",
        ));
    }
    Ok((ran.status, ran.stdout, ran.stderr))
}

/// Open a file to write, never through a link at its last part, and only a regular file. `append` adds to the end and
/// makes the file when it is not there; else `create_new` makes it and refuses one that is there; with neither it is
/// made or emptied. `mode` is for a file this call makes.
pub fn open_write_nofollow(
    path: &Path,
    append: bool,
    create_new: bool,
    mode: u32,
) -> io::Result<File> {
    let mut flags = OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    if append {
        flags |= OFlags::CREATE | OFlags::APPEND;
    } else if create_new {
        flags |= OFlags::CREATE | OFlags::EXCL;
    } else {
        flags |= OFlags::CREATE | OFlags::TRUNC;
    }
    let fd = open(path, flags, Mode::from_raw_mode(mode as _))
        .map_err(|e| nofollow_error(path, e, LINK_WRITE))?;
    let file = File::from(fd);
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    Ok(file)
}

/// `text` with nothing in it that moves a terminal: escape sequences, direction marks and control characters go, and a
/// line break or a tab becomes a space.
pub fn sanitize_terminal(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    let _ = chars.next();
                    for ch in chars.by_ref() {
                        if ('@'..='~').contains(&ch) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    let _ = chars.next();
                    while let Some(ch) = chars.next() {
                        if ch == '\x07' || (ch == '\x1b' && chars.peek() == Some(&'\\')) {
                            if ch == '\x1b' {
                                let _ = chars.next();
                            }
                            break;
                        }
                    }
                }
                Some(_) => {
                    let _ = chars.next();
                }
                None => {}
            }
            continue;
        }
        if matches!(
            c,
            '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}'
        ) {
            continue;
        }
        if c.is_control() {
            if matches!(c, '\n' | '\r' | '\t') {
                clean.push(' ');
            }
            continue;
        }
        clean.push(c);
    }
    clean
}

const REDACTED: &str = "[REDACTED]";

/// Whether `name` is a credential's: `token`, `--api-key`, `X-Api-Key`, `client_secret`.
fn names_secret(name: &str) -> bool {
    let name = name.to_ascii_lowercase().replace('-', "_");
    [
        "token",
        "password",
        "passwd",
        "passphrase",
        "secret",
        "api_key",
        "apikey",
        "audio_b64",
    ]
    .iter()
    .any(|word| name.ends_with(word))
}

/// `scheme://user:pass@host` with the part before the `@` gone, for every URL in `text`.
fn redact_userinfo(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (head, after) = rest.split_at(at + 3);
        out.push_str(head);
        let end = after
            .find(|c: char| c.is_whitespace() || matches!(c, '/' | '?' | '#'))
            .unwrap_or(after.len());
        match after[..end].rfind('@') {
            Some(user) => {
                out.push_str(REDACTED);
                rest = &after[user..];
            }
            None => rest = after,
        }
    }
    out + rest
}

/// How much of `rest` is the value after a name and its `:` or `=`: what opens it (spaces, a quote, an auth scheme) and
/// the value itself. `in_url` says whether the name is part of a URL, where `&` and `#` end a value too.
fn value_after(rest: &str, sep: char, auth: bool, in_url: bool) -> (usize, usize) {
    let mut open = 0;
    if sep == ':' {
        open = rest.len() - rest.trim_start_matches(' ').len();
    }
    if let Some(quote) = rest[open..]
        .chars()
        .next()
        .filter(|c| matches!(c, '"' | '\''))
    {
        let body = &rest[open + 1..];
        return (open + 1, body.find(quote).unwrap_or(body.len()));
    }
    let word_end = |text: &str| text.find(char::is_whitespace).unwrap_or(text.len());
    if auth {
        let first = &rest[open..open + word_end(&rest[open..])];
        let scheme = ["bearer", "basic", "token", "digest"];
        if scheme.contains(&first.to_ascii_lowercase().as_str()) {
            open += first.len();
            open += rest[open..].len() - rest[open..].trim_start_matches(' ').len();
        }
    }
    let body = &rest[open..];
    let ends = |c: char| c.is_whitespace() || (in_url && matches!(c, '&' | '#' | '"' | '\'' | '>'));
    let len = body.find(ends).unwrap_or(body.len());
    // What closes a clause around the value is not of it.
    let value = body[..len].trim_end_matches([',', ';', ')', '}', ']', '"', '\'']);
    (open, value.len())
}

/// Every `name=value` and `name: value` whose name is a credential's, the value gone. Each part of the text is looked
/// at a fixed number of times, however long the text and however few spaces it has.
fn redact_named(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    // Where the last word of `out` starts, how much of `out` was searched for it, and whether a `://` is in it.
    let (mut word_from, mut searched, mut in_url) = (0, 0, false);
    while let Some(at) = rest.find([':', '=']) {
        let (head, tail) = rest.split_at(at);
        out.push_str(head);
        let sep = if tail.starts_with(':') { ':' } else { '=' };
        if let Some(space) = out[searched..].rfind(' ') {
            word_from = searched + space + 1;
            in_url = false;
        }
        searched = out.len();
        rest = &tail[1..];
        // `"name"` in JSON: the quote before the `:` closes the name.
        let quoted = out[word_from..].trim_end_matches(['"', '\'']);
        let start = quoted
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_')))
            .map_or(0, |i| {
                i + quoted[i..].chars().next().map_or(1, char::len_utf8)
            });
        let name = &quoted[start..];
        let auth = name.eq_ignore_ascii_case("authorization");
        let secret = auth || names_secret(name);
        out.push(sep);
        if rest.starts_with("//") {
            in_url |= sep == ':';
            continue;
        }
        if !secret {
            continue;
        }
        let (open, len) = value_after(rest, sep, auth, in_url);
        if len == 0 || rest[open..].starts_with(REDACTED) {
            continue;
        }
        out.push_str(&rest[..open]);
        out.push_str(REDACTED);
        rest = &rest[open + len..];
    }
    out + rest
}

/// `text` for a terminal or a log (see [`sanitize_terminal`]), with what looks like a credential replaced by
/// `[REDACTED]`: a URL's user part and its `token=` queries, `Authorization` with or without a space, a credential's
/// name with `=`, `:` or, for a flag, a space before the value, the same in JSON, a `Bearer` word and an `sk-` key.
/// It reads shapes, so it is a net under messages that should hold no secret, not a proof that they hold none.
pub fn redact_secrets(text: &str) -> String {
    let named = redact_named(&redact_userinfo(&sanitize_terminal(text)));
    let mut out: Vec<&str> = Vec::new();
    let mut before = "";
    for word in named.split(' ') {
        let bare = word.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
        let follows_name = before.eq_ignore_ascii_case("bearer")
            || (before.starts_with("--") && names_secret(before) && !word.starts_with("--"));
        let key = bare.starts_with("sk-") && bare.len() >= 12;
        let shown = if (follows_name || key) && !word.is_empty() && !word.contains(REDACTED) {
            REDACTED
        } else {
            word
        };
        out.push(shown);
        before = word;
    }
    out.join(" ")
}

/// Whether a folder given on the command line can be used as one: not empty, and no control character in it.
pub fn safe_dir_arg(path: &Path) -> bool {
    let raw = path.as_os_str().to_string_lossy();
    !raw.is_empty() && !raw.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn nofollow_writers_reject_symlinks_and_fifos_and_bounded_read_saturates() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("real.txt");
        write_atomic_nofollow(&real, b"hello", 0o600).unwrap();
        assert_eq!(
            read_regular_bounded(&real, usize::MAX, false).unwrap(),
            b"hello"
        );

        let link = tmp.path().join("link.txt");
        symlink(&real, &link).unwrap();
        // Each refusal says that it is a link; the system's own words are "Too many levels of symbolic links".
        for refused in [
            write_atomic_nofollow(&link, b"evil", 0o600).unwrap_err(),
            open_write_nofollow(&link, true, false, 0o600).unwrap_err(),
            read_regular_bounded(&link, 100, false).unwrap_err(),
        ] {
            let words = refused.to_string();
            assert!(
                words.starts_with("refused: it is a symbolic link"),
                "{words}"
            );
        }
        assert_eq!(read_regular_bounded(&link, 100, true).unwrap(), b"hello");
        assert_eq!(std::fs::read(&real).unwrap(), b"hello");

        let fifo = tmp.path().join("pipe.fifo");
        let status = std::process::Command::new("/usr/bin/mkfifo")
            .arg(&fifo)
            .status()
            .expect("mkfifo runs");
        assert!(status.success());
        assert!(open_write_nofollow(&fifo, false, false, 0o600).is_err());

        let app = tmp.path().join("append.log");
        open_write_nofollow(&app, true, false, 0o600)
            .unwrap()
            .write_all(b"a\n")
            .unwrap();
        open_write_nofollow(&app, true, false, 0o600)
            .unwrap()
            .write_all(b"b\n")
            .unwrap();
        assert_eq!(std::fs::read(&app).unwrap(), b"a\nb\n");
    }

    /// Half a megabyte with no space in it. A search back to the last space from every `=` took minutes.
    #[test]
    fn redact_secrets_is_quick_on_a_long_line_without_a_space() {
        let started = std::time::Instant::now();
        for part in ["a=", "a:", "\"a\":", "https://h/?token=S3CRETV&"] {
            let line = part.repeat(512 * 1024 / part.len());
            assert!(!redact_secrets(&line).contains("S3CRETV"));
        }
        assert!(started.elapsed() < Duration::from_secs(20));
    }

    #[test]
    fn redact_secrets_covers_each_shape_a_credential_comes_in() {
        for (raw, want) in [
            (
                "https://h/x?a=1&token=S3CRETV",
                "https://h/x?a=1&token=[REDACTED]",
            ),
            (
                "https://h/x?token=S3CRETV&a=1#top",
                "https://h/x?token=[REDACTED]&a=1#top",
            ),
            (
                "https://u:S3CRETV@h/?token=S3CRETV",
                "https://[REDACTED]@h/?token=[REDACTED]",
            ),
            (
                "Authorization:Bearer S3CRETV end",
                "Authorization:Bearer [REDACTED] end",
            ),
            (
                "Authorization: Bearer S3CRETV end",
                "Authorization: Bearer [REDACTED] end",
            ),
            ("Authorization: S3CRETV", "Authorization: [REDACTED]"),
            ("--token S3CRETV --json", "--token [REDACTED] --json"),
            ("--token=S3CRETV", "--token=[REDACTED]"),
            ("--api-key S3CRETV", "--api-key [REDACTED]"),
            (
                r#"{"token":"S3CRETV","n":1}"#,
                r#"{"token":"[REDACTED]","n":1}"#,
            ),
            (
                r#"{"token": "S3CRETV", "n": 1}"#,
                r#"{"token": "[REDACTED]", "n": 1}"#,
            ),
            ("x-api-key=S3CRETV", "x-api-key=[REDACTED]"),
            ("x-api-key: S3CRETV", "x-api-key: [REDACTED]"),
            ("password: S3CRETV", "password: [REDACTED]"),
            ("client-secret=S3CRETV,", "client-secret=[REDACTED],"),
            ("audio_b64=S3CRETV", "audio_b64=[REDACTED]"),
            ("key sk-S3CRETVabcdef", "key [REDACTED]"),
            // Words about a credential are not one.
            ("the token is missing", "the token is missing"),
            ("tokens: 12 used", "tokens: 12 used"),
            ("see https://h/x?a=1 now", "see https://h/x?a=1 now"),
            ("bad token, try again", "bad token, try again"),
        ] {
            assert_eq!(redact_secrets(raw), want, "{raw}");
        }
    }
}
