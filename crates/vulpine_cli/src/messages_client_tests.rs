//! The client verbs' usage, their words and the exit codes they need no gateway for.

use super::*;

fn argv(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| (*w).to_string()).collect()
}

fn run_here(words: &[&str]) -> Outcome {
    let dir = tempfile::tempdir().unwrap();
    let store = OwnerStore::at(dir.path().join("owner.json"));
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run_async(&argv(words), false, store))
}

#[test]
fn the_verbs_are_the_clients_and_usage_is_64() {
    assert!(is_client_verb("send"));
    assert!(is_client_verb("inbox"));
    assert!(!is_client_verb("bind"));
    for words in [
        &["send"][..],
        &["send", "kitchen"],
        &["send", "kitchen", "hi", "extra"],
        &["send", "kitchen", "hi", "--wait", "heard"],
        &["inbox", "kitchen"],
        &["inbox", "--gateway", "http://127.0.0.1:1"],
        &["inbox", "--bogus"],
        &["send", "kitchen", "bell\u{7}"],
    ] {
        let out = run_here(words);
        assert_eq!(out.code, 64, "{words:?}: {}", out.stderr);
        assert!(out.stdout.is_empty(), "{words:?}");
    }
}

#[test]
fn no_gateway_is_an_io_error_that_never_prints_the_words() {
    // Port 9 on loopback: nothing listens there.
    let out = run_here(&[
        "send",
        "kitchen",
        "the alarm code is 4512",
        "--gateway",
        "ws://127.0.0.1:9",
        "--timeout",
        "1",
    ]);
    assert_eq!(out.code, 2, "{}", out.stderr);
    assert!(out.stderr.contains("no bind within 1 s"), "{}", out.stderr);
    assert!(!out.stderr.contains("4512"));
    assert!(out.stdout.is_empty());
}

#[test]
fn a_message_reads_as_its_json_row_and_its_line() {
    let message = PeerMessage {
        message_id: "pm-1".into(),
        from: "the phone".into(),
        body: PeerMessageBody::Text {
            text: "Dinner's ready".into(),
        },
        sent_at_ms: 1_000,
        expires_in_ms: 5,
    };
    assert_eq!(
        message_json(&message),
        json!({"message_id": "pm-1", "from": "the phone", "kind": "text", "text": "Dinner's ready",
            "sent_at_ms": 1_000})
    );
    let refused = PeerMessageReceipt {
        client_id: "cli-1".into(),
        message_id: None,
        to: "attic".into(),
        state: PeerReceiptState::Refused,
        reason: Some(vulpine_client::protocol::PeerRefusal::UnknownLabel),
        at_ms: 2,
    };
    assert_eq!(
        receipt_line(&refused),
        "  cli-1 to attic: refused (unknown_label)\n"
    );
    assert_eq!(ago(1_000, 62_000), "1 min ago");
    assert_eq!(ago(1_000, 3_000), "2 s ago");
}

#[test]
fn words_after_a_double_dash_are_text() {
    let args = parse(
        &argv(&["kitchen", "--timeout", "5", "--", "--json is a flag"]),
        false,
    )
    .unwrap();
    assert_eq!(args.positional, ["kitchen", "--json is a flag"]);
    assert!(!args.json);
    assert_eq!(args.timeout, Duration::from_secs(5));
}
