//! Shared STT shim WebSocket carrier: accepts gateway worker-wire connections on loopback and bridges each one to an
//! upstream WebSocket session through a [`ShimMapper`].

use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

use anyhow::{Context as _, Result};
use futures_util::{Sink, SinkExt as _, StreamExt as _};
use tokio::{
    net::{TcpListener, TcpStream},
    time::timeout,
};
use tokio_tungstenite::{
    accept_hdr_async_with_config, connect_async_with_config,
    tungstenite::{
        handshake::server::{ErrorResponse, Request, Response},
        protocol::WebSocketConfig,
        Error as WsError, Message,
    },
};

use crate::{loopback::check_ws_upstream, wire, worker_protocol};

/// How long the carrier waits for the upstream's and gateway's handshakes before refusing the connection.
pub const UPSTREAM_CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

/// How long the carrier waits for a single outbound WebSocket frame write before tearing down a stalled leg.
pub const FRAME_WRITE_TIMEOUT: Duration = Duration::from_secs(10);

/// How long the carrier waits for a clean WebSocket close handshake on teardown.
pub const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

/// Maximum concurrent bridged connections accepted by [`serve`].
pub const MAX_CONCURRENT_CONNECTIONS: usize = 32;

/// One outbound WebSocket frame a [`ShimMapper`] asks the carrier to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CarrierOut {
    /// A binary frame for the upstream server.
    UpstreamBinary(Vec<u8>),
    /// A text frame for the upstream server.
    UpstreamText(String),
    /// A text frame for the gateway on the STT worker wire.
    WorkerText(String),
}

/// Sans-IO frame mapper driven by [`serve`] and [`bridge`] for one gateway-to-upstream connection.
pub trait ShimMapper: Send {
    /// Initial frames to emit once both WebSocket handshakes succeed (for example `session.update`).
    fn on_connect(&mut self) -> Vec<CarrierOut> {
        Vec::new()
    }

    /// A binary audio frame (24 kHz f32le mono PCM) from the gateway.
    fn on_worker_audio(&mut self, bytes: &[u8]) -> Vec<CarrierOut>;

    /// A text control frame (`setlanguage`, `getstatus`, `flush`, `stop`) from the gateway.
    fn on_worker_text(&mut self, text: &str) -> Vec<CarrierOut>;

    /// A text frame from the upstream STT server.
    fn on_upstream_text(&mut self, text: &str) -> Vec<CarrierOut>;

    /// A binary frame from the upstream STT server (ignored by default).
    fn on_upstream_binary(&mut self, _bytes: &[u8]) -> Vec<CarrierOut> {
        Vec::new()
    }
}

/// Carrier settings shared by every connection of one shim instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarrierConfig {
    /// Program name for stderr diagnostics (for example `vulpine-realtime-stt`).
    pub shim_name: String,
    /// Human label for the upstream server in error contexts (for example `the realtime server` or `mynah-asr`).
    pub upstream_label: String,
    /// Validated `ws://` loopback url for the upstream server.
    pub upstream: String,
    /// Speak hardened `[adapters.worker_protocol]` `HANDSHAKE` and `MARKER`/`MARKER_ECHO` frames.
    pub worker_protocol: bool,
}

impl CarrierConfig {
    /// Builds a carrier config after verifying `upstream` satisfies the loopback `ws://` rule.
    ///
    /// # Errors
    /// `upstream` is not a valid `ws://` loopback url.
    pub fn new(
        shim_name: impl Into<String>,
        upstream_label: impl Into<String>,
        upstream: &str,
    ) -> Result<Self> {
        check_ws_upstream(upstream)?;
        Ok(Self {
            shim_name: shim_name.into(),
            upstream_label: upstream_label.into(),
            upstream: upstream.to_string(),
            worker_protocol: false,
        })
    }

    #[must_use]
    pub fn with_worker_protocol(mut self, enabled: bool) -> Self {
        self.worker_protocol = enabled;
        self
    }
}

fn ws_config() -> WebSocketConfig {
    WebSocketConfig {
        max_message_size: Some(wire::MAX_AUDIO_FRAME_BYTES),
        max_frame_size: Some(wire::MAX_AUDIO_FRAME_BYTES),
        ..Default::default()
    }
}

struct ActiveGuard(Arc<AtomicUsize>);

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

async fn dispatch_outs<U, W>(
    upstream_tx: &mut U,
    worker_tx: &mut W,
    upstream_label: &str,
    outs: Vec<CarrierOut>,
) -> Result<()>
where
    U: Sink<Message, Error = WsError> + Unpin,
    W: Sink<Message, Error = WsError> + Unpin,
{
    for out in outs {
        match out {
            CarrierOut::UpstreamBinary(bytes) => timeout(
                FRAME_WRITE_TIMEOUT,
                upstream_tx.send(Message::Binary(bytes)),
            )
            .await
            .with_context(|| format!("send audio to {upstream_label} timed out"))?
            .with_context(|| format!("send audio to {upstream_label}"))?,
            CarrierOut::UpstreamText(text) => {
                timeout(FRAME_WRITE_TIMEOUT, upstream_tx.send(Message::Text(text)))
                    .await
                    .with_context(|| format!("send to {upstream_label} timed out"))?
                    .with_context(|| format!("send to {upstream_label}"))?
            }
            CarrierOut::WorkerText(text) => {
                timeout(FRAME_WRITE_TIMEOUT, worker_tx.send(Message::Text(text)))
                    .await
                    .context("send to the gateway timed out")?
                    .context("send to the gateway")?
            }
        }
    }
    Ok(())
}

/// Accepts the gateway's connections on `listener` until accepting fails, bridging each one in its own task using a
/// fresh [`ShimMapper`] from `make_mapper`.
///
/// # Errors
/// Accepting on `listener` failed.
pub async fn serve<M, F>(listener: TcpListener, config: CarrierConfig, make_mapper: F) -> Result<()>
where
    M: ShimMapper + 'static,
    F: Fn() -> M + Send + Sync + 'static,
{
    let active = Arc::new(AtomicUsize::new(0));
    let config = Arc::new(config);
    let make_mapper = Arc::new(make_mapper);
    loop {
        let (stream, _) = listener.accept().await.context("accept")?;
        if active.fetch_add(1, Ordering::AcqRel) >= MAX_CONCURRENT_CONNECTIONS {
            active.fetch_sub(1, Ordering::AcqRel);
            drop(stream);
            continue;
        }
        let guard = ActiveGuard(Arc::clone(&active));
        let config = Arc::clone(&config);
        let make_mapper = Arc::clone(&make_mapper);
        tokio::spawn(async move {
            let _guard = guard;
            let mapper = make_mapper();
            if let Err(error) = bridge(stream, &config, mapper).await {
                eprintln!(
                    "{}: {}",
                    config.shim_name,
                    wire::one_line(&format!("{error:#}"), 240)
                );
            }
        });
    }
}

/// Bridges one gateway TCP stream to `config.upstream` through `mapper`.
///
/// Connects to the upstream first so a server that is down or full refuses the gateway's handshake and the hardpoint's
/// probe fails over to its fallback; then carries frames both ways through `mapper`.
///
/// # Errors
/// Connecting to the upstream, completing the gateway handshake, or reading/writing frames fails.
pub async fn bridge<M: ShimMapper>(
    stream: TcpStream,
    config: &CarrierConfig,
    mut mapper: M,
) -> Result<()> {
    check_ws_upstream(&config.upstream)?;
    let cfg = ws_config();
    let (upstream, _) = timeout(
        UPSTREAM_CONNECT_TIMEOUT,
        connect_async_with_config(config.upstream.as_str(), Some(cfg), false),
    )
    .await
    .with_context(|| format!("{} did not answer in time", config.upstream_label))?
    .with_context(|| format!("connect to {}", config.upstream_label))?;
    // Bounded, so a peer that opens the socket and never upgrades does not hold an upstream session.
    // hardened frames only when this shim was launched with `--worker-protocol` AND the gateway
    // offered them on its upgrade; the echoed header tells the gateway to run the HANDSHAKE. A gateway that offered
    // nothing (one from before the offer) gets a legacy carrier, whatever the launch flag says.
    let mut hardened = false;
    let accept_offer =
        |request: &Request, mut response: Response| -> Result<Response, ErrorResponse> {
            if config.worker_protocol
                && worker_protocol::request_offers_worker_protocol(request.headers())
            {
                hardened = true;
                worker_protocol::accept_worker_protocol(response.headers_mut());
            }
            Ok(response)
        };
    let worker = timeout(
        UPSTREAM_CONNECT_TIMEOUT,
        accept_hdr_async_with_config(stream, accept_offer, Some(cfg)),
    )
    .await
    .context("the gateway's handshake did not finish in time")?
    .context("the gateway's handshake")?;
    let (mut upstream_tx, mut upstream_rx) = upstream.split();
    let (mut worker_tx, mut worker_rx) = worker.split();
    let initial_binary = if hardened {
        let (_hs, leftover) = worker_protocol::negotiate_server_handshake(
            &mut worker_tx,
            &mut worker_rx,
            UPSTREAM_CONNECT_TIMEOUT,
        )
        .await?;
        leftover
    } else {
        Vec::new()
    };
    let init = mapper.on_connect();
    dispatch_outs(
        &mut upstream_tx,
        &mut worker_tx,
        &config.upstream_label,
        init,
    )
    .await?;
    if !initial_binary.is_empty() {
        handle_worker_binary(
            config,
            &mut mapper,
            &mut upstream_tx,
            &mut worker_tx,
            &initial_binary,
        )
        .await?;
    }
    loop {
        let outs = tokio::select! {
            message = worker_rx.next() => match message {
                Some(Ok(Message::Binary(bytes))) => {
                    if hardened {
                        handle_worker_binary(
                            config,
                            &mut mapper,
                            &mut upstream_tx,
                            &mut worker_tx,
                            &bytes,
                        )
                        .await?;
                        continue;
                    }
                    mapper.on_worker_audio(&bytes)
                }
                Some(Ok(Message::Text(text))) => mapper.on_worker_text(&text),
                Some(Ok(Message::Close(_))) | None => break,
                Some(Ok(_)) => continue,
                Some(Err(error)) => return Err(error).context("read from the gateway"),
            },
            message = upstream_rx.next() => match message {
                Some(Ok(Message::Text(text))) => mapper.on_upstream_text(&text),
                Some(Ok(Message::Binary(bytes))) => mapper.on_upstream_binary(&bytes),
                // The gateway reads a closed worker wire as a terminal transport error and rebuilds.
                Some(Ok(Message::Close(_))) | None => break,
                Some(Ok(_)) => continue,
                Some(Err(error)) => return Err(error).with_context(|| format!("read from {}", config.upstream_label)),
            },
        };
        dispatch_outs(
            &mut upstream_tx,
            &mut worker_tx,
            &config.upstream_label,
            outs,
        )
        .await?;
    }
    match timeout(CLOSE_TIMEOUT, upstream_tx.close()).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => eprintln!(
            "{}: closing {}: {}",
            config.shim_name,
            config.upstream_label,
            wire::one_line(&format!("{error:#}"), 240)
        ),
        Err(_) => eprintln!(
            "{}: closing {} timed out",
            config.shim_name, config.upstream_label
        ),
    }
    match timeout(CLOSE_TIMEOUT, worker_tx.close()).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => eprintln!(
            "{}: closing the gateway's connection: {}",
            config.shim_name,
            wire::one_line(&format!("{error:#}"), 240)
        ),
        Err(_) => eprintln!(
            "{}: closing the gateway's connection timed out",
            config.shim_name
        ),
    }
    Ok(())
}

async fn handle_worker_binary<M, U, W>(
    config: &CarrierConfig,
    mapper: &mut M,
    upstream_tx: &mut U,
    worker_tx: &mut W,
    bytes: &[u8],
) -> Result<()>
where
    M: ShimMapper,
    U: Sink<Message, Error = WsError> + Unpin,
    W: Sink<Message, Error = WsError> + Unpin,
{
    match worker_protocol::classify_inbound_binary(bytes) {
        Ok(worker_protocol::InboundBinary::Pcm(pcm)) => {
            let outs = mapper.on_worker_audio(pcm);
            dispatch_outs(upstream_tx, worker_tx, &config.upstream_label, outs).await
        }
        Ok(worker_protocol::InboundBinary::Marker(marker_id)) => {
            let outs = mapper.on_worker_text(r#"{"type":"flush"}"#);
            dispatch_outs(upstream_tx, worker_tx, &config.upstream_label, outs).await?;
            let echo = worker_protocol::encode_marker_echo(marker_id)?;
            timeout(FRAME_WRITE_TIMEOUT, worker_tx.send(Message::Binary(echo)))
                .await
                .context("send MARKER_ECHO to the gateway timed out")?
                .context("send MARKER_ECHO to the gateway")
        }
        Err(err) => {
            if let Ok(err_wire) = worker_protocol::encode_error_frame(&err.to_string()) {
                let _ = timeout(CLOSE_TIMEOUT, worker_tx.send(Message::Binary(err_wire))).await;
            }
            let _ = timeout(CLOSE_TIMEOUT, worker_tx.send(Message::Close(None))).await;
            Err(err)
        }
    }
}
