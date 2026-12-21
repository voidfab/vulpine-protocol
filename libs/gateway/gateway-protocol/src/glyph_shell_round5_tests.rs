//! Moved out of lib.rs's test module; a pure move, `super::*` still reaches the crate root.

use super::*;
use serde_json::json;

/// `list_sessions` carries nothing; its answer carries
/// the rows, the observable count and the own id (absent when unknown).
#[test]
fn list_sessions_and_its_answer_round_trip() {
    let control: ClientControl = serde_json::from_value(json!({"type": "list_sessions"})).unwrap();
    assert_eq!(control, ClientControl::ListSessions { request_id: None });
    assert_eq!(
        serde_json::to_value(&control).unwrap(),
        json!({"type": "list_sessions"})
    );
    let answer = ServerEvent::LiveSessions {
        sessions: vec![json!({"session_id": "s-1", "observable": true})],
        observable: 1,
        own_session: None,
        request_id: None,
    };
    let wire = serde_json::to_value(&answer).unwrap();
    assert_eq!(
        wire,
        json!({"type": "live_sessions", "observable": 1,
            "sessions": [{"session_id": "s-1", "observable": true}]})
    );
    assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), answer);
}

/// The forwarded action's answer: the optional words
/// are omitted when absent.
#[test]
fn avatar_forwarded_round_trips_with_its_optional_words_omitted() {
    let routed = ServerEvent::AvatarForwarded {
        session_id: "vigil".into(),
        outcome: "routed".into(),
        action_id: Some("a-1".into()),
        receipt: Some("drawn".into()),
        reason: None,
    };
    let wire = serde_json::to_value(&routed).unwrap();
    assert_eq!(
        wire,
        json!({"type": "avatar_forwarded", "session_id": "vigil",
            "outcome": "routed", "action_id": "a-1", "receipt": "drawn"})
    );
    assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), routed);
    let gone: ServerEvent = serde_json::from_value(
        json!({"type": "avatar_forwarded", "session_id": "vigil", "outcome": "gone"}),
    )
    .unwrap();
    assert!(matches!(
        gone,
        ServerEvent::AvatarForwarded {
            action_id: None,
            receipt: None,
            reason: None,
            ..
        }
    ));
}
