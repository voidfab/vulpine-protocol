//! A person's login in a home path reads as `~`.
//!
//! Only a login is masked: `/Users/<name>` and `/home/<name>` count where a path starts, or right after a folder that
//! macOS or Linux really mounts homes under ([`mounted`]), so `/work/home/x` and `https://h.example/home/feed` keep
//! their words. A folder that starts with a dot (`/home/.local/state`) is no login. Inside quotes a login may hold spaces,
//! so there everything up to the next `/` (within [`SPACED_MAX`] bytes) is masked, a sentence's own words included. The same rule reads
//! `C:\Users\<name>` and the folder names tools make of a path by writing it with dashes (`-Users-<name>-src`).

use super::is_quote;

/// Folders a home root may sit in, besides the root of the disk.
/// In two parts, so a search of this code for machine paths does not stop at the pattern that masks them.
const ANY_ROOT: [&str; 1] = [concat!("/System/Volumes", "/Data")];
/// Folders a Linux `home` may sit in.
const LINUX_ROOT: [&str; 4] = ["/var", "/private/var", "/usr", "/export"];
/// The longest name of a mounted disk that is looked for before a home root.
const MOUNT_MAX: usize = 64;
/// The longest login that may hold a space, in bytes.
const SPACED_MAX: usize = 64;

/// The last character a reader sees: a trailing ANSI color sequence (`ESC [ ... m`, as a colored `field=` carries) is
/// skipped, so `path\u{1b}[2m=\u{1b}[0m/Users/x` reads `=` before the root, not the `m` of the escape.
fn last_visible(text: &str) -> Option<char> {
    let mut text = text;
    while let Some(stripped) = text.strip_suffix('m') {
        let codes = stripped.trim_end_matches(|ch: char| ch.is_ascii_digit() || ch == ';');
        let Some(before) = codes.strip_suffix("\u{1b}[") else {
            break;
        };
        text = before;
    }
    text.chars().next_back()
}

fn in_a_name(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.')
}

/// Where the mount folder that `before` ends with starts, when a home root right after it holds logins.
fn mounted(before: &str, linux: bool) -> Option<usize> {
    let starts_a_path =
        |at: usize| (!last_visible(&before[..at]).is_some_and(in_a_name)).then_some(at);
    let listed = ANY_ROOT
        .iter()
        .chain(LINUX_ROOT.iter().filter(|_| linux))
        .find_map(|root| starts_a_path(before.strip_suffix(root)?.len()));
    if listed.is_some() {
        return listed;
    }
    // A disk under `/Volumes` or `/mnt`: the disk's name is a person's own and may hold spaces.
    let name_at = before.rfind('/')?;
    let name = &before[name_at + 1..];
    if name.is_empty() || name.len() > MOUNT_MAX || name.contains(is_quote) {
        return None;
    }
    ["/Volumes", "/mnt"]
        .iter()
        .find_map(|root| starts_a_path(before[..name_at].strip_suffix(root)?.len()))
}

/// The length of the login at the start of `rest`, 0 when there is none. `quote` is the quote the whole path sits in.
fn login_len(rest: &str, quote: Option<char>, dashed: bool) -> usize {
    if rest.starts_with('.') {
        return 0;
    }
    let ends = |ch: char| {
        ch.is_whitespace()
            || is_quote(ch)
            || matches!(
                ch,
                '/' | '\\'
                    | ','
                    | ';'
                    | ':'
                    | ')'
                    | ']'
                    | '}'
                    | '>'
                    | '?'
                    | '&'
                    | '|'
                    | '`'
                    | '\u{1b}'
            )
            || (dashed && ch == '-')
    };
    let mut len = rest.find(ends).unwrap_or(rest.len());
    if dashed || len == 0 {
        return len;
    }
    // A login with a space: escaped for a shell, inside a quoted path, or as capitalized words up to the next `/`.
    while let Some(more) = rest[len..].strip_prefix("\\ ") {
        len += 2 + more.find(ends).unwrap_or(more.len());
    }
    if rest[len..].starts_with(' ') {
        let mut cut = rest.len().min(SPACED_MAX);
        while !rest.is_char_boundary(cut) {
            cut -= 1;
        }
        let near = &rest[..cut];
        let slash = near.find('/').filter(|at| *at > len);
        let whole = slash.is_some_and(|slash| {
            let words = &near[len + 1..slash];
            match quote {
                Some(quote) => !words.contains([quote, '\n']),
                None => {
                    words.split(' ').count() <= 2
                        && words.split(' ').all(|word| {
                            word.starts_with(char::is_uppercase)
                                && word.chars().all(|ch| ch.is_alphanumeric() || ch == '-')
                        })
                }
            }
        });
        if let Some(slash) = slash.filter(|_| whole) {
            return slash;
        }
    }
    // A sentence's own stop is not part of the name.
    rest[..len].trim_end_matches(['.', '!']).len()
}

/// `text` with every login in a home path read as `~`.
pub(super) fn scrub_home(text: String) -> String {
    let bytes = text.as_bytes();
    let mut out: Option<String> = None;
    let mut copied = 0;
    let mut at = 0;
    while let Some(step) = bytes[at..]
        .iter()
        .position(|byte| matches!(byte, b'/' | b'\\' | b'-'))
    {
        let root = at + step;
        let sep = bytes[root];
        at = root + 1;
        let word = |word: &str| {
            bytes
                .get(root + 1..root + 1 + word.len())
                .is_some_and(|found| match sep {
                    b'-' => found == word.as_bytes(),
                    _ => found.eq_ignore_ascii_case(word.as_bytes()),
                })
        };
        let (users, linux) = (word("Users"), word("home"));
        let known = users || (linux && sep != b'\\');
        if !known {
            continue;
        }
        let mut from = root + 1 + if users { 5 } else { 4 };
        let named = from;
        while bytes.get(from) == Some(&sep) {
            from += 1;
        }
        if from == named {
            continue;
        }
        let before = &text[..root];
        let mut path_at = root;
        let is_root = match last_visible(before) {
            None => true,
            // A folder name made of a path: `-Users-` anywhere a name starts, `-home-` only after a `/`.
            Some(ch) if sep == b'-' => ch == '/' || (users && !in_a_name(ch)),
            Some(ch) if !in_a_name(ch) && !ch.is_alphanumeric() => true,
            Some(_) => match mounted(before, linux) {
                Some(start) if sep == b'/' => {
                    path_at = start;
                    true
                }
                _ => false,
            },
        };
        if !is_root {
            continue;
        }
        let quote = last_visible(&text[..path_at]).filter(|ch| is_quote(*ch));
        let len = login_len(&text[from..], quote, sep == b'-');
        if len > 0 {
            let out = out.get_or_insert_with(|| String::with_capacity(text.len()));
            out.push_str(&text[copied..from]);
            out.push('~');
            copied = from + len;
        }
        at = from + len;
    }
    match out {
        Some(mut out) => {
            out.push_str(&text[copied..]);
            out
        }
        None => text,
    }
}
