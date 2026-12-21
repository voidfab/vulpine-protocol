//! The hello's owner admission and its receipt, moved out of lib.rs's test module (paid for its own lines).

use serde_json::json;

use crate::{
    ClientControl, ClientOwnerReceipt, ServerEvent, MIN_PROTOCOL_VERSION, PROTOCOL_VERSION,
};

#[test]
fn owner_admission_rejects_malformed_owner_variants() {
    for owner in [
        json!({}),
        json!({"mode": "resume"}),
        json!({"mode": "fresh", "resume_token": "forbidden"}),
        json!({"mode": "unknown"}),
        json!(null),
    ] {
        let hello = json!({"type": "hello", "client": "same-display-name",
            "capabilities": {"protocol_version": PROTOCOL_VERSION, "tools": [], "avatar_actions": []}, "owner": owner});
        assert!(
            serde_json::from_value::<ClientControl>(hello).is_err(),
            "malformed owner must not fall back to fresh"
        );
    }
}

#[test]
fn protocol_v5_serializes_the_capability_acceptance_receipt() {
    assert_eq!(PROTOCOL_VERSION, 5);
    assert_eq!(MIN_PROTOCOL_VERSION, 5);
    let event = ServerEvent::CapabilitiesAccepted {
        owner: ClientOwnerReceipt {
            owner_id: "owner".into(),
            resume_token: "redacted".into(),
            lease_generation: 1,
        },
        input_sample_rate_hz: 24_000,
        input_channels: 1,
        binary_audio: true,
        features: vec!["presence".to_string()],
    };

    assert_eq!(
        serde_json::to_value(event).unwrap(),
        json!({
            "type": "capabilities_accepted",
            "owner": {"owner_id": "owner", "resume_token": "redacted", "lease_generation": 1},
            "input_sample_rate_hz": 24_000,
            "input_channels": 1,
            "binary_audio": true,
            "features": ["presence"]
        })
    );
}
