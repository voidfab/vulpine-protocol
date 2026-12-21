//! (`card.v1`, docs/contracts/panel-card.v1.md): the goldens in
//! `benchmarks/fixtures/panel-card.v1/golden/` round-trip through `CardSpec`
//! and validate; each lands in `RenderData::Card` when its frame names
//! `card.v1` (and every other kind's body in its own variant: the guard on
//! the untagged order); each invalid card is refused with its closed reason
//! and the path the brain must fix; the frame's appended `turn_id` is
//! optional both ways.

use serde_json::{json, Value};
use vulpine_protocol::{
    card_number_count, card_shape_at, card_table, degrade_card, panel_block_text, render_limits,
    validate_card_at, validate_render, CardSpec, PanelBlock, PanelBlockKind, RenderComponentKind,
    RenderData, RenderRefusal, ServerEvent,
};

fn fixture_dir(set: &str) -> String {
    format!(
        "{}/tests/fixtures/panel-card.v1/{set}",
        env!("CARGO_MANIFEST_DIR")
    )
}

fn read_set(set: &str) -> Vec<(String, Value)> {
    let dir = fixture_dir(set);
    let mut out: Vec<(String, Value)> = std::fs::read_dir(&dir)
        .unwrap_or_else(|error| panic!("read {dir}: {error}"))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("json"))
        .map(|path| {
            let text = std::fs::read_to_string(&path).unwrap();
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            (name, serde_json::from_str(&text).expect("fixture parses"))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// JSON numbers as f64, so `18` and `18.0` compare equal (the contract's
/// numbers are f64; a counter or an index stays a whole number either way).
fn normalized(value: Value) -> Value {
    match value {
        Value::Number(number) => json!(number.as_f64().expect("a finite number")),
        Value::Array(items) => Value::Array(items.into_iter().map(normalized).collect()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| (key, normalized(value)))
                .collect(),
        ),
        other => other,
    }
}

fn card(name: &str) -> CardSpec {
    let (_, raw) = read_set("golden")
        .into_iter()
        .find(|(golden, _)| golden == name)
        .unwrap_or_else(|| panic!("golden {name}"));
    serde_json::from_value(raw).unwrap()
}

#[test]
fn panel_card_goldens_round_trip_and_validate() {
    let goldens = read_set("golden");
    assert_eq!(
        goldens.len(),
        15,
        "one per block kind, the forecast, four blocks"
    );
    let mut kinds_seen = std::collections::BTreeSet::new();
    for (name, raw) in goldens {
        let card: CardSpec = serde_json::from_value(raw.clone())
            .unwrap_or_else(|error| panic!("{name} deserializes: {error}"));
        let back = serde_json::to_value(&card).unwrap();
        assert_eq!(normalized(back), normalized(raw), "{name} round-trips");
        assert_eq!(validate_card_at(&card), Ok(()), "{name} validates");
        assert!(card_number_count(&card) <= render_limits::CARD_NUMBERS_MAX);
        for block in &card.blocks {
            kinds_seen.insert(block.kind());
        }
    }
    assert_eq!(
        kinds_seen.into_iter().collect::<Vec<_>>(),
        PanelBlockKind::ALL.to_vec(),
        "every block kind has a golden"
    );
}

/// The untagged-order guard (spec §5.3): a body lands in the variant its
/// kind names, for every kind, so `Card` (last, the only body with
/// `blocks`) never swallows another body and no other body swallows a card.
#[test]
fn panel_card_every_kind_lands_in_its_own_render_data_variant() {
    let others = [
        (
            "bar.v1",
            json!({"title": "Turns", "series": [{"label": "turns", "values": [3.0, 5.0]}]}),
        ),
        (
            "sparkline.v1",
            json!({"series": [{"label": "rtt", "values": [1.0, 2.0, 1.5]}]}),
        ),
        (
            "line.v1",
            json!({"series": [{"label": "rtt", "points": [{"x": 0.0, "y": 1.0}]}], "unit": "ms"}),
        ),
        (
            "table.v1",
            json!({"columns": ["kind", "count"], "rows": [["brain", "4"]]}),
        ),
        (
            "heatmap.v1",
            json!({"x_labels": ["06", "09"], "y_labels": ["Mon"], "cells": [[1.0, 2.0]]}),
        ),
    ];
    let mut frames: Vec<(String, Value)> = others
        .into_iter()
        .map(|(kind, body)| (kind.to_string(), body))
        .collect();
    for (_, raw) in read_set("golden") {
        frames.push(("card.v1".to_string(), raw));
    }
    for (kind_id, body) in frames {
        let wire = json!({"type": "render", "render_id": "render-1", "kind": kind_id,
            "data": body, "status": "complete"});
        let event: ServerEvent = serde_json::from_value(wire).expect("frame parses");
        let ServerEvent::Render { kind, data, .. } = &event else {
            panic!("render");
        };
        let lands = match data {
            RenderData::Chart(_) => kind.is_chart(),
            RenderData::Table(_) => *kind == RenderComponentKind::Table,
            RenderData::Heatmap(_) => *kind == RenderComponentKind::Heatmap,
            RenderData::Card(_) => *kind == RenderComponentKind::Card,
            // no golden is a visual; one that landed here would be a misparse.
            RenderData::Visual(_) => *kind == RenderComponentKind::Visual,
            // nor a file.
            RenderData::File(_) => *kind == RenderComponentKind::File,
            // nor a page.
            RenderData::Page(_) => *kind == RenderComponentKind::Page,
            RenderData::Links(_) => *kind == RenderComponentKind::Links,
        };
        assert!(lands, "{kind_id} landed in {data:?}");
        assert_eq!(
            validate_render("render-1", *kind, data, None),
            Ok(()),
            "{kind_id}"
        );
    }
}

#[test]
fn panel_card_invalid_cards_refuse_with_reason_and_path() {
    let invalid = read_set("invalid");
    assert!(invalid.len() >= 12, "one file per refusal and path");
    for (name, doc) in invalid {
        let want_reason: RenderRefusal =
            serde_json::from_value(doc["refusal"].clone()).expect("a closed refusal word");
        let want_at = doc["at"].as_str().expect("a path").to_string();
        let body = doc["card"].clone();
        let got = match serde_json::from_value::<CardSpec>(body.clone()) {
            Ok(card) => validate_card_at(&card).expect_err(&name),
            Err(_) => (RenderRefusal::ShapeMismatch, card_shape_at(&body)),
        };
        assert_eq!(got, (want_reason, want_at), "{name}");
        // The envelope check refuses the same body for `card.v1` too.
        if let Ok(card) = serde_json::from_value::<CardSpec>(body) {
            assert_eq!(
                validate_render(
                    "render-1",
                    RenderComponentKind::Card,
                    &RenderData::Card(card),
                    None
                ),
                Err(want_reason),
                "{name}"
            );
        }
    }
}

/// serde's internally tagged enum keeps each block's
/// `deny_unknown_fields`: the tag is consumed, any other stray key refuses.
#[test]
fn panel_card_block_refuses_an_unknown_field_and_an_unknown_type() {
    let ok: PanelBlock = serde_json::from_value(json!({"type": "text.v1", "text": "plain words"}))
        .expect("a text block");
    assert_eq!(ok.kind(), PanelBlockKind::Text);
    for refused in [
        json!({"type": "text.v1", "text": "plain words", "color": "red"}),
        json!({"type": "text.v1", "html": "<b>x</b>"}),
        json!({"type": "text", "text": "a bare type is the tool's to stamp"}),
        json!({"type": "pie.v1", "text": "never a kind"}),
        json!({"text": "no type"}),
        json!({"type": "table.v1", "columns": ["a"], "rows": [], "title": "tables have none"}),
    ] {
        assert!(
            serde_json::from_value::<PanelBlock>(refused.clone()).is_err(),
            "{refused}"
        );
    }
    let wire = serde_json::to_value(&ok).unwrap();
    assert_eq!(wire, json!({"type": "text.v1", "text": "plain words"}));
}

#[test]
fn panel_card_render_turn_id_is_optional_both_ways() {
    let body = serde_json::to_value(card("status")).unwrap();
    let with_turn = json!({"type": "render", "render_id": "render-7", "kind": "card.v1",
        "status": "complete", "ttl_ms": 300000,
        "turn_id": "00000000-0000-4000-8000-0000000000a1", "data": body});
    let event: ServerEvent = serde_json::from_value(with_turn.clone()).unwrap();
    let ServerEvent::Render { turn_id, kind, .. } = &event else {
        panic!("render");
    };
    assert_eq!(
        turn_id.as_deref(),
        Some("00000000-0000-4000-8000-0000000000a1")
    );
    assert_eq!(*kind, RenderComponentKind::Card);
    assert_eq!(
        normalized(serde_json::to_value(&event).unwrap()),
        normalized(with_turn)
    );

    // An older gateway's frame carries no turn: it parses, and a frame
    // without one never serializes the key.
    let older = json!({"type": "render", "render_id": "render-1", "kind": "bar.v1",
        "data": {"series": [{"label": "a", "values": [1.0]}]}, "status": "complete"});
    let event: ServerEvent = serde_json::from_value(older.clone()).unwrap();
    let ServerEvent::Render { turn_id, .. } = &event else {
        panic!("render");
    };
    assert_eq!(*turn_id, None);
    let back = serde_json::to_value(&event).unwrap();
    assert!(back.get("turn_id").is_none());
    assert_eq!(back, older);
}

#[test]
fn panel_card_registries_are_closed_and_versioned() {
    let frames: Vec<&str> = RenderComponentKind::ALL
        .iter()
        .map(|kind| kind.as_str())
        .collect();
    assert_eq!(
        frames,
        [
            "bar.v1",
            "sparkline.v1",
            "table.v1",
            "line.v1",
            "heatmap.v1",
            "card.v1",
            // (docs/contracts/visual.v1.md)
            "visual.v1",
            // (docs/contracts/file.v1.md)
            "file.v1",
            // (docs/contracts/page.v1.md)
            "page.v1",
            // (docs/contracts/links.v1.md)
            "links.v1"
        ]
    );
    let blocks: Vec<&str> = PanelBlockKind::ALL
        .iter()
        .map(|kind| kind.as_str())
        .collect();
    assert_eq!(
        blocks,
        [
            "text.v1",
            "stats.v1",
            "list.v1",
            "chart.v1",
            "table.v1",
            "heatmap.v1",
            "timeline.v1",
            "progress.v1",
            "status.v1",
            "compare.v1",
            "breakdown.v1",
            "forecast.v1",
            "template.v1"
        ]
    );
    for kind in PanelBlockKind::ALL {
        assert_eq!(PanelBlockKind::parse(kind.as_str()), Some(kind));
        assert_eq!(serde_json::to_value(kind).unwrap(), json!(kind.as_str()));
    }
    assert_eq!(
        RenderComponentKind::parse("card.v1"),
        Some(RenderComponentKind::Card)
    );
    for unknown in ["stats", "pie.v1", "card.v2", ""] {
        assert_eq!(PanelBlockKind::parse(unknown), None, "{unknown}");
    }
    assert_eq!(
        RenderComponentKind::parse("stats.v1"),
        None,
        "a block is not a frame kind"
    );
}

fn chart_card(series: usize, values: usize, mark: &str) -> CardSpec {
    let series: Vec<Value> = (0..series)
        .map(|s| json!({"label": format!("s{s}"), "values": vec![1.5; values]}))
        .collect();
    serde_json::from_value(json!({"title": "Load", "summary": "Load is steady.",
        "headline": {"value": 2},
        "blocks": [{"type": "chart.v1", "mark": mark, "series": series}]}))
    .unwrap()
}

#[test]
fn panel_card_bounds_name_where_they_bite() {
    assert_eq!(validate_card_at(&chart_card(6, 119, "line")), Ok(()));
    // 6 x 120 values and the headline: 721 numbers, over the card budget.
    assert_eq!(
        validate_card_at(&chart_card(6, 120, "line")),
        Err((RenderRefusal::OverLimit, "blocks".to_string()))
    );
    assert_eq!(
        validate_card_at(&chart_card(1, 121, "bar")),
        Err((
            RenderRefusal::OverLimit,
            "blocks.0.series.0.values".to_string()
        ))
    );
    assert_eq!(
        validate_card_at(&chart_card(7, 2, "bar")),
        Err((RenderRefusal::OverLimit, "blocks.0.series".to_string()))
    );
    let mut nan = chart_card(1, 4, "line");
    let PanelBlock::Chart(chart) = &mut nan.blocks[0] else {
        panic!("chart");
    };
    chart.series[0].values[3] = f64::NAN;
    assert_eq!(
        validate_card_at(&nan),
        Err((
            RenderRefusal::NotFinite,
            "blocks.0.series.0.values.3".to_string()
        ))
    );
    let mut ragged = chart_card(2, 4, "line");
    let PanelBlock::Chart(chart) = &mut ragged.blocks[0] else {
        panic!("chart");
    };
    chart.series[1].values.pop();
    assert_eq!(
        validate_card_at(&ragged),
        Err((
            RenderRefusal::ShapeMismatch,
            "blocks.0.series.1.values".to_string()
        ))
    );
}

#[test]
fn panel_card_degrades_blocks_and_projects_a_table() {
    let mut four = card("four-blocks");
    let before = four.clone();
    let degraded = degrade_card(&mut four, &[PanelBlockKind::Stats]);
    assert_eq!(
        degraded, 2,
        "the bar and the list; stats is declared, text stays"
    );
    let kinds: Vec<PanelBlockKind> = four.blocks.iter().map(PanelBlock::kind).collect();
    assert_eq!(
        kinds,
        [
            PanelBlockKind::Stats,
            PanelBlockKind::Text,
            PanelBlockKind::Text,
            PanelBlockKind::Text
        ]
    );
    let PanelBlock::Text(list_text) = &four.blocks[2] else {
        panic!("text");
    };
    assert_eq!(list_text.text, panel_block_text(&before.blocks[2]));
    assert_eq!(
        list_text.text,
        "Water the plants, Return the library book, Order filters, and 4 more"
    );
    assert_eq!(validate_card_at(&four), Ok(()));

    let table = card_table(&before);
    assert_eq!(table.columns, ["item", "value"]);
    assert_eq!(table.rows[0], ["memory in use", "61 % (-4 %)"]);
    assert_eq!(table.rows[1], ["memory", "61 %"]);
    assert!(table
        .rows
        .iter()
        .any(|row| row[0] == "steps" && row[1] == "4300 steps"));
    let data = RenderData::Table(table);
    assert_eq!(
        validate_render("render-1", RenderComponentKind::Table, &data, None),
        Ok(())
    );
    let forecast = card_table(&card("forecast"));
    assert_eq!(forecast.rows[1], ["Mon", "18 / 7 °C, clear"]);
}
