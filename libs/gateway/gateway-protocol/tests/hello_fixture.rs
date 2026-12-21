//! The committed `hello` handshake fixture, read by the Rust
//! types themselves.
//!
//! `benchmarks/fixtures/hello-capability.v1.json` is the one canonical
//! handshake every implementation must reproduce. This test proves two things
//! on the Rust side: the fixture's frames round-trip through `ClientControl` /
//! `ServerEvent` without losing or inventing a field, and the canonical form
//! defined in `benchmarks/fixtures/README.md` hashes to the recorded digest.
//!
//! The canonical form (same rules in and
//! `benchmarks/fixtures/hello-canonical.ts`): object keys sorted recursively,
//! array order preserved, no whitespace, UTF-8, no trailing newline.
//!
//! ## Strictness (the owner's ruling, 2026-09-18 14:11)
//!
//! `ClientControl` deliberately carries NO `deny_unknown_fields` at the outer
//! frame/capability level; serde DROPS undeclared members there. Its mandatory
//! typed owner is strict, and protocol v5 admission has no legacy fallback.
//! Optional-field leniency is no licence for fixture drift. Every
//! hello in the fixture (the maximal one and each sender's) is parsed, RE-
//! SERIALISED, and its object-member paths compared with the ones it went in
//! with: a member serde would silently drop fails this gate. If a real sender
//! starts carrying a member the fixture does not declare, that is a FINDING to
//! report — never a reason to quietly widen the fixture.

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use vulpine_protocol::{
    ClientControl, ClientOwnerHello, ServerEvent, MIN_PROTOCOL_VERSION, PROTOCOL_VERSION,
};

fn fixture() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/hello-capability.v1.json"
    );
    let text = std::fs::read_to_string(path).expect("read hello-capability.v1.json");
    serde_json::from_str(&text).expect("hello-capability.v1.json parses")
}

/// The canonical form, written out once for Rust.
fn canonical_string(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let members: Vec<String> = keys
                .into_iter()
                .map(|key| {
                    format!(
                        "{}:{}",
                        Value::String(key.clone()),
                        canonical_string(&map[key])
                    )
                })
                .collect();
            format!("{{{}}}", members.join(","))
        }
        Value::Array(items) => {
            let members: Vec<String> = items.iter().map(canonical_string).collect();
            format!("[{}]", members.join(","))
        }
        other => other.to_string(),
    }
}

fn canonical_digest(value: &Value) -> String {
    let mut hasher = Sha256::new();
    hasher.update(canonical_string(value).as_bytes());
    format!("{:x}", hasher.finalize())
}

/// The contract the top-level digest covers: the fixture without `digest` and
/// `senders`.
fn contract(fixture: &Value) -> Value {
    let mut contract = Map::new();
    for (key, value) in fixture.as_object().expect("fixture is an object") {
        if key == "digest" || key == "senders" {
            continue;
        }
        contract.insert(key.clone(), value.clone());
    }
    Value::Object(contract)
}

#[test]
fn hello_fixture_digest_matches_the_recorded_one() {
    let fixture = fixture();
    assert_eq!(fixture["schema"], Value::from(1), "fixture schema");
    let recorded = fixture["digest"].as_str().expect("digest is a string");
    assert_eq!(
        canonical_digest(&contract(&fixture)),
        recorded,
        "the contract's canonical digest drifted — regenerate with \
         `python3 tools/repo/hello_fixture_digest.py --write` only after deciding the \
         wire change is intended"
    );
}

#[test]
fn hello_fixture_round_trips_through_the_rust_types_without_losing_a_field() {
    let fixture = fixture();

    let client_hello = &fixture["client_hello"];
    let parsed: ClientControl =
        serde_json::from_value(client_hello.clone()).expect("client_hello is a ClientControl");
    let ClientControl::Hello {
        ref client,
        ref capabilities,
        debug_traces,
        ref owner,
    } = parsed
    else {
        panic!("client_hello must be ClientControl::Hello");
    };
    assert_eq!(client, "hello-capability-fixture");
    assert_eq!(debug_traces, Some(true));
    // ADR-0024: owner admission is mandatory and typed, not opaque metadata.
    let ClientOwnerHello::Resume {
        owner_id,
        resume_token,
    } = owner
    else {
        panic!("the maximal hello carries the fuller resume owner shape");
    };
    assert_eq!(
        owner_id,
        client_hello["owner"]["owner_id"].as_str().unwrap()
    );
    assert_eq!(
        resume_token,
        client_hello["owner"]["resume_token"].as_str().unwrap()
    );
    assert_eq!(PROTOCOL_VERSION, 5);
    assert_eq!(MIN_PROTOCOL_VERSION, PROTOCOL_VERSION);
    assert_eq!(capabilities.protocol_version, PROTOCOL_VERSION);
    assert_eq!(
        fixture["server_hello"]["protocol_version"],
        Value::from(PROTOCOL_VERSION)
    );
    let receipt = &fixture["expected_accepted"]["owner"];
    assert_eq!(receipt["owner_id"], client_hello["owner"]["owner_id"]);
    assert_eq!(
        receipt["resume_token"],
        client_hello["owner"]["resume_token"]
    );
    assert_eq!(receipt["lease_generation"], Value::from(2));
    // Every optional field is populated, so nothing in the fixture is a
    // serde default standing in for an absent member.
    assert!(capabilities.audio.is_some(), "audio is populated");
    assert!(
        capabilities.audio.as_ref().unwrap().frame_ms.is_some(),
        "audio.frame_ms is populated"
    );
    assert!(capabilities.room.is_some(), "room is populated");
    assert!(capabilities.speech.is_some(), "speech is populated");
    // the version floors, both sides.
    let version = capabilities
        .client_version
        .as_ref()
        .expect("client_version is populated");
    assert!(
        version.min_gateway.is_some(),
        "client_version.min_gateway is populated"
    );
    let ServerEvent::Hello {
        gateway_version,
        min_client,
        ..
    } = serde_json::from_value(fixture["server_hello"].clone()).expect("server_hello is a hello")
    else {
        panic!("server_hello must be ServerEvent::Hello");
    };
    assert!(
        gateway_version.is_some() && min_client.is_some(),
        "the gateway's floors are populated"
    );
    // the rig's vocabulary, both lists.
    let vocabulary = capabilities
        .avatar_vocabulary
        .as_ref()
        .expect("avatar_vocabulary is populated");
    assert!(vocabulary.set_expression.is_some() && vocabulary.play_animation.is_some());

    let reserialised = serde_json::to_value(&parsed).expect("ClientControl re-serialises");
    assert_eq!(
        &reserialised, client_hello,
        "the round trip through ClientControl dropped or invented a field"
    );

    for key in ["server_hello", "expected_accepted"] {
        let frame = &fixture[key];
        let parsed: ServerEvent =
            serde_json::from_value(frame.clone()).expect("frame is a ServerEvent");
        assert_eq!(
            &serde_json::to_value(&parsed).expect("ServerEvent re-serialises"),
            frame,
            "the round trip through ServerEvent dropped or invented a field in {key}"
        );
    }
}

/// Each sender's recorded frame must itself be a `ClientControl::Hello` the
/// gateway would parse, and must hash to the digest its own test asserts.
#[test]
fn every_sender_frame_parses_and_matches_its_digest() {
    let fixture = fixture();
    let senders = fixture["senders"]
        .as_object()
        .expect("senders is an object");
    assert!(!senders.is_empty(), "at least one sender is recorded");
    for (name, sender) in senders {
        let hello = &sender["hello"];
        let parsed: ClientControl = serde_json::from_value(hello.clone())
            .unwrap_or_else(|err| panic!("{name}'s hello is not a ClientControl: {err}"));
        assert!(
            matches!(parsed, ClientControl::Hello { .. }),
            "{name}'s hello is not ClientControl::Hello"
        );
        assert_eq!(
            canonical_digest(hello),
            sender["digest"]
                .as_str()
                .expect("sender digest is a string"),
            "{name}'s recorded digest drifted"
        );
        assert!(
            sender["cannot_express"].is_array(),
            "{name} must record what it cannot express (an empty list if nothing)"
        );
    }
}

/// Missing or malformed ownership never becomes implicit fresh admission.
#[test]
fn a_hello_requires_an_explicit_typed_owner() {
    let fixture = fixture();
    let mut without = fixture["client_hello"].clone();
    without.as_object_mut().unwrap().remove("owner").unwrap();
    assert!(serde_json::from_value::<ClientControl>(without).is_err());

    for invalid in [
        Value::Null,
        serde_json::json!("fresh"),
        serde_json::json!({}),
        serde_json::json!({"mode": "unknown"}),
        serde_json::json!({"mode": "resume", "owner_id": "missing-token"}),
        serde_json::json!({"mode": "resume", "resume_token": "missing-owner-id"}),
        serde_json::json!({"mode": "fresh", "foo": true}),
    ] {
        let mut hello = fixture["client_hello"].clone();
        hello["owner"] = invalid;
        assert!(serde_json::from_value::<ClientControl>(hello).is_err());
    }
    let mut extra = fixture["client_hello"].clone();
    extra["owner"]["foo"] = Value::from(true);
    assert!(serde_json::from_value::<ClientControl>(extra).is_err());

    // Positive controls: every recorded sender is a first boot and explicitly
    // requests fresh (the fixture's own list, so a
    // new sender is asserted here the day it is recorded), and the maximal
    // resume shape is verified by the full round-trip test.
    let senders = fixture["senders"]
        .as_object()
        .expect("senders is an object");
    // The five builder-checked senders (vulpine_hello_senders.rs lists them by name; the export leaves that file out).
    assert!(senders.len() >= 5);
    for (name, sender) in senders {
        let hello = &sender["hello"];
        let parsed: ClientControl = serde_json::from_value(hello.clone()).unwrap();
        let ClientControl::Hello {
            ref owner,
            ref capabilities,
            ..
        } = parsed
        else {
            panic!("must be ClientControl::Hello");
        };
        assert!(
            matches!(owner, ClientOwnerHello::Fresh {}),
            "{name} must request a fresh owner"
        );
        assert_eq!(capabilities.protocol_version, PROTOCOL_VERSION, "{name}");
        assert_eq!(&serde_json::to_value(&parsed).unwrap(), hello, "{name}");
    }
}

#[test]
fn a_capability_receipt_requires_its_typed_owner() {
    let fixture = fixture();
    let mut without = fixture["expected_accepted"].clone();
    without.as_object_mut().unwrap().remove("owner").unwrap();
    assert!(serde_json::from_value::<ServerEvent>(without).is_err());
    let mut extra = fixture["expected_accepted"].clone();
    extra["owner"]["foo"] = Value::from(true);
    assert!(serde_json::from_value::<ServerEvent>(extra).is_err());
    assert!(serde_json::from_value::<ServerEvent>(fixture["expected_accepted"].clone()).is_ok());
}

/// Every object member of a value, as a dotted path (`capabilities.audio.frame_ms`).
/// Array indices collapse to `[]`, so two frames whose arrays differ in length
/// still compare on shape. Mirrors `memberPaths` in
/// `benchmarks/fixtures/hello-canonical.ts`.
fn member_paths(value: &Value, prefix: &str, out: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                out.insert(path.clone());
                member_paths(child, &path, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                member_paths(item, &format!("{prefix}[]"), out);
            }
        }
        _ => {}
    }
}

fn paths(value: &Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    member_paths(value, "", &mut out);
    out
}

/// The strictness check itself: parse the hello, re-serialise it, and report
/// `(dropped, invented)` member paths. `dropped` is what `ClientControl` does
/// not declare — with no `deny_unknown_fields` on the wire type, this is the
/// only place such a member is ever noticed.
fn round_trip_member_drift(hello: &Value) -> (Vec<String>, Vec<String>) {
    let parsed: ClientControl =
        serde_json::from_value(hello.clone()).expect("the hello parses as a ClientControl");
    assert!(
        matches!(parsed, ClientControl::Hello { .. }),
        "the frame is not ClientControl::Hello"
    );
    let reserialised = serde_json::to_value(&parsed).expect("ClientControl re-serialises");
    let before = paths(hello);
    let after = paths(&reserialised);
    (
        before.difference(&after).cloned().collect(),
        after.difference(&before).cloned().collect(),
    )
}

/// The fixture is the declaration of what a hello may carry. Every hello in it
/// must survive `ClientControl` with exactly the members it went in with — the
/// gate a permissive wire type cannot provide itself.
#[test]
fn every_fixture_hello_keeps_exactly_the_members_it_declares() {
    let fixture = fixture();

    let (dropped, invented) = round_trip_member_drift(&fixture["client_hello"]);
    assert!(
        dropped.is_empty(),
        "the maximal hello carries members ClientControl does not declare (serde drops them \
         silently on the wire): {dropped:?} — declare them on the type or take them out of the \
         fixture; do NOT leave the fixture claiming a member the gateway never sees"
    );
    assert!(
        invented.is_empty(),
        "the round trip invented members the fixture does not declare: {invented:?}"
    );

    for (name, sender) in fixture["senders"]
        .as_object()
        .expect("senders is an object")
    {
        let (dropped, invented) = round_trip_member_drift(&sender["hello"]);
        assert!(
            dropped.is_empty(),
            "{name}'s recorded hello carries members ClientControl drops: {dropped:?}"
        );
        assert!(
            invented.is_empty(),
            "{name}'s recorded hello gains members through the round trip: {invented:?}"
        );

        // …and a sender may only carry members the maximal hello declares.
        let declared = paths(&fixture["client_hello"]);
        let undeclared: Vec<String> = paths(&sender["hello"])
            .difference(&declared)
            .cloned()
            .collect();
        assert!(
            undeclared.is_empty(),
            "{name}'s hello carries members the fixture's maximal hello does not declare: \
             {undeclared:?} — that is a finding: report it, do not widen the fixture silently"
        );
    }
}

/// The negative: an undeclared optional member outside `owner` IS accepted
/// by the wire type and IS caught by this gate. That compatibility does not
/// relax mandatory owner/version admission. Both halves are asserted without touching
/// the committed fixture.
#[test]
fn an_undeclared_hello_member_fails_the_strictness_check() {
    let fixture = fixture();

    let mut extra = fixture["client_hello"].clone();
    extra
        .as_object_mut()
        .expect("client_hello is an object")
        .insert("foo".to_string(), Value::from("bar"));
    // the wire type still binds it — no deny_unknown_fields, by decision
    assert!(
        serde_json::from_value::<ClientControl>(extra.clone()).is_ok(),
        "an extra optional member must not prevent parsing an otherwise valid v5 hello"
    );
    // …and the gate is what notices it went missing
    let (dropped, invented) = round_trip_member_drift(&extra);
    assert_eq!(dropped, vec!["foo".to_string()]);
    assert!(invented.is_empty());

    // a nested one too, so the check is not just a top-level key compare
    let mut nested = fixture["client_hello"].clone();
    nested["capabilities"]["audio"]
        .as_object_mut()
        .expect("capabilities.audio is an object")
        .insert("foo".to_string(), Value::from(1));
    let (dropped, _) = round_trip_member_drift(&nested);
    assert_eq!(dropped, vec!["capabilities.audio.foo".to_string()]);

    // and the committed fixture itself is untouched by any of this
    let (dropped, invented) = round_trip_member_drift(&fixture["client_hello"]);
    assert!(dropped.is_empty() && invented.is_empty());
}
