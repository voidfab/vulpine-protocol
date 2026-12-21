//! `decidectl` — the adapter over the decision client: one JSON line
//! per request on stdin, one per outcome on stdout, answered as they finish
//! (so identical concurrent lines share one request). stderr carries only
//! usage errors; a request's state (the utterance) is never logged.
//!
//! ```text
//! decidectl --entry lora=http://127.0.0.1:8799/v1/systemone@jev-lora-r4 \
//!           [--entry head=...@...] [--deadline-ms 1000] [--attempt-timeout-ms N] \
//!           [--breaker-cooldown-s 300] [--ready-timeout-ms 1000]
//! start: {"ready": [{"entry": "lora", "ready": true, "status": 200}, ...]}
//!        (each model's `/ready`, read once before the first line is taken;
//!        a model that is not ready starts with its breaker open)
//! in:  {"id": <any>, "request": <decision.v1 request>, "request_id"?: "<turn id>"}
//!      (the request goes on in the key order the line wrote it in)
//! out: {"id": <same>, "elapsed_ms": n, "outcome": {"outcome": "decided" | "abstained", ...}}
//!      {"id": <same or null>, "error": "invalid_line" | "oversized_message", "detail": "..."}
//! ```

use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use decidectl::{DecideClient, DecideConfig, Entry, WireOrder};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, Semaphore};
use vulpine_protocol::DecisionRequest;

/// The request cap: a line over it is refused before it is parsed.
const MAX_LINE_BYTES: usize = 1024 * 1024;
/// Maximum concurrent in-flight adapter requests spawned from stdin.
const MAX_CONCURRENT_REQUESTS: usize = 256;
/// Maximum bounded channel depth for stdout writer backpressure.
const MAX_OUTBOUND_QUEUE: usize = MAX_CONCURRENT_REQUESTS * 2;
/// Upper bound on CLI millisecond timeouts (24 hours).
const MAX_TIMEOUT_MS: u64 = 86_400_000;
/// Upper bound on CLI breaker cooldown seconds (24 hours).
const MAX_COOLDOWN_S: u64 = 86_400;

#[derive(Deserialize)]
struct Line {
    #[serde(default)]
    id: Value,
    request: DecisionRequest,
    #[serde(default)]
    request_id: Option<String>,
}

fn sanitize_diag(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .filter(|&c| {
            !c.is_control()
                && !matches!(
                    c,
                    '\u{061C}'
                        | '\u{200e}'
                        | '\u{200f}'
                        | '\u{2028}'..='\u{202e}'
                        | '\u{2066}'..='\u{2069}'
                )
        })
        .take(256)
        .collect();
    if let Some(scheme_at) = cleaned.find("://") {
        let after = &cleaned[scheme_at + 3..];
        let auth_end = after.find(['/', '?', ' ']).unwrap_or(after.len());
        let auth = &after[..auth_end];
        if let Some(at_pos) = auth.rfind('@') {
            return format!(
                "{}://[REDACTED]@{}",
                &cleaned[..scheme_at],
                &after[at_pos + 1..]
            );
        }
    }
    cleaned
}

fn valid_cli_token(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && s.len() <= 256
        && s.chars().all(|c| {
            !c.is_control()
                && !matches!(
                    c,
                    '\u{061C}'
                        | '\u{200e}'
                        | '\u{200f}'
                        | '\u{2028}'..='\u{202e}'
                        | '\u{2066}'..='\u{2069}'
                )
        })
}

fn usage(why: &str) -> ExitCode {
    eprintln!("decidectl: {}", sanitize_diag(why));
    eprintln!(
        "usage: decidectl --entry NAME=http://HOST:PORT/PATH@MODEL [--entry ...] \
         [--deadline-ms N] [--attempt-timeout-ms N] [--breaker-cooldown-s N] \
         [--ready-timeout-ms N]"
    );
    ExitCode::from(2)
}

/// The adapter's own knobs beside the client's.
struct Args {
    config: DecideConfig,
    ready_timeout: Duration,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut entries = Vec::new();
    let mut ready_timeout = Duration::from_secs(1);
    let mut deadline = None;
    let mut attempt = None;
    let mut cooldown = None;
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let mut value = || {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        let bounded = |v: String, max: u64| -> Result<u64, String> {
            let n = v
                .parse::<u64>()
                .map_err(|error| format!("{flag}: not a whole number: {v} ({error})"))?;
            if n > max {
                return Err(format!("{flag}: value {n} exceeds limit {max}"));
            }
            Ok(n)
        };
        match flag.as_str() {
            "--entry" => {
                let v = value()?;
                if v.starts_with('-') {
                    return Err(format!("--entry needs NAME=URL@MODEL, not flag {v}"));
                }
                let (name, rest) = v
                    .split_once('=')
                    .ok_or_else(|| format!("--entry {v}: expected NAME=URL@MODEL"))?;
                let (url, model) = rest
                    .rsplit_once('@')
                    .ok_or_else(|| format!("--entry {v}: expected NAME=URL@MODEL"))?;
                if !valid_cli_token(name) || !valid_cli_token(model) {
                    return Err(format!("--entry {v}: invalid name or model"));
                }
                entries.push(Entry {
                    name: name.to_string(),
                    url: url.to_string(),
                    model: model.to_string(),
                });
            }
            "--deadline-ms" => {
                deadline = Some(Duration::from_millis(bounded(value()?, MAX_TIMEOUT_MS)?))
            }
            "--attempt-timeout-ms" => {
                attempt = Some(Duration::from_millis(bounded(value()?, MAX_TIMEOUT_MS)?))
            }
            "--breaker-cooldown-s" => {
                cooldown = Some(Duration::from_secs(bounded(value()?, MAX_COOLDOWN_S)?))
            }
            "--ready-timeout-ms" => {
                ready_timeout = Duration::from_millis(bounded(value()?, MAX_TIMEOUT_MS)?)
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let mut config = DecideConfig::new(entries);
    if let Some(d) = deadline {
        config.deadline = d;
    }
    config.attempt_timeout = attempt;
    if let Some(c) = cooldown {
        config.breaker_cooldown = c;
    }
    Ok(Args {
        config,
        ready_timeout,
    })
}

enum LineErr {
    Oversized,
    InvalidUtf8,
}

async fn read_bounded_line<R: tokio::io::AsyncBufRead + Unpin>(
    reader: &mut R,
    max_bytes: usize,
) -> std::io::Result<Option<Result<String, LineErr>>> {
    let mut buf = Vec::new();
    let mut oversized = false;
    loop {
        let avail = reader.fill_buf().await?;
        if avail.is_empty() {
            if buf.is_empty() && !oversized {
                return Ok(None);
            }
            break;
        }
        let nl = avail.iter().position(|&b| b == b'\n');
        let take = nl.map_or(avail.len(), |i| i + 1);
        let chunk = &avail[..nl.unwrap_or(avail.len())];
        if !oversized {
            if buf.len().saturating_add(chunk.len()) > max_bytes {
                oversized = true;
                buf.clear();
            } else {
                buf.extend_from_slice(chunk);
            }
        }
        reader.consume(take);
        if nl.is_some() {
            break;
        }
    }
    if oversized {
        return Ok(Some(Err(LineErr::Oversized)));
    }
    if buf.ends_with(b"\r") {
        buf.pop();
    }
    match String::from_utf8(buf) {
        Ok(text) => Ok(Some(Ok(text))),
        Err(_) => Ok(Some(Err(LineErr::InvalidUtf8))),
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        return usage("the decision.v1 cascade adapter");
    }
    let (client, ready_timeout) = match parse_args(&args)
        .and_then(|a| DecideClient::new(a.config).map(|client| (client, a.ready_timeout)))
    {
        Ok(pair) => pair,
        Err(why) => return usage(&why),
    };

    let (tx, mut rx) = mpsc::channel::<Value>(MAX_OUTBOUND_QUEUE);
    let writer = tokio::spawn(async move {
        let mut stdout = tokio::io::stdout();
        while let Some(line) = rx.recv().await {
            let mut bytes = serde_json::to_vec(&line).unwrap_or_default();
            bytes.push(b'\n');
            if stdout.write_all(&bytes).await.is_err() || stdout.flush().await.is_err() {
                return;
            }
        }
    });

    // decision.v1: `/ready` once at adapter start, never per turn.
    let ready = client.check_ready(ready_timeout).await;
    let _ = tx.send(json!({ "ready": ready })).await;

    let mut reader = BufReader::new(tokio::io::stdin());
    let mut calls: Vec<tokio::task::JoinHandle<()>> = Vec::new();
    let sem = Arc::new(Semaphore::new(MAX_CONCURRENT_REQUESTS));
    while let Ok(Some(next)) = read_bounded_line(&mut reader, MAX_LINE_BYTES).await {
        calls.retain(|h| !h.is_finished());
        let text = match next {
            Ok(text) => text,
            Err(LineErr::Oversized) => {
                if tx
                    .send(json!({"id": null, "error": "oversized_message",
                    "detail": format!("line over {MAX_LINE_BYTES} bytes")}))
                    .await
                    .is_err()
                {
                    break;
                }
                continue;
            }
            Err(LineErr::InvalidUtf8) => {
                if tx
                    .send(json!({"id": null, "error": "invalid_line",
                    "detail": "line is not valid UTF-8"}))
                    .await
                    .is_err()
                {
                    break;
                }
                continue;
            }
        };
        if text.trim().is_empty() {
            continue;
        }
        let line: Line = match serde_json::from_str(&text) {
            Ok(line) => line,
            Err(e) => {
                let id = serde_json::from_str::<Value>(&text)
                    .ok()
                    .and_then(|v| v.get("id").cloned())
                    .unwrap_or(Value::Null);
                if tx
                    .send(json!({"id": id, "error": "invalid_line", "detail": e.to_string()}))
                    .await
                    .is_err()
                {
                    break;
                }
                continue;
            }
        };
        // the request goes on in the key order the caller wrote
        // it in (a choice's option order is part of the question).
        let order = WireOrder::of_request_line(&text).unwrap_or_default();
        let Ok(permit) = Arc::clone(&sem).acquire_owned().await else {
            break;
        };
        let (client, tx) = (client.clone(), tx.clone());
        calls.push(tokio::spawn(async move {
            let _permit = permit;
            let started = Instant::now();
            let outcome = client
                .decide_ordered(line.request, order, line.request_id)
                .await;
            let _ = tx
                .send(json!({
                    "id": line.id,
                    "elapsed_ms": u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                    "outcome": outcome,
                }))
                .await;
        }));
    }
    for call in calls {
        let _ = call.await;
    }
    drop(tx);
    let _ = writer.await;
    ExitCode::SUCCESS
}
