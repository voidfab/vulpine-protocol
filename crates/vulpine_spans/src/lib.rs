//! The span layer for Vulpine's Rust components, on fastrace 0.7.19.
//!
//! A span is one guard-bound object: it starts when it is made and ends when it drops, so a stage's start and end
//! cannot drift apart the way two hand-paired clock reads do . The hot path only pushes onto a
//! per-thread queue; fastrace's own background thread hands the finished spans to the reporter installed here.
//!
//! - [`install`] (an application's `main` calls it once; the gateway does from its `[spans]` section) installs a [`JsonlReporter`]: one row per
//!   finished span in a dated file `spans-<UTC date>.jsonl` beside the session traces, in the trace rows' shape
//!   (`{ts, t_ms, event: "span", data}`; `ts` and `t_ms` are the span's BEGIN), so a trace reader reads it like any
//!   trace file. A day's file stops growing at `max_mib_per_day`; the rows past it are counted, not written.
//! - [`root_context`] is how a root span is started: sampled when the reporter runs (one root in `sample_one_in`),
//!   and a no-op context that records nothing when spans are off or were never installed (every test process).
//! - [`snapshot`] is what the Admin's `gateway.spans` Health row reads: span counts and the latest duration per span
//!   name.
//! - [`testing`] captures spans inside a test, so a test can assert that a stage nests under its turn and stays
//!   inside a budget.
//!
//! Spans never carry words: a property is a count, a duration, an id or a closed name.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result};
pub use fastrace;
use fastrace::collector::{Config, Reporter, SpanContext, SpanId, SpanRecord, TraceId};
use serde::Serialize;
use serde_json::{Map, Value};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// The `event` of every span row.
pub const SPAN_EVENT: &str = "span";
/// Span name for cross-device microphone ownership arbitration metrics.
pub const MIC_OWNERSHIP_SPAN: &str = "room.mic_ownership";
/// A span file is `spans-<UTC date>.jsonl` in the trace folder: a word-named file, never a session trace.
pub const FILE_PREFIX: &str = "spans-";
/// The span names whose latest duration [`snapshot`] keeps; a name past this many is counted only.
pub const LATEST_NAMES: usize = 32;
/// Maximum byte length of a span name in JSONL rows and latest-name snapshots.
pub const MAX_SPAN_NAME_BYTES: usize = 256;
/// Maximum number of properties serialized per span row.
pub const MAX_PROPERTIES: usize = 64;
/// Maximum byte length of a serialized property key.
pub const MAX_PROP_KEY_BYTES: usize = 128;
/// Maximum byte length of a serialized property value.
pub const MAX_PROP_VALUE_BYTES: usize = 512;
/// Maximum spans retained by the in-process test capture ring.
pub const MAX_CAPTURED_SPANS: usize = 65_536;
/// Replacement marker written for redacted secret/PII span attributes.
pub const REDACTED: &str = "[REDACTED]";
/// The most often the background thread hands spans to the reporter.
const REPORT_INTERVAL: Duration = Duration::from_millis(500);

/// Truncate `s` to at most `max_bytes` on a valid UTF-8 character boundary.
pub fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn is_sensitive_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    const PATTERNS: &[&str] = &[
        "authorization",
        "token",
        "secret",
        "password",
        "passwd",
        "api_key",
        "apikey",
        "api-key",
        "cookie",
        "credential",
        "private_key",
        "private-key",
        "access_key",
        "access-key",
        "session_key",
        "session-key",
        "bearer",
    ];
    PATTERNS.iter().any(|p| lower.contains(p))
}

fn looks_like_secret_value(value: &str) -> bool {
    let trimmed = value.trim();
    if vulpine_redact::redact_standard(trimmed) != trimmed {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("basic ") || trimmed.starts_with("AKIA") || trimmed.contains("-----BEGIN ")
    {
        return true;
    }
    for (idx, _) in trimmed.match_indices("://") {
        let rest = &trimmed[idx + 3..];
        let auth = rest
            .split(['/', '?', '#', ' ', '\t', '\r', '\n'])
            .next()
            .unwrap_or("");
        if auth.contains('@') {
            return true;
        }
    }
    false
}

fn sanitize_error_text(error: &str) -> String {
    if looks_like_secret_value(truncate_utf8(error, 4096)) {
        return REDACTED.to_string();
    }
    let mut out = String::new();
    let mut count = 0usize;
    for ch in error.chars() {
        if ch.is_control()
            || matches!(
                ch,
                '\u{061C}'
                    | '\u{200E}'
                    | '\u{200F}'
                    | '\u{2028}'..='\u{202E}'
                    | '\u{2066}'..='\u{2069}'
            )
        {
            continue;
        }
        out.push(ch);
        count += 1;
        if count >= 200 {
            break;
        }
    }
    if looks_like_secret_value(&out) {
        REDACTED.to_string()
    } else {
        out
    }
}

/// What [`install`] runs with (the gateway's `[spans]` section).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Report spans. Off: no reporter, every root is a no-op context, the Health row says off.
    pub enabled: bool,
    /// One root in this many is recorded (1 = every root; 0 reads as 1).
    pub sample_one_in: u32,
    /// A day's span file stops growing at this many MiB; later rows that day are counted as capped.
    pub max_mib_per_day: u32,
    /// The folder the dated span files go in (the gateway's trace folder).
    pub dir: PathBuf,
}

static REPORTING: AtomicBool = AtomicBool::new(false);
static SAMPLE_ONE_IN: AtomicU32 = AtomicU32::new(1);
static ROOTS: AtomicU64 = AtomicU64::new(0);
static STATE: OnceLock<Arc<Shared>> = OnceLock::new();

/// The context a root span starts from: sampled (one root in `sample_one_in`) while a reporter runs; otherwise a
/// context that records nothing, so a root and its children cost a few nanoseconds and allocate nothing.
pub fn root_context() -> SpanContext {
    if !REPORTING.load(Ordering::Relaxed) {
        return SpanContext::new(TraceId(0), SpanId(0)).sampled(false);
    }
    let every = u64::from(SAMPLE_ONE_IN.load(Ordering::Relaxed).max(1));
    let n = ROOTS.fetch_add(1, Ordering::Relaxed);
    SpanContext::random().sampled(n.is_multiple_of(every))
}

/// Whether spans are being reported in this process.
pub fn reporting() -> bool {
    REPORTING.load(Ordering::Relaxed)
}

/// Install the span layer once per process. `enabled` installs the [`JsonlReporter`] on `dir` (created when
/// missing); off installs nothing but the snapshot that says so. A second call is refused.
pub fn install(settings: Settings) -> Result<Arc<Shared>> {
    let shared = Arc::new(Shared::new(settings));
    STATE
        .set(Arc::clone(&shared))
        .map_err(|_rejected_state| anyhow::anyhow!("the span layer is installed already"))?;
    if !shared.settings.enabled {
        return Ok(shared);
    }
    let dir = &shared.settings.dir;
    if let Err(error) =
        fs::create_dir_all(dir).with_context(|| format!("create span folder {}", dir.display()))
    {
        shared.note_error(&format!("{error:#}"));
        return Err(error);
    }
    SAMPLE_ONE_IN.store(shared.settings.sample_one_in.max(1), Ordering::Relaxed);
    fastrace::set_reporter(
        JsonlReporter::new(Arc::clone(&shared)),
        Config::default().report_interval(REPORT_INTERVAL),
    );
    REPORTING.store(true, Ordering::Relaxed);
    Ok(shared)
}

/// Hand every finished span to the reporter now (the gateway's shutdown). Spans still open are not reported.
pub fn flush() {
    if reporting() {
        fastrace::flush();
    }
}

/// Privacy-safe aggregate metrics for one cross-device mic ownership arbitration pass.
/// Carries only closed codes and counts — never transcript text or raw audio.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MicOwnershipMetrics<'a> {
    pub arbitration_active: bool,
    pub elapsed_ms: f64,
    pub owner_device_kind: Option<&'a str>,
    pub bleed_device_count: usize,
    pub independent_device_count: usize,
    pub active_devices: usize,
    pub room: Option<&'a str>,
}

fn closed_device_kind(kind: Option<&str>) -> &'static str {
    match kind {
        Some("puck") => "puck",
        Some("satellite") => "satellite",
        Some("hub1") => "hub1",
        _ => "none",
    }
}

fn sanitize_room_code(room: Option<&str>) -> String {
    let Some(raw) = room.map(str::trim).filter(|s| !s.is_empty()) else {
        return "unscoped".to_string();
    };
    if looks_like_secret_value(raw) {
        return REDACTED.to_string();
    }
    let clean: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ' '))
        .take(64)
        .collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        "unscoped".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Emit one aggregate `room.mic_ownership` span under a sampled root context (no-op when spans are off).
pub fn record_mic_ownership(metrics: &MicOwnershipMetrics<'_>) {
    record_mic_ownership_with_context(root_context(), metrics);
}

/// Emit one aggregate `room.mic_ownership` span with an explicit [`SpanContext`].
pub fn record_mic_ownership_with_context(context: SpanContext, metrics: &MicOwnershipMetrics<'_>) {
    let elapsed_ms = if metrics.elapsed_ms.is_finite() && metrics.elapsed_ms >= 0.0 {
        metrics.elapsed_ms
    } else {
        0.0
    };
    let span = fastrace::Span::root(MIC_OWNERSHIP_SPAN, context).with_properties(|| {
        [
            (
                "arbitration_active",
                if metrics.arbitration_active {
                    "true".to_string()
                } else {
                    "false".to_string()
                },
            ),
            ("elapsed_ms", format!("{elapsed_ms:.3}")),
            (
                "owner_device_kind",
                closed_device_kind(metrics.owner_device_kind).to_string(),
            ),
            ("bleed_device_count", metrics.bleed_device_count.to_string()),
            (
                "independent_device_count",
                metrics.independent_device_count.to_string(),
            ),
            ("active_devices", metrics.active_devices.to_string()),
            ("room", sanitize_room_code(metrics.room)),
        ]
    });
    drop(span);
}

/// The span layer's counters, as the Admin's Health row reads them; `None` before [`install`].
pub fn snapshot() -> Option<Snapshot> {
    STATE.get().map(|shared| shared.snapshot())
}

/// The latest finished span of one name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Latest {
    pub duration_us: u64,
    pub ended_at_ms: u64,
}

/// A copy of the counters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub enabled: bool,
    pub sample_one_in: u32,
    pub max_mib_per_day: u32,
    /// Today's span file name, once a row was written.
    pub file: Option<String>,
    /// Spans the reporter received since start.
    pub spans_reported: u64,
    pub rows_written: u64,
    /// Rows not written because the day's file reached `max_mib_per_day`.
    pub rows_capped: u64,
    pub write_errors: u64,
    /// The latest duration per span name, by name.
    pub latest: Vec<(String, Latest)>,
    pub last_error: Option<String>,
}

/// The counters one installed layer shares with its reporter.
pub struct Shared {
    settings: Settings,
    spans: AtomicU64,
    rows_written: AtomicU64,
    rows_capped: AtomicU64,
    write_errors: AtomicU64,
    state: Mutex<SharedState>,
}

#[derive(Default)]
struct SharedState {
    latest: BTreeMap<String, Latest>,
    file: Option<String>,
    last_error: Option<String>,
}

impl Shared {
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            spans: AtomicU64::new(0),
            rows_written: AtomicU64::new(0),
            rows_capped: AtomicU64::new(0),
            write_errors: AtomicU64::new(0),
            state: Mutex::new(SharedState::default()),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, SharedState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn note_error(&self, error: &str) {
        self.write_errors.fetch_add(1, Ordering::Relaxed);
        self.state().last_error = Some(sanitize_error_text(error));
    }

    fn observe(&self, spans: &[SpanRecord]) {
        self.spans.fetch_add(spans.len() as u64, Ordering::Relaxed);
        let mut state = self.state();
        for span in spans {
            let name = truncate_utf8(span.name.as_ref(), MAX_SPAN_NAME_BYTES);
            let latest = Latest {
                duration_us: span.duration_ns / 1_000,
                ended_at_ms: span.begin_time_unix_ns.saturating_add(span.duration_ns) / 1_000_000,
            };
            if let Some(slot) = state.latest.get_mut(name) {
                if latest.ended_at_ms >= slot.ended_at_ms {
                    *slot = latest;
                }
            } else if state.latest.len() < LATEST_NAMES {
                state.latest.insert(name.to_string(), latest);
            }
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let state = self.state();
        Snapshot {
            enabled: self.settings.enabled,
            sample_one_in: self.settings.sample_one_in.max(1),
            max_mib_per_day: self.settings.max_mib_per_day,
            file: state.file.clone(),
            spans_reported: self.spans.load(Ordering::Relaxed),
            rows_written: self.rows_written.load(Ordering::Relaxed),
            rows_capped: self.rows_capped.load(Ordering::Relaxed),
            write_errors: self.write_errors.load(Ordering::Relaxed),
            latest: state
                .latest
                .iter()
                .map(|(name, latest)| (name.clone(), *latest))
                .collect(),
            last_error: state.last_error.clone(),
        }
    }
}

/// The reporter [`install`] runs: one JSONL row per span, appended to the day's file (UTC), off the hot path.
pub struct JsonlReporter {
    shared: Arc<Shared>,
    day: Option<Day>,
}

struct Day {
    date: String,
    file: File,
    bytes: u64,
}

impl JsonlReporter {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self { shared, day: None }
    }

    fn cap_bytes(&self) -> u64 {
        u64::from(self.shared.settings.max_mib_per_day) * 1024 * 1024
    }

    fn day(&mut self, date: &str) -> Result<&mut Day> {
        if self.day.as_ref().is_none_or(|day| day.date != date) {
            let name = format!("{FILE_PREFIX}{date}.jsonl");
            let path = self.shared.settings.dir.join(&name);
            if let Ok(meta) = fs::symlink_metadata(&path) {
                if !meta.file_type().is_file() {
                    anyhow::bail!("span file {} is not a regular file", path.display());
                }
            }
            let mut opts = OpenOptions::new();
            opts.create(true).append(true);
            #[cfg(unix)]
            opts.mode(0o600);
            #[cfg(target_os = "macos")]
            opts.custom_flags(0x0100); // O_NOFOLLOW on macOS; prevents symlink TOCTOU.
            #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
            opts.custom_flags(0x20000); // O_NOFOLLOW on Linux x86_64.
            #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
            opts.custom_flags(0x10000); // O_NOFOLLOW on Linux aarch64.
            let file = opts
                .open(&path)
                .with_context(|| format!("open span file {}", path.display()))?;
            let meta = file
                .metadata()
                .with_context(|| format!("stat span file {}", path.display()))?;
            if !meta.file_type().is_file() {
                anyhow::bail!("span file {} is not a regular file", path.display());
            }
            let bytes = meta.len();
            self.shared.state().file = Some(name);
            self.day = Some(Day {
                date: date.to_string(),
                file,
                bytes,
            });
        }
        Ok(self.day.as_mut().expect("the day was set above"))
    }
}

impl Reporter for JsonlReporter {
    fn report(&mut self, spans: Vec<SpanRecord>) {
        if spans.is_empty() {
            return;
        }
        self.shared.observe(&spans);
        let date = utc_date(OffsetDateTime::now_utc());
        let cap = self.cap_bytes();
        let shared = Arc::clone(&self.shared);
        let day = match self.day(&date) {
            Ok(day) => day,
            Err(error) => {
                shared.note_error(&format!("{error:#}"));
                return;
            }
        };
        let mut out = Vec::with_capacity(spans.len().saturating_mul(256).min(1024 * 1024));
        let (mut written, mut capped) = (0_u64, 0_u64);
        for span in &spans {
            let mut line = match row_line(span) {
                Ok(line) => line,
                Err(error) => {
                    shared.note_error(&format!("{error:#}"));
                    continue;
                }
            };
            line.push('\n');
            let projected = day
                .bytes
                .saturating_add(out.len() as u64)
                .saturating_add(line.len() as u64);
            if projected > cap {
                capped += 1;
                continue;
            }
            out.extend_from_slice(line.as_bytes());
            written += 1;
        }
        shared.rows_capped.fetch_add(capped, Ordering::Relaxed);
        if out.is_empty() {
            return;
        }
        match day.file.write_all(&out) {
            Ok(()) => {
                day.bytes = day.bytes.saturating_add(out.len() as u64);
                shared.rows_written.fetch_add(written, Ordering::Relaxed);
            }
            Err(error) => {
                if let Ok(meta) = day.file.metadata() {
                    day.bytes = meta.len();
                }
                shared.note_error(&format!("write span rows: {error}"));
            }
        }
    }
}

/// `YYYY-MM-DD` of a UTC instant.
pub fn utc_date(at: OffsetDateTime) -> String {
    let date = at.date();
    format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        u8::from(date.month()),
        date.day()
    )
}

#[derive(Serialize)]
struct SpanRow<'a> {
    ts: String,
    t_ms: u64,
    event: &'static str,
    data: SpanData<'a>,
}

#[derive(Serialize)]
struct SpanData<'a> {
    trace_id: String,
    span_id: String,
    parent_id: String,
    name: &'a str,
    begin_unix_ns: u64,
    duration_ns: u64,
    properties: Map<String, Value>,
}

/// One span as a trace row (no newline).
pub fn row_line(span: &SpanRecord) -> Result<String> {
    let begin = OffsetDateTime::from_unix_timestamp_nanos(i128::from(span.begin_time_unix_ns))
        .context("span begin time")?;
    let properties = span
        .properties
        .iter()
        .take(MAX_PROPERTIES)
        .map(|(key, value)| {
            let k = truncate_utf8(key.as_ref(), MAX_PROP_KEY_BYTES);
            let v = if is_sensitive_key(key.as_ref()) || looks_like_secret_value(value.as_ref()) {
                REDACTED
            } else {
                truncate_utf8(value.as_ref(), MAX_PROP_VALUE_BYTES)
            };
            (k.to_string(), Value::String(v.to_string()))
        })
        .collect();
    let row = SpanRow {
        ts: begin.format(&Rfc3339).context("format span time")?,
        t_ms: span.begin_time_unix_ns / 1_000_000,
        event: SPAN_EVENT,
        data: SpanData {
            trace_id: span.trace_id.to_string(),
            span_id: span.span_id.to_string(),
            parent_id: span.parent_id.to_string(),
            name: truncate_utf8(span.name.as_ref(), MAX_SPAN_NAME_BYTES),
            begin_unix_ns: span.begin_time_unix_ns,
            duration_ns: span.duration_ns,
            properties,
        },
    };
    serde_json::to_string(&row).context("serialize span row")
}

/// Capturing spans inside a test (fastrace's own `TestReporter` is hidden from its docs; this is the same idea with
/// a lookup by trace). One capture reporter per test process, installed by the first [`testing::capture`]; every
/// test filters by its own trace or root, so tests running at once do not see each other's spans.
pub mod testing {
    use super::*;

    static CAPTURED: OnceLock<Arc<Mutex<Vec<SpanRecord>>>> = OnceLock::new();

    struct CaptureReporter(Arc<Mutex<Vec<SpanRecord>>>);

    impl Reporter for CaptureReporter {
        fn report(&mut self, mut spans: Vec<SpanRecord>) {
            let mut guard = self
                .0
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.append(&mut spans);
            if guard.len() > MAX_CAPTURED_SPANS {
                let drop_count = guard.len() - MAX_CAPTURED_SPANS;
                guard.drain(..drop_count);
            }
        }
    }

    /// The process's capture; after this every [`root_context`] is sampled.
    pub fn capture() -> Capture {
        let spans = CAPTURED.get_or_init(|| {
            let spans = Arc::new(Mutex::new(Vec::new()));
            fastrace::set_reporter(CaptureReporter(Arc::clone(&spans)), Config::default());
            SAMPLE_ONE_IN.store(1, Ordering::Relaxed);
            REPORTING.store(true, Ordering::Relaxed);
            spans
        });
        Capture {
            spans: Arc::clone(spans),
        }
    }

    pub struct Capture {
        spans: Arc<Mutex<Vec<SpanRecord>>>,
    }

    impl Capture {
        fn all(&self) -> Vec<SpanRecord> {
            fastrace::flush();
            self.spans
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone()
        }

        /// Every finished span of one trace (flushes first).
        pub fn trace(&self, trace_id: TraceId) -> Vec<SpanRecord> {
            self.all()
                .into_iter()
                .filter(|span| span.trace_id == trace_id)
                .collect()
        }

        /// The finished root spans named `name` that carry the property `key = value`, with their whole traces.
        pub fn traces_of_root(&self, name: &str, key: &str, value: &str) -> Vec<Vec<SpanRecord>> {
            let all = self.all();
            all.iter()
                .filter(|span| {
                    span.name == name && span.properties.iter().any(|(k, v)| k == key && v == value)
                })
                .map(|root| {
                    all.iter()
                        .filter(|span| span.trace_id == root.trace_id)
                        .cloned()
                        .collect()
                })
                .collect()
        }
    }

    /// The one span named `name` in `spans` (panics, listing the names, when there is none or more than one).
    pub fn one<'a>(spans: &'a [SpanRecord], name: &str) -> &'a SpanRecord {
        let found: Vec<&SpanRecord> = spans.iter().filter(|span| span.name == name).collect();
        assert_eq!(
            found.len(),
            1,
            "expected one `{name}` span, got {}; spans: {:?}",
            found.len(),
            names(spans)
        );
        found[0]
    }

    /// The span names of a trace, in report order.
    pub fn names(spans: &[SpanRecord]) -> Vec<String> {
        spans.iter().map(|span| span.name.to_string()).collect()
    }

    /// The span named `child` nests directly under `parent` (same trace, `parent_id` is the parent's id) and its
    /// whole duration lies inside the parent's.
    pub fn assert_nests<'a>(spans: &'a [SpanRecord], parent: &str, child: &str) -> &'a SpanRecord {
        let parent_span = one(spans, parent);
        let child_span = one(spans, child);
        assert_eq!(
            child_span.trace_id, parent_span.trace_id,
            "`{child}` is in another trace than `{parent}`"
        );
        assert_eq!(
            child_span.parent_id, parent_span.span_id,
            "`{child}` does not nest under `{parent}`"
        );
        assert!(
            child_span.begin_time_unix_ns >= parent_span.begin_time_unix_ns
                && u128::from(child_span.begin_time_unix_ns) + u128::from(child_span.duration_ns)
                    <= u128::from(parent_span.begin_time_unix_ns)
                        + u128::from(parent_span.duration_ns),
            "`{child}` runs outside `{parent}`"
        );
        child_span
    }

    /// The span named `child` follows from `parent`: its child by `parent_id` in the same trace, begun at or after
    /// the parent began, and free to outlive it (a `turn` started after the `stt.final` its commit came
    /// from had ended). [`assert_nests`] is the check for a child that lies inside its parent.
    pub fn assert_follows<'a>(
        spans: &'a [SpanRecord],
        parent: &str,
        child: &str,
    ) -> &'a SpanRecord {
        let parent_span = one(spans, parent);
        let child_span = one(spans, child);
        assert_eq!(
            child_span.trace_id, parent_span.trace_id,
            "`{child}` is in another trace than `{parent}`"
        );
        assert_eq!(
            child_span.parent_id, parent_span.span_id,
            "`{child}` does not follow from `{parent}`"
        );
        assert!(
            child_span.begin_time_unix_ns >= parent_span.begin_time_unix_ns,
            "`{child}` begins before `{parent}`"
        );
        child_span
    }

    /// The span stayed inside its budget.
    pub fn assert_within(span: &SpanRecord, budget: Duration) {
        assert!(
            u128::from(span.duration_ns) <= budget.as_nanos(),
            "`{}` took {} µs, over its {} µs budget",
            span.name,
            span.duration_ns / 1_000,
            budget.as_micros()
        );
    }
}

#[cfg(test)]
mod tests;
