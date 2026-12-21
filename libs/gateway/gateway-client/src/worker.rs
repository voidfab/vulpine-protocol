//! The worker task: one socket at a time, the bind, the watchdog, the
//! pending-request map and the reconnect loop. Every frame is handled in
//! arrival order on this one task, so no event gains authority by racing the
//! bind (the Client Core's ordered queue, without its async owner store).

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;
use vulpine_protocol::{
    ClientControl, ClientOwnerHello, ClientOwnerReceipt, PanelControlOp, PanelControlPanel,
    ServerEvent, REPLY_GUIDE_FEATURE,
};

use crate::close_policy::{
    evaluate_gateway_close, has_stable_bound_uptime, ClosePolicyInput, ClosePolicyOutcome,
    ClosePolicyState, LinkRefusedState,
};
use crate::frames::{decode_text, request_id_of};
use crate::liveness::{Liveness, LivenessAction};
use crate::unreached::{Unreached, Verdict};
use crate::wake::{poll_worker_wake, resync_worker_wake, sleep_opt, WakeClock, WorkerWake};
use crate::worker_io::{
    close, protocol_close, refuse_unbound, send_control, sever, AudioMeta, Receipt, Reply, Session,
    SessionEnd, Sink, Stage, Step,
};
use crate::{
    Backoff, ClientConfig, ClientError, ClientEvent, Command, ConnectionState, Dialer,
    DisconnectReason, PcmFrame, RenderFrame, CLOSE_GATEWAY_SILENT, CLOSE_MESSAGE_PROCESSING_FAILED,
    CLOSE_PROTOCOL_ERROR, MAX_PENDING_REQUESTS,
};

pub(crate) use crate::worker_io::{connect, Outputs, Socket};

/// The frames a gateway may send before it accepts the bind (`update_needed`, the hello's answer when a
/// side is below the other's version floor).
const BEFORE_ADMISSION: &[&str] = &[
    "hello",
    "capabilities_accepted",
    "error",
    "audio_reset",
    "update_needed",
];

pub(crate) struct Worker {
    config: ClientConfig,
    dialer: Dialer,
    /// The reach of the route that won the last race; the hello
    /// carries it (bounded) in place of the config's own.
    won_reach: Option<vulpine_protocol::ClientReach>,
    owner: Option<ClientOwnerReceipt>,
    backoff: Backoff,
    close_policy: ClosePolicyState,
    /// The schedule for dials that never connect.
    unreached: Unreached,
    wake: Option<WorkerWake>,
    commands: mpsc::UnboundedReceiver<Command>,
    out: Outputs,
    pending: HashMap<String, Reply>,
    /// GGQ: a `disconnect()` that arrived while dialing (the dial's own end names it).
    parked: bool,
}

impl Worker {
    pub(crate) fn new(
        config: ClientConfig,
        dialer: Dialer,
        wake_clock: Arc<dyn WakeClock>,
        commands: mpsc::UnboundedReceiver<Command>,
        out: Outputs,
    ) -> Self {
        let wake = config
            .wake
            .filter(crate::WakePolicy::enabled)
            .map(|policy| WorkerWake::new(policy, wake_clock));
        Self {
            dialer,
            won_reach: None,
            owner: config.owner.clone(),
            backoff: Backoff::new(config.backoff),
            close_policy: ClosePolicyState::default(),
            unreached: Unreached::new(config.unreached),
            wake,
            config,
            commands,
            out,
            pending: HashMap::new(),
            parked: false,
        }
    }

    fn emit(&self, event: ClientEvent) {
        let _ = self.out.events.send(event);
    }

    fn set_state(&self, state: ConnectionState) {
        self.out.state.send_replace(state);
    }

    fn set_refused(&self, refused: Option<LinkRefusedState>) {
        self.out.refused.send_replace(refused);
    }

    fn settle_bound_uptime(&mut self, bound_at: Option<Instant>) {
        if has_stable_bound_uptime(
            bound_at,
            Instant::now(),
            self.config.close_policy.reconnect_stable_uptime,
        ) {
            self.backoff.reset();
        }
    }

    fn reset_stand_down_and_backoff(&mut self) {
        self.close_policy = ClosePolicyState::default();
        self.set_refused(None);
        self.unreached.restart();
        self.backoff.reset();
    }

    fn fail_pending(&mut self) {
        for (_, reply) in self.pending.drain() {
            let _ = reply.send(Err(ClientError::Disconnected));
        }
    }

    /// The stored receipt, when the shell gave no owner.
    fn load_stored_owner(&mut self) {
        if self.owner.is_some() {
            return;
        }
        let Some(store) = self.config.owner_store.clone() else {
            return;
        };
        match store.load(&self.config.gateway_url) {
            Ok(stored) => self.owner = stored,
            Err(error) => self.emit(ClientEvent::OwnerStoreFailed { error }),
        }
    }

    /// The persona and voice every later `start_session` asks for. A client that binds without a
    /// session request (`config.session` is `None`) has none to change.
    fn set_profile(&mut self, persona: Option<String>, voice: Option<String>) {
        if let Some(request) = self.config.session.as_mut() {
            request.persona = persona.filter(|value| !value.is_empty());
            request.voice = voice.filter(|value| !value.is_empty());
        }
    }

    /// Declare (`on`, after `orb_style` when that word is there, else last) or withdraw `word`; whether the
    /// declared set changed.
    fn set_feature(&mut self, word: &str, on: bool) -> bool {
        let features = &mut self.config.capabilities.features;
        let at = features.iter().position(|have| have == word);
        match (on, at) {
            (true, None) => {
                let after = features.iter().position(|have| have == "orb_style");
                features.insert(
                    after.map_or(features.len(), |index| index + 1),
                    word.to_owned(),
                );
                true
            }
            (false, Some(index)) => {
                features.remove(index);
                true
            }
            _ => false,
        }
    }

    /// Keep (`Some`) or forget (`None`) the receipt on disk.
    fn store_owner(&self, owner: Option<&ClientOwnerReceipt>) {
        let Some(store) = self.config.owner_store.as_ref() else {
            return;
        };
        let stored = match owner {
            Some(owner) => store.save(&self.config.gateway_url, owner),
            None => store.clear(),
        };
        if let Err(error) = stored {
            self.emit(ClientEvent::OwnerStoreFailed { error });
        }
    }

    pub(crate) async fn run(mut self) {
        self.load_stored_owner();
        let mut attempt: u32 = 0;
        loop {
            attempt = attempt.saturating_add(1);
            self.set_state(ConnectionState::Connecting);
            self.emit(ClientEvent::Connecting { attempt });
            let (end, connected) = match self.dial().await {
                Ok(Some((socket, first))) => {
                    self.unreached.restart();
                    (self.session(socket, first).await, true)
                }
                Ok(None) => (SessionEnd::Shutdown, true),
                Err(_) if std::mem::take(&mut self.parked) => (SessionEnd::Parked, false),
                Err(reason) => (SessionEnd::Lost(reason), false),
            };
            self.fail_pending();
            let keep_going = match end {
                SessionEnd::Shutdown => false,
                SessionEnd::RetryNow(reason) => {
                    self.set_state(ConnectionState::Connecting);
                    self.emit(ClientEvent::Disconnected { reason });
                    true
                }
                SessionEnd::Lost(reason) => {
                    if resync_worker_wake(&mut self.wake, &mut self.backoff, &mut self.unreached) {
                        self.set_state(ConnectionState::Connecting);
                        self.emit(ClientEvent::Disconnected { reason });
                        true
                    } else {
                        // A dial that never connected waits on the shell's second schedule, when it set one.
                        let verdict = (!connected)
                            .then(|| self.unreached.failed(Instant::now()))
                            .flatten();
                        match verdict {
                            Some(Verdict::Stop(silent)) => {
                                self.set_state(ConnectionState::Held);
                                self.emit(ClientEvent::Disconnected { reason });
                                self.emit(ClientEvent::Unreached { silent });
                                self.wait(None).await
                            }
                            waits => {
                                let delay = match waits {
                                    Some(Verdict::Wait(delay)) => delay,
                                    _ => self.backoff.next_delay_for_reason(&reason),
                                };
                                self.set_state(ConnectionState::Backoff);
                                self.emit(ClientEvent::Disconnected { reason });
                                self.emit(ClientEvent::ReconnectScheduled { delay });
                                self.wait(Some(delay)).await
                            }
                        }
                    }
                }
                SessionEnd::Hold(code) => {
                    self.set_state(ConnectionState::Held);
                    self.emit(ClientEvent::OwnerHeld { code });
                    self.wait(None).await
                }
                SessionEnd::Parked => {
                    self.set_state(ConnectionState::Held);
                    self.emit(ClientEvent::Disconnected {
                        reason: DisconnectReason::Requested,
                    });
                    self.wait(None).await
                }
                SessionEnd::UpdateHeld => {
                    self.set_state(ConnectionState::Held);
                    self.wait(None).await
                }
                SessionEnd::Refused { reason, refused } => {
                    self.set_refused(Some(refused));
                    self.set_state(ConnectionState::Held);
                    self.emit(ClientEvent::Disconnected { reason });
                    self.wait(None).await
                }
            };
            if !keep_going {
                break;
            }
        }
        self.fail_pending();
        self.set_state(ConnectionState::Stopped);
    }

    /// Dials the gateway; `Ok(None)` when the shell shut the client down.
    /// With `routes` every route is dialed at once and the
    /// first gateway hello wins; that hello comes back as the bind's first
    /// frame.
    async fn dial(&mut self) -> Result<Option<(Socket, Option<Message>)>, DisconnectReason> {
        let routes = self.config.routes.clone();
        let dialer = self.dialer.clone();
        let (connect_timeout, hello_timeout) =
            (self.config.connect_timeout, self.config.handshake_timeout);
        let url = self.config.gateway_url.clone();
        let dialing = async move {
            if routes.is_empty() {
                return connect(url, &dialer, connect_timeout)
                    .await
                    .map(|socket| (socket, None, None));
            }
            let won = crate::routes::race(&routes, &dialer, connect_timeout, hello_timeout).await?;
            let route = &routes[won.index];
            let row = ClientEvent::RouteWon {
                route_index: won.index,
                routes: routes.len(),
                losers: won.losers,
                elapsed: won.elapsed,
                url_kind: crate::routes::route_kind(&route.url),
                reach: route.reach.as_ref().and_then(|reach| reach.bounded()),
            };
            Ok((won.socket, Some(won.hello), Some(row)))
        };
        tokio::pin!(dialing);
        loop {
            tokio::select! {
                result = &mut dialing => {
                    return result.map(|(socket, first, row)| {
                        if let Some(row) = row {
                            if let ClientEvent::RouteWon { reach, .. } = &row {
                                self.won_reach = reach.clone();
                            }
                            self.emit(row);
                        }
                        Some((socket, first))
                    });
                }
                command = self.commands.recv() => match command {
                    None | Some(Command::Shutdown) => return Ok(None),
                    // GGQ: the person disconnected mid-dial: drop it and hold.
                    Some(Command::Disconnect) => {
                        self.parked = true;
                        return Err(DisconnectReason::Requested);
                    }
                    // the hello is built after the dial, so this dial already declares it.
                    Some(Command::Room(room)) => self.config.capabilities.room = room,
                    Some(Command::Feature { word, on }) => {
                        self.set_feature(&word, on);
                    }
                    // a pick from the sheet, for the `start_session` this bind sends.
                    Some(Command::Profile { persona, voice }) => self.set_profile(persona, voice),
                    Some(other) => refuse_unbound(other),
                },
            }
        }
    }

    /// Waits out a delay (`None` = until told); false when shut down.
    async fn wait(&mut self, delay: Option<Duration>) -> bool {
        let mut deadline = delay.and_then(|delay| Instant::now().checked_add(delay));
        let mut wake_at =
            deadline.and_then(|_| self.wake.as_ref().map(|w| w.next_poll(Instant::now())));
        loop {
            tokio::select! {
                _ = sleep_opt(deadline) => return true,
                _ = sleep_opt(wake_at) => {
                    let (woke, next) = poll_worker_wake(&mut self.wake, &mut self.backoff, &mut self.unreached);
                    if woke {
                        return true;
                    }
                    wake_at = next;
                }
                command = self.commands.recv() => match command {
                    None | Some(Command::Shutdown) => return false,
                    // GGQ: the person disconnected during a backoff wait: no more redials until they connect.
                    Some(Command::Disconnect) => {
                        deadline = None;
                        wake_at = None;
                        self.set_state(ConnectionState::Held);
                    }
                    Some(Command::Reconnect) => {
                        self.reset_stand_down_and_backoff();
                        return true;
                    }
                    Some(Command::NetworkOnline) => {
                        if let Some(refused) = self.close_policy.stand_down.as_ref() {
                            if refused.retry_on_online {
                                self.reset_stand_down_and_backoff();
                                return true;
                            }
                        } else if deadline.is_some() {
                            self.unreached.restart();
                            self.backoff.reset();
                            return true;
                        }
                    }
                    // a new room is the person acting: dial now with it.
                    Some(Command::Room(room)) => {
                        self.config.capabilities.room = room;
                        self.unreached.restart();
                        return true;
                    }
                    // kept for the dial that follows; a wait in progress is not cut short.
                    Some(Command::Feature { word, on }) => {
                        self.set_feature(&word, on);
                    }
                    // a pick from the sheet; the person's Connect or New session dials, not the pick.
                    Some(Command::Profile { persona, voice }) => self.set_profile(persona, voice),
                    Some(other) => refuse_unbound(other),
                },
            }
        }
    }

    async fn session(&mut self, socket: Socket, first: Option<Message>) -> SessionEnd {
        let (mut sink, mut stream) = socket.split();
        self.set_state(ConnectionState::Binding);
        let now = Instant::now();
        let mut session = Session {
            stage: Stage::AwaitingHello,
            resumed: false,
            reply_guide: false,
            bound_at: None,
            audio: None,
            live: Liveness::new(self.config.liveness, now),
            handshake_deadline: now
                .checked_add(self.config.handshake_timeout)
                .unwrap_or_else(|| now + Duration::from_secs(86_400)),
        };
        // the route race already read the deciding hello.
        if let Some(message) = first {
            match self.on_message(message, &mut session, &mut sink).await {
                Step::Continue => {}
                Step::End(end) => {
                    self.settle_bound_uptime(session.bound_at);
                    return end;
                }
                Step::Close { code, reason, end } => {
                    self.settle_bound_uptime(session.bound_at);
                    close(&mut sink, code, reason).await;
                    return end;
                }
                Step::Sever(end) => {
                    self.settle_bound_uptime(session.bound_at);
                    sever(sink, stream).await;
                    return end;
                }
            }
        }
        let mut wake_at = self.wake.as_ref().map(|w| w.next_poll(Instant::now()));
        loop {
            let deadline = match session.stage {
                Stage::Accepted => session.live.deadline(),
                _ => Some(session.handshake_deadline),
            };
            let step = tokio::select! {
                frame = stream.next() => match frame {
                    None => {
                        self.close_policy.consecutive_refusals = 0;
                        Step::End(SessionEnd::Lost(DisconnectReason::Closed {
                            code: None,
                            reason: "socket ended".into(),
                        }))
                    }
                    Some(Err(error)) => {
                        self.close_policy.consecutive_refusals = 0;
                        Step::End(SessionEnd::Lost(DisconnectReason::Transport(
                            error.to_string(),
                        )))
                    }
                    Some(Ok(message)) => {
                        session.live.note_frame(Instant::now());
                        self.on_message(message, &mut session, &mut sink).await
                    }
                },
                command = self.commands.recv() => {
                    self.on_command(command, &mut session, &mut sink).await
                }
                _ = sleep_opt(deadline) => self.on_timer(&mut session, &mut sink).await,
                _ = sleep_opt(wake_at) => {
                    let (woke, next) = poll_worker_wake(&mut self.wake, &mut self.backoff, &mut self.unreached);
                    wake_at = next;
                    if woke && session.stage == Stage::Accepted && session.live.may_probe_now() {
                        self.on_command(Some(Command::Probe), &mut session, &mut sink).await
                    } else {
                        Step::Continue
                    }
                }
            };
            match step {
                Step::Continue => {}
                Step::End(end) => {
                    self.settle_bound_uptime(session.bound_at);
                    return end;
                }
                Step::Close { code, reason, end } => {
                    self.settle_bound_uptime(session.bound_at);
                    close(&mut sink, code, reason).await;
                    return end;
                }
                Step::Sever(end) => {
                    self.settle_bound_uptime(session.bound_at);
                    sever(sink, stream).await;
                    return end;
                }
            }
        }
    }

    async fn on_timer(&mut self, session: &mut Session, sink: &mut Sink) -> Step {
        if session.stage != Stage::Accepted {
            return protocol_close("bind timed out");
        }
        let now = Instant::now();
        match session.live.tick(now) {
            LivenessAction::Wait => Step::Continue,
            LivenessAction::Probe { silent } => {
                if let Err(reason) = send_control(sink, &ClientControl::GetState).await {
                    return Step::End(SessionEnd::Lost(reason));
                }
                session.live.probe_sent(now);
                self.emit(ClientEvent::Probe { silent });
                Step::Continue
            }
            LivenessAction::Close { silent, probe } => Step::Close {
                code: CLOSE_GATEWAY_SILENT,
                reason: "gateway silent",
                end: SessionEnd::Lost(DisconnectReason::GatewaySilent { silent, probe }),
            },
        }
    }

    async fn on_command(
        &mut self,
        command: Option<Command>,
        session: &mut Session,
        sink: &mut Sink,
    ) -> Step {
        let accepted = session.stage == Stage::Accepted;
        let sent = match command {
            None | Some(Command::Shutdown) => {
                return Step::Close {
                    code: 1000,
                    reason: "client shutdown",
                    end: SessionEnd::Shutdown,
                }
            }
            Some(Command::Reconnect) => {
                self.reset_stand_down_and_backoff();
                return Step::Close {
                    code: 1000,
                    reason: "reconnect requested",
                    end: SessionEnd::RetryNow(DisconnectReason::Requested),
                };
            }
            Some(Command::NetworkOnline) => return Step::Continue,
            // GGQ: the Session card's Disconnect: close, and hold (the owner receipt stays stored).
            Some(Command::Disconnect) => {
                return Step::Close {
                    code: 1000,
                    reason: "client disconnect",
                    end: SessionEnd::Parked,
                }
            }
            // `reconnect --hard`: no Close frame; a lost link, so the backoff redials and resumes the owner.
            Some(Command::DropTransport) => {
                return Step::Sever(SessionEnd::Lost(DisconnectReason::Transport(
                    "hard drop requested".into(),
                )))
            }
            // the room is the hello's; the next one declares it on a fresh dial, at once.
            Some(Command::Room(room)) => {
                self.config.capabilities.room = room;
                return Step::Close {
                    code: 1000,
                    reason: "room changed",
                    end: SessionEnd::RetryNow(DisconnectReason::Requested),
                };
            }
            // the declared words are the hello's: kept for the next dial (a reconnect, a restart or a new
            // session); a live session is never dropped for it.
            Some(Command::Feature { word, on }) => {
                if !on && word == REPLY_GUIDE_FEATURE {
                    session.reply_guide = false;
                }
                self.set_feature(&word, on);
                return Step::Continue;
            }
            // a pick from the sheet: kept for the next `start_session`; the person's `end_session` and
            // `reconnect` follow it in this channel.
            Some(Command::Profile { persona, voice }) => {
                self.set_profile(persona, voice);
                return Step::Continue;
            }
            Some(Command::Send(control)) if accepted => send_control(sink, &control).await,
            Some(Command::Pcm(bytes)) if accepted => sink
                .send(Message::Binary(bytes))
                .await
                .map_err(|error| DisconnectReason::Transport(error.to_string())),
            Some(Command::Request {
                control,
                request_id,
                reply,
            }) if accepted => {
                if self.pending.len() >= MAX_PENDING_REQUESTS {
                    let _ = reply.send(Err(ClientError::TooManyPending));
                    return Step::Continue;
                }
                if self.pending.contains_key(&request_id) {
                    let _ = reply.send(Err(ClientError::DuplicateRequestId));
                    return Step::Continue;
                }
                self.pending.insert(request_id, reply);
                send_control(sink, &control).await
            }
            Some(Command::Probe) if accepted && session.live.may_probe_now() => {
                let now = Instant::now();
                let result = send_control(sink, &ClientControl::GetState).await;
                if result.is_ok() {
                    session.live.probe_sent(now);
                    let silent = now.saturating_duration_since(session.live.last_frame());
                    self.emit(ClientEvent::Probe { silent });
                }
                result
            }
            Some(other) => {
                refuse_unbound(other);
                Ok(())
            }
        };
        match sent {
            Ok(()) => Step::Continue,
            Err(reason) => Step::End(SessionEnd::Lost(reason)),
        }
    }

    async fn on_message(
        &mut self,
        message: Message,
        session: &mut Session,
        sink: &mut Sink,
    ) -> Step {
        match message {
            Message::Text(text) => self.on_text(&text, session, sink).await,
            Message::Binary(bytes) => self.on_binary(bytes, session),
            Message::Close(frame) => {
                let code = frame.as_ref().map(|frame| u16::from(frame.code));
                let reason = frame
                    .map(|frame| frame.reason.into_owned())
                    .unwrap_or_default();
                let outcome = evaluate_gateway_close(
                    &self.close_policy,
                    ClosePolicyInput {
                        code,
                        reason: Some(reason.as_str()),
                        heartbeat_fast_retry_used: self.backoff.heartbeat_fast_retry_used(),
                        refusal_threshold: Some(
                            self.config.close_policy.refusal_stand_down_threshold,
                        ),
                    },
                );
                let disconnect = DisconnectReason::Closed { code, reason };
                match outcome {
                    ClosePolicyOutcome::StandDown { refused, state, .. } => {
                        self.close_policy = state;
                        Step::End(SessionEnd::Refused {
                            reason: disconnect,
                            refused,
                        })
                    }
                    ClosePolicyOutcome::Retry { state, .. } => {
                        self.close_policy = state;
                        Step::End(SessionEnd::Lost(disconnect))
                    }
                }
            }
            Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => Step::Continue,
        }
    }

    fn on_binary(&mut self, bytes: Vec<u8>, session: &mut Session) -> Step {
        if session.stage != Stage::Accepted {
            return protocol_close("event before owner admission");
        }
        let Some(meta) = session.audio.take() else {
            return protocol_close("uncorrelated audio payload");
        };
        if bytes.len() != meta.byte_len as usize {
            return protocol_close("uncorrelated audio payload");
        }
        let frame = PcmFrame {
            turn_id: meta.turn_id,
            index: meta.index,
            sample_rate_hz: meta.sample_rate_hz,
            channels: meta.channels,
            bytes,
        };
        if let Err(mpsc::error::TrySendError::Full(_)) = self.out.pcm.try_send(frame) {
            self.out.pcm_dropped.fetch_add(1, Ordering::Relaxed);
        }
        Step::Continue
    }

    async fn on_text(&mut self, text: &str, session: &mut Session, sink: &mut Sink) -> Step {
        let Ok(frame) = decode_text(text) else {
            return Step::Close {
                code: CLOSE_MESSAGE_PROCESSING_FAILED,
                reason: "malformed gateway frame",
                end: SessionEnd::Lost(DisconnectReason::ProtocolError(
                    "malformed gateway frame".into(),
                )),
            };
        };
        if session.stage != Stage::Accepted
            && !BEFORE_ADMISSION.contains(&frame.event_type.as_str())
        {
            return protocol_close("event before owner admission");
        }
        let Some(event) = frame.event else {
            return match frame.event_type.as_str() {
                "hello" => protocol_close("incompatible gateway hello"),
                "capabilities_accepted" => protocol_close("incompatible capability receipt"),
                _ => {
                    self.emit(ClientEvent::Unknown {
                        event_type: frame.event_type,
                        raw: frame.raw,
                    });
                    Step::Continue
                }
            };
        };
        match *event {
            ServerEvent::Hello {
                protocol_version,
                binary_audio,
                features,
                ..
            } => {
                if let Ok(mut offered) = self.out.offered.write() {
                    *offered = features;
                }
                self.on_gateway_hello(protocol_version, binary_audio, session, sink)
                    .await
            }
            ServerEvent::CapabilitiesAccepted {
                owner,
                input_sample_rate_hz,
                input_channels,
                binary_audio,
                features,
            } => {
                let receipt = Receipt {
                    owner,
                    input_sample_rate_hz,
                    input_channels,
                    binary_audio,
                    features,
                };
                self.on_accepted(receipt, session, sink).await
            }
            ServerEvent::Error { ref code, .. } if code.starts_with("owner_") => {
                self.on_owner_error(code.clone(), session)
            }
            // the hello's answer when a side is below a floor: the shell hears it, the
            // unadmitted socket closes and the client holds. Anywhere else it breaks the bind's order.
            ServerEvent::UpdateNeeded(update) => {
                if session.stage != Stage::AwaitingCapabilities {
                    return protocol_close("unexpected update_needed");
                }
                self.emit(ClientEvent::Server(Box::new(ServerEvent::UpdateNeeded(
                    update,
                ))));
                Step::Close {
                    code: 1000,
                    reason: "update needed",
                    end: SessionEnd::UpdateHeld,
                }
            }
            ServerEvent::AudioReset { reason } => {
                session.audio = None;
                self.emit(ClientEvent::Server(Box::new(ServerEvent::AudioReset {
                    reason,
                })));
                Step::Continue
            }
            ServerEvent::AudioChunk {
                turn_id,
                index,
                byte_len,
                sample_rate_hz,
                channels,
            } => {
                const MAX_AUDIO_CHUNK_BYTES: u32 = 16 * 1024 * 1024;
                if session.audio.is_some() {
                    return protocol_close("uncorrelated audio metadata");
                }
                if byte_len == 0
                    || byte_len > MAX_AUDIO_CHUNK_BYTES
                    || sample_rate_hz == 0
                    || channels == 0
                {
                    return protocol_close("invalid audio metadata");
                }
                session.audio = Some(AudioMeta {
                    turn_id,
                    index,
                    byte_len,
                    sample_rate_hz,
                    channels,
                });
                Step::Continue
            }
            ServerEvent::Render {
                render_id,
                kind,
                data,
                status,
                ttl_ms,
                turn_id,
            } => {
                let _ = self.out.renders.send(RenderFrame {
                    render_id,
                    kind,
                    data,
                    status,
                    ttl_ms,
                    turn_id,
                });
                Step::Continue
            }
            // Check the original object: the typed event omits unknown
            // fields. This word may open a local application; it
            // isn't a generic panel action or an answer to a pending RPC.
            ServerEvent::PanelControl {
                panel: PanelControlPanel::ReplyGuide,
                op,
            } if !session.reply_guide
                || op != PanelControlOp::Show
                || frame.raw.as_object().is_none_or(|object| object.len() != 3) =>
            {
                Step::Continue
            }
            other => {
                let waiting = request_id_of(&frame.raw).and_then(|id| self.pending.remove(id));
                match waiting {
                    Some(reply) => {
                        let _ = reply.send(Ok(other));
                    }
                    None => self.emit(ClientEvent::Server(Box::new(other))),
                }
                Step::Continue
            }
        }
    }

    async fn on_gateway_hello(
        &mut self,
        protocol_version: u32,
        binary_audio: bool,
        session: &mut Session,
        sink: &mut Sink,
    ) -> Step {
        if session.stage != Stage::AwaitingHello
            || protocol_version != vulpine_protocol::PROTOCOL_VERSION
            || !binary_audio
        {
            return protocol_close("incompatible gateway hello");
        }
        let owner = match &self.owner {
            Some(receipt) => ClientOwnerHello::Resume {
                owner_id: receipt.owner_id.clone(),
                resume_token: receipt.resume_token.clone(),
            },
            None => ClientOwnerHello::Fresh {},
        };
        session.resumed = self.owner.is_some();
        let mut capabilities = self.config.capabilities.clone();
        session.reply_guide = capabilities
            .features
            .iter()
            .any(|f| f == REPLY_GUIDE_FEATURE);
        // a raced dial names the winning route's reach.
        if !self.config.routes.is_empty() {
            capabilities.reach = self.won_reach.clone();
        }
        let hello = ClientControl::Hello {
            owner,
            client: self.config.client_id.clone(),
            capabilities,
            debug_traces: self.config.debug_traces,
        };
        if let Err(reason) = send_control(sink, &hello).await {
            return Step::End(SessionEnd::Lost(reason));
        }
        session.stage = Stage::AwaitingCapabilities;
        Step::Continue
    }

    async fn on_accepted(
        &mut self,
        receipt: Receipt,
        session: &mut Session,
        sink: &mut Sink,
    ) -> Step {
        let Receipt {
            owner,
            input_sample_rate_hz,
            input_channels,
            binary_audio,
            features,
        } = receipt;
        // a client that declared PCM binds with binary audio
        // at a rate it named; a text-only one binds with none.
        let declared = match self.config.capabilities.audio.as_ref() {
            Some(audio) => binary_audio && audio.sample_rates_hz.contains(&input_sample_rate_hz),
            None => !binary_audio,
        };
        if session.stage != Stage::AwaitingCapabilities || input_channels != 1 || !declared {
            return protocol_close("incompatible capability receipt");
        }
        if session.resumed {
            let matches = self.owner.as_ref().is_some_and(|stored| {
                stored.owner_id == owner.owner_id
                    && stored.resume_token == owner.resume_token
                    && owner.lease_generation > stored.lease_generation
            });
            if !matches {
                return Step::Close {
                    code: CLOSE_PROTOCOL_ERROR,
                    reason: "owner admission held",
                    end: SessionEnd::Hold("owner_receipt_invalid".into()),
                };
            }
        }
        let bound_now = Instant::now();
        self.owner = Some(owner.clone());
        self.store_owner(Some(&owner));
        self.backoff.reset_heartbeat_fast_retry();
        self.close_policy = ClosePolicyState::default();
        self.set_refused(None);
        session.bound_at = Some(bound_now);
        session.reply_guide &= features.iter().any(|f| f == REPLY_GUIDE_FEATURE);
        session.stage = Stage::Accepted;
        session.live = Liveness::new(self.config.liveness, bound_now);
        self.set_state(ConnectionState::Bound);
        self.emit(ClientEvent::Bound {
            owner,
            resumed: session.resumed,
            features,
            input_sample_rate_hz,
        });
        if let Some(request) = &self.config.session {
            if let Err(reason) = send_control(sink, &request.control()).await {
                return Step::End(SessionEnd::Lost(reason));
            }
        }
        Step::Continue
    }

    fn on_owner_error(&mut self, code: String, session: &Session) -> Step {
        match code.as_str() {
            // Temporary contention: retry with the same owner.
            "owner_busy" | "owner_attachment_capacity" => Step::Close {
                code: CLOSE_PROTOCOL_ERROR,
                reason: "owner busy",
                end: SessionEnd::Lost(DisconnectReason::OwnerBusy(code)),
            },
            // A restarted gateway quarantines every prior attachment: a
            // refused RESUME is final for that receipt. Drop it and admit
            // fresh on the next dial, once.
            "owner_refused" | "owner_expired"
                if session.stage == Stage::AwaitingCapabilities && session.resumed =>
            {
                self.owner = None;
                self.store_owner(None);
                self.emit(ClientEvent::OwnerResumeRefused { code });
                Step::Close {
                    code: CLOSE_PROTOCOL_ERROR,
                    reason: "owner resume refused",
                    end: SessionEnd::Lost(DisconnectReason::ProtocolError(
                        "owner resume refused".into(),
                    )),
                }
            }
            _ => Step::Close {
                code: CLOSE_PROTOCOL_ERROR,
                reason: "owner admission held",
                end: SessionEnd::Hold(code),
            },
        }
    }
}
