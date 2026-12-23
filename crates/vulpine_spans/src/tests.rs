use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use fastrace::collector::Reporter;
use fastrace::collector::{SpanContext, SpanId, SpanRecord, TraceId};
use fastrace::local::LocalSpan;
use fastrace::Span;
use serde_json::Value;

use super::testing::{assert_nests, assert_within, capture, names};
use super::{row_line, utc_date, JsonlReporter, Settings, Shared, FILE_PREFIX, SPAN_EVENT};

fn record(name: &'static str, begin_ns: u64, duration_ns: u64) -> SpanRecord {
    SpanRecord {
        trace_id: TraceId(0x0af7651916cd43dd8448eb211c80319c),
        span_id: SpanId(0xb7ad6b7169203331),
        parent_id: SpanId(7),
        begin_time_unix_ns: begin_ns,
        duration_ns,
        name: Cow::Borrowed(name),
        properties: vec![(Cow::Borrowed("audio_ms"), Cow::Owned("1500".to_string()))],
        ..SpanRecord::default()
    }
}

fn settings(dir: &std::path::Path, max_mib_per_day: u32) -> Settings {
    Settings {
        enabled: true,
        sample_one_in: 1,
        max_mib_per_day,
        dir: dir.to_path_buf(),
    }
}

#[test]
fn spans_row_has_the_trace_row_shape_with_the_span_begin_as_its_time() {
    let begin_ns = 1_761_235_200_123_456_789_u64; // 2025-10-23T16:00:00.123456789Z
    let line = row_line(&record("stt.final", begin_ns, 212_000_000)).unwrap();
    let row: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(row["event"], SPAN_EVENT);
    assert_eq!(row["t_ms"], begin_ns / 1_000_000);
    assert_eq!(row["ts"], "2025-10-23T16:00:00.123456789Z");
    let data = &row["data"];
    assert_eq!(data["name"], "stt.final");
    assert_eq!(data["trace_id"], "0af7651916cd43dd8448eb211c80319c");
    assert_eq!(data["span_id"], "b7ad6b7169203331");
    assert_eq!(data["parent_id"], "0000000000000007");
    assert_eq!(data["begin_unix_ns"], begin_ns);
    assert_eq!(data["duration_ns"], 212_000_000_u64);
    assert_eq!(data["properties"]["audio_ms"], "1500");
    assert!(!line.contains('\n'));
}

#[test]
fn spans_reporter_appends_to_the_dated_file_and_keeps_the_latest_per_name() {
    let dir = tempfile::tempdir().unwrap();
    let shared = Arc::new(Shared::new(settings(dir.path(), 32)));
    let mut reporter = JsonlReporter::new(Arc::clone(&shared));
    let now_ns = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u64;
    reporter.report(vec![
        record("turn", now_ns, 1_800_000_000),
        record("stt.final", now_ns, 200_000_000),
    ]);
    reporter.report(vec![record(
        "stt.final",
        now_ns + 5_000_000_000,
        150_000_000,
    )]);
    reporter.report(Vec::new());

    let name = format!(
        "{FILE_PREFIX}{}.jsonl",
        utc_date(time::OffsetDateTime::now_utc())
    );
    let text = std::fs::read_to_string(dir.path().join(&name)).unwrap();
    assert_eq!(text.lines().count(), 3);
    let snapshot = shared.snapshot();
    assert_eq!(snapshot.file.as_deref(), Some(name.as_str()));
    assert_eq!(snapshot.spans_reported, 3);
    assert_eq!(snapshot.rows_written, 3);
    assert_eq!((snapshot.rows_capped, snapshot.write_errors), (0, 0));
    let latest: Vec<(&str, u64)> = snapshot
        .latest
        .iter()
        .map(|(name, latest)| (name.as_str(), latest.duration_us))
        .collect();
    assert_eq!(latest, [("stt.final", 150_000), ("turn", 1_800_000)]);
}

#[test]
fn spans_reporter_stops_a_day_file_at_its_cap_and_counts_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    // A 0 MiB cap: nothing fits, every row is counted as capped and no byte is written.
    let shared = Arc::new(Shared::new(settings(dir.path(), 0)));
    let mut reporter = JsonlReporter::new(Arc::clone(&shared));
    reporter.report(vec![record("turn", 1, 2), record("turn", 3, 4)]);
    let snapshot = shared.snapshot();
    assert_eq!((snapshot.rows_written, snapshot.rows_capped), (0, 2));
    assert_eq!(
        snapshot.spans_reported, 2,
        "a capped span still counts as reported"
    );
    let name = snapshot.file.expect("the day's file is opened");
    assert_eq!(std::fs::metadata(dir.path().join(name)).unwrap().len(), 0);
}

#[test]
fn spans_reporter_names_the_error_when_the_folder_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let shared = Arc::new(Shared::new(settings(&dir.path().join("missing"), 32)));
    let mut reporter = JsonlReporter::new(Arc::clone(&shared));
    reporter.report(vec![record("turn", 1, 2)]);
    let snapshot = shared.snapshot();
    assert_eq!((snapshot.rows_written, snapshot.write_errors), (0, 1));
    assert!(snapshot.last_error.unwrap().contains("open span file"));
}

#[test]
fn spans_latest_keeps_at_most_the_name_limit() {
    let dir = tempfile::tempdir().unwrap();
    let shared = Arc::new(Shared::new(settings(dir.path(), 32)));
    let names: Vec<&'static str> = (0..super::LATEST_NAMES + 5)
        .map(|i| &*Box::leak(format!("stage.{i:02}").into_boxed_str()))
        .collect();
    let spans: Vec<SpanRecord> = names.iter().map(|name| record(name, 1, 1_000)).collect();
    JsonlReporter::new(Arc::clone(&shared)).report(spans);
    assert_eq!(shared.snapshot().latest.len(), super::LATEST_NAMES);
}

#[test]
fn spans_capture_finds_a_child_nested_under_its_root_inside_a_budget() {
    let spans = capture();
    let root = Span::root("turn", super::root_context());
    let context = SpanContext::from_span(&root).expect("a reporting process samples its roots");
    {
        let _guard = root.set_local_parent();
        let _stage = LocalSpan::enter_with_local_parent("stage");
    }
    drop(root);
    let trace = spans.trace(context.trace_id);
    assert_eq!(names(&trace).len(), 2, "{:?}", names(&trace));
    let stage = assert_nests(&trace, "turn", "stage");
    assert_within(stage, Duration::from_millis(50));
}

#[test]
fn spans_unsampled_root_records_nothing() {
    let spans = capture();
    let trace_id = TraceId(0x5eed);
    {
        let root = Span::root("turn", SpanContext::new(trace_id, SpanId(0)).sampled(false));
        let _guard = root.set_local_parent();
        let _stage = LocalSpan::enter_with_local_parent("stage");
    }
    assert!(spans.trace(trace_id).is_empty());
}

#[test]
fn spans_capture_finds_a_root_that_follows_from_an_ended_parent() {
    let spans = capture();
    let first = Span::root("stt.final", super::root_context());
    let context = SpanContext::from_span(&first).expect("a reporting process samples its roots");
    drop(first);
    // A span started later from the ended span's context: its child by parent id, after it in time.
    drop(Span::root("turn", context));
    let trace = spans.trace(context.trace_id);
    let turn = super::testing::assert_follows(&trace, "stt.final", "turn");
    assert_eq!(turn.parent_id, context.span_id);
}

#[test]
fn spans_row_line_redacts_github_pat_and_anthropic_tokens() {
    let gh_pat = concat!(
        "github_",
        "pat_",
        "11A2B3C4D5E6F7G8H9I0J1_aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789abc"
    );
    let ant_key = concat!("sk-", "ant-api03-", "9a8b7c6d5e4f3g2h1i0jKLMN_opqrSTUV");
    let mut rec = record("turn", 1_761_235_200_000_000_000, 1_000);
    rec.properties = vec![
        (
            Cow::Borrowed("note"),
            Cow::Owned(format!("upstream {gh_pat} err")),
        ),
        (Cow::Borrowed("detail"), Cow::Owned(ant_key.to_string())),
        (Cow::Borrowed("ok"), Cow::Borrowed("clean")),
    ];
    let line = row_line(&rec).unwrap();
    assert!(!line.contains(gh_pat), "{line}");
    assert!(!line.contains(ant_key), "{line}");
    let row: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(row["data"]["properties"]["note"], super::REDACTED);
    assert_eq!(row["data"]["properties"]["detail"], super::REDACTED);
    assert_eq!(row["data"]["properties"]["ok"], "clean");
}

#[test]
fn mic_ownership_span_records_aggregate_metrics_and_sanitizes_codes() {
    let spans = capture();
    let trace_id = TraceId(0x900d_cafe);
    let ctx = SpanContext::new(trace_id, SpanId(1)).sampled(true);
    super::record_mic_ownership_with_context(
        ctx,
        &super::MicOwnershipMetrics {
            arbitration_active: true,
            elapsed_ms: 0.425,
            owner_device_kind: Some("puck"),
            bleed_device_count: 2,
            independent_device_count: 1,
            active_devices: 4,
            room: Some("living-room"),
        },
    );
    let captured = spans.trace(trace_id);
    let span = super::testing::one(&captured, super::MIC_OWNERSHIP_SPAN);
    let props: std::collections::BTreeMap<&str, &str> = span
        .properties
        .iter()
        .map(|(k, v)| (k.as_ref(), v.as_ref()))
        .collect();
    assert_eq!(props["arbitration_active"], "true");
    assert_eq!(props["elapsed_ms"], "0.425");
    assert_eq!(props["owner_device_kind"], "puck");
    assert_eq!(props["bleed_device_count"], "2");
    assert_eq!(props["independent_device_count"], "1");
    assert_eq!(props["active_devices"], "4");
    assert_eq!(props["room"], "living-room");

    let secret_trace = TraceId(0x900d_caff);
    let secret_ctx = SpanContext::new(secret_trace, SpanId(2)).sampled(true);
    let fake_key = concat!("sk-", "ant-api03-", "9a8b7c6d5e4f3g2h1i0jKLMN_opqrSTUV");
    super::record_mic_ownership_with_context(
        secret_ctx,
        &super::MicOwnershipMetrics {
            arbitration_active: true,
            elapsed_ms: f64::NAN,
            owner_device_kind: Some("arbitrary transcript text"),
            bleed_device_count: 0,
            independent_device_count: 0,
            active_devices: 1,
            room: Some(fake_key),
        },
    );
    let secret_captured = spans.trace(secret_trace);
    let secret_span = super::testing::one(&secret_captured, super::MIC_OWNERSHIP_SPAN);
    let secret_props: std::collections::BTreeMap<&str, &str> = secret_span
        .properties
        .iter()
        .map(|(k, v)| (k.as_ref(), v.as_ref()))
        .collect();
    assert_eq!(secret_props["elapsed_ms"], "0.000");
    assert_eq!(secret_props["owner_device_kind"], "none");
    assert_eq!(secret_props["room"], super::REDACTED);
}

/// Every arm of the closed device kinds. The public export rewrites quoted host names, so a kind is spelled here in two
/// halves: a rule that rewrites the match's own strings then fails this test instead of rewriting both alike.
#[test]
fn every_closed_device_kind_passes_and_anything_else_reads_none() {
    for halves in [["pu", "ck"], ["satel", "lite"], ["mi", "ni"]] {
        let kind = halves.concat();
        assert_eq!(super::closed_device_kind(Some(&kind)), kind);
    }
    for refused in [None, Some(""), Some("Puck"), Some("phone")] {
        assert_eq!(super::closed_device_kind(refused), "none", "{refused:?}");
    }
}
