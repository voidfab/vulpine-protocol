use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::io::DuplexStream;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::Message;
use vulpine_client::protocol::{link_close, PROTOCOL_VERSION};
use vulpine_client::{
    BoxedIo, ClientConfig, ClientEvent, ConnectionState, DialFuture, Dialer, DisconnectReason,
    GatewayClient, LinkRefusedReason,
};

const URL: &str = "ws://gateway.test:8780";

struct FakeNet {
    dials: Arc<AtomicUsize>,
    incoming: UnboundedReceiver<DuplexStream>,
}

fn net() -> (Dialer, FakeNet) {
    let dials = Arc::new(AtomicUsize::new(0));
    let (tx, incoming) = unbounded_channel();
    let count = Arc::clone(&dials);
    let dialer: Dialer = Arc::new(move |_url: String| {
        count.fetch_add(1, Ordering::Relaxed);
        let tx = tx.clone();
        Box::pin(async move {
            let (client, gateway) = tokio::io::duplex(1 << 16);
            tx.send(gateway)
                .map_err(|e| std::io::Error::other(format!("fake net gone: {e}")))?;
            Ok(Box::new(client) as BoxedIo)
        }) as DialFuture
    });
    (dialer, FakeNet { dials, incoming })
}

impl FakeNet {
    async fn accept(&mut self) -> tokio_tungstenite::WebSocketStream<BoxedIo> {
        let stream = self.incoming.recv().await.expect("dial");
        accept_async(Box::new(stream) as BoxedIo).await.unwrap()
    }

    async fn bind(&mut self, generation: u64) -> tokio_tungstenite::WebSocketStream<BoxedIo> {
        let mut ws = self.accept().await;
        let hello = json!({
            "type": "hello",
            "protocol_version": PROTOCOL_VERSION,
            "binary_audio": true,
            "features": ["get_state"],
        });
        ws.send(Message::Text(hello.to_string())).await.unwrap();
        loop {
            if let Message::Text(_) = ws.next().await.expect("open").expect("frame") {
                break;
            }
        }
        let accepted = json!({
            "type": "capabilities_accepted",
            "owner": {"owner_id": "o1", "resume_token": "tok1", "lease_generation": generation},
            "input_sample_rate_hz": 24_000,
            "input_channels": 1,
            "binary_audio": false,
            "features": ["get_state"],
        });
        ws.send(Message::Text(accepted.to_string())).await.unwrap();
        ws
    }
}

fn close_frame(code: u16, reason: &'static str) -> Message {
    Message::Close(Some(CloseFrame {
        code: CloseCode::from(code),
        reason: reason.into(),
    }))
}

async fn until_bound(events: &mut UnboundedReceiver<ClientEvent>) {
    loop {
        if let ClientEvent::Bound { .. } = events.recv().await.expect("worker") {
            return;
        }
    }
}

async fn until_held(client: &GatewayClient) {
    let mut state = client.watch_state();
    state
        .wait_for(|s| *s == ConnectionState::Held)
        .await
        .expect("worker");
}

async fn next_reconnect_delay(events: &mut UnboundedReceiver<ClientEvent>) -> Duration {
    loop {
        if let ClientEvent::ReconnectScheduled { delay } = events.recv().await.expect("worker") {
            return delay;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn two_auth_refusals_stand_down_and_resume_on_network_online() {
    let (dialer, mut net) = net();
    let mut cfg = ClientConfig::ui(URL, "close-policy-auth");
    cfg.backoff = cfg.backoff.exact();
    let (client, mut streams) = GatewayClient::spawn_with_dialer(cfg, dialer).unwrap();

    let mut ws1 = net.accept().await;
    ws1.send(close_frame(link_close::UNAUTHORIZED, "token revoked"))
        .await
        .unwrap();
    assert_eq!(
        next_reconnect_delay(&mut streams.events).await,
        Duration::from_secs(1)
    );
    assert!(client.refused().is_none());

    let mut ws2 = net.accept().await;
    ws2.send(close_frame(link_close::FORBIDDEN, "access denied"))
        .await
        .unwrap();
    until_held(&client).await;
    let refused = client.refused().expect("refused stand-down");
    assert_eq!(refused.code, link_close::FORBIDDEN);
    assert_eq!(refused.reason, LinkRefusedReason::Forbidden);
    assert_eq!(refused.detail, "access denied");
    assert_eq!(refused.refusals, 2);
    assert!(refused.retry_on_online);

    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(net.dials.load(Ordering::Relaxed), 2);

    client.network_online().unwrap();
    let _ws3 = net.bind(1).await;
    until_bound(&mut streams.events).await;
    assert!(client.refused().is_none());
    client.shutdown().unwrap();
}

#[tokio::test(start_paused = true)]
async fn superseded_stands_down_immediately_while_write_stalled_retries() {
    let (dialer, mut net) = net();
    let mut cfg = ClientConfig::ui(URL, "close-policy-superseded");
    cfg.backoff = cfg.backoff.exact();
    let (client, mut streams) = GatewayClient::spawn_with_dialer(cfg, dialer).unwrap();

    // 4409 with reason "write_stalled" must NOT stand down.
    let mut ws1 = net.accept().await;
    ws1.send(close_frame(
        link_close::WRITE_STALLED,
        link_close::WRITE_STALLED_REASON,
    ))
    .await
    .unwrap();
    assert_eq!(
        next_reconnect_delay(&mut streams.events).await,
        Duration::from_secs(1)
    );
    assert!(client.refused().is_none());

    // 4409 with reason "superseded" stands down immediately.
    let mut ws2 = net.accept().await;
    ws2.send(close_frame(
        link_close::SUPERSEDED,
        "superseded by newer client",
    ))
    .await
    .unwrap();
    until_held(&client).await;
    let refused = client.refused().expect("superseded stand-down");
    assert_eq!(refused.code, link_close::SUPERSEDED);
    assert_eq!(refused.reason, LinkRefusedReason::Superseded);
    assert_eq!(refused.refusals, 1);
    assert!(refused.retry_on_online);

    tokio::time::sleep(Duration::from_secs(300)).await;
    assert_eq!(net.dials.load(Ordering::Relaxed), 2);

    client.network_online().unwrap();
    let _ws3 = net.bind(1).await;
    until_bound(&mut streams.events).await;
    client.shutdown().unwrap();
}

#[tokio::test(start_paused = true)]
async fn protocol_mismatch_4426_ignores_network_online_until_explicit_reconnect() {
    let (dialer, mut net) = net();
    let mut cfg = ClientConfig::ui(URL, "close-policy-4426");
    cfg.backoff = cfg.backoff.exact();
    let (client, mut streams) = GatewayClient::spawn_with_dialer(cfg, dialer).unwrap();

    let mut ws1 = net.accept().await;
    ws1.send(close_frame(
        link_close::PROTOCOL_MISMATCH,
        link_close::PROTOCOL_MISMATCH_REASON,
    ))
    .await
    .unwrap();
    until_held(&client).await;
    let refused = client.refused().expect("fatal 4426 stand-down");
    assert_eq!(refused.code, link_close::PROTOCOL_MISMATCH);
    assert_eq!(refused.reason, LinkRefusedReason::ProtocolMismatch);
    assert!(!refused.retry_on_online);

    client.network_online().unwrap();
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(net.dials.load(Ordering::Relaxed), 1);

    client.reconnect().unwrap();
    let _ws2 = net.bind(1).await;
    until_bound(&mut streams.events).await;
    assert!(client.refused().is_none());
    client.shutdown().unwrap();
}

#[tokio::test(start_paused = true)]
async fn rate_limited_retries_and_resets_consecutive_auth_refusals() {
    let (dialer, mut net) = net();
    let mut cfg = ClientConfig::ui(URL, "close-policy-4429");
    cfg.backoff = cfg.backoff.exact();
    let (client, mut streams) = GatewayClient::spawn_with_dialer(cfg, dialer).unwrap();

    let mut ws1 = net.accept().await;
    ws1.send(close_frame(link_close::UNAUTHORIZED, "unauthorized"))
        .await
        .unwrap();
    assert_eq!(
        next_reconnect_delay(&mut streams.events).await,
        Duration::from_secs(1)
    );

    // A 4429 between two 4401s resets consecutive_refusals back to 0.
    let mut ws2 = net.accept().await;
    ws2.send(close_frame(link_close::RATE_LIMITED, "rate_limited"))
        .await
        .unwrap();
    assert_eq!(
        next_reconnect_delay(&mut streams.events).await,
        Duration::from_millis(1500)
    );

    let mut ws3 = net.accept().await;
    ws3.send(close_frame(link_close::UNAUTHORIZED, "unauthorized"))
        .await
        .unwrap();
    assert_eq!(
        next_reconnect_delay(&mut streams.events).await,
        Duration::from_millis(2250)
    );
    assert!(client.refused().is_none());
    client.shutdown().unwrap();
}

#[tokio::test(start_paused = true)]
async fn short_bind_keeps_backoff_climbing_and_30s_bind_resets_it() {
    let (dialer, mut net) = net();
    let mut cfg = ClientConfig::ui(URL, "close-policy-uptime");
    cfg.backoff = cfg.backoff.exact();
    cfg.liveness.probe_idle = Duration::ZERO;
    let (client, mut streams) = GatewayClient::spawn_with_dialer(cfg, dialer).unwrap();

    // First bind drops after 2 s (< 30 s): schedules 1 s (next step 1.5 s).
    let mut ws1 = net.bind(1).await;
    until_bound(&mut streams.events).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    ws1.send(close_frame(1000, "flapped")).await.unwrap();
    assert_eq!(
        next_reconnect_delay(&mut streams.events).await,
        Duration::from_secs(1)
    );

    // Second bind drops after 2 s (< 30 s): backoff did NOT reset, so 1.5 s.
    let mut ws2 = net.bind(2).await;
    until_bound(&mut streams.events).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    ws2.send(close_frame(1000, "flapped")).await.unwrap();
    assert_eq!(
        next_reconnect_delay(&mut streams.events).await,
        Duration::from_millis(1500)
    );

    // Third bind survives 30 s, then drops: backoff resets to 1 s.
    let mut ws3 = net.bind(3).await;
    until_bound(&mut streams.events).await;
    tokio::time::sleep(Duration::from_secs(30)).await;
    ws3.send(close_frame(1000, "clean")).await.unwrap();
    loop {
        if let ClientEvent::Disconnected {
            reason: DisconnectReason::Closed {
                code: Some(1000), ..
            },
        } = streams.events.recv().await.expect("worker")
        {
            break;
        }
    }
    assert_eq!(
        next_reconnect_delay(&mut streams.events).await,
        Duration::from_secs(1)
    );
    client.shutdown().unwrap();
}
