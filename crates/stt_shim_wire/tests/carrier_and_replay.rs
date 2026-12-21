//! Shared carrier behind ShimMapper, loopback rule for ws:// and http://, and worker_replay client.

use std::time::Duration;

use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::{json, Value};
use stt_shim_wire::{
    carrier::{serve, CarrierConfig, CarrierOut, ShimMapper},
    loopback::{
        check_http_upstream, check_ws_upstream, parse_http_upstream, parse_loopback_url,
        parse_ws_upstream, LoopbackUrl, UpstreamUrlError,
    },
    wire,
    worker_replay::{parse_wav, replay_samples, to_wire, ReplayConfig, RATE_HZ},
};
use tokio::{net::TcpListener, sync::mpsc, time::timeout};
use tokio_tungstenite::{accept_async, connect_async, tungstenite::Message};

const WAIT: Duration = Duration::from_secs(5);

struct FakeMapper {
    utterance_id: u32,
}

impl FakeMapper {
    fn new() -> Self {
        Self { utterance_id: 1 }
    }
}

impl ShimMapper for FakeMapper {
    fn on_connect(&mut self) -> Vec<CarrierOut> {
        vec![CarrierOut::UpstreamText(
            json!({"type": "hello", "proto": "fake"}).to_string(),
        )]
    }

    fn on_worker_audio(&mut self, bytes: &[u8]) -> Vec<CarrierOut> {
        vec![CarrierOut::UpstreamBinary(bytes.to_vec())]
    }

    fn on_worker_text(&mut self, text: &str) -> Vec<CarrierOut> {
        let Ok(v) = serde_json::from_str::<Value>(text) else {
            return Vec::new();
        };
        match v["type"].as_str() {
            Some("getstatus") => vec![CarrierOut::WorkerText(wire::ready("fake ready"))],
            Some("stop") => vec![CarrierOut::UpstreamText(
                json!({"type": "reset"}).to_string(),
            )],
            _ => Vec::new(),
        }
    }

    fn on_upstream_text(&mut self, text: &str) -> Vec<CarrierOut> {
        let Ok(v) = serde_json::from_str::<Value>(text) else {
            return Vec::new();
        };
        match v["type"].as_str() {
            Some("delta") => vec![
                CarrierOut::WorkerText(wire::status("speech start", self.utterance_id)),
                CarrierOut::WorkerText(wire::interim(
                    v["text"].as_str().unwrap_or_default(),
                    self.utterance_id,
                )),
            ],
            Some("done") => {
                let id = self.utterance_id;
                self.utterance_id += 1;
                vec![
                    CarrierOut::WorkerText(wire::status("speech end", id)),
                    CarrierOut::WorkerText(wire::final_text(
                        v["text"].as_str().unwrap_or_default(),
                        id,
                    )),
                ]
            }
            _ => Vec::new(),
        }
    }

    fn on_upstream_binary(&mut self, bytes: &[u8]) -> Vec<CarrierOut> {
        vec![CarrierOut::WorkerText(wire::ready(&format!(
            "bin:{}",
            bytes.len()
        )))]
    }
}

#[derive(Debug)]
enum SeenUpstream {
    Text(Value),
    Binary(usize),
}

async fn spawn_fake_upstream() -> (String, mpsc::UnboundedReceiver<SeenUpstream>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut ws = accept_async(stream).await.unwrap();
        let mut answered = false;
        while let Some(Ok(msg)) = ws.next().await {
            match msg {
                Message::Text(text) => {
                    let v: Value = serde_json::from_str(&text).unwrap();
                    let _ = tx.send(SeenUpstream::Text(v));
                }
                Message::Binary(bytes) => {
                    let _ = tx.send(SeenUpstream::Binary(bytes.len()));
                    if !answered {
                        answered = true;
                        ws.send(Message::Text(
                            json!({"type": "delta", "text": "Testing"}).to_string(),
                        ))
                        .await
                        .unwrap();
                        ws.send(Message::Binary(vec![1, 2, 3])).await.unwrap();
                        ws.send(Message::Text(
                            json!({"type": "done", "text": "Testing one two."}).to_string(),
                        ))
                        .await
                        .unwrap();
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
    });
    (format!("ws://{addr}/fake"), rx)
}

#[tokio::test]
async fn carrier_drives_shim_mapper_fake_end_to_end() {
    let (upstream, mut seen) = spawn_fake_upstream().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let shim_addr = listener.local_addr().unwrap();
    let cfg = CarrierConfig::new("fake-shim", "fake upstream", &upstream).unwrap();
    tokio::spawn(serve(listener, cfg, FakeMapper::new));

    let (mut gateway, _) = timeout(WAIT, connect_async(format!("ws://{shim_addr}/stt")))
        .await
        .unwrap()
        .unwrap();
    gateway
        .send(Message::Text(json!({"type": "getstatus"}).to_string()))
        .await
        .unwrap();
    gateway.send(Message::Binary(vec![0u8; 16])).await.unwrap();
    gateway
        .send(Message::Text(json!({"type": "stop"}).to_string()))
        .await
        .unwrap();

    let mut frames = Vec::new();
    while frames.len() < 6 {
        let Message::Text(text) = timeout(WAIT, gateway.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap()
        else {
            continue;
        };
        frames.push(serde_json::from_str::<Value>(&text).unwrap());
    }
    assert_eq!(
        frames,
        [
            json!({"type": "status", "message": "fake ready"}),
            json!({"type": "status", "message": "speech start", "utteranceId": 1}),
            json!({"type": "interim", "text": "Testing", "utteranceId": 1}),
            json!({"type": "status", "message": "bin:3"}),
            json!({"type": "status", "message": "speech end", "utteranceId": 1}),
            json!({"type": "final", "text": "Testing one two.", "utteranceId": 1}),
        ]
    );

    assert!(matches!(
        timeout(WAIT, seen.recv()).await.unwrap().unwrap(),
        SeenUpstream::Text(v) if v == json!({"type": "hello", "proto": "fake"})
    ));
    assert!(matches!(
        timeout(WAIT, seen.recv()).await.unwrap().unwrap(),
        SeenUpstream::Binary(16)
    ));
    assert!(matches!(
        timeout(WAIT, seen.recv()).await.unwrap().unwrap(),
        SeenUpstream::Text(v) if v == json!({"type": "reset"})
    ));
}

#[tokio::test]
async fn carrier_refuses_gateway_when_upstream_is_down() {
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let closed_addr = closed.local_addr().unwrap();
    drop(closed);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let shim_addr = listener.local_addr().unwrap();
    let cfg = CarrierConfig::new(
        "fake-shim",
        "fake upstream",
        &format!("ws://{closed_addr}/fake"),
    )
    .unwrap();
    tokio::spawn(serve(listener, cfg, FakeMapper::new));

    let res = timeout(WAIT, connect_async(format!("ws://{shim_addr}/stt")))
        .await
        .unwrap();
    assert!(res.is_err());
}

#[test]
fn loopback_validates_http_and_ws_edge_cases() {
    assert_eq!(
        parse_http_upstream("http://[::1]:8080/base/").unwrap(),
        LoopbackUrl {
            host: "::1",
            port: Some(8080),
            path_and_query: "/base/",
        }
    );
    assert_eq!(
        parse_http_upstream("http://127.0.0.42").unwrap(),
        LoopbackUrl {
            host: "127.0.0.42",
            port: None,
            path_and_query: "",
        }
    );
    assert_eq!(
        parse_ws_upstream("ws://localhost:8090/stream?lang=en").unwrap(),
        LoopbackUrl {
            host: "localhost",
            port: Some(8090),
            path_and_query: "/stream?lang=en",
        }
    );
    assert_eq!(
        check_http_upstream("http://[0:0:0:0:0:0:0:1]:8080/v1"),
        Ok(())
    );
    assert_eq!(check_ws_upstream("ws://127.255.255.254:65535"), Ok(()));

    for bad_scheme in [
        "https://127.0.0.1:8080",
        "ws://127.0.0.1:8080",
        "http://127.0.0.1:8080/v1#frag",
        "http://127.0.0.1:8080/v1\r\nX-Hdr: 1",
        "http://127.0.0.1:8080/v1\u{202e}x",
    ] {
        assert!(
            matches!(
                parse_http_upstream(bad_scheme),
                Err(UpstreamUrlError::WrongScheme { scheme: "http", .. })
            ),
            "expected WrongScheme for {bad_scheme:?}"
        );
    }

    for bad_host in [
        "http://",
        "http://:8080",
        "http://user:pass@127.0.0.1:8080/v1",
        "http://127.0.0.1:@evil.test/v1",
        "http://[::1]@evil.test/v1",
        "http://[::1]tail/v1",
        "http://[::1]:0/v1",
        "http://127.0.0.1:0/v1",
        "http://127.0.0.1:65536/v1",
        "http://127.0.0.1:+80/v1",
        "http://127.0.0.1\\@evil.test/v1",
        "http://[::ffff:127.0.0.1]:8080/v1",
        "http://10.20.0.5:8080/v1",
        "http://169.254.169.254/latest",
        "http://192.168.1.10:8080/v1",
        "http://example.com:8080/v1",
        "http://[fe80::1]:8080/v1",
        "http://::1/v1",
    ] {
        assert!(
            matches!(
                parse_http_upstream(bad_host),
                Err(UpstreamUrlError::NotLoopback { .. })
            ),
            "expected NotLoopback for {bad_host:?}"
        );
    }

    let err = parse_loopback_url(
        "https://user:sk-secret123456@10.20.0.1/v1?token=abc",
        "http",
    )
    .unwrap_err()
    .to_string();
    assert!(!err.contains("sk-secret123456"));
    assert!(!err.contains("token=abc"));
}

fn make_wav(sample_rate: u32, samples: &[i16]) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36 + data_bytes;
    let mut out = Vec::with_capacity((44 + data_bytes) as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[tokio::test]
async fn worker_replay_parses_wav_and_drives_carrier_fake() {
    let wav = make_wav(16_000, &[0, 16_384, -16_384, 0]);
    let (samples, rate) = parse_wav(&wav).unwrap();
    assert_eq!(rate, 16_000);
    assert_eq!(samples, [0, 16_384, -16_384, 0]);
    assert_eq!(to_wire(&samples, rate).len(), 4 * RATE_HZ / 16_000);
    assert!(parse_wav(b"not a wav").is_err());
    assert!(parse_wav(&make_wav(0, &[1, 2])).is_err());

    let (upstream, _seen) = spawn_fake_upstream().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let shim_addr = listener.local_addr().unwrap();
    let cfg = CarrierConfig::new("fake-shim", "fake upstream", &upstream).unwrap();
    tokio::spawn(serve(listener, cfg, FakeMapper::new));

    let config = ReplayConfig {
        lead: Duration::ZERO,
        tail: Duration::ZERO,
        wait: Duration::from_secs(3),
        quiet_window: Duration::from_millis(500),
    };
    let row = replay_samples(
        &format!("ws://{shim_addr}/stt"),
        "clip.wav",
        &samples,
        rate,
        config,
    )
    .await
    .unwrap();
    assert_eq!(row["file"], "clip.wav");
    assert_eq!(row["text"], "Testing one two.");
    assert_eq!(row["utterances"], 1);
    assert_eq!(row["partials"], 1);
    assert_eq!(row["errors"], json!([]));
    assert_eq!(row["interims"].as_array().unwrap().len(), 1);
    assert_eq!(row["finals"].as_array().unwrap().len(), 1);
    assert!(row["first_partial_ms"].is_f64());
    assert!(row["first_speech_start_ms"].is_f64());

    assert!(replay_samples(
        "ws://192.168.1.20:10230/stt",
        "clip.wav",
        &samples,
        rate,
        config,
    )
    .await
    .is_err());
}

/// A worker that holds every event back for `hold` after its first audio frame, then speaks one utterance.
async fn spawn_slow_worker(hold: Duration) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut ws = accept_async(stream).await.unwrap();
        let mut answered = false;
        while let Some(Ok(msg)) = ws.next().await {
            match msg {
                Message::Binary(_) if !answered => {
                    answered = true;
                    tokio::time::sleep(hold).await;
                    for event in [
                        json!({"type": "status", "message": "speech start", "utteranceId": 1}),
                        json!({"type": "interim", "text": "late", "utteranceId": 1}),
                        json!({"type": "final", "text": "late words", "utteranceId": 1}),
                    ] {
                        ws.send(Message::Text(event.to_string())).await.unwrap();
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
    });
    format!("ws://{addr}/slow")
}

/// RPL1: an empty `seen` is not quiet, so a worker slower than `quiet_window` still gets heard.
#[tokio::test]
async fn replay_samples_waits_for_the_first_event_past_the_quiet_window() {
    let url = spawn_slow_worker(Duration::from_millis(600)).await;
    let config = ReplayConfig {
        lead: Duration::ZERO,
        tail: Duration::ZERO,
        wait: Duration::from_secs(5),
        quiet_window: Duration::from_millis(100),
    };
    let row = replay_samples(&url, "slow.wav", &[0, 1000, -1000, 0], 24_000, config)
        .await
        .unwrap();
    assert_eq!(row["text"], "late words");
    assert_eq!(row["utterances"], 1);
}

/// RPL1: a worker that never speaks still ends at the overall deadline, not before and not never.
#[tokio::test]
async fn replay_samples_ends_at_the_deadline_when_the_worker_never_speaks() {
    let url = spawn_slow_worker(Duration::from_secs(30)).await;
    let config = ReplayConfig {
        lead: Duration::ZERO,
        tail: Duration::ZERO,
        wait: Duration::from_millis(700),
        quiet_window: Duration::from_millis(100),
    };
    let began = std::time::Instant::now();
    let row = replay_samples(&url, "mute.wav", &[0, 1000, -1000, 0], 24_000, config)
        .await
        .unwrap();
    assert_eq!(row["text"], "");
    assert!(
        began.elapsed() >= Duration::from_millis(600),
        "{:?}",
        began.elapsed()
    );
    assert!(began.elapsed() < Duration::from_secs(5));
}
