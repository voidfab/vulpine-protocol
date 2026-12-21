//! GGQ (GGR's "Left open"): the Session card's Disconnect on the native carrier. `disconnect()` closes a
//! bound socket (or stops a dial, or a backoff wait) and parks the worker in [`ConnectionState::Held`] with the stored
//! owner kept; nothing is dialed until `reconnect()` (the card's Connect) or `shutdown()`.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::io::DuplexStream;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;
use vulpine_client::protocol::PROTOCOL_VERSION;
use vulpine_client::{
    BoxedIo, ClientConfig, ClientEvent, ConnectionState, DialFuture, Dialer, DisconnectReason,
    GatewayClient,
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

/// A step that cannot finish fails by name instead of hanging the run (virtual time passes while nothing is ready).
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

async fn until_held(client: &GatewayClient) {
    let mut state = client.watch_state();
    state
        .wait_for(|s| *s == ConnectionState::Held)
        .await
        .expect("worker alive");
}

#[tokio::test(start_paused = true)]
async fn disconnect_closes_a_bound_socket_and_holds_until_reconnect() {
    let (dialer, mut net) = net();
    net.open.store(true, Ordering::Relaxed);
    let (client, mut streams) =
        GatewayClient::spawn_with_dialer(ClientConfig::ui(URL, "disconnect"), dialer).unwrap();
    let mut ws = within("first bind", net.bind(1)).await;
    within("bound", until_bound(&mut streams.events)).await;

    client.disconnect().unwrap();

    // The gateway sees the socket close, and the client says it was asked to.
    within("the gateway sees the close", async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                Some(Ok(_)) => {}
            }
        }
    })
    .await;
    within("Disconnected", async {
        loop {
            if let ClientEvent::Disconnected { reason } =
                streams.events.recv().await.expect("worker alive")
            {
                assert_eq!(reason, DisconnectReason::Requested);
                break;
            }
        }
    })
    .await;
    within("held", until_held(&client)).await;

    // Held: an hour passes and nothing is dialed; a frame is refused, not queued.
    tokio::time::sleep(Duration::from_secs(3_600)).await;
    assert_eq!(net.dials.load(Ordering::Relaxed), 1);
    assert!(client.say("hello").is_err());

    // Connect: one dial at once, the bind resumes.
    client.reconnect().unwrap();
    let _ws = within("second bind", net.bind(2)).await;
    within("bound again", until_bound(&mut streams.events)).await;
    assert_eq!(net.dials.load(Ordering::Relaxed), 2);
    client.shutdown().unwrap();
}

#[tokio::test(start_paused = true)]
async fn disconnect_during_a_backoff_wait_stops_the_redials() {
    let (dialer, mut net) = net();
    let (client, mut streams) =
        GatewayClient::spawn_with_dialer(ClientConfig::ui(URL, "disconnect"), dialer).unwrap();
    loop {
        if let ClientEvent::ReconnectScheduled { .. } =
            streams.events.recv().await.expect("worker alive")
        {
            break;
        }
    }
    client.disconnect().unwrap();
    until_held(&client).await;
    let dialed = net.dials.load(Ordering::Relaxed);
    tokio::time::sleep(Duration::from_secs(6 * 3_600)).await;
    assert_eq!(net.dials.load(Ordering::Relaxed), dialed, "held: no redial");

    net.open.store(true, Ordering::Relaxed);
    client.reconnect().unwrap();
    let _ws = net.bind(1).await;
    until_bound(&mut streams.events).await;
    client.shutdown().unwrap();
}

#[tokio::test(start_paused = true)]
async fn disconnect_during_a_dial_stops_it_and_holds() {
    let (dialer, net) = net();
    // A dialer that never answers stands in for a dial in flight.
    let slow: Dialer = {
        let inner = dialer;
        Arc::new(move |url: String| {
            let dial = inner(url);
            Box::pin(async move {
                tokio::time::sleep(Duration::from_secs(3_600)).await;
                dial.await
            }) as DialFuture
        })
    };
    let (client, _streams) =
        GatewayClient::spawn_with_dialer(ClientConfig::ui(URL, "disconnect"), slow).unwrap();
    tokio::time::sleep(Duration::from_millis(10)).await;
    client.disconnect().unwrap();
    until_held(&client).await;
    tokio::time::sleep(Duration::from_secs(7_200)).await;
    assert_eq!(net.dials.load(Ordering::Relaxed), 1);
    client.shutdown().unwrap();
}
