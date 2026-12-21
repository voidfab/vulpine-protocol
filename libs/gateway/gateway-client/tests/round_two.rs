//! The client crate's round 2 against a fake gateway over
//! the in-memory pipe (the dialer seam): the owner receipt kept on disk and
//! resumed by a restarted client, a refused resume clearing it,
//! the jittered redial (549), the observer's answer frame (613) and, with the
//! `rustls-tls` feature, a `wss://` dial that opens with a TLS handshake over
//! the dialed stream (548).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::io::DuplexStream;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{accept_async, WebSocketStream};
use vulpine_client::protocol::{ClientOwnerReceipt, PROTOCOL_VERSION};
use vulpine_client::{
    BoxedIo, ClientConfig, ClientEvent, DialFuture, Dialer, GatewayClient, OwnerStore,
    OwnerStoreError,
};

type Ws = WebSocketStream<BoxedIo>;

const PIPE_URL: &str = "ws://gateway.test:8780";

struct Pipe {
    incoming: UnboundedReceiver<DuplexStream>,
}

impl Pipe {
    async fn raw(&mut self) -> DuplexStream {
        self.incoming.recv().await.expect("a dial")
    }

    async fn accept(&mut self) -> Ws {
        let stream = self.raw().await;
        accept_async(Box::new(stream) as BoxedIo).await.unwrap()
    }
}

fn pipe() -> (Dialer, Pipe) {
    let (dials, incoming) = unbounded_channel();
    let dialer: Dialer = Arc::new(move |_url: String| {
        let dials = dials.clone();
        Box::pin(async move {
            let (client, gateway) = tokio::io::duplex(1 << 16);
            dials.send(gateway).map_err(|error| {
                std::io::Error::other(format!("the fake gateway is gone ({error})"))
            })?;
            Ok(Box::new(client) as BoxedIo)
        }) as DialFuture
    });
    (dialer, Pipe { incoming })
}

async fn recv_json(ws: &mut Ws) -> Value {
    loop {
        match ws.next().await.expect("socket open").expect("a frame") {
            Message::Text(text) => return serde_json::from_str(&text).unwrap(),
            Message::Ping(_) | Message::Pong(_) => continue,
            other => panic!("expected a text frame, got {other:?}"),
        }
    }
}

async fn send_json(ws: &mut Ws, value: Value) {
    ws.send(Message::Text(value.to_string())).await.unwrap();
}

/// The gateway side of a bind; returns the client's hello.
async fn bind(ws: &mut Ws, owner_id: &str, token: &str, lease: u32) -> Value {
    send_json(
        ws,
        json!({"type": "hello", "protocol_version": PROTOCOL_VERSION, "binary_audio": true,
            "features": ["get_state", "observed_answer"]}),
    )
    .await;
    let hello = recv_json(ws).await;
    assert_eq!(hello["type"], "hello");
    send_json(
        ws,
        json!({"type": "capabilities_accepted",
            "owner": {"owner_id": owner_id, "resume_token": token, "lease_generation": lease},
            "input_sample_rate_hz": 24_000, "input_channels": 1, "binary_audio": false,
            "features": ["get_state"]}),
    )
    .await;
    hello
}

async fn next_event(events: &mut UnboundedReceiver<ClientEvent>) -> ClientEvent {
    loop {
        match events.recv().await.expect("worker alive") {
            ClientEvent::Connecting { .. } | ClientEvent::Probe { .. } => continue,
            event => return event,
        }
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "vulpine-client-round-two-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn config(store: &OwnerStore) -> ClientConfig {
    let mut config = ClientConfig::ui(PIPE_URL, "round-two");
    config.owner_store = Some(store.clone());
    config
}

#[tokio::test]
async fn a_restarted_client_resumes_the_owner_it_kept_on_disk() {
    let root = scratch("resume");
    let store = OwnerStore::in_state_root(&root, "round-two").unwrap();

    // The first run binds fresh and keeps the receipt.
    let (dialer, mut gateway) = pipe();
    let (client, mut streams) = GatewayClient::spawn_with_dialer(config(&store), dialer).unwrap();
    let mut ws = gateway.accept().await;
    let hello = bind(&mut ws, "o1", "tok1", 1).await;
    assert_eq!(hello["owner"], json!({"mode": "fresh"}));
    assert!(matches!(
        next_event(&mut streams.events).await,
        ClientEvent::Bound { resumed: false, .. }
    ));
    let kept = ClientOwnerReceipt {
        owner_id: "o1".into(),
        resume_token: "tok1".into(),
        lease_generation: 1,
    };
    assert_eq!(store.load(PIPE_URL).unwrap(), Some(kept));
    client.shutdown().unwrap();
    drop(ws);

    // A new process (a new client, the same store) resumes it.
    let (dialer, mut gateway) = pipe();
    let (client, mut streams) = GatewayClient::spawn_with_dialer(config(&store), dialer).unwrap();
    let mut ws = gateway.accept().await;
    let hello = bind(&mut ws, "o1", "tok1", 2).await;
    assert_eq!(
        hello["owner"],
        json!({"mode": "resume", "owner_id": "o1", "resume_token": "tok1"})
    );
    assert!(matches!(
        next_event(&mut streams.events).await,
        ClientEvent::Bound { resumed: true, .. }
    ));
    assert_eq!(
        store
            .load(PIPE_URL)
            .unwrap()
            .map(|owner| owner.lease_generation),
        Some(2),
        "every accepted bind writes its receipt back"
    );
    client.shutdown().unwrap();
    drop(ws);

    // A restarted gateway refuses the resume: the file is cleared and the
    // next dial binds fresh.
    let (dialer, mut gateway) = pipe();
    let mut fast = config(&store);
    fast.backoff.initial = Duration::from_millis(10);
    let (client, mut streams) = GatewayClient::spawn_with_dialer(fast, dialer).unwrap();
    let mut ws = gateway.accept().await;
    send_json(
        &mut ws,
        json!({"type": "hello", "protocol_version": PROTOCOL_VERSION, "binary_audio": true,
            "features": []}),
    )
    .await;
    assert_eq!(recv_json(&mut ws).await["owner"]["mode"], "resume");
    send_json(
        &mut ws,
        json!({"type": "error", "code": "owner_refused", "message": "refused"}),
    )
    .await;
    loop {
        match next_event(&mut streams.events).await {
            ClientEvent::OwnerResumeRefused { code } => {
                assert_eq!(code, "owner_refused");
                break;
            }
            ClientEvent::Disconnected { .. } | ClientEvent::ReconnectScheduled { .. } => {}
            other => panic!("expected the refused resume, got {other:?}"),
        }
    }
    assert_eq!(store.load(PIPE_URL).unwrap(), None, "cleared");
    let mut second = gateway.accept().await;
    let hello = bind(&mut second, "o2", "tok2", 1).await;
    assert_eq!(hello["owner"], json!({"mode": "fresh"}));
    client.shutdown().unwrap();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn a_receipt_others_can_read_is_reported_and_never_resumed() {
    use std::os::unix::fs::PermissionsExt;
    let root = scratch("loose");
    let store = OwnerStore::in_state_root(&root, "round-two").unwrap();
    store
        .save(
            PIPE_URL,
            &ClientOwnerReceipt {
                owner_id: "o1".into(),
                resume_token: "tok1".into(),
                lease_generation: 1,
            },
        )
        .unwrap();
    std::fs::set_permissions(store.path(), std::fs::Permissions::from_mode(0o644)).unwrap();
    let (dialer, mut gateway) = pipe();
    let (client, mut streams) = GatewayClient::spawn_with_dialer(config(&store), dialer).unwrap();
    assert_eq!(
        next_event(&mut streams.events).await,
        ClientEvent::OwnerStoreFailed {
            error: OwnerStoreError::NotPrivate { mode: 0o644 }
        }
    );
    let mut ws = gateway.accept().await;
    let hello = bind(&mut ws, "o9", "tok9", 1).await;
    assert_eq!(hello["owner"], json!({"mode": "fresh"}));
    client.shutdown().unwrap();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test(start_paused = true)]
async fn the_redial_delay_is_jittered_below_the_schedule() {
    let (dialer, mut gateway) = pipe();
    let mut config = ClientConfig::ui(PIPE_URL, "round-two");
    config.backoff.jitter_percent = 50;
    let (client, mut streams) = GatewayClient::spawn_with_dialer(config, dialer).unwrap();
    let mut ws = gateway.accept().await;
    bind(&mut ws, "o1", "tok1", 1).await;
    assert!(matches!(
        next_event(&mut streams.events).await,
        ClientEvent::Bound { .. }
    ));
    drop(ws);
    let delay = loop {
        if let ClientEvent::ReconnectScheduled { delay } = next_event(&mut streams.events).await {
            break delay;
        }
    };
    assert!(
        delay <= Duration::from_secs(1) && delay >= Duration::from_millis(500),
        "{delay:?}"
    );
    client.shutdown().unwrap();
}

#[tokio::test]
async fn an_observed_answer_carries_the_observed_owner() {
    let (dialer, mut gateway) = pipe();
    let (client, mut streams) =
        GatewayClient::spawn_with_dialer(ClientConfig::ui(PIPE_URL, "round-two"), dialer).unwrap();
    let mut ws = gateway.accept().await;
    bind(&mut ws, "tui-owner", "tui-token", 1).await;
    assert!(matches!(
        next_event(&mut streams.events).await,
        ClientEvent::Bound { .. }
    ));
    let glyph = ClientOwnerReceipt {
        owner_id: "glyph-owner".into(),
        resume_token: "glyph-token".into(),
        lease_generation: 4,
    };
    client.answer_observed("s-1", "blue", &glyph).unwrap();
    assert_eq!(
        recv_json(&mut ws).await,
        json!({"type": "observed_answer", "session_id": "s-1", "text": "blue",
            "owner": {"mode": "resume", "owner_id": "glyph-owner", "resume_token": "glyph-token"}})
    );
    client.shutdown().unwrap();
}

/// A `wss://` dial opens with a TLS ClientHello over the
/// dialed stream (a TLS handshake record, type 22); a peer that is no TLS
/// server fails the dial, and the client backs off.
#[cfg(feature = "rustls-tls")]
#[tokio::test]
async fn a_wss_dial_speaks_tls_over_the_dialed_stream() {
    use tokio::io::AsyncReadExt;
    let (dialer, mut gateway) = pipe();
    let (client, mut streams) = GatewayClient::spawn_with_dialer(
        ClientConfig::ui("wss://gateway.example/ws", "round-two"),
        dialer,
    )
    .unwrap();
    let mut raw = gateway.raw().await;
    let mut record = [0u8; 5];
    raw.read_exact(&mut record).await.unwrap();
    assert_eq!(record[0], 22, "a TLS handshake record");
    assert_eq!(record[1], 3, "TLS major version 3");
    drop(raw);
    match next_event(&mut streams.events).await {
        ClientEvent::Disconnected {
            reason: vulpine_client::DisconnectReason::ConnectFailed(why),
        } => assert!(why.starts_with("tls:"), "{why}"),
        other => panic!("expected the failed TLS dial, got {other:?}"),
    }
    client.shutdown().unwrap();
}
