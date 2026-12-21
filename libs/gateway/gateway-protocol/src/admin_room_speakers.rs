//! The Admin's room-speaker projection: the routed speaks the gateway saw settle and, since
//! the ambience plays roomctl reports — what plays in which room and until when. Moved out of lib.rs
//! whole (the generated TypeScript is unchanged but for the two new fields).: the configured rooms
//! themselves, each with its last outcome, so the section lists the speakers before anything has played.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// One routed room speak as the gateway saw it settle.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminRoomSpeak {
    pub at_ms: AdminDecimalU64,
    pub room: String,
    pub driver: Option<String>,
    pub ok: bool,
    pub ack_source: Option<String>,
    pub ack_ms: Option<AdminDecimalU64>,
    pub audible_ms_estimate: Option<AdminDecimalU64>,
    pub render_ms: Option<AdminDecimalU64>,
    pub error: Option<String>,
    /// The owner segment of the one-time URL (session id today).
    pub owner: String,
}

/// One ambience play (`roomctl ambience status`): a sound in a room for a while, its timer and fade.
/// Room names, sound names and times only: never the player's entity or address.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminAmbiencePlay {
    pub room: String,
    /// The sound's name (`rain`, `waves`, `brown-noise`, ...).
    pub sound: String,
    /// `starting | playing | stopping` (running) or `stopped | finished | failed | interrupted | lost`.
    pub state: String,
    /// The player the room's ambience drives: `ha` or `upnp` (a Sonos plays ambience over UPnP).
    pub driver: String,
    /// The play's length as asked, seconds.
    pub duration_s: u32,
    /// The fade-out over the play's last seconds.
    pub fade_s: u32,
    /// The ambience volume (0..100); the player's own volume is put back at the end.
    pub volume: u8,
    pub created_at_ms: AdminDecimalU64,
    /// The player's first fetch of the stream.
    pub started_at_ms: Option<AdminDecimalU64>,
    /// When the sound will have faded away (it moves when the player paused).
    pub ends_at_ms: Option<AdminDecimalU64>,
    pub settled_at_ms: Option<AdminDecimalU64>,
    /// `asked` (a stop) or `replaced` (another sound started in the room).
    pub stop_reason: Option<String>,
    /// The player was on someone else's content at the end, so it was left alone.
    pub handed_over: bool,
    pub error: Option<String>,
}

/// One room roomctl can reach (`roomctl list`), and how its last speak went. Room names, drivers and
/// outcomes only: never a host, a port or an entity.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminRoomSpeaker {
    pub room: String,
    /// `sonos_clip`, `upnp`, `ha`, `alexa` or `cli` (None: roomctl's list did not name one).
    pub driver: Option<String>,
    /// Why roomctl refuses the room (`group`, `excluded`); a refused room is listed, never spoken to.
    pub refused: Option<String>,
    /// The room's last speak (`recent`, seeded from roomctl's receipts at start): whether it played and when.
    pub last_ok: Option<bool>,
    pub last_at_ms: Option<AdminDecimalU64>,
    /// The last speak's error when it failed, in roomctl's words (else its typed reason, `tts_render_empty`).
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminRoomSpeakersSnapshot {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    pub enabled: bool,
    pub recent: Vec<AdminRoomSpeak>,
    /// The running ambience plays, then the recent settled ones (newest first).
    #[serde(default)]
    pub ambience: Vec<AdminAmbiencePlay>,
    /// When `roomctl ambience status` last answered (None: not yet, or every read failed).
    #[serde(default)]
    pub ambience_read_at_ms: Option<AdminDecimalU64>,
    /// The configured rooms in roomctl's order (an older gateway sends none).
    #[serde(default)]
    pub rooms: Vec<AdminRoomSpeaker>,
}
