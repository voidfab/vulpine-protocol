//! (and "an Admin self-lookup that lists supported but disabled features"): the
//! setup census. One row per connector, grant and integration vulpine ships (the grant holder and the calendar, file
//! access, Home Assistant, the cameras, the room speakers, the fleet and its links, the notify topic, the puck, the
//! decision model, the provider feeds, tool search, ...) with its state (`ok`, `not_set_up`, `degraded` or `off`) and,
//! for every row that is not `ok`, the ONE next step; and every config switch that ships and is off, with what turning
//! it on does (the key's own doc comment). Read-only.
//!
//! The gateway builds it from what it already holds: the Health rows (their state and their repair line; no new
//! probe), the effective config and the config's own schema. The Admin's Setup section shows it (`GetSetupCensus`);
//! the brain reads the same census through `brain_vulpine_report {topic: setup | features}`. Wire names never contain
//! "token": the Admin socket's sanitizer rewrites any key or value that does.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// The most census rows one answer carries.
pub const SETUP_CENSUS_ROWS_MAX: usize = 64;
/// The most disabled switches one answer carries (the rest are counted in `disabled_omitted`).
pub const SETUP_CENSUS_DISABLED_MAX: usize = 240;
/// The most Health rows one census row names.
pub const SETUP_CENSUS_ROW_IDS_MAX: usize = 8;
/// A row id, family or config path bound (characters).
pub const SETUP_CENSUS_NAME_MAX: usize = 96;
/// A spoken name's bound (`Home Assistant`).
pub const SETUP_CENSUS_LABEL_MAX: usize = 48;
/// A reason's or a next step's bound (characters).
pub const SETUP_CENSUS_TEXT_MAX: usize = 240;
/// A switch description's bound (characters).
pub const SETUP_CENSUS_DESCRIPTION_MAX: usize = 400;
/// `state`'s closed words: `ok` (set up and healthy), `not_set_up` (on, but never seen or missing its setup),
/// `degraded` (set up, and a Health row says it is not healthy) and `off` (its config switch is off).
pub const SETUP_STATES: [&str; 4] = ["ok", "not_set_up", "degraded", "off"];
/// (connector.v1): the most connectors one census carries.
pub const SETUP_CONNECTIONS_MAX: usize = 32;
/// The most tools one connector unlocks.
pub const SETUP_CONNECTION_TOOLS_MAX: usize = 8;
/// The most "Show me how" steps one connector carries.
pub const SETUP_CONNECTION_STEPS_MAX: usize = 10;
/// One step's bound (characters): a README list item, cut at a word.
pub const SETUP_CONNECTION_STEP_MAX: usize = 480;
/// The guide's bound (characters): a repo-relative Markdown path.
pub const SETUP_CONNECTION_GUIDE_MAX: usize = 160;
/// The most facts one connector carries; a fact's label is a label's bound, what it says a
/// reason's (`SETUP_CENSUS_LABEL_MAX`, `SETUP_CENSUS_TEXT_MAX`).
pub const SETUP_CONNECTION_FACTS_MAX: usize = 6;
/// `kind`'s closed words for a disabled switch: `feature` (a section's `enabled` switch: a whole capability) or
/// `option` (any other on/off key).
pub const SETUP_SWITCH_KINDS: [&str; 2] = ["feature", "option"];

/// One connector, grant or integration.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSetupRow {
    /// The census's closed id (`home_assistant`, `calendar`, `tool_search`).
    pub id: String,
    /// The group it is shown under (`grants`, `home`, `fleet`, `brain`, `models`, `notify`, `devices`, `files`).
    pub family: String,
    /// Its name in words (`Home Assistant`).
    pub label: String,
    /// `ok`, `not_set_up`, `degraded` or `off`.
    pub state: String,
    /// Why, in plain words (`switched off in the gateway config`, `never seen since the gateway started`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub why: Option<String>,
    /// The one next step, in plain words (no command, no path, no address); absent when the row is `ok`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub next_step: Option<String>,
    /// The first unhealthy Health row's own repair line, as the Health section shows it (it may name a command).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub repair: Option<String>,
    /// The config switch that turns it on (`home_bridge.enabled`), when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub switch: Option<String>,
    /// The Health rows it was read from (`adapter.homectl`).
    pub health_rows: Vec<String>,
}

/// One config switch that ships and is off.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDisabledSwitch {
    /// The config path (`calls.enabled`).
    pub path: String,
    /// Its section (`calls`; `` for a top-level key).
    pub section: String,
    /// `feature` (a section's `enabled`) or `option`.
    pub kind: String,
    /// What turning it on does: the key's own doc comment.
    pub description: String,
    /// The section's doc comment, cut (a feature switch only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub summary: Option<String>,
}

/// (docs/contracts/connector.v1.md): one connector, a third-party account linked on the gateway's
/// host (WhatsApp, Gmail, the Dot). It joins the census row with the same `id`, which carries its state, why and
/// next step; this adds what connecting it unlocks, the one action, and the "Show me how" steps read from the README
/// that walks it. The Admin's Setup section and the Glyph's welcome window draw one row per connection, so a
/// connector registered in the gateway shows in both with no list in either UI.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSetupConnection {
    /// The census row it joins (`whatsapp`).
    pub id: String,
    /// What connecting it unlocks, in plain words.
    pub unlocks: String,
    /// The brain tools it unlocks (`pi_whatsapp`).
    pub tools: Vec<String>,
    /// The one action that connects it, as its button says (`Link WhatsApp`).
    pub action: String,
    /// The README the steps are read from, repo-relative (a gateway helper).
    pub guide: String,
    /// The README's steps, in order (they may name a command or a path; the Admin socket hides paths word by word).
    pub steps: Vec<String>,
    /// What it does once connected and what its adapter last said, as labeled facts
    /// (`Cadence`, `Reads aloud`, `Sources`, `Last fetched`); absent from a gateway before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<AdminSetupConnectionFact>>", optional)]
    pub facts: Vec<AdminSetupConnectionFact>,
}

/// One labeled fact on a connection's row (`Sources`: `3 feeds: …`), in plain words.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSetupConnectionFact {
    /// Its label (`Cadence`).
    pub label: String,
    /// What it says (`Every 30 minutes, and once when the timer loads.`).
    pub says: String,
}

/// The setup census.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSetupCensus {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// Not-ok rows first (degraded, not set up, off), then ok; by family and label within a state.
    pub rows: Vec<AdminSetupRow>,
    /// Feature switches first, then options; by path within a kind.
    pub disabled: Vec<AdminDisabledSwitch>,
    /// The on/off keys the config has (on and off).
    pub switches_total: u32,
    /// Disabled switches past `SETUP_CENSUS_DISABLED_MAX`, left out.
    pub disabled_omitted: u32,
    /// The connectors, in the registry's order, each joined to a row by `id` (absent from a
    /// gateway before connector.v1).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<AdminSetupConnection>>", optional)]
    pub connections: Vec<AdminSetupConnection>,
}

fn name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= SETUP_CENSUS_NAME_MAX
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn text_ok(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= max && !text.chars().any(char::is_control)
}

/// One census row within its bounds.
pub fn setup_row_ok(row: &AdminSetupRow) -> bool {
    name_ok(&row.id)
        && name_ok(&row.family)
        && text_ok(&row.label, SETUP_CENSUS_LABEL_MAX)
        && SETUP_STATES.contains(&row.state.as_str())
        && row
            .why
            .as_deref()
            .is_none_or(|t| text_ok(t, SETUP_CENSUS_TEXT_MAX))
        && row
            .next_step
            .as_deref()
            .is_none_or(|t| text_ok(t, SETUP_CENSUS_TEXT_MAX))
        && row
            .repair
            .as_deref()
            .is_none_or(|t| text_ok(t, SETUP_CENSUS_TEXT_MAX))
        && row.switch.as_deref().is_none_or(name_ok)
        && row.health_rows.len() <= SETUP_CENSUS_ROW_IDS_MAX
        && row.health_rows.iter().all(|id| name_ok(id))
        // A row that is not ok always says what to do next.
        && (row.state == "ok" || row.next_step.is_some())
}

fn guide_ok(guide: &str) -> bool {
    guide.chars().count() <= SETUP_CONNECTION_GUIDE_MAX
        && guide.ends_with(".md")
        && guide
            .split('/')
            .all(|part| !part.is_empty() && part != ".." && name_ok(part))
}

/// One connection within its bounds (its join is checked by [`validate_setup_census`]).
pub fn setup_connection_ok(connection: &AdminSetupConnection) -> bool {
    name_ok(&connection.id)
        && text_ok(&connection.unlocks, SETUP_CENSUS_TEXT_MAX)
        && text_ok(&connection.action, SETUP_CENSUS_LABEL_MAX)
        && connection.tools.len() <= SETUP_CONNECTION_TOOLS_MAX
        && connection.tools.iter().all(|tool| name_ok(tool))
        && guide_ok(&connection.guide)
        && connection.steps.len() <= SETUP_CONNECTION_STEPS_MAX
        && connection
            .steps
            .iter()
            .all(|step| text_ok(step, SETUP_CONNECTION_STEP_MAX))
        && connection.facts.len() <= SETUP_CONNECTION_FACTS_MAX
        && connection.facts.iter().all(|fact| {
            text_ok(&fact.label, SETUP_CENSUS_LABEL_MAX)
                && text_ok(&fact.says, SETUP_CENSUS_TEXT_MAX)
        })
}

/// The census's bounds: the closed words, every name and text, and the counts. `Err` names the first field out of
/// bounds.
pub fn validate_setup_census(census: &AdminSetupCensus) -> Result<(), String> {
    if census.rows.len() > SETUP_CENSUS_ROWS_MAX {
        return Err("rows".to_string());
    }
    for (index, row) in census.rows.iter().enumerate() {
        if !setup_row_ok(row) {
            return Err(format!("rows.{index}"));
        }
    }
    if census.disabled.len() > SETUP_CENSUS_DISABLED_MAX {
        return Err("disabled".to_string());
    }
    for (index, switch) in census.disabled.iter().enumerate() {
        let ok = name_ok(&switch.path)
            && (switch.section.is_empty() || name_ok(&switch.section))
            && SETUP_SWITCH_KINDS.contains(&switch.kind.as_str())
            && text_ok(&switch.description, SETUP_CENSUS_DESCRIPTION_MAX)
            && switch
                .summary
                .as_deref()
                .is_none_or(|t| text_ok(t, SETUP_CENSUS_DESCRIPTION_MAX));
        if !ok {
            return Err(format!("disabled.{index}"));
        }
    }
    if (census.disabled.len() as u64) + u64::from(census.disabled_omitted)
        > u64::from(census.switches_total)
    {
        return Err("switches_total".to_string());
    }
    if census.connections.len() > SETUP_CONNECTIONS_MAX {
        return Err("connections".to_string());
    }
    for (index, connection) in census.connections.iter().enumerate() {
        // Each joins one row, and names it once.
        let joined = census.rows.iter().any(|row| row.id == connection.id);
        let first = census
            .connections
            .iter()
            .position(|other| other.id == connection.id)
            == Some(index);
        if !setup_connection_ok(connection) || !joined || !first {
            return Err(format!("connections.{index}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn census() -> AdminSetupCensus {
        AdminSetupCensus {
            protocol_version: 6,
            observed_at_ms: 9_u64.into(),
            rows: vec![
                AdminSetupRow {
                    id: "home_assistant".to_string(),
                    family: "home".to_string(),
                    label: "Home Assistant".to_string(),
                    state: "off".to_string(),
                    why: Some("switched off in the gateway config".to_string()),
                    next_step: Some("Turn on the home bridge in the gateway config.".to_string()),
                    repair: None,
                    switch: Some("home_bridge.enabled".to_string()),
                    health_rows: vec!["adapter.homectl".to_string()],
                },
                AdminSetupRow {
                    id: "fleet".to_string(),
                    family: "fleet".to_string(),
                    label: "Fleet hosts".to_string(),
                    state: "ok".to_string(),
                    why: None,
                    next_step: None,
                    repair: None,
                    switch: Some("fleet.enabled".to_string()),
                    health_rows: vec!["adapter.fleetctl".to_string()],
                },
            ],
            disabled: vec![AdminDisabledSwitch {
                path: "calls.enabled".to_string(),
                section: "calls".to_string(),
                kind: "feature".to_string(),
                description: "Poll the operator's call state. Off by default.".to_string(),
                summary: Some("Is the operator in a call.".to_string()),
            }],
            switches_total: 3,
            disabled_omitted: 0,
            connections: vec![AdminSetupConnection {
                id: "home_assistant".to_string(),
                unlocks: "Lets the brain read and switch the house.".to_string(),
                tools: vec!["pi_home".to_string()],
                action: "Connect Home Assistant".to_string(),
                guide: "runtime/home/README.md".to_string(),
                steps: vec!["Run `homectl doctor` on the mini.".to_string()],
                facts: vec![AdminSetupConnectionFact {
                    label: "Cadence".to_string(),
                    says: "Every 30 minutes.".to_string(),
                }],
            }],
        }
    }

    #[test]
    fn a_connection_keeps_its_facts_within_their_bounds() {
        let mut bad = census();
        bad.connections[0].facts[0].says = "x".repeat(SETUP_CENSUS_TEXT_MAX + 1);
        assert_eq!(
            validate_setup_census(&bad),
            Err("connections.0".to_string())
        );
        let mut bad = census();
        bad.connections[0].facts[0].label = " ".to_string();
        assert_eq!(
            validate_setup_census(&bad),
            Err("connections.0".to_string())
        );
        let mut bad = census();
        let fact = bad.connections[0].facts[0].clone();
        bad.connections[0].facts = vec![fact; SETUP_CONNECTION_FACTS_MAX + 1];
        assert_eq!(
            validate_setup_census(&bad),
            Err("connections.0".to_string())
        );
        let mut none = census();
        none.connections[0].facts.clear();
        assert_eq!(validate_setup_census(&none), Ok(()));
        let wire = serde_json::to_string(&none.connections[0]).unwrap();
        assert!(
            !wire.contains("facts"),
            "no facts: the field is left out, as before DB4"
        );
    }

    #[test]
    fn a_census_within_its_bounds_passes_and_each_breach_is_named() {
        assert_eq!(validate_setup_census(&census()), Ok(()));
        let mut bad = census();
        bad.rows[0].state = "broken".to_string();
        assert_eq!(validate_setup_census(&bad), Err("rows.0".to_string()));
        let mut bad = census();
        bad.rows[0].next_step = None;
        assert_eq!(
            validate_setup_census(&bad),
            Err("rows.0".to_string()),
            "a row that is not ok names its next step"
        );
        let mut bad = census();
        bad.rows[1].health_rows = vec!["adapter fleetctl".to_string()];
        assert_eq!(validate_setup_census(&bad), Err("rows.1".to_string()));
        let mut bad = census();
        bad.disabled[0].kind = "flag".to_string();
        assert_eq!(validate_setup_census(&bad), Err("disabled.0".to_string()));
        let mut bad = census();
        bad.switches_total = 0;
        assert_eq!(
            validate_setup_census(&bad),
            Err("switches_total".to_string())
        );
    }

    #[test]
    fn a_connection_joins_one_row_and_keeps_its_bounds() {
        let mut bad = census();
        bad.connections[0].id = "whatsapp".to_string();
        assert_eq!(
            validate_setup_census(&bad),
            Err("connections.0".to_string()),
            "a connection names a census row"
        );
        let mut bad = census();
        bad.connections.push(bad.connections[0].clone());
        assert_eq!(
            validate_setup_census(&bad),
            Err("connections.1".to_string())
        );
        for guide in [
            "/etc/README.md",
            "runtime/../secret.md",
            "runtime/home/README.txt",
            "runtime//README.md",
        ] {
            let mut bad = census();
            bad.connections[0].guide = guide.to_string();
            assert_eq!(
                validate_setup_census(&bad),
                Err("connections.0".to_string()),
                "{guide}"
            );
        }
        let mut bad = census();
        bad.connections[0].steps = vec!["x".repeat(SETUP_CONNECTION_STEP_MAX + 1)];
        assert_eq!(
            validate_setup_census(&bad),
            Err("connections.0".to_string())
        );
        let mut old = census();
        old.connections.clear();
        let wire = serde_json::to_value(&old).unwrap();
        assert!(
            wire.get("connections").is_none(),
            "an empty list stays off the wire"
        );
        let back: AdminSetupCensus = serde_json::from_value(wire).unwrap();
        assert_eq!(
            back, old,
            "a census from before connector.v1 reads with none"
        );
    }

    #[test]
    fn no_wire_name_says_token() {
        let wire = serde_json::to_string(&census()).unwrap();
        assert!(!wire.to_ascii_lowercase().contains("token"), "{wire}");
    }
}
