//! The sensitive-text gate: `sensitive_admin_text` refuses a value that names a credential, a home
//! path, a URL or markup, in plain text or after percent, HTML-entity and base64 decoding (bounded:
//! an input or a decode fan-out past its bound is refused). The gateway's Admin export and the Admin
//! shells' projections both ask this one function.

use std::collections::{BTreeSet, VecDeque};

use base64::{alphabet, engine, Engine as _};
use percent_encoding::percent_decode_str;

/// True for Unicode bidi control/override characters and invisible format characters
/// that can spoof display order or split sensitive keywords.
pub fn is_bidi_or_invisible(ch: char) -> bool {
    matches!(
        ch,
        '\u{00AD}'
            | '\u{061C}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

/// True for control characters or bidi/invisible spoofing characters.
pub fn is_unsafe_admin_char(ch: char) -> bool {
    ch.is_control() || is_bidi_or_invisible(ch)
}

/// Strips ANSI CSI/OSC escape sequences and bidi/invisible characters, collapsing
/// Unicode/ASCII whitespace runs into a single ASCII space.
pub fn strip_ansi_and_invisibles(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut prev_space = false;
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    let mut prev_esc = false;
                    for c in chars.by_ref() {
                        if c == '\x07' || (prev_esc && c == '\\') {
                            break;
                        }
                        prev_esc = c == '\x1b';
                    }
                }
                _ => {}
            }
            continue;
        }
        if is_bidi_or_invisible(ch) {
            continue;
        }
        if admin_fold_whitespace(ch) {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
            continue;
        }
        prev_space = false;
        out.push(ch);
    }
    out
}

/// The plain-text half of the gate (also the gateway's key and probe check).
pub fn sensitive_plain_admin_text(lowered: &str) -> bool {
    [
        "authorization",
        "cookie",
        "api_key",
        "api-key",
        "bearer ",
        "basic ",
        "proxy-authorization",
        "set-cookie",
        "password",
        "secret",
        "token",
        "/users/",
        "/home/",
        "~/",
        "\\users\\",
        ":\\users\\",
        "://",
        "?",
        "#",
        "<",
        ">",
    ]
    .iter()
    .any(|forbidden| lowered.contains(forbidden))
}

fn sensitive_decoded_admin_text(candidate: &str, lowered: &str) -> bool {
    let keyword_hit = [
        "authorization",
        "cookie",
        "api_key",
        "api-key",
        "bearer ",
        "basic ",
        "proxy-authorization",
        "set-cookie",
        "password",
        "secret",
        "token",
        "/users/",
        "/home/",
        "\\users\\",
        ":\\users\\",
        "<script",
        "javascript:",
        "onerror=",
    ]
    .iter()
    .any(|forbidden| lowered.contains(forbidden));
    if keyword_hit {
        return true;
    }
    // 2-3 byte punctuation markers only apply to clean UTF-8 text; lossy/control binary decodes
    // of legitimate model IDs can otherwise produce accidental `~/` or `</` pairs.
    let clean_text = !candidate.contains('\u{fffd}')
        && candidate
            .chars()
            .all(|ch| !ch.is_control() || matches!(ch, '\t' | '\n' | '\r'));
    clean_text
        && ["~/", "://", "</", "<!", "<?"]
            .iter()
            .any(|forbidden| lowered.contains(forbidden))
}

fn decoded_admin_text(bytes: &[u8]) -> Option<String> {
    let decoded = String::from_utf8_lossy(bytes).into_owned();
    let characters = decoded.chars().count();
    let replacements = decoded
        .chars()
        .filter(|character| *character == '\u{fffd}')
        .count();
    let printable = decoded
        .chars()
        .filter(|character| character.is_ascii_graphic() || *character == ' ')
        .count();
    if replacements == 0 || (printable >= 3 && printable.saturating_mul(2) > characters) {
        Some(decoded)
    } else {
        None
    }
}

fn admin_fold_whitespace(character: char) -> bool {
    matches!(
        character,
        '\u{0009}'
            ..='\u{000d}'
            | '\u{0020}'
            | '\u{00a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

fn folded_base64_windows(value: &str) -> Option<Vec<String>> {
    const MAX_FOLDED_RUN: usize = 64;
    const MAX_FOLDED_COMPACT_BYTES: usize = 1_024;
    const MAX_FOLDED_WINDOWS: usize = 4_096;
    let mut windows = Vec::new();
    let mut run = String::new();
    let push_window = |windows: &mut Vec<String>, s: String| -> Option<()> {
        if windows.len() >= MAX_FOLDED_WINDOWS {
            return None;
        }
        windows.push(s);
        Some(())
    };
    let flush = |run: &mut String, windows: &mut Vec<String>| -> Option<()> {
        if run.is_empty() {
            return Some(());
        }
        let fragments: Vec<&str> = run.split(admin_fold_whitespace).collect();
        if fragments.len() > MAX_FOLDED_RUN {
            return None;
        }
        let compact = fragments.concat();
        if compact.len() > MAX_FOLDED_COMPACT_BYTES {
            return None;
        }
        for start in 0..fragments.len() {
            let mut joined = String::new();
            for fragment in fragments.iter().skip(start) {
                joined.push_str(fragment);
                if joined.len() >= 8 {
                    push_window(windows, joined.clone())?;
                }
            }
        }
        for start in 0..compact.len() {
            for end_trim in 0..4 {
                let end = compact.len().saturating_sub(end_trim);
                if end >= start + 8 {
                    push_window(windows, compact[start..end].to_string())?;
                }
            }
        }
        for alphanumeric_run in compact.split(|character: char| !character.is_ascii_alphanumeric())
        {
            if alphanumeric_run.len() < 8 {
                continue;
            }
            for start in 0..alphanumeric_run.len() {
                for end_trim in 0..4 {
                    let end = alphanumeric_run.len().saturating_sub(end_trim);
                    if end >= start + 8 {
                        push_window(windows, alphanumeric_run[start..end].to_string())?;
                    }
                }
            }
        }
        run.clear();
        Some(())
    };

    for character in value.chars() {
        if admin_fold_whitespace(character)
            || character.is_ascii_alphanumeric()
            || matches!(character, '+' | '/' | '_' | '-' | '=')
        {
            run.push(character);
            if run.len() > MAX_FOLDED_COMPACT_BYTES * 2 {
                return None;
            }
        } else {
            flush(&mut run, &mut windows)?;
        }
    }
    flush(&mut run, &mut windows)?;
    Some(windows)
}

pub fn sensitive_admin_text(value: &str) -> bool {
    const MAX_INPUT_BYTES: usize = 4_096;
    const MAX_UNIQUE_CANDIDATES: usize = 4_096;
    const MAX_TRANSFORM_ATTEMPTS: usize = 16_384;

    if value.len() > MAX_INPUT_BYTES {
        return true;
    }

    let mut seen = BTreeSet::new();
    let mut pending = VecDeque::new();
    seen.insert(value.to_string());
    pending.push_back((value.to_string(), false));
    let mut attempts = 0_usize;

    while let Some((candidate, transformed)) = pending.pop_front() {
        let lowered = candidate.to_ascii_lowercase();
        let stripped = strip_ansi_and_invisibles(&candidate);
        let stripped_lower = stripped.to_ascii_lowercase();
        if if transformed {
            sensitive_decoded_admin_text(&candidate, &lowered)
                || (stripped_lower != lowered
                    && sensitive_decoded_admin_text(&stripped, &stripped_lower))
        } else {
            sensitive_plain_admin_text(&lowered)
                || (stripped_lower != lowered && sensitive_plain_admin_text(&stripped_lower))
        } {
            return true;
        }
        let mut decoded_candidates = Vec::new();

        let percent_decoded: Vec<u8> = percent_decode_str(&candidate).collect();
        if percent_decoded != candidate.as_bytes() {
            if let Some(decoded) = decoded_admin_text(&percent_decoded) {
                decoded_candidates.push(decoded);
            }
        }
        let decoded_html = html_escape::decode_html_entities(&candidate);
        if decoded_html != candidate {
            decoded_candidates.push(decoded_html.into_owned());
        }

        let mut base64_tokens: Vec<String> = candidate
            .split(|character: char| {
                !(character.is_ascii_alphanumeric()
                    || matches!(character, '+' | '/' | '_' | '-' | '='))
            })
            .filter(|token| token.len() >= 8)
            .map(ToOwned::to_owned)
            .collect();
        if candidate.chars().all(|character| {
            admin_fold_whitespace(character)
                || character.is_ascii_alphanumeric()
                || matches!(character, '+' | '/' | '_' | '-' | '=')
        }) {
            let compact: String = candidate
                .chars()
                .filter(|character| !admin_fold_whitespace(*character))
                .collect();
            if compact.len() >= 8 {
                base64_tokens.push(compact);
            }
        }
        let Some(folded) = folded_base64_windows(&candidate) else {
            return true;
        };
        base64_tokens.extend(folded);

        let unique_tokens: BTreeSet<String> = base64_tokens.into_iter().collect();
        let forgiving_config = engine::GeneralPurposeConfig::new()
            .with_decode_allow_trailing_bits(true)
            .with_decode_padding_mode(engine::DecodePaddingMode::Indifferent);
        let standard_engine = engine::GeneralPurpose::new(&alphabet::STANDARD, forgiving_config);
        for token in unique_tokens {
            attempts += 1;
            if attempts > MAX_TRANSFORM_ATTEMPTS {
                return true;
            }
            let normalized = token.replace('-', "+").replace('_', "/");
            if let Ok(decoded) = standard_engine.decode(normalized) {
                if let Some(decoded) = decoded_admin_text(&decoded) {
                    decoded_candidates.push(decoded);
                }
            }
        }

        for decoded in decoded_candidates {
            if decoded.len() > MAX_INPUT_BYTES {
                return true;
            }
            if seen.insert(decoded.clone()) {
                if seen.len() > MAX_UNIQUE_CANDIDATES {
                    return true;
                }
                pending.push_back((decoded, true));
            }
        }
    }

    false
}
