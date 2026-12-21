//! A connection's fault as the gateway words it, carried on its presentation row
//! (`AdminPresentationSession::plain_faults`), so every frontend says the same sentence and next step instead of each
//! composing its own from the typed fields (the STT fault, the readiness owners, the media routes, the sidecar, the
//! link). The words come from the shared projection (`admin_markers::plain_faults`); this is only their wire shape.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The most faults one presentation row carries (twelve rows of eight stay far under the socket's response cap).
pub const ADMIN_PLAIN_FAULTS_MAX: usize = 8;
/// The longest sentence or next step a fault carries, in bytes.
pub const ADMIN_PLAIN_FAULT_TEXT_MAX: usize = 256;

/// How much a fault matters: an error stops the connection doing its job, a warning makes it do it worse.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminPlainFaultSeverity {
    Info,
    Warning,
    Error,
}

/// One fault in plain words: what is wrong, and what to do about it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPlainFault {
    pub severity: AdminPlainFaultSeverity,
    /// "Vigil (office) cannot take speech: speech recognition has been down for 4m."
    pub sentence: String,
    /// "Type your message until speech recognition comes back."
    pub next_step: String,
}
