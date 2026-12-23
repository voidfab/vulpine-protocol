//! The words of a line, one after another: a credential's name says what the words after it are, and a word that names
//! nothing is read by its shape.

use std::borrow::Cow;

use super::home::scrub_home;
use super::shape::scrub_shape;
use super::{is_quote, last_part, name_char, secret_name, stand_in_level, REDACTED};

/// What the words after a credential's name are.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Next {
    /// Ordinary text.
    Text,
    /// The value (`password: x`, `Bearer x`).
    Value,
    /// The value, when it is a short number (`pin: 4821`).
    Pin,
    /// The value of a command-line flag (`--token x`), unless another flag follows.
    Flag,
    /// The start of an `Authorization` value: a scheme word, then the credential.
    Auth,
    /// A further `name="value"` part of a `Digest` header.
    AuthPart,
    /// The first pair of a `Cookie` header, then each further one.
    Cookie,
    CookiePair,
}

/// What the scan carries from one word to the next.
struct Scan {
    next: Next,
    /// The last word was only a credential's name, so a lone `=` or `:` starts its value.
    named: Option<Next>,
}

/// `text` with every credential, opaque run and login blanked. Escaped quotes are already stand-ins.
pub(super) fn scrub_words(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut scan = Scan {
        next: Next::Text,
        named: None,
    };
    let mut rest = text;
    while !rest.is_empty() {
        let space = rest
            .find(|ch: char| !ch.is_whitespace())
            .unwrap_or(rest.len());
        out.push_str(&rest[..space]);
        rest = &rest[space..];
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        if end > 0 {
            rest = &rest[scan.word(rest, end, &mut out)..];
        }
    }
    scrub_home(out)
}

/// `text` as a reader sees it, without color codes and invisible characters.
fn visible(text: &str) -> Cow<'_, str> {
    if text.bytes().all(|byte| byte.is_ascii_graphic()) {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(crate::sensitive::strip_ansi_and_invisibles(text))
    }
}

/// The scheme word an `Authorization` value starts with.
fn is_scheme(word: &str) -> bool {
    ["bearer", "basic", "token", "digest", "negotiate", "ntlm"]
        .iter()
        .any(|scheme| word.eq_ignore_ascii_case(scheme))
}

/// The quote `text` opens with and where the quoted words start: past a color code and a wrapper such as `Some(`.
fn opened_quote(text: &str) -> Option<(usize, char)> {
    let mut at = 0;
    for _ in 0..6 {
        let rest = &text[at..];
        let first = rest.chars().next()?;
        if is_quote(first) {
            return Some((at + first.len_utf8(), first));
        }
        if let Some(codes) = rest.strip_prefix("\u{1b}[") {
            at += 2 + codes.find('m')? + 1;
            continue;
        }
        let wrapper = rest
            .bytes()
            .take(24)
            .position(|byte| !(byte.is_ascii_alphanumeric() || byte == b'_'))?;
        if wrapper == 0 || !rest[wrapper..].starts_with('(') {
            return None;
        }
        at += wrapper + 1;
    }
    None
}

/// How far past the line's end the closing quote of a value is looked for.
const QUOTED_LINES_MAX: usize = 16 * 1024;

/// The length of the words `quote` opened: up to the quote that closes them, or to the end of the line when none does.
/// A backslash keeps the next quote inside; an escaped quote's words also end with the document that carries them (a
/// quote of fewer escapes); an apostrophe inside a word closes nothing.
fn quoted_len(text: &str, quote: char) -> usize {
    let closes = |ch: char| {
        ch == quote
            || stand_in_level(quote)
                .is_some_and(|level| ch == '"' || stand_in_level(ch).is_some_and(|it| it < level))
    };
    let mut line_end = None;
    let mut escaped = false;
    let mut chars = text.char_indices().peekable();
    while let Some((at, ch)) = chars.next() {
        if escaped {
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if closes(ch) {
            let inside = ch == '\'' && chars.peek().is_some_and(|(_, next)| next.is_alphanumeric());
            if !inside {
                return at;
            }
        } else if ch == '\n' {
            line_end = line_end.or(Some(at));
        }
        if line_end.is_some_and(|end| at - end > QUOTED_LINES_MAX) {
            break;
        }
    }
    line_end.unwrap_or(text.len())
}

/// True for the words this scrubber writes, so a line scrubbed twice reads the same.
fn already_blanked(text: &str) -> bool {
    text.starts_with("[redacted")
}

/// Splits `word` into its leading and trailing punctuation and the core between.
fn trim_punct(word: &str) -> (&str, &str, &str) {
    let is_edge = |ch: char| {
        matches!(
            ch,
            '"' | '\'' | '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';' | '<' | '>' | '\\'
        ) || stand_in_level(ch).is_some()
    };
    let start = word.len() - word.trim_start_matches(is_edge).len();
    let core_end = word.trim_end_matches(is_edge).len().max(start);
    (&word[..start], &word[start..core_end], &word[core_end..])
}

impl Scan {
    /// Writes the word at the start of `rest` (its first `end` bytes) to `out`, scrubbed, and says how much of `rest`
    /// that took: a quoted credential runs past the word.
    fn word(&mut self, rest: &str, end: usize, out: &mut String) -> usize {
        let word = &rest[..end];
        let parts = trim_punct(word);
        let named = self.named.take();
        match std::mem::replace(&mut self.next, Next::Text) {
            Next::Text => {}
            next => {
                if let Some(used) = self.value(rest, parts, next, out) {
                    return used;
                }
            }
        }
        let (lead, core, trail) = parts;
        if core.is_empty() {
            out.push_str(word);
            return end;
        }
        // `password = x`, `password =x`: the separator stands apart from the name.
        if let Some(next) = named {
            if matches!(core, "=" | ":") {
                out.push_str(word);
                self.next = next;
                return end;
            }
            let glued = lead.is_empty()
                && core.starts_with(['=', ':'])
                && !core[1..].starts_with(['=', ':']);
            if glued {
                out.push_str(&core[..1]);
                self.next = next;
                return 1;
            }
        }
        let seen = visible(core);
        let seen = seen.trim();
        if seen.eq_ignore_ascii_case("bearer") {
            self.next = Next::Value;
            out.push_str(word);
            return end;
        }
        if seen.starts_with("--") && flag_takes_a_secret(seen) {
            self.next = Next::Flag;
            out.push_str(word);
            return end;
        }
        out.push_str(lead);
        // A URL's query, a `a=1,b=2` list and a JSON object glued to a field (`body="{"token":"x"}"`) are several
        // `name=value` pairs in one word. A credential's value runs to its closing quote, else to the end of the
        // word (or the next `&` of a query), whatever `,`, `;` or `?` it holds.
        let query_at = core.find('?');
        // The query of a URL or of a request's path, whose parameters are named by a protocol, not by a log field.
        let url_query = query_at.filter(|at| core[..*at].contains('/'));
        let mut from = 0;
        while from <= core.len() {
            let stop = core[from..]
                .find(['?', '&', ',', ';', '{'])
                .map_or(core.len(), |at| from + at);
            let piece = &core[from..stop];
            let in_query = url_query.is_some_and(|at| at < from);
            if let Some((value_at, next)) = secret_value_start(piece, in_query) {
                let value_from = from + value_at;
                out.push_str(&core[from..value_from]);
                let at = lead.len() + value_from;
                if let Some((open, quote)) = opened_quote(&rest[at..]) {
                    return at + blank_quoted(&rest[at..], open, quote, out);
                }
                from = value_end(core, value_from, query_at);
                let ends_word = from == core.len();
                self.next = scrub_value(&core[value_from..from], next, ends_word, trail, out);
            } else {
                out.push_str(&scrub_piece(piece));
                from = stop;
            }
            let Some(ch) = core[from..].chars().next() else {
                break;
            };
            out.push(ch);
            from += ch.len_utf8();
        }
        out.push_str(trail);
        let only_a_name = !seen.is_empty()
            && seen.chars().all(name_char)
            && trail.chars().all(is_quote)
            && lead.chars().all(|ch| is_quote(ch) || ch == '{');
        if only_a_name {
            self.named = names_a_secret(seen);
        }
        end
    }

    /// The word after a credential's name, read as its value; `None` when `next` does not hold for this word and it is
    /// ordinary text after all.
    fn value(
        &mut self,
        rest: &str,
        (lead, core, trail): (&str, &str, &str),
        next: Next,
        out: &mut String,
    ) -> Option<usize> {
        let end = lead.len() + core.len() + trail.len();
        let fits = match next {
            Next::Text => false,
            Next::Pin => is_pin(core),
            Next::Flag => !core.starts_with('-'),
            Next::AuthPart | Next::CookiePair => core.contains('='),
            Next::Value | Next::Auth | Next::Cookie => true,
        };
        if !fits {
            return None;
        }
        let quoted = opened_quote(rest).or_else(|| {
            // A nested object is no quoted value: all of its first word goes.
            let last = lead.chars().next_back().filter(|ch| is_quote(*ch))?;
            (!lead.contains('{')).then_some((lead.len(), last))
        });
        if let Some((open, quote)) = quoted {
            return Some(blank_quoted(rest, open, quote, out));
        }
        if core.is_empty() {
            // Only brackets or commas so far: the value is still to come.
            self.next = next;
            out.push_str(&rest[..end]);
            return Some(end);
        }
        let seen = visible(core);
        if matches!(next, Next::Value | Next::Auth) && is_scheme(seen.trim()) {
            // `Authorization: Bearer abc`: the scheme word and the credential both go.
            self.next = next;
        } else {
            self.next = further_part(next, core, trail);
        }
        out.push_str(lead);
        if core == "redacted" && lead.ends_with('[') {
            out.push_str(core);
        } else {
            out.push_str(REDACTED);
        }
        out.push_str(trail);
        // A quoted part of a header (`realm="a b",`) runs to its closing quote, then to the end of that word.
        let quote = core.char_indices().find(|(_, ch)| is_quote(*ch));
        if let Some((at, quote)) = quote.filter(|_| next != Next::Value) {
            let open = lead.len() + at + quote.len_utf8();
            let close = open + quoted_len(&rest[open..], quote);
            if close >= end {
                let tail = &rest[close..];
                let past = tail.find(char::is_whitespace).unwrap_or(tail.len());
                self.next = further_part(next, core, &tail[..past]);
                return Some(close + past);
            }
        }
        Some(end)
    }
}

/// Writes `text` up to its opening quote, with the quoted words blanked, and says where the closing quote is.
fn blank_quoted(text: &str, open: usize, quote: char, out: &mut String) -> usize {
    let len = quoted_len(&text[open..], quote);
    out.push_str(&text[..open]);
    if len > 0 {
        out.push_str(REDACTED);
    }
    open + len
}

/// What follows a header's value: the next pair of a cookie after a `;`, the next part of a digest after a `,`.
fn further_part(header: Next, value: &str, trail: &str) -> Next {
    let trail = trail.trim_start_matches(is_quote);
    match header {
        Next::Cookie | Next::CookiePair if trail.starts_with(';') => Next::CookiePair,
        Next::Auth | Next::AuthPart if trail.ends_with(',') && value.contains('=') => {
            Next::AuthPart
        }
        _ => Next::Text,
    }
}

/// `--token`, `--api-key`: a flag whose value is the next word. A flag that only counts, names a file or turns
/// something off is none.
fn flag_takes_a_secret(flag: &str) -> bool {
    let name = flag.trim_start_matches('-');
    let last = last_part(name);
    !name.starts_with("no-")
        && name.chars().all(name_char)
        && secret_name(name)
        && [
            "token",
            "secret",
            "password",
            "passwd",
            "passphrase",
            "passcode",
            "key",
            "apikey",
            "credential",
            "credentials",
            "cookie",
            "authorization",
            "code",
            "psk",
            "otp",
            "totp",
        ]
        .iter()
        .any(|word| last.eq_ignore_ascii_case(word))
}

/// A number a person types to be let in.
fn is_pin(value: &str) -> bool {
    let seen = visible(value);
    let digits = seen.trim_matches(|ch: char| !ch.is_ascii_alphanumeric());
    (4..=12).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit())
}

/// What the value of the field `name` is, when the name alone says it is a credential.
fn names_a_secret(name: &str) -> Option<Next> {
    if secret_name(name) {
        let lowered = name.to_ascii_lowercase();
        return Some(if lowered.contains("cookie") {
            Next::Cookie
        } else if lowered.contains("authorization") {
            Next::Auth
        } else {
            Next::Value
        });
    }
    last_part(name)
        .eq_ignore_ascii_case("pin")
        .then_some(Next::Pin)
}

/// A name that says credential only for some values or only in a URL's query.
fn weak_secret(name: &str, value: &str, in_query: bool) -> bool {
    let named = |names: &[&str]| names.iter().any(|known| name.eq_ignore_ascii_case(known));
    if in_query && !value.is_empty() {
        let last = last_part(name);
        let signed = ["sig", "signature"]
            .iter()
            .any(|known| last.eq_ignore_ascii_case(known));
        if signed || named(&["code", "key", "auth"]) {
            return true;
        }
    }
    if !named(&["auth"]) {
        return false;
    }
    // `auth=none`, `auth=401` and a tracing target (`gateway::auth: ...`) say how, not with what.
    let value = visible(value);
    let value = value.trim_matches(|ch: char| is_quote(ch) || matches!(ch, '}' | ')' | ']'));
    let target = value.starts_with(':');
    let status = value.len() <= 3 && value.bytes().all(|byte| byte.is_ascii_digit());
    let mut bytes = value.bytes();
    let plain_word = bytes.all(|byte| byte.is_ascii_lowercase() || matches!(byte, b'_' | b'-'));
    !(target || status || plain_word)
}

/// How much of the text before a separator is read as a name.
const NAME_MAX: usize = 64;

/// Where the value starts when `piece` is `name=value` or `name:value` for a credential's name (the value may be empty
/// or only quotes: it is then in the next word), and what follows the name.
fn secret_value_start(piece: &str, in_query: bool) -> Option<(usize, Next)> {
    let mut seg_start = 0;
    for (at, ch) in piece.char_indices() {
        if !matches!(ch, '=' | ':') {
            continue;
        }
        let value = &piece[at + 1..];
        if !value.starts_with("//") {
            let trimmed = |from: usize| {
                let mut from = from.max(at.saturating_sub(NAME_MAX));
                while !piece.is_char_boundary(from) {
                    from += 1;
                }
                visible(&piece[from..at])
            };
            let edge = |ch: char| !name_char(ch);
            let segment = trimmed(seg_start);
            let segment = segment.trim_matches(edge);
            let found = names_a_secret(segment)
                .or_else(|| {
                    (seg_start > 0).then(|| names_a_secret(trimmed(0).trim_matches(edge)))?
                })
                .filter(|next| {
                    *next != Next::Pin || value.trim_matches(is_quote).is_empty() || is_pin(value)
                })
                .or_else(|| weak_secret(segment, value, in_query).then_some(Next::Value));
            if let Some(next) = found {
                return Some((at + 1, next));
            }
        }
        seg_start = at + 1;
    }
    None
}

/// The end of an unquoted credential's value that starts at `value_from` in `core`: the next `&` of a URL query, else
/// the end of the word.
fn value_end(core: &str, value_from: usize, query_at: Option<usize>) -> usize {
    // `&` ends the value only inside a URL query (a `?` came before the name); elsewhere it is part of the secret.
    if query_at.is_some_and(|at| at < value_from) {
        return core[value_from..]
            .find('&')
            .map_or(core.len(), |at| value_from + at);
    }
    core.len()
}

/// Writes an unquoted credential's value, blanked, and says what the next word is.
fn scrub_value(value: &str, named: Next, ends_word: bool, trail: &str, out: &mut String) -> Next {
    let closer = |ch: char| is_quote(ch) || matches!(ch, '}' | ')' | ']');
    let bare = value.trim_matches(closer);
    if bare.is_empty() {
        // `password:` or `"password":` with the value in the next word.
        out.push_str(value);
        let closed = trail.starts_with([',', ';', '}', ')', ']']);
        return if ends_word && !closed {
            named
        } else {
            Next::Text
        };
    }
    if already_blanked(bare) {
        out.push_str(value);
        return Next::Text;
    }
    out.push_str(REDACTED);
    out.push_str(&value[value.trim_end_matches(closer).len()..]);
    if is_scheme(&visible(bare)) {
        // `authorization=Bearer abc`: the scheme word is this value, the credential is the next word.
        return if named == Next::Auth {
            named
        } else {
            Next::Value
        };
    }
    if ends_word {
        further_part(named, value, trail)
    } else {
        Next::Text
    }
}

fn scrub_piece(piece: &str) -> Cow<'_, str> {
    // `name=value` with a plain field name: the shape rules read the value, so `turn_id=<uuid>` keeps its name.
    if let Some(at) = piece.find(['=', ':']) {
        // A JSON-quoted pair (`"psk":"<hex>"`, which the word split leaves as `psk":"<hex>`) is read the same way:
        // the quotes around the name and the value are set aside and the value is shape-checked under the name.
        let closer = |ch: char| is_quote(ch) || matches!(ch, '}' | ']' | ')');
        let name = piece[..at].trim_matches(is_quote);
        let value = &piece[at + 1..];
        let opening = value.len() - value.trim_start_matches(is_quote).len();
        let inner = value[opening..].trim_end_matches(closer);
        let plain = !name.is_empty() && name.len() < 32 && name.chars().all(name_char);
        if plain && !inner.chars().all(|ch| ch == '=') {
            return match scrub_shape(inner, name) {
                Cow::Borrowed(same) if same == inner => Cow::Borrowed(piece),
                blanked => {
                    let from = at + 1 + opening;
                    let (head, tail) = (&piece[..from], &piece[from + inner.len()..]);
                    Cow::Owned(format!("{head}{blanked}{tail}"))
                }
            };
        }
    }
    scrub_shape(piece, "")
}
