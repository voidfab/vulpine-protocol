use super::*;

fn goldens() -> Vec<(String, CardSpec)> {
    let dir = format!(
        "{}/tests/fixtures/panel-card.v1/golden",
        env!("CARGO_MANIFEST_DIR")
    );
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let card: CardSpec = serde_json::from_str(&text)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        out.push((path.display().to_string(), card));
    }
    assert!(out.len() >= 13, "one golden per block kind and more");
    out
}

#[test]
fn panel_card_projections_stay_bounded_and_hex_free() {
    for (name, card) in goldens() {
        assert!(spoken_hex_token(&card.summary).is_none(), "{name}");
        for block in &card.blocks {
            let text = panel_block_text(block);
            assert!(
                !text.is_empty() && text.chars().count() <= lim::BLOCK_TEXT_MAX,
                "{name}: {text}"
            );
            assert!(
                render_text_ok(&text, lim::TEXT_BLOCK_MAX, true),
                "{name}: {text}"
            );
            assert_eq!(spoken_hex_token(&text), None, "{name}: {text}");
        }
        let table = card_table(&card);
        assert!(
            table.rows.len() <= lim::CARD_TABLE_PROJECTION_ROWS,
            "{name}"
        );
        assert!(!table.rows.is_empty(), "{name}");
        let data = crate::RenderData::Table(table.clone());
        assert_eq!(
            crate::validate_render("render-1", crate::RenderComponentKind::Table, &data, None),
            Ok(()),
            "{name}"
        );
        for cell in table.rows.iter().flatten() {
            assert_eq!(spoken_hex_token(cell), None, "{name}: {cell}");
        }
        let mut degraded = card.clone();
        let count = degrade_card(&mut degraded, &[]);
        let not_text = card
            .blocks
            .iter()
            .filter(|block| block.kind() != PanelBlockKind::Text)
            .count();
        assert_eq!(count, not_text, "{name}");
        assert_eq!(
            validate_card_at(&degraded),
            Ok(()),
            "{name}: the degraded card still validates"
        );
    }
}

#[test]
fn panel_card_projection_words_match_the_contract() {
    let stats = PanelBlock::Stats(StatsBlock {
        tiles: vec![
            StatTile {
                label: "memory".into(),
                value: PanelValue::Number(61.0),
                unit: Some("%".into()),
                delta: None,
                delta_unit: None,
                better: None,
                of: Some(100.0),
                caption: None,
                state: Some(PanelState::Ok),
            },
            StatTile {
                label: "disk free".into(),
                value: PanelValue::Number(212.0),
                unit: Some("GB".into()),
                delta: Some(-14.0),
                delta_unit: None,
                better: Some(Better::Up),
                of: None,
                caption: None,
                state: None,
            },
            StatTile {
                label: "uptime".into(),
                value: PanelValue::Text("6d 4h".into()),
                unit: None,
                delta: None,
                delta_unit: None,
                better: None,
                of: None,
                caption: None,
                state: None,
            },
        ],
    });
    assert_eq!(
        panel_block_text(&stats),
        "memory 61 %, disk free 212 GB, uptime 6d 4h"
    );
    let progress = PanelBlock::Progress(ProgressBlock {
        steps: vec![
            ProgressStep {
                label: "build".into(),
                state: PanelState::Done,
                detail: Some("4 min".into()),
            },
            ProgressStep {
                label: "review".into(),
                state: PanelState::Active,
                detail: None,
            },
            ProgressStep {
                label: "test".into(),
                state: PanelState::Pending,
                detail: None,
            },
        ],
        done: None,
        total: None,
    });
    assert_eq!(panel_block_text(&progress), "review active, 1 of 3 done");
    assert_eq!(format_panel_number(0.0031), "0.0031");
    assert_eq!(format_panel_number(6.8), "6.8");
    assert_eq!(format_panel_number(-14.0), "-14");
    assert_eq!(format_panel_number(1234.56), "1234.6");
    assert_eq!(with_unit("12", Some("$")), "$12");
    assert_eq!(cut("abcdef", 4), "abc…");
}

#[test]
fn panel_card_title_and_summary_refuse_a_hex_token() {
    let (_, mut card) = goldens().remove(0);
    card.summary = "The build at 4f9c2ab1 is done.".into();
    assert_eq!(
        validate_card_at(&card),
        Err((RenderRefusal::BadText, "summary".to_string()))
    );
    card.summary = "The build is done.".into();
    card.title = "Run 0b7e04".into();
    assert_eq!(
        validate_card_at(&card),
        Err((RenderRefusal::BadText, "title".to_string()))
    );
}

/// (2026-12-16): a list row's detail of 94 characters was refused
/// `bad_text`, so the brain read it as markup and gave up instead of
/// shortening the field. A text over its cap is `over_limit` at that field;
/// markup or a hex token stays `bad_text`.
#[test]
fn panel_card_text_over_its_cap_is_over_limit_not_bad_text() {
    let (_, mut card) = goldens().remove(0);
    let row = |detail: String| serde_json::json!({"label": "Gateway build", "detail": detail});
    let list = |detail: String| -> PanelBlock {
        serde_json::from_value(serde_json::json!({
            "type": "list.v1",
            "rows": [row("fine".into()), row(detail)],
        }))
        .unwrap()
    };
    card.blocks = vec![list("word ".repeat(19).trim_end().to_string())];
    assert_eq!(
        validate_card_at(&card),
        Err((
            RenderRefusal::OverLimit,
            "blocks.0.rows.1.detail".to_string()
        ))
    );
    card.blocks = vec![list("a <b>bold</b> detail".into())];
    assert_eq!(
        validate_card_at(&card),
        Err((RenderRefusal::BadText, "blocks.0.rows.1.detail".to_string()))
    );
    card.title = "t".repeat(lim::TITLE_MAX + 1);
    assert_eq!(
        validate_card_at(&card),
        Err((RenderRefusal::OverLimit, "title".to_string()))
    );
}
