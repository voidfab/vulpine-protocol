//! Messages from one paired client to another, routed through the gateway.
//!
//! A client sends `peer_message_send {client_id, to, body}` naming the other device by its paired row's label. The
//! gateway checks that both devices are bound to a label and that the pair holds a gateway-minted grant, queues the
//! message for the recipient (bounded per device, with an expiry), and answers the sender with a
//! `peer_message_receipt`: `queued`, or `refused` with a typed [`PeerRefusal`]. The recipient's session is sent
//! `peer_message {message_id, from, body, ...}` and answers `peer_message_ack` with `delivered` (it has the message),
//! then `read` (a person saw it) or `heard` (it was played aloud); each one reaches the sender as a receipt. A message
//! nobody took before its expiry ends `expired`. The receipt words are: queued, delivered, heard/read,
//! expired.
//!
//! Privacy: a body's words are the people's own. `Debug` never prints them, and the gateway's traces carry ids,
//! labels, counts and closed words only.
//!
//! a body is a typed line or a short voice note: 16-bit mono PCM, base64 in the frame, at most
//! [`PEER_VOICE_MAX_MS`] long and [`PEER_VOICE_MAX_BYTES`] of audio. A voice note's bytes reach only the recipient:
//! `Debug` and every trace say its duration and byte count.
//!
//! Additive within protocol 5 behind the hello feature [`PEER_MESSAGES_FEATURE`].

use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The hello feature both sides name.
pub const PEER_MESSAGES_FEATURE: &str = "peer_messages";
/// The most characters a text body may carry.
pub const PEER_TEXT_MAX_CHARS: usize = 500;
/// A client's own id for a message: 1 to 64 of `[A-Za-z0-9._:-]`.
pub const PEER_CLIENT_ID_MAX: usize = 64;
/// A voice note's longest duration, and the most audio bytes it carries (30 s of 16 kHz mono is 960,000).
pub const PEER_VOICE_MAX_MS: u32 = 30_000;
pub const PEER_VOICE_MAX_BYTES: usize = 1024 * 1024;
/// The sample rates a voice note may have.
pub const PEER_VOICE_RATES: [u32; 3] = [16_000, 24_000, 48_000];
/// How far a voice note's stated duration may be from its byte count (one 100 ms frame).
const PEER_VOICE_SLACK_MS: u64 = 100;

/// What a message carries.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum PeerMessageBody {
    /// A typed line: 1 to [`PEER_TEXT_MAX_CHARS`] characters, no control characters but a newline.
    Text { text: String },
    /// A short recording: little-endian 16-bit mono PCM at `sample_rate_hz`, standard base64 (`audio_b64`),
    /// `duration_ms` long, inside [`PEER_VOICE_MAX_MS`] and [`PEER_VOICE_MAX_BYTES`].
    VoiceNote {
        audio_b64: String,
        sample_rate_hz: u32,
        duration_ms: u32,
    },
}

/// The bytes standard base64 `text` decodes to, without decoding it; `None` for anything that is not padded standard
/// base64.
fn base64_len(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let pad = bytes.iter().rev().take_while(|b| **b == b'=').count();
    let body = &bytes[..bytes.len() - pad];
    if pad > 2
        || !body
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
    {
        return None;
    }
    Some(bytes.len() / 4 * 3 - pad)
}

impl fmt::Debug for PeerMessageBody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text { text } => write!(f, "Text({} chars)", text.chars().count()),
            Self::VoiceNote { duration_ms, .. } => write!(
                f,
                "VoiceNote({duration_ms} ms, {} bytes)",
                self.audio_bytes()
            ),
        }
    }
}

impl PeerMessageBody {
    /// Whether the body is inside its kind's bounds.
    pub fn valid(&self) -> bool {
        match self {
            Self::Text { text } => {
                let chars = text.chars().count();
                chars <= PEER_TEXT_MAX_CHARS
                    && !text.trim().is_empty()
                    && !text.chars().any(|c| c.is_control() && c != '\n')
            }
            Self::VoiceNote {
                audio_b64,
                sample_rate_hz,
                duration_ms,
            } => {
                const MAX_B64_LEN: usize = PEER_VOICE_MAX_BYTES.div_ceil(3) * 4;
                if !PEER_VOICE_RATES.contains(sample_rate_hz)
                    || *duration_ms == 0
                    || *duration_ms > PEER_VOICE_MAX_MS
                    || audio_b64.is_empty()
                    || audio_b64.len() > MAX_B64_LEN
                {
                    return false;
                }
                let Some(bytes) = base64_len(audio_b64) else {
                    return false;
                };
                if bytes == 0 || !bytes.is_multiple_of(2) || bytes > PEER_VOICE_MAX_BYTES {
                    return false;
                }
                // The bytes say how long it is; the stated duration may be off by one frame.
                let spoken_ms =
                    (bytes as u64 / 2).saturating_mul(1000) / u64::from((*sample_rate_hz).max(1));
                spoken_ms.abs_diff(u64::from(*duration_ms)) <= PEER_VOICE_SLACK_MS
            }
        }
    }

    /// The audio bytes a voice note carries (0 for a text body, or a voice note that is not base64).
    pub fn audio_bytes(&self) -> usize {
        match self {
            Self::Text { .. } => 0,
            Self::VoiceNote { audio_b64, .. } => base64_len(audio_b64).unwrap_or(0),
        }
    }

    /// A voice note's stated length; `None` for a text body.
    pub fn duration_ms(&self) -> Option<u32> {
        match self {
            Self::Text { .. } => None,
            Self::VoiceNote { duration_ms, .. } => Some(*duration_ms),
        }
    }

    /// The closed word a trace row names the body by.
    pub fn kind_word(&self) -> &'static str {
        match self {
            Self::Text { .. } => "text",
            Self::VoiceNote { .. } => "voice_note",
        }
    }
}

/// `peer_message_send` (`ClientControl::PeerMessageSend`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct PeerMessageSend {
    /// The sender's own id for this message, echoed on every receipt for it.
    pub client_id: String,
    /// The recipient's paired-row label (`kitchen`, `the phone`).
    pub to: String,
    pub body: PeerMessageBody,
}

/// What a recipient says it did with a message.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PeerAckState {
    /// The client has the message (stored or shown); the gateway stops holding it.
    Delivered,
    /// A person saw it.
    Read,
    /// It was played aloud.
    Heard,
}

/// `peer_message_ack` (`ClientControl::PeerMessageAck`): the recipient's word on one `peer_message`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct PeerMessageAck {
    pub message_id: String,
    pub state: PeerAckState,
}

/// `peer_message` (`ServerEvent::PeerMessage`): one message for this device.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct PeerMessage {
    /// The gateway's id for the message; `peer_message_ack` names it.
    pub message_id: String,
    /// The sender's paired-row label.
    pub from: String,
    pub body: PeerMessageBody,
    /// When the gateway accepted it (its clock).
    #[ts(type = "number")]
    pub sent_at_ms: u64,
    /// How long the gateway keeps it from when this event was sent.
    #[ts(type = "number")]
    pub expires_in_ms: u64,
}

/// A receipt's state: words, plus `refused` for a send the gateway never queued.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PeerReceiptState {
    Queued,
    Delivered,
    Read,
    Heard,
    Expired,
    Refused,
}

/// Why a send was refused.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PeerRefusal {
    /// The sender's hello did not declare `peer_messages`.
    NotDeclared,
    /// The sending device is bound to no label on this gateway.
    Unbound,
    /// No paired device has that label.
    UnknownLabel,
    /// The gateway holds no grant for this pair.
    NotGranted,
    /// A device cannot message itself.
    SelfAddressed,
    /// The body is outside its bounds.
    BadBody,
    /// `client_id` is not 1 to 64 of `[A-Za-z0-9._:-]`.
    BadId,
    /// The recipient's queue is full.
    QueueFull,
    /// A message with this `client_id` is already queued from this device.
    Duplicate,
}

/// `peer_message_receipt` (`ServerEvent::PeerMessageReceipt`): where one sent message is now.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct PeerMessageReceipt {
    /// The sender's own id, from its `peer_message_send` (bounded as there).
    pub client_id: String,
    /// The gateway's id; absent on a refusal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub message_id: Option<String>,
    /// The recipient's label, as the send named it (bounded).
    pub to: String,
    pub state: PeerReceiptState,
    /// Set exactly when `state` is `refused`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub reason: Option<PeerRefusal>,
    #[ts(type = "number")]
    pub at_ms: u64,
}

/// Whether `id` is a client message id: 1 to [`PEER_CLIENT_ID_MAX`] of `[A-Za-z0-9._:-]`.
pub fn peer_client_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= PEER_CLIENT_ID_MAX
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ClientControl, ServerEvent};
    use serde_json::json;

    #[test]
    fn a_send_and_an_ack_read_off_the_wire() {
        let send: ClientControl = serde_json::from_value(json!({
            "type": "peer_message_send", "client_id": "m-1", "to": "kitchen",
            "body": {"kind": "text", "text": "Dinner's ready"}
        }))
        .unwrap();
        let ClientControl::PeerMessageSend(send) = send else {
            panic!("not a send: {send:?}");
        };
        assert_eq!(send.to, "kitchen");
        assert!(send.body.valid());
        let ack: ClientControl = serde_json::from_value(json!({
            "type": "peer_message_ack", "message_id": "pm-1", "state": "read"
        }))
        .unwrap();
        assert_eq!(
            ack,
            ClientControl::PeerMessageAck(PeerMessageAck {
                message_id: "pm-1".to_string(),
                state: PeerAckState::Read,
            })
        );
    }

    #[test]
    fn the_events_write_their_closed_words() {
        let receipt = ServerEvent::PeerMessageReceipt(PeerMessageReceipt {
            client_id: "m-1".to_string(),
            message_id: None,
            to: "garage".to_string(),
            state: PeerReceiptState::Refused,
            reason: Some(PeerRefusal::NotGranted),
            at_ms: 7,
        });
        assert_eq!(
            serde_json::to_value(&receipt).unwrap(),
            json!({"type": "peer_message_receipt", "client_id": "m-1", "to": "garage",
                "state": "refused", "reason": "not_granted", "at_ms": 7})
        );
        let message = ServerEvent::PeerMessage(PeerMessage {
            message_id: "pm-1".to_string(),
            from: "the phone".to_string(),
            body: PeerMessageBody::Text {
                text: "hi".to_string(),
            },
            sent_at_ms: 1,
            expires_in_ms: 2,
        });
        let value = serde_json::to_value(&message).unwrap();
        assert_eq!(value["type"], "peer_message");
        assert_eq!(value["body"], json!({"kind": "text", "text": "hi"}));
    }

    #[test]
    fn debug_never_prints_the_words() {
        let body = PeerMessageBody::Text {
            text: "the alarm code".to_string(),
        };
        assert_eq!(format!("{body:?}"), "Text(14 chars)");
    }

    #[test]
    fn bodies_and_ids_hold_their_bounds() {
        let text = |t: &str| PeerMessageBody::Text {
            text: t.to_string(),
        };
        assert!(text("two\nlines").valid());
        assert!(!text("  ").valid());
        assert!(!text("bell\u{7}").valid());
        assert!(!text(&"x".repeat(PEER_TEXT_MAX_CHARS + 1)).valid());
        assert!(peer_client_id_ok("glyph:42"));
        assert!(!peer_client_id_ok(""));
        assert!(!peer_client_id_ok("a b"));
        assert!(!peer_client_id_ok(&"a".repeat(PEER_CLIENT_ID_MAX + 1)));
    }

    /// `n` bytes of silence as base64 (a generated fixture: never a recorded voice).
    fn silence(n: usize) -> String {
        let mut out = "AAAA".repeat(n / 3);
        match n % 3 {
            1 => out.push_str("AA=="),
            2 => out.push_str("AAA="),
            _ => {}
        }
        out
    }

    fn note(bytes: usize, rate: u32, ms: u32) -> PeerMessageBody {
        PeerMessageBody::VoiceNote {
            audio_b64: silence(bytes),
            sample_rate_hz: rate,
            duration_ms: ms,
        }
    }

    #[test]
    fn a_voice_note_holds_its_caps_and_its_debug_says_only_its_size() {
        // One second of 16 kHz mono, and the longest note at the top rate the byte cap allows.
        assert!(note(32_000, 16_000, 1_000).valid());
        assert!(note(960_000, 16_000, 30_000).valid());
        assert_eq!(note(32_000, 16_000, 1_000).audio_bytes(), 32_000);
        assert_eq!(
            format!("{:?}", note(32_000, 16_000, 1_000)),
            "VoiceNote(1000 ms, 32000 bytes)"
        );
        // Over the duration cap, over the byte cap, a stated length the bytes do not carry, an odd byte, a rate
        // outside the set, nothing at all, and text that is not base64.
        assert!(!note(992_000, 16_000, 31_000).valid());
        assert!(!note(PEER_VOICE_MAX_BYTES + 2, 48_000, 10_923).valid());
        assert!(!note(32_000, 16_000, 2_000).valid());
        assert!(!note(32_001, 16_000, 1_000).valid());
        assert!(!note(44_100, 22_050, 1_000).valid());
        assert!(!note(0, 16_000, 1).valid());
        let not_b64 = PeerMessageBody::VoiceNote {
            audio_b64: "not base64!".into(),
            sample_rate_hz: 16_000,
            duration_ms: 1,
        };
        assert!(!not_b64.valid());
        let wire = serde_json::to_value(note(4, 16_000, 0)).unwrap();
        assert_eq!(wire["kind"], "voice_note");
        assert_eq!(wire["sample_rate_hz"], 16_000);
    }
}
