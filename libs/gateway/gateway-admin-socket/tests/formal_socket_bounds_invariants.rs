use admin_markers::bounds::avatar::{
    admin_avatar_row_is_valid, admin_motion_plan_is_valid, MAX_ADMIN_DECLARED_VERBS,
};
use admin_markers::bounds::caps::background_work::continuity_id_is_valid;
use admin_markers::bounds::caps::calendar::{MAX_CALENDAR_DAYS, MAX_CALENDAR_EVENTS};
use admin_markers::bounds::caps::presentation::{
    CLIENT_WORDS, MAX_PRESENTATION_CONNECTIONS, MAX_ROOM_CHARS, MAX_SCREEN_BUNDLE_ID_CHARS,
    MAX_SCREEN_IDLE_S, MAX_SIDECAR_RESTARTS,
};
use admin_markers::bounds::health::{validate_health_snapshot, MAX_HEALTH_COMPONENTS};
use admin_markers::bounds::presentation::validate_presentation_snapshot;
use admin_markers::bounds::sanitize::{validate_admin_event, MAX_ADMIN_EVENT_MESSAGE_BYTES};
use admin_markers::bounds::{
    validate_admin_response, validate_js_safe_json_value, validate_operator_affect,
};
use admin_markers::frames::frame_file_is_safe;
use admin_markers::markers::MAX_ADMIN_RESPONSE_BYTES;
use admin_markers::socket::is_portable_socket_name;
use admin_markers::tolerant::decode_admin_response;
use admin_markers::voice_snapshot_bundle::{
    build_voice_snapshot_response, decode_admin_voice_snapshot_wire, decode_voice_decoded_bundle,
    encode_admin_voice_snapshot_wire, encode_voice_decoded_bundle, validate_voice_snapshot,
    VoiceDecodedBundle, MAX_CONNECTION_ID_BYTES, MAX_SESSION_ID_BYTES, VOICE_DECODED_KIND,
};
use serde_json::{json, Value};
use vulpine_protocol::{
    AdminApplyMode, AdminAvatarMotionPlan, AdminAvatarRouting, AdminCalendar, AdminCalendarEvent,
    AdminComponentHealth, AdminComponentKind, AdminComponentRequirement, AdminDecimalU64,
    AdminDecisionShadowAgreement, AdminDecisionShadowPair, AdminDecisionShadowPairEntry,
    AdminDecisionShadowSnapshot, AdminDecisionShadowWindow, AdminEventOutcome, AdminEventRecord,
    AdminEventSeverity, AdminHealthSeverity, AdminHealthSnapshot, AdminListenerState,
    AdminNoiseFloor, AdminObservedState, AdminOperatorAffect, AdminOperatorAffectReceipt,
    AdminPresentationPhase, AdminPresentationSession, AdminPresentationSnapshot,
    AdminQueueEvidence, AdminReconnectEvidence, AdminReconnectState, AdminRecoverability,
    AdminResponse, AdminSatellitePlayback, AdminScreenCategory, AdminScreenContext,
    AdminSidecarHealth, AdminSidecarState, AdminSpeechOwner, FrontendKind, FrontendRole,
    ADMIN_PROTOCOL_VERSION,
};

const CASES: usize = 256;

struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn range(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper
    }

    fn bool(&mut self) -> bool {
        (self.next_u64() & 1) == 1
    }

    fn ascii_id(&mut self, min_len: usize, max_len: usize) -> String {
        const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789-_";
        let len = min_len + self.range(max_len - min_len + 1);
        (0..len)
            .map(|_| CHARS[self.range(CHARS.len())] as char)
            .collect()
    }

    fn choose<'a, T>(&mut self, slice: &'a [T]) -> &'a T {
        &slice[self.range(slice.len())]
    }
}

fn gen_valid_session(rng: &mut SplitMix64, idx: usize, gen_val: u64) -> AdminPresentationSession {
    let phases = [
        AdminPresentationPhase::Idle,
        AdminPresentationPhase::Listening,
        AdminPresentationPhase::Thinking,
        AdminPresentationPhase::Speaking,
        AdminPresentationPhase::Error,
        AdminPresentationPhase::Disconnected,
    ];
    let roles = [
        (FrontendRole::Full, FrontendKind::Overlay, false),
        (FrontendRole::Full, FrontendKind::Satellite, false),
        (FrontendRole::Speaker, FrontendKind::Overlay, false),
        (FrontendRole::Ui, FrontendKind::Vigil, true),
        (FrontendRole::Mic, FrontendKind::Overlay, false),
    ];
    let (role, kind, text_only) = *rng.choose(&roles);
    let phase = *rng.choose(&phases);
    let client = (*rng.choose(&CLIENT_WORDS)).to_string();
    let room = rng.bool().then(|| format!("room-{}", rng.ascii_id(2, 10)));
    let session_id = rng
        .bool()
        .then(|| format!("sess-{idx}-{}", rng.ascii_id(2, 8)));
    let observing =
        (role == FrontendRole::Ui && rng.bool()).then(|| format!("obs-{}", rng.ascii_id(2, 10)));
    let satellite_playback = (kind == FrontendKind::Satellite && rng.bool()).then(|| {
        let refused = (rng.next_u64() % 3) as u32;
        AdminSatellitePlayback {
            acked: (rng.next_u64() % 100) as u32,
            last_audible_ms: Some(rng.next_u64() % 10_000),
            resumed: (rng.next_u64() % 5) as u32,
            replayed_chunks: (rng.next_u64() % 20) as u32,
            refused,
            last_refusal: (refused > 0).then(|| "ring_expired".to_string()),
            last_at_ms: 1_000 + (rng.next_u64() % 50_000),
        }
    });
    let noise_floor = rng.bool().then(|| AdminNoiseFloor {
        floor_dbfs: -((rng.next_u64() % 120) as f32),
        snr_db: Some((rng.next_u64() % 40) as f32),
        window_s: (rng.next_u64() % 60) as f32,
    });

    AdminPresentationSession {
        interaction_mode: None,
        connection_id: format!("conn-{idx}-{}", rng.ascii_id(2, 10)),
        session_id,
        observation_generation: AdminDecimalU64::from(gen_val),
        agent_id: None,
        persona_id: None,
        voice_profile_id: None,
        voice_profile_label: None,
        voice_source: None,
        voice_selection_locked: None,
        visual_theme: None,
        speech_owner: AdminSpeechOwner::Gateway,
        phase,
        input_active: Some(false),
        output_active: Some(false),
        avatar_actions: Vec::new(),
        reduced_motion: Some(false),
        listener_state: AdminListenerState::Ready,
        persistent_error: None,
        stt_fault: None,
        door_runs: None,
        noise_floor,
        stt_source: None,
        readiness: None,
        avatar_routing: None,
        render_routing: None,
        role: Some(role),
        kind: Some(kind),
        text_only: Some(text_only),
        observing,
        avatar_rig: None,
        client: Some(client),
        room,
        started_at_ms: Some(1_000 + (rng.next_u64() % 100_000)),
        observe_refusals: None,
        sidecar: None,
        media_routes: None,
        device_audio: None,
        satellite_playback,
        screen_context: None,
        capture: None,
        link: None,
        model: None,
        reach: None,
        plain_faults: None,
    }
}

fn gen_valid_presentation(rng: &mut SplitMix64, min_sessions: usize) -> AdminPresentationSnapshot {
    let gen_val = 1 + (rng.next_u64() % 10_000);
    let span = MAX_PRESENTATION_CONNECTIONS - min_sessions + 1;
    let count = min_sessions + rng.range(span);
    let sessions = (0..count)
        .map(|idx| gen_valid_session(rng, idx, gen_val))
        .collect();
    AdminPresentationSnapshot {
        protocol_version: ADMIN_PROTOCOL_VERSION,
        observation_generation: AdminDecimalU64::from(gen_val),
        sessions,
        omitted_connections: AdminDecimalU64::from(rng.next_u64() % 5),
        satellites: Vec::new(),
    }
}

fn base_decision_shadow(
    asked: u32,
    decided: u32,
    abstained: u32,
    errors: u32,
) -> AdminDecisionShadowSnapshot {
    AdminDecisionShadowSnapshot {
        protocol_version: ADMIN_PROTOCOL_VERSION,
        observed_at_ms: AdminDecimalU64::from(1_700_000_000_000),
        enabled: true,
        recent: AdminDecisionShadowWindow {
            label: "recent".to_string(),
            asked,
            decided,
            abstained,
            errors,
            entries: Vec::new(),
            latency_p50_ms: None,
            latency_p95_ms: None,
            is_command_rate: None,
            bleed_share: None,
            fired_during_playback: 0,
            last_at_ms: None,
            asks: None,
            by_shape: None,
        },
        sessions: Vec::new(),
        pair: None,
        pick: None,
    }
}

fn base_event(rng: &mut SplitMix64) -> AdminEventRecord {
    AdminEventRecord {
        event_id: format!("evt-{}", rng.ascii_id(4, 16)),
        component_id: format!("comp-{}", rng.ascii_id(3, 12)),
        continuity_id: None,
        operation_id: None,
        observation_generation: AdminDecimalU64::from(1 + (rng.next_u64() % 1000)),
        phase: "ready".to_string(),
        severity: AdminEventSeverity::Info,
        recoverability: AdminRecoverability::Automatic,
        outcome: AdminEventOutcome::Succeeded,
        message: format!("status ok {}", rng.ascii_id(3, 16)),
        repair_action: None,
        observed_at_ms: AdminDecimalU64::from(1_700_000_000_000 + (rng.next_u64() % 10_000)),
        persistent: false,
        frame: None,
        channel: None,
    }
}

fn base_health_component(id: String, gen_val: u64) -> AdminComponentHealth {
    AdminComponentHealth {
        component_id: id,
        kind: AdminComponentKind::Gateway,
        requirement: AdminComponentRequirement::Required,
        state: AdminObservedState::Ready,
        severity: AdminHealthSeverity::Healthy,
        observation_generation: AdminDecimalU64::from(gen_val),
        observed_at_ms: AdminDecimalU64::from(1_700_000_000_000),
        stale_after_ms: AdminDecimalU64::from(60_000),
        probe: "heartbeat".to_string(),
        desired_identity: None,
        effective_identity: None,
        live_identity: Some("gateway".to_string()),
        degraded_capability: None,
        reconnect: AdminReconnectEvidence {
            state: AdminReconnectState::Idle,
            attempts: 0,
        },
        queue: AdminQueueEvidence {
            capacity: None,
            drops: None,
        },
        terminal_reason: None,
        repair_action: None,
    }
}

// ------------------------------------------------------------------ property tests

#[test]
fn voice_snapshot_bundle_roundtrip_and_determinism_256_cases() {
    let mut rng = SplitMix64::new(0x4656_3401_0000_0001);
    for _ in 0..CASES {
        let pres = gen_valid_presentation(&mut rng, 0);
        validate_presentation_snapshot(&pres).expect("generated presentation must be valid");
        let bundle = VoiceDecodedBundle::from_presentation(pres.clone());
        validate_voice_snapshot(
            &bundle.presentation,
            &bundle.live_sessions,
            &bundle.room_endpoints,
        )
        .expect("projection must validate");

        let resp = build_voice_snapshot_response(pres).expect("build response");
        validate_admin_response(&resp).expect("validate_admin_response must accept");

        let wire1 = encode_admin_voice_snapshot_wire(&bundle).expect("encode wire");
        assert!(wire1.len() as u64 <= MAX_ADMIN_RESPONSE_BYTES);
        let decoded_wire = decode_admin_voice_snapshot_wire(&wire1).expect("decode wire");
        assert_eq!(decoded_wire, bundle);
        let wire2 = encode_admin_voice_snapshot_wire(&decoded_wire).expect("re-encode wire");
        assert_eq!(wire2, wire1, "wire encoding must be deterministic");

        let buf1 = encode_voice_decoded_bundle(&bundle).expect("encode bundle");
        assert!(buf1.len() as u64 <= MAX_ADMIN_RESPONSE_BYTES);
        let decoded_bundle = decode_voice_decoded_bundle(&buf1).expect("decode bundle");
        assert_eq!(decoded_bundle, bundle);
        let buf2 = encode_voice_decoded_bundle(&decoded_bundle).expect("re-encode bundle");
        assert_eq!(buf2, buf1, "bundle encoding must be deterministic");
    }
}

#[test]
fn oversized_frames_and_invalid_utf8_always_rejected_without_panic() {
    let mut rng = SplitMix64::new(0x4656_3402_0000_0002);
    let valid_bundle = VoiceDecodedBundle::from_presentation(gen_valid_presentation(&mut rng, 1));
    let valid_wire = encode_admin_voice_snapshot_wire(&valid_bundle).unwrap();
    let valid_decoded = encode_voice_decoded_bundle(&valid_bundle).unwrap();

    // Oversized frames padded with valid JSON whitespace must be rejected
    for extra in 1..=16usize {
        let target = MAX_ADMIN_RESPONSE_BYTES as usize + extra;
        let mut padded_wire = vec![b' '; target - valid_wire.len()];
        padded_wire.extend_from_slice(&valid_wire);
        assert!(
            decode_admin_voice_snapshot_wire(&padded_wire).is_err(),
            "oversized wire (+{extra}) must fail"
        );

        let mut padded_bundle = vec![b' '; target - valid_decoded.len()];
        padded_bundle.extend_from_slice(&valid_decoded);
        assert!(
            decode_voice_decoded_bundle(&padded_bundle).is_err(),
            "oversized bundle (+{extra}) must fail"
        );
    }

    // Randomized invalid UTF-8 and malformed JSON never panic and always fail
    for _ in 0..CASES {
        let len = 1 + rng.range(128);
        let mut bytes: Vec<u8> = (0..len).map(|_| (rng.next_u64() & 0xff) as u8).collect();
        let bad_pos = rng.range(len);
        bytes[bad_pos] = *rng.choose(&[0x80u8, 0xc0, 0xc1, 0xf5, 0xfe, 0xff]);

        assert!(decode_admin_voice_snapshot_wire(&bytes).is_err());
        assert!(decode_voice_decoded_bundle(&bytes).is_err());
        assert!(decode_admin_response(&bytes).is_err());
    }
}

#[test]
fn mismatched_projections_and_bundle_headers_always_rejected_256_cases() {
    let mut rng = SplitMix64::new(0x4656_3403_0000_0003);
    for case in 0..CASES {
        let pres = gen_valid_presentation(&mut rng, 1);
        let bundle = VoiceDecodedBundle::from_presentation(pres);
        let mut mutated = bundle.clone();

        match case % 5 {
            0 => {
                // Corrupt live_sessions count (drop or push duplicate)
                if !mutated.live_sessions.is_empty() {
                    mutated.live_sessions.pop();
                } else {
                    mutated
                        .live_sessions
                        .push(vulpine_protocol::AdminVoiceLiveSession {
                            session_id: "fake-sess".to_string(),
                            connection_id: "fake-conn".to_string(),
                            role: Some(FrontendRole::Full),
                            kind: Some(FrontendKind::Overlay),
                            text_only: false,
                            observing: None,
                            phase: AdminPresentationPhase::Idle,
                            observable: true,
                            client: Some("glyph".to_string()),
                            room: None,
                            started_at_ms: Some(1_000),
                            observe_refusals: None,
                            sidecar: None,
                            media_routes: None,
                            device_audio: None,
                            screen_context: None,
                            capture: None,
                            link: None,
                            model: None,
                            reach: None,
                        });
                }
                assert!(validate_voice_snapshot(
                    &mutated.presentation,
                    &mutated.live_sessions,
                    &mutated.room_endpoints,
                )
                .is_err());
                assert!(validate_admin_response(&mutated.to_wire_response()).is_err());
            }
            1 => {
                // Corrupt room_endpoints count
                if !mutated.room_endpoints.is_empty() {
                    mutated.room_endpoints.pop();
                } else {
                    mutated
                        .room_endpoints
                        .push(vulpine_protocol::AdminVoiceRoomEndpoint {
                            connection_id: "fake-sat".to_string(),
                            session_id: Some("fake-sess".to_string()),
                            client: Some("satellite".to_string()),
                            room: Some("kitchen".to_string()),
                            role: Some(FrontendRole::Full),
                            phase: AdminPresentationPhase::Idle,
                            started_at_ms: Some(1_000),
                            playback: None,
                        });
                }
                assert!(validate_voice_snapshot(
                    &mutated.presentation,
                    &mutated.live_sessions,
                    &mutated.room_endpoints,
                )
                .is_err());
                assert!(validate_admin_response(&mutated.to_wire_response()).is_err());
            }
            2 => {
                mutated.kind = "voice::wrong".to_string();
                assert!(encode_voice_decoded_bundle(&mutated).is_err());
                let raw = serde_json::to_vec(&mutated).unwrap();
                assert!(decode_voice_decoded_bundle(&raw).is_err());
            }
            3 => {
                mutated.protocol_version = ADMIN_PROTOCOL_VERSION + 1;
                assert!(encode_voice_decoded_bundle(&mutated).is_err());
                let raw = serde_json::to_vec(&mutated).unwrap();
                assert!(decode_voice_decoded_bundle(&raw).is_err());
            }
            _ => {
                mutated.observation_generation =
                    AdminDecimalU64::from(mutated.observation_generation.get() + 1);
                assert!(encode_voice_decoded_bundle(&mutated).is_err());
                let raw = serde_json::to_vec(&mutated).unwrap();
                assert!(decode_voice_decoded_bundle(&raw).is_err());
            }
        }
        assert_eq!(bundle.kind, VOICE_DECODED_KIND);
    }
}

#[test]
fn non_finite_floats_always_rejected_across_all_validators_256_cases() {
    let mut rng = SplitMix64::new(0x4656_3404_0000_0004);
    let bad_f32s = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
    let bad_f64s = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];

    for _ in 0..CASES {
        let bf32 = *rng.choose(&bad_f32s);
        let bf64 = *rng.choose(&bad_f64s);

        // 1. MicRecalibration
        let mic = AdminResponse::MicRecalibration {
            outcome: "ok".to_string(),
            reason: None,
            before_db: Some(bf32),
            after_db: Some(-30.0),
            speech_peak_db: Some(-12.0),
        };
        assert!(validate_admin_response(&mic).is_err());

        // 2. Presentation noise_floor
        let mut pres = gen_valid_presentation(&mut rng, 1);
        pres.sessions[0].noise_floor = Some(AdminNoiseFloor {
            floor_dbfs: bf32,
            snr_db: Some(15.0),
            window_s: 30.0,
        });
        assert!(validate_presentation_snapshot(&pres).is_err());
        pres.sessions[0].noise_floor = Some(AdminNoiseFloor {
            floor_dbfs: -45.0,
            snr_db: Some(bf32),
            window_s: 30.0,
        });
        assert!(validate_presentation_snapshot(&pres).is_err());
        pres.sessions[0].noise_floor = Some(AdminNoiseFloor {
            floor_dbfs: -45.0,
            snr_db: Some(10.0),
            window_s: bf32,
        });
        assert!(validate_presentation_snapshot(&pres).is_err());

        // 3. Avatar motion plan margin
        let bad_plan = AdminAvatarMotionPlan {
            decision: "selected".to_string(),
            margin: Some(bf64),
            fell_back: false,
            verb: Some("set_expression".to_string()),
            stale: false,
            at_ms: 1_000,
        };
        assert!(!admin_motion_plan_is_valid(&bad_plan));
        pres.sessions[0].noise_floor = None;
        pres.sessions[0].avatar_routing = Some(AdminAvatarRouting {
            vocabulary: None,
            routed: 0,
            refused: 0,
            last: None,
            motion_plan: Some(bad_plan),
            receipts: None,
            motion_plan_state: None,
        });
        assert!(validate_presentation_snapshot(&pres).is_err());

        // 4. DecisionShadow rates & pair floor
        let mut shadow = base_decision_shadow(10, 6, 3, 1);
        shadow.recent.is_command_rate = Some(bf64);
        assert!(validate_admin_response(&AdminResponse::DecisionShadow {
            decision_shadow: shadow.clone(),
        })
        .is_err());
        shadow.recent.is_command_rate = Some(0.5);
        shadow.recent.bleed_share = Some(bf64);
        assert!(validate_admin_response(&AdminResponse::DecisionShadow {
            decision_shadow: shadow.clone(),
        })
        .is_err());
        shadow.recent.bleed_share = Some(0.1);
        shadow.pair = Some(AdminDecisionShadowPair {
            asks: 1,
            entries: vec![AdminDecisionShadowPairEntry {
                entry: "cascade".to_string(),
                decided: 1,
                failed: 0,
                skipped: 0,
                breaker_open: 0,
                latency_p50_ms: Some(12),
                floor: Some(bf64),
            }],
            pairs: 1,
            is_command_at_half: AdminDecisionShadowAgreement { n: 1, agree: 1 },
            is_command_at_floors: None,
        });
        assert!(validate_admin_response(&AdminResponse::DecisionShadow {
            decision_shadow: shadow,
        })
        .is_err());

        // 5. Operator affect medians
        let affect = AdminOperatorAffect {
            opt_in: true,
            opted_in_at_ms: Some(AdminDecimalU64::from(1_000)),
            paused: Some(false),
            receipt_state: None,
            receipt: Some(AdminOperatorAffectReceipt {
                date: "2026-12-01".to_string(),
                tool: "prosody.py".to_string(),
                turns: 10,
                sessions: 2,
                beyond_2_n: 1,
                beyond_2_of: 10,
                chars_per_s: Some(bf64),
                pause_mean_ms: Some(120.0),
                monoloudness_db: Some(3.0),
                monotony_st: Some(2.0),
            }),
            friction: None,
            effort_histogram: None,
        };
        assert!(validate_operator_affect(&affect).is_err());
    }
}

#[test]
fn length_monotonicity_exact_cap_vs_cap_plus_one_256_cases() {
    let mut rng = SplitMix64::new(0x4656_3405_0000_0005);

    for _ in 0..CASES {
        let mut pres = gen_valid_presentation(&mut rng, 1);
        validate_presentation_snapshot(&pres).expect("base valid");

        // connection_id: MAX_CONNECTION_ID_BYTES vs +1
        pres.sessions[0].connection_id = "c".repeat(MAX_CONNECTION_ID_BYTES);
        assert!(validate_presentation_snapshot(&pres).is_ok());
        pres.sessions[0].connection_id.push('c');
        assert!(validate_presentation_snapshot(&pres).is_err());
        pres.sessions[0].connection_id.pop();

        // room chars: MAX_ROOM_CHARS vs +1 (using multibyte char)
        pres.sessions[0].room = Some("\u{00e9}".repeat(MAX_ROOM_CHARS));
        assert!(validate_presentation_snapshot(&pres).is_ok());
        pres.sessions[0].room = Some("\u{00e9}".repeat(MAX_ROOM_CHARS + 1));
        assert!(validate_presentation_snapshot(&pres).is_err());
        pres.sessions[0].room = None;

        // observing: MAX_SESSION_ID_BYTES vs +1 on ui role
        pres.sessions[0].role = Some(FrontendRole::Ui);
        pres.sessions[0].kind = Some(FrontendKind::Vigil);
        pres.sessions[0].text_only = Some(true);
        pres.sessions[0].observing = Some("s".repeat(MAX_SESSION_ID_BYTES));
        assert!(validate_presentation_snapshot(&pres).is_ok());
        pres.sessions[0].observing = Some("s".repeat(MAX_SESSION_ID_BYTES + 1));
        assert!(validate_presentation_snapshot(&pres).is_err());
        pres.sessions[0].observing = None;

        // avatar_actions: MAX_ADMIN_DECLARED_VERBS vs +1
        let verbs: Vec<String> = (0..MAX_ADMIN_DECLARED_VERBS)
            .map(|i| format!("verb_{i}"))
            .collect();
        assert!(admin_avatar_row_is_valid(&verbs, None));
        let mut verbs_over = verbs;
        verbs_over.push("verb_over".to_string());
        assert!(!admin_avatar_row_is_valid(&verbs_over, None));

        // sidecar restarts: MAX_SIDECAR_RESTARTS vs +1
        pres.sessions[0].sidecar = Some(AdminSidecarHealth {
            name: "convo-gpui".to_string(),
            state: AdminSidecarState::Running,
            restarts: MAX_SIDECAR_RESTARTS,
            restart_limit: MAX_SIDECAR_RESTARTS,
            reported_at_ms: 1_000,
        });
        assert!(validate_presentation_snapshot(&pres).is_ok());
        pres.sessions[0].sidecar.as_mut().unwrap().restart_limit = MAX_SIDECAR_RESTARTS + 1;
        assert!(validate_presentation_snapshot(&pres).is_err());
        pres.sessions[0].sidecar = None;

        // screen_context bundle_id & idle_s caps
        pres.sessions[0].screen_context = Some(AdminScreenContext {
            bundle_id: Some("a".repeat(MAX_SCREEN_BUNDLE_ID_CHARS)),
            category: AdminScreenCategory::Editor,
            idle_s: MAX_SCREEN_IDLE_S,
            attached_at_ms: 1_000,
        });
        assert!(validate_presentation_snapshot(&pres).is_ok());
        pres.sessions[0].screen_context.as_mut().unwrap().idle_s = MAX_SCREEN_IDLE_S + 1;
        assert!(validate_presentation_snapshot(&pres).is_err());
        pres.sessions[0].screen_context.as_mut().unwrap().idle_s = 0;
        pres.sessions[0].screen_context.as_mut().unwrap().bundle_id =
            Some("a".repeat(MAX_SCREEN_BUNDLE_ID_CHARS + 1));
        assert!(validate_presentation_snapshot(&pres).is_err());
        pres.sessions[0].screen_context = None;

        // frame name, socket name, continuity id caps
        let frame_ok = format!("{}.jpg", "a".repeat(92));
        let frame_over = format!("{}.jpg", "a".repeat(93));
        assert!(frame_file_is_safe(&frame_ok));
        assert!(!frame_file_is_safe(&frame_over));

        assert!(is_portable_socket_name(&"s".repeat(64)));
        assert!(!is_portable_socket_name(&"s".repeat(65)));

        assert!(continuity_id_is_valid(&"k".repeat(200)));
        assert!(!continuity_id_is_valid(&"k".repeat(201)));

        // AdminEventRecord message cap
        let mut evt = base_event(&mut rng);
        evt.message = "m".repeat(MAX_ADMIN_EVENT_MESSAGE_BYTES);
        assert!(validate_admin_event(&evt).is_ok());
        evt.message.push('m');
        assert!(validate_admin_event(&evt).is_err());

        // ConfigApplied id & revision caps
        let cfg_ok = AdminResponse::ConfigApplied {
            request_id: "r".repeat(128),
            revision: "v".repeat(128),
            apply_mode: AdminApplyMode::Live,
            pending_restart: false,
        };
        assert!(validate_admin_response(&cfg_ok).is_ok());
        let cfg_over = AdminResponse::ConfigApplied {
            request_id: "r".repeat(129),
            revision: "v".repeat(128),
            apply_mode: AdminApplyMode::Live,
            pending_restart: false,
        };
        assert!(validate_admin_response(&cfg_over).is_err());
    }

    // Collection caps: sessions, health components, calendar days/events
    let mut full_pres = gen_valid_presentation(&mut rng, 1);
    let template = full_pres.sessions[0].clone();
    full_pres.sessions = (0..MAX_PRESENTATION_CONNECTIONS)
        .map(|i| {
            let mut s = template.clone();
            s.connection_id = format!("c-{i}");
            s.session_id = Some(format!("s-{i}"));
            s
        })
        .collect();
    assert!(validate_presentation_snapshot(&full_pres).is_ok());
    let mut extra = template;
    extra.connection_id = format!("c-{MAX_PRESENTATION_CONNECTIONS}");
    full_pres.sessions.push(extra);
    assert!(validate_presentation_snapshot(&full_pres).is_err());

    let mut health = AdminHealthSnapshot {
        protocol_version: ADMIN_PROTOCOL_VERSION,
        observation_generation: AdminDecimalU64::from(1),
        observed_at_ms: AdminDecimalU64::from(1_700_000_000_000),
        components: (0..MAX_HEALTH_COMPONENTS)
            .map(|i| base_health_component(format!("comp-{i}"), 1))
            .collect(),
        edges: Vec::new(),
        label_queue: None,
    };
    assert!(validate_health_snapshot(&health).is_ok());
    health
        .components
        .push(base_health_component("comp-over".to_string(), 1));
    assert!(validate_health_snapshot(&health).is_err());

    let mut cal = AdminCalendar {
        ok: true,
        days: MAX_CALENDAR_DAYS,
        range_start_ms: AdminDecimalU64::from(1_000),
        range_end_ms: AdminDecimalU64::from(2_000),
        count: MAX_CALENDAR_EVENTS as u32,
        truncated: false,
        calendars: vec!["work".to_string()],
        events: (0..MAX_CALENDAR_EVENTS)
            .map(|i| AdminCalendarEvent {
                title: format!("ev-{i}"),
                start_ms: AdminDecimalU64::from(1_000),
                end_ms: AdminDecimalU64::from(1_500),
                all_day: false,
                calendar: None,
                location: None,
                status: None,
            })
            .collect(),
        reason: None,
        reason_text: None,
        grant_url: None,
        grant_hint: None,
        elapsed_ms: AdminDecimalU64::from(10),
    };
    assert!(validate_admin_response(&AdminResponse::Calendar {
        calendar: cal.clone(),
    })
    .is_ok());
    cal.days = MAX_CALENDAR_DAYS + 1;
    assert!(validate_admin_response(&AdminResponse::Calendar {
        calendar: cal.clone(),
    })
    .is_err());
    cal.days = MAX_CALENDAR_DAYS;
    cal.events.push(AdminCalendarEvent {
        title: "overflow".to_string(),
        start_ms: AdminDecimalU64::from(1_000),
        end_ms: AdminDecimalU64::from(1_500),
        all_day: false,
        calendar: None,
        location: None,
        status: None,
    });
    assert!(validate_admin_response(&AdminResponse::Calendar { calendar: cal }).is_err());

    // JS safe integer boundaries
    let max_safe: i64 = 9_007_199_254_740_991;
    assert!(validate_js_safe_json_value(&json!(max_safe)).is_ok());
    assert!(validate_js_safe_json_value(&json!(-max_safe)).is_ok());
    assert!(validate_js_safe_json_value(&json!(max_safe + 1)).is_err());
    assert!(validate_js_safe_json_value(&json!(-(max_safe + 1))).is_err());
    assert!(validate_js_safe_json_value(&json!({"nested": [max_safe + 1]})).is_err());
}

#[test]
fn regression_decision_shadow_u32_overflow_cannot_panic_or_bypass_bounds() {
    // Minimal counterexample: u32::MAX + 1 + 0 wraps mod 2^32 to 0 == asked
    let counterexample = AdminResponse::DecisionShadow {
        decision_shadow: base_decision_shadow(0, u32::MAX, 1, 0),
    };
    assert!(validate_admin_response(&counterexample).is_err());

    // Randomized wraparound triples must all be rejected cleanly without panic
    let mut rng = SplitMix64::new(0x4656_3406_0000_0006);
    for _ in 0..CASES {
        let asked = (rng.next_u64() % 200) as u32;
        let decided = u32::MAX - (rng.next_u64() % 50) as u32;
        let rem = asked.wrapping_sub(decided);
        let abstained = rem / 2;
        let errors = rem.wrapping_sub(abstained);
        // Verify this triple wraps mod 2^32 to `asked` while true u64 sum > asked
        assert_eq!(decided.wrapping_add(abstained).wrapping_add(errors), asked);
        let resp = AdminResponse::DecisionShadow {
            decision_shadow: base_decision_shadow(asked, decided, abstained, errors),
        };
        assert!(validate_admin_response(&resp).is_err());
    }
}

#[test]
fn regression_voice_snapshot_wire_and_bundle_exact_byte_bound() {
    let mut rng = SplitMix64::new(0x4656_3407_0000_0007);
    let bundle = VoiceDecodedBundle::from_presentation(gen_valid_presentation(&mut rng, 1));
    let wire = encode_admin_voice_snapshot_wire(&bundle).unwrap();
    let encoded_bundle = encode_voice_decoded_bundle(&bundle).unwrap();

    // Exact MAX_ADMIN_RESPONSE_BYTES accepted; MAX_ADMIN_RESPONSE_BYTES + 1 rejected
    let mut exact_wire = vec![b' '; MAX_ADMIN_RESPONSE_BYTES as usize - wire.len()];
    exact_wire.extend_from_slice(&wire);
    assert_eq!(exact_wire.len() as u64, MAX_ADMIN_RESPONSE_BYTES);
    assert_eq!(
        decode_admin_voice_snapshot_wire(&exact_wire).unwrap(),
        bundle
    );
    exact_wire.insert(0, b' ');
    assert!(decode_admin_voice_snapshot_wire(&exact_wire).is_err());

    let mut exact_bundle = vec![b' '; MAX_ADMIN_RESPONSE_BYTES as usize - encoded_bundle.len()];
    exact_bundle.extend_from_slice(&encoded_bundle);
    assert_eq!(exact_bundle.len() as u64, MAX_ADMIN_RESPONSE_BYTES);
    assert_eq!(decode_voice_decoded_bundle(&exact_bundle).unwrap(), bundle);
    exact_bundle.insert(0, b' ');
    assert!(decode_voice_decoded_bundle(&exact_bundle).is_err());
}

#[test]
fn tolerant_decode_handles_adversarial_json_without_panic() {
    let mut rng = SplitMix64::new(0x4656_3408_0000_0008);
    let cases = [
        Value::Null,
        json!([]),
        json!({}),
        json!({"type": "fleet", "fleet": null}),
        json!({"type": "fleet", "fleet": []}),
        json!({"type": "presentation", "presentation": {"sessions": [1, 2, 3]}}),
        json!({"type": "health", "health": {"components": ["bad"]}}),
    ];
    for val in &cases {
        let bytes = serde_json::to_vec(val).unwrap();
        let _ = decode_admin_response(&bytes);
    }
    for _ in 0..CASES {
        let depth = 1 + rng.range(80);
        let nested = format!(
            "{{\"type\":\"fleet\",\"fleet\":{}{}}}",
            "[".repeat(depth),
            "]".repeat(depth)
        );
        let _ = decode_admin_response(nested.as_bytes());
    }
}
