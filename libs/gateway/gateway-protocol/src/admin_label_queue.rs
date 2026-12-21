//! The Admin's Label queue. The weekly decision scorecard had 0 of 392
//! turn records labeled, so the self-hosted router had no ground truth. The queue lists the last day's settled router
//! decisions (armed finals, not-armed finals and the wake candidates among them), newest first, with the kept words of
//! a not-armed final, the router's is_command score and the kept audio where the session PCM archive holds it; the owner
//! answers each with a key: y (it was for vulpine), n (it was not) or s (skip). An answer writes the label the spoken
//! verbs write: n on an acted-on turn is `false_fire`, y on a `not_armed` drop is `missed_address`; an answer that
//! agrees with how the turn settled writes a `confirmed` label row (the scorecard keeps the settle label, which the owner
//! confirmed). The Admin merges the puck's wakes (the Wake inbox) into the same queue. Owner-local.
//!
//! the queue covers seven days and lists the turns a label would teach the most first (`teach`
//! says why); a sitting is at most 12 of them, answered ternary: `yes` (+1), `unsure` (0, an `unsure` label row, so
//! the turn is not offered again) or `no` (-1). The decision gate's drops are listed as `gate_drop`.
//!
//! Privacy: the words and the audio stay on the gateway host (the words store and the archive are owner-only on its external
//! drive); the gateway hands them to the owner's own Admin only, through the owner-local socket and the relay, in memory.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// What the queue asks. `List` and `Answer` answer with the queue (`LabelQueue`); `Play` with one part of a turn's
/// audio (`LabelClipAudio`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "op", rename_all = "snake_case")]
#[ts(export)]
pub enum AdminLabelQueueOp {
    List,
    /// The owner's answer on the turn `key`: `yes` (it was for vulpine), `no` (it was not), `unsure` or `fox` (FXI: that
    /// was vulpine speaking, an `echo` label).
    Answer {
        key: String,
        answer: String,
    },
    /// One part (0-based) of the turn's audio from the session PCM archive.
    Play {
        key: String,
        part: u32,
    },
}

/// One settled turn as the queue shows it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminLabelQueueItem {
    /// `<settled ms>:<request id>` (the Recent turns card's key).
    pub key: String,
    pub settled_at_ms: AdminDecimalU64,
    /// `armed_final` (vulpine acted: a turn or a routed verb), `not_armed_final` (dropped unaddressed),
    /// `wake_candidate` (dropped unaddressed with a wake detection that armed nothing) or `gate_drop` (dropped
    /// by the decision gate).
    pub kind: String,
    /// The routed verb's name (an armed final that was a verb).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub verb: Option<String>,
    /// The router's is_command probability, in [0, 1], when it answered.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::shortest_f32::option::serialize"
    )]
    #[ts(optional)]
    pub is_command: Option<f32>,
    /// The router's top pick, when it decided.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub top: Option<String>,
    /// The turn's words, at most 200 characters: label-words store (every settled turn, armed or not), else a
    /// not-armed final's `[unaddressed_words]` row. Absent: none kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub spoken: Option<String>,
    /// The utterance's length (its span), when the record carries it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub span_ms: Option<u32>,
    /// The archive may hold its audio (the archive is on and the record carries the span); `Play` says if it does.
    pub playable: bool,
    /// `false_fire`, `missed_address`, `confirmed`, `unsure` (answered 0) or `echo` (FXI: "That was Fox
    /// speaking") once answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub label: Option<String>,
    /// What the label says: true for vulpine (`missed_address`, or a confirmed armed final), false not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub addressed: Option<bool>,
    /// Why an unlabeled turn is offered first, the strongest of its signals: an acted-on turn's
    /// `barge_in`, `cancel`, `never_mind`, `undo`, `abandoned`, `veto` or `low_p`; a drop's `decision_gate`, `wake`,
    /// `repeat` or `high_p`. Absent: none (or labeled).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub teach: Option<String>,
    /// What the owner needs to answer it, in plain words. Absent from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub context: Option<AdminLabelContext>,
    /// Why a sitting's reserved wake-less slot holds it: `uniform` (drawn uniformly from the
    /// unlabeled wake-less turns, teach value ignored, so the queue's selection bias can be measured) or `wakeless`
    /// (the rest of the wake-less share, the class the route bar's live block is short of first). Absent: the
    /// teach order (or an older gateway).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub offered: Option<String>,
}

/// One turn's
/// context, every line a plain sentence or the words heard. The words (the turn's, the request before it, the
/// utterance after it, the first words of vulpine's reply) come from the owner-local label-words store on the gateway host and
/// reach only the owner's own Admin, like `spoken`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminLabelContext {
    /// The question this turn asks ("Was this meant for fox9?", "vulpine dropped this: was it for fox9?").
    pub question: String,
    /// The router's score as a sentence ("The model thought 7% likely it was for vulpine; the gate dropped it.").
    pub score_says: String,
    /// What vulpine was doing ("vulpine was speaking; the follow-up window was open.").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub doing: Option<String>,
    /// The first words of vulpine's last reply before the turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reply_head: Option<String>,
    /// The request before it (the words of the last turn vulpine acted on in that session) and how long before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub before_ms: Option<u32>,
    /// The next utterance in that session (whatever vulpine did with it) and how long after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub after: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub after_ms: Option<u32>,
    /// Which device heard it ("the Glyph in the office").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub device: Option<String>,
}

/// The Label queue.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminLabelQueue {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// `[training] outcomes`: the records are kept (no records, no queue).
    pub outcomes: bool,
    /// `[training] false_fire` and `[training] missed_address`: n on an acted-on turn and y on a drop write.
    pub false_fire: bool,
    pub missed_address: bool,
    /// The words store and the PCM archive are on.
    pub words: bool,
    pub audio: bool,
    /// The last seven days, unlabeled first by what a label would teach, then newest first; at most 200
    /// (answered ones included, marked).
    pub items: Vec<AdminLabelQueueItem>,
    /// Labels over the listed turns, by kind.
    pub false_fires: u32,
    pub missed_addresses: u32,
    pub confirmed: u32,
    /// Listed turns with no label yet.
    pub unlabeled: u32,
    /// What the last op did, in a few words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub note: Option<String>,
    /// Listed turns answered 0 (`unsure`). Absent from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub unsure: Option<u32>,
    /// FXI: turns of the window
    /// held out as vulpine's own voice heard back (vulpine was audible over at least half the span and the loudest voice was
    /// not the operator's, or the words were vulpine's own), never listed; `[training] label_queue_echo` (default on).
    /// Absent from an older gateway or with the switch off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub echo_held: Option<u32>,
    /// Of those, the ones the owner had already labeled: the labels stay in the store, and the training readers leave them out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub echo_labeled: Option<u32>,
    /// Listed turns answered "That was Fox speaking" (the `echo` label: an echo-gate label, never a decision label).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub fox_speaking: Option<u32>,
    /// The route bar's live wake-less block's progress and the sitting's quota for it. Absent
    /// from an older gateway, with the quota off (`[training] label_queue_wakeless_slots = 0`), or with no records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub wakeless: Option<AdminLabelWakeless>,
}

/// (2026-11-07 addendum): the route bar's live wake-less block binds only on at least
/// [`Self::per_class`] owner-verified wake-less turns of each class (addressed, not) that the served build answered. The
/// queue reserves part of every sitting for wake-less turns (the wake word not in the words, vulpine's own voice held
/// out), some of them drawn uniformly, and counts how far the block has come. Counts only: no words, no ids.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminLabelWakeless {
    /// The served identity counted (`decision.identity.model` on the newest turn that carries one); the counts start
    /// again at a model swap, as the block's rows do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub model: Option<String>,
    /// Owner-verified wake-less turns of that identity in the store (`confirmed`, `false_fire`, `missed_address`), by
    /// what the label says.
    pub addressed: u32,
    pub not_addressed: u32,
    /// What the block needs of each class (`MIN_PER_CLASS`).
    pub per_class: u32,
    /// Of those labels, the ones answered on a uniformly drawn slot.
    pub uniform: u32,
    /// A sitting's slots reserved for wake-less turns, and how many of those are drawn uniformly.
    pub slots: u32,
    pub uniform_slots: u32,
}

/// One part of a turn's WAV (the archive's mic stream, mono 16-bit), base64.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminLabelClipAudio {
    pub key: String,
    pub part: u32,
    pub parts: u32,
    pub wav_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminLabelSittingAge {
    pub days: u32,
    pub ms: AdminDecimalU64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminArchivePullReceipt {
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub since: Option<String>,
    pub files: AdminDecimalU64,
    pub bytes: AdminDecimalU64,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminLabelQueueHealth {
    pub turns_waiting: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub last_sitting_age: Option<AdminLabelSittingAge>,
    pub tray_badge: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub last_pull: Option<AdminArchivePullReceipt>,
}
