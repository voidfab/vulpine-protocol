use admin_markers::bounds::hardpoints::hardpoint_wire_name_ok;
use admin_markers::bounds::sanitize::speech_text_exportable;
use admin_markers::bounds::validate_admin_response;
use admin_markers::client::{request_admin, request_admin_tolerant};
use admin_markers::log_scrub::{scrub_log_line, REDACTED};
use admin_markers::markers::MAX_ADMIN_RESPONSE_BYTES;
use admin_markers::sensitive::{sensitive_admin_text, sensitive_plain_admin_text};
use admin_markers::tolerant::decode_admin_response;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::UnixListener;
use vulpine_protocol::{
    AdminHardpoints, AdminOpAnswer, AdminOpOutcome, AdminOpStage, AdminRequest, AdminResponse,
    ADMIN_OP_REASONS, ADMIN_PROTOCOL_VERSION, HARDPOINT_PROVENANCES, HARDPOINT_REASONS,
    HARDPOINT_SOURCES, HARDPOINT_TRANSPORTS,
};

const CASES: usize = 256;
const SLOTS: [&str; 6] = [
    "stt|in-process-parakeet|mynah-nemotron|audio_to_transcript|0",
    "tts|qwen3-worker|wyoming-kokoro|first_text_to_first_audio|0",
    "brain|pi|k-brain|commit_to_first_text|0",
    "decision|configured-cascade|systemone-ane|wake_to_commit|1",
    "wake|configured-detector|invocation-websocket|wake_to_commit|1",
    "vision|vulpine-vision|qwen3.5-0.8b-vision|frame_to_caption|0",
];

fn slot_parts(row: &'static str) -> (&'static str, &'static str, &'static str, &'static str, bool) {
    let p: Vec<&str> = row.split('|').collect();
    (p[0], p[1], p[2], p[3], p[4] == "1")
}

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
    fn range(&mut self, n: usize) -> usize {
        (self.next_u64() as usize) % n
    }
    fn bool(&mut self) -> bool {
        (self.next_u64() & 1) == 1
    }
    fn choose<'a, T>(&mut self, s: &'a [T]) -> &'a T {
        &s[self.range(s.len())]
    }
    fn hex64(&mut self) -> String {
        const H: &[u8] = b"0123456789abcdef";
        (0..64).map(|_| H[self.range(H.len())] as char).collect()
    }
    fn suffix(&mut self) -> String {
        const C: &[u8] = b"abcdefghiklmnopqrs0123456789";
        let n = 4 + self.range(10);
        (0..n).map(|_| C[self.range(C.len())] as char).collect()
    }
}

fn assert_cj43_clean(v: &Value, path: &str) {
    match v {
        Value::String(t) => {
            assert!(
                !sensitive_plain_admin_text(&t.to_ascii_lowercase()),
                "{path}:{t:?}"
            );
            assert!(speech_text_exportable(t), "{path}:{t:?}");
        }
        Value::Array(xs) => xs
            .iter()
            .enumerate()
            .for_each(|(i, x)| assert_cj43_clean(x, &format!("{path}[{i}]"))),
        Value::Object(m) => m.iter().for_each(|(k, x)| {
            assert!(
                !sensitive_plain_admin_text(&k.to_ascii_lowercase()),
                "{path}.{k}"
            );
            assert_cj43_clean(x, &format!("{path}.{k}"));
        }),
        _ => {}
    }
}

fn assert_wire_roundtrip(resp: &AdminResponse, label: &str) {
    validate_admin_response(resp).unwrap();
    assert_cj43_clean(&serde_json::to_value(resp).unwrap(), label);
    let w1 = serde_json::to_vec(resp).unwrap();
    assert!(w1.len() as u64 <= MAX_ADMIN_RESPONSE_BYTES);
    let (dec, notes) = decode_admin_response(&w1).unwrap();
    assert!(notes.is_empty() && &dec == resp && serde_json::to_vec(&dec).unwrap() == w1);
}

fn make_card(r: &mut SplitMix64) -> AdminHardpoints {
    let slots: Vec<Value> = SLOTS
        .iter()
        .map(|&row| {
            let (s, bi, c, leg, _) = slot_parts(row);
            let cand = format!("{c}-{}", r.suffix());
            let (refused, deg) = (r.bool(), r.bool());
            let p50 = r.bool().then(|| 20 + (r.next_u64() % 200) as u32);
            let p90 = p50.map(|v| v + (r.next_u64() % 300) as u32);
            let vc = (s == "tts" && r.bool()).then(|| {
                json!({"verdict":"own_voice","configured":"operator-warm","references":2,"ms":180})
            });
            let bound = (1_792_000_000_000u64 + (r.next_u64() % 10_000)).to_string();
            let imp = json!({
                "id": cand, "provenance": r.choose(&HARDPOINT_PROVENANCES), "transport": r.choose(&HARDPOINT_TRANSPORTS),
                "admission": if refused { "refused" } else { "admitted" }, "reason": refused.then(|| *r.choose(&HARDPOINT_REASONS)),
                "fallback": bi, "budget_p90_ms": 420, "memory_peak_mb": 640, "enabled": !refused
            });
            let bind = json!({
                "loadout": "default", "desired": cand, "source": r.choose(&HARDPOINT_SOURCES),
                "effective": if deg { bi } else { cand.as_str() }, "provenance": if deg { "built_in" } else { "first_party" },
                "state": if deg { "degraded" } else { "live" }, "reason": deg.then(|| *r.choose(&HARDPOINT_REASONS)),
                "qualification": if deg { "failed" } else { "passed" }, "qualification_ms": 15 + (r.next_u64() % 400) as u32,
                "over_budget": false, "bound_at_ms": bound, "voice_check": vc, "voice": (s == "tts").then_some("operator-warm")
            });
            json!({
                "slot": s, "selected": if refused { bi } else { cand.as_str() }, "contract": format!("hardpoint.{s} 1.0"),
                "built_in": bi, "built_ins": [bi], "leg": leg, "budget_p50_ms": 200, "budget_p90_ms": 850,
                "live_p50_ms": p50, "live_p90_ms": p90, "implementations": [imp], "last_bind": bind
            })
        })
        .collect();
    let obs = (1_792_000_000_001u64 + (r.next_u64() % 50_000)).to_string();
    serde_json::from_value(json!({"protocol_version": ADMIN_PROTOCOL_VERSION, "observed_at_ms": obs, "contract": "hardpoint.v1 1.0", "slots": slots})).unwrap()
}

fn make_op(
    slot: &str,
    prior: &str,
    target: &str,
    digest: &str,
    restart: bool,
    outcome: AdminOpOutcome,
    rb: bool,
) -> AdminOpAnswer {
    let verb = if rb { "rollback" } else { "switch" };
    let when = if restart {
        "after the gateway restarts"
    } else {
        "on the next session"
    };
    let mut lines = vec![
        format!("slot: {slot}"),
        format!("model: {prior} \u{2192} {target}"),
        "provider/runtime: first_party / wyoming".into(),
        format!("digest: sha256:{digest}"),
        format!("confirm: {verb} {slot} to {target}"),
        format!("rollback target: {prior}"),
        format!("takes effect: {when}"),
    ];
    if restart {
        lines.push("Applying this slot requires a gateway restart.".into());
    }
    let planned_pid = "op-0123456789abcdef0123456789abcdef";
    let rcpt_text = format!("{slot} \u{2192} {target} \u{b7} {when}");
    let (word, pid, exp, reason, rcpt) = match outcome {
        AdminOpOutcome::Planned => (
            "planned",
            Some(planned_pid),
            Some("1792000060000"),
            None,
            None,
        ),
        AdminOpOutcome::Applied => ("applied", None, None, None, Some(rcpt_text.as_str())),
        AdminOpOutcome::Refused => {
            lines = vec![format!(
                "the {slot} selection was not changed (qualification_failed)"
            )];
            ("refused", None, None, Some("qualification_failed"), None)
        }
    };
    serde_json::from_value(json!({
        "protocol_version": ADMIN_PROTOCOL_VERSION, "command": "hardpoint_set",
        "target": format!("{slot} \u{2192} {target}"), "risk": "r2", "outcome": word,
        "plan_id": pid, "expires_at_ms": exp, "lines": lines,
        "reason": reason, "receipt": rcpt, "ms": 142
    }))
    .unwrap()
}

fn err_resp(id: Option<&str>, code: &str, msg: &str) -> AdminResponse {
    AdminResponse::Error {
        protocol_version: ADMIN_PROTOCOL_VERSION,
        request_id: id.map(str::to_string),
        code: code.into(),
        message: msg.into(),
    }
}

fn bad_op(op: AdminOpAnswer) {
    assert!(validate_admin_response(&AdminResponse::Op { op: Box::new(op) }).is_err());
}

fn bad_hp(hp: AdminHardpoints) {
    assert!(validate_admin_response(&AdminResponse::Hardpoints {
        hardpoints: Box::new(hp)
    })
    .is_err());
}

async fn serve_once(listener: UnixListener, reply: Vec<u8>) -> Vec<u8> {
    let (mut s, _) = listener.accept().await.unwrap();
    let mut req = Vec::new();
    s.read_to_end(&mut req).await.unwrap();
    s.write_all(&reply).await.unwrap();
    req
}

#[tokio::test]
async fn all_six_slots_get_hardpoints_and_ops_roundtrip_unchanged_without_cj43_redaction() {
    let mut r = SplitMix64::new(0x4850_4d31_0000_0001);
    let dir = tempfile::tempdir().unwrap();
    let hp = AdminResponse::Hardpoints {
        hardpoints: Box::new(make_card(&mut r)),
    };
    assert_wire_roundtrip(&hp, "hardpoints");

    let sock = dir.path().join("hp.sock");
    let srv = tokio::spawn(serve_once(
        UnixListener::bind(&sock).unwrap(),
        serde_json::to_vec(&hp).unwrap(),
    ));
    let (got, notes) = request_admin_tolerant(&sock, AdminRequest::GetHardpoints)
        .await
        .unwrap();
    assert!(got == hp && notes.is_empty());
    let req_bytes = srv.await.unwrap();
    assert_eq!(req_bytes.last(), Some(&b'\n'));
    assert_eq!(
        serde_json::from_slice::<AdminRequest>(&req_bytes).unwrap(),
        AdminRequest::GetHardpoints
    );

    let pid_a = "op-0123456789abcdef0123456789abcdef";
    let pid_b = "op-fedcba9876543210fedcba9876543210";
    for (idx, &row) in SLOTS.iter().enumerate() {
        let (slot, bi, cand, _, restart) = slot_parts(row);
        let digest = r.hex64();
        let stages = [
            (AdminOpStage::Plan, AdminOpOutcome::Planned, false, cand, bi),
            (
                AdminOpStage::Apply {
                    plan_id: pid_a.into(),
                },
                AdminOpOutcome::Applied,
                false,
                cand,
                bi,
            ),
            (AdminOpStage::Plan, AdminOpOutcome::Planned, true, bi, cand),
            (
                AdminOpStage::Apply {
                    plan_id: pid_b.into(),
                },
                AdminOpOutcome::Applied,
                true,
                bi,
                cand,
            ),
        ];
        for (step, (stage, out, rb, target, prior)) in stages.into_iter().enumerate() {
            let resp = AdminResponse::Op {
                op: Box::new(make_op(slot, prior, target, &digest, restart, out, rb)),
            };
            assert_wire_roundtrip(&resp, "op");
            let req = AdminRequest::HardpointOp {
                slot: slot.into(),
                implementation: target.into(),
                stage,
            };
            assert_cj43_clean(&serde_json::to_value(&req).unwrap(), "op_req");

            let p = dir.path().join(format!("op-{idx}-{step}.sock"));
            let srv = tokio::spawn(serve_once(
                UnixListener::bind(&p).unwrap(),
                serde_json::to_vec(&resp).unwrap(),
            ));
            assert_eq!(request_admin(&p, req.clone()).await.unwrap(), resp);
            assert_eq!(
                serde_json::from_slice::<AdminRequest>(&srv.await.unwrap()).unwrap(),
                req
            );
        }
    }

    for (code, msg) in [
        ("unknown_slot", "this gateway does not open that slot"),
        (
            "digest_mismatch",
            "model wyoming-kokoro failed digest pin verification",
        ),
        (
            "qualification_failed",
            "the tts selection was not changed (qualification_failed)",
        ),
        (
            "config_writes_off",
            "Admin config writes are off ([admin] config_writes = false)",
        ),
    ] {
        assert_wire_roundtrip(&err_resp(Some("req-hp-01"), code, msg), "error");
    }

    for model in [
        "invocation-websocket-ml2hfi9gh56",
        "mynah-nemotron-fi8cen1rg2",
    ] {
        assert!(!sensitive_admin_text(model), "false redaction on {model}");
        assert!(speech_text_exportable(&format!("switch wake to {model}")));
    }
}

#[test]
fn adversarial_secrets_home_paths_control_chars_and_traversal_rejected_fail_closed() {
    let mut r = SplitMix64::new(0x4850_4d31_0000_0002);
    let home_u = concat!("/", "Users", "/alice/models/qwen.bin");
    let home_l = concat!("/", "home", "/bob/.config/vulpine");
    let home_t = "~/Library/Application Support/vulpine";
    let bearer = concat!("Bear", "er ", "tok", "en_synthetic_9f3a1c77d0b2");
    let api_k = concat!("api", "_key=synthetic_val_884422");
    let b64_p = concat!("cGFzc3dv", "cmQ9aHVudGVyMg==");
    let b64_home = concat!("fi9MaWJy", "YXJ5L25vdGVz");
    let b64_tag = concat!("PC9zY3Jp", "cHQ+");
    let pct_t = concat!("%74%6f", "%6b%65%6e");
    let xss = "&lt;script&gt;alert(1)&lt;/script&gt;";
    let s_gh = concat!("gh", "p_0123456789abcdefghijklmnopqrstuvwxyz");
    let s_sk = concat!("s", "k-ant-api03-abcdefghijklmnopqrstuv");

    for p in [
        home_u, home_l, home_t, bearer, api_k, b64_p, b64_home, b64_tag, pct_t, xss,
    ] {
        assert!(
            sensitive_admin_text(p) && !speech_text_exportable(p),
            "{p:?}"
        );
    }

    let digest = r.hex64();
    let safe_log = format!("hardpoint tts digest=sha256:{digest} sha256={digest} ok");
    assert_eq!(scrub_log_line(&safe_log), safe_log);
    for leaked in [home_u, bearer, s_gh, s_sk] {
        let s = scrub_log_line(&format!("transition failed: {leaked}"));
        assert!(
            !s.contains("alice")
                && !s.contains("synthetic_9f3a")
                && !s.contains(s_gh)
                && !s.contains(s_sk)
        );
        assert!(s.contains(REDACTED) || s.contains("/~/"));
    }

    let base = make_op(
        "tts",
        "qwen3-worker",
        "wyoming-kokoro",
        &digest,
        false,
        AdminOpOutcome::Planned,
        false,
    );
    for bad in [
        home_u,
        home_l,
        home_t,
        bearer,
        api_k,
        b64_p,
        b64_home,
        pct_t,
        xss,
        "a\0b",
        "a\r\nb",
        "a\x1b[31mb",
    ] {
        let (mut o1, mut o2) = (base.clone(), base.clone());
        o1.lines[0] = bad.into();
        o2.target = Some(bad.into());
        bad_op(o1);
        bad_op(o2);
        let mut ap = make_op(
            "tts",
            "qwen3-worker",
            "wyoming-kokoro",
            &digest,
            false,
            AdminOpOutcome::Applied,
            false,
        );
        ap.receipt = Some(bad.into());
        bad_op(ap);
        assert!(validate_admin_response(&err_resp(Some("req-1"), "hp_err", bad)).is_err());
    }

    for t in [
        "stt \u{2192} ../escape",
        "tts \u{2192} ..",
        "brain \u{2192} .hidden",
        "decision \u{2192} foo..bar",
        "wake \u{2192} dir/model",
        "vision \u{2192} dir\\model",
    ] {
        let mut op = base.clone();
        op.target = Some(t.into());
        bad_op(op);
    }

    let mut bad_ver = base;
    bad_ver.protocol_version = ADMIN_PROTOCOL_VERSION + 1;
    bad_op(bad_ver);
    let mut bad_ap = make_op(
        "decision",
        "configured-cascade",
        "systemone-ane",
        &digest,
        true,
        AdminOpOutcome::Applied,
        false,
    );
    bad_ap.plan_id = Some("../bad-plan".into());
    bad_op(bad_ap);

    let card = make_card(&mut r);
    for bad in [
        "..",
        ".",
        ".hidden",
        "foo..bar",
        "../escape",
        "bad\0id",
        concat!("api", "_key_model"),
        concat!("my_sec", "ret_tts"),
        concat!("tok", "en_brain"),
    ] {
        assert!(!hardpoint_wire_name_ok(bad));
        let (mut c1, mut c2) = (card.clone(), card.clone());
        c1.slots[0].implementations[0].id = bad.into();
        c2.slots[0].selected = Some(bad.into());
        bad_hp(c1);
        bad_hp(c2);
    }
    let mut dup = card;
    dup.slots.push(dup.slots[0].clone());
    bad_hp(dup);

    for (id, code) in [
        (None, ""),
        (None, "code\nln"),
        (None, concat!("api", "_key_err")),
        (Some("req\0id"), "bad_request"),
    ] {
        assert!(validate_admin_response(&err_resp(id, code, "clean error")).is_err());
    }
}

#[tokio::test]
async fn oversized_hardpoint_frames_rejected_at_exact_byte_bound_and_tolerant_decode_isolates_row()
{
    let mut r = SplitMix64::new(0x4850_4d31_0000_0003);
    let dir = tempfile::tempdir().unwrap();
    let resp = AdminResponse::Hardpoints {
        hardpoints: Box::new(make_card(&mut r)),
    };
    let wire = serde_json::to_vec(&resp).unwrap();
    assert!((wire.len() as u64) < MAX_ADMIN_RESPONSE_BYTES);

    let mut exact = vec![b' '; MAX_ADMIN_RESPONSE_BYTES as usize - wire.len()];
    exact.extend_from_slice(&wire);
    let s1 = dir.path().join("exact.sock");
    let srv = tokio::spawn(serve_once(UnixListener::bind(&s1).unwrap(), exact.clone()));
    assert_eq!(
        request_admin(&s1, AdminRequest::GetHardpoints)
            .await
            .unwrap(),
        resp
    );
    srv.await.unwrap();

    let mut over = exact;
    over.insert(0, b' ');
    let s2 = dir.path().join("over.sock");
    let srv = tokio::spawn(serve_once(UnixListener::bind(&s2).unwrap(), over));
    assert!(format!(
        "{:#}",
        request_admin(&s2, AdminRequest::GetHardpoints)
            .await
            .unwrap_err()
    )
    .contains("byte bound"));
    srv.await.unwrap();

    let mut raw = serde_json::to_value(&resp).unwrap();
    raw["hardpoints"]["slots"][0]["implementations"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "broken-row", "admission": 999}));
    let (decoded, notes) = decode_admin_response(&serde_json::to_vec(&raw).unwrap()).unwrap();
    validate_admin_response(&decoded).unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(
        (notes[0].kind.as_str(), notes[0].dropped.as_str()),
        ("hardpoints", "row")
    );
    assert!(notes[0].path.starts_with("slots[0].implementations[1]"));
}

#[test]
fn randomized_hardpoint_and_op_wire_roundtrip_determinism_256_cases() {
    let mut r = SplitMix64::new(0x4850_4d31_0000_0004);
    let outs = [
        AdminOpOutcome::Planned,
        AdminOpOutcome::Applied,
        AdminOpOutcome::Refused,
    ];
    for _ in 0..CASES {
        let hp = AdminResponse::Hardpoints {
            hardpoints: Box::new(make_card(&mut r)),
        };
        assert_wire_roundtrip(&hp, "rand_hp");
        let (slot, bi, cand, _, restart) = slot_parts(SLOTS[r.range(SLOTS.len())]);
        let (model, digest, out) = (
            format!("{cand}-{}", r.suffix()),
            r.hex64(),
            *r.choose(&outs),
        );
        let mut op = make_op(slot, bi, &model, &digest, restart, out, r.bool());
        if out == AdminOpOutcome::Refused {
            op.reason = Some((*r.choose(&ADMIN_OP_REASONS)).into());
        }
        assert_wire_roundtrip(&AdminResponse::Op { op: Box::new(op) }, "rand_op");
    }
}
