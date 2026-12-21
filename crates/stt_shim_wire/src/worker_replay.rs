//! Shared worker-wire corpus replay client for every BYO STT shim.
//!
//! Speaks only the gateway's STT worker wire (`setlanguage`, `getstatus`, 24 kHz f32le 80 ms binary frames, and
//! `status` / `interim` / `final` / `error` JSON responses), so any shim or runtime helper on that wire can be
//! measured with one replay client and one JSONL result shape.

use std::{
    fs,
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use anyhow::{bail, Context as _, Result};
use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::{json, Value};
use tokio::{
    sync::mpsc,
    time::{sleep_until, timeout},
};
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{protocol::WebSocketConfig, Message},
};

use crate::{
    carrier::{CLOSE_TIMEOUT, FRAME_WRITE_TIMEOUT, UPSTREAM_CONNECT_TIMEOUT},
    loopback::check_ws_upstream,
    wire,
};

/// The worker wire's sample rate.
pub const RATE_HZ: usize = 24_000;
/// One frame: 80 ms at 24 kHz.
pub const FRAME_SAMPLES: usize = 1_920;
/// Maximum RIFF WAVE file size read or parsed by replay helpers (256 MiB).
pub const MAX_WAV_BYTES: usize = 256 * 1024 * 1024;
/// Maximum decoded 16-bit mono PCM samples accepted by [`parse_wav`].
pub const MAX_WAV_SAMPLES: usize = 64 * 1024 * 1024;
/// Maximum resampled 24 kHz wire samples produced by [`to_wire`].
pub const MAX_WIRE_SAMPLES: usize = 64 * 1024 * 1024;
/// Maximum supported WAV sample rate accepted by [`parse_wav`].
pub const MAX_WAV_SAMPLE_RATE: usize = 384_000;
/// Maximum clip-list file size read by [`replay_list`] (16 MiB).
pub const MAX_LIST_BYTES: usize = 16 * 1024 * 1024;
/// Maximum worker-wire JSON events retained per replay session.
pub const MAX_REPLAY_EVENTS: usize = 65_536;
/// Maximum lead or tail 80 ms silence frames sent per replay session (~2.2 hours).
const MAX_REPLAY_FRAME_COUNT: u32 = 100_000;
const MAX_TEMP_ATTEMPTS: usize = 32;

#[cfg(unix)]
fn nofollow_nonblock_flags() -> i32 {
    #[cfg(target_os = "macos")]
    {
        0x0100 | 0x0004 | 0x0100_0000
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        0x8000 | 0x0800 | 0x80000
    }
    #[cfg(all(target_os = "linux", not(target_arch = "aarch64")))]
    {
        0x20000 | 0x0800 | 0x80000
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        0
    }
}

fn read_regular_bounded(path: &Path, max_bytes: usize) -> Result<Vec<u8>> {
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.custom_flags(nofollow_nonblock_flags());
    }
    let file = opts
        .open(path)
        .with_context(|| format!("open {}", path.display()))?;
    let meta = file
        .metadata()
        .with_context(|| format!("stat {}", path.display()))?;
    if !meta.file_type().is_file() {
        bail!("{} is not a regular file", path.display());
    }
    if meta.len() > max_bytes as u64 {
        bail!("{} exceeds {max_bytes}-byte limit", path.display());
    }
    let mut buf = Vec::new();
    file.take(max_bytes.saturating_add(1) as u64)
        .read_to_end(&mut buf)
        .with_context(|| format!("read {}", path.display()))?;
    if buf.len() > max_bytes {
        bail!("{} exceeds {max_bytes}-byte limit", path.display());
    }
    Ok(buf)
}

fn create_private_temp(out_path: &Path) -> Result<(PathBuf, fs::File)> {
    if let Ok(meta) = fs::symlink_metadata(out_path) {
        if !meta.file_type().is_file() {
            bail!("{} is not a regular file", out_path.display());
        }
    }
    let parent = match out_path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let stem = out_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("replay");
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
    let pid = std::process::id();
    for _ in 0..MAX_TEMP_ATTEMPTS {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{stem}.{pid}.{seq}.tmp"));
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600).custom_flags(nofollow_nonblock_flags());
        }
        match opts.open(&candidate) {
            Ok(file) => return Ok((candidate, file)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(err).with_context(|| format!("create {}", candidate.display()));
            }
        }
    }
    bail!(
        "could not allocate temporary output file for {}",
        out_path.display()
    )
}

fn replay_ws_config() -> WebSocketConfig {
    WebSocketConfig {
        max_message_size: Some(wire::MAX_AUDIO_FRAME_BYTES),
        max_frame_size: Some(wire::MAX_AUDIO_FRAME_BYTES),
        ..Default::default()
    }
}

/// Timing configuration for replaying clips on the STT worker wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplayConfig {
    /// Silence before each clip, sent in 80 ms frames.
    pub lead: Duration,
    /// Silence after each clip, so `server_vad` or a text-gap closes the utterance.
    pub tail: Duration,
    /// Longest wait for finals after the tail.
    pub wait: Duration,
    /// Quiet window after the last received event that ends the wait for empty utterances.
    pub quiet_window: Duration,
}

impl Default for ReplayConfig {
    fn default() -> Self {
        Self {
            lead: Duration::ZERO,
            tail: Duration::from_millis(1_500),
            wait: Duration::from_millis(8_000),
            quiet_window: Duration::from_millis(1_500),
        }
    }
}

/// Parses 16-bit mono PCM and its sample rate from RIFF WAVE bytes.
///
/// # Errors
/// The bytes are not a valid 16-bit mono PCM WAVE file or report a zero sample rate.
pub fn parse_wav(bytes: &[u8]) -> Result<(Vec<i16>, usize)> {
    if bytes.len() > MAX_WAV_BYTES {
        bail!(
            "WAVE input ({} bytes) exceeds {MAX_WAV_BYTES}-byte limit",
            bytes.len()
        );
    }
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        bail!("input is not a WAVE file");
    }
    let mut at = 12usize;
    let mut rate = None;
    while at.saturating_add(8) <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into()?) as usize;
        let body_start = at + 8;
        let body_end = body_start.saturating_add(size).min(bytes.len());
        let body = &bytes[body_start..body_end];
        if id == b"fmt " {
            if body.len() < 16 {
                bail!("WAVE has a short fmt chunk");
            }
            let format = u16::from_le_bytes(body[0..2].try_into()?);
            let channels = u16::from_le_bytes(body[2..4].try_into()?);
            let bits = u16::from_le_bytes(body[14..16].try_into()?);
            if format != 1 || channels != 1 || bits != 16 {
                bail!("format {format}, {channels} channels, {bits} bits; want 16-bit mono PCM");
            }
            let sample_rate = u32::from_le_bytes(body[4..8].try_into()?) as usize;
            if sample_rate == 0 || sample_rate > MAX_WAV_SAMPLE_RATE {
                bail!("WAVE has unsupported sample rate {sample_rate}");
            }
            rate = Some(sample_rate);
        } else if id == b"data" {
            let rate = rate.context("data before fmt")?;
            let n_samples = body.len() / 2;
            if n_samples > MAX_WAV_SAMPLES {
                bail!("WAVE data has {n_samples} samples, exceeding {MAX_WAV_SAMPLES}");
            }
            let samples = body
                .chunks_exact(2)
                .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
                .collect();
            return Ok((samples, rate));
        }
        let step = 8usize.saturating_add(size).saturating_add(size % 2);
        let Some(next) = at.checked_add(step) else {
            break;
        };
        at = next;
    }
    bail!("WAVE has no data chunk")
}

/// Reads 16-bit mono PCM from a RIFF WAVE file: the samples and their rate.
///
/// # Errors
/// The file cannot be read or is not valid 16-bit mono PCM WAVE.
pub fn read_wav(path: &Path) -> Result<(Vec<i16>, usize)> {
    let bytes = read_regular_bounded(path, MAX_WAV_BYTES)?;
    parse_wav(&bytes).with_context(|| format!("parse {}", path.display()))
}

/// Linear resampling to the wire's 24 kHz, as f32 the gateway would send (s16 / 32768).
#[must_use]
pub fn to_wire(samples: &[i16], rate: usize) -> Vec<f32> {
    let scale = |s: i16| f32::from(s) / 32_768.0;
    if rate == 0 || rate == RATE_HZ || samples.is_empty() {
        return samples
            .iter()
            .take(MAX_WIRE_SAMPLES)
            .copied()
            .map(scale)
            .collect();
    }
    let out_len_u128 = (samples.len() as u128).saturating_mul(RATE_HZ as u128) / (rate as u128);
    let out_len = usize::try_from(out_len_u128)
        .unwrap_or(MAX_WIRE_SAMPLES)
        .min(MAX_WIRE_SAMPLES);
    (0..out_len)
        .map(|i| {
            #[expect(
                clippy::cast_precision_loss,
                reason = "clip lengths are far below 2^52 samples"
            )]
            let position = i as f64 * rate as f64 / RATE_HZ as f64;
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a non-negative position inside the clip"
            )]
            let left = (position.floor() as usize).min(samples.len() - 1);
            let right = left.saturating_add(1).min(samples.len() - 1);
            #[expect(clippy::cast_possible_truncation, reason = "a fraction in [0, 1)")]
            let fraction = (position - position.floor()) as f32;
            scale(samples[left]) * (1.0 - fraction) + scale(samples[right]) * fraction
        })
        .collect()
}

/// Encodes f32 samples as little-endian bytes for a worker-wire binary audio frame.
#[must_use]
pub fn frame_bytes(samples: &[f32]) -> Vec<u8> {
    samples.iter().flat_map(|s| s.to_le_bytes()).collect()
}

fn ms_since(start: Instant, at: Instant) -> f64 {
    at.saturating_duration_since(start).as_secs_f64() * 1_000.0
}

fn timeline(seen: &[(Instant, Value)], start: Instant, kind: &str) -> Vec<Value> {
    seen.iter()
        .filter(|(_, v)| v["type"] == kind)
        .map(|(at, v)| {
            json!({
                "ms": ms_since(start, *at),
                "utterance": v["utteranceId"],
                "text": v["text"].as_str().unwrap_or_default(),
            })
        })
        .collect()
}

/// Replays in-memory 16-bit mono PCM samples through one worker-wire WebSocket connection on loopback and returns the
/// JSON result record.
///
/// # Errors
/// `url` is not a loopback `ws://` url, `rate` is zero, connecting to the shim fails, or sending frames fails.
pub async fn replay_samples(
    url: &str,
    file_label: &str,
    samples: &[i16],
    rate: usize,
    config: ReplayConfig,
) -> Result<Value> {
    check_ws_upstream(url)?;
    if rate == 0 {
        bail!("sample rate must be non-zero");
    }
    let wire = to_wire(samples, rate);
    let (ws, _) = timeout(
        UPSTREAM_CONNECT_TIMEOUT,
        connect_async_with_config(url, Some(replay_ws_config()), false),
    )
    .await
    .context("connect to the shim timed out")?
    .context("connect to the shim")?;
    let (mut tx, mut rx) = ws.split();
    for control in [
        json!({"type": "setlanguage", "lang": "en"}),
        json!({"type": "getstatus"}),
    ] {
        timeout(
            FRAME_WRITE_TIMEOUT,
            tx.send(Message::Text(control.to_string())),
        )
        .await
        .context("send replay control timed out")??;
    }
    let (event_tx, mut events) = mpsc::channel::<(Instant, Value)>(4096);
    let reader = tokio::spawn(async move {
        while let Some(Ok(message)) = rx.next().await {
            if let Message::Text(text) = message {
                if text.len() > wire::MAX_UPSTREAM_FRAME_BYTES {
                    continue;
                }
                if let Ok(value) = serde_json::from_str::<Value>(&text) {
                    if event_tx.send((Instant::now(), value)).await.is_err() {
                        return;
                    }
                }
            }
        }
    });

    let frame = Duration::from_millis(80);
    let start = Instant::now();
    let mut sent = 0_u32;
    let silence = vec![0.0_f32; FRAME_SAMPLES];
    let lead_frames = u32::try_from(config.lead.as_millis() / 80)
        .unwrap_or(MAX_REPLAY_FRAME_COUNT)
        .min(MAX_REPLAY_FRAME_COUNT);
    for _ in 0..lead_frames {
        if let Some(target) = frame.checked_mul(sent).and_then(|d| start.checked_add(d)) {
            sleep_until(target.into()).await;
        }
        timeout(
            FRAME_WRITE_TIMEOUT,
            tx.send(Message::Binary(frame_bytes(&silence))),
        )
        .await
        .context("send lead frame timed out")??;
        sent = sent.saturating_add(1);
    }
    for chunk in wire.chunks(FRAME_SAMPLES) {
        if let Some(target) = frame.checked_mul(sent).and_then(|d| start.checked_add(d)) {
            sleep_until(target.into()).await;
        }
        timeout(
            FRAME_WRITE_TIMEOUT,
            tx.send(Message::Binary(frame_bytes(chunk))),
        )
        .await
        .context("send audio frame timed out")??;
        sent = sent.saturating_add(1);
    }
    let clip_end = Instant::now();
    let tail_frames = u32::try_from(config.tail.as_millis() / 80)
        .unwrap_or(MAX_REPLAY_FRAME_COUNT)
        .min(MAX_REPLAY_FRAME_COUNT);
    for _ in 0..tail_frames {
        if let Some(target) = frame.checked_mul(sent).and_then(|d| start.checked_add(d)) {
            sleep_until(target.into()).await;
        }
        timeout(
            FRAME_WRITE_TIMEOUT,
            tx.send(Message::Binary(frame_bytes(&silence))),
        )
        .await
        .context("send tail frame timed out")??;
        sent = sent.saturating_add(1);
    }

    let mut seen: Vec<(Instant, Value)> = Vec::new();
    let deadline = Instant::now().checked_add(config.wait);
    loop {
        while let Ok(event) = events.try_recv() {
            if seen.len() < MAX_REPLAY_EVENTS {
                seen.push(event);
            }
        }
        let started: Vec<u64> = seen
            .iter()
            .filter(|(_, v)| v["type"] == "status" && v["message"] == "speech start")
            .filter_map(|(_, v)| v["utteranceId"].as_u64())
            .collect();
        let settled = started.iter().all(|id| {
            seen.iter().any(|(_, v)| {
                v["utteranceId"].as_u64() == Some(*id)
                    && (v["type"] == "final" || v["type"] == "error")
            })
        });
        // Quiet needs a first event: an empty `seen` is a worker that has not spoken yet, and a worker
        // that never speaks still ends at the overall deadline.
        let quiet = seen
            .last()
            .is_some_and(|(at, _)| at.elapsed() > config.quiet_window);
        let timed_out = deadline.is_some_and(|d| Instant::now() > d);
        // An utterance with an empty transcript sends no final: quiet ends the wait for it.
        if timed_out || (!started.is_empty() && settled) || quiet || seen.len() >= MAX_REPLAY_EVENTS
        {
            break;
        }
        match timeout(Duration::from_millis(100), events.recv()).await {
            Ok(Some(event)) => {
                if seen.len() < MAX_REPLAY_EVENTS {
                    seen.push(event);
                }
            }
            Ok(None) => break,
            Err(_) => {}
        }
    }
    match timeout(CLOSE_TIMEOUT, tx.send(Message::Close(None))).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => eprintln!(
            "worker_replay: close: {}",
            wire::one_line(&format!("{error:#}"), 240)
        ),
        Err(_) => eprintln!("worker_replay: close timed out"),
    }
    reader.abort();

    let first = |kind: &str, message: Option<&str>| {
        seen.iter()
            .find(|(_, v)| v["type"] == kind && message.is_none_or(|m| v["message"] == m))
            .map(|(at, _)| *at)
    };
    let first_partial = first("interim", None);
    let first_start = first("status", Some("speech start"));
    let finals: Vec<&(Instant, Value)> =
        seen.iter().filter(|(_, v)| v["type"] == "final").collect();
    let last_final = finals.last().map(|(at, _)| *at);
    let last_end = seen
        .iter()
        .rev()
        .find(|(_, v)| v["type"] == "status" && v["message"] == "speech end")
        .map(|(at, _)| *at);
    let text = finals
        .iter()
        .filter_map(|(_, v)| v["text"].as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let errors: Vec<&str> = seen
        .iter()
        .filter(|(_, v)| v["type"] == "error")
        .filter_map(|(_, v)| v["message"].as_str())
        .collect();
    #[expect(clippy::cast_precision_loss, reason = "sample counts are small")]
    let audio_s = samples.len() as f64 / rate as f64;
    Ok(json!({
        "file": file_label,
        "audio_s": audio_s,
        "text": text,
        "utterances": finals.len(),
        "first_partial_ms": first_partial.map(|at| ms_since(start, at)),
        "first_speech_start_ms": first_start.map(|at| ms_since(start, at)),
        "partial_after_start_ms": first_partial.zip(first_start).map(|(p, s)| ms_since(s, p)),
        "clip_end_to_speech_end_ms": last_end.map(|at| ms_since(clip_end, at)),
        "clip_end_to_final_ms": last_final.map(|at| ms_since(clip_end, at)),
        "speech_end_to_final_ms": last_end.zip(last_final).map(|(e, f)| ms_since(e, f)),
        "partials": seen.iter().filter(|(_, v)| v["type"] == "interim").count(),
        "errors": errors,
        "lead_ms": config.lead.as_secs_f64() * 1_000.0,
        "interims": timeline(&seen, start, "interim"),
        "finals": timeline(&seen, start, "final"),
    }))
}

/// Replays one WAV file through one worker-wire WebSocket connection on loopback and returns its JSON result record.
///
/// # Errors
/// Reading/parsing `path` fails, `url` is not a loopback `ws://` url, or the WebSocket replay fails.
pub async fn replay_clip(url: &str, path: &Path, config: ReplayConfig) -> Result<Value> {
    let (samples, rate) = read_wav(path)?;
    let label = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    replay_samples(url, label, &samples, rate, config).await
}

/// Replays every WAV path listed in `list_path` (one per line) through `url` and writes one JSON line per clip to
/// `out_path`.
///
/// # Errors
/// `url` is not a loopback `ws://` url, `list_path` cannot be read, warm-up fails, or `out_path` cannot be written.
pub async fn replay_list(
    url: &str,
    list_path: &Path,
    out_path: &Path,
    warm_up: bool,
    config: ReplayConfig,
) -> Result<()> {
    check_ws_upstream(url)?;
    let list_bytes = read_regular_bounded(list_path, MAX_LIST_BYTES).context("read the list")?;
    let list = String::from_utf8(list_bytes).context("list file is not valid UTF-8")?;
    let clips: Vec<PathBuf> = list
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect();
    if warm_up {
        if let Some(first) = clips.first() {
            replay_clip(url, first, config).await?;
        }
    }
    let (tmp_path, mut out) = create_private_temp(out_path).context("create --out")?;
    let write_res: Result<()> = async {
        for (index, clip) in clips.iter().enumerate() {
            let line = match replay_clip(url, clip, config).await {
                Ok(line) => line,
                Err(error) => json!({
                    "file": clip.file_name().and_then(|n| n.to_str()).unwrap_or_default(),
                    "failed": format!("{error:#}"),
                }),
            };
            writeln!(out, "{line}")?;
            eprintln!("worker_replay: {}/{}", index + 1, clips.len());
        }
        out.sync_all().context("sync --out")?;
        Ok(())
    }
    .await;
    drop(out);
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    if let Err(err) = fs::rename(&tmp_path, out_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err).with_context(|| format!("commit {}", out_path.display()));
    }
    Ok(())
}
