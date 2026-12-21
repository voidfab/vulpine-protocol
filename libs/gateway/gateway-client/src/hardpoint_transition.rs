use std::fmt;

use serde::{Deserialize, Serialize};

#[path = "hardpoint_transition_health.rs"]
mod health;
#[path = "hardpoint_transition_parse.rs"]
mod parse;
#[path = "hardpoint_transition_reducer.rs"]
mod reducer;
#[path = "hardpoint_transition_view.rs"]
mod view;
#[path = "hardpoint_transition_wire.rs"]
mod wire;

pub use health::{
    hardpoint_slot_health_summary, hardpoint_slot_health_summary_with_options,
    HardpointAdvisorAction, HardpointHealthStatus, HardpointSlotHealthOptions,
    HardpointSlotHealthSummary, DEFAULT_FLAP_THRESHOLD, DEFAULT_HEALTH_RECENT_WINDOW,
    HARDPOINT_ADVISOR_ACTIONS, HARDPOINT_HEALTH_STATUSES, MAX_FLAP_THRESHOLD, MAX_HEALTH_RECEIPTS,
};

pub use parse::{
    action_from_transition_receipt, parse_hardpoint_model_option, parse_hardpoint_model_option_str,
    parse_hardpoint_slot_snapshot, parse_hardpoint_slot_snapshot_str,
    parse_hardpoint_transition_receipt, parse_hardpoint_transition_receipt_str,
};
pub use reducer::{can_rollback_hardpoint, reduce_hardpoint_transition};
pub use view::{
    select_hardpoint_transition_view, HardpointBadgeView, HardpointButtonState,
    HardpointModelOptionView, HardpointPinBadgeView, HardpointRiskBadgeView,
    HardpointRollbackButtonState, HardpointTransitionButtonsView, HardpointTransitionView,
};
pub use wire::{
    admin_apply_request, admin_list_hardpoints_request, admin_models_request,
    admin_preview_request, admin_rollback_apply_request, admin_rollback_plan_request,
    apply_admin_op_answer, apply_rpc_response, decode_rpc_response, encode_apply_request,
    encode_list_slots_request, encode_models_request, encode_preview_request,
    encode_rollback_request, encode_status_request, receipt_from_admin_op_answer,
    receipt_from_rpc_response, rpc_confirm_phrase, snapshot_from_admin_hardpoints,
    snapshot_from_rpc_slot_summary, HardpointTransitionRpcRequest, HardpointTransitionRpcResponse,
    RpcModelRef, RpcQualificationVerdict, RpcRollbackMetadata, RpcSlotSummary, RpcTransitionPhase,
    RpcTransitionReceipt, MAX_TRANSITION_RPC_BYTES, TRANSITION_RPC_SCHEMA,
};

pub const MAX_HARDPOINT_MODEL_ID_LEN: usize = 128;
pub const SHA256_DIGEST_PREFIX: &str = "sha256:";
pub const SHA256_HEX_LEN: usize = 64;
pub const TAKES_EFFECT_NEXT_SESSION: &str = "next session; live sessions keep theirs";
pub const TAKES_EFFECT_RESTART: &str = "after the gateway restarts";

pub const HARDPOINT_SLOTS: [HardpointSlotKind; 6] = [
    HardpointSlotKind::Stt,
    HardpointSlotKind::Tts,
    HardpointSlotKind::Brain,
    HardpointSlotKind::Decision,
    HardpointSlotKind::Wake,
    HardpointSlotKind::Vision,
];

pub const HARDPOINT_PIN_STATUSES: [HardpointPinStatus; 3] = [
    HardpointPinStatus::Pinned,
    HardpointPinStatus::Unpinned,
    HardpointPinStatus::DigestMismatch,
];

pub const HARDPOINT_TRANSITION_PHASES: [HardpointTransitionPhase; 8] = [
    HardpointTransitionPhase::Idle,
    HardpointTransitionPhase::SelectingModel,
    HardpointTransitionPhase::Previewing,
    HardpointTransitionPhase::ConfirmPending,
    HardpointTransitionPhase::Transitioning,
    HardpointTransitionPhase::Committed,
    HardpointTransitionPhase::RolledBack,
    HardpointTransitionPhase::Failed,
];

pub const HARDPOINT_TRANSITION_RISKS: [HardpointTransitionRisk; 2] = [
    HardpointTransitionRisk::Standard,
    HardpointTransitionRisk::Elevated,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HardpointSlotKind {
    Stt,
    Tts,
    Brain,
    Decision,
    Wake,
    Vision,
}

impl HardpointSlotKind {
    pub const ALL: [Self; 6] = HARDPOINT_SLOTS;

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stt => "stt",
            Self::Tts => "tts",
            Self::Brain => "brain",
            Self::Decision => "decision",
            Self::Wake => "wake",
            Self::Vision => "vision",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "stt" => Some(Self::Stt),
            "tts" => Some(Self::Tts),
            "brain" => Some(Self::Brain),
            "decision" => Some(Self::Decision),
            "wake" => Some(Self::Wake),
            "vision" => Some(Self::Vision),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Stt => "Speech-to-Text",
            Self::Tts => "Text-to-Speech",
            Self::Brain => "Brain",
            Self::Decision => "Decision Router",
            Self::Wake => "Wake Detector",
            Self::Vision => "Vision",
        }
    }

    pub const fn requires_restart(self) -> bool {
        matches!(self, Self::Decision | Self::Wake)
    }

    pub const fn takes_effect(self) -> &'static str {
        if self.requires_restart() {
            TAKES_EFFECT_RESTART
        } else {
            TAKES_EFFECT_NEXT_SESSION
        }
    }
}

impl fmt::Display for HardpointSlotKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HardpointPinStatus {
    Pinned,
    Unpinned,
    DigestMismatch,
}

impl HardpointPinStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pinned => "pinned",
            Self::Unpinned => "unpinned",
            Self::DigestMismatch => "digest_mismatch",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Pinned => "pinned",
            Self::Unpinned => "unpinned",
            Self::DigestMismatch => "digest mismatch",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "pinned" => Some(Self::Pinned),
            "unpinned" => Some(Self::Unpinned),
            "digest_mismatch" => Some(Self::DigestMismatch),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HardpointTransitionPhase {
    Idle,
    SelectingModel,
    Previewing,
    ConfirmPending,
    Transitioning,
    Committed,
    RolledBack,
    Failed,
}

impl HardpointTransitionPhase {
    pub const fn is_in_flight(self) -> bool {
        matches!(self, Self::Transitioning)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::SelectingModel => "selecting model",
            Self::Previewing => "previewing",
            Self::ConfirmPending => "confirm pending",
            Self::Transitioning => "transitioning",
            Self::Committed => "committed",
            Self::RolledBack => "rolled back",
            Self::Failed => "failed",
        }
    }

    pub const fn badge(self) -> HardpointBadgeView {
        let tone = match self {
            Self::Idle => HardpointBadgeTone::Idle,
            Self::SelectingModel | Self::Previewing => HardpointBadgeTone::Active,
            Self::ConfirmPending | Self::Transitioning => HardpointBadgeTone::Pending,
            Self::Committed => HardpointBadgeTone::Ok,
            Self::RolledBack => HardpointBadgeTone::Warn,
            Self::Failed => HardpointBadgeTone::Failed,
        };
        HardpointBadgeView {
            label: self.label(),
            tone,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HardpointTransitionRisk {
    Standard,
    Elevated,
}

impl HardpointTransitionRisk {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Elevated => "elevated",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HardpointBadgeTone {
    Idle,
    Active,
    Pending,
    Ok,
    Warn,
    Bad,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HardpointParseErrorCode {
    InvalidJson,
    InvalidType,
    UnknownSlot,
    InvalidEnum,
    MissingId,
    InvalidModelId,
    InvalidDigest,
    NonFiniteNumber,
    DuplicateModelId,
    MultipleAttachedModels,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HardpointTransitionParseError {
    pub code: HardpointParseErrorCode,
    pub field: String,
    pub message: String,
}

impl HardpointTransitionParseError {
    pub fn new(
        code: HardpointParseErrorCode,
        field: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code,
            field: field.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for HardpointTransitionParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for HardpointTransitionParseError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HardpointTransitionErrorCode {
    TransitionInProgress,
    SlotNotOpen,
    InvalidModelId,
    InvalidDigest,
    UnknownModel,
    SameModelNoOp,
    DigestMismatch,
    IncompatibleModel,
    InvalidPhase,
    ConfirmPhraseMismatch,
    NoRollbackTarget,
    AutoRolledBack,
    TransitionFailed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardpointTransitionError {
    pub code: HardpointTransitionErrorCode,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<HardpointSlotKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
}

impl HardpointTransitionError {
    pub fn new(code: HardpointTransitionErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            slot: None,
            model_id: None,
            expected: None,
        }
    }

    pub fn with_slot(mut self, slot: HardpointSlotKind) -> Self {
        self.slot = Some(slot);
        self
    }

    pub fn with_model_id(mut self, model_id: impl Into<String>) -> Self {
        self.model_id = Some(model_id.into());
        self
    }

    pub fn with_expected(mut self, expected: impl Into<String>) -> Self {
        self.expected = Some(expected.into());
        self
    }
}

impl fmt::Display for HardpointTransitionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for HardpointTransitionError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardpointModelOption {
    pub model_id: String,
    pub provider: String,
    pub runtime: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_digest: Option<String>,
    pub pin_status: HardpointPinStatus,
    pub compatible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub incompatibility_reason: Option<String>,
    pub footprint_summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency_p90_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_peak_mb: Option<u32>,
    pub is_attached: bool,
}

impl HardpointModelOption {
    pub fn is_selectable(&self) -> bool {
        self.compatible
            && self.pin_status != HardpointPinStatus::DigestMismatch
            && !self.is_attached
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardpointSlotSnapshot {
    pub slot: HardpointSlotKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attached_model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prior_working_model_id: Option<String>,
    pub options: Vec<HardpointModelOption>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum HardpointTransitionReceipt {
    Committed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slot: Option<HardpointSlotKind>,
        applied_model_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        probe_ms: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    AutoRolledBack {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slot: Option<HardpointSlotKind>,
        reason: String,
        restored_model_id: String,
    },
    Failed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slot: Option<HardpointSlotKind>,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardpointTransitionPreview {
    pub slot: HardpointSlotKind,
    pub current_model_id: String,
    pub target_model_id: String,
    pub target_provider: String,
    pub target_runtime: String,
    pub pin_status: HardpointPinStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_digest: Option<String>,
    pub pin_check_passed: bool,
    pub risk: HardpointTransitionRisk,
    pub confirm_phrase: String,
    pub rollback_target_model_id: String,
    pub requires_restart: bool,
    pub takes_effect: String,
    pub warnings: Vec<String>,
    pub diff_lines: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardpointTransitionState {
    pub slot: Option<HardpointSlotKind>,
    pub phase: HardpointTransitionPhase,
    pub attached_model_id: Option<String>,
    pub prior_working_model_id: Option<String>,
    pub options: Vec<HardpointModelOption>,
    pub selected_model_id: Option<String>,
    pub preview: Option<HardpointTransitionPreview>,
    pub last_error: Option<HardpointTransitionError>,
    pub last_note: Option<String>,
    pub last_probe_ms: Option<u32>,
    pub transition_count: u32,
    pub active_transition_slot: Option<HardpointSlotKind>,
}

impl Default for HardpointTransitionState {
    fn default() -> Self {
        Self::new()
    }
}

impl HardpointTransitionState {
    pub fn new() -> Self {
        Self {
            slot: None,
            phase: HardpointTransitionPhase::Idle,
            attached_model_id: None,
            prior_working_model_id: None,
            options: Vec::new(),
            selected_model_id: None,
            preview: None,
            last_error: None,
            last_note: None,
            last_probe_ms: None,
            transition_count: 0,
            active_transition_slot: None,
        }
    }

    pub fn reduce(&self, action: HardpointTransitionAction) -> Self {
        reduce_hardpoint_transition(self, action)
    }

    pub fn can_rollback(&self) -> bool {
        can_rollback_hardpoint(self)
    }

    pub fn view(&self, confirm_input: &str) -> HardpointTransitionView {
        select_hardpoint_transition_view(self, confirm_input)
    }

    pub fn health_summary(
        &self,
        receipts: &[HardpointTransitionReceipt],
    ) -> HardpointSlotHealthSummary {
        hardpoint_slot_health_summary(self, receipts)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HardpointTransitionAction {
    OpenSlot {
        snapshot: HardpointSlotSnapshot,
    },
    SelectCandidate {
        model_id: String,
    },
    Preview,
    RequestConfirm,
    Confirm {
        confirm_phrase: String,
        in_flight_slot: Option<HardpointSlotKind>,
    },
    ApplyCommitted {
        applied_model_id: String,
        probe_ms: Option<u32>,
        note: Option<String>,
        slot: Option<HardpointSlotKind>,
    },
    ApplyAutoRolledBack {
        reason: String,
        restored_model_id: String,
        slot: Option<HardpointSlotKind>,
    },
    ApplyFailed {
        reason: String,
        slot: Option<HardpointSlotKind>,
    },
    RequestRollback,
    Cancel,
}

fn is_bidi_format(c: char) -> bool {
    matches!(
        c,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

pub fn is_valid_model_id(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value.len() <= MAX_HARDPOINT_MODEL_ID_LEN
        && !value.contains("..")
        && !value.contains('/')
        && !value.contains('\\')
        && !value
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || is_bidi_format(c))
}

pub fn is_valid_sha256_digest(digest: &str) -> bool {
    digest
        .strip_prefix(SHA256_DIGEST_PREFIX)
        .is_some_and(|hex| {
            hex.len() == SHA256_HEX_LEN
                && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
}

pub fn is_valid_provider_id(id: &str) -> bool {
    vulpine_protocol::hardpoint_id_ok(id)
}

pub fn format_hardpoint_footprint(
    memory_peak_mb: Option<u32>,
    latency_p90_ms: Option<u32>,
) -> String {
    match (memory_peak_mb, latency_p90_ms) {
        (Some(mb), Some(ms)) => format!("{mb} MB \u{00b7} {ms} ms p90"),
        (Some(mb), None) => format!("{mb} MB"),
        (None, Some(ms)) => format!("{ms} ms p90"),
        (None, None) => "footprint unknown".to_string(),
    }
}

pub fn client_confirm_phrase(
    slot: HardpointSlotKind,
    target_model_id: &str,
    is_rollback: bool,
) -> String {
    let verb = if is_rollback { "rollback" } else { "switch" };
    format!("{verb} {} to {target_model_id}", slot.as_str())
}
