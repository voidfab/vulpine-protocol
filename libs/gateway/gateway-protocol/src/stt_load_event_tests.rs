//! `stt_loading` and `stt_ready`, the gateway telling a client why its first words wait.

use serde_json::json;

use crate::{ServerEvent, SttFetchingEvent};

#[test]
fn stt_loading_and_stt_ready_carry_only_an_optional_session() {
    for (event, word) in [
        (
            ServerEvent::SttLoading {
                session_id: Some("s-1".to_string()),
            },
            "stt_loading",
        ),
        (
            ServerEvent::SttReady {
                session_id: Some("s-1".to_string()),
            },
            "stt_ready",
        ),
    ] {
        assert_eq!(
            serde_json::to_value(&event).unwrap(),
            json!({ "type": word, "session_id": "s-1" })
        );
        let wire = serde_json::to_value(&event).unwrap();
        assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), event);
    }
    let bare: ServerEvent = serde_json::from_value(json!({ "type": "stt_loading" })).unwrap();
    assert_eq!(bare, ServerEvent::SttLoading { session_id: None });
    assert_eq!(
        serde_json::to_value(ServerEvent::SttReady { session_id: None }).unwrap(),
        json!({ "type": "stt_ready" })
    );
}

/// `stt_fetching` is typed, additive and carries only a session and two byte counts.
#[test]
fn stt_fetching_carries_a_session_and_two_byte_counts_and_round_trips() {
    let event = ServerEvent::SttFetching(SttFetchingEvent {
        session_id: Some("s-1".to_string()),
        bytes_done: 1_048_576,
        bytes_total: 632_169_729,
        error: None,
    });
    let wire = serde_json::to_value(&event).unwrap();
    assert_eq!(
        wire,
        json!({ "type": "stt_fetching", "session_id": "s-1", "bytes_done": 1_048_576, "bytes_total": 632_169_729u64 })
    );
    assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), event);
    let bare: ServerEvent = serde_json::from_value(
        json!({ "type": "stt_fetching", "bytes_done": 0, "bytes_total": 5 }),
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(bare).unwrap(),
        json!({ "type": "stt_fetching", "bytes_done": 0, "bytes_total": 5 })
    );
}

#[test]
fn a_failed_download_is_an_stt_fetching_with_words_and_no_bytes_moving() {
    let event = ServerEvent::SttFetching(SttFetchingEvent {
        session_id: Some("s-1".to_string()),
        bytes_done: 0,
        bytes_total: 0,
        error: Some("Speech recognition could not be downloaded.".to_string()),
    });
    let wire = serde_json::to_value(&event).unwrap();
    assert_eq!(wire["error"], "Speech recognition could not be downloaded.");
    assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), event);
}
