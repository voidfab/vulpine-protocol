//! Moved out of `tests.rs` (split, pure move): the herdr confirmations, the Admin snapshots, the avatar
//! routing rows and the lifecycle frames up to readiness.

use super::wire_session_tests::radio_receipt;
use super::*;

#[test]
fn herdr_focus_confirmation_deserializes_with_the_complete_gateway_challenge() {
    let event: ClientControl = serde_json::from_value(json!({
        "type": "herdr_pane_focus_confirmation",
        "action": "herdr.pane.focus",
        "capability": "herdr.pane.focus",
        "pane_id": "workspace-1:pane-2",
        "session_id": "session-1",
        "nonce": "nonce-1",
        "expires_at_ms": 1_725_000_030_000_u64,
        "approved": true
    }))
    .unwrap();

    assert_eq!(
        event,
        ClientControl::HerdrPaneFocusConfirmation {
            action: "herdr.pane.focus".to_string(),
            capability: "herdr.pane.focus".to_string(),
            pane_id: "workspace-1:pane-2".to_string(),
            session_id: "session-1".to_string(),
            nonce: "nonce-1".to_string(),
            expires_at_ms: 1_725_000_030_000,
            approved: true,
        }
    );
}

#[test]
fn herdr_focus_confirmation_request_serializes_every_authority_binding() {
    let event = ServerEvent::HerdrPaneFocusConfirmationRequested {
        action: "herdr.pane.focus".to_string(),
        capability: "herdr.pane.focus".to_string(),
        pane_id: "workspace-1:pane-2".to_string(),
        session_id: "session-1".to_string(),
        nonce: "nonce-1".to_string(),
        expires_at_ms: 1_725_000_030_000,
    };

    assert_eq!(
        serde_json::to_value(event).unwrap(),
        json!({
            "type": "herdr_pane_focus_confirmation_requested",
            "action": "herdr.pane.focus",
            "capability": "herdr.pane.focus",
            "pane_id": "workspace-1:pane-2",
            "session_id": "session-1",
            "nonce": "nonce-1",
            "expires_at_ms": 1_725_000_030_000_u64
        })
    );
}

#[test]
fn herdr_command_confirmation_deserializes_every_single_use_binding() {
    let event: ClientControl = serde_json::from_value(json!({
        "type": "herdr_command_confirmation",
        "action": "herdr.pane.command",
        "capability": "herdr.pane.command",
        "ownership_id": "owned-1",
        "recipe": "working_directory",
        "pane_id": "workspace-1:pane-2",
        "session_id": "session-1",
        "nonce": "nonce-1",
        "expires_at_ms": 1_725_000_020_000_u64,
        "approved": true
    }))
    .unwrap();

    assert_eq!(
        event,
        ClientControl::HerdrCommandConfirmation {
            action: "herdr.pane.command".to_string(),
            capability: "herdr.pane.command".to_string(),
            ownership_id: "owned-1".to_string(),
            recipe: "working_directory".to_string(),
            pane_id: "workspace-1:pane-2".to_string(),
            session_id: "session-1".to_string(),
            nonce: "nonce-1".to_string(),
            expires_at_ms: 1_725_000_020_000,
            approved: true,
        }
    );
}

#[test]
fn herdr_command_confirmation_request_serializes_without_command_or_output() {
    let event = ServerEvent::HerdrCommandConfirmationRequested {
        action: "herdr.pane.command".to_string(),
        capability: "herdr.pane.command".to_string(),
        ownership_id: "owned-1".to_string(),
        recipe: "working_directory".to_string(),
        pane_id: "workspace-1:pane-2".to_string(),
        session_id: "session-1".to_string(),
        nonce: "nonce-1".to_string(),
        expires_at_ms: 1_725_000_020_000,
    };

    let value = serde_json::to_value(event).unwrap();
    assert_eq!(
        value,
        json!({
            "type": "herdr_command_confirmation_requested",
            "action": "herdr.pane.command",
            "capability": "herdr.pane.command",
            "ownership_id": "owned-1",
            "recipe": "working_directory",
            "pane_id": "workspace-1:pane-2",
            "session_id": "session-1",
            "nonce": "nonce-1",
            "expires_at_ms": 1_725_000_020_000_u64
        })
    );
    for forbidden in [
        "command", "argv", "env", "cwd", "output", "stdout", "stderr",
    ] {
        assert!(value.get(forbidden).is_none());
    }
}

#[test]
fn admin_plan_request_serializes_an_exact_revision_bound_change_set() {
    let request = AdminRequest::PlanConfigMutation {
        request_id: "request-1".to_string(),
        expected_revision: "sha256:abc123".to_string(),
        changes: vec![AdminConfigChange {
            path: "turn.max_utterance_duration_ms".to_string(),
            value: json!(31000),
        }],
    };

    assert_eq!(ADMIN_PROTOCOL_VERSION, 6);
    assert_eq!(
        serde_json::to_value(request).unwrap(),
        json!({
            "type": "plan_config_mutation",
            "request_id": "request-1",
            "expected_revision": "sha256:abc123",
            "changes": [{
                "path": "turn.max_utterance_duration_ms",
                "value": 31000
            }]
        })
    );
}

#[test]
fn admin_health_snapshot_serializes_observed_evidence_without_inferred_green_state() {
    let unsafe_generation = 9_007_199_254_740_992_u64;
    let health = AdminHealthSnapshot {
        protocol_version: ADMIN_PROTOCOL_VERSION,
        observation_generation: unsafe_generation.into(),
        observed_at_ms: (unsafe_generation + 1).into(),
        components: vec![AdminComponentHealth {
            component_id: "gateway".to_string(),
            kind: AdminComponentKind::Gateway,
            requirement: AdminComponentRequirement::Required,
            state: AdminObservedState::Ready,
            severity: AdminHealthSeverity::Healthy,
            observation_generation: unsafe_generation.into(),
            observed_at_ms: (unsafe_generation + 1).into(),
            stale_after_ms: (unsafe_generation + 2).into(),
            probe: "in_process_admin_request".to_string(),
            desired_identity: Some("classic-voice-gateway".to_string()),
            effective_identity: Some("classic-voice-gateway".to_string()),
            live_identity: Some("classic-voice-gateway@0.1.0".to_string()),
            degraded_capability: None,
            reconnect: AdminReconnectEvidence {
                state: AdminReconnectState::NotApplicable,
                attempts: 0,
            },
            queue: AdminQueueEvidence {
                capacity: None,
                drops: Some((unsafe_generation + 3).into()),
            },
            terminal_reason: None,
            repair_action: None,
        }],
        edges: vec![AdminTopologyEdge {
            from_component: "gateway".to_string(),
            to_component: "admin.socket".to_string(),
            transport: AdminTransportKind::UnixSocket,
            state: AdminObservedState::Ready,
            observation_generation: unsafe_generation.into(),
        }],
        label_queue: None,
    };

    let encoded = serde_json::to_value(AdminResponse::Health {
        health: health.clone(),
    })
    .unwrap();
    assert_eq!(
        encoded["health"]["observation_generation"],
        json!(unsafe_generation.to_string())
    );
    assert_eq!(
        encoded["health"]["components"][0]["queue"]["drops"],
        json!((unsafe_generation + 3).to_string())
    );
    assert_eq!(
        encoded["health"]["edges"][0]["observation_generation"],
        json!(unsafe_generation.to_string())
    );

    assert_eq!(
        serde_json::to_value(AdminResponse::Health {
            health: health.clone(),
        })
        .unwrap(),
        json!({
            "type": "health",
            "health": health,
        })
    );
    assert_eq!(
        serde_json::to_value(AdminRequest::GetHealth).unwrap(),
        json!({"type": "get_health"})
    );
}

#[test]
fn admin_performance_snapshot_is_generation_bound_and_lossless() {
    let unsafe_value = 9_007_199_254_740_992_u64;
    let performance = AdminPerformanceSnapshot {
        protocol_version: ADMIN_PROTOCOL_VERSION,
        observation_generation: unsafe_value.into(),
        observed_at_ms: (unsafe_value + 1).into(),
        metrics: vec![AdminLatencyMetric {
            stage: AdminLatencyStage::SttFinalToFrontendPlaybackStart,
            class: AdminLatencyClass::Unknown,
            component_id: "gateway".to_string(),
            model_id: None,
            transport: Some(AdminTransportKind::WebSocket),
            voice_profile_id: None,
            p50_ms: 120.into(),
            p95_ms: 180.into(),
            window_sample_count: unsafe_value.into(),
        }],
        accepted_turn_count: 1.into(),
        incomplete_turn_count: 2.into(),
        rejected_turn_count: 1.into(),
        brain_usage: None,
        glyph_footprint: None,
        turn_budget: None,
        utterances: None,
        turn_stages: None,
        turn_hours: None,
    };
    let encoded = serde_json::to_value(AdminResponse::Performance {
        performance: performance.clone(),
    })
    .unwrap();
    assert_eq!(
        encoded["performance"]["metrics"][0]["window_sample_count"],
        json!(unsafe_value.to_string())
    );
    assert_eq!(
        serde_json::to_value(AdminRequest::GetPerformance).unwrap(),
        json!({"type": "get_performance"})
    );
}

#[test]
fn admin_event_snapshot_serializes_bounded_structured_terminal_evidence() {
    let events = AdminEventSnapshot {
        protocol_version: ADMIN_PROTOCOL_VERSION,
        projection_generation: 4.into(),
        events: vec![AdminEventRecord {
            event_id: "event-1".to_string(),
            component_id: "speech.tts".to_string(),
            continuity_id: Some("continuity-1".to_string()),
            operation_id: Some("tts-1".to_string()),
            observation_generation: 3.into(),
            phase: "synthesize".to_string(),
            severity: AdminEventSeverity::Error,
            recoverability: AdminRecoverability::ManualAction,
            outcome: AdminEventOutcome::Failed,
            message: "TTS worker exited".to_string(),
            repair_action: Some("Inspect the bounded worker receipt".to_string()),
            observed_at_ms: 1_725_000_000_000_u64.into(),
            persistent: true,
            frame: None,
            channel: None,
        }],
        truncated: false,
        dictation: None,
        last_minutes: None,
        operator_affect: None,
        ambient_note: None,
        speaker_enrollment: None,
        brain: None,
    };

    assert_eq!(
        serde_json::to_value(AdminResponse::Events {
            events: events.clone(),
        })
        .unwrap(),
        json!({"type": "events", "events": events})
    );
    assert_eq!(
        serde_json::to_value(AdminRequest::GetEvents).unwrap(),
        json!({"type": "get_events"})
    );
}

/// (ambient room note): the Admin row round-trips with
/// its closed words, and an absent optional is absent on the wire.
#[test]
fn admin_ambient_note_round_trips_on_the_events_snapshot() {
    let note = AdminAmbientNote {
        mode: "shadow".to_string(),
        inform_brain: false,
        last: Some(AdminAmbientNoteLast {
            room: Some("office".to_string()),
            groups: vec!["media".to_string(), "appliance".to_string()],
            classes: vec!["mechanical_fan".to_string()],
            windows: 9,
            windows_playback: 3,
            carried: false,
            reason: Some("inform_brain_off".to_string()),
            tv_source: Some("home_assistant".to_string()),
            at_ms: 1_790_000_000_000_u64.into(),
        }),
        today: AdminAmbientNoteCounts {
            computed: 4,
            carried: 0,
            skipped: vec![AdminAmbientNoteSkip {
                reason: "inform_brain_off".to_string(),
                n: 4,
            }],
            narration_dropped: None,
        },
    };
    let events = AdminEventSnapshot {
        protocol_version: ADMIN_PROTOCOL_VERSION,
        projection_generation: 4.into(),
        events: Vec::new(),
        truncated: false,
        dictation: None,
        last_minutes: None,
        operator_affect: None,
        ambient_note: Some(Box::new(note.clone())),
        speaker_enrollment: None,
        brain: None,
    };
    let wire = serde_json::to_value(&events).unwrap();
    assert_eq!(wire["ambient_note"]["last"]["at_ms"], "1790000000000");
    assert_eq!(wire["ambient_note"]["today"]["skipped"][0]["n"], 4);
    assert!(wire["ambient_note"]["today"]
        .get("narration_dropped")
        .is_none());
    let back: AdminEventSnapshot = serde_json::from_value(wire).unwrap();
    assert_eq!(back.ambient_note, Some(Box::new(note)));
}

/// (enrolled gate): the Enrollment row round-trips with
/// its closed words; an idle row carries no time and no channel.
#[test]
fn admin_speaker_enrollment_round_trips_on_the_events_snapshot() {
    let row = super::AdminSpeakerEnrollment {
        enrollment_from_mic: true,
        state: "embedded".to_string(),
        reason: None,
        windows: 14,
        seconds: 30,
        at_ms: Some(1_790_000_000_000_u64.into()),
        channel: Some(super::AdminEventChannel {
            kind: "overlay".to_string(),
            role: "full".to_string(),
            room: Some("office".to_string()),
            source: "mic".to_string(),
        }),
    };
    let events = AdminEventSnapshot {
        protocol_version: ADMIN_PROTOCOL_VERSION,
        projection_generation: 5.into(),
        events: Vec::new(),
        truncated: false,
        dictation: None,
        last_minutes: None,
        operator_affect: None,
        ambient_note: None,
        speaker_enrollment: Some(Box::new(row.clone())),
        brain: None,
    };
    let wire = serde_json::to_value(&events).unwrap();
    assert_eq!(wire["speaker_enrollment"]["at_ms"], "1790000000000");
    assert_eq!(wire["speaker_enrollment"]["channel"]["source"], "mic");
    assert!(wire["speaker_enrollment"].get("reason").is_none());
    let back: AdminEventSnapshot = serde_json::from_value(wire).unwrap();
    assert_eq!(back.speaker_enrollment, Some(Box::new(row)));
    let idle = json!({
        "enrollment_from_mic": false, "state": "idle", "windows": 0, "seconds": 0,
    });
    let idle: super::AdminSpeakerEnrollment = serde_json::from_value(idle).unwrap();
    assert_eq!((idle.at_ms, idle.channel), (None, None));
}

/// An older gateway omits the row; the snapshot still
/// reads, and a snapshot without it serializes without the key.
#[test]
fn admin_ambient_note_is_absent_from_an_older_gateway() {
    let older = json!({
        "protocol_version": ADMIN_PROTOCOL_VERSION,
        "projection_generation": "4",
        "events": [],
        "truncated": false,
    });
    let events: AdminEventSnapshot = serde_json::from_value(older).unwrap();
    assert_eq!(events.ambient_note, None);
    let wire = serde_json::to_value(&events).unwrap();
    assert!(wire.get("ambient_note").is_none());
}

/// A newer gateway's severity, recoverability or outcome
/// word must not fail the whole events read in an older Admin app; each
/// lands on `Unknown`, the way `PlaybackStallEdge` reads a newer edge.
#[test]
fn admin_events_read_tolerates_unknown_severity_recoverability_and_outcome() {
    let known = AdminEventRecord {
        event_id: "event-1".to_string(),
        component_id: "speech.tts".to_string(),
        continuity_id: None,
        operation_id: None,
        observation_generation: 3.into(),
        phase: "synthesize".to_string(),
        severity: AdminEventSeverity::Warning,
        recoverability: AdminRecoverability::Retryable,
        outcome: AdminEventOutcome::Observed,
        message: "TTS worker restarted".to_string(),
        repair_action: None,
        observed_at_ms: 1_725_000_000_000_u64.into(),
        persistent: false,
        frame: None,
        channel: None,
    };
    let mut future = serde_json::to_value(&known).unwrap();
    future["severity"] = json!("notice");
    future["recoverability"] = json!("self_healing");
    future["outcome"] = json!("deferred");
    let wire = json!({
        "type": "events",
        "events": {
            "protocol_version": ADMIN_PROTOCOL_VERSION,
            "projection_generation": "4",
            "events": [serde_json::to_value(&known).unwrap(), future],
            "truncated": false,
        },
    });
    let AdminResponse::Events { events } = serde_json::from_value(wire).unwrap() else {
        panic!("wrong variant");
    };
    assert_eq!(events.events[0], known);
    let read = &events.events[1];
    assert_eq!(read.severity, AdminEventSeverity::Unknown);
    assert_eq!(read.recoverability, AdminRecoverability::Unknown);
    assert_eq!(read.outcome, AdminEventOutcome::Unknown);
    assert_eq!(
        serde_json::to_value(read.severity).unwrap(),
        json!("unknown")
    );
}

/// A newer gateway's
/// presentation phase or health severity lands on the `unknown` both enums
/// already have, so an older Admin keeps the Presentation and Health reads
/// instead of refusing the whole response at the decode.
#[test]
fn admin_presentation_phase_and_health_severity_read_a_newer_word_as_unknown() {
    let phase: AdminPresentationPhase = serde_json::from_value(json!("dreaming")).unwrap();
    assert_eq!(phase, AdminPresentationPhase::Unknown);
    let severity: AdminHealthSeverity = serde_json::from_value(json!("flaring")).unwrap();
    assert_eq!(severity, AdminHealthSeverity::Unknown);
    // The known words still read as themselves and write as before.
    let speaking: AdminPresentationPhase = serde_json::from_value(json!("speaking")).unwrap();
    assert_eq!(speaking, AdminPresentationPhase::Speaking);
    assert_eq!(serde_json::to_value(phase).unwrap(), json!("unknown"));
    assert_eq!(serde_json::to_value(severity).unwrap(), json!("unknown"));
}

#[test]
fn avatar_vocabulary_is_optional_and_round_trips_when_present() {
    use super::AvatarVocabulary;
    let bare: FrontendCapabilities = serde_json::from_value(json!({
        "protocol_version": PROTOCOL_VERSION, "audio": null,
        "tools": [], "avatar_actions": ["set_state"]
    }))
    .unwrap();
    assert_eq!(bare.avatar_vocabulary, None);
    assert!(serde_json::to_value(&bare)
        .unwrap()
        .get("avatar_vocabulary")
        .is_none());

    let declared: FrontendCapabilities = serde_json::from_value(json!({
        "protocol_version": PROTOCOL_VERSION, "audio": null,
        "tools": [], "avatar_actions": ["play_animation"],
        "avatar_vocabulary": {"play_animation": ["idle", "thinking", "attention"]}
    }))
    .unwrap();
    let vocabulary = declared.avatar_vocabulary.clone().unwrap();
    assert_eq!(
        vocabulary,
        AvatarVocabulary {
            set_expression: None,
            play_animation: Some(vec![
                "idle".to_string(),
                "thinking".to_string(),
                "attention".to_string()
            ]),
            presence_draws_tools: None,
        }
    );
    assert_eq!(
        serde_json::to_value(&declared).unwrap()["avatar_vocabulary"],
        json!({"play_animation": ["idle", "thinking", "attention"]})
    );
}

#[test]
fn admin_avatar_routing_serializes_counts_last_and_reason() {
    use super::{AdminAvatarLast, AdminAvatarOutcome, AdminAvatarRouting, AvatarRefusalReason};
    let routing = AdminAvatarRouting {
        routed: 2,
        refused: 1,
        vocabulary: None,
        last: Some(AdminAvatarLast {
            verb: "set_expression".to_string(),
            argument: Some("smug".to_string()),
            outcome: AdminAvatarOutcome::Refused,
            reason: Some(AvatarRefusalReason::UnknownArgument),
            source: None,
            at_ms: 1_760_000_000_000,
        }),
        motion_plan: None,
        receipts: None,
        motion_plan_state: None,
    };
    assert_eq!(
        serde_json::to_value(&routing).unwrap(),
        json!({"routed": 2, "refused": 1, "last": {
            "verb": "set_expression", "argument": "smug", "outcome": "refused",
            "reason": "unknown_argument", "at_ms": 1_760_000_000_000u64
        }})
    );
    assert_eq!(AvatarRefusalReason::OutOfRange.as_str(), "out_of_range");
}

#[test]
fn admin_presentation_snapshot_keeps_agent_persona_voice_theme_and_phase_distinct() {
    let presentation = AdminPresentationSnapshot {
        protocol_version: ADMIN_PROTOCOL_VERSION,
        observation_generation: 3.into(),
        omitted_connections: 0.into(),
        satellites: Vec::new(),
        sessions: vec![AdminPresentationSession {
            interaction_mode: Some(radio_receipt()),
            connection_id: "connection-a".to_string(),
            session_id: Some("session-a".to_string()),
            observation_generation: 3.into(),
            agent_id: Some("operator".to_string()),
            persona_id: Some("vulpi-operator".to_string()),
            voice_profile_id: Some("voice-female-en".to_string()),
            voice_profile_label: Some("Fox9 Female".to_string()),
            voice_source: Some("manifest".to_string()),
            voice_selection_locked: Some(true),
            visual_theme: Some("midnight".to_string()),
            speech_owner: AdminSpeechOwner::Gateway,
            phase: AdminPresentationPhase::Speaking,
            input_active: Some(false),
            output_active: Some(true),
            avatar_actions: vec!["speaking".to_string()],
            reduced_motion: Some(false),
            listener_state: AdminListenerState::Ready,
            persistent_error: None,
            stt_fault: None,
            door_runs: None,
            noise_floor: None,
            stt_source: None,
            readiness: None,
            avatar_routing: None,
            render_routing: None,
            role: None,
            kind: None,
            text_only: None,
            observing: None,
            avatar_rig: None,
            client: None,
            room: None,
            started_at_ms: None,
            observe_refusals: None,
            sidecar: None,
            media_routes: None,
            device_audio: None,
            satellite_playback: None,
            screen_context: None,
            capture: None,
            link: None,
            model: None,
            reach: None,
            plain_faults: None,
        }],
    };

    assert_eq!(
        serde_json::to_value(AdminResponse::Presentation {
            presentation: presentation.clone(),
        })
        .unwrap(),
        json!({"type": "presentation", "presentation": presentation})
    );
    assert_eq!(
        serde_json::to_value(AdminRequest::GetPresentation).unwrap(),
        json!({"type": "get_presentation"})
    );
}

/// Protocol slice item 2: the
/// armed request's identity, its rearm generation and ONE terminal
/// receipt with a closed reason ride on `invocation_feedback` as
/// optional protocol-5 fields. A message without them (an older
/// gateway) still decodes, and a feedback without them serializes to the
/// exact protocol-5 bytes older clients already read.
#[test]
fn invocation_feedback_carries_request_identity_and_one_terminal_reason() {
    use super::{InvocationFeedbackKind, InvocationTerminalReason};
    let legacy: ServerEvent =
        serde_json::from_value(json!({"type": "invocation_feedback", "kind": "armed"})).unwrap();
    assert_eq!(
        legacy,
        ServerEvent::InvocationFeedback {
            kind: InvocationFeedbackKind::Armed,
            armed_request_id: None,
            rearm_generation: None,
            terminal: None,
            rearmed_request_id: None,
        }
    );
    assert_eq!(
        serde_json::to_value(&legacy).unwrap(),
        json!({"type": "invocation_feedback", "kind": "armed"})
    );
    let receipt = ServerEvent::InvocationFeedback {
        kind: InvocationFeedbackKind::DroppedLongDump,
        armed_request_id: Some("req-1".into()),
        rearm_generation: Some(0),
        terminal: Some(InvocationTerminalReason::Discarded),
        rearmed_request_id: Some("req-2".into()),
    };
    assert_eq!(
        serde_json::to_value(&receipt).unwrap(),
        json!({
            "type": "invocation_feedback",
            "kind": "dropped_long_dump",
            "armed_request_id": "req-1",
            "rearm_generation": 0,
            "terminal": "discarded",
            "rearmed_request_id": "req-2",
        })
    );
    let committed: ServerEvent = serde_json::from_value(json!({
        "type": "invocation_feedback",
        "kind": "committed",
        "armed_request_id": "req-2",
        "rearm_generation": 1,
        "terminal": "committed",
    }))
    .unwrap();
    assert!(matches!(
        committed,
        ServerEvent::InvocationFeedback {
            kind: InvocationFeedbackKind::Committed,
            terminal: Some(InvocationTerminalReason::Committed),
            rearm_generation: Some(1),
            ..
        }
    ));
    for (reason, wire) in [
        (InvocationTerminalReason::Acknowledged, "acknowledged"),
        (InvocationTerminalReason::Cancelled, "cancelled"),
        (InvocationTerminalReason::Committed, "committed"),
        (InvocationTerminalReason::Discarded, "discarded"),
        (InvocationTerminalReason::Expired, "expired"),
        (InvocationTerminalReason::Cleared, "cleared"),
        (InvocationTerminalReason::RadioClosed, "radio_closed"),
    ] {
        assert_eq!(serde_json::to_value(reason).unwrap(), json!(wire));
    }
    assert!(serde_json::from_value::<InvocationTerminalReason>(json!("lost")).is_err());
}

/// Protocol slice item 3: one typed voice-session
/// lifecycle event — starting, started, rotating, closing, closed (the
/// terminal close receipt) and start_rejected — additive within protocol
/// 5 and sent only to a client that declared `session_lifecycle`.
#[test]
fn session_lifecycle_event_is_typed_and_optional_fields_stay_off_the_wire() {
    use super::{SessionCloseCause, SessionCloseOutcome, SessionLifecycleStage};
    let starting = ServerEvent::SessionLifecycle {
        stage: SessionLifecycleStage::Starting,
        session_id: None,
        predecessor_session_id: None,
        continuity_id: None,
        cause: None,
        outcome: None,
    };
    assert_eq!(
        serde_json::to_value(&starting).unwrap(),
        json!({"type": "session_lifecycle", "stage": "starting"})
    );
    let closed: ServerEvent = serde_json::from_value(json!({
        "type": "session_lifecycle",
        "stage": "closed",
        "session_id": "s-1",
        "cause": "end_session",
        "outcome": "succeeded",
    }))
    .unwrap();
    assert_eq!(
        closed,
        ServerEvent::SessionLifecycle {
            stage: SessionLifecycleStage::Closed,
            session_id: Some("s-1".into()),
            predecessor_session_id: None,
            continuity_id: None,
            cause: Some(SessionCloseCause::EndSession),
            outcome: Some(SessionCloseOutcome::Succeeded),
        }
    );
    let rotating = ServerEvent::SessionLifecycle {
        stage: SessionLifecycleStage::Rotating,
        session_id: Some("s-2".into()),
        predecessor_session_id: Some("s-1".into()),
        continuity_id: None,
        cause: None,
        outcome: None,
    };
    assert_eq!(
        serde_json::to_value(&rotating).unwrap(),
        json!({
            "type": "session_lifecycle",
            "stage": "rotating",
            "session_id": "s-2",
            "predecessor_session_id": "s-1",
        })
    );
    for (stage, wire) in [
        (SessionLifecycleStage::Starting, "starting"),
        (SessionLifecycleStage::Started, "started"),
        (SessionLifecycleStage::StartRejected, "start_rejected"),
        (SessionLifecycleStage::Rotating, "rotating"),
        (SessionLifecycleStage::Closing, "closing"),
        (SessionLifecycleStage::Closed, "closed"),
    ] {
        assert_eq!(serde_json::to_value(stage).unwrap(), json!(wire));
    }
    for (outcome, wire) in [
        (SessionCloseOutcome::Succeeded, "succeeded"),
        (SessionCloseOutcome::Failed, "failed"),
        (SessionCloseOutcome::TimedOut, "timed_out"),
        (SessionCloseOutcome::CleanupUncertain, "cleanup_uncertain"),
    ] {
        assert_eq!(serde_json::to_value(outcome).unwrap(), json!(wire));
    }
    assert_eq!(
        serde_json::to_value(SessionCloseCause::GatewayStop).unwrap(),
        json!("gateway_stop")
    );
}
