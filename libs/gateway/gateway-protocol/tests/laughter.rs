//! See docs/contracts/frontend.v5.md "laughter": the room laughed shortly after a reply, appended
//! within protocol 5. Numbers and a flag only.

use serde_json::json;
use vulpine_protocol::{LaughterEvent, ServerEvent};

#[test]
fn the_laughter_event_round_trips_and_carries_no_text() {
    let event = ServerEvent::Laughter(LaughterEvent {
        after_reply: true,
        since_reply_ms: 1_200,
    });
    let wire = serde_json::to_value(&event).unwrap();
    assert_eq!(
        wire,
        json!({ "type": "laughter", "after_reply": true, "since_reply_ms": 1200 })
    );
    assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), event);
}

#[test]
fn a_partial_laughter_event_is_refused() {
    for partial in [
        json!({"type": "laughter"}),
        json!({"type": "laughter", "after_reply": true}),
        json!({"type": "laughter", "after_reply": "yes", "since_reply_ms": 5}),
        json!({"type": "laughter", "after_reply": true, "since_reply_ms": -1}),
    ] {
        assert!(serde_json::from_value::<ServerEvent>(partial).is_err());
    }
}
