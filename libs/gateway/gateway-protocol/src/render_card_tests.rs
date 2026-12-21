//! [`render_card`] against the page's own vectors
//! (packages/vulpine-voice-ui-state/tests/frameCard.test.ts), so the native
//! overlay draws every kind with the words the page drew.

use serde_json::{json, Value};

use super::render_card;
use crate::{
    ChartMark, PanelBlock, RenderComponentKind, RenderData, FILE_CARD_NOTE, FILE_CHOICES_NOTE,
    VISUAL_CARD_NOTE,
};

fn kind(id: &str) -> RenderComponentKind {
    RenderComponentKind::parse(id).unwrap_or_else(|| panic!("{id} is a frame kind"))
}

/// A frame's card, its body read the way the wire reads it; `None` when the body is not a frame body at all.
fn card(id: &str, body: Value) -> Option<crate::CardSpec> {
    let data: RenderData = serde_json::from_value(body).ok()?;
    render_card(kind(id), &data)
}

#[test]
fn a_chart_frame_becomes_the_pages_one_block_card() {
    let bar = card(
        "bar.v1",
        json!({"title": "Steps", "unit": "steps", "series": [{"label": "steps", "values": [6100.0, 7400.0, 5200.0]}]}),
    )
    .expect("a bar chart is a card");
    assert_eq!(bar.title, "Steps");
    assert_eq!(bar.blocks.len(), 1);
    let PanelBlock::Chart(chart) = &bar.blocks[0] else {
        panic!("one chart block: {:?}", bar.blocks)
    };
    assert_eq!(chart.mark, ChartMark::Bar);
    assert_eq!(chart.unit.as_deref(), Some("steps"));
    assert_eq!(chart.series[0].values, vec![6100.0, 7400.0, 5200.0]);
    assert!(bar.summary.starts_with("Steps: "), "{}", bar.summary);
    assert!(bar.summary.chars().count() <= 160);
    assert_eq!(bar.note, None);
}

#[test]
fn a_line_draws_its_points_in_x_order_and_no_title_takes_the_kind_word() {
    let line = card(
        "line.v1",
        json!({"series": [{"label": "p95", "points": [{"x": 2.0, "y": 30.0}, {"x": 0.0, "y": 10.0}, {"x": 1.0, "y": 20.0}]}]}),
    )
    .expect("a line chart is a card");
    assert_eq!(line.title, "Line chart");
    let PanelBlock::Chart(chart) = &line.blocks[0] else {
        panic!("{:?}", line.blocks)
    };
    assert_eq!(chart.mark, ChartMark::Line);
    assert_eq!(chart.series[0].values, vec![10.0, 20.0, 30.0]);
    assert_eq!(chart.unit, None);
    let spark = card(
        "sparkline.v1",
        json!({"series": [{"label": "load", "values": [1.0, 3.0, 2.0]}]}),
    )
    .expect("a sparkline is a card");
    assert_eq!(spark.title, "Trend");
    assert!(matches!(&spark.blocks[0], PanelBlock::Chart(c) if c.mark == ChartMark::Line));
}

#[test]
fn a_chart_body_that_is_not_the_kinds_shape_is_none() {
    assert_eq!(card("bar.v1", json!({"series": []})), None);
    assert_eq!(
        card("bar.v1", json!({"series": [{"label": "x", "values": []}]})),
        None
    );
    assert_eq!(
        card(
            "line.v1",
            json!({"series": [{"label": "x", "values": [1.0], "points": [{"x": 0.0, "y": 1.0}]}]})
        ),
        None
    );
    // a table's body under a chart's kind
    assert_eq!(card("line.v1", json!({"columns": ["a"], "rows": []})), None);
}

#[test]
fn a_table_past_the_card_bounds_says_what_it_shows_in_the_note() {
    let small = card(
        "table.v1",
        json!({"columns": ["worktree", "state"], "rows": [["main", "clean"]]}),
    )
    .expect("a table is a card");
    assert_eq!(small.title, "Table");
    assert!(matches!(&small.blocks[0], PanelBlock::Table(t) if t.rows.len() == 1));
    assert_eq!(small.note, None);
    let rows: Vec<Vec<String>> = (0..30)
        .map(|i| {
            std::iter::once(format!("row {i}"))
                .chain(std::iter::repeat_n("x".to_string(), 7))
                .collect()
        })
        .collect();
    let big = card(
        "table.v1",
        json!({"columns": ["a", "b", "c", "d", "e", "f", "g", "h"], "rows": rows}),
    )
    .expect("a big table is a card");
    assert_eq!(
        big.note.as_deref(),
        Some("Showing the first 12 of 30 rows, 6 of 8 columns.")
    );
    assert_eq!(card("table.v1", json!({"columns": [], "rows": []})), None);
}

#[test]
fn a_heatmap_moves_its_title_to_the_header() {
    let heat = card(
        "heatmap.v1",
        json!({"title": "Updates", "x_labels": ["06", "09"], "y_labels": ["Mon"], "cells": [[0.0, 2.0]], "unit": "updates"}),
    )
    .expect("a heatmap is a card");
    assert_eq!(heat.title, "Updates");
    let PanelBlock::Heatmap(block) = &heat.blocks[0] else {
        panic!("{:?}", heat.blocks)
    };
    assert_eq!(block.title, None);
    assert_eq!(block.unit.as_deref(), Some("updates"));
    assert_eq!(
        card(
            "heatmap.v1",
            json!({"x_labels": ["06"], "y_labels": ["Mon", "Tue"], "cells": [[1.0]]})
        ),
        None
    );
}

#[test]
fn a_visual_a_file_and_a_chooser_are_drawn_as_their_cards() {
    let visual = card(
        "visual.v1",
        json!({"title": "Latency by region", "summary": "us-east is slowest at 182 ms.", "script": "return ui.text 'x'"}),
    )
    .expect("a visual is a card");
    assert_eq!(visual.title, "Latency by region");
    assert_eq!(visual.note.as_deref(), Some(VISUAL_CARD_NOTE));
    assert!(
        matches!(&visual.blocks[0], PanelBlock::Text(t) if t.text == "us-east is slowest at 182 ms.")
    );
    let sha = "a".repeat(64);
    let file = card(
        "file.v1",
        json!({"title": "floor-plan.pdf", "summary": "PDF, 2.1 MB, page 3", "name": "floor-plan.pdf",
               "mime": "application/pdf", "size": 2_200_000, "sha256": sha, "page": 3}),
    )
    .expect("a file is a card");
    assert_eq!(file.note.as_deref(), Some(FILE_CARD_NOTE));
    let choice = |name: &str| json!({"name": name, "folder": "Documents", "mime": "application/pdf", "size": 9, "sha256": "b".repeat(64)});
    let chooser = card(
        "file.v1",
        json!({"title": "Which file did you mean?", "summary": "2 files match; choose one", "name": "plan.pdf",
               "mime": "application/pdf", "size": 9, "sha256": "b".repeat(64),
               "choices": [choice("plan.pdf"), choice("plan old.pdf")]}),
    )
    .expect("a chooser is a card");
    assert_eq!(chooser.note.as_deref(), Some(FILE_CHOICES_NOTE));
    let PanelBlock::List(list) = &chooser.blocks[0] else {
        panic!("{:?}", chooser.blocks)
    };
    let labels: Vec<_> = list.rows.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(labels, ["plan.pdf", "plan old.pdf"]);
    assert!(list.rows.iter().all(|r| r.detail.is_none()));
}

#[test]
fn a_link_panel_has_only_an_inert_list_and_never_its_destinations() {
    let links = card(
        "links.v1",
        json!({"title": "Unread articles", "summary": "One unread article.",
               "items": [{"label": "A new bridge", "detail": "Example News", "url": "https://news.example.org/bridge"}]}),
    )
    .expect("a link panel is a card");
    let PanelBlock::List(list) = &links.blocks[0] else {
        panic!("{:?}", links.blocks)
    };
    assert_eq!(list.rows[0].label, "A new bridge");
    assert_eq!(list.rows[0].detail.as_deref(), Some("Example News"));
    assert!(!serde_json::to_string(&links).unwrap().contains("https:"));
}

#[test]
fn a_card_is_its_own_card_and_a_page_its_projection() {
    let forecast = json!({"title": "Week ahead", "summary": "Mild and dry until Thursday, then rain on Friday.",
        "blocks": [{"type": "forecast.v1", "unit": "°C", "days": [{"label": "Mon", "sky": "clear", "high": 18, "low": 7}]}]});
    let own = card("card.v1", forecast.clone()).expect("a card body is its card");
    assert_eq!(own, serde_json::from_value(forecast).unwrap());
    let page = card(
        "page.v1",
        json!({"name": "retro-weather", "title": "Retro weather", "summary": "The forecast, live.",
               "url": "https://weather.example.org/retro/"}),
    )
    .expect("a page is its card");
    assert_eq!(page.title, "Retro weather");
    assert_eq!(page.note.as_deref(), Some(crate::PAGE_CARD_NOTE));
}

#[test]
fn a_long_title_is_cut_to_the_card_bound_and_the_summary_to_160() {
    let long = card(
        "bar.v1",
        json!({"title": "x".repeat(200), "series": [{"label": "y".repeat(300), "values": [1.0]}]}),
    )
    .expect("a long chart is still a card");
    assert!(long.title.chars().count() <= 80);
    assert!(long.title.ends_with('…'));
    assert!(long.summary.chars().count() <= 160);
}
