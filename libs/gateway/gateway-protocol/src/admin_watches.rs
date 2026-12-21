//! (H1 of): the Admin's view of the gateway's watches
//! ("tell me when X"). The brain sets a watch with `brain_watch_set`; the gateway keeps it on its own disk and speaks
//! its line through the announcement governor when the condition happens. The Admin lists the open watches
//! (`AdminRequest::GetWatches`) and cancels one (`AdminRequest::CancelWatch`), both owner-local.
//!
//! A watch's line is the operator's own words; the gateway withholds it from this projection when it reads like a
//! secret (the Admin sanitizer's rule), so `line` may be `(words withheld)`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// One watch as the Admin shows it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminWatchRow {
    /// `watch-<n>`: the handle `CancelWatch` takes.
    pub id: String,
    /// `presence | agent | ci | camera`.
    pub kind: String,
    /// The condition in words ("you arrive home", "the build agent is done").
    pub condition: String,
    /// What the gateway says when it fires.
    pub line: String,
    /// `open | fired | cancelled | expired`.
    pub state: String,
    /// How many times it may fire, and how many it has.
    pub times: u32,
    pub fires: u32,
    /// An agent or CI watch has seen its subject running (it fires on the next terminal state).
    pub armed: bool,
    pub created_at_ms: AdminDecimalU64,
    pub expires_at_ms: AdminDecimalU64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_fired_at_ms: Option<AdminDecimalU64>,
    /// The local time-of-day window it may fire in (`22:00-06:00`); absent: any time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub window: Option<String>,
}

/// The gateway's watches: the open ones and the recently settled ones.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminWatchesSnapshot {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// `[brain] watches`.
    pub enabled: bool,
    /// The most watches open at once.
    pub max_open: u32,
    /// The store could not be read (nothing fires or is written until it is fixed).
    pub unreadable: bool,
    /// Open watches, oldest first.
    pub open: Vec<AdminWatchRow>,
    /// Fired, cancelled and expired watches of the last day, newest first.
    pub recent: Vec<AdminWatchRow>,
}
