//! Moved out of lib.rs's test module; a pure move, `super::*` still reaches the crate root.

use super::*;
use serde_json::json;

#[test]
fn footprint_report_frame_is_typed_and_appended() {
    let full = ClientControl::FootprintReport {
        main_mb_tenths: 1205,
        webkit_mb_tenths: Some(612),
        helpers_mb_tenths: Some(40),
        total_mb_tenths: 1857,
        max_mb_tenths: Some(1990),
        processes: Some(5),
        gpu: None,
        gpu_reason: None,
    };
    let wire = serde_json::to_value(&full).unwrap();
    assert_eq!(
        wire,
        json!({"type": "footprint_report", "main_mb_tenths": 1205,
            "webkit_mb_tenths": 612, "helpers_mb_tenths": 40,
            "total_mb_tenths": 1857, "max_mb_tenths": 1990, "processes": 5})
    );
    assert_eq!(serde_json::from_value::<ClientControl>(wire).unwrap(), full);
    let bare = json!({"type": "footprint_report", "main_mb_tenths": 900, "total_mb_tenths": 900});
    let parsed: ClientControl = serde_json::from_value(bare.clone()).unwrap();
    assert_eq!(serde_json::to_value(&parsed).unwrap(), bare);
    for bad in [
        json!({"type": "footprint_report"}),
        json!({"type": "footprint_report", "main_mb_tenths": -1, "total_mb_tenths": 1}),
        json!({"type": "footprint_report", "main_mb_tenths": 1.5, "total_mb_tenths": 2}),
    ] {
        assert!(
            serde_json::from_value::<ClientControl>(bad.clone()).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn performance_glyph_footprint_is_optional_and_appended() {
    let old: AdminPerformanceSnapshot = serde_json::from_value(json!({
        "protocol_version": ADMIN_PROTOCOL_VERSION, "observation_generation": "1",
        "observed_at_ms": "0", "metrics": [], "accepted_turn_count": "0",
        "incomplete_turn_count": "0", "rejected_turn_count": "0", "brain_usage": null}))
    .unwrap();
    assert_eq!(old.glyph_footprint, None);
    assert!(serde_json::to_value(&old)
        .unwrap()
        .get("glyph_footprint")
        .is_none());
    let laptop = AdminPerformanceSnapshot {
        glyph_footprint: Some(AdminGlyphFootprintReport {
            session_id: Some("s-1".into()),
            main_mb_tenths: 1205,
            webkit_mb_tenths: Some(612),
            helpers_mb_tenths: None,
            total_mb_tenths: 1817,
            max_mb_tenths: None,
            processes: Some(4),
            reported_at_ms: 1_760_000_000_000_u64.into(),
            gpu: None,
            gpu_reason: None,
        }),
        ..old
    };
    let wire = serde_json::to_value(&laptop).unwrap();
    assert_eq!(wire["glyph_footprint"]["total_mb_tenths"], 1817);
    assert_eq!(
        wire["glyph_footprint"]["reported_at_ms"],
        json!("1760000000000")
    );
    assert_eq!(
        serde_json::from_value::<AdminPerformanceSnapshot>(wire).unwrap(),
        laptop
    );
}

#[test]
fn checkout_from_and_kinds_are_optional_and_appended() {
    let refused: AdminRepoPolicyRefused =
        serde_json::from_value(json!({"repo": "sample-tool", "reason": "differs_from_head"}))
            .unwrap();
    assert_eq!(refused.checkout, None);
    assert!(serde_json::to_value(&refused)
        .unwrap()
        .get("checkout")
        .is_none());
    let with = AdminRepoPolicyRefused {
        checkout: Some("ghq/sample-tool".into()),
        ..refused
    };
    assert_eq!(
        serde_json::to_value(&with).unwrap()["checkout"],
        "ghq/sample-tool"
    );

    let away: AdminAwayDoctor = serde_json::from_value(json!({
        "host": "hub1", "fallback": null, "token": "expired", "master": "no master",
        "ok": false, "checked_at": "2026-10-15T08:00:00Z", "stale": false}))
    .unwrap();
    assert_eq!(away.from, None);
    assert!(serde_json::to_value(&away).unwrap().get("from").is_none());

    let stage: AdminPipelineStage =
        serde_json::from_value(json!({"role": "build", "status": "running"})).unwrap();
    assert_eq!(stage.kinds, None);
    assert!(serde_json::to_value(&stage).unwrap().get("kinds").is_none());
    let ordered = AdminPipelineStage {
        kinds: Some(vec!["codex".into(), "claude".into()]),
        ..stage
    };
    assert_eq!(
        serde_json::to_value(&ordered).unwrap()["kinds"],
        json!(["codex", "claude"])
    );
}
