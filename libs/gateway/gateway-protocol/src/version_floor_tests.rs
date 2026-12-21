//! The hello's version floors, both sides, and the readers that predate them.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::json;

use super::*;
use crate::{ClientControl, ServerEvent};

fn floors(rows: &[(&str, &str)]) -> BTreeMap<String, String> {
    rows.iter()
        .map(|(product, floor)| (product.to_string(), floor.to_string()))
        .collect()
}

fn glyph(version: &str, min_gateway: Option<&str>) -> ClientVersion {
    ClientVersion {
        product: "glyph".into(),
        version: version.into(),
        min_gateway: min_gateway.map(Into::into),
        update_via: UpdateRoute::Sparkle,
    }
}

#[test]
fn versions_parse_as_major_minor_patch_and_nothing_else() {
    assert_eq!(parse_version("0.1.4"), Some((0, 1, 4)));
    assert_eq!(parse_version("v1.2"), Some((1, 2, 0)));
    assert_eq!(parse_version("3"), Some((3, 0, 0)));
    assert_eq!(parse_version("0.1.0+9f3c2a1"), Some((0, 1, 0)));
    assert_eq!(parse_version(" 2.0.1-beta.3 "), Some((2, 0, 1)));
    for unreadable in [
        "",
        "latest",
        "1..2",
        "1.2.3.4",
        "1.x",
        "-1.0",
        &"9".repeat(40),
    ] {
        assert_eq!(parse_version(unreadable), None, "{unreadable:?}");
    }
}

#[test]
fn a_client_below_the_gateway_floor_is_told_to_update_itself() {
    let verdict = floor_verdict(
        "0.1.0",
        &floors(&[("glyph", "0.1.4")]),
        Some(&glyph("0.1.2", None)),
    );
    assert_eq!(
        verdict,
        Some(UpdateNeeded {
            side: UpdateSide::Client,
            product: "glyph".into(),
            version: "0.1.2".into(),
            floor: "0.1.4".into(),
            update_via: UpdateRoute::Sparkle,
        })
    );
}

#[test]
fn a_gateway_below_the_client_floor_is_named_with_the_gateway_app() {
    let verdict = floor_verdict(
        "0.1.0+abc",
        &floors(&[("glyph", "0.1.0")]),
        Some(&glyph("0.2.0", Some("0.2"))),
    );
    assert_eq!(
        verdict,
        Some(UpdateNeeded {
            side: UpdateSide::Gateway,
            product: GATEWAY_PRODUCT.into(),
            version: "0.1.0".into(),
            floor: "0.2.0".into(),
            update_via: UpdateRoute::GatewayApp,
        })
    );
}

#[test]
fn absent_or_unreadable_fields_are_no_floor() {
    let table = floors(&[("glyph", "0.1.4")]);
    // A hello with no client_version (every client before).
    assert_eq!(floor_verdict("0.1.0", &table, None), None);
    // A product the gateway names no floor for.
    let mut phone = glyph("0.0.1", None);
    phone.product = "phone".into();
    assert_eq!(floor_verdict("0.1.0", &table, Some(&phone)), None);
    // Floors met on both sides, equal counts as met.
    assert_eq!(
        floor_verdict("0.1.0", &table, Some(&glyph("0.1.4", Some("0.1.0")))),
        None
    );
    // An unreadable version, an unreadable floor or an unreadable gateway version never locks anyone out.
    assert_eq!(
        floor_verdict("0.1.0", &table, Some(&glyph("dev", None))),
        None
    );
    assert_eq!(
        floor_verdict(
            "0.1.0",
            &floors(&[("glyph", "soon")]),
            Some(&glyph("0.0.1", None))
        ),
        None
    );
    assert_eq!(
        floor_verdict("unknown", &table, Some(&glyph("0.1.4", Some("9.0.0")))),
        None
    );
}

#[test]
fn a_server_hello_carries_the_gateway_version_and_min_client() {
    let hello = ServerEvent::Hello {
        protocol_version: 5,
        binary_audio: true,
        features: vec![],
        gateway_version: Some("0.1.0".into()),
        min_client: Some(floors(&[("glyph", "0.1.4"), ("phone", "0.1.0")])),
        extension_contracts: Some(floors(&[("hooks", "1.0"), ("tool", "1.0")])),
    };
    let wire = serde_json::to_value(&hello).unwrap();
    assert_eq!(wire["gateway_version"], "0.1.0");
    assert_eq!(
        wire["min_client"],
        json!({"glyph": "0.1.4", "phone": "0.1.0"})
    );
    assert_eq!(
        wire["extension_contracts"],
        json!({"hooks": "1.0", "tool": "1.0"})
    );
    assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), hello);
    // Absent fields stay absent on the wire, and an old hello decodes with them absent.
    let old = json!({"type": "hello", "protocol_version": 5, "binary_audio": true, "features": []});
    let ServerEvent::Hello {
        gateway_version,
        min_client,
        extension_contracts,
        ..
    } = serde_json::from_value(old.clone()).unwrap()
    else {
        panic!("a hello");
    };
    assert_eq!(
        (gateway_version, min_client, extension_contracts),
        (None, None, None)
    );
}

/// The server hello as a reader before typed it: the members it knew and no others.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum OldServerEvent {
    Hello {
        protocol_version: u32,
        binary_audio: bool,
        features: Vec<String>,
    },
}

#[test]
fn an_older_reader_still_decodes_a_hello_with_floors() {
    let hello = serde_json::to_value(ServerEvent::Hello {
        protocol_version: 5,
        binary_audio: true,
        features: vec!["presence".into()],
        gateway_version: Some("0.1.0".into()),
        min_client: Some(floors(&[("glyph", "0.1.4")])),
        extension_contracts: Some(floors(&[("hooks", "1.0")])),
    })
    .unwrap();
    let OldServerEvent::Hello {
        protocol_version,
        binary_audio,
        features,
    } = serde_json::from_value(hello).expect("an older reader decodes the hello");
    assert_eq!(
        (protocol_version, binary_audio, features),
        (5, true, vec!["presence".to_string()])
    );
}

#[test]
fn a_client_hello_carries_its_version_and_an_old_one_has_none() {
    let sent = json!({"type": "hello", "client": "classic-glyph", "owner": {"mode": "fresh"}, "debug_traces": null,
        "capabilities": {"protocol_version": 5, "audio": null, "tools": [], "avatar_actions": [],
            "client_version": {"product": "glyph", "version": "0.1.4", "min_gateway": "0.1.0", "update_via": "sparkle"}}});
    let ClientControl::Hello { capabilities, .. } = serde_json::from_value(sent).unwrap() else {
        panic!("a hello");
    };
    assert_eq!(
        capabilities.client_version,
        Some(glyph("0.1.4", Some("0.1.0")))
    );
    let old = json!({"type": "hello", "client": "classic-glyph", "owner": {"mode": "fresh"},
        "capabilities": {"protocol_version": 5, "audio": null, "tools": [], "avatar_actions": []}});
    let ClientControl::Hello { capabilities, .. } = serde_json::from_value(old).unwrap() else {
        panic!("a hello");
    };
    assert_eq!(capabilities.client_version, None);
    assert!(serde_json::to_value(&capabilities)
        .unwrap()
        .get("client_version")
        .is_none());
}

#[test]
fn update_needed_is_a_typed_server_event_and_unknown_routes_read_as_other() {
    let event = ServerEvent::UpdateNeeded(UpdateNeeded {
        side: UpdateSide::Client,
        product: "phone".into(),
        version: "0.1.0".into(),
        floor: "0.2.0".into(),
        update_via: UpdateRoute::Testflight,
    });
    let wire = serde_json::to_value(&event).unwrap();
    assert_eq!(
        wire,
        json!({"type": "update_needed", "side": "client", "product": "phone", "version": "0.1.0",
            "floor": "0.2.0", "update_via": "testflight"})
    );
    assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), event);
    let newer: ClientVersion = serde_json::from_value(
        json!({"product": "vigil", "version": "1.0.0", "update_via": "app_store"}),
    )
    .unwrap();
    assert_eq!(newer.update_via, UpdateRoute::Other);
    let unsaid: ClientVersion =
        serde_json::from_value(json!({"product": "tui", "version": "1.0.0"})).unwrap();
    assert_eq!(unsaid.update_via, UpdateRoute::Other);
}
