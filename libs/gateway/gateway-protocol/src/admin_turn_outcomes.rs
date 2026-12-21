//! The Admin's Recent turns card. The gateway keeps one turn-outcome record per settled router
//! decision (`turn_outcomes.rs`); the card lists the newest of them, word-free, and the owner's "Wasn't for me" labels
//! one as a false fire (the same label his spoken "I wasn't talking to you" gives the turn before it). Owner-local.
//! "Missed" labels a `not_armed` drop a missed address (his spoken "I was talking to you").
//!
//! Privacy: never the words, a words hash, a household device or a room. Times, how a turn settled, the routed verb's
//! name, the outcome, the router's is_command probability and top pick, the playback state and the label.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// What the card asks. Both answer with the card (`TurnOutcomes`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "op", rename_all = "snake_case")]
#[ts(export)]
pub enum AdminTurnOutcomesOp {
    List,
    /// "Wasn't for me": label the record `key` (from the list) a false fire.
    FalseFire {
        key: String,
    },
    /// "Missed": label the `not_armed` drop `key` a missed address (it was for vulpine).
    MissedAddress {
        key: String,
    },
}

/// One settled turn as the card shows it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminTurnOutcome {
    /// `<settled ms>:<request id>`; what `FalseFire` names.
    pub key: String,
    pub settled_at_ms: AdminDecimalU64,
    /// `committed`, `verb` or `dropped`.
    pub settled: String,
    /// The routed verb's name (`settled: verb`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub verb: Option<String>,
    /// Why the final was dropped (`settled: dropped`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub drop_reason: Option<String>,
    /// What followed: `barge_in`, `cancel`, `never_mind`, `correction`, `repeat`, `undo`, `abandoned`,
    /// `false_fire`, `missed_address` or `none`.
    pub outcome: String,
    /// The router's is_command probability, in [0, 1], when it answered.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::shortest_f32::option::serialize"
    )]
    #[ts(optional)]
    pub is_command: Option<f32>,
    /// The router's top pick (a verb or intent name), when it decided.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub top: Option<String>,
    /// Vulpine's playback when the router was asked (`silent`, `speaking`, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub playback: Option<String>,
    /// Vulpine acted on it (a turn or a verb); only those take the label.
    pub acted: bool,
    /// `false_fire` (an acted-on turn) or `missed_address` (a `not_armed` drop) once labeled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub label: Option<String>,
    /// Who gave the label: `voice` or `admin`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub label_how: Option<String>,
    /// The shadow source veto's verdict on this turn (`source_veto.would_veto` in the record):
    /// true means the frozen veto would have dropped it. Nothing routes on it. Absent: no block (off, or an input
    /// missing).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub veto_would_drop: Option<bool>,
    /// The router's `complete` probability, in [0, 1], when it answered.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::shortest_f32::option::serialize"
    )]
    #[ts(optional)]
    pub complete: Option<f32>,
    /// The router ask's latency in ms (request to answer), when it was asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub ask_ms: Option<u32>,
    /// The build that answered, as its `/ready` named it (a plain name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub model: Option<String>,
    /// The shadow CueLight veto's verdict on this turn (`cuelight_veto.would_veto` in the record):
    /// true means the frozen veto over the router's logit, the span's length and CueLight's speech mean and max would
    /// have dropped it. Nothing routes on it. Absent: no block (off, an input missing, or another model answered).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cuelight_veto_would_drop: Option<bool>,
}

/// The Recent turns card.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminTurnOutcomes {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// `[training] outcomes`: the records are kept.
    pub outcomes: bool,
    /// `[training] false_fire`: the spoken label verb and this card's button.
    pub false_fire: bool,
    /// Newest first: at most 50, from the last two days' files. A turn shows once its outcome window closed.
    pub turns: Vec<AdminTurnOutcome>,
    /// False-fire labels in those two days.
    pub labeled: u32,
    /// What the last op did, in a few words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub note: Option<String>,
    /// `[training] missed_address`: the spoken "I was talking to you" and this card's "Missed"
    /// (absent from a gateway before it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub missed_address: Option<bool>,
}
