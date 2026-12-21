use std::time::Duration;

use anyhow::{bail, Context as _, Result};
use futures_util::{Sink, SinkExt as _, Stream, StreamExt as _};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};

pub const WORKER_PROTOCOL_VERSION: u32 = 1;
pub const FRAME_HEADER_BYTES: usize = 5;
pub const MAX_FRAME_PAYLOAD_BYTES: usize = 1024 * 1024;
pub const HANDSHAKE_PAYLOAD_BYTES: usize = 8;
pub const MARKER_PAYLOAD_BYTES: usize = 8;
const MAX_HANDSHAKE_BUFFER_BYTES: usize = FRAME_HEADER_BYTES + MAX_FRAME_PAYLOAD_BYTES;

/// The WebSocket upgrade header that negotiates these frames. The gateway offers it (value: the
/// highest protocol version it speaks); a carrier launched with `--worker-protocol` echoes it with
/// [`WORKER_PROTOCOL_VERSION`] and only then expects the HANDSHAKE. The gateway's `stt/worker_wire.rs` spells the same
/// name.
pub const WORKER_PROTOCOL_WS_HEADER: &str = "x-vulpine-worker-protocol";

/// Whether the gateway's upgrade request offers a protocol version this carrier speaks.
pub fn request_offers_worker_protocol(
    headers: &tokio_tungstenite::tungstenite::http::HeaderMap,
) -> bool {
    headers
        .get(WORKER_PROTOCOL_WS_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u32>().ok())
        .is_some_and(|offered| offered >= WORKER_PROTOCOL_VERSION)
}

/// Take the gateway's offer in the `101` answer.
pub fn accept_worker_protocol(headers: &mut tokio_tungstenite::tungstenite::http::HeaderMap) {
    headers.insert(
        WORKER_PROTOCOL_WS_HEADER,
        tokio_tungstenite::tungstenite::http::HeaderValue::from(WORKER_PROTOCOL_VERSION),
    );
}

pub const FRAME_HANDSHAKE: u8 = 1;
pub const FRAME_PCM_CHUNK: u8 = 2;
pub const FRAME_MARKER: u8 = 3;
pub const FRAME_MARKER_ECHO: u8 = 4;
pub const FRAME_ERROR: u8 = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NegotiatedHandshake {
    pub protocol_version: u32,
    pub model_version: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboundBinary<'a> {
    Pcm(&'a [u8]),
    Marker(u64),
}

pub fn encode_frame(frame_type: u8, payload: &[u8]) -> Result<Vec<u8>> {
    if payload.len() > MAX_FRAME_PAYLOAD_BYTES {
        bail!(
            "worker protocol payload length {} exceeds {MAX_FRAME_PAYLOAD_BYTES}",
            payload.len()
        );
    }
    let len = u32::try_from(payload.len())?;
    let mut out = Vec::with_capacity(FRAME_HEADER_BYTES + payload.len());
    out.push(frame_type);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

pub fn encode_handshake(protocol_version: u32, model_version: u32) -> Result<Vec<u8>> {
    let mut payload = [0_u8; HANDSHAKE_PAYLOAD_BYTES];
    payload[..4].copy_from_slice(&protocol_version.to_be_bytes());
    payload[4..8].copy_from_slice(&model_version.to_be_bytes());
    encode_frame(FRAME_HANDSHAKE, &payload)
}

pub fn encode_marker_echo(marker_id: u64) -> Result<Vec<u8>> {
    encode_frame(FRAME_MARKER_ECHO, &marker_id.to_be_bytes())
}

pub fn encode_error_frame(message: &str) -> Result<Vec<u8>> {
    let clean = crate::wire::one_line(message, 512);
    encode_frame(FRAME_ERROR, clean.as_bytes())
}

fn decode_frame_prefix(data: &[u8]) -> Result<Option<(u8, Vec<u8>, usize)>> {
    if data.len() < FRAME_HEADER_BYTES {
        return Ok(None);
    }
    let frame_type = data[0];
    let len = u32::from_be_bytes([data[1], data[2], data[3], data[4]]) as usize;
    if len > MAX_FRAME_PAYLOAD_BYTES {
        bail!("worker protocol frame payload {len} exceeds {MAX_FRAME_PAYLOAD_BYTES}");
    }
    let total = FRAME_HEADER_BYTES
        .checked_add(len)
        .context("worker protocol frame length overflow")?;
    if data.len() < total {
        return Ok(None);
    }
    Ok(Some((
        frame_type,
        data[FRAME_HEADER_BYTES..total].to_vec(),
        total,
    )))
}

async fn fail_handshake<S>(worker_tx: &mut S, message: &str) -> anyhow::Error
where
    S: Sink<Message, Error = WsError> + Unpin,
{
    const FAIL_SEND_TIMEOUT: Duration = Duration::from_secs(2);
    if let Ok(err_wire) = encode_error_frame(message) {
        let _ = timeout(FAIL_SEND_TIMEOUT, worker_tx.send(Message::Binary(err_wire))).await;
    }
    let _ = timeout(FAIL_SEND_TIMEOUT, worker_tx.send(Message::Close(None))).await;
    anyhow::anyhow!("{message}")
}

pub async fn negotiate_server_handshake<S, R>(
    worker_tx: &mut S,
    worker_rx: &mut R,
    deadline: Duration,
) -> Result<(NegotiatedHandshake, Vec<u8>)>
where
    S: Sink<Message, Error = WsError> + Unpin,
    R: Stream<Item = std::result::Result<Message, WsError>> + Unpin,
{
    let mut buffer = Vec::new();
    let received = timeout(deadline, async {
        loop {
            if let Some((frame_type, payload, consumed)) = decode_frame_prefix(&buffer)? {
                buffer.drain(..consumed);
                return Ok::<_, anyhow::Error>((frame_type, payload, buffer));
            }
            let message = worker_rx
                .next()
                .await
                .context("gateway closed before completing worker handshake")?
                .context("read gateway worker handshake")?;
            match message {
                Message::Binary(bytes) => {
                    if buffer.len().saturating_add(bytes.len()) > MAX_HANDSHAKE_BUFFER_BYTES {
                        bail!("gateway worker handshake exceeded bounded frame buffer");
                    }
                    buffer.extend_from_slice(&bytes);
                }
                Message::Close(_) => bail!("gateway closed before completing worker handshake"),
                _ => bail!("gateway emitted non-binary frame during worker handshake"),
            }
        }
    })
    .await;

    let (frame_type, payload, leftover) = match received {
        Ok(Ok(parts)) => parts,
        Ok(Err(err)) => {
            let msg = format!("{err:#}");
            return Err(fail_handshake(worker_tx, &msg).await);
        }
        Err(_) => {
            let msg = format!(
                "gateway worker handshake timed out after {}ms",
                deadline.as_millis()
            );
            return Err(fail_handshake(worker_tx, &msg).await);
        }
    };

    if frame_type != FRAME_HANDSHAKE {
        return Err(fail_handshake(
            worker_tx,
            &format!("expected HANDSHAKE frame (1), got {frame_type}"),
        )
        .await);
    }
    if payload.len() != HANDSHAKE_PAYLOAD_BYTES {
        return Err(fail_handshake(
            worker_tx,
            &format!(
                "invalid HANDSHAKE payload length: {} != {HANDSHAKE_PAYLOAD_BYTES}",
                payload.len()
            ),
        )
        .await);
    }
    let proto = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
    let model = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]);
    if proto != WORKER_PROTOCOL_VERSION {
        return Err(fail_handshake(
            worker_tx,
            &format!(
                "unsupported protocol version: got {proto}, supported {WORKER_PROTOCOL_VERSION}"
            ),
        )
        .await);
    }
    let ack = encode_handshake(WORKER_PROTOCOL_VERSION, model)?;
    timeout(deadline, worker_tx.send(Message::Binary(ack)))
        .await
        .context("send worker handshake ack timed out")?
        .context("send worker handshake ack")?;
    Ok((
        NegotiatedHandshake {
            protocol_version: WORKER_PROTOCOL_VERSION,
            model_version: model,
        },
        leftover,
    ))
}

pub fn classify_inbound_binary(bytes: &[u8]) -> Result<InboundBinary<'_>> {
    if bytes.len() == FRAME_HEADER_BYTES + MARKER_PAYLOAD_BYTES
        && bytes[0] == FRAME_MARKER
        && u32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]) as usize
            == MARKER_PAYLOAD_BYTES
    {
        let mut raw = [0_u8; MARKER_PAYLOAD_BYTES];
        raw.copy_from_slice(&bytes[FRAME_HEADER_BYTES..]);
        return Ok(InboundBinary::Marker(u64::from_be_bytes(raw)));
    }
    if bytes.len() >= FRAME_HEADER_BYTES && bytes[0] == FRAME_PCM_CHUNK {
        let len = u32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]) as usize;
        if len == bytes.len() - FRAME_HEADER_BYTES {
            return Ok(InboundBinary::Pcm(&bytes[FRAME_HEADER_BYTES..]));
        }
    }
    if bytes.len().is_multiple_of(4) {
        return Ok(InboundBinary::Pcm(bytes));
    }
    bail!(
        "unrecognized binary frame ({} bytes, tag {}) under hardened worker protocol",
        bytes.len(),
        bytes.first().copied().unwrap_or(0)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_handles_marker_pcm_chunk_raw_pcm_and_rejects_corrupt() {
        let marker = encode_frame(FRAME_MARKER, &99_u64.to_be_bytes()).unwrap();
        assert_eq!(
            classify_inbound_binary(&marker).unwrap(),
            InboundBinary::Marker(99)
        );
        let chunk = encode_frame(FRAME_PCM_CHUNK, &[1, 2, 3, 4]).unwrap();
        assert_eq!(
            classify_inbound_binary(&chunk).unwrap(),
            InboundBinary::Pcm(&[1, 2, 3, 4])
        );
        let raw_pcm = [0_u8; 16];
        assert_eq!(
            classify_inbound_binary(&raw_pcm).unwrap(),
            InboundBinary::Pcm(&raw_pcm)
        );
        assert!(classify_inbound_binary(&[9, 0, 0]).is_err());
    }

    use tokio::net::TcpListener;
    use tokio_tungstenite::{accept_async, connect_async, tungstenite::client::IntoClientRequest};

    use crate::carrier::{bridge, CarrierConfig, CarrierOut, ShimMapper};

    struct EchoFlushMapper;
    impl ShimMapper for EchoFlushMapper {
        fn on_worker_audio(&mut self, bytes: &[u8]) -> Vec<CarrierOut> {
            vec![CarrierOut::UpstreamBinary(bytes.to_vec())]
        }
        fn on_worker_text(&mut self, text: &str) -> Vec<CarrierOut> {
            if text.contains("flush") {
                vec![CarrierOut::WorkerText(r#"{"type":"flushed"}"#.to_string())]
            } else {
                Vec::new()
            }
        }
        fn on_upstream_text(&mut self, _text: &str) -> Vec<CarrierOut> {
            Vec::new()
        }
    }

    /// A mock upstream that takes every frame and answers nothing; returns its url.
    async fn spawn_upstream() -> String {
        let upstream_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let upstream_url = format!("ws://{}/stream", upstream_listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((s, _)) = upstream_listener.accept().await {
                tokio::spawn(async move {
                    if let Ok(mut ws) = accept_async(s).await {
                        while let Some(Ok(msg)) = ws.next().await {
                            if matches!(msg, Message::Close(_)) {
                                break;
                            }
                        }
                    }
                });
            }
        });
        upstream_url
    }

    /// The upgrade request today's gateway sends with `[adapters.worker_protocol]` on (`stt/worker_wire.rs`).
    fn offering_request(
        addr: std::net::SocketAddr,
    ) -> tokio_tungstenite::tungstenite::handshake::client::Request {
        let mut request = format!("ws://{addr}").into_client_request().unwrap();
        request.headers_mut().insert(
            WORKER_PROTOCOL_WS_HEADER,
            tokio_tungstenite::tungstenite::http::HeaderValue::from(WORKER_PROTOCOL_VERSION),
        );
        request
    }

    #[tokio::test]
    async fn carrier_bridge_speaks_hardened_handshake_and_marker_echo_and_fails_loud_on_mismatch() {
        let upstream_url = spawn_upstream().await;

        let cfg = CarrierConfig::new("test-shim", "upstream", &upstream_url)
            .unwrap()
            .with_worker_protocol(true);

        // Case 1: valid HANDSHAKE + MARKER -> flushed + MARKER_ECHO.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let cfgx = cfg.clone();
        let srv = tokio::spawn(async move {
            let (s, _) = listener.accept().await.unwrap();
            bridge(s, &cfgx, EchoFlushMapper).await
        });
        let (mut ws, answer) = connect_async(offering_request(addr)).await.unwrap();
        assert!(
            answer.headers().contains_key(WORKER_PROTOCOL_WS_HEADER),
            "a --worker-protocol carrier takes the offer"
        );
        ws.send(Message::Binary(
            encode_handshake(WORKER_PROTOCOL_VERSION, 7).unwrap(),
        ))
        .await
        .unwrap();
        let Message::Binary(ack) = ws.next().await.unwrap().unwrap() else {
            panic!("expected handshake ack");
        };
        assert_eq!(ack, encode_handshake(WORKER_PROTOCOL_VERSION, 7).unwrap());
        let marker = encode_frame(FRAME_MARKER, &123_u64.to_be_bytes()).unwrap();
        ws.send(Message::Binary(marker)).await.unwrap();
        let Message::Text(flushed) = ws.next().await.unwrap().unwrap() else {
            panic!("expected flushed text before marker echo");
        };
        assert!(flushed.contains("flushed"));
        let Message::Binary(echo) = ws.next().await.unwrap().unwrap() else {
            panic!("expected marker echo");
        };
        assert_eq!(echo, encode_marker_echo(123).unwrap());
        ws.close(None).await.unwrap();
        srv.await.unwrap().unwrap();

        // Case 2: unsupported protocol version sends ERROR frame and fails loud.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            let (s, _) = listener.accept().await.unwrap();
            bridge(s, &cfg, EchoFlushMapper).await
        });
        let (mut ws, _) = connect_async(offering_request(addr)).await.unwrap();
        ws.send(Message::Binary(encode_handshake(99, 7).unwrap()))
            .await
            .unwrap();
        let Message::Binary(err_bytes) = ws.next().await.unwrap().unwrap() else {
            panic!("expected binary ERROR frame");
        };
        assert_eq!(err_bytes[0], FRAME_ERROR);
        assert!(String::from_utf8_lossy(&err_bytes[5..]).contains("unsupported protocol version"));
        assert!(srv.await.unwrap().is_err());
    }

    /// The two skewed pairings a roll makes. A carrier launched without `--worker-protocol`
    /// (every shim launch today, and 's carrier) answers an offering gateway without the header and takes its
    /// binary as PCM; a `--worker-protocol` carrier met by a gateway that offers nothing (one from before the offer)
    /// stays legacy too, instead of waiting for a HANDSHAKE that never comes.
    #[tokio::test]
    async fn carrier_stays_legacy_unless_launched_hardened_and_offered() {
        for (launched_hardened, offered) in [(false, true), (true, false), (false, false)] {
            let upstream_url = spawn_upstream().await;
            let cfg = CarrierConfig::new("test-shim", "upstream", &upstream_url)
                .unwrap()
                .with_worker_protocol(launched_hardened);
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let srv = tokio::spawn(async move {
                let (s, _) = listener.accept().await.unwrap();
                bridge(s, &cfg, EchoFlushMapper).await
            });
            let request = if offered {
                offering_request(addr)
            } else {
                format!("ws://{addr}").into_client_request().unwrap()
            };
            let (mut ws, answer) = connect_async(request).await.unwrap();
            assert!(
                !answer.headers().contains_key(WORKER_PROTOCOL_WS_HEADER),
                "launched_hardened={launched_hardened} offered={offered}: no offer taken"
            );
            // Legacy wire: PCM goes upstream, the flush is answered in text, the session stays open.
            ws.send(Message::Binary(vec![0_u8; 16])).await.unwrap();
            ws.send(Message::Text(r#"{"type":"flush"}"#.to_string()))
                .await
                .unwrap();
            let Message::Text(flushed) = ws.next().await.unwrap().unwrap() else {
                panic!("launched_hardened={launched_hardened} offered={offered}: expected the text flush answer");
            };
            assert!(flushed.contains("flushed"));
            ws.close(None).await.unwrap();
            srv.await.unwrap().unwrap();
        }
    }
}
