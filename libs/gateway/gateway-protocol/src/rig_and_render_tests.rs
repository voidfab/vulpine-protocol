//! Moved out of lib.rs's test module; a pure move, `super::*` still reaches the crate root.

use super::*;
use serde_json::json;

#[test]
fn rig_report_carries_held_bytes_scale_and_the_face_fold() {
    let clip = ClientControl::RigReport {
        kind: AvatarRigKind::Clip,
        manifest_id: Some("vulpi v4".into()),
        state: Some("thinking".into()),
        decode: Some(AvatarRigDecode::Snapshots),
        decode_ms: Some(913),
        held_bytes: Some(19_700_000),
        scale_pct: Some(50),
        drawn_as: None,
        mood: None,
    };
    let wire = serde_json::to_value(&clip).unwrap();
    assert_eq!(wire["held_bytes"], 19_700_000);
    assert_eq!(wire["scale_pct"], 50);
    assert!(wire.get("drawn_as").is_none());
    assert_eq!(serde_json::from_value::<ClientControl>(wire).unwrap(), clip);

    let face: ClientControl = serde_json::from_value(json!({
        "type": "rig_report", "kind": "face", "manifest_id": "stackchan-demo",
        "state": "sleepy", "decode": "table", "drawn_as": "sad"}))
    .unwrap();
    assert!(matches!(
        &face,
        ClientControl::RigReport {
            kind: AvatarRigKind::Face,
            decode: Some(AvatarRigDecode::Table),
            drawn_as: Some(drawn),
            held_bytes: None,
            ..
        } if drawn == "sad"
    ));
    assert_eq!(AvatarRigKind::Face.as_str(), "face");
    assert_eq!(AvatarRigDecode::Table.as_str(), "table");
    assert_eq!(AvatarRigDecode::Text.as_str(), "text");
    // An older report (no new fields) still parses, and the words stay closed.
    let old: ClientControl =
        serde_json::from_value(json!({"type": "rig_report", "kind": "clip", "decode": "img"}))
            .unwrap();
    assert!(matches!(
        old,
        ClientControl::RigReport {
            held_bytes: None,
            scale_pct: None,
            drawn_as: None,
            ..
        }
    ));
    for bad in [
        json!({"type": "rig_report", "kind": "matrix"}),
        json!({"type": "rig_report", "kind": "face", "decode": "ascii"}),
        json!({"type": "rig_report", "kind": "clip", "held_bytes": -1}),
        json!({"type": "rig_report", "kind": "clip", "scale_pct": 70_000}),
    ] {
        assert!(
            serde_json::from_value::<ClientControl>(bad.clone()).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn admin_rig_and_render_rows_append_their_fields() {
    let rig = AdminAvatarRig {
        kind: AvatarRigKind::Face,
        manifest_id: Some("stackchan-demo".into()),
        state: Some("sleepy".into()),
        decode: Some(AvatarRigDecode::Text),
        decode_ms: None,
        at_ms: 1_760_000_000_000,
        held_bytes: Some(4_900_000),
        scale_pct: Some(25),
        drawn_as: Some("sad".into()),
        mood: None,
    };
    let wire = serde_json::to_value(&rig).unwrap();
    assert_eq!(
        wire,
        json!({"kind": "face", "manifest_id": "stackchan-demo", "state": "sleepy",
            "decode": "text", "at_ms": 1_760_000_000_000_u64, "held_bytes": 4_900_000,
            "scale_pct": 25, "drawn_as": "sad"})
    );
    assert_eq!(serde_json::from_value::<AdminAvatarRig>(wire).unwrap(), rig);
    let older: AdminAvatarRig =
        serde_json::from_value(json!({"kind": "clip", "at_ms": 5})).unwrap();
    assert_eq!(
        (older.held_bytes, older.scale_pct, older.drawn_as),
        (None, None, None)
    );

    let routing = AdminRenderRouting {
        last_producer: Some("tool".into()),
        ..AdminRenderRouting::default()
    };
    assert_eq!(
        serde_json::to_value(&routing).unwrap()["last_producer"],
        "tool"
    );
    let bare: AdminRenderRouting =
        serde_json::from_value(json!({"kinds": [], "sent": 0, "dropped": 0})).unwrap();
    assert_eq!(bare.last_producer, None);
    assert!(serde_json::to_value(&bare)
        .unwrap()
        .get("last_producer")
        .is_none());
}
