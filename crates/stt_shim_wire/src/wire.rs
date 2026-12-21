//! The STT worker wire's text frames, as the gateway's reader takes them.
//!
//! Every speech event carries the numeric `utteranceId` the gateway groups into one cohort: a `status` whose message
//! holds "speech start" or "speech end", an `interim` with the running text, and a `final`, which the gateway reads as
//! speech end and then the final. A `status` with any other words is no speech event (a `getstatus` answer).

use serde_json::json;

/// Maximum incoming binary audio frame size accepted by STT shims (4 MiB).
pub const MAX_AUDIO_FRAME_BYTES: usize = 4 * 1024 * 1024;
/// Maximum incoming worker text control frame size (64 KiB).
pub const MAX_CONTROL_FRAME_BYTES: usize = 64 * 1024;
/// Maximum incoming upstream JSON text frame size (1 MiB).
pub const MAX_UPSTREAM_FRAME_BYTES: usize = 1024 * 1024;

/// A `status` frame: `words` "speech start" or "speech end" for a speech event under `utterance_id`.
#[must_use]
pub fn status(words: &str, utterance_id: u32) -> String {
    json!({ "type": "status", "message": words, "utteranceId": utterance_id }).to_string()
}

/// A `status` frame with no utterance: the answer to `getstatus`, which the gateway reads as no speech event.
#[must_use]
pub fn ready(words: &str) -> String {
    json!({ "type": "status", "message": words }).to_string()
}

/// An `interim` frame: the running text of the open utterance so far.
#[must_use]
pub fn interim(text: &str, utterance_id: u32) -> String {
    json!({ "type": "interim", "text": text, "utteranceId": utterance_id }).to_string()
}

/// A `final` frame: the utterance's settled text.
#[must_use]
pub fn final_text(text: &str, utterance_id: u32) -> String {
    json!({ "type": "final", "text": text, "utteranceId": utterance_id }).to_string()
}

/// A `flushed` frame (after): the answer to the gateway's `flush`. Every final the flush produced
/// went out before it, so no final of the audio sent so far is still coming.
#[must_use]
pub fn flushed() -> String {
    json!({ "type": "flushed" }).to_string()
}

/// An `error` frame, scoped to one utterance or to none.
#[must_use]
pub fn error(message: &str, utterance_id: Option<u32>) -> String {
    let mut error = json!({ "type": "error", "message": message });
    if let Some(utterance_id) = utterance_id {
        error["utteranceId"] = json!(utterance_id);
    }
    error.to_string()
}

/// Returns the longest UTF-8 prefix of `text` whose byte length is at most `max_bytes`.
#[must_use]
pub fn truncate_utf8(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Returns `true` for Unicode bidi format/override controls that can spoof displayed text.
#[must_use]
pub fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

fn strip_ansi_and_controls(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut cleaned = String::with_capacity(raw.len().min(4096));
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1b {
            i += 1;
            if i < bytes.len() && bytes[i] == b'[' {
                i += 1;
                while i < bytes.len() && !(0x40..=0x7e).contains(&bytes[i]) {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
            } else if i < bytes.len() && bytes[i] == b']' {
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == 0x07 {
                        i += 1;
                        break;
                    }
                    if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                        i += 2;
                        break;
                    }
                    i += 1;
                }
            }
            continue;
        }
        let Some(ch) = raw[i..].chars().next() else {
            break;
        };
        i += ch.len_utf8();
        if ch.is_whitespace() {
            cleaned.push(' ');
        } else if !ch.is_control() && !is_bidi_control(ch) {
            cleaned.push(ch);
        }
    }
    cleaned
}

fn redact_kv_pairs(text: &str) -> String {
    const KEY_PREFIXES: &[&str] = &[
        "api_key=",
        "apikey=",
        "api-key=",
        "token=",
        "access_token=",
        "secret=",
        "password=",
        "key=",
        "authorization:",
    ];
    let mut out = String::with_capacity(text.len());
    let mut redact_next = false;
    let mut pos = 0usize;
    while pos < text.len() {
        let rest = &text[pos..];
        let ws_len = rest
            .find(|c: char| !c.is_whitespace())
            .unwrap_or(rest.len());
        if ws_len > 0 {
            out.push_str(&rest[..ws_len]);
            pos += ws_len;
            continue;
        }
        let word_len = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let word = &rest[..word_len];
        pos += word_len;

        if redact_next {
            if word.starts_with("[REDACTED:") {
                out.push_str(word);
            } else {
                out.push_str("[REDACTED:kv_secret]");
            }
            redact_next = false;
            continue;
        }
        let lower = word.to_ascii_lowercase();
        if lower == "bearer" || lower == "basic" {
            out.push_str(word);
            redact_next = true;
            continue;
        }
        if let Some(prefix) = KEY_PREFIXES.iter().find(|p| lower.starts_with(**p)) {
            let cut = prefix.len();
            if word.len() > cut {
                out.push_str(&word[..cut]);
                let val = &word[cut..];
                if val.starts_with("[REDACTED:") {
                    out.push_str(val);
                } else {
                    out.push_str("[REDACTED:kv_secret]");
                }
                continue;
            }
            out.push_str(word);
            redact_next = true;
            continue;
        }
        out.push_str(word);
    }
    out
}

/// Redacts common API keys, bearer tokens, and credential query/key-value pairs from a log/error line.
#[must_use]
pub fn redact_secrets(text: &str) -> String {
    let standard = vulpine_redact::redact_standard(text);
    redact_kv_pairs(&standard)
}

/// Strips userinfo, query parameters, fragments, and control/bidi characters from a URL for safe logging.
#[must_use]
pub fn redact_url(url: &str) -> String {
    let bounded = truncate_utf8(url, 512);
    let cleaned = strip_ansi_and_controls(bounded);
    let trimmed = cleaned.trim();
    let without_frag = trimmed.split('#').next().unwrap_or_default();
    let (base, has_query) = match without_frag.split_once('?') {
        Some((b, _)) => (b, true),
        None => (without_frag, false),
    };
    let sanitized = if let Some((scheme, rest)) = base.split_once("://") {
        let (auth, path) = match rest.find('/') {
            Some(pos) => (&rest[..pos], &rest[pos..]),
            None => (rest, ""),
        };
        let safe_auth = match auth.rsplit_once('@') {
            Some((_, host)) => format!("<redacted>@{host}"),
            None => auth.to_string(),
        };
        format!("{scheme}://{safe_auth}{path}")
    } else {
        match base.rsplit_once('@') {
            Some((_, host)) => format!("<redacted>@{host}"),
            None => base.to_string(),
        }
    };
    let with_q = if has_query {
        format!("{sanitized}?<redacted>")
    } else {
        sanitized
    };
    redact_secrets(&with_q).chars().take(200).collect()
}

/// `words` as one line of at most `max_chars` characters: an upstream's error text never spans frames, leaks
/// ANSI/control/bidi characters or secrets, or grows unboundedly.
#[must_use]
pub fn one_line(words: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let scan_budget = max_chars.saturating_mul(16).max(4096);
    let bounded = truncate_utf8(words, scan_budget);
    let cleaned = strip_ansi_and_controls(bounded);
    let redacted = redact_secrets(&cleaned);
    let mut collapsed = String::with_capacity(redacted.len().min(max_chars));
    for (idx, word) in redacted.split_whitespace().enumerate() {
        if idx > 0 {
            collapsed.push(' ');
        }
        collapsed.push_str(word);
    }
    collapsed.chars().take(max_chars).collect()
}
