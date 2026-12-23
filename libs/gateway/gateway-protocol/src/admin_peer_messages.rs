//! The operator's book for client-to-client messages, on the Admin socket.
//!
//! The gateway's post routes a `peer_message_send` only between two devices it bound to labels and whose pair it
//! granted. This is the operator's door onto those two books: `List` shows them and the devices seated now, `Bind`
//! names a device by a label, `Grant` lets two labels message each other, `Unbind` and `Revoke` undo either. Owner-local
//! only: a client never binds or grants itself. Each answers with the book ([`AdminPeerBook`]).
//!
//! A device is named by its short id (the first [`PEER_DEVICE_CHARS`] hex digits of its owner id), never the owner id
//! whole. A seat's `room` is what the device's hello declared: a hint for the operator, never read as a binding.
//! Labels, closed words and counts only: never a message's words, but in the one answer that carries them to vulpine.
//!
//! vulpine itself is a device on the post, bound by the gateway to the label `gateway` (never
//! `fox9`: a recipient reading the sender aloud would wake the puck). The brain's tools send a line as vulpine (`Send`, on the person's request) and read what was sent to vulpine
//! (`Inbox`, only when the person asks: the gateway never hands vulpine's messages to a turn by itself). The operator
//! grants vulpine's pairs like any other.

use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{reach_label, AdminDecimalU64};

/// How many leading characters of an owner id name a device in the book.
pub const PEER_DEVICE_CHARS: usize = 8;
/// The most rows of each kind the book lists (the post keeps at most 64 bindings and 64 grants).
pub const PEER_BOOK_MAX: usize = 64;
/// The outcome words an answer may carry.
pub const PEER_BOOK_OUTCOMES: [&str; 8] = [
    "listed", "bound", "unbound", "granted", "revoked", "sent", "read", "refused",
];
/// The label the gateway binds vulpine itself to, and the device word its rows name it by.
pub const PEER_GATEWAY_LABEL: &str = "gateway";
pub const PEER_GATEWAY_DEVICE: &str = "gateway";
/// The most inbox messages one `Inbox` answer carries (the post holds at most 32 for a device).
pub const PEER_INBOX_MAX: usize = 32;
/// The refusal words: `bad_label` (not a fleet label), `no_device` (no seated device matches), `ambiguous` (more than
/// one does: name it), `same_label` (a pair of one label), `book_full`, `not_found` (nothing to undo),
/// `not_available` (this gateway runs no post), `owner_local_required`, `not_kept` (done, but the book file could not
/// be written: it is lost on restart); and a `Send`'s refusals, the post's own words (`unbound`, `unknown_label`,
/// `not_granted`, `self_addressed`, `queue_full`, `bad_body`).
pub const PEER_BOOK_REASONS: [&str; 15] = [
    "bad_label",
    "no_device",
    "ambiguous",
    "same_label",
    "book_full",
    "not_found",
    "not_available",
    "owner_local_required",
    "not_kept",
    "unbound",
    "unknown_label",
    "not_granted",
    "self_addressed",
    "queue_full",
    "bad_body",
];

/// What the operator asks.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "op", rename_all = "snake_case")]
#[ts(export)]
pub enum AdminPeerMessagesOp {
    List,
    /// Bind `label` to a seated device: the one whose short id starts with `device`, or, with no `device`, the one
    /// seated device whose hello declared `label` as its room. A label moves when bound again; a device has one label.
    Bind {
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        device: Option<String>,
    },
    /// Drop `label`'s binding; what is queued for it waits for its expiry.
    Unbind {
        label: String,
    },
    /// Let the devices bound to `a` and `b` message each other (either way).
    Grant {
        a: String,
        b: String,
    },
    /// End the pair's grant; a later send between them is refused `not_granted`.
    Revoke {
        a: String,
        b: String,
    },
    /// Vulpine sends a typed line or short voice note to the device bound to `to`, as the gateway.
    /// Exactly one of `text` or `voice` must be set.
    Send {
        to: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        voice: Option<AdminPeerVoice>,
    },
    /// The messages waiting for vulpine, taken now and acked `heard` (the brain's read tool, when asked).
    Inbox,
}

/// A short voice note sent as the gateway over the Admin socket (the caps:
/// little-endian 16-bit mono PCM at 16/24/48 kHz, standard base64, <= 30 s, <= 1 MiB).
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPeerVoice {
    pub audio_b64: String,
    pub sample_rate_hz: u32,
    pub duration_ms: u32,
}

impl AdminPeerVoice {
    pub fn into_body(self) -> crate::PeerMessageBody {
        crate::PeerMessageBody::VoiceNote {
            audio_b64: self.audio_b64,
            sample_rate_hz: self.sample_rate_hz,
            duration_ms: self.duration_ms,
        }
    }

    pub fn to_body(&self) -> crate::PeerMessageBody {
        crate::PeerMessageBody::VoiceNote {
            audio_b64: self.audio_b64.clone(),
            sample_rate_hz: self.sample_rate_hz,
            duration_ms: self.duration_ms,
        }
    }
}

impl fmt::Debug for AdminPeerVoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "AdminPeerVoice({} ms, {} Hz, {} bytes)",
            self.duration_ms,
            self.sample_rate_hz,
            self.to_body().audio_bytes()
        )
    }
}

/// One message sent to vulpine, in the `Inbox` answer only.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPeerInboxMessage {
    pub message_id: String,
    /// The sender's label.
    pub from: String,
    /// The line, as the sender typed it (at most 500 characters).
    pub message: String,
    pub sent_at_ms: AdminDecimalU64,
}

/// One binding: a label and the device it names.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPeerBinding {
    pub label: String,
    pub device: String,
    /// A live session of the device declared `peer_messages`.
    pub seated: bool,
    /// Messages held for it that it has not acked `delivered`.
    pub queued: u32,
}

/// One grant: two labels that may message each other.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPeerGrant {
    pub a: String,
    pub b: String,
}

/// One device seated now, bound or not.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPeerSeat {
    pub device: String,
    /// The room its hello declared (a hint only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub room: Option<String>,
    /// The label it is bound to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub label: Option<String>,
}

/// The book, and what the op did.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPeerBook {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// One of [`PEER_BOOK_OUTCOMES`].
    pub outcome: String,
    /// One of [`PEER_BOOK_REASONS`], with `refused` (and `not_kept` with a done outcome).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    /// The book is kept in a file across a gateway restart.
    pub kept: bool,
    pub bindings: Vec<AdminPeerBinding>,
    pub grants: Vec<AdminPeerGrant>,
    pub seats: Vec<AdminPeerSeat>,
    /// The id of the message a `Send` queued.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub message_id: Option<String>,
    /// The messages an `Inbox` took for vulpine, oldest first; empty in every other answer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<AdminPeerInboxMessage>>", optional)]
    pub inbox: Vec<AdminPeerInboxMessage>,
}

fn label_ok(label: &str) -> bool {
    reach_label(label).is_some_and(|shaped| shaped == label)
}

/// A device's short id as the book names it: lowercase hex and `-`, 1 to [`PEER_DEVICE_CHARS`] characters.
pub fn peer_device_ok(device: &str) -> bool {
    if device == PEER_GATEWAY_DEVICE {
        return true;
    }
    !device.is_empty()
        && device.len() <= PEER_DEVICE_CHARS
        && device
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, 'a'..='f' | '-'))
}

/// The op's own bounds (the gateway refuses anything else `bad_label`).
pub fn validate_peer_messages_op(op: &AdminPeerMessagesOp) -> Result<(), String> {
    match op {
        AdminPeerMessagesOp::List | AdminPeerMessagesOp::Inbox => Ok(()),
        AdminPeerMessagesOp::Send { to, text, voice } => {
            if !label_ok(to) {
                return Err("to".into());
            }
            match (text, voice) {
                (Some(text), None) => {
                    let body = crate::PeerMessageBody::Text { text: text.clone() };
                    if !body.valid() {
                        return Err("text".into());
                    }
                    Ok(())
                }
                (None, Some(voice)) => {
                    if !voice.to_body().valid() {
                        return Err("voice".into());
                    }
                    Ok(())
                }
                (Some(_), Some(_)) | (None, None) => Err("body".into()),
            }
        }
        AdminPeerMessagesOp::Bind { label, device } => {
            if !label_ok(label) {
                return Err("label".into());
            }
            match device {
                Some(device) if !peer_device_ok(device) => Err("device".into()),
                _ => Ok(()),
            }
        }
        AdminPeerMessagesOp::Unbind { label } if label_ok(label) => Ok(()),
        AdminPeerMessagesOp::Unbind { .. } => Err("label".into()),
        AdminPeerMessagesOp::Grant { a, b } | AdminPeerMessagesOp::Revoke { a, b } => {
            if !label_ok(a) {
                return Err("a".into());
            }
            if !label_ok(b) {
                return Err("b".into());
            }
            Ok(())
        }
    }
}

/// The book's bounds: this protocol, a time, closed words, fleet labels, short ids and the row caps. `Err` names the first field out.
pub fn validate_peer_book(book: &AdminPeerBook) -> Result<(), String> {
    if book.protocol_version != crate::ADMIN_PROTOCOL_VERSION || book.observed_at_ms.get() == 0 {
        return Err("protocol_version".into());
    }
    if !PEER_BOOK_OUTCOMES.contains(&book.outcome.as_str()) {
        return Err("outcome".into());
    }
    if book
        .reason
        .as_deref()
        .is_some_and(|reason| !PEER_BOOK_REASONS.contains(&reason))
    {
        return Err("reason".into());
    }
    if book.bindings.len() > PEER_BOOK_MAX
        || book.grants.len() > PEER_BOOK_MAX
        || book.seats.len() > PEER_BOOK_MAX
    {
        return Err("rows".into());
    }
    for row in &book.bindings {
        if !label_ok(&row.label) || !peer_device_ok(&row.device) {
            return Err("bindings".into());
        }
    }
    if book
        .grants
        .iter()
        .any(|grant| !label_ok(&grant.a) || !label_ok(&grant.b))
    {
        return Err("grants".into());
    }
    if book
        .message_id
        .as_deref()
        .is_some_and(|id| !crate::peer_client_id_ok(id))
    {
        return Err("message_id".into());
    }
    if book.inbox.len() > PEER_INBOX_MAX {
        return Err("inbox".into());
    }
    for message in &book.inbox {
        let body = crate::PeerMessageBody::Text {
            text: message.message.clone(),
        };
        if !crate::peer_client_id_ok(&message.message_id)
            || !label_ok(&message.from)
            || !body.valid()
        {
            return Err("inbox".into());
        }
    }
    for seat in &book.seats {
        let room_ok = seat.room.as_deref().is_none_or(label_ok);
        let label_ok = seat.label.as_deref().is_none_or(label_ok);
        if !peer_device_ok(&seat.device) || !room_ok || !label_ok {
            return Err("seats".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book() -> AdminPeerBook {
        AdminPeerBook {
            protocol_version: crate::ADMIN_PROTOCOL_VERSION,
            observed_at_ms: 1.into(),
            outcome: "granted".into(),
            reason: None,
            kept: true,
            bindings: vec![AdminPeerBinding {
                label: "kitchen".into(),
                device: "3f2a9c1e".into(),
                seated: true,
                queued: 0,
            }],
            grants: vec![AdminPeerGrant {
                a: "kitchen".into(),
                b: "the phone".into(),
            }],
            seats: vec![AdminPeerSeat {
                device: "3f2a9c1e".into(),
                room: Some("kitchen".into()),
                label: Some("kitchen".into()),
            }],
            message_id: None,
            inbox: Vec::new(),
        }
    }

    #[test]
    fn the_book_round_trips_and_holds_its_bounds() {
        let book = book();
        assert_eq!(validate_peer_book(&book), Ok(()));
        let wire = serde_json::to_value(&book).unwrap();
        assert_eq!(wire["grants"][0]["b"], "the phone");
        let back: AdminPeerBook = serde_json::from_value(wire).unwrap();
        assert_eq!(back, book);

        let mut owner_whole = book.clone();
        owner_whole.bindings[0].device = "3f2a9c1e-0000-4000-8000-000000000000".into();
        assert_eq!(validate_peer_book(&owner_whole), Err("bindings".into()));
        let mut odd = book.clone();
        odd.reason = Some("because".into());
        assert_eq!(validate_peer_book(&odd), Err("reason".into()));
        let mut address = book;
        address.seats[0].room = Some("10.20.0.2".into());
        assert_eq!(validate_peer_book(&address), Err("seats".into()));
    }

    #[test]
    fn an_op_names_fleet_labels_and_a_short_device_only() {
        let bind: AdminPeerMessagesOp =
            serde_json::from_value(serde_json::json!({"op": "bind", "label": "kitchen"})).unwrap();
        assert_eq!(validate_peer_messages_op(&bind), Ok(()));
        for (op, at) in [
            (
                AdminPeerMessagesOp::Bind {
                    label: "kitchen".into(),
                    device: Some("not-hex!".into()),
                },
                "device",
            ),
            (
                AdminPeerMessagesOp::Grant {
                    a: "kitchen".into(),
                    b: "host:22".into(),
                },
                "b",
            ),
            (
                AdminPeerMessagesOp::Unbind {
                    label: " padded".into(),
                },
                "label",
            ),
        ] {
            assert_eq!(validate_peer_messages_op(&op), Err(at.to_string()));
        }
    }

    #[test]
    fn send_accepts_text_or_voice_only_and_checks_voice_caps() {
        let silence_1s = "AAAA".repeat(32_000 / 3) + "AAA=";
        let text_op: AdminPeerMessagesOp = serde_json::from_value(serde_json::json!({
            "op": "send",
            "to": "kitchen",
            "text": "Dinner's ready"
        }))
        .unwrap();
        assert_eq!(validate_peer_messages_op(&text_op), Ok(()));
        let text_wire = serde_json::to_value(&text_op).unwrap();
        assert!(text_wire.get("voice").is_none());
        assert_eq!(
            serde_json::from_value::<AdminPeerMessagesOp>(text_wire).unwrap(),
            text_op
        );

        let voice = AdminPeerVoice {
            audio_b64: silence_1s.clone(),
            sample_rate_hz: 16_000,
            duration_ms: 1_000,
        };
        assert!(!format!("{voice:?}").contains("AAAA"));
        let voice_op: AdminPeerMessagesOp = serde_json::from_value(serde_json::json!({
            "op": "send",
            "to": "the phone",
            "voice": {
                "audio_b64": silence_1s,
                "sample_rate_hz": 16_000,
                "duration_ms": 1_000
            }
        }))
        .unwrap();
        assert_eq!(validate_peer_messages_op(&voice_op), Ok(()));
        let voice_wire = serde_json::to_value(&voice_op).unwrap();
        assert!(voice_wire.get("text").is_none());
        assert_eq!(
            serde_json::from_value::<AdminPeerMessagesOp>(voice_wire).unwrap(),
            voice_op
        );

        let oversized_b64 = "AAAA".repeat(crate::PEER_VOICE_MAX_BYTES.div_ceil(3));
        for (op, at) in [
            (
                AdminPeerMessagesOp::Send {
                    to: "kitchen".into(),
                    text: None,
                    voice: None,
                },
                "body",
            ),
            (
                AdminPeerMessagesOp::Send {
                    to: "kitchen".into(),
                    text: Some("hi".into()),
                    voice: Some(voice.clone()),
                },
                "body",
            ),
            (
                AdminPeerMessagesOp::Send {
                    to: "kitchen".into(),
                    text: None,
                    voice: Some(AdminPeerVoice {
                        sample_rate_hz: 22_050,
                        ..voice.clone()
                    }),
                },
                "voice",
            ),
            (
                AdminPeerMessagesOp::Send {
                    to: "kitchen".into(),
                    text: None,
                    voice: Some(AdminPeerVoice {
                        audio_b64: "not-base64!".into(),
                        ..voice.clone()
                    }),
                },
                "voice",
            ),
            (
                AdminPeerMessagesOp::Send {
                    to: "kitchen".into(),
                    text: None,
                    voice: Some(AdminPeerVoice {
                        audio_b64: oversized_b64,
                        sample_rate_hz: 48_000,
                        duration_ms: 10_923,
                    }),
                },
                "voice",
            ),
        ] {
            assert_eq!(validate_peer_messages_op(&op), Err(at.to_string()));
        }
    }
}
