//! Moved out of lib.rs's test module; a pure move, `super::*` still reaches the crate root.

use super::*;
use serde_json::json;

#[test]
fn the_sidecar_report_frame_round_trips_and_refuses_a_partial_one() {
    let frame = ClientControl::SidecarReport {
        name: "convo-gpui".into(),
        state: "restarting".into(),
        restarts: 1,
        restart_limit: 2,
    };
    let wire = serde_json::to_value(&frame).unwrap();
    assert_eq!(
        wire,
        json!({"type": "sidecar_report", "name": "convo-gpui", "state": "restarting",
            "restarts": 1, "restart_limit": 2})
    );
    assert_eq!(
        serde_json::from_value::<ClientControl>(wire).unwrap(),
        frame
    );
    for partial in [
        json!({"type": "sidecar_report"}),
        json!({"type": "sidecar_report", "name": "convo-gpui", "state": "running"}),
        json!({"type": "sidecar_report", "name": "convo-gpui", "state": "running",
            "restarts": -1, "restart_limit": 2}),
    ] {
        assert!(serde_json::from_value::<ClientControl>(partial).is_err());
    }
}

#[test]
fn the_sidecar_state_words_are_closed_and_a_newer_one_still_reads() {
    for word in [
        "running",
        "restarting",
        "gave_up",
        "exited",
        "failed",
        "off",
    ] {
        let state = AdminSidecarState::parse(word).expect(word);
        assert_eq!(state.as_str(), Some(word));
        assert_eq!(serde_json::to_value(state).unwrap(), json!(word));
    }
    assert_eq!(AdminSidecarState::parse("unknown"), None);
    assert_eq!(AdminSidecarState::parse("Running"), None);
    // rule: a gateway newer than this reader keeps the row readable.
    let newer: AdminSidecarHealth = serde_json::from_value(json!({
        "name": "convo-gpui", "state": "paused", "restarts": 0, "restart_limit": 2,
        "reported_at_ms": 1_792_300_000_000_u64,
    }))
    .unwrap();
    assert_eq!(newer.state, AdminSidecarState::Unknown);
    assert_eq!(newer.state.as_str(), None);
}

#[test]
fn the_admin_row_appends_the_sidecar_and_an_older_row_still_reads() {
    let mut row = json!({
        "interaction_mode": null, "connection_id": "c1", "session_id": "s-glyph",
        "observation_generation": "1", "agent_id": null, "persona_id": null,
        "voice_profile_id": null, "voice_profile_label": null, "voice_source": null,
        "voice_selection_locked": null, "visual_theme": null, "speech_owner": "none",
        "phase": "idle", "input_active": null, "output_active": null,
        "avatar_actions": [], "reduced_motion": null, "listener_state": "unknown",
        "persistent_error": null,
    });
    let older: AdminPresentationSession = serde_json::from_value(row.clone()).unwrap();
    assert_eq!(older.sidecar, None);
    assert!(serde_json::to_value(&older)
        .unwrap()
        .get("sidecar")
        .is_none());
    row["sidecar"] = json!({"name": "convo-gpui", "state": "gave_up", "restarts": 2,
        "restart_limit": 2, "reported_at_ms": 7});
    let newer: AdminPresentationSession = serde_json::from_value(row).unwrap();
    assert_eq!(
        newer.sidecar,
        Some(AdminSidecarHealth {
            name: "convo-gpui".into(),
            state: AdminSidecarState::GaveUp,
            restarts: 2,
            restart_limit: 2,
            reported_at_ms: 7,
        })
    );
}
