//! What is blanked by its shape alone, whatever it is called: the `user:pass@` of a URL, a provider's token, a JWT, a
//! PEM header and a long opaque run.

use std::borrow::Cow;

use super::{is_quote, REDACTED};

/// `scheme://user:pass@host` anywhere in `text`: the userinfo goes, whatever the password holds.
pub(super) fn scrub_userinfo(text: &str) -> Cow<'_, str> {
    if !text.contains('@') || !text.contains("://") {
        return Cow::Borrowed(text);
    }
    let ends = |ch: char| {
        ch.is_whitespace() || matches!(ch, '"' | '<' | '>' | '`') || (ch != '\'' && is_quote(ch))
    };
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut word_end = 0;
    let mut next = text.find("://");
    while let Some(scheme) = next {
        let start = scheme + 3;
        if word_end < start {
            word_end = text[start..].find(ends).map_or(text.len(), |at| start + at);
        }
        next = text[start..].find("://").map(|at| start + at);
        // The next URL of the same word starts at its scheme.
        let end = next.filter(|at| *at < word_end).map_or(word_end, |at| {
            let before = text[start..at].trim_end_matches(|ch: char| ch.is_ascii_alphanumeric());
            start + before.len()
        });
        let cut = userinfo_end(&text[start..end]);
        if cut > 0 {
            out.push_str(&text[copied..start]);
            out.push_str(REDACTED);
            copied = start + cut;
        }
    }
    out.push_str(&text[copied..]);
    Cow::Owned(out)
}

/// The length of the userinfo at the start of `url` (what follows `://`), 0 when it has none. A password written
/// without its percent escapes may hold the characters that end a host, so an `@` further on counts too, unless a
/// port or a query already explains it.
fn userinfo_end(url: &str) -> usize {
    let authority = &url[..url.find('/').unwrap_or(url.len())];
    let after_colon = authority.find(':').map(|at| &url[at + 1..]);
    let is_port = |text: &str| text.len() <= 5 && text.bytes().all(|byte| byte.is_ascii_digit());
    if let Some(at) = authority.rfind('@') {
        let Some(query) = authority.find(['?', '#']).filter(|query| *query < at) else {
            return at;
        };
        return match authority[..query].split_once(':') {
            None => 0,
            Some((_, port)) if is_port(port) && authority[query..at].contains('=') => 0,
            Some(_) => at,
        };
    }
    let Some(password) = after_colon.filter(|_| !authority.starts_with('[')) else {
        return 0;
    };
    let ends = password.find(['/', '?', '#']).unwrap_or(password.len());
    if is_port(&password[..ends]) {
        return 0;
    }
    url.rfind('@').unwrap_or(0)
}

/// A canonical UUID (a session, turn or item id).
fn is_uuid(text: &str) -> bool {
    text.len() == 36
        && text.char_indices().all(|(at, ch)| match at {
            8 | 13 | 18 | 23 => ch == '-',
            _ => ch.is_ascii_hexdigit(),
        })
}

fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len && text.chars().all(|ch| ch.is_ascii_hexdigit())
}

/// Field names (whole, lower-cased) whose 64-hex value is a digest, not a key.
const DIGEST_NAMES: [&str; 6] = [
    "sha",
    "sha256",
    "digest",
    "git_sha",
    "commit",
    "model_sha256",
];

/// Field names (whole, lower-cased) whose UUID or 40-hex value is an id of a turn, a session, a request or a build.
const ID_NAMES: [&str; 6] = [
    "turn_id",
    "session_id",
    "request_id",
    "build",
    "commit",
    "git_sha",
];

/// Folders of a path whose 40-hex child is a commit: a code host's page and the paths rustc writes in a panic.
const COMMIT_FOLDERS: [&str; 6] = ["commit", "commits", "tree", "blob", "rev", "rustc"];

/// A shape that names a build, a model or a turn and is no secret, kept only under an exact allowlisted field name:
/// a 64-hex digest (also as `sha256:<hex>`) under [`DIGEST_NAMES`], a UUID or a 40-hex sha under [`ID_NAMES`]. A name
/// that merely contains one (`shared_key`, `mysha256`) shields nothing, and an unnamed value is never kept.
fn known_safe_id(text: &str, name: &str) -> bool {
    let named = |names: &[&str]| names.iter().any(|known| name.eq_ignore_ascii_case(known));
    let digest = text.strip_prefix("sha256:").unwrap_or(text);
    (is_hex(digest, 64) && named(&DIGEST_NAMES))
        || ((is_uuid(text) || is_hex(text, 40)) && named(&ID_NAMES))
}

/// The shortest run that is long enough to be a key.
const OPAQUE_MIN: usize = 32;
/// The shortest token any provider rule knows (`sk-` or `xoxb-` and its payload).
const TOKEN_MIN: usize = 15;
/// Inside a longer path or sentence a long segment also needs this many letters and digits in a row: the dashed name
/// of a model or a file with its 16-digit build hash has none.
const DENSE_MIN: usize = 17;

fn opaque_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '+' | '/' | '=' | '_' | '-')
}

fn mixed(text: &str) -> bool {
    text.bytes().any(|byte| byte.is_ascii_digit())
        && text.bytes().any(|byte| byte.is_ascii_alphabetic())
}

fn opaque_run(text: &str) -> bool {
    text.len() >= OPAQUE_MIN && text.chars().all(opaque_char) && mixed(text)
}

/// One segment of a longer path or word.
fn opaque_segment(segment: &str, parent: &str) -> bool {
    segment.len() >= OPAQUE_MIN
        && !(is_hex(segment, 40) && COMMIT_FOLDERS.contains(&parent))
        && segment
            .split(['_', '-'])
            .any(|run| run.len() >= DENSE_MIN && mixed(run))
}

/// `text` with every opaque segment blanked, `None` when it holds none.
fn scrub_segments(text: &str) -> Option<String> {
    let mut out: Option<String> = None;
    let mut copied = 0;
    let mut parent = "";
    let mut at = 0;
    for segment in text.split(|ch: char| ch == '/' || !opaque_char(ch)) {
        if opaque_segment(segment, parent) {
            let out = out.get_or_insert_with(|| String::with_capacity(text.len()));
            out.push_str(&text[copied..at]);
            out.push_str(REDACTED);
            copied = at + segment.len();
        }
        at += segment.len();
        parent = if text[at..].starts_with('/') {
            segment
        } else {
            ""
        };
        at += text[at..].chars().next().map_or(0, char::len_utf8);
    }
    out.map(|mut out| {
        out.push_str(&text[copied..]);
        out
    })
}

/// `piece` as it may be printed, read as the value of the field `name` (empty for none): a token blanks all of it, a
/// long opaque run or path segment only itself. A known-safe id under its own field name stays.
pub(super) fn scrub_shape<'a>(piece: &'a str, name: &str) -> Cow<'a, str> {
    if piece.len() < TOKEN_MIN && !piece.starts_with("-----BEGIN") {
        return Cow::Borrowed(piece);
    }
    let token = matches!(vulpine_redact::redact_standard(piece), found if found != piece)
        || (piece.starts_with("xoxs-") && piece.len() >= 20)
        || (piece.starts_with("AIza") && piece.len() >= 30)
        || {
            let jwt = piece.trim_end_matches('.');
            jwt.starts_with("eyJ") && (2..=4).contains(&jwt.matches('.').count()) && jwt.len() >= 30
        }
        || piece.starts_with("-----BEGIN");
    if token {
        return Cow::Borrowed(REDACTED);
    }
    if piece.len() < OPAQUE_MIN {
        return Cow::Borrowed(piece);
    }
    // A sentence's own stop, a code span's backtick or a typographic quote beside the run is not part of it.
    let run = piece.trim_matches(|ch| !opaque_char(ch));
    if known_safe_id(run, name) {
        return Cow::Borrowed(piece);
    }
    if opaque_run(run) && (run.len() == piece.len() || !run.contains('/')) {
        let lead = piece.len() - piece.trim_start_matches(|ch| !opaque_char(ch)).len();
        return Cow::Owned(format!(
            "{}{REDACTED}{}",
            &piece[..lead],
            &piece[lead + run.len()..]
        ));
    }
    scrub_segments(piece).map_or(Cow::Borrowed(piece), Cow::Owned)
}
