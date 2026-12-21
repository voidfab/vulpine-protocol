//! The Performance read's per-turn stage record (the Admin's tracks card) and its
//! hourly turn counts over seven days (the traffic card).
//!
//! Privacy: counts and milliseconds only, plus the turn id that keys a record. Never a word, a session, a device, a
//! tool's name or a person.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

#[cfg(feature = "reply-paint")]
#[path = "reply_paint.rs"]
mod reply_paint;
#[path = "reply_timing.rs"]
mod reply_timing;
pub use reply_timing::ReplyTiming;

/// The stage records the read keeps, newest last.
pub const ADMIN_TURN_STAGE_RECORDS: usize = 8;
/// The hours the traffic read covers (seven days of 24).
pub const ADMIN_TURN_HOURS: usize = 7 * 24;
/// The closed stage words, in the order a turn passes them.
pub const ADMIN_TURN_STAGES: [&str; 5] =
    ["commit", "brain", "tts_request", "tts_audio", "playback"];

/// One accepted turn's stages, from the STT final it committed on to the frontend's playback start.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminTurnStages {
    /// The turn's id (the one the session's trace rows carry).
    pub turn_id: String,
    /// When the gateway saw the STT final the turn committed on (Unix ms); every stage's times count from it.
    pub final_at_ms: AdminDecimalU64,
    /// One span per stage, in [`ADMIN_TURN_STAGES`] order.
    pub stages: Vec<AdminTurnStageSpan>,
}

/// One stage's span, in ms after the turn's STT final.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminTurnStageSpan {
    /// `commit` (the STT final to the commit), `brain` (the commit to the brain's first text), `tts_request` (the
    /// first text to the first TTS request), `tts_audio` (the request to its first audio), `playback` (the first audio
    /// to the frontend's playback start).
    pub stage: String,
    pub start_ms: u32,
    pub end_ms: u32,
}

/// Accepted turns per hour over the last seven days.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminTurnHours {
    /// The start of the newest hour (Unix ms, a whole UTC hour): the hour `turns` ends with.
    pub last_hour_ms: AdminDecimalU64,
    /// [`ADMIN_TURN_HOURS`] counts, oldest first, one per hour.
    pub turns: Vec<u32>,
}
