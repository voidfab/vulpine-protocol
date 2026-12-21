use super::{
    can_rollback_hardpoint, HardpointBadgeTone, HardpointModelOption, HardpointPinStatus,
    HardpointSlotKind, HardpointTransitionErrorCode, HardpointTransitionPhase,
    HardpointTransitionRisk, HardpointTransitionState,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HardpointBadgeView {
    pub label: &'static str,
    pub tone: HardpointBadgeTone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HardpointPinBadgeView {
    pub status: HardpointPinStatus,
    pub label: &'static str,
    pub tone: HardpointBadgeTone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HardpointRiskBadgeView {
    pub risk: HardpointTransitionRisk,
    pub label: &'static str,
    pub tone: HardpointBadgeTone,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HardpointModelOptionView {
    pub model_id: String,
    pub provider: String,
    pub runtime: String,
    pub footprint_summary: String,
    pub pin_status: HardpointPinStatus,
    pub selectable: bool,
    pub selected: bool,
    pub attached: bool,
    pub badge: HardpointBadgeView,
    pub blocked_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HardpointButtonState {
    pub enabled: bool,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HardpointRollbackButtonState {
    pub enabled: bool,
    pub label: String,
    pub target_model_id: Option<String>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HardpointTransitionButtonsView {
    pub select_candidate: HardpointButtonState,
    pub preview: HardpointButtonState,
    pub confirm: HardpointButtonState,
    pub rollback: HardpointRollbackButtonState,
    pub cancel: HardpointButtonState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HardpointTransitionView {
    pub slot: Option<HardpointSlotKind>,
    pub slot_label: &'static str,
    pub takes_effect: Option<&'static str>,
    pub phase: HardpointTransitionPhase,
    pub phase_badge: HardpointBadgeView,
    pub summary: String,
    pub attached_model_id: Option<String>,
    pub selected_model_id: Option<String>,
    pub rollback_target_model_id: Option<String>,
    pub pin_badge: Option<HardpointPinBadgeView>,
    pub risk_badge: Option<HardpointRiskBadgeView>,
    pub confirmation_prompt: Option<String>,
    pub confirm_phrase: Option<String>,
    pub confirm_input_matches: bool,
    pub diff_lines: Vec<String>,
    pub warnings: Vec<String>,
    pub options: Vec<HardpointModelOptionView>,
    pub buttons: HardpointTransitionButtonsView,
    pub error_code: Option<HardpointTransitionErrorCode>,
    pub error_message: Option<String>,
    pub note: Option<String>,
    pub is_locked: bool,
}

fn pin_badge_for(status: HardpointPinStatus) -> HardpointPinBadgeView {
    let tone = match status {
        HardpointPinStatus::Pinned => HardpointBadgeTone::Ok,
        HardpointPinStatus::Unpinned => HardpointBadgeTone::Warn,
        HardpointPinStatus::DigestMismatch => HardpointBadgeTone::Bad,
    };
    HardpointPinBadgeView {
        status,
        label: status.label(),
        tone,
    }
}

fn risk_badge_for(risk: HardpointTransitionRisk) -> HardpointRiskBadgeView {
    HardpointRiskBadgeView {
        risk,
        label: risk.label(),
        tone: if risk == HardpointTransitionRisk::Elevated {
            HardpointBadgeTone::Warn
        } else {
            HardpointBadgeTone::Ok
        },
    }
}

fn summary_for_state(state: &HardpointTransitionState) -> String {
    let Some(slot) = state.slot else {
        return "Select a hardpoint slot to inspect and transition its attached model.".to_string();
    };
    let slot_label = slot.label();
    let attached = state.attached_model_id.as_deref().unwrap_or("none");
    let target = state
        .preview
        .as_ref()
        .map_or("candidate", |p| p.target_model_id.as_str());
    match state.phase {
        HardpointTransitionPhase::Idle => format!("{slot_label} is idle on {attached}."),
        HardpointTransitionPhase::SelectingModel => {
            format!("{slot_label} is attached to {attached}; choose an eligible model.")
        }
        HardpointTransitionPhase::Previewing => {
            format!("Previewing {slot_label} switch from {attached} to {target}.")
        }
        HardpointTransitionPhase::ConfirmPending => {
            format!("Confirmation required to move {slot_label} from {attached} to {target}.")
        }
        HardpointTransitionPhase::Transitioning => {
            format!("Transitioning {slot_label} to {target}; slot locked.")
        }
        HardpointTransitionPhase::Committed => {
            format!("{slot_label} now uses {attached}; rollback target preserved.")
        }
        HardpointTransitionPhase::RolledBack => {
            format!("{slot_label} rolled back to {attached}.")
        }
        HardpointTransitionPhase::Failed => {
            format!("{slot_label} transition failed; {attached} remains attached.")
        }
    }
}

fn build_option_view(
    opt: &HardpointModelOption,
    selected_model_id: Option<&str>,
) -> HardpointModelOptionView {
    let selected = selected_model_id == Some(opt.model_id.as_str());
    let (selectable, badge, blocked_reason) = if opt.is_attached {
        (
            false,
            HardpointBadgeView {
                label: "attached",
                tone: HardpointBadgeTone::Ok,
            },
            Some("already attached".to_string()),
        )
    } else if opt.pin_status == HardpointPinStatus::DigestMismatch {
        (
            false,
            HardpointBadgeView {
                label: "blocked: digest",
                tone: HardpointBadgeTone::Bad,
            },
            Some("failed digest pin verification".to_string()),
        )
    } else if !opt.compatible {
        (
            false,
            HardpointBadgeView {
                label: "blocked: compat",
                tone: HardpointBadgeTone::Bad,
            },
            Some(
                opt.incompatibility_reason
                    .clone()
                    .unwrap_or_else(|| "incompatible with hardpoint contract".to_string()),
            ),
        )
    } else {
        let tone = if selected {
            HardpointBadgeTone::Active
        } else if opt.pin_status == HardpointPinStatus::Unpinned {
            HardpointBadgeTone::Warn
        } else {
            HardpointBadgeTone::Idle
        };
        (
            true,
            HardpointBadgeView {
                label: opt.pin_status.label(),
                tone,
            },
            None,
        )
    };
    HardpointModelOptionView {
        model_id: opt.model_id.clone(),
        provider: opt.provider.clone(),
        runtime: opt.runtime.clone(),
        footprint_summary: opt.footprint_summary.clone(),
        pin_status: opt.pin_status,
        selectable,
        selected,
        attached: opt.is_attached,
        badge,
        blocked_reason,
    }
}

fn btn(enabled: bool, reason: Option<&str>) -> HardpointButtonState {
    HardpointButtonState {
        enabled,
        reason: reason.map(str::to_string),
    }
}

fn build_buttons_view(
    state: &HardpointTransitionState,
    confirm_input_matches: bool,
) -> HardpointTransitionButtonsView {
    let locked = state.phase == HardpointTransitionPhase::Transitioning;
    let select_candidate = if locked {
        btn(false, Some("transition in progress"))
    } else if state.slot.is_none() {
        btn(false, Some("open a hardpoint slot first"))
    } else {
        btn(true, None)
    };
    let preview = if locked {
        btn(false, Some("transition in progress"))
    } else if matches!(
        state.phase,
        HardpointTransitionPhase::SelectingModel | HardpointTransitionPhase::Failed
    ) && state.selected_model_id.is_some()
    {
        btn(true, None)
    } else {
        btn(false, Some("select an eligible candidate first"))
    };
    let confirm = if locked {
        btn(false, Some("transition in progress"))
    } else if !matches!(
        state.phase,
        HardpointTransitionPhase::Previewing | HardpointTransitionPhase::ConfirmPending
    ) || state.preview.is_none()
    {
        btn(false, Some("preview required before confirming"))
    } else if !confirm_input_matches {
        btn(false, Some("enter the exact confirmation phrase"))
    } else {
        btn(true, None)
    };
    let rollback = if locked {
        HardpointRollbackButtonState {
            enabled: false,
            label: "Rollback".to_string(),
            target_model_id: None,
            reason: Some("transition in progress".to_string()),
        }
    } else if let Some(target) = state
        .prior_working_model_id
        .as_ref()
        .filter(|_| can_rollback_hardpoint(state))
    {
        HardpointRollbackButtonState {
            enabled: true,
            label: format!("Rollback to {target}"),
            target_model_id: Some(target.clone()),
            reason: None,
        }
    } else {
        HardpointRollbackButtonState {
            enabled: false,
            label: "Rollback".to_string(),
            target_model_id: None,
            reason: Some("no prior working model to restore".to_string()),
        }
    };
    let cancel = if locked {
        btn(false, Some("transition in progress"))
    } else if state.phase == HardpointTransitionPhase::Idle {
        btn(false, Some("already idle"))
    } else {
        btn(true, None)
    };
    HardpointTransitionButtonsView {
        select_candidate,
        preview,
        confirm,
        rollback,
        cancel,
    }
}

pub fn select_hardpoint_transition_view(
    state: &HardpointTransitionState,
    confirm_input: &str,
) -> HardpointTransitionView {
    let (
        risk_badge,
        confirmation_prompt,
        confirm_phrase,
        confirm_input_matches,
        diff_lines,
        warnings,
    ) = match &state.preview {
        Some(preview) => {
            let phrase = preview.confirm_phrase.clone();
            let matches = confirm_input.trim() == phrase;
            (
                Some(risk_badge_for(preview.risk)),
                Some(format!("Type \"{phrase}\" to confirm.")),
                Some(phrase),
                matches,
                preview.diff_lines.clone(),
                preview.warnings.clone(),
            )
        }
        None => (None, None, None, false, Vec::new(), Vec::new()),
    };
    let pin_badge = state
        .preview
        .as_ref()
        .map(|p| pin_badge_for(p.pin_status))
        .or_else(|| {
            state
                .selected_model_id
                .as_deref()
                .and_then(|id| state.options.iter().find(|opt| opt.model_id == id))
                .map(|opt| pin_badge_for(opt.pin_status))
        });
    let rollback_target_model_id = can_rollback_hardpoint(state)
        .then(|| state.prior_working_model_id.clone())
        .flatten();
    HardpointTransitionView {
        slot: state.slot,
        slot_label: state.slot.map_or("Hardpoint", HardpointSlotKind::label),
        takes_effect: state.slot.map(HardpointSlotKind::takes_effect),
        phase: state.phase,
        phase_badge: state.phase.badge(),
        summary: summary_for_state(state),
        attached_model_id: state.attached_model_id.clone(),
        selected_model_id: state.selected_model_id.clone(),
        rollback_target_model_id,
        pin_badge,
        risk_badge,
        confirmation_prompt,
        confirm_phrase,
        confirm_input_matches,
        diff_lines,
        warnings,
        options: state
            .options
            .iter()
            .map(|opt| build_option_view(opt, state.selected_model_id.as_deref()))
            .collect(),
        buttons: build_buttons_view(state, confirm_input_matches),
        error_code: state.last_error.as_ref().map(|e| e.code),
        error_message: state.last_error.as_ref().map(|e| e.message.clone()),
        note: state.last_note.clone(),
        is_locked: state.phase == HardpointTransitionPhase::Transitioning,
    }
}
