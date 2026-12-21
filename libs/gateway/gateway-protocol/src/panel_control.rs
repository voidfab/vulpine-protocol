//! The brain shows, hides or closes the conversation panel of the frontend that asked. The
//! gateway sends `panel_control {panel, op}` to the one session whose turn made the tool call, and only when that
//! frontend's hello declared the feature `panel_control`; a skin decides what the word does on its own screen
//! (the Glyph slides its conversation window in or out, Vigil opens or closes its transcript drawer). Two closed
//! words and no text.
//!
//! Additive within protocol 5: a client that does not know the type ignores it.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The hello feature a frontend declares to be told (`panelControl: true` in the Client Core).
pub const PANEL_CONTROL_FEATURE: &str = "panel_control";

/// Only the native Labs session declares this. `panel_control` is not enough.
pub const REPLY_GUIDE_FEATURE: &str = "reply_guide";

/// Which panel a `panel_control` names.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PanelControlPanel {
    Conversation,
    // Gateway-only, `show` only. Point, never change the setting.
    // Keep variant comments out of the schema: schemars otherwise changes
    // this public string enum to a oneOf, breaking existing v5 consumers.
    ReplyGuide,
}

/// What to do with the panel.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PanelControlOp {
    /// Bring the panel on screen (a panel already shown stays).
    Show,
    /// Put the panel away for now (it keeps running and comes back on a show).
    Hide,
    /// Dismiss the panel. A frontend with no state between hidden and closed treats it as `hide`.
    Close,
}

impl PanelControlOp {
    /// The wire word.
    pub fn word(self) -> &'static str {
        match self {
            Self::Show => "show",
            Self::Hide => "hide",
            Self::Close => "close",
        }
    }
}
