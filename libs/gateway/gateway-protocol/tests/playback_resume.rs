//! The `resume_playback` frame, its two
//! answers and the Admin row's `satellite_playback`, appended within
//! protocol 5.

use serde_json::json;
use vulpine_protocol::{AdminSatellitePlayback, ClientControl, ServerEvent};

#[test]
fn the_resume_playback_frame_round_trips_and_refuses_a_partial_one() {
    let frame = ClientControl::ResumePlayback {
        turn_id: "turn-1".into(),
        next_seq: 3,
    };
    let wire = serde_json::to_value(&frame).unwrap();
    assert_eq!(
        wire,
        json!({"type": "resume_playback", "turn_id": "turn-1", "next_seq": 3})
    );
    assert_eq!(
        serde_json::from_value::<ClientControl>(wire).unwrap(),
        frame
    );
    for partial in [
        json!({"type": "resume_playback"}),
        json!({"type": "resume_playback", "turn_id": "turn-1"}),
        json!({"type": "resume_playback", "turn_id": "turn-1", "next_seq": -1}),
    ] {
        assert!(serde_json::from_value::<ClientControl>(partial).is_err());
    }
}

/// `playback_received` says the client holds the reply before `next_seq`.
#[test]
fn the_playback_received_frame_round_trips_and_refuses_a_partial_one() {
    let frame = ClientControl::PlaybackReceived {
        turn_id: "turn-1".into(),
        next_seq: 7,
    };
    let wire = serde_json::to_value(&frame).unwrap();
    assert_eq!(
        wire,
        json!({"type": "playback_received", "turn_id": "turn-1", "next_seq": 7})
    );
    assert_eq!(
        serde_json::from_value::<ClientControl>(wire).unwrap(),
        frame
    );
    for partial in [
        json!({"type": "playback_received", "turn_id": "turn-1"}),
        json!({"type": "playback_received", "next_seq": 7}),
    ] {
        assert!(serde_json::from_value::<ClientControl>(partial).is_err());
    }
}

/// The wire shapes are insta snapshots, committed under `tests/snapshots/`: a serde change shows as a
/// snapshot diff to review, never a hand-edited fixture (docs/verification.md, "Snapshot tests").
#[test]
fn the_resume_answers_carry_the_cursor_and_a_closed_reason() {
    let resumed = ServerEvent::PlaybackResumed {
        turn_id: "turn-1".into(),
        next_seq: 3,
        through_seq: Some(5),
        replayed: 3,
    };
    insta::assert_json_snapshot!("playback_resumed", resumed);
    // Nothing was missing: no `through_seq`.
    let nothing = ServerEvent::PlaybackResumed {
        turn_id: "turn-1".into(),
        next_seq: 6,
        through_seq: None,
        replayed: 0,
    };
    insta::assert_json_snapshot!("playback_resumed_nothing_missing", nothing);
    let refused = ServerEvent::PlaybackResumeRefused {
        turn_id: "turn-1".into(),
        reason: "cursor_outside_ring".into(),
    };
    insta::assert_json_snapshot!("playback_resume_refused", refused);
}

#[test]
fn the_admin_row_reads_the_playback_link_and_an_older_row_without_it() {
    let link = AdminSatellitePlayback {
        acked: 2,
        last_audible_ms: Some(2_164),
        resumed: 1,
        replayed_chunks: 4,
        refused: 1,
        last_refusal: Some("ring_expired".into()),
        last_at_ms: 1_792_561_830_000,
    };
    let wire = serde_json::to_value(&link).unwrap();
    assert_eq!(
        wire,
        json!({"acked": 2, "last_audible_ms": 2164, "resumed": 1, "replayed_chunks": 4,
            "refused": 1, "last_refusal": "ring_expired", "last_at_ms": 1_792_561_830_000_u64})
    );
    assert_eq!(
        serde_json::from_value::<AdminSatellitePlayback>(wire).unwrap(),
        link
    );
    let bare: AdminSatellitePlayback = serde_json::from_value(json!({
        "acked": 0, "resumed": 0, "replayed_chunks": 0, "refused": 0, "last_at_ms": 1
    }))
    .unwrap();
    assert_eq!(bare.last_audible_ms, None);
    assert_eq!(bare.last_refusal, None);
}

/// `wake_token` may name its APNs environment and bundle id; without them it reads as before, and
/// an unknown environment is refused.
#[test]
fn the_wake_token_frame_may_name_its_environment_and_bundle() {
    use vulpine_protocol::{PushWakeToken, WakeTokenEnvironment, WakeTokenKind};
    let frame = ClientControl::WakeToken {
        kind: WakeTokenKind::Pushtotalk,
        token: Some(PushWakeToken("0f".repeat(32))),
        apns_environment: Some(WakeTokenEnvironment::Production),
        bundle_id: Some("com.example.phone".into()),
    };
    let wire = serde_json::to_value(&frame).unwrap();
    assert_eq!(wire["apns_environment"], "production");
    assert_eq!(wire["bundle_id"], "com.example.phone");
    assert_eq!(
        serde_json::from_value::<ClientControl>(wire).unwrap(),
        frame
    );
    let bare = json!({"type": "wake_token", "kind": "pushtotalk", "token": null});
    assert_eq!(
        serde_json::from_value::<ClientControl>(bare.clone()).unwrap(),
        ClientControl::WakeToken {
            kind: WakeTokenKind::Pushtotalk,
            token: None,
            apns_environment: None,
            bundle_id: None,
        }
    );
    assert_eq!(
        serde_json::to_value(serde_json::from_value::<ClientControl>(bare.clone()).unwrap())
            .unwrap(),
        bare,
        "an older client's frame is written back unchanged"
    );
    let unknown = json!({"type": "wake_token", "kind": "pushtotalk", "token": null, "apns_environment": "staging"});
    assert!(serde_json::from_value::<ClientControl>(unknown).is_err());
}

/// The live-link announce's two frames. The event is textless (an id and a send time); the answer
/// says taken or not, with a closed reason only when not.
#[test]
fn the_live_link_announce_frames_round_trip() {
    let ready = ServerEvent::AnnounceReady {
        id: "announce-1763164900000-0".into(),
        sent_at: 1_763_164_900_000,
    };
    let wire = serde_json::to_value(&ready).unwrap();
    assert_eq!(
        wire,
        json!({"type": "announce_ready", "id": "announce-1763164900000-0", "sent_at": 1_763_164_900_000_u64})
    );
    assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), ready);
    let taken = ClientControl::AnnounceTaken {
        id: "announce-1".into(),
        taken: true,
        reason: None,
    };
    let wire = serde_json::to_value(&taken).unwrap();
    assert_eq!(
        wire,
        json!({"type": "announce_taken", "id": "announce-1", "taken": true})
    );
    assert_eq!(
        serde_json::from_value::<ClientControl>(wire).unwrap(),
        taken
    );
    let declined: ClientControl = serde_json::from_value(
        json!({"type": "announce_taken", "id": "announce-1", "taken": false, "reason": "background"}),
    )
    .unwrap();
    assert_eq!(
        declined,
        ClientControl::AnnounceTaken {
            id: "announce-1".into(),
            taken: false,
            reason: Some("background".into()),
        }
    );
    assert!(
        serde_json::from_value::<ClientControl>(
            json!({"type": "announce_taken", "id": "announce-1"})
        )
        .is_err(),
        "an answer says taken or not"
    );
    assert_eq!(
        vulpine_protocol::offered::OFFERED_CONTROLS
            .iter()
            .find(|(control, _)| *control == "announce_taken")
            .map(|(_, feature)| *feature),
        Some("announce_link")
    );
}
