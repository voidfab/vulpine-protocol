use super::*;

/// Why a render body was refused before relay (a closed set; the trace and
/// the Admin name it, never the body).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum RenderRefusal {
    /// The body is not the kind's shape (a table for a chart kind, or a
    /// series with both or neither of `points` / `values`, or points on a
    /// bar).
    ShapeMismatch,
    /// No series, no columns, or an empty series.
    Empty,
    /// More series, values, points, columns or rows than the kind allows,
    /// or a row wider or narrower than `columns`.
    OverLimit,
    /// A text field is empty where required, too long, or carries markup
    /// (`<`) or a control character.
    BadText,
    /// A value is NaN or infinite.
    NotFinite,
    /// `ttl_ms` outside 5 000..=600 000, or a bad render id.
    BadEnvelope,
}

impl RenderRefusal {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ShapeMismatch => "shape_mismatch",
            Self::Empty => "empty",
            Self::OverLimit => "over_limit",
            Self::BadText => "bad_text",
            Self::NotFinite => "not_finite",
            Self::BadEnvelope => "bad_envelope",
        }
    }
}
