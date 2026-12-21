//! Laughter as a typed event. When the room laughs shortly after a reply, the gateway tells a
//! frontend that asked for it (the hello feature `laughter`) so a skin can react in kind: the Glyph's orb plays a
//! delight beat. It is an event, never a mood: no score, no class, no transcript and no audio ride it, and nothing says
//! how the person feels.
//!
//! Additive within protocol 5: a client that does not know the type ignores it.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The `laughter` server event's body (`ServerEvent::Laughter`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct LaughterEvent {
    /// The laugh came shortly after one of fox's replies finished playing (the only source sent today; `false` is kept
    /// for laughter inside the operator's own utterance, a later source).
    pub after_reply: bool,
    /// How long after the reply's end the laugh was heard, in ms (the sidecar window's close; 0 when `after_reply` is
    /// false).
    pub since_reply_ms: u32,
}
