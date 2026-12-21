use std::collections::BTreeMap;

use serde_json::{json, Value};
use vulpine_protocol::{
    check_capture_manifest, image_dimensions, pack_host_ok, pack_requires_ok, pack_text_ok,
    page_url_ok, panel_data_text_ok, reach_invitation_ok, reach_label_ok, render_card,
    template_data_count, template_svg_ok, validate_decision_probe, validate_render,
    AdminDecisionProbe, AdminDecisionProbeGate, CaptureManifest, ChartPoint, ChartSeries,
    ChartSpec, DecisionAnswerValue, DecisionQuestion, DecisionQuestionType, FileChoice, FileSpec,
    PeerMessageBody, RenderComponentKind, RenderData, ADMIN_PROTOCOL_VERSION,
};

struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn usize_below(&mut self, bound: usize) -> usize {
        (self.next_u64() as usize) % bound
    }
}

#[test]
fn fv110_svg_xss_bypasses_are_rejected_and_inert_svgs_pass() {
    let valid_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 50"><g><use xlink:href="#g1"/></g></svg>"##;
    assert!(template_svg_ok(valid_svg));
    let valid_xml_svg = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{valid_svg}");
    assert!(template_svg_ok(&valid_xml_svg));

    let attacks = [
        r#"<svg/onload=alert(1)></svg>"#,
        r#"<svg id="x"onload=alert(1)></svg>"#,
        r#"<svg id='x'onerror=alert(1)></svg>"#,
        r#"<svg onload = "alert(1)"></svg>"#,
        r#"<svg><a href = "https://evil.invalid">x</a></svg>"#,
        r#"<svg><a xlink:href	=	'https://evil.invalid'>x</a></svg>"#,
        r#"<?xml version="1.0"?><html><body>not svg</body></html>"#,
        r#"<?xml version="1.0"<svg></svg>"#,
        r#"<svg><animate onbegin="alert(1)"/></svg>"#,
        r#"<svg><set attributeName="href" to="javascript:alert(1)"/></svg>"#,
        r#"<svg><use href="data:image/svg+xml,<svg/>"/></svg>"#,
        r#"<svg><object data="x"></object></svg>"#,
        r#"<svg><embed src="x"/></svg>"#,
        r#"<svg><feImage href="https://evil.invalid/a.png"/></svg>"#,
        r#"<!DOCTYPE svg [<!ENTITY x "y">]><svg></svg>"#,
        r#"<svg><style>@import url(https://evil.invalid/a.css);</style></svg>"#,
        r#"<svg style="background:url(http://evil.invalid/x)"></svg>"#,
        r#"<svg style="background:url(data:text/css,a)"></svg>"#,
        r#"<svg><a href="vbscript:msgbox(1)">x</a></svg>"#,
    ];
    for attack in attacks {
        assert!(!template_svg_ok(attack), "must reject SVG attack: {attack}");
    }

    let mut rng = SplitMix64::new(0xf110_5a60_0001);
    let delimiters = [" ", "\t", "\n", "/", "\"", "'"];
    let handlers = ["onload", "onerror", "onclick", "onfocus", "onmouseover"];
    for _ in 0..200 {
        let delim = delimiters[rng.usize_below(delimiters.len())];
        let handler = handlers[rng.usize_below(handlers.len())];
        let ws = " ".repeat(rng.usize_below(3));
        let candidate = format!("<svg id=\"a\"{delim}{handler}{ws}=\"x\"></svg>");
        assert!(!template_svg_ok(&candidate), "must reject {candidate}");
    }
}

#[test]
fn fv110_deep_template_data_count_never_overflows_stack() {
    let mut val = json!(42);
    for _ in 0..5_000 {
        val = Value::Array(vec![val]);
    }
    assert_eq!(template_data_count(&val), 5_001);
}

#[test]
fn fv110_capture_jpeg_fuzz_and_bundle_path_sanitization() {
    let mut rng = SplitMix64::new(0xf110_c4a7_0002);
    for _ in 0..500 {
        let len = rng.usize_below(64);
        let mut buf = vec![0xFF, 0xD8];
        for _ in 0..len {
            buf.push((rng.next_u64() & 0xFF) as u8);
        }
        let _ = image_dimensions(&buf);
    }
    // Truncated SOF0 with length < 8 followed by trailing bytes must never fabricate dimensions.
    let bad_sof = [
        0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x04, 0x08, 0x01, 0x00, 0x02, 0x00,
    ];
    assert_eq!(image_dimensions(&bad_sof), None);
    // SOS before SOF must stop scanning.
    let sos_first = [
        0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x02, 0xFF, 0xC0, 0x00, 0x11, 0x08, 0x01, 0x00, 0x02, 0x00,
    ];
    assert_eq!(image_dimensions(&sos_first), None);

    let bad_manifest: CaptureManifest = serde_json::from_value(json!({
        "version": 1,
        "id": "cap-20261023-195012-a1b2",
        "created_at_ms": 1_792_800_612_000_u64,
        "duration_ms": 0,
        "target": {
            "mode": "window",
            "app": "Zed",
            "window_title": "main.rs",
            "frame": {"x": 0.0, "y": 0.0, "width": 800.0, "height": 600.0, "scale": 2.0}
        },
        "keyframes": [{
            "index": 1,
            "t_ms": 0,
            "file": "frames/\u{202E}frame.png",
            "width": 800,
            "height": 600,
            "ocr_text": "ok"
        }],
        "marks": [],
        "transcript": []
    }))
    .unwrap();
    assert!(check_capture_manifest(&bad_manifest).is_err());
}

#[test]
fn fv110_decision_nan_and_probe_gate_invariants() {
    let mut probs = BTreeMap::new();
    probs.insert("yes".to_string(), f64::NAN);
    probs.insert("no".to_string(), 0.2);
    let choice = DecisionAnswerValue::Choice {
        choice: "yes".into(),
        probabilities: probs,
        confidence: None,
    };
    assert_eq!(choice.margin(), None);

    let q = DecisionQuestion {
        kind: DecisionQuestionType::Choice,
        instructions: Some(json!("pick")),
        criteria: Some(json!({"yes": "y", "no": "n"})),
    };
    let mut valid_probs = BTreeMap::new();
    valid_probs.insert("yes".into(), 0.7);
    valid_probs.insert("no".into(), 0.3);
    let good = DecisionAnswerValue::Choice {
        choice: "yes".into(),
        probabilities: valid_probs,
        confidence: None,
    };
    assert!(good.check_choice(&q, f64::NAN).is_err());
    assert!(good.check_choice(&q, -0.1).is_err());
    assert!(good.check_choice(&q, 0.02).is_ok());

    for bad_threshold in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.01, 1.01] {
        let gate =
            AdminDecisionProbeGate::judge(Some(0.95), Some("lock-1"), "lock-1", bad_threshold);
        assert_eq!(gate.verdict, "abstain");
        assert_eq!(gate.reason.as_deref(), Some("invalid_threshold"));
    }

    let probe = AdminDecisionProbe {
        protocol_version: ADMIN_PROTOCOL_VERSION,
        observed_at_ms: 100_u64.into(),
        source: "live".into(),
        outcome: "decided".into(),
        reason: Some("bad\u{202E}reason".into()),
        entry: None,
        model: None,
        revision: None,
        elapsed_ms: Some(12),
        answers: vec![],
        gate: AdminDecisionProbeGate::judge(Some(0.9), Some("lock-1"), "lock-1", 0.5),
    };
    assert!(validate_decision_probe(&probe).is_err());
}

#[test]
fn fv110_file_page_reach_pack_chart_and_peer_voice_bounds() {
    let sha = "a".repeat(64);
    let bad_file = FileSpec {
        title: "Report".into(),
        summary: "Quarterly summary".into(),
        name: "dir\\report.pdf".into(),
        mime: "application/pdf".into(),
        size: 128,
        sha256: sha.clone(),
        page: Some(1),
        choices: vec![],
    };
    assert!(validate_render(
        "r1",
        RenderComponentKind::File,
        &RenderData::File(bad_file),
        None
    )
    .is_err());

    let bad_choice_file = FileSpec {
        title: "Choose".into(),
        summary: "Pick a report".into(),
        name: "report.pdf".into(),
        mime: "application/pdf".into(),
        size: 128,
        sha256: sha.clone(),
        page: None,
        choices: vec![FileChoice {
            name: "a.pdf".into(),
            folder: "/etc/passwd".into(),
            mime: "application/pdf".into(),
            size: 10,
            sha256: sha,
        }],
    };
    assert!(validate_render(
        "r2",
        RenderComponentKind::File,
        &RenderData::File(bad_choice_file),
        None
    )
    .is_err());

    for bad_url in [
        "https://example.org:0/",
        "https://example.org:notaport/",
        "https://example.org:70000/",
        "https://example.org:443:8443/",
        "https://example..org/",
        "https://example.org./",
    ] {
        assert!(!page_url_ok(bad_url), "must reject {bad_url}");
    }
    assert!(page_url_ok("https://example.org:8443/path?a=1#b"));

    assert!(!reach_label_ok("."));
    assert!(!reach_label_ok(".."));
    assert!(!reach_label_ok("a..b"));
    assert!(reach_label_ok("box-c.local"));

    let tok = "0".repeat(64);
    let id = "a".repeat(32);
    assert!(!reach_invitation_ok(&format!(
        "vulpine-reach:1:{tok}:{id}:https://"
    )));
    assert!(!reach_invitation_ok(&format!(
        "vulpine-reach:1:{tok}:{id}:https:///foo"
    )));
    assert!(!reach_invitation_ok(&format!(
        "vulpine-reach:1:{tok}:{id}:https://relay.example:0"
    )));
    assert!(reach_invitation_ok(&format!(
        "vulpine-reach:1:{tok}:{id}:https://relay.example:443"
    )));

    assert!(!pack_host_ok("."));
    assert!(!pack_host_ok(".."));
    assert!(!pack_host_ok("a..b"));
    assert!(!pack_host_ok("-bad"));
    assert!(pack_host_ok("::1"));
    assert!(pack_host_ok("api.example.org"));
    assert!(!pack_requires_ok("host:../etc"));
    assert!(!pack_text_ok("safe\u{202E}text", 64));
    assert!(!panel_data_text_ok("safe\u{202E}text"));

    let bad_chart = RenderData::Chart(ChartSpec {
        title: Some("Latency".into()),
        unit: None,
        series: vec![ChartSeries {
            label: "s1".into(),
            values: None,
            points: Some(vec![
                ChartPoint {
                    x: f64::NAN,
                    y: 1.0,
                },
                ChartPoint { x: 2.0, y: 2.0 },
            ]),
        }],
    });
    assert!(render_card(RenderComponentKind::Line, &bad_chart).is_none());

    let huge_voice = PeerMessageBody::VoiceNote {
        audio_b64: "A".repeat(4_000_000),
        sample_rate_hz: 16_000,
        duration_ms: 1_000,
    };
    assert!(!huge_voice.valid());
}
