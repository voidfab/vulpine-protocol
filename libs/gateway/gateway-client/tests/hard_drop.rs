//! (the hard cutoff's section 6 item 2): `vulpine-glyphctl reconnect --hard` on the native carrier.
//! `drop_transport()` ends the byte stream under a bound socket with no WebSocket Close frame (what the shell's
//! loopback forwarder did for the webview); the worker takes it as a lost link, backs off and redials, resuming the
//! owner. `reconnect()` stays the orderly path: a Close frame, then a redial at once.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::io::DuplexStream;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use vulpine_client::protocol::PROTOCOL_VERSION;
use vulpine_client::{
    BoxedIo, ClientConfig, ClientEvent, DialFuture, Dialer, DisconnectReason, GatewayClient,
};

const URL: &str = "ws://gateway.test:8780";

type Ws = tokio_tungstenite::WebSocketStream<BoxedIo>;

fn net() -> (Dialer, UnboundedReceiver<DuplexStream>) {
    let (accepted, incoming) = unbounded_channel();
    let dialer: Dialer = std::sync::Arc::new(move |_url: String| {
        let accepted = accepted.clone();
        Box::pin(async move {
            let (client, gateway) = tokio::io::duplex(1 << 16);
            accepted.send(gateway).map_err(|error| {
                std::io::Error::other(format!("the fake gateway is gone ({error})"))
            })?;
            Ok(Box::new(client) as BoxedIo)
        }) as DialFuture
    });
    (dialer, incoming)
}

/// The gateway's side of one bind; returns the socket and the client's hello.
async fn bind(incoming: &mut UnboundedReceiver<DuplexStream>, generation: u64) -> (Ws, Value) {
    let stream = incoming.recv().await.expect("a dial");
    let mut ws = accept_async(Box::new(stream) as BoxedIo).await.unwrap();
    let hello = json!({"type": "hello", "protocol_version": PROTOCOL_VERSION, "binary_audio": true,
        "features": ["get_state"]});
    ws.send(Message::Text(hello.to_string())).await.unwrap();
    let client_hello = loop {
        if let Message::Text(text) = ws.next().await.expect("socket open").expect("a frame") {
            break serde_json::from_str::<Value>(&text).unwrap();
        }
    };
    let accepted = json!({"type": "capabilities_accepted",
        "owner": {"owner_id": "o1", "resume_token": "tok1", "lease_generation": generation},
        "input_sample_rate_hz": 24_000, "input_channels": 1, "binary_audio": false,
        "features": ["get_state"]});
    ws.send(Message::Text(accepted.to_string())).await.unwrap();
    (ws, client_hello)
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

async fn until_disconnected(events: &mut UnboundedReceiver<ClientEvent>) -> DisconnectReason {
    loop {
        if let ClientEvent::Disconnected { reason } = events.recv().await.expect("worker alive") {
            return reason;
        }
    }
}

/// How the gateway's read of the socket ended: `close` (a Close frame) or `eof` (the stream ended without one).
async fn how_it_ended(ws: &mut Ws) -> &'static str {
    loop {
        match ws.next().await {
            Some(Ok(Message::Close(_))) => return "close",
            None | Some(Err(WsError::Protocol(_) | WsError::Io(_) | WsError::ConnectionClosed)) => {
                return "eof"
            }
            Some(Err(other)) => panic!("unexpected socket error: {other}"),
            Some(Ok(_)) => {}
        }
    }
}

#[tokio::test(start_paused = true)]
async fn drop_transport_ends_the_stream_with_no_close_frame_and_the_backoff_resumes_the_owner() {
    let (dialer, mut incoming) = net();
    let (client, mut streams) =
        GatewayClient::spawn_with_dialer(ClientConfig::ui(URL, "hard-drop"), dialer).unwrap();
    let (mut first, _) = within("first bind", bind(&mut incoming, 1)).await;
    within("bound", until_bound(&mut streams.events)).await;

    client.drop_transport().unwrap();
    assert_eq!(
        within("the gateway reads the cut", how_it_ended(&mut first)).await,
        "eof",
        "reconnect --hard writes no Close frame"
    );
    let reason = within("Disconnected", until_disconnected(&mut streams.events)).await;
    assert_eq!(
        reason,
        DisconnectReason::Transport("hard drop requested".into()),
        "a lost link, not a requested close"
    );
    // A lost link waits out the backoff (the page's 1 s first step, jittered), as after a 1006.
    within("the backoff is scheduled", async {
        loop {
            if let ClientEvent::ReconnectScheduled { delay } =
                streams.events.recv().await.expect("worker alive")
            {
                assert!(delay <= Duration::from_secs(1), "{delay:?}");
                break;
            }
        }
    })
    .await;
    let (_second, hello) = within("the redial", bind(&mut incoming, 2)).await;
    assert_eq!(hello["owner"]["mode"], "resume", "{}", hello["owner"]);
    assert_eq!(hello["owner"]["owner_id"], "o1");
    within("bound again", until_bound(&mut streams.events)).await;
    client.shutdown().unwrap();
}

#[tokio::test(start_paused = true)]
async fn reconnect_still_closes_with_a_close_frame() {
    let (dialer, mut incoming) = net();
    let (client, mut streams) =
        GatewayClient::spawn_with_dialer(ClientConfig::ui(URL, "hard-drop"), dialer).unwrap();
    let (mut first, _) = within("first bind", bind(&mut incoming, 1)).await;
    within("bound", until_bound(&mut streams.events)).await;
    client.reconnect().unwrap();
    assert_eq!(
        within("the gateway reads the close", how_it_ended(&mut first)).await,
        "close"
    );
    assert_eq!(
        within("Disconnected", until_disconnected(&mut streams.events)).await,
        DisconnectReason::Requested
    );
    client.shutdown().unwrap();
}

#[tokio::test(start_paused = true)]
async fn drop_transport_with_no_socket_up_cuts_nothing() {
    // No dial ever answers: the command finds no socket and is dropped; the worker keeps its schedule.
    let refusing: Dialer = std::sync::Arc::new(|_url: String| {
        Box::pin(async { Err(std::io::Error::other("nothing answers")) }) as DialFuture
    });
    let (client, mut streams) =
        GatewayClient::spawn_with_dialer(ClientConfig::ui(URL, "hard-drop"), refusing).unwrap();
    within("a backoff wait", async {
        loop {
            if let ClientEvent::ReconnectScheduled { .. } =
                streams.events.recv().await.expect("worker alive")
            {
                break;
            }
        }
    })
    .await;
    assert!(client.drop_transport().is_ok(), "the worker is alive");
    client.shutdown().unwrap();
}
