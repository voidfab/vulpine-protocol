//! The client's playout report counts its real drains
//! apart from the gaps it inserted. The count is optional on the wire, absent
//! from older clients, and round-trips exactly. Protocol 5, no bump.

use serde_json::json;
use vulpine_protocol::ClientControl;

#[test]
fn the_playout_report_carries_an_optional_drain_count() {
    let wire = json!({
        "type": "audio_playback_finished",
        "turn_id": "turn-4",
        "playback_id": "9",
        "playout": {
            "chunks": 40,
            "gaps": 1,
            "gap_ms": 350,
            "max_gap_ms": 350,
            "min_buffer_ahead_ms": 0,
            "drains": 1,
        },
    });
    let parsed: ClientControl = serde_json::from_value(wire.clone()).unwrap();
    let ClientControl::AudioPlaybackFinished { playout, .. } = &parsed else {
        panic!("wrong variant");
    };
    assert_eq!(playout.unwrap().drains, Some(1));
    assert_eq!(serde_json::to_value(&parsed).unwrap(), wire);
}

#[test]
fn a_report_from_an_older_client_has_no_drain_count() {
    let wire = json!({
        "type": "audio_playback_finished",
        "turn_id": "turn-5",
        "playback_id": "2",
        "playout": { "chunks": 3, "gaps": 0, "gap_ms": 0, "max_gap_ms": 0, "min_buffer_ahead_ms": 120 },
    });
    let parsed: ClientControl = serde_json::from_value(wire.clone()).unwrap();
    let ClientControl::AudioPlaybackFinished { playout, .. } = &parsed else {
        panic!("wrong variant");
    };
    assert_eq!(playout.unwrap().drains, None);
    assert_eq!(serde_json::to_value(&parsed).unwrap(), wire);
}
