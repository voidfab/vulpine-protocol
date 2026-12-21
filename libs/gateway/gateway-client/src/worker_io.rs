use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use std::time::Duration;

use futures_util::stream::{SplitSink, SplitStream};
use futures_util::SinkExt;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{client_async, WebSocketStream};
use vulpine_protocol::{ClientControl, ClientOwnerReceipt, ServerEvent};

use crate::close_policy::LinkRefusedState;
use crate::liveness::Liveness;
use crate::{
    BoxedIo, ClientError, ClientEvent, Command, ConnectionState, Dialer, DisconnectReason,
    PcmFrame, RenderFrame, CLOSE_PROTOCOL_ERROR,
};

pub(crate) type Socket = WebSocketStream<BoxedIo>;
pub(crate) type Sink = SplitSink<Socket, Message>;
pub(crate) type Reply = oneshot::Sender<Result<ServerEvent, ClientError>>;

pub(crate) struct Outputs {
    pub events: mpsc::UnboundedSender<ClientEvent>,
    pub pcm: mpsc::Sender<PcmFrame>,
    pub renders: mpsc::UnboundedSender<RenderFrame>,
    pub state: watch::Sender<ConnectionState>,
    pub refused: watch::Sender<Option<LinkRefusedState>>,
    pub pcm_dropped: Arc<AtomicU64>,
    pub offered: Arc<std::sync::RwLock<Vec<String>>>,
}

pub(crate) enum SessionEnd {
    Shutdown,
    Lost(DisconnectReason),
    RetryNow(DisconnectReason),
    Hold(String),
    Parked,
    UpdateHeld,
    Refused {
        reason: DisconnectReason,
        refused: LinkRefusedState,
    },
}

pub(crate) enum Step {
    Continue,
    Close {
        code: u16,
        reason: &'static str,
        end: SessionEnd,
    },
    End(SessionEnd),
    Sever(SessionEnd),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    AwaitingHello,
    AwaitingCapabilities,
    Accepted,
}

pub(crate) struct AudioMeta {
    pub turn_id: String,
    pub index: String,
    pub byte_len: u32,
    pub sample_rate_hz: u32,
    pub channels: u16,
}

pub(crate) struct Receipt {
    pub owner: ClientOwnerReceipt,
    pub input_sample_rate_hz: u32,
    pub input_channels: u16,
    pub binary_audio: bool,
    pub features: Vec<String>,
}

pub(crate) struct Session {
    pub stage: Stage,
    pub resumed: bool,
    /// Declared on this socket, narrowed by the receipt and any withdrawal.
    pub reply_guide: bool,
    pub bound_at: Option<Instant>,
    pub audio: Option<AudioMeta>,
    pub live: Liveness,
    pub handshake_deadline: Instant,
}

pub(crate) fn protocol_close(reason: &'static str) -> Step {
    Step::Close {
        code: CLOSE_PROTOCOL_ERROR,
        reason,
        end: SessionEnd::Lost(DisconnectReason::ProtocolError(reason.into())),
    }
}

pub(crate) fn refuse_unbound(command: Command) {
    if let Command::Request { reply, .. } = command {
        let _ = reply.send(Err(ClientError::NotBound));
    }
}

pub(crate) async fn send_control(
    sink: &mut Sink,
    control: &ClientControl,
) -> Result<(), DisconnectReason> {
    let text = serde_json::to_string(control)
        .map_err(|error| DisconnectReason::Transport(format!("encode: {error}")))?;
    sink.send(Message::Text(text))
        .await
        .map_err(|error| DisconnectReason::Transport(error.to_string()))
}

pub(crate) async fn connect(
    url: String,
    dialer: &Dialer,
    connect_timeout: Duration,
) -> Result<Socket, DisconnectReason> {
    let dial = (dialer)(url.clone());
    let connect = async move {
        let stream = dial
            .await
            .map_err(|error| DisconnectReason::ConnectFailed(error.to_string()))?;
        #[cfg(feature = "rustls-tls")]
        let stream = crate::tls::wrap(&url, stream)
            .await
            .map_err(|error| DisconnectReason::ConnectFailed(format!("tls: {error}")))?;
        client_async(url, stream)
            .await
            .map(|(socket, _)| socket)
            .map_err(|error| DisconnectReason::ConnectFailed(error.to_string()))
    };
    match tokio::time::timeout(connect_timeout, connect).await {
        Ok(result) => result,
        Err(_) => Err(DisconnectReason::ConnectFailed("timed out".into())),
    }
}

pub(crate) async fn sever(sink: Sink, stream: SplitStream<Socket>) {
    if let Ok(mut socket) = sink.reunite(stream) {
        let _ = tokio::io::AsyncWriteExt::shutdown(socket.get_mut()).await;
    }
}

pub(crate) async fn close(sink: &mut Sink, code: u16, reason: &'static str) {
    let frame = CloseFrame {
        code: CloseCode::from(code),
        reason: reason.into(),
    };
    let _ = sink.send(Message::Close(Some(frame))).await;
}
