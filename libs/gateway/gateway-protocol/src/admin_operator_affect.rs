use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// The operator-affect projection. With `opt_in = false` it
/// carries nothing else (the receipt file is not read). Never a label, a
/// path or a per-turn row: the receipt's aggregates only.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminOperatorAffect {
    pub opt_in: bool,
    /// When the opt-in was written: the config file's mtime (Unix ms) while
    /// `opt_in` is true. Absent when off or unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub opted_in_at_ms: Option<AdminDecimalU64>,
    /// True while the operator channel is muted at the mixer (the posture's
    /// "pause on mute"). Absent when no mixer state is observed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub paused: Option<bool>,
    /// `missing` or `unreadable` when opted in without a usable receipt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub receipt_state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub receipt: Option<AdminOperatorAffectReceipt>,
    /// The private friction records' counts while
    /// `friction_records` is on — never a record, a sentence or a path.
    /// Absent when off and from a gateway that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub friction: Option<AdminOperatorFriction>,
    /// Aggregate-only vocal-effort histogram counts
    /// while `[tts] effort_mirror` is on. Absent when off or opted out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub effort_histogram: Option<AdminEffortHistogram>,
}

/// Aggregate-only counts per acoustic vocal-effort level.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminEffortCounts {
    pub whispered: u32,
    pub soft: u32,
    pub normal: u32,
    pub raised: u32,
}

/// Aggregate-only vocal-effort histogram snapshot for AdminOperatorAffect.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminEffortHistogram {
    pub counts: AdminEffortCounts,
    pub lombard_count: u32,
    pub total: u32,
}

/// (Decision 7): friction records counted from the
/// private `friction-<YYYYMMDD>.jsonl` files beside the receipt (UTC days).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminOperatorFriction {
    /// Records in today's file.
    pub today: u32,
    /// Records in the last seven days' files, today included.
    pub last_7d: u32,
    /// The newest record's window end (Unix ms). Absent with no record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_at_ms: Option<AdminDecimalU64>,
    /// The most frequent cues over the seven days, most first (at most
    /// three; names from the closed cue list only).
    pub top_cues: Vec<AdminOperatorFrictionCue>,
}

/// One cue name and how many of the seven days' records named it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminOperatorFrictionCue {
    pub cue: String,
    pub n: u32,
}

/// The replay receipt's aggregates (the
/// shape).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminOperatorAffectReceipt {
    /// `YYYY-MM-DD`: the receipt's `date`, else its file's mtime (UTC).
    pub date: String,
    /// The replay tool's file name.
    pub tool: String,
    pub turns: u32,
    pub sessions: u32,
    /// Turns with any feature beyond |z| 2, of the scored turns.
    pub beyond_2_n: u32,
    pub beyond_2_of: u32,
    /// Coach medians; each absent when the receipt has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub chars_per_s: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pause_mean_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub monoloudness_db: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub monotony_st: Option<f64>,
}
