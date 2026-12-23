//! One unreadable row costs that row, not the tab.

use serde_json::{json, Value};
use vulpine_protocol::{AdminResponse, ADMIN_PROTOCOL_VERSION};

use super::{decode_admin_response, AdminUnreadable};

/// A Fleet reply as the socket sends it, with `recent` and `away_doctor` rows given.
fn fleet_reply(recent: Value, away_doctor: Value) -> Value {
    json!({
        "type": "fleet",
        "fleet": {
            "protocol_version": ADMIN_PROTOCOL_VERSION, "observed_at_ms": "1", "enabled": true,
            "connected": true, "adapter": null, "interval_s": 30, "at_ms": "1",
            "snapshots_total": "1", "hosts": [], "recent": recent, "away_doctor": away_doctor
        }
    })
}

fn change(host: &str) -> Value {
    json!({ "at_ms": "1", "host": host, "what": "reachable", "detail": null })
}

fn doctor(host: &str) -> Value {
    json!({
        "host": host, "fallback": null, "master": "master running", "ok": true,
        "checked_at": "2026-10-27T18:00:00Z", "stale": false, "access": "valid"
    })
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn fleet_of(response: &AdminResponse) -> &vulpine_protocol::AdminFleetSnapshot {
    match response {
        AdminResponse::Fleet { fleet } => fleet,
        other => panic!("not a fleet reply: {other:?}"),
    }
}

/// A one-shot decode fails this whole reply on one row, and the
/// Fleet tab stays blank ("decode Admin response: missing field `what`").
#[test]
fn one_row_missing_a_field_costs_that_row_and_names_it() {
    let mut bad = change("pc2");
    bad.as_object_mut().unwrap().remove("what");
    let reply = fleet_reply(
        json!([change("hub1"), bad, change("nas")]),
        json!([doctor("hub1")]),
    );
    assert!(serde_json::from_slice::<AdminResponse>(&bytes(&reply)).is_err());

    let (response, notes) = decode_admin_response(&bytes(&reply)).expect("the rest decodes");
    crate::bounds::validate_admin_response(&response).expect("the rest validates");
    let fleet = fleet_of(&response);
    let hosts: Vec<&str> = fleet.recent.iter().map(|row| row.host.as_str()).collect();
    assert_eq!(hosts, ["hub1", "nas"]);
    assert_eq!(fleet.away_doctor.as_ref().map(Vec::len), Some(1));
    assert_eq!(
        notes,
        [AdminUnreadable {
            kind: "fleet".into(),
            path: "recent[1].what".into(),
            problem: "missing field `what`".into(),
            dropped: "row".into(),
        }]
    );
}

/// The socket renamed a key (`redacted-id-1`); the row goes, its field is named.
#[test]
fn a_key_the_socket_renamed_costs_its_row_only() {
    let mut renamed = doctor("hub1");
    let entries = renamed.as_object_mut().unwrap();
    let master = entries.remove("master").unwrap();
    entries.insert("redacted-id-1".into(), master);
    let reply = fleet_reply(json!([change("hub1")]), json!([renamed, doctor("laptop")]));
    let (response, notes) = decode_admin_response(&bytes(&reply)).unwrap();
    let doctors = fleet_of(&response).away_doctor.clone().unwrap();
    assert_eq!(doctors.len(), 1);
    assert_eq!(doctors[0].host, "laptop");
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].path, "away_doctor[0].master");
    assert_eq!(notes[0].dropped, "row");
}

/// A value of the wrong type is located at its own line; two bad rows are two notes.
#[test]
fn two_bad_rows_are_two_notes_with_their_fields() {
    let mut wrong_type = change("pc2");
    wrong_type["what"] = json!(7);
    let mut missing = change("nas");
    missing.as_object_mut().unwrap().remove("host");
    let reply = fleet_reply(
        json!([wrong_type, change("hub1"), missing]),
        json!([doctor("hub1")]),
    );
    let (response, notes) = decode_admin_response(&bytes(&reply)).unwrap();
    assert_eq!(fleet_of(&response).recent.len(), 1);
    let paths: Vec<&str> = notes.iter().map(|note| note.path.as_str()).collect();
    // The second note names the row as the gateway sent it (index 2), not its place after the first went.
    assert_eq!(paths, ["recent[0].what", "recent[2].host"]);
    assert!(notes[0]
        .problem
        .starts_with("invalid type: integer `[redacted]`, expected"));
    assert!(!notes[0].problem.contains(" at line "));
}

/// An optional section the Admin cannot read is left out whole and named.
#[test]
fn an_unreadable_optional_section_is_left_out_and_named() {
    let reply = fleet_reply(json!([change("hub1")]), json!("not a list"));
    let (response, notes) = decode_admin_response(&bytes(&reply)).unwrap();
    assert_eq!(fleet_of(&response).away_doctor, None);
    assert_eq!(fleet_of(&response).recent.len(), 1);
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].path, "away_doctor");
    assert_eq!(notes[0].dropped, "section");
}

/// A required section the Admin cannot read still fails the read, naming the field.
#[test]
fn a_missing_required_section_fails_naming_it() {
    let mut reply = fleet_reply(json!([]), json!([]));
    reply["fleet"].as_object_mut().unwrap().remove("hosts");
    let error = decode_admin_response(&bytes(&reply)).unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "fleet could not read hosts: missing field `hosts`"
    );
}

/// A reply that decodes whole carries no note; bytes that are not a reply fail as before.
#[test]
fn a_whole_reply_has_no_notes_and_garbage_still_fails() {
    let reply = fleet_reply(json!([change("hub1")]), json!([doctor("hub1")]));
    let (_, notes) = decode_admin_response(&bytes(&reply)).unwrap();
    assert!(notes.is_empty());
    assert!(decode_admin_response(b"not json").is_err());
    assert!(decode_admin_response(br#"{"type":"no_such_reply"}"#).is_err());
}

/// The row-by-row path is bounded: a reply of only bad rows fails after the bound.
#[test]
fn more_bad_rows_than_the_bound_fail_the_read() {
    let rows: Vec<Value> = (0..super::MAX_UNREADABLE_ROWS + 1)
        .map(|_| json!({ "at_ms": "1", "host": "hub1" }))
        .collect();
    let reply = fleet_reply(Value::Array(rows), json!([]));
    let error = decode_admin_response(&bytes(&reply)).unwrap_err();
    let bound = super::MAX_UNREADABLE_ROWS;
    assert!(
        format!("{error:#}").contains(&format!("could not read recent[{bound}].what")),
        "{error:#}"
    );
}

/// Every read kind's payload field is the protocol's (a renamed variant field would make the
/// row-by-row path decline every reply of that kind).
#[test]
fn every_listed_kind_names_its_payload_field() {
    for (kind, field, _) in super::PAYLOADS {
        // An empty payload either decodes (every field defaults) or fails at a named section;
        // a wrong payload field would fail with the whole decode's own message instead.
        let reply = json!({ "type": kind, (*field): {} });
        if let Err(error) = decode_admin_response(&bytes(&reply)) {
            let text = format!("{error:#}");
            assert!(
                text.starts_with(&format!("{kind} could not read")),
                "{kind}: {text}"
            );
        }
    }
}

#[test]
fn entry_enforces_byte_and_depth_caps_before_json_parse() {
    let over_bytes = vec![b' '; (crate::markers::MAX_ADMIN_RESPONSE_BYTES as usize) + 1];
    let byte_err = format!("{:#}", decode_admin_response(&over_bytes).unwrap_err());
    assert!(byte_err.contains("exceeds"), "{byte_err}");

    let deep = format!(
        r#"{{"type":"unknown","x":{}0{}}}"#,
        "[".repeat(super::MAX_LOCATED_DEPTH),
        "]".repeat(super::MAX_LOCATED_DEPTH)
    );
    let depth_err = format!("{:#}", decode_admin_response(deep.as_bytes()).unwrap_err());
    assert!(depth_err.contains("depth"), "{depth_err}");

    let mut reply = fleet_reply(json!([change("hub1")]), json!([doctor("hub1")]));
    reply["fleet"]["recent"][0]["detail"] = json!("[".repeat(super::MAX_LOCATED_DEPTH + 16));
    let (_, notes) = decode_admin_response(&bytes(&reply)).expect("quoted brackets ignored");
    assert!(notes.is_empty());
}

/// The decoder repeats the value it could not read, and a value may be a credential, a home path or a household's
/// words. A note keeps what kind of value it was, what was expected and where, never the value.
#[test]
fn a_note_never_repeats_the_value_it_could_not_read() {
    #[derive(Debug, serde::Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum State {
        Ready,
        Busy,
    }
    let secret_url = concat!("https://x.example/?tok", "en=abc9secret");
    let home = concat!("/Us", "ers/someone/notes");
    let long = format!("{} kitchen", "a b ".repeat(60));
    for value in [secret_url, home, "turn off the kitchen lights", &long] {
        let mut bad = doctor("hub1");
        bad["ok"] = json!(value);
        let reply = fleet_reply(json!([change("hub1")]), json!([bad, doctor("laptop")]));
        let (_, notes) = decode_admin_response(&bytes(&reply)).expect("the rest decodes");
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].path, "away_doctor[0].ok");
        let error = serde_json::from_value::<State>(json!(value)).unwrap_err();
        let variant = super::problem_of(&error);
        assert!(
            variant.contains("ready") && variant.contains("busy"),
            "{variant}"
        );
        for problem in [&notes[0].problem, &variant] {
            for leaked in ["abc9secret", "someone", "kitchen", "a b a b"] {
                assert!(!problem.contains(leaked), "{problem}");
            }
            assert!(problem.contains("expected"), "{problem}");
            assert!(
                !crate::sensitive::sensitive_admin_text(problem),
                "{problem}"
            );
        }
    }
    // Not only a string: a number may be a code, and a list or an object is named by its kind alone.
    for (value, kind) in [
        (json!(482_913), "integer `[redacted]`"),
        (json!(-482_913), "integer `[redacted]`"),
        (json!(48.2913), "floating point `[redacted]`"),
        (json!(["482913"]), "sequence"),
        (json!({"code": 482_913}), "map"),
        (json!(null), "null"),
    ] {
        let mut bad = doctor("hub1");
        bad["ok"] = value;
        let reply = fleet_reply(json!([change("hub1")]), json!([bad, doctor("laptop")]));
        let (_, notes) = decode_admin_response(&bytes(&reply)).expect("the rest decodes");
        assert_eq!(
            notes[0].problem,
            format!("invalid type: {kind}, expected a boolean")
        );
    }
    let boolean = serde_json::from_value::<String>(json!(true)).unwrap_err();
    assert_eq!(
        super::problem_of(&boolean),
        "invalid type: boolean `[redacted]`, expected a string"
    );
    // No JSON value is a `char`, and a type's own decoder may name what it likes.
    for (echo, kept) in [
        ("character `7`", "character `[redacted]`"),
        ("pin 482913", "[redacted]"),
        ("map of 482913", "[redacted]"),
        ("integer `7`, expected 482913", "integer `[redacted]`"),
    ] {
        for marker in ["invalid type", "invalid value"] {
            assert_eq!(
                super::blank_echoed_value(&format!("{marker}: {echo}, expected a digit")),
                format!("{marker}: {kept}, expected a digit")
            );
        }
    }
    assert_eq!(
        super::blank_echoed_value("invalid value: integer `482913`"),
        "invalid value: integer `[redacted]`"
    );
    for state in ["ready", "busy"] {
        assert!(serde_json::from_value::<State>(json!(state)).is_ok());
    }
}
