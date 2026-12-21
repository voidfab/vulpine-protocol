//! Moved out of lib.rs's test module; a pure move, `super::*` still reaches the crate root.

use serde_json::json;

use super::*;

#[test]
fn memo_submission_requires_exact_explicit_target_shape() {
    let mut request = json!({"type": "start_background_work", "source": "voice_memo", "question": "private words", "ref_id": "memo-1"});
    assert!(serde_json::from_value::<AdminRequest>(request.clone()).is_err());
    let target = json!({"owner_id": "owner", "lease_generation": 1, "continuity_id": "continuity", "continuity_binding": "binding"});
    request["target"] = target.clone();
    let parsed = serde_json::from_value::<AdminRequest>(request.clone()).unwrap();
    assert_eq!(serde_json::to_value(parsed).unwrap(), request);
    for missing in [
        "owner_id",
        "lease_generation",
        "continuity_id",
        "continuity_binding",
    ] {
        let mut bad = request.clone();
        bad["target"].as_object_mut().unwrap().remove(missing);
        assert!(serde_json::from_value::<AdminRequest>(bad).is_err());
    }
    request["target"]["audience"] = json!("global");
    assert!(serde_json::from_value::<AdminRequest>(request).is_err());
}

#[test]
fn interaction_phase_rejects_unsupported_and_local_only_wire_values() {
    for phase in [
        json!("future_phase"),
        json!("connecting"),
        json!("error"),
        json!("Listening"),
        json!(" listening"),
        json!("listening "),
        json!(null),
        json!(42),
        json!({}),
        json!([]),
    ] {
        assert!(
            serde_json::from_value::<ServerEvent>(json!({"type": "phase", "phase": phase}))
                .is_err(),
            "unsupported interaction phase must be rejected: {phase}"
        );
    }
    assert!(serde_json::from_value::<ServerEvent>(json!({"type": "phase"})).is_err());
}

#[test]
fn interaction_phase_preserves_the_six_wire_values() {
    for phase in [
        "idle",
        "listening",
        "armed",
        "thinking",
        "speaking",
        "interrupted",
    ] {
        let wire = json!({"type": "phase", "phase": phase});
        let event: ServerEvent = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(serde_json::to_value(event).unwrap(), wire);
    }
}

/// The optional `call` control is the bare tagged object on
/// the wire, in both directions, and carries no field a client must fill.
#[test]
fn call_control_is_a_bare_tagged_object() {
    let wire = json!({"type": "call"});
    let parsed: ClientControl = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(parsed, ClientControl::Call);
    assert_eq!(serde_json::to_value(&parsed).unwrap(), wire);
    assert_eq!(
        serde_json::to_string(&ClientControl::Call).unwrap(),
        r#"{"type":"call"}"#
    );
    // Unknown fields from a newer client are tolerated, as on every control.
    assert_eq!(
        serde_json::from_value::<ClientControl>(json!({"type": "call", "reason": "key"})).unwrap(),
        ClientControl::Call
    );
}

/// The satellite's controls are one tagged frame whose
/// `control` is tagged by `kind`; the dial's two fields are optional and
/// absent from the wire when unset.
#[test]
fn satellite_control_frames_round_trip() {
    let cases = [
        (
            json!({"type": "satellite_control", "control": {"kind": "button_press", "press": "single"}}),
            SatelliteInput::ButtonPress {
                press: SatellitePress::Single,
            },
        ),
        (
            json!({"type": "satellite_control", "control": {"kind": "button_press", "press": "long"}}),
            SatelliteInput::ButtonPress {
                press: SatellitePress::Long,
            },
        ),
        (
            json!({"type": "satellite_control", "control": {"kind": "dial", "delta": -2}}),
            SatelliteInput::Dial {
                delta: Some(-2),
                value: None,
            },
        ),
        (
            json!({"type": "satellite_control", "control": {"kind": "mute", "on": true}}),
            SatelliteInput::Mute { on: true },
        ),
    ];
    for (wire, control) in cases {
        let parsed: ClientControl = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(parsed, ClientControl::SatelliteControl { control });
        assert_eq!(serde_json::to_value(&parsed).unwrap(), wire);
    }
    assert!(serde_json::from_value::<ClientControl>(json!({
        "type": "satellite_control",
        "control": {"kind": "button_press", "press": "triple"}
    }))
    .is_err());
}

/// The gateway → satellite state frame; both fields are
/// optional and absent stays absent on the wire.
#[test]
fn satellite_state_event_carries_optional_volume_and_mute() {
    let full = ServerEvent::SatelliteState {
        volume: Some(31),
        muted: Some(true),
    };
    let wire = json!({ "type": "satellite_state", "volume": 31, "muted": true });
    assert_eq!(serde_json::to_value(&full).unwrap(), wire);
    assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), full);
    let bare: ServerEvent = serde_json::from_value(json!({ "type": "satellite_state" })).unwrap();
    assert_eq!(
        bare,
        ServerEvent::SatelliteState {
            volume: None,
            muted: None
        }
    );
    assert_eq!(
        serde_json::to_value(&bare).unwrap(),
        json!({ "type": "satellite_state" })
    );
}

/// Stage 1: a client that predates the residual metrics still
/// parses (the field defaults to None), a client that sends them
/// round-trips them exactly, and a hint without them serialises to the
/// pre-stage-1 wire shape so replay fixtures stay byte-stable.
#[test]
fn playback_finished_playout_report_is_optional_on_the_wire() {
    let legacy: ClientControl = serde_json::from_value(json!({
        "type": "audio_playback_finished",
        "turn_id": "t1",
        "playback_id": "p1",
    }))
    .unwrap();
    assert_eq!(
        legacy,
        ClientControl::AudioPlaybackFinished {
            turn_id: "t1".into(),
            playback_id: "p1".into(),
            playout: None,
        }
    );
    assert!(serde_json::to_value(&legacy)
        .unwrap()
        .get("playout")
        .is_none());
    let wire = json!({
        "type": "audio_playback_finished",
        "turn_id": "t1",
        "playback_id": "p1",
        "playout": {
            "chunks": 21,
            "gaps": 2,
            "gap_ms": 137,
            "max_gap_ms": 90,
            "min_buffer_ahead_ms": 0,
        },
    });
    let parsed: ClientControl = serde_json::from_value(wire.clone()).unwrap();
    let ClientControl::AudioPlaybackFinished { playout, .. } = &parsed else {
        panic!("wrong variant");
    };
    assert_eq!(
        playout,
        &Some(PlaybackPlayoutReport {
            chunks: 21,
            gaps: 2,
            gap_ms: 137,
            max_gap_ms: 90,
            min_buffer_ahead_ms: 0,
            output_stalled: None,
            drains: None,
        })
    );
    assert_eq!(serde_json::to_value(&parsed).unwrap(), wire);
}

/// A stalled output rides the finish's playout report as
/// an optional field — absent on the wire when nothing stalled (an old
/// gateway sees the unchanged message), and an unknown edge or context
/// state from a newer client still parses. Protocol 5, no bump.
#[test]
fn playout_report_carries_an_optional_output_stall() {
    let wire = json!({
        "type": "audio_playback_finished",
        "turn_id": "turn-3",
        "playback_id": "4",
        "playout": {
            "chunks": 5,
            "gaps": 0,
            "gap_ms": 0,
            "max_gap_ms": 0,
            "min_buffer_ahead_ms": 120,
            "output_stalled": { "edge": "mid_reply", "lag_ms": 640, "context_state": "running" },
        },
    });
    let parsed: ClientControl = serde_json::from_value(wire.clone()).unwrap();
    let ClientControl::AudioPlaybackFinished { playout, .. } = &parsed else {
        panic!("wrong variant");
    };
    assert_eq!(
        playout.unwrap().output_stalled,
        Some(PlaybackOutputStall {
            edge: PlaybackStallEdge::MidReply,
            lag_ms: 640,
            context_state: PlaybackOutputState::Running,
        })
    );
    assert_eq!(serde_json::to_value(&parsed).unwrap(), wire);
    let future: PlaybackOutputStall = serde_json::from_value(
        json!({ "edge": "on_resume", "lag_ms": -5, "context_state": "hibernating" }),
    )
    .unwrap();
    assert_eq!(future.edge, PlaybackStallEdge::Unknown);
    assert_eq!(future.context_state, PlaybackOutputState::Other);
    let calm = PlaybackPlayoutReport {
        chunks: 1,
        gaps: 0,
        gap_ms: 0,
        max_gap_ms: 0,
        min_buffer_ahead_ms: 0,
        output_stalled: None,
        drains: None,
    };
    assert!(serde_json::to_value(calm)
        .unwrap()
        .get("output_stalled")
        .is_none());
}

#[test]
fn vad_hint_residual_metrics_are_optional_on_the_wire() {
    let legacy: ClientControl =
        serde_json::from_value(json!({ "type": "vad_hint", "speaking": true, "confidence": 0.5 }))
            .unwrap();
    assert_eq!(
        legacy,
        ClientControl::VadHint {
            speaking: true,
            confidence: Some(0.5),
            residual: None,
        }
    );
    assert_eq!(
        serde_json::to_value(&legacy).unwrap(),
        json!({ "type": "vad_hint", "speaking": true, "confidence": 0.5 })
    );

    let wire = json!({
        "type": "vad_hint",
        "speaking": false,
        "confidence": 0.0,
        "residual": {
            "correlation": 0.875,
            "residual_rms": 0.0625,
            "input_rms": 0.25,
            "echo_delay_samples": 1_812,
            "reference_valid": true,
            "frame_samples": 2_048,
        },
    });
    let control: ClientControl = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(
        control,
        ClientControl::VadHint {
            speaking: false,
            confidence: Some(0.0),
            residual: Some(PlaybackResidualMetrics {
                correlation: 0.875,
                residual_rms: 0.0625,
                input_rms: 0.25,
                echo_delay_samples: Some(1_812),
                reference_valid: true,
                frame_samples: 2_048,
            }),
        }
    );
    assert_eq!(serde_json::to_value(&control).unwrap(), wire);

    let fail_closed: ClientControl = serde_json::from_value(json!({
        "type": "vad_hint",
        "speaking": false,
        "confidence": null,
        "residual": {
            "correlation": 1.0,
            "residual_rms": 0.0,
            "input_rms": 0.02,
            "reference_valid": false,
            "frame_samples": 2_048,
        },
    }))
    .unwrap();
    let ClientControl::VadHint {
        residual: Some(metrics),
        ..
    } = fail_closed
    else {
        panic!("expected residual metrics");
    };
    assert_eq!(metrics.echo_delay_samples, None);
    assert!(!metrics.reference_valid);
}

#[test]
fn legacy_capabilities_deserialize_as_todays_overlay_glyph() {
    let capabilities: FrontendCapabilities = serde_json::from_value(json!({
        "protocol_version": PROTOCOL_VERSION,
        "audio": {"input_pcm": true, "output_pcm": true, "sample_rates_hz": [24000]},
        "tools": [], "avatar_actions": []
    }))
    .unwrap();
    assert_eq!(capabilities.kind, FrontendKind::Overlay);
    assert_eq!(capabilities.role, FrontendRole::Full);
    assert_eq!(capabilities.room, None);
    assert_eq!(capabilities.speech, None);
    let audio = capabilities.audio.as_ref().unwrap();
    assert_eq!(audio.frame_ms, None);
    assert!(!audio.reference_channel && !audio.playback_ack);
    let wire = serde_json::to_value(&capabilities).unwrap();
    assert_eq!(wire["kind"], json!("overlay"));
    assert_eq!(wire["role"], json!("full"));
    assert!(wire.get("room").is_none() && wire.get("speech").is_none());
    assert!(wire["audio"].get("frame_ms").is_none());
}

#[test]
fn satellite_capabilities_round_trip_with_device_owned_wake_and_aec() {
    let wire = json!({
        "protocol_version": PROTOCOL_VERSION,
        "audio": {
            "input_pcm": true, "output_pcm": true, "sample_rates_hz": [24000],
            "frame_ms": 20, "reference_channel": true, "playback_ack": true
        },
        "tools": [], "avatar_actions": [],
        "kind": "satellite", "role": "full", "room": "kitchen",
        "speech": {"wake": "device", "aec": "device"}
    });
    let capabilities: FrontendCapabilities = serde_json::from_value(wire).unwrap();
    assert_eq!(capabilities.kind, FrontendKind::Satellite);
    assert_eq!(capabilities.room.as_deref(), Some("kitchen"));
    let speech = capabilities.speech.unwrap();
    assert_eq!(speech.wake, WakeOwner::Device);
    assert_eq!(speech.aec, AecOwner::Device);
    assert_eq!(speech.stt, SpeechStageOwner::Gateway);
    let again: FrontendCapabilities =
        serde_json::from_value(serde_json::to_value(&capabilities).unwrap()).unwrap();
    assert_eq!(again, capabilities);
}

#[test]
fn playback_done_deserializes_with_turn_and_playback_correlation() {
    let event: ClientControl = serde_json::from_value(json!({
        "type": "playback_done", "turn_id": "turn-2", "playback_id": "17", "audible_ms": 4320
    }))
    .unwrap();
    assert_eq!(
        event,
        ClientControl::PlaybackDone {
            turn_id: "turn-2".to_string(),
            playback_id: "17".to_string(),
            audible_ms: 4320,
        }
    );
}

#[test]
fn speak_is_a_plain_text_client_control() {
    let control: ClientControl =
        serde_json::from_value(json!({ "type": "speak", "text": "Line check." })).unwrap();
    assert_eq!(
        control,
        ClientControl::Speak {
            text: "Line check.".to_string(),
            room: None,
        }
    );
    assert_eq!(
        serde_json::to_value(&control).unwrap(),
        json!({ "type": "speak", "text": "Line check." })
    );
}

#[test]
fn speak_room_is_additive_and_round_trips() {
    let routed: ClientControl =
        serde_json::from_value(json!({ "type": "speak", "text": "Dinner.", "room": "kitchen" }))
            .unwrap();
    assert_eq!(
        routed,
        ClientControl::Speak {
            text: "Dinner.".to_string(),
            room: Some("kitchen".to_string()),
        }
    );
    assert_eq!(
        serde_json::to_value(&routed).unwrap(),
        json!({ "type": "speak", "text": "Dinner.", "room": "kitchen" })
    );
}

/// /: the dictation frames are additive on
/// protocol 5 — snake_case tags, `literal` defaulting to true on the
/// hold, the proof carried whole, and the three server frames keyed by
/// the same `request_id`.
#[test]
fn dictation_hold_and_insert_frames_are_additive_and_round_trip() {
    let pressed: ClientControl =
        serde_json::from_value(json!({ "type": "dictation_hold", "state": "pressed" })).unwrap();
    assert_eq!(
        pressed,
        ClientControl::DictationHold {
            state: DictationHoldState::Pressed,
            literal: true,
            focus: None,
            source: None,
            delivery: None,
            always_llm_tidy: None,
        }
    );
    // The Glyph's shape (2026-10-03): the frontmost app at key-down.
    let focused: ClientControl = serde_json::from_value(json!({
        "type": "dictation_hold", "state": "pressed", "literal": true,
        "focus": { "pid": 4242, "bundle_id": "com.apple.TextEdit" },
    }))
    .unwrap();
    assert_eq!(
        focused,
        ClientControl::DictationHold {
            state: DictationHoldState::Pressed,
            literal: true,
            focus: Some(DictationFocus {
                pid: Some(4242),
                bundle_id: Some("com.apple.TextEdit".to_string()),
            }),
            source: None,
            delivery: None,
            always_llm_tidy: None,
        }
    );
    // a hold fed from outside the client says so; the
    // field round-trips and is omitted when absent.
    let remote: ClientControl = serde_json::from_value(json!({
        "type": "dictation_hold", "state": "pressed", "source": "remote",
    }))
    .unwrap();
    assert_eq!(
        remote,
        ClientControl::DictationHold {
            state: DictationHoldState::Pressed,
            literal: true,
            focus: None,
            source: Some(DictationHoldSource::Remote),
            delivery: None,
            always_llm_tidy: None,
        }
    );
    assert_eq!(
        serde_json::to_value(&remote).unwrap(),
        json!({ "type": "dictation_hold", "state": "pressed", "literal": true, "source": "remote" })
    );
    let released: ClientControl = serde_json::from_value(
        json!({ "type": "dictation_hold", "state": "released", "literal": false }),
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(&released).unwrap(),
        json!({ "type": "dictation_hold", "state": "released", "literal": false })
    );
    // The screen agent's write receipt (the Swift lane, 2026-10-03),
    // relayed whole.
    let inserted: ClientControl = serde_json::from_value(json!({
        "type": "dictation_inserted",
        "request_id": "dict-1",
        "proof": {
            "receipt_id": "r-7", "location": 40, "length": 12, "chars": 12,
            "text_provable": true, "binding": "range",
        },
    }))
    .unwrap();
    assert_eq!(
        inserted,
        ClientControl::DictationInserted {
            request_id: "dict-1".to_string(),
            proof: Some(InsertProof {
                receipt_id: "r-7".to_string(),
                location: 40,
                length: 12,
                chars: 12,
                text_provable: true,
                binding: InsertBinding::Range,
            }),
            refused: None,
        }
    );
    // the agent refused at the moment of typing; the
    // client relays the refusal on the same control, with no proof.
    let refused: ClientControl = serde_json::from_value(json!({
        "type": "dictation_inserted",
        "request_id": "dict-2",
        "refused": {
            "reason": "target_changed_app",
            "expected": "com.apple.TextEdit", "actual": "com.apple.Safari",
        },
    }))
    .unwrap();
    assert_eq!(
        refused,
        ClientControl::DictationInserted {
            request_id: "dict-2".to_string(),
            proof: None,
            refused: Some(InsertRefusal {
                reason: "target_changed_app".to_string(),
                expected: Some("com.apple.TextEdit".to_string()),
                actual: Some("com.apple.Safari".to_string()),
            }),
        }
    );
    // The bundle ids are optional; a reason alone parses.
    let bare: ClientControl = serde_json::from_value(json!({
        "type": "dictation_inserted", "request_id": "dict-3",
        "refused": { "reason": "secure_field" },
    }))
    .unwrap();
    assert!(matches!(
        bare,
        ClientControl::DictationInserted {
            proof: None,
            refused: Some(InsertRefusal {
                expected: None,
                actual: None,
                ..
            }),
            ..
        }
    ));
    // The agent's erase answer: the outcome word plus its own detail.
    let erased: ClientControl = serde_json::from_value(json!({
        "type": "dictation_erased", "request_id": "dict-1", "outcome": "refused",
        "reason": "binding_broken", "binding_intact": false,
    }))
    .unwrap();
    assert_eq!(
        erased,
        ClientControl::DictationErased {
            request_id: "dict-1".to_string(),
            outcome: EraseOutcome::Refused,
            reason: Some("binding_broken".to_string()),
            method: None,
            chars: None,
            binding_intact: Some(false),
            binding_reason: None,
        }
    );
    let bare: ClientControl = serde_json::from_value(
        json!({ "type": "dictation_erased", "request_id": "dict-1", "outcome": "erased" }),
    )
    .unwrap();
    assert!(matches!(
        bare,
        ClientControl::DictationErased {
            outcome: EraseOutcome::Erased,
            ..
        }
    ));
    for event in [
        ServerEvent::DictationPartial {
            request_id: "dict-1".to_string(),
            text: "fox nine turn".to_string(),
            session_id: Some("s-1".to_string()),
            stable_chars: Some(9),
        },
        ServerEvent::DictationText {
            request_id: "dict-1".to_string(),
            text: "fox nine turn off the lights".to_string(),
            literal: true,
            source: DictationSource::Hold,
            stream: Some(DictationStreamReconcile {
                typed_chars: 9,
                kind: DictationReconcileKind::Append,
            }),
            submit: true,
            delivery: Some(DictationDeliveryMode::CleanPaste),
            focus_lost: None,
            expected_bundle_id: None,
            actual_bundle_id: None,
        },
        ServerEvent::EraseLastInsert {
            request_id: "dict-1".to_string(),
            receipt_id: "r-7".to_string(),
            allow_backspace: false,
        },
    ] {
        let wire = serde_json::to_value(&event).unwrap();
        assert_eq!(wire["request_id"], "dict-1");
        assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), event);
    }
    assert_eq!(
        serde_json::to_value(ServerEvent::DictationText {
            request_id: "dict-2".to_string(),
            text: "x".to_string(),
            literal: false,
            source: DictationSource::Verb,
            stream: None,
            submit: false,
            delivery: None,
            focus_lost: None,
            expected_bundle_id: None,
            actual_bundle_id: None,
        })
        .unwrap()["source"],
        "verb"
    );
}

#[test]
fn dictation_stream_fields_are_optional_on_the_wire() {
    // protocol 5, additive — an old frame parses, and an
    // unstreamed one carries neither key.
    let old: ServerEvent = serde_json::from_value(serde_json::json!({
        "type": "dictation_partial", "request_id": "d", "text": "a b"
    }))
    .unwrap();
    assert!(matches!(
        old,
        ServerEvent::DictationPartial {
            stable_chars: None,
            ..
        }
    ));
    let plain = serde_json::to_value(ServerEvent::DictationText {
        request_id: "d".to_string(),
        text: "a b".to_string(),
        literal: true,
        source: DictationSource::Hold,
        stream: None,
        submit: false,
        delivery: None,
        focus_lost: None,
        expected_bundle_id: None,
        actual_bundle_id: None,
    })
    .unwrap();
    assert!(plain.get("stream").is_none());
    // an unsubmitted frame carries no `submit` key either.
    assert!(plain.get("submit").is_none());
    assert!(plain.get("delivery").is_none());
    assert!(plain.get("focus_lost").is_none());
    assert!(plain.get("expected_bundle_id").is_none());
    assert!(plain.get("actual_bundle_id").is_none());
    let streamed = serde_json::to_value(ServerEvent::DictationText {
        request_id: "d".to_string(),
        text: "a b".to_string(),
        literal: true,
        source: DictationSource::Hold,
        stream: Some(DictationStreamReconcile {
            typed_chars: 2,
            kind: DictationReconcileKind::Replace,
        }),
        submit: false,
        delivery: None,
        focus_lost: None,
        expected_bundle_id: None,
        actual_bundle_id: None,
    })
    .unwrap();
    assert_eq!(streamed["stream"]["kind"], "replace");
    assert_eq!(streamed["stream"]["typed_chars"], 2);
}

#[test]
fn dictation_review_frames_round_trip_and_style_is_optional() {
    // protocol 5, additive.
    let request: ClientControl = serde_json::from_value(serde_json::json!({
        "type": "dictation_tidy_request", "request_id": "d", "text": "a b"
    }))
    .unwrap();
    assert!(matches!(
        request,
        ClientControl::DictationTidyRequest {
            style: None,
            always_llm_tidy: None,
            ..
        }
    ));
    let review: ClientControl = serde_json::from_value(serde_json::json!({
        "type": "dictation_review", "request_id": "d", "choice": "timeout"
    }))
    .unwrap();
    assert!(matches!(
        review,
        ClientControl::DictationReview {
            choice: DictationReviewChoice::Timeout,
            ..
        }
    ));
    let tidy = serde_json::to_value(ServerEvent::DictationTidy {
        request_id: "d".to_string(),
        text: "A b.".to_string(),
        guard: DictationTidyGuard {
            kept_word_ratio: 1.0,
            deletions_only: true,
            passed: true,
            reason: None,
            source: Some("rules".to_string()),
        },
        style: None,
    })
    .unwrap();
    assert_eq!(tidy["type"], "dictation_tidy");
    assert_eq!(tidy["guard"]["passed"], true);
    assert!(tidy["guard"].get("reason").is_none());
    assert!(tidy.get("style").is_none(), "absent style is omitted");
    // the applied style rides the reply when known.
    let styled = serde_json::to_value(ServerEvent::DictationTidy {
        request_id: "d".to_string(),
        text: "A b.".to_string(),
        guard: DictationTidyGuard {
            kept_word_ratio: 1.0,
            deletions_only: true,
            passed: true,
            reason: None,
            source: Some("rules".to_string()),
        },
        style: Some("email".to_string()),
    })
    .unwrap();
    assert_eq!(styled["style"], "email");
    let spoken = serde_json::to_value(ServerEvent::DictationReview {
        request_id: "d".to_string(),
        choice: DictationReviewChoice::Plain,
    })
    .unwrap();
    assert_eq!(spoken["choice"], "plain");
}

#[test]
fn dictation_delivery_and_focus_lost_round_trip() {
    assert_eq!(
        DictationDeliveryMode::resolve(None, true),
        DictationDeliveryMode::Literal
    );
    assert_eq!(
        DictationDeliveryMode::resolve(None, false),
        DictationDeliveryMode::Review
    );
    assert_eq!(
        DictationDeliveryMode::resolve(Some(DictationDeliveryMode::CleanPaste), true),
        DictationDeliveryMode::CleanPaste
    );
    let hold: ClientControl = serde_json::from_value(json!({
        "type": "dictation_hold",
        "state": "pressed",
        "delivery": "clean_paste",
        "always_llm_tidy": true,
    }))
    .unwrap();
    assert_eq!(
        serde_json::to_value(&hold).unwrap(),
        json!({
            "type": "dictation_hold",
            "state": "pressed",
            "literal": true,
            "delivery": "clean_paste",
            "always_llm_tidy": true,
        })
    );
    let fallback = ServerEvent::DictationText {
        request_id: "dict-9".to_string(),
        text: "Settled words.".to_string(),
        literal: false,
        source: DictationSource::Hold,
        stream: None,
        submit: false,
        delivery: Some(DictationDeliveryMode::CleanPaste),
        focus_lost: Some(true),
        expected_bundle_id: Some("com.apple.TextEdit".to_string()),
        actual_bundle_id: Some("com.brave.Browser".to_string()),
    };
    let wire = serde_json::to_value(&fallback).unwrap();
    assert_eq!(wire["delivery"], "clean_paste");
    assert_eq!(wire["focus_lost"], true);
    assert_eq!(wire["expected_bundle_id"], "com.apple.TextEdit");
    assert_eq!(wire["actual_bundle_id"], "com.brave.Browser");
    assert_eq!(
        serde_json::from_value::<ServerEvent>(wire).unwrap(),
        fallback
    );
}

// the rest of the former `tests.rs`, split by line range (pure move). They sit under `tests` so the
// function-level `use super::X` and `super::X` paths in the moved bodies still reach the crate root through the
// glob above.
mod wire_herdr_admin_tests;
mod wire_lifecycle_rows_tests;
mod wire_session_tests;
