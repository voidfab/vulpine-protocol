//! The Admin response bounds in one place: `validate_admin_response` and every bound it reads (the pipelines' closed
//! words and shape rules, the avatar validators, the ambient sound table, the enrollment, cue, lane and unlock words, and
//! the plain caps). Each item is defined here once; the gateway re-exports it, so the gateway's own code and an Admin
//! shell's check read the same definition.
//!
//! Submodules are named after the gateway module each item came from.

#![warn(clippy::arithmetic_side_effects)]

pub mod ambient_note;
pub mod approvals;
pub mod avatar;
pub mod brain;
pub mod camera_announce; // the announcements projection's per-camera choices.
pub mod camera_ptz; // a frame's pan and tilt offer, and the thumbnail's move answer.
pub mod caps;
pub mod fleet_local;
pub mod hardpoints;
pub mod health;
pub mod operator_affect;
pub mod pipelines;
pub mod presentation;
mod response;
pub mod sanitize;
// The Sounds card's bounds.
pub mod sounds;
// The Sound inbox card's bounds and a clip's audio part.
pub mod sound_inbox;
pub mod speaker_enroll;
pub mod tool_toggles;
// The Label queue's bounds and a turn's audio part.
pub mod label_queue;
// The Recent turns card's bounds.
pub mod turn_outcomes;
pub mod wake_inbox;
pub mod watches; // the Watches card's bounds.

pub use response::{
    validate_admin_response, validate_ambient_note, validate_brain_snapshot,
    validate_dictation_window, validate_js_safe_json_value, validate_operator_affect,
    validate_speaker_enrollment,
};

#[cfg(test)]
mod tests;
