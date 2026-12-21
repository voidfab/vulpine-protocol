//! Moved out of lib.rs's test module; a pure move, `super::*` still reaches the crate root.

use super::*;
use serde_json::json;

/// A face rig's mood layer rides at the end of the
/// `rig_report` and of the Admin row; an older report and an older row
/// (no mood) still parse, and a mood missing its fold does not.
#[test]
fn the_rig_report_and_the_admin_row_append_the_mood() {
    let wire = json!({"type": "rig_report", "kind": "face", "manifest_id": "table",
        "state": "doubtful", "decode": "text",
        "mood": {"name": "wry", "folds_to": "doubtful"}});
    let face: ClientControl = serde_json::from_value(wire.clone()).unwrap();
    assert!(matches!(
        &face,
        ClientControl::RigReport { mood: Some(mood), drawn_as: None, .. }
            if mood.name == "wry" && mood.folds_to == "doubtful"
    ));
    assert_eq!(serde_json::to_value(&face).unwrap(), wire);
    let older: ClientControl =
        serde_json::from_value(json!({"type": "rig_report", "kind": "face"})).unwrap();
    assert!(matches!(older, ClientControl::RigReport { mood: None, .. }));
    assert!(serde_json::from_value::<ClientControl>(
        json!({"type": "rig_report", "kind": "face", "mood": {"name": "wry"}})
    )
    .is_err());

    let row = AdminAvatarRig {
        kind: AvatarRigKind::Face,
        manifest_id: Some("table".into()),
        state: Some("doubtful".into()),
        decode: Some(AvatarRigDecode::Text),
        decode_ms: None,
        at_ms: 1_760_000_000_000,
        held_bytes: None,
        scale_pct: None,
        drawn_as: None,
        mood: Some(AvatarRigMood {
            name: "wry".into(),
            folds_to: "doubtful".into(),
        }),
    };
    let wire = serde_json::to_value(&row).unwrap();
    assert_eq!(wire["mood"], json!({"name": "wry", "folds_to": "doubtful"}));
    assert_eq!(serde_json::from_value::<AdminAvatarRig>(wire).unwrap(), row);
    let older: AdminAvatarRig =
        serde_json::from_value(json!({"kind": "face", "at_ms": 5})).unwrap();
    assert_eq!(older.mood, None);
}
