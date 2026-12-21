//! The span layer's enabled cost. Run: `cargo bench -p vulpine_spans --bench spans`;
//! the files go to a fresh temporary folder (under `TMPDIR`: point it at the disk to measure).
//!
//! - `trace_row`: one session-trace row the way the gateway writes it (`TraceWriter::event`:
//!   build the payload, serialize `{ts (RFC 3339), t_ms, event, data}`, `writeln!` under a `Mutex<File>`), with an
//!   `stt_partial_tick` payload. A copy of that code path: the trace writer lives in the gateway crate, which this
//!   crate never links (its operator-affect tap is off by default, so the copy leaves it out).
//! - `spans_local_on`: a sampled root and five local children (the recogniser and decoder spans' shape), reporter on.
//! - `spans_stage_on`: a sampled root and five `Span::enter_with_parent` children (the turn's stage spans, which
//!   cross await points), reporter on.
//! - `spans_local_off` / `spans_stage_off`: the same shapes from a context that is not sampled (`[spans] enabled =
//!   false`, or a root sampling skipped).
//! - `report_six_rows`: the background thread's share: `JsonlReporter::report` over six spans (serialize, one
//!   append).

use std::borrow::Cow;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use divan::{black_box, Bencher};
use fastrace::collector::{Reporter, SpanContext, SpanId, SpanRecord, TraceId};
use fastrace::local::LocalSpan;
use fastrace::Span;
use serde::Serialize;
use serde_json::{json, Value};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use vulpine_spans::{install, root_context, JsonlReporter, Settings, Shared};

const CHILDREN: [&str; 5] = [
    "stt.coreml",
    "coreml_stt.preprocess",
    "coreml_stt.encode",
    "coreml_stt.tdt_decode",
    "stt.commit",
];

fn bench_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().expect("a temporary folder").keep())
        .clone()
}

/// The reporter, once: a day file capped at 64 MiB, so a long run counts its later rows instead of filling a disk.
fn installed() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        install(Settings {
            enabled: true,
            sample_one_in: 1,
            max_mib_per_day: 64,
            dir: bench_dir().join("spans"),
        })
        .expect("install the span layer");
    });
}

#[derive(Serialize)]
struct TraceRecord {
    ts: String,
    t_ms: u128,
    event: String,
    data: Value,
}

fn trace_file() -> &'static Mutex<File> {
    static FILE: OnceLock<Mutex<File>> = OnceLock::new();
    FILE.get_or_init(|| {
        let dir = bench_dir();
        std::fs::create_dir_all(&dir).expect("bench folder");
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("trace-row-bench.jsonl"))
            .expect("open the trace bench file");
        Mutex::new(file)
    })
}

#[divan::bench]
fn trace_row(bencher: Bencher) {
    let file = trace_file();
    bencher.bench_local(|| {
        let data = json!({
            "audio_ms": 1_520_u64,
            "recognise_ms": 212_u64,
            "words_recognised": 4_usize,
            "stale": false,
            "closed": false,
            "error": Value::Null,
        });
        let record = TraceRecord {
            ts: OffsetDateTime::now_utc().format(&Rfc3339).unwrap(),
            t_ms: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis(),
            event: "stt_partial_tick".to_string(),
            data,
        };
        let line = serde_json::to_string(&record).unwrap();
        let mut file = file.lock().unwrap();
        writeln!(file, "{line}").unwrap();
    });
}

fn local_tree(context: SpanContext) {
    let root = Span::root("stt.final", context).with_property(|| ("audio_ms", "1520"));
    let _guard = root.set_local_parent();
    for name in CHILDREN {
        let _child = LocalSpan::enter_with_local_parent(name);
        black_box(&_child);
    }
}

fn stage_tree(context: SpanContext) {
    let root = Span::root("turn", context).with_property(|| ("turn_id", "turn-bench"));
    for name in CHILDREN {
        let child = Span::enter_with_parent(name, &root);
        black_box(&child);
    }
}

#[divan::bench]
fn spans_local_on(bencher: Bencher) {
    installed();
    bencher.bench_local(|| local_tree(root_context()));
}

#[divan::bench]
fn spans_stage_on(bencher: Bencher) {
    installed();
    bencher.bench_local(|| stage_tree(root_context()));
}

fn off() -> SpanContext {
    SpanContext::new(TraceId(0), SpanId(0)).sampled(false)
}

#[divan::bench]
fn spans_local_off(bencher: Bencher) {
    bencher.bench_local(|| local_tree(off()));
}

#[divan::bench]
fn spans_stage_off(bencher: Bencher) {
    bencher.bench_local(|| stage_tree(off()));
}

#[divan::bench]
fn report_six_rows(bencher: Bencher) {
    let dir = bench_dir().join("report");
    std::fs::create_dir_all(&dir).expect("report folder");
    let shared = Arc::new(Shared::new(Settings {
        enabled: true,
        sample_one_in: 1,
        max_mib_per_day: 64,
        dir,
    }));
    let mut reporter = JsonlReporter::new(shared);
    let now_ns = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;
    let spans: Vec<SpanRecord> = std::iter::once("turn")
        .chain(CHILDREN)
        .enumerate()
        .map(|(i, name)| SpanRecord {
            trace_id: TraceId(0x0af7651916cd43dd8448eb211c80319c),
            span_id: SpanId(i as u64 + 1),
            parent_id: SpanId(if i == 0 { 0 } else { 1 }),
            begin_time_unix_ns: now_ns,
            duration_ns: 1_000_000,
            name: Cow::Borrowed(name),
            properties: vec![(Cow::Borrowed("audio_ms"), Cow::Borrowed("1520"))],
            ..SpanRecord::default()
        })
        .collect();
    bencher.bench_local(|| reporter.report(spans.clone()));
}

fn main() {
    divan::main();
}
