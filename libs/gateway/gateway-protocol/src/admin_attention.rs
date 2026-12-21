//! An agent asks the operator for attention by voice (`AdminRequest::RequestAttention`, and the
//! agent door's `attention` op behind the connector's `vulpine_request_attention`). The reason is a closed word; the
//! gateway writes the sentence.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Why an agent asks for the operator.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminAttentionReason {
    /// A Touch ID signature is waiting.
    Signature,
    /// A machine needs unlocking.
    Unlock,
    /// A choice only the operator makes.
    Decision,
    /// A question for the operator.
    Question,
    /// Work the operator is waiting on finished.
    Done,
    /// Work the operator is waiting on failed.
    Failed,
}
