//! A gateway that answers the hello
//! `update_needed` holds the native carrier, as the page's Client Core holds (versionFloor.ts): the answer reaches the
//! shell as a server event, the unadmitted socket is closed, and nothing is dialed again until `reconnect()` (the
//! card's Try again) or `shutdown()`. Before this the frame was "an event before owner admission": a protocol close and
//! the backoff's redial, every one of which met the same answer.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::io::DuplexStream;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;
use vulpine_client::protocol::{ServerEvent, UpdateSide, PROTOCOL_VERSION};
use vulpine_client::{
    BoxedIo, ClientConfig, ClientEvent, ConnectionState, DialFuture, Dialer, DisconnectReason,
    GatewayClient,
};

const URL: &str = "ws://gateway.test:8780";

fn net() -> (Dialer, Arc<AtomicUsize>, UnboundedReceiver<DuplexStream>) {
    let dials = Arc::new(AtomicUsize::new(0));
    let (accepted, incoming) = unbounded_channel();
    let count = Arc::clone(&dials);
    let dialer: Dialer = Arc::new(move |_url: String| {
        count.fetch_add(1, Ordering::Relaxed);
        let accepted = accepted.clone();
        Box::pin(async move {
            let (client, gateway) = tokio::io::duplex(1 << 16);
            accepted.send(gateway).map_err(|error| {
                std::io::Error::other(format!("the fake gateway is gone ({error})"))
            })?;
            Ok(Box::new(client) as BoxedIo)
        }) as DialFuture
    });
    (dialer, dials, incoming)
}

/// The gateway's side of a hello: its own hello, then the client's, then `answer`.
async fn answer(
    incoming: &mut UnboundedReceiver<DuplexStream>,
    answer: serde_json::Value,
) -> WebSocketStream<BoxedIo> {
    let stream = incoming.recv().await.expect("a dial");
    let mut ws = accept_async(Box::new(stream) as BoxedIo).await.unwrap();
    let hello = json!({"type": "hello", "protocol_version": PROTOCOL_VERSION, "binary_audio": true,
        "features": ["get_state"]});
    ws.send(Message::Text(hello.to_string())).await.unwrap();
    loop {
        if let Message::Text(_) = ws.next().await.expect("socket open").expect("a frame") {
            break;
        }
    }
    ws.send(Message::Text(answer.to_string())).await.unwrap();
    ws
}

fn update_needed() -> serde_json::Value {
    json!({"type": "update_needed", "side": "client", "product": "glyph", "version": "0.1.7",
        "floor": "0.1.9", "update_via": "sparkle"})
}

fn accepted() -> serde_json::Value {
    json!({"type": "capabilities_accepted",
        "owner": {"owner_id": "o1", "resume_token": "tok1", "lease_generation": 1},
        "input_sample_rate_hz": 24_000, "input_channels": 1, "binary_audio": false,
        "features": ["get_state"]})
}

async fn within<T>(what: &str, step: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(30), step)
        .await
        .unwrap_or_else(|_| panic!("stuck at: {what}"))
}

#[tokio::test(start_paused = true)]
async fn an_update_needed_answer_holds_the_dial_until_reconnect() {
    let (dialer, dials, mut incoming) = net();
    let (client, mut streams) =
        GatewayClient::spawn_with_dialer(ClientConfig::ui(URL, "update-hold"), dialer).unwrap();
    let mut ws = within("the hello", answer(&mut incoming, update_needed())).await;

    // The answer reaches the shell as the gateway's own event (the native session mirrors it to the orb).
    within("update_needed", async {
        loop {
            if let ClientEvent::Server(event) = streams.events.recv().await.expect("worker alive") {
                if let ServerEvent::UpdateNeeded(update) = *event {
                    assert_eq!(update.side, UpdateSide::Client);
                    assert_eq!(update.floor, "0.1.9");
                    break;
                }
            }
        }
    })
    .await;
    // The unadmitted socket is closed by the client, and it holds.
    within("the gateway sees the close", async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                Some(Ok(_)) => {}
            }
        }
    })
    .await;
    let mut state = client.watch_state();
    within("held", state.wait_for(|s| *s == ConnectionState::Held))
        .await
        .expect("worker alive");

    // An hour passes and nothing is dialed: every redial would meet the same answer.
    tokio::time::sleep(Duration::from_secs(3_600)).await;
    assert_eq!(dials.load(Ordering::Relaxed), 1, "held: no redial");

    // Try again: one dial at once, and an updated gateway admits it.
    client.reconnect().unwrap();
    let _ws = within("the second hello", answer(&mut incoming, accepted())).await;
    within("bound", async {
        loop {
            if let ClientEvent::Bound { .. } = streams.events.recv().await.expect("worker alive") {
                break;
            }
        }
    })
    .await;
    assert_eq!(dials.load(Ordering::Relaxed), 2);
    client.shutdown().unwrap();
}

#[tokio::test(start_paused = true)]
async fn an_update_needed_after_admission_is_a_protocol_close() {
    let (dialer, _dials, mut incoming) = net();
    let (client, mut streams) =
        GatewayClient::spawn_with_dialer(ClientConfig::ui(URL, "update-hold"), dialer).unwrap();
    let mut ws = within("the bind", answer(&mut incoming, accepted())).await;
    within("bound", async {
        loop {
            if let ClientEvent::Bound { .. } = streams.events.recv().await.expect("worker alive") {
                break;
            }
        }
    })
    .await;
    ws.send(Message::Text(update_needed().to_string()))
        .await
        .unwrap();
    // A bound session never holds on it (the page's "unexpected update_needed"): a protocol close, then the redial.
    within("the protocol close", async {
        loop {
            if let ClientEvent::Disconnected { reason } =
                streams.events.recv().await.expect("worker alive")
            {
                assert_eq!(
                    reason,
                    DisconnectReason::ProtocolError("unexpected update_needed".into())
                );
                break;
            }
        }
    })
    .await;
    within("redial scheduled", async {
        loop {
            if let ClientEvent::ReconnectScheduled { .. } =
                streams.events.recv().await.expect("worker alive")
            {
                break;
            }
        }
    })
    .await;
    client.shutdown().unwrap();
}
