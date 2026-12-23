//! `vulpine messages send <label> <text>` and `vulpine messages inbox`: this machine as a
//! DEVICE on the gateway's post, not the operator's book. It binds to the gateway like any frontend (vulpine_client's
//! worker: the hello declares `peer_messages`, the owner receipt kept under the state root so every run is the same
//! device), sends a typed line to a paired label or takes what waits for it, and closes. The operator binds the device
//! (`vulpine messages bind <label> --device <id>`, the id this verb prints) and grants the pair; until then a send is
//! refused `unbound`.
//!
//! `send` waits for its receipt (`--wait queued`, the default; `delivered` or `read` waits for the recipient's ack).
//! `inbox` takes the messages waiting for this device, acks each `delivered` at once and `read` once it is printed (a
//! voice note is acked `delivered` only: nothing here plays it), and prints the receipts for what it sent earlier.
//! A message's words go to stdout only: never to stderr, a log or a trace.
//!
//! JSON when stdout is not a terminal or `--json`. Exit codes: 0 done, 1 refused or expired, 2 I/O (no gateway, a
//! gateway without `peer_messages`), 3 the wait timed out with the message still queued, 64 usage.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedReceiver;
use vulpine_client::protocol::{
    ClientControl, PeerAckState, PeerMessage, PeerMessageAck, PeerMessageBody, PeerMessageReceipt,
    PeerMessageSend, PeerReceiptState, ServerEvent, PEER_MESSAGES_FEATURE,
};
use vulpine_client::{
    route_kind, BackoffPolicy, ClientConfig, ClientEvent, DisconnectReason, GatewayClient,
    OwnerStore, RouteKind,
};

use crate::best_effort;
use crate::tool_verbs::Outcome;

/// The `client` word of the hello, and the owner file's folder under the state root.
pub const CLIENT_NAME: &str = "vulpine-messages";
/// The gateway a run binds when no `--gateway` is given (the gateway's own default port, on this machine).
pub const DEFAULT_GATEWAY: &str = "ws://127.0.0.1:8780";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long `inbox` listens after the bind with nothing new arriving.
const DEFAULT_SETTLE: Duration = Duration::from_millis(1_500);
const MAX_SEEN_EVENTS: usize = 4_096;

pub const USAGE: &str = "usage: vulpine messages send <label> <text> [--wait queued|delivered|read] [--gateway <ws url>] [--room <room>]
           [--timeout <s>] [--json]
       vulpine messages inbox [--gateway <ws url>] [--room <room>] [--timeout <s>] [--settle-ms <ms>] [--json]

  This machine as a device on the gateway's post: send binds to the gateway, sends a typed line to the
  device the operator bound to <label> and waits for its receipt (--wait; queued by default). inbox takes the
  messages waiting for this device, marks each delivered and read as it prints it, and shows the receipts for what
  this device sent before. Both print this device's id: the operator binds it with
  vulpine messages bind <label> --device <id>, and grants the pair. --gateway is ws://127.0.0.1:8780 by default;
  a gateway on another machine is wss://<host> (its certificate is checked against the public web roots). ws:// to
  another machine still works, and warns: the session token and the text cross the network unencrypted.
  --room declares a room the operator's bind may use as a hint; --timeout <s> bounds the run (10 s, at most 600).
  --settle-ms <ms> is how long inbox listens with nothing new arriving (1500). A text that starts with a dash goes
  after --. inbox takes at most 4096 messages a run and says when more wait.
  Exit codes: 0 done, 1 refused or expired, 2 I/O, 3 still queued at the timeout, 64 usage.";

/// How far `send` waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wait {
    Queued,
    Delivered,
    Read,
}

struct Args {
    positional: Vec<String>,
    json: bool,
    gateway: String,
    room: Option<String>,
    wait: Wait,
    timeout: Duration,
    settle: Duration,
}

fn usage(message: &str) -> Outcome {
    Outcome {
        code: 64,
        stdout: String::new(),
        stderr: format!("{message}\n{USAGE}\n"),
    }
}

fn io_error(verb: &str, message: &str) -> Outcome {
    Outcome {
        code: 2,
        stdout: String::new(),
        stderr: format!(
            "vulpine messages {verb}: {}\n",
            crate::safe_io::redact_secrets(message)
        ),
    }
}

fn parse(rest: &[String], default_json: bool) -> Result<Args, String> {
    let mut args = Args {
        positional: Vec::new(),
        json: default_json,
        gateway: DEFAULT_GATEWAY.to_string(),
        room: None,
        wait: Wait::Queued,
        timeout: DEFAULT_TIMEOUT,
        settle: DEFAULT_SETTLE,
    };
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        let mut value = |flag: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match arg.as_str() {
            "--json" => args.json = true,
            "--gateway" => args.gateway = value("--gateway")?,
            "--room" => args.room = Some(value("--room")?),
            "--wait" => {
                args.wait = match value("--wait")?.as_str() {
                    "queued" => Wait::Queued,
                    "delivered" => Wait::Delivered,
                    "read" => Wait::Read,
                    other => {
                        return Err(format!(
                            "--wait takes queued, delivered or read, not {other}"
                        ));
                    }
                }
            }
            "--timeout" => {
                let secs: u64 = value("--timeout")?
                    .parse()
                    .map_err(|error| format!("--timeout takes whole seconds ({error})"))?;
                args.timeout = Duration::from_secs(secs.clamp(1, 600));
            }
            "--settle-ms" => {
                let ms: u64 = value("--settle-ms")?
                    .parse()
                    .map_err(|error| format!("--settle-ms takes milliseconds ({error})"))?;
                args.settle = Duration::from_millis(ms.clamp(50, 60_000));
            }
            // Everything after it is words: a text may start with a dash.
            "--" => args.positional.extend(it.by_ref().cloned()),
            flag if flag.starts_with("--") => return Err(format!("unknown flag {flag}")),
            word => args.positional.push(word.to_string()),
        }
    }
    Ok(args)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// A bound client: the handle, its events, and this device's short id (the owner id's first eight characters, as the
/// operator's `list` names a seat).
struct Bound {
    client: GatewayClient,
    events: UnboundedReceiver<ClientEvent>,
    device: String,
}

/// Bind to the gateway as this device, declaring `peer_messages`; refuse a gateway that did not agree it.
async fn bind(args: &Args, store: OwnerStore) -> Result<Bound, String> {
    let mut config = ClientConfig::ui(&args.gateway, CLIENT_NAME);
    config
        .capabilities
        .features
        .push(PEER_MESSAGES_FEATURE.to_string());
    config.capabilities.room = args.room.clone();
    config.owner_store = Some(store);
    config.connect_timeout = args.timeout;
    config.handshake_timeout = args.timeout;
    // A run lasts seconds: a short first retry (an owner still busy with the last run's teardown), none long.
    config.backoff = BackoffPolicy {
        initial: Duration::from_millis(200),
        factor: 1.5,
        max: Duration::from_secs(2),
        jitter_percent: 0,
    };
    let (client, streams) = GatewayClient::spawn(config).map_err(|error| error.to_string())?;
    let mut events = streams.events;
    let deadline = tokio::time::Instant::now() + args.timeout;
    let mut last = String::from("no answer");
    loop {
        let event = match tokio::time::timeout_at(deadline, events.recv()).await {
            Ok(Some(event)) => event,
            Ok(None) => return Err("the client stopped".into()),
            Err(_) => {
                best_effort::note("shut the client", client.shutdown());
                return Err(format!(
                    "no bind within {} s ({last})",
                    args.timeout.as_secs()
                ));
            }
        };
        match event {
            ClientEvent::Bound {
                owner, features, ..
            } => {
                if !features.iter().any(|f| f == PEER_MESSAGES_FEATURE) {
                    best_effort::note("shut the client", client.shutdown());
                    return Err("the gateway does not offer peer_messages".into());
                }
                let device = owner.owner_id.chars().take(8).collect();
                return Ok(Bound {
                    client,
                    events,
                    device,
                });
            }
            ClientEvent::Disconnected { reason } => last = disconnect_word(&reason),
            ClientEvent::OwnerHeld { code } => {
                best_effort::note("shut the client", client.shutdown());
                return Err(format!("the gateway holds this device's owner ({code})"));
            }
            _ => {}
        }
    }
}

fn disconnect_word(reason: &DisconnectReason) -> String {
    match reason {
        DisconnectReason::ConnectFailed(why) => format!("connect failed: {why}"),
        DisconnectReason::OwnerBusy(code) => format!("owner busy: {code}"),
        DisconnectReason::Closed { code, .. } => format!("closed {}", code.unwrap_or(0)),
        DisconnectReason::ProtocolError(why) => format!("protocol error: {why}"),
        DisconnectReason::Transport(why) => format!("transport: {why}"),
        DisconnectReason::GatewaySilent { .. } => "the gateway went silent".into(),
        DisconnectReason::Requested => "reconnect asked".into(),
    }
}

/// Ask for the state snapshot and wait for it: the gateway reads a socket's frames in order, so once `state` answers,
/// every ack sent before it was taken. Messages and receipts met on the way are handed to `seen`.
async fn flush(bound: &mut Bound, deadline: tokio::time::Instant, seen: &mut Seen) {
    if bound.client.get_state().is_err() {
        return;
    }
    while let Ok(Some(event)) = tokio::time::timeout_at(deadline, bound.events.recv()).await {
        match event {
            ClientEvent::Server(event) => match *event {
                ServerEvent::State { .. } => return,
                other => seen.take(other),
            },
            ClientEvent::Disconnected { .. } => return,
            _ => {}
        }
    }
}

/// What a run met: messages for this device and receipts for what it sent, each up to `MAX_SEEN_EVENTS`.
#[derive(Default)]
struct Seen {
    messages: Vec<PeerMessage>,
    receipts: Vec<PeerMessageReceipt>,
    /// Messages past the bound: neither shown nor acked, so the gateway keeps them for the next run.
    left: usize,
}

impl Seen {
    fn take(&mut self, event: ServerEvent) {
        match event {
            ServerEvent::PeerMessage(message) if self.messages.len() < MAX_SEEN_EVENTS => {
                self.messages.push(message);
            }
            ServerEvent::PeerMessage(_) => self.left += 1,
            ServerEvent::PeerMessageReceipt(receipt) if self.receipts.len() < MAX_SEEN_EVENTS => {
                self.receipts.push(receipt);
            }
            _ => {}
        }
    }
}

fn state_word(state: PeerReceiptState) -> &'static str {
    match state {
        PeerReceiptState::Queued => "queued",
        PeerReceiptState::Delivered => "delivered",
        PeerReceiptState::Read => "read",
        PeerReceiptState::Heard => "heard",
        PeerReceiptState::Expired => "expired",
        PeerReceiptState::Refused => "refused",
    }
}

fn receipt_json(receipt: &PeerMessageReceipt) -> Value {
    serde_json::to_value(receipt).unwrap_or_else(|_| json!({}))
}

fn message_json(message: &PeerMessage) -> Value {
    let mut row = json!({
        "message_id": message.message_id,
        "from": message.from,
        "kind": message.body.kind_word(),
        "sent_at_ms": message.sent_at_ms,
    });
    match &message.body {
        PeerMessageBody::Text { text } => row["text"] = json!(text),
        PeerMessageBody::VoiceNote { duration_ms, .. } => row["duration_ms"] = json!(duration_ms),
    }
    row
}

fn receipt_line(receipt: &PeerMessageReceipt) -> String {
    let cid = crate::safe_io::sanitize_terminal(&receipt.client_id);
    let to = crate::safe_io::sanitize_terminal(&receipt.to);
    match receipt.reason {
        Some(reason) => format!(
            "  {cid} to {to}: {} ({})\n",
            state_word(receipt.state),
            crate::safe_io::sanitize_terminal(
                serde_json::to_value(reason)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_string))
                    .unwrap_or_default()
                    .as_str()
            )
        ),
        None => format!("  {cid} to {to}: {}\n", state_word(receipt.state)),
    }
}

fn ago(sent_at_ms: u64, now: u64) -> String {
    let secs = now.saturating_sub(sent_at_ms) / 1_000;
    match secs {
        0..=59 => format!("{secs} s ago"),
        60..=3_599 => format!("{} min ago", secs / 60),
        _ => format!("{} h ago", secs / 3_600),
    }
}

fn bind_hint(device: &str) -> String {
    let device = crate::safe_io::sanitize_terminal(device);
    format!(
        "this device: {device} (the operator binds it: vulpine messages bind <label> --device {device})\n"
    )
}

/// `send <label> <text>`.
async fn send(args: Args, store: OwnerStore) -> Outcome {
    let [to, text] = args.positional.as_slice() else {
        return usage("vulpine messages send: name a label and the text");
    };
    let body = PeerMessageBody::Text { text: text.clone() };
    if !body.valid() {
        return usage(
            "vulpine messages send: the text is 1 to 500 characters, no control characters",
        );
    }
    let mut bound = match bind(&args, store).await {
        Ok(bound) => bound,
        Err(message) => return io_error("send", &message),
    };
    // The pid beside the clock: two sends in one millisecond are two messages.
    let client_id = format!("cli-{}-{}", now_ms(), std::process::id());
    let control = ClientControl::PeerMessageSend(PeerMessageSend {
        client_id: client_id.clone(),
        to: to.clone(),
        body,
    });
    if let Err(error) = bound.client.send(control) {
        best_effort::note("shut the client", bound.client.shutdown());
        return io_error("send", &error.to_string());
    }
    let deadline = tokio::time::Instant::now() + args.timeout;
    let mut seen = Seen::default();
    let mut last: Option<PeerMessageReceipt> = None;
    while let Ok(Some(event)) = tokio::time::timeout_at(deadline, bound.events.recv()).await {
        let ClientEvent::Server(event) = event else {
            continue;
        };
        match *event {
            ServerEvent::PeerMessageReceipt(receipt) if receipt.client_id == client_id => {
                let done = match receipt.state {
                    PeerReceiptState::Queued => args.wait == Wait::Queued,
                    PeerReceiptState::Delivered => args.wait != Wait::Read,
                    _ => true,
                };
                last = Some(receipt);
                if done {
                    break;
                }
            }
            // A message for this device stays unacked here: the next inbox takes it.
            ServerEvent::PeerMessage(_) => {}
            other => seen.take(other),
        }
    }
    best_effort::note("shut the client", bound.client.shutdown());
    let code = match last.as_ref().map(|receipt| receipt.state) {
        None => 2,
        Some(PeerReceiptState::Refused | PeerReceiptState::Expired) => 1,
        Some(PeerReceiptState::Queued) if args.wait != Wait::Queued => 3,
        Some(PeerReceiptState::Delivered) if args.wait == Wait::Read => 3,
        Some(_) => 0,
    };
    let stdout = if args.json {
        format!(
            "{}\n",
            json!({
                "schema": "vulpine.messages.client.v1",
                "ok": code == 0,
                "device": bound.device,
                "receipt": last.as_ref().map(receipt_json),
                "earlier_receipts": seen.receipts.iter().map(receipt_json).collect::<Vec<_>>(),
            })
        )
    } else {
        let mut out = bind_hint(&bound.device);
        match &last {
            Some(receipt) => out.push_str(&receipt_line(receipt)),
            None => out.push_str(&format!(
                "  {client_id} to {to}: no receipt before the timeout\n"
            )),
        }
        for receipt in &seen.receipts {
            out.push_str(&receipt_line(receipt));
        }
        out
    };
    Outcome {
        code,
        stdout,
        stderr: String::new(),
    }
}

/// `inbox`: take what waits, ack it, print it.
async fn inbox(args: Args, store: OwnerStore) -> Outcome {
    if !args.positional.is_empty() {
        return usage("vulpine messages inbox: takes no labels");
    }
    let mut bound = match bind(&args, store).await {
        Ok(bound) => bound,
        Err(message) => return io_error("inbox", &message),
    };
    let deadline = tokio::time::Instant::now() + args.timeout;
    let mut seen = Seen::default();
    // Listen until nothing new came for `settle` (the drain follows the bind at once), within the timeout.
    loop {
        let quiet = (tokio::time::Instant::now() + args.settle).min(deadline);
        match tokio::time::timeout_at(quiet, bound.events.recv()).await {
            Ok(Some(ClientEvent::Server(event))) => {
                let before = seen.messages.len();
                seen.take(*event);
                // Only what will be printed is acked.
                for message in &seen.messages[before..] {
                    let ack = ClientControl::PeerMessageAck(PeerMessageAck {
                        message_id: message.message_id.clone(),
                        state: PeerAckState::Delivered,
                    });
                    best_effort::note("send the ack", bound.client.send(ack));
                }
            }
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => break,
        }
    }
    // Printed below is shown: a text is acked `read` (a voice note stays `delivered`: nothing here plays it).
    for message in &seen.messages {
        if matches!(message.body, PeerMessageBody::Text { .. }) {
            let ack = ClientControl::PeerMessageAck(PeerMessageAck {
                message_id: message.message_id.clone(),
                state: PeerAckState::Read,
            });
            best_effort::note("send the ack", bound.client.send(ack));
        }
    }
    flush(&mut bound, deadline, &mut seen).await;
    best_effort::note("shut the client", bound.client.shutdown());
    let now = now_ms();
    let stdout = if args.json {
        format!(
            "{}\n",
            json!({
                "schema": "vulpine.messages.client.v1",
                "ok": true,
                "device": bound.device,
                "messages": seen.messages.iter().map(message_json).collect::<Vec<_>>(),
                "receipts": seen.receipts.iter().map(receipt_json).collect::<Vec<_>>(),
            })
        )
    } else {
        let mut out = bind_hint(&bound.device);
        out.push_str(&format!("messages ({}):\n", seen.messages.len()));
        for message in &seen.messages {
            let when = ago(message.sent_at_ms, now);
            let from = crate::safe_io::sanitize_terminal(&message.from);
            match &message.body {
                PeerMessageBody::Text { text } => {
                    let clean_text = crate::safe_io::sanitize_terminal(text);
                    out.push_str(&format!("  from {from}, {when}: {clean_text}\n"));
                }
                PeerMessageBody::VoiceNote { duration_ms, .. } => out.push_str(&format!(
                    "  from {from}, {when}: a voice note, {:.1} s (play it on a phone or the Glyph)\n",
                    f64::from(*duration_ms) / 1_000.0
                )),
            }
        }
        out.push_str(&format!("receipts ({}):\n", seen.receipts.len()));
        for receipt in &seen.receipts {
            out.push_str(&receipt_line(receipt));
        }
        out
    };
    Outcome {
        code: 0,
        stdout,
        stderr: if seen.left > 0 {
            format!(
                "vulpine messages inbox: {} more wait; run it again\n",
                seen.left
            )
        } else {
            String::new()
        },
    }
}

/// The line for a gateway URL that sends this device's session token and the text unencrypted off this machine.
fn plaintext_warning(verb: &str, url: &str) -> Option<String> {
    (url.starts_with("ws://") && route_kind(url) != RouteKind::Loopback).then(|| {
        format!(
            "vulpine messages {verb}: warning: ws:// to another machine is not encrypted; the session token and the text can be read on the way. Use wss:// when the gateway offers it.\n"
        )
    })
}

/// Whether `verb` is one of this file's (the client's), not the operator book's.
pub fn is_client_verb(verb: &str) -> bool {
    matches!(verb, "send" | "inbox")
}

/// Run `send` or `inbox` (`argv` after `messages`) with this device's owner kept in `store`, on the current runtime.
pub async fn run_async(argv: &[String], tty: bool, store: OwnerStore) -> Outcome {
    let Some((verb, rest)) = argv.split_first() else {
        return usage("vulpine messages: name a verb (send, inbox)");
    };
    let args = match parse(rest, !tty) {
        Ok(args) => args,
        Err(message) => return usage(&message),
    };
    if let Err(error) = vulpine_client::check_gateway_url(&args.gateway) {
        return usage(&format!("vulpine messages {verb}: {error}"));
    }
    // Before the dial: a warning after the token is sent is too late to stop.
    if let Some(line) = plaintext_warning(verb, &args.gateway).filter(|_| is_client_verb(verb)) {
        best_effort::progress(&line);
    }
    match verb.as_str() {
        "send" => send(args, store).await,
        "inbox" => inbox(args, store).await,
        other => usage(&format!("vulpine messages: unknown verb {other}")),
    }
}

/// Run `send` or `inbox` as this machine's device (the owner kept under the state root).
pub fn run(argv: &[String], tty: bool) -> Outcome {
    let store = match OwnerStore::for_client(CLIENT_NAME) {
        Ok(store) => store,
        Err(error) => return io_error("client", &format!("no owner store: {error:?}")),
    };
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => return io_error("client", &error.to_string()),
    };
    runtime.block_on(run_async(argv, tty, store))
}

#[cfg(test)]
#[path = "messages_client_tests.rs"]
mod tests;
