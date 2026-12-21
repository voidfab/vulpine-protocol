//! The route race over real loopback sockets. Every route is
//! dialed at once; the first whose first frame is a gateway `hello` wins, the
//! hello carries that route's reach, the losers are closed, and a race in
//! which no route says hello fails like a single dial.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{accept_async, WebSocketStream};
use vulpine_client::protocol::{ClientReach, PROTOCOL_VERSION};
use vulpine_client::{
    BackoffPolicy, ClientConfig, ClientEvent, DisconnectReason, GatewayClient, GatewayRoute,
    RouteKind,
};

type Ws = WebSocketStream<tokio::net::TcpStream>;

async fn listen() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    (listener, url)
}

/// A port nothing listens on: bound, then let go.
async fn dead_url() -> String {
    let (listener, url) = listen().await;
    drop(listener);
    url
}

async fn accept(listener: &TcpListener) -> Ws {
    let (stream, _) = listener.accept().await.unwrap();
    accept_async(stream).await.unwrap()
}

async fn recv_json(ws: &mut Ws) -> Value {
    loop {
        match ws.next().await.expect("open").expect("a frame") {
            Message::Text(text) => return serde_json::from_str(&text).unwrap(),
            Message::Ping(_) | Message::Pong(_) => continue,
            other => panic!("expected text, got {other:?}"),
        }
    }
}

async fn next_event(events: &mut UnboundedReceiver<ClientEvent>) -> ClientEvent {
    loop {
        match tokio::time::timeout(Duration::from_secs(10), events.recv())
            .await
            .expect("an event within 10 s")
            .expect("worker alive")
        {
            ClientEvent::Connecting { .. } | ClientEvent::Probe { .. } => continue,
            event => return event,
        }
    }
}

fn config(owner_url: &str, routes: Vec<GatewayRoute>) -> ClientConfig {
    let mut config = ClientConfig::ui(owner_url, "route-race-test");
    config.routes = routes;
    config.handshake_timeout = Duration::from_millis(800);
    config.backoff = BackoffPolicy {
        initial: Duration::from_secs(30),
        ..BackoffPolicy::default()
    }
    .exact();
    config
}

#[tokio::test]
async fn the_first_gateway_hello_wins_and_the_losers_close() {
    let (silent, silent_url) = listen().await;
    let unreachable = dead_url().await;
    let (gateway, gateway_url) = listen().await;
    let reach = ClientReach {
        route: "iroh".into(),
        via: Some("direct".into()),
        rtt_ms: Some(41),
        from: Some("the laptop".into()),
    };
    let routes = vec![
        GatewayRoute::new(&silent_url),
        GatewayRoute::new(&unreachable),
        GatewayRoute::new(&gateway_url).with_reach(reach.clone()),
    ];
    let (client, mut streams) = GatewayClient::spawn(config(&silent_url, routes)).expect("spawn");

    // The silent route opens (a relay hop whose far leg is not up) and says nothing.
    let mut quiet = accept(&silent).await;
    let mut ws = accept(&gateway).await;
    ws.send(Message::Text(
        json!({"type": "hello", "protocol_version": PROTOCOL_VERSION, "binary_audio": true,
            "features": ["get_state"]})
        .to_string(),
    ))
    .await
    .unwrap();

    let won = next_event(&mut streams.events).await;
    let ClientEvent::RouteWon {
        route_index,
        routes,
        losers,
        url_kind,
        reach: won_reach,
        ..
    } = won
    else {
        panic!("expected route_won, got {won:?}");
    };
    assert_eq!((route_index, routes, losers), (2, 3, 2));
    assert_eq!(url_kind, RouteKind::Loopback);
    assert_eq!(won_reach.as_ref(), Some(&reach));

    let hello = recv_json(&mut ws).await;
    assert_eq!(hello["type"], "hello");
    assert_eq!(hello["capabilities"]["reach"]["route"], "iroh");
    assert_eq!(hello["capabilities"]["reach"]["rtt_ms"], 41);

    // The loser's socket ends without a frame from the client.
    let lost = tokio::time::timeout(Duration::from_secs(5), quiet.next())
        .await
        .expect("the losing route closes within 5 s");
    assert!(
        !matches!(lost, Some(Ok(Message::Text(_) | Message::Binary(_)))),
        "{lost:?}"
    );
    client.shutdown().unwrap();
}

#[tokio::test]
async fn a_race_with_no_hello_fails_like_a_single_dial() {
    let (silent, silent_url) = listen().await;
    let unreachable = dead_url().await;
    let routes = vec![
        GatewayRoute::new(&silent_url),
        GatewayRoute::new(&unreachable),
    ];
    let (client, mut streams) = GatewayClient::spawn(config(&silent_url, routes)).expect("spawn");
    let _quiet = accept(&silent).await;
    match next_event(&mut streams.events).await {
        ClientEvent::Disconnected {
            reason: DisconnectReason::ConnectFailed(why),
        } => assert!(why.contains("no route said hello"), "{why}"),
        other => panic!("expected a failed dial, got {other:?}"),
    }
    client.shutdown().unwrap();
}
