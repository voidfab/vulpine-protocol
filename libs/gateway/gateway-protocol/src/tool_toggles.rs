//! The Admin's view of the per-loadout tool states and the one write
//! it may make. A tool is `on` (in the prefill), `deferred` (callable, out of the prefill; the brain finds it with
//! `pi_tool_search`) or `off`. The gateway keeps the states in its own overlay file and applies them at the next
//! brain launch; a locked safety tool is never deferred or switched off.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// One tool's state in one loadout. Closed.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminToolState {
    /// In the prefill, as the committed loadout says.
    On,
    /// Callable, out of the prefill; found and loaded by `pi_tool_search`.
    Deferred,
    /// Not available to the brain or the door.
    Off,
}

/// One tool a loadout allows, with its state.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminToolToggle {
    pub tool: String,
    pub state: AdminToolState,
    /// Why the tool is locked on (never deferred or off); absent for a tool the operator may switch.
    pub locked: Option<String>,
    /// The tool's estimated prefill cost in tokens (what deferring or switching it off saves). Named `prefill` on
    /// the wire: the Admin socket's sanitizer aliases any key that contains `token`. Absent from an older
    /// gateway (the Admin shows it as not reported).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub prefill: Option<u32>,
}

/// One loadout's tools (as the catalog lists the loadouts that allow each tool).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminToolToggleLoadout {
    /// The loadout's name as a session binds it (`default` is the workspace's `.vulpine/loadout.toml`).
    pub loadout: String,
    pub tools: Vec<AdminToolToggle>,
    /// The estimated prefill of the tools as they stand, in tokens (on, plus `pi_tool_search` when anything is
    /// deferred). `prefill`, not `prefill_tokens`, on the wire (see [`AdminToolToggle::prefill`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub prefill: Option<u32>,
    /// What the deferred and off tools save against every tool on, in tokens (wire name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub prefill_saved: Option<u32>,
}

/// `GetToolToggles` / `SetToolToggle`'s answer (owner-local).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminToolTogglesSnapshot {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// The overlay file exists (absent: every tool is on).
    pub overlay_present: bool,
    /// Why the overlay could not be read (it is then applied as absent and never overwritten).
    pub overlay_error: Option<String>,
    /// The names-only hint for the deferred tools is on (a switch in the overlay file; off by default).
    pub deferred_hint: bool,
    pub loadouts: Vec<AdminToolToggleLoadout>,
}
