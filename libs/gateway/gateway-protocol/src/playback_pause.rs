//! A dictation hold pressed while a reply line is sounding PAUSES that line
//! on the client and RESUMES it at the release, at the same point. The gateway decides (it knows the hold and whether
//! a line is audible) and says so with one `playback_pause` server event per edge; the client's player suspends its
//! output clock, so what was scheduled keeps its place and nothing is cut, dropped or synthesized again.
//!
//! Negotiated both ways in the hello: the gateway offers [`PLAYBACK_PAUSE_FEATURE`] (it sends the event) and pauses
//! only for a client that declared it too (its player honours it). Any other client keeps the older contract: a line
//! already sounding plays on under the hold.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The hello feature both sides name for `playback_pause`.
pub const PLAYBACK_PAUSE_FEATURE: &str = "playback_pause";

/// Which edge a `playback_pause` event carries. Closed.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PlaybackPauseState {
    /// Suspend the output where it is: scheduled audio waits, nothing is stopped.
    Paused,
    /// Carry on from the same point.
    Resumed,
}
