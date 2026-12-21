use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The decision-shadow pick role's recent counts and p50/p95 latencies,
/// bounded by `decision_shadow_stats::PICK_ASKS` (never words or transcripts).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDecisionShadowPick {
    pub offers: u32,
    pub decided: u32,
    pub named_a_verb: u32,
    pub abstained: u32,
    pub gate_closed: u32,
    pub skipped: u32,
    pub skipped_host_load: u32,
    pub preempted: u32,
    pub cancelled: u32,
    pub errors: u32,
    pub latency_p50_ms: Option<u32>,
    pub latency_p95_ms: Option<u32>,
    pub since_ask_p50_ms: Option<u32>,
    pub since_ask_p95_ms: Option<u32>,
}
