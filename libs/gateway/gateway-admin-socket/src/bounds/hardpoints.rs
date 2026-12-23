//! Bounds of three replies: the hardpoints card (which implementation fills each slot: speech to text, speech, brain,
//! decision, wake, vision), the answer to an operator's action, and an error.
//!
//! The protocol crate checks the counts, the lengths and the closed words. What is added here is what an Admin shell
//! needs before it prints a name: no control or hidden direction characters, nothing that reads like a credential, a
//! path or a URL, and no slot listed twice.

use std::collections::BTreeSet;

use anyhow::Result;
use vulpine_protocol::{AdminHardpoints, AdminOpAnswer, ADMIN_PROTOCOL_VERSION};

use super::sanitize::speech_text_exportable;
use crate::sensitive::{
    is_unsafe_admin_char, sensitive_plain_admin_text, strip_ansi_and_invisibles,
};

const MAX_ERROR_CODE_BYTES: usize = 128;
const MAX_ERROR_MESSAGE_BYTES: usize = 4_096;

/// True for a name a card may carry: a slot, an implementation, a voice, a leg. A leading dot and `..` are refused
/// because an implementation's name is also the name of a folder.
pub fn hardpoint_wire_name_ok(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains("..")
        && !name.chars().any(is_unsafe_admin_char)
        && !sensitive_plain_admin_text(&name.to_ascii_lowercase())
        && !sensitive_plain_admin_text(&strip_ansi_and_invisibles(name).to_ascii_lowercase())
}

/// The name in a contract written as `name version`.
fn contract_name(contract: &str) -> &str {
    contract.split_once(' ').map_or(contract, |(name, _)| name)
}

/// Checks the hardpoints card: its protocol bounds, every name on it, and that each slot is there once.
pub fn validate_hardpoints_response(hardpoints: &AdminHardpoints) -> Result<()> {
    if hardpoints.protocol_version != ADMIN_PROTOCOL_VERSION || hardpoints.observed_at_ms.get() == 0
    {
        anyhow::bail!("Admin hardpoints card is invalid");
    }
    vulpine_protocol::validate_hardpoints(hardpoints)
        .map_err(|at| anyhow::anyhow!("Admin hardpoints card is invalid at {at}"))?;
    if !hardpoint_wire_name_ok(contract_name(&hardpoints.contract)) {
        anyhow::bail!("Admin hardpoints contract name is forbidden");
    }
    let mut seen_slots = BTreeSet::new();
    for slot in &hardpoints.slots {
        if !seen_slots.insert(slot.slot.as_str()) {
            anyhow::bail!("Admin hardpoints card carries duplicate slot {}", slot.slot);
        }
        let slot_names =
            [
                Some(slot.slot.as_str()),
                slot.selected.as_deref(),
                Some(contract_name(&slot.contract)),
                Some(slot.built_in.as_str()),
                Some(slot.leg.as_str()),
            ]
            .into_iter()
            .flatten()
            .chain(slot.built_ins.iter().map(String::as_str))
            .chain(slot.implementations.iter().flat_map(|entry| {
                std::iter::once(entry.id.as_str()).chain(entry.fallback.as_deref())
            }))
            .chain(slot.last_bind.iter().flat_map(|bind| {
                [
                    Some(bind.loadout.as_str()),
                    Some(bind.desired.as_str()),
                    Some(bind.effective.as_str()),
                    bind.voice.as_deref(),
                    bind.voice_check
                        .as_ref()
                        .and_then(|check| check.configured.as_deref()),
                    bind.voice_check
                        .as_ref()
                        .and_then(|check| check.matched.as_deref()),
                ]
                .into_iter()
                .flatten()
            }));
        for name in slot_names {
            if !hardpoint_wire_name_ok(name) {
                anyhow::bail!("Admin hardpoints card carries forbidden name");
            }
        }
    }
    Ok(())
}

/// True for a line an action's answer may print.
fn op_text_ok(text: &str) -> bool {
    !text.chars().any(is_unsafe_admin_char) && speech_text_exportable(text)
}

/// Checks the answer to an operator's action: its protocol bounds, the plan's id and every line of text. The target of
/// a hardpoint change (a slot, an arrow, an implementation) must also be names, never a path.
pub fn validate_op_response(op: &AdminOpAnswer) -> Result<()> {
    if op.protocol_version != ADMIN_PROTOCOL_VERSION {
        anyhow::bail!("Admin op answer protocol version is invalid");
    }
    vulpine_protocol::validate_admin_op_answer(op)
        .map_err(|at| anyhow::anyhow!("Admin op answer is invalid at {at}"))?;
    if op
        .plan_id
        .as_deref()
        .is_some_and(|id| !vulpine_protocol::admin_op_plan_id_ok(id))
    {
        anyhow::bail!("Admin op answer plan_id is invalid");
    }
    if let Some(target) = op.target.as_deref() {
        if !op_text_ok(target) {
            anyhow::bail!("Admin op answer target carries forbidden text");
        }
        if op.command == "hardpoint_set" {
            if target.contains("..") || target.contains('/') || target.contains('\\') {
                anyhow::bail!("Admin hardpoint op target carries path traversal");
            }
            if let Some((slot, implementation)) = target.split_once(" \u{2192} ") {
                if !hardpoint_wire_name_ok(slot) || !hardpoint_wire_name_ok(implementation) {
                    anyhow::bail!("Admin hardpoint op target names are invalid");
                }
            }
        }
    }
    for text in op
        .lines
        .iter()
        .map(String::as_str)
        .chain(op.receipt.as_deref())
    {
        if !op_text_ok(text) {
            anyhow::bail!("Admin op answer carries forbidden text");
        }
    }
    Ok(())
}

/// Checks an error reply: the length and the characters of its code and message.
pub fn validate_error_response(
    protocol_version: u32,
    request_id: Option<&str>,
    code: &str,
    message: &str,
) -> Result<()> {
    if protocol_version != ADMIN_PROTOCOL_VERSION {
        anyhow::bail!("Admin error protocol version is invalid");
    }
    if code.is_empty()
        || code.len() > MAX_ERROR_CODE_BYTES
        || code.chars().any(is_unsafe_admin_char)
        || sensitive_plain_admin_text(&code.to_ascii_lowercase())
    {
        anyhow::bail!("Admin error code is invalid");
    }
    if request_id.is_some_and(|id| {
        id.len() > MAX_ERROR_CODE_BYTES
            || id.chars().any(is_unsafe_admin_char)
            || sensitive_plain_admin_text(&id.to_ascii_lowercase())
    }) {
        anyhow::bail!("Admin error request_id is invalid");
    }
    if message.len() > MAX_ERROR_MESSAGE_BYTES
        || message.chars().any(is_unsafe_admin_char)
        || !speech_text_exportable(message)
    {
        anyhow::bail!("Admin error message carries forbidden text or exceeds bounds");
    }
    Ok(())
}
