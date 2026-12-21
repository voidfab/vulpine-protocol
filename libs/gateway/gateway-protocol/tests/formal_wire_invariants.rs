use std::fmt::Debug;

use proptest::prelude::*;
use proptest::test_runner::{RngSeed, TestCaseError};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use vulpine_protocol::{
    card_number_count, link_url_ok, render_limits as lim, template_svg_ok, validate_card_at,
    validate_links, AdapterWorkTarget, AdminApplyMode, AdminConfigChange, AdminDecimalU64,
    AdminListenerState, AdminPresentationPhase, AdminPresentationSession,
    AdminPresentationSnapshot, AdminRequest, AdminResponse, AdminSatellitePlayback,
    AdminSpeechOwner, AdminVoiceLiveSession, AdminVoiceRoomEndpoint, AdminVoiceSnapshot, Better,
    BreakdownBlock, BreakdownPart, CardReplyRefusal, CardSpec, ChipAction, ClientControl,
    FrontendKind, FrontendRole, InteractionModeApplyClass, InteractionModeId,
    InteractionModeReceipt, InteractionModeSource, LinkItem, LinksSpec, PanelBlock, PanelFlag,
    PanelHeadline, PanelState, PanelValue, ProactiveCard, ProactiveCardAction, ProactiveCardKind,
    ProactiveCardVerb, RenderRefusal, ServerEvent, TemplateBlock, TemplateSvg, TextBlock,
    ADMIN_PROTOCOL_VERSION, ADMIN_VOICE_SNAPSHOT_RESPONSE_TYPE, LINKS_ITEMS_MAX, LINKS_URL_MAX,
};

const SEED: u64 = 0x4656_3400_5749_5245;
const PROPTEST_DEFAULT_CASES: u32 = 256;

fn cfg(cases: u32) -> ProptestConfig {
    let env = ProptestConfig::default();
    ProptestConfig {
        cases: if env.cases == PROPTEST_DEFAULT_CASES {
            cases
        } else {
            env.cases
        },
        rng_seed: if matches!(env.rng_seed, RngSeed::Random) {
            RngSeed::Fixed(SEED)
        } else {
            env.rng_seed
        },
        failure_persistence: None,
        ..env
    }
}

fn assert_json_roundtrip_deterministic<T>(value: &T) -> Result<(), TestCaseError>
where
    T: Serialize + DeserializeOwned + PartialEq + Debug,
{
    let wire1 = serde_json::to_string(value).expect("serialize wire1");
    let decoded: T = serde_json::from_str(&wire1)
        .map_err(|e| TestCaseError::fail(format!("roundtrip decode failed: {e}\nwire={wire1}")))?;
    prop_assert_eq!(&decoded, value);
    let wire2 = serde_json::to_string(&decoded).expect("serialize wire2");
    prop_assert_eq!(wire2, wire1, "non-deterministic JSON re-serialization");
    Ok(())
}

// ------------------------------------------------------------------ strategies

fn arb_mode() -> impl Strategy<Value = InteractionModeId> {
    prop::sample::select(vec![
        InteractionModeId::Radio,
        InteractionModeId::OpenConversation,
        InteractionModeId::PushToTalk,
        InteractionModeId::OneShot,
        InteractionModeId::BoundedFollowUp,
        InteractionModeId::Dictation,
        InteractionModeId::FullDuplex,
    ])
}

fn arb_receipt() -> impl Strategy<Value = InteractionModeReceipt> {
    let sources = vec![
        InteractionModeSource::BuiltinDefault,
        InteractionModeSource::LoadoutDefault,
        InteractionModeSource::Requested,
    ];
    (
        prop::option::of(arb_mode()),
        arb_mode(),
        arb_mode(),
        1..10u32,
        "[a-z0-9_-]{4,24}",
        prop::sample::select(sources),
        1..100u32,
    )
        .prop_map(
            |(req, eff, live, sv, dig, src, gen_id)| InteractionModeReceipt {
                requested: req,
                effective: eff,
                live,
                schema_version: sv,
                policy_digest: dig,
                source: src,
                apply_class: InteractionModeApplyClass::SessionRebind,
                generation: gen_id,
            },
        )
}

fn arb_role() -> impl Strategy<Value = FrontendRole> {
    prop::sample::select(vec![
        FrontendRole::Full,
        FrontendRole::Mic,
        FrontendRole::Speaker,
        FrontendRole::Ui,
    ])
}

fn arb_kind() -> impl Strategy<Value = FrontendKind> {
    prop::sample::select(vec![
        FrontendKind::Overlay,
        FrontendKind::Vigil,
        FrontendKind::Satellite,
    ])
}

fn arb_phase() -> impl Strategy<Value = AdminPresentationPhase> {
    prop::sample::select(vec![
        AdminPresentationPhase::Idle,
        AdminPresentationPhase::Listening,
        AdminPresentationPhase::Thinking,
        AdminPresentationPhase::Speaking,
        AdminPresentationPhase::Error,
        AdminPresentationPhase::Disconnected,
        AdminPresentationPhase::Unknown,
    ])
}

fn arb_playback() -> impl Strategy<Value = AdminSatellitePlayback> {
    (
        0..500u32,
        prop::option::of(0..60_000u64),
        0..100u32,
        0..500u32,
        0..10u32,
        1..1_000_000u64,
    )
        .prop_map(
            |(acked, last_audible_ms, resumed, replayed_chunks, refused, last_at_ms)| {
                AdminSatellitePlayback {
                    acked,
                    last_audible_ms,
                    resumed,
                    replayed_chunks,
                    refused,
                    last_refusal: (refused > 0).then(|| "ring_expired".to_string()),
                    last_at_ms,
                }
            },
        )
}

fn make_session(
    interaction_mode: Option<InteractionModeReceipt>,
    ids: (String, Option<String>),
    gen_u64: u64,
    phase: AdminPresentationPhase,
    role_kind: Option<(FrontendRole, FrontendKind)>,
    room: Option<String>,
    satellite_playback: Option<AdminSatellitePlayback>,
) -> AdminPresentationSession {
    let (connection_id, session_id) = ids;
    let (role, kind, text_only) = match role_kind {
        Some((r, k)) => (Some(r), Some(k), Some(r == FrontendRole::Ui)),
        None => (None, None, None),
    };
    let mut base: AdminPresentationSession = serde_json::from_value(json!({
        "interaction_mode": null, "connection_id": connection_id, "session_id": session_id,
        "observation_generation": gen_u64.to_string(), "agent_id": "vulpine",
        "persona_id": "default", "voice_profile_id": null, "voice_profile_label": null,
        "voice_source": null, "voice_selection_locked": null, "visual_theme": null,
        "speech_owner": "gateway", "phase": "idle", "input_active": false,
        "output_active": false, "avatar_actions": [], "reduced_motion": false,
        "listener_state": "ready", "persistent_error": null, "client": "glyph",
        "started_at_ms": 1000
    }))
    .expect("valid base session");
    base.interaction_mode = interaction_mode;
    base.phase = phase;
    base.speech_owner = AdminSpeechOwner::Gateway;
    base.listener_state = AdminListenerState::Ready;
    base.role = role;
    base.kind = kind;
    base.text_only = text_only;
    base.room = room;
    base.satellite_playback = satellite_playback;
    base
}

fn arb_session() -> impl Strategy<Value = AdminPresentationSession> {
    (
        prop::option::of(arb_receipt()),
        "[a-z0-9-]{3,16}",
        prop::option::of("[a-z0-9-]{3,16}"),
        1..10_000u64,
        arb_phase(),
        prop::option::of((arb_role(), arb_kind())),
        prop::option::of("[a-z0-9-]{2,12}"),
        prop::option::of(arb_playback()),
    )
        .prop_map(|(im, cid, sid, g, ph, rk, room, pb)| {
            make_session(im, (cid, sid), g, ph, rk, room, pb)
        })
}

fn arb_live_session() -> impl Strategy<Value = AdminVoiceLiveSession> {
    (
        "[a-z0-9-]{3,16}",
        "[a-z0-9-]{3,16}",
        prop::option::of(arb_role()),
        prop::option::of(arb_kind()),
        any::<bool>(),
        arb_phase(),
        any::<bool>(),
        prop::option::of("[a-z-]{2,12}"),
    )
        .prop_map(
            |(sid, cid, role, kind, text_only, phase, observable, room)| {
                let mut row: AdminVoiceLiveSession = serde_json::from_value(json!({
                    "session_id": sid, "connection_id": cid, "role": null, "kind": null,
                    "text_only": text_only, "observing": null, "phase": "idle",
                    "observable": observable, "client": "glyph", "started_at_ms": 1000
                }))
                .expect("valid live session");
                row.role = role;
                row.kind = kind;
                row.phase = phase;
                row.room = room;
                row
            },
        )
}

fn arb_room_endpoint() -> impl Strategy<Value = AdminVoiceRoomEndpoint> {
    (
        "[a-z0-9-]{3,16}",
        prop::option::of("[a-z0-9-]{3,16}"),
        prop::option::of("[a-z-]{2,12}"),
        prop::option::of(arb_role()),
        arb_phase(),
        prop::option::of(arb_playback()),
    )
        .prop_map(
            |(cid, sid, room, role, phase, playback)| AdminVoiceRoomEndpoint {
                connection_id: cid,
                session_id: sid,
                client: Some("satellite".to_string()),
                room,
                role,
                phase,
                started_at_ms: Some(1_000),
                playback,
            },
        )
}

fn arb_voice_snapshot() -> impl Strategy<Value = AdminVoiceSnapshot> {
    (
        1..10_000u64,
        0..8u64,
        prop::collection::vec(arb_session(), 0..4),
        prop::collection::vec(arb_live_session(), 0..4),
        prop::collection::vec(arb_room_endpoint(), 0..4),
    )
        .prop_map(
            |(g, omitted, sessions, live_sessions, room_endpoints)| AdminVoiceSnapshot {
                presentation: AdminPresentationSnapshot {
                    protocol_version: ADMIN_PROTOCOL_VERSION,
                    observation_generation: AdminDecimalU64::from(g),
                    sessions,
                    omitted_connections: AdminDecimalU64::from(omitted),
                    satellites: Vec::new(),
                },
                live_sessions,
                room_endpoints,
            },
        )
}

fn arb_admin_request() -> impl Strategy<Value = AdminRequest> {
    prop_oneof![
        Just(AdminRequest::GetSnapshot),
        Just(AdminRequest::GetHealth),
        Just(AdminRequest::GetPerformance),
        Just(AdminRequest::GetEvents),
        Just(AdminRequest::GetPresentation),
        Just(AdminRequest::GetVoiceSnapshot),
        Just(AdminRequest::GetPresence),
        Just(AdminRequest::GetHome),
        Just(AdminRequest::MicRecalibrate),
        Just(AdminRequest::RollNotice),
        Just(AdminRequest::RunCanary),
        ("[a-z-]{2,16}", prop::option::of("[a-z0-9-]{4,16}"))
            .prop_map(|(room, owner_id)| AdminRequest::SetPresenceRoom { room, owner_id }),
        (
            "[a-z/ -]{2,20}",
            "[a-z_]{2,12}",
            prop::option::of(-100.0..100.0f64)
        )
            .prop_map(|(subject, verb, value)| AdminRequest::HomeAct {
                subject,
                verb,
                value,
                confirm_code: None,
                room: Some("office".to_string()),
            },),
        (1..=14u32).prop_map(|days| AdminRequest::GetCalendar { days }),
        ("[A-Za-z0-9 .,]{1,40}", any::<bool>()).prop_map(|(text, require_selection)| {
            AdminRequest::WriteSelection {
                text,
                require_selection,
            }
        }),
        ("[a-z0-9-]{4,16}", 1..50u32, "[A-Za-z0-9 ?]{1,40}").prop_map(
            |(owner_id, lease_generation, question)| AdminRequest::StartBackgroundWork {
                target: AdapterWorkTarget {
                    owner_id,
                    lease_generation,
                    continuity_id: "cont-1".to_string(),
                    continuity_binding: "bind-1".to_string(),
                },
                source: "voice_memo".to_string(),
                question,
                ref_id: Some("memo-1".to_string()),
                recorded_at: None,
            },
        ),
        ("[a-z0-9-]{3,16}", "[a-z.]{3,16}", any::<bool>()).prop_map(|(request_id, path, flag)| {
            AdminRequest::PlanConfigMutation {
                request_id,
                expected_revision: "rev1".to_string(),
                changes: vec![AdminConfigChange {
                    path,
                    value: Value::Bool(flag),
                }],
            }
        }),
        any::<bool>().prop_map(|muted| AdminRequest::SetNotifyMute { muted }),
        "[A-Za-z0-9 ]{1,40}".prop_map(|text| AdminRequest::ProbeDecision { text }),
        (prop::option::of("[a-z0-9-]{2,16}"), 1..=64u32)
            .prop_map(|(id, limit)| AdminRequest::GetPackReceipts { id, limit }),
    ]
}

fn arb_admin_response() -> impl Strategy<Value = AdminResponse> {
    prop_oneof![
        arb_voice_snapshot().prop_map(|s| AdminResponse::VoiceSnapshot {
            presentation: Box::new(s.presentation),
            live_sessions: s.live_sessions,
            room_endpoints: s.room_endpoints,
        }),
        ("[a-z0-9-]{3,16}", "[a-z0-9]{4,16}", any::<bool>()).prop_map(|(req, rev, pending)| {
            AdminResponse::ConfigApplied {
                request_id: req,
                revision: rev,
                apply_mode: AdminApplyMode::Restart,
                pending_restart: pending,
            }
        }),
        (
            "[a-z_]{2,16}",
            prop::option::of(-90.0..0.0f32),
            prop::option::of(-90.0..0.0f32)
        )
            .prop_map(
                |(outcome, before_db, after_db)| AdminResponse::MicRecalibration {
                    outcome,
                    reason: None,
                    before_db,
                    after_db,
                    speech_peak_db: Some(-12.0),
                }
            ),
        (
            any::<bool>(),
            "[a-z_]{2,16}",
            prop::option::of("[a-z_]{2,16}")
        )
            .prop_map(
                |(accepted, action, reason)| AdminResponse::FrontendControlAck {
                    accepted,
                    action,
                    reason,
                },
            ),
        any::<bool>().prop_map(|muted| AdminResponse::NotifyMute { muted }),
        ("[a-z0-9-]{4,16}", any::<bool>(), 0..32u32).prop_map(|(request_id, duplicate, queued)| {
            AdminResponse::BackgroundWorkQueued {
                request_id,
                duplicate,
                queued,
            }
        }),
        (
            prop::option::of("[a-z0-9-]{4,16}"),
            "[a-z_]{2,16}",
            "[A-Za-z0-9 .]{1,40}"
        )
            .prop_map(|(request_id, code, message)| AdminResponse::Error {
                protocol_version: ADMIN_PROTOCOL_VERSION,
                request_id,
                code,
                message,
            },),
    ]
}

fn safe_text(min: usize, max: usize) -> impl Strategy<Value = String> {
    let chars: Vec<char> = "ghijklmnopqrstuvwxyzGHIJKLMNOPQRSTUVWXYZ "
        .chars()
        .collect();
    prop::collection::vec(prop::sample::select(chars), min..=max).prop_map(|mut cs| {
        if !cs.is_empty() && cs.iter().all(|c| c.is_whitespace()) {
            cs[0] = 'g';
        }
        cs.into_iter().collect()
    })
}

fn finite_f64() -> impl Strategy<Value = f64> {
    -1_000_000.0..1_000_000.0f64
}

fn arb_panel_value() -> impl Strategy<Value = PanelValue> {
    prop_oneof![
        finite_f64().prop_map(PanelValue::Number),
        safe_text(1, lim::VALUE_TEXT_MAX).prop_map(PanelValue::Text),
    ]
}

fn arb_valid_panel_block() -> impl Strategy<Value = PanelBlock> {
    (
        0..13usize,
        safe_text(1, 24),
        safe_text(1, 12),
        prop::collection::vec(0.0..500.0f64, 2..=4),
        prop::sample::select(vec!["ok", "warn", "bad", "done", "active", "pending"]),
        prop::sample::select(vec!["bar", "line", "area", "step"]),
        prop::sample::select(vec!["clear", "rain", "cloudy", "snow", "wind"]),
    )
        .prop_map(|(kind, label, short, nums, state, mark, sky)| {
            let sum: f64 = nums.iter().sum();
            let raw = match kind {
                0 => json!({"type": "text.v1", "text": label}),
                1 => json!({"type": "stats.v1", "tiles": [{"label": short, "value": nums[0], "of": 600.0, "state": state}]}),
                2 => json!({"type": "list.v1", "rows": [{"label": label, "share": (nums[0] / 500.0).min(1.0)}]}),
                3 => json!({"type": "chart.v1", "mark": mark, "series": [{"label": short, "values": nums}], "unit": "ms", "highlight": 0}),
                4 => json!({"type": "table.v1", "columns": [short, "col"], "rows": [[label, "val"]]}),
                5 => json!({"type": "heatmap.v1", "x_labels": [short, "x"], "y_labels": ["y"], "cells": [[nums[0], nums[1]]]}),
                6 => json!({"type": "timeline.v1", "items": [{"at": short, "label": label, "state": state}], "now_after": 0}),
                7 => json!({"type": "progress.v1", "steps": [{"label": short, "state": state}], "done": 1, "total": 2}),
                8 => json!({"type": "status.v1", "items": [{"label": short, "state": state}]}),
                9 => json!({"type": "compare.v1", "a_label": "now", "b_label": "prior", "rows": [{"label": short, "a": nums[0], "b": nums[1]}]}),
                10 => json!({"type": "breakdown.v1", "parts": [{"label": short, "value": nums[0]}, {"label": "rest", "value": nums[1]}], "total": sum + 1.0}),
                11 => json!({"type": "forecast.v1", "unit": "C", "days": [{"label": short, "sky": sky, "high": 25.0, "low": 10.0, "precip_pct": 20.0}]}),
                _ => json!({"type": "template.v1", "template": "weather-now", "text": label, "data": {"v": nums[0]}, "svg": {"dark": "<svg viewBox=\"0 0 10 10\"><circle r=\"4\"/></svg>", "light": "<svg viewBox=\"0 0 10 10\"><circle r=\"4\"/></svg>", "width": 120, "height": 80}}),
            };
            serde_json::from_value::<PanelBlock>(raw).expect("valid PanelBlock json")
        })
}

fn arb_valid_card() -> impl Strategy<Value = CardSpec> {
    let states = prop::sample::select(PanelState::ALL.to_vec());
    let betters = prop::sample::select(vec![Better::Up, Better::Down]);
    (
        safe_text(1, lim::TITLE_MAX),
        prop::option::of(safe_text(1, lim::SUBTITLE_MAX)),
        safe_text(1, lim::SUMMARY_MAX),
        prop::option::of((safe_text(1, lim::FLAG_MAX), states)),
        prop::option::of((arb_panel_value(), prop::option::of(betters))),
        prop::collection::vec(arb_valid_panel_block(), 1..=lim::CARD_BLOCKS_MAX),
        prop::option::of(safe_text(1, lim::NOTE_MAX)),
    )
        .prop_map(
            |(title, subtitle, summary, flag, headline, blocks, note)| CardSpec {
                title,
                subtitle,
                summary,
                flag: flag.map(|(text, state)| PanelFlag { text, state }),
                headline: headline.map(|(value, better)| PanelHeadline {
                    value,
                    unit: None,
                    delta: Some(1.5),
                    delta_unit: None,
                    better,
                    caption: None,
                }),
                blocks,
                note,
            },
        )
}

fn arb_valid_proactive_action() -> impl Strategy<Value = ProactiveCardAction> {
    prop_oneof![
        safe_text(1, 20).prop_map(|label| ProactiveCardAction {
            verb: ProactiveCardVerb::Dismiss,
            label,
            arg: None
        }),
        (safe_text(1, 20), 1_000..300_000u64).prop_map(|(label, ms)| ProactiveCardAction {
            verb: ProactiveCardVerb::Snooze,
            label,
            arg: Some(ms.to_string()),
        }),
        safe_text(1, 20).prop_map(|label| ProactiveCardAction {
            verb: ProactiveCardVerb::Sitrep,
            label,
            arg: None
        }),
        (
            safe_text(1, 20),
            prop::sample::select(vec!["on", "off"]),
            "[a-z]{3,10}"
        )
            .prop_map(|(label, verb, room)| ProactiveCardAction {
                verb: ProactiveCardVerb::HomeVerb,
                label,
                arg: Some(format!("{verb} {room}/light")),
            },),
        (safe_text(1, 20), 1..999u64).prop_map(|(label, seq)| ProactiveCardAction {
            verb: ProactiveCardVerb::ApprovalCard,
            label,
            arg: Some(seq.to_string()),
        }),
    ]
}

fn arb_valid_proactive_card() -> impl Strategy<Value = ProactiveCard> {
    let kinds = prop::sample::select(vec![
        ProactiveCardKind::Suggestion,
        ProactiveCardKind::Alert,
        ProactiveCardKind::Digest,
    ]);
    (
        "[a-z0-9-]{4,24}",
        0..10u32,
        kinds,
        "[a-z_]{3,16}",
        safe_text(1, 60),
        safe_text(1, 120),
        safe_text(0, 120),
        prop::collection::vec(arb_valid_proactive_action(), 1..=ProactiveCard::MAX_ACTIONS),
        1_000..1_000_000u64,
        1_000..600_000u64,
    )
        .prop_map(
            |(
                id,
                revision,
                kind,
                source,
                title,
                spoken_form,
                body_md,
                actions,
                created_at_ms,
                ttl_ms,
            )| {
                ProactiveCard {
                    schema: ProactiveCard::SCHEMA,
                    id,
                    revision,
                    kind,
                    source,
                    title,
                    spoken_form,
                    body_md,
                    actions,
                    created_at_ms,
                    ttl_ms,
                }
            },
        )
}

fn arb_adversarial_json() -> impl Strategy<Value = String> {
    let edge_literals = vec![
        format!(r#"{{"type":"get_calendar","days":{}}}"#, i64::MIN),
        format!(r#"{{"type":"get_calendar","days":{}}}"#, u64::MAX),
        r#"{"type":"home_act","subject":"s","verb":"v","value":1e309}"#.to_string(),
        r#"{"type":"home_act","subject":"s","verb":"v","value":"NaN"}"#.to_string(),
        r#"{"type":"home_act","subject":"s","verb":"v","value":"Infinity"}"#.to_string(),
        r#"{"type":"unknown_future_variant","payload":123}"#.to_string(),
        format!(
            r#"{{"type":"probe_decision","text":"{}"}}"#,
            "x".repeat(8192)
        ),
        format!(
            r#"{{"type":"{ADMIN_VOICE_SNAPSHOT_RESPONSE_TYPE}","presentation":null,"live_sessions":1,"room_endpoints":"bad"}}"#
        ),
        r#"{"title":"t","summary":"s","blocks":[{"type":"unknown.v99"}]}"#.to_string(),
        r#"{"schema":1,"actions":[{"verb":"exec_shell","label":"x"}]}"#.to_string(),
    ];
    prop_oneof![
        ".{0,256}",
        (1..200usize).prop_map(|d| format!("{}{}", "[".repeat(d), "]".repeat(d))),
        (1..160usize).prop_map(|d| format!("{}0{}", r#"{"a":"#.repeat(d), "}".repeat(d))),
        prop::sample::select(edge_literals),
    ]
}

// ------------------------------------------------------------------ property suites

proptest! {
    #![proptest_config(cfg(96))]

    #[test]
    fn interaction_mode_and_receipt_roundtrip_deterministic(
        mode in arb_mode(),
        receipt in arb_receipt(),
    ) {
        assert_json_roundtrip_deterministic(&mode)?;
        assert_json_roundtrip_deterministic(&receipt)?;
    }

    #[test]
    fn voice_snapshot_and_admin_wire_roundtrip_deterministic(
        snapshot in arb_voice_snapshot(),
        req in arb_admin_request(),
        resp in arb_admin_response(),
    ) {
        assert_json_roundtrip_deterministic(&snapshot)?;
        assert_json_roundtrip_deterministic(&req)?;
        assert_json_roundtrip_deterministic(&resp)?;
    }

    #[test]
    fn card_spec_and_proactive_card_roundtrip_deterministic(
        card in arb_valid_card(),
        proactive in arb_valid_proactive_card(),
    ) {
        assert_json_roundtrip_deterministic(&card)?;
        assert_json_roundtrip_deterministic(&proactive)?;
        let reply = proactive.reply_for(&proactive.actions[0]);
        assert_json_roundtrip_deterministic(&reply)?;
    }

    #[test]
    fn frontend_control_and_event_frames_roundtrip_deterministic(
        mode in prop::option::of(arb_mode()),
        agent in "[a-z0-9_-]{2,16}",
        workspace in "[a-z0-9_/-]{2,24}",
        chip_id in 1..1_000_000u64,
    ) {
        let start = ClientControl::StartSession {
            interaction_mode: mode,
            agent,
            workspace,
            loadout: None,
            persona: None,
            voice: None,
            model: None,
        };
        assert_json_roundtrip_deterministic(&start)?;
        assert_json_roundtrip_deterministic(&ClientControl::ChipTap {
            id: chip_id,
            action: ChipAction::RunAsTurn,
        })?;
        assert_json_roundtrip_deterministic(&ClientControl::EndSession)?;
    }

    #[test]
    fn adversarial_json_deserialization_never_panics(payload in arb_adversarial_json()) {
        let _ = serde_json::from_str::<AdminRequest>(&payload);
        let _ = serde_json::from_str::<AdminResponse>(&payload);
        let _ = serde_json::from_str::<AdminVoiceSnapshot>(&payload);
        let _ = serde_json::from_str::<InteractionModeId>(&payload);
        let _ = serde_json::from_str::<CardSpec>(&payload);
        let _ = serde_json::from_str::<ProactiveCard>(&payload);
        let _ = serde_json::from_str::<ClientControl>(&payload);
        let _ = serde_json::from_str::<ServerEvent>(&payload);
    }

    #[test]
    fn valid_cards_pass_validate_card_at(card in arb_valid_card()) {
        prop_assert!(card_number_count(&card) <= lim::CARD_NUMBERS_MAX);
        prop_assert_eq!(validate_card_at(&card), Ok(()));
    }

    #[test]
    fn card_title_and_summary_bounds_and_utf8_invariants(
        mut card in arb_valid_card(),
        over in 1..16usize,
        bad_kind in 0..4u8,
    ) {
        card.title = "\u{00e9}".repeat(lim::TITLE_MAX);
        prop_assert_eq!(validate_card_at(&card), Ok(()));

        let mut over_title = card.clone();
        over_title.title = "\u{00e9}".repeat(lim::TITLE_MAX + over);
        // Text that is only too long is refused as over the limit; markup, control characters, blanks and hex
        // tokens (below) are still bad text.
        prop_assert_eq!(
            validate_card_at(&over_title),
            Err((RenderRefusal::OverLimit, "title".to_string()))
        );

        let mut bad = card.clone();
        bad.title = match bad_kind {
            0 => "   ".to_string(),
            1 => "hello <b>world</b>".to_string(),
            2 => "commit dead1234".to_string(),
            _ => "line\u{0007}bell".to_string(),
        };
        prop_assert_eq!(
            validate_card_at(&bad),
            Err((RenderRefusal::BadText, "title".to_string()))
        );

        let mut bad_summary = card;
        bad_summary.summary = "g".repeat(lim::SUMMARY_MAX + over);
        // A summary that is only too long is over the limit too, not bad text.
        prop_assert_eq!(
            validate_card_at(&bad_summary),
            Err((RenderRefusal::OverLimit, "summary".to_string()))
        );
    }

    #[test]
    fn card_block_count_and_non_finite_mutations_rejected(
        card in arb_valid_card(),
        extra in 1..4usize,
        bad_float in prop::sample::select(vec![f64::NAN, f64::INFINITY, f64::NEG_INFINITY]),
    ) {
        let mut empty = card.clone();
        empty.blocks.clear();
        prop_assert_eq!(validate_card_at(&empty), Err((RenderRefusal::Empty, "blocks".to_string())));

        let mut too_many = card.clone();
        while too_many.blocks.len() < lim::CARD_BLOCKS_MAX + extra {
            too_many.blocks.push(PanelBlock::Text(TextBlock { text: "extra".to_string() }));
        }
        prop_assert_eq!(validate_card_at(&too_many), Err((RenderRefusal::OverLimit, "blocks".to_string())));

        let mut non_finite = card;
        non_finite.headline = Some(PanelHeadline {
            value: PanelValue::Number(bad_float),
            unit: None,
            delta: None,
            delta_unit: None,
            better: None,
            caption: None,
        });
        prop_assert_eq!(
            validate_card_at(&non_finite),
            Err((RenderRefusal::NotFinite, "headline.value".to_string()))
        );
    }

    #[test]
    fn unsafe_template_svg_and_link_targets_always_rejected(
        mut card in arb_valid_card(),
        unsafe_svg in prop::sample::select(vec![
            "<svg><script>alert(1)</script></svg>",
            "<svg><foreignObject/></svg>",
            "<svg><iframe/></svg>",
            "<svg><image href=\"#x\"/></svg>",
            "<svg><a href=\"https://example.org\">x</a></svg>",
            "<svg onclick=\"alert(1)\"></svg>",
            "<div>not svg</div>",
        ]),
        unsafe_url in prop::sample::select(vec![
            "javascript:alert(1)",
            "file:///etc/hosts",
            "data:text/html,hi",
            "ftp://example.org/a",
            "https://localhost/admin",
            "https://box.local/status",
            "https://127.0.0.1/path",
            "https://user:pass@example.org/path",
            "https://singlelabel/path",
        ]),
    ) {
        prop_assert!(!template_svg_ok(unsafe_svg));
        card.blocks = vec![PanelBlock::Template(TemplateBlock {
            template: "weather-now".to_string(),
            text: "Clear skies".to_string(),
            data: json!({"temp": 20}),
            svg: Some(TemplateSvg {
                dark: unsafe_svg.to_string(),
                light: "<svg viewBox=\"0 0 10 10\"></svg>".to_string(),
                width: 100,
                height: 100,
            }),
        })];
        prop_assert_eq!(
            validate_card_at(&card),
            Err((RenderRefusal::ShapeMismatch, "blocks.0.svg.dark".to_string()))
        );

        prop_assert!(!link_url_ok(unsafe_url));
        let bad_links = LinksSpec {
            title: "Links".to_string(),
            summary: "Summary".to_string(),
            items: vec![LinkItem {
                label: "Target".to_string(),
                detail: None,
                url: Some(unsafe_url.to_string()),
            }],
            more: None,
        };
        prop_assert_eq!(validate_links(&bad_links), Err(RenderRefusal::BadEnvelope));
    }

    #[test]
    fn proactive_card_validation_and_reply_acceptance_invariants(card in arb_valid_proactive_card()) {
        prop_assert!(card.validate().is_ok());

        for action in &card.actions {
            let reply = card.reply_for(action);
            let accepted = card.accept(&reply).expect("offered action must be accepted");
            prop_assert_eq!((accepted.verb, &accepted.arg), (action.verb, &action.arg));

            let mut wrong_id = reply.clone();
            wrong_id.card_id.push('z');
            prop_assert_eq!(card.accept(&wrong_id), Err(CardReplyRefusal::OtherCard));

            let redrawn = card.clone().redrawn();
            if redrawn.revision != card.revision {
                prop_assert_eq!(
                    redrawn.accept(&reply),
                    Err(CardReplyRefusal::StaleRevision {
                        drew: card.revision,
                        current: redrawn.revision,
                    })
                );
            }

            let mut unoffered = reply;
            unoffered.verb = ProactiveCardVerb::MicRecalibrate;
            unoffered.arg = Some("unexpected-arg".to_string());
            prop_assert_eq!(card.accept(&unoffered), Err(CardReplyRefusal::NotOffered));
        }

        let mut too_many = card.clone();
        while too_many.actions.len() <= ProactiveCard::MAX_ACTIONS {
            too_many.actions.push(ProactiveCardAction {
                verb: ProactiveCardVerb::Dismiss,
                label: "Dismiss".to_string(),
                arg: None,
            });
        }
        prop_assert!(too_many.validate().is_err());

        let mut no_actions = card;
        no_actions.actions.clear();
        prop_assert!(no_actions.validate().is_err());
    }
}

#[test]
fn regression_breakdown_overflow_and_negative_total_cannot_bypass_validate_card_at() {
    let overflow_card = CardSpec {
        title: "Storage".to_string(),
        subtitle: None,
        summary: "Storage summary".to_string(),
        flag: None,
        headline: None,
        blocks: vec![PanelBlock::Breakdown(BreakdownBlock {
            parts: vec![
                BreakdownPart {
                    label: "alpha".to_string(),
                    value: f64::MAX / 2.0,
                },
                BreakdownPart {
                    label: "beta".to_string(),
                    value: f64::MAX / 2.0,
                },
                BreakdownPart {
                    label: "gamma".to_string(),
                    value: f64::MAX / 2.0,
                },
            ],
            unit: Some("mb".to_string()),
            total: Some(1.0),
        })],
        note: None,
    };
    assert_eq!(
        validate_card_at(&overflow_card),
        Err((RenderRefusal::OverLimit, "blocks.0.total".to_string()))
    );

    let negative_total_card = CardSpec {
        title: "Empty breakdown".to_string(),
        subtitle: None,
        summary: "Zero parts summary".to_string(),
        flag: None,
        headline: None,
        blocks: vec![PanelBlock::Breakdown(BreakdownBlock {
            parts: vec![BreakdownPart {
                label: "zero".to_string(),
                value: 0.0,
            }],
            unit: None,
            total: Some(-5e-10),
        })],
        note: None,
    };
    assert_eq!(
        validate_card_at(&negative_total_card),
        Err((RenderRefusal::OverLimit, "blocks.0.total".to_string()))
    );
}

#[test]
fn links_url_and_item_count_exact_boundaries() {
    let max_items: Vec<LinkItem> = (0..LINKS_ITEMS_MAX)
        .map(|i| LinkItem {
            label: format!("Item {i}"),
            detail: None,
            url: Some(format!("https://news.example.org/p/{i}")),
        })
        .collect();
    let valid = LinksSpec {
        title: "Feed".to_string(),
        summary: "Feed summary".to_string(),
        items: max_items,
        more: None,
    };
    assert_eq!(validate_links(&valid), Ok(()));

    let mut too_many = valid;
    too_many.items.push(LinkItem {
        label: "Overflow".to_string(),
        detail: None,
        url: Some("https://news.example.org/overflow".to_string()),
    });
    assert_eq!(validate_links(&too_many), Err(RenderRefusal::OverLimit));

    let prefix = "https://news.example.org/";
    let at_cap = format!("{prefix}{}", "a".repeat(LINKS_URL_MAX - prefix.len()));
    let over_cap = format!("{prefix}{}", "a".repeat(LINKS_URL_MAX - prefix.len() + 1));
    assert!(link_url_ok(&at_cap));
    assert!(!link_url_ok(&over_cap));
}
