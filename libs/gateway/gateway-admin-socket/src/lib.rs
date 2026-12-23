//! The Admin owner-socket rules a gateway and every Admin shell share: the marker files, the socket's path, the text
//! gate, the response bounds and the client. A gateway re-exports each item, so one definition decides both ends of the
//! socket, and a TUI, GPUI or phone shell links this crate instead of a whole gateway.
//!
//! - `markers`: the owner and endpoint marker names and bytes, the wire bounds.
//! - `socket`: `<state>/admin/<socket_name>` and the portable-name rule.
//! - `roots`: the vulpine XDG roots the socket path resolves under.
//! - `frames`: the camera-frame name rule and its bounds.
//! - `sensitive`: the sensitive-text gate (`sensitive_admin_text`).
//! - `log_scrub`: `scrub_log_line`, the floor under every log sink: no token, secret, parser echo or home-folder name.
//! - `bounds` (feature `bounds`, default): `validate_admin_response` and every bound it reads,
//!   one definition the gateway re-exports.
//! - `client` (feature `client`, default): the request transport; `request_admin` checks the
//!   response with `bounds::validate_admin_response`, `request_admin_with` takes the caller's.
//! - `tolerant` (feature `bounds`): a reply that does not decode whole, read row by row; a
//!   note names every row left out.
//! - `live_sessions` (feature `bounds`): the live-sessions projection of the presentation snapshot,
//!   one decision for the Admin's list and the gateway's `live_sessions` door verb.

pub mod frames;
// The scrubber every log sink passes a line through.
pub mod log_scrub;
// The gateway's one launchd job, as Stop, Start and Restart reach it.
pub mod gateway_service;
pub mod markers;
// The roots live in the protocol crate.
pub use vulpine_protocol::roots;
pub mod sensitive;
pub mod socket;

#[cfg(feature = "bounds")]
pub mod bounds;

#[cfg(feature = "client")]
pub mod client;

// An Admin reply read row by row when it does not decode whole.
#[cfg(feature = "bounds")]
pub mod tolerant;

// `bounds`, not `client`: the row type and the projection need the protocol crate and serde only, so
// the Admin's Live sessions window reads the same rows without tokio.
#[cfg(feature = "bounds")]
pub mod live_sessions;
// The session faults in plain words, worded by the gateway on each presentation row.
#[cfg(feature = "bounds")]
pub mod plain_faults;

// The Satellite fleet card's rows, a projection of the presentation snapshot like the above.
#[cfg(feature = "bounds")]
pub mod satellite_fleet;

#[cfg(feature = "bounds")]
pub mod voice_snapshot_bundle;

#[cfg(test)]
mod tests;

/// No Admin response name is one the gateway socket's sanitizer rewrites.
#[cfg(test)]
mod wire_names_tests;
