//! The client crate's round 3 against a fake gateway over
//! the in-memory pipe (the dialer seam): a live check of the observe mode
//! (a phone shell following the Glyph's session) as a fixture: the observer
//! binds as role ui, asks to observe once per bind, draws the observed turn
//! and dialog as marked lines, and answers the dialog with the observed
//! session's owner read from that client's 0600 owner file.
//! And the additive controls go only to a gateway whose hello offers them
//! (`ClientError::NotOffered`, the Client Core's rule).

use std::path::PathBuf;
use std::sync::Arc;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::io::DuplexStream;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{accept_async, WebSocketStream};
use vulpine_client::protocol::{ClientOwnerReceipt, PROTOCOL_VERSION};
use vulpine_client::{
    BoxedIo, ClientConfig, ClientError, ClientEvent, ClientStreams, DialFuture, Dialer,
    GatewayClient, ObserveFollow, OwnerStore,
};

type Ws = WebSocketStream<BoxedIo>;

const PIPE_URL: &str = "ws://gateway.test:8780";

struct Pipe {
    incoming: UnboundedReceiver<DuplexStream>,
}

impl Pipe {
    async fn accept(&mut self) -> Ws {
        let stream = self.incoming.recv().await.expect("a dial");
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

/// The gateway side of a bind with `offered` in its hello.
async fn bind(ws: &mut Ws, offered: &[&str]) {
    send_json(
        ws,
        json!({"type": "hello", "protocol_version": PROTOCOL_VERSION, "binary_audio": true,
            "features": offered}),
    )
    .await;
    let hello = recv_json(ws).await;
    assert_eq!(hello["type"], "hello");
    assert_eq!(hello["capabilities"]["role"], "ui");
    send_json(
        ws,
        json!({"type": "capabilities_accepted",
            "owner": {"owner_id": "phone-owner", "resume_token": "phone-token", "lease_generation": 1},
            "input_sample_rate_hz": 24_000, "input_channels": 1, "binary_audio": false,
            "features": []}),
    )
    .await;
}

/// Feed events to the observer until it prints `want` lines; act on its asks.
async fn drive(
    follow: &mut ObserveFollow,
    client: &GatewayClient,
    streams: &mut ClientStreams,
    want: usize,
) -> Vec<String> {
    let mut lines = Vec::new();
    while lines.len() < want {
        let event = streams.events.recv().await.expect("worker alive");
        let step = follow.on_event(&event);
        if let Some(wanted) = step.ask {
            client.observe(wanted).unwrap();
        }
        lines.extend(step.lines);
    }
    lines
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "vulpine-client-round-three-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[tokio::test]
async fn a_phone_shell_follows_the_glyph_session_and_answers_its_dialog() {
    // The Glyph's owner, kept by a Rust shell of the same user (0600).
    let root = scratch("observe");
    let glyph = ClientOwnerReceipt {
        owner_id: "glyph-owner".into(),
        resume_token: "glyph-token".into(),
        lease_generation: 3,
    };
    OwnerStore::in_state_root(&root, "glyph-shell")
        .unwrap()
        .save(PIPE_URL, &glyph)
        .unwrap();
    let owner = OwnerStore::in_state_root(&root, "glyph-shell")
        .unwrap()
        .load(PIPE_URL)
        .unwrap()
        .expect("the kept receipt");

    let (dialer, mut gateway) = pipe();
    let (client, mut streams) =
        GatewayClient::spawn_with_dialer(ClientConfig::ui(PIPE_URL, "vulpine-observe-rs"), dialer)
            .unwrap();
    let mut follow = ObserveFollow::new(Some("glyph-1".into()));
    let mut ws = gateway.accept().await;
    bind(
        &mut ws,
        &["get_state", "observe_session", "observed_answer"],
    )
    .await;

    assert_eq!(
        drive(&mut follow, &client, &mut streams, 1).await,
        ["bound (fresh)"]
    );
    assert_eq!(
        recv_json(&mut ws).await,
        json!({"type": "observe_session", "session_id": "glyph-1"})
    );
    for frame in [
        json!({"type": "observe_started", "session_id": "glyph-1"}),
        json!({"type": "observed", "session_id": "glyph-1", "event": {"type": "user_transcript",
            "session_id": "glyph-1", "text": "send the note", "final": true, "confidence": null}}),
        json!({"type": "observed", "session_id": "glyph-1", "event": {"type": "assistant_delta",
            "turn_id": "t1", "delta": "Sending "}}),
        json!({"type": "observed", "session_id": "glyph-1", "event": {"type": "assistant_delta",
            "turn_id": "t1", "delta": "it now."}}),
        json!({"type": "observed", "session_id": "glyph-1", "event": {"type": "turn_completed",
            "turn_id": "t1"}}),
        json!({"type": "observed", "session_id": "glyph-1", "event": {"type": "brain_ui_request",
            "method": "confirm", "title": "Send it?", "options": ["yes", "no"], "timeout_ms": 30_000}}),
    ] {
        send_json(&mut ws, frame).await;
    }
    assert_eq!(
        drive(&mut follow, &client, &mut streams, 4).await,
        [
            "observing glyph-1",
            "◦ You: send the note",
            "◦ Fox: Sending it now.",
            "◦ ask (confirm): Send it? [yes | no]",
        ]
    );

    // The answer goes to the followed session, with the Glyph's owner.
    let target = follow.answer_target().expect("a dialog is open").to_owned();
    client.answer_observed(&target, "yes", &owner).unwrap();
    assert_eq!(
        recv_json(&mut ws).await,
        json!({"type": "observed_answer", "session_id": "glyph-1", "text": "yes",
            "owner": {"mode": "resume", "owner_id": "glyph-owner", "resume_token": "glyph-token"}})
    );
    send_json(
        &mut ws,
        json!({"type": "observed", "session_id": "glyph-1", "event": {"type": "brain_ui_answered",
            "method": "confirm", "outcome": "confirmed", "answered_by": "observer"}}),
    )
    .await;
    assert_eq!(
        drive(&mut follow, &client, &mut streams, 1).await,
        ["◦ confirm: confirmed by observer"]
    );
    assert_eq!(follow.answer_target(), None);

    // A refusal is an error line; the session going away ends the follow.
    send_json(
        &mut ws,
        json!({"type": "error", "code": "observe_answer_no_dialog",
            "message": "no dialog is open on the observed session"}),
    )
    .await;
    send_json(
        &mut ws,
        json!({"type": "observe_ended", "session_id": "glyph-1", "reason": "ended"}),
    )
    .await;
    assert_eq!(
        drive(&mut follow, &client, &mut streams, 2).await,
        [
            "error: observe_answer_no_dialog: no dialog is open on the observed session",
            "observe ended: glyph-1 (ended)",
        ]
    );
    assert_eq!(follow.following(), None);
    client.shutdown().unwrap();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn an_additive_control_never_reaches_a_gateway_that_did_not_offer_it() {
    let (dialer, mut gateway) = pipe();
    let (client, mut streams) =
        GatewayClient::spawn_with_dialer(ClientConfig::ui(PIPE_URL, "round-three"), dialer)
            .unwrap();
    let mut ws = gateway.accept().await;
    bind(&mut ws, &["get_state"]).await;
    loop {
        if let ClientEvent::Bound { .. } = streams.events.recv().await.expect("worker alive") {
            break;
        }
    }
    assert_eq!(client.offered_features(), ["get_state"]);
    assert_eq!(
        client.observe(None),
        Err(ClientError::NotOffered("observe_session".into()))
    );
    let owner = ClientOwnerReceipt {
        owner_id: "o".into(),
        resume_token: "t".into(),
        lease_generation: 1,
    };
    assert_eq!(
        client.answer_observed("s-1", "yes", &owner),
        Err(ClientError::NotOffered("observed_answer".into()))
    );
    // A core control still goes, and it is the next frame on the wire.
    client.get_state().unwrap();
    assert_eq!(recv_json(&mut ws).await, json!({"type": "get_state"}));
    client.shutdown().unwrap();
}
