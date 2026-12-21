//! `vulpine_client`: the shell-neutral Rust client of the Voice Gateway
//! .
//!
//! One tokio worker task owns the WebSocket. It runs the bind the TypeScript
//! Client Core runs (libs/gateway/gateway-client-ts/src/index.ts: the gateway `hello`,
//! the client `hello` with a Fresh or Resume owner, `capabilities_accepted`,
//! then `start_session`), keeps the receive-silence watchdog (a `get_state`
//! probe after 5 s of silence, a close 15 s after the probe), reconnects with
//! backoff (1 s x 1.5, capped at 30 s) and resumes the owner it was admitted
//! as. A shell talks to it through [`GatewayClient`] (commands) and
//! [`ClientStreams`] (typed events, gateway PCM, render frames).
//!
//! The dependency rule (the vet's goddard and pioneer entries): this crate
//! depends on `libs/gateway/gateway-protocol` and the async transport only. No UI crate and
//! no gateway crate, so a GPUI shell, a TUI and an iOS FFI share it without
//! reaching gateway-owned code.
//!
//! Round 2: `wss://` with the `rustls-tls` feature
//! percent jitter on the backoff (549), the owner receipt kept
//! in a 0600 file so a restarted shell resumes (550, [`OwnerStore`]) and an
//! observer's answer to the observed session's dialog, proven by that
//! session's owner receipt (613, [`GatewayClient::answer_observed`]).

mod backoff;
mod close_policy;
mod frames;
pub mod hardpoint_transition;
#[cfg(test)]
mod lib_tests;
mod link_health;
mod liveness;
mod observe;
mod offered;
mod owner_store;
mod path_hysteresis;
mod routes;
#[cfg(feature = "rustls-tls")]
mod tls;
mod unreached;
mod wake;
mod worker;
mod worker_io;

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub use backoff::{Backoff, BackoffPolicy, DEFAULT_JITTER_PERCENT};
pub use close_policy::{
    evaluate_gateway_close, has_stable_bound_uptime, normalize_refusal_threshold,
    sanitize_close_detail, ClosePolicyConfig, ClosePolicyInput, ClosePolicyOutcome,
    ClosePolicyState, LinkRefusedReason, LinkRefusedState, DEFAULT_RECONNECT_STABLE_UPTIME,
    DEFAULT_REFUSAL_STAND_DOWN_THRESHOLD, MAX_REFUSAL_THRESHOLD,
};
pub use frames::{decode_text, request_id_of, Frame, FrameError};
pub use link_health::{
    link_tick, LinkPolicy, LinkSample, LinkState, LinkTierDeadlines, LinkTracker, LinkVerdict,
};
pub use liveness::{Liveness, LivenessAction, LivenessPolicy};
pub use observe::{ObserveFollow, ObserveStep};
pub use offered::{control_offered, unoffered_field, OFFERED_CONTROLS, OFFERED_FIELDS};
pub use owner_store::{valid_client_name, OwnerStore, OwnerStoreError, CLIENTS_DIR, OWNER_FILE};
pub use path_hysteresis::{PathDecision, PathHysteresisPolicy, PathSample, PathSelector, PathTier};
pub use routes::{route_kind, GatewayRoute, RouteKind};
pub use unreached::UnreachedPolicy;
pub use vulpine_protocol as protocol;
pub use wake::{SystemWakeClock, WakeCause, WakeClock, WakeDetector, WakeEdge, WakePolicy};

use vulpine_protocol::{
    AudioCapabilities, ClientControl, ClientOwnerHello, ClientOwnerReceipt, FrontendCapabilities,
    FrontendKind, FrontendRole, RenderComponentKind, RenderData, RenderStatus, ServerEvent,
    PROTOCOL_VERSION,
};

/// Whether this build dials `wss://` (the `rustls-tls` feature).
pub const TLS: bool = cfg!(feature = "rustls-tls");
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot, watch};

/// Close code for a frame that breaks the bind's order or shape.
pub const CLOSE_PROTOCOL_ERROR: u16 = 4002;
/// Close code for a text frame that is not a gateway event.
pub const CLOSE_MESSAGE_PROCESSING_FAILED: u16 = 4011;
/// Close code for a socket that answered no liveness probe.
pub const CLOSE_GATEWAY_SILENT: u16 = 4014;

/// The microphone rate the gateway requires of a frontend that declares PCM
/// (its recogniser's rate). A text-only `ui` client declares none
/// .
pub const GATEWAY_INPUT_SAMPLE_RATE_HZ: u32 = 24_000;

/// The feature names the TypeScript Client Core declares (`CLIENT_FEATURES`).
pub const CLIENT_FEATURES: &[&str] = &[
    "presence",
    "procedure",
    "mood",
    "chips",
    "get_state",
    "session_lifecycle",
    "readiness",
];

/// Most requests waiting for an answer at once.
pub const MAX_PENDING_REQUESTS: usize = 256;
/// Gateway PCM frames buffered for a shell that is not reading them.
pub const PCM_CHANNEL_CAPACITY: usize = 256;

/// The capabilities a text-and-panel frontend declares: kind `vigil`, role
/// `ui` (never arms, never owns a turn), no audio (the gateway
/// binds it text-only, `binary_audio: false`, and answers its typed turns in
/// text), no tools, the Core's features. A shell that plays the reply sets
/// `audio` to [`pcm_audio`].
pub fn ui_capabilities() -> FrontendCapabilities {
    FrontendCapabilities {
        protocol_version: PROTOCOL_VERSION,
        audio: None,
        kind: FrontendKind::Vigil,
        role: FrontendRole::Ui,
        features: CLIENT_FEATURES
            .iter()
            .map(|name| (*name).to_owned())
            .collect(),
        ..FrontendCapabilities::default()
    }
}

/// 24 kHz mono PCM in and out, no playback ack: the declaration of a shell
/// that captures the microphone and plays the reply.
pub fn pcm_audio() -> AudioCapabilities {
    AudioCapabilities {
        input_pcm: true,
        output_pcm: true,
        sample_rates_hz: vec![GATEWAY_INPUT_SAMPLE_RATE_HZ],
        frame_ms: None,
        reference_channel: false,
        playback_ack: false,
    }
}

/// What the client asks for once the bind is accepted (`start_session`).
#[derive(Debug, Clone, PartialEq)]
pub struct SessionRequest {
    pub agent: String,
    /// Absent = sent empty, so the gateway's `[frontend] default_workspace`
    /// applies, as the Glyph and the Client Core's
    /// `workspaceOverride: ''` do. The repo-relative the brain's catalog
    /// this used to fill in resolves only on a gateway that serves a
    /// checkout; a friend's Gateway.app refused it. A named workspace is sent
    /// as named.
    pub workspace: Option<String>,
    pub loadout: Option<String>,
    pub persona: Option<String>,
    pub voice: Option<String>,
    pub model: Option<String>,
}

impl SessionRequest {
    pub fn agent(agent: impl Into<String>) -> Self {
        Self {
            agent: agent.into(),
            workspace: None,
            loadout: None,
            persona: None,
            voice: None,
            model: None,
        }
    }

    pub fn control(&self) -> ClientControl {
        ClientControl::StartSession {
            interaction_mode: None,
            agent: self.agent.clone(),
            workspace: self.workspace.clone().unwrap_or_default(),
            loadout: self.loadout.clone(),
            persona: self.persona.clone().filter(|value| !value.is_empty()),
            voice: self.voice.clone().filter(|value| !value.is_empty()),
            model: self.model.clone().filter(|value| !value.is_empty()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ClientConfig {
    /// `ws://host:port[/path]`, or `wss://` with the `rustls-tls` feature
    /// . No credentials in the URL.
    pub gateway_url: String,
    /// The `client` name in the hello (the Admin's Voice panel shows it).
    pub client_id: String,
    pub capabilities: FrontendCapabilities,
    /// `None` binds without starting a session.
    pub session: Option<SessionRequest>,
    /// A receipt from an earlier bind: the first hello resumes it.
    pub owner: Option<ClientOwnerReceipt>,
    pub debug_traces: Option<bool>,
    pub backoff: BackoffPolicy,
    pub liveness: LivenessPolicy,
    /// How long a dial (TCP + WebSocket upgrade) may take.
    pub connect_timeout: Duration,
    /// How long the bind (gateway hello to `capabilities_accepted`) may take.
    pub handshake_timeout: Duration,
    /// Where the owner receipt is kept between runs. With
    /// a store and no `owner`, the first hello resumes the stored receipt;
    /// every accepted bind writes its receipt back, and a refused resume
    /// clears it. `None` keeps the receipt in memory only.
    pub owner_store: Option<OwnerStore>,
    /// The route race: every way to reach the same gateway.
    /// Empty = `gateway_url` alone, as before. Otherwise every route is
    /// dialed at once and the first whose first frame is a gateway `hello`
    /// wins (`ClientEvent::RouteWon`); `handshake_timeout` bounds each
    /// route's wait for that hello. The owner receipt stays keyed on
    /// `gateway_url`.
    pub routes: Vec<GatewayRoute>,
    /// A slower schedule for dials that
    /// never connect, and when to stop dialing ([`UnreachedPolicy`]). `None`
    /// (the default) redials on `backoff` alone, for good, as before.
    pub unreached: Option<UnreachedPolicy>,
    /// Optional sleep/wake edge detector.
    pub wake: Option<WakePolicy>,
    /// Named close-code stand-down & bound-uptime backoff reset policy.
    pub close_policy: ClosePolicyConfig,
}

impl ClientConfig {
    /// A role `ui` client (see [`ui_capabilities`]) with the default timings.
    pub fn ui(gateway_url: impl Into<String>, client_id: impl Into<String>) -> Self {
        Self {
            gateway_url: gateway_url.into(),
            client_id: client_id.into(),
            capabilities: ui_capabilities(),
            session: None,
            owner: None,
            debug_traces: None,
            backoff: BackoffPolicy::default(),
            liveness: LivenessPolicy::default(),
            connect_timeout: Duration::from_secs(10),
            handshake_timeout: Duration::from_secs(15),
            owner_store: None,
            routes: Vec::new(),
            unreached: None,
            wake: None,
            close_policy: ClosePolicyConfig::default(),
        }
    }

    /// Keep the owner receipt under the vulpine state
    /// root, in a folder named by this config's `client_id`.
    pub fn persist_owner(mut self) -> Result<Self, OwnerStoreError> {
        self.owner_store = Some(OwnerStore::for_client(&self.client_id)?);
        Ok(self)
    }
}

/// Where the worker stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionState {
    Connecting,
    /// Socket open, waiting for `capabilities_accepted`.
    Binding,
    Bound,
    /// Waiting out a reconnect delay.
    Backoff,
    /// The owner was refused for good, or (with
    /// [`ClientConfig::unreached`]) no dial connected for the policy's limit;
    /// the worker waits for `reconnect()` or `shutdown()` and keeps the
    /// stored receipt.
    Held,
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisconnectReason {
    /// No frame answered the liveness probe; the client closed with 4014.
    GatewaySilent { silent: Duration, probe: Duration },
    /// The gateway broke the bind's order or shape; the client closed.
    ProtocolError(String),
    /// The gateway closed the socket.
    Closed { code: Option<u16>, reason: String },
    /// The socket failed under the client.
    Transport(String),
    /// The dial failed or timed out.
    ConnectFailed(String),
    /// `owner_busy` / `owner_attachment_capacity`: retried with the same owner.
    OwnerBusy(String),
    /// The shell asked for a fresh dial.
    Requested,
}

/// One gateway PCM payload, correlated with its `audio_chunk` metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcmFrame {
    pub turn_id: String,
    pub index: String,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub bytes: Vec<u8>,
}

/// One typed `render` event for the shell's render panel.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderFrame {
    pub render_id: String,
    pub kind: RenderComponentKind,
    pub data: RenderData,
    pub status: RenderStatus,
    pub ttl_ms: Option<u32>,
    /// (`card.v1`): the turn the render belongs to, as the gateway
    /// stamped it; `None` from an older gateway or an unbound producer (the
    /// shell then binds it to the turn in flight).
    pub turn_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ClientEvent {
    Connecting {
        attempt: u32,
    },
    /// The gateway accepted the bind. The receipt's token is redacted in its
    /// `Debug`; a shell that persists it must keep it private.
    Bound {
        owner: ClientOwnerReceipt,
        resumed: bool,
        features: Vec<String>,
        input_sample_rate_hz: u32,
    },
    /// Any typed gateway event except `audio_chunk` (on the PCM channel) and
    /// `render` (on the render channel), and except an answer a pending
    /// request took.
    Server(Box<ServerEvent>),
    /// A frame this build cannot type (a newer gateway's event).
    Unknown {
        event_type: String,
        raw: serde_json::Value,
    },
    /// The route race's winner, as the Core's `route_won`
    /// row: which route (by index, never its URL: a relay's URL can carry a
    /// token), the kind of hop, how long the race took, how many routes were
    /// dropped, and the reach the hello carries.
    RouteWon {
        route_index: usize,
        routes: usize,
        losers: usize,
        elapsed: Duration,
        url_kind: RouteKind,
        reach: Option<vulpine_protocol::ClientReach>,
    },
    /// The watchdog sent `get_state` after this much receive silence.
    Probe {
        silent: Duration,
    },
    Disconnected {
        reason: DisconnectReason,
    },
    ReconnectScheduled {
        delay: Duration,
    },
    /// [`ClientConfig::unreached`]: no dial connected for `silent`, and the
    /// worker has stopped dialing ([`ConnectionState::Held`]) until
    /// `reconnect()`. Never sent without that policy.
    Unreached {
        silent: Duration,
    },
    /// The stored owner was refused on resume (`owner_refused` /
    /// `owner_expired`); the next dial admits a fresh owner.
    OwnerResumeRefused {
        code: String,
    },
    /// The owner was refused for good; the worker holds (see
    /// [`ConnectionState::Held`]).
    OwnerHeld {
        code: String,
    },
    /// The owner file could not be read, written or
    /// cleared; the client goes on with the receipt in memory (a file
    /// others could read is never used).
    OwnerStoreFailed {
        error: OwnerStoreError,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientError {
    /// The worker task has stopped.
    WorkerGone,
    /// The bind is not accepted (connecting, backing off or held).
    NotBound,
    /// The socket dropped before the answer came.
    Disconnected,
    /// `request()` was given a control with no `request_id`.
    NoRequestId,
    DuplicateRequestId,
    TooManyPending,
    InvalidUrl(String),
    /// `send_pcm` from a client whose
    /// hello declared no microphone PCM; refused here, before the
    /// gateway's `audio_not_declared`.
    AudioNotDeclared,
    /// An additive control (`observed_answer`,
    /// `observe_session`, ...) to a gateway whose hello did not offer its
    /// feature; that gateway predates it and would refuse the frame as
    /// `invalid_json`, so it is never sent. Names the control's type, or
    /// `control.member` for an additive member ([`OFFERED_FIELDS`]).
    NotOffered(String),
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WorkerGone => f.write_str("the client worker has stopped"),
            Self::NotBound => f.write_str("the gateway bind is not accepted"),
            Self::Disconnected => f.write_str("the gateway socket dropped before the answer"),
            Self::NoRequestId => f.write_str("the control carries no request_id"),
            Self::DuplicateRequestId => f.write_str("that request_id is already pending"),
            Self::TooManyPending => f.write_str("too many requests are pending"),
            Self::InvalidUrl(why) => write!(f, "invalid gateway url: {why}"),
            Self::AudioNotDeclared => f.write_str("this client declared no microphone audio"),
            Self::NotOffered(control) => {
                write!(f, "the gateway's hello does not offer `{control}`")
            }
        }
    }
}

impl std::error::Error for ClientError {}

pub(crate) enum Command {
    Send(Box<ClientControl>),
    Request {
        control: Box<ClientControl>,
        request_id: String,
        reply: oneshot::Sender<Result<ServerEvent, ClientError>>,
    },
    Pcm(Vec<u8>),
    Probe,
    Reconnect,
    NetworkOnline,
    /// GGQ: close the socket (or stop the dial or the wait) and hold until `Reconnect` or `Shutdown`.
    Disconnect,
    /// `vulpine-glyphctl reconnect --hard`: end the byte stream under the socket with no Close
    /// frame, then the reconnect policy's own redial (a lost link, as after a 1006).
    DropTransport,
    /// The hello's room from now on; a bound socket is dropped and dialed again at once.
    Room(Option<String>),
    /// Declare (`on`) or withdraw one feature word from the next hello on; nothing is dropped
    /// or dialed (the gateway reads the words only in the hello).
    Feature {
        word: String,
        on: bool,
    },
    /// The persona and voice the next `start_session` asks for (a pick from the sheet); nothing is
    /// dropped or dialed, the person's `end_session` and `reconnect` follow in the same ordered channel.
    Profile {
        persona: Option<String>,
        voice: Option<String>,
    },
    Shutdown,
}

/// The receiving ends a shell drains.
pub struct ClientStreams {
    pub events: mpsc::UnboundedReceiver<ClientEvent>,
    /// Gateway reply audio; frames are dropped (and counted) when full.
    pub pcm: mpsc::Receiver<PcmFrame>,
    pub renders: mpsc::UnboundedReceiver<RenderFrame>,
}

/// The shell's handle: cheap to clone, every call is non-blocking except
/// [`GatewayClient::request`], which waits for the answer.
#[derive(Clone)]
pub struct GatewayClient {
    commands: mpsc::UnboundedSender<Command>,
    state: watch::Receiver<ConnectionState>,
    refused: watch::Receiver<Option<LinkRefusedState>>,
    next_request: Arc<AtomicU64>,
    pcm_dropped: Arc<AtomicU64>,
    /// The hello declared microphone PCM in.
    pcm_declared: bool,
    /// The features the gateway's last hello offered (its whole list,
    /// not only the agreed ones); an additive control goes only when its
    /// feature is here.
    offered: Arc<std::sync::RwLock<Vec<String>>>,
}

/// A byte stream the WebSocket runs over.
pub trait GatewayIo: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> GatewayIo for T {}

pub type BoxedIo = Box<dyn GatewayIo>;
pub type DialFuture = Pin<Box<dyn Future<Output = std::io::Result<BoxedIo>> + Send>>;
/// Opens the byte stream for one dial of a `ws://` URL; the WebSocket
/// upgrade runs over it. The default is TCP to the URL's host and port; a
/// test (or a shell with its own transport) passes another.
pub type Dialer = Arc<dyn Fn(String) -> DialFuture + Send + Sync>;

/// The `host:port` a `ws://` URL names (port 80 when absent; 443 for a
/// `wss://` URL).
pub fn gateway_authority(url: &str) -> Result<String, ClientError> {
    check_gateway_url(url)?;
    let (rest, default_port) = match url.strip_prefix("wss://") {
        Some(rest) => (rest, 443),
        None => (url.strip_prefix("ws://").unwrap_or(url), 80),
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let has_port = match authority.strip_prefix('[') {
        Some(v6) => v6.contains("]:"),
        None => authority.contains(':'),
    };
    Ok(if has_port {
        authority.to_owned()
    } else {
        format!("{authority}:{default_port}")
    })
}

/// The default dialer: TCP to the URL's host and port.
pub fn tcp_dialer() -> Dialer {
    Arc::new(|url: String| {
        Box::pin(async move {
            let authority = gateway_authority(&url).map_err(|error| {
                std::io::Error::new(std::io::ErrorKind::InvalidInput, error.to_string())
            })?;
            let stream = TcpStream::connect(authority).await?;
            stream.set_nodelay(true)?;
            Ok(Box::new(stream) as BoxedIo)
        }) as DialFuture
    })
}

/// Refuses a URL the worker cannot dial.
pub fn check_gateway_url(url: &str) -> Result<(), ClientError> {
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(ClientError::InvalidUrl(
            "control or whitespace in url".into(),
        ));
    }
    let rest = if let Some(rest) = url.strip_prefix("ws://") {
        rest
    } else if let Some(rest) = url.strip_prefix("wss://") {
        if !TLS {
            return Err(ClientError::InvalidUrl(
                "wss:// needs the rustls-tls feature this build does not have".into(),
            ));
        }
        rest
    } else {
        return Err(ClientError::InvalidUrl(
            "must start with ws:// (or wss://)".into(),
        ));
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    routes::validate_authority(authority).map_err(|why| ClientError::InvalidUrl(why.into()))
}

impl GatewayClient {
    /// Starts the worker on the current tokio runtime.
    pub fn spawn(config: ClientConfig) -> Result<(Self, ClientStreams), ClientError> {
        Self::spawn_with_dialer(config, tcp_dialer())
    }

    /// [`GatewayClient::spawn`] over another byte stream (an in-memory pipe
    /// in tests, a relay a shell already holds).
    pub fn spawn_with_dialer(
        config: ClientConfig,
        dialer: Dialer,
    ) -> Result<(Self, ClientStreams), ClientError> {
        let (client, streams, worker) =
            Self::build(config, dialer, Arc::new(SystemWakeClock::new()))?;
        tokio::spawn(worker.run());
        Ok((client, streams))
    }

    pub fn spawn_with_dialer_and_wake_clock(
        config: ClientConfig,
        dialer: Dialer,
        wake_clock: Arc<dyn WakeClock>,
    ) -> Result<(Self, ClientStreams), ClientError> {
        let (client, streams, worker) = Self::build(config, dialer, wake_clock)?;
        tokio::spawn(worker.run());
        Ok((client, streams))
    }

    /// Starts the worker on its own thread with its own runtime, for a shell
    /// that does not run tokio (a GPUI app, an FFI host).
    pub fn spawn_thread(
        config: ClientConfig,
    ) -> Result<(Self, ClientStreams, std::thread::JoinHandle<()>), ClientError> {
        let (client, streams, worker) =
            Self::build(config, tcp_dialer(), Arc::new(SystemWakeClock::new()))?;
        let thread = std::thread::Builder::new()
            .name("vulpine-client".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                if let Ok(runtime) = runtime {
                    runtime.block_on(worker.run());
                }
            })
            .map_err(|_| ClientError::WorkerGone)?;
        Ok((client, streams, thread))
    }

    fn build(
        config: ClientConfig,
        dialer: Dialer,
        wake_clock: Arc<dyn WakeClock>,
    ) -> Result<(Self, ClientStreams, worker::Worker), ClientError> {
        check_gateway_url(&config.gateway_url)?;
        for route in &config.routes {
            check_gateway_url(&route.url)?;
        }
        let pcm_declared = config
            .capabilities
            .audio
            .as_ref()
            .is_some_and(|audio| audio.input_pcm);
        let (commands, command_rx) = mpsc::unbounded_channel();
        let (events_tx, events) = mpsc::unbounded_channel();
        let (pcm_tx, pcm) = mpsc::channel(PCM_CHANNEL_CAPACITY);
        let (renders_tx, renders) = mpsc::unbounded_channel();
        let (state_tx, state) = watch::channel(ConnectionState::Connecting);
        let (refused_tx, refused) = watch::channel(None);
        let pcm_dropped = Arc::new(AtomicU64::new(0));
        let offered = Arc::new(std::sync::RwLock::new(Vec::new()));
        let worker = worker::Worker::new(
            config,
            dialer,
            wake_clock,
            command_rx,
            worker::Outputs {
                events: events_tx,
                pcm: pcm_tx,
                renders: renders_tx,
                state: state_tx,
                refused: refused_tx,
                pcm_dropped: pcm_dropped.clone(),
                offered: offered.clone(),
            },
        );
        let client = Self {
            commands,
            state,
            refused,
            next_request: Arc::new(AtomicU64::new(1)),
            pcm_dropped,
            pcm_declared,
            offered,
        };
        Ok((
            client,
            ClientStreams {
                events,
                pcm,
                renders,
            },
            worker,
        ))
    }

    pub fn state(&self) -> ConnectionState {
        *self.state.borrow()
    }

    /// A watch on the connection state, for a shell that redraws on change.
    pub fn watch_state(&self) -> watch::Receiver<ConnectionState> {
        self.state.clone()
    }

    pub fn refused(&self) -> Option<LinkRefusedState> {
        self.refused.borrow().clone()
    }

    pub fn watch_refused(&self) -> watch::Receiver<Option<LinkRefusedState>> {
        self.refused.clone()
    }

    pub fn is_bound(&self) -> bool {
        self.state() == ConnectionState::Bound
    }

    fn command(&self, command: Command) -> Result<(), ClientError> {
        self.commands
            .send(command)
            .map_err(|_| ClientError::WorkerGone)
    }

    /// Sends one control frame. Refused while the bind is not accepted (the
    /// Client Core sends nothing but its hello before then).
    /// An additive control is refused with [`ClientError::NotOffered`] when
    /// the gateway's hello did not offer its feature ([`OFFERED_CONTROLS`]).
    pub fn send(&self, control: ClientControl) -> Result<(), ClientError> {
        if !self.is_bound() {
            return Err(ClientError::NotBound);
        }
        self.check_offered(&control)?;
        self.command(Command::Send(Box::new(control)))
    }

    /// The features the gateway's last hello offered.
    pub fn offered_features(&self) -> Vec<String> {
        self.offered
            .read()
            .map(|features| features.clone())
            .unwrap_or_default()
    }

    fn check_offered(&self, control: &ClientControl) -> Result<(), ClientError> {
        let Some(control_type) = offered::control_type(control) else {
            return Ok(());
        };
        let offered = self.offered_features();
        if !control_offered(&control_type, &offered) {
            return Err(ClientError::NotOffered(control_type));
        }
        // a member its gateway would drop ([`OFFERED_FIELDS`]).
        match unoffered_field(control, &offered) {
            Some(field) => Err(ClientError::NotOffered(field)),
            None => Ok(()),
        }
    }

    /// Sends a control that carries a `request_id` and waits for the frame
    /// that echoes it (`tool_receipt`, `reading_progress`, `dictation_tidy`
    /// or an `error`). Fails with `Disconnected` if the socket drops first.
    pub async fn request(&self, control: ClientControl) -> Result<ServerEvent, ClientError> {
        let wire = serde_json::to_value(&control).map_err(|_| ClientError::NoRequestId)?;
        let request_id = request_id_of(&wire)
            .ok_or(ClientError::NoRequestId)?
            .to_owned();
        let (reply, answer) = oneshot::channel();
        self.command(Command::Request {
            control: Box::new(control),
            request_id,
            reply,
        })?;
        answer.await.map_err(|_| ClientError::WorkerGone)?
    }

    /// A fresh request id (`vc-<n>`) for this client.
    pub fn mint_request_id(&self) -> String {
        format!("vc-{}", self.next_request.fetch_add(1, Ordering::Relaxed))
    }

    /// `invoke_tool` through the typed door, answered by its `tool_receipt`.
    pub async fn invoke_tool(
        &self,
        name: impl Into<String>,
        input: serde_json::Value,
        timeout_secs: Option<u32>,
    ) -> Result<ServerEvent, ClientError> {
        let control = ClientControl::InvokeTool {
            name: name.into(),
            input,
            request_id: self.mint_request_id(),
            timeout_secs,
        };
        self.request(control).await
    }

    /// Asks for the `state` snapshot (it arrives as an event).
    pub fn get_state(&self) -> Result<(), ClientError> {
        self.send(ClientControl::GetState)
    }

    /// A typed turn, as the TUI's composer sends it.
    pub fn say(&self, text: impl Into<String>) -> Result<(), ClientError> {
        self.send(ClientControl::TextUtterance {
            text: text.into(),
            stt_source: None,
            utterance_id: None,
            capture: None,
        })
    }

    /// A typed turn carrying the shell's own id for the line: the gateway
    /// echoes it on the turn's `user_transcript`,
    /// so the shell matches its local echo by id. 1 to 64 of
    /// `[A-Za-z0-9._:-]`; any other id is not echoed.
    pub fn say_with_id(
        &self,
        text: impl Into<String>,
        utterance_id: impl Into<String>,
    ) -> Result<(), ClientError> {
        self.send(ClientControl::TextUtterance {
            text: text.into(),
            stt_source: None,
            utterance_id: Some(utterance_id.into()),
            capture: None,
        })
    }

    /// One binary frame of 24 kHz mono PCM16 microphone audio. Refused
    /// here (`AudioNotDeclared`) when the hello declared no microphone PCM
    /// a text-only client never sends a frame.
    pub fn send_pcm(&self, bytes: Vec<u8>) -> Result<(), ClientError> {
        if !self.pcm_declared {
            return Err(ClientError::AudioNotDeclared);
        }
        if !self.is_bound() {
            return Err(ClientError::NotBound);
        }
        self.command(Command::Pcm(bytes))
    }

    /// Follow another live session
    /// read-only (a `ui` client only): `None` asks for the sole live
    /// session that is not a ui. The gateway answers `observe_started`,
    /// then `observed` events, or an `error` naming the refusal.
    pub fn observe(&self, session_id: Option<String>) -> Result<(), ClientError> {
        self.send(ClientControl::ObserveSession { session_id })
    }

    /// Answer the dialog open on the session
    /// this client observes, as that session's owner. `owner` is the
    /// observed session's receipt (a shell of the same user reads it from
    /// that session's [`OwnerStore`]); the gateway checks it on the answer,
    /// in the observed session, against the owner the dialog was asked of.
    /// The settled dialog arrives as an `observed` `brain_ui_answered`
    /// (`answered_by: observer`); a refusal is an `error` (`observe_answer_*`).
    pub fn answer_observed(
        &self,
        session_id: impl Into<String>,
        text: impl Into<String>,
        owner: &ClientOwnerReceipt,
    ) -> Result<(), ClientError> {
        self.send(ClientControl::ObservedAnswer {
            session_id: session_id.into(),
            text: text.into(),
            owner: ClientOwnerHello::Resume {
                owner_id: owner.owner_id.clone(),
                resume_token: owner.resume_token.clone(),
            },
        })
    }

    /// Probe an open socket now (after a sleep or a network change) instead
    /// of trusting it; at most one probe is outstanding.
    pub fn probe(&self) -> Result<(), ClientError> {
        self.command(Command::Probe)
    }

    /// Drop the socket and dial again at once, resuming the owner; also the
    /// way out of [`ConnectionState::Held`].
    pub fn reconnect(&self) -> Result<(), ClientError> {
        self.command(Command::Reconnect)
    }

    /// Notify the worker of a network-online edge: resumes retryable stand-downs
    /// (`retry_on_online == true`) or backoff waits, but ignores fatal `4426` stand-down.
    pub fn network_online(&self) -> Result<(), ClientError> {
        self.command(Command::NetworkOnline)
    }

    /// GGQ (the Session card's Disconnect): close the socket, or stop the dial or the backoff wait, and
    /// hold in [`ConnectionState::Held`] with the stored owner kept; nothing is dialed until [`GatewayClient::reconnect`]
    /// (the card's Connect) or [`GatewayClient::shutdown`]. A frame sent while held is refused, never queued.
    pub fn disconnect(&self) -> Result<(), ClientError> {
        self.command(Command::Disconnect)
    }

    /// (`vulpine-glyphctl reconnect --hard`, the test verb the webview reached only through the shell's
    /// loopback forwarder): sever a socket that is up with NO WebSocket Close frame. The byte stream is shut down under
    /// it and dropped, so the gateway sees the transport go (`frontend_dropped {handshake: false}`, its transport-loss
    /// owner path), and the worker takes it as a lost link: [`ClientEvent::Disconnected`] with
    /// [`DisconnectReason::Transport`], the backoff, then a redial resuming the owner. A dial or a wait in progress has
    /// no socket to cut: the command is dropped.
    pub fn drop_transport(&self) -> Result<(), ClientError> {
        self.command(Command::DropTransport)
    }

    /// Declare `room` from the next hello on, without a new client: a socket that is
    /// up is dropped and dialed again at once, resuming the owner (the page's room change, which reconnects).
    pub fn set_room(&self, room: Option<String>) -> Result<(), ClientError> {
        self.command(Command::Room(room))
    }

    /// Declare (`on`) or withdraw the feature `word` from the next hello on (a reconnect, a
    /// restart or a new session). Unlike [`GatewayClient::set_room`] it never drops a live socket.
    /// Withdrawing `reply_guide` also stops delivery immediately on this socket.
    pub fn set_feature(&self, word: String, on: bool) -> Result<(), ClientError> {
        self.command(Command::Feature { word, on })
    }

    /// (the sheet's Persona and Voice picks): the persona and voice every later `start_session`
    /// asks for (`None`: the gateway's own). Only the request is kept; the caller ends the session and
    /// [`GatewayClient::reconnect`]s for it to take.
    pub fn set_profile(
        &self,
        persona: Option<String>,
        voice: Option<String>,
    ) -> Result<(), ClientError> {
        self.command(Command::Profile { persona, voice })
    }

    pub fn shutdown(&self) -> Result<(), ClientError> {
        self.command(Command::Shutdown)
    }

    /// Gateway PCM frames dropped because the shell's PCM channel was full.
    pub fn pcm_dropped(&self) -> u64 {
        self.pcm_dropped.load(Ordering::Relaxed)
    }
}
