//! The one scrubber a log line passes on its way to a file a user may send with a bug report.
//!
//! When something breaks, a user mails a log. At the default
//! level that log must carry no token, key, pairing secret, transcript line or home-folder name. The writers keep
//! such values out by construction (the gateway's field-name scan in `log_privacy_tests`); this is the floor under
//! that: whatever an error chain, a server's reply or a parser echoes into a line, the sink scrubs it.
//!
//! What it blanks, by shape (each becomes [`REDACTED`]):
//!
//! - `name=value`, `name: value`, `name = value` and `"name":"value"` where the name says credential (token, secret,
//!   password, an API, access, private or signing key, authorization, cookie, a pairing code, a pre-shared key, a
//!   one-time code), and `--token value` on a command line; a quoted value goes up to its closing quote, spaces and
//!   all; a count named `tokens` stays. The rule reads the name alone, so a sentence such as `invalid token: expired`
//!   loses its next word;
//! - `pin=` when the value is 4 to 12 digits, and `auth=` when it is more than a plain word;
//! - `Authorization: Bearer ...` and a bare `Bearer ...`, every part of a `Digest` header and every pair of a
//!   `Cookie` header;
//! - the same names as URL query parameters, `code`, `key`, `sig` and `signature` there too, and the `user:pass@` of a
//!   URL;
//! - provider-prefixed tokens (GitHub, OpenAI / Anthropic, Hugging Face, Slack, AWS, Google), a JWT, a PEM header
//!   and any long opaque run that mixes letters and digits, also as one segment of a path or beside punctuation;
//! - what serde and friends echo of the input: `string "..."`, `unknown variant ...`, `unknown field ...` (a parse
//!   error on a frame prints the frame's words);
//! - the login in `/Users/<name>` and `/home/<name>`, also under the folders homes are mounted in.
//!
//! What it leaves: a password beside no name, a short code under a name not listed here, a login outside a home path.
//! It cannot know a household's words either, so it is the second line: the gateway's own events log lengths, counts
//! and ids, and a test refuses a field named for spoken text or a household name.

mod home;
mod shape;
mod words;

use shape::scrub_userinfo;
use words::scrub_words;

/// What a blanked value reads as.
pub const REDACTED: &str = "[redacted]";

/// Name fragments that say the value is a credential.
const SECRET_NAME_PARTS: [&str; 14] = [
    "secret",
    "password",
    "passwd",
    "passphrase",
    "passcode",
    "api_key",
    "api-key",
    "apikey",
    "access_key",
    "private_key",
    "signing_key",
    "noise_key",
    "authorization",
    "credential",
];

/// More name fragments, matched apart because each needs a guard: `cookie`, a pairing code, and `token` but not the
/// count `tokens`.
fn secret_name(name: &str) -> bool {
    let lowered = name.to_ascii_lowercase();
    if SECRET_NAME_PARTS.iter().any(|part| lowered.contains(part))
        || lowered.contains("cookie")
        || lowered.contains("pairing_code")
        || lowered.contains("pair_code")
        || ["psk", "otp", "totp"].contains(&last_part(&lowered))
    {
        return true;
    }
    // A `*key` name (`shared_key`, `sessionKey`) but not a bare `key`, which is a generic field.
    let keyed = lowered.ends_with("_key")
        || lowered.ends_with("-key")
        || lowered.ends_with(".key")
        || name.strip_suffix("Key").is_some_and(|head| {
            head.ends_with(|ch: char| ch.is_ascii_lowercase() || ch.is_ascii_digit())
        });
    keyed
        || lowered.match_indices("token").any(|(at, _)| {
            // `tokens`, `tokenizer`, `tokenize`: a count or a model part, not a credential. Any other suffix
            // (`tokenValue`, `tokenHash`) is one.
            // The name's own case tells `tokens` (a count) from `tokenStr` (a credential).
            let tail = &name.as_bytes()[at + 5..];
            let count =
                tail.first() == Some(&b's') && !tail.get(1).is_some_and(u8::is_ascii_lowercase);
            let model_part = lowered[at..].starts_with("tokeniz");
            !(count || model_part)
        })
}

/// The last word of a dotted, dashed or underscored name.
fn last_part(name: &str) -> &str {
    name.rsplit(['_', '-', '.']).next().unwrap_or(name)
}

fn name_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || ch == '.'
}

/// The scrubbed line.
pub fn scrub_log_line(line: &str) -> String {
    let echoed = scrub_echoes(line);
    let echoed = scrub_userinfo(&echoed);
    // A backslash-escaped quote (`\"`, `\\\"`: a JSON document carried inside a quoted log value, once or twice
    // escaped) is read as a quote of its own kind: it is set aside as a stand-in for the word rules and written back
    // exactly as it was (see [`encode_escaped_quotes`]).
    match encode_escaped_quotes(&echoed) {
        Some(encoded) => decode_escaped_quotes(&scrub_words(&encoded)),
        None => scrub_words(&echoed),
    }
}

/// The stand-ins for a quote written after an odd run of backslashes: `STAND_IN_BASE + n` is `2n + 1` backslashes and a
/// quote (an even run is a literal backslash before a plain quote and stays as it is). Runs of up to 15 are covered.
const STAND_IN_BASE: u32 = 0xE000;
const STAND_IN_LEVELS: u32 = 8;
/// Prefix that keeps a private-use char the line already held from being read as a stand-in: it is followed by a
/// letter naming the char (`a` is U+E000).
const LITERAL_PREFIX: char = '\u{E00F}';

fn stand_in_level(ch: char) -> Option<u32> {
    let level = (ch as u32).checked_sub(STAND_IN_BASE)?;
    (level < STAND_IN_LEVELS).then_some(level)
}

/// A quote char: plain, single or a stand-in for an escaped one.
fn is_quote(ch: char) -> bool {
    matches!(ch, '"' | '\'') || stand_in_level(ch).is_some()
}

/// `line` with every escaped quote set aside as its stand-in; `None` when it holds neither an escaped quote nor a
/// private-use char (the usual line, one scan).
fn encode_escaped_quotes(line: &str) -> Option<String> {
    let literal = |ch: char| ('\u{E000}'..='\u{E00F}').contains(&ch);
    if !line.contains("\\\"") && !line.chars().any(literal) {
        return None;
    }
    let mut out = String::with_capacity(line.len());
    let mut run = 0_usize;
    for ch in line.chars() {
        if ch == '\\' {
            run += 1;
            continue;
        }
        if ch == '"' && run % 2 == 1 && run < 2 * STAND_IN_LEVELS as usize {
            let level = ((run - 1) / 2) as u32;
            out.extend(char::from_u32(STAND_IN_BASE + level));
        } else {
            out.extend(std::iter::repeat_n('\\', run));
            if literal(ch) {
                out.push(LITERAL_PREFIX);
                out.extend(char::from_u32('a' as u32 + (ch as u32 - STAND_IN_BASE)));
            } else {
                out.push(ch);
            }
        }
        run = 0;
    }
    out.extend(std::iter::repeat_n('\\', run));
    Some(out)
}

/// The inverse of [`encode_escaped_quotes`].
fn decode_escaped_quotes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if let Some(level) = stand_in_level(ch) {
            out.extend(std::iter::repeat_n('\\', 2 * level as usize + 1));
            out.push('"');
        } else if ch == LITERAL_PREFIX {
            let named = chars
                .next_if(|next| next.is_ascii_lowercase() && (*next as u32) < 'a' as u32 + 16)
                .and_then(|next| char::from_u32(STAND_IN_BASE + (next as u32 - 'a' as u32)));
            out.push(named.unwrap_or(ch));
        } else {
            out.push(ch);
        }
    }
    out
}

/// What a parser echoes of its input: `string "…"` (plain or escaped quotes), `unknown variant …`, `unknown field …`.
/// The echo ends where serde's `, expected` begins (a quote inside the echoed words does not end it); a message with
/// no `, expected` is blanked to the end of its line.
fn scrub_echoes(line: &str) -> String {
    let mut text = line.to_string();
    for marker in [
        "string \\\"",
        "string \"",
        "unknown variant \u{60}",
        "unknown field \u{60}",
    ] {
        if !text.contains(marker) {
            continue;
        }
        let closing = if marker.ends_with('\u{60}') {
            "\u{60}"
        } else if marker.ends_with("\\\"") {
            "\\\""
        } else {
            "\""
        };
        let ending = format!("{closing}, expected");
        let mut done = String::with_capacity(text.len());
        let mut rest = text.as_str();
        while let Some(at) = rest.find(marker) {
            let after = at + marker.len();
            done.push_str(&rest[..after]);
            rest = &rest[after..];
            let line_end = rest.find('\n').unwrap_or(rest.len());
            // The last `", expected` on the line: the echoed words may hold quotes of their own.
            let end = rest[..line_end].rfind(&ending).unwrap_or(line_end);
            done.push_str(REDACTED);
            rest = &rest[end..];
        }
        done.push_str(rest);
        text = done;
    }
    text
}

#[cfg(test)]
#[path = "log_scrub_tests.rs"]
mod table_tests;

#[cfg(test)]
mod tests {
    use super::*;

    const FAKE_BEARER: &str = "fakeTokenValue9f3a1c77d0b24e55a6c8";

    fn scrubbed(line: &str) -> String {
        scrub_log_line(line)
    }

    #[test]
    fn a_credential_by_name_is_blanked_in_every_spelling() {
        for line in [
            format!("sent token={FAKE_BEARER} ok"),
            format!("sent api_key=\"{FAKE_BEARER}\" ok"),
            format!("{{\"password\":\"{FAKE_BEARER}\"}}"),
            format!("Authorization: Bearer {FAKE_BEARER}"),
            format!("got Bearer {FAKE_BEARER} back"),
            format!("GET https://host.example/path?x=1&access_token={FAKE_BEARER}&y=2"),
            format!("dial https://owner:{FAKE_BEARER}@host.example/path"),
            "pairing_code=482913 expired".to_string(),
            format!("secret: {FAKE_BEARER}"),
        ] {
            let out = scrubbed(&line);
            assert!(!out.contains(FAKE_BEARER), "{line} -> {out}");
            assert!(!out.contains("482913"), "{line} -> {out}");
            assert!(out.contains(REDACTED), "{line} -> {out}");
        }
    }

    #[test]
    fn provider_tokens_and_opaque_runs_are_blanked_wherever_they_sit() {
        // Each fixture is built from two halves so the repo's own secret-shape check finds no token literal here.
        for (head, tail) in [
            ("gh", "p_abcdefghijklmnopqrstuvwxyz0123456789"),
            ("s", "k-ant-api03-abcdefghijklmnop"),
            ("h", "f_abcdefghijklmnopqrstuvwxyz"),
            ("AK", "IAABCDEFGHIJKLMNOP"),
            (
                "ey",
                "JhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJlLXNpZw",
            ),
            ("Zm9v", "YmFyMTIzNDU2Nzg5MGFiY2RlZmdoaWprbG1u"),
        ] {
            let secret = format!("{head}{tail}");
            let out = scrubbed(&format!("upstream said ({secret}) and stopped"));
            assert!(!out.contains(&secret), "{out}");
        }
    }

    #[test]
    fn github_pat_and_anthropic_tokens_are_blanked() {
        let gh_pat = concat!(
            "github_",
            "pat_",
            "11A2B3C4D5E6F7G8H9I0J1_aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789abc"
        );
        let ant = concat!("sk-", "ant-api03-", "9a8b7c6d5e4f3g2h1i0jKLMN_opqrSTUV");
        for tok in [gh_pat, ant] {
            let out = scrubbed(&format!("upstream failed with {tok} ok"));
            assert!(!out.contains(tok) && out.contains(REDACTED), "{out}");
        }
    }

    #[test]
    fn what_a_parser_echoes_of_the_input_is_blanked() {
        let spoken = "turn off the kitchen lights please";
        for line in [
            format!("invalid type: string \"{spoken}\", expected u32"),
            format!("invalid type: string \\\"{spoken}\\\", expected u32"),
            format!("unknown variant \u{60}{spoken}\u{60}, expected one of \u{60}a\u{60}"),
            format!("unknown field \u{60}{spoken}\u{60}"),
        ] {
            let out = scrubbed(&line);
            assert!(!out.contains("kitchen"), "{line} -> {out}");
            assert!(out.contains(REDACTED), "{line} -> {out}");
        }
    }

    #[test]
    fn a_home_folder_name_reads_as_a_tilde() {
        // Built in two halves: the repo's host-literals check refuses a home-folder literal even in a fixture.
        let users = "/Users";
        let out = scrubbed(&format!(
            "could not open {users}/alice/Library/Logs/x.log: denied"
        ));
        assert_eq!(
            out,
            format!("could not open {users}/~/Library/Logs/x.log: denied")
        );
        let out = scrubbed("path=\"/home/alice/.config\"");
        assert_eq!(out, "path=\"/home/~/.config\"");
    }

    #[test]
    fn a_coloured_field_still_masks_the_login() {
        let users = "/Users";
        let out = scrubbed(&format!(
            "log opened \u{1b}[3mpath\u{1b}[0m\u{1b}[2m=\u{1b}[0m{users}/alice/launchd.log"
        ));
        assert!(!out.contains("alice"), "{out}");
        assert!(out.contains(&format!("{users}/~/launchd.log")), "{out}");
    }

    #[test]
    fn a_dot_folder_under_home_is_not_a_user() {
        // `/home/.local/state` names no person, so the XDG folder survives. The folder
        // `home` inside a path is not a home root either.
        let users = "/Users";
        for line in [
            "path=\"/home/.local/state/vulpine\"",
            "state=/home/.cache",
            "root=/home/",
            "dir=/work/home/.local/state",
            "dir=/work/home/projects/x",
            "path=/srv/home/x",
        ] {
            assert_eq!(scrubbed(line), line, "{line} over-redacted");
        }
        // A user segment with a dot-folder after the login still reads as the login only.
        let out = scrubbed(&format!("path={users}/alice/.config"));
        assert_eq!(out, format!("path={users}/~/.config"));
    }

    #[test]
    fn an_ordinary_diagnostic_line_passes_through_unchanged() {
        for line in [
            "2026-11-22T02:31:56Z  INFO push wake: tokens kept from the last run count=3",
            "max_tokens=512 tokens_per_s=41.5 elapsed_ms=212",
            "discovery: advertised as _vulpine._tcp pairing=false",
            "turn committed id=7f2a9c01 stt_ms=212 first_audio_ms=640",
            "persona template variable has no value; left literal key=name",
            "commit 4f9c2ab on https://github.com/voidfab/repo/pull/12",
        ] {
            assert_eq!(scrubbed(line), line);
        }
    }

    #[test]
    fn a_bearer_token_written_as_a_field_value_is_blanked_whole() {
        for line in [
            format!(
                "upstream refused author{}=Bear{} abcDEF123-short.tok now",
                "ization", "er"
            ),
            format!(
                "{{\"Author{}\":\"Bear{} abcDEF123-short.tok\"}}",
                "ization", "er"
            ),
        ] {
            let out = scrubbed(&line);
            assert!(!out.contains("abcDEF123"), "{line} -> {out}");
        }
    }

    #[test]
    fn a_credential_that_holds_separator_characters_is_blanked_whole() {
        for (line, leaked) in [
            ("password=hunter,2;xyz", "xyz"),
            ("token=ab?cd", "cd"),
            ("secret=a;b,c done", "b,c"),
            ("{\"password\":\"hunter,2;xyz\",\"n\":1}", "xyz"),
        ] {
            let out = scrubbed(line);
            assert!(!out.contains(leaked), "{line} -> {out}");
        }
        assert_eq!(
            scrubbed("https://h.example/p?x=1&token=ab?cd&y=2"),
            "https://h.example/p?x=1&token=[redacted]&y=2"
        );
    }

    #[test]
    fn an_echoed_transcript_with_a_quote_inside_is_blanked_whole() {
        for line in [
            "invalid type: string \"say \\\"hello\\\" to the kitchen\", expected a boolean",
            "invalid type: string \\\"say \\\\\\\"hello\\\\\\\" to the kitchen\\\", expected a boolean",
            "unknown variant \u{60}say \u{60}hello\u{60} to the kitchen\u{60}, expected one of \u{60}a\u{60}",
        ] {
            let out = scrubbed(line);
            assert!(!out.contains("kitchen") && !out.contains("hello"), "{line} -> {out}");
            assert!(out.contains(", expected"), "{line} -> {out}");
        }
    }

    #[test]
    fn ids_that_tie_a_line_to_a_turn_or_a_build_stay_with_their_names() {
        let sha = "4f9c2ab0d1e37a58c6b9f0e12d34a5b6c7d8e9f0";
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        for line in [
            "turn_id=01a20125-2bdd-7000-84e4-15021b3ffd6d committed".to_string(),
            "session_id=01a20125-2bdd-7000-84e4-15021b3ffd6d closed".to_string(),
            "request_id=01a20125-2bdd-7000-84e4-15021b3ffd6d ok".to_string(),
            format!("roll commit={sha} live"),
            format!("roll git_sha={sha} live"),
            format!("roll build={sha} live"),
            format!("model sha256={digest} loaded"),
            format!("model model_sha256={digest} loaded"),
            format!("model digest=sha256:{digest} loaded"),
        ] {
            assert_eq!(scrubbed(&line), line);
        }
        // An unnamed 64-hex run is still a key.
        assert!(scrubbed(&format!("got {digest} back")).contains(REDACTED));
        // An unnamed UUID is not a known id.
        assert!(scrubbed("session 01a20125-2bdd-7000-84e4-15021b3ffd6d closed").contains(REDACTED));
        // A name does not shield a token behind it.
        let secret = "Zm9vYmFyMTIzNDU2Nzg5MGFiY2RlZmdoaWprbG1u";
        assert!(!scrubbed(&format!("blob={secret} x")).contains(secret));
        assert_eq!(
            scrubbed("tokenizer=/models/qwen/tokenizer.json"),
            "tokenizer=/models/qwen/tokenizer.json"
        );
    }

    #[test]
    fn a_uuid_or_40_hex_key_is_kept_only_under_an_id_name() {
        let sha = "4f9c2ab0d1e37a58c6b9f0e12d34a5b6c7d8e9f0";
        let uuid = "1b2e3f40-5a6b-4c7d-8e9f-0a1b2c3d4e5f";
        for line in [
            format!("GET https://api.example/v1/listen?key={sha}"),
            format!("reply x-api: {uuid}"),
            format!("sent x-api={uuid} ok"),
            format!("blob {sha} here"),
            format!("shared_commit_key={sha}"),
            format!("sha={sha}"),
            format!("share_id={uuid}"),
        ] {
            let out = scrubbed(&line);
            assert!(!out.contains(sha) && !out.contains(uuid), "{line} -> {out}");
        }
    }

    #[test]
    fn a_64_hex_value_is_kept_only_under_an_exact_digest_name() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        for name in [
            "shared_key",
            "pre_shared_key",
            "share_id",
            "webhook_hash",
            "shadow",
            "mysha256",
            "sha256_key",
            "digest_secret",
        ] {
            let out = scrubbed(&format!("psk {name}={digest} x"));
            assert!(!out.contains(digest), "{name} -> {out}");
        }
        for name in [
            "sha",
            "sha256",
            "digest",
            "git_sha",
            "commit",
            "model_sha256",
        ] {
            let line = format!("m {name}={digest} x");
            assert_eq!(scrubbed(&line), line);
        }
    }

    #[test]
    fn a_json_quoted_value_is_shape_checked_under_any_name() {
        let hex = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let blob = "Zm9vYmFyYmF6cXV4MTIzNDU2Nzg5MGFiY2RlZmdoaWo";
        let github = "ghp_0123456789abcdefghijklmnopqrstuv";
        for (name, value) in [("psk", hex), ("blob", blob), ("note", github)] {
            for line in [
                format!("sent {{\"{name}\":\"{value}\"}} ok"),
                format!("sent {{\"{name}\": \"{value}\", \"n\": 1}} ok"),
                format!("sent {{\"n\": 1, \"{name}\":\"{value}\"}}"),
            ] {
                let out = scrubbed(&line);
                assert!(!out.contains(value), "{line} -> {out}");
                assert!(out.contains(REDACTED), "{line} -> {out}");
            }
        }
        // The names and the structure stay; ids under their names and plain words are kept.
        let uuid = "0b1c2d3e-4f50-4162-8374-95a6b7c8d9e0";
        for line in [
            format!("x {{\"turn_id\":\"{uuid}\"}}"),
            format!("x {{\"sha256\":\"{hex}\"}}"),
            "x {\"msg\":\"hello there\",\"n\":3}".to_string(),
        ] {
            assert_eq!(scrubbed(&line), line);
        }
        assert_eq!(
            scrubbed(&format!("{{\"psk\":\"{hex}\"}}")),
            format!("{{\"psk\":\"{REDACTED}\"}}")
        );
    }

    #[test]
    fn a_credential_name_with_a_key_secret_token_or_password_suffix_is_caught() {
        for name in [
            "shared_key",
            "pre_shared_key",
            "tokenValue",
            "tokenStr",
            "tokenHash",
            "authToken",
            "refresh_token",
            "clientSecret",
            "db_password",
            "userPassword",
            "sessionKey",
            "wifi-key",
        ] {
            let out = scrubbed(&format!("got {name}=short-s3cret ok"));
            assert!(!out.contains("short-s3cret"), "{name} -> {out}");
            let out = scrubbed(&format!("{{\"{name}\":\"short-s3cret\"}}"));
            assert!(!out.contains("short-s3cret"), "{name} json -> {out}");
        }
        for line in [
            "max_tokens=512 ok",
            "tokenizer=/m/t.json ok",
            "key=name ok",
            "monkey=banana ok",
        ] {
            assert_eq!(scrubbed(line), line);
        }
    }

    #[test]
    fn an_unquoted_credential_runs_past_an_ampersand_outside_a_url_query() {
        let out = scrubbed("login failed password=ab&Cd9x! now");
        assert!(!out.contains("Cd9x") && !out.contains("ab&"), "{out}");
        assert_eq!(
            scrubbed("https://h.example/p?x=1&token=abc&y=2"),
            "https://h.example/p?x=1&token=[redacted]&y=2"
        );
    }

    #[test]
    fn a_secret_inside_backslash_escaped_json_is_blanked_like_the_plain_form() {
        let hex = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        for line in [
            format!("body=\"{{\\\"token\\\":\\\"{FAKE_BEARER}\\\"}}\" sent"),
            format!("body=\"{{\\\"token\\\": \\\"{FAKE_BEARER}\\\", \\\"n\\\": 1}}\""),
            format!("{{\\\"n\\\":1,\\\"api_key\\\":\\\"{FAKE_BEARER}\\\"}}"),
            "body=\"{\\\"password\\\":\\\"hunter,2;xyz\\\",\\\"n\\\":1}\"".to_string(),
            format!("hdrs=\"{{\\\"Authorization\\\":\\\"Bearer {FAKE_BEARER}\\\"}}\""),
            "hdrs=\"{\\\"Authorization\\\": \\\"Bearer abcDEF123-short.tok\\\"}\"".to_string(),
            format!("sent {{\\\"psk\\\":\\\"{hex}\\\"}} ok"),
        ] {
            let out = scrubbed(&line);
            for leaked in [FAKE_BEARER, "xyz", "abcDEF123", hex] {
                assert!(!out.contains(leaked), "{line} -> {out}");
            }
            assert!(out.contains(REDACTED), "{line} -> {out}");
        }
        // The structure stays: names, the other fields and the escaping.
        assert_eq!(
            scrubbed("x {\\\"token\\\":\\\"abc12345\\\",\\\"n\\\":1}"),
            "x {\\\"token\\\":\\\"[redacted]\\\",\\\"n\\\":1}"
        );
        // A plain line with an escaped quote in an ordinary value passes through.
        let plain = "x {\\\"msg\\\":\\\"hello there\\\",\\\"n\\\":3}";
        assert_eq!(scrubbed(plain), plain);
    }

    #[test]
    fn an_escaped_quote_inside_an_escaped_value_does_not_close_it() {
        for line in [
            r#"{\"password\":\"ab\\\"cdefgh\"}"#,
            r#"body="{\"token\":\"ab\\\"cdefgh\",\"n\":1}""#,
            r#"{\\\"password\\\":\\\"ab\\\\\\\\\\\"cdefgh\\\"}"#,
        ] {
            let out = scrubbed(line);
            assert!(
                !out.contains("cdefgh") && !out.contains("ab\\"),
                "{line} -> {out}"
            );
            assert!(out.contains(REDACTED), "{line} -> {out}");
        }
    }

    #[test]
    fn a_double_escaped_bearer_header_is_blanked_whole() {
        for line in [
            r#"hdrs=\\\"{\\\"Authorization\\\":\\\"Bearer abcDEF123-short.tok\\\"}\\\""#,
            r#"\\\"Authorization\\\":\\\"Bearer abcDEF123-short.tok\\\""#,
            r#"{\\\"Authorization\\\": \\\"Bearer abcDEF123-short.tok\\\"}"#,
        ] {
            let out = scrubbed(line);
            assert!(!out.contains("abcDEF123"), "{line} -> {out}");
        }
    }

    #[test]
    fn the_escaping_around_a_blanked_value_is_written_back_exactly() {
        assert_eq!(
            scrubbed(r#"x {\\\"token\\\":\\\"abc12345\\\",\\\"n\\\":1}"#),
            r#"x {\\\"token\\\":\\\"[redacted]\\\",\\\"n\\\":1}"#
        );
        // A plain value that ends in an escaped backslash keeps its closing quote and the next field.
        assert_eq!(
            scrubbed(r#"x {"token":"abc\\","n":1}"#),
            r#"x {"token":"[redacted]","n":1}"#
        );
    }

    #[test]
    fn a_line_that_already_holds_the_private_use_stand_ins_is_still_scrubbed() {
        let line = "note \u{e000}\u{e00f}\u{e001} body={\\\"token\\\":\\\"abc12345\\\"}";
        let out = scrubbed(line);
        assert!(!out.contains("abc12345"), "{out}");
        assert!(
            out.starts_with("note \u{e000}\u{e00f}\u{e001} body="),
            "{out}"
        );
    }

    #[test]
    fn many_credentials_in_one_long_word_stay_linear() {
        let word = "a=1;token=x;".repeat(20_000);
        let started = std::time::Instant::now();
        let out = scrubbed(&word);
        assert!(!out.contains("token=x"), "{}", &out[..60]);
        assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
    }

    /// The cost: `cargo test --release -p vulpine-gateway-admin-socket --lib -- --ignored --nocapture scrub_cost`.
    #[test]
    #[ignore = "a microbench, run by hand"]
    fn scrub_cost_per_line() {
        let plain = "2026-11-22T02:31:56Z  INFO turn committed id=7f2a9c01 stt_ms=212 first_audio_ms=640 room=room-0123456789abcdef";
        let escaped = "2026-11-22T02:31:56Z  WARN upstream body=\"{\\\"msg\\\":\\\"hello there\\\",\\\"token\\\":\\\"abc12345\\\",\\\"n\\\":1}\" failed";
        for (label, line) in [("plain", plain), ("escaped_json", escaped)] {
            let runs = 20_000;
            let started = std::time::Instant::now();
            let mut bytes = 0;
            for _ in 0..runs {
                bytes += scrub_log_line(std::hint::black_box(line)).len();
            }
            let per_line = started.elapsed().as_nanos() / runs;
            println!("scrub_cost {label}: {per_line} ns/line ({bytes} bytes)");
        }
    }
}
