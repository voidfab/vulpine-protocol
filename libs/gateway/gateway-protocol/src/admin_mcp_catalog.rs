//! The MCP catalog. Which MCP servers the voice brain has, the tools each one gives it, whether each tool
//! is on (by loadout, after the Admin's tool switches), whether the server has answered on the brain's host, and the
//! usage ledger's calls and failures. Read-only. The Admin's Tools section shows it (`GetMcpCatalog`); the brain
//! reads the same rows through `brain_vulpine_report {topic: tools}`.
//!
//! The servers and tools are the embedded tool catalog's MCP rows (the brain's catalog, generated from the
//! loadouts and the MCP profiles under the brain's catalog); "answered" is pi-mcp-adapter's own
//! tool-list cache on the brain's host (`mcp-cache.json` in pi's agent folder: names and a time only, never a
//! description or a schema). Names, closed words and counts only: never a url path, a header, a socket path or a
//! credential. Wire names never contain "token": the Admin socket's sanitizer rewrites any key or value that does.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// The most servers one answer carries.
pub const MCP_CATALOG_SERVERS_MAX: usize = 32;
/// The most tools one server row carries.
pub const MCP_CATALOG_TOOLS_MAX: usize = 64;
/// The most loadout names one tool row lists in each of its three lists.
pub const MCP_CATALOG_LOADOUTS_MAX: usize = 16;
/// A server, tool or loadout name's bound (characters).
pub const MCP_CATALOG_NAME_MAX: usize = 64;
/// An endpoint's bound (`127.0.0.1:7806`).
pub const MCP_CATALOG_ENDPOINT_MAX: usize = 64;
/// `transport`'s closed words: a plain url, a url the brain host's env file holds (never shown), a local socket, a
/// spawned process.
pub const MCP_TRANSPORTS: [&str; 5] = ["http", "http_env", "socket", "stdio", "unknown"];
/// `state`'s closed words: `ready` (on, and its last tool list carried every tool the profile names), `partial` (its
/// last list lacks a named tool), `not_seen` (no tool list from it on the brain's host: its env is unset there, it is
/// down, or the brain never started it), `off` (every tool switched off in every loadout), `unknown` (the list cache
/// could not be read).
pub const MCP_SERVER_STATES: [&str; 5] = ["ready", "partial", "not_seen", "off", "unknown"];
/// `tool_lists`' closed words: the brain host's tool-list cache was `read`, is `absent` or is `unreadable`.
pub const MCP_TOOL_LISTS: [&str; 3] = ["read", "absent", "unreadable"];
/// `usage`'s closed words (the Direct verbs card's).
pub const MCP_USAGE_WORDS: [&str; 3] = ["on", "off", "unavailable"];

/// One tool an MCP server gives the brain.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminMcpTool {
    /// The name the brain calls (`<server>_<tool>`, `fox9docs_search_docs`).
    pub tool: String,
    /// The server's own name for it (`search_docs`).
    pub mcp_name: String,
    /// The catalog's declared risk (`read`, `local_write`, `external`, `destructive`).
    pub risk: String,
    /// Loadouts where the brain has it (on or deferred).
    pub on_in: Vec<String>,
    /// Loadouts that allow it but where the Admin switched it off.
    pub off_in: Vec<String>,
    /// Loadouts where it is deferred (callable, found through tool search); each is also in `on_in`.
    pub deferred_in: Vec<String>,
    /// Whether the server's last tool list carried it; absent when no list was read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub offered: Option<bool>,
    /// Calls in the last 30 days (the usage ledger; 0 when it is off).
    pub calls_30d: u32,
    /// Calls that failed in the last 30 days.
    pub failed_30d: u32,
    /// The last call (Unix ms); absent when it has not run in the ledger's days.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_used_ms: Option<AdminDecimalU64>,
    /// The median call time over 30 days (the ledger's coarse bucket bound).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub p50_ms: Option<AdminDecimalU64>,
}

/// One MCP server.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminMcpServer {
    /// The profile's server name (`moraine`, `fox9docs`, `homeha`).
    pub server: String,
    /// `http`, `http_env`, `socket`, `stdio` or `unknown`.
    pub transport: String,
    /// `host:port` for a plain `http` server; absent otherwise (a socket path or an env-held url is never shown).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub endpoint: Option<String>,
    /// `ready`, `partial`, `not_seen`, `off` or `unknown`.
    pub state: String,
    /// When the server's last tool list was taken on the brain's host (Unix ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub answered_at_ms: Option<AdminDecimalU64>,
    /// How many tools that list carried (the profile may give the brain fewer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub offered_count: Option<u32>,
    /// The tools the brain gets from it, sorted by name.
    pub tools: Vec<AdminMcpTool>,
    /// The tools' calls and failures over 30 days, summed, and the newest call.
    pub calls_30d: u32,
    pub failed_30d: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_used_ms: Option<AdminDecimalU64>,
}

/// The MCP catalog card.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminMcpCatalog {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// The usage ledger's state: `on`, `off` or `unavailable`.
    pub usage: String,
    /// The brain host's tool-list cache: `read`, `absent` or `unreadable`.
    pub tool_lists: String,
    /// The tools the catalog lists that are not MCP (the brain's own and its extensions'), for the totals line.
    pub other_tools: u32,
    /// Sorted by server name.
    pub servers: Vec<AdminMcpServer>,
}

/// A server, tool or loadout name: 1 to 64 of `[A-Za-z0-9_.-]`.
pub fn mcp_catalog_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= MCP_CATALOG_NAME_MAX
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn endpoint_ok(endpoint: &str) -> bool {
    !endpoint.is_empty()
        && endpoint.len() <= MCP_CATALOG_ENDPOINT_MAX
        && endpoint
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | ':' | '-' | '[' | ']'))
}

fn names_ok(names: &[String]) -> bool {
    names.len() <= MCP_CATALOG_LOADOUTS_MAX && names.iter().all(|name| mcp_catalog_name_ok(name))
}

/// One tool row within its bounds.
pub fn mcp_tool_ok(tool: &AdminMcpTool) -> bool {
    mcp_catalog_name_ok(&tool.tool)
        && mcp_catalog_name_ok(&tool.mcp_name)
        && mcp_catalog_name_ok(&tool.risk)
        && names_ok(&tool.on_in)
        && names_ok(&tool.off_in)
        && names_ok(&tool.deferred_in)
        && tool.failed_30d <= tool.calls_30d
}

/// The card's bounds: the closed words, every name and endpoint, and the row counts. `Err` names the first field out
/// of bounds.
pub fn validate_mcp_catalog(card: &AdminMcpCatalog) -> Result<(), String> {
    if !MCP_USAGE_WORDS.contains(&card.usage.as_str()) {
        return Err("usage".to_string());
    }
    if !MCP_TOOL_LISTS.contains(&card.tool_lists.as_str()) {
        return Err("tool_lists".to_string());
    }
    if card.servers.len() > MCP_CATALOG_SERVERS_MAX {
        return Err("servers".to_string());
    }
    for (index, server) in card.servers.iter().enumerate() {
        let at = |field: &str| format!("servers.{index}.{field}");
        if !mcp_catalog_name_ok(&server.server) {
            return Err(at("server"));
        }
        if !MCP_TRANSPORTS.contains(&server.transport.as_str()) {
            return Err(at("transport"));
        }
        if server.endpoint.as_deref().is_some_and(|e| !endpoint_ok(e)) {
            return Err(at("endpoint"));
        }
        if !MCP_SERVER_STATES.contains(&server.state.as_str()) {
            return Err(at("state"));
        }
        if server.tools.len() > MCP_CATALOG_TOOLS_MAX {
            return Err(at("tools"));
        }
        if server.failed_30d > server.calls_30d {
            return Err(at("failed_30d"));
        }
        for (tool_index, tool) in server.tools.iter().enumerate() {
            if !mcp_tool_ok(tool) {
                return Err(at(&format!("tools.{tool_index}")));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(name: &str) -> AdminMcpTool {
        AdminMcpTool {
            tool: format!("fox9docs_{name}"),
            mcp_name: name.to_string(),
            risk: "external".to_string(),
            on_in: vec!["default".to_string()],
            off_in: Vec::new(),
            deferred_in: Vec::new(),
            offered: Some(true),
            calls_30d: 3,
            failed_30d: 1,
            last_used_ms: Some(5_u64.into()),
            p50_ms: None,
        }
    }

    fn card() -> AdminMcpCatalog {
        AdminMcpCatalog {
            protocol_version: 6,
            observed_at_ms: 9_u64.into(),
            usage: "on".to_string(),
            tool_lists: "read".to_string(),
            other_tools: 81,
            servers: vec![AdminMcpServer {
                server: "fox9docs".to_string(),
                transport: "http".to_string(),
                endpoint: Some("127.0.0.1:7806".to_string()),
                state: "ready".to_string(),
                answered_at_ms: Some(4_u64.into()),
                offered_count: Some(3),
                tools: vec![tool("search_docs")],
                calls_30d: 3,
                failed_30d: 1,
                last_used_ms: Some(5_u64.into()),
            }],
        }
    }

    #[test]
    fn a_card_within_its_bounds_passes_and_each_breach_is_named() {
        assert_eq!(validate_mcp_catalog(&card()), Ok(()));
        let mut bad = card();
        bad.usage = "maybe".to_string();
        assert_eq!(validate_mcp_catalog(&bad), Err("usage".to_string()));
        let mut bad = card();
        bad.servers[0].state = "up".to_string();
        assert_eq!(
            validate_mcp_catalog(&bad),
            Err("servers.0.state".to_string())
        );
        let mut bad = card();
        bad.servers[0].endpoint = Some("127.0.0.1:7806/docs/mcp".to_string());
        assert_eq!(
            validate_mcp_catalog(&bad),
            Err("servers.0.endpoint".to_string())
        );
        let mut bad = card();
        bad.servers[0].tools[0].tool = "fox9docs search".to_string();
        assert_eq!(
            validate_mcp_catalog(&bad),
            Err("servers.0.tools.0".to_string())
        );
        let mut bad = card();
        bad.servers[0].tools[0].failed_30d = 4;
        assert_eq!(
            validate_mcp_catalog(&bad),
            Err("servers.0.tools.0".to_string())
        );
    }

    #[test]
    fn no_wire_name_says_token() {
        let wire = serde_json::to_string(&card()).unwrap();
        assert!(!wire.to_ascii_lowercase().contains("token"), "{wire}");
    }
}
