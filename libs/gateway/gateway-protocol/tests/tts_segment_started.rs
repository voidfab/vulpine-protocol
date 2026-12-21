//! `tts_segment_started`, the observed session's reply
//! segment start an observing rig times its `segment:<n>` onsets on,
//! appended within protocol 5 and only ever sent inside `observed`.

use serde_json::json;
use vulpine_protocol::ServerEvent;

#[test]
fn the_segment_start_round_trips_inside_observed_and_refuses_a_partial_one() {
    let started = ServerEvent::TtsSegmentStarted {
        turn_id: "turn-1".into(),
        n: 2,
        starts_in_ms: Some(1_840),
        text_start: None,
        text_end: None,
    };
    let wire = serde_json::to_value(ServerEvent::Observed {
        session_id: "glyph".into(),
        event: Box::new(started.clone()),
    })
    .unwrap();
    assert_eq!(
        wire,
        json!({"type": "observed", "session_id": "glyph", "event":
            {"type": "tts_segment_started", "turn_id": "turn-1", "n": 2, "starts_in_ms": 1840}})
    );
    let ServerEvent::Observed { event, .. } = serde_json::from_value(wire).unwrap() else {
        panic!("observed");
    };
    assert_eq!(*event, started);

    // `starts_in_ms` is optional (absent: the segment plays now).
    let bare: ServerEvent =
        serde_json::from_value(json!({"type": "tts_segment_started", "turn_id": "t", "n": 0}))
            .unwrap();
    assert_eq!(
        bare,
        ServerEvent::TtsSegmentStarted {
            turn_id: "t".into(),
            n: 0,
            starts_in_ms: None,
            text_start: None,
            text_end: None,
        }
    );
    assert_eq!(
        serde_json::to_value(&bare).unwrap(),
        json!({"type": "tts_segment_started", "turn_id": "t", "n": 0})
    );
    for partial in [
        json!({"type": "tts_segment_started", "turn_id": "t"}),
        json!({"type": "tts_segment_started", "n": 1}),
        json!({"type": "tts_segment_started", "turn_id": "t", "n": -1}),
    ] {
        assert!(serde_json::from_value::<ServerEvent>(partial).is_err());
    }
}

/// The segment's text range (chars of the reply's streamed text) on its start, and its length once its
/// last audio shipped: numbers only, appended within protocol 5.
#[test]
fn the_text_range_and_the_length_round_trip_and_stay_numbers() {
    let started = ServerEvent::TtsSegmentStarted {
        turn_id: "t".into(),
        n: 1,
        starts_in_ms: Some(400),
        text_start: Some(28),
        text_end: Some(59),
    };
    let wire = serde_json::to_value(&started).unwrap();
    assert_eq!(
        wire,
        json!({"type": "tts_segment_started", "turn_id": "t", "n": 1, "starts_in_ms": 400,
            "text_start": 28, "text_end": 59})
    );
    assert_eq!(
        serde_json::from_value::<ServerEvent>(wire).unwrap(),
        started
    );
    let shipped = ServerEvent::TtsSegmentShipped {
        turn_id: "t".into(),
        n: 1,
        audio_ms: 2_140,
    };
    let wire = serde_json::to_value(ServerEvent::Observed {
        session_id: "glyph".into(),
        event: Box::new(shipped.clone()),
    })
    .unwrap();
    assert_eq!(
        wire["event"],
        json!({"type": "tts_segment_shipped", "turn_id": "t", "n": 1, "audio_ms": 2140})
    );
    let ServerEvent::Observed { event, .. } = serde_json::from_value(wire).unwrap() else {
        panic!("observed");
    };
    assert_eq!(*event, shipped);
    for partial in [
        json!({"type": "tts_segment_shipped", "turn_id": "t", "n": 1}),
        json!({"type": "tts_segment_shipped", "turn_id": "t", "audio_ms": 5}),
        json!({"type": "tts_segment_shipped", "turn_id": "t", "n": 1, "audio_ms": -5}),
        json!({"type": "tts_segment_started", "turn_id": "t", "n": 1, "text_start": "a"}),
    ] {
        assert!(serde_json::from_value::<ServerEvent>(partial).is_err());
    }
}
