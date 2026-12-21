//! `stt_fetching`, the gateway telling a client that its first spoken turn started the speech
//! recogniser's download (Parakeet, 0.63 GB, fetched at the first spoken turn and not by setup). The words said meanwhile
//! are kept and recognised when the model is up; this event is the progress a client can show for the wait. It is
//! followed by `stt_loading` (the model compiles) and `stt_ready`; a failed download reaches the client as one more
//! `stt_fetching` with `error` set, in words.
//!
//! Additive within protocol 5: a client that does not know the type ignores it.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The `stt_fetching` server event's body (`ServerEvent::SttFetching`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct SttFetchingEvent {
    /// The session this download was announced to; absent on a gateway-wide notice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub session_id: Option<String>,
    /// Bytes of the recogniser's files on disk so far.
    #[ts(type = "number")]
    pub bytes_done: u64,
    /// Bytes the whole download is (the pinned sizes, known before the first byte moves).
    #[ts(type = "number")]
    pub bytes_total: u64,
    /// Set when the download failed: plain words for the person speaking (never a path or a command). The speech they
    /// just said is not recognized; typed turns work and speaking again retries the download. Sent once, and no
    /// `stt_loading` or `stt_ready` follows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
}
