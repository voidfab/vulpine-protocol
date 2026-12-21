//! Per-camera announcement choices, read on the announcements projection and set with
//! `AdminRequest::SetCameraAnnounce`. The choices are the operator's on top of the home map's `announce` (a camera the
//! map mutes stays muted) and the gateway's `[announcements] camera_labels`; a change applies to the next camera event,
//! with no restart. Camera names, places, labels and times only.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// Which of a camera's events may speak.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminCameraEvents {
    /// Every label the gateway announces (`camera_labels`: a person, a car, a package, a doorbell press, motion when
    /// opted in).
    #[default]
    All,
    /// A person or a doorbell press only (no motion, cars or packages).
    People,
}

/// One camera the gateway has seen an event from, its choices and its last line.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminCameraAnnounce {
    /// The camera as the vision platform names it (the event's `camera`).
    pub camera: String,
    /// Where it looks, from the home map (`front yard`).
    pub place: Option<String>,
    /// The home map's own `announce` for it, as its last event carried it (false: the map mutes it, whatever the
    /// choices here say).
    pub map_announce: bool,
    /// The operator's switch: false holds every line from this camera.
    pub speak: bool,
    pub events: AdminCameraEvents,
    /// The last label it sent (`person`, `motion`, `ding`, ...).
    pub last_label: Option<String>,
    pub last_announced_at_ms: Option<AdminDecimalU64>,
    pub last_held_at_ms: Option<AdminDecimalU64>,
    /// Why its last held event was held: `operator_off`, `events_people_only`, `map_muted`, `label_not_announced`,
    /// `camera_repeat`.
    pub last_held_reason: Option<String>,
}
