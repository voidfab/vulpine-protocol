//! "Needs you", the agents that are waiting on the operator, as one list a frontend can show and
//! answer. The gateway's one source is its open agent questions (operator.ask: the connector's `ask` and
//! the approval socket's `ask`) and its attention calls; the list adds no herdr call.
//!
//! `ServerEvent::NeedsYou` carries the whole list (never a delta) at session start and on every change, only to a
//! frontend whose hello declared `needs_you`. `ClientControl::NeedsYouAnswer` answers one row the way a spoken answer
//! does: the first answer wins, and a second, or one after the question closed, is refused (`gone`) in
//! `ServerEvent::NeedsYouAnswered`.
//!
//! Privacy: the words are the agent's own question and option labels, already held to the notify rules that make them
//! fit to speak (no path, id, hex run, URL or address); the agent is its spoken label; the host is a spoken host name
//! or absent. Nothing here reads a pane.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// What kind of row this is.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum NeedsYouKind {
    /// An agent's question with options: answer it with `needs_you_answer`.
    Ask,
    /// An attention call (a signature, an unlock, a decision): shown, answered where it is.
    Attention,
}

/// One agent waiting on the operator.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct NeedsYouRow {
    /// The row's id: an ask's `ask_id` (what `needs_you_answer` names) or an attention call's own id.
    pub id: String,
    pub kind: NeedsYouKind,
    /// The agent's spoken label ("Claude", "hello ten"), or "An agent".
    pub agent: String,
    /// The spoken host name ("a build host"), when the agent named one the gateway may say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub host: Option<String>,
    /// The question (an ask) or the gateway's sentence (an attention call).
    pub text: String,
    /// An ask's option labels, in order (at most four); empty for an attention call.
    pub options: Vec<String>,
    /// How long the row stays open from when the event was sent (the gateway's clock is not the frontend's).
    #[ts(type = "number")]
    pub expires_in_ms: u64,
}
