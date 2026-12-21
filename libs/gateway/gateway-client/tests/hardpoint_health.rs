use serde_json::json;
use vulpine_client::hardpoint_transition::*;

const VALID_DIGEST_A: &str =
    "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const VALID_DIGEST_B: &str =
    "sha256:fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

fn sample_snapshot(slot: HardpointSlotKind) -> HardpointSlotSnapshot {
    let s = slot.as_str();
    parse_hardpoint_slot_snapshot(&json!({
        "slot": s,
        "attached_model_id": format!("{s}-current-v1"),
        "prior_working_model_id": format!("{s}-prior-v0"),
        "options": [
            {"model_id": format!("{s}-prior-v0"), "provider": "built-in", "runtime": "in_process", "pinned_digest": VALID_DIGEST_A, "pin_status": "pinned", "compatible": true, "is_attached": false},
            {"model_id": format!("{s}-current-v1"), "provider": "pack", "runtime": "mlx_local", "pinned_digest": VALID_DIGEST_B, "pin_status": "pinned", "compatible": true, "is_attached": true},
            {"model_id": format!("{s}-next-v2"), "provider": "pack", "runtime": "mlx_local", "pinned_digest": VALID_DIGEST_B, "pin_status": "pinned", "compatible": true, "is_attached": false}
        ]
    }))
    .unwrap()
}

fn open_state(slot: HardpointSlotKind) -> HardpointTransitionState {
    HardpointTransitionState::new().reduce(HardpointTransitionAction::OpenSlot {
        snapshot: sample_snapshot(slot),
    })
}

fn committed(slot: HardpointSlotKind, id: &str) -> HardpointTransitionReceipt {
    HardpointTransitionReceipt::Committed {
        slot: Some(slot),
        applied_model_id: id.to_string(),
        probe_ms: Some(25),
        note: None,
    }
}

fn auto_rb(slot: HardpointSlotKind, restored: &str) -> HardpointTransitionReceipt {
    HardpointTransitionReceipt::AutoRolledBack {
        slot: Some(slot),
        reason: "probe failed".to_string(),
        restored_model_id: restored.to_string(),
    }
}

fn failed(slot: HardpointSlotKind) -> HardpointTransitionReceipt {
    HardpointTransitionReceipt::Failed {
        slot: Some(slot),
        reason: "worker timeout".to_string(),
    }
}

#[test]
fn healthy_and_transitioning_recommend_stay() {
    let state = open_state(HardpointSlotKind::Tts);
    let healthy = state.health_summary(&[committed(HardpointSlotKind::Tts, "tts-current-v1")]);
    assert_eq!(healthy.status, HardpointHealthStatus::Healthy);
    assert_eq!(healthy.status_badge.tone, HardpointBadgeTone::Ok);
    assert_eq!(healthy.recommended_action, HardpointAdvisorAction::Stay);
    assert!(!healthy.flapping);
    assert!(!healthy.rollback_in_progress);
    assert!(healthy.rollback_available);
    assert_eq!(
        healthy.rollback_target_model_id.as_deref(),
        Some("tts-prior-v0")
    );

    // In-flight forward switch -> transitioning + stay.
    let switching = state
        .reduce(HardpointTransitionAction::SelectCandidate {
            model_id: "tts-next-v2".to_string(),
        })
        .reduce(HardpointTransitionAction::Preview)
        .reduce(HardpointTransitionAction::Confirm {
            confirm_phrase: "switch tts to tts-next-v2".to_string(),
            in_flight_slot: None,
        });
    let in_flight = hardpoint_slot_health_summary(&switching, &[]);
    assert_eq!(in_flight.status, HardpointHealthStatus::Transitioning);
    assert_eq!(in_flight.recommended_action, HardpointAdvisorAction::Stay);
    assert!(!in_flight.rollback_in_progress);
    assert!(!in_flight.rollback_available);
}

#[test]
fn active_rollback_in_progress_detected_from_reducer_and_options() {
    let rolling = open_state(HardpointSlotKind::Stt)
        .reduce(HardpointTransitionAction::RequestRollback)
        .reduce(HardpointTransitionAction::Confirm {
            confirm_phrase: "rollback stt to stt-prior-v0".to_string(),
            in_flight_slot: None,
        });
    let summary = hardpoint_slot_health_summary(&rolling, &[]);
    assert_eq!(summary.status, HardpointHealthStatus::RollbackInProgress);
    assert_eq!(summary.status_badge.label, "rollback in progress");
    assert!(summary.rollback_in_progress);
    assert!(!summary.rollback_available);
    assert_eq!(summary.recommended_action, HardpointAdvisorAction::Inspect);

    let explicit = hardpoint_slot_health_summary_with_options(
        &open_state(HardpointSlotKind::Brain),
        &[],
        HardpointSlotHealthOptions {
            rollback_in_progress: true,
            ..Default::default()
        },
    );
    assert_eq!(explicit.status, HardpointHealthStatus::RollbackInProgress);
    assert!(explicit.rollback_in_progress);
    assert_eq!(explicit.recommended_action, HardpointAdvisorAction::Inspect);
}

#[test]
fn single_failure_recommends_retry_while_flapping_and_repeated_failures_recommend_inspect() {
    let state = open_state(HardpointSlotKind::Tts);

    let single = hardpoint_slot_health_summary(&state, &[failed(HardpointSlotKind::Tts)]);
    assert_eq!(single.status, HardpointHealthStatus::Degraded);
    assert!(!single.flapping);
    assert_eq!(single.recent_failure_count, 1);
    assert_eq!(single.recommended_action, HardpointAdvisorAction::Retry);

    // Two consecutive failures => flapping + unhealthy + inspect.
    let two_fail = hardpoint_slot_health_summary(
        &state,
        &[
            failed(HardpointSlotKind::Tts),
            failed(HardpointSlotKind::Tts),
        ],
    );
    assert_eq!(two_fail.status, HardpointHealthStatus::Unhealthy);
    assert!(two_fail.flapping);
    assert_eq!(two_fail.consecutive_failure_count, 2);
    assert_eq!(two_fail.recommended_action, HardpointAdvisorAction::Inspect);

    // Auto-rollback flap pattern with unrelated slot noise ignored.
    let flap = hardpoint_slot_health_summary(
        &state,
        &[
            auto_rb(HardpointSlotKind::Tts, "tts-prior-v0"),
            failed(HardpointSlotKind::Stt),
            committed(HardpointSlotKind::Tts, "tts-next-v2"),
            auto_rb(HardpointSlotKind::Tts, "tts-prior-v0"),
        ],
    );
    assert_eq!(flap.recent_receipt_count, 3);
    assert_eq!(flap.recent_rollback_count, 2);
    assert!(flap.flapping);
    assert_eq!(flap.status, HardpointHealthStatus::Unhealthy);
    assert_eq!(flap.recommended_action, HardpointAdvisorAction::Inspect);
}

#[test]
fn degraded_or_unhealthy_slot_recommends_rollback_only_when_safe_target_exists() {
    let state = open_state(HardpointSlotKind::Vision);

    // Degraded with valid prior working model => rollback.
    let degraded = hardpoint_slot_health_summary_with_options(
        &state,
        &[],
        HardpointSlotHealthOptions {
            slot_degraded: true,
            ..Default::default()
        },
    );
    assert_eq!(degraded.status, HardpointHealthStatus::Degraded);
    assert_eq!(
        degraded.recommended_action,
        HardpointAdvisorAction::Rollback
    );
    assert!(degraded.advice.contains("vision-prior-v0"));

    // Unhealthy with valid prior working model => rollback.
    let unhealthy = hardpoint_slot_health_summary_with_options(
        &state,
        &[],
        HardpointSlotHealthOptions {
            slot_unhealthy: true,
            ..Default::default()
        },
    );
    assert_eq!(unhealthy.status, HardpointHealthStatus::Unhealthy);
    assert_eq!(
        unhealthy.recommended_action,
        HardpointAdvisorAction::Rollback
    );

    // Unhealthy with NO rollback target => inspect.
    let mut no_rb = state;
    no_rb.prior_working_model_id = None;
    let unhealthy_no_rb = hardpoint_slot_health_summary_with_options(
        &no_rb,
        &[],
        HardpointSlotHealthOptions {
            slot_unhealthy: true,
            ..Default::default()
        },
    );
    assert_eq!(unhealthy_no_rb.status, HardpointHealthStatus::Unhealthy);
    assert!(!unhealthy_no_rb.rollback_available);
    assert_eq!(
        unhealthy_no_rb.recommended_action,
        HardpointAdvisorAction::Inspect
    );
}

#[test]
fn seeded_adversarial_receipt_streams_respect_bounds_and_invariants() {
    let mut seed: u64 = 0x16_ABBA_1234;
    let mut next_u64 = || {
        seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };

    let state = open_state(HardpointSlotKind::Decision);
    for _ in 0..64 {
        let len = usize::try_from(next_u64() % 140).unwrap();
        let mut receipts = Vec::with_capacity(len);
        for _ in 0..len {
            let slot = HARDPOINT_SLOTS[usize::try_from(next_u64() % 6).unwrap()];
            match next_u64() % 3 {
                0 => receipts.push(committed(slot, "decision-current-v1")),
                1 => receipts.push(auto_rb(slot, "decision-prior-v0")),
                _ => receipts.push(failed(slot)),
            }
        }
        let summary = hardpoint_slot_health_summary_with_options(
            &state,
            &receipts,
            HardpointSlotHealthOptions {
                recent_window: usize::try_from(next_u64() % 200).unwrap(),
                flap_threshold: usize::try_from(next_u64() % 32).unwrap(),
                rollback_in_progress: (next_u64() & 1) == 1,
                slot_degraded: (next_u64() & 1) == 1,
                slot_unhealthy: (next_u64() & 1) == 1,
            },
        );
        assert!(summary.recent_receipt_count <= MAX_HEALTH_RECEIPTS);
        assert!(summary.recent_failure_count <= summary.recent_receipt_count);
        assert!(summary.recent_rollback_count <= summary.recent_failure_count);
        assert!(summary.consecutive_failure_count <= summary.recent_failure_count);
        if summary.rollback_in_progress {
            assert_eq!(summary.status, HardpointHealthStatus::RollbackInProgress);
            assert_eq!(summary.recommended_action, HardpointAdvisorAction::Inspect);
        }
        if summary.flapping && !summary.rollback_in_progress {
            assert_eq!(summary.recommended_action, HardpointAdvisorAction::Inspect);
        }
    }
}
