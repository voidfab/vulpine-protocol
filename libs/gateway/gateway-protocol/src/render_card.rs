//! (slice of the native Glyph's last mile): every render frame as the card a frontend that draws
//! with the panel kit draws, ported from the page's `frameAsCard`
//! (packages/vulpine-voice-ui-state/src/panels/frameCard.ts) with its test vectors, so the native overlay draws each
//! kind with the page's words. A `card.v1` body is its own card; the five chart kinds become a one-block card (the chart
//! or the table in the well, its title in the header); a visual, a file, a page and a link panel become their inert
//! cards. A body that is not its kind's shape is `None`, and the frontend receipts it refused (`bad_body`).
//!
//! Pure data: no drawing types, no frontend types.

use crate::{
    panel_block_text, CardSpec, ChartBlock, ChartMark, ChartSeries, ChartSpec, FileSpec,
    HeatmapSpec, LinksSpec, ListBlock, ListRow, PageSpec, PanelBlock, PanelSeries,
    RenderComponentKind, RenderData, TableSpec, TextBlock, VisualSpec, FILE_CARD_NOTE,
    FILE_CHOICES_NOTE, PAGE_CARD_NOTE, VISUAL_CARD_NOTE,
};

/// The card bounds the frame is cut to (the drawers' own: six columns and twelve rows of a table).
const TABLE_COLUMNS: usize = 6;
const TABLE_ROWS: usize = 12;
const TITLE_MAX: usize = 80;
const SUMMARY_MAX: usize = 160;
const ROW_LABEL_MAX: usize = 60;
const ROW_DETAIL_MAX: usize = 80;
const LINK_ROWS: usize = 12;
const FILE_CHOICES: usize = 3;

/// The page's `clip`: `max` characters at most, a cut one ending in `…`.
fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}

/// The page's `text`: a trimmed word, none when blank.
fn text(value: &str) -> Option<&str> {
    let value = value.trim();
    (!value.is_empty()).then_some(value)
}

/// A chart frame's header when it names no title.
fn kind_title(kind: RenderComponentKind) -> &'static str {
    match kind {
        RenderComponentKind::Bar => "Bar chart",
        RenderComponentKind::Line => "Line chart",
        RenderComponentKind::Sparkline => "Trend",
        RenderComponentKind::Table => "Table",
        _ => "Heatmap",
    }
}

/// One block in a card: the frame's title (or its kind's word) on top, named by the title and the block's line.
fn one_block(
    kind: RenderComponentKind,
    title: Option<&str>,
    block: PanelBlock,
    note: Option<String>,
) -> CardSpec {
    let heading = clip(title.unwrap_or(kind_title(kind)), TITLE_MAX);
    let line = panel_block_text(&block);
    let summary = if line.is_empty() {
        heading.clone()
    } else {
        format!("{heading}: {line}")
    };
    CardSpec {
        title: heading,
        subtitle: None,
        summary: clip(&summary, SUMMARY_MAX),
        flag: None,
        headline: None,
        blocks: vec![block],
        note,
    }
}

/// A series' y values: its `values`, or its `points` in x order (the chart is drawn by position, not by x).
fn series_of(series: &ChartSeries) -> Option<PanelSeries> {
    let values = match (&series.values, &series.points) {
        (Some(values), None) if !values.is_empty() => values.clone(),
        (None, Some(points)) if !points.is_empty() => {
            if !points.iter().all(|p| p.x.is_finite() && p.y.is_finite()) {
                return None;
            }
            let mut points = points.clone();
            points.sort_by(|a, b| a.x.total_cmp(&b.x));
            points.iter().map(|p| p.y).collect()
        }
        _ => return None,
    };
    values.iter().all(|v| v.is_finite()).then(|| PanelSeries {
        label: series.label.clone(),
        values,
    })
}

fn chart_card(kind: RenderComponentKind, chart: &ChartSpec) -> Option<CardSpec> {
    if chart.series.is_empty() {
        return None;
    }
    let series = chart
        .series
        .iter()
        .map(series_of)
        .collect::<Option<Vec<_>>>()?;
    let block = ChartBlock {
        mark: if kind == RenderComponentKind::Bar {
            ChartMark::Bar
        } else {
            ChartMark::Line
        },
        x: None,
        series,
        unit: chart.unit.as_deref().and_then(text).map(str::to_string),
        stacked: None,
        threshold: None,
        band: None,
        highlight: None,
        forecast_from: None,
    };
    let title = chart.title.as_deref().and_then(text);
    Some(one_block(kind, title, PanelBlock::Chart(block), None))
}

fn table_card(table: &TableSpec) -> Option<CardSpec> {
    if table.columns.is_empty() {
        return None;
    }
    let (rows, columns) = (table.rows.len(), table.columns.len());
    let cut: Vec<String> = [
        (rows > TABLE_ROWS).then(|| format!("the first {TABLE_ROWS} of {rows} rows")),
        (columns > TABLE_COLUMNS).then(|| format!("{TABLE_COLUMNS} of {columns} columns")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let note = (!cut.is_empty()).then(|| format!("Showing {}.", cut.join(", ")));
    Some(one_block(
        RenderComponentKind::Table,
        None,
        PanelBlock::Table(table.clone()),
        note,
    ))
}

fn heatmap_card(heatmap: &HeatmapSpec) -> Option<CardSpec> {
    let (x, y) = (&heatmap.x_labels, &heatmap.y_labels);
    if x.is_empty() || y.is_empty() || heatmap.cells.len() != y.len() {
        return None;
    }
    if !heatmap
        .cells
        .iter()
        .all(|row| row.len() == x.len() && row.iter().all(|v| v.is_finite()))
    {
        return None;
    }
    // the title moves to the card's header (the block would draw it again)
    let block = HeatmapSpec {
        title: None,
        unit: heatmap.unit.as_deref().and_then(text).map(str::to_string),
        ..heatmap.clone()
    };
    let title = heatmap.title.as_deref().and_then(text);
    Some(one_block(
        RenderComponentKind::Heatmap,
        title,
        PanelBlock::Heatmap(block),
        None,
    ))
}

/// A card whose one block is its summary in words, with the note that says where it shows in full.
fn words_card(title: &str, summary: &str, note: &str) -> Option<CardSpec> {
    let (title, summary) = (text(title)?, text(summary)?);
    let summary = clip(summary, SUMMARY_MAX);
    Some(CardSpec {
        title: clip(title, TITLE_MAX),
        subtitle: None,
        summary: summary.clone(),
        flag: None,
        headline: None,
        blocks: vec![PanelBlock::Text(TextBlock { text: summary })],
        note: Some(note.to_string()),
    })
}

fn row(label: &str, detail: Option<&str>) -> ListRow {
    ListRow {
        label: clip(label, ROW_LABEL_MAX),
        detail: detail.map(|d| clip(d, ROW_DETAIL_MAX)),
        value: None,
        unit: None,
        delta: None,
        state: None,
        share: None,
    }
}

fn visual_card(visual: &VisualSpec) -> Option<CardSpec> {
    words_card(&visual.title, &visual.summary, VISUAL_CARD_NOTE)
}

/// A shown file's card; a find's chooser lists its choices (the choosing is the conversation window's).
fn file_card(file: &FileSpec) -> Option<CardSpec> {
    let mut card = words_card(&file.title, &file.summary, FILE_CARD_NOTE)?;
    let choices: Vec<ListRow> = file
        .choices
        .iter()
        .filter_map(|c| text(&c.name))
        .take(FILE_CHOICES)
        .map(|name| row(name, None))
        .collect();
    if !choices.is_empty() {
        card.blocks = vec![PanelBlock::List(ListBlock {
            rows: choices,
            more: None,
        })];
        card.note = Some(FILE_CHOICES_NOTE.to_string());
    }
    Some(card)
}

fn page_card(page: &PageSpec) -> Option<CardSpec> {
    words_card(&page.title, &page.summary, PAGE_CARD_NOTE)
}

/// The inert projection of a link panel: its labels and details, never a destination.
fn links_card(links: &LinksSpec) -> Option<CardSpec> {
    let (title, summary) = (text(&links.title)?, text(&links.summary)?);
    if links.items.is_empty() || links.items.iter().any(|i| text(&i.label).is_none()) {
        return None;
    }
    let rows: Vec<ListRow> = links
        .items
        .iter()
        .take(LINK_ROWS)
        .map(|i| row(&i.label, i.detail.as_deref()))
        .collect();
    let left = u32::try_from(links.items.len() - rows.len()).unwrap_or(u32::MAX);
    let more = left.saturating_add(links.more.unwrap_or(0));
    Some(CardSpec {
        title: clip(title, TITLE_MAX),
        subtitle: None,
        summary: clip(summary, SUMMARY_MAX),
        flag: None,
        headline: None,
        blocks: vec![PanelBlock::List(ListBlock {
            rows,
            more: (more > 0).then_some(more),
        })],
        note: None,
    })
}

/// A render frame's body as the card the kit draws, or `None` when the body is not its kind's shape (the frontend
/// receipts that `bad_body`). A `card.v1` body is checked only for its title, summary and blocks here; the frontend
/// checks the rest where it draws it.
pub fn render_card(kind: RenderComponentKind, data: &RenderData) -> Option<CardSpec> {
    use RenderComponentKind as K;
    match (kind, data) {
        (K::Card, RenderData::Card(card)) => (text(&card.title).is_some()
            && text(&card.summary).is_some()
            && !card.blocks.is_empty())
        .then(|| card.clone()),
        (K::Bar | K::Line | K::Sparkline, RenderData::Chart(chart)) => chart_card(kind, chart),
        (K::Table, RenderData::Table(table)) => table_card(table),
        (K::Heatmap, RenderData::Heatmap(heatmap)) => heatmap_card(heatmap),
        (K::Visual, RenderData::Visual(visual)) => visual_card(visual),
        (K::File, RenderData::File(file)) => file_card(file),
        (K::Page, RenderData::Page(page)) => page_card(page),
        (K::Links, RenderData::Links(links)) => links_card(links),
        _ => None,
    }
}

#[cfg(test)]
#[path = "render_card_tests.rs"]
mod tests;
