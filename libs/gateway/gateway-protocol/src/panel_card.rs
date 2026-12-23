//! `card.v1`, the panel contract (`docs/contracts/panel-card.v1.md`).
//!
//! One constrained composite with fixed slots: a header (`title`, `subtitle`,
//! a status `flag`), an optional `headline` number, one to four typed
//! `blocks` drawn in order, and a footer `note`. The brain or a tool fills it
//! with words and numbers in closed shapes; the gateway checks it here before
//! relay (`validate_card_at` names the refusal and WHERE, so the brain can
//! repair its body); each frontend draws it with its own renderer. A frontend
//! that cannot draw a block gets the block's one-line text
//! (`panel_block_text`, through `degrade_card`); one that cannot draw cards
//! gets a two-column table (`card_table`). No markup, no colors, no layout,
//! no URLs. `summary` is the line the reply speaks whether or not a panel
//! draws anything.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::{
    render_limits as lim, render_text_ok, spoken_hex_token, HeatmapSpec, RenderRefusal, TableSpec,
};

// ------------------------------------------------------------------ the shared value types

/// A block kind, by versioned id: the card's own closed registry. A new
/// block (or a new version of one) is a new variant; a version is never
/// changed in place. `table.v1` and `heatmap.v1` reuse the frame kinds'
/// bodies, so a frontend that declared those frame kinds draws those blocks.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub enum PanelBlockKind {
    /// A short paragraph; the degrade target every card client must draw.
    #[serde(rename = "text.v1")]
    Text,
    /// One to six tiles: a label over a value (a meter when `of` is set).
    #[serde(rename = "stats.v1")]
    Stats,
    /// Ranked rows: a label, a detail, a value, a state dot, a share bar.
    #[serde(rename = "list.v1")]
    List,
    /// Bars, a line, an area or steps over shared positions.
    #[serde(rename = "chart.v1")]
    Chart,
    /// `TableSpec`, bounded tighter inside a card.
    #[serde(rename = "table.v1")]
    Table,
    /// `HeatmapSpec`, within the card's number budget.
    #[serde(rename = "heatmap.v1")]
    Heatmap,
    /// Times and labels in order, with an optional NOW line.
    #[serde(rename = "timeline.v1")]
    Timeline,
    /// Steps, each with a state ("3 of 12").
    #[serde(rename = "progress.v1")]
    Progress,
    /// A grid of items, each with a state.
    #[serde(rename = "status.v1")]
    Status,
    /// Two columns of numbers side by side (this week against last).
    #[serde(rename = "compare.v1")]
    Compare,
    /// Parts of a whole (a proportion bar or a donut; the theme picks).
    #[serde(rename = "breakdown.v1")]
    Breakdown,
    /// Days with a sky, a high and a low.
    #[serde(rename = "forecast.v1")]
    Forecast,
    /// A curated panel template's block; the gateway
    /// checks its data against the template's schema and compiles it to SVG.
    #[serde(rename = "template.v1")]
    Template,
}

impl PanelBlockKind {
    /// Every block kind, in registry order.
    pub const ALL: [Self; 13] = [
        Self::Text,
        Self::Stats,
        Self::List,
        Self::Chart,
        Self::Table,
        Self::Heatmap,
        Self::Timeline,
        Self::Progress,
        Self::Status,
        Self::Compare,
        Self::Breakdown,
        Self::Forecast,
        Self::Template,
    ];

    /// The wire id (`stats.v1`, ...).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text.v1",
            Self::Stats => "stats.v1",
            Self::List => "list.v1",
            Self::Chart => "chart.v1",
            Self::Table => "table.v1",
            Self::Heatmap => "heatmap.v1",
            Self::Timeline => "timeline.v1",
            Self::Progress => "progress.v1",
            Self::Status => "status.v1",
            Self::Compare => "compare.v1",
            Self::Breakdown => "breakdown.v1",
            Self::Forecast => "forecast.v1",
            Self::Template => "template.v1",
        }
    }

    /// The block kind with this wire id, if the registry has one.
    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == id)
    }
}

/// A value: a finite number (the client formats it) or a short text
/// (1..=24 characters: `"1m 42s"`), sent only when the value is not a number.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(untagged)]
#[ts(export)]
pub enum PanelValue {
    Number(f64),
    Text(String),
}

/// One closed set of states for every block; the theme maps them (good,
/// warn, bad, quiet, pulsing, dashed).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PanelState {
    Ok,
    Warn,
    Bad,
    Idle,
    Active,
    Pending,
    Done,
    Failed,
    Skipped,
}

impl PanelState {
    /// Every state, in the order the projections count them.
    pub const ALL: [Self; 9] = [
        Self::Ok,
        Self::Warn,
        Self::Bad,
        Self::Idle,
        Self::Active,
        Self::Pending,
        Self::Done,
        Self::Failed,
        Self::Skipped,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Warn => "warn",
            Self::Bad => "bad",
            Self::Idle => "idle",
            Self::Active => "active",
            Self::Pending => "pending",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }

    /// How much the state asks for attention (the projections' "worst").
    pub const fn severity(self) -> u8 {
        match self {
            Self::Bad | Self::Failed => 3,
            Self::Warn => 2,
            Self::Active | Self::Pending => 1,
            Self::Ok | Self::Idle | Self::Done | Self::Skipped => 0,
        }
    }
}

/// A forecast day's icon key; the frontend owns the icon set (never an
/// image URL).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Sky {
    Clear,
    Partly,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Snow,
    Sleet,
    Storm,
    Wind,
}

impl Sky {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Clear => "clear",
            Self::Partly => "partly cloudy",
            Self::Cloudy => "cloudy",
            Self::Fog => "fog",
            Self::Drizzle => "drizzle",
            Self::Rain => "rain",
            Self::Snow => "snow",
            Self::Sleet => "sleet",
            Self::Storm => "storm",
            Self::Wind => "wind",
        }
    }
}

/// How a chart block draws its series.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ChartMark {
    Bar,
    Line,
    Area,
    Step,
}

impl ChartMark {
    /// Whether the gateway may downsample (LTTB) a series of this mark.
    pub const fn downsamples(self) -> bool {
        matches!(self, Self::Line | Self::Area | Self::Step)
    }
}

/// Which direction of a change is good, so a delta chip is tinted good or
/// bad rather than up or down (default `up`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Better {
    Up,
    Down,
}

// ------------------------------------------------------------------ the card

/// The body of `card.v1`: fixed slots, drawn in this order.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct CardSpec {
    /// 1..=80 characters, no hex.
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub subtitle: Option<String>,
    /// The one line the reply says aloud whether or not a panel draws
    /// (1..=160 plain words, no hex, no ids); also the card's accessible
    /// name, the log's caption and the text fallback.
    pub summary: String,
    /// The header's right-hand status flag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub flag: Option<PanelFlag>,
    /// The big number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub headline: Option<PanelHeadline>,
    /// 1..=4 typed blocks, drawn in order.
    pub blocks: Vec<PanelBlock>,
    /// The footer's provenance line (≤ 120).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub note: Option<String>,
}

/// The header's status flag: a short text and its state.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct PanelFlag {
    pub text: String,
    pub state: PanelState,
}

/// The card's headline: a value, its unit, a change and a caption.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct PanelHeadline {
    pub value: PanelValue,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub delta: Option<f64>,
    /// The change's unit (≤ 8; default the value's unit).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub delta_unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub better: Option<Better>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub caption: Option<String>,
}

/// One block of a card, internally tagged by its versioned `type`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "type")]
#[ts(export)]
pub enum PanelBlock {
    #[serde(rename = "text.v1")]
    Text(TextBlock),
    #[serde(rename = "stats.v1")]
    Stats(StatsBlock),
    #[serde(rename = "list.v1")]
    List(ListBlock),
    #[serde(rename = "chart.v1")]
    Chart(ChartBlock),
    #[serde(rename = "table.v1")]
    Table(TableSpec),
    #[serde(rename = "heatmap.v1")]
    Heatmap(HeatmapSpec),
    #[serde(rename = "timeline.v1")]
    Timeline(TimelineBlock),
    #[serde(rename = "progress.v1")]
    Progress(ProgressBlock),
    #[serde(rename = "status.v1")]
    Status(StatusBlock),
    #[serde(rename = "compare.v1")]
    Compare(CompareBlock),
    #[serde(rename = "breakdown.v1")]
    Breakdown(BreakdownBlock),
    #[serde(rename = "forecast.v1")]
    Forecast(ForecastBlock),
    #[serde(rename = "template.v1")]
    Template(TemplateBlock),
}

impl PanelBlock {
    /// The block's kind.
    pub const fn kind(&self) -> PanelBlockKind {
        match self {
            Self::Text(_) => PanelBlockKind::Text,
            Self::Stats(_) => PanelBlockKind::Stats,
            Self::List(_) => PanelBlockKind::List,
            Self::Chart(_) => PanelBlockKind::Chart,
            Self::Table(_) => PanelBlockKind::Table,
            Self::Heatmap(_) => PanelBlockKind::Heatmap,
            Self::Timeline(_) => PanelBlockKind::Timeline,
            Self::Progress(_) => PanelBlockKind::Progress,
            Self::Status(_) => PanelBlockKind::Status,
            Self::Compare(_) => PanelBlockKind::Compare,
            Self::Breakdown(_) => PanelBlockKind::Breakdown,
            Self::Forecast(_) => PanelBlockKind::Forecast,
            Self::Template(_) => PanelBlockKind::Template,
        }
    }
}

/// `text.v1`: 1..=280 characters.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct TextBlock {
    pub text: String,
}

/// `stats.v1`: 1..=6 tiles.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct StatsBlock {
    pub tiles: Vec<StatTile>,
}

/// One tile: a label (≤ 40) over a value; `of` > 0 makes it a meter (value
/// of max: a ring or a bar, the theme picks).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct StatTile {
    pub label: String,
    pub value: PanelValue,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub delta: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub delta_unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub better: Option<Better>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub of: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub caption: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub state: Option<PanelState>,
}

/// `list.v1`: 1..=12 rows; `more` draws "and N more".
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ListBlock {
    pub rows: Vec<ListRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub more: Option<u32>,
}

/// One row: a label (≤ 60), a detail (≤ 80); `share` 0..=1 draws an inline
/// bar.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ListRow {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub value: Option<PanelValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub delta: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub state: Option<PanelState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub share: Option<f64>,
}

/// `chart.v1`: 1..=6 series over shared positions, every series as long as
/// the others (and as `x` when given), 1..=120 values each after the
/// gateway's downsampling. `stacked` is for bar and area only; `highlight`
/// and `forecast_from` are indexes into the values.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ChartBlock {
    pub mark: ChartMark,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub x: Option<Vec<String>>,
    pub series: Vec<PanelSeries>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub stacked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub threshold: Option<PanelThreshold>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub band: Option<PanelBand>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub highlight: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub forecast_from: Option<u32>,
}

/// One labeled series of a chart block.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct PanelSeries {
    pub label: String,
    pub values: Vec<f64>,
}

/// A horizontal line across a chart block (a goal, a limit).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct PanelThreshold {
    pub value: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub label: Option<String>,
}

/// A shaded band across a chart block (a target range), `from` ≤ `to`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct PanelBand {
    pub from: f64,
    pub to: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub label: Option<String>,
}

/// `timeline.v1`: 1..=12 items in the order given; `now_after` is the index
/// after which the NOW line is drawn.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct TimelineBlock {
    pub items: Vec<TimelineItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub now_after: Option<u32>,
}

/// One item: a display time (1..=24: `"09:30"`, `"Tue 14:00"`), a label
/// (≤ 60) and a detail (≤ 80).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct TimelineItem {
    pub at: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub state: Option<PanelState>,
}

/// `progress.v1`: 1..=12 steps; `done`/`total` draw "3 of 12" when the
/// steps are a sample of a longer run.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ProgressBlock {
    pub steps: Vec<ProgressStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub done: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub total: Option<u32>,
}

/// One step: a label (≤ 40), its state, a detail (≤ 40).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ProgressStep {
    pub label: String,
    pub state: PanelState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub detail: Option<String>,
}

/// `status.v1`: 1..=24 items, drawn as a grid.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct StatusBlock {
    pub items: Vec<StatusItem>,
}

/// One item: a label (≤ 32), its state, a value, a detail (≤ 40).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct StatusItem {
    pub label: String,
    pub state: PanelState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub value: Option<PanelValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub detail: Option<String>,
}

/// `compare.v1`: two columns (`a_label`, `b_label`: 1..=24) of 1..=12 rows
/// of finite numbers.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct CompareBlock {
    pub a_label: String,
    pub b_label: String,
    pub rows: Vec<CompareRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub better: Option<Better>,
}

/// One compared row.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct CompareRow {
    pub label: String,
    pub a: f64,
    pub b: f64,
}

/// `breakdown.v1`: 1..=8 parts, each ≥ 0; `total` ≥ their sum (else the
/// sum). The producer folds the rest into "other".
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct BreakdownBlock {
    pub parts: Vec<BreakdownPart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub total: Option<f64>,
}

/// One part of a breakdown.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct BreakdownPart {
    pub label: String,
    pub value: f64,
}

/// `forecast.v1`: 1..=10 days in one unit (≤ 4: `"°C"`, `"°F"`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ForecastBlock {
    pub unit: String,
    pub days: Vec<ForecastDay>,
}

/// One day: a label (≤ 12), the sky, `high` ≥ `low`, a chance of rain
/// 0..=100.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ForecastDay {
    pub label: String,
    pub sky: Sky,
    pub high: f64,
    pub low: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub precip_pct: Option<f64>,
}

/// A curated panel template's block.
/// The producer names the template (the folder the brain's catalog),
/// the block's one line of `text` and its typed `data`; the gateway checks the
/// data against the template's `schema.json` and compiles template and data to
/// SVG for a frontend that declared `template.v1`. Typed data stays the
/// protocol: the brain and the tools fill data, never markup, and a producer
/// never sends `svg` (the gateway refuses one).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct TemplateBlock {
    /// The template's folder name (`[a-z][a-z0-9-]*`, ≤ 40).
    pub template: String,
    /// One line of plain words (1..=160, no hex): the block's accessible
    /// name and what a frontend that draws no template shows instead.
    pub text: String,
    /// The template's typed data (an object), checked by the gateway against
    /// the template's schema.
    #[ts(type = "Record<string, unknown>")]
    pub data: Value,
    /// The compiled block, filled by the gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub svg: Option<TemplateSvg>,
}

/// A compiled template block: one SVG per scheme (the panel kit's dark and
/// light token sets) and its size in points. A client draws a point as a CSS
/// pixel and may scale the SVG to its block's width.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct TemplateSvg {
    pub dark: String,
    pub light: String,
    pub width: u32,
    pub height: u32,
}

/// A template's folder name: `[a-z][a-z0-9-]*`, at most
/// `TEMPLATE_NAME_MAX` (the catalog's folder rule).
pub fn template_name_ok(name: &str) -> bool {
    let mut bytes = name.bytes();
    matches!(bytes.next(), Some(b'a'..=b'z'))
        && name.len() <= lim::TEMPLATE_NAME_MAX
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// True for Unicode bidi control/override characters that can spoof display order.
pub(crate) fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

fn has_disallowed_svg_control(svg: &str) -> bool {
    svg.chars().any(|ch| {
        let code = ch as u32;
        if matches!(code, 0x09 | 0x0a | 0x0d) {
            return false;
        }
        code < 0x20 || (0x7f..=0x9f).contains(&code)
    })
}

/// Whether a compiled SVG is one inert drawing: it opens an `<svg>` element
/// and carries no script, no foreign object, no event handler and no link
/// outside itself (every `href` and `url(...)` points at `#` inside the
/// drawing). The gateway checks what it compiled; a client checks what it draws.
pub fn template_svg_ok(svg: &str) -> bool {
    if svg.is_empty() || svg.len() > lim::TEMPLATE_SVG_MAX || has_disallowed_svg_control(svg) {
        return false;
    }
    let lower = svg.to_ascii_lowercase();
    let mut start = lower.trim_start();
    if let Some(rest) = start.strip_prefix("<?xml") {
        let Some(end) = rest.find("?>") else {
            return false;
        };
        start = rest[end + 2..].trim_start();
    }
    let opens = start.strip_prefix("<svg").is_some_and(|rest| {
        rest.as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_whitespace() || matches!(b, b'>' | b'/'))
    });
    let banned = [
        "<script",
        "<foreignobject",
        "<iframe",
        "<image",
        "<feimage",
        "<object",
        "<embed",
        "<applet",
        "<meta",
        "<base",
        "<link",
        "<handler",
        "<listener",
        "<tref",
        "<animate",
        "<set",
        "<audio",
        "<video",
        "<!doctype",
        "<!entity",
        "<?xml-stylesheet",
        "javascript:",
        "vbscript:",
        "data:",
        "@import",
        "srcdoc",
        "formaction",
    ];
    if !opens || banned.iter().any(|needle| lower.contains(needle)) {
        return false;
    }
    let urls_inside = lower.match_indices("url").all(|(at, _)| {
        let after = lower[at + 3..].trim_start();
        let Some(val) = after.strip_prefix('(') else {
            return true;
        };
        let val = val.trim_start();
        let val = val
            .strip_prefix('"')
            .or_else(|| val.strip_prefix('\''))
            .unwrap_or(val);
        val.starts_with('#')
    });
    let refs_inside = lower.match_indices("href").all(|(at, _)| {
        let after = lower[at + 4..].trim_start();
        let Some(val) = after.strip_prefix('=') else {
            return true;
        };
        let val = val.trim_start();
        let val = val
            .strip_prefix('"')
            .or_else(|| val.strip_prefix('\''))
            .unwrap_or(val);
        val.starts_with('#')
    });
    urls_inside && refs_inside && !has_event_handler(lower.as_bytes())
}

/// An `on<name>=` attribute anywhere in (lowercased) markup, allowing arbitrary
/// non-identifier delimiters before `on` (whitespace, `/`, quotes) and optional
/// whitespace before `=`.
fn has_event_handler(bytes: &[u8]) -> bool {
    (0..bytes.len().saturating_sub(3)).any(|at| {
        let prev = bytes[at];
        let boundary = !(prev.is_ascii_alphanumeric() || matches!(prev, b'-' | b'_'));
        boundary && bytes[at + 1] == b'o' && bytes[at + 2] == b'n' && {
            let name = bytes[at + 3..]
                .iter()
                .take_while(|byte| byte.is_ascii_alphabetic())
                .count();
            if name == 0 {
                return false;
            }
            let ws = bytes[at + 3 + name..]
                .iter()
                .take_while(|byte| byte.is_ascii_whitespace())
                .count();
            bytes.get(at + 3 + name + ws) == Some(&b'=')
        }
    })
}

/// A text in a template's data: the card's rule for every text field (no
/// markup, no control character, no bidi override) and no hex token. The gateway
/// checks the data's strings with it against the template's schema.
pub fn panel_data_text_ok(text: &str) -> bool {
    !text
        .chars()
        .any(|c| c == '<' || c.is_control() || is_bidi_control(c))
        && spoken_hex_token(text).is_none()
}

/// The numbers and items a template's data carries, for the card budget:
/// every number and every array item.
pub fn template_data_count(value: &Value) -> usize {
    let mut total = 0usize;
    let mut stack = vec![value];
    while let Some(current) = stack.pop() {
        match current {
            Value::Number(_) => total = total.saturating_add(1),
            Value::Array(items) => {
                total = total.saturating_add(items.len());
                stack.extend(items.iter());
            }
            Value::Object(map) => stack.extend(map.values()),
            _ => {}
        }
    }
    total
}

// ------------------------------------------------------------------ validation

/// A refusal and where it is (`blocks.1.rows`): the path names the field
/// the brain must fix. Paths use field names and indexes joined by dots.
pub type CardRefusal = (RenderRefusal, String);

type Checked = Result<(), CardRefusal>;

fn refuse(refusal: RenderRefusal, at: impl Into<String>) -> Checked {
    Err((refusal, at.into()))
}

/// A text past its cap is `over_limit` (the brain shortens it); markup,
/// a control character or a blank required text is `bad_text`.
fn text_at(text: &str, max: usize, required: bool, at: impl Into<String>) -> Checked {
    if render_text_ok(text, max, required) {
        Ok(())
    } else if text.chars().count() > max {
        refuse(RenderRefusal::OverLimit, at)
    } else {
        refuse(RenderRefusal::BadText, at)
    }
}

fn opt_text_at(text: Option<&str>, max: usize, at: impl Into<String>) -> Checked {
    match text {
        Some(text) => text_at(text, max, true, at),
        None => Ok(()),
    }
}

fn finite_at(value: f64, at: impl Into<String>) -> Checked {
    if value.is_finite() {
        Ok(())
    } else {
        refuse(RenderRefusal::NotFinite, at)
    }
}

fn opt_finite_at(value: Option<f64>, at: impl Into<String>) -> Checked {
    match value {
        Some(value) => finite_at(value, at),
        None => Ok(()),
    }
}

fn value_at(value: &PanelValue, at: impl Into<String>) -> Checked {
    match value {
        PanelValue::Number(number) => finite_at(*number, at),
        PanelValue::Text(text) => text_at(text, lim::VALUE_TEXT_MAX, true, at),
    }
}

fn count_at(len: usize, max: usize, at: impl Into<String>) -> Checked {
    if len == 0 {
        refuse(RenderRefusal::Empty, at)
    } else if len > max {
        refuse(RenderRefusal::OverLimit, at)
    } else {
        Ok(())
    }
}

fn index_at(index: Option<u32>, len: usize, at: impl Into<String>) -> Checked {
    match index {
        Some(index) if index as usize >= len => refuse(RenderRefusal::OverLimit, at),
        _ => Ok(()),
    }
}

/// Checks a card against `card.v1`'s closed shape and bounds; a refusal
/// names its reason and where (`summary`, `blocks`, `blocks.0.x`). The
/// gateway runs it before every relay (after downsampling); `validate_render`
/// runs it for `card.v1` and drops the path.
pub fn validate_card_at(card: &CardSpec) -> Checked {
    text_at(&card.title, lim::TITLE_MAX, true, "title")?;
    if spoken_hex_token(&card.title).is_some() {
        return refuse(RenderRefusal::BadText, "title");
    }
    opt_text_at(card.subtitle.as_deref(), lim::SUBTITLE_MAX, "subtitle")?;
    text_at(&card.summary, lim::SUMMARY_MAX, true, "summary")?;
    if spoken_hex_token(&card.summary).is_some() {
        return refuse(RenderRefusal::BadText, "summary");
    }
    if let Some(flag) = &card.flag {
        text_at(&flag.text, lim::FLAG_MAX, true, "flag.text")?;
    }
    if let Some(headline) = &card.headline {
        value_at(&headline.value, "headline.value")?;
        opt_text_at(headline.unit.as_deref(), lim::UNIT_MAX, "headline.unit")?;
        opt_finite_at(headline.delta, "headline.delta")?;
        opt_text_at(
            headline.delta_unit.as_deref(),
            lim::DELTA_UNIT_MAX,
            "headline.delta_unit",
        )?;
        opt_text_at(
            headline.caption.as_deref(),
            lim::CAPTION_MAX,
            "headline.caption",
        )?;
    }
    count_at(card.blocks.len(), lim::CARD_BLOCKS_MAX, "blocks")?;
    for (index, block) in card.blocks.iter().enumerate() {
        validate_block(block, &format!("blocks.{index}"))?;
    }
    opt_text_at(card.note.as_deref(), lim::NOTE_MAX, "note")?;
    if card_number_count(card) > lim::CARD_NUMBERS_MAX {
        return refuse(RenderRefusal::OverLimit, "blocks");
    }
    Ok(())
}

fn validate_block(block: &PanelBlock, at: &str) -> Checked {
    match block {
        PanelBlock::Text(text) => {
            text_at(&text.text, lim::TEXT_BLOCK_MAX, true, format!("{at}.text"))
        }
        PanelBlock::Stats(stats) => validate_stats(stats, at),
        PanelBlock::List(list) => validate_list(list, at),
        PanelBlock::Chart(chart) => validate_chart_block(chart, at),
        PanelBlock::Table(table) => validate_card_table(table, at),
        PanelBlock::Heatmap(heatmap) => validate_card_heatmap(heatmap, at),
        PanelBlock::Timeline(timeline) => validate_timeline(timeline, at),
        PanelBlock::Progress(progress) => validate_progress(progress, at),
        PanelBlock::Status(status) => validate_status(status, at),
        PanelBlock::Compare(compare) => validate_compare(compare, at),
        PanelBlock::Breakdown(breakdown) => validate_breakdown(breakdown, at),
        PanelBlock::Forecast(forecast) => validate_forecast(forecast, at),
        PanelBlock::Template(template) => validate_template(template, at),
    }
}

/// The block's own shape. The data's fields are the template's
/// (the gateway checks them against its schema, which this crate never reads).
fn validate_template(block: &TemplateBlock, at: &str) -> Checked {
    if !template_name_ok(&block.template) {
        return refuse(RenderRefusal::ShapeMismatch, format!("{at}.template"));
    }
    text_at(
        &block.text,
        lim::TEMPLATE_TEXT_MAX,
        true,
        format!("{at}.text"),
    )?;
    if spoken_hex_token(&block.text).is_some() {
        return refuse(RenderRefusal::BadText, format!("{at}.text"));
    }
    if !block.data.is_object() {
        return refuse(RenderRefusal::ShapeMismatch, format!("{at}.data"));
    }
    if let Some(svg) = &block.svg {
        for (scheme, body) in [("dark", &svg.dark), ("light", &svg.light)] {
            if body.is_empty() || body.len() > lim::TEMPLATE_SVG_MAX {
                return refuse(RenderRefusal::OverLimit, format!("{at}.svg.{scheme}"));
            }
            if !template_svg_ok(body) {
                return refuse(RenderRefusal::ShapeMismatch, format!("{at}.svg.{scheme}"));
            }
        }
        for (side, value) in [("width", svg.width), ("height", svg.height)] {
            if value == 0 || value > lim::TEMPLATE_SIDE_MAX {
                return refuse(RenderRefusal::OverLimit, format!("{at}.svg.{side}"));
            }
        }
    }
    Ok(())
}

fn validate_stats(stats: &StatsBlock, at: &str) -> Checked {
    count_at(stats.tiles.len(), lim::TILES_MAX, format!("{at}.tiles"))?;
    for (index, tile) in stats.tiles.iter().enumerate() {
        let at = format!("{at}.tiles.{index}");
        text_at(&tile.label, lim::LABEL_MAX, true, format!("{at}.label"))?;
        value_at(&tile.value, format!("{at}.value"))?;
        opt_text_at(tile.unit.as_deref(), lim::UNIT_MAX, format!("{at}.unit"))?;
        opt_finite_at(tile.delta, format!("{at}.delta"))?;
        opt_text_at(
            tile.delta_unit.as_deref(),
            lim::DELTA_UNIT_MAX,
            format!("{at}.delta_unit"),
        )?;
        if let Some(of) = tile.of {
            finite_at(of, format!("{at}.of"))?;
            if of <= 0.0 {
                return refuse(RenderRefusal::OverLimit, format!("{at}.of"));
            }
        }
        opt_text_at(
            tile.caption.as_deref(),
            lim::TILE_CAPTION_MAX,
            format!("{at}.caption"),
        )?;
    }
    Ok(())
}

fn validate_list(list: &ListBlock, at: &str) -> Checked {
    count_at(list.rows.len(), lim::LIST_ROWS_MAX, format!("{at}.rows"))?;
    for (index, row) in list.rows.iter().enumerate() {
        let at = format!("{at}.rows.{index}");
        text_at(&row.label, lim::ROW_LABEL_MAX, true, format!("{at}.label"))?;
        opt_text_at(
            row.detail.as_deref(),
            lim::DETAIL_MAX,
            format!("{at}.detail"),
        )?;
        if let Some(value) = &row.value {
            value_at(value, format!("{at}.value"))?;
        }
        opt_text_at(row.unit.as_deref(), lim::UNIT_MAX, format!("{at}.unit"))?;
        opt_finite_at(row.delta, format!("{at}.delta"))?;
        if let Some(share) = row.share {
            finite_at(share, format!("{at}.share"))?;
            if !(0.0..=1.0).contains(&share) {
                return refuse(RenderRefusal::OverLimit, format!("{at}.share"));
            }
        }
    }
    Ok(())
}

fn validate_chart_block(chart: &ChartBlock, at: &str) -> Checked {
    opt_text_at(chart.unit.as_deref(), lim::UNIT_MAX, format!("{at}.unit"))?;
    count_at(
        chart.series.len(),
        lim::CHART_SERIES_MAX,
        format!("{at}.series"),
    )?;
    let len = chart.series[0].values.len();
    for (index, series) in chart.series.iter().enumerate() {
        let at = format!("{at}.series.{index}");
        text_at(&series.label, lim::LABEL_MAX, true, format!("{at}.label"))?;
        count_at(
            series.values.len(),
            lim::CHART_VALUES_MAX,
            format!("{at}.values"),
        )?;
        if series.values.len() != len {
            return refuse(RenderRefusal::ShapeMismatch, format!("{at}.values"));
        }
        if let Some(position) = series.values.iter().position(|value| !value.is_finite()) {
            return refuse(RenderRefusal::NotFinite, format!("{at}.values.{position}"));
        }
    }
    if let Some(x) = &chart.x {
        count_at(x.len(), lim::CHART_VALUES_MAX, format!("{at}.x"))?;
        for (index, label) in x.iter().enumerate() {
            text_at(label, lim::X_LABEL_MAX, true, format!("{at}.x.{index}"))?;
        }
        if x.len() != len {
            return refuse(RenderRefusal::ShapeMismatch, format!("{at}.x"));
        }
    }
    if chart.stacked == Some(true) && !matches!(chart.mark, ChartMark::Bar | ChartMark::Area) {
        return refuse(RenderRefusal::ShapeMismatch, format!("{at}.stacked"));
    }
    if let Some(threshold) = &chart.threshold {
        finite_at(threshold.value, format!("{at}.threshold.value"))?;
        opt_text_at(
            threshold.label.as_deref(),
            lim::LABEL_MAX,
            format!("{at}.threshold.label"),
        )?;
    }
    if let Some(band) = &chart.band {
        finite_at(band.from, format!("{at}.band.from"))?;
        finite_at(band.to, format!("{at}.band.to"))?;
        if band.from > band.to {
            return refuse(RenderRefusal::OverLimit, format!("{at}.band"));
        }
        opt_text_at(
            band.label.as_deref(),
            lim::LABEL_MAX,
            format!("{at}.band.label"),
        )?;
    }
    index_at(chart.highlight, len, format!("{at}.highlight"))?;
    index_at(chart.forecast_from, len, format!("{at}.forecast_from"))
}

fn validate_card_table(table: &TableSpec, at: &str) -> Checked {
    count_at(
        table.columns.len(),
        lim::CARD_TABLE_COLUMNS_MAX,
        format!("{at}.columns"),
    )?;
    for (index, column) in table.columns.iter().enumerate() {
        text_at(
            column,
            lim::LABEL_MAX,
            true,
            format!("{at}.columns.{index}"),
        )?;
    }
    count_at(
        table.rows.len(),
        lim::CARD_TABLE_ROWS_MAX,
        format!("{at}.rows"),
    )?;
    for (row_index, row) in table.rows.iter().enumerate() {
        if row.len() != table.columns.len() {
            return refuse(RenderRefusal::OverLimit, format!("{at}.rows.{row_index}"));
        }
        for (cell_index, cell) in row.iter().enumerate() {
            text_at(
                cell,
                lim::CELL_MAX,
                false,
                format!("{at}.rows.{row_index}.{cell_index}"),
            )?;
        }
    }
    Ok(())
}

fn validate_card_heatmap(heatmap: &HeatmapSpec, at: &str) -> Checked {
    opt_text_at(
        heatmap.title.as_deref(),
        lim::TITLE_MAX,
        format!("{at}.title"),
    )?;
    opt_text_at(heatmap.unit.as_deref(), lim::UNIT_MAX, format!("{at}.unit"))?;
    count_at(
        heatmap.x_labels.len(),
        lim::HEATMAP_COLUMNS_MAX,
        format!("{at}.x_labels"),
    )?;
    count_at(
        heatmap.y_labels.len(),
        lim::HEATMAP_ROWS_MAX,
        format!("{at}.y_labels"),
    )?;
    let (columns, rows) = (heatmap.x_labels.len(), heatmap.y_labels.len());
    if columns * rows > lim::HEATMAP_CELLS_MAX || heatmap.cells.len() != rows {
        return refuse(RenderRefusal::OverLimit, format!("{at}.cells"));
    }
    for (index, label) in heatmap.x_labels.iter().enumerate() {
        text_at(
            label,
            lim::LABEL_MAX,
            true,
            format!("{at}.x_labels.{index}"),
        )?;
    }
    for (index, label) in heatmap.y_labels.iter().enumerate() {
        text_at(
            label,
            lim::LABEL_MAX,
            true,
            format!("{at}.y_labels.{index}"),
        )?;
    }
    for (row_index, row) in heatmap.cells.iter().enumerate() {
        if row.len() != columns {
            return refuse(RenderRefusal::OverLimit, format!("{at}.cells.{row_index}"));
        }
        if let Some(column) = row.iter().position(|value| !value.is_finite()) {
            return refuse(
                RenderRefusal::NotFinite,
                format!("{at}.cells.{row_index}.{column}"),
            );
        }
    }
    Ok(())
}

fn validate_timeline(timeline: &TimelineBlock, at: &str) -> Checked {
    count_at(
        timeline.items.len(),
        lim::TIMELINE_ITEMS_MAX,
        format!("{at}.items"),
    )?;
    for (index, item) in timeline.items.iter().enumerate() {
        let at = format!("{at}.items.{index}");
        text_at(&item.at, lim::AT_MAX, true, format!("{at}.at"))?;
        text_at(&item.label, lim::ROW_LABEL_MAX, true, format!("{at}.label"))?;
        opt_text_at(
            item.detail.as_deref(),
            lim::DETAIL_MAX,
            format!("{at}.detail"),
        )?;
    }
    index_at(
        timeline.now_after,
        timeline.items.len(),
        format!("{at}.now_after"),
    )
}

fn validate_progress(progress: &ProgressBlock, at: &str) -> Checked {
    count_at(
        progress.steps.len(),
        lim::PROGRESS_STEPS_MAX,
        format!("{at}.steps"),
    )?;
    for (index, step) in progress.steps.iter().enumerate() {
        let at = format!("{at}.steps.{index}");
        text_at(&step.label, lim::LABEL_MAX, true, format!("{at}.label"))?;
        opt_text_at(
            step.detail.as_deref(),
            lim::SHORT_DETAIL_MAX,
            format!("{at}.detail"),
        )?;
    }
    let total = progress
        .total
        .map_or(progress.steps.len(), |total| total as usize);
    if total < progress.steps.len() {
        return refuse(RenderRefusal::OverLimit, format!("{at}.total"));
    }
    if progress.done.is_some_and(|done| done as usize > total) {
        return refuse(RenderRefusal::OverLimit, format!("{at}.done"));
    }
    Ok(())
}

fn validate_status(status: &StatusBlock, at: &str) -> Checked {
    count_at(
        status.items.len(),
        lim::STATUS_ITEMS_MAX,
        format!("{at}.items"),
    )?;
    for (index, item) in status.items.iter().enumerate() {
        let at = format!("{at}.items.{index}");
        text_at(
            &item.label,
            lim::STATUS_LABEL_MAX,
            true,
            format!("{at}.label"),
        )?;
        if let Some(value) = &item.value {
            value_at(value, format!("{at}.value"))?;
        }
        opt_text_at(
            item.detail.as_deref(),
            lim::SHORT_DETAIL_MAX,
            format!("{at}.detail"),
        )?;
    }
    Ok(())
}

fn validate_compare(compare: &CompareBlock, at: &str) -> Checked {
    text_at(
        &compare.a_label,
        lim::COMPARE_LABEL_MAX,
        true,
        format!("{at}.a_label"),
    )?;
    text_at(
        &compare.b_label,
        lim::COMPARE_LABEL_MAX,
        true,
        format!("{at}.b_label"),
    )?;
    opt_text_at(compare.unit.as_deref(), lim::UNIT_MAX, format!("{at}.unit"))?;
    count_at(
        compare.rows.len(),
        lim::COMPARE_ROWS_MAX,
        format!("{at}.rows"),
    )?;
    for (index, row) in compare.rows.iter().enumerate() {
        let at = format!("{at}.rows.{index}");
        text_at(&row.label, lim::LABEL_MAX, true, format!("{at}.label"))?;
        finite_at(row.a, format!("{at}.a"))?;
        finite_at(row.b, format!("{at}.b"))?;
    }
    Ok(())
}

fn validate_breakdown(breakdown: &BreakdownBlock, at: &str) -> Checked {
    opt_text_at(
        breakdown.unit.as_deref(),
        lim::UNIT_MAX,
        format!("{at}.unit"),
    )?;
    count_at(
        breakdown.parts.len(),
        lim::BREAKDOWN_PARTS_MAX,
        format!("{at}.parts"),
    )?;
    let mut sum = 0.0;
    for (index, part) in breakdown.parts.iter().enumerate() {
        let at = format!("{at}.parts.{index}");
        text_at(&part.label, lim::LABEL_MAX, true, format!("{at}.label"))?;
        finite_at(part.value, format!("{at}.value"))?;
        if part.value < 0.0 {
            return refuse(RenderRefusal::OverLimit, format!("{at}.value"));
        }
        sum += part.value;
    }
    if let Some(total) = breakdown.total {
        finite_at(total, format!("{at}.total"))?;
        if total < 0.0 || !sum.is_finite() || total + 1e-9 * sum.max(1.0) < sum {
            return refuse(RenderRefusal::OverLimit, format!("{at}.total"));
        }
    }
    Ok(())
}

fn validate_forecast(forecast: &ForecastBlock, at: &str) -> Checked {
    text_at(
        &forecast.unit,
        lim::FORECAST_UNIT_MAX,
        true,
        format!("{at}.unit"),
    )?;
    count_at(
        forecast.days.len(),
        lim::FORECAST_DAYS_MAX,
        format!("{at}.days"),
    )?;
    for (index, day) in forecast.days.iter().enumerate() {
        let at = format!("{at}.days.{index}");
        text_at(&day.label, lim::DAY_LABEL_MAX, true, format!("{at}.label"))?;
        finite_at(day.high, format!("{at}.high"))?;
        finite_at(day.low, format!("{at}.low"))?;
        if day.high < day.low {
            return refuse(RenderRefusal::OverLimit, format!("{at}.low"));
        }
        if let Some(chance) = day.precip_pct {
            finite_at(chance, format!("{at}.precip_pct"))?;
            if !(0.0..=100.0).contains(&chance) {
                return refuse(RenderRefusal::OverLimit, format!("{at}.precip_pct"));
            }
        }
    }
    Ok(())
}

/// The numbers and cells a card carries (the card-wide budget of
/// `CARD_NUMBERS_MAX`): the headline, every tile, row, item, step, part,
/// series value and table or heatmap cell; a compared row and a forecast
/// day count two.
pub fn card_number_count(card: &CardSpec) -> usize {
    usize::from(card.headline.is_some()).saturating_add(
        card.blocks
            .iter()
            .map(block_number_count)
            .fold(0usize, usize::saturating_add),
    )
}

/// One block's share of `card_number_count`.
pub fn block_number_count(block: &PanelBlock) -> usize {
    match block {
        PanelBlock::Text(_) => 0,
        PanelBlock::Stats(stats) => stats.tiles.len(),
        PanelBlock::List(list) => list.rows.len(),
        PanelBlock::Chart(chart) => chart
            .series
            .iter()
            .map(|series| series.values.len())
            .fold(0usize, usize::saturating_add),
        PanelBlock::Table(table) => table
            .rows
            .iter()
            .map(Vec::len)
            .fold(0usize, usize::saturating_add),
        PanelBlock::Heatmap(heatmap) => heatmap
            .cells
            .iter()
            .map(Vec::len)
            .fold(0usize, usize::saturating_add),
        PanelBlock::Timeline(timeline) => timeline.items.len(),
        PanelBlock::Progress(progress) => progress.steps.len(),
        PanelBlock::Status(status) => status.items.len(),
        PanelBlock::Compare(compare) => compare.rows.len().saturating_mul(2),
        PanelBlock::Breakdown(breakdown) => breakdown.parts.len(),
        PanelBlock::Forecast(forecast) => forecast.days.len().saturating_mul(2),
        PanelBlock::Template(template) => template_data_count(&template.data),
    }
}

/// The top-level fields of a card body, in slot order.
const CARD_FIELDS: [&str; 7] = [
    "title", "subtitle", "summary", "flag", "headline", "blocks", "note",
];

/// A field name that may stand in a refusal's path (`[a-z0-9_]`, ≤ 32).
fn path_word(word: &str) -> Option<&str> {
    (!word.is_empty()
        && word.len() <= 32
        && word
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_'))
    .then_some(word)
}

/// The field serde names in an `unknown field` or `missing field` error.
fn serde_field(error: &serde_json::Error) -> Option<String> {
    let message = error.to_string();
    let rest = message
        .strip_prefix("unknown field `")
        .or_else(|| message.strip_prefix("missing field `"))?;
    let field = rest.split('`').next()?;
    path_word(field).map(str::to_string)
}

fn shape_at<T: serde::de::DeserializeOwned>(value: &Value, at: &str) -> Option<String> {
    match serde_json::from_value::<T>(value.clone()) {
        Ok(_) => None,
        Err(error) => Some(match serde_field(&error) {
            Some(field) => format!("{at}.{field}"),
            None => at.to_string(),
        }),
    }
}

/// Where a `card.v1` body that does not deserialize goes wrong, as a
/// refusal path (`blocks.2.type` for an unknown block type, `blocks.0.color`
/// for an unknown field, `headline.value` for a value of the wrong type), so
/// the brain can repair it; empty when it cannot tell. The refusal itself
/// is `shape_mismatch`.
pub fn card_shape_at(body: &Value) -> String {
    let Some(object) = body.as_object() else {
        return String::new();
    };
    if let Some(key) = object
        .keys()
        .find(|key| !CARD_FIELDS.contains(&key.as_str()))
    {
        return path_word(key).unwrap_or_default().to_string();
    }
    for required in ["title", "summary", "blocks"] {
        if !object.contains_key(required) {
            return required.to_string();
        }
    }
    for field in ["title", "subtitle", "summary", "note"] {
        if object.get(field).is_some_and(|value| {
            !(value.is_string() || (field != "title" && field != "summary" && value.is_null()))
        }) {
            return field.to_string();
        }
    }
    if let Some(flag) = object.get("flag").filter(|flag| !flag.is_null()) {
        if let Some(at) = shape_at::<PanelFlag>(flag, "flag") {
            return at;
        }
    }
    if let Some(headline) = object
        .get("headline")
        .filter(|headline| !headline.is_null())
    {
        if let Some(at) = shape_at::<PanelHeadline>(headline, "headline") {
            return at;
        }
    }
    let Some(blocks) = object.get("blocks").and_then(Value::as_array) else {
        return "blocks".to_string();
    };
    for (index, block) in blocks.iter().enumerate() {
        let kind = block
            .get("type")
            .and_then(Value::as_str)
            .and_then(PanelBlockKind::parse);
        if kind.is_none() {
            return format!("blocks.{index}.type");
        }
        if let Some(at) = shape_at::<PanelBlock>(block, &format!("blocks.{index}")) {
            return at;
        }
    }
    String::new()
}

// ------------------------------------------------------------------ projections

/// Cuts a text to `max` characters (an ellipsis marks a cut).
fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut kept: String = text.chars().take(max.saturating_sub(1)).collect();
    kept.push('…');
    kept
}

/// A number as the projections write it: whole numbers without a point,
/// others with at most four significant decimals, trailing zeros trimmed.
pub fn format_panel_number(value: f64) -> String {
    if !value.is_finite() {
        return "?".to_string();
    }
    if value.fract() == 0.0 && value.abs() < 1e15 {
        return format!("{}", value as i64);
    }
    let decimals = if value.abs() >= 100.0 {
        1
    } else if value.abs() >= 1.0 {
        2
    } else {
        4
    };
    let text = format!("{value:.decimals$}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" || text.is_empty() {
        "0".to_string()
    } else {
        text.to_string()
    }
}

/// A number or text with its unit: `$ € £` before the number, any other
/// unit after it with a space.
fn with_unit(value: &str, unit: Option<&str>) -> String {
    match unit.map(str::trim) {
        None | Some("") => value.to_string(),
        Some(unit @ ("$" | "€" | "£")) => format!("{unit}{value}"),
        Some(unit) => format!("{value} {unit}"),
    }
}

fn value_words(value: &PanelValue, unit: Option<&str>) -> String {
    match value {
        PanelValue::Number(number) => with_unit(&format_panel_number(*number), unit),
        PanelValue::Text(text) => with_unit(text, unit),
    }
}

fn count_words(count: usize, one: &str, many: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {many}")
    }
}

/// One block as one line of plain text (≤ `BLOCK_TEXT_MAX`): what a
/// frontend that cannot draw the block shows instead (the `text.v1` degrade)
/// and the block's accessible text. Never markup, never an id.
pub fn panel_block_text(block: &PanelBlock) -> String {
    let text = match block {
        PanelBlock::Text(text) => text.text.clone(),
        PanelBlock::Stats(stats) => stats
            .tiles
            .iter()
            .map(|tile| {
                format!(
                    "{} {}",
                    tile.label,
                    value_words(&tile.value, tile.unit.as_deref())
                )
            })
            .collect::<Vec<_>>()
            .join(", "),
        PanelBlock::List(list) => {
            let mut words = list
                .rows
                .iter()
                .take(3)
                .map(|row| row.label.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let rest = list
                .rows
                .len()
                .saturating_sub(3)
                .saturating_add(list.more.unwrap_or(0) as usize);
            if rest > 0 {
                words.push_str(&format!(", and {rest} more"));
            }
            words
        }
        PanelBlock::Chart(chart) => chart
            .series
            .iter()
            .filter_map(|series| {
                let last = series.values.last()?;
                Some(format!(
                    "{} {}",
                    series.label,
                    with_unit(&format_panel_number(*last), chart.unit.as_deref())
                ))
            })
            .collect::<Vec<_>>()
            .join(", "),
        PanelBlock::Table(table) => format!(
            "a table of {}",
            count_words(table.rows.len(), "row", "rows")
        ),
        PanelBlock::Heatmap(heatmap) => format!(
            "a grid of {} by {}",
            heatmap.y_labels.len(),
            heatmap.x_labels.len()
        ),
        PanelBlock::Timeline(timeline) => timeline_words(timeline),
        PanelBlock::Progress(progress) => progress_words(progress),
        PanelBlock::Status(status) => status_words(status),
        PanelBlock::Compare(compare) => compare_words(compare),
        PanelBlock::Breakdown(breakdown) => breakdown_words(breakdown),
        PanelBlock::Forecast(forecast) => forecast_words(forecast),
        PanelBlock::Template(template) => template.text.clone(),
    };
    let text = cut(text.trim(), lim::BLOCK_TEXT_MAX);
    if text.trim().is_empty() {
        "a panel block".to_string()
    } else {
        text
    }
}

fn timeline_words(timeline: &TimelineBlock) -> String {
    let settled = |item: &&TimelineItem| {
        matches!(
            item.state,
            Some(PanelState::Done | PanelState::Skipped | PanelState::Failed)
        )
    };
    let next = match timeline.now_after {
        Some(after) => (after as usize)
            .checked_add(1)
            .and_then(|idx| timeline.items.get(idx)),
        None => timeline.items.iter().find(|item| !settled(item)),
    };
    match (next, timeline.items.last()) {
        (Some(item), _) => format!("next: {} at {}", item.label, item.at),
        (None, Some(last)) => format!("last: {} at {}", last.label, last.at),
        (None, None) => String::new(),
    }
}

fn progress_words(progress: &ProgressBlock) -> String {
    let done = progress.done.map_or_else(
        || {
            progress
                .steps
                .iter()
                .filter(|step| step.state == PanelState::Done)
                .count()
        },
        |done| done as usize,
    );
    let total = progress
        .total
        .map_or(progress.steps.len(), |total| total as usize);
    let current = [PanelState::Failed, PanelState::Active, PanelState::Pending]
        .into_iter()
        .find_map(|state| progress.steps.iter().find(|step| step.state == state));
    match current {
        Some(step) => format!(
            "{} {}, {done} of {total} done",
            step.label,
            step.state.as_str()
        ),
        None => format!("{done} of {total} done"),
    }
}

fn status_words(status: &StatusBlock) -> String {
    let counts = PanelState::ALL
        .into_iter()
        .filter_map(|state| {
            let count = status
                .items
                .iter()
                .filter(|item| item.state == state)
                .count();
            (count > 0).then(|| format!("{count} {}", state.as_str()))
        })
        .collect::<Vec<_>>()
        .join(", ");
    let worst = status
        .items
        .iter()
        .filter(|item| item.state.severity() > 0)
        .max_by_key(|item| item.state.severity());
    match worst {
        Some(item) => {
            let detail = item
                .detail
                .as_deref()
                .map(|detail| format!(" ({detail})"))
                .unwrap_or_default();
            format!("{counts}; {} {}{detail}", item.label, item.state.as_str())
        }
        None => counts,
    }
}

fn compare_words(compare: &CompareBlock) -> String {
    let largest = compare.rows.iter().max_by(|left, right| {
        (left.b - left.a)
            .abs()
            .partial_cmp(&(right.b - right.a).abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    match largest {
        Some(row) => format!(
            "largest change: {} {} → {} ({} → {})",
            row.label,
            format_panel_number(row.a),
            with_unit(&format_panel_number(row.b), compare.unit.as_deref()),
            compare.a_label,
            compare.b_label
        ),
        None => String::new(),
    }
}

fn breakdown_words(breakdown: &BreakdownBlock) -> String {
    let sum: f64 = breakdown.parts.iter().map(|part| part.value).sum();
    let total = breakdown.total.unwrap_or(sum);
    breakdown
        .parts
        .iter()
        .map(|part| {
            let share = if total > 0.0 {
                part.value / total * 100.0
            } else {
                0.0
            };
            format!("{} {:.0} %", part.label, share)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn forecast_words(forecast: &ForecastBlock) -> String {
    let Some(today) = forecast.days.first() else {
        return String::new();
    };
    let mut words = format!(
        "{} {} {} / {}",
        today.label,
        today.sky.as_str(),
        format_panel_number(today.high),
        with_unit(&format_panel_number(today.low), Some(&forecast.unit))
    );
    let wettest = forecast
        .days
        .iter()
        .filter_map(|day| day.precip_pct.map(|chance| (day, chance)))
        .max_by(|left, right| {
            left.1
                .partial_cmp(&right.1)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    if let Some((day, chance)) = wettest {
        words.push_str(&format!(
            "; wettest {} {} {} %",
            day.label,
            day.sky.as_str(),
            format_panel_number(chance)
        ));
    }
    words
}

#[path = "panel_timing.rs"]
pub mod timing;

/// The table projection of a card, for a frontend that declared `table.v1`
/// but not `card.v1`: two columns `item` and `value`, a row for the
/// headline, then each block's rows, cut to `CARD_TABLE_PROJECTION_ROWS`.
/// Every cell is within `CELL_MAX`; the result passes `table.v1`'s checks.
pub fn card_table(card: &CardSpec) -> TableSpec {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut push = |item: &str, value: String| {
        rows.push(vec![cut(item, lim::CELL_MAX), cut(&value, lim::CELL_MAX)]);
    };
    if let Some(headline) = &card.headline {
        let mut value = value_words(&headline.value, headline.unit.as_deref());
        if let Some(delta) = headline.delta {
            let unit = headline.delta_unit.as_deref().or(headline.unit.as_deref());
            let sign = if delta > 0.0 { "+" } else { "" };
            value.push_str(&format!(
                " ({sign}{})",
                with_unit(&format_panel_number(delta), unit)
            ));
        }
        push(headline.caption.as_deref().unwrap_or(&card.title), value);
    }
    for block in &card.blocks {
        match block {
            PanelBlock::Text(text) => push("text", text.text.clone()),
            PanelBlock::Stats(stats) => {
                for tile in &stats.tiles {
                    push(&tile.label, value_words(&tile.value, tile.unit.as_deref()));
                }
            }
            PanelBlock::List(list) => {
                for row in &list.rows {
                    let value = match (&row.value, &row.detail, row.state) {
                        (Some(value), _, _) => value_words(value, row.unit.as_deref()),
                        (None, Some(detail), _) => detail.clone(),
                        (None, None, Some(state)) => state.as_str().to_string(),
                        (None, None, None) => String::new(),
                    };
                    push(&row.label, value);
                }
                if let Some(more) = list.more.filter(|more| *more > 0) {
                    push("more", format!("and {more} more"));
                }
            }
            PanelBlock::Chart(chart) => {
                for series in &chart.series {
                    let last = series.values.last().copied().unwrap_or_default();
                    push(
                        &series.label,
                        with_unit(&format_panel_number(last), chart.unit.as_deref()),
                    );
                }
            }
            PanelBlock::Table(table) => {
                if let Some(phases) = timing::phases(table) {
                    let occupied = phases.len() + usize::from(card.headline.is_some());
                    if let Some((line, more)) =
                        timing::finding(&card.summary, occupied).filter(|_| card.blocks.len() == 1)
                    {
                        push("Finding", line.to_owned());
                        if let Some(more) = more {
                            push("Continued", more.to_owned());
                        }
                    }
                    for phase in phases {
                        push(phase.name, phase.compact());
                    }
                    continue;
                }
                for row in &table.rows {
                    let item = row.first().map_or("", String::as_str);
                    push(
                        item,
                        row.iter().skip(1).cloned().collect::<Vec<_>>().join(" · "),
                    );
                }
            }
            PanelBlock::Heatmap(heatmap) => push(
                heatmap.title.as_deref().unwrap_or("grid"),
                format!("{} by {}", heatmap.y_labels.len(), heatmap.x_labels.len()),
            ),
            PanelBlock::Timeline(timeline) => {
                for item in &timeline.items {
                    push(&item.at, item.label.clone());
                }
            }
            PanelBlock::Progress(progress) => {
                for step in &progress.steps {
                    push(&step.label, step.state.as_str().to_string());
                }
            }
            PanelBlock::Status(status) => {
                for item in &status.items {
                    let value = match &item.value {
                        Some(value) => {
                            format!("{} · {}", item.state.as_str(), value_words(value, None))
                        }
                        None => item.state.as_str().to_string(),
                    };
                    push(&item.label, value);
                }
            }
            PanelBlock::Compare(compare) => {
                for row in &compare.rows {
                    push(
                        &row.label,
                        format!(
                            "{} → {}",
                            format_panel_number(row.a),
                            with_unit(&format_panel_number(row.b), compare.unit.as_deref())
                        ),
                    );
                }
            }
            PanelBlock::Breakdown(breakdown) => {
                for part in &breakdown.parts {
                    push(
                        &part.label,
                        with_unit(&format_panel_number(part.value), breakdown.unit.as_deref()),
                    );
                }
            }
            PanelBlock::Forecast(forecast) => {
                for day in &forecast.days {
                    push(
                        &day.label,
                        format!(
                            "{} / {}, {}",
                            format_panel_number(day.high),
                            with_unit(&format_panel_number(day.low), Some(&forecast.unit)),
                            day.sky.as_str()
                        ),
                    );
                }
            }
            PanelBlock::Template(template) => push("panel", template.text.clone()),
        }
    }
    rows.truncate(lim::CARD_TABLE_PROJECTION_ROWS);
    TableSpec {
        columns: vec!["item".to_string(), "value".to_string()],
        rows,
    }
}

/// Replaces every block whose kind a frontend did not declare with a
/// `text.v1` block holding the block's one-line text (`text.v1` itself is
/// never replaced: every card client draws it). Returns how many blocks were
/// degraded.
pub fn degrade_card(card: &mut CardSpec, declared: &[PanelBlockKind]) -> usize {
    if !declared.contains(&PanelBlockKind::Table) {
        if let Some(count) = crate::ReplyTiming::compact(card) {
            return count;
        }
    }
    let mut degraded = 0;
    let only_block = card.blocks.len() == 1;
    for block in &mut card.blocks {
        let kind = block.kind();
        if kind == PanelBlockKind::Text || declared.contains(&kind) {
            continue;
        }
        let text = match block {
            PanelBlock::Table(table) if only_block && timing::phases(table).is_some() => {
                card.summary.clone()
            }
            _ => panel_block_text(block),
        };
        *block = PanelBlock::Text(TextBlock { text });
        degraded += 1;
    }
    degraded
}

// the projections stay within their bounds and never speak a hex
// token a hex-free card did not carry (`spoken_hex_token` is crate-private,
// so the check lives here; the goldens are read from the fixture folder).

#[cfg(test)]
#[path = "panel_card_tests.rs"]
mod tests;
