//! The `media_route_report` frame and the Admin row's
//! `media_routes`, appended within protocol 5.

use super::*;
use serde_json::json;

#[test]
fn the_media_route_report_frame_round_trips_and_refuses_a_partial_one() {
    let frame = ClientControl::MediaRouteReport {
        route: "microphone".into(),
        generation: 3,
        state: "active".into(),
        selection: "chosen".into(),
    };
    let wire = serde_json::to_value(&frame).unwrap();
    assert_eq!(
        wire,
        json!({"type": "media_route_report", "route": "microphone", "generation": 3,
            "state": "active", "selection": "chosen"})
    );
    assert_eq!(
        serde_json::from_value::<ClientControl>(wire).unwrap(),
        frame
    );
    for partial in [
        json!({"type": "media_route_report"}),
        json!({"type": "media_route_report", "route": "microphone", "state": "active",
            "selection": "default"}),
        json!({"type": "media_route_report", "route": "microphone", "generation": -1,
            "state": "active", "selection": "default"}),
    ] {
        assert!(serde_json::from_value::<ClientControl>(partial).is_err());
    }
}

#[test]
fn the_route_words_are_closed_and_a_newer_one_still_reads() {
    for word in [
        "probing",
        "denied",
        "unavailable",
        "stale",
        "replacing",
        "active",
        "degraded",
        "stopping",
        "settled",
    ] {
        let state = AdminMediaRouteState::parse(word).expect(word);
        assert_eq!(state.as_str(), Some(word));
        assert_eq!(serde_json::to_value(state).unwrap(), json!(word));
    }
    for word in ["microphone", "speaker"] {
        assert_eq!(
            AdminMediaRouteKind::parse(word).unwrap().as_str(),
            Some(word)
        );
    }
    for word in ["default", "chosen"] {
        assert_eq!(
            AdminMediaRouteSelection::parse(word).unwrap().as_str(),
            Some(word)
        );
    }
    assert_eq!(AdminMediaRouteState::parse("unknown"), None);
    assert_eq!(AdminMediaRouteState::parse("Active"), None);
    assert_eq!(AdminMediaRouteKind::parse("camera"), None);
    assert_eq!(AdminMediaRouteSelection::parse("unknown"), None);
    // rule: a gateway newer than this reader keeps the row readable.
    let newer: AdminMediaRoute = serde_json::from_value(json!({
        "route": "camera", "generation": 2, "state": "muted", "selection": "pinned",
        "reported_at_ms": 1_792_300_000_000_u64,
    }))
    .unwrap();
    assert_eq!(newer.route, AdminMediaRouteKind::Unknown);
    assert_eq!(newer.state, AdminMediaRouteState::Unknown);
    assert_eq!(newer.selection, AdminMediaRouteSelection::Unknown);
}

#[test]
fn the_admin_row_appends_the_media_routes_and_an_older_row_still_reads() {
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
    assert_eq!(older.media_routes, None);
    assert!(serde_json::to_value(&older)
        .unwrap()
        .get("media_routes")
        .is_none());
    row["media_routes"] = json!([{"route": "microphone", "generation": 4,
        "state": "stale", "selection": "chosen", "reported_at_ms": 7}]);
    let newer: AdminPresentationSession = serde_json::from_value(row).unwrap();
    assert_eq!(
        newer.media_routes,
        Some(vec![AdminMediaRoute {
            route: AdminMediaRouteKind::Microphone,
            generation: 4,
            state: AdminMediaRouteState::Stale,
            selection: AdminMediaRouteSelection::Chosen,
            reported_at_ms: 7,
        }])
    );
}
