//! See docs/contracts/frontend.v5.md "announce_cue": the textless cue a frontend that asked for it is
//! sent when an announcement is released for the operator, appended within protocol 5.

use serde_json::json;
use vulpine_protocol::ServerEvent;

#[test]
fn the_announce_cue_round_trips_and_carries_no_text() {
    let cue = ServerEvent::AnnounceCue {
        id: "ann-9".into(),
        source: "camera_event".into(),
        critical: true,
        here: false,
    };
    let wire = serde_json::to_value(&cue).unwrap();
    assert_eq!(
        wire,
        json!({
            "type": "announce_cue",
            "id": "ann-9",
            "source": "camera_event",
            "critical": true,
            "here": false,
        })
    );
    assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), cue);
}

#[test]
fn a_partial_cue_is_refused() {
    for partial in [
        json!({"type": "announce_cue"}),
        json!({"type": "announce_cue", "id": "a", "source": "alarm", "critical": true}),
        json!({"type": "announce_cue", "id": "a", "source": "alarm", "critical": "yes", "here": true}),
    ] {
        assert!(serde_json::from_value::<ServerEvent>(partial).is_err());
    }
}
