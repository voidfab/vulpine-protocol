//! The camera-frame rules the gateway writes by and the Admin shells read by.

/// The subdirectory beside the Admin socket that holds the frames.
pub const FRAMES_DIR: &str = "frames";
/// A frame bigger than this is not a 240-px JPEG; refuse it.
pub const MAX_FRAME_BYTES: u64 = 4 * 1024 * 1024;

/// A bare file name the adapter may hand back and the Admin app may open:
/// `camera-1.jpg`, `event-1789266825.816035-xjxzy1.jpg`. No separators, no
/// dot-files, nothing but a JPEG.
pub fn frame_file_is_safe(name: &str) -> bool {
    name.len() <= 96
        && name.len() > 4
        && name.ends_with(".jpg")
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}
