//! (core tool): vulpine's report on itself. The brain's `brain_vulpine_report` asks the
//! gateway's owner-local Admin socket for one topic and gets back one line to say, a few labeled facts and an
//! optional `card.v1` for the visual panel. Everything is counts, closed words and names (a component, a suite, a
//! tool, an hour of the day); never a transcript word, a path, an id or a hex token.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{AdminDecimalU64, CardSpec};

/// What the report covers. Closed.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminReportTopic {
    /// The Health rows: what is wrong now, grouped by cause.
    Health,
    /// The felt latency per hour over the window, the slowest hour and its slowest leg.
    Latency,
    /// The newest harness nightly: its outcome, the harness verdict and the suites that failed.
    Nightly,
    /// Warnings and failures in the window by component, and the tools that failed.
    Errors,
    /// Today's retained gateway events, counted by local hour; no event messages or identifiers.
    Events,
    /// Connectors, devices and extensions: set up, broken, or never seen.
    Connections,
    /// The usage ledger: the most used tools and the ones that were refused or failed.
    Usage,
    /// One fleet host (the gateway's own unless named): uptime, load, memory, disk, GPU and,
    /// on the gateway's host, its vulpine launchd jobs.
    Host,
    /// The tools vulpine has: counts by kind, each MCP server with its tools, whether it is on and
    /// answered, its calls and failures.
    Tools,
    /// "what isn't set up?": the setup census's rows that are not ok, each with its one next step.
    Setup,
    /// "what features are off?": the config's feature switches that ship and are off, and what
    /// turning each on does.
    Features,
    /// "diagnose my mic": the input device, which input carries speech and which one vulpine
    /// records, gated silence, clipping and level, and the mixer's operator channel; read-only, never a write.
    Mic,
    /// "what did the brain cost today / this week": brain spend in counts and dollars only,
    /// from `pi_spend` or the persisted daily sum beside the latency ring.
    Cost,
    /// With: "which models are you running": one labeled fact per role (the brain
    /// with its thinking level and failover, decision model, STT, TTS and bound voice, vision), names only, never a
    /// path or a hash.
    Models,
    /// "how big is this session": the live brain session's context size and turns.
    Session,
}

impl AdminReportTopic {
    /// The topic's wire word.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Health => "health",
            Self::Latency => "latency",
            Self::Nightly => "nightly",
            Self::Errors => "errors",
            Self::Events => "events",
            Self::Connections => "connections",
            Self::Usage => "usage",
            Self::Host => "host",
            Self::Tools => "tools",
            Self::Setup => "setup",
            Self::Features => "features",
            Self::Mic => "mic",
            Self::Cost => "cost",
            Self::Models => "models",
            Self::Session => "session",
        }
    }
}

/// The most hours a report looks back over.
pub const VULPINE_REPORT_MAX_WINDOW_HOURS: u32 = 48;
/// The window a request without one gets.
pub const VULPINE_REPORT_DEFAULT_WINDOW_HOURS: u32 = 24;
/// The spoken line's bound (characters).
pub const VULPINE_REPORT_SAY_MAX: usize = 280;
/// The most facts one report carries.
pub const VULPINE_REPORT_MAX_FACTS: usize = 16;
/// A fact's label bound (characters).
pub const VULPINE_REPORT_LABEL_MAX: usize = 48;
/// A fact's value bound (characters).
pub const VULPINE_REPORT_VALUE_MAX: usize = 96;

/// One labeled fact (`slowest hour` = `9 am`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminReportFact {
    pub label: String,
    pub value: String,
}

/// One topic's report.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminVulpineReport {
    pub topic: AdminReportTopic,
    /// The one line the brain says (plain words, no id, no hex, no path).
    pub say: String,
    /// The numbers behind the line, labeled.
    pub facts: Vec<AdminReportFact>,
    /// The hours the report looked back over.
    pub window_hours: u32,
    /// The panel the tool puts up (`card.v1`), when the topic has numbers to draw.
    pub card: Option<CardSpec>,
    pub observed_at_ms: AdminDecimalU64,
}

/// A report's text: not blank, within `max` characters, no control character, no `<`, and no hex token (the
/// no-hex-in-speech rule the card's summary follows).
pub fn vulpine_report_text_ok(text: &str, max: usize) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= max
        && !text.chars().any(|c| c.is_control() || c == '<')
        && crate::spoken_hex_token(text).is_none()
}

/// The report's bounds: the line, the facts, the window and the card (`validate_card_at`). The gateway checks every
/// report it builds; the Admin socket's response validator checks it again on the way out.
pub fn validate_vulpine_report(report: &AdminVulpineReport) -> Result<(), String> {
    if !vulpine_report_text_ok(&report.say, VULPINE_REPORT_SAY_MAX) {
        return Err("say".to_string());
    }
    if report.window_hours == 0 || report.window_hours > VULPINE_REPORT_MAX_WINDOW_HOURS {
        return Err("window_hours".to_string());
    }
    if report.facts.len() > VULPINE_REPORT_MAX_FACTS {
        return Err("facts".to_string());
    }
    for (index, fact) in report.facts.iter().enumerate() {
        if !vulpine_report_text_ok(&fact.label, VULPINE_REPORT_LABEL_MAX)
            || !vulpine_report_text_ok(&fact.value, VULPINE_REPORT_VALUE_MAX)
        {
            return Err(format!("facts.{index}"));
        }
    }
    if let Some(card) = &report.card {
        crate::validate_card_at(card).map_err(|refusal| format!("card: {refusal:?}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AdminRequest;

    #[test]
    fn cost_topic_round_trips_on_wire() {
        assert_eq!(AdminReportTopic::Cost.word(), "cost");
        let topic_json = serde_json::to_string(&AdminReportTopic::Cost).unwrap();
        assert_eq!(topic_json, "\"cost\"");
        let parsed: AdminReportTopic = serde_json::from_str(&topic_json).unwrap();
        assert_eq!(parsed, AdminReportTopic::Cost);

        let req = AdminRequest::GetVulpineReport {
            topic: AdminReportTopic::Cost,
            window_hours: Some(48),
            utc_offset_minutes: Some(-360),
            host: None,
        };
        let wire = serde_json::to_string(&req).unwrap();
        assert!(wire.contains("\"topic\":\"cost\""), "{wire}");
        let back: AdminRequest = serde_json::from_str(&wire).unwrap();
        assert_eq!(back, req);
    }

    #[test]
    fn models_and_session_topics_round_trip_on_wire() {
        for (topic, word) in [
            (AdminReportTopic::Models, "models"),
            (AdminReportTopic::Session, "session"),
        ] {
            assert_eq!(topic.word(), word);
            let json = serde_json::to_string(&topic).unwrap();
            assert_eq!(json, format!("\"{word}\""));
            let back: AdminReportTopic = serde_json::from_str(&json).unwrap();
            assert_eq!(back, topic);
        }
    }

    #[test]
    fn models_topic_round_trips_on_wire() {
        assert_eq!(AdminReportTopic::Models.word(), "models");
        let topic_json = serde_json::to_string(&AdminReportTopic::Models).unwrap();
        assert_eq!(topic_json, "\"models\"");
        let parsed: AdminReportTopic = serde_json::from_str(&topic_json).unwrap();
        assert_eq!(parsed, AdminReportTopic::Models);

        let req = AdminRequest::GetVulpineReport {
            topic: AdminReportTopic::Models,
            window_hours: None,
            utc_offset_minutes: Some(-360),
            host: None,
        };
        let wire = serde_json::to_string(&req).unwrap();
        assert!(wire.contains("\"topic\":\"models\""), "{wire}");
        let back: AdminRequest = serde_json::from_str(&wire).unwrap();
        assert_eq!(back, req);
    }
}
