//! Moved out of lib.rs's test module; a pure move, `super::*` still reaches the crate root.

use super::*;
use serde_json::json;

/// The ask's id rides the frame when the
/// client sets it, and the bare frame is still the bare frame.
#[test]
fn list_sessions_carries_its_request_id_and_the_bare_frame_stays_bare() {
    let asked: ClientControl =
        serde_json::from_value(json!({"type": "list_sessions", "request_id": "card-1"})).unwrap();
    assert_eq!(
        asked,
        ClientControl::ListSessions {
            request_id: Some("card-1".into())
        }
    );
    assert_eq!(
        serde_json::to_value(&asked).unwrap(),
        json!({"type": "list_sessions", "request_id": "card-1"})
    );
    let bare = ClientControl::ListSessions { request_id: None };
    assert_eq!(
        serde_json::to_value(&bare).unwrap(),
        json!({"type": "list_sessions"})
    );
    let null: ClientControl =
        serde_json::from_value(json!({"type": "list_sessions", "request_id": null})).unwrap();
    assert_eq!(null, bare);
}

/// The answer echoes the id after `own_session`; absent, it is omitted.
#[test]
fn live_sessions_echoes_the_request_id_and_omits_it_when_absent() {
    let answer = ServerEvent::LiveSessions {
        sessions: vec![],
        observable: 0,
        own_session: Some("s-glyph".into()),
        request_id: Some("glyphctl-7".into()),
    };
    let wire = serde_json::to_value(&answer).unwrap();
    assert_eq!(
        wire,
        json!({"type": "live_sessions", "sessions": [], "observable": 0,
            "own_session": "s-glyph", "request_id": "glyphctl-7"})
    );
    assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), answer);
    let older: ServerEvent =
        serde_json::from_value(json!({"type": "live_sessions", "sessions": [], "observable": 0}))
            .unwrap();
    assert!(matches!(
        older,
        ServerEvent::LiveSessions {
            request_id: None,
            ..
        }
    ));
}

/// The compatibility the Core's rule leans on: master's unit variant (an
/// internally tagged `ListSessions` with no fields, a gateway's)
/// parses the frame with the id and ignores the member, so even a client
/// that sent the id to an older gateway would be answered.
#[test]
fn an_older_unit_variant_parses_the_frame_with_the_id() {
    #[derive(Debug, Deserialize, PartialEq)]
    #[serde(tag = "type", rename_all = "snake_case")]
    enum OlderControl {
        ListSessions,
    }
    let parsed: OlderControl =
        serde_json::from_value(json!({"type": "list_sessions", "request_id": "r1"})).unwrap();
    assert_eq!(parsed, OlderControl::ListSessions);
}
