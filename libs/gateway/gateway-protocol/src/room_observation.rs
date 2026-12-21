//! Room presence from a scanner a frontend runs: the source word a
//! `presence_observation` frame carries, the room-name rule every side checks, and the Admin's last BLE flip.
//!
//! Only a room name crosses the wire: never a device address, an IRK or a signal strength. The bridge that reads
//! the puck's BLE adverts resolves the operator's own devices locally and sends the room it hears them nearest.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// The hello feature both sides name for `presence_observation`.
pub const PRESENCE_OBSERVATION_FEATURE: &str = "presence_observation";

/// What kind of scanner heard the operator in a room. Closed: a word the gateway does not know refuses the frame.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PresenceObservationSource {
    /// A Bluetooth LE scan heard one of the operator's own devices (a phone or a watch, by its IRK).
    Ble,
}

/// Whether `room` is a room name presence takes: a lowercase kebab name of 1 to 32 characters, the rule the
/// Admin's `set_presence_room` applies.
pub fn presence_room_shaped(room: &str) -> bool {
    !room.is_empty()
        && room.len() <= 32
        && room
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !room.starts_with('-')
        && !room.ends_with('-')
}

/// The last room BLE presence moved to, and when (unix ms), whichever source holds the operator's room now.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminRoomBleFlip {
    pub room: String,
    pub at_ms: AdminDecimalU64,
}
