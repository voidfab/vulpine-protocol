//! A chip the operator can tap. A gateway chip that declares an `action` is a button on the
//! skin; the tap goes back as `chip_tap { id, action }`, naming the chip by its id and the action it declared.
//! Nothing else crosses the wire: the skin never holds what the action works on (the missed-address offer's words
//! stay on the gateway), so a tap can only ask for what the gateway itself offered, once, while the chip lives.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The hello feature both sides name for `chip_tap`: the gateway offers it (it reads the frame and stamps an
/// `action` on the chips that take one), the skin declares it (it draws those chips as buttons).
pub const CHIP_TAP_FEATURE: &str = "chip_tap";

/// What tapping a chip does. Closed: a word the gateway does not know refuses the frame.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ChipAction {
    /// The `missed_address_offer` chip: run the final vulpine dropped `not_armed` ("I was talking to you") as a
    /// turn. The gateway holds the words for the chip's life and runs them at most once.
    RunAsTurn,
    /// The `false_fire` chip: undo the false-fire action/label once while the chip lives.
    Undo,
    /// The `alarm_ringing` chip: snooze the active ringing alarm once while the chip lives.
    Snooze,
}
