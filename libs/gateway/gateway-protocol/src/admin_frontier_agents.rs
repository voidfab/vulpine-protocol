//! The Frontier agents card. One row per frontier agent declared in `agents.json`:
//! its subject and spoken label, whether it is linked (a live grant) or revoked, its last call, today's calls per
//! tool, its inbox depth and its open questions; plus whether the vulpine connector is serving. `Revoke` ends one
//! approval (a link id) at the gateway's agent door; `Answer` answers one open question. Counts, closed words, the
//! agent's own question text (bounded) and the operator's answer only: never a credential, a client id or a path.
//! Wire names never contain "token": the Admin socket's sanitizer rewrites any key or value that does.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// The most agents one card lists (`agents.json` declares at most 16).
pub const FRONTIER_AGENTS_MAX: usize = 16;
/// The most open questions one agent row carries.
pub const FRONTIER_ASKS_MAX: usize = 8;
/// A question's or an answer's bound (characters).
pub const FRONTIER_TEXT_MAX: usize = 500;
/// The connector's closed states: `serving` (it wrote its view in the last three minutes), `stale` (it did, but
/// longer ago), `not_running` (agents are declared, no view yet), `not_set_up` (no agent declared).
pub const FRONTIER_CONNECTOR_STATES: [&str; 4] = ["serving", "stale", "not_running", "not_set_up"];
/// The scopes a linked agent may hold; `where` (the operator's room in `vulpine_status`) is
/// granted only when the operator names it.
pub const FRONTIER_SCOPES: [&str; 6] = ["status", "announce", "show", "ask", "inbox", "where"];
/// (-1): how a linked agent reaches the connector: `http` (a grant over the web connector),
/// `stdio` (the operator's `link --local` approval, MCP over ssh), or `both`.
pub const FRONTIER_TRANSPORTS: [&str; 3] = ["http", "stdio", "both"];
/// The tools a call count may name (closed set).
pub const FRONTIER_TOOLS: [&str; 8] = [
    "vulpine_status",
    "vulpine_announce",
    // an agent asks the operator for attention by voice.
    "vulpine_request_attention",
    "vulpine_show",
    "vulpine_ask_operator",
    "vulpine_answers",
    "vulpine_inbox",
    "vulpine_result",
];

/// What the card asks. Each answers with the card (`FrontierAgents`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "op", rename_all = "snake_case")]
#[ts(export)]
pub enum AdminFrontierAgentsOp {
    List,
    /// End one approval: the agent's next call is refused `revoked` and its grants are dropped.
    Revoke {
        link_id: String,
    },
    /// Answer one open question; the agent reads it with `vulpine_answers`.
    Answer {
        ask_id: String,
        answer: String,
    },
}

/// One tool's calls today.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminFrontierToolCalls {
    pub tool: String,
    pub calls: u32,
}

/// One open question an agent asked.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminFrontierAsk {
    pub ask_id: String,
    /// The agent's words (untrusted, shown as text), with `?`, `#`, `<` and `>` taken out: the socket's sanitizer
    /// would blank the whole question for any of them.
    pub question: String,
    pub options: Vec<String>,
    pub asked_at_ms: AdminDecimalU64,
}

/// One frontier agent.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminFrontierAgent {
    /// `agent/<name>`.
    pub subject: String,
    /// What the house says before its lines.
    pub label: String,
    pub product: String,
    /// The tools' scopes it holds (`status`, `announce`, `show`, `ask`, `inbox`, and the opt-in `where`).
    pub scopes: Vec<String>,
    /// A live grant exists.
    pub linked: bool,
    /// Its approvals (one per link); `Revoke` names one.
    pub link_ids: Vec<String>,
    /// Every one of its approvals is revoked at the gateway.
    pub revoked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_call_ms: Option<AdminDecimalU64>,
    pub calls_today: Vec<AdminFrontierToolCalls>,
    pub inbox_depth: u32,
    pub open_asks: Vec<AdminFrontierAsk>,
    /// (-1): one of `FRONTIER_TRANSPORTS` when it is linked; absent from a connector that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub transport: Option<String>,
    /// (-1): when a stdio session of it last answered a call (the web connector's `served_ms` says nothing
    /// about an agent linked over ssh).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub stdio_seen_ms: Option<AdminDecimalU64>,
}

/// The Frontier agents card.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminFrontierAgents {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// `[agent_link] enabled` on the gateway.
    pub enabled: bool,
    /// One of `FRONTIER_CONNECTOR_STATES`.
    pub connector: String,
    /// When the connector last wrote its view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub served_ms: Option<AdminDecimalU64>,
    /// The public host the tunnel serves the connector on (no scheme: the socket's sanitizer refuses a URL), when
    /// one is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub public_host: Option<String>,
    pub agents: Vec<AdminFrontierAgent>,
}

fn text_ok(text: &str, max: usize) -> bool {
    text.chars().count() <= max && !text.chars().any(|c| c.is_control() && c != '\n')
}

fn id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

/// `agent/<name>`: lowercase letters, digits and dashes.
pub fn frontier_subject_ok(subject: &str) -> bool {
    subject.strip_prefix("agent/").is_some_and(|name| {
        !name.is_empty()
            && name.len() <= 32
            && name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    })
}

/// An op's bounds, checked before it reaches the socket.
pub fn validate_frontier_agents_op(op: &AdminFrontierAgentsOp) -> Result<(), String> {
    match op {
        AdminFrontierAgentsOp::List => Ok(()),
        AdminFrontierAgentsOp::Revoke { link_id } if id_ok(link_id) => Ok(()),
        AdminFrontierAgentsOp::Revoke { .. } => Err("link_id".to_string()),
        AdminFrontierAgentsOp::Answer { ask_id, answer } => {
            if !id_ok(ask_id) {
                return Err("ask_id".to_string());
            }
            if answer.trim().is_empty() || !text_ok(answer, FRONTIER_TEXT_MAX) {
                return Err("answer".to_string());
            }
            Ok(())
        }
    }
}

/// The card's bounds. `Err` names the first field out of bounds.
pub fn validate_frontier_agents(card: &AdminFrontierAgents) -> Result<(), String> {
    if !FRONTIER_CONNECTOR_STATES.contains(&card.connector.as_str()) {
        return Err("connector".to_string());
    }
    if card.public_host.as_deref().is_some_and(|host| {
        host.is_empty()
            || host.len() > 200
            || !host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
    }) {
        return Err("public_host".to_string());
    }
    if card.agents.len() > FRONTIER_AGENTS_MAX {
        return Err("agents".to_string());
    }
    for (index, agent) in card.agents.iter().enumerate() {
        let at = |field: &str| format!("agents.{index}.{field}");
        if !frontier_subject_ok(&agent.subject) {
            return Err(at("subject"));
        }
        if agent.label.is_empty() || !text_ok(&agent.label, 24) {
            return Err(at("label"));
        }
        if agent.product.is_empty() || !text_ok(&agent.product, 32) {
            return Err(at("product"));
        }
        if agent.scopes.len() > FRONTIER_SCOPES.len()
            || !agent
                .scopes
                .iter()
                .all(|s| FRONTIER_SCOPES.contains(&s.as_str()))
        {
            return Err(at("scopes"));
        }
        if agent.link_ids.len() > 32 || !agent.link_ids.iter().all(|id| id_ok(id)) {
            return Err(at("link_ids"));
        }
        if agent.calls_today.len() > FRONTIER_TOOLS.len()
            || !agent
                .calls_today
                .iter()
                .all(|row| FRONTIER_TOOLS.contains(&row.tool.as_str()))
        {
            return Err(at("calls_today"));
        }
        if agent
            .transport
            .as_deref()
            .is_some_and(|t| !FRONTIER_TRANSPORTS.contains(&t))
        {
            return Err(at("transport"));
        }
        if agent.open_asks.len() > FRONTIER_ASKS_MAX {
            return Err(at("open_asks"));
        }
        for ask in &agent.open_asks {
            if !id_ok(&ask.ask_id)
                || !text_ok(&ask.question, FRONTIER_TEXT_MAX)
                || ask.options.len() > 4
                || !ask.options.iter().all(|o| text_ok(o, 40))
            {
                return Err(at("open_asks"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ops_and_cards_are_bounded() {
        assert!(validate_frontier_agents_op(&AdminFrontierAgentsOp::List).is_ok());
        assert!(validate_frontier_agents_op(&AdminFrontierAgentsOp::Revoke {
            link_id: "a/b".into()
        })
        .is_err());
        assert!(validate_frontier_agents_op(&AdminFrontierAgentsOp::Answer {
            ask_id: "Q1".into(),
            answer: " ".into()
        })
        .is_err());
        let mut card = AdminFrontierAgents {
            protocol_version: 6,
            observed_at_ms: 1_u64.into(),
            enabled: true,
            connector: "serving".into(),
            served_ms: None,
            public_host: None,
            agents: vec![AdminFrontierAgent {
                subject: "agent/claude".into(),
                label: "Claude".into(),
                product: "claude".into(),
                scopes: vec!["status".into()],
                linked: true,
                link_ids: vec!["L1".into()],
                revoked: false,
                last_call_ms: None,
                calls_today: vec![AdminFrontierToolCalls {
                    tool: "vulpine_status".into(),
                    calls: 2,
                }],
                inbox_depth: 0,
                open_asks: Vec::new(),
                transport: Some("stdio".into()),
                stdio_seen_ms: Some(5_u64.into()),
            }],
        };
        assert_eq!(validate_frontier_agents(&card), Ok(()));
        card.agents[0].transport = Some("carrier pigeon".into());
        assert_eq!(
            validate_frontier_agents(&card),
            Err("agents.0.transport".into())
        );
        card.agents[0].transport = None;
        card.agents[0].calls_today[0].tool = "homectl".into();
        assert_eq!(
            validate_frontier_agents(&card),
            Err("agents.0.calls_today".into())
        );
        let json = serde_json::to_string(&card).unwrap();
        assert!(!json.to_lowercase().contains("token"));
    }
}
