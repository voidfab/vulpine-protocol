//! The Admin's Turn budget row. Each turn leg's p50/p90 over its last samples against the
//! millisecond budget `docs/contracts/turn-budget.v1.toml` sets, over-budget legs first.
//!
//! Privacy: leg names, counts and milliseconds only; never a word, a turn id, a session or a tool's name.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The row: the budget table's version and one entry per leg, over-budget legs first.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminTurnBudget {
    /// The table's `as_of` day (`docs/contracts/turn-budget.v1.toml`).
    pub as_of: String,
    /// The samples each leg keeps (the newest win).
    pub window_turns: u32,
    pub legs: Vec<AdminTurnBudgetLeg>,
}

/// One leg against its budget.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminTurnBudgetLeg {
    /// The leg's closed name (`speech_end_to_commit`, `commit_to_first_text`, `first_text_to_first_audio`,
    /// `first_audio_to_audible`, `tool_round`, `visual_paint`, `barge_stop`).
    pub leg: String,
    /// The leg's words for the Admin.
    pub title: String,
    /// Samples kept since the gateway started (at most `window_turns`).
    pub samples: u32,
    /// Nearest-rank p50 and p90 of those samples; absent with none.
    pub p50_ms: Option<u32>,
    pub p90_ms: Option<u32>,
    pub budget_p50_ms: u32,
    pub budget_p90_ms: u32,
    /// `measured` (set from a read) or `design` (fewer than 30 samples measured).
    pub basis: String,
    /// The p50 or the p90 is over its budget.
    pub over: bool,
}
