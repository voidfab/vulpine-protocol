//! (`template.v1`): the template block's own shape. The
//! data's fields belong to the template (the gateway checks them against its
//! schema); this crate checks the name, the line, that the data is an object,
//! and that a compiled SVG is one bounded, inert drawing.

use serde_json::{json, Value};
use vulpine_protocol::{
    card_number_count, card_table, degrade_card, panel_block_text, render_limits, template_name_ok,
    template_svg_ok, validate_card_at, CardSpec, PanelBlock, PanelBlockKind, RenderRefusal,
    TemplateSvg,
};

fn fixture(name: &str) -> Value {
    let path = format!(
        "{}/tests/fixtures/panel-card.v1/templates/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

fn card(name: &str) -> CardSpec {
    serde_json::from_value(fixture(name)).unwrap()
}

const SVG: &str = r##"<svg class="typst-doc" viewBox="0 0 360 120" width="360pt" height="120pt" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><g><use xlink:href="#g1" x="0" y="0"/></g></svg>"##;

fn compiled(svg: &str) -> TemplateSvg {
    TemplateSvg {
        dark: svg.to_string(),
        light: svg.to_string(),
        width: 360,
        height: 120,
    }
}

fn with_svg(mut card: CardSpec, svg: TemplateSvg) -> CardSpec {
    if let PanelBlock::Template(block) = &mut card.blocks[0] {
        block.svg = Some(svg);
    }
    card
}

#[test]
fn template_cards_from_the_tool_fixtures_validate_and_degrade_to_their_line() {
    for name in ["forecast", "fleet-status"] {
        let card = card(name);
        assert_eq!(validate_card_at(&card), Ok(()), "{name}");
        let PanelBlock::Template(block) = &card.blocks[0] else {
            panic!("{name}: a template block");
        };
        assert_eq!(block.template, name);
        assert_eq!(card.blocks[0].kind(), PanelBlockKind::Template);
        assert_eq!(panel_block_text(&card.blocks[0]), block.text);
        assert!(card_number_count(&card) <= render_limits::CARD_NUMBERS_MAX);
        let mut degraded = card.clone();
        assert_eq!(degrade_card(&mut degraded, &[]), 1, "{name}");
        assert_eq!(
            serde_json::to_value(&degraded.blocks[0]).unwrap(),
            json!({"type": "text.v1", "text": block.text}),
            "{name}: a client that declared no template gets the line"
        );
        assert_eq!(
            degrade_card(&mut card.clone(), &[PanelBlockKind::Template]),
            0
        );
        assert!(card_table(&card)
            .rows
            .iter()
            .any(|row| row[0] == "panel" && row[1] == block.text));
    }
}

#[test]
fn template_block_names_where_it_goes_wrong() {
    let base = card("forecast");
    let mut bad = base.clone();
    let PanelBlock::Template(block) = &mut bad.blocks[0] else {
        unreachable!()
    };
    block.text = "Template run 4f9c2ab1 is ready.".into();
    assert_eq!(
        validate_card_at(&bad),
        Err((RenderRefusal::BadText, "blocks.0.text".to_string()))
    );
    for name in [
        "",
        "Forecast",
        "fore cast",
        "../forecast",
        "9days",
        &"a".repeat(41),
    ] {
        assert!(!template_name_ok(name), "{name:?}");
    }
    assert!(template_name_ok("fleet-status"));
    let mut extra = fixture("forecast");
    extra["blocks"][0]["color"] = json!("red");
    assert!(serde_json::from_value::<CardSpec>(extra).is_err());
}

#[test]
fn a_compiled_svg_is_one_bounded_inert_drawing() {
    let base = card("fleet-status");
    assert_eq!(
        validate_card_at(&with_svg(base.clone(), compiled(SVG))),
        Ok(())
    );
    assert!(template_svg_ok(SVG));
    let scripted = SVG.replace("<g>", "<g><script>alert(1)</script>");
    let handler = SVG.replace("<g>", r#"<g onload="go()">"#);
    let outside = SVG.replace(
        "xlink:href=\"#g1\"",
        "xlink:href=\"https://example.invalid/x.svg#g1\"",
    );
    let foreign = SVG.replace("<g>", "<g><foreignObject></foreignObject>");
    for (name, svg) in [
        ("script", scripted),
        ("handler", handler),
        ("outside link", outside),
        ("foreign object", foreign),
        ("not svg", "<html></html>".to_string()),
    ] {
        assert!(!template_svg_ok(&svg), "{name}");
        assert_eq!(
            validate_card_at(&with_svg(base.clone(), compiled(&svg))),
            Err((
                RenderRefusal::ShapeMismatch,
                "blocks.0.svg.dark".to_string()
            )),
            "{name}"
        );
    }
    let mut huge = compiled(SVG);
    huge.light = format!("{SVG}{}", " ".repeat(render_limits::TEMPLATE_SVG_MAX));
    assert_eq!(
        validate_card_at(&with_svg(base.clone(), huge)),
        Err((RenderRefusal::OverLimit, "blocks.0.svg.light".to_string()))
    );
    let mut flat = compiled(SVG);
    flat.height = 0;
    assert_eq!(
        validate_card_at(&with_svg(base, flat)),
        Err((RenderRefusal::OverLimit, "blocks.0.svg.height".to_string()))
    );
}
