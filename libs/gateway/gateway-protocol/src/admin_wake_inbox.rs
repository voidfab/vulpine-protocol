//! The Admin's Wake inbox card. The puck bridge keeps one sidecar (and the first seconds of audio
//! when the wake streamed) per on-device wake; the card lists them newest first, plays one, and takes the owner's
//! label: `real` or `false` (a false wake: his dog's name, a burp). Per hour for the last 24 hours and a histogram of
//! the sliding-average score split by label (the read a wake cutoff is set from). Owner-local.
//!
//! Privacy: the clips stay on the gateway host in the bridge's owner-only folder; the gateway never opens it but asks the
//! bridge's control socket. `Play` hands one clip's WAV to the owner's own Admin in parts, played in memory. Everything else is
//! ids, times, scores, actions, rooms and labels. No words, no paths.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// What the card asks. `List` and `Label` answer with the card (`WakeInbox`); `Play` with one part of a clip's audio
/// (`WakeClipAudio`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "op", rename_all = "snake_case")]
#[ts(export)]
pub enum AdminWakeInboxOp {
    List,
    /// Label a wake `real` or `false`; no label clears it.
    Label {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        label: Option<String>,
    },
    /// One part (0-based) of a wake's WAV.
    Play {
        id: String,
        part: u32,
    },
}

/// One puck wake.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminWake {
    /// The bridge's wake id (lowercase letters and digits).
    pub id: String,
    pub at_ms: AdminDecimalU64,
    /// The puck's room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub room: Option<String>,
    /// The wake word that fired (`Fox Nine`, `Stop`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub wake: Option<String>,
    /// Micro_wake_word's sliding-average probability (what its cutoff is set on); absent for a request-only wake.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::shortest_f32::option::serialize"
    )]
    #[ts(optional)]
    pub avg: Option<f32>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::shortest_f32::option::serialize"
    )]
    #[ts(optional)]
    pub max: Option<f32>,
    /// `run`, `queued_busy`, `ignored_stop`, `stop_word` or `no_request`.
    pub action: String,
    /// Why the bridge did what it did, in a few words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub why: Option<String>,
    /// How the run ended (`played`, `processing_timeout`, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub outcome: Option<String>,
    /// The kept audio's length; absent: no audio (the wake streamed none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub clip_ms: Option<u32>,
    /// `real` or `false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub label: Option<String>,
    /// `hand`, `admin`, `false_fire_voice` or `false_fire_admin`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub label_how: Option<String>,
}

/// One hour of the last 24.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminWakeHour {
    /// The hour's start.
    pub hour_ms: AdminDecimalU64,
    pub total: u32,
    pub real: u32,
    pub false_wakes: u32,
}

/// One bin of the sliding-average score histogram, `[lo, hi)` (the last bin holds 1.0).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminWakeScoreBin {
    #[serde(serialize_with = "crate::shortest_f32::serialize")]
    pub lo: f32,
    #[serde(serialize_with = "crate::shortest_f32::serialize")]
    pub hi: f32,
    pub real: u32,
    pub false_wakes: u32,
    pub unlabeled: u32,
}

/// The Wake inbox card.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminWakeInbox {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// Puck bridges that answered (0: none running, or none keeps clips).
    pub bridges: u32,
    /// Their rooms.
    pub rooms: Vec<String>,
    /// Newest first (at most 150).
    pub wakes: Vec<AdminWake>,
    /// Wakes the bridges keep.
    pub wakes_total: u32,
    /// Labels over the wakes read.
    pub real: u32,
    pub false_wakes: u32,
    pub unlabeled: u32,
    /// The last 24 hours, oldest first.
    pub hours: Vec<AdminWakeHour>,
    /// Wakes with a score, binned (scores under the first bin's `lo` land in the first bin).
    pub score_bins: Vec<AdminWakeScoreBin>,
    /// What the last op did, or why nothing was read, in a few words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub note: Option<String>,
}

/// One part of a wake's WAV (16 kHz mono 16-bit), base64.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminWakeClipAudio {
    pub id: String,
    pub part: u32,
    pub parts: u32,
    pub wav_b64: String,
}
