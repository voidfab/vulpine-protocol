//! Moved out of lib.rs's test module; a pure move, `super::*` still reaches the crate root.

use super::*;
use serde_json::json;

#[test]
fn avatar_action_names_another_session_only_when_asked() {
    let bare: ClientControl =
        serde_json::from_value(json!({"type": "avatar_action", "action": {"type": "clear"}}))
            .unwrap();
    assert_eq!(
        serde_json::to_value(&bare).unwrap(),
        json!({"type": "avatar_action", "action": {"type": "clear"}})
    );
    let wire = json!({"type": "avatar_action", "action": {"type": "clear"},
        "session_id": "s-vigil"});
    let routed: ClientControl = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(
        routed,
        ClientControl::AvatarAction {
            action: json!({"type": "clear"}),
            session_id: Some("s-vigil".into()),
        }
    );
    assert_eq!(serde_json::to_value(&routed).unwrap(), wire);
}

#[test]
fn the_avatar_event_carries_an_optional_action_id() {
    let old: ServerEvent =
        serde_json::from_value(json!({"type": "avatar_action", "action": {"type": "clear"}}))
            .unwrap();
    assert!(matches!(
        old,
        ServerEvent::AvatarAction {
            action_id: None,
            ..
        }
    ));
    let sent = ServerEvent::AvatarAction {
        action: json!({"type": "clear"}),
        action_id: Some("avatar-1".into()),
    };
    assert_eq!(
        serde_json::to_value(&sent).unwrap(),
        json!({"type": "avatar_action", "action": {"type": "clear"}, "action_id": "avatar-1"})
    );
}

#[test]
fn the_avatar_receipt_is_closed() {
    let wire = json!({"type": "avatar_receipt", "action_id": "avatar-2",
        "verb": "play_animation", "outcome": "refused", "reason": "unknown_argument"});
    let receipt: ClientControl = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(
        receipt,
        ClientControl::AvatarReceipt {
            action_id: "avatar-2".into(),
            verb: "play_animation".into(),
            outcome: AvatarReceiptOutcome::Refused,
            reason: Some(AvatarReceiptReason::UnknownArgument),
        }
    );
    assert_eq!(serde_json::to_value(&receipt).unwrap(), wire);
    for bad in [
        json!({"type": "avatar_receipt", "action_id": "a", "verb": "clear", "outcome": "shown"}),
        json!({"type": "avatar_receipt", "action_id": "a", "verb": "clear",
            "outcome": "refused", "reason": "bored"}),
        json!({"type": "avatar_receipt", "verb": "clear", "outcome": "drawn"}),
    ] {
        assert!(
            serde_json::from_value::<ClientControl>(bad.clone()).is_err(),
            "{bad}"
        );
    }
    assert_eq!(AvatarReceiptOutcome::Drawn.as_str(), "drawn");
    assert_eq!(AvatarReceiptReason::NoRig.as_str(), "no_rig");
}

#[test]
fn the_redeclared_vocabulary_and_the_reactor_opt_out_round_trip() {
    let wire = json!({"type": "avatar_redeclare", "vocabulary": {
        "play_animation": ["idle", "pounce"], "presence_draws_tools": true}});
    let control: ClientControl = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(
        control,
        ClientControl::AvatarRedeclare {
            vocabulary: AvatarVocabulary {
                set_expression: None,
                play_animation: Some(vec!["idle".into(), "pounce".into()]),
                presence_draws_tools: Some(true),
            },
        }
    );
    assert_eq!(serde_json::to_value(&control).unwrap(), wire);
    // An older vocabulary has no opt-out and writes none.
    let old: AvatarVocabulary =
        serde_json::from_value(json!({"play_animation": ["idle"]})).unwrap();
    assert_eq!(old.presence_draws_tools, None);
    assert_eq!(
        serde_json::to_value(&old).unwrap(),
        json!({"play_animation": ["idle"]})
    );
}

#[test]
fn the_admin_avatar_routing_carries_the_plan_and_the_receipts() {
    let old: AdminAvatarRouting =
        serde_json::from_value(json!({"routed": 1, "refused": 0})).unwrap();
    assert_eq!(
        (old.motion_plan.clone(), old.receipts.clone()),
        (None, None)
    );
    assert_eq!(
        serde_json::to_value(&old).unwrap(),
        json!({"routed": 1, "refused": 0})
    );
    let routing = AdminAvatarRouting {
        routed: 2,
        motion_plan: Some(AdminAvatarMotionPlan {
            decision: "low_margin".into(),
            margin: Some(0.21),
            fell_back: true,
            verb: Some("play_animation".into()),
            stale: false,
            at_ms: 7,
        }),
        receipts: Some(AdminAvatarReceipts {
            drawn: 1,
            refused: 1,
            last_verb: Some("play_animation".into()),
            last_outcome: Some(AvatarReceiptOutcome::Refused),
            last_reason: Some(AvatarReceiptReason::UnknownArgument),
        }),
        ..AdminAvatarRouting::default()
    };
    let wire = serde_json::to_value(&routing).unwrap();
    assert_eq!(
        wire["motion_plan"],
        json!({"decision": "low_margin", "margin": 0.21, "fell_back": true,
            "verb": "play_animation", "stale": false, "at_ms": 7})
    );
    assert_eq!(
        wire["receipts"],
        json!({"drawn": 1, "refused": 1, "last_verb": "play_animation",
            "last_outcome": "refused", "last_reason": "unknown_argument"})
    );
    assert_eq!(
        serde_json::from_value::<AdminAvatarRouting>(wire).unwrap(),
        routing
    );
}

#[test]
fn img_under_pass_is_a_decode_word() {
    assert_eq!(AvatarRigDecode::ImgUnderPass.as_str(), "img_under_pass");
    let report: ClientControl = serde_json::from_value(
        json!({"type": "rig_report", "kind": "clip", "decode": "img_under_pass"}),
    )
    .unwrap();
    assert!(matches!(
        report,
        ClientControl::RigReport {
            decode: Some(AvatarRigDecode::ImgUnderPass),
            ..
        }
    ));
}
