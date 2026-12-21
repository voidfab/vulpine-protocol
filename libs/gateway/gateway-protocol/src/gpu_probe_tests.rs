//! Moved out of lib.rs's test module; a pure move, `super::*` still reaches the crate root.

use super::*;
use serde_json::json;

#[test]
fn footprint_report_carries_the_gpu_probe_appended() {
    let wire = json!({"type": "footprint_report", "main_mb_tenths": 900, "total_mb_tenths": 900,
        "gpu": "fallback", "gpu_reason": "no_adapter"});
    let parsed: ClientControl = serde_json::from_value(wire.clone()).unwrap();
    assert!(matches!(
        &parsed,
        ClientControl::FootprintReport { gpu: Some(g), gpu_reason: Some(r), .. }
            if g == "fallback" && r == "no_adapter"
    ));
    assert_eq!(serde_json::to_value(&parsed).unwrap(), wire);
    let older = json!({"type": "footprint_report", "main_mb_tenths": 900, "total_mb_tenths": 900});
    assert!(matches!(
        serde_json::from_value::<ClientControl>(older).unwrap(),
        ClientControl::FootprintReport {
            gpu: None,
            gpu_reason: None,
            ..
        }
    ));
}

#[test]
fn admin_glyph_footprint_report_gpu_is_optional() {
    let old: AdminGlyphFootprintReport = serde_json::from_value(json!({
        "session_id": null, "main_mb_tenths": 1, "webkit_mb_tenths": null,
        "helpers_mb_tenths": null, "total_mb_tenths": 1, "max_mb_tenths": null,
        "processes": null, "reported_at_ms": "5"}))
    .unwrap();
    assert_eq!(
        (old.gpu.as_deref(), old.gpu_reason.as_deref()),
        (None, None)
    );
    let wire = serde_json::to_value(&old).unwrap();
    assert!(wire.get("gpu").is_none() && wire.get("gpu_reason").is_none());
    let runs = AdminGlyphFootprintReport {
        gpu: Some("webgpu".into()),
        ..old
    };
    assert_eq!(serde_json::to_value(&runs).unwrap()["gpu"], "webgpu");
}
