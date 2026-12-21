use serde::Deserialize;
use vulpine_protocol::{render_limits, template_svg_ok};

#[derive(Deserialize)]
struct PanelSvgFixture {
    schema: String,
    cases: Vec<PanelSvgCase>,
}

#[derive(Deserialize)]
struct PanelSvgCase {
    name: String,
    svg: String,
    expected: bool,
}

#[test]
fn panel_svg_parity_fixture() {
    let path = format!(
        "{}/tests/fixtures/parity/panel_svg.v1.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    let fixture: PanelSvgFixture = serde_json::from_str(&raw).expect("parse panel_svg fixture");
    assert_eq!(fixture.schema, "vulpine.parity.panel-svg.v1");
    assert!(!fixture.cases.is_empty());

    for case in &fixture.cases {
        assert_eq!(
            template_svg_ok(&case.svg),
            case.expected,
            "panel_svg parity mismatch on case '{}' (svg={:?})",
            case.name,
            case.svg
        );
    }

    let oversized = format!("<svg>{}</svg>", "a".repeat(render_limits::TEMPLATE_SVG_MAX));
    assert!(!template_svg_ok(&oversized));
}
