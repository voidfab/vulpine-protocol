//! B and C: the worker's redials when no dial connects.
//!
//! A dialer that refuses every dial stands in for a network that lets nothing through; virtual time (`start_paused`)
//! runs the hours. With no policy the worker redials exactly as before; with [`UnreachedPolicy`] it waits 5 s
//! doubling to 5 min, stops after an hour, and starts over on `reconnect()`.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::io::DuplexStream;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio::time::Instant;
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;
use vulpine_client::protocol::PROTOCOL_VERSION;
use vulpine_client::{
    BoxedIo, ClientConfig, ClientEvent, ConnectionState, DialFuture, Dialer, GatewayClient,
    UnreachedPolicy,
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
    /// The gateway's side of one bind, then the socket (dropping it ends the session).
    async fn bind(&mut self) -> tokio_tungstenite::WebSocketStream<BoxedIo> {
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
            "owner": {"owner_id": "o1", "resume_token": "tok1", "lease_generation": 1},
            "input_sample_rate_hz": 24_000, "input_channels": 1, "binary_audio": false,
            "features": ["get_state"]});
        ws.send(Message::Text(accepted.to_string())).await.unwrap();
        ws
    }
}

fn exact(mut config: ClientConfig, quiet: bool) -> ClientConfig {
    config.backoff.jitter_percent = 0;
    if quiet {
        let mut policy = UnreachedPolicy::quiet();
        policy.backoff.jitter_percent = 0;
        config.unreached = Some(policy);
    }
    config
}

/// The next wait the worker schedules, in whole seconds; `Err(silent)` when it stops instead.
async fn next_wait(events: &mut UnboundedReceiver<ClientEvent>) -> Result<f64, Duration> {
    loop {
        match events.recv().await.expect("worker alive") {
            ClientEvent::ReconnectScheduled { delay } => return Ok(delay.as_secs_f64()),
            ClientEvent::Unreached { silent } => return Err(silent),
            _ => {}
        }
    }
}

#[tokio::test(start_paused = true)]
async fn with_no_policy_the_redials_are_the_schedule_they_always_were_and_never_stop() {
    assert_eq!(ClientConfig::ui(URL, "unreached").unreached, None);
    let (dialer, net) = net();
    let config = exact(ClientConfig::ui(URL, "unreached"), false);
    let (client, mut streams) = GatewayClient::spawn_with_dialer(config, dialer).unwrap();
    let mut waits = Vec::new();
    for _ in 0..12 {
        waits.push(
            next_wait(&mut streams.events)
                .await
                .expect("it never stops"),
        );
    }
    // 1 s, x1.5 a step, 30 s at most: `BackoffPolicy::default`, as `backoff.rs`'s own test pins it.
    let want = [
        1.0,
        1.5,
        2.25,
        3.375,
        5.0625,
        7.59375,
        11.390625,
        17.0859375,
        25.62890625,
        30.0,
        30.0,
        30.0,
    ];
    assert_eq!(waits, want);
    // Six more hours of it: still dialing every 30 s, never held.
    let before = net.dials.load(Ordering::Relaxed);
    tokio::time::sleep(Duration::from_secs(6 * 3_600)).await;
    let dialed = net.dials.load(Ordering::Relaxed) - before;
    assert!((715..=725).contains(&dialed), "{dialed} dials in six hours");
    assert_ne!(client.state(), ConnectionState::Held);
    client.shutdown().unwrap();
}

#[tokio::test(start_paused = true)]
async fn dials_that_never_connect_wait_five_seconds_doubling_to_five_minutes_and_stop_at_the_hour()
{
    let (dialer, net) = net();
    let config = exact(ClientConfig::ui(URL, "unreached"), true);
    let began = Instant::now();
    let (client, mut streams) = GatewayClient::spawn_with_dialer(config, dialer).unwrap();
    let mut waits = Vec::new();
    let silent = loop {
        match next_wait(&mut streams.events).await {
            Ok(wait) => waits.push(wait),
            Err(silent) => break silent,
        }
        // A worker that never stops fails here; it does not hang the run.
        assert!(
            waits.len() <= 40,
            "still dialing after {} waits",
            waits.len()
        );
    };
    assert_eq!(
        &waits[..8],
        [5.0, 10.0, 20.0, 40.0, 80.0, 160.0, 300.0, 300.0]
    );
    assert_eq!(waits.len(), 17);
    assert_eq!(silent, Duration::from_secs(3_615));
    assert_eq!(began.elapsed(), Duration::from_secs(3_615));
    assert_eq!(
        net.dials.load(Ordering::Relaxed),
        18,
        "18 dials in the hour"
    );
    assert_eq!(client.state(), ConnectionState::Held);

    // Stopped: a day passes and nothing is dialed.
    tokio::time::sleep(Duration::from_secs(24 * 3_600)).await;
    assert_eq!(net.dials.load(Ordering::Relaxed), 18);

    // The shell says the network changed: one dial at once, and the schedule and the hour start over.
    client.reconnect().unwrap();
    assert_eq!(next_wait(&mut streams.events).await, Ok(5.0));
    assert_eq!(net.dials.load(Ordering::Relaxed), 19);
    assert_eq!(next_wait(&mut streams.events).await, Ok(10.0));
    client.shutdown().unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_reconnect_during_a_long_wait_dials_at_once_and_starts_the_schedule_over() {
    let (dialer, net) = net();
    let config = exact(ClientConfig::ui(URL, "unreached"), true);
    let (client, mut streams) = GatewayClient::spawn_with_dialer(config, dialer).unwrap();
    for want in [5.0, 10.0, 20.0, 40.0, 80.0] {
        assert_eq!(next_wait(&mut streams.events).await, Ok(want));
    }
    let asked = Instant::now();
    client.reconnect().unwrap();
    assert_eq!(next_wait(&mut streams.events).await, Ok(5.0));
    assert!(
        asked.elapsed() < Duration::from_secs(1),
        "{:?}",
        asked.elapsed()
    );
    assert_eq!(net.dials.load(Ordering::Relaxed), 6);
    client.shutdown().unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_session_that_worked_and_dropped_redials_on_the_ordinary_schedule() {
    let (dialer, mut net) = net();
    let config = exact(ClientConfig::ui(URL, "unreached"), true);
    let (client, mut streams) = GatewayClient::spawn_with_dialer(config, dialer).unwrap();
    // Shut in for a while: the slow schedule.
    for want in [5.0, 10.0, 20.0] {
        assert_eq!(next_wait(&mut streams.events).await, Ok(want));
    }
    // The network opens and the gateway binds.
    net.open.store(true, Ordering::Relaxed);
    let ws = net.bind().await;
    loop {
        if let ClientEvent::Bound { .. } = streams.events.recv().await.unwrap() {
            break;
        }
    }
    // The session drops: one second, as ever. The next dial connects to nothing again.
    net.open.store(false, Ordering::Relaxed);
    drop(ws);
    assert_eq!(next_wait(&mut streams.events).await, Ok(1.0));
    // And from there the slow schedule, from its start.
    assert_eq!(next_wait(&mut streams.events).await, Ok(5.0));
    assert_eq!(next_wait(&mut streams.events).await, Ok(10.0));
    client.shutdown().unwrap();
}

/// The same rule for the ordinary schedule (no second policy): an explicit `reconnect()` after a long
/// outage dials at once, and the try after it waits the first step again, not the step the outage had grown to.
#[tokio::test(start_paused = true)]
async fn an_explicit_reconnect_restarts_the_ordinary_backoff_at_its_first_step() {
    let (dialer, net) = net();
    let config = exact(ClientConfig::ui(URL, "unreached"), false);
    let (client, mut streams) = GatewayClient::spawn_with_dialer(config, dialer).unwrap();
    for want in [1.0, 1.5, 2.25, 3.375, 5.0625, 7.59375] {
        assert_eq!(next_wait(&mut streams.events).await, Ok(want));
    }
    let asked = Instant::now();
    client.reconnect().unwrap();
    assert_eq!(next_wait(&mut streams.events).await, Ok(1.0));
    assert!(
        asked.elapsed() < Duration::from_secs(1),
        "{:?}",
        asked.elapsed()
    );
    assert_eq!(net.dials.load(Ordering::Relaxed), 7);
    assert_eq!(next_wait(&mut streams.events).await, Ok(1.5));
    client.shutdown().unwrap();
}
