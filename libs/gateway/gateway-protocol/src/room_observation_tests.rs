//! The `presence_observation` frame, the `ble` room source and the Admin's BLE flip, appended
//! within protocol 5.

use super::*;
use serde_json::json;

#[test]
fn the_presence_observation_frame_round_trips_and_carries_only_a_room() {
    let frame = ClientControl::PresenceObservation {
        source: PresenceObservationSource::Ble,
        room: "living-room".into(),
    };
    let wire = serde_json::to_value(&frame).unwrap();
    assert_eq!(
        wire,
        json!({"type": "presence_observation", "source": "ble", "room": "living-room"})
    );
    assert_eq!(
        serde_json::from_value::<ClientControl>(wire).unwrap(),
        frame
    );
    for refused in [
        json!({"type": "presence_observation", "room": "kitchen"}),
        json!({"type": "presence_observation", "source": "wifi", "room": "kitchen"}),
        json!({"type": "presence_observation", "source": "ble"}),
    ] {
        assert!(serde_json::from_value::<ClientControl>(refused).is_err());
    }
}

#[test]
fn a_room_name_is_lowercase_kebab_of_one_to_thirty_two() {
    for good in ["kitchen", "living-room", "room-2", "a"] {
        assert!(presence_room_shaped(good), "{good}");
    }
    for bad in [
        "",
        "Kitchen",
        "living room",
        "-kitchen",
        "kitchen-",
        "k\u{e4}che",
        &"x".repeat(33),
    ] {
        assert!(!presence_room_shaped(bad), "{bad}");
    }
}

#[test]
fn the_admin_reads_the_ble_source_and_its_last_flip_and_an_older_state_reads_unchanged() {
    assert_eq!(
        serde_json::to_value(AdminRoomPresenceSource::Ble).unwrap(),
        json!("ble")
    );
    let flip = AdminRoomBleFlip {
        room: "kitchen".into(),
        at_ms: 1_700_000_000_000u64.into(),
    };
    assert_eq!(
        serde_json::to_value(&flip).unwrap(),
        json!({"room": "kitchen", "at_ms": "1700000000000"})
    );
    let state = json!({
        "bound": true, "phase": "idle", "radio_mode": "off", "idle_s": 0, "anchor": null,
        "last_activity_at_ms": "0", "turn_id": null, "source": "none",
        "room": "kitchen", "room_source": "ble", "room_since_ms": "5", "room_fresh": true,
        "in_call": false,
    });
    let older: AdminPresenceState = serde_json::from_value(state.clone()).unwrap();
    assert_eq!(older.room_source, Some(AdminRoomPresenceSource::Ble));
    assert_eq!(older.room_ble_flip, None);
    assert!(serde_json::to_value(&older)
        .unwrap()
        .get("room_ble_flip")
        .is_none());
    let mut with_flip = state;
    with_flip["room_ble_flip"] = json!({"room": "kitchen", "at_ms": "5"});
    let read: AdminPresenceState = serde_json::from_value(with_flip).unwrap();
    assert_eq!(
        read.room_ble_flip,
        Some(AdminRoomBleFlip {
            room: "kitchen".into(),
            at_ms: 5u64.into()
        })
    );
}
