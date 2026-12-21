use serde_json::json;

use crate::{AdminToolReceiptsSnapshot, AdminToolStats};

#[test]
fn admin_tool_stats_round_trips_p95_and_calls_per_minute() {
    let stats = AdminToolStats {
        tool: "pi_web".to_string(),
        calls: 12u64.into(),
        errors: 1u64.into(),
        p50_ms: Some(180u64.into()),
        p95_ms: Some(1_650u64.into()),
        calls_per_minute: Some(4.5),
        last_at_ms: Some(1_700_000_000_000u64.into()),
        last_ok: true,
        last_code: None,
        egress_hosts: vec!["example.com".to_string()],
    };
    let wire = serde_json::to_value(&stats).unwrap();
    assert_eq!(wire["p95_ms"], json!("1650"));
    assert_eq!(wire["calls_per_minute"], json!(4.5));
    let decoded: AdminToolStats = serde_json::from_value(wire).unwrap();
    assert_eq!(decoded, stats);
}

#[test]
fn admin_tool_stats_omits_absent_optional_metrics_and_accepts_legacy_wire() {
    let legacy = json!({
        "tool": "pi_github",
        "calls": "4",
        "errors": "0",
        "p50_ms": "140",
        "last_at_ms": "1700000000100",
        "last_ok": true,
        "last_code": null,
        "egress_hosts": ["api.github.com"]
    });
    let parsed: AdminToolStats = serde_json::from_value(legacy).unwrap();
    assert_eq!(parsed.p95_ms, None);
    assert_eq!(parsed.calls_per_minute, None);

    let wire = serde_json::to_value(&parsed).unwrap();
    assert!(wire.get("p95_ms").is_none());
    assert!(wire.get("calls_per_minute").is_none());

    let snapshot = AdminToolReceiptsSnapshot {
        protocol_version: 1,
        observed_at_ms: 1_700_000_000_200u64.into(),
        spool_present: true,
        lines_seen: 4u64.into(),
        lines_rejected: 0u64.into(),
        last_read_ms: Some(1_700_000_000_150u64.into()),
        recent: Vec::new(),
        tools: vec![parsed],
        fetches: Default::default(),
        reading: None,
    };
    let encoded = serde_json::to_string(&snapshot).unwrap();
    let decoded: AdminToolReceiptsSnapshot = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, snapshot);
}
