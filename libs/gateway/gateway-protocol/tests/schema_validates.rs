//! The emitted JSON Schemas accept the frames the wire really carries and refuse broken ones.
//!
//! In sync is not enough: a schema that accepts everything is in sync too. This test runs a small draft-07
//! validator over the committed fixtures (the hello handshake every sender reproduces, the decision.v1 goldens) and
//! over frames serialised from the Rust types, then over mutated frames the schema must refuse. The validator covers
//! only the keywords schemars emits; `every_keyword_is_understood` fails when a schema uses one it does not know,
//! so a schemars upgrade cannot quietly widen what passes.

use serde_json::{json, Value};
use vulpine_protocol::json_schema::{self, WIRES};
use vulpine_protocol::{AdminRequest, ClientControl, ServerEvent, PROTOCOL_VERSION};

#[path = "support/validator.rs"]
mod validator;
use validator::Validator;

/// Keywords the validator checks.
const ASSERTED: &[&str] = &[
    "$ref",
    "additionalProperties",
    "allOf",
    "anyOf",
    "const",
    "enum",
    "items",
    "maxItems",
    "maximum",
    "minItems",
    "minimum",
    "oneOf",
    "pattern",
    "properties",
    "required",
    "type",
];
/// Keywords that annotate and never decide (draft-07 §10, plus the document's own blocks).
const ANNOTATIONS: &[&str] = &[
    "$schema",
    "default",
    "definitions",
    "description",
    "format",
    "title",
    "x-vulpine",
];

fn fixture_json(path: &str) -> Value {
    let full = format!("{}/tests/fixtures/{path}", env!("CARGO_MANIFEST_DIR"));
    let text =
        std::fs::read_to_string(&full).unwrap_or_else(|error| panic!("read {full}: {error}"));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("parse {full}: {error}"))
}

fn frame_errors(schema: &Value, direction: &str, frame: &Value) -> Vec<String> {
    let reference = schema["x-vulpine"]["frames"][direction]
        .as_str()
        .unwrap_or_else(|| panic!("no frames.{direction}"));
    let validator = Validator { root: schema };
    validator.errors(&json!({ "$ref": reference }), frame, direction)
}

fn assert_accepts(schema: &Value, direction: &str, label: &str, frame: &Value) {
    let errors = frame_errors(schema, direction, frame);
    assert!(
        errors.is_empty(),
        "{label} should validate as {direction}: {errors:#?}"
    );
    let validator = Validator { root: schema };
    assert!(
        validator.errors(schema, frame, label).is_empty(),
        "{label} should validate against the whole document"
    );
}

fn assert_refuses(schema: &Value, direction: &str, label: &str, frame: &Value) {
    assert!(
        !frame_errors(schema, direction, frame).is_empty(),
        "{label} must NOT validate as {direction}"
    );
}

fn collect_keywords(schema: &Value, found: &mut std::collections::BTreeSet<String>) {
    match schema {
        Value::Object(map) => {
            for (key, child) in map {
                found.insert(key.clone());
                match key.as_str() {
                    // Maps whose keys are names, not keywords.
                    "properties" | "definitions" => {
                        for sub in child.as_object().into_iter().flat_map(|m| m.values()) {
                            collect_keywords(sub, found);
                        }
                    }
                    "default" | "const" | "enum" | "x-vulpine" | "required" => {}
                    _ => collect_keywords(child, found),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| collect_keywords(item, found)),
        _ => {}
    }
}

#[test]
fn every_keyword_is_understood() {
    for wire in WIRES {
        let mut found = std::collections::BTreeSet::new();
        collect_keywords(&(wire.build)(), &mut found);
        let unknown: Vec<&String> = found
            .iter()
            .filter(|key| !ASSERTED.contains(&key.as_str()) && !ANNOTATIONS.contains(&key.as_str()))
            .collect();
        assert!(
            unknown.is_empty(),
            "{}: keywords the validator does not check: {unknown:?}",
            wire.name
        );
    }
}

#[test]
fn every_frame_direction_resolves() {
    for wire in WIRES {
        let schema = (wire.build)();
        let frames = schema["x-vulpine"]["frames"].as_object().expect("frames");
        assert_eq!(frames.len(), 2, "{}: two directions", wire.name);
        for reference in frames.values() {
            let name = reference
                .as_str()
                .and_then(|r| r.strip_prefix("#/definitions/"))
                .expect("a local ref");
            assert!(
                schema["definitions"][name].is_object(),
                "{}: {name} is defined",
                wire.name
            );
        }
    }
}

#[test]
fn the_hello_fixture_validates() {
    let schema = json_schema::frontend();
    assert_eq!(
        schema["x-vulpine"]["protocol_version"],
        json!(PROTOCOL_VERSION)
    );
    let fixture = fixture_json("hello-capability.v1.json");
    assert_accepts(
        &schema,
        "client_to_gateway",
        "client_hello",
        &fixture["client_hello"],
    );
    assert_accepts(
        &schema,
        "gateway_to_client",
        "server_hello",
        &fixture["server_hello"],
    );
    assert_accepts(
        &schema,
        "gateway_to_client",
        "expected_accepted",
        &fixture["expected_accepted"],
    );
    let senders = fixture["senders"].as_object().expect("senders");
    assert!(senders.len() >= 5, "every sender's hello is checked");
    for (sender, record) in senders {
        assert_accepts(&schema, "client_to_gateway", sender, &record["hello"]);
    }
}

#[test]
fn the_decision_goldens_validate() {
    let schema = json_schema::decision();
    let golden = "decision.v1/golden";
    for request in [
        "systemone-request.json",
        "systemone-optional-instructions.json",
    ] {
        assert_accepts(
            &schema,
            "request",
            request,
            &fixture_json(&format!("{golden}/{request}")),
        );
    }
    assert_accepts(
        &schema,
        "response",
        "systemone-response.json",
        &fixture_json(&format!("{golden}/systemone-response.json")),
    );
}

#[test]
fn frames_serialised_from_the_types_validate() {
    let frontend = json_schema::frontend();
    let fixture = fixture_json("hello-capability.v1.json");
    let hello: ClientControl =
        serde_json::from_value(fixture["client_hello"].clone()).expect("hello decodes");
    let reencoded = serde_json::to_value(&hello).expect("hello encodes");
    assert_accepts(
        &frontend,
        "client_to_gateway",
        "re-encoded client hello",
        &reencoded,
    );
    let event: ServerEvent =
        serde_json::from_value(fixture["server_hello"].clone()).expect("server hello decodes");
    let reencoded = serde_json::to_value(&event).expect("server hello encodes");
    assert_accepts(
        &frontend,
        "gateway_to_client",
        "re-encoded server hello",
        &reencoded,
    );

    let admin = json_schema::admin();
    for request in [
        AdminRequest::GetSnapshot,
        AdminRequest::GetHealth,
        AdminRequest::GetEvents,
    ] {
        let frame = serde_json::to_value(&request).expect("admin request encodes");
        assert_accepts(&admin, "request", "admin request", &frame);
    }
}

#[test]
fn broken_frames_are_refused() {
    let frontend = json_schema::frontend();
    let fixture = fixture_json("hello-capability.v1.json");
    let hello = fixture["client_hello"].clone();

    let mut unknown_type = hello.clone();
    unknown_type["type"] = json!("hullo");
    assert_refuses(
        &frontend,
        "client_to_gateway",
        "an unknown frame type",
        &unknown_type,
    );

    let mut no_owner = hello.clone();
    no_owner.as_object_mut().expect("object").remove("owner");
    assert_refuses(
        &frontend,
        "client_to_gateway",
        "a hello with no owner",
        &no_owner,
    );

    let mut wrong_kind = fixture["server_hello"].clone();
    wrong_kind["protocol_version"] = json!("five");
    assert_refuses(
        &frontend,
        "gateway_to_client",
        "a string protocol_version",
        &wrong_kind,
    );

    let decision = json_schema::decision();
    let mut request = fixture_json("decision.v1/golden/systemone-request.json");
    request.as_object_mut().expect("object").remove("questions");
    assert_refuses(
        &decision,
        "request",
        "a decision request with no questions",
        &request,
    );

    let admin = json_schema::admin();
    assert_refuses(
        &admin,
        "request",
        "an unknown admin verb",
        &json!({ "type": "format_the_disk" }),
    );
}
