//! (the sheet's Persona and Voice picks on the native session): `set_profile` changes the persona
//! and voice the next `start_session` asks for, with nothing dropped or dialed by itself; the pick's `end_session` and
//! `reconnect` then make the gateway start the session with them.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::io::DuplexStream;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;
use vulpine_client::protocol::PROTOCOL_VERSION;
use vulpine_client::{
    BoxedIo, ClientConfig, ClientEvent, DialFuture, Dialer, GatewayClient, SessionRequest,
};

const URL: &str = "ws://gateway.test:8780";

/// A dialer that refuses while `open` is false and hands the gateway's end of a pipe over when it is true.
struct Net {
    open: Arc<AtomicBool>,
    dials: Arc<AtomicUsize>,
    incoming: UnboundedReceiver<DuplexStream>,
}

fn net() -> (Dialer, Net) {
    let (open, dials) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicUsize::new(0)),
    );
    let (accepted, incoming) = unbounded_channel();
    let (is_open, count) = (Arc::clone(&open), Arc::clone(&dials));
    let dialer: Dialer = Arc::new(move |_url: String| {
        count.fetch_add(1, Ordering::Relaxed);
        let (is_open, accepted) = (Arc::clone(&is_open), accepted.clone());
        Box::pin(async move {
            if !is_open.load(Ordering::Relaxed) {
                return Err(std::io::Error::other("nothing answers"));
            }
            let (client, gateway) = tokio::io::duplex(1 << 16);
            accepted.send(gateway).map_err(|error| {
                std::io::Error::other(format!("the fake gateway is gone ({error})"))
            })?;
            Ok(Box::new(client) as BoxedIo)
        }) as DialFuture
    });
    (
        dialer,
        Net {
            open,
            dials,
            incoming,
        },
    )
}

impl Net {
    /// The gateway's side of one bind, then the socket.
    /// `generation`: a resumed bind must carry a higher lease generation than the stored receipt's.
    async fn bind(&mut self, generation: u64) -> tokio_tungstenite::WebSocketStream<BoxedIo> {
        let stream = self.incoming.recv().await.expect("a dial");
        let mut ws = accept_async(Box::new(stream) as BoxedIo).await.unwrap();
        let hello = json!({"type": "hello", "protocol_version": PROTOCOL_VERSION, "binary_audio": true,
            "features": ["get_state"]});
        ws.send(Message::Text(hello.to_string())).await.unwrap();
        loop {
            if let Message::Text(_) = ws.next().await.expect("socket open").expect("a frame") {
                break;
            }
        }
        let accepted = json!({"type": "capabilities_accepted",
            "owner": {"owner_id": "o1", "resume_token": "tok1", "lease_generation": generation},
            "input_sample_rate_hz": 24_000, "input_channels": 1, "binary_audio": false,
            "features": ["get_state"]});
        ws.send(Message::Text(accepted.to_string())).await.unwrap();
        ws
    }
}

async fn within<T>(what: &str, step: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(30), step)
        .await
        .unwrap_or_else(|_| panic!("stuck at: {what}"))
}

async fn until_bound(events: &mut UnboundedReceiver<ClientEvent>) {
    loop {
        if let ClientEvent::Bound { .. } = events.recv().await.expect("worker alive") {
            return;
        }
    }
}

/// The next text frame the client sends, as JSON.
async fn next_control(ws: &mut tokio_tungstenite::WebSocketStream<BoxedIo>) -> Value {
    loop {
        if let Message::Text(text) = ws.next().await.expect("socket open").expect("a frame") {
            return serde_json::from_str(&text).expect("json");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_picked_persona_and_voice_ride_the_next_start_session_and_nothing_is_dialed_for_them() {
    let (dialer, mut net) = net();
    net.open.store(true, Ordering::Relaxed);
    let mut config = ClientConfig::ui(URL, "profile");
    config.session = Some(SessionRequest::agent("fox9"));
    let (client, mut streams) = GatewayClient::spawn_with_dialer(config, dialer).unwrap();
    let mut ws = within("first bind", net.bind(1)).await;
    within("bound", until_bound(&mut streams.events)).await;
    let first = within("first start_session", next_control(&mut ws)).await;
    assert_eq!(first["type"], "start_session");
    assert_eq!(first["persona"], Value::Null, "no pick yet");

    client
        .set_profile(Some("alex-grant".into()), Some("onyx-daniel".into()))
        .unwrap();
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(
        net.dials.load(Ordering::Relaxed),
        1,
        "a pick alone dials nothing"
    );

    client.reconnect().unwrap();
    let mut ws = within("second bind", net.bind(2)).await;
    within("bound again", until_bound(&mut streams.events)).await;
    let second = within("second start_session", next_control(&mut ws)).await;
    assert_eq!(second["type"], "start_session");
    assert_eq!(second["persona"], "alex-grant");
    assert_eq!(second["voice"], "onyx-daniel");
    assert_eq!(second["agent"], "fox9", "the rest of the request stands");
    client.shutdown().unwrap();
}

/// (after): a failover's `model_changed` (`sticky: false`), or an older gateway's with no
/// `sticky`, never becomes the model a reconnect asks for: this client keeps only what its caller set (Client Core's
/// `failoverPin.test.ts` cases, which pin the model in TypeScript; there is no pin to fix here, and this keeps it so).
#[tokio::test(start_paused = true)]
async fn a_model_changed_never_moves_the_model_a_reconnect_asks_for() {
    for (label, changed, explicit) in [
        (
            "a failover",
            json!({"type": "model_changed", "model": "anthropic/claude-sonnet-5-5", "sticky": false}),
            None,
        ),
        (
            "an absent sticky",
            json!({"type": "model_changed", "model": "anthropic/claude-sonnet-5-5"}),
            None,
        ),
        (
            "a failover after an explicit pin",
            json!({"type": "model_changed", "model": "anthropic/claude-sonnet-5-5", "sticky": false}),
            Some("openai-codex/gpt-6-luna"),
        ),
    ] {
        let (dialer, mut net) = net();
        net.open.store(true, Ordering::Relaxed);
        let mut config = ClientConfig::ui(URL, "stk1");
        config.session = Some(SessionRequest {
            model: explicit.map(str::to_owned),
            ..SessionRequest::agent("fox9")
        });
        let (client, mut streams) = GatewayClient::spawn_with_dialer(config, dialer).unwrap();
        let mut ws = within("first bind", net.bind(1)).await;
        within("bound", until_bound(&mut streams.events)).await;
        let first = within("first start_session", next_control(&mut ws)).await;
        assert_eq!(first["model"], json!(explicit), "{label}: the caller's own");

        ws.send(Message::Text(changed.to_string())).await.unwrap();
        tokio::time::sleep(Duration::from_secs(1)).await;
        client.reconnect().unwrap();
        let mut ws = within("second bind", net.bind(2)).await;
        within("bound again", until_bound(&mut streams.events)).await;
        let second = within("second start_session", next_control(&mut ws)).await;
        assert_eq!(
            second["model"],
            json!(explicit),
            "{label}: a reconnect sends the caller's model, never the one the gateway announced"
        );
        client.shutdown().unwrap();
    }
}
