//! A camera frame's `ptz` and the `CameraPtz` answer are short closed words, a subject and at
//! most 16 preset names of at most 40 bytes (the gateway bounds both).

use vulpine_protocol::{
    AdminCameraEvent, AdminCameraFrameBytes, AdminCameraPtz, AdminCameraPtzResult,
    AdminCameraRefresh,
};

const fn fits(limit: usize) -> impl Fn(&str) -> bool {
    move |text: &str| text.len() <= limit && !text.chars().any(char::is_control)
}

/// Whether a frame row's `ptz` fits.
pub fn ptz_bounded(ptz: &AdminCameraPtz) -> bool {
    ptz.presets.len() <= 16 && ptz.presets.iter().all(|name| fits(40)(name))
}

/// A `CameraPtz` answer that does not fit is refused.
pub fn check(result: &AdminCameraPtzResult) -> anyhow::Result<()> {
    anyhow::ensure!(bounded(result), "Admin camera PTZ answer is invalid");
    Ok(())
}

/// Whether a `CameraPtz` answer fits.
pub fn bounded(result: &AdminCameraPtzResult) -> bool {
    fits(160)(&result.subject)
        && [&result.backend, &result.command, &result.error]
            .into_iter()
            .flatten()
            .all(|word| fits(80)(word))
}

/// One part's JPEG bytes (the gateway's `camera_frame_push::PART_BYTES`) as base64.
pub const MAX_PART_B64: usize = 160_000;
/// The most parts a frame has (`MAX_FRAME_BYTES`, 4 MiB, in 120,000-byte parts).
pub const MAX_PARTS: u32 = 35;

/// A frames answer that does not fit is refused: at most 64 bounded rows, a bounded `last_event` and a
/// bounded `refresh`.
pub fn check_frames(frames: &vulpine_protocol::AdminCameraFramesSnapshot) -> anyhow::Result<()> {
    anyhow::ensure!(
        frames.protocol_version == vulpine_protocol::ADMIN_PROTOCOL_VERSION
            && frames.observed_at_ms.get() != 0
            && frames.frames.len() <= 64
            && frames
                .frames
                .iter()
                .all(super::response::camera_frame_is_bounded)
            && frames.last_event.as_ref().is_none_or(event_bounded)
            && frames.refresh.as_ref().is_none_or(refresh_bounded)
            && frames.ended.len() <= 16
            && frames.ended.iter().all(refresh_bounded)
            && frames
                .large
                .as_ref()
                .is_none_or(super::response::camera_frame_is_bounded)
            && frames.duplicate_numbers.len() <= 64
            && frames
                .duplicate_numbers
                .iter()
                .all(|n| (1..1000).contains(n)),
        "Admin camera frames projection is invalid"
    );
    Ok(())
}

/// The closed words a refresh's `outcome` may be.
pub const REFRESH_OUTCOMES: [&str; 6] = ["fresh", "waiting", "stale", "failed", "live", "busy"];

/// Whether a frames answer's `refresh` fits: a closed outcome, a map subject when it names one, at most 64
/// presses and a short reason.
pub fn refresh_bounded(refresh: &AdminCameraRefresh) -> bool {
    REFRESH_OUTCOMES.contains(&refresh.outcome.as_str())
        && refresh.pressed <= 64
        && refresh.stale.len() <= 64
        && refresh
            .stale
            .iter()
            .all(|subject| !subject.is_empty() && fits(80)(subject))
        && refresh
            .subject
            .as_ref()
            .is_none_or(|subject| !subject.is_empty() && fits(80)(subject))
        && refresh.error.as_ref().is_none_or(|why| fits(160)(why))
}

/// Whether a frames answer's `last_event` fits: a map subject and a time.
pub fn event_bounded(event: &AdminCameraEvent) -> bool {
    !event.subject.is_empty() && fits(80)(&event.subject) && event.at_ms.get() > 0
}

/// A `CameraFrameBytes` answer that does not fit is refused: a bare frame name, a part inside its count and pure
/// base64 within the part bound.
pub fn check_bytes(part: &AdminCameraFrameBytes) -> anyhow::Result<()> {
    let b64 = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=');
    anyhow::ensure!(
        crate::frames::frame_file_is_safe(&part.file)
            && (1..=MAX_PARTS).contains(&part.parts)
            && part.part < part.parts
            && !part.jpeg_b64.is_empty()
            && part.jpeg_b64.len() <= MAX_PART_B64
            && part.jpeg_b64.chars().all(b64),
        "Admin camera frame bytes are invalid"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_part_is_a_bare_name_a_part_in_its_count_and_bounded_base64() {
        let part = |file: &str, part: u32, parts: u32, b64: String| AdminCameraFrameBytes {
            file: file.into(),
            part,
            parts,
            jpeg_b64: b64,
        };
        assert!(check_bytes(&part("camera-1.jpg", 0, 1, "/9j/4AAQ".into())).is_ok());
        assert!(check_bytes(&part("camera-1.jpg", 1, 2, "A".repeat(MAX_PART_B64))).is_ok());
        assert!(check_bytes(&part("../camera-1.jpg", 0, 1, "AAAA".into())).is_err());
        assert!(check_bytes(&part("camera-1.jpg", 1, 1, "AAAA".into())).is_err());
        assert!(check_bytes(&part("camera-1.jpg", 0, 0, "AAAA".into())).is_err());
        assert!(check_bytes(&part("camera-1.jpg", 0, MAX_PARTS + 1, "AAAA".into())).is_err());
        assert!(check_bytes(&part("camera-1.jpg", 0, 1, String::new())).is_err());
        assert!(check_bytes(&part("camera-1.jpg", 0, 1, "not base64!".into())).is_err());
        assert!(check_bytes(&part("camera-1.jpg", 0, 1, "A".repeat(MAX_PART_B64 + 1))).is_err());
    }

    #[test]
    fn a_frames_answers_refresh_is_a_closed_outcome_and_a_short_reason() {
        let refresh =
            |outcome: &str, subject: Option<&str>, error: Option<String>| AdminCameraRefresh {
                subject: subject.map(str::to_string),
                outcome: outcome.into(),
                pressed: 1,
                stale: Vec::new(),
                error,
                at_ms: None,
            };
        for outcome in REFRESH_OUTCOMES {
            assert!(refresh_bounded(&refresh(outcome, Some("front-door"), None)));
        }
        assert!(refresh_bounded(&refresh(
            "failed",
            None,
            Some("ConnectionRefusedError".into())
        )));
        assert!(!refresh_bounded(&refresh("done", None, None)));
        assert!(!refresh_bounded(&refresh("fresh", Some(""), None)));
        assert!(!refresh_bounded(&refresh(
            "failed",
            None,
            Some("x".repeat(161))
        )));
        assert!(!refresh_bounded(&AdminCameraRefresh {
            pressed: 65,
            ..refresh("fresh", None, None)
        }));
        assert!(refresh_bounded(&AdminCameraRefresh {
            stale: vec!["garden".into()],
            ..refresh("stale", None, None)
        }));
        assert!(!refresh_bounded(&AdminCameraRefresh {
            stale: vec![String::new()],
            ..refresh("stale", None, None)
        }));
    }

    #[test]
    fn a_frames_answers_event_is_a_subject_and_a_time() {
        let event = |subject: &str, at: u64| AdminCameraEvent {
            subject: subject.into(),
            at_ms: at.into(),
        };
        assert!(event_bounded(&event("camera-1", 5)));
        assert!(!event_bounded(&event("", 5)));
        assert!(!event_bounded(&event("camera-1", 0)));
        assert!(!event_bounded(&event(&"c".repeat(81), 5)));
    }
}
