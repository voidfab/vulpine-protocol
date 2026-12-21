use super::{
    client_confirm_phrase, is_valid_model_id, is_valid_sha256_digest, HardpointModelOption,
    HardpointPinStatus, HardpointSlotKind, HardpointSlotSnapshot, HardpointTransitionAction,
    HardpointTransitionError, HardpointTransitionErrorCode, HardpointTransitionPhase,
    HardpointTransitionPreview, HardpointTransitionRisk, HardpointTransitionState,
};

fn with_error(
    state: &HardpointTransitionState,
    error: HardpointTransitionError,
) -> HardpointTransitionState {
    let mut next = state.clone();
    next.last_error = Some(error);
    next
}

fn guard_not_transitioning(state: &HardpointTransitionState) -> Option<HardpointTransitionError> {
    if state.phase != HardpointTransitionPhase::Transitioning {
        return None;
    }
    let active_slot = state
        .active_transition_slot
        .or(state.slot)
        .unwrap_or(HardpointSlotKind::Stt);
    Some(
        HardpointTransitionError::new(
            HardpointTransitionErrorCode::TransitionInProgress,
            format!("transition already in progress for hardpoint {active_slot}"),
        )
        .with_slot(active_slot),
    )
}

fn find_and_validate_candidate<'a>(
    state: &'a HardpointTransitionState,
    slot: HardpointSlotKind,
    model_id: &str,
) -> Result<&'a HardpointModelOption, HardpointTransitionError> {
    let Some(option) = state.options.iter().find(|opt| opt.model_id == model_id) else {
        return Err(HardpointTransitionError::new(
            HardpointTransitionErrorCode::UnknownModel,
            format!("model {model_id} is not available for this slot"),
        )
        .with_model_id(model_id));
    };
    if option.is_attached || state.attached_model_id.as_deref() == Some(model_id) {
        return Err(HardpointTransitionError::new(
            HardpointTransitionErrorCode::SameModelNoOp,
            format!("model {model_id} is already attached to hardpoint {slot}"),
        )
        .with_slot(slot)
        .with_model_id(model_id));
    }
    if option.pin_status == HardpointPinStatus::DigestMismatch {
        return Err(HardpointTransitionError::new(
            HardpointTransitionErrorCode::DigestMismatch,
            format!("model {model_id} failed digest pin verification"),
        )
        .with_model_id(model_id));
    }
    if !option.compatible {
        let reason = option
            .incompatibility_reason
            .as_deref()
            .unwrap_or("incompatible with hardpoint contract");
        return Err(HardpointTransitionError::new(
            HardpointTransitionErrorCode::IncompatibleModel,
            format!("model {model_id} is incompatible: {reason}"),
        )
        .with_model_id(model_id));
    }
    Ok(option)
}

fn build_preview(
    state: &HardpointTransitionState,
    slot: HardpointSlotKind,
    target: &HardpointModelOption,
    is_rollback: bool,
) -> HardpointTransitionPreview {
    let current = state
        .attached_model_id
        .clone()
        .unwrap_or_else(|| "none".to_string());
    let rollback_target = state
        .attached_model_id
        .clone()
        .or_else(|| state.prior_working_model_id.clone())
        .unwrap_or_else(|| "none".to_string());
    let pin_check_passed = target.pin_status == HardpointPinStatus::Pinned;
    let requires_restart = slot.requires_restart();
    let risk = if !pin_check_passed || requires_restart {
        HardpointTransitionRisk::Elevated
    } else {
        HardpointTransitionRisk::Standard
    };
    let confirm_phrase = client_confirm_phrase(slot, &target.model_id, is_rollback);
    let takes_effect = slot.takes_effect().to_string();
    let mut warnings = Vec::new();
    if target.pin_status == HardpointPinStatus::Unpinned {
        warnings.push(
            "Target model digest is unpinned; verify provenance before applying.".to_string(),
        );
    }
    if requires_restart {
        warnings.push("Applying this slot requires a gateway restart.".to_string());
    }
    let mut diff_lines = vec![
        format!("slot: {}", slot.as_str()),
        format!("model: {current} -> {}", target.model_id),
        format!("provider/runtime: {} / {}", target.provider, target.runtime),
        format!("pin status: {}", target.pin_status.label()),
        format!("footprint: {}", target.footprint_summary),
        format!("rollback target: {rollback_target}"),
        format!("takes effect: {takes_effect}"),
    ];
    if let Some(digest) = &target.pinned_digest {
        diff_lines.push(format!("digest: {digest}"));
    }
    HardpointTransitionPreview {
        slot,
        current_model_id: current,
        target_model_id: target.model_id.clone(),
        target_provider: target.provider.clone(),
        target_runtime: target.runtime.clone(),
        pin_status: target.pin_status,
        pinned_digest: target.pinned_digest.clone(),
        pin_check_passed,
        risk,
        confirm_phrase,
        rollback_target_model_id: rollback_target,
        requires_restart,
        takes_effect,
        warnings,
        diff_lines,
    }
}

fn resolve_preserved_prior(
    state: &HardpointTransitionState,
    snapshot: &HardpointSlotSnapshot,
    attached: Option<&str>,
) -> Option<String> {
    if state.slot == Some(snapshot.slot) {
        if let Some(prior) = &state.prior_working_model_id {
            if Some(prior.as_str()) != attached {
                return Some(prior.clone());
            }
        }
    }
    if let Some(prior) = &snapshot.prior_working_model_id {
        if Some(prior.as_str()) != attached {
            return Some(prior.clone());
        }
    }
    attached.map(str::to_string)
}

fn guard_applying_outcome(
    state: &HardpointTransitionState,
    slot: Option<HardpointSlotKind>,
) -> Option<HardpointTransitionError> {
    if state.phase != HardpointTransitionPhase::Transitioning {
        return Some(
            HardpointTransitionError::new(
                HardpointTransitionErrorCode::InvalidPhase,
                format!(
                    "invalid transition phase: expected transitioning, found {}",
                    state.phase.label()
                ),
            )
            .with_expected("transitioning"),
        );
    }
    if let Some(incoming) = slot {
        if Some(incoming) != state.slot {
            let active = state.slot.map_or("none", HardpointSlotKind::as_str);
            return Some(
                HardpointTransitionError::new(
                    HardpointTransitionErrorCode::InvalidPhase,
                    format!("outcome slot {incoming} does not match active slot {active}"),
                )
                .with_expected(active),
            );
        }
    }
    None
}

fn update_attached_options(
    options: &[HardpointModelOption],
    attached_id: &str,
) -> Vec<HardpointModelOption> {
    options
        .iter()
        .cloned()
        .map(|mut opt| {
            opt.is_attached = opt.model_id == attached_id;
            opt
        })
        .collect()
}

pub fn reduce_hardpoint_transition(
    state: &HardpointTransitionState,
    action: HardpointTransitionAction,
) -> HardpointTransitionState {
    match action {
        HardpointTransitionAction::OpenSlot { snapshot } => handle_open_slot(state, snapshot),
        HardpointTransitionAction::SelectCandidate { model_id } => {
            handle_select_candidate(state, model_id)
        }
        HardpointTransitionAction::Preview => handle_preview(state),
        HardpointTransitionAction::RequestConfirm => handle_request_confirm(state),
        HardpointTransitionAction::Confirm {
            confirm_phrase,
            in_flight_slot,
        } => handle_confirm(state, &confirm_phrase, in_flight_slot),
        HardpointTransitionAction::ApplyCommitted {
            applied_model_id,
            probe_ms,
            note,
            slot,
        } => handle_apply_committed(state, applied_model_id, probe_ms, note, slot),
        HardpointTransitionAction::ApplyAutoRolledBack {
            reason,
            restored_model_id,
            slot,
        } => handle_apply_auto_rolled_back(state, reason, restored_model_id, slot),
        HardpointTransitionAction::ApplyFailed { reason, slot } => {
            handle_apply_failed(state, reason, slot)
        }
        HardpointTransitionAction::RequestRollback => handle_request_rollback(state),
        HardpointTransitionAction::Cancel => handle_cancel(state),
    }
}

fn handle_open_slot(
    state: &HardpointTransitionState,
    snapshot: HardpointSlotSnapshot,
) -> HardpointTransitionState {
    if let Some(err) = guard_not_transitioning(state) {
        return with_error(state, err);
    }
    for opt in &snapshot.options {
        if !is_valid_model_id(&opt.model_id) {
            return with_error(
                state,
                HardpointTransitionError::new(
                    HardpointTransitionErrorCode::InvalidModelId,
                    format!("invalid model id: {}", opt.model_id),
                )
                .with_model_id(&opt.model_id),
            );
        }
        if let Some(digest) = &opt.pinned_digest {
            if !is_valid_sha256_digest(digest) {
                return with_error(
                    state,
                    HardpointTransitionError::new(
                        HardpointTransitionErrorCode::InvalidDigest,
                        format!("invalid sha256 digest for model {}", opt.model_id),
                    )
                    .with_model_id(&opt.model_id),
                );
            }
        }
    }
    if let Some(attached) = &snapshot.attached_model_id {
        if !is_valid_model_id(attached) {
            return with_error(
                state,
                HardpointTransitionError::new(
                    HardpointTransitionErrorCode::InvalidModelId,
                    format!("invalid model id: {attached}"),
                )
                .with_model_id(attached),
            );
        }
    }
    if let Some(prior) = &snapshot.prior_working_model_id {
        if !is_valid_model_id(prior) {
            return with_error(
                state,
                HardpointTransitionError::new(
                    HardpointTransitionErrorCode::InvalidModelId,
                    format!("invalid model id: {prior}"),
                )
                .with_model_id(prior),
            );
        }
    }
    let attached = snapshot.attached_model_id.clone().or_else(|| {
        snapshot
            .options
            .iter()
            .find(|o| o.is_attached)
            .map(|o| o.model_id.clone())
    });
    let prior = resolve_preserved_prior(state, &snapshot, attached.as_deref());
    let mut next = state.clone();
    next.slot = Some(snapshot.slot);
    next.phase = HardpointTransitionPhase::SelectingModel;
    next.attached_model_id = attached;
    next.prior_working_model_id = prior;
    next.options = snapshot.options;
    next.selected_model_id = None;
    next.preview = None;
    next.last_error = None;
    next.last_note = None;
    next.last_probe_ms = None;
    next
}

fn handle_select_candidate(
    state: &HardpointTransitionState,
    model_id: String,
) -> HardpointTransitionState {
    if let Some(err) = guard_not_transitioning(state) {
        return with_error(state, err);
    }
    let Some(slot) = state.slot else {
        return with_error(
            state,
            HardpointTransitionError::new(
                HardpointTransitionErrorCode::SlotNotOpen,
                "no hardpoint slot is open",
            ),
        );
    };
    if !is_valid_model_id(&model_id) {
        return with_error(
            state,
            HardpointTransitionError::new(
                HardpointTransitionErrorCode::InvalidModelId,
                format!("invalid model id: {model_id}"),
            )
            .with_model_id(&model_id),
        );
    }
    if let Err(err) = find_and_validate_candidate(state, slot, &model_id) {
        return with_error(state, err);
    }
    let mut next = state.clone();
    next.selected_model_id = Some(model_id);
    next.preview = None;
    next.last_error = None;
    next.phase = HardpointTransitionPhase::SelectingModel;
    next
}

fn handle_preview(state: &HardpointTransitionState) -> HardpointTransitionState {
    if let Some(err) = guard_not_transitioning(state) {
        return with_error(state, err);
    }
    let Some(slot) = state.slot else {
        return with_error(
            state,
            HardpointTransitionError::new(
                HardpointTransitionErrorCode::SlotNotOpen,
                "no hardpoint slot is open",
            ),
        );
    };
    let Some(selected) = state
        .selected_model_id
        .as_deref()
        .filter(|_| state.phase != HardpointTransitionPhase::Idle)
    else {
        return with_error(
            state,
            HardpointTransitionError::new(
                HardpointTransitionErrorCode::InvalidPhase,
                format!(
                    "invalid transition phase: expected selecting_model, found {}",
                    state.phase.label()
                ),
            )
            .with_expected("selecting_model"),
        );
    };
    let target = match find_and_validate_candidate(state, slot, selected) {
        Ok(opt) => opt,
        Err(err) => return with_error(state, err),
    };
    let preview = build_preview(state, slot, target, false);
    let mut next = state.clone();
    next.preview = Some(preview);
    next.last_error = None;
    next.phase = HardpointTransitionPhase::Previewing;
    next
}

fn handle_request_confirm(state: &HardpointTransitionState) -> HardpointTransitionState {
    if let Some(err) = guard_not_transitioning(state) {
        return with_error(state, err);
    }
    let can_move = matches!(
        state.phase,
        HardpointTransitionPhase::Previewing | HardpointTransitionPhase::ConfirmPending
    ) && state.preview.is_some();
    if !can_move {
        return with_error(
            state,
            HardpointTransitionError::new(
                HardpointTransitionErrorCode::InvalidPhase,
                format!(
                    "invalid transition phase: expected previewing, found {}",
                    state.phase.label()
                ),
            )
            .with_expected("previewing"),
        );
    }
    let mut next = state.clone();
    next.phase = HardpointTransitionPhase::ConfirmPending;
    next.last_error = None;
    next
}

fn handle_confirm(
    state: &HardpointTransitionState,
    confirm_phrase: &str,
    in_flight_slot: Option<HardpointSlotKind>,
) -> HardpointTransitionState {
    if let Some(err) = guard_not_transitioning(state) {
        return with_error(state, err);
    }
    if let Some(active) = in_flight_slot {
        return with_error(
            state,
            HardpointTransitionError::new(
                HardpointTransitionErrorCode::TransitionInProgress,
                format!("transition already in progress for hardpoint {active}"),
            )
            .with_slot(active),
        );
    }
    let Some(slot) = state.slot else {
        return with_error(
            state,
            HardpointTransitionError::new(
                HardpointTransitionErrorCode::SlotNotOpen,
                "no hardpoint slot is open",
            ),
        );
    };
    let valid_phase = matches!(
        state.phase,
        HardpointTransitionPhase::Previewing | HardpointTransitionPhase::ConfirmPending
    );
    let Some(preview) = state.preview.as_ref().filter(|_| valid_phase) else {
        return with_error(
            state,
            HardpointTransitionError::new(
                HardpointTransitionErrorCode::InvalidPhase,
                format!(
                    "invalid transition phase: expected previewing or confirm_pending, found {}",
                    state.phase.label()
                ),
            )
            .with_expected("previewing or confirm_pending"),
        );
    };
    if let Err(err) = find_and_validate_candidate(state, slot, &preview.target_model_id) {
        return with_error(state, err);
    }
    if confirm_phrase.trim() != preview.confirm_phrase {
        let mut next = state.clone();
        next.phase = HardpointTransitionPhase::ConfirmPending;
        next.last_error = Some(
            HardpointTransitionError::new(
                HardpointTransitionErrorCode::ConfirmPhraseMismatch,
                format!(
                    "confirmation phrase must match '{}'",
                    preview.confirm_phrase
                ),
            )
            .with_expected(&preview.confirm_phrase),
        );
        return next;
    }
    let mut next = state.clone();
    next.prior_working_model_id = state
        .attached_model_id
        .clone()
        .or_else(|| state.prior_working_model_id.clone());
    next.last_error = None;
    next.phase = HardpointTransitionPhase::Transitioning;
    next.active_transition_slot = Some(slot);
    next
}

fn handle_apply_committed(
    state: &HardpointTransitionState,
    applied_model_id: String,
    probe_ms: Option<u32>,
    note: Option<String>,
    slot: Option<HardpointSlotKind>,
) -> HardpointTransitionState {
    if let Some(err) = guard_applying_outcome(state, slot) {
        return with_error(state, err);
    }
    if !is_valid_model_id(&applied_model_id) {
        return with_error(
            state,
            HardpointTransitionError::new(
                HardpointTransitionErrorCode::InvalidModelId,
                format!("invalid model id: {applied_model_id}"),
            )
            .with_model_id(&applied_model_id),
        );
    }
    let prior = state
        .attached_model_id
        .clone()
        .filter(|prev| prev != &applied_model_id)
        .or_else(|| state.prior_working_model_id.clone());
    let mut next = state.clone();
    next.options = update_attached_options(&state.options, &applied_model_id);
    next.attached_model_id = Some(applied_model_id);
    next.prior_working_model_id = prior;
    next.selected_model_id = None;
    next.preview = None;
    next.last_probe_ms = probe_ms;
    next.last_note = note;
    next.last_error = None;
    next.transition_count = state.transition_count.saturating_add(1);
    next.phase = HardpointTransitionPhase::Committed;
    next.active_transition_slot = None;
    next
}

fn handle_apply_auto_rolled_back(
    state: &HardpointTransitionState,
    reason: String,
    restored_model_id: String,
    slot: Option<HardpointSlotKind>,
) -> HardpointTransitionState {
    if let Some(err) = guard_applying_outcome(state, slot) {
        return with_error(state, err);
    }
    if !is_valid_model_id(&restored_model_id) {
        return with_error(
            state,
            HardpointTransitionError::new(
                HardpointTransitionErrorCode::InvalidModelId,
                format!("invalid model id: {restored_model_id}"),
            )
            .with_model_id(&restored_model_id),
        );
    }
    let mut next = state.clone();
    next.options = update_attached_options(&state.options, &restored_model_id);
    next.attached_model_id = Some(restored_model_id.clone());
    next.prior_working_model_id = Some(restored_model_id.clone());
    next.preview = None;
    next.last_error = Some(
        HardpointTransitionError::new(HardpointTransitionErrorCode::AutoRolledBack, reason)
            .with_model_id(restored_model_id),
    );
    next.last_note = Some("Restored prior working model automatically.".to_string());
    next.phase = HardpointTransitionPhase::RolledBack;
    next.active_transition_slot = None;
    next
}

fn handle_apply_failed(
    state: &HardpointTransitionState,
    reason: String,
    slot: Option<HardpointSlotKind>,
) -> HardpointTransitionState {
    if let Some(err) = guard_applying_outcome(state, slot) {
        return with_error(state, err);
    }
    let mut next = state.clone();
    next.last_error = Some(HardpointTransitionError::new(
        HardpointTransitionErrorCode::TransitionFailed,
        reason,
    ));
    next.phase = HardpointTransitionPhase::Failed;
    next.active_transition_slot = None;
    next
}

fn handle_request_rollback(state: &HardpointTransitionState) -> HardpointTransitionState {
    if let Some(err) = guard_not_transitioning(state) {
        return with_error(state, err);
    }
    let Some(slot) = state.slot else {
        return with_error(
            state,
            HardpointTransitionError::new(
                HardpointTransitionErrorCode::SlotNotOpen,
                "no hardpoint slot is open",
            ),
        );
    };
    let Some(target_id) = state
        .prior_working_model_id
        .as_deref()
        .filter(|prior| Some(*prior) != state.attached_model_id.as_deref())
    else {
        return with_error(
            state,
            HardpointTransitionError::new(
                HardpointTransitionErrorCode::NoRollbackTarget,
                format!("no prior working model recorded to roll back {slot}"),
            )
            .with_slot(slot),
        );
    };
    let target = match find_and_validate_candidate(state, slot, target_id) {
        Ok(opt) => opt,
        Err(err) => return with_error(state, err),
    };
    let preview = build_preview(state, slot, target, true);
    let mut next = state.clone();
    next.selected_model_id = Some(target_id.to_string());
    next.preview = Some(preview);
    next.last_error = None;
    next.phase = HardpointTransitionPhase::ConfirmPending;
    next
}

fn handle_cancel(state: &HardpointTransitionState) -> HardpointTransitionState {
    if let Some(err) = guard_not_transitioning(state) {
        return with_error(state, err);
    }
    let mut next = state.clone();
    next.selected_model_id = None;
    next.preview = None;
    next.last_error = None;
    next.last_note = None;
    next.phase = HardpointTransitionPhase::Idle;
    next
}

pub fn can_rollback_hardpoint(state: &HardpointTransitionState) -> bool {
    state.phase != HardpointTransitionPhase::Transitioning
        && state.slot.is_some()
        && state
            .prior_working_model_id
            .as_deref()
            .is_some_and(|prior| Some(prior) != state.attached_model_id.as_deref())
}
