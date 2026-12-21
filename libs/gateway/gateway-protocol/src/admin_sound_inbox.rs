//! The Admin's Sound inbox card. The owner hears the clips the gateway captured (a class the owner enabled for
//! labeling firing, the owner's "tag that as ..." or the card's Capture now), labels each ("ours", "neighbors", "neither" or a
//! new name), trains a head on them, sees its leave-one-session-out accuracy and rolls it back. Owner-local.
//!
//! Privacy: the clips stay on the gateway host in an owner-only folder; `PlaySoundClip` hands one clip's WAV to the owner's
//! own Admin in parts, which plays it in memory and never writes it. Everything else here is ids, labels, classes,
//! scores and counts.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{AdminDecimalU64, AdminSoundScore};

/// What the card asks of the inbox. Every op answers with the card (`SoundInbox`) except `play`, which answers with
/// one part of the clip's audio (`SoundClipAudio`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "op", rename_all = "snake_case")]
#[ts(export)]
pub enum AdminSoundInboxOp {
    List,
    /// Label a clip (no label clears it); `class` names the parent class it is an example of.
    Label {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        class: Option<String>,
    },
    Delete {
        id: String,
    },
    /// One part (0-based) of a clip's WAV.
    Play {
        id: String,
        part: u32,
    },
    /// Freeze the ring of the session in `room` (its last seconds plus a few after).
    CaptureNow {
        room: String,
    },
    /// Keep (or stop keeping) a clip whenever `class` fires.
    SetLabelClass {
        class: String,
        on: bool,
    },
    /// Train the head that splits `head` (a parent class) on its labeled clips.
    Train {
        head: String,
    },
    /// Make the head's previous version active.
    Rollback {
        head: String,
    },
}

/// One captured clip.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSoundClip {
    /// `clip-<n>`.
    pub id: String,
    pub captured_at_ms: AdminDecimalU64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub room: Option<String>,
    /// `class`, `voice`, `admin` or `archive`.
    pub trigger: String,
    /// The parent class it is an example of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub label: Option<String>,
    pub duration_ms: u32,
    /// The session it came from (a short key; the trainer holds sessions out by it).
    pub session: String,
    /// The classes the engine scored over it, highest first.
    pub scores: Vec<AdminSoundScore>,
}

/// Labeled clips of one class and label.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSoundLabelCount {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub class: Option<String>,
    pub label: String,
    pub count: u32,
}

/// One trained version of a head.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSoundHeadVersion {
    pub version: u32,
    pub labels: Vec<String>,
    /// Leave-one-session-out accuracy in [0, 1]; absent when no session could be held out.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::shortest_f32::option::serialize"
    )]
    #[ts(optional)]
    pub accuracy: Option<f32>,
    pub examples: u32,
    pub sessions: u32,
    pub folds: u32,
    pub trained_at_ms: AdminDecimalU64,
}

/// A head (named after the parent class it splits).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSoundHead {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub active: Option<u32>,
    pub versions: Vec<AdminSoundHeadVersion>,
    pub training: bool,
    /// Why it cannot train yet (too few labeled clips, no trainer); absent: it can.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub needs: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_error: Option<String>,
    /// The custom classes its active version registered (`dog-bark-neighbors`).
    pub classes: Vec<String>,
}

/// The Sound inbox card.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSoundInbox {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// `[sound] capture` (and `[sound] enabled`).
    pub capture: bool,
    pub ring_seconds: u32,
    #[serde(serialize_with = "crate::shortest_f32::serialize")]
    pub before_s: f32,
    #[serde(serialize_with = "crate::shortest_f32::serialize")]
    pub after_s: f32,
    pub max_clips: u32,
    pub days: u32,
    /// The classes a clip is kept for when they fire.
    pub label_classes: Vec<String>,
    /// Every class a clip can be an example of.
    pub classes: Vec<String>,
    /// Rooms with a mic (Capture now targets one).
    pub rooms: Vec<String>,
    /// Newest first (at most 300).
    pub clips: Vec<AdminSoundClip>,
    pub clips_total: u32,
    pub counts: Vec<AdminSoundLabelCount>,
    pub heads: Vec<AdminSoundHead>,
    /// `installed`, `missing` or `not_configured`.
    pub trainer: String,
    /// What the last op did, in a few words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub note: Option<String>,
}

/// One part of a clip's WAV (16 kHz mono 16-bit), base64.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSoundClipAudio {
    pub id: String,
    pub part: u32,
    pub parts: u32,
    pub wav_b64: String,
}
