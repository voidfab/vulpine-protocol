use serde_json::json;
use vulpine_client::hardpoint_transition::*;
use vulpine_protocol::{
    AdminDecimalU64, AdminHardpointBind, AdminHardpointImplementation, AdminHardpointSlot,
    AdminHardpoints, AdminOpAnswer, AdminOpOutcome, AdminOpRisk, AdminOpStage, AdminRequest,
};

const VALID_DIGEST_A: &str =
    "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const VALID_DIGEST_B: &str =
    "sha256:fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

fn sample_snapshot(slot: HardpointSlotKind) -> HardpointSlotSnapshot {
    let s = slot.as_str();
    parse_hardpoint_slot_snapshot(&json!({
        "slot": s,
        "options": [
            {"model_id": format!("{s}-current-v1"), "provider": "built-in", "runtime": "in_process", "pinned_digest": VALID_DIGEST_A, "pin_status": "pinned", "compatible": true, "latency_p90_ms": 45, "memory_peak_mb": 320, "is_attached": true},
            {"model_id": format!("{s}-next-v2"), "provider": "pack", "runtime": "mlx_local", "pinned_digest": VALID_DIGEST_B, "pin_status": "pinned", "compatible": true, "latency_p90_ms": 30, "memory_peak_mb": 512, "is_attached": false},
            {"model_id": format!("{s}-unpinned-v3"), "provider": "user", "runtime": "http_sidecar", "pin_status": "unpinned", "compatible": true, "latency_p90_ms": 60, "memory_peak_mb": null, "is_attached": false},
            {"model_id": format!("{s}-bad-digest"), "provider": "pack", "runtime": "mlx_local", "pinned_digest": VALID_DIGEST_B, "pin_status": "digest_mismatch", "compatible": true, "is_attached": false},
            {"model_id": format!("{s}-incompatible"), "provider": "user", "runtime": "gpu_only", "pin_status": "pinned", "compatible": false, "incompatibility_reason": "requires 24GB unified memory", "is_attached": false}
        ]
    }))
    .expect("sample snapshot must parse")
}

fn model_ref(id: &str, digest: Option<&str>) -> RpcModelRef {
    RpcModelRef {
        provider_id: id.into(),
        model_id: id.into(),
        digest: digest.map(str::to_string),
    }
}

#[test]
fn metadata_and_constants_match_ts_twin() {
    assert_eq!(
        HARDPOINT_SLOTS.map(HardpointSlotKind::as_str),
        ["stt", "tts", "brain", "decision", "wake", "vision"]
    );
    assert_eq!(
        HARDPOINT_SLOTS.map(HardpointSlotKind::label),
        [
            "Speech-to-Text",
            "Text-to-Speech",
            "Brain",
            "Decision Router",
            "Wake Detector",
            "Vision"
        ]
    );
    assert_eq!(
        HARDPOINT_PIN_STATUSES.map(HardpointPinStatus::as_str),
        ["pinned", "unpinned", "digest_mismatch"]
    );
    assert_eq!(HARDPOINT_TRANSITION_PHASES.len(), 8);
    assert_eq!(
        HARDPOINT_TRANSITION_RISKS.map(HardpointTransitionRisk::label),
        ["standard", "elevated"]
    );
    assert_eq!(MAX_HARDPOINT_MODEL_ID_LEN, 128);
    assert!(HardpointSlotKind::Decision.requires_restart());
    assert!(HardpointSlotKind::Wake.requires_restart());
    for slot in [
        HardpointSlotKind::Stt,
        HardpointSlotKind::Tts,
        HardpointSlotKind::Brain,
        HardpointSlotKind::Vision,
    ] {
        assert!(!slot.requires_restart());
        assert_eq!(
            slot.takes_effect(),
            "next session; live sessions keep theirs"
        );
    }
    assert_eq!(
        HardpointSlotKind::Decision.takes_effect(),
        "after the gateway restarts"
    );
    assert_eq!(
        HardpointSlotKind::Wake.takes_effect(),
        "after the gateway restarts"
    );
    assert_eq!(
        format_hardpoint_footprint(Some(512), Some(30)),
        "512 MB \u{00b7} 30 ms p90"
    );
    assert_eq!(format_hardpoint_footprint(Some(512), None), "512 MB");
    assert_eq!(format_hardpoint_footprint(None, Some(30)), "30 ms p90");
    assert_eq!(format_hardpoint_footprint(None, None), "footprint unknown");
}

#[test]
fn strict_model_id_and_sha256_digest_validation() {
    assert!(is_valid_model_id("parakeet-v3"));
    assert!(is_valid_model_id("qwen3_tts.0.6b-q4"));
    assert!(is_valid_model_id(&"a".repeat(MAX_HARDPOINT_MODEL_ID_LEN)));

    for bad in [
        "",
        &"a".repeat(MAX_HARDPOINT_MODEL_ID_LEN + 1),
        " lead",
        "trail ",
        "mid space",
        "bad\nid",
        "bad\rid",
        "bad\0id",
        "bad\x1fid",
        "bad\x7fid",
        "bad\u{0080}c1",
        "bad\u{0085}nel",
        "bad\u{009f}c1",
        "../escape",
        "model..traversal",
        "org/model",
        "org\\model",
        "/abs",
        "\\win",
    ] {
        assert!(!is_valid_model_id(bad), "expected rejection for {bad:?}");
    }

    assert!(is_valid_sha256_digest(VALID_DIGEST_A));
    for bad_digest in [
        "",
        "sha256:",
        "sha256:0123",
        "sha256:0123456789ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef",
        "md5:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdeg",
        &format!("{VALID_DIGEST_A}0"),
        &format!(" {VALID_DIGEST_A}"),
        &format!("{VALID_DIGEST_A}\n"),
    ] {
        assert!(
            !is_valid_sha256_digest(bad_digest),
            "expected rejection for {bad_digest:?}"
        );
    }
}

#[test]
fn strict_fail_closed_json_parsers() {
    let opt = parse_hardpoint_model_option_str(
        &json!({"model_id": "parakeet-v3", "provider": "built-in", "runtime": "mlx_local", "pinned_digest": VALID_DIGEST_A, "pin_status": "pinned", "compatible": true, "latency_p90_ms": 42, "memory_peak_mb": 640, "is_attached": false}).to_string(),
    ).unwrap();
    assert_eq!(opt.footprint_summary, "640 MB \u{00b7} 42 ms p90");
    assert!(opt.is_selectable());

    assert_eq!(
        parse_hardpoint_model_option_str("{bad json")
            .unwrap_err()
            .code,
        HardpointParseErrorCode::InvalidJson
    );
    assert_eq!(
        parse_hardpoint_model_option(&json!([])).unwrap_err().code,
        HardpointParseErrorCode::InvalidType
    );
    let cases = [
        (
            json!({"model_id": "", "provider": "p", "runtime": "r", "pin_status": "pinned", "compatible": true, "is_attached": false}),
            HardpointParseErrorCode::MissingId,
        ),
        (
            json!({"model_id": "bad\u{0085}id", "provider": "p", "runtime": "r", "pin_status": "pinned", "compatible": true, "is_attached": false}),
            HardpointParseErrorCode::InvalidModelId,
        ),
        (
            json!({"model_id": "m1", "provider": "p", "runtime": "r", "pinned_digest": "sha256:short", "pin_status": "pinned", "compatible": true, "is_attached": false}),
            HardpointParseErrorCode::InvalidDigest,
        ),
        (
            json!({"model_id": "m1", "provider": "p", "runtime": "r", "pin_status": "tampered", "compatible": true, "is_attached": false}),
            HardpointParseErrorCode::InvalidEnum,
        ),
        (
            json!({"model_id": "m1", "provider": "p", "runtime": "r", "pin_status": "pinned", "compatible": true, "latency_p90_ms": -5, "is_attached": false}),
            HardpointParseErrorCode::NonFiniteNumber,
        ),
    ];
    for (payload, expected) in cases {
        assert_eq!(
            parse_hardpoint_model_option(&payload).unwrap_err().code,
            expected
        );
    }

    assert_eq!(
        parse_hardpoint_slot_snapshot_str(&json!({"slot": "telepathy", "options": []}).to_string())
            .unwrap_err()
            .code,
        HardpointParseErrorCode::UnknownSlot
    );
    assert_eq!(
        parse_hardpoint_slot_snapshot(&json!({"slot": "stt", "options": [
            {"model_id": "dup", "provider": "p", "runtime": "r", "pin_status": "pinned", "compatible": true, "is_attached": true},
            {"model_id": "dup", "provider": "p", "runtime": "r", "pin_status": "pinned", "compatible": true, "is_attached": false}
        ]})).unwrap_err().code,
        HardpointParseErrorCode::DuplicateModelId
    );
    assert_eq!(
        parse_hardpoint_slot_snapshot(&json!({"slot": "stt", "options": [
            {"model_id": "a", "provider": "p", "runtime": "r", "pin_status": "pinned", "compatible": true, "is_attached": true},
            {"model_id": "b", "provider": "p", "runtime": "r", "pin_status": "pinned", "compatible": true, "is_attached": true}
        ]})).unwrap_err().code,
        HardpointParseErrorCode::MultipleAttachedModels
    );

    let receipt = parse_hardpoint_transition_receipt_str(
        &json!({"outcome": "committed", "slot": "stt", "applied_model_id": "stt-next-v2", "probe_ms": 19, "note": "warm"}).to_string(),
    ).unwrap();
    assert!(matches!(
        receipt,
        HardpointTransitionReceipt::Committed {
            slot: Some(HardpointSlotKind::Stt),
            probe_ms: Some(19),
            ..
        }
    ));
    assert_eq!(
        parse_hardpoint_transition_receipt(&json!({"outcome": "bogus"}))
            .unwrap_err()
            .code,
        HardpointParseErrorCode::InvalidEnum
    );
}

#[test]
fn full_lifecycle_commit_and_manual_rollback_across_all_six_slots() {
    for slot in HARDPOINT_SLOTS {
        let cur = format!("{}-current-v1", slot.as_str());
        let next = format!("{}-next-v2", slot.as_str());
        let s1 = HardpointTransitionState::new().reduce(HardpointTransitionAction::OpenSlot {
            snapshot: sample_snapshot(slot),
        });
        assert_eq!(s1.phase, HardpointTransitionPhase::SelectingModel);
        assert_eq!(s1.attached_model_id.as_deref(), Some(cur.as_str()));
        assert!(!can_rollback_hardpoint(&s1));

        let s3 = s1
            .reduce(HardpointTransitionAction::SelectCandidate {
                model_id: next.clone(),
            })
            .reduce(HardpointTransitionAction::Preview);
        assert_eq!(s3.phase, HardpointTransitionPhase::Previewing);
        let preview = s3.preview.as_ref().unwrap();
        let expected_risk = if slot.requires_restart() {
            HardpointTransitionRisk::Elevated
        } else {
            HardpointTransitionRisk::Standard
        };
        assert_eq!(preview.risk, expected_risk);
        assert_eq!(preview.requires_restart, slot.requires_restart());
        assert_eq!(
            preview.confirm_phrase,
            client_confirm_phrase(slot, &next, false)
        );

        let wrong = s3.reduce(HardpointTransitionAction::Confirm {
            confirm_phrase: "yes".into(),
            in_flight_slot: None,
        });
        assert_eq!(
            wrong.last_error.as_ref().map(|e| e.code),
            Some(HardpointTransitionErrorCode::ConfirmPhraseMismatch)
        );

        let concurrent = s3.reduce(HardpointTransitionAction::Confirm {
            confirm_phrase: preview.confirm_phrase.clone(),
            in_flight_slot: Some(HardpointSlotKind::Brain),
        });
        assert_eq!(
            concurrent.last_error.as_ref().map(|e| e.code),
            Some(HardpointTransitionErrorCode::TransitionInProgress)
        );

        let s4 = s3.reduce(HardpointTransitionAction::Confirm {
            confirm_phrase: format!("  {}  ", preview.confirm_phrase),
            in_flight_slot: None,
        });
        assert_eq!(s4.phase, HardpointTransitionPhase::Transitioning);
        assert_eq!(s4.active_transition_slot, Some(slot));
        assert!(select_hardpoint_transition_view(&s4, "").is_locked);
        assert_eq!(
            s4.reduce(HardpointTransitionAction::Cancel)
                .last_error
                .as_ref()
                .map(|e| e.code),
            Some(HardpointTransitionErrorCode::TransitionInProgress)
        );

        let s5 = s4.reduce(action_from_transition_receipt(
            HardpointTransitionReceipt::Committed {
                slot: Some(slot),
                applied_model_id: next.clone(),
                probe_ms: Some(22),
                note: Some("qualified".into()),
            },
        ));
        assert_eq!(s5.phase, HardpointTransitionPhase::Committed);
        assert_eq!(s5.attached_model_id.as_deref(), Some(next.as_str()));
        assert_eq!(s5.prior_working_model_id.as_deref(), Some(cur.as_str()));
        assert_eq!(s5.transition_count, 1);
        assert!(s5.can_rollback());

        let view = s5.view("");
        assert_eq!(view.phase_badge.tone, HardpointBadgeTone::Ok);
        assert!(view.buttons.rollback.enabled);
        assert_eq!(
            view.buttons.rollback.target_model_id.as_deref(),
            Some(cur.as_str())
        );

        let rb_preview = s5.reduce(HardpointTransitionAction::RequestRollback);
        let rb_phrase = rb_preview.preview.as_ref().unwrap().confirm_phrase.clone();
        assert_eq!(rb_phrase, format!("rollback {} to {cur}", slot.as_str()));
        let rb_done = rb_preview
            .reduce(HardpointTransitionAction::Confirm {
                confirm_phrase: rb_phrase,
                in_flight_slot: None,
            })
            .reduce(HardpointTransitionAction::ApplyCommitted {
                applied_model_id: cur.clone(),
                probe_ms: Some(15),
                note: Some("restored".into()),
                slot: Some(slot),
            });
        assert_eq!(rb_done.phase, HardpointTransitionPhase::Committed);
        assert_eq!(rb_done.attached_model_id.as_deref(), Some(cur.as_str()));
        assert_eq!(rb_done.transition_count, 2);
    }
}

#[test]
fn auto_rollback_and_blocked_candidates_and_unpinned_risk() {
    let s1 = HardpointTransitionState::new().reduce(HardpointTransitionAction::OpenSlot {
        snapshot: sample_snapshot(HardpointSlotKind::Tts),
    });
    for (model_id, expected_code) in [
        (
            "tts-current-v1",
            HardpointTransitionErrorCode::SameModelNoOp,
        ),
        (
            "tts-bad-digest",
            HardpointTransitionErrorCode::DigestMismatch,
        ),
        (
            "tts-incompatible",
            HardpointTransitionErrorCode::IncompatibleModel,
        ),
        ("tts-missing", HardpointTransitionErrorCode::UnknownModel),
        ("../escape", HardpointTransitionErrorCode::InvalidModelId),
    ] {
        let rejected = s1.reduce(HardpointTransitionAction::SelectCandidate {
            model_id: model_id.into(),
        });
        assert_eq!(
            rejected.last_error.as_ref().map(|e| e.code),
            Some(expected_code)
        );
    }

    let s2 = s1
        .reduce(HardpointTransitionAction::SelectCandidate {
            model_id: "tts-unpinned-v3".into(),
        })
        .reduce(HardpointTransitionAction::Preview);
    let preview = s2.preview.as_ref().unwrap();
    assert_eq!(preview.risk, HardpointTransitionRisk::Elevated);
    assert!(!preview.pin_check_passed);
    assert!(preview.warnings.iter().any(|w| w.contains("unpinned")));

    let s3 = s2.reduce(HardpointTransitionAction::RequestConfirm).reduce(
        HardpointTransitionAction::Confirm {
            confirm_phrase: preview.confirm_phrase.clone(),
            in_flight_slot: None,
        },
    );
    assert_eq!(
        s3.reduce(HardpointTransitionAction::ApplyFailed {
            reason: "mismatch".into(),
            slot: Some(HardpointSlotKind::Stt)
        })
        .last_error
        .as_ref()
        .map(|e| e.code),
        Some(HardpointTransitionErrorCode::InvalidPhase)
    );

    let rolled = s3.reduce(HardpointTransitionAction::ApplyAutoRolledBack {
        reason: "qualify probe timed out".into(),
        restored_model_id: "tts-current-v1".into(),
        slot: Some(HardpointSlotKind::Tts),
    });
    assert_eq!(rolled.phase, HardpointTransitionPhase::RolledBack);
    assert_eq!(rolled.attached_model_id.as_deref(), Some("tts-current-v1"));
    assert_eq!(
        rolled.last_error.as_ref().map(|e| e.code),
        Some(HardpointTransitionErrorCode::AutoRolledBack)
    );
    assert!(!rolled.can_rollback());
}

#[test]
fn wire_rpc_request_encoding_and_response_decoding_parity() {
    assert_eq!(
        serde_json::from_str::<HardpointTransitionRpcRequest>(
            &encode_list_slots_request().unwrap()
        )
        .unwrap(),
        HardpointTransitionRpcRequest::ListSlots
    );
    assert_eq!(
        serde_json::from_str::<HardpointTransitionRpcRequest>(
            &encode_models_request(HardpointSlotKind::Vision).unwrap()
        )
        .unwrap(),
        HardpointTransitionRpcRequest::Status {
            slot: Some("vision".into())
        }
    );
    let preview_json = encode_preview_request(
        HardpointSlotKind::Stt,
        "stt-next-v2",
        Some(VALID_DIGEST_B),
        Some("pack_stt"),
    )
    .unwrap();
    assert_eq!(
        serde_json::from_str::<HardpointTransitionRpcRequest>(&preview_json).unwrap(),
        HardpointTransitionRpcRequest::Preview {
            slot: "stt".into(),
            target_model: "stt-next-v2".into(),
            digest: Some(VALID_DIGEST_B.into()),
            provider_id: Some("pack_stt".into()),
        }
    );
    assert_eq!(
        encode_apply_request(
            HardpointSlotKind::Stt,
            "stt-next-v2",
            Some(VALID_DIGEST_B),
            Some("wrong"),
            false,
            None
        )
        .unwrap_err()
        .code,
        HardpointTransitionErrorCode::ConfirmPhraseMismatch
    );
    let phrase = rpc_confirm_phrase(HardpointSlotKind::Stt, "stt-next-v2");
    assert_eq!(phrase, "transition stt to stt-next-v2");
    assert!(encode_apply_request(
        HardpointSlotKind::Stt,
        "stt-next-v2",
        Some(VALID_DIGEST_B),
        Some(&phrase),
        false,
        None
    )
    .unwrap()
    .contains("\"op\":\"apply\""));
    assert!(encode_apply_request(
        HardpointSlotKind::Stt,
        "stt-next-v2",
        None,
        None,
        true,
        None
    )
    .unwrap()
    .contains("\"dry_run\":true"));
    assert!(encode_rollback_request(HardpointSlotKind::Stt)
        .unwrap()
        .contains("\"op\":\"rollback\""));
    assert!(encode_status_request(None)
        .unwrap()
        .contains("\"op\":\"status\""));

    let slots_resp = HardpointTransitionRpcResponse::Slots {
        schema_version: TRANSITION_RPC_SCHEMA,
        observed_at_ms: 1000,
        slots: vec![RpcSlotSummary {
            slot: HardpointSlotKind::Stt,
            active_model: model_ref("parakeet-silero", Some(VALID_DIGEST_A)),
            phase: RpcTransitionPhase::Idle,
            in_flight: false,
            built_ins: vec!["parakeet-silero".into(), "in-process-parakeet".into()],
            rollback: RpcRollbackMetadata {
                available: false,
                prior_model: None,
                source_transition_id: None,
                recorded_at_ms: None,
                reason: None,
            },
            last_receipt: None,
        }],
    };
    let parsed_resp = decode_rpc_response(&serde_json::to_string(&slots_resp).unwrap()).unwrap();
    assert_eq!(parsed_resp, slots_resp);

    let state = apply_rpc_response(&HardpointTransitionState::new(), &parsed_resp).unwrap();
    let transitioning = state
        .reduce(HardpointTransitionAction::SelectCandidate {
            model_id: "in-process-parakeet".into(),
        })
        .reduce(HardpointTransitionAction::Preview)
        .reduce(HardpointTransitionAction::Confirm {
            confirm_phrase: "switch stt to in-process-parakeet".into(),
            in_flight_slot: None,
        });
    let applied_resp = HardpointTransitionRpcResponse::Applied {
        schema_version: TRANSITION_RPC_SCHEMA,
        slot: HardpointSlotKind::Stt,
        dry_run: false,
        active_model: model_ref("in-process-parakeet", Some(VALID_DIGEST_B)),
        receipt: RpcTransitionReceipt {
            transition_id: 7,
            slot: HardpointSlotKind::Stt,
            phase: RpcTransitionPhase::Committed,
            dry_run: false,
            latency_ms: 42,
            prior_model: model_ref("parakeet-silero", Some(VALID_DIGEST_A)),
            new_model: model_ref("in-process-parakeet", Some(VALID_DIGEST_B)),
            effective_model: model_ref("in-process-parakeet", Some(VALID_DIGEST_B)),
            qualification_verdict: RpcQualificationVerdict::Passed,
            qualification_ms: Some(18),
            rollback_reason: None,
            error_code: None,
            recorded_at_ms: 1050,
        },
        rollback: RpcRollbackMetadata {
            available: true,
            prior_model: Some(model_ref("parakeet-silero", Some(VALID_DIGEST_A))),
            source_transition_id: Some(7),
            recorded_at_ms: Some(1050),
            reason: None,
        },
    };
    let committed = apply_rpc_response(&transitioning, &applied_resp).unwrap();
    assert_eq!(committed.phase, HardpointTransitionPhase::Committed);
    assert_eq!(
        committed.attached_model_id.as_deref(),
        Some("in-process-parakeet")
    );
    assert_eq!(
        committed.prior_working_model_id.as_deref(),
        Some("parakeet-silero")
    );
    assert_eq!(committed.last_probe_ms, Some(18));

    assert_eq!(
        decode_rpc_response(&" ".repeat(MAX_TRANSITION_RPC_BYTES + 1))
            .unwrap_err()
            .code,
        HardpointParseErrorCode::InvalidType
    );
}

#[test]
fn admin_request_hardpoint_op_encode_and_apply_parity() {
    assert_eq!(admin_list_hardpoints_request(), AdminRequest::GetHardpoints);
    assert_eq!(admin_models_request(), AdminRequest::GetHardpoints);
    assert_eq!(
        admin_preview_request(HardpointSlotKind::Tts, "wyoming-kokoro").unwrap(),
        AdminRequest::HardpointOp {
            slot: "tts".into(),
            implementation: "wyoming-kokoro".into(),
            stage: AdminOpStage::Plan
        }
    );
    assert_eq!(
        admin_apply_request(HardpointSlotKind::Tts, "wyoming-kokoro", "plan-42").unwrap(),
        AdminRequest::HardpointOp {
            slot: "tts".into(),
            implementation: "wyoming-kokoro".into(),
            stage: AdminOpStage::Apply {
                plan_id: "plan-42".into()
            }
        }
    );

    let card = AdminHardpoints {
        protocol_version: 1,
        observed_at_ms: AdminDecimalU64::from(5000),
        contract: "hardpoint.v1 1.0".into(),
        slots: vec![AdminHardpointSlot {
            slot: "tts".into(),
            selected: None,
            contract: "hardpoint.tts 1.0".into(),
            built_in: "qwen3-worker".into(),
            built_ins: vec!["qwen3-worker".into()],
            leg: "first_text_to_first_audio".into(),
            budget_p50_ms: 300,
            budget_p90_ms: 600,
            live_p50_ms: None,
            live_p90_ms: None,
            implementations: vec![AdminHardpointImplementation {
                id: "wyoming-kokoro".into(),
                provenance: Some("first_party".into()),
                transport: Some("wyoming".into()),
                admission: "admitted".into(),
                reason: None,
                fallback: Some("qwen3-worker".into()),
                budget_p90_ms: Some(120),
                memory_peak_mb: Some(256),
                enabled: true,
            }],
            last_bind: Some(AdminHardpointBind {
                loadout: "default".into(),
                desired: "qwen3-worker".into(),
                source: "default".into(),
                effective: "qwen3-worker".into(),
                provenance: "built_in".into(),
                state: "live".into(),
                reason: None,
                qualification: "built_in".into(),
                qualification_ms: None,
                over_budget: false,
                bound_at_ms: AdminDecimalU64::from(4000),
                voice_check: None,
                voice: None,
            }),
        }],
    };
    let snap = snapshot_from_admin_hardpoints(&card, HardpointSlotKind::Tts, None).unwrap();
    let state = HardpointTransitionState::new()
        .reduce(HardpointTransitionAction::OpenSlot { snapshot: snap })
        .reduce(HardpointTransitionAction::SelectCandidate {
            model_id: "wyoming-kokoro".into(),
        })
        .reduce(HardpointTransitionAction::Preview)
        .reduce(HardpointTransitionAction::Confirm {
            confirm_phrase: "switch tts to wyoming-kokoro".into(),
            in_flight_slot: None,
        });

    let answer = AdminOpAnswer {
        protocol_version: 1,
        command: "hardpoint_set".into(),
        target: Some("tts \u{2192} wyoming-kokoro".into()),
        risk: AdminOpRisk::R2,
        outcome: AdminOpOutcome::Applied,
        plan_id: None,
        expires_at_ms: None,
        lines: vec![],
        reason: None,
        receipt: Some("hardpoint_set applied tts -> wyoming-kokoro 110 ms".into()),
        ms: Some(110),
    };
    assert!(matches!(
        receipt_from_admin_op_answer(&answer, Some(HardpointSlotKind::Tts)).unwrap(),
        HardpointTransitionReceipt::Committed {
            probe_ms: Some(110),
            ..
        }
    ));

    let committed = apply_admin_op_answer(&state, &answer).unwrap();
    assert_eq!(committed.phase, HardpointTransitionPhase::Committed);
    assert_eq!(
        committed.attached_model_id.as_deref(),
        Some("wyoming-kokoro")
    );
    assert_eq!(
        admin_rollback_plan_request(&committed).unwrap(),
        AdminRequest::HardpointOp {
            slot: "tts".into(),
            implementation: "qwen3-worker".into(),
            stage: AdminOpStage::Plan
        }
    );
    assert_eq!(
        admin_rollback_apply_request(&committed, "rb-99").unwrap(),
        AdminRequest::HardpointOp {
            slot: "tts".into(),
            implementation: "qwen3-worker".into(),
            stage: AdminOpStage::Apply {
                plan_id: "rb-99".into()
            }
        }
    );
}

struct XorShift64(u64);
impl XorShift64 {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn usize(&mut self, max: usize) -> usize {
        (self.next() as usize) % max
    }
}

#[test]
fn randomized_adversarial_state_machine_invariants() {
    let mut rng = XorShift64(0x9e37_79b9_7f4a_7c15);
    let adversarial_ids = [
        "../evil",
        "bad/slash",
        "bad\\backslash",
        "bad\x00nul",
        "bad\u{0085}c1",
        "bad\u{009f}c1",
        "bad\nid",
        "",
        "stt-bad-digest",
        "stt-incompatible",
        "stt-current-v1",
        "stt-next-v2",
        "stt-unpinned-v3",
    ];
    let mut state = HardpointTransitionState::new();
    for step in 0..2_000 {
        let slot = HARDPOINT_SLOTS[rng.usize(HARDPOINT_SLOTS.len())];
        let action = match rng.usize(11) {
            0 => HardpointTransitionAction::OpenSlot {
                snapshot: sample_snapshot(slot),
            },
            1 => HardpointTransitionAction::SelectCandidate {
                model_id: adversarial_ids[rng.usize(adversarial_ids.len())].to_string(),
            },
            2 => HardpointTransitionAction::Preview,
            3 => HardpointTransitionAction::RequestConfirm,
            4 => HardpointTransitionAction::Confirm {
                confirm_phrase: if rng.usize(2) == 0 {
                    state
                        .preview
                        .as_ref()
                        .map_or_else(|| "bad".into(), |p| p.confirm_phrase.clone())
                } else {
                    "wrong".into()
                },
                in_flight_slot: (rng.usize(4) == 0).then_some(slot),
            },
            5 => HardpointTransitionAction::ApplyCommitted {
                applied_model_id: adversarial_ids[rng.usize(adversarial_ids.len())].to_string(),
                probe_ms: Some((rng.next() % 500) as u32),
                note: None,
                slot: (rng.usize(3) != 0).then_some(slot),
            },
            6 => HardpointTransitionAction::ApplyAutoRolledBack {
                reason: "probe failed".into(),
                restored_model_id: adversarial_ids[rng.usize(adversarial_ids.len())].to_string(),
                slot: (rng.usize(3) != 0).then_some(slot),
            },
            7 => HardpointTransitionAction::ApplyFailed {
                reason: "worker died".into(),
                slot: (rng.usize(3) != 0).then_some(slot),
            },
            8 => HardpointTransitionAction::RequestRollback,
            9 => HardpointTransitionAction::Cancel,
            _ => HardpointTransitionAction::SelectCandidate {
                model_id: state
                    .options
                    .iter()
                    .find(|o| o.is_selectable())
                    .map_or_else(|| "missing".into(), |o| o.model_id.clone()),
            },
        };
        let prev_locked = state.phase == HardpointTransitionPhase::Transitioning;
        let prev_slot = state.slot;
        let prev_attached = state.attached_model_id.clone();
        let next = reduce_hardpoint_transition(&state, action);

        if let Some(id) = &next.attached_model_id {
            assert!(
                is_valid_model_id(id),
                "step {step}: invalid attached {id:?}"
            );
        }
        if next.phase == HardpointTransitionPhase::Transitioning {
            assert!(
                next.slot.is_some() && next.active_transition_slot == next.slot,
                "step {step}"
            );
        } else {
            assert_eq!(next.active_transition_slot, None, "step {step}");
        }
        if prev_locked && next.phase == HardpointTransitionPhase::Transitioning {
            assert_eq!(next.slot, prev_slot, "step {step}");
            assert_eq!(next.attached_model_id, prev_attached, "step {step}");
        }
        let view = select_hardpoint_transition_view(&next, "");
        assert_eq!(
            view.is_locked,
            next.phase == HardpointTransitionPhase::Transitioning,
            "step {step}"
        );
        assert!(
            next.options.iter().filter(|o| o.is_attached).count() <= 1,
            "step {step}"
        );
        for opt in &next.options {
            if opt.pin_status == HardpointPinStatus::DigestMismatch || !opt.compatible {
                assert!(!HardpointModelOption::is_selectable(opt), "step {step}");
            }
        }
        state = next;
    }
}
