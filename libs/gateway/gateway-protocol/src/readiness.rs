use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Protocol slice item 4: the subsystem owners whose
/// readiness reaches the frontend.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ReadinessOwner {
    /// The wake detector.
    Invocation,
    /// Speech output.
    Tts,
    /// Speech recognition.
    Stt,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ReadinessState {
    Ready,
    Degraded,
}

/// Why an owner is degraded, and what still works.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ReadinessReason {
    /// The wake detector is down; wake falls back to the spoken alias in
    /// the transcript (fails open).
    WakeFailedOpen,
    /// Speech output is down; replies continue as text.
    TextOnly,
    /// A hardpoint implementation failed qualification at bind; its fallback
    /// carries the slot.
    QualificationFailed,
}

/// (2026-10-11): an Admin session row's owner readiness,
/// one slot per [`ReadinessOwner`]; a slot is absent until that owner's
/// first change on the connection (an owner never changed is ready).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSessionReadiness {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub invocation: Option<AdminOwnerReadiness>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub tts: Option<AdminOwnerReadiness>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub stt: Option<AdminOwnerReadiness>,
}

/// One owner's last readiness change on an Admin row —
/// the same `state`, `reason` and `generation` as the `readiness` event the
/// client got, and `since_ms` the wall-clock instant of the change (Unix ms,
/// a JSON number).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminOwnerReadiness {
    pub state: ReadinessState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub reason: Option<ReadinessReason>,
    pub generation: u32,
    #[ts(type = "number")]
    pub since_ms: u64,
}

impl AdminSessionReadiness {
    pub fn set(&mut self, owner: ReadinessOwner, change: AdminOwnerReadiness) {
        match owner {
            ReadinessOwner::Invocation => self.invocation = Some(change),
            ReadinessOwner::Tts => self.tts = Some(change),
            ReadinessOwner::Stt => self.stt = Some(change),
        }
    }
}
