//! The camera frames answer's own types (moved from lib.rs, with the two it adds): each row's
//! last `pi_what_changed` answer, the snapshot, the camera event a snapshot was fetched for, one part of a
//! frame's JPEG for an Admin on another Mac and what a forced read's snapshot press did.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The last `pi_what_changed` answer for one camera, from the
/// brain tool's receipt: whether the camera's two newest finished events
/// differ, the model's one sentence (at most 80 characters; "Nothing has
/// changed." when `changed` is false), its confidence in percent and when the
/// question was answered. Absent until the brain has asked about the camera.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminCameraChange {
    pub changed: bool,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub confidence_pct: Option<u8>,
    pub at_ms: crate::AdminDecimalU64,
}

/// Every mapped camera's latest frame as the last adapter run
/// left it. `refreshed_at_ms` = 0 until the first run.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminCameraFramesSnapshot {
    pub protocol_version: u32,
    pub observed_at_ms: crate::AdminDecimalU64,
    pub enabled: bool,
    pub refreshed_at_ms: crate::AdminDecimalU64,
    pub frames: Vec<crate::AdminCameraFrame>,
    /// The newest camera event these frames were fetched for; absent before the first one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub last_event: Option<AdminCameraEvent>,
    /// What this answer's own refresh did (a forced read only), so the picture that was pressed
    /// can say it. Absent from a poll, a watch and an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub refresh: Option<AdminCameraRefresh>,
    /// The refresh presses that ended after the watch's `after_refresh_ms`, oldest first, each camera's own
    /// (a press whose read answered `waiting` ends here: `fresh`, `stale` or `failed`). At most 16.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ended: Vec<AdminCameraRefresh>,
    /// The one camera's frame at full size, when the request named `large` (its `file` is
    /// `<subject>-large.jpg`, or `error` says why there is none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub large: Option<crate::AdminCameraFrame>,
    /// Camera numbers shared by more than one camera across Frigate and Ring; empty when unique.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub duplicate_numbers: Vec<u32>,
}

/// What
/// a forced read's snapshot press did. `outcome` is a closed word:
///
/// - `fresh`: every pressed camera sent a new snapshot, and these frames carry it;
/// - `waiting`: the cameras were pressed and the press has not ended yet (Ring fetches a snapshot from its cloud);
///   a watch's answer carries how it ended (`fresh`, `stale` or `failed`), so a wait never ends unsaid;
/// - `stale`: the press ended and the cameras in `stale` have no new snapshot (the others do): they sent nothing,
///   sent again the picture they had already sent, or (a press for every camera) sent one that could not be read;
/// - `failed`: the press did not run or its broker refused, or (`picture_unreadable`) the one camera pressed sent
///   a snapshot the frames run could not read (`error` says why);
/// - `live`: nothing was pressed (a camera that is read live needs no press);
/// - `busy`: this read pressed nothing and read nothing, because another refresh was running or had run inside
///   the last second.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminCameraRefresh {
    /// The one camera the refresh named; absent for "refresh now" (every camera).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub subject: Option<String>,
    pub outcome: String,
    /// How many snapshot buttons were pressed.
    #[serde(default)]
    pub pressed: u32,
    /// The pressed cameras that have no new snapshot now the press has ended (`outcome` is `stale`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stale: Vec<String>,
    /// Why, when `outcome` is `failed`: the adapter's closed word or what the run did. On one camera's `stale` press,
    /// why it sent nothing when the gateway knows (`battery_low <percent>`: ring-mqtt reported it nearly empty)
    /// absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub error: Option<String>,
    /// When a late press's end was published (the cursor a watch names next); absent on a forced read's own answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub at_ms: Option<crate::AdminDecimalU64>,
}

/// The camera event a frames answer was fetched for: which camera, and when the event reached the
/// gateway. The Admin's watch (`GetCameraFrames {after_event_ms, wait_ms}`) waits for a newer one.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminCameraEvent {
    /// The camera's subject (`camera-1`), as its frame row names it.
    pub subject: String,
    pub at_ms: crate::AdminDecimalU64,
}

/// One part of a frame file's JPEG (base64), for an Admin that cannot read the gateway's
/// `frames/` directory (one on another Mac, through the relay). A 240-row thumbnail is one part.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminCameraFrameBytes {
    pub file: String,
    pub part: u32,
    pub parts: u32,
    pub jpeg_b64: String,
}
