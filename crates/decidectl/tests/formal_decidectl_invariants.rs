use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use decidectl::{
    check_reply, check_request, last_said_tail, qualify_primary, round_to_fraction, round_to_step,
    trim_state_keep_tail, wire_body, DecideClient, DecideConfig, DecisionState, DescriptionRule,
    Endpoint, Entry, ModelIdentity, Outcome, QualificationError, RawFields, ServedEngine,
    ServerProfile, Severity, SkipReason, WireOrder, UNANSWERED_MAX,
};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use vulpine_protocol::{DecisionQuestion, DecisionRequest};

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        (self.next_u64() as usize) % bound.max(1)
    }

    fn next_f64_adversarial(&mut self) -> f64 {
        match self.next_usize(10) {
            0 => f64::NAN,
            1 => f64::INFINITY,
            2 => f64::NEG_INFINITY,
            3 => -0.0,
            4 => f64::MAX,
            5 => f64::MIN,
            6 => f64::MIN_POSITIVE,
            7 => 1e308,
            _ => f64::from_bits(self.next_u64()),
        }
    }

    fn next_i64_adversarial(&mut self) -> i64 {
        match self.next_usize(8) {
            0 => i64::MAX,
            1 => i64::MIN,
            2 => i64::MAX - 1,
            3 => i64::MIN + 1,
            4 => 0,
            _ => self.next_u64() as i64,
        }
    }
}

async fn spawn_one_shot(reply: Vec<u8>) -> SocketAddr {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        if let Ok((mut sock, _)) = listener.accept().await {
            let mut req = [0u8; 4096];
            let _ = sock.read(&mut req).await;
            let _ = sock.write_all(&reply).await;
            let _ = sock.shutdown().await;
        }
    });
    addr
}

fn sample_request() -> DecisionRequest {
    let q: DecisionQuestion = serde_json::from_value(json!({
        "type": "choice",
        "instructions": "Pick color.",
        "criteria": {"blue": "Blue", "other": "Other"}
    }))
    .unwrap();
    DecisionRequest {
        model: "m-test".into(),
        state: json!({"utterance": "blue"}),
        questions: std::collections::BTreeMap::from([("color".into(), q)]),
    }
}

#[test]
fn formal_endpoint_url_and_crlf_guards() {
    let mut rng = SplitMix64(0xdec1_0001);
    for bad in [
        "https://127.0.0.1:8080/v1",
        "file:///etc/passwd",
        "http://user@127.0.0.1:8080/v1",
        "http://user:pass@127.0.0.1:8080/v1",
        "http://127.0.0.1:8080/a\r\nHost: evil.invalid\r\n\r\n",
        "http://127.0.0.1:8080/a\nb",
        "http://127.0.0.1:8080/a b",
        "http://[::1]garbage/v1",
        "http://[::1/v1",
        "http://:8080/v1",
        "http:///v1",
        "http://127.0.0.1:99999/v1",
        "http://a:b:c/v1",
    ] {
        assert!(Endpoint::parse(bad).is_err(), "must reject {bad:?}");
    }
    assert!(Endpoint::parse("http://[::1]:8799/v1/systemone").is_ok());
    assert!(Endpoint::parse("http://[::1]/ready").is_ok());
    assert!(Endpoint::parse("http://127.0.0.1:8799?q=1").is_ok());

    const CHARS: &[u8] = b"http:/[]@:0123456789abcdef\r\n\t ?#\\";
    for _ in 0..512 {
        let len = rng.next_usize(48);
        let mut s = String::with_capacity(len);
        for _ in 0..len {
            s.push(CHARS[rng.next_usize(CHARS.len())] as char);
        }
        if Endpoint::parse(&s).is_ok() {
            assert!(s.starts_with("http://"));
            assert!(!s.bytes().any(|b| b <= 0x20 || b == 0x7f));
            assert!(!s.contains('@'));
        }
    }
}

#[tokio::test]
async fn formal_qualify_primary_rejects_all_non_loopback_ips() {
    let mut rng = SplitMix64(0xdec1_0002);
    for _ in 0..256 {
        let ip = if rng.next_u64().is_multiple_of(2) {
            let a = (rng.next_u64() & 0xff) as u8;
            let a = if a == 127 { 10 } else { a };
            IpAddr::V4(Ipv4Addr::new(
                a,
                (rng.next_u64() & 0xff) as u8,
                (rng.next_u64() & 0xff) as u8,
                (rng.next_u64() & 0xff) as u8,
            ))
        } else {
            let mut segs = [0u16; 8];
            for slot in &mut segs {
                *slot = (rng.next_u64() & 0xffff) as u16;
            }
            let v6 = Ipv6Addr::from(segs);
            if v6.is_loopback() {
                IpAddr::V6(Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1))
            } else {
                IpAddr::V6(v6)
            }
        };
        let port = 1024 + (rng.next_usize(60_000) as u16);
        let err = qualify_primary(SocketAddr::new(ip, port), "m", Duration::from_millis(50))
            .await
            .unwrap_err();
        assert_eq!(err, QualificationError::NotLoopback);
    }
}

#[test]
fn formal_state_fields_rounding_overflow_and_nan_invariants() {
    let mut rng = SplitMix64(0xdec1_0003);
    for _ in 0..512 {
        let v = rng.next_i64_adversarial();
        let step = match rng.next_usize(6) {
            0 => 0,
            1 => -50,
            2 => 1,
            3 => 50,
            4 => 1_000,
            _ => (rng.next_u64() % 10_000 + 1) as i64,
        };
        let r = round_to_step(v, step);
        if step > 0 {
            assert_eq!(r % step, 0, "v={v} step={step} r={r}");
        }

        let f = rng.next_f64_adversarial();
        let steps = match rng.next_usize(5) {
            0 => 0.0,
            1 => -20.0,
            2 => f64::NAN,
            3 => f64::INFINITY,
            _ => 20.0,
        };
        let rf = round_to_fraction(f, steps);
        if !f.is_finite() || !steps.is_finite() || steps <= 0.0 {
            assert_eq!(rf, 0.0);
        }

        let raw = RawFields {
            ended_ms_ago: Some(match rng.next_usize(4) {
                0 => u64::MAX,
                1 => i64::MAX as u64,
                _ => rng.next_u64(),
            }),
            speech_ms: Some(match rng.next_usize(4) {
                0 => u64::MAX,
                1 => i64::MAX as u64,
                _ => rng.next_u64(),
            }),
            last_said: rng.next_u64().is_multiple_of(2),
            echo_rho: Some(rng.next_f64_adversarial()),
            playback_share: Some(rng.next_f64_adversarial()),
            level_over_floor_db: Some(rng.next_f64_adversarial()),
            room_speech_ms: Some(if rng.next_usize(3) == 0 {
                u64::MAX
            } else {
                rng.next_u64()
            }),
            unanswered: Some(rng.next_u64()),
        };
        let fields = raw.rounded();
        if let Some(gap) = fields.timing.onset_gap_ms {
            assert!((-5_000..=30_000).contains(&gap));
            assert_eq!(gap % 50, 0);
        }
        if let Some(speech) = fields.timing.speech_ms {
            assert_eq!(speech % 50, 0);
        }
        if let Some(rho) = fields.channel.echo_rho {
            assert!(rho.is_finite() && (-1.0..=1.0).contains(&rho));
        }
        if let Some(share) = fields.channel.playback_share {
            assert!(share.is_finite() && (0.0..=1.0).contains(&share));
        }
        if let Some(s) = fields.recent.room_speech_s {
            assert!((0..=60).contains(&s));
        }
        if let Some(u) = fields.recent.unanswered {
            assert!((0..=(UNANSWERED_MAX as i64)).contains(&u));
        }
    }
}

#[test]
fn formal_conformance_probability_bounds_and_nan_inf_rejection() {
    let mut rng = SplitMix64(0xdec1_0004);
    let score_req = json!({
        "model": "m-v1",
        "state": "x",
        "questions": {
            "q": {
                "type": "score",
                "instructions": "Rate it.",
                "criteria": ["low", "high"]
            }
        }
    })
    .to_string();

    // Regression: overflowing +inf and -inf probabilities sum to NaN and MUST be flagged!
    let nan_sum_reply = json!({
        "model": "m-v1",
        "answers": {
            "q": {
                "type": "score",
                "score": 1,
                "legend": "high",
                "probabilities": {"low": 1e308, "high": -1e308, "extra": 1e308, "extra2": -1e308}
            }
        }
    })
    .to_string();
    let divs = check_reply(&score_req, &nan_sum_reply, Some("m-v1")).unwrap();
    assert!(
        divs.iter()
            .any(|d| d.kind() == "probabilities_not_normalized"),
        "NaN probability sum must be refused: {divs:?}"
    );
    assert!(divs.iter().any(|d| d.severity() == Severity::Refuse));

    let choice_req = json!({
        "model": "m-v1",
        "state": "x",
        "questions": {
            "c": {
                "type": "choice",
                "instructions": "Pick.",
                "criteria": {"a": "A", "b": "B"}
            }
        }
    })
    .to_string();

    for _ in 0..384 {
        let p_a = (rng.next_u64() % 2000) as f64 / 1000.0 - 0.5;
        let p_b = (rng.next_u64() % 2000) as f64 / 1000.0 - 0.5;
        let reply = json!({
            "model": "m-v1",
            "answers": {
                "c": {
                    "type": "choice",
                    "choice": "a",
                    "probabilities": {"a": p_a, "b": p_b}
                }
            }
        })
        .to_string();
        let found = check_reply(&choice_req, &reply, Some("m-v1")).unwrap();
        let sum = p_a + p_b;
        let valid_prob = (0.0..=1.0).contains(&p_a) && (0.0..=1.0).contains(&p_b);
        if (sum - 1.0).abs() > 0.02 {
            assert!(
                found.iter().any(|d| d.severity() == Severity::Refuse),
                "unnormalized ({p_a}, {p_b}) must refuse: {found:?}"
            );
        }
        if !valid_prob {
            assert!(
                found.iter().any(|d| d.severity() == Severity::Refuse),
                "out-of-range ({p_a}, {p_b}) must refuse: {found:?}"
            );
        }
    }

    let profile = ServerProfile {
        min_options: 2,
        max_options: Some(4),
        instructions_required: true,
        descriptions: DescriptionRule::Strings,
    };
    assert!(check_request(&choice_req, &profile).unwrap().is_empty());
}

#[test]
fn formal_wire_order_identity_and_text_helpers() {
    let mut rng = SplitMix64(0xdec1_0005);
    let req = sample_request();
    let alpha_val: Value =
        serde_json::from_slice(&wire_body(&req, &WireOrder::alpha()).unwrap()).unwrap();

    for _ in 0..256 {
        let rev = rng.next_u64().is_multiple_of(2);
        let text = if rev {
            r#"{"questions":{"color":{"criteria":{"other":"Other","blue":"Blue"},"instructions":"Pick color.","type":"choice"}},"state":{"utterance":"blue"},"model":"m-test"}"#
        } else {
            r#"{"model":"m-test","state":{"utterance":"blue"},"questions":{"color":{"type":"choice","instructions":"Pick color.","criteria":{"blue":"Blue","other":"Other"}}}}"#
        };
        let order = WireOrder::of_request(text).unwrap();
        let bytes = wire_body(&req, &order).unwrap();
        let parsed: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(parsed, alpha_val, "wire order must preserve JSON semantics");

        let share = rng.next_f64_adversarial();
        let mb = rng.next_f64_adversarial();
        let body = json!({
            "engine": if rng.next_u64().is_multiple_of(2) { "ane" } else { "custom" },
            "state_boundary": true,
            "device_share": {"ane": share, "gpu": 0.5, "cpu": -0.1},
            "phys_footprint_mb": mb
        });
        let served = ServedEngine::from_ready(&body).unwrap();
        for &v in served.device_share.values() {
            assert!(v.is_finite() && (0.0..=1.0).contains(&v));
        }
        if let Some(m) = served.phys_footprint_mb {
            assert!(m.is_finite() && (0.0..1_000_000.0).contains(&m));
        }

        let id = ModelIdentity::from_object(&json!({"model": "  ", "quant": 4}));
        assert_eq!(id.and_then(|i| i.model), None);

        let max_chars = rng.next_usize(40);
        let tail = last_said_tail("one two three four five six seven", max_chars);
        assert!(tail.chars().count() <= max_chars);

        let items: Vec<u32> = (0..rng.next_usize(20) as u32).collect();
        let cap = rng.next_usize(25);
        let trimmed = trim_state_keep_tail(&items, cap);
        assert!(trimmed.len() <= cap);
        assert!(items.ends_with(&trimmed));
    }

    let state = DecisionState::partial("hello");
    assert_eq!(state.utterance, "hello");
}

#[tokio::test]
async fn formal_http_malformed_frames_chunk_overflow_and_huge_retry_after() {
    let cases: Vec<Vec<u8>> = vec![
        // Chunk size usize::MAX overflow attempt
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\nabc\r\n0\r\n\r\n"
            .to_vec(),
        // Chunk missing trailing CRLF
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabcXX0\r\n\r\n".to_vec(),
        // Bad Content-Length header
        b"HTTP/1.1 200 OK\r\nContent-Length: notanumber\r\n\r\n{}".to_vec(),
        // Truncated Content-Length
        b"HTTP/1.1 200 OK\r\nContent-Length: 999\r\n\r\n{}".to_vec(),
        // Non-UTF8 headers
        b"HTTP/1.1 200 OK\r\nX-Bad: \xff\xfe\r\n\r\n{}".to_vec(),
        // Huge finite Retry-After (must NOT panic Duration::from_secs_f64!)
        b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 1e300\r\n\r\n".to_vec(),
        // Negative / NaN Retry-After
        b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: -5\r\n\r\n".to_vec(),
    ];

    for (idx, payload) in cases.into_iter().enumerate() {
        let addr = spawn_one_shot(payload).await;
        let mut cfg = DecideConfig::new(vec![Entry {
            name: "m".into(),
            url: format!("http://{addr}/v1/systemone"),
            model: "m-test".into(),
        }]);
        cfg.deadline = Duration::from_secs(2);
        let client = DecideClient::new(cfg).unwrap();
        let outcome = client.decide(sample_request(), Some("req-1".into())).await;
        match outcome {
            Outcome::Abstained { skips, .. } => {
                assert_eq!(skips.len(), 1, "case {idx}");
                if idx < 5 {
                    assert!(
                        matches!(skips[0].reason, SkipReason::InvalidResponse { .. }),
                        "case {idx}: {:?}",
                        skips[0].reason
                    );
                } else {
                    assert!(
                        matches!(skips[0].reason, SkipReason::RateLimited { .. }),
                        "case {idx}: {:?}",
                        skips[0].reason
                    );
                }
            }
            Outcome::Decided { .. } => panic!("case {idx}: malformed/429 frame must not decide"),
        }
    }
}

#[tokio::test]
async fn formal_fv63_guard_tolerance_score_probs_fraction_overflow_and_http_smuggling() {
    let mut rng = SplitMix64(0xdec1_0063);
    // 1. DecideClient::new rejects NaN, +/-Inf, negative, and > 1.0 guard_tolerance.
    for _ in 0..256 {
        let tol = match rng.next_usize(6) {
            0 => f64::NAN,
            1 => f64::INFINITY,
            2 => f64::NEG_INFINITY,
            3 => -0.01 - (rng.next_u64() % 100) as f64,
            4 => 1.01 + (rng.next_u64() % 100) as f64,
            _ => f64::from_bits(rng.next_u64()),
        };
        let mut cfg = DecideConfig::new(vec![Entry {
            name: "m".into(),
            url: "http://127.0.0.1:8799/v1/systemone".into(),
            model: "m-test".into(),
        }]);
        cfg.guard_tolerance = tol;
        let ok = DecideClient::new(cfg).is_ok();
        assert_eq!(
            ok,
            tol.is_finite() && (0.0..=1.0).contains(&tol),
            "tol={tol}"
        );
    }

    // 2. round_to_fraction NEVER returns Inf or NaN even for f64::MAX / 1e308.
    for _ in 0..256 {
        let f = rng.next_f64_adversarial();
        let out = round_to_fraction(f, 20.0);
        assert!(out.is_finite(), "round_to_fraction({f}, 20.0) = {out}");
    }
    assert!(round_to_fraction(f64::MAX, 20.0).is_finite());
    assert!(round_to_fraction(f64::MIN, 20.0).is_finite());

    // 3. Endpoint::parse rejects port 0, fragments, backslashes, and non-ASCII/bidi.
    for bad in [
        "http://127.0.0.1:0/v1",
        "http://[::1]:0/v1",
        "http://127.0.0.1:8799/v1#frag",
        "http://127.0.0.1:8799/a\\b",
        "http://127.0.0.1:8799/\u{202e}x",
    ] {
        assert!(Endpoint::parse(bad).is_err(), "accepted {bad:?}");
    }

    // 4. Score questions reject negative or >1 probabilities even when sum == 1.0.
    let score_req = json!({
        "model": "m-v1",
        "state": "x",
        "questions": {
            "q": {"type": "score", "instructions": "Rate.", "criteria": ["low", "high"]}
        }
    })
    .to_string();
    for _ in 0..256 {
        let delta = 0.05 + (rng.next_u64() % 500) as f64 / 100.0;
        let reply = json!({
            "model": "m-v1",
            "answers": {
                "q": {
                    "type": "score",
                    "score": 1,
                    "legend": "high",
                    "probabilities": {"low": -delta, "high": 1.0 + delta}
                }
            }
        })
        .to_string();
        let divs = check_reply(&score_req, &reply, Some("m-v1")).unwrap();
        assert!(
            divs.iter().any(|d| d.severity() == Severity::Refuse),
            "out-of-range score probs (-{delta}, 1+{delta}) must refuse: {divs:?}"
        );
    }

    // 5. HTTP response smuggling / duplicate Content-Length / truncated chunked trailer / bad HTTP version.
    for payload in [
        b"HTTP/1.9 200 OK\r\nContent-Length: 2\r\n\r\n{}".to_vec(),
        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\n{}".to_vec(),
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 5\r\n\r\n0\r\n\r\n"
            .to_vec(),
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n".to_vec(),
    ] {
        let addr = spawn_one_shot(payload).await;
        let mut cfg = DecideConfig::new(vec![Entry {
            name: "m".into(),
            url: format!("http://{addr}/v1/systemone"),
            model: "m-test".into(),
        }]);
        cfg.deadline = Duration::from_secs(2);
        let client = DecideClient::new(cfg).unwrap();
        let outcome = client.decide(sample_request(), None).await;
        match outcome {
            Outcome::Abstained { skips, .. } => {
                assert!(matches!(
                    skips[0].reason,
                    SkipReason::InvalidResponse { .. }
                ));
            }
            Outcome::Decided { .. } => panic!("smuggled/malformed HTTP response must not decide"),
        }
    }
}

#[tokio::test]
async fn formal_fv63_cli_flag_injection_and_invalid_utf8_stdin_recovery() {
    use std::process::Stdio;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::process::Command;

    for bad_entry in [
        "--deadline-ms",
        "-evil=http://127.0.0.1:8799/v1@m",
        "=http://127.0.0.1:8799/v1@m",
        "ok=http://127.0.0.1:8799/v1@-flag",
        "ok=http://127.0.0.1:8799/v1@",
    ] {
        let status = Command::new(env!("CARGO_BIN_EXE_decidectl"))
            .args(["--entry", bad_entry])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
            .unwrap();
        assert_eq!(status.code(), Some(2), "accepted bad --entry {bad_entry:?}");
    }

    let addr =
        spawn_one_shot(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec()).await;
    let mut child = Command::new(env!("CARGO_BIN_EXE_decidectl"))
        .args([
            "--entry",
            &format!("m=http://{addr}/v1/systemone@m-test"),
            "--ready-timeout-ms",
            "500",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"\xff\xfe\n{bad json\n").await.unwrap();
    drop(stdin);
    let mut lines = Vec::new();
    let mut reader = BufReader::new(child.stdout.take().unwrap()).lines();
    while let Some(line) = reader.next_line().await.unwrap() {
        lines.push(serde_json::from_str::<Value>(&line).unwrap());
    }
    assert!(child.wait().await.unwrap().success());
    assert_eq!(lines.len(), 3, "ready + bad utf8 + bad json: {lines:?}");
    assert_eq!(lines[1]["error"], "invalid_line");
    assert_eq!(lines[2]["error"], "invalid_line");
}

#[tokio::test]
async fn formal_fv116_url_secret_redaction_http_smuggling_and_prob_invariants() {
    use std::process::Stdio;
    use tokio::process::Command;

    let mut rng = SplitMix64(0xdec1_1160);

    // 1. Endpoint::parse rejects +port and userinfo credentials WITHOUT echoing secret in Err.
    for trial in 0..128 {
        let secret = format!("tok_{:016x}", rng.next_u64());
        let url = format!("http://op:{secret}@127.0.0.1:8799/v1/systemone");
        let err = Endpoint::parse(&url).unwrap_err();
        assert!(
            !err.contains(&secret),
            "trial {trial}: Endpoint::parse error leaked userinfo secret: {err}"
        );
        let plus_port = format!("http://127.0.0.1:+{}/v1", 1000 + (trial % 9000));
        assert!(Endpoint::parse(&plus_port).is_err());
    }

    // 2. CLI stderr usage redacts credentials when --entry carries user:pass@host.
    let cli_secret = format!("pw_{:016x}", rng.next_u64());
    let out = Command::new(env!("CARGO_BIN_EXE_decidectl"))
        .args([
            "--entry",
            &format!("m=http://user:{cli_secret}@127.0.0.1:8799/v1@model"),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(!String::from_utf8_lossy(&out.stderr).contains(&cli_secret));

    // 3. HTTP smuggling / duplicate Transfer-Encoding / unsupported TE / signed CL / signed chunk / header flood.
    let mut header_flood = b"HTTP/1.1 200 OK\r\n".to_vec();
    for i in 0..140 {
        header_flood.extend_from_slice(format!("X-H-{i}: v\r\n").as_bytes());
    }
    header_flood.extend_from_slice(b"\r\n{}");

    for payload in [
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"
            .to_vec(),
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\n{}".to_vec(),
        b"HTTP/1.1 200 OK\r\nContent-Length: +2\r\n\r\n{}".to_vec(),
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n+2\r\n{}\r\n0\r\n\r\n".to_vec(),
        header_flood,
    ] {
        let addr = spawn_one_shot(payload).await;
        let mut cfg = DecideConfig::new(vec![Entry {
            name: "m".into(),
            url: format!("http://{addr}/v1/systemone"),
            model: "m-test".into(),
        }]);
        cfg.deadline = Duration::from_secs(2);
        let client = DecideClient::new(cfg).unwrap();
        let outcome = client.decide(sample_request(), None).await;
        assert!(
            matches!(
                outcome,
                Outcome::Abstained { ref skips, .. }
                    if matches!(skips[0].reason, SkipReason::InvalidResponse { .. })
            ),
            "malformed HTTP response must abstain with InvalidResponse: {outcome:?}"
        );
    }

    // 4. Non-numeric or empty probability maps are always flagged as ProbabilitiesNotNormalized.
    let choice_req = json!({
        "model": "m-v1",
        "state": "x",
        "questions": {
            "c": {"type": "choice", "instructions": "Pick.", "criteria": {"a": "A", "b": "B"}}
        }
    })
    .to_string();
    for bad_probs in [
        json!({"a": "1.0", "b": 1.0}),
        json!({"a": null, "b": 1.0}),
        json!({}),
    ] {
        let reply = json!({
            "model": "m-v1",
            "answers": {
                "c": {"type": "choice", "choice": "a", "probabilities": bad_probs}
            }
        })
        .to_string();
        let divs = check_reply(&choice_req, &reply, Some("m-v1")).unwrap();
        assert!(
            divs.iter()
                .any(|d| d.kind() == "probabilities_not_normalized"
                    && d.severity() == Severity::Refuse),
            "bad probabilities must refuse: {divs:?}"
        );
    }

    // 5. Endpoint::parse refuses invalid IPv6 literals and flag-like/invalid hosts; WireOrder scales linearly.
    for bad_url in [
        "http://[not-ipv6]:80/v1",
        "http://-badhost:80/v1",
        "http://bad host:80/v1",
        "http://bad$host:80/v1",
    ] {
        assert!(Endpoint::parse(bad_url).is_err(), "must reject {bad_url}");
    }
    assert!(Endpoint::parse("http://[::1]:8799/v1/systemone").is_ok());

    let mut big = String::from(r#"{"request":{"#);
    for i in 0..4000 {
        if i > 0 {
            big.push(',');
        }
        big.push_str(&format!("\"k{i}\":{i}"));
    }
    big.push_str("}}");
    let order = WireOrder::of_request_line(&big).unwrap();
    assert!(!order.is_alpha());
}
