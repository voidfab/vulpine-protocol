//! &: protocol-5 wire-contract backward compatibility,
//! strict boundary enforcement, canonical digest invariance, and seeded SplitMix64
//! round-trip and adversarial fuzzing.

use std::collections::BTreeMap;
use std::fmt::Debug;

use rstest::rstest;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use vulpine_protocol::{
    peer_client_id_ok, validate_card_at, validate_peer_book, validate_peer_messages_op,
    validate_render, AdapterWorkTarget, AdminDecimalU64, AdminHealthSeverity, AdminPeerBook,
    AdminPeerMessagesOp, AdminPeerVoice, AdminRequest, AdminResponse, CardSpec, ChartSpec,
    ClientControl, ClientOwnerHello, ClientOwnerReceipt, DecisionAnswer, DecisionRequest,
    FrontendCapabilities, FrontendKind, FrontendRole, HeatmapSpec, PanelBlock, PanelFlag,
    PanelHeadline, PeerMessageBody, RenderComponentKind, RenderData, ServerEvent, TableSpec,
    TextBlock, ADMIN_PROTOCOL_VERSION, PEER_CLIENT_ID_MAX, PEER_TEXT_MAX_CHARS, PEER_VOICE_MAX_MS,
    PEER_VOICE_RATES, PROTOCOL_VERSION,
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

    fn next_bool(&mut self) -> bool {
        (self.next_u64() & 1) == 1
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.usize_below(items.len())]
    }

    fn ident(&mut self, min_len: usize, max_len: usize) -> String {
        const ALPHA: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
        let len = min_len + self.usize_below(max_len - min_len + 1);
        let mut out = String::with_capacity(len);
        out.push(ALPHA[self.usize_below(26)] as char);
        for _ in 1..len {
            let idx = self.usize_below(ALPHA.len() + 1);
            out.push(if idx == ALPHA.len() {
                '-'
            } else {
                ALPHA[idx] as char
            });
        }
        if out.ends_with('-') {
            out.pop();
            out.push('a');
        }
        out
    }

    fn plain_text(&mut self, min_words: usize, max_words: usize) -> String {
        const WORDS: &[&str] = &[
            "kitchen", "office", "timer", "ready", "alpha", "signal", "warm", "clear", "window",
            "status", "north", "panel", "voice", "relay",
        ];
        let count = min_words + self.usize_below(max_words - min_words + 1);
        (0..count)
            .map(|_| *self.pick(WORDS))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn synthetic_hex(byte_val: u8, num_bytes: usize) -> String {
    format!("{byte_val:02x}").repeat(num_bytes)
}

fn synthetic_token(prefix: &str, seed_byte: u8) -> String {
    format!("{prefix}-{}", synthetic_hex(seed_byte, 12))
}

fn synthetic_pcm_b64(sample_rate_hz: u32, duration_ms: u32) -> String {
    let samples = (u64::from(sample_rate_hz) * u64::from(duration_ms)) / 1000;
    let raw_bytes = (samples as usize) * 2;
    // 8 base64 chars = 6 raw bytes: always even (16-bit PCM) and standard padded base64.
    "AAAAAAAA".repeat(raw_bytes.div_ceil(6).max(1))
}

fn canonical_json(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let members: Vec<String> = keys
                .into_iter()
                .map(|k| format!("{}:{}", Value::String(k.clone()), canonical_json(&map[k])))
                .collect();
            format!("{{{}}}", members.join(","))
        }
        Value::Array(items) => {
            let members: Vec<String> = items.iter().map(canonical_json).collect();
            format!("[{}]", members.join(","))
        }
        other => other.to_string(),
    }
}

fn canonical_sha256(value: &Value) -> String {
    let mut hasher = Sha256::new();
    hasher.update(canonical_json(value).as_bytes());
    format!("{:x}", hasher.finalize())
}

fn assert_wire_roundtrip<T>(raw: &Value) -> T
where
    T: Serialize + DeserializeOwned + PartialEq + Debug,
{
    let decoded: T = serde_json::from_value(raw.clone())
        .unwrap_or_else(|e| panic!("deserialize failed for {raw}: {e}"));
    let encoded_1 = serde_json::to_string(&decoded).expect("first serialize");
    let decoded_2: T = serde_json::from_str(&encoded_1).expect("second deserialize");
    assert_eq!(decoded, decoded_2, "round-trip equality failed for {raw}");
    let encoded_2 = serde_json::to_string(&decoded_2).expect("second serialize");
    assert_eq!(encoded_1, encoded_2, "deterministic byte re-serialization");
    let v1: Value = serde_json::from_str(&encoded_1).expect("json value 1");
    let v2: Value = serde_json::from_str(&encoded_2).expect("json value 2");
    assert_eq!(canonical_sha256(&v1), canonical_sha256(&v2));
    decoded
}

fn minimal_client_hello_json(owner: Value) -> Value {
    json!({
        "type": "hello",
        "owner": owner,
        "client": "legacy-proto5-client",
        "capabilities": {
            "protocol_version": PROTOCOL_VERSION,
            "audio": {"input_pcm": true, "output_pcm": true, "sample_rates_hz": [16000]},
            "tools": [],
            "avatar_actions": []
        },
        "debug_traces": null
    })
}

fn minimal_mode_receipt() -> Value {
    json!({
        "requested": null, "effective": "radio", "live": "radio", "schema_version": 1,
        "policy_digest": synthetic_hex(0xab, 16), "source": "builtin_default",
        "apply_class": "session_rebind", "generation": 1
    })
}

fn minimal_card_json() -> Value {
    json!({
        "title": "System Status",
        "summary": "All systems nominal in the office.",
        "blocks": [{"type": "text.v1", "text": "Gateway latency is steady."}]
    })
}

// ---------------------------------------------------------------------------
// 1. Protocol-5 Backward-Compatibility Matrix
// ---------------------------------------------------------------------------

#[rstest]
#[case::hello_fresh(minimal_client_hello_json(json!({"mode": "fresh"})))]
#[case::hello_resume(minimal_client_hello_json(json!({"mode": "resume", "owner_id": "owner-legacy-1", "resume_token": synthetic_token("res", 0x3c)})))]
#[case::start_session(json!({"type": "start_session", "agent": "fox", "workspace": "/var/run/vulpine/ws", "loadout": null, "persona": null, "voice": null, "model": null}))]
#[case::end_session(json!({"type": "end_session"}))]
#[case::vad_hint(json!({"type": "vad_hint", "speaking": true, "confidence": 0.9}))]
#[case::text_utterance(json!({"type": "text_utterance", "text": "what time is it"}))]
#[case::speak(json!({"type": "speak", "text": "Hello room"}))]
#[case::start_read(json!({"type": "start_read", "text": "Read this aloud."}))]
#[case::reading_control(json!({"type": "reading_control", "action": "pause"}))]
#[case::invoke_tool(json!({"type": "invoke_tool", "name": "pi_clock", "input": {}, "request_id": "req-1"}))]
#[case::dictation_hold(json!({"type": "dictation_hold", "state": "pressed"}))]
#[case::dictation_inserted(json!({"type": "dictation_inserted", "request_id": "d-1"}))]
#[case::dictation_tidy_request(json!({"type": "dictation_tidy_request", "request_id": "d-2", "text": "hello"}))]
#[case::dictation_erased(json!({"type": "dictation_erased", "request_id": "d-3", "outcome": "erased"}))]
#[case::audio_playback_observed(json!({"type": "audio_playback_observed", "turn_id": "t-1", "playback_id": "p-1", "active": true}))]
#[case::audio_playback_finished(json!({"type": "audio_playback_finished", "turn_id": "t-1", "playback_id": "p-1"}))]
#[case::avatar_action(json!({"type": "avatar_action", "action": {"verb": "focus"}}))]
#[case::render_receipt(json!({"type": "render_receipt", "render_id": "r-1", "kind": "card.v1", "outcome": "drawn"}))]
#[case::observe_session(json!({"type": "observe_session"}))]
#[case::rig_report(json!({"type": "rig_report", "kind": "portrait"}))]
#[case::footprint_report(json!({"type": "footprint_report", "main_mb_tenths": 120, "total_mb_tenths": 240}))]
#[case::avatar_receipt(json!({"type": "avatar_receipt", "action_id": "a-1", "verb": "focus", "outcome": "drawn"}))]
#[case::list_sessions(json!({"type": "list_sessions"}))]
#[case::wake_token(json!({"type": "wake_token", "kind": "pushtotalk", "token": null}))]
#[case::announce_taken(json!({"type": "announce_taken", "id": "ann-1", "taken": true}))]
#[case::peer_send_text(json!({"type": "peer_message_send", "client_id": "msg-1", "to": "kitchen", "body": {"kind": "text", "text": "Tea is ready"}}))]
#[case::peer_send_voice(json!({"type": "peer_message_send", "client_id": "msg-2", "to": "kitchen", "body": {"kind": "voice_note", "audio_b64": synthetic_pcm_b64(16_000, 100), "sample_rate_hz": 16_000, "duration_ms": 100}}))]
#[case::peer_ack(json!({"type": "peer_message_ack", "message_id": "pm-1", "state": "delivered"}))]
fn protocol5_legacy_client_control_backcompat(#[case] payload: Value) {
    let parsed = assert_wire_roundtrip::<ClientControl>(&payload);
    match parsed {
        ClientControl::Hello { capabilities, .. } => {
            assert_eq!(capabilities.protocol_version, PROTOCOL_VERSION);
            assert_eq!(capabilities.kind, FrontendKind::Overlay);
            assert_eq!(capabilities.role, FrontendRole::Full);
            assert!(capabilities.features.is_empty());
            assert!(capabilities.confirmation_actions.is_empty());
            assert!(capabilities.room.is_none());
            assert!(capabilities.client_version.is_none());
            let audio = capabilities.audio.expect("audio present");
            assert!(audio.frame_ms.is_none() && !audio.reference_channel && !audio.playback_ack);
        }
        ClientControl::DictationHold {
            literal,
            focus,
            source,
            ..
        } => {
            assert!(literal && focus.is_none() && source.is_none());
        }
        ClientControl::PeerMessageSend(send) => {
            assert!(peer_client_id_ok(&send.client_id) && send.body.valid());
        }
        _ => {}
    }
}

#[rstest]
#[case::hello(json!({"type": "hello", "protocol_version": PROTOCOL_VERSION, "binary_audio": true}))]
#[case::capabilities_accepted(json!({"type": "capabilities_accepted", "owner": {"owner_id": "owner-1", "resume_token": synthetic_token("acc", 0x4d), "lease_generation": 1}, "input_sample_rate_hz": 16000, "input_channels": 1, "binary_audio": true}))]
#[case::session_started(json!({"type": "session_started", "interaction_mode": minimal_mode_receipt(), "session_id": "sess-1", "continuity_id": "cont-1", "model": null}))]
#[case::session_ended(json!({"type": "session_ended"}))]
#[case::session_lifecycle(json!({"type": "session_lifecycle", "stage": "starting"}))]
#[case::readiness(json!({"type": "readiness", "owner": "stt", "state": "ready", "generation": 1}))]
#[case::stt_error(json!({"type": "stt_error", "reason": "transport_closed", "recoverable": true}))]
#[case::stt_recovered(json!({"type": "stt_recovered"}))]
#[case::stt_loading(json!({"type": "stt_loading"}))]
#[case::stt_ready(json!({"type": "stt_ready"}))]
#[case::satellite_state(json!({"type": "satellite_state"}))]
#[case::presence(json!({"type": "presence", "bound": true, "phase": "idle", "radio_mode": "off", "idle_s": 0, "anchor": null, "last_activity_at_ms": 1_760_000_000_000_u64, "turn_id": null, "source": "none", "reason": "bound", "seq": 1}))]
#[case::state(json!({"type": "state", "presence": null, "chips": [], "mood_current": null, "features": [], "seq": 1, "at_ms": 1_760_000_000_000_u64}))]
#[case::chip(json!({"type": "chip", "id": 1, "kind": "radio", "text_key": "roger", "tone": "ok", "turn_id": null, "ttl_ms": 3000, "seq": 2, "at_ms": 1_760_000_000_000_u64}))]
#[case::signed_approval(json!({"type": "signed_approval", "id": "appr-1", "words": "amber fox", "state": "pending", "deadline_ms": 1_760_000_060_000_u64}))]
#[case::invocation_feedback(json!({"type": "invocation_feedback", "kind": "armed"}))]
#[case::user_transcript(json!({"type": "user_transcript", "session_id": "sess-1", "text": "check status", "final": true, "confidence": 0.98}))]
#[case::error(json!({"type": "error", "code": "bad_request", "message": "invalid"}))]
#[case::avatar_action(json!({"type": "avatar_action", "action": {"verb": "focus"}}))]
#[case::reading_progress(json!({"type": "reading_progress", "entry_id": "entry-1", "state": "reading", "cursor": 0, "segments": 4, "words_total": 120, "words_remaining": 120, "position": "start"}))]
#[case::dictation_partial(json!({"type": "dictation_partial", "request_id": "d-1", "text": "hello"}))]
#[case::dictation_text(json!({"type": "dictation_text", "request_id": "d-1", "text": "hello world", "literal": true, "source": "hold"}))]
#[case::dictation_tidy(json!({"type": "dictation_tidy", "request_id": "d-1", "text": "hello", "guard": {"kept_word_ratio": 1.0, "deletions_only": true, "passed": true, "reason": null}}))]
#[case::playback_pause(json!({"type": "playback_pause", "state": "paused", "reason": "dictation_hold"}))]
#[case::tool_receipt(json!({"type": "tool_receipt", "request_id": "r-1", "tool": "pi_clock", "ok": true, "ms": 12}))]
#[case::peer_message(json!({"type": "peer_message", "message_id": "pm-1", "from": "kitchen", "body": {"kind": "text", "text": "Dinner is ready"}, "sent_at_ms": 1_760_000_000_000_u64, "expires_in_ms": 60_000}))]
#[case::peer_receipt(json!({"type": "peer_message_receipt", "client_id": "msg-1", "to": "kitchen", "state": "queued", "at_ms": 1_760_000_000_000_u64}))]
fn protocol5_legacy_server_event_backcompat(#[case] payload: Value) {
    let parsed = assert_wire_roundtrip::<ServerEvent>(&payload);
    match parsed {
        ServerEvent::Hello {
            features,
            gateway_version,
            min_client,
            extension_contracts,
            ..
        } => {
            assert!(
                features.is_empty()
                    && gateway_version.is_none()
                    && min_client.is_none()
                    && extension_contracts.is_none()
            );
        }
        ServerEvent::DictationText { stream, submit, .. } => {
            assert!(stream.is_none() && !submit);
        }
        ServerEvent::PeerMessage(msg) => assert!(msg.body.valid()),
        _ => {}
    }
}

#[rstest]
#[case::get_snapshot(json!({"type": "get_snapshot"}))]
#[case::get_health(json!({"type": "get_health"}))]
#[case::get_performance(json!({"type": "get_performance"}))]
#[case::set_presence_room(json!({"type": "set_presence_room", "room": "office"}))]
#[case::home_act(json!({"type": "home_act", "subject": "office/light", "verb": "on", "value": null}))]
#[case::get_calendar(json!({"type": "get_calendar"}))]
#[case::write_selection(json!({"type": "write_selection", "text": "hello"}))]
#[case::get_camera_frames(json!({"type": "get_camera_frames"}))]
#[case::get_camera_frame_bytes(json!({"type": "get_camera_frame_bytes", "file": "front.jpg"}))]
#[case::camera_ptz(json!({"type": "camera_ptz", "subject": "front", "op": "recenter"}))]
#[case::get_memo_target(json!({"type": "get_memo_target"}))]
#[case::start_background_work(json!({"type": "start_background_work", "target": {"owner_id": "owner-1", "lease_generation": 1, "continuity_id": "cont-1", "continuity_binding": "bind-1"}, "source": "voice_memo", "question": "remind me tomorrow"}))]
#[case::mark_agent_presence_seen(json!({"type": "mark_agent_presence_seen"}))]
#[case::stt_fault_inject(json!({"type": "stt_fault_inject"}))]
#[case::get_pipelines(json!({"type": "get_pipelines"}))]
#[case::get_vulpine_report(json!({"type": "get_vulpine_report", "topic": "health"}))]
#[case::get_vulpine_report_cost(json!({"type": "get_vulpine_report", "topic": "cost", "window_hours": 48}))]
#[case::get_vulpine_report_models(json!({"type": "get_vulpine_report", "topic": "models"}))]
#[case::get_vulpine_report_session(json!({"type": "get_vulpine_report", "topic": "session"}))]
#[case::install_herdr_core(json!({"type": "install_herdr_core", "host": "studio-mini"}))]
#[case::peer_messages_list(json!({"type": "peer_messages", "op": {"op": "list"}}))]
#[case::get_packs(json!({"type": "get_packs"}))]
#[case::get_pack_receipts(json!({"type": "get_pack_receipts", "limit": 10}))]
#[case::request_attention(json!({"type": "request_attention", "reason": "decision"}))]
fn protocol6_legacy_admin_request_backcompat(#[case] payload: Value) {
    let parsed = assert_wire_roundtrip::<AdminRequest>(&payload);
    match parsed {
        AdminRequest::GetCalendar { days } => assert_eq!(days, 0),
        AdminRequest::WriteSelection {
            require_selection, ..
        } => assert!(!require_selection),
        AdminRequest::GetCameraFrames {
            force,
            subject,
            wait_ms,
            ..
        } => assert!(!force && subject.is_none() && wait_ms.is_none()),
        AdminRequest::GetPipelines { include_closed } => assert!(!include_closed),
        _ => {}
    }
}

#[rstest]
#[case::snapshot(json!({"type": "snapshot", "snapshot": {"protocol_version": ADMIN_PROTOCOL_VERSION, "revision": "r1", "fields": []}}))]
#[case::health(json!({"type": "health", "health": {"protocol_version": ADMIN_PROTOCOL_VERSION, "observation_generation": "1", "observed_at_ms": "1760000000000", "components": [], "edges": []}}))]
#[case::performance(json!({"type": "performance", "performance": {"protocol_version": ADMIN_PROTOCOL_VERSION, "observation_generation": "1", "observed_at_ms": "1760000000000", "metrics": [], "accepted_turn_count": "10", "incomplete_turn_count": "0", "rejected_turn_count": "1", "brain_usage": null}}))]
#[case::notify_mute(json!({"type": "notify_mute", "muted": false}))]
#[case::frontend_control_ack(json!({"type": "frontend_control_ack", "accepted": true, "action": "roll_notice", "reason": null}))]
#[case::memo_target(json!({"type": "memo_target", "target": {"owner_id": "owner-1", "lease_generation": 2, "continuity_id": "cont-1", "continuity_binding": "bind-1"}}))]
#[case::background_work_queued(json!({"type": "background_work_queued", "request_id": "bg-1", "duplicate": false, "queued": 1}))]
#[case::error(json!({"type": "error", "protocol_version": ADMIN_PROTOCOL_VERSION, "request_id": null, "code": "busy", "message": "try again"}))]
#[case::peer_messages_book(json!({"type": "peer_messages", "book": {"protocol_version": ADMIN_PROTOCOL_VERSION, "observed_at_ms": "1760000000000", "outcome": "listed", "kept": true, "bindings": [{"label": "kitchen", "device": "a1b2c3d4", "seated": true, "queued": 0}], "grants": [{"a": "kitchen", "b": "gateway"}], "seats": [{"device": "a1b2c3d4"}]}}))]
fn protocol6_legacy_admin_response_backcompat(#[case] payload: Value) {
    let parsed = assert_wire_roundtrip::<AdminResponse>(&payload);
    if let AdminResponse::Performance { performance } = parsed {
        assert!(
            performance.glyph_footprint.is_none()
                && performance.turn_budget.is_none()
                && performance.utterances.is_none()
                && performance.turn_stages.is_none()
                && performance.turn_hours.is_none()
        );
    } else if let AdminResponse::PeerMessages { book } = parsed {
        assert!(validate_peer_book(&book).is_ok());
        assert!(book.reason.is_none() && book.message_id.is_none() && book.inbox.is_empty());
    }
}

#[rstest]
#[case::list(json!({"op": "list"}))]
#[case::bind_minimal(json!({"op": "bind", "label": "kitchen"}))]
#[case::bind_with_device(json!({"op": "bind", "label": "kitchen", "device": "a1b2c3d4"}))]
#[case::unbind(json!({"op": "unbind", "label": "kitchen"}))]
#[case::grant(json!({"op": "grant", "a": "kitchen", "b": "office"}))]
#[case::revoke(json!({"op": "revoke", "a": "kitchen", "b": "office"}))]
#[case::send_text(json!({"op": "send", "to": "kitchen", "text": "Ready now"}))]
#[case::send_voice(json!({"op": "send", "to": "kitchen", "voice": {"audio_b64": synthetic_pcm_b64(24_000, 100), "sample_rate_hz": 24_000, "duration_ms": 100}}))]
#[case::inbox(json!({"op": "inbox"}))]
fn admin_peer_messages_op_backcompat_and_validation(#[case] payload: Value) {
    let op = assert_wire_roundtrip::<AdminPeerMessagesOp>(&payload);
    assert!(validate_peer_messages_op(&op).is_ok());
}

#[test]
fn peer_message_body_card_and_decision_minimal_backcompat() {
    for rate in PEER_VOICE_RATES {
        let voice = assert_wire_roundtrip::<PeerMessageBody>(&json!({
            "kind": "voice_note",
            "audio_b64": synthetic_pcm_b64(rate, 200),
            "sample_rate_hz": rate,
            "duration_ms": 200
        }));
        assert!(voice.valid(), "rate {rate} voice note valid");
        assert!(!format!("{voice:?}").contains("AAAA"));
    }

    let text_body = assert_wire_roundtrip::<PeerMessageBody>(&json!({
        "kind": "text",
        "text": "private line\nsecond line"
    }));
    assert!(text_body.valid() && !format!("{text_body:?}").contains("private line"));

    let card = assert_wire_roundtrip::<CardSpec>(&minimal_card_json());
    assert!(
        card.subtitle.is_none()
            && card.flag.is_none()
            && card.headline.is_none()
            && card.note.is_none()
    );
    assert!(validate_card_at(&card).is_ok());

    let req = assert_wire_roundtrip::<DecisionRequest>(&json!({
        "model": "command-kit-v1",
        "state": "turn off office lamp",
        "questions": {"is_command": {"type": "noul"}}
    }));
    let ans = assert_wire_roundtrip::<DecisionAnswer>(&json!({
        "model": "command-kit-v1",
        "answers": {"is_command": {"type": "noul", "noul": 0.94}}
    }));
    assert!(ans.check_reply(&req, 0.02).is_ok());
}

#[test]
fn golden_inline_snapshots_pin_minimal_protocol5_shapes() {
    let client_hello: ClientControl =
        serde_json::from_value(minimal_client_hello_json(json!({"mode": "fresh"}))).unwrap();
    insta::assert_json_snapshot!(client_hello, @r#"
    {
      "type": "hello",
      "owner": {
        "mode": "fresh"
      },
      "client": "legacy-proto5-client",
      "capabilities": {
        "protocol_version": 5,
        "audio": {
          "input_pcm": true,
          "output_pcm": true,
          "sample_rates_hz": [
            16000
          ],
          "reference_channel": false,
          "playback_ack": false
        },
        "tools": [],
        "avatar_actions": [],
        "confirmation_actions": [],
        "kind": "overlay",
        "role": "full",
        "features": []
      },
      "debug_traces": null
    }
    "#);

    let server_hello: ServerEvent = serde_json::from_value(json!({
        "type": "hello", "protocol_version": 5, "binary_audio": true
    }))
    .unwrap();
    insta::assert_json_snapshot!(server_hello, @r#"
    {
      "type": "hello",
      "protocol_version": 5,
      "binary_audio": true,
      "features": []
    }
    "#);

    let card: CardSpec = serde_json::from_value(minimal_card_json()).unwrap();
    insta::assert_json_snapshot!(card, @r#"
    {
      "title": "System Status",
      "summary": "All systems nominal in the office.",
      "blocks": [
        {
          "type": "text.v1",
          "text": "Gateway latency is steady."
        }
      ]
    }
    "#);
}

// ---------------------------------------------------------------------------
// 2. Unknown-Field Forward-Compatibility & Strict-Boundary Enforcement
// ---------------------------------------------------------------------------

#[test]
fn forward_compat_lenient_envelopes_ignore_unknown_future_fields() {
    let mut hello = minimal_client_hello_json(json!({"mode": "fresh"}));
    hello["future_envelope_ext"] = json!({"v": 6, "flags": [true, false]});
    hello["capabilities"]["future_cap_flag"] = json!(true);
    hello["capabilities"]["audio"]["future_format"] = json!("opus-v2");
    let parsed_hello: ClientControl = serde_json::from_value(hello).expect("lenient hello");
    let serialized = serde_json::to_value(&parsed_hello).unwrap();
    assert!(serialized.get("future_envelope_ext").is_none());
    assert!(serialized["capabilities"].get("future_cap_flag").is_none());
    assert!(serialized["capabilities"]["audio"]
        .get("future_format")
        .is_none());

    let server_hello: ServerEvent = serde_json::from_value(json!({
        "type": "hello", "protocol_version": PROTOCOL_VERSION, "binary_audio": true,
        "future_server_cap": ["a", "b"]
    }))
    .expect("lenient server hello");
    assert!(serde_json::to_value(&server_hello)
        .unwrap()
        .get("future_server_cap")
        .is_none());

    let admin_req: AdminRequest = serde_json::from_value(json!({
        "type": "get_camera_frames", "future_filter": "hd"
    }))
    .expect("lenient admin request");
    assert!(serde_json::to_value(&admin_req)
        .unwrap()
        .get("future_filter")
        .is_none());

    let peer_op: AdminPeerMessagesOp = serde_json::from_value(json!({
        "op": "bind", "label": "kitchen", "future_hint": 99
    }))
    .expect("lenient peer op");
    assert!(serde_json::to_value(&peer_op)
        .unwrap()
        .get("future_hint")
        .is_none());

    let peer_body: PeerMessageBody = serde_json::from_value(json!({
        "kind": "text", "text": "hello", "future_priority": "low"
    }))
    .expect("lenient peer body");
    assert!(peer_body.valid());

    let future_sev: AdminHealthSeverity =
        serde_json::from_value(json!("future_severity_v9")).expect("serde(other) forward compat");
    assert_eq!(future_sev, AdminHealthSeverity::Unknown);
}

#[rstest]
#[case::owner_fresh("owner_fresh", json!({"mode": "fresh", "extra": 1}))]
#[case::owner_resume("owner_resume", json!({"mode": "resume", "owner_id": "o1", "resume_token": synthetic_token("str", 0x11), "extra": true}))]
#[case::owner_receipt("owner_receipt", json!({"owner_id": "o1", "resume_token": synthetic_token("rcp", 0x22), "lease_generation": 1, "extra": "x"}))]
#[case::adapter_target("adapter_target", json!({"owner_id": "o1", "lease_generation": 1, "continuity_id": "c1", "continuity_binding": "b1", "extra": 0}))]
#[case::card_spec("card_spec", json!({"title": "Status", "summary": "All good", "blocks": [{"type": "text.v1", "text": "ok"}], "extra": true}))]
#[case::text_block("text_block", json!({"text": "ok", "extra": 1}))]
#[case::panel_flag("panel_flag", json!({"text": "OK", "state": "ok", "extra": 1}))]
#[case::panel_headline("panel_headline", json!({"value": 42, "extra": 1}))]
#[case::chart_spec("chart_spec", json!({"series": [], "extra": 1}))]
#[case::table_spec("table_spec", json!({"columns": ["A"], "rows": [["1"]], "extra": 1}))]
#[case::heatmap_spec("heatmap_spec", json!({"x_labels": ["a"], "y_labels": ["b"], "cells": [[1.0]], "extra": 1}))]
fn strict_deny_unknown_fields_contracts_reject_extra_members(
    #[case] target: &str,
    #[case] payload: Value,
) {
    let rejected = match target {
        "owner_fresh" | "owner_resume" => {
            serde_json::from_value::<ClientOwnerHello>(payload).is_err()
        }
        "owner_receipt" => serde_json::from_value::<ClientOwnerReceipt>(payload).is_err(),
        "adapter_target" => serde_json::from_value::<AdapterWorkTarget>(payload).is_err(),
        "card_spec" => serde_json::from_value::<CardSpec>(payload).is_err(),
        "text_block" => serde_json::from_value::<TextBlock>(payload).is_err(),
        "panel_flag" => serde_json::from_value::<PanelFlag>(payload).is_err(),
        "panel_headline" => serde_json::from_value::<PanelHeadline>(payload).is_err(),
        "chart_spec" => serde_json::from_value::<ChartSpec>(payload).is_err(),
        "table_spec" => serde_json::from_value::<TableSpec>(payload).is_err(),
        "heatmap_spec" => serde_json::from_value::<HeatmapSpec>(payload).is_err(),
        other => panic!("unexpected target {other}"),
    };
    assert!(rejected, "{target} must strictly reject unknown fields");
}

#[rstest]
#[case::client_unknown_type("client", json!({"type": "totally_unknown_frame"}))]
#[case::client_negative_proto_ver("client", minimal_client_hello_json(json!({"mode": "fresh"})))]
#[case::client_negative_next_seq("client", json!({"type": "resume_playback", "turn_id": "t1", "next_seq": -1}))]
#[case::client_overflow_u32("client", json!({"type": "footprint_report", "main_mb_tenths": 4_294_967_296_u64, "total_mb_tenths": 100}))]
#[case::client_bad_ack_state("client", json!({"type": "peer_message_ack", "message_id": "pm-1", "state": "ignored"}))]
#[case::server_unknown_type("server", json!({"type": "not_a_server_event"}))]
#[case::server_overflow_u16("server", json!({"type": "capabilities_accepted", "owner": {"owner_id": "o", "resume_token": synthetic_token("t", 0x55), "lease_generation": 1}, "input_sample_rate_hz": 16000, "input_channels": 70000, "binary_audio": true}))]
#[case::admin_req_unknown("admin_req", json!({"type": "drop_database"}))]
#[case::admin_req_negative_limit("admin_req", json!({"type": "get_pack_receipts", "limit": -5}))]
#[case::admin_res_unknown("admin_res", json!({"type": "unknown_response"}))]
#[case::peer_op_unknown("peer_op", json!({"op": "delete_all"}))]
#[case::peer_body_unknown_kind("peer_body", json!({"kind": "video_note", "bytes": "AAAA"}))]
fn strict_boundary_rejects_invalid_enums_and_numeric_bounds(
    #[case] kind: &str,
    #[case] mut payload: Value,
) {
    if kind == "client" && payload["type"] == "hello" {
        payload["capabilities"]["protocol_version"] = json!(-5);
    }
    let is_err = match kind {
        "client" => serde_json::from_value::<ClientControl>(payload).is_err(),
        "server" => serde_json::from_value::<ServerEvent>(payload).is_err(),
        "admin_req" => serde_json::from_value::<AdminRequest>(payload).is_err(),
        "admin_res" => serde_json::from_value::<AdminResponse>(payload).is_err(),
        "peer_op" => serde_json::from_value::<AdminPeerMessagesOp>(payload).is_err(),
        "peer_body" => serde_json::from_value::<PeerMessageBody>(payload).is_err(),
        other => panic!("unexpected kind {other}"),
    };
    assert!(is_err, "{kind} must reject invalid enum or numeric bound");
}

#[rstest]
#[case::empty(json!(""))]
#[case::leading_zero(json!("01"))]
#[case::double_zero(json!("00"))]
#[case::negative(json!("-1"))]
#[case::plus_sign(json!("+1"))]
#[case::whitespace(json!(" 42"))]
#[case::hex(json!("0x10"))]
#[case::u64_overflow(json!("18446744073709551616"))]
#[case::raw_number(json!(42))]
fn admin_decimal_u64_rejects_non_canonical_inputs(#[case] raw: Value) {
    assert!(serde_json::from_value::<AdminDecimalU64>(raw).is_err());
    // Also confirm raw JSON u64 overflow fails on ResumePlayback::next_seq.
    let u64_overflow =
        r#"{"type":"resume_playback","turn_id":"t1","next_seq":18446744073709551616}"#;
    assert!(serde_json::from_str::<ClientControl>(u64_overflow).is_err());
}

#[test]
fn validators_reject_hostile_strings_and_invalid_peer_or_card_bodies() {
    for bad_text in [
        String::new(),
        "   \n  ".into(),
        "a".repeat(PEER_TEXT_MAX_CHARS + 1),
        "hello\0world".into(),
        "hello\x07world".into(),
        "hello\x1bworld".into(),
        "hello\rworld".into(),
    ] {
        assert!(!PeerMessageBody::Text { text: bad_text }.valid());
    }

    let valid_b64 = synthetic_pcm_b64(16_000, 100);
    for voice in [
        PeerMessageBody::VoiceNote {
            audio_b64: valid_b64.clone(),
            sample_rate_hz: 44_100,
            duration_ms: 100,
        },
        PeerMessageBody::VoiceNote {
            audio_b64: valid_b64.clone(),
            sample_rate_hz: 16_000,
            duration_ms: 0,
        },
        PeerMessageBody::VoiceNote {
            audio_b64: valid_b64.clone(),
            sample_rate_hz: 16_000,
            duration_ms: PEER_VOICE_MAX_MS + 1,
        },
        PeerMessageBody::VoiceNote {
            audio_b64: "not-valid-b64!".into(),
            sample_rate_hz: 16_000,
            duration_ms: 100,
        },
        PeerMessageBody::VoiceNote {
            audio_b64: "AAA=".into(),
            sample_rate_hz: 16_000,
            duration_ms: 500,
        },
        PeerMessageBody::VoiceNote {
            audio_b64: "AA==".into(),
            sample_rate_hz: 16_000,
            duration_ms: 1,
        },
    ] {
        assert!(!voice.valid(), "must reject invalid voice: {voice:?}");
    }

    assert!(peer_client_id_ok(&"a".repeat(PEER_CLIENT_ID_MAX)));
    for bad_id in [
        "",
        &"a".repeat(PEER_CLIENT_ID_MAX + 1),
        "bad/id",
        "bad\u{202E}id",
    ] {
        assert!(!peer_client_id_ok(bad_id));
    }

    for op in [
        AdminPeerMessagesOp::Send {
            to: "kitchen".into(),
            text: None,
            voice: None,
        },
        AdminPeerMessagesOp::Send {
            to: "kitchen".into(),
            text: Some("hi".into()),
            voice: Some(AdminPeerVoice {
                audio_b64: valid_b64,
                sample_rate_hz: 16_000,
                duration_ms: 100,
            }),
        },
        AdminPeerMessagesOp::Bind {
            label: "../escape".into(),
            device: None,
        },
        AdminPeerMessagesOp::Bind {
            label: "kitchen".into(),
            device: Some("ZZZZZZZZ".into()),
        },
        AdminPeerMessagesOp::Grant {
            a: "kitchen".into(),
            b: "bad\u{202E}label".into(),
        },
    ] {
        assert!(validate_peer_messages_op(&op).is_err());
    }

    let mut book: AdminPeerBook = serde_json::from_value(json!({
        "protocol_version": ADMIN_PROTOCOL_VERSION, "observed_at_ms": "1",
        "outcome": "listed", "kept": true, "bindings": [], "grants": [], "seats": []
    }))
    .unwrap();
    assert!(validate_peer_book(&book).is_ok());
    book.outcome = "forged".into();
    assert!(validate_peer_book(&book).is_err());
    book.outcome = "listed".into();
    book.observed_at_ms = AdminDecimalU64::from(0);
    assert!(validate_peer_book(&book).is_err());

    for hostile in [
        "ok\u{202E}spoof",
        "ok\u{2066}isolate",
        "ok\x00nul",
        "<b>markup</b>",
        &"x".repeat(200),
    ] {
        let card = CardSpec {
            title: hostile.into(),
            subtitle: None,
            summary: "Plain summary.".into(),
            flag: None,
            headline: None,
            blocks: vec![PanelBlock::Text(TextBlock {
                text: "Safe body.".into(),
            })],
            note: None,
        };
        assert!(validate_card_at(&card).is_err());
    }

    let ok_card: CardSpec = serde_json::from_value(minimal_card_json()).unwrap();
    assert!(validate_render(
        "render-ok_1.0",
        RenderComponentKind::Card,
        &RenderData::Card(ok_card.clone()),
        Some(10_000)
    )
    .is_ok());
    assert!(validate_render(
        "../bad",
        RenderComponentKind::Card,
        &RenderData::Card(ok_card.clone()),
        Some(10_000)
    )
    .is_err());
    assert!(validate_render(
        "render-ok",
        RenderComponentKind::Card,
        &RenderData::Card(ok_card),
        Some(100)
    )
    .is_err());
}

// ---------------------------------------------------------------------------
// 3. Canonical Wire Digest & Seeded SplitMix64 (256+ Iterations) Fuzz Suite
// ---------------------------------------------------------------------------

#[test]
fn canonical_wire_digest_is_invariant_to_json_key_order_and_sensitive_to_mutations() {
    let mut map_a = Map::new();
    map_a.insert("type".into(), json!("hello"));
    map_a.insert("protocol_version".into(), json!(PROTOCOL_VERSION));
    map_a.insert("binary_audio".into(), json!(true));
    map_a.insert("features".into(), json!(["chips", "presence"]));

    let mut map_b = Map::new();
    map_b.insert("features".into(), json!(["chips", "presence"]));
    map_b.insert("binary_audio".into(), json!(true));
    map_b.insert("protocol_version".into(), json!(PROTOCOL_VERSION));
    map_b.insert("type".into(), json!("hello"));

    let val_a = Value::Object(map_a);
    let val_b = Value::Object(map_b);
    assert_eq!(canonical_json(&val_a), canonical_json(&val_b));
    assert_eq!(canonical_sha256(&val_a), canonical_sha256(&val_b));

    let mut map_c = val_b.as_object().unwrap().clone();
    map_c.insert("binary_audio".into(), json!(false));
    assert_ne!(
        canonical_sha256(&val_a),
        canonical_sha256(&Value::Object(map_c))
    );
}

#[test]
fn seeded_splitmix64_valid_wire_fuzz_round_trip_512_iterations() {
    let mut rng = SplitMix64::new(0xfd04_c449_681f_77bb);
    let ack_states = ["delivered", "read", "heard"];
    let phases = ["idle", "listening", "armed", "thinking", "speaking"];

    for iter in 0..512_usize {
        let client_raw = match iter % 4 {
            0 => {
                let owner = if rng.next_bool() {
                    json!({"mode": "fresh"})
                } else {
                    json!({"mode": "resume", "owner_id": rng.ident(4, 14), "resume_token": synthetic_token("fz", (iter & 0xff) as u8)})
                };
                let mut hello = minimal_client_hello_json(owner);
                hello["client"] = json!(rng.ident(5, 16));
                if rng.next_bool() {
                    hello["capabilities"]["room"] = json!(rng.ident(3, 12));
                }
                hello
            }
            1 => {
                let mut utt = json!({"type": "text_utterance", "text": rng.plain_text(1, 8)});
                if rng.next_bool() {
                    utt["utterance_id"] = json!(format!("u-{iter}-{}", rng.next_u64() & 0xffff));
                }
                utt
            }
            2 => {
                let body = if rng.next_bool() {
                    json!({"kind": "text", "text": rng.plain_text(1, 10)})
                } else {
                    let rate = *rng.pick(&PEER_VOICE_RATES);
                    let dur_ms = 50 + (rng.usize_below(20) as u32) * 50;
                    json!({"kind": "voice_note", "audio_b64": synthetic_pcm_b64(rate, dur_ms), "sample_rate_hz": rate, "duration_ms": dur_ms})
                };
                json!({"type": "peer_message_send", "client_id": format!("c-{iter}-{}", rng.next_u64() & 0xffff), "to": rng.ident(3, 10), "body": body})
            }
            _ => {
                json!({"type": "peer_message_ack", "message_id": format!("pm-{iter}"), "state": *rng.pick(&ack_states)})
            }
        };
        if let ClientControl::PeerMessageSend(send) =
            assert_wire_roundtrip::<ClientControl>(&client_raw)
        {
            assert!(peer_client_id_ok(&send.client_id) && send.body.valid());
        }

        let server_raw = match iter % 3 {
            0 => {
                json!({"type": "hello", "protocol_version": PROTOCOL_VERSION, "binary_audio": rng.next_bool(), "features": if rng.next_bool() { json!(["chips", "presence"]) } else { json!([]) }})
            }
            1 => {
                json!({"type": "presence", "bound": rng.next_bool(), "phase": *rng.pick(&phases), "radio_mode": "off", "idle_s": rng.next_u64() % 3600, "anchor": null, "last_activity_at_ms": 1_760_000_000_000_u64 + (iter as u64), "turn_id": null, "source": "operator", "reason": rng.ident(3, 10), "seq": (iter as u64) + 1})
            }
            _ => {
                json!({"type": "peer_message_receipt", "client_id": format!("c-{iter}"), "to": rng.ident(3, 10), "state": "queued", "at_ms": 1_760_000_000_000_u64 + (iter as u64)})
            }
        };
        let _ = assert_wire_roundtrip::<ServerEvent>(&server_raw);

        let label_a = rng.ident(3, 10);
        let label_b = rng.ident(3, 10);
        let op_raw = match iter % 4 {
            0 => json!({"op": "bind", "label": label_a}),
            1 => json!({"op": "grant", "a": label_a, "b": label_b}),
            2 => json!({"op": "send", "to": label_a, "text": rng.plain_text(1, 6)}),
            _ => {
                let rate = *rng.pick(&PEER_VOICE_RATES);
                let dur_ms = 100 + (rng.usize_below(8) as u32) * 50;
                json!({"op": "send", "to": label_a, "voice": {"audio_b64": synthetic_pcm_b64(rate, dur_ms), "sample_rate_hz": rate, "duration_ms": dur_ms}})
            }
        };
        let op = assert_wire_roundtrip::<AdminPeerMessagesOp>(&op_raw);
        assert!(validate_peer_messages_op(&op).is_ok());
        let _ =
            assert_wire_roundtrip::<AdminRequest>(&json!({"type": "peer_messages", "op": op_raw}));

        let dec_val = rng.next_u64();
        assert_eq!(
            assert_wire_roundtrip::<AdminDecimalU64>(&json!(dec_val.to_string())).get(),
            dec_val
        );

        let card = assert_wire_roundtrip::<CardSpec>(&json!({
            "title": rng.plain_text(1, 4),
            "summary": rng.plain_text(2, 8),
            "blocks": [{"type": "text.v1", "text": rng.plain_text(2, 10)}]
        }));
        assert!(validate_card_at(&card).is_ok());
        assert!(validate_render(
            &format!("r-{iter}"),
            RenderComponentKind::Card,
            &RenderData::Card(card),
            Some(5_000 + (rng.usize_below(100) as u32) * 1_000)
        )
        .is_ok());

        let _ = assert_wire_roundtrip::<FrontendCapabilities>(&json!({
            "protocol_version": PROTOCOL_VERSION, "audio": null, "tools": [], "avatar_actions": [],
            "features": if rng.next_bool() { json!(["peer_messages"]) } else { json!([]) }
        }));

        let p = ((rng.next_u64() % 10_000) as f64) / 10_000.0;
        let mut probs = BTreeMap::new();
        probs.insert("yes".to_string(), p);
        probs.insert("no".to_string(), 1.0 - p);
        let req = assert_wire_roundtrip::<DecisionRequest>(&json!({
            "model": "command-kit-v1",
            "state": rng.plain_text(2, 6),
            "questions": {"intent": {"type": "choice", "criteria": {"yes": "y", "no": "n"}}}
        }));
        let ans = assert_wire_roundtrip::<DecisionAnswer>(&json!({
            "model": "command-kit-v1",
            "answers": {"intent": {"type": "choice", "choice": if p >= 0.5 { "yes" } else { "no" }, "probabilities": probs}}
        }));
        assert!(ans.check_reply(&req, 0.02).is_ok());
    }
}

#[test]
fn seeded_splitmix64_hostile_wire_fuzz_rejects_every_malformed_case_384_iterations() {
    let mut rng = SplitMix64::new(0xbad0_feed_c449_1f77);
    let bidi_chars = [
        '\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}', '\u{202E}', '\u{2066}', '\u{2067}',
        '\u{2068}', '\u{2069}',
    ];
    let ctrl_chars = ['\0', '\x01', '\x07', '\x08', '\x0c', '\r', '\x1b', '\x7f'];

    for iter in 0..384_usize {
        let poison_ctrl = *rng.pick(&ctrl_chars);
        let poison_bidi = *rng.pick(&bidi_chars);
        let base = rng.plain_text(1, 4);

        let bad_text = if rng.next_bool() {
            PeerMessageBody::Text {
                text: format!("{base}{poison_ctrl}tail"),
            }
        } else {
            PeerMessageBody::Text {
                text: "z".repeat(PEER_TEXT_MAX_CHARS + 1 + rng.usize_below(32)),
            }
        };
        assert!(!bad_text.valid(), "iter {iter}: hostile text must fail");

        let bad_voice = match iter % 3 {
            0 => PeerMessageBody::VoiceNote {
                audio_b64: synthetic_pcm_b64(16_000, 100),
                sample_rate_hz: 8_000 + (rng.usize_below(30) as u32) * 100,
                duration_ms: 100,
            },
            1 => PeerMessageBody::VoiceNote {
                audio_b64: format!("A{}!=", rng.ident(2, 6)),
                sample_rate_hz: *rng.pick(&PEER_VOICE_RATES),
                duration_ms: 100,
            },
            _ => PeerMessageBody::VoiceNote {
                audio_b64: synthetic_pcm_b64(16_000, 100),
                sample_rate_hz: 16_000,
                duration_ms: 500 + (rng.usize_below(5_000) as u32),
            },
        };
        assert!(!bad_voice.valid(), "iter {iter}: hostile voice must fail");

        let hostile_title = match iter % 3 {
            0 => format!("{base}{poison_bidi}x"),
            1 => format!("{base}{poison_ctrl}x"),
            _ => format!("{base}<script>x"),
        };
        let bad_card = CardSpec {
            title: hostile_title,
            subtitle: None,
            summary: "Summary".into(),
            flag: None,
            headline: None,
            blocks: vec![PanelBlock::Text(TextBlock {
                text: "Body".into(),
            })],
            note: None,
        };
        assert!(validate_card_at(&bad_card).is_err());

        let bad_dec = match iter % 4 {
            0 => json!(format!("0{}", 1 + rng.usize_below(9999))),
            1 => json!(format!("-{}", 1 + rng.usize_below(9999))),
            2 => json!(format!("{} ", rng.usize_below(9999))),
            _ => json!(format!("99999999999999999999{}", rng.usize_below(9))),
        };
        assert!(serde_json::from_value::<AdminDecimalU64>(bad_dec).is_err());

        let bad_owner = json!({"mode": "fresh", format!("extra_{iter}"): rng.next_u64()});
        assert!(serde_json::from_value::<ClientOwnerHello>(bad_owner).is_err());

        let bad_frame =
            json!({"type": format!("unknown_variant_{iter}_{}", rng.next_u64() & 0xff)});
        assert!(serde_json::from_value::<ClientControl>(bad_frame.clone()).is_err());
        assert!(serde_json::from_value::<ServerEvent>(bad_frame).is_err());
    }
}
