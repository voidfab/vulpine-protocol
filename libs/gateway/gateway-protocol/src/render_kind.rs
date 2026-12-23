//! The render frame's kinds (answer-card.v1's addendum of 2026-10-14), moved out of lib.rs whole
//! (the rust-file-size ratchet).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

// ---------------------------------------------------------------------------
// The render frame (answer-card.v1's addendum of 2026-10-14).
// A versioned, closed registry of visual component kinds: the model and the
// gateway SELECT a kind and fill its typed body; the frontend owns the
// drawing. The enum is the single source of truth — a frontend declares the
// ids it can draw (`FrontendCapabilities::render_kinds`), its renderer
// registry is tested against `RenderComponentKind::ALL`, and an unknown id
// fails to deserialize here.

/// A render component kind, by versioned id. A new kind (or a new version of
/// one) is a new variant; a version is never changed in place.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub enum RenderComponentKind {
    /// Bars, one per series (`values`), grouped when a series has several.
    #[serde(rename = "bar.v1")]
    Bar,
    /// A small inline trend line without axes.
    #[serde(rename = "sparkline.v1")]
    Sparkline,
    /// Rows of plain-text cells under column headers.
    #[serde(rename = "table.v1")]
    Table,
    /// A line chart with axes.
    #[serde(rename = "line.v1")]
    Line,
    /// A grid of values, one cell per (row, column),
    /// colored by value (the theme owns the scale). Never downsampled; the
    /// cell count is bounded instead.
    #[serde(rename = "heatmap.v1")]
    Heatmap,
    /// See docs/contracts/panel-card.v1.md: one constrained composite —
    /// a header, a headline number, one to four typed blocks
    /// (`PanelBlockKind`), a footer note — with a spoken one-line `summary`.
    /// Its body is a `CardSpec`; never downsampled as a whole (its line,
    /// area and step chart blocks are).
    #[serde(rename = "card.v1")]
    Card,
    /// See docs/contracts/visual.v1.md: a script visual — a
    /// sandboxed Luau program whose view is a `ui.*` tree (layout, text,
    /// stats, tables, charts, controls, canvases, 3D scenes, Shadertoy-style
    /// shaders) that a frontend draws in its own theme. Its body is a
    /// `VisualSpec`; the gateway dry-runs the script before relay, and a
    /// frontend that declared `card.v1` but not this kind gets the visual's
    /// card projection (`visual_card`). Never downsampled.
    #[serde(rename = "visual.v1")]
    Visual,
    /// See docs/contracts/file.v1.md: a file the gateway shows from
    /// its own disk (an image, a PDF, a text, anything): its name, type, size
    /// and SHA-256 (`FileSpec`); a frontend that declared it fetches the bytes
    /// by hash (`file_fetch`), and one that declared `card.v1` but not this
    /// kind gets the file's card projection (`file_card`). Never downsampled.
    #[serde(rename = "file.v1")]
    File,
    /// See docs/contracts/page.v1.md: a web page the gateway names from its own registry
    /// (`[panels.pages]`): its name, title, summary and `https` URL (`PageSpec`). A frontend that declared it hosts
    /// the page in a sandboxed frame; one that declared `card.v1` but not this kind gets the page's card projection
    /// (`page_card`), which says the panel cannot show web pages. Never downsampled.
    #[serde(rename = "page.v1")]
    Page,
    /// A bounded list of external links, opened only by an explicit operator activation.
    #[serde(rename = "links.v1")]
    Links,
}

impl RenderComponentKind {
    /// Every kind, in registry order.
    pub const ALL: [Self; 10] = [
        Self::Bar,
        Self::Sparkline,
        Self::Table,
        Self::Line,
        Self::Heatmap,
        Self::Card,
        Self::Visual,
        Self::File,
        Self::Page,
        Self::Links,
    ];

    /// The wire id (`bar.v1`, ...).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bar => "bar.v1",
            Self::Sparkline => "sparkline.v1",
            Self::Table => "table.v1",
            Self::Line => "line.v1",
            Self::Heatmap => "heatmap.v1",
            Self::Card => "card.v1",
            Self::Visual => "visual.v1",
            Self::File => "file.v1",
            Self::Page => "page.v1",
            Self::Links => "links.v1",
        }
    }

    /// The kind with this wire id, if the registry has one.
    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == id)
    }

    /// Whether the kind's body is a `ChartSpec` (else a `TableSpec`, or a
    /// `HeatmapSpec` for `heatmap.v1`).
    pub const fn is_chart(self) -> bool {
        matches!(self, Self::Bar | Self::Sparkline | Self::Line)
    }

    /// Whether the gateway downsamples the kind's series (LTTB) before relay.
    pub const fn downsamples(self) -> bool {
        matches!(self, Self::Sparkline | Self::Line)
    }
}

/// The panel a running brain tool may put up, by its
/// shape, so a frontend draws that panel's skeleton while it loads: a
/// `card.v1` (a producer's own card, or one the brain composes), a chart
/// (a `bar.v1`, `line.v1` or `heatmap.v1` frame, or the report's chart
/// card) or a named web page (`page.v1`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PanelShape {
    Card,
    Chart,
    Page,
}
