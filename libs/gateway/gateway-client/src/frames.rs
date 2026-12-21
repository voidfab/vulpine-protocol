//! Decoding a gateway text frame. `ServerEvent` has no catch-all variant, so a
//! newer gateway's event (or a known event carrying a value this build does
//! not know, such as a new render kind) would fail a strict parse; the client
//! keeps such a frame with its raw JSON (`event: None`) instead of dropping
//! the socket.

use serde::Deserialize;
use serde_json::Value;
use vulpine_protocol::ServerEvent;

/// One decoded text frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// The frame's `type`.
    pub event_type: String,
    /// The frame as JSON (the pending map reads `request_id` off it).
    pub raw: Value,
    /// The typed event; `None` when this build cannot parse it.
    pub event: Option<Box<ServerEvent>>,
}

/// Why a text frame is not a gateway event at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameError {
    NotJson,
    NoType,
}

pub fn decode_text(text: &str) -> Result<Frame, FrameError> {
    let raw: Value = serde_json::from_str(text).map_err(|_| FrameError::NotJson)?;
    let Some(event_type) = raw.get("type").and_then(Value::as_str).map(str::to_owned) else {
        return Err(FrameError::NoType);
    };
    let event = ServerEvent::deserialize(&raw).ok().map(Box::new);
    Ok(Frame {
        event_type,
        raw,
        event,
    })
}

/// The `request_id` a frame carries at its top level, if any: the key the
/// pending-request map matches answers on (`tool_receipt`,
/// `reading_progress`, `dictation_tidy`, an `error` that answers a command).
pub fn request_id_of(raw: &Value) -> Option<&str> {
    raw.get("request_id").and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_known_event_parses_typed() {
        let text = json!({"type": "turn_completed", "turn_id": "t1"}).to_string();
        let frame = decode_text(&text).unwrap();
        assert_eq!(frame.event_type, "turn_completed");
        assert_eq!(
            frame.event.as_deref(),
            Some(&ServerEvent::TurnCompleted {
                turn_id: "t1".into()
            })
        );
    }

    #[test]
    fn an_unknown_type_and_an_unknown_render_kind_are_kept_raw() {
        let future = json!({"type": "hologram", "beam": 3});
        let frame = decode_text(&future.to_string()).unwrap();
        assert_eq!(frame.event_type, "hologram");
        assert_eq!(frame.raw, future);
        assert_eq!(frame.event, None);
        let pie = json!({"type": "render", "render_id": "r1", "kind": "pie.v9",
            "data": {"series": []}, "status": "complete"});
        let frame = decode_text(&pie.to_string()).unwrap();
        assert_eq!(frame.event_type, "render");
        assert_eq!(frame.event, None);
    }

    #[test]
    fn non_json_and_typeless_frames_are_errors() {
        assert_eq!(decode_text("not json"), Err(FrameError::NotJson));
        assert_eq!(decode_text("{\"x\":1}"), Err(FrameError::NoType));
        assert_eq!(decode_text("[1,2]"), Err(FrameError::NoType));
    }

    #[test]
    fn the_request_id_is_read_off_the_top_level() {
        assert_eq!(
            request_id_of(&json!({"type": "tool_receipt", "request_id": "vc-1"})),
            Some("vc-1")
        );
        assert_eq!(request_id_of(&json!({"type": "state"})), None);
    }
}
