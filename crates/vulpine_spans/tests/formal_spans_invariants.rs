use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use fastrace::collector::{Reporter, SpanId, SpanRecord, TraceId};
use serde_json::Value;
use time::OffsetDateTime;
use vulpine_spans::{
    root_context, row_line, testing, utc_date, JsonlReporter, Settings, Shared, FILE_PREFIX,
    LATEST_NAMES, SPAN_EVENT,
};

struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        if bound == 0 {
            return 0;
        }
        usize::try_from(self.next_u64() % (bound as u64)).unwrap_or(0)
    }

    fn extreme_u64(&mut self) -> u64 {
        match self.next_usize(9) {
            0 => 0,
            1 => 1,
            2 => 999,
            3 => 1_000_000,
            4 => u64::MAX,
            5 => u64::MAX - 1,
            6 => u64::MAX / 2,
            7 => 1_761_235_200_123_456_789,
            _ => self.next_u64(),
        }
    }

    fn adv_str(&mut self) -> String {
        let frags = [
            "",
            "turn",
            "stt.final",
            "a\nb",
            "a\r\nb",
            "\"quoted\"",
            "\\backslash",
            "\0nul",
            "\x1b[31m",
            "../etc",
            "🦊",
            "key=val",
        ];
        let mut out = String::new();
        for _ in 0..=self.next_usize(3) {
            out.push_str(frags[self.next_usize(frags.len())]);
        }
        out
    }
}

fn make_record(
    name: String,
    begin_ns: u64,
    duration_ns: u64,
    trace_id: u128,
    span_id: u64,
    parent_id: u64,
    props: Vec<(String, String)>,
) -> SpanRecord {
    SpanRecord {
        trace_id: TraceId(trace_id),
        span_id: SpanId(span_id),
        parent_id: SpanId(parent_id),
        begin_time_unix_ns: begin_ns,
        duration_ns,
        name: Cow::Owned(name),
        properties: props
            .into_iter()
            .map(|(k, v)| (Cow::Owned(k), Cow::Owned(v)))
            .collect(),
        ..SpanRecord::default()
    }
}

#[test]
fn formal_row_line_and_utc_date_invariants() {
    let mut rng = SplitMix64::new(0x5A0A_0001);
    for _ in 0..512 {
        let begin_ns = rng.extreme_u64();
        let duration_ns = rng.extreme_u64();
        let trace_id = (u128::from(rng.next_u64()) << 64) | u128::from(rng.next_u64());
        let span_id = rng.next_u64();
        let parent_id = rng.next_u64();
        let name = rng.adv_str();
        let prop_count = rng.next_usize(5);
        let props: Vec<(String, String)> = (0..prop_count)
            .map(|_| (rng.adv_str(), rng.adv_str()))
            .collect();
        let rec = make_record(
            name.clone(),
            begin_ns,
            duration_ns,
            trace_id,
            span_id,
            parent_id,
            props,
        );
        let line = row_line(&rec).expect("row_line must succeed for all u64 unix ns");
        assert!(!line.contains('\n') && !line.contains('\r'));
        let parsed: Value = serde_json::from_str(&line).expect("valid JSON row");
        assert_eq!(parsed["event"], SPAN_EVENT);
        assert_eq!(parsed["t_ms"], begin_ns / 1_000_000);
        assert_eq!(parsed["data"]["name"], name);
        assert_eq!(parsed["data"]["begin_unix_ns"], begin_ns);
        assert_eq!(parsed["data"]["duration_ns"], duration_ns);
        let ts = parsed["ts"].as_str().expect("ts string");
        assert!(ts.contains('T') && ts.ends_with('Z'), "bad rfc3339: {ts}");
    }

    for _ in 0..512 {
        let secs = (rng.next_u64() % 4_102_444_800) as i64;
        let dt = OffsetDateTime::from_unix_timestamp(secs).expect("valid timestamp");
        let date = utc_date(dt);
        assert_eq!(date.len(), 10, "date len: {date}");
        assert_eq!(&date[4..5], "-");
        assert_eq!(&date[7..8], "-");
    }
}

#[test]
fn formal_bounded_retention_and_monotonic_latest_invariants() {
    let mut rng = SplitMix64::new(0x5A0A_0002);
    let dir = tempfile::tempdir().unwrap();
    let shared = Arc::new(Shared::new(Settings {
        enabled: true,
        sample_one_in: 0,
        max_mib_per_day: 1,
        dir: dir.path().to_path_buf(),
    }));
    let mut reporter = JsonlReporter::new(Arc::clone(&shared));

    let mut total_sent = 0u64;
    for _ in 0..256 {
        let batch_len = rng.next_usize(6);
        let mut batch = Vec::with_capacity(batch_len);
        for _ in 0..batch_len {
            let name = format!("span.{}", rng.next_usize(LATEST_NAMES * 2));
            let begin = rng.extreme_u64();
            let dur = rng.extreme_u64();
            batch.push(make_record(name, begin, dur, 1, 2, 0, Vec::new()));
        }
        total_sent += batch.len() as u64;
        reporter.report(batch);
        let snap = shared.snapshot();
        assert_eq!(snap.sample_one_in, 1, "sample_one_in 0 must read as 1");
        assert!(snap.latest.len() <= LATEST_NAMES);
        assert_eq!(snap.spans_reported, total_sent);
        assert_eq!(
            snap.rows_written + snap.rows_capped + snap.write_errors,
            snap.spans_reported
        );
    }

    let snap = shared.snapshot();
    if let Some(file) = snap.file {
        assert!(file.starts_with(FILE_PREFIX) && file.ends_with(".jsonl"));
        let path = dir.path().join(&file);
        let meta = std::fs::metadata(&path).unwrap();
        assert!(meta.len() <= 1024 * 1024);
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().count() as u64, snap.rows_written);
        for line in text.lines() {
            let _: Value = serde_json::from_str(line).expect("every written line is valid JSON");
        }
    }
}

#[test]
fn formal_zero_cap_and_missing_dir_error_bounds() {
    let mut rng = SplitMix64::new(0x5A0A_0003);
    let dir = tempfile::tempdir().unwrap();
    let shared = Arc::new(Shared::new(Settings {
        enabled: true,
        sample_one_in: 1,
        max_mib_per_day: 0,
        dir: dir.path().to_path_buf(),
    }));
    let mut reporter = JsonlReporter::new(Arc::clone(&shared));
    for _ in 0..256 {
        reporter.report(vec![make_record(
            format!("s{}", rng.next_usize(10)),
            rng.extreme_u64(),
            rng.extreme_u64(),
            7,
            8,
            0,
            Vec::new(),
        )]);
    }
    let snap = shared.snapshot();
    assert_eq!(snap.spans_reported, 256);
    assert_eq!(snap.rows_written, 0);
    assert_eq!(snap.rows_capped, 256);
    let file = snap.file.expect("file opened");
    assert_eq!(std::fs::metadata(dir.path().join(file)).unwrap().len(), 0);

    let missing_shared = Arc::new(Shared::new(Settings {
        enabled: true,
        sample_one_in: 1,
        max_mib_per_day: 4,
        dir: dir
            .path()
            .join("nonexistent")
            .join("deep")
            .join("x".repeat(180)),
    }));
    let mut missing_reporter = JsonlReporter::new(Arc::clone(&missing_shared));
    missing_reporter.report(vec![make_record("err".into(), 1, 2, 1, 1, 0, Vec::new())]);
    let err_snap = missing_shared.snapshot();
    assert_eq!(err_snap.write_errors, 1);
    assert!(err_snap.last_error.unwrap().chars().count() <= 200);
}

#[test]
fn regression_assert_nests_and_assert_within_handle_u64_boundaries() {
    let parent = make_record("parent".into(), u64::MAX - 20, 40, 99, 10, 0, Vec::new());
    let child = make_record("child".into(), u64::MAX - 10, 20, 99, 11, 10, Vec::new());
    let spans = [parent, child];
    let matched = testing::assert_nests(&spans, "parent", "child");
    assert_eq!(matched.span_id, SpanId(11));

    testing::assert_within(matched, Duration::MAX);
    testing::assert_within(matched, Duration::from_secs(1u64 << 40));

    let ctx = root_context();
    assert!(!ctx.sampled);
    assert_eq!(ctx.trace_id, TraceId(0));
}

#[test]
fn formal_fv116_redaction_truncation_symlink_and_bounds() {
    use vulpine_spans::{
        truncate_utf8, MAX_PROPERTIES, MAX_PROP_KEY_BYTES, MAX_PROP_VALUE_BYTES,
        MAX_SPAN_NAME_BYTES, REDACTED,
    };

    let mut rng = SplitMix64::new(0x5A0A_1160);

    // 1. UTF-8 safe truncation never panics across random multibyte strings & byte budgets.
    let frags = ["a", "é", "日", "🦊", "🚀", "z"];
    for _ in 0..512 {
        let mut s = String::new();
        for _ in 0..rng.next_usize(40) {
            s.push_str(frags[rng.next_usize(frags.len())]);
        }
        let cap = rng.next_usize(s.len().saturating_add(10));
        let cut = truncate_utf8(&s, cap);
        assert!(cut.len() <= cap);
        assert!(s.starts_with(cut));
    }

    // 2. Secret/PII redaction in row_line (both by key name and by value shape).
    let secret_keys = [
        "authorization",
        "X-API-Key",
        "auth_token",
        "client_secret",
        "user_password",
        "session_cookie",
        "private_key",
    ];
    let prefixes = [
        concat!("Bear", "er "),
        concat!("Bas", "ic "),
        concat!("s", "k-"),
        concat!("gh", "p_"),
        concat!("AK", "IA"),
        concat!("-----BEG", "IN PRIVATE KEY-----"),
    ];
    for trial in 0..256 {
        let canary = format!("canary_{:016x}", rng.next_u64());
        let skey = secret_keys[trial % secret_keys.len()].to_string();
        let sval = format!("{}{canary}", prefixes[trial % prefixes.len()]);
        let url_val = format!("https://op:{canary}@example.invalid/api");
        let second_url_val =
            format!("redirect https://public.invalid/ok -> https://op:{canary}@secret.invalid/api");
        let rec = make_record(
            "🦊".repeat(120),
            1_761_235_200_000_000_000,
            1000,
            1,
            2,
            0,
            vec![
                (skey.clone(), canary.clone()),
                ("safe_field".into(), sval),
                ("endpoint".into(), url_val),
                ("second_endpoint".into(), second_url_val),
                ("normal".into(), "ok".into()),
            ],
        );
        let line = row_line(&rec).unwrap();
        assert!(
            !line.contains(&canary),
            "trial {trial}: secret leaked in span row: {line}"
        );
        let parsed: Value = serde_json::from_str(&line).unwrap();
        assert!(parsed["data"]["name"].as_str().unwrap().len() <= MAX_SPAN_NAME_BYTES);
        assert_eq!(parsed["data"]["properties"][&skey], REDACTED);
        assert_eq!(parsed["data"]["properties"]["safe_field"], REDACTED);
        assert_eq!(parsed["data"]["properties"]["endpoint"], REDACTED);
        assert_eq!(parsed["data"]["properties"]["second_endpoint"], REDACTED);
        assert_eq!(parsed["data"]["properties"]["normal"], "ok");
    }

    // 3. Property count, key length, and value length caps.
    let many_props: Vec<(String, String)> = (0..MAX_PROPERTIES + 30)
        .map(|i| (format!("k{i:03}_{}", "é".repeat(100)), "🦊".repeat(200)))
        .collect();
    let big_rec = make_record(
        "s".into(),
        1_761_235_200_000_000_000,
        500,
        1,
        2,
        0,
        many_props,
    );
    let parsed: Value = serde_json::from_str(&row_line(&big_rec).unwrap()).unwrap();
    let props = parsed["data"]["properties"].as_object().unwrap();
    assert_eq!(props.len(), MAX_PROPERTIES);
    for (k, v) in props {
        assert!(k.len() <= MAX_PROP_KEY_BYTES);
        assert!(v.as_str().unwrap().len() <= MAX_PROP_VALUE_BYTES);
    }

    // 4. Symlink target for spans-YYYY-MM-DD.jsonl is refused (never writes through symlink).
    #[cfg(unix)]
    {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside.txt");
        std::fs::write(&outside, b"untouched").unwrap();
        let span_dir = dir.path().join("spans");
        std::fs::create_dir_all(&span_dir).unwrap();
        let today = format!("{FILE_PREFIX}{}.jsonl", utc_date(OffsetDateTime::now_utc()));
        std::os::unix::fs::symlink(&outside, span_dir.join(&today)).unwrap();
        let shared = Arc::new(Shared::new(Settings {
            enabled: true,
            sample_one_in: 1,
            max_mib_per_day: 4,
            dir: span_dir,
        }));
        let mut reporter = JsonlReporter::new(Arc::clone(&shared));
        reporter.report(vec![make_record("s".into(), 1, 2, 1, 2, 0, vec![])]);
        let snap = shared.snapshot();
        assert_eq!(snap.rows_written, 0);
        assert_eq!(snap.write_errors, 1);
        assert_eq!(std::fs::read(&outside).unwrap(), b"untouched");
    }
}
