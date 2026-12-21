//! The render bodies' bounds (`heatmap.v1`, the charts, `table.v1`), checked by [`super::validate_render`]. Moved out
//! of lib.rs whole to keep it under its line ceiling; nothing in them changed.

use super::*;

/// `heatmap.v1`'s bounds: ≤ 48 columns, ≤ 24 rows, ≤ 600 cells, every
/// row as wide as `x_labels`, finite values.
pub(super) fn validate_heatmap(heatmap: &HeatmapSpec) -> Result<(), RenderRefusal> {
    use render_limits as lim;
    if heatmap
        .title
        .as_deref()
        .is_some_and(|title| !render_text_ok(title, lim::TITLE_MAX, true))
        || heatmap
            .unit
            .as_deref()
            .is_some_and(|unit| !render_text_ok(unit, lim::UNIT_MAX, true))
    {
        return Err(RenderRefusal::BadText);
    }
    if heatmap.x_labels.is_empty() || heatmap.y_labels.is_empty() {
        return Err(RenderRefusal::Empty);
    }
    let columns = heatmap.x_labels.len();
    let rows = heatmap.y_labels.len();
    if columns > lim::HEATMAP_COLUMNS_MAX
        || rows > lim::HEATMAP_ROWS_MAX
        || columns * rows > lim::HEATMAP_CELLS_MAX
        || heatmap.cells.len() != rows
        || heatmap.cells.iter().any(|row| row.len() != columns)
    {
        return Err(RenderRefusal::OverLimit);
    }
    if heatmap
        .x_labels
        .iter()
        .chain(&heatmap.y_labels)
        .any(|label| !render_text_ok(label, lim::LABEL_MAX, true))
    {
        return Err(RenderRefusal::BadText);
    }
    if heatmap
        .cells
        .iter()
        .flatten()
        .any(|value| !value.is_finite())
    {
        return Err(RenderRefusal::NotFinite);
    }
    Ok(())
}

pub(super) fn validate_chart(
    kind: RenderComponentKind,
    chart: &ChartSpec,
) -> Result<(), RenderRefusal> {
    use render_limits as lim;
    if chart
        .title
        .as_deref()
        .is_some_and(|title| !render_text_ok(title, lim::TITLE_MAX, true))
        || chart
            .unit
            .as_deref()
            .is_some_and(|unit| !render_text_ok(unit, lim::UNIT_MAX, true))
    {
        return Err(RenderRefusal::BadText);
    }
    if chart.series.is_empty() {
        return Err(RenderRefusal::Empty);
    }
    let (series_max, points_max) = match kind {
        RenderComponentKind::Bar => (lim::BAR_SERIES_MAX, lim::BAR_VALUES_MAX),
        RenderComponentKind::Sparkline => (lim::LINE_SERIES_MAX, lim::SPARKLINE_POINTS_MAX),
        _ => (lim::LINE_SERIES_MAX, lim::LINE_POINTS_MAX),
    };
    if chart.series.len() > series_max {
        return Err(RenderRefusal::OverLimit);
    }
    for series in &chart.series {
        if !render_text_ok(&series.label, lim::LABEL_MAX, true) {
            return Err(RenderRefusal::BadText);
        }
        let ys: Vec<f64> = match (&series.points, &series.values) {
            (Some(_), None) if kind == RenderComponentKind::Bar => {
                return Err(RenderRefusal::ShapeMismatch);
            }
            (Some(points), None) => {
                if points.iter().any(|p| !p.x.is_finite()) {
                    return Err(RenderRefusal::NotFinite);
                }
                points.iter().map(|p| p.y).collect()
            }
            (None, Some(values)) => values.clone(),
            _ => return Err(RenderRefusal::ShapeMismatch),
        };
        if ys.is_empty() {
            return Err(RenderRefusal::Empty);
        }
        if ys.len() > points_max {
            return Err(RenderRefusal::OverLimit);
        }
        if ys.iter().any(|y| !y.is_finite()) {
            return Err(RenderRefusal::NotFinite);
        }
    }
    Ok(())
}

pub(super) fn validate_table(table: &TableSpec) -> Result<(), RenderRefusal> {
    use render_limits as lim;
    if table.columns.is_empty() {
        return Err(RenderRefusal::Empty);
    }
    if table.columns.len() > lim::TABLE_COLUMNS_MAX || table.rows.len() > lim::TABLE_ROWS_MAX {
        return Err(RenderRefusal::OverLimit);
    }
    if table
        .columns
        .iter()
        .any(|column| !render_text_ok(column, lim::LABEL_MAX, true))
    {
        return Err(RenderRefusal::BadText);
    }
    for row in &table.rows {
        if row.len() != table.columns.len() {
            return Err(RenderRefusal::OverLimit);
        }
        if row
            .iter()
            .any(|cell| !render_text_ok(cell, lim::CELL_MAX, false))
        {
            return Err(RenderRefusal::BadText);
        }
    }
    Ok(())
}
