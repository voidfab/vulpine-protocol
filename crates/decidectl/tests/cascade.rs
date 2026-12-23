//! decidectl's client against fixture decision.v1 servers — the
//! cascade advances only past a rejected model, one deadline covers the whole
//! cascade, a tripped model is skipped for the cooldown and reopened by ONE
//! probe, identical in-flight calls share one request, and every skip names
//! its reason. The shape is YunusPi's decision client.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use decidectl::{
    AbstainReason, DecideClient, DecideConfig, Entry, MirrorResult, Outcome, SkipReason,
};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use vulpine_protocol::{DecisionAnswer, DecisionRequest};

fn golden(name: &str) -> Value {
    let path = format!(
        "{}/../../benchmarks/fixtures/decision.v1/golden/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

fn request() -> DecisionRequest {
    serde_json::from_value(golden("systemone-request")).unwrap()
}

/// A second request that differs only in its state — never shared with `request()`.
fn other_request(tag: &str) -> DecisionRequest {
    let mut r = request();
    r.state = Value::String(format!("another state {tag}"));
    r
}

fn good_body() -> String {
    golden("systemone-response").to_string()
}

#[derive(Clone)]
struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
    delay: Duration,
    chunked: bool,
}

impl Reply {
    fn ok() -> Self {
        Self::status(200, &good_body())
    }
    fn status(status: u16, body: &str) -> Self {
        Reply {
            status,
            headers: vec![],
            body: body.to_string(),
            delay: Duration::ZERO,
            chunked: false,
        }
    }
    fn delayed(mut self, ms: u64) -> Self {
        self.delay = Duration::from_millis(ms);
        self
    }
    fn header(mut self, k: &str, v: &str) -> Self {
        self.headers.push((k.to_string(), v.to_string()));
        self
    }
}

/// One fixture decision server: answers its script in order (the last reply
/// repeats), counts hits and keeps each request's head and body.
struct Fixture {
    url: String,
    hits: Arc<AtomicUsize>,
    script: Arc<Mutex<Vec<Reply>>>,
    seen: Arc<Mutex<Vec<(String, String)>>>,
}

impl Fixture {
    async fn start(script: Vec<Reply>) -> Fixture {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let script = Arc::new(Mutex::new(script));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (h, s, v) = (hits.clone(), script.clone(), seen.clone());
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                let (h, s, v) = (h.clone(), s.clone(), v.clone());
                tokio::spawn(async move {
                    let (head, body) = read_request(&mut sock).await;
                    let n = h.fetch_add(1, Ordering::SeqCst);
                    v.lock().unwrap().push((head, body));
                    let reply = {
                        let script = s.lock().unwrap();
                        script[n.min(script.len() - 1)].clone()
                    };
                    tokio::time::sleep(reply.delay).await;
                    let mut out = format!("HTTP/1.1 {} X\r\nConnection: close\r\n", reply.status);
                    for (k, val) in &reply.headers {
                        out.push_str(&format!("{k}: {val}\r\n"));
                    }
                    if reply.chunked {
                        out.push_str("Transfer-Encoding: chunked\r\n\r\n");
                        let bytes = reply.body.as_bytes();
                        for piece in bytes.chunks(7) {
                            out.push_str(&format!("{:x}\r\n", piece.len()));
                            out.push_str(std::str::from_utf8(piece).unwrap());
                            out.push_str("\r\n");
                        }
                        out.push_str("0\r\n\r\n");
                    } else {
                        out.push_str(&format!(
                            "Content-Length: {}\r\n\r\n{}",
                            reply.body.len(),
                            reply.body
                        ));
                    }
                    let _ = sock.write_all(out.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        Fixture {
            url: format!("http://{addr}/v1/systemone"),
            hits,
            script,
            seen,
        }
    }

    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }

    fn set_script(&self, script: Vec<Reply>) {
        *self.script.lock().unwrap() = script;
        self.hits.store(0, Ordering::SeqCst);
    }
}

async fn read_request(sock: &mut tokio::net::TcpStream) -> (String, String) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = sock.read(&mut chunk).await.unwrap_or(0);
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(end) = find(&buf, b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..end]).to_string();
            let len: usize = head
                .lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case("content-length")
                        .then(|| v.trim().parse().ok())?
                })
                .unwrap_or(0);
            while buf.len() < end + 4 + len {
                let n = sock.read(&mut chunk).await.unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            let body = String::from_utf8_lossy(&buf[end + 4..]).to_string();
            return (head, body);
        }
    }
    (String::new(), String::new())
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn entry(name: &str, url: &str, model: &str) -> Entry {
    Entry {
        name: name.to_string(),
        url: url.to_string(),
        model: model.to_string(),
    }
}

fn config(entries: Vec<Entry>) -> DecideConfig {
    let mut c = DecideConfig::new(entries);
    c.deadline = Duration::from_secs(2);
    c
}

fn reasons(outcome: &Outcome) -> Vec<(String, SkipReason)> {
    outcome
        .skips()
        .iter()
        .map(|s| (s.entry.clone(), s.reason.clone()))
        .collect()
}

fn decided_by(outcome: &Outcome) -> Option<&str> {
    match outcome {
        Outcome::Decided { entry, .. } => Some(entry.as_str()),
        Outcome::Abstained { .. } => None,
    }
}

#[tokio::test]
async fn the_first_healthy_model_decides_and_its_reply_is_guarded() {
    let a = Fixture::start(vec![Reply::ok()]).await;
    let client = DecideClient::new(config(vec![entry("lora", &a.url, "jev-lora-r4")])).unwrap();
    let outcome = client.decide(request(), Some("turn-7".into())).await;
    assert_eq!(decided_by(&outcome), Some("lora"));
    assert!(reasons(&outcome).is_empty());
    let Outcome::Decided { answer, .. } = &outcome else {
        unreachable!()
    };
    let expected: DecisionAnswer = serde_json::from_value(golden("systemone-response")).unwrap();
    assert_eq!(answer, &expected);
    // The model named on the wire is the entry's, and the turn id rides X-Request-Id.
    let (head, body) = a.seen.lock().unwrap()[0].clone();
    let sent: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(sent["model"], "jev-lora-r4");
    assert!(
        head.to_ascii_lowercase().contains("x-request-id: turn-7"),
        "{head}"
    );
}

#[tokio::test]
async fn a_rejected_model_advances_the_cascade_with_its_reason() {
    let a = Fixture::start(vec![Reply::status(404, "no such model")]).await;
    let b = Fixture::start(vec![Reply::ok()]).await;
    let client = DecideClient::new(config(vec![
        entry("lora", &a.url, "m1"),
        entry("head", &b.url, "m2"),
    ]))
    .unwrap();
    let outcome = client.decide(request(), None).await;
    assert_eq!(decided_by(&outcome), Some("head"));
    assert_eq!(
        reasons(&outcome),
        vec![("lora".into(), SkipReason::ModelRejected { status: 404 })]
    );

    // A 400 that names the model is a model rejection too (an unknown model).
    let c = Fixture::start(vec![Reply::status(400, "unknown model 'm3'")]).await;
    let client = DecideClient::new(config(vec![
        entry("c", &c.url, "m3"),
        entry("head", &b.url, "m2"),
    ]))
    .unwrap();
    let outcome = client.decide(request(), None).await;
    assert_eq!(decided_by(&outcome), Some("head"));
    assert_eq!(
        reasons(&outcome),
        vec![("c".into(), SkipReason::ModelRejected { status: 400 })]
    );
}

#[tokio::test]
async fn a_reply_the_guard_refuses_advances_the_cascade() {
    let mut partial = golden("systemone-response");
    partial["answers"]
        .as_object_mut()
        .unwrap()
        .remove("department");
    let a = Fixture::start(vec![Reply::status(200, &partial.to_string())]).await;
    let b = Fixture::start(vec![Reply::ok()]).await;
    let client = DecideClient::new(config(vec![
        entry("lora", &a.url, "m1"),
        entry("head", &b.url, "m2"),
    ]))
    .unwrap();
    let outcome = client.decide(request(), None).await;
    assert_eq!(decided_by(&outcome), Some("head"));
    assert_eq!(
        reasons(&outcome),
        vec![(
            "lora".into(),
            SkipReason::GuardRefused {
                question: "department".into(),
                reason: "question_unanswered".into()
            }
        )]
    );

    // A body that is not a decision answer at all is an invalid response.
    a.set_script(vec![Reply::status(200, "<html>oops</html>")]);
    let outcome = client.decide(other_request("html"), None).await;
    assert_eq!(decided_by(&outcome), Some("head"));
    assert!(matches!(
        reasons(&outcome)[0],
        (ref e, SkipReason::InvalidResponse { .. }) if e == "lora"
    ));
}

#[tokio::test]
async fn a_transport_failure_advances_the_cascade() {
    // Bind then drop: nothing listens on this port.
    let dead = {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        l.local_addr().unwrap()
    };
    let b = Fixture::start(vec![Reply::ok()]).await;
    let client = DecideClient::new(config(vec![
        entry("lora", &format!("http://{dead}/v1/systemone"), "m1"),
        entry("head", &b.url, "m2"),
    ]))
    .unwrap();
    let outcome = client.decide(request(), None).await;
    assert_eq!(decided_by(&outcome), Some("head"));
    assert!(matches!(
        reasons(&outcome)[0],
        (ref e, SkipReason::Transport { .. }) if e == "lora"
    ));
}

#[tokio::test]
async fn a_refused_request_stops_the_cascade_and_is_never_retried() {
    let a = Fixture::start(vec![Reply::status(422, r#"{"detail":[{"loc":["body"]}]}"#)]).await;
    let b = Fixture::start(vec![Reply::ok()]).await;
    let client = DecideClient::new(config(vec![
        entry("lora", &a.url, "m1"),
        entry("head", &b.url, "m2"),
    ]))
    .unwrap();
    let outcome = client.decide(request(), None).await;
    assert!(matches!(
        outcome,
        Outcome::Abstained {
            reason: AbstainReason::RequestRefused,
            ..
        }
    ));
    assert_eq!(
        reasons(&outcome),
        vec![
            ("lora".into(), SkipReason::RequestRefused { status: 422 }),
            ("head".into(), SkipReason::NotTried),
        ]
    );
    assert_eq!((a.hits(), b.hits()), (1, 0));
}

#[tokio::test]
async fn one_deadline_covers_the_whole_cascade() {
    let a = Fixture::start(vec![Reply::ok().delayed(800)]).await;
    let b = Fixture::start(vec![Reply::ok()]).await;
    let mut c = config(vec![
        entry("lora", &a.url, "m1"),
        entry("head", &b.url, "m2"),
    ]);
    c.deadline = Duration::from_millis(200);
    let client = DecideClient::new(c).unwrap();
    let started = Instant::now();
    let outcome = client.decide(request(), None).await;
    let took = started.elapsed();
    assert!(matches!(
        outcome,
        Outcome::Abstained {
            reason: AbstainReason::DeadlineExceeded,
            ..
        }
    ));
    assert_eq!(
        reasons(&outcome),
        vec![
            ("lora".into(), SkipReason::DeadlineExceeded),
            ("head".into(), SkipReason::NotTried),
        ]
    );
    assert!(took < Duration::from_millis(600), "took {took:?}");
    assert_eq!(b.hits(), 0);
}

/// The gateway's budget is the follow-up window, which a loadout can change
/// per bind: one call may carry its own deadline in place of the config's.
#[tokio::test]
async fn a_call_can_carry_its_own_deadline() {
    let a = Fixture::start(vec![Reply::ok().delayed(800)]).await;
    let client = DecideClient::new(config(vec![entry("lora", &a.url, "m1")])).unwrap();
    let started = Instant::now();
    let outcome = client
        .decide_within(request(), None, Duration::from_millis(150))
        .await;
    assert!(matches!(
        outcome,
        Outcome::Abstained {
            reason: AbstainReason::DeadlineExceeded,
            ..
        }
    ));
    assert!(started.elapsed() < Duration::from_millis(600));
}

#[tokio::test]
async fn an_attempt_cap_times_one_model_out_and_the_cascade_moves_on() {
    let a = Fixture::start(vec![Reply::ok().delayed(800)]).await;
    let b = Fixture::start(vec![Reply::ok()]).await;
    let mut c = config(vec![
        entry("lora", &a.url, "m1"),
        entry("head", &b.url, "m2"),
    ]);
    c.attempt_timeout = Some(Duration::from_millis(150));
    let client = DecideClient::new(c).unwrap();
    // This is the caller's original window, shorter than the configured
    // default. A timeout may try the next entry, but never buys a new window.
    let window = Duration::from_millis(600);
    let started = Instant::now();
    let outcome = client.decide_within(request(), None, window).await;
    assert_eq!(decided_by(&outcome), Some("head"));
    assert!(
        started.elapsed() < window,
        "fallback missed the caller's deadline"
    );
    assert_eq!((a.hits(), b.hits()), (1, 1));
    assert_eq!(
        reasons(&outcome),
        vec![("lora".into(), SkipReason::Timeout)]
    );
}

#[tokio::test]
async fn director_reply_revision_belongs_only_to_the_deciding_response() {
    let first = Fixture::start(vec![
        Reply::status(500, "cold").header("X-Systemone-Revision", "not-this")
    ])
    .await;
    let next = Fixture::start(vec![Reply::ok().header("X-Systemone-Revision", "served")]).await;
    let client = DecideClient::new(config(vec![
        entry("first", &first.url, "m1"),
        entry("next", &next.url, "m2"),
    ]))
    .unwrap();
    let (outcome, revision) = client
        .decide_with_revision(&request(), &decidectl::WireOrder::alpha())
        .await;
    assert_eq!(decided_by(&outcome), Some("next"));
    assert_eq!(revision.as_deref(), Some("served"));
    next.set_script(vec![Reply::ok()]);
    let (_, revision) = client
        .decide_with_revision(&request(), &decidectl::WireOrder::alpha())
        .await;
    assert_eq!(revision, None);
}

#[tokio::test]
async fn director_reply_cancelled_half_open_probe_does_not_strand_the_voice_gate() {
    let server = Fixture::start(vec![Reply::status(500, "fault")]).await;
    let mut c = config(vec![entry("first", &server.url, "m1")]);
    c.breaker_cooldown = Duration::ZERO;
    let client = DecideClient::new(c).unwrap();
    assert_eq!(decided_by(&client.decide(request(), None).await), None);
    server.set_script(vec![Reply::ok()]);
    {
        let question = request();
        let order = decidectl::WireOrder::alpha();
        let mut pending = Box::pin(client.decide_with_revision(&question, &order));
        assert!(futures_util::poll!(&mut pending).is_pending());
        let during = client.decide(other_request("during"), None).await;
        assert_eq!(
            reasons(&during),
            vec![("first".into(), SkipReason::ProbeInFlight)]
        );
    }
    assert_eq!(
        decided_by(&client.decide(request(), None).await),
        Some("first")
    );
}

#[tokio::test]
async fn a_tripped_model_is_skipped_for_the_cooldown_then_one_probe_reopens_it() {
    let a = Fixture::start(vec![Reply::status(500, "boom")]).await;
    let b = Fixture::start(vec![Reply::ok()]).await;
    let mut c = config(vec![
        entry("lora", &a.url, "m1"),
        entry("head", &b.url, "m2"),
    ]);
    c.breaker_cooldown = Duration::from_millis(400);
    let client = DecideClient::new(c).unwrap();

    let first = client.decide(other_request("1"), None).await;
    assert_eq!(
        reasons(&first),
        vec![("lora".into(), SkipReason::ServerError { status: 500 })]
    );

    // Inside the cooldown the model is not asked at all.
    let second = client.decide(other_request("2"), None).await;
    assert_eq!(decided_by(&second), Some("head"));
    assert!(matches!(
        reasons(&second)[0],
        (ref e, SkipReason::BreakerOpen { .. }) if e == "lora"
    ));
    assert_eq!(a.hits(), 1);

    // After it, the model is healthy again but slow: exactly one call probes;
    // a call arriving while the probe is in flight skips it.
    tokio::time::sleep(Duration::from_millis(450)).await;
    a.set_script(vec![Reply::ok().delayed(250)]);
    let probe = {
        let client = client.clone();
        tokio::spawn(async move { client.decide(other_request("probe"), None).await })
    };
    tokio::time::sleep(Duration::from_millis(80)).await;
    let during = client.decide(other_request("during"), None).await;
    assert_eq!(decided_by(&during), Some("head"));
    assert_eq!(
        reasons(&during),
        vec![("lora".into(), SkipReason::ProbeInFlight)]
    );
    let probe = probe.await.unwrap();
    assert_eq!(decided_by(&probe), Some("lora"));
    assert_eq!(a.hits(), 1);

    // The probe succeeded: the breaker is closed again.
    a.set_script(vec![Reply::ok()]);
    let after = client.decide(other_request("after"), None).await;
    assert_eq!(decided_by(&after), Some("lora"));
    assert!(reasons(&after).is_empty());
}

#[tokio::test]
async fn a_failed_probe_opens_the_breaker_again() {
    let a = Fixture::start(vec![Reply::status(529, "overloaded")]).await;
    let b = Fixture::start(vec![Reply::ok()]).await;
    let mut c = config(vec![
        entry("lora", &a.url, "m1"),
        entry("head", &b.url, "m2"),
    ]);
    c.breaker_cooldown = Duration::from_millis(250);
    let client = DecideClient::new(c).unwrap();
    let first = client.decide(other_request("1"), None).await;
    assert_eq!(
        reasons(&first),
        vec![("lora".into(), SkipReason::Overloaded { status: 529 })]
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    let probe = client.decide(other_request("probe"), None).await;
    assert_eq!(
        reasons(&probe),
        vec![("lora".into(), SkipReason::Overloaded { status: 529 })]
    );
    let next = client.decide(other_request("next"), None).await;
    assert!(matches!(
        reasons(&next)[0],
        (ref e, SkipReason::BreakerOpen { .. }) if e == "lora"
    ));
    assert_eq!(a.hits(), 2);
}

#[tokio::test]
async fn identical_in_flight_calls_share_one_request() {
    let a = Fixture::start(vec![Reply::ok().delayed(200)]).await;
    let client = DecideClient::new(config(vec![entry("lora", &a.url, "m1")])).unwrap();
    let calls: Vec<_> = (0..5)
        .map(|_| {
            let client = client.clone();
            tokio::spawn(async move { client.decide(request(), None).await })
        })
        .collect();
    let mut shared = 0;
    for call in calls {
        let outcome = call.await.unwrap();
        assert_eq!(decided_by(&outcome), Some("lora"));
        if outcome.shared() {
            shared += 1;
        }
    }
    assert_eq!(a.hits(), 1);
    assert_eq!(shared, 4);

    // Once it has finished, the same request is asked afresh.
    let again = client.decide(request(), None).await;
    assert!(!again.shared());
    assert_eq!(a.hits(), 2);
}

#[tokio::test]
async fn a_rate_limit_is_waited_out_once_then_the_cascade_moves_on() {
    let a = Fixture::start(vec![
        Reply::status(429, "{}").header("Retry-After", "0.05"),
        Reply::ok(),
    ])
    .await;
    let b = Fixture::start(vec![Reply::ok()]).await;
    let client = DecideClient::new(config(vec![
        entry("lora", &a.url, "m1"),
        entry("head", &b.url, "m2"),
    ]))
    .unwrap();
    let outcome = client.decide(request(), None).await;
    assert_eq!(decided_by(&outcome), Some("lora"));
    assert_eq!(a.hits(), 2);

    a.set_script(vec![Reply::status(429, "{}").header("Retry-After", "0.05")]);
    let outcome = client.decide(other_request("rl"), None).await;
    assert_eq!(decided_by(&outcome), Some("head"));
    assert_eq!(
        reasons(&outcome),
        vec![(
            "lora".into(),
            SkipReason::RateLimited {
                retry_after_ms: Some(50)
            }
        )]
    );
    assert_eq!(a.hits(), 2);
    // Backpressure is not a fault: the breaker stays closed.
    a.set_script(vec![Reply::ok()]);
    let outcome = client.decide(other_request("rl2"), None).await;
    assert_eq!(decided_by(&outcome), Some("lora"));
}

#[tokio::test]
async fn a_chunked_reply_is_read() {
    let mut reply = Reply::ok();
    reply.chunked = true;
    let a = Fixture::start(vec![reply]).await;
    let client = DecideClient::new(config(vec![entry("lora", &a.url, "m1")])).unwrap();
    let outcome = client.decide(request(), None).await;
    assert_eq!(
        decided_by(&outcome),
        Some("lora"),
        "{:?}",
        reasons(&outcome)
    );
}

#[tokio::test]
async fn every_model_failing_abstains_with_the_whole_story() {
    let a = Fixture::start(vec![Reply::status(503, "warming")]).await;
    let b = Fixture::start(vec![Reply::status(401, "{}")]).await;
    let client = DecideClient::new(config(vec![
        entry("lora", &a.url, "m1"),
        entry("head", &b.url, "m2"),
    ]))
    .unwrap();
    let outcome = client.decide(request(), None).await;
    assert!(matches!(
        outcome,
        Outcome::Abstained {
            reason: AbstainReason::CascadeExhausted,
            ..
        }
    ));
    assert_eq!(
        reasons(&outcome),
        vec![
            ("lora".into(), SkipReason::Overloaded { status: 503 }),
            ("head".into(), SkipReason::Unauthorized { status: 401 }),
        ]
    );
}

#[test]
fn a_config_refuses_what_it_cannot_speak() {
    assert!(DecideClient::new(DecideConfig::new(vec![])).is_err());
    assert!(
        DecideClient::new(DecideConfig::new(vec![entry("x", "https://h/v1", "m")])).is_err(),
        "plain http only"
    );
    assert!(
        DecideClient::new(DecideConfig::new(vec![
            entry("x", "http://127.0.0.1:1/a", "m"),
            entry("x", "http://127.0.0.1:2/a", "m"),
        ]))
        .is_err(),
        "entry names are unique"
    );
}

// The mirror — a named entry asked beside the cascade on the same
// request, so two models answer one turn and the answers pair.

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[tokio::test]
async fn a_mirror_is_asked_beside_the_cascade_under_the_same_request_id() {
    let a = Fixture::start(vec![Reply::ok().delayed(150)]).await;
    let b = Fixture::start(vec![Reply::ok().delayed(150)]).await;
    let client = DecideClient::new(config(vec![
        entry("lora", &a.url, "m1"),
        entry("ane", &b.url, "m2"),
    ]))
    .unwrap();
    let started = Instant::now();
    let (outcome, mirrors) = client
        .decide_mirrored(
            request(),
            Some("turn-9-1".into()),
            Duration::from_secs(2),
            &names(&["ane"]),
            Duration::from_secs(2),
        )
        .await;
    let mirrors = mirrors.reports().await;
    // The cascade's answer is lora's, exactly as without the mirror.
    assert_eq!(decided_by(&outcome), Some("lora"));
    assert!(reasons(&outcome).is_empty());
    // The mirror answered too, on its own request, at the same time.
    assert_eq!(mirrors.len(), 1);
    assert_eq!(mirrors[0].entry, "ane");
    assert!(
        matches!(mirrors[0].result, MirrorResult::Decided(_)),
        "{:?}",
        mirrors[0].result
    );
    assert!(mirrors[0].elapsed >= Duration::from_millis(150));
    assert!(
        started.elapsed() < Duration::from_millis(290),
        "asked concurrently, not after: {:?}",
        started.elapsed()
    );
    assert_eq!((a.hits(), b.hits()), (1, 1));
    // Both requests carry the one request id.
    for fixture in [&a, &b] {
        let (head, _) = fixture.seen.lock().unwrap()[0].clone();
        assert!(
            head.to_ascii_lowercase().contains("x-request-id: turn-9-1"),
            "{head}"
        );
    }
}

#[tokio::test]
async fn a_mirror_with_an_open_breaker_is_dropped_never_queued() {
    let a = Fixture::start(vec![Reply::ok()]).await;
    let b = Fixture::start(vec![Reply::status(500, "boom")]).await;
    let mut c = config(vec![
        entry("lora", &a.url, "m1"),
        entry("ane", &b.url, "m2"),
    ]);
    c.breaker_cooldown = Duration::from_secs(60);
    let client = DecideClient::new(c).unwrap();
    let mirror = names(&["ane"]);
    // The first mirror fails with a fault, which opens ane's breaker.
    let (outcome, mirrors) = client
        .decide_mirrored(
            request(),
            None,
            Duration::from_secs(2),
            &mirror,
            Duration::from_secs(1),
        )
        .await;
    let mirrors = mirrors.reports().await;
    assert_eq!(decided_by(&outcome), Some("lora"));
    assert_eq!(
        mirrors[0].result,
        MirrorResult::Failed(SkipReason::ServerError { status: 500 })
    );
    assert_eq!(b.hits(), 1);
    // The next is dropped without a request, and the cascade is unchanged.
    let (outcome, mirrors) = client
        .decide_mirrored(
            other_request("2"),
            None,
            Duration::from_secs(2),
            &mirror,
            Duration::from_secs(1),
        )
        .await;
    let mirrors = mirrors.reports().await;
    assert_eq!(decided_by(&outcome), Some("lora"));
    assert!(
        matches!(
            mirrors[0].result,
            MirrorResult::Dropped(SkipReason::BreakerOpen { .. })
        ),
        "{:?}",
        mirrors[0].result
    );
    assert_eq!(mirrors[0].elapsed, Duration::ZERO);
    assert_eq!(b.hits(), 1, "a dropped mirror sends nothing");
    // A name the cascade lacks is dropped, never an error.
    let (_, mirrors) = client
        .decide_mirrored(
            other_request("3"),
            None,
            Duration::from_secs(2),
            &names(&["head"]),
            Duration::from_secs(1),
        )
        .await;
    let mirrors = mirrors.reports().await;
    assert_eq!(
        mirrors[0].result,
        MirrorResult::Dropped(SkipReason::NotTried)
    );
}

#[tokio::test]
async fn a_mirror_the_cascade_reaches_is_asked_once_and_reused() {
    let a = Fixture::start(vec![Reply::status(404, "no such model")]).await;
    let b = Fixture::start(vec![Reply::ok().delayed(100)]).await;
    let client = DecideClient::new(config(vec![
        entry("lora", &a.url, "m1"),
        entry("ane", &b.url, "m2"),
    ]))
    .unwrap();
    let (outcome, mirrors) = client
        .decide_mirrored(
            request(),
            Some("turn-4-1".into()),
            Duration::from_secs(2),
            &names(&["ane"]),
            Duration::from_secs(2),
        )
        .await;
    let mirrors = mirrors.reports().await;
    // lora was rejected, so the cascade fell to ane — and took the mirror's
    // answer instead of asking again.
    assert_eq!(decided_by(&outcome), Some("ane"));
    assert_eq!(
        reasons(&outcome),
        vec![("lora".into(), SkipReason::ModelRejected { status: 404 })]
    );
    assert_eq!(mirrors[0].result, MirrorResult::Reused);
    assert_eq!(b.hits(), 1, "asked once");
}

#[tokio::test]
async fn a_mirror_runs_to_its_own_timeout_not_the_cascades_budget() {
    let a = Fixture::start(vec![Reply::ok()]).await;
    let b = Fixture::start(vec![Reply::ok().delayed(600)]).await;
    let client = DecideClient::new(config(vec![
        entry("lora", &a.url, "m1"),
        entry("ane", &b.url, "m2"),
    ]))
    .unwrap();
    // A 300 ms budget for the turn; the mirror has 2 s and answers at 600 ms.
    let started = Instant::now();
    let (outcome, mirrors) = client
        .decide_mirrored(
            request(),
            None,
            Duration::from_millis(300),
            &names(&["ane"]),
            Duration::from_secs(2),
        )
        .await;
    // The cascade's answer comes back without waiting for the mirror.
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "{:?}",
        started.elapsed()
    );
    let mirrors = mirrors.reports().await;
    assert_eq!(decided_by(&outcome), Some("lora"));
    assert!(matches!(mirrors[0].result, MirrorResult::Decided(_)));
    assert!(mirrors[0].elapsed >= Duration::from_millis(600));
    // Its own timeout running out is a timeout (a fault), not the turn's deadline.
    let (_, mirrors) = client
        .decide_mirrored(
            other_request("t"),
            None,
            Duration::from_secs(2),
            &names(&["ane"]),
            Duration::from_millis(200),
        )
        .await;
    let mirrors = mirrors.reports().await;
    assert_eq!(mirrors[0].result, MirrorResult::Failed(SkipReason::Timeout));
}
