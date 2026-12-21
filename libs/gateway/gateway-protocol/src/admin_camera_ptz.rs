//! Pan, tilt and presets from the Admin's camera thumbnail. A camera the home map opts in
//! (`ptz` on its Frigate row) carries [`AdminCameraPtz`] on its frame row, and `AdminRequest::CameraPtz` moves it
//! through the same `vulpine-home camera-ptz` the brain's `pi_camera_control` runs. Subjects, preset names and closed
//! words only: never an entity id, a topic, a host or a login.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// What a thumbnail may ask of a camera that can move.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminCameraPtz {
    /// The presets the map lists for it (empty: none listed).
    #[serde(default)]
    pub presets: Vec<String>,
    /// The map names a home preset, so the thumbnail can recenter it.
    #[serde(default)]
    pub recenter: bool,
    /// The map says the camera zooms (`"zoom": true`), so the thumbnail offers zoom in and out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub zoom: bool,
}

/// The answer to one `CameraPtz`: what `vulpine-home camera-ptz` printed, its closed words only.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminCameraPtzResult {
    pub ok: bool,
    pub subject: String,
    /// `frigate_mqtt` or `ha_buttons`, when it moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub backend: Option<String>,
    /// `MOVE_LEFT`, `preset_<name>`, when it moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub command: Option<String>,
    /// The refusal's closed word (`not_ptz`, `unknown_preset`, `no_token`, ...) or why the adapter did not answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub error: Option<String>,
}
