//! One brain session's context and its last turn's usage, from pi's own numbers. pi reports each finalized
//! assistant message's `usage` (`input`, `output`, `cacheRead`, `cacheWrite`, `totalTokens`) and, in its `get_state`
//! answer, the model's `contextWindow`. The context in use after a turn is the last assistant message's total (pi's own
//! `calculateContextTokens`); a turn's usage is its assistant messages summed.
//!
//! The Admin's Brain section shows it per pooled pi (`AdminBrainPi.context`); a skin that declared the `brain_context`
//! hello feature gets `ServerEvent::BrainContext` after each turn of its session (Vigil's compact line). Wire names never
//! contain "token": the Admin socket's sanitizer rewrites any key or value that does (`context_used`, `context_limit`,
//! `input`, `output`, `cached`).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// The hello feature a skin declares to get `brain_context` after each turn.
pub const BRAIN_CONTEXT_FEATURE: &str = "brain_context";
/// The largest count the gateway passes on (no model has a window this large; a bigger number is a fault).
pub const BRAIN_CONTEXT_MAX: u64 = 100_000_000;

/// One pooled pi's context and its last turn, as the Admin's Brain section shows it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminBrainContext {
    /// The context in use after the last turn: the last assistant message's total.
    pub context_used: AdminDecimalU64,
    /// The model's context window, from pi's `get_state` (or `set_model`) answer; absent until pi said it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub context_limit: Option<AdminDecimalU64>,
    /// The last turn's fresh input (not read from the provider's cache), summed over its assistant messages.
    pub input: AdminDecimalU64,
    /// The last turn's output.
    pub output: AdminDecimalU64,
    /// The last turn's input read from the provider's cache.
    pub cached: AdminDecimalU64,
    /// Turns with usage on this continuity since the gateway started.
    pub turns: u32,
    /// When the last turn ended (Unix ms).
    pub at_ms: AdminDecimalU64,
}

/// A context row within its bounds: every count within [`BRAIN_CONTEXT_MAX`], a limit above zero, a time.
pub fn brain_context_ok(context: &AdminBrainContext) -> bool {
    let within = |n: &AdminDecimalU64| n.get() <= BRAIN_CONTEXT_MAX;
    within(&context.context_used)
        && within(&context.input)
        && within(&context.output)
        && within(&context.cached)
        && context
            .context_limit
            .as_ref()
            .is_none_or(|limit| limit.get() > 0 && within(limit))
        && context.turns > 0
        && context.at_ms.get() > 0
}

/// One pooled pi's busy state and what its turns
/// heard from the operator while a tool ran, since the gateway started. Counts, a time and the tool's plain chip words
/// ("fleet digest"); never the operator's words. `heard` counts every line; each one is queued (handed to the running
/// turn with a spoken acknowledgement), answered as a status ask, a stop, or none of those (the steer failed and the
/// line went on as a new turn).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminBrainDuringWork {
    /// A turn of this pi is inside a tool now.
    pub busy: bool,
    /// The running tool in the chips' plain words, while busy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tool: Option<String>,
    /// When the running tool began (Unix ms), while busy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub busy_since_ms: Option<AdminDecimalU64>,
    /// Operator lines (spoken or typed) that reached a turn while its tool ran.
    pub heard: u32,
    /// Of those, handed to the running turn to answer once the tool returns (pi's steer queue).
    pub queued: u32,
    /// Of the queued, acknowledged aloud at once.
    pub acknowledged: u32,
    /// "how's it going" asked while a tool ran, answered from the progress ledger.
    pub status_answered: u32,
    /// Stops that cut the running work.
    pub stopped: u32,
    /// The last line heard while busy (Unix ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_heard_ms: Option<AdminDecimalU64>,
}

/// The longest tool words the row carries.
pub const BRAIN_DURING_WORK_TOOL_MAX: usize = 48;

/// A during-work row within its bounds: the tool's words are plain (letters and spaces) and only there while busy,
/// a busy row has its start, and the parts never exceed the lines heard.
pub fn brain_during_work_ok(row: &AdminBrainDuringWork) -> bool {
    let plain = row.tool.as_deref().is_none_or(|words| {
        words.len() <= BRAIN_DURING_WORK_TOOL_MAX
            && words.chars().all(|c| c.is_ascii_alphabetic() || c == ' ')
    });
    let parts = u64::from(row.queued) + u64::from(row.status_answered) + u64::from(row.stopped);
    plain
        && (row.busy || row.tool.is_none())
        && row.busy == row.busy_since_ms.is_some()
        && row.acknowledged <= row.queued
        && parts <= u64::from(row.heard)
        && (row.heard == 0) == row.last_heard_ms.is_none()
}

/// One pooled pi's optional rows within their bounds (the Admin markers' Brain section check).
pub fn brain_pi_rows_ok(pi: &crate::AdminBrainPi) -> bool {
    pi.context.as_ref().is_none_or(brain_context_ok)
        && pi.during_work.as_ref().is_none_or(brain_during_work_ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> AdminBrainContext {
        AdminBrainContext {
            context_used: 41_200_u64.into(),
            context_limit: Some(256_000_u64.into()),
            input: 2_100_u64.into(),
            output: 312_u64.into(),
            cached: 38_900_u64.into(),
            turns: 3,
            at_ms: 1_761_500_000_000_u64.into(),
        }
    }

    #[test]
    fn a_context_row_is_bounded() {
        assert!(brain_context_ok(&context()));
        assert!(brain_context_ok(&AdminBrainContext {
            context_limit: None,
            ..context()
        }));
        assert!(!brain_context_ok(&AdminBrainContext {
            context_limit: Some(0_u64.into()),
            ..context()
        }));
        assert!(!brain_context_ok(&AdminBrainContext {
            context_used: (BRAIN_CONTEXT_MAX + 1).into(),
            ..context()
        }));
        assert!(!brain_context_ok(&AdminBrainContext {
            turns: 0,
            ..context()
        }));
    }

    #[test]
    fn no_wire_name_says_token() {
        let wire = serde_json::to_string(&context())
            .unwrap()
            .to_ascii_lowercase();
        assert!(!wire.contains("token"), "{wire}");
    }
}
