//! The client against a fake gateway (a tokio-tungstenite
//! server in the test): the bind, a state frame, a transcript, the typed
//! render and PCM channels, the pending-request map, the receive-silence
//! watchdog and the reconnect with Resume. The watchdog tests pause tokio's
//! clock, so they run the WebSocket over an in-memory pipe (the client's
//! dialer seam): with a real socket the paused clock can jump ahead while a
//! frame is still in the kernel.

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::io::DuplexStream;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{accept_async, WebSocketStream};
use vulpine_client::protocol::{
    ClientOwnerReceipt, RenderComponentKind, ServerEvent, PROTOCOL_VERSION,
};
use vulpine_client::{
    BoxedIo, ClientConfig, ClientError, ClientEvent, ConnectionState, DialFuture, Dialer,
    DisconnectReason, GatewayClient, SessionRequest,
};

type Ws = WebSocketStream<BoxedIo>;

/// The URL the in-memory pipe answers; nothing dials it.
const PIPE_URL: &str = "ws://gateway.test:8780";

/// The gateway end of the in-memory pipe: one stream per client dial.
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

async fn listen() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    (listener, url)
}

async fn accept(listener: &TcpListener) -> Ws {
    let (stream, _): (TcpStream, _) = listener.accept().await.unwrap();
    accept_async(Box::new(stream) as BoxedIo).await.unwrap()
}

async fn recv(ws: &mut Ws) -> Message {
    loop {
        match ws.next().await.expect("socket open").expect("a frame") {
            Message::Ping(_) | Message::Pong(_) => continue,
            message => return message,
        }
    }
}

async fn recv_json(ws: &mut Ws) -> Value {
    match recv(ws).await {
        Message::Text(text) => serde_json::from_str(&text).unwrap(),
        other => panic!("expected a text frame, got {other:?}"),
    }
}

async fn recv_close_code(ws: &mut Ws) -> u16 {
    match recv(ws).await {
        Message::Close(Some(frame)) => u16::from(frame.code),
        other => panic!("expected a close frame, got {other:?}"),
    }
}

async fn send_json(ws: &mut Ws, value: Value) {
    ws.send(Message::Text(value.to_string())).await.unwrap();
}

fn gateway_hello() -> Value {
    json!({"type": "hello", "protocol_version": PROTOCOL_VERSION, "binary_audio": true,
        "features": ["get_state", "presence", "observe_session"]})
}

fn accepted(owner_id: &str, token: &str, lease: u32, binary_audio: bool) -> Value {
    json!({"type": "capabilities_accepted",
        "owner": {"owner_id": owner_id, "resume_token": token, "lease_generation": lease},
        "input_sample_rate_hz": 24_000, "input_channels": 1, "binary_audio": binary_audio,
        "features": ["get_state"]})
}

/// The next event that is not bookkeeping (`connecting`, `probe`).
async fn next_event(events: &mut UnboundedReceiver<ClientEvent>) -> ClientEvent {
    loop {
        match events.recv().await.expect("worker alive") {
            ClientEvent::Connecting { .. } | ClientEvent::Probe { .. } => continue,
            event => return event,
        }
    }
}

/// Runs the gateway side of a bind; returns the client's hello.
async fn bind(ws: &mut Ws, owner_id: &str, token: &str, lease: u32) -> Value {
    send_json(ws, gateway_hello()).await;
    let hello = recv_json(ws).await;
    assert_eq!(hello["type"], "hello");
    // The gateway's answer: binary audio only for a client that declared PCM.
    let binary_audio = !hello["capabilities"]["audio"].is_null();
    send_json(ws, accepted(owner_id, token, lease, binary_audio)).await;
    hello
}

fn ui_config(url: &str) -> ClientConfig {
    let mut config = ClientConfig::ui(url, "vulpine-client-test");
    config.session = Some(SessionRequest::agent("operator"));
    // these tests time the exact schedule; the jitter has
    // its own tests in backoff.rs and tests/round_two.rs.
    config.backoff = config.backoff.exact();
    config
}

#[tokio::test]
async fn director_reply_guide_requires_this_binds_opt_in_and_the_exact_event() {
    const GUIDE: &str = "reply_guide";
    for (declared, granted) in [(true, true), (false, true), (true, false)] {
        let (listener, url) = listen().await;
        let mut config = ui_config(&url);
        config.capabilities.features = vec!["panel_control".into()];
        if declared {
            config.capabilities.features.push(GUIDE.into());
        }
        let (client, mut streams) = GatewayClient::spawn(config).unwrap();
        let mut ws = accept(&listener).await;
        let mut hello = gateway_hello();
        hello["features"].as_array_mut().unwrap().push(json!(GUIDE));
        send_json(&mut ws, hello).await;
        let offer = recv_json(&mut ws).await;
        assert_eq!(
            offer["capabilities"]["features"]
                .as_array()
                .unwrap()
                .contains(&json!(GUIDE)),
            declared
        );
        let mut receipt = accepted("o1", "tok1", 1, false);
        if granted {
            receipt["features"]
                .as_array_mut()
                .unwrap()
                .push(json!(GUIDE));
        }
        send_json(&mut ws, receipt).await;
        assert_eq!(recv_json(&mut ws).await["type"], "start_session");
        assert!(matches!(
            next_event(&mut streams.events).await,
            ClientEvent::Bound { .. }
        ));
        let show = json!({"type":"panel_control","panel":GUIDE,"op":"show"});
        let ordinary = json!({"type":"panel_control","panel":"conversation","op":"show"});
        let mut extra = show.clone();
        extra["path"] = json!("not-a-destination");
        send_json(&mut ws, extra).await;
        send_json(
            &mut ws,
            json!({"type":"panel_control","panel":GUIDE,"op":"hide"}),
        )
        .await;
        send_json(&mut ws, show.clone()).await;
        send_json(&mut ws, ordinary.clone()).await;
        let mut expected = vec![];
        if declared && granted {
            expected.push(show.clone());
        }
        expected.push(ordinary.clone());
        for word in expected {
            let ClientEvent::Server(actual) = next_event(&mut streams.events).await else {
                panic!("expected a panel word")
            };
            assert_eq!(serde_json::to_value(actual).unwrap(), word);
        }
        // A settings change can withdraw this grant, never mint one on
        // the same socket. The text request is our command-queue barrier.
        for on in [false, true] {
            client.set_feature(GUIDE.into(), on).unwrap();
            client.say_with_id("test", "barrier").unwrap();
            assert_eq!(recv_json(&mut ws).await["type"], "text_utterance");
            send_json(&mut ws, show.clone()).await;
            send_json(&mut ws, ordinary.clone()).await;
            let ClientEvent::Server(actual) = next_event(&mut streams.events).await else {
                panic!("expected the ordinary conversation event")
            };
            assert_eq!(serde_json::to_value(actual).unwrap(), ordinary);
        }
    }
}

#[tokio::test]
async fn binds_as_ui_then_relays_state_transcript_render_pcm_and_unknown_frames() {
    let (listener, url) = listen().await;
    let mut config = ui_config(&url);
    config.capabilities.render_kinds = Some(vec!["bar.v1".into()]);
    // This shell plays the reply: it declares PCM (the PCM channel below).
    config.capabilities.audio = Some(vulpine_client::pcm_audio());
    let (client, mut streams) = GatewayClient::spawn(config).unwrap();
    let mut ws = accept(&listener).await;

    let hello = bind(&mut ws, "o1", "tok1", 1).await;
    assert_eq!(hello["owner"], json!({"mode": "fresh"}));
    assert_eq!(hello["client"], "vulpine-client-test");
    assert_eq!(hello["capabilities"]["kind"], "vigil");
    assert_eq!(hello["capabilities"]["role"], "ui");
    assert_eq!(
        hello["capabilities"]["audio"]["sample_rates_hz"],
        json!([24_000])
    );
    assert_eq!(hello["capabilities"]["render_kinds"], json!(["bar.v1"]));
    let start = recv_json(&mut ws).await;
    assert_eq!(start["type"], "start_session");
    assert_eq!(start["agent"], "operator");
    // no workspace named, so none is sent and the gateway's default_workspace applies.
    assert_eq!(start["workspace"], "");

    match next_event(&mut streams.events).await {
        ClientEvent::Bound {
            owner,
            resumed,
            features,
            input_sample_rate_hz,
        } => {
            assert_eq!(owner.owner_id, "o1");
            assert!(!resumed);
            assert_eq!(features, vec!["get_state".to_string()]);
            assert_eq!(input_sample_rate_hz, 24_000);
        }
        other => panic!("expected bound, got {other:?}"),
    }
    assert_eq!(client.state(), ConnectionState::Bound);

    send_json(
        &mut ws,
        json!({"type": "state", "presence": null, "chips": [],
        "mood_current": "calm", "features": ["get_state"], "seq": 1, "at_ms": 2}),
    )
    .await;
    send_json(
        &mut ws,
        json!({"type": "user_transcript", "session_id": "s1",
        "text": "hello fox", "final": true, "confidence": null}),
    )
    .await;
    send_json(&mut ws, json!({"type": "hologram", "beam": 3})).await;
    send_json(
        &mut ws,
        json!({"type": "render", "render_id": "r1", "kind": "bar.v1", "turn_id": "t1",
        "data": {"series": [{"label": "rows", "values": [1.0, 2.0]}]}, "status": "complete"}),
    )
    .await;
    send_json(
        &mut ws,
        json!({"type": "audio_chunk", "turn_id": "t1", "index": "0",
        "byte_len": 4, "sample_rate_hz": 24_000, "channels": 1}),
    )
    .await;
    ws.send(Message::Binary(vec![1, 2, 3, 4])).await.unwrap();

    match next_event(&mut streams.events).await {
        ClientEvent::Server(event) => match *event {
            ServerEvent::State { mood_current, .. } => {
                assert_eq!(mood_current.as_deref(), Some("calm"))
            }
            other => panic!("expected state, got {other:?}"),
        },
        other => panic!("expected a server event, got {other:?}"),
    }
    match next_event(&mut streams.events).await {
        ClientEvent::Server(event) => match *event {
            ServerEvent::UserTranscript { text, final_, .. } => {
                assert_eq!(text, "hello fox");
                assert!(final_);
            }
            other => panic!("expected a transcript, got {other:?}"),
        },
        other => panic!("expected a server event, got {other:?}"),
    }
    match next_event(&mut streams.events).await {
        ClientEvent::Unknown { event_type, raw } => {
            assert_eq!(event_type, "hologram");
            assert_eq!(raw["beam"], 3);
        }
        other => panic!("expected the unknown frame kept, got {other:?}"),
    }
    let render = streams.renders.recv().await.unwrap();
    assert_eq!(render.render_id, "r1");
    assert_eq!(render.kind, RenderComponentKind::Bar);
    // the turn the gateway stamped rides through to the shell.
    assert_eq!(render.turn_id.as_deref(), Some("t1"));
    let pcm = streams.pcm.recv().await.unwrap();
    assert_eq!(
        (pcm.turn_id.as_str(), pcm.bytes.as_slice()),
        ("t1", &[1u8, 2, 3, 4][..])
    );
    assert_eq!(pcm.sample_rate_hz, 24_000);

    client.say("what time is it").unwrap();
    let turn = recv_json(&mut ws).await;
    assert_eq!(
        turn,
        json!({"type": "text_utterance", "text": "what time is it"})
    );
    client.send_pcm(vec![9, 9]).unwrap();
    assert_eq!(recv(&mut ws).await, Message::Binary(vec![9, 9]));

    client.shutdown().unwrap();
    assert_eq!(recv_close_code(&mut ws).await, 1000);
    let mut state = client.watch_state();
    state
        .wait_for(|state| *state == ConnectionState::Stopped)
        .await
        .unwrap();
}

/// The default `ui` declaration is text-only:
/// the hello carries no audio, a receipt with no binary audio binds it, one
/// with binary audio is refused, and a typed line carries its own id.
#[tokio::test]
async fn a_text_only_ui_client_binds_without_audio_and_tags_its_lines() {
    let (listener, url) = listen().await;
    let (client, mut streams) = GatewayClient::spawn(ui_config(&url)).unwrap();
    let mut ws = accept(&listener).await;
    let hello = bind(&mut ws, "o1", "tok1", 1).await;
    assert_eq!(hello["capabilities"]["role"], "ui");
    assert!(hello["capabilities"]["audio"].is_null(), "{hello}");
    assert_eq!(recv_json(&mut ws).await["type"], "start_session");
    assert!(matches!(
        next_event(&mut streams.events).await,
        ClientEvent::Bound { .. }
    ));
    client.say_with_id("what time is it", "shell-1").unwrap();
    assert_eq!(
        recv_json(&mut ws).await,
        json!({"type": "text_utterance", "text": "what time is it", "utterance_id": "shell-1"})
    );
    send_json(
        &mut ws,
        json!({"type": "user_transcript", "session_id": "s1", "text": "what time is it",
        "final": true, "confidence": 1.0, "utterance_id": "shell-1"}),
    )
    .await;
    match next_event(&mut streams.events).await {
        ClientEvent::Server(event) => match *event {
            ServerEvent::UserTranscript { utterance_id, .. } => {
                assert_eq!(utterance_id.as_deref(), Some("shell-1"))
            }
            other => panic!("expected a transcript, got {other:?}"),
        },
        other => panic!("expected a server event, got {other:?}"),
    }
    // no microphone declared, no PCM sent:
    // refused here, nothing reaches the socket.
    assert_eq!(
        client.send_pcm(vec![9, 9]),
        Err(ClientError::AudioNotDeclared)
    );
    // the observe request rides the wire as declared.
    client.observe(None).unwrap();
    assert_eq!(recv_json(&mut ws).await, json!({"type": "observe_session"}));
    drop(ws);
    assert!(matches!(
        next_event(&mut streams.events).await,
        ClientEvent::Disconnected { .. }
    ));

    // A receipt that offers binary audio to a client that declared none.
    let mut ws = accept(&listener).await;
    send_json(&mut ws, gateway_hello()).await;
    assert_eq!(recv_json(&mut ws).await["type"], "hello");
    send_json(&mut ws, accepted("o1", "tok1", 2, true)).await;
    assert_eq!(recv_close_code(&mut ws).await, 4002);
    client.shutdown().unwrap();
}

#[tokio::test]
async fn the_pending_map_answers_by_request_id_and_fails_on_disconnect() {
    let (listener, url) = listen().await;
    let mut config = ClientConfig::ui(&url, "vulpine-client-test");
    config.liveness.probe_idle = Duration::ZERO;
    let (client, mut streams) = GatewayClient::spawn(config).unwrap();
    let mut ws = accept(&listener).await;
    bind(&mut ws, "o1", "tok1", 1).await;
    assert!(matches!(
        next_event(&mut streams.events).await,
        ClientEvent::Bound { .. }
    ));

    let caller = client.clone();
    let call =
        tokio::spawn(async move { caller.invoke_tool("pi_echo", json!({"x": 1}), None).await });
    let invoke = recv_json(&mut ws).await;
    assert_eq!(invoke["type"], "invoke_tool");
    assert_eq!(invoke["name"], "pi_echo");
    let request_id = invoke["request_id"].as_str().unwrap().to_owned();
    assert_eq!(request_id, "vc-1");
    // A receipt for someone else's request is an ordinary event.
    send_json(
        &mut ws,
        json!({"type": "tool_receipt", "request_id": "other", "tool": "pi_echo",
        "ok": false, "ms": 1}),
    )
    .await;
    send_json(
        &mut ws,
        json!({"type": "tool_receipt", "request_id": request_id, "tool": "pi_echo",
        "ok": true, "ms": 3}),
    )
    .await;
    match call.await.unwrap().unwrap() {
        ServerEvent::ToolReceipt { request_id, ok, .. } => {
            assert_eq!(request_id, "vc-1");
            assert!(ok);
        }
        other => panic!("expected the receipt, got {other:?}"),
    }
    match next_event(&mut streams.events).await {
        ClientEvent::Server(event) => {
            assert!(
                matches!(*event, ServerEvent::ToolReceipt { ref request_id, .. } if request_id == "other")
            );
        }
        other => panic!("expected the stray receipt, got {other:?}"),
    }

    let caller = client.clone();
    let orphan = tokio::spawn(async move { caller.invoke_tool("pi_echo", json!({}), None).await });
    assert_eq!(recv_json(&mut ws).await["request_id"], "vc-2");
    drop(ws);
    assert_eq!(orphan.await.unwrap(), Err(ClientError::Disconnected));
    assert!(matches!(
        next_event(&mut streams.events).await,
        ClientEvent::Disconnected { .. }
    ));
    // While it backs off, nothing is sent.
    assert_eq!(client.say("anyone?"), Err(ClientError::NotBound));
    client.shutdown().unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_silent_socket_is_probed_at_5_s_closed_15_s_later_and_resumed_on_reconnect() {
    let (dialer, mut gateway) = pipe();
    let (_client, mut streams) =
        GatewayClient::spawn_with_dialer(ui_config(PIPE_URL), dialer).unwrap();
    let mut ws = gateway.accept().await;
    bind(&mut ws, "o1", "tok1", 1).await;
    let bound_at = Instant::now();
    assert_eq!(recv_json(&mut ws).await["type"], "start_session");
    assert!(matches!(
        next_event(&mut streams.events).await,
        ClientEvent::Bound { resumed: false, .. }
    ));

    // The gateway goes silent: no frame at all.
    let probe = recv_json(&mut ws).await;
    assert_eq!(probe, json!({"type": "get_state"}));
    let probed = bound_at.elapsed();
    assert!(
        probed >= Duration::from_secs(5) && probed < Duration::from_millis(5_100),
        "{probed:?}"
    );

    assert_eq!(recv_close_code(&mut ws).await, 4014);
    let closed = bound_at.elapsed();
    assert!(
        closed >= Duration::from_secs(20) && closed < Duration::from_millis(20_100),
        "{closed:?}"
    );
    match next_event(&mut streams.events).await {
        ClientEvent::Disconnected {
            reason: DisconnectReason::GatewaySilent { silent, probe },
        } => {
            assert!(silent >= Duration::from_secs(20), "{silent:?}");
            assert!(probe >= Duration::from_secs(15), "{probe:?}");
        }
        other => panic!("expected the silent close, got {other:?}"),
    }
    assert_eq!(
        next_event(&mut streams.events).await,
        ClientEvent::ReconnectScheduled {
            delay: Duration::from_secs(1)
        }
    );

    // The reconnect resumes the owner it was admitted as.
    let mut second = gateway.accept().await;
    let redial = bound_at.elapsed();
    assert!(
        redial >= Duration::from_secs(21) && redial < Duration::from_millis(21_100),
        "{redial:?}"
    );
    let hello = bind(&mut second, "o1", "tok1", 2).await;
    assert_eq!(
        hello["owner"],
        json!({"mode": "resume", "owner_id": "o1", "resume_token": "tok1"})
    );
    match next_event(&mut streams.events).await {
        ClientEvent::Bound { owner, resumed, .. } => {
            assert!(resumed);
            assert_eq!(owner.lease_generation, 2);
        }
        other => panic!("expected the resumed bind, got {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn any_frame_answers_the_probe() {
    let (dialer, mut gateway) = pipe();
    let (_client, mut streams) =
        GatewayClient::spawn_with_dialer(ui_config(PIPE_URL), dialer).unwrap();
    let mut ws = gateway.accept().await;
    bind(&mut ws, "o1", "tok1", 1).await;
    let bound_at = Instant::now();
    assert_eq!(recv_json(&mut ws).await["type"], "start_session");
    assert_eq!(recv_json(&mut ws).await, json!({"type": "get_state"}));
    send_json(
        &mut ws,
        json!({"type": "state", "presence": null, "chips": [],
        "mood_current": null, "features": [], "seq": 2, "at_ms": 3}),
    )
    .await;
    // Answered: the next probe is 5 s after the answer, and no close came between.
    assert_eq!(recv_json(&mut ws).await, json!({"type": "get_state"}));
    let second = bound_at.elapsed();
    assert!(
        second >= Duration::from_secs(10) && second < Duration::from_millis(10_100),
        "{second:?}"
    );
    assert!(matches!(
        next_event(&mut streams.events).await,
        ClientEvent::Bound { .. }
    ));
    assert!(matches!(
        next_event(&mut streams.events).await,
        ClientEvent::Server(_)
    ));
}

#[tokio::test(start_paused = true)]
async fn a_refused_resume_falls_back_to_a_fresh_owner_once() {
    let (dialer, mut gateway) = pipe();
    let mut config = ui_config(PIPE_URL);
    config.owner = Some(ClientOwnerReceipt {
        owner_id: "old".into(),
        resume_token: "stale".into(),
        lease_generation: 3,
    });
    let (_client, mut streams) = GatewayClient::spawn_with_dialer(config, dialer).unwrap();
    let mut ws = gateway.accept().await;
    send_json(&mut ws, gateway_hello()).await;
    let hello = recv_json(&mut ws).await;
    assert_eq!(hello["owner"]["mode"], "resume");
    assert_eq!(hello["owner"]["owner_id"], "old");
    send_json(
        &mut ws,
        json!({"type": "error", "code": "owner_refused",
        "message": "the gateway restarted"}),
    )
    .await;
    assert_eq!(recv_close_code(&mut ws).await, 4002);
    assert_eq!(
        next_event(&mut streams.events).await,
        ClientEvent::OwnerResumeRefused {
            code: "owner_refused".into()
        }
    );

    let mut second = gateway.accept().await;
    let hello = bind(&mut second, "new", "tok2", 1).await;
    assert_eq!(hello["owner"], json!({"mode": "fresh"}));
    loop {
        if let ClientEvent::Bound { owner, resumed, .. } = next_event(&mut streams.events).await {
            assert!(!resumed);
            assert_eq!(owner.owner_id, "new");
            break;
        }
    }
}

#[tokio::test]
async fn frames_out_of_order_close_the_socket_as_a_protocol_error() {
    let (listener, url) = listen().await;
    let mut config = ui_config(&url);
    config.backoff.initial = Duration::from_millis(10);
    let (client, mut streams) = GatewayClient::spawn(config).unwrap();

    // An event before the owner is admitted.
    let mut ws = accept(&listener).await;
    send_json(&mut ws, gateway_hello()).await;
    recv_json(&mut ws).await;
    send_json(&mut ws, json!({"type": "turn_completed", "turn_id": "t0"})).await;
    assert_eq!(recv_close_code(&mut ws).await, 4002);
    assert_eq!(
        next_event(&mut streams.events).await,
        ClientEvent::Disconnected {
            reason: DisconnectReason::ProtocolError("event before owner admission".into())
        }
    );

    // A gateway on another protocol version.
    let mut ws = accept(&listener).await;
    send_json(
        &mut ws,
        json!({"type": "hello", "protocol_version": PROTOCOL_VERSION - 1,
        "binary_audio": true, "features": []}),
    )
    .await;
    assert_eq!(recv_close_code(&mut ws).await, 4002);

    // PCM bytes with no `audio_chunk` before them.
    let mut ws = accept(&listener).await;
    bind(&mut ws, "o1", "tok1", 1).await;
    recv_json(&mut ws).await;
    ws.send(Message::Binary(vec![0, 0])).await.unwrap();
    assert_eq!(recv_close_code(&mut ws).await, 4002);
    client.shutdown().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_worker_on_its_own_thread_binds_for_a_shell_without_tokio() {
    let (listener, url) = listen().await;
    // `wss://` dials only with the `rustls-tls` feature.
    if cfg!(not(feature = "rustls-tls")) {
        assert!(matches!(
            GatewayClient::spawn_thread(ClientConfig::ui("wss://x", "t")),
            Err(ClientError::InvalidUrl(_))
        ));
    }
    let (client, mut streams, thread) =
        GatewayClient::spawn_thread(ClientConfig::ui(&url, "vulpine-client-test")).unwrap();
    let mut ws = accept(&listener).await;
    bind(&mut ws, "o1", "tok1", 1).await;
    assert!(matches!(
        next_event(&mut streams.events).await,
        ClientEvent::Bound { .. }
    ));
    client.shutdown().unwrap();
    assert_eq!(recv_close_code(&mut ws).await, 1000);
    tokio::task::spawn_blocking(move || thread.join().unwrap())
        .await
        .unwrap();
}

/// The gateway now pings each frontend and closes a link
/// that answers nothing within its pong deadline (4408). The worker's
/// tungstenite stack answers a ping by itself while it reads: an idle bound
/// client answers each of the gateway's pings with the same payload.
#[tokio::test]
async fn a_bound_client_answers_the_gateways_pings() {
    let (listener, url) = listen().await;
    let (client, mut streams) = GatewayClient::spawn(ui_config(&url)).unwrap();
    let mut ws = accept(&listener).await;
    bind(&mut ws, "o1", "tok1", 1).await;
    assert_eq!(recv_json(&mut ws).await["type"], "start_session");
    assert!(matches!(
        next_event(&mut streams.events).await,
        ClientEvent::Bound { .. }
    ));
    for nonce in 1u64..=2 {
        let payload = nonce.to_be_bytes().to_vec();
        ws.send(Message::Ping(payload.clone())).await.unwrap();
        let answered = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                match ws.next().await.expect("socket open").expect("a frame") {
                    Message::Pong(answer) => return answer,
                    Message::Text(_) | Message::Ping(_) => continue,
                    other => panic!("expected the pong, got {other:?}"),
                }
            }
        })
        .await
        .expect("the client answers the gateway's ping");
        assert_eq!(answered, payload);
    }
    client.shutdown().unwrap();
    assert_eq!(recv_close_code(&mut ws).await, 1000);
}

#[tokio::test(start_paused = true)]
async fn a_4408_heartbeat_timeout_close_schedules_a_zero_delay_reconnect_and_backs_off_if_repeated()
{
    let (dialer, mut gateway) = pipe();
    let mut cfg = ui_config(PIPE_URL);
    cfg.backoff = cfg.backoff.exact();
    let (client, mut streams) = GatewayClient::spawn_with_dialer(cfg, dialer).unwrap();

    let mut first = gateway.accept().await;
    bind(&mut first, "o1", "tok1", 1).await;
    assert_eq!(recv_json(&mut first).await["type"], "start_session");
    assert!(matches!(
        next_event(&mut streams.events).await,
        ClientEvent::Bound { resumed: false, .. }
    ));

    let close_4408 = || {
        Message::Close(Some(CloseFrame {
            code: CloseCode::from(4408),
            reason: "heartbeat_timeout".into(),
        }))
    };

    let closed_at = Instant::now();
    first.send(close_4408()).await.unwrap();
    assert_eq!(
        next_event(&mut streams.events).await,
        ClientEvent::Disconnected {
            reason: DisconnectReason::Closed {
                code: Some(4408),
                reason: "heartbeat_timeout".into(),
            }
        }
    );
    assert_eq!(
        next_event(&mut streams.events).await,
        ClientEvent::ReconnectScheduled {
            delay: Duration::ZERO
        }
    );

    let mut second = gateway.accept().await;
    assert_eq!(closed_at.elapsed(), Duration::ZERO);

    // A back-to-back 4408 before admission falls back to normal backoff (no tight loop).
    second.send(close_4408()).await.unwrap();
    assert!(matches!(
        next_event(&mut streams.events).await,
        ClientEvent::Disconnected {
            reason: DisconnectReason::Closed {
                code: Some(4408),
                ..
            }
        }
    ));
    assert_eq!(
        next_event(&mut streams.events).await,
        ClientEvent::ReconnectScheduled {
            delay: Duration::from_secs(1)
        }
    );

    let mut third = gateway.accept().await;
    assert!(closed_at.elapsed() >= Duration::from_secs(1));
    let hello = bind(&mut third, "o1", "tok1", 2).await;
    assert_eq!(hello["owner"]["mode"], "resume");
    assert_eq!(recv_json(&mut third).await["type"], "start_session");
    assert!(matches!(
        next_event(&mut streams.events).await,
        ClientEvent::Bound { resumed: true, .. }
    ));

    // Once re-bound, another 4408 gets an immediate zero-delay reconnect again.
    let reclosed_at = Instant::now();
    third.send(close_4408()).await.unwrap();
    assert!(matches!(
        next_event(&mut streams.events).await,
        ClientEvent::Disconnected {
            reason: DisconnectReason::Closed {
                code: Some(4408),
                ..
            }
        }
    ));
    assert_eq!(
        next_event(&mut streams.events).await,
        ClientEvent::ReconnectScheduled {
            delay: Duration::ZERO
        }
    );
    let mut fourth = gateway.accept().await;
    assert_eq!(reclosed_at.elapsed(), Duration::ZERO);

    // Other close codes still use normal backoff after binding (and keep climbing when bound < 30 s).
    bind(&mut fourth, "o1", "tok1", 3).await;
    assert_eq!(recv_json(&mut fourth).await["type"], "start_session");
    assert!(matches!(
        next_event(&mut streams.events).await,
        ClientEvent::Bound { resumed: true, .. }
    ));
    fourth
        .send(Message::Close(Some(CloseFrame {
            code: CloseCode::from(1000),
            reason: "normal".into(),
        })))
        .await
        .unwrap();
    assert!(matches!(
        next_event(&mut streams.events).await,
        ClientEvent::Disconnected {
            reason: DisconnectReason::Closed {
                code: Some(1000),
                ..
            }
        }
    ));
    assert_eq!(
        next_event(&mut streams.events).await,
        ClientEvent::ReconnectScheduled {
            delay: Duration::from_millis(1500)
        }
    );

    client.shutdown().unwrap();
}
