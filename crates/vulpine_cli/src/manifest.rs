//! The `tool.toml` manifest (tool.v1) and its lint.
//!
//! A port of the gateway's TypeScript lint (`tool_manifest.ts`), rule for rule and with the same rule names. That
//! lint is the reference: both are held to one lint corpus in tests/fixtures (one folder per rule, each with
//! an `expect.json` naming the rule it must trip), so they cannot drift. Lengths are counted in UTF-16 units, as
//! JavaScript's `String.length` counts them.

use std::fmt;

use toml::Value;

pub const MANIFEST_SCHEMA: &str = "vulpine.tool.v1";
pub const HANDLER_KINDS: [&str; 4] = ["native", "pi_extension", "mcp", "cli"];
pub const ARG_TYPES: [&str; 7] = [
    "string", "integer", "number", "boolean", "enum", "list", "object",
];
/// The eight shared actions (tool_v1.ts `TOOL_V1_ACTIONS`), in their order.
pub const TOOL_V1_ACTIONS: [&str; 8] = [
    "list", "get", "search", "create", "update", "delete", "act", "watch",
];
/// The actions that change state (tool_v1.ts `TOOL_V1_WRITES`).
pub const TOOL_V1_WRITES: [&str; 5] = ["create", "update", "delete", "act", "watch"];
/// What a manifest's `requires` may name. `gateway`: it works only on the gateway's pi.
/// `tcc:<grant>` and `model:<id>` stay reserved; `host:<name>` comes from the egress list, never from this field.
pub const REQUIRES: [&str; 1] = ["gateway"];

/// The closed capability set (catalog_provenance.ts `CAPABILITIES`).
pub const CAPABILITIES: [&str; 8] = [
    "agents",
    "files",
    "house",
    "memory",
    "messaging",
    "network",
    "screen",
    "write",
];
pub const PURPOSE_MAX: usize = 100;
pub const GUIDE_MAX_BYTES: usize = 16 * 1024;
pub const STRING_MAX_CEILING: f64 = 16.0 * 1024.0;
pub const LIST_MAX_CEILING: f64 = 256.0;
/// Receipt field names that would carry content (a receipt holds no query, page text, URL or path).
pub(crate) const CONTENT_FIELDS: [&str; 12] = [
    "query", "text", "body", "content", "message", "url", "path", "title", "summary", "script",
    "words", "prompt",
];

/// An action's approval class (catalog_provenance.ts `APPROVALS`), ordered from the most lenient.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Approval {
    Free,
    ConfirmBeforeWrite,
    AlwaysAsk,
}

impl Approval {
    pub const ALL: [&'static str; 3] = ["free", "confirm_before_write", "always_ask"];

    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "free" => Some(Self::Free),
            "confirm_before_write" => Some(Self::ConfirmBeforeWrite),
            "always_ask" => Some(Self::AlwaysAsk),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        Self::ALL[self as usize]
    }
}

/// One argument's type and bounds. Numbers are JavaScript numbers (f64), as the TypeScript side reads them.
#[derive(Clone, Debug, PartialEq)]
pub enum ArgType {
    String { max: f64, min: Option<f64> },
    Integer { min: f64, max: f64 },
    Number { min: f64, max: f64 },
    Boolean,
    Enum { values: Vec<String> },
    List { of: Box<ArgSpec>, max_items: f64 },
    Object { fields: Vec<(String, ArgSpec)> },
}

impl ArgType {
    pub fn name(&self) -> &'static str {
        match self {
            Self::String { .. } => "string",
            Self::Integer { .. } => "integer",
            Self::Number { .. } => "number",
            Self::Boolean => "boolean",
            Self::Enum { .. } => "enum",
            Self::List { .. } => "list",
            Self::Object { .. } => "object",
        }
    }
}

/// A compiled argument spec.
#[derive(Clone, Debug, PartialEq)]
pub struct ArgSpec {
    pub ty: ArgType,
    pub required: bool,
    pub doc: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ManifestAction {
    pub summary: String,
    pub approval: Approval,
    /// The declared arguments in manifest order, then `op` (from `ops`) and `what` (from `views`).
    pub args: Vec<(String, ArgSpec)>,
    pub ops: Option<Vec<String>>,
    pub views: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Handler {
    pub kind: String,
    pub exec: Option<String>,
    pub timeout_ms: Option<f64>,
    pub env: Option<Vec<String>>,
    pub dialect: Option<String>,
    pub digest: Option<String>,
}

/// A manifest that passed its lint: what the runtime and the kit read.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolManifest {
    pub name: String,
    pub version: String,
    pub purpose: String,
    pub tags: Vec<String>,
    pub latency_budget_ms: f64,
    pub guide: Option<String>,
    pub guide_pinned: bool,
    /// The manifest's own `requires`, deduplicated in manifest order (empty when it names none).
    pub requires: Vec<String>,
    /// Gateway feature tag(s) required before the gateway offers this tool on `--tools`.
    pub requires_gateway_feature: Vec<String>,
    /// Outside program(s) this tool wraps (`semble`), deduplicated; empty for a core tool. A tool that names one is
    /// an optional add-on: the tool door answers it a typed refusal and the probe after an install skips it.
    pub optional_addon: Vec<String>,
    pub extra_actions: Vec<(String, String)>,
    pub handler: Handler,
    pub capabilities: Vec<String>,
    pub egress: Vec<String>,
    pub receipt_fields: Vec<String>,
    pub error_codes: Vec<String>,
    /// The actions in manifest order.
    pub actions: Vec<(String, ManifestAction)>,
    /// The strictest action's approval: the tool-level class enforced in v1.
    pub approval: Approval,
}

impl ToolManifest {
    pub fn action(&self, name: &str) -> Option<&ManifestAction> {
        self.actions.iter().find(|(n, _)| n == name).map(|(_, a)| a)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
        }
    }
}

/// One lint line: a named rule and a message.
#[derive(Clone, Debug, PartialEq)]
pub struct Lint {
    pub severity: Severity,
    pub rule: &'static str,
    pub message: String,
}

impl fmt::Display for Lint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {}: {}",
            self.severity.as_str(),
            self.rule,
            self.message
        )
    }
}

/// One manifest's lint: the compiled manifest when no rule fails with an error, and every line either way.
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    pub manifest: Option<ToolManifest>,
    pub lint: Vec<Lint>,
}

impl Verdict {
    pub fn errors(&self) -> impl Iterator<Item = &Lint> {
        self.lint.iter().filter(|l| l.severity == Severity::Error)
    }
}

/// The guide file a manifest names, as the caller read it.
#[derive(Clone, Debug, PartialEq)]
pub enum GuideText {
    /// The manifest names no guide.
    NotNamed,
    /// The manifest names a guide that is not in its folder (or cannot be read).
    Missing,
    Text(String),
}

// ---------------------------------------------------------------------------------------------------------------
// Small predicates (the TypeScript regexes, by hand).
// ---------------------------------------------------------------------------------------------------------------

/// `^[a-z][a-z0-9_]{min-1,max-1}$`.
fn snake(word: &str, min: usize, max: usize) -> bool {
    let mut chars = word.chars();
    let first_ok = chars.next().is_some_and(|c| c.is_ascii_lowercase());
    first_ok
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && (min..=max).contains(&word.len())
}

pub(crate) fn is_tool_name(word: &str) -> bool {
    snake(word, 2, 64)
}
pub(crate) fn is_arg_name(word: &str) -> bool {
    snake(word, 1, 48)
}
pub(crate) fn is_code(word: &str) -> bool {
    snake(word, 2, 48)
}

/// `^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$`, answering the three parts.
pub fn parse_semver(version: &str) -> Option<(u64, u64, u64)> {
    let parts: Vec<&str> = version.split('.').collect();
    let [a, b, c] = parts.as_slice() else {
        return None;
    };
    let part = |p: &str| -> Option<u64> {
        let digits = !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
        let no_lead = p == "0" || !p.starts_with('0');
        if digits && no_lead {
            p.parse().ok()
        } else {
            None
        }
    };
    Some((part(a)?, part(b)?, part(c)?))
}

pub(crate) fn is_digest(word: &str) -> bool {
    word.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

pub(crate) fn is_host(word: &str) -> bool {
    (1..=120).contains(&word.len())
        && word
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
}

/// JavaScript's `String.length`.
pub fn js_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// JavaScript's `String.prototype.trim`.
pub(crate) fn js_trim(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

/// A string as a JSON literal (`JSON.stringify` of a string).
pub(crate) fn js_json(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

pub(crate) fn dedupe(items: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(items.len());
    for item in items {
        if !out.contains(item) {
            out.push(item.clone());
        }
    }
    out
}

/// A TOML value as JSON (for messages, and for the golden calls' args).
pub fn toml_to_json(value: &Value) -> serde_json::Value {
    match value {
        Value::String(s) => serde_json::Value::String(s.clone()),
        Value::Integer(i) => serde_json::Value::from(*i),
        Value::Float(f) => crate::price::js_number(*f),
        Value::Boolean(b) => serde_json::Value::Bool(*b),
        Value::Datetime(d) => serde_json::Value::String(d.to_string()),
        Value::Array(items) => serde_json::Value::Array(items.iter().map(toml_to_json).collect()),
        Value::Table(t) => serde_json::Value::Object(
            t.iter()
                .map(|(k, v)| (k.clone(), toml_to_json(v)))
                .collect(),
        ),
    }
}

/// The top-level `guide` file name a manifest's text names, when it parses and names one.
pub fn guide_name(text: &str) -> Option<String> {
    let table: toml::Table = toml::from_str(text).ok()?;
    match table.get("guide") {
        Some(Value::String(name)) => Some(name.clone()),
        _ => None,
    }
}

/// Whether a guide name stays inside the manifest's folder (catalog_manifest.ts: `^[A-Za-z0-9._-]+$`).
pub fn guide_name_is_local(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-')
}

pub use crate::lint::{lint_table, lint_text};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn predicates_match_the_typescript_regexes() {
        assert!(
            is_tool_name("pi_x")
                && !is_tool_name("p")
                && !is_tool_name("Pi_x")
                && !is_tool_name("9x")
        );
        assert!(is_arg_name("a") && !is_arg_name("a-b"));
        assert!(!is_code("a") && is_code("ab"));
        assert_eq!(parse_semver("1.10.0"), Some((1, 10, 0)));
        assert_eq!(parse_semver("01.0.0"), None);
        assert_eq!(parse_semver("1.0"), None);
        assert!(is_digest(&format!("sha256:{}", "a".repeat(64))) && !is_digest("sha256:A"));
        assert_eq!(js_len("é😀"), 3);
    }

    #[test]
    fn a_toml_syntax_error_is_the_shape_rule() {
        let verdict = lint_text("name = ", None, &GuideText::NotNamed);
        assert_eq!(verdict.lint[0].rule, "manifest_shape");
    }
}
