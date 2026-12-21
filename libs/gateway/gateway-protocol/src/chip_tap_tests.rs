//! The `chip_tap` frame and a chip's tap `action`, appended within protocol 5.

use super::*;
use serde_json::json;

#[test]
fn the_chip_tap_frame_round_trips_and_names_only_the_chip_and_its_action() {
    for (action, wire_action) in [
        (ChipAction::RunAsTurn, "run_as_turn"),
        (ChipAction::Undo, "undo"),
        (ChipAction::Snooze, "snooze"),
    ] {
        let frame = ClientControl::ChipTap { id: 12, action };
        let wire = serde_json::to_value(&frame).unwrap();
        assert_eq!(
            wire,
            json!({"type": "chip_tap", "id": 12, "action": wire_action})
        );
        assert_eq!(
            serde_json::from_value::<ClientControl>(wire).unwrap(),
            frame
        );
    }
    for refused in [
        json!({"type": "chip_tap", "id": 12}),
        json!({"type": "chip_tap", "action": "run_as_turn"}),
        json!({"type": "chip_tap", "id": 12, "action": "say_it"}),
        json!({"type": "chip_tap", "id": -1, "action": "run_as_turn"}),
        json!({"type": "chip_tap", "id": "12", "action": "run_as_turn"}),
    ] {
        assert!(
            serde_json::from_value::<ClientControl>(refused.clone()).is_err(),
            "{refused}"
        );
    }
}

#[test]
fn a_chip_carries_its_action_only_when_it_has_one_and_an_older_chip_still_reads() {
    let chip = ServerEvent::Chip {
        id: 3,
        kind: ChipKind::Radio,
        text_key: "missed_address_offer".into(),
        tone: ChipTone::Ok,
        turn_id: None,
        ttl_ms: 30_000,
        seq: 9,
        at_ms: 1_700_000_000_000,
        action: Some(ChipAction::RunAsTurn),
    };
    let wire = serde_json::to_value(&chip).unwrap();
    assert_eq!(wire["action"], "run_as_turn");
    assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), chip);

    let older = json!({
        "type": "chip", "id": 4, "kind": "radio", "text_key": "roger", "tone": "ok",
        "turn_id": null, "ttl_ms": 0, "seq": 10, "at_ms": 1_700_000_000_000_u64
    });
    let read = serde_json::from_value::<ServerEvent>(older.clone()).unwrap();
    assert!(matches!(read, ServerEvent::Chip { action: None, .. }));
    assert_eq!(
        serde_json::to_value(&read).unwrap(),
        older,
        "absent, never null"
    );

    let snapshot = FrontendChip {
        id: 3,
        kind: ChipKind::Radio,
        text_key: "missed_address_offer".into(),
        tone: ChipTone::Ok,
        turn_id: None,
        ttl_ms: 12_000,
        seq: 9,
        action: Some(ChipAction::RunAsTurn),
    };
    assert_eq!(
        serde_json::to_value(&snapshot).unwrap()["action"],
        "run_as_turn"
    );
    assert_eq!(CHIP_TAP_FEATURE, "chip_tap");
}
