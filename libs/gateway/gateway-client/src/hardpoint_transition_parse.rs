use std::collections::HashSet;

use serde_json::{Map, Value};

use super::{
    format_hardpoint_footprint, is_valid_model_id, is_valid_sha256_digest, HardpointModelOption,
    HardpointParseErrorCode, HardpointPinStatus, HardpointSlotKind, HardpointSlotSnapshot,
    HardpointTransitionAction, HardpointTransitionParseError, HardpointTransitionReceipt,
};

fn parse_json_object<'a>(
    raw: &'a Value,
    context: &str,
) -> Result<&'a Map<String, Value>, HardpointTransitionParseError> {
    raw.as_object().ok_or_else(|| {
        HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidType,
            context,
            format!("{context}: expected object"),
        )
    })
}

fn decode_json_str(raw: &str, context: &str) -> Result<Value, HardpointTransitionParseError> {
    serde_json::from_str(raw).map_err(|err| {
        HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidJson,
            context,
            format!("{context}: invalid JSON ({err})"),
        )
    })
}

fn parse_slot_value(
    raw: Option<&Value>,
    field: &str,
) -> Result<HardpointSlotKind, HardpointTransitionParseError> {
    let Some(text) = raw.and_then(Value::as_str) else {
        return Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::UnknownSlot,
            field,
            format!("{field}: expected hardpoint slot string"),
        ));
    };
    HardpointSlotKind::parse(text).ok_or_else(|| {
        HardpointTransitionParseError::new(
            HardpointParseErrorCode::UnknownSlot,
            field,
            format!("{field}: unknown hardpoint slot '{text}'"),
        )
    })
}

fn parse_pin_status_value(
    raw: Option<&Value>,
    field: &str,
) -> Result<HardpointPinStatus, HardpointTransitionParseError> {
    let Some(text) = raw.and_then(Value::as_str) else {
        return Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidEnum,
            field,
            format!("{field}: expected pin_status string"),
        ));
    };
    HardpointPinStatus::parse(text).ok_or_else(|| {
        HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidEnum,
            field,
            format!("{field}: unknown pin_status '{text}'"),
        )
    })
}

fn require_model_id_field(
    fields: &Map<String, Value>,
    field: &str,
) -> Result<String, HardpointTransitionParseError> {
    let Some(raw) = fields.get(field).and_then(Value::as_str) else {
        return Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::MissingId,
            field,
            format!("{field}: required non-empty model id"),
        ));
    };
    if raw.is_empty() {
        return Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::MissingId,
            field,
            format!("{field}: required non-empty model id"),
        ));
    }
    if !is_valid_model_id(raw) {
        return Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidModelId,
            field,
            format!("{field}: malformed model id"),
        ));
    }
    Ok(raw.to_string())
}

fn optional_model_id_field(
    fields: &Map<String, Value>,
    field: &str,
) -> Result<Option<String>, HardpointTransitionParseError> {
    match fields.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) if is_valid_model_id(raw) => Ok(Some(raw.clone())),
        _ => Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidModelId,
            field,
            format!("{field}: malformed model id"),
        )),
    }
}

fn optional_digest_field(
    fields: &Map<String, Value>,
    field: &str,
) -> Result<Option<String>, HardpointTransitionParseError> {
    match fields.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) if is_valid_sha256_digest(raw) => Ok(Some(raw.clone())),
        _ => Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidDigest,
            field,
            format!("{field}: expected sha256:<64 lowercase hex chars>"),
        )),
    }
}

fn require_non_empty_string_field(
    fields: &Map<String, Value>,
    field: &str,
) -> Result<String, HardpointTransitionParseError> {
    let Some(raw) = fields.get(field).and_then(Value::as_str) else {
        return Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidType,
            field,
            format!("{field}: expected non-empty string"),
        ));
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidType,
            field,
            format!("{field}: expected non-empty string"),
        ));
    }
    Ok(trimmed.to_string())
}

fn optional_string_field(
    fields: &Map<String, Value>,
    field: &str,
) -> Result<Option<String>, HardpointTransitionParseError> {
    match fields.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) => {
            let trimmed = raw.trim();
            Ok((!trimmed.is_empty()).then(|| trimmed.to_string()))
        }
        _ => Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidType,
            field,
            format!("{field}: expected string or null"),
        )),
    }
}

fn require_bool_field(
    fields: &Map<String, Value>,
    field: &str,
) -> Result<bool, HardpointTransitionParseError> {
    fields.get(field).and_then(Value::as_bool).ok_or_else(|| {
        HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidType,
            field,
            format!("{field}: expected boolean"),
        )
    })
}

fn optional_non_negative_u32_field(
    fields: &Map<String, Value>,
    field: &str,
) -> Result<Option<u32>, HardpointTransitionParseError> {
    match fields.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(num)) => {
            if let Some(u) = num.as_u64() {
                if let Ok(v) = u32::try_from(u) {
                    return Ok(Some(v));
                }
            }
            Err(HardpointTransitionParseError::new(
                HardpointParseErrorCode::NonFiniteNumber,
                field,
                format!("{field}: expected finite non-negative integer"),
            ))
        }
        _ => Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::NonFiniteNumber,
            field,
            format!("{field}: expected finite non-negative integer"),
        )),
    }
}

pub fn parse_hardpoint_model_option_str(
    raw_json: &str,
) -> Result<HardpointModelOption, HardpointTransitionParseError> {
    let val = decode_json_str(raw_json, "model_option")?;
    parse_hardpoint_model_option(&val)
}

pub fn parse_hardpoint_model_option(
    raw: &Value,
) -> Result<HardpointModelOption, HardpointTransitionParseError> {
    let fields = parse_json_object(raw, "model_option")?;
    let model_id = require_model_id_field(fields, "model_id")?;
    let provider = require_non_empty_string_field(fields, "provider")?;
    let runtime = require_non_empty_string_field(fields, "runtime")?;
    let pin_status = parse_pin_status_value(fields.get("pin_status"), "pin_status")?;
    let pinned_digest = optional_digest_field(fields, "pinned_digest")?;
    let compatible = require_bool_field(fields, "compatible")?;
    let incompatibility_reason = optional_string_field(fields, "incompatibility_reason")?;
    let latency_p90_ms = optional_non_negative_u32_field(fields, "latency_p90_ms")?;
    let memory_peak_mb = optional_non_negative_u32_field(fields, "memory_peak_mb")?;
    let explicit_summary = optional_string_field(fields, "footprint_summary")?;
    let is_attached = require_bool_field(fields, "is_attached")?;
    Ok(HardpointModelOption {
        model_id,
        provider,
        runtime,
        pinned_digest,
        pin_status,
        compatible,
        incompatibility_reason,
        footprint_summary: explicit_summary
            .unwrap_or_else(|| format_hardpoint_footprint(memory_peak_mb, latency_p90_ms)),
        latency_p90_ms,
        memory_peak_mb,
        is_attached,
    })
}

pub fn parse_hardpoint_slot_snapshot_str(
    raw_json: &str,
) -> Result<HardpointSlotSnapshot, HardpointTransitionParseError> {
    let val = decode_json_str(raw_json, "slot_snapshot")?;
    parse_hardpoint_slot_snapshot(&val)
}

pub fn parse_hardpoint_slot_snapshot(
    raw: &Value,
) -> Result<HardpointSlotSnapshot, HardpointTransitionParseError> {
    let fields = parse_json_object(raw, "slot_snapshot")?;
    let slot = parse_slot_value(fields.get("slot"), "slot")?;
    let Some(raw_options) = fields.get("options").and_then(Value::as_array) else {
        return Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidType,
            "options",
            "options: expected array",
        ));
    };
    const MAX_SLOT_OPTIONS: usize = 256;
    if raw_options.len() > MAX_SLOT_OPTIONS {
        return Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidType,
            "options",
            format!("options exceeds maximum length ({MAX_SLOT_OPTIONS})"),
        ));
    }
    let mut seen = HashSet::with_capacity(raw_options.len());
    let mut options = Vec::with_capacity(raw_options.len());
    let mut attached_count = 0usize;
    for item in raw_options {
        let opt = parse_hardpoint_model_option(item)?;
        if !seen.insert(opt.model_id.clone()) {
            return Err(HardpointTransitionParseError::new(
                HardpointParseErrorCode::DuplicateModelId,
                "options",
                format!("duplicate model_id '{}'", opt.model_id),
            ));
        }
        if opt.is_attached {
            attached_count += 1;
            if attached_count > 1 {
                return Err(HardpointTransitionParseError::new(
                    HardpointParseErrorCode::MultipleAttachedModels,
                    "options",
                    "multiple attached models in slot snapshot",
                ));
            }
        }
        options.push(opt);
    }
    let explicit_attached = optional_model_id_field(fields, "attached_model_id")?;
    let option_attached = options
        .iter()
        .find(|opt| opt.is_attached)
        .map(|opt| opt.model_id.clone());
    if let (Some(exp), Some(opt)) = (&explicit_attached, &option_attached) {
        if exp != opt {
            return Err(HardpointTransitionParseError::new(
                HardpointParseErrorCode::InvalidType,
                "attached_model_id",
                "attached_model_id does not match attached option",
            ));
        }
    }
    let prior_working_model_id = optional_model_id_field(fields, "prior_working_model_id")?;
    Ok(HardpointSlotSnapshot {
        slot,
        attached_model_id: explicit_attached.or(option_attached),
        prior_working_model_id,
        options,
    })
}

pub fn parse_hardpoint_transition_receipt_str(
    raw_json: &str,
) -> Result<HardpointTransitionReceipt, HardpointTransitionParseError> {
    let val = decode_json_str(raw_json, "transition_receipt")?;
    parse_hardpoint_transition_receipt(&val)
}

pub fn parse_hardpoint_transition_receipt(
    raw: &Value,
) -> Result<HardpointTransitionReceipt, HardpointTransitionParseError> {
    let fields = parse_json_object(raw, "transition_receipt")?;
    let slot = match fields.get("slot") {
        None | Some(Value::Null) => None,
        other => Some(parse_slot_value(other, "slot")?),
    };
    match fields.get("outcome").and_then(Value::as_str) {
        Some("committed") => Ok(HardpointTransitionReceipt::Committed {
            slot,
            applied_model_id: require_model_id_field(fields, "applied_model_id")?,
            probe_ms: optional_non_negative_u32_field(fields, "probe_ms")?,
            note: optional_string_field(fields, "note")?,
        }),
        Some("auto_rolled_back") => Ok(HardpointTransitionReceipt::AutoRolledBack {
            slot,
            reason: require_non_empty_string_field(fields, "reason")?,
            restored_model_id: require_model_id_field(fields, "restored_model_id")?,
        }),
        Some("failed") => Ok(HardpointTransitionReceipt::Failed {
            slot,
            reason: require_non_empty_string_field(fields, "reason")?,
        }),
        _ => Err(HardpointTransitionParseError::new(
            HardpointParseErrorCode::InvalidEnum,
            "outcome",
            "outcome: expected committed, auto_rolled_back, or failed",
        )),
    }
}

pub fn action_from_transition_receipt(
    receipt: HardpointTransitionReceipt,
) -> HardpointTransitionAction {
    match receipt {
        HardpointTransitionReceipt::Committed {
            slot,
            applied_model_id,
            probe_ms,
            note,
        } => HardpointTransitionAction::ApplyCommitted {
            applied_model_id,
            probe_ms,
            note,
            slot,
        },
        HardpointTransitionReceipt::AutoRolledBack {
            slot,
            reason,
            restored_model_id,
        } => HardpointTransitionAction::ApplyAutoRolledBack {
            reason,
            restored_model_id,
            slot,
        },
        HardpointTransitionReceipt::Failed { slot, reason } => {
            HardpointTransitionAction::ApplyFailed { reason, slot }
        }
    }
}
