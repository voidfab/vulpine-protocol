//! The manifest's types: `extension-pack.toml` (the source a pack's folder holds) and `extension-pack.json` (the
//! record `vulpine pack build` writes, the index lists and the gateway reads) share one shape. The source may also
//! name `from` per component (where its inline files live in the repo); the record never does.
//!
//! Every field defaults so a missing one becomes a named refusal from the validator rather than a parse error, and
//! every struct keeps the fields it does not know in `extra`, which the validator refuses one by one
//! (`unknown_field:<name>`): a v1 reader refuses an unknown field, as tool-pack.v1 does.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The schema line every manifest carries.
pub const SCHEMA: &str = "vulpine.extension-pack.v1";
/// The source file in a pack's folder.
pub const SOURCE_FILE: &str = "extension-pack.toml";
/// The record `vulpine pack build` writes.
pub const RECORD_FILE: &str = "extension-pack.json";

/// Fields a struct did not declare, in document order.
pub type Extra = BTreeMap<String, serde_json::Value>;

/// One extension pack.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExtensionPack {
    pub schema: String,
    pub id: String,
    pub version: String,
    pub title: String,
    pub summary: String,
    pub category: String,
    pub publisher: String,
    pub license: String,
    pub min_gateway: String,
    pub targets: Vec<String>,
    pub requires: Vec<String>,
    pub contracts: BTreeMap<String, String>,
    pub permissions: Permissions,
    pub depends: Vec<Depends>,
    pub steps: Steps,
    #[serde(rename = "component")]
    pub components: Vec<Component>,
    #[serde(flatten, skip_serializing)]
    pub extra: Extra,
}

/// `[permissions]`: what the pack may do once enabled.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Permissions {
    pub capabilities: Vec<String>,
    pub egress: Vec<String>,
    pub fetch_hosts: Vec<String>,
    pub approval: String,
    pub memory_peak_mb: u64,
    pub model_load: String,
    #[serde(flatten, skip_serializing)]
    pub extra: Extra,
}

/// `[[depends]]`: another pack this one needs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Depends {
    pub id: String,
    pub range: String,
    #[serde(flatten, skip_serializing)]
    pub extra: Extra,
}

/// `[steps]`: the gateway-owned steps a pack picks for each operation (design §5.2).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Steps {
    pub install: Vec<String>,
    pub enable: Vec<String>,
    pub remove: Vec<String>,
    #[serde(flatten, skip_serializing)]
    pub extra: Extra,
}

impl Steps {
    /// The phases with their steps, in the manifest's order.
    pub fn phases(&self) -> [(&'static str, &[String]); 3] {
        [
            ("install", &self.install),
            ("enable", &self.enable),
            ("remove", &self.remove),
        ]
    }
}

/// `[[component]]`: one thing the pack installs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Component {
    pub id: String,
    pub kind: String,
    pub contract: String,
    pub carrier: String,
    /// `inline` and `asset`: path to `sha256:<hex>` or `pending:ci` / `pending:owner`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<BTreeMap<String, String>>,
    /// `tool-pack`: the archive's file name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archive: Option<String>,
    /// `tool-pack`: the archive's sha256.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// `asset`: the total byte count.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// `asset` with a `reach:` source: the BLAKE3 root iroh-blobs verifies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blake3: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activate: Option<String>,
    /// Source only: the folder, relative to the pack's folder, its inline files are read from (components
    /// stay where they live). The record never carries it.
    #[serde(skip_serializing)]
    pub from: Option<String>,
    #[serde(flatten, skip_serializing)]
    pub extra: Extra,
}

impl Component {
    pub fn local_only(&self) -> bool {
        self.local_only == Some(true)
    }
}

impl ExtensionPack {
    /// Parse `extension-pack.toml`.
    pub fn from_toml(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|e| e.message().to_string())
    }

    /// Parse `extension-pack.json`.
    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        serde_json::from_slice(bytes).map_err(|e| e.to_string())
    }
}
