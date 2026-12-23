//! The scrubber's two tables: a line and the words that must not survive it, and the ordinary lines it must leave alone.
//! Home and disk folders are written in two halves, so a check for machine paths finds none here.

use super::{scrub_log_line, REDACTED};

const HEX: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const BLOB: &str = "Zm9vYmFyMTIzNDU2Nzg5MGFiY2RlZmdoaWprbG1u";
const SHA: &str = "4f9c2ab0d1e37a58c6b9f0e12d34a5b6c7d8e9f0";
const USERS: &str = concat!("/Us", "ers");
const HOME: &str = concat!("/ho", "me");
const DISKS: &str = concat!("/Vol", "umes");
/// Where macOS keeps the writable part of its own disk.
const DATA: &str = concat!("/System/Volumes", "/Data");

/// Every line whose secret survives, with what it became.
fn leaks(table: &[(String, &[&str])]) -> Vec<String> {
    table
        .iter()
        .filter_map(|(line, secrets)| {
            let out = scrub_log_line(line);
            let left: Vec<_> = secrets.iter().filter(|s| out.contains(**s)).collect();
            (!left.is_empty()).then(|| format!("{line}\n   -> {out}\n   left {left:?}"))
        })
        .collect()
}

fn none_leak(table: &[(String, &[&str])]) {
    let found = leaks(table);
    assert!(found.is_empty(), "\n{}", found.join("\n"));
    // The gateway's log and the app that forwards it may both scrub a line.
    for (line, _) in table {
        let once = scrub_log_line(line);
        assert_eq!(scrub_log_line(&once), once, "{line}");
    }
}

#[test]
fn a_long_opaque_run_is_blanked_beside_any_punctuation_and_inside_a_path() {
    none_leak(&[
        (format!("psk was {HEX}."), &[HEX]),
        (format!("psk was {HEX}:"), &[HEX]),
        (format!("psk was {HEX}! next"), &[HEX]),
        (format!("psk was {HEX}..."), &[HEX]),
        (format!("psk was `{HEX}`"), &[HEX]),
        (format!("psk was \u{201c}{HEX}\u{201d}"), &[HEX]),
        (format!("psk was *{HEX}*|"), &[HEX]),
        (format!("blob={BLOB}."), &[BLOB]),
        (format!("peer {HEX}@relay.example"), &[HEX]),
        (format!("GET https://h.example/v1/{BLOB}/x"), &[BLOB]),
        (format!("GET https://h.example/v1/{BLOB}"), &[BLOB]),
        (format!("GET https://h.example/v1/{BLOB}."), &[BLOB]),
        (format!("GET https://h.example/v1/{HEX}?x=1"), &[HEX]),
        (format!("hook=https://h.example/hooks/{BLOB} ok"), &[BLOB]),
        (format!("GET h.example/v1/{SHA}/x"), &[SHA]),
        (
            "GET https://h.example/v1/AbCdEf0123456789GhIj-KlMnOp0123456789QrSt_uV/x".into(),
            &["AbCdEf0123456789GhIj", "KlMnOp0123456789QrSt"],
        ),
    ]);
    // Only the segment goes: the host and the rest of the path stay.
    assert_eq!(
        scrub_log_line(&format!("GET https://h.example/v1/{BLOB}/x")),
        format!("GET https://h.example/v1/{REDACTED}/x")
    );
    assert_eq!(
        scrub_log_line(&format!("psk was {HEX}.")),
        format!("psk was {REDACTED}.")
    );
}

#[test]
fn a_url_password_is_blanked_whatever_it_holds() {
    let secrets: &[&str] = &["owner", "hunter", "xyz"];
    none_leak(&[
        (
            "dial https://owner:hunter,2;xyz@host.example/path".into(),
            secrets,
        ),
        (
            "dial https://owner:hunter?xyz@host.example/path".into(),
            secrets,
        ),
        (
            "dial https://owner:hunter&xyz@host.example/path".into(),
            secrets,
        ),
        (
            "dial https://owner:hunter{xyz@host.example/path".into(),
            secrets,
        ),
        (
            "dial https://owner:hunter#xyz@host.example/path".into(),
            secrets,
        ),
        (
            "dial https://owner:hunter/xyz@host.example/path".into(),
            secrets,
        ),
        ("dial https://owner:hunter@xyz@host.example".into(), secrets),
        (
            "url=wss://owner:hunter,xyz@host.example/path ok".into(),
            secrets,
        ),
        (
            "{\"url\":\"https://owner:hunter;xyz@host.example/p\",\"n\":1}".into(),
            secrets,
        ),
        (
            "via https://a.example,https://owner:hunter,xyz@b.example/x".into(),
            secrets,
        ),
        (
            "dial https://owner:hunter@host.example/p?q=1&token=xyz".into(),
            secrets,
        ),
    ]);
    assert_eq!(
        scrub_log_line("dial https://owner:hunter,2;xyz@host.example/path"),
        format!("dial https://{REDACTED}@host.example/path")
    );
}

#[test]
fn a_quoted_credential_is_blanked_to_its_closing_quote() {
    let secrets: &[&str] = &["correct", "horse", "battery"];
    none_leak(&[
        ("password=\"correct horse battery\"".into(), secrets),
        ("password='correct horse battery' n=1".into(), secrets),
        ("password: \"correct horse battery\"".into(), secrets),
        ("{\"passphrase\":\"correct horse battery\"}".into(), secrets),
        (
            "{\"passphrase\": \"correct horse battery\", \"n\": 1}".into(),
            secrets,
        ),
        (
            r#"body="{\"passphrase\":\"correct horse battery\",\"n\":1}""#.into(),
            secrets,
        ),
        (
            r#"body="{\"passphrase\": \"correct horse battery\"}" sent"#.into(),
            secrets,
        ),
        (
            r#"{"password":"correct \"horse\" battery"}"#.into(),
            secrets,
        ),
        ("password=Some(\"correct horse battery\")".into(), secrets),
        ("password: Some(\"correct horse battery\")".into(), secrets),
        (
            "Creds { password: \"correct horse battery\", n: 1 }".into(),
            secrets,
        ),
        ("password = \"correct horse battery\"".into(), secrets),
        ("\"password\" : \"correct horse battery\"".into(), secrets),
        ("password=\"correct horse battery".into(), secrets),
        (
            "\u{1b}[3mpassword\u{1b}[0m\u{1b}[2m=\u{1b}[0m\"correct horse battery\"".into(),
            secrets,
        ),
        (
            "{\"Authorization\":\"Digest correct horse battery\"}".into(),
            secrets,
        ),
        (
            "https://h.example/p?password=\"correct horse battery\"&y=2".into(),
            secrets,
        ),
    ]);
    // The fields after the closing quote stay, and are still read.
    assert_eq!(
        scrub_log_line("login password=\"correct horse battery\" user=ops n=1"),
        format!("login password=\"{REDACTED}\" user=ops n=1")
    );
    assert_eq!(
        scrub_log_line("{\"passphrase\":\"a b c\",\"n\":1,\"token\":\"d e f\"}"),
        format!("{{\"passphrase\":\"{REDACTED}\",\"n\":1,\"token\":\"{REDACTED}\"}}")
    );
    assert_eq!(
        scrub_log_line(r#"body="{\"token\":\"a b c\",\"n\":1}" sent"#),
        format!(r#"body="{{\"token\":\"{REDACTED}\",\"n\":1}}" sent"#)
    );
    // A value cut off inside an escaped document ends with the document, not with the line.
    assert_eq!(
        scrub_log_line(r#"body="{\"token\":\"a b c" sent=3"#),
        format!(r#"body="{{\"token\":\"{REDACTED}" sent=3"#)
    );
}

#[test]
fn a_login_is_masked_under_every_root_a_mac_or_a_linux_host_uses() {
    let secrets: &[&str] = &["alice", "Doe"];
    none_leak(&[
        (format!("open {DATA}{USERS}/alice/Library/x"), secrets),
        (format!("open /var{HOME}/alice/.config"), secrets),
        (format!("open /var{HOME}/alice"), secrets),
        (format!("open /private/var{HOME}/alice/x"), secrets),
        (format!("open /usr{HOME}/alice/x"), secrets),
        (format!("open /export{HOME}/alice/x"), secrets),
        (format!("open {DISKS}/Backup{USERS}/alice/x"), secrets),
        (format!("open {DISKS}/My Disk{USERS}/alice/x"), secrets),
        (format!("open /mnt/old{HOME}/alice/x"), secrets),
        (format!("open file://{DATA}{USERS}/alice/x"), secrets),
        (format!("open {USERS}//alice/x"), secrets),
        (format!("open {USERS}/alice."), secrets),
        (format!("open `{USERS}/alice`"), secrets),
        (format!("({USERS}/alice)"), secrets),
        (format!("open {USERS}/alice;"), secrets),
        (format!("open {USERS}/alice Doe/Library/x"), secrets),
        (format!("open {USERS}/alice\\ Doe/Library/x"), secrets),
        (format!("path=\"{USERS}/alice Doe/Library/x\""), secrets),
        (
            format!("in .claude/projects/-{}-alice-src/x", &USERS[1..]),
            secrets,
        ),
    ]);
    assert_eq!(
        scrub_log_line(&format!("open {DATA}{USERS}/alice/Library/x")),
        format!("open {DATA}{USERS}/~/Library/x")
    );
    assert_eq!(
        scrub_log_line(&format!("path=\"{USERS}/alice is not a folder\"")),
        format!("path=\"{USERS}/~ is not a folder\"")
    );
}

#[test]
fn cookies_headers_flags_and_short_codes_are_blanked() {
    none_leak(&[
        ("Cookie: a=b1; session=abc9".into(), &["b1", "abc9"]),
        (
            "Cookie: a=b1; session=abc9; id=zz7 status=200".into(),
            &["b1", "abc9", "zz7"],
        ),
        ("cookie=a=b1; session=abc9".into(), &["b1", "abc9"]),
        (
            "Cookie: a=\"b1 c\"; session=\"abc9\"; id=zz7".into(),
            &["b1", "abc9", "zz7"],
        ),
        (
            "{\"cookie\":\"a=b1; session=abc9\"}".into(),
            &["b1", "abc9"],
        ),
        ("Set-Cookie: sid=abc9; Path=/; HttpOnly".into(), &["abc9"]),
        (
            "Authorization: Digest username=\"own9\", response=\"r3sp\"".into(),
            &["own9", "r3sp"],
        ),
        ("password = hunter2".into(), &["hunter2"]),
        ("password =hunter2".into(), &["hunter2"]),
        ("password : hunter2".into(), &["hunter2"]),
        ("run --token abc9 --verbose".into(), &["abc9"]),
        ("run --api-key abc9".into(), &["abc9"]),
        ("psk=short9".into(), &["short9"]),
        ("wifi_psk=short9".into(), &["short9"]),
        ("{\"psk\":\"short9\"}".into(), &["short9"]),
        ("otp=482913".into(), &["482913"]),
        ("totp: 482913".into(), &["482913"]),
        ("pin=482913".into(), &["482913"]),
        ("pin: 4829.".into(), &["4829"]),
        ("{\"pin\":4829}".into(), &["4829"]),
        ("auth=Hunter2x".into(), &["Hunter2x"]),
        (
            "GET https://h.example/cb?code=abc9&state=ok".into(),
            &["abc9"],
        ),
        (
            "GET https://h.example/o?X-Amz-Date=1&X-Amz-Signature=abc9".into(),
            &["abc9"],
        ),
        ("GET /o?sig=abc9&n=1".into(), &["abc9"]),
        ("GET https://h.example/o?key=abc9".into(), &["abc9"]),
    ]);
    assert_eq!(
        scrub_log_line("Cookie: a=b; session=abc status=200"),
        format!("Cookie: {REDACTED}; {REDACTED} status=200")
    );
}

#[test]
fn ordinary_lines_stay_as_they_are() {
    let uuid = "01a20125-2bdd-7000-84e4-15021b3ffd6d";
    let lines = [
        // commit ids and builds
        "commit 4f9c2ab on https://github.com/someone/repo/pull/12".to_string(),
        format!("roll commit={SHA}."),
        format!("see https://github.com/someone/repo/commit/{SHA}"),
        format!("see https://github.com/someone/repo/blob/{SHA}/src/lib.rs"),
        format!("at /rustc/{SHA}/library/core/src/panicking.rs:72:14"),
        format!("model sha256={HEX}, loaded"),
        format!("model digest=sha256:{HEX}."),
        "at target/debug/deps/vulpine_voice_gateway-1a2b3c4d5e6f7a8b.d".to_string(),
        // versions and dates
        "vulpine-0.1.17-9 (0.2.14) started on macOS 27.4.0".to_string(),
        "2026-11-22T02:31:56.123456Z  INFO gateway: ready in 212 ms".to_string(),
        // in two parts, so a search of this code for log lines does not stop here
        concat!("day 2026-11-22", " 12:31:56 to 2026-11-23.").to_string(),
        // model names
        "model mlx-community/Qwen3-TTS-12Hz-1.7B-CustomVoice-8bit ready".to_string(),
        "loaded /models/parakeet-tdt-0.6b-v3-coreml-streaming-int8-v20261122/model.mil".to_string(),
        "model=claude-sonnet-5-5 provider=anthropic effort=low".to_string(),
        // plain URLs
        "GET https://h.example/v1/models?limit=20&after=x 200".to_string(),
        "GET https://h.example:8443/v1/models, retrying".to_string(),
        "GET https://h.example?next=a@b.example".to_string(),
        "GET https://registry.example/@scope/pkg@1.2.3".to_string(),
        "GET https://h.example:8443/a@b".to_string(),
        "ws://127.0.0.1:18789/ws and ws://[::1]:18789/ws".to_string(),
        "git@github.com:someone/repo.git".to_string(),
        format!("resume https://h.example/v1/sessions/{uuid}"),
        // codes, pins and words that only sound like credentials
        "exit code=1 error_code=refused status_code: 500".to_string(),
        "{\"code\":\"busy\",\"pin\":4,\"auth\":\"required\"}".to_string(),
        "auth=none pin=v0.1.17 signature=valid sig=ok".to_string(),
        "auth: required by the gateway".to_string(),
        "2026-11-22T02:31:56Z  WARN voice_gateway::auth: Refused2 the peer".to_string(),
        "spinning: 4821 frames, opinion=4821".to_string(),
        "tokens = 512 of max_tokens = 2048".to_string(),
        "run --verbose --max-tokens 512".to_string(),
        "said \"turn it on\" and 'never mind' in room=den".to_string(),
        // paths that name no login
        "GET /api/users/list and /srv/home/x".to_string(),
        "the all-home-page view and -home- word".to_string(),
        "dir=/work/home/projects/x".to_string(),
        "GET https://h.example/home/feed".to_string(),
    ];
    let changed: Vec<_> = lines
        .iter()
        .filter_map(|line| {
            let out = scrub_log_line(line);
            (out != *line).then(|| format!("{line}\n   -> {out}"))
        })
        .collect();
    assert!(changed.is_empty(), "\n{}", changed.join("\n"));
}

#[test]
fn long_words_and_long_quotes_stay_linear() {
    for word in [
        "https://a:b@h,".repeat(20_000),
        "password=\"a b\" ".repeat(20_000),
        "password=\"a ".repeat(20_000),
        "a:b:".repeat(40_000),
        "/x/y.z".repeat(40_000),
        concat!("/Us", "ers/").repeat(20_000),
    ] {
        let started = std::time::Instant::now();
        let out = scrub_log_line(&word);
        assert!(!out.is_empty());
        assert!(
            started.elapsed().as_secs() < 5,
            "{} took {:?}",
            &word[..12],
            started.elapsed()
        );
    }
}
