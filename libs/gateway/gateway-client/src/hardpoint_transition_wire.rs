use serde::{Deserialize, Serialize};
use vulpine_protocol::{
    AdminHardpoints, AdminOpAnswer, AdminOpOutcome, AdminOpStage, AdminRequest,
};

use super::{
    action_from_transition_receipt, format_hardpoint_footprint, is_valid_model_id,
    is_valid_provider_id, is_valid_sha256_digest, reduce_hardpoint_transition,
    HardpointModelOption, HardpointParseErrorCode, HardpointPinStatus, HardpointSlotKind,
    HardpointSlotSnapshot, HardpointTransitionAction, HardpointTransitionError,
    HardpointTransitionErrorCode, HardpointTransitionParseError, HardpointTransitionPhase,
    HardpointTransitionReceipt, HardpointTransitionState,
};

pub const TRANSITION_RPC_SCHEMA: u32 = 1;
pub const MAX_TRANSITION_RPC_BYTES: usize = 32 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcModelRef {
    pub provider_id: String,
    pub model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RpcTransitionPhase {
    Idle,
    Validating,
    Qualifying,
    Switching,
    Committed,
    RolledBack,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RpcQualificationVerdict {
    Passed,
    Failed,
    SkippedBuiltIn,
    NotRun,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcTransitionReceipt {
    pub transition_id: u64,
    pub slot: HardpointSlotKind,
    pub phase: RpcTransitionPhase,
    pub dry_run: bool,
    pub latency_ms: u64,
    pub prior_model: RpcModelRef,
    pub new_model: RpcModelRef,
    pub effective_model: RpcModelRef,
    pub qualification_verdict: RpcQualificationVerdict,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qualification_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rollback_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    pub recorded_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcRollbackMetadata {
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prior_model: Option<RpcModelRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_transition_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recorded_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcSlotSummary {
    pub slot: HardpointSlotKind,
    pub active_model: RpcModelRef,
    pub phase: RpcTransitionPhase,
    pub in_flight: bool,
    pub built_ins: Vec<String>,
    pub rollback: RpcRollbackMetadata,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_receipt: Option<RpcTransitionReceipt>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum HardpointTransitionRpcRequest {
    ListSlots,
    Preview {
        slot: String,
        target_model: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        digest: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_id: Option<String>,
    },
    Apply {
        slot: String,
        target_model: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        digest: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        confirm_phrase: Option<String>,
        #[serde(default)]
        dry_run: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_id: Option<String>,
    },
    Rollback {
        slot: String,
    },
    Status {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slot: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HardpointTransitionRpcResponse {
    Slots {
        schema_version: u32,
        observed_at_ms: u64,
        slots: Vec<RpcSlotSummary>,
    },
    Preview {
        schema_version: u32,
        slot: HardpointSlotKind,
        active_model: RpcModelRef,
        candidate_model: RpcModelRef,
        confirm_phrase: String,
        receipt: RpcTransitionReceipt,
        rollback: RpcRollbackMetadata,
    },
    Applied {
        schema_version: u32,
        slot: HardpointSlotKind,
        dry_run: bool,
        active_model: RpcModelRef,
        receipt: RpcTransitionReceipt,
        rollback: RpcRollbackMetadata,
    },
    RolledBack {
        schema_version: u32,
        slot: HardpointSlotKind,
        restored_model: RpcModelRef,
        rolled_back_from: RpcModelRef,
        source_transition_id: u64,
        receipt: RpcTransitionReceipt,
        rollback: RpcRollbackMetadata,
    },
    Status {
        schema_version: u32,
        observed_at_ms: u64,
        slots: Vec<RpcSlotSummary>,
        recent_receipts: Vec<RpcTransitionReceipt>,
    },
    Error {
        schema_version: u32,
        code: String,
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slot: Option<HardpointSlotKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        receipt: Option<RpcTransitionReceipt>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rollback: Option<RpcRollbackMetadata>,
    },
}

pub fn rpc_confirm_phrase(slot: HardpointSlotKind, target_model: &str) -> String {
    format!("transition {} to {}", slot.as_str(), target_model.trim())
}

fn validate_wire_target(
    target_model: &str,
    digest: Option<&str>,
    provider_id: Option<&str>,
) -> Result<(), HardpointTransitionError> {
    if !is_valid_model_id(target_model) {
        return Err(HardpointTransitionError::new(
            HardpointTransitionErrorCode::InvalidModelId,
            format!("invalid model id: {target_model}"),
        )
        .with_model_id(target_model));
    }
    if let Some(d) = digest {
        if !is_valid_sha256_digest(d) {
            return Err(HardpointTransitionError::new(
                HardpointTransitionErrorCode::InvalidDigest,
                "digest must be sha256:<64 lowercase hex chars>",
            )
            .with_model_id(target_model));
        }
    }
    if let Some(pid) = provider_id {
        if !is_valid_provider_id(pid) {
            return Err(HardpointTransitionError::new(
                HardpointTransitionErrorCode::InvalidModelId,
                format!("invalid provider id: {pid}"),
            )
            .with_model_id(pid));
        }
    }
    Ok(())
}

fn encode_rpc_json(
    req: &HardpointTransitionRpcRequest,
) -> Result<String, HardpointTransitionError> {
    serde_json::to_string(req).map_err(|err| {
        HardpointTransitionError::new(
            HardpointTransitionErrorCode::TransitionFailed,
            format!("failed to encode hardpoint transition RPC request: {err}"),
        )
    })
}

pub fn encode_list_slots_request() -> Result<String, HardpointTransitionError> {
    encode_rpc_json(&HardpointTransitionRpcRequest::ListSlots)
}

pub fn encode_models_request(slot: HardpointSlotKind) -> Result<String, HardpointTransitionError> {
    encode_rpc_json(&HardpointTransitionRpcRequest::Status {
        slot: Some(slot.as_str().to_string()),
    })
}

pub fn encode_preview_request(
    slot: HardpointSlotKind,
    target_model: &str,
    digest: Option<&str>,
    provider_id: Option<&str>,
) -> Result<String, HardpointTransitionError> {
    validate_wire_target(target_model, digest, provider_id)?;
    encode_rpc_json(&HardpointTransitionRpcRequest::Preview {
        slot: slot.as_str().to_string(),
        target_model: target_model.to_string(),
        digest: digest.map(str::to_string),
        provider_id: provider_id.map(str::to_string),
    })
}

pub fn encode_apply_request(
    slot: HardpointSlotKind,
    target_model: &str,
    digest: Option<&str>,
    confirm_phrase: Option<&str>,
    dry_run: bool,
    provider_id: Option<&str>,
) -> Result<String, HardpointTransitionError> {
    validate_wire_target(target_model, digest, provider_id)?;
    if !dry_run {
        let expected = rpc_confirm_phrase(slot, target_model);
        let matches = confirm_phrase.is_some_and(|p| p.trim() == expected);
        if !matches {
            return Err(HardpointTransitionError::new(
                HardpointTransitionErrorCode::ConfirmPhraseMismatch,
                format!("confirmation phrase must match '{expected}'"),
            )
            .with_slot(slot)
            .with_expected(expected));
        }
    }
    encode_rpc_json(&HardpointTransitionRpcRequest::Apply {
        slot: slot.as_str().to_string(),
        target_model: target_model.to_string(),
        digest: digest.map(str::to_string),
        confirm_phrase: confirm_phrase.map(|p| p.trim().to_string()),
        dry_run,
        provider_id: provider_id.map(str::to_string),
    })
}

pub fn encode_rollback_request(
    slot: HardpointSlotKind,
) -> Result<String, HardpointTransitionError> {
    encode_rpc_json(&HardpointTransitionRpcRequest::Rollback {
        slot: slot.as_str().to_string(),
    })
}

pub fn encode_status_request(
    slot: Option<HardpointSlotKind>,
) -> Result<String, HardpointTransitionError> {
    encode_rpc_json(&HardpointTransitionRpcRequest::Status {
        slot: slot.map(|s| s.as_str().to_string()),
    })
}

fn validate_model_ref(
    model: &RpcModelRef,
    field: &str,
) -> Result<(), HardpointTransitionParseError> {
    if !is_valid_model_id(&model.model_id) {
        return Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidModelId,
            field,
            format!("{field}: malformed model_id"),
        ));
    }
    if let Some(d) = &model.digest {
        if !is_valid_sha256_digest(d) {
            return Err(HardpointTransitionParseError::new(
                HardpointParseErrorCode::InvalidDigest,
                field,
                format!("{field}: malformed sha256 digest"),
            ));
        }
    }
    Ok(())
}

fn validate_rpc_receipt(r: &RpcTransitionReceipt) -> Result<(), HardpointTransitionParseError> {
    validate_model_ref(&r.prior_model, "receipt.prior_model")?;
    validate_model_ref(&r.new_model, "receipt.new_model")?;
    validate_model_ref(&r.effective_model, "receipt.effective_model")
}

fn validate_rpc_slot_summary(s: &RpcSlotSummary) -> Result<(), HardpointTransitionParseError> {
    validate_model_ref(&s.active_model, "slot.active_model")?;
    for built_in in &s.built_ins {
        if !is_valid_model_id(built_in) {
            return Err(HardpointTransitionParseError::new(
                HardpointParseErrorCode::InvalidModelId,
                "slot.built_ins",
                format!("slot.built_ins: malformed model_id '{built_in}'"),
            ));
        }
    }
    if let Some(prior) = &s.rollback.prior_model {
        validate_model_ref(prior, "slot.rollback.prior_model")?;
    }
    if let Some(receipt) = &s.last_receipt {
        validate_rpc_receipt(receipt)?;
    }
    Ok(())
}

pub fn decode_rpc_response(
    raw_json: &str,
) -> Result<HardpointTransitionRpcResponse, HardpointTransitionParseError> {
    if raw_json.len() > MAX_TRANSITION_RPC_BYTES {
        return Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidType,
            "rpc_response",
            format!("response exceeds {MAX_TRANSITION_RPC_BYTES} bytes"),
        ));
    }
    let resp: HardpointTransitionRpcResponse = serde_json::from_str(raw_json).map_err(|err| {
        HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidJson,
            "rpc_response",
            format!("invalid transition RPC response JSON: {err}"),
        )
    })?;
    let schema_version = match &resp {
        HardpointTransitionRpcResponse::Slots {
            schema_version,
            slots,
            ..
        } => {
            for s in slots {
                validate_rpc_slot_summary(s)?;
            }
            *schema_version
        }
        HardpointTransitionRpcResponse::Preview {
            schema_version,
            active_model,
            candidate_model,
            receipt,
            ..
        } => {
            validate_model_ref(active_model, "active_model")?;
            validate_model_ref(candidate_model, "candidate_model")?;
            validate_rpc_receipt(receipt)?;
            *schema_version
        }
        HardpointTransitionRpcResponse::Applied {
            schema_version,
            active_model,
            receipt,
            ..
        } => {
            validate_model_ref(active_model, "active_model")?;
            validate_rpc_receipt(receipt)?;
            *schema_version
        }
        HardpointTransitionRpcResponse::RolledBack {
            schema_version,
            restored_model,
            rolled_back_from,
            receipt,
            ..
        } => {
            validate_model_ref(restored_model, "restored_model")?;
            validate_model_ref(rolled_back_from, "rolled_back_from")?;
            validate_rpc_receipt(receipt)?;
            *schema_version
        }
        HardpointTransitionRpcResponse::Status {
            schema_version,
            slots,
            recent_receipts,
            ..
        } => {
            for s in slots {
                validate_rpc_slot_summary(s)?;
            }
            for r in recent_receipts {
                validate_rpc_receipt(r)?;
            }
            *schema_version
        }
        HardpointTransitionRpcResponse::Error {
            schema_version,
            receipt,
            ..
        } => {
            if let Some(r) = receipt {
                validate_rpc_receipt(r)?;
            }
            *schema_version
        }
    };
    if schema_version != TRANSITION_RPC_SCHEMA {
        return Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidEnum,
            "schema_version",
            format!("unsupported transition RPC schema_version {schema_version}"),
        ));
    }
    Ok(resp)
}

pub fn snapshot_from_rpc_slot_summary(
    summary: &RpcSlotSummary,
) -> Result<HardpointSlotSnapshot, HardpointTransitionParseError> {
    validate_rpc_slot_summary(summary)?;
    let mut options = Vec::new();
    let mut seen_active = false;
    for built_in in &summary.built_ins {
        let is_attached = summary.active_model.model_id == *built_in;
        if is_attached {
            seen_active = true;
        }
        options.push(HardpointModelOption {
            model_id: built_in.clone(),
            provider: "built-in".to_string(),
            runtime: "in_process".to_string(),
            pinned_digest: if is_attached {
                summary.active_model.digest.clone()
            } else {
                None
            },
            pin_status: HardpointPinStatus::Pinned,
            compatible: true,
            incompatibility_reason: None,
            footprint_summary: format_hardpoint_footprint(None, None),
            latency_p90_ms: None,
            memory_peak_mb: None,
            is_attached,
        });
    }
    if !seen_active {
        let pin_status = if summary.active_model.digest.is_some() {
            HardpointPinStatus::Pinned
        } else {
            HardpointPinStatus::Unpinned
        };
        options.push(HardpointModelOption {
            model_id: summary.active_model.model_id.clone(),
            provider: summary.active_model.provider_id.clone(),
            runtime: "external".to_string(),
            pinned_digest: summary.active_model.digest.clone(),
            pin_status,
            compatible: true,
            incompatibility_reason: None,
            footprint_summary: format_hardpoint_footprint(None, None),
            latency_p90_ms: None,
            memory_peak_mb: None,
            is_attached: true,
        });
    }
    if let Some(prior) = summary
        .rollback
        .prior_model
        .as_ref()
        .filter(|_| summary.rollback.available)
    {
        if !options.iter().any(|opt| opt.model_id == prior.model_id) {
            options.push(HardpointModelOption {
                model_id: prior.model_id.clone(),
                provider: prior.provider_id.clone(),
                runtime: "external".to_string(),
                pinned_digest: prior.digest.clone(),
                pin_status: if prior.digest.is_some() {
                    HardpointPinStatus::Pinned
                } else {
                    HardpointPinStatus::Unpinned
                },
                compatible: true,
                incompatibility_reason: None,
                footprint_summary: format_hardpoint_footprint(None, None),
                latency_p90_ms: None,
                memory_peak_mb: None,
                is_attached: false,
            });
        }
    }
    Ok(HardpointSlotSnapshot {
        slot: summary.slot,
        attached_model_id: Some(summary.active_model.model_id.clone()),
        prior_working_model_id: summary
            .rollback
            .available
            .then(|| {
                summary
                    .rollback
                    .prior_model
                    .as_ref()
                    .map(|m| m.model_id.clone())
            })
            .flatten(),
        options,
    })
}

pub fn receipt_from_rpc_response(
    resp: &HardpointTransitionRpcResponse,
) -> Option<Result<HardpointTransitionReceipt, HardpointTransitionParseError>> {
    match resp {
        HardpointTransitionRpcResponse::Applied {
            slot,
            dry_run,
            active_model,
            receipt,
            ..
        } => {
            if *dry_run {
                return None;
            }
            if let Err(err) = validate_model_ref(active_model, "active_model") {
                return Some(Err(err));
            }
            Some(Ok(HardpointTransitionReceipt::Committed {
                slot: Some(*slot),
                applied_model_id: active_model.model_id.clone(),
                probe_ms: receipt.qualification_ms,
                note: None,
            }))
        }
        HardpointTransitionRpcResponse::RolledBack {
            slot,
            restored_model,
            receipt,
            ..
        } => {
            if let Err(err) = validate_model_ref(restored_model, "restored_model") {
                return Some(Err(err));
            }
            Some(Ok(HardpointTransitionReceipt::Committed {
                slot: Some(*slot),
                applied_model_id: restored_model.model_id.clone(),
                probe_ms: receipt.qualification_ms,
                note: Some("Rolled back to prior working model.".to_string()),
            }))
        }
        HardpointTransitionRpcResponse::Error {
            code,
            message,
            slot,
            receipt,
            ..
        } => {
            if let Some(r) = receipt {
                if r.phase == RpcTransitionPhase::RolledBack {
                    if let Err(err) =
                        validate_model_ref(&r.effective_model, "receipt.effective_model")
                    {
                        return Some(Err(err));
                    }
                    return Some(Ok(HardpointTransitionReceipt::AutoRolledBack {
                        slot: *slot,
                        reason: r
                            .rollback_reason
                            .clone()
                            .unwrap_or_else(|| format!("{code}: {message}")),
                        restored_model_id: r.effective_model.model_id.clone(),
                    }));
                }
            }
            Some(Ok(HardpointTransitionReceipt::Failed {
                slot: *slot,
                reason: format!("{code}: {message}"),
            }))
        }
        _ => None,
    }
}

pub fn apply_rpc_response(
    state: &HardpointTransitionState,
    resp: &HardpointTransitionRpcResponse,
) -> Result<HardpointTransitionState, HardpointTransitionParseError> {
    if let Some(receipt_res) = receipt_from_rpc_response(resp) {
        let receipt = receipt_res?;
        return Ok(reduce_hardpoint_transition(
            state,
            action_from_transition_receipt(receipt),
        ));
    }
    match resp {
        HardpointTransitionRpcResponse::Slots { slots, .. }
        | HardpointTransitionRpcResponse::Status { slots, .. } => {
            let target_slot = state.slot.or_else(|| slots.first().map(|s| s.slot));
            let Some(summary) = target_slot.and_then(|slot| slots.iter().find(|s| s.slot == slot))
            else {
                return Ok(state.clone());
            };
            let snapshot = snapshot_from_rpc_slot_summary(summary)?;
            Ok(reduce_hardpoint_transition(
                state,
                HardpointTransitionAction::OpenSlot { snapshot },
            ))
        }
        HardpointTransitionRpcResponse::Preview { .. }
        | HardpointTransitionRpcResponse::Applied { .. }
        | HardpointTransitionRpcResponse::RolledBack { .. }
        | HardpointTransitionRpcResponse::Error { .. } => Ok(state.clone()),
    }
}

pub fn admin_list_hardpoints_request() -> AdminRequest {
    AdminRequest::GetHardpoints
}

pub fn admin_models_request() -> AdminRequest {
    AdminRequest::GetHardpoints
}

pub fn admin_preview_request(
    slot: HardpointSlotKind,
    implementation: &str,
) -> Result<AdminRequest, HardpointTransitionError> {
    if !is_valid_model_id(implementation) {
        return Err(HardpointTransitionError::new(
            HardpointTransitionErrorCode::InvalidModelId,
            format!("invalid model id: {implementation}"),
        )
        .with_model_id(implementation));
    }
    Ok(AdminRequest::HardpointOp {
        slot: slot.as_str().to_string(),
        implementation: implementation.to_string(),
        stage: AdminOpStage::Plan,
    })
}

pub fn admin_apply_request(
    slot: HardpointSlotKind,
    implementation: &str,
    plan_id: &str,
) -> Result<AdminRequest, HardpointTransitionError> {
    if !is_valid_model_id(implementation) {
        return Err(HardpointTransitionError::new(
            HardpointTransitionErrorCode::InvalidModelId,
            format!("invalid model id: {implementation}"),
        )
        .with_model_id(implementation));
    }
    let trimmed_plan = plan_id.trim();
    if trimmed_plan.is_empty() || trimmed_plan.chars().any(char::is_control) {
        return Err(HardpointTransitionError::new(
            HardpointTransitionErrorCode::InvalidPhase,
            "plan_id must be a non-empty string without control characters",
        ));
    }
    Ok(AdminRequest::HardpointOp {
        slot: slot.as_str().to_string(),
        implementation: implementation.to_string(),
        stage: AdminOpStage::Apply {
            plan_id: trimmed_plan.to_string(),
        },
    })
}

pub fn admin_rollback_plan_request(
    state: &HardpointTransitionState,
) -> Result<AdminRequest, HardpointTransitionError> {
    if state.phase == HardpointTransitionPhase::Transitioning {
        let active = state
            .active_transition_slot
            .or(state.slot)
            .unwrap_or(HardpointSlotKind::Stt);
        return Err(HardpointTransitionError::new(
            HardpointTransitionErrorCode::TransitionInProgress,
            format!("transition already in progress for hardpoint {active}"),
        )
        .with_slot(active));
    }
    let Some(slot) = state.slot else {
        return Err(HardpointTransitionError::new(
            HardpointTransitionErrorCode::SlotNotOpen,
            "no hardpoint slot is open",
        ));
    };
    let Some(target) = state
        .prior_working_model_id
        .as_deref()
        .filter(|p| Some(*p) != state.attached_model_id.as_deref())
    else {
        return Err(HardpointTransitionError::new(
            HardpointTransitionErrorCode::NoRollbackTarget,
            format!("no prior working model recorded to roll back {slot}"),
        )
        .with_slot(slot));
    };
    admin_preview_request(slot, target)
}

pub fn admin_rollback_apply_request(
    state: &HardpointTransitionState,
    plan_id: &str,
) -> Result<AdminRequest, HardpointTransitionError> {
    let Some(slot) = state.slot else {
        return Err(HardpointTransitionError::new(
            HardpointTransitionErrorCode::SlotNotOpen,
            "no hardpoint slot is open",
        ));
    };
    let Some(target) = state
        .prior_working_model_id
        .as_deref()
        .filter(|p| Some(*p) != state.attached_model_id.as_deref())
    else {
        return Err(HardpointTransitionError::new(
            HardpointTransitionErrorCode::NoRollbackTarget,
            format!("no prior working model recorded to roll back {slot}"),
        )
        .with_slot(slot));
    };
    admin_apply_request(slot, target, plan_id)
}

pub fn snapshot_from_admin_hardpoints(
    card: &AdminHardpoints,
    slot: HardpointSlotKind,
    prior_working: Option<&str>,
) -> Result<HardpointSlotSnapshot, HardpointTransitionParseError> {
    let Some(entry) = card.slots.iter().find(|s| s.slot == slot.as_str()) else {
        return Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::UnknownSlot,
            "slot",
            format!(
                "hardpoint slot '{}' absent from gateway snapshot",
                slot.as_str()
            ),
        ));
    };
    let bound = entry
        .last_bind
        .as_ref()
        .map_or(entry.built_in.as_str(), |b| b.effective.as_str());
    if !is_valid_model_id(bound) {
        return Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidModelId,
            "attached_model_id",
            format!("attached_model_id: malformed model id '{bound}'"),
        ));
    }
    if let Some(prior) = prior_working {
        if !is_valid_model_id(prior) {
            return Err(HardpointTransitionParseError::new(
                HardpointParseErrorCode::InvalidModelId,
                "prior_working_model_id",
                format!("prior_working_model_id: malformed model id '{prior}'"),
            ));
        }
    }
    let mut options = Vec::new();
    for id in &entry.built_ins {
        if !is_valid_model_id(id) {
            return Err(HardpointTransitionParseError::new(
                HardpointParseErrorCode::InvalidModelId,
                "built_ins",
                format!("built_ins: malformed model id '{id}'"),
            ));
        }
        options.push(HardpointModelOption {
            model_id: id.clone(),
            provider: "built-in".to_string(),
            runtime: "in_process".to_string(),
            pinned_digest: None,
            pin_status: HardpointPinStatus::Pinned,
            compatible: true,
            incompatibility_reason: None,
            footprint_summary: format_hardpoint_footprint(None, None),
            latency_p90_ms: None,
            memory_peak_mb: None,
            is_attached: id == bound,
        });
    }
    for imp in &entry.implementations {
        if !is_valid_model_id(&imp.id) {
            return Err(HardpointTransitionParseError::new(
                HardpointParseErrorCode::InvalidModelId,
                "implementations",
                format!("implementations: malformed model id '{}'", imp.id),
            ));
        }
        let provider = match imp.provenance.as_deref() {
            Some("built_in") => "built-in",
            Some("first_party") => "pack",
            Some("user") => "user",
            _ => "unread",
        };
        let compatible = imp.admission != "refused" && imp.enabled && provider != "unread";
        let reason = if imp.admission == "refused" {
            imp.reason.clone()
        } else if !imp.enabled {
            Some("switched off".to_string())
        } else if provider == "unread" {
            Some("manifest unread".to_string())
        } else {
            None
        };
        options.push(HardpointModelOption {
            model_id: imp.id.clone(),
            provider: provider.to_string(),
            runtime: imp
                .transport
                .clone()
                .unwrap_or_else(|| "in_process".to_string()),
            pinned_digest: None,
            pin_status: if provider == "built-in" {
                HardpointPinStatus::Pinned
            } else {
                HardpointPinStatus::Unpinned
            },
            compatible,
            incompatibility_reason: reason,
            footprint_summary: format_hardpoint_footprint(imp.memory_peak_mb, imp.budget_p90_ms),
            latency_p90_ms: imp.budget_p90_ms,
            memory_peak_mb: imp.memory_peak_mb,
            is_attached: imp.id == bound,
        });
    }
    Ok(HardpointSlotSnapshot {
        slot,
        attached_model_id: Some(bound.to_string()),
        prior_working_model_id: prior_working.map(str::to_string),
        options,
    })
}

pub fn receipt_from_admin_op_answer(
    answer: &AdminOpAnswer,
    fallback_slot: Option<HardpointSlotKind>,
) -> Result<HardpointTransitionReceipt, HardpointTransitionParseError> {
    if answer.command != "hardpoint_set" {
        return Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidEnum,
            "command",
            format!("expected hardpoint_set command, got '{}'", answer.command),
        ));
    }
    let parsed_target = answer
        .target
        .as_deref()
        .and_then(|t| t.split_once(" \u{2192} ").or_else(|| t.split_once(" -> ")));
    let (slot, target_model) = match parsed_target {
        Some((raw_slot, raw_model)) => {
            let slot = HardpointSlotKind::parse(raw_slot).ok_or_else(|| {
                HardpointTransitionParseError::new(
                    HardpointParseErrorCode::UnknownSlot,
                    "target",
                    format!("unknown hardpoint slot '{raw_slot}'"),
                )
            })?;
            let model = raw_model.trim();
            if !is_valid_model_id(model) {
                return Err(HardpointTransitionParseError::new(
                    HardpointParseErrorCode::InvalidModelId,
                    "target",
                    format!("malformed model id '{model}'"),
                ));
            }
            (Some(slot), Some(model.to_string()))
        }
        None => (fallback_slot, None),
    };
    match answer.outcome {
        AdminOpOutcome::Applied => {
            let applied_model_id = target_model.ok_or_else(|| {
                HardpointTransitionParseError::new(
                    HardpointParseErrorCode::MissingId,
                    "target",
                    "applied hardpoint_set answer missing target model id",
                )
            })?;
            Ok(HardpointTransitionReceipt::Committed {
                slot,
                applied_model_id,
                probe_ms: answer.ms,
                note: answer.receipt.clone(),
            })
        }
        AdminOpOutcome::Refused => Ok(HardpointTransitionReceipt::Failed {
            slot,
            reason: answer
                .reason
                .clone()
                .unwrap_or_else(|| "refused".to_string()),
        }),
        AdminOpOutcome::Planned => Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidEnum,
            "outcome",
            "planned AdminOpAnswer is not a terminal transition receipt",
        )),
    }
}

pub fn apply_admin_op_answer(
    state: &HardpointTransitionState,
    answer: &AdminOpAnswer,
) -> Result<HardpointTransitionState, HardpointTransitionParseError> {
    if answer.outcome == AdminOpOutcome::Planned {
        return Ok(state.clone());
    }
    let receipt = receipt_from_admin_op_answer(answer, state.slot)?;
    Ok(reduce_hardpoint_transition(
        state,
        action_from_transition_receipt(receipt),
    ))
}
