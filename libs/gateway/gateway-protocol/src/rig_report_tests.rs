//! Moved out of lib.rs's test module; a pure move, `super::*` still reaches the crate root.

use super::*;
use serde_json::json;

#[test]
fn rig_report_frame_is_closed_and_appended() {
    let clip = ClientControl::RigReport {
        kind: AvatarRigKind::Clip,
        manifest_id: Some("vulpi v4".into()),
        state: Some("thinking".into()),
        decode: Some(AvatarRigDecode::Snapshots),
        decode_ms: Some(569),
        held_bytes: None,
        scale_pct: None,
        drawn_as: None,
        mood: None,
    };
    let wire = serde_json::to_value(&clip).unwrap();
    assert_eq!(
        wire,
        json!({"type": "rig_report", "kind": "clip", "manifest_id": "vulpi v4",
            "state": "thinking", "decode": "snapshots", "decode_ms": 569})
    );
    assert_eq!(serde_json::from_value::<ClientControl>(wire).unwrap(), clip);
    // A portrait rig names only its kind; nothing else is serialized.
    let portrait: ClientControl =
        serde_json::from_value(json!({"type": "rig_report", "kind": "portrait"})).unwrap();
    assert_eq!(
        serde_json::to_value(&portrait).unwrap(),
        json!({"type": "rig_report", "kind": "portrait"})
    );
    // The kind and decode words are closed.
    for bad in [
        json!({"type": "rig_report", "kind": "sheet"}),
        json!({"type": "rig_report", "kind": "clip", "decode": "webp"}),
        json!({"type": "rig_report"}),
    ] {
        assert!(
            serde_json::from_value::<ClientControl>(bad.clone()).is_err(),
            "{bad}"
        );
    }
    assert_eq!(AvatarRigDecode::ImageDecoder.as_str(), "image_decoder");
    assert_eq!(AvatarRigKind::Clip.as_str(), "clip");
}

#[test]
fn admin_row_avatar_rig_is_optional_and_appended() {
    let old: AdminPresentationSession = serde_json::from_value(json!({
        "interaction_mode": null, "connection_id": "c", "session_id": null,
        "observation_generation": "1", "agent_id": null, "persona_id": null,
        "voice_profile_id": null, "voice_profile_label": null, "voice_source": null,
        "voice_selection_locked": null, "visual_theme": null, "speech_owner": "none",
        "phase": "idle", "input_active": null, "output_active": null,
        "avatar_actions": [], "reduced_motion": null, "listener_state": "unknown",
        "persistent_error": null}))
    .unwrap();
    assert_eq!(old.avatar_rig, None);
    assert!(serde_json::to_value(&old)
        .unwrap()
        .get("avatar_rig")
        .is_none());
    let fox = AdminPresentationSession {
        avatar_rig: Some(AdminAvatarRig {
            kind: AvatarRigKind::Clip,
            manifest_id: Some("vulpi v4".into()),
            state: Some("idle".into()),
            decode: Some(AvatarRigDecode::Img),
            decode_ms: None,
            at_ms: 1_760_000_000_000,
            held_bytes: None,
            scale_pct: None,
            drawn_as: None,
            mood: None,
        }),
        ..old
    };
    let wire = serde_json::to_value(&fox).unwrap();
    assert_eq!(
        wire["avatar_rig"],
        json!({"kind": "clip", "manifest_id": "vulpi v4", "state": "idle",
            "decode": "img", "at_ms": 1_760_000_000_000_u64})
    );
    assert_eq!(
        serde_json::from_value::<AdminPresentationSession>(wire).unwrap(),
        fox
    );
}
