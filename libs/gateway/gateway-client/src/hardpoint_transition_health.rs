use serde::{Deserialize, Serialize};

use super::{
    can_rollback_hardpoint, HardpointBadgeTone, HardpointBadgeView, HardpointPinStatus,
    HardpointSlotKind, HardpointTransitionErrorCode, HardpointTransitionPhase,
    HardpointTransitionReceipt, HardpointTransitionState,
};

pub const DEFAULT_HEALTH_RECENT_WINDOW: usize = 6;
pub const MAX_HEALTH_RECEIPTS: usize = 64;
pub const DEFAULT_FLAP_THRESHOLD: usize = 2;
pub const MAX_FLAP_THRESHOLD: usize = 16;

pub const HARDPOINT_HEALTH_STATUSES: [HardpointHealthStatus; 5] = [
    HardpointHealthStatus::Healthy,
    HardpointHealthStatus::Transitioning,
    HardpointHealthStatus::RollbackInProgress,
    HardpointHealthStatus::Degraded,
    HardpointHealthStatus::Unhealthy,
];

pub const HARDPOINT_ADVISOR_ACTIONS: [HardpointAdvisorAction; 4] = [
    HardpointAdvisorAction::Stay,
    HardpointAdvisorAction::Retry,
    HardpointAdvisorAction::Rollback,
    HardpointAdvisorAction::Inspect,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HardpointHealthStatus {
    Healthy,
    Transitioning,
    RollbackInProgress,
    Degraded,
    Unhealthy,
}

impl HardpointHealthStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Transitioning => "transitioning",
            Self::RollbackInProgress => "rollback_in_progress",
            Self::Degraded => "degraded",
            Self::Unhealthy => "unhealthy",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Transitioning => "transitioning",
            Self::RollbackInProgress => "rollback in progress",
            Self::Degraded => "degraded",
            Self::Unhealthy => "unhealthy",
        }
    }

    pub const fn badge(self) -> HardpointBadgeView {
        let tone = match self {
            Self::Healthy => HardpointBadgeTone::Ok,
            Self::Transitioning => HardpointBadgeTone::Pending,
            Self::RollbackInProgress | Self::Degraded => HardpointBadgeTone::Warn,
            Self::Unhealthy => HardpointBadgeTone::Bad,
        };
        HardpointBadgeView {
            label: self.label(),
            tone,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HardpointAdvisorAction {
    Stay,
    Retry,
    Rollback,
    Inspect,
}

impl HardpointAdvisorAction {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stay => "stay",
            Self::Retry => "retry",
            Self::Rollback => "rollback",
            Self::Inspect => "inspect",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HardpointSlotHealthOptions {
    pub recent_window: usize,
    pub flap_threshold: usize,
    pub rollback_in_progress: bool,
    pub slot_degraded: bool,
    pub slot_unhealthy: bool,
}

impl Default for HardpointSlotHealthOptions {
    fn default() -> Self {
        Self {
            recent_window: DEFAULT_HEALTH_RECENT_WINDOW,
            flap_threshold: DEFAULT_FLAP_THRESHOLD,
            rollback_in_progress: false,
            slot_degraded: false,
            slot_unhealthy: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HardpointSlotHealthSummary {
    pub slot: Option<HardpointSlotKind>,
    pub slot_label: &'static str,
    pub status: HardpointHealthStatus,
    pub status_badge: HardpointBadgeView,
    pub recommended_action: HardpointAdvisorAction,
    pub rollback_in_progress: bool,
    pub flapping: bool,
    pub recent_receipt_count: usize,
    pub recent_failure_count: usize,
    pub recent_rollback_count: usize,
    pub consecutive_failure_count: usize,
    pub rollback_available: bool,
    pub rollback_target_model_id: Option<String>,
    pub attached_model_id: Option<String>,
    pub reasons: Vec<String>,
    pub advice: String,
}

struct ReceiptMetrics {
    recent_receipt_count: usize,
    recent_failure_count: usize,
    recent_rollback_count: usize,
    consecutive_failure_count: usize,
    last_receipt_failed: bool,
    last_receipt_auto_rolled_back: bool,
    flapping: bool,
}

fn receipt_slot(receipt: &HardpointTransitionReceipt) -> Option<HardpointSlotKind> {
    match receipt {
        HardpointTransitionReceipt::Committed { slot, .. }
        | HardpointTransitionReceipt::AutoRolledBack { slot, .. }
        | HardpointTransitionReceipt::Failed { slot, .. } => *slot,
    }
}

fn is_failure_receipt(receipt: &HardpointTransitionReceipt) -> bool {
    matches!(
        receipt,
        HardpointTransitionReceipt::Failed { .. }
            | HardpointTransitionReceipt::AutoRolledBack { .. }
    )
}

fn compute_receipt_metrics(
    slot: Option<HardpointSlotKind>,
    receipts: &[HardpointTransitionReceipt],
    window: usize,
    flap_threshold: usize,
) -> ReceiptMetrics {
    let matching: Vec<&HardpointTransitionReceipt> = receipts
        .iter()
        .filter(|r| match (slot, receipt_slot(r)) {
            (Some(s), Some(rs)) => s == rs,
            _ => true,
        })
        .collect();
    let keep = window.clamp(1, MAX_HEALTH_RECEIPTS);
    let start = matching.len().saturating_sub(keep);
    let recent = &matching[start..];

    let recent_receipt_count = recent.len();
    let recent_rollback_count = recent
        .iter()
        .filter(|r| matches!(r, HardpointTransitionReceipt::AutoRolledBack { .. }))
        .count();
    let recent_failure_count = recent.iter().filter(|r| is_failure_receipt(r)).count();
    let consecutive_failure_count = recent
        .iter()
        .rev()
        .take_while(|r| is_failure_receipt(r))
        .count();
    let last_receipt_failed = matches!(
        recent.last(),
        Some(HardpointTransitionReceipt::Failed { .. })
    );
    let last_receipt_auto_rolled_back = matches!(
        recent.last(),
        Some(HardpointTransitionReceipt::AutoRolledBack { .. })
    );
    let threshold = flap_threshold.clamp(2, MAX_FLAP_THRESHOLD);
    let flapping = recent_rollback_count >= threshold
        || (recent_rollback_count >= 1 && recent_failure_count >= threshold)
        || consecutive_failure_count >= threshold
        || recent_failure_count >= threshold.saturating_add(1);

    ReceiptMetrics {
        recent_receipt_count,
        recent_failure_count,
        recent_rollback_count,
        consecutive_failure_count,
        last_receipt_failed,
        last_receipt_auto_rolled_back,
        flapping,
    }
}

struct AttachedFlags {
    missing_attached: bool,
    digest_mismatch: bool,
    incompatible: bool,
    unpinned: bool,
}

fn inspect_attached(state: &HardpointTransitionState) -> AttachedFlags {
    let attached_opt = state.options.iter().find(|opt| {
        opt.is_attached || state.attached_model_id.as_deref() == Some(opt.model_id.as_str())
    });
    AttachedFlags {
        missing_attached: state.slot.is_some() && state.attached_model_id.is_none(),
        digest_mismatch: attached_opt
            .is_some_and(|opt| opt.pin_status == HardpointPinStatus::DigestMismatch),
        incompatible: attached_opt.is_some_and(|opt| !opt.compatible),
        unpinned: attached_opt.is_some_and(|opt| opt.pin_status == HardpointPinStatus::Unpinned),
    }
}

fn detect_rollback_in_progress(state: &HardpointTransitionState, explicit: bool) -> bool {
    explicit
        || (state.phase == HardpointTransitionPhase::Transitioning
            && state
                .preview
                .as_ref()
                .is_some_and(|p| p.confirm_phrase.starts_with("rollback ")))
}

fn collect_reasons(
    state: &HardpointTransitionState,
    metrics: &ReceiptMetrics,
    attached: &AttachedFlags,
    options: HardpointSlotHealthOptions,
    rollback_in_progress: bool,
    transitioning: bool,
) -> Vec<String> {
    let mut reasons = Vec::new();
    if rollback_in_progress {
        reasons.push("rollback transition is currently in progress".to_string());
    } else if transitioning {
        reasons.push("model transition is currently in progress".to_string());
    }
    if metrics.flapping {
        reasons.push(format!(
            "repeated recent failures or rollback flapping ({} failure(s), {} auto-rollback(s) in last {} receipt(s))",
            metrics.recent_failure_count,
            metrics.recent_rollback_count,
            metrics.recent_receipt_count
        ));
    }
    if options.slot_unhealthy {
        reasons.push("slot reported unhealthy by runtime health probe".to_string());
    }
    if attached.missing_attached {
        reasons.push("no model is currently attached to this slot".to_string());
    }
    if attached.digest_mismatch {
        reasons.push("attached model failed digest pin verification".to_string());
    }
    if attached.incompatible {
        reasons.push("attached model is incompatible with the slot contract".to_string());
    }
    if options.slot_degraded {
        reasons.push("slot reported degraded health".to_string());
    }
    if state.phase == HardpointTransitionPhase::Failed || metrics.last_receipt_failed {
        reasons.push("most recent transition attempt failed".to_string());
    }
    if state.phase == HardpointTransitionPhase::RolledBack || metrics.last_receipt_auto_rolled_back
    {
        reasons.push("most recent transition rolled back to the prior model".to_string());
    }
    if attached.unpinned {
        reasons.push("attached model digest is unpinned".to_string());
    }
    if let Some(err) = &state.last_error {
        if !matches!(
            err.code,
            HardpointTransitionErrorCode::TransitionFailed
                | HardpointTransitionErrorCode::AutoRolledBack
        ) {
            reasons.push(format!("last transition error: {}", err.message));
        }
    }
    reasons
}

fn classify_status(
    state: &HardpointTransitionState,
    metrics: &ReceiptMetrics,
    attached: &AttachedFlags,
    options: HardpointSlotHealthOptions,
    rollback_in_progress: bool,
    transitioning: bool,
) -> HardpointHealthStatus {
    if rollback_in_progress {
        HardpointHealthStatus::RollbackInProgress
    } else if transitioning {
        HardpointHealthStatus::Transitioning
    } else if options.slot_unhealthy
        || attached.missing_attached
        || attached.digest_mismatch
        || attached.incompatible
        || metrics.flapping
    {
        HardpointHealthStatus::Unhealthy
    } else if options.slot_degraded
        || state.phase == HardpointTransitionPhase::Failed
        || state.phase == HardpointTransitionPhase::RolledBack
        || metrics.last_receipt_failed
        || metrics.last_receipt_auto_rolled_back
        || attached.unpinned
        || state.last_error.is_some()
    {
        HardpointHealthStatus::Degraded
    } else {
        HardpointHealthStatus::Healthy
    }
}

fn recommend_action(
    state: &HardpointTransitionState,
    metrics: &ReceiptMetrics,
    attached: &AttachedFlags,
    options: HardpointSlotHealthOptions,
    rollback_in_progress: bool,
    transitioning: bool,
    rollback_available: bool,
) -> HardpointAdvisorAction {
    if rollback_in_progress {
        return HardpointAdvisorAction::Inspect;
    }
    if transitioning {
        return HardpointAdvisorAction::Stay;
    }
    if metrics.flapping {
        return HardpointAdvisorAction::Inspect;
    }
    let broken_attached = options.slot_unhealthy
        || attached.digest_mismatch
        || attached.incompatible
        || attached.missing_attached
        || options.slot_degraded;
    if broken_attached {
        return if rollback_available {
            HardpointAdvisorAction::Rollback
        } else {
            HardpointAdvisorAction::Inspect
        };
    }
    if state.phase == HardpointTransitionPhase::Failed || metrics.last_receipt_failed {
        let non_retryable = state.last_error.as_ref().is_some_and(|err| {
            matches!(
                err.code,
                HardpointTransitionErrorCode::DigestMismatch
                    | HardpointTransitionErrorCode::IncompatibleModel
            )
        });
        return if non_retryable {
            HardpointAdvisorAction::Inspect
        } else {
            HardpointAdvisorAction::Retry
        };
    }
    if state.phase == HardpointTransitionPhase::RolledBack
        || metrics.last_receipt_auto_rolled_back
        || attached.unpinned
        || state.last_error.is_some()
    {
        return HardpointAdvisorAction::Inspect;
    }
    HardpointAdvisorAction::Stay
}

fn build_advice(
    slot_label: &str,
    action: HardpointAdvisorAction,
    rollback_in_progress: bool,
    transitioning: bool,
    flapping: bool,
    rollback_target: Option<&str>,
) -> String {
    match action {
        HardpointAdvisorAction::Stay if transitioning => {
            format!("Wait for the in-flight {slot_label} transition to finish.")
        }
        HardpointAdvisorAction::Stay => {
            format!("{slot_label} is healthy; stay on the current model.")
        }
        HardpointAdvisorAction::Retry => {
            format!("Single {slot_label} transition failed; retry after verifying candidate availability.")
        }
        HardpointAdvisorAction::Rollback => match rollback_target {
            Some(target) => format!("Roll back {slot_label} to prior working model {target}."),
            None => format!("Roll back {slot_label} to its prior working model."),
        },
        HardpointAdvisorAction::Inspect if rollback_in_progress => {
            format!("Wait for {slot_label} rollback to finish and inspect logs before retrying.")
        }
        HardpointAdvisorAction::Inspect if flapping => {
            format!(
                "Stop switching {slot_label}; inspect flapping transition receipts and model logs."
            )
        }
        HardpointAdvisorAction::Inspect => {
            format!(
                "Inspect {slot_label} health, pin status, and recent receipts before switching."
            )
        }
    }
}

pub fn hardpoint_slot_health_summary(
    state: &HardpointTransitionState,
    receipts: &[HardpointTransitionReceipt],
) -> HardpointSlotHealthSummary {
    hardpoint_slot_health_summary_with_options(
        state,
        receipts,
        HardpointSlotHealthOptions::default(),
    )
}

pub fn hardpoint_slot_health_summary_with_options(
    state: &HardpointTransitionState,
    receipts: &[HardpointTransitionReceipt],
    options: HardpointSlotHealthOptions,
) -> HardpointSlotHealthSummary {
    let slot_label = state.slot.map_or("Hardpoint", HardpointSlotKind::label);
    let metrics = compute_receipt_metrics(
        state.slot,
        receipts,
        options.recent_window,
        options.flap_threshold,
    );
    let attached = inspect_attached(state);
    let rollback_in_progress = detect_rollback_in_progress(state, options.rollback_in_progress);
    let transitioning =
        !rollback_in_progress && state.phase == HardpointTransitionPhase::Transitioning;
    let rollback_available = !rollback_in_progress && can_rollback_hardpoint(state);
    let rollback_target_model_id = rollback_available
        .then(|| state.prior_working_model_id.clone())
        .flatten();
    let status = classify_status(
        state,
        &metrics,
        &attached,
        options,
        rollback_in_progress,
        transitioning,
    );
    let recommended_action = recommend_action(
        state,
        &metrics,
        &attached,
        options,
        rollback_in_progress,
        transitioning,
        rollback_available,
    );
    let reasons = collect_reasons(
        state,
        &metrics,
        &attached,
        options,
        rollback_in_progress,
        transitioning,
    );
    let advice = build_advice(
        slot_label,
        recommended_action,
        rollback_in_progress,
        transitioning,
        metrics.flapping,
        rollback_target_model_id.as_deref(),
    );

    HardpointSlotHealthSummary {
        slot: state.slot,
        slot_label,
        status,
        status_badge: status.badge(),
        recommended_action,
        rollback_in_progress,
        flapping: metrics.flapping,
        recent_receipt_count: metrics.recent_receipt_count,
        recent_failure_count: metrics.recent_failure_count,
        recent_rollback_count: metrics.recent_rollback_count,
        consecutive_failure_count: metrics.consecutive_failure_count,
        rollback_available,
        rollback_target_model_id,
        attached_model_id: state.attached_model_id.clone(),
        reasons,
        advice,
    }
}
