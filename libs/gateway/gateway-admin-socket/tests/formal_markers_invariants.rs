use admin_markers::bounds::hardpoints::hardpoint_wire_name_ok;
use admin_markers::bounds::health::{validate_health_component, validate_performance_snapshot};
use admin_markers::bounds::presentation::validate_presentation_snapshot;
use admin_markers::bounds::sanitize::validate_admin_event;
use admin_markers::bounds::sounds::validate_snapshot as validate_sounds_snapshot;
use admin_markers::bounds::validate_js_safe_json_value;
use admin_markers::gateway_service::{JobState, ServiceOutcome, ServiceVerb};
use admin_markers::log_scrub::scrub_log_line;
use admin_markers::sensitive::sensitive_admin_text;
use admin_markers::tolerant::decode_admin_response;
use admin_markers::voice_snapshot_bundle::VoicePagePoller;
use serde_json::{json, Value};
use vulpine_protocol::{
    AdminComponentHealth, AdminEventRecord, AdminPresentationSnapshot, AdminSoundsSnapshot,
    ADMIN_PROTOCOL_VERSION,
};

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

    fn usize_below(&mut self, bound: usize) -> usize {
        (self.next_u64() as usize) % bound
    }
}

#[test]
fn sensitive_text_blocks_split_secrets_and_dos_fanout() {
    let obfuscated = [
        "se\x1b[31mcret",
        "to\u{200B}ken",
        "pass\u{202E}word",
        "pass\u{00AD}word",
        "bearer\tabc1234567890",
        "basic\tdXNlcjpwYXNz",
        "api\x1b]0;x\x07_key",
    ];
    for sample in obfuscated {
        assert!(
            sensitive_admin_text(sample),
            "must detect obfuscated sensitive sample: {sample:?}"
        );
    }

    let run = "a".repeat(200);
    let dos = vec![run; 10].join(",");
    assert!(sensitive_admin_text(&dos));

    let mut rng = SplitMix64::new(0xf110_5ec7_0001);
    let keywords = ["password", "secret", "token", "authorization", "api_key"];
    let junk = [
        "\x1b[31m", "\x1b[0m", "\u{200B}", "\u{202E}", "\u{00AD}", "\u{FEFF}",
    ];
    for _ in 0..150 {
        let kw = keywords[rng.usize_below(keywords.len())];
        let cut = 1 + rng.usize_below(kw.len() - 1);
        let insert = junk[rng.usize_below(junk.len())];
        let mut split = String::new();
        split.push_str(&kw[..cut]);
        split.push_str(insert);
        split.push_str(&kw[cut..]);
        assert!(sensitive_admin_text(&split), "missed {split:?}");
    }
}

#[test]
fn log_scrub_catches_prefixed_keys_ansi_bearer_jwt_period_and_ci_home() {
    let prefixed = scrub_log_line("err:password=hunter2supersecret");
    assert!(!prefixed.contains("hunter2supersecret"), "{prefixed}");

    let nested = scrub_log_line("kv:api_key=sk_live_abcdefgh12345678");
    assert!(!nested.contains("sk_live_abcdefgh12345678"), "{nested}");

    let colored_bearer = scrub_log_line("\x1b[1mBearer\x1b[0m myVerySecretTokenValue12345");
    assert!(
        !colored_bearer.contains("myVerySecretTokenValue12345"),
        "{colored_bearer}"
    );

    let jwt_sample = [
        "got ",
        "eyJhbGciOiJIUzI1NiJ9",
        ".eyJzdWIiOiIxMjM0NTY3ODkwIn0",
        ".SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c.",
    ]
    .concat();
    let jwt_dot = scrub_log_line(&jwt_sample);
    assert!(
        !jwt_dot.contains("SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c"),
        "{jwt_dot}"
    );

    let upper_home = String::from("path=/U") + "sers/alice/private.txt";
    let lower_home = String::from("path=/u") + "sers/bob/private.txt";
    let scrubbed_upper = scrub_log_line(&upper_home);
    let scrubbed_lower = scrub_log_line(&lower_home);
    assert!(!scrubbed_upper.contains("alice"), "{scrubbed_upper}");
    assert!(!scrubbed_lower.contains("bob"), "{scrubbed_lower}");
}

#[test]
fn tolerant_decode_enforces_byte_cap_and_sanitizes_unreadable_notes() {
    let huge = vec![b' '; (admin_markers::markers::MAX_ADMIN_RESPONSE_BYTES as usize) + 1];
    assert!(decode_admin_response(&huge).is_err());

    let dirty = serde_json::to_vec(&json!({
        "type": "fleet",
        "fleet": {
            "protocol_version": ADMIN_PROTOCOL_VERSION,
            "observed_at_ms": "10",
            "enabled": true,
            "connected": true,
            "adapter": null,
            "interval_s": 30,
            "at_ms": "10",
            "snapshots_total": "1",
            "hosts": [],
            "recent": [],
            "away_doctor": [{
                "bad\x1b[31mkey\u{202E}": 1
            }]
        }
    }))
    .unwrap();
    let (_, notes) = decode_admin_response(&dirty).unwrap();
    assert!(!notes.is_empty());
    for note in &notes {
        assert!(!note.path.contains('\x1b'), "{note:?}");
        assert!(!note.path.contains('\u{202E}'), "{note:?}");
        assert!(!note.problem.contains('\x1b'), "{note:?}");
        assert!(!note.problem.contains('\u{202E}'), "{note:?}");
    }
}

#[test]
fn service_outcome_json_and_legacy_voice_poller_bounds() {
    let outcome = ServiceOutcome {
        verb: ServiceVerb::Status,
        ok: false,
        state: Some(JobState::Loaded),
        reason: Some("launchctl_failed"),
        ms: 42,
    };
    let parsed: Value = serde_json::from_str(&outcome.json()).unwrap();
    assert_eq!(parsed["verb"], "status");
    assert_eq!(parsed["reason"], "launchctl_failed");

    let mut poller = VoicePagePoller::new(
        move |cmd, _| {
            if cmd == "get_admin_presentation" {
                Ok(vec![
                    b' ';
                    (admin_markers::markers::MAX_ADMIN_RESPONSE_BYTES
                        as usize)
                        + 8
                ])
            } else {
                Ok(b"[]".to_vec())
            }
        },
        false,
        true,
    );
    assert!(poller.poll(10_000).is_err());
}

#[test]
fn bounds_validators_reject_bidi_control_and_deep_json_safely() {
    let mut deep = json!(1);
    for _ in 0..4_000 {
        deep = Value::Array(vec![deep]);
    }
    assert!(validate_js_safe_json_value(&deep).is_ok());

    assert!(!hardpoint_wire_name_ok("whisper\u{202E}v3"));

    let mut event: AdminEventRecord = serde_json::from_value(json!({
        "event_id": "evt-1",
        "component_id": "gateway.core",
        "continuity_id": null,
        "operation_id": null,
        "observation_generation": "1",
        "phase": "ready",
        "severity": "info",
        "recoverability": "recoverable",
        "outcome": "succeeded",
        "message": "all clear",
        "repair_action": "restart\x1b[31m now",
        "observed_at_ms": "100",
        "persistent": false
    }))
    .unwrap();
    assert!(validate_admin_event(&event).is_err());
    event.repair_action = Some("restart\u{202E}now".into());
    assert!(validate_admin_event(&event).is_err());

    let bad_pres: AdminPresentationSnapshot = serde_json::from_value(json!({
        "protocol_version": ADMIN_PROTOCOL_VERSION,
        "observation_generation": "1",
        "omitted_connections": "0",
        "sessions": [{
            "interaction_mode": null,
            "connection_id": "conn-1",
            "session_id": "sess-1",
            "observation_generation": "1",
            "agent_id": null,
            "persona_id": null,
            "voice_profile_id": null,
            "voice_profile_label": null,
            "voice_source": null,
            "voice_selection_locked": null,
            "visual_theme": null,
            "speech_owner": "none",
            "phase": "idle",
            "input_active": null,
            "output_active": null,
            "avatar_actions": [],
            "reduced_motion": null,
            "listener_state": "unknown",
            "persistent_error": null,
            "room": "study\u{202E}room"
        }]
    }))
    .unwrap();
    assert!(validate_presentation_snapshot(&bad_pres).is_err());

    let bad_comp: AdminComponentHealth = serde_json::from_value(json!({
        "component_id": "gateway.tts",
        "kind": "speech_worker",
        "requirement": "required",
        "state": "ready",
        "severity": "healthy",
        "observation_generation": "1",
        "observed_at_ms": "10",
        "stale_after_ms": "5000",
        "probe": "ok\u{202E}",
        "desired_identity": null,
        "effective_identity": null,
        "live_identity": null,
        "degraded_capability": null,
        "reconnect": {
            "state": "idle",
            "attempts": 0
        },
        "queue": {
            "depth": 0,
            "capacity": null,
            "drops": null
        },
        "terminal_reason": null,
        "repair_action": null
    }))
    .unwrap();
    assert!(validate_health_component(&bad_comp, 1).is_err());

    let bad_sounds: AdminSoundsSnapshot = serde_json::from_value(json!({
        "protocol_version": ADMIN_PROTOCOL_VERSION,
        "observed_at_ms": "10",
        "enabled": true,
        "engines": [{
            "name": "soundanalysis",
            "state": "running",
            "note": "ok\u{202E}bad"
        }],
        "classes": [],
        "rooms": [],
        "rules": [],
        "max_rules": 32,
        "unreadable": false,
        "custom_refused": 0
    }))
    .unwrap();
    assert!(validate_sounds_snapshot(&bad_sounds).is_err());

    let dup_perf: vulpine_protocol::AdminPerformanceSnapshot = serde_json::from_value(json!({
        "protocol_version": ADMIN_PROTOCOL_VERSION,
        "observation_generation": "1",
        "observed_at_ms": "100",
        "metrics": [],
        "accepted_turn_count": "0",
        "incomplete_turn_count": "0",
        "rejected_turn_count": "0",
        "brain_usage": null,
        "turn_stages": [{
            "turn_id": "turn-1",
            "final_at_ms": "100",
            "stages": [
                {"stage": "commit", "start_ms": 0, "end_ms": 10},
                {"stage": "commit", "start_ms": 10, "end_ms": 20}
            ]
        }]
    }))
    .unwrap();
    assert!(validate_performance_snapshot(&dup_perf).is_err());
}
