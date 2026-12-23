//! Moved out of `tests.rs` (split, pure move): the Admin decimal, the radio receipt, the background-work and
//! playback-observation wire shapes, the interaction frames and the Admin health snapshots up to the herdr
//! confirmations.

use super::*;

#[test]
fn admin_decimal_u64_uses_canonical_lossless_json_strings() {
    for value in [0, 9_007_199_254_740_991, 9_007_199_254_740_992, u64::MAX] {
        let wire = AdminDecimalU64::from(value);
        let encoded = serde_json::to_string(&wire).unwrap();
        assert_eq!(encoded, format!("\"{value}\""));
        assert_eq!(
            serde_json::from_str::<AdminDecimalU64>(&encoded).unwrap(),
            wire
        );
        assert_eq!(wire.get(), value);
    }

    for malformed in [
        "0",
        "9007199254740992",
        "\"\"",
        "\"+1\"",
        "\"-1\"",
        "\" 1\"",
        "\"01\"",
        "\"1.0\"",
        "\"1e3\"",
        "\"18446744073709551616\"",
    ] {
        assert!(
            serde_json::from_str::<AdminDecimalU64>(malformed).is_err(),
            "accepted noncanonical Admin u64: {malformed}"
        );
    }
}

pub(super) fn radio_receipt() -> super::InteractionModeReceipt {
    super::InteractionModeReceipt {
        requested: None,
        effective: super::InteractionModeId::Radio,
        live: super::InteractionModeId::Radio,
        schema_version: 1,
        policy_digest: "a".repeat(64),
        source: super::InteractionModeSource::BuiltinDefault,
        apply_class: super::InteractionModeApplyClass::SessionRebind,
        generation: 1,
    }
}

#[test]
fn interaction_mode_id_wire_roundtrip_and_closed_set() {
    let cases = [
        (super::InteractionModeId::Radio, "\"radio\""),
        (
            super::InteractionModeId::OpenConversation,
            "\"open_conversation\"",
        ),
        (super::InteractionModeId::PushToTalk, "\"push_to_talk\""),
        (super::InteractionModeId::OneShot, "\"one_shot\""),
        (
            super::InteractionModeId::BoundedFollowUp,
            "\"bounded_follow_up\"",
        ),
        (super::InteractionModeId::Dictation, "\"dictation\""),
        (super::InteractionModeId::FullDuplex, "\"full_duplex\""),
    ];
    for (mode, wire) in cases {
        assert_eq!(serde_json::to_string(&mode).unwrap(), wire);
        assert_eq!(
            serde_json::from_str::<super::InteractionModeId>(wire).unwrap(),
            mode
        );
    }
    for bad in ["\"shadow\"", "\"off\"", "\"unknown_mode\""] {
        assert!(serde_json::from_str::<super::InteractionModeId>(bad).is_err());
    }
}

#[test]
fn session_started_reports_server_owned_continuity_identity() {
    let event = ServerEvent::SessionStarted {
        interaction_mode: radio_receipt(),
        session_id: "transport-session".to_string(),
        continuity_id: "room-exact-continuity".to_string(),
        model: Some("provider/model".to_string()),
        tools_bound: None,
    };

    assert_eq!(
        serde_json::to_value(event).unwrap(),
        json!({
            "type": "session_started",
            "interaction_mode": radio_receipt(),
            "session_id": "transport-session",
            "continuity_id": "room-exact-continuity",
            "model": "provider/model"
        })
    );
}

#[test]
fn herdr_lifecycle_receipt_is_exact_bounded_metadata_only() {
    let event = ServerEvent::HerdrAgentLifecycle {
        continuity_id: "room-continuity".to_string(),
        target: "reviewer".to_string(),
        pane_id: "p_1".to_string(),
        status: "blocked".to_string(),
        observer_generation: 3,
        observed_at_ms: 44,
        fresh: true,
        terminal: false,
    };
    assert_eq!(
        serde_json::to_value(event).unwrap(),
        json!({
            "type": "herdr_agent_lifecycle",
            "continuity_id": "room-continuity",
            "target": "reviewer",
            "pane_id": "p_1",
            "status": "blocked",
            "observer_generation": 3,
            "observed_at_ms": 44,
            "fresh": true,
            "terminal": false
        })
    );
}

#[test]
fn herdr_wait_settlement_is_bounded_metadata_without_a_pane_excerpt() {
    let event = ServerEvent::HerdrSemanticWaitSettled {
        wait_id: "wait-1".to_string(),
        continuity_id: "room-continuity".to_string(),
        target: "reviewer".to_string(),
        pane_id: "p_1".to_string(),
        observer_generation: 3,
        outcome: "matched".to_string(),
        agent_status: Some("done".to_string()),
    };
    let value = serde_json::to_value(event).unwrap();
    assert_eq!(
        value,
        json!({
            "type": "herdr_semantic_wait_settled",
            "wait_id": "wait-1",
            "continuity_id": "room-continuity",
            "target": "reviewer",
            "pane_id": "p_1",
            "observer_generation": 3,
            "outcome": "matched",
            "agent_status": "done"
        })
    );
    assert!(value.get("pane_excerpt").is_none());
    assert!(value.get("matched_line").is_none());
}

#[test]
fn background_work_settlement_has_exact_terminal_identity_and_payload() {
    let event = ServerEvent::BackgroundWorkSettled {
        event_id: "fox9-bg-event-0123456789abcdef0123456789abcdef".to_string(),
        work_id: "fox9-work-0123456789abcdef0123456789abcdef".to_string(),
        continuity_id: "room-continuity".to_string(),
        state: "completed".to_string(),
        generation: 2,
        settled_at_ms: 44,
        result: Some("bounded result".to_string()),
        failure: None,
        payload_retained: true,
    };
    assert_eq!(
        serde_json::to_value(event).unwrap(),
        json!({
            "type": "background_work_settled",
            "event_id": "fox9-bg-event-0123456789abcdef0123456789abcdef",
            "work_id": "fox9-work-0123456789abcdef0123456789abcdef",
            "continuity_id": "room-continuity",
            "state": "completed",
            "generation": 2,
            "settled_at_ms": 44,
            "result": "bounded result",
            "failure": null,
            "payload_retained": true
        })
    );
}

#[test]
fn background_work_settlement_can_carry_privacy_stripped_terminal_metadata() {
    let event = ServerEvent::BackgroundWorkSettled {
        event_id: "fox9-bg-event-0123456789abcdef0123456789abcdef".to_string(),
        work_id: "fox9-work-0123456789abcdef0123456789abcdef".to_string(),
        continuity_id: "room-continuity".to_string(),
        state: "completed".to_string(),
        generation: 2,
        settled_at_ms: 44,
        result: None,
        failure: None,
        payload_retained: false,
    };
    assert_eq!(
        serde_json::to_value(event).unwrap(),
        json!({
            "type": "background_work_settled",
            "event_id": "fox9-bg-event-0123456789abcdef0123456789abcdef",
            "work_id": "fox9-work-0123456789abcdef0123456789abcdef",
            "continuity_id": "room-continuity",
            "state": "completed",
            "generation": 2,
            "settled_at_ms": 44,
            "result": null,
            "failure": null,
            "payload_retained": false
        })
    );
}

#[test]
fn background_work_settlement_acknowledges_only_the_server_event_id() {
    let event: ClientControl = serde_json::from_value(json!({
        "type": "background_work_settled_ack",
        "event_id": "fox9-bg-event-0123456789abcdef0123456789abcdef"
    }))
    .unwrap();

    assert_eq!(
        event,
        ClientControl::BackgroundWorkSettledAck {
            event_id: "fox9-bg-event-0123456789abcdef0123456789abcdef".to_string(),
        }
    );
}

#[test]
fn playback_observation_deserializes_with_exact_playback_correlation() {
    let event: ClientControl = serde_json::from_value(json!({
        "type": "audio_playback_observed",
        "turn_id": "turn-2",
        "playback_id": "17",
        "active": true
    }))
    .unwrap();

    assert_eq!(
        event,
        ClientControl::AudioPlaybackObserved {
            turn_id: "turn-2".to_string(),
            playback_id: "17".to_string(),
            active: true,
            played_ms: None,
            media_chunks: None,
        }
    );
}

#[test]
fn playback_observation_carries_the_optional_playout_stamp() {
    // the stamp rides the existing per-frame heartbeat and
    // stays off the wire when the client has nothing to say.
    let stamped: ClientControl = serde_json::from_value(json!({
        "type": "audio_playback_observed",
        "turn_id": "turn-2",
        "playback_id": "17",
        "active": true,
        "played_ms": 1234.5,
        "media_chunks": 15
    }))
    .unwrap();
    assert_eq!(
        stamped,
        ClientControl::AudioPlaybackObserved {
            turn_id: "turn-2".to_string(),
            playback_id: "17".to_string(),
            active: true,
            played_ms: Some(1234.5),
            media_chunks: Some(15),
        }
    );
    let bare = ClientControl::AudioPlaybackObserved {
        turn_id: "turn-2".to_string(),
        playback_id: "17".to_string(),
        active: false,
        played_ms: None,
        media_chunks: None,
    };
    assert_eq!(
        serde_json::to_value(&bare).unwrap(),
        json!({ "type": "audio_playback_observed", "turn_id": "turn-2", "playback_id": "17", "active": false })
    );
}

#[test]
fn playback_reference_observation_deserializes_with_exact_echo_risk_lease() {
    let event: ClientControl = serde_json::from_value(json!({
        "type": "audio_playback_reference_observed",
        "turn_id": "turn-2",
        "playback_id": "17",
        "calibrated": false
    }))
    .unwrap();

    assert_eq!(
        event,
        ClientControl::AudioPlaybackReferenceObserved {
            turn_id: "turn-2".to_string(),
            playback_id: "17".to_string(),
            calibrated: false,
        }
    );
}

#[test]
fn audio_chunk_metadata_serializes_before_binary_payload() {
    let event = ServerEvent::AudioChunk {
        turn_id: "turn-7".to_string(),
        index: "9".to_string(),
        byte_len: 4096,
        sample_rate_hz: 22_050,
        channels: 1,
    };

    assert_eq!(
        serde_json::to_value(event).unwrap(),
        json!({
            "type": "audio_chunk",
            "turn_id": "turn-7",
            "index": "9",
            "byte_len": 4096,
            "sample_rate_hz": 22_050,
            "channels": 1
        })
    );
}

#[test]
fn owner_admission_rejects_hello_without_owner() {
    let hello = json!({"type": "hello", "client": "same-display-name",
        "capabilities": {"protocol_version": PROTOCOL_VERSION, "tools": [], "avatar_actions": []}, "debug_traces": false});
    assert!(
        serde_json::from_value::<ClientControl>(hello).is_err(),
        "persistent clients must not acquire implicit shared ownership"
    );
}

#[test]
fn procedure_event_serializes_closed_words_and_outcomes() {
    let event = ServerEvent::Procedure {
        word: ProcedureWord::OverAndOut,
        outcome: ProcedureOutcome::Completed,
        turn_id: None,
        session_id: "s-2".to_string(),
        seq: 4,
        at_ms: 1_700_000_000_000,
    };
    assert_eq!(
        serde_json::to_value(event).unwrap(),
        json!({
            "type": "procedure",
            "word": "over_and_out",
            "outcome": "completed",
            "turn_id": null,
            "session_id": "s-2",
            "seq": 4,
            "at_ms": 1_700_000_000_000_u64
        })
    );
}

#[test]
fn mood_event_and_feedback_serialize_palette_keys_only() {
    let event = ServerEvent::Mood {
        mood: "calm".to_string(),
        voice: Some("operator-calm".to_string()),
        source: MoodSource::Brain,
        turn_id: Some("t-1".to_string()),
        seq: 1,
        at_ms: 1_700_000_000_000,
    };
    assert_eq!(
        serde_json::to_value(event).unwrap(),
        json!({
            "type": "mood", "mood": "calm", "voice": "operator-calm", "source": "brain",
            "turn_id": "t-1", "seq": 1, "at_ms": 1_700_000_000_000_u64
        })
    );
    let control: ClientControl = serde_json::from_value(json!({
        "type": "mood_feedback", "turn_id": "t-1", "verdict": "wrong"
    }))
    .unwrap();
    assert_eq!(
        control,
        ClientControl::MoodFeedback {
            turn_id: "t-1".to_string(),
            verdict: MoodVerdict::Wrong
        }
    );
}

#[test]
fn chip_events_serialize_ids_kinds_and_reasons() {
    let chip = ServerEvent::Chip {
        id: 7,
        kind: ChipKind::Radio,
        text_key: "go_ahead".to_string(),
        tone: ChipTone::Armed,
        turn_id: None,
        ttl_ms: 0,
        seq: 3,
        at_ms: 1_700_000_000_000,
        action: None,
    };
    assert_eq!(
        serde_json::to_value(chip).unwrap(),
        json!({
            "type": "chip", "id": 7, "kind": "radio", "text_key": "go_ahead", "tone": "armed",
            "turn_id": null, "ttl_ms": 0, "seq": 3, "at_ms": 1_700_000_000_000_u64
        })
    );
    let cleared = ServerEvent::ChipCleared {
        id: 7,
        kind: ChipKind::Radio,
        reason: ChipClearReason::Consumed,
        seq: 4,
        at_ms: 1_700_000_000_500,
    };
    assert_eq!(
        serde_json::to_value(cleared).unwrap()["reason"],
        json!("consumed")
    );
}

#[test]
fn get_state_round_trips_and_the_snapshot_serializes() {
    let control: ClientControl = serde_json::from_value(json!({ "type": "get_state" })).unwrap();
    assert_eq!(control, ClientControl::GetState);
    let state = ServerEvent::State {
        presence: None,
        chips: vec![FrontendChip {
            id: 2,
            kind: ChipKind::Mood,
            text_key: "mood:calm".to_string(),
            tone: ChipTone::Mood,
            turn_id: Some("t-1".to_string()),
            ttl_ms: 1_200,
            seq: 5,
            action: None,
        }],
        mood_current: Some("calm".to_string()),
        features: vec!["presence".to_string()],
        seq: 1,
        at_ms: 1_700_000_000_000,
        signed_approval: None,
    };
    let value = serde_json::to_value(state).unwrap();
    assert_eq!(value["type"], "state");
    assert_eq!(value["presence"], serde_json::Value::Null);
    assert_eq!(value["chips"][0]["text_key"], "mood:calm");
    assert_eq!(value["chips"][0]["ttl_ms"], 1_200);
    assert!(value.get("signed_approval").is_none(), "absent, not null");
}

/// A reconnecting Glyph's snapshot carries the signed-only
/// request its card waits on; an older snapshot (no key) still reads.
#[test]
fn the_state_snapshot_carries_a_pending_signed_approval() {
    let state = ServerEvent::State {
        presence: None,
        chips: vec![],
        mood_current: None,
        features: vec![],
        seq: 2,
        at_ms: 1_800_000_000_000,
        signed_approval: Some(PendingSignedApproval {
            id: "a7deadbeef".into(),
            words: "golden mountain".into(),
            deadline_ms: 1_800_000_060_000,
        }),
    };
    let wire = serde_json::to_value(&state).unwrap();
    assert_eq!(
        wire["signed_approval"],
        json!({"id": "a7deadbeef", "words": "golden mountain", "deadline_ms": 1_800_000_060_000u64})
    );
    assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), state);
    let older = json!({"type": "state", "presence": null, "chips": [], "mood_current": null,
        "features": [], "seq": 1, "at_ms": 1});
    assert!(matches!(
        serde_json::from_value::<ServerEvent>(older).unwrap(),
        ServerEvent::State {
            signed_approval: None,
            ..
        }
    ));
}

/// A home action refused because the operator denied its
/// approval carries the typed denial; every other row omits the key.
#[test]
fn a_home_action_row_carries_the_operator_denial_only_when_denied() {
    let denial = OperatorDenial {
        path: "signed".into(),
        by: "glyph".into(),
    };
    let wire = serde_json::to_value(&denial).unwrap();
    assert_eq!(wire, json!({"path": "signed", "by": "glyph"}));
    let row: AdminHomeAction = serde_json::from_value(json!({
        "at_ms": "1", "subject": "front-door/lock", "kind": "lock", "verb": "unlock",
        "value": null, "tier": "confirm", "ok": false, "reason": "denied_by_operator",
        "ack_source": null, "ack_detail": null, "ack_ms": null, "before": null,
        "after": null, "undo_verb": null, "undo_value": null, "error": null,
        "candidates": [], "elapsed_ms": "0", "owner": null,
        "operator_denial": {"path": "signed", "by": "glyph"}
    }))
    .unwrap();
    assert_eq!(row.operator_denial, Some(denial));
    let mut plain = row.clone();
    plain.operator_denial = None;
    assert!(serde_json::to_value(&plain)
        .unwrap()
        .get("operator_denial")
        .is_none());
}

#[test]
fn session_started_serializes_current_model() {
    let event = ServerEvent::SessionStarted {
        interaction_mode: radio_receipt(),
        session_id: "session-1".to_string(),
        continuity_id: "room-continuity-1".to_string(),
        model: Some("qwen3.6-35b".to_string()),
        tools_bound: None,
    };

    assert_eq!(
        serde_json::to_value(event).unwrap(),
        json!({
            "type": "session_started",
            "interaction_mode": radio_receipt(),
            "session_id": "session-1",
            "continuity_id": "room-continuity-1",
            "model": "qwen3.6-35b"
        })
    );
}

// the client's STT source is optional on a text utterance —
// it round-trips when Vigil's browser dictation sends it, and a bare
// utterance (typed text, an older client) decodes with the source absent
// and serialises without the key.
#[test]
fn text_utterance_stt_source_is_optional_and_round_trips() {
    let flagged = ClientControl::TextUtterance {
        text: "turn the lights off".to_string(),
        stt_source: Some("browser".to_string()),
        utterance_id: None,
        capture: None,
    };
    let value = serde_json::to_value(&flagged).unwrap();
    assert_eq!(
        value,
        json!({"type": "text_utterance", "text": "turn the lights off", "stt_source": "browser"})
    );
    let back: ClientControl = serde_json::from_value(value).unwrap();
    assert_eq!(back, flagged);

    let bare: ClientControl = serde_json::from_value(json!({
        "type": "text_utterance",
        "text": "turn the lights off"
    }))
    .unwrap();
    assert_eq!(
        bare,
        ClientControl::TextUtterance {
            text: "turn the lights off".to_string(),
            stt_source: None,
            utterance_id: None,
            capture: None,
        }
    );
    assert_eq!(
        serde_json::to_value(&bare).unwrap(),
        json!({"type": "text_utterance", "text": "turn the lights off"})
    );
}

// a typed line's client id rides
// `text_utterance` and comes back on the turn's `user_transcript`;
// both are optional, absent keys decode, and absent ids serialise
// without the key (an older peer sees the frame it always saw).
#[test]
fn utterance_id_is_optional_on_the_line_and_its_transcript() {
    let line = ClientControl::TextUtterance {
        text: "what time is it".to_string(),
        stt_source: None,
        utterance_id: Some("tui-7".to_string()),
        capture: None,
    };
    let value = serde_json::to_value(&line).unwrap();
    assert_eq!(
        value,
        json!({"type": "text_utterance", "text": "what time is it", "utterance_id": "tui-7"})
    );
    assert_eq!(
        serde_json::from_value::<ClientControl>(value).unwrap(),
        line
    );

    let echoed = ServerEvent::UserTranscript {
        session_id: "session-7".to_string(),
        text: "what time is it".to_string(),
        final_: true,
        confidence: Some(1.0),
        replaces: None,
        utterance_id: Some("tui-7".to_string()),
        capture: None,
    };
    let value = serde_json::to_value(&echoed).unwrap();
    assert_eq!(value["utterance_id"], "tui-7");
    assert_eq!(
        serde_json::from_value::<ServerEvent>(value).unwrap(),
        echoed
    );

    let old: ServerEvent = serde_json::from_value(json!({
        "type": "user_transcript",
        "session_id": "session-7",
        "text": "what time is it",
        "final": true,
        "confidence": null
    }))
    .unwrap();
    assert!(matches!(
        old,
        ServerEvent::UserTranscript {
            utterance_id: None,
            ..
        }
    ));
}

// the bound tool count is optional on the bind frame — it
// round-trips when the gateway sends it, and a frame from an older
// gateway (no field) still decodes, with the count absent.
#[test]
fn session_started_tools_bound_is_optional_and_round_trips() {
    let event = ServerEvent::SessionStarted {
        interaction_mode: radio_receipt(),
        session_id: "session-1".to_string(),
        continuity_id: "room-continuity-1".to_string(),
        model: None,
        tools_bound: Some(75),
    };
    let value = serde_json::to_value(&event).unwrap();
    assert_eq!(value["tools_bound"], json!(75));
    let back: ServerEvent = serde_json::from_value(value).unwrap();
    assert_eq!(back, event);

    let older: ServerEvent = serde_json::from_value(json!({
        "type": "session_started",
        "interaction_mode": radio_receipt(),
        "session_id": "session-1",
        "continuity_id": "room-continuity-1",
        "model": null
    }))
    .unwrap();
    assert!(matches!(
        older,
        ServerEvent::SessionStarted {
            tools_bound: None,
            ..
        }
    ));
}

#[test]
fn start_session_deserializes_an_independent_voice_selection() {
    let event: ClientControl = serde_json::from_value(json!({
        "type": "start_session",
        "agent": "operator",
        "workspace": "catalog/agents/operator",
        "loadout": "default",
        "persona": "alex-grant",
        "voice": "michael-lewis",
        "model": null
    }))
    .unwrap();

    assert_eq!(
        event,
        ClientControl::StartSession {
            interaction_mode: None,
            agent: "operator".to_string(),
            workspace: "catalog/agents/operator".to_string(),
            loadout: Some("default".to_string()),
            persona: Some("alex-grant".to_string()),
            voice: Some("michael-lewis".to_string()),
            model: None,
        }
    );
}

#[test]
fn voice_profiles_serialize_effective_gateway_voice_provenance() {
    let event = ServerEvent::VoiceProfilesAvailable {
        personas: vec![PersonaProfile {
            id: "alex-grant".to_string(),
            display_name: "Alex Grant".to_string(),
            voices: vec![VoiceProfile {
                id: "onyx-daniel".to_string(),
                label: "Onyx Daniel".to_string(),
                description: Some("Calm field operator".to_string()),
            }],
            default_voice: Some("onyx-daniel".to_string()),
        }],
        current_persona: "alex-grant".to_string(),
        current_voice: "onyx-daniel".to_string(),
        current_voice_label: "Onyx Daniel".to_string(),
        voice_source: "persona-manifest".to_string(),
        voice_selection_locked: false,
    };

    assert_eq!(
        serde_json::to_value(event).unwrap(),
        json!({
            "type": "voice_profiles_available",
            "personas": [{
                "id": "alex-grant",
                "display_name": "Alex Grant",
                "voices": [{
                    "id": "onyx-daniel",
                    "label": "Onyx Daniel",
                    "description": "Calm field operator"
                }],
                "default_voice": "onyx-daniel"
            }],
            "current_persona": "alex-grant",
            "current_voice": "onyx-daniel",
            "current_voice_label": "Onyx Daniel",
            "voice_source": "persona-manifest",
            "voice_selection_locked": false
        })
    );
}

#[test]
fn user_transcript_serializes_its_authoritative_session_identity() {
    let event = ServerEvent::UserTranscript {
        session_id: "session-7".to_string(),
        text: "open the garage".to_string(),
        final_: true,
        confidence: None,
        replaces: None,
        utterance_id: None,
        capture: None,
    };

    assert_eq!(
        serde_json::to_value(event).unwrap(),
        json!({
            "type": "user_transcript",
            "session_id": "session-7",
            "text": "open the garage",
            "final": true,
            "confidence": null,
        })
    );
}
