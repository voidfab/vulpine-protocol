//! The announcements projection's per-camera choices are a handful of short names. The gateway keeps at
//! most 64 cameras (its `MAX_CAMERAS`) and names of at most 128 bytes.

use vulpine_protocol::AdminCameraAnnounce;

/// Cameras the gateway keeps.
pub const MAX_CAMERAS: usize = 64;
/// The longest camera name, place, label or reason.
pub const MAX_TEXT: usize = 128;

/// Whether `cameras` fit the bounds (absent fits).
pub fn cameras_bounded(cameras: Option<&Vec<AdminCameraAnnounce>>) -> bool {
    let fits = |text: &str| text.len() <= MAX_TEXT && !text.chars().any(char::is_control);
    cameras.is_none_or(|cameras| {
        cameras.len() <= MAX_CAMERAS
            && cameras.iter().all(|row| {
                [
                    row.place.as_deref(),
                    row.last_label.as_deref(),
                    row.last_held_reason.as_deref(),
                ]
                .into_iter()
                .flatten()
                .chain([row.camera.as_str()])
                .all(fits)
            })
    })
}
