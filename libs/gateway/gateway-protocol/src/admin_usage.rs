//! (/): the usage ledger's Admin projection. The gateway counts every
//! trigger of every tier (a brain tool call, a routed verb, a door call) per UTC day in a store that survives restarts;
//! the Admin reads the counts beside the tool catalog (`AdminToolCatalogSnapshot.usage`) and prices each tool's
//! prefill cost. Counts, names and times only: never an argument, a word or a file name.
//!
//! Field names keep clear of the Admin sanitizer's words (no `token`, `key`, `secret`): the prefill price is
//! `prefill_cost`, an estimate in model tokens.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// One trigger's counts over the ledger's window, summed across loadouts.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminUsageRow {
    /// `tool | verb | door | skill`.
    pub tier: String,
    /// The tool, verb or door tool's name.
    pub name: String,
    /// The loadouts it was triggered under, sorted.
    pub loadouts: Vec<String>,
    /// Triggers in the last 7 days (today included).
    pub calls_7d: u32,
    /// Triggers in the last 30 days (today included).
    pub calls_30d: u32,
    /// Outcomes over the last 30 days.
    pub ok: u32,
    pub ask_back: u32,
    pub refused: u32,
    pub failed: u32,
    pub cancelled: u32,
    /// The last trigger, wall-clock ms.
    pub last_used_ms: Option<AdminDecimalU64>,
    /// The latency sketch over the last 30 days: the upper bound of the bucket holding the median and the 95th
    /// percentile (a coarse sketch, never a sample).
    pub p50_ms: Option<AdminDecimalU64>,
    pub p95_ms: Option<AdminDecimalU64>,
}

/// One tool's prefill price, as the catalog build estimated it (the brain's catalog).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminUsagePrefill {
    pub tool: String,
    /// The tool's name, description and parameter schema as pi hands them to the provider, in bytes.
    pub bytes: u32,
    /// The same, in estimated model tokens (bytes over the fitted bytes-per-token ratio).
    pub prefill_cost: u32,
}

/// The ledger as the Admin reads it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminUsageSnapshot {
    /// `[usage] enabled`.
    pub enabled: bool,
    /// `counting` (the store is open), `off` (the switch), `unavailable` (no store could be opened: no state root,
    /// a `/Volumes` root, or another gateway holds the file).
    pub store: String,
    /// Days the store keeps.
    pub days_kept: u32,
    /// The oldest day the store holds (`YYYY-MM-DD`, UTC), when it holds one.
    pub since_day: Option<String>,
    pub rows: Vec<AdminUsageRow>,
    /// Every priced tool, used or not, so the never-used report can price a tool the ledger never saw.
    pub prefill: Vec<AdminUsagePrefill>,
    /// The bytes-per-token ratio the prices use, as text (`4.7`).
    pub prefill_ratio: String,
}
