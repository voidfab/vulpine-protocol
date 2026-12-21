//! Follow-up: `/ready` is read once when the adapter starts (the
//! contract: "reads /ready once at adapter start, never per turn"). A model
//! that is not ready starts with its breaker open, so the first turns skip it
//! without a request and one probe reopens it after the cooldown.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use decidectl::{DecideClient, DecideConfig, Entry, Outcome, SkipReason};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use vulpine_protocol::DecisionRequest;

fn golden(name: &str) -> Value {
    let path = format!(
        "{}/../../benchmarks/fixtures/decision.v1/golden/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// A decision server whose `/ready` answers `ready_status`; every POST gets
/// the golden answer. Records each request line.
async fn server(ready_status: u16) -> (String, Arc<Mutex<Vec<String>>>) {
    let (url, seen, _) = server_with(ready_status, "{}", None).await;
    (url, seen)
}

type Log = Arc<Mutex<Vec<String>>>;

/// `server`, with this `/ready` body, an optional `/v1/models` body (`None`:
/// `404`), and a log of every POST body as it arrived.
async fn server_with(
    ready_status: u16,
    ready_body: &str,
    models: Option<&str>,
) -> (String, Log, Log) {
    server_replying(
        ready_status,
        ready_body,
        models,
        golden("systemone-response"),
    )
    .await
}

async fn server_replying(
    ready_status: u16,
    ready_body: &str,
    models: Option<&str>,
    answer: Value,
) -> (String, Log, Log) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let posted: Log = Arc::new(Mutex::new(Vec::new()));
    let bodies = posted.clone();
    let ready_body = ready_body.to_string();
    let models = models.map(str::to_string);
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let log = log.clone();
            let bodies = bodies.clone();
            let ready_body = ready_body.clone();
            let models = models.clone();
            let answer = answer.clone();
            tokio::spawn(async move {
                let mut raw = Vec::new();
                let mut buf = [0u8; 8192];
                loop {
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&raw);
                    if let Some(end) = text.find("\r\n\r\n") {
                        let len = text[..end]
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        if raw.len() >= end + 4 + len {
                            break;
                        }
                    }
                }
                let text = String::from_utf8_lossy(&raw).to_string();
                let line = text.lines().next().unwrap_or_default().to_string();
                log.lock().unwrap().push(line.clone());
                if line.starts_with("POST") {
                    let body = text.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
                    bodies.lock().unwrap().push(body.to_string());
                }
                let (status, body) = if line.starts_with("GET /ready") {
                    (ready_status, ready_body)
                } else if line.starts_with("GET /v1/models") {
                    match models {
                        Some(body) => (200, body),
                        None => (404, "not found".to_string()),
                    }
                } else {
                    (200, answer.to_string())
                };
                let out = format!(
                    "HTTP/1.1 {status} X\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(out.as_bytes()).await;
            });
        }
    });
    (format!("http://{addr}/v1/systemone"), seen, posted)
}

#[tokio::test]
async fn primary_qualification_checks_identity_before_asking_and_rejects_invalid_choices() {
    use decidectl::{qualify_primary, QualificationError};
    use serde_json::json;

    let reply = json!({"model":"fixture-r1","answers":{"color":{
        "type":"choice","choice":"blue","probabilities":{"blue":0.8,"other":0.2}
    }}});
    let mut malformed = reply.clone();
    malformed["answers"]["color"]["choice"] = json!("absent");
    let mut invalid_probability = reply.clone();
    invalid_probability["answers"]["color"]["probabilities"]["blue"] = json!(1.5);
    for (model, answer, expected, posts) in [
        ("fixture-r1", reply.clone(), Ok(()), 1),
        ("fixture-r2", reply, Err(QualificationError::WrongModel), 0),
        (
            "fixture-r1",
            invalid_probability,
            Err(QualificationError::InvalidAnswer),
            1,
        ),
        (
            "fixture-r1",
            malformed,
            Err(QualificationError::InvalidAnswer),
            1,
        ),
    ] {
        let (url, _, posted) =
            server_replying(200, r#"{"identity":{"model":"fixture-r1"}}"#, None, answer).await;
        let addr = url
            .strip_prefix("http://")
            .unwrap()
            .strip_suffix("/v1/systemone")
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(
            qualify_primary(addr, model, Duration::from_secs(2)).await,
            expected
        );
        assert_eq!(posted.lock().unwrap().len(), posts);
    }
}

#[tokio::test]
async fn primary_qualification_explicit_readiness_must_be_boolean_true() {
    use decidectl::{qualify_primary, QualificationError};
    for ready in ["false", "\"false\"", "null", "1"] {
        let body = format!(r#"{{"identity":{{"model":"fixture-r1"}},"ready":{ready}}}"#);
        let (url, _, posted) = server_replying(200, &body, None, serde_json::json!({})).await;
        let addr = url
            .strip_prefix("http://")
            .unwrap()
            .strip_suffix("/v1/systemone")
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(
            qualify_primary(addr, "fixture-r1", Duration::from_secs(2)).await,
            Err(QualificationError::NotReady)
        );
        assert!(posted.lock().unwrap().is_empty());
    }
}

#[tokio::test]
async fn primary_qualification_bounds_a_stalled_server_and_refuses_nonlocal_addresses() {
    use decidectl::{qualify_primary, QualificationError};
    let stalled = TcpListener::bind("127.0.0.1:0").await.unwrap();
    for (addr, error) in [
        (stalled.local_addr().unwrap(), QualificationError::TimedOut),
        (
            "192.0.2.1:8080".parse().unwrap(),
            QualificationError::NotLoopback,
        ),
    ] {
        assert_eq!(
            qualify_primary(addr, "fixture-r1", Duration::from_millis(50)).await,
            Err(error)
        );
    }
}

fn entry(name: &str, url: &str) -> Entry {
    Entry {
        name: name.to_string(),
        url: url.to_string(),
        model: "test".to_string(),
    }
}

fn request() -> DecisionRequest {
    serde_json::from_value(golden("systemone-request")).unwrap()
}

#[tokio::test]
async fn catalog_primary_refresh_cannot_adopt_a_different_or_undisclosed_identity() {
    for (status, body) in [
        (200, r#"{"model":"other"}"#),
        (404, "{}"),
        (200, r#"{"model":"test","ready":false}"#),
    ] {
        let (url, seen, _) = server_with(status, body, Some(r#"{"data":[{"id":"test"}]}"#)).await;
        let (fallback, _) = server(404).await;
        let client = DecideClient::new(DecideConfig::new(vec![
            entry("primary", &url),
            entry("fallback", &fallback),
        ]))
        .unwrap()
        .with_catalog_primary();
        let reports = client.read_ready(Duration::from_secs(1)).await;
        assert!(!reports[0].ready);
        assert!(reports[0].identity.is_none());
        assert!(
            reports[1].ready,
            "legacy fallback still accepts a missing readiness endpoint"
        );
        assert_eq!(seen.lock().unwrap().len(), 1, "no model-list substitution");
    }
}

#[tokio::test]
async fn ready_is_read_on_the_entrys_host_and_a_not_ready_model_starts_skipped() {
    let (cold, cold_seen) = server(503).await;
    let (warm, warm_seen) = server(200).await;
    let client = DecideClient::new(DecideConfig::new(vec![
        entry("cold", &cold),
        entry("warm", &warm),
    ]))
    .unwrap();

    let reports = client.check_ready(Duration::from_millis(500)).await;
    assert_eq!(reports.len(), 2);
    assert_eq!(
        (reports[0].entry.as_str(), reports[0].ready),
        ("cold", false)
    );
    assert_eq!(reports[0].status, Some(503));
    assert_eq!(
        (reports[1].entry.as_str(), reports[1].ready),
        ("warm", true)
    );
    assert_eq!(
        cold_seen.lock().unwrap().as_slice(),
        ["GET /ready HTTP/1.1".to_string()]
    );

    match client.decide(request(), None).await {
        Outcome::Decided { entry, skips, .. } => {
            assert_eq!(entry, "warm");
            assert!(matches!(skips[0].reason, SkipReason::BreakerOpen { .. }));
        }
        other => panic!("expected the warm model to decide: {other:?}"),
    }
    // The cold model was never POSTed to; the warm one got exactly one decide.
    assert_eq!(cold_seen.lock().unwrap().len(), 1);
    assert_eq!(
        warm_seen.lock().unwrap().last().unwrap(),
        "POST /v1/systemone HTTP/1.1"
    );
}

#[tokio::test]
async fn an_unreachable_model_reports_the_transport_error_and_starts_skipped() {
    let dead = {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        format!("http://{addr}/v1/systemone")
    };
    let client = DecideClient::new(DecideConfig::new(vec![entry("dead", &dead)])).unwrap();
    let reports = client.check_ready(Duration::from_millis(500)).await;
    assert!(!reports[0].ready);
    assert_eq!(reports[0].status, None);
    assert!(reports[0]
        .error
        .as_deref()
        .unwrap_or("")
        .contains("connect"));
    match client.decide(request(), None).await {
        Outcome::Abstained { skips, .. } => {
            assert!(matches!(skips[0].reason, SkipReason::BreakerOpen { .. }))
        }
        other => panic!("expected an abstain: {other:?}"),
    }
}

/// The ready read says which model answers — from `/ready`'s
/// body when the server puts it there, else `/v1/models`, else `null` — and a
/// model that is not ready is not asked for one.
#[tokio::test]
async fn the_ready_report_carries_the_servers_identity_or_null() {
    let (on_ready, _, _) = server_with(
        200,
        r#"{"ready": true, "identity": {"model": "r12s0", "adapter": "lora-r16", "quant": "bf16", "abi": 1}}"#,
        None,
    )
    .await;
    let (on_models, _, _) = server_with(
        200,
        r#"{"ready": true}"#,
        Some(r#"{"object": "list", "data": [{"id": "other"}, {"id": "test", "revision": "r4", "tokenizer": "qwen3.5"}]}"#),
    )
    .await;
    let (silent, silent_seen, _) = server_with(200, "{}", None).await;
    let (cold, cold_seen, _) = server_with(503, r#"{"identity": {"model": "x"}}"#, None).await;
    let client = DecideClient::new(DecideConfig::new(vec![
        entry("on_ready", &on_ready),
        entry("on_models", &on_models),
        entry("silent", &silent),
        entry("cold", &cold),
    ]))
    .unwrap();
    let reports = client.check_ready(Duration::from_millis(500)).await;

    let first = reports[0].identity.as_ref().unwrap();
    assert_eq!(first.model.as_deref(), Some("r12s0"));
    assert_eq!(first.adapter.as_deref(), Some("lora-r16"));
    assert_eq!(first.abi.as_deref(), Some("1"));
    let second = reports[1].identity.as_ref().unwrap();
    assert_eq!(second.model.as_deref(), Some("test"));
    assert_eq!(second.revision.as_deref(), Some("r4"));
    assert_eq!(second.tokenizer.as_deref(), Some("qwen3.5"));
    assert_eq!(reports[2].identity, None);
    assert_eq!(
        silent_seen.lock().unwrap().as_slice(),
        [
            "GET /ready HTTP/1.1".to_string(),
            "GET /v1/models HTTP/1.1".to_string()
        ]
    );
    assert_eq!(reports[3].identity, None);
    assert_eq!(
        cold_seen.lock().unwrap().len(),
        1,
        "not ready: no models read"
    );

    // The report's JSON always has the field — `null` when unknown.
    let json = serde_json::to_value(&reports).unwrap();
    assert_eq!(json[2]["identity"], Value::Null);
    assert_eq!(json[0]["identity"]["tokenizer"], Value::Null);
    assert_eq!(json[0]["identity"]["model"], "r12s0");
}

/// kev.serve has no `/ready` (it answers `404`) and lists its
/// models as `{models: [{name, …}]}`. A `404` is "no readiness gate", not "not
/// ready": the model starts with its breaker closed, is asked at once, and
/// its identity comes from `/v1/models` — even when the config names the
/// model by an older name than the server's aliases (the gateway host's case).
#[tokio::test]
async fn a_404_ready_is_no_gate_and_kev_serves_identity_from_v1_models() {
    let kev = std::fs::read_to_string(format!(
        "{}/tests/fixtures/kev-serve-v1-models.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let (url, seen, _) = server_with(404, r#"{"detail": "Not Found"}"#, Some(&kev)).await;
    let client = DecideClient::new(DecideConfig::new(vec![Entry {
        name: "lora".to_string(),
        url,
        model: "jev-lora-r6-3799812e-20260926".to_string(),
    }]))
    .unwrap();
    let reports = client.check_ready(Duration::from_millis(500)).await;
    assert_eq!(reports[0].status, Some(404));
    assert!(reports[0].ready, "a 404 /ready means no gate, not cold");
    let identity = reports[0]
        .identity
        .as_ref()
        .expect("identity from /v1/models");
    assert_eq!(identity.model.as_deref(), Some("kev-latest"));
    assert_eq!(
        identity.adapter.as_deref(),
        Some("jev-lora-aa8df969-20261002")
    );
    assert_eq!(identity.quant.as_deref(), Some("mlx/bfloat16"));
    // The adapter's `{"ready": [...]}` start line prints it so.
    assert_eq!(
        serde_json::to_value(&reports).unwrap()[0]["identity"]["quant"],
        "mlx/bfloat16"
    );
    assert_eq!(
        seen.lock().unwrap().as_slice(),
        [
            "GET /ready HTTP/1.1".to_string(),
            "GET /v1/models HTTP/1.1".to_string()
        ]
    );
    match client.decide(request(), None).await {
        Outcome::Decided { entry, skips, .. } => {
            assert_eq!(entry, "lora");
            assert!(skips.is_empty(), "the breaker stayed closed: {skips:?}");
        }
        other => panic!("expected the 404-gated model to decide, got {other:?}"),
    }
}

/// What reaches the server is the pack's order — the client
/// writes the body with `DecideConfig::wire_order` — and the default config
/// still sends the old alphabetical body.
#[tokio::test]
async fn the_post_body_goes_in_the_configured_order() {
    let text = std::fs::read_to_string(format!(
        "{}/tests/fixtures/synthetic/pack-v1.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let pack = decidectl::Pack::from_json(&text).unwrap();
    let mut state = decidectl::DecisionState::partial("that is all");
    state.reading_open = true;
    state.home_open = true;
    state.home_undo_open = true;
    state.dictation_open = true;
    let built = pack.request(&state, &["intent".to_string()]).unwrap();

    let (url, _, bodies) = server_with(200, "{}", None).await;
    let mut config = DecideConfig::new(vec![entry("m", &url)]);
    config.wire_order = pack.wire_order();
    let ordered = DecideClient::new(config).unwrap();
    let _ = ordered.decide(built.clone(), None).await;
    let alpha = DecideClient::new(DecideConfig::new(vec![entry("m", &url)])).unwrap();
    let _ = alpha.decide(built.clone(), None).await;

    let bodies = bodies.lock().unwrap().clone();
    assert_eq!(bodies.len(), 2);
    let mut asked = built.clone();
    asked.model = "test".to_string();
    assert_eq!(
        bodies[0].as_bytes(),
        decidectl::wire_body(&asked, &pack.wire_order()).unwrap()
    );
    assert_eq!(bodies[1].as_bytes(), serde_json::to_vec(&asked).unwrap());
    let hangup = bodies[0].find("\"hangup\"").unwrap();
    let ack = bodies[0].find("\"ack\"").unwrap();
    assert!(
        hangup < ack,
        "intent asks hangup before ack, as the pack does"
    );
    assert!(bodies[1].find("\"ack\"").unwrap() < bodies[1].find("\"hangup\"").unwrap());
}

/// systemone-ane serves its engine report and its state mode in
/// `/ready` beside the identity; the report keeps them per entry. A server
/// that says neither (kev.serve, or a helper that predates `--state-build`)
/// reports `served: None`, and the identity read is unchanged either way.
#[tokio::test]
async fn ready_keeps_the_served_engine_and_state_mode_when_the_helper_reports_them() {
    let body = r#"{"ready": true, "identity": {"model": "r6-ane-j", "abi": "systemone-ane/1"},
        "units": "cpu_and_ne", "engine": "ane",
        "device_share": {"ane": 0.999, "gpu": 0.0, "cpu": 0.001},
        "packages": [{"package": "p0", "ane": 1.0, "gpu": 0.0, "cpu": 0.0}],
        "plan_s": 1.2, "prefix_reuse": true, "state_boundary": true, "state_t": 64,
        "phys_footprint_mb": 812.4}"#;
    let (current, _, _) = server_with(200, body, None).await;
    let (old, _, _) = server_with(
        200,
        r#"{"ready": true, "identity": {"model": "r6-ane-j"}}"#,
        None,
    )
    .await;
    let (odd, _, _) = server_with(
        200,
        r#"{"ready": true, "engine": "quantum-annealer", "device_share": {"ane": 7, "npu": 1}, "state_boundary": false, "phys_footprint_mb": -3}"#,
        None,
    )
    .await;
    let client = DecideClient::new(DecideConfig::new(vec![
        entry("ane", &current),
        entry("old", &old),
        entry("odd", &odd),
    ]))
    .unwrap();
    let reports = client.check_ready(Duration::from_millis(500)).await;

    let served = reports[0].served.as_ref().expect("the engine report");
    assert_eq!(served.engine.as_deref(), Some("ane"));
    assert_eq!(served.units.as_deref(), Some("cpu_and_ne"));
    assert_eq!(served.device_share.get("ane"), Some(&0.999));
    assert_eq!(served.device_share.get("cpu"), Some(&0.001));
    assert_eq!(served.state_boundary, Some(true));
    assert_eq!(served.state_t, Some(64));
    assert_eq!(served.phys_footprint_mb, Some(812.4));
    assert_eq!(
        reports[0].identity.as_ref().unwrap().model.as_deref(),
        Some("r6-ane-j")
    );
    assert_eq!(
        reports[1].served, None,
        "a pre-state-build helper says neither"
    );
    let odd = reports[2].served.as_ref().unwrap();
    assert_eq!(
        odd.engine.as_deref(),
        Some("other"),
        "an unknown engine word is not echoed"
    );
    assert!(
        odd.device_share.is_empty(),
        "out-of-range or unknown shares are dropped"
    );
    assert_eq!(odd.state_boundary, Some(false));
    assert_eq!(
        odd.phys_footprint_mb, None,
        "an out-of-range footprint is dropped"
    );

    let json = serde_json::to_value(&reports).unwrap();
    assert_eq!(json[0]["served"]["engine"], "ane");
    assert!(
        json[1].get("served").is_none(),
        "absent, not null, when unsaid"
    );
}

#[tokio::test]
async fn ready_derived_model_label_overrides_empty_or_stale_config_model_on_post() {
    let (url, _, bodies) = server_with(
        200,
        r#"{"ready": true, "identity": {"model": "r19c-s2-ane-m"}}"#,
        None,
    )
    .await;
    for configured_model in ["", "r13b-ane-l"] {
        let client = DecideClient::new(DecideConfig::new(vec![Entry {
            name: "ane".to_string(),
            url: url.clone(),
            model: configured_model.to_string(),
        }]))
        .unwrap();
        let reports = client.check_ready(Duration::from_millis(500)).await;
        assert!(reports[0].ready);
        let outcome = client.decide(request(), None).await;
        assert!(matches!(outcome, Outcome::Decided { .. }), "{outcome:?}");
        let posted: Value = serde_json::from_str(bodies.lock().unwrap().last().unwrap()).unwrap();
        assert_eq!(posted["model"], "r19c-s2-ane-m");
        assert_eq!(client.served_model("ane").as_deref(), Some("r19c-s2-ane-m"));
    }
}

#[tokio::test]
async fn verify_answer_identity_rejects_mismatched_or_alias_reply_models_and_accepts_served_match()
{
    use decidectl::AnswerIdentity;
    use serde_json::json;

    let mut matching_reply = golden("systemone-response");
    matching_reply["model"] = json!("r19c-s2-ane-m");
    let (ok_url, _, _) = server_replying(
        200,
        r#"{"ready": true, "identity": {"model": "r19c-s2-ane-m"}}"#,
        None,
        matching_reply,
    )
    .await;
    let client = DecideClient::new(DecideConfig::new(vec![Entry {
        name: "ane".to_string(),
        url: ok_url,
        model: String::new(),
    }]))
    .unwrap()
    .with_verify_answer_identity();
    client.check_ready(Duration::from_millis(500)).await;
    match client.decide(request(), None).await {
        Outcome::Decided { entry, answer, .. } => {
            assert_eq!(entry, "ane");
            assert_eq!(
                client.check_answer_identity("ane", &answer),
                AnswerIdentity::Matched {
                    model: "r19c-s2-ane-m".to_string(),
                }
            );
        }
        other => panic!("expected matching served model to decide: {other:?}"),
    }

    for bad_reply_model in ["r13b-ane-l", "local"] {
        let mut bad_reply = golden("systemone-response");
        bad_reply["model"] = json!(bad_reply_model);
        let (bad_url, _, _) = server_replying(
            200,
            r#"{"ready": true, "identity": {"model": "r19c-s2-ane-m"}}"#,
            None,
            bad_reply,
        )
        .await;
        let client = DecideClient::new(DecideConfig::new(vec![Entry {
            name: "ane".to_string(),
            url: bad_url,
            model: String::new(),
        }]))
        .unwrap()
        .with_verify_answer_identity();
        client.check_ready(Duration::from_millis(500)).await;
        match client.decide(request(), None).await {
            Outcome::Abstained { skips, .. } => {
                assert_eq!(
                    skips[0].reason,
                    SkipReason::IdentityMismatch {
                        expected: "r19c-s2-ane-m".to_string(),
                        actual: bad_reply_model.to_string(),
                    }
                );
            }
            other => {
                panic!("expected identity mismatch to abstain for {bad_reply_model}: {other:?}")
            }
        }
    }
}
