//! The Admin's Sounds card. The owner makes sound rules here ("when a dog barks in the front room for 30
//! seconds, say ..."; "when the TV is on after 2 a.m. for 10 minutes, turn it off"), approves or dismisses the rules
//! the brain proposed, undoes a rule's last home action, and watches the live sound classes per room. Owner-local.
//!
//! Privacy: class labels and scores only; never audio. A rule's line is the operator's own words, withheld when it reads
//! like a secret (the Admin sanitizer's rule), so `say` may be `(words withheld)`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// One sound class the registry holds.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSoundClass {
    /// `dog-bark`, `water-running`, or a custom name.
    pub name: String,
    /// The class in words ("a dog barking").
    pub words: String,
    /// The engines that can score it (`soundanalysis`, `detector`, `head:<name>`).
    pub engines: Vec<String>,
    /// Owner-defined (`sound_classes.json`) rather than built in.
    pub custom: bool,
}

/// One engine and whether it runs.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSoundEngine {
    pub name: String,
    /// `running` (windows seen), `configured` (none seen yet), `not_configured`.
    pub state: String,
    /// One line about it ("Apple SoundAnalysis v1 in the ambient sidecar").
    pub note: String,
}

/// One class's live score in a room.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSoundScore {
    pub class: String,
    #[serde(serialize_with = "crate::shortest_f32::serialize")]
    pub score: f32,
    /// How long a run of it has held, when one does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub sustained_s: Option<u32>,
}

/// A room with a mic.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSoundRoom {
    pub room: String,
    /// Windows arrived from it since the gateway started.
    pub heard: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_window_at_ms: Option<AdminDecimalU64>,
    pub engines: Vec<String>,
    /// Its classes now, highest first (at most 8).
    pub live: Vec<AdminSoundScore>,
}

/// What a rule's home action did.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSoundAction {
    pub at_ms: AdminDecimalU64,
    pub ok: bool,
    pub subject: String,
    pub verb: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub value: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub after: Option<String>,
    /// The verb that puts it back; `UndoSoundAction` runs it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub undo_verb: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub undo_value: Option<f64>,
    pub undone: bool,
}

/// One sound rule.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSoundRule {
    /// `rule-<n>`.
    pub id: String,
    pub class: String,
    pub room: String,
    pub for_seconds: u32,
    /// `22:00-06:00`; absent: any time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub window: Option<String>,
    pub cooldown_minutes: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub say: Option<String>,
    pub notify: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub home_subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub home_verb: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub home_value: Option<f64>,
    /// `active` or `proposed` (by the brain; inert until saved).
    pub state: String,
    /// `admin` or `brain`.
    pub origin: String,
    /// The rule in words ("a dog barking in the front room for 30 seconds").
    pub condition: String,
    pub created_at_ms: AdminDecimalU64,
    pub fires: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_fired_at_ms: Option<AdminDecimalU64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_action: Option<AdminSoundAction>,
}

/// A rule as the Admin sends it: no id creates one; an id replaces it (saving a proposed rule approves it).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSoundRuleInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub id: Option<String>,
    pub class: String,
    pub room: String,
    pub for_seconds: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub between: Option<String>,
    pub cooldown_minutes: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub say: Option<String>,
    #[serde(default)]
    pub notify: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub home_subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub home_verb: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub home_value: Option<f64>,
}

/// The Sounds card.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSoundsSnapshot {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// `[sound] enabled`.
    pub enabled: bool,
    pub engines: Vec<AdminSoundEngine>,
    pub classes: Vec<AdminSoundClass>,
    pub rooms: Vec<AdminSoundRoom>,
    /// Active rules, then the proposed ones.
    pub rules: Vec<AdminSoundRule>,
    pub max_rules: u32,
    /// The rules file cannot be read (nothing fires or is written until it is fixed).
    pub unreadable: bool,
    /// Custom classes in the classes file that did not check (out of shape or a duplicate).
    pub custom_refused: u32,
}
