//! The Sound inbox card's bounds, checked by the gateway before the answer leaves the socket and
//! by every Admin shell after it arrives. Ids are `clip-<n>`; labels, classes and rooms are shaped names; scores and
//! accuracies are in [0, 1]; at most 300 clips are listed. A clip's audio is the only audio an Admin answer carries:
//! one WAV part of at most 120 KB (base64), to the owner's own Admin, played in memory.

use anyhow::Result;
use vulpine_protocol::{
    AdminSoundClip, AdminSoundClipAudio, AdminSoundInbox, ADMIN_PROTOCOL_VERSION,
};

/// Clips listed (the gateway's `sound_inbox_admin::CLIPS_SHOWN`).
pub const MAX_CLIPS: usize = 300;
pub const MAX_NAMES: usize = 64;
pub const MAX_HEADS: usize = 16;
pub const MAX_VERSIONS: usize = 3;
pub const MAX_NAME: usize = 48;
/// One part's WAV bytes (`sound_inbox_admin::PART_BYTES`) as base64.
pub const MAX_PART_B64: usize = 160_000;
pub const TRIGGERS: [&str; 4] = ["class", "voice", "admin", "archive"];
pub const TRAINER_STATES: [&str; 3] = ["installed", "missing", "not_configured"];

fn named(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= MAX_NAME
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn clip_id(id: &str) -> bool {
    id.strip_prefix("clip-").is_some_and(|n| {
        !n.is_empty()
            && n.len() <= 12
            && !n.starts_with('0')
            && n.chars().all(|c| c.is_ascii_digit())
    })
}

fn unit(value: f32) -> bool {
    value.is_finite() && (0.0..=1.0).contains(&value)
}

fn valid_clip(clip: &AdminSoundClip) -> bool {
    clip_id(&clip.id)
        && clip.captured_at_ms.get() > 0
        && clip.room.as_deref().is_none_or(named)
        && TRIGGERS.contains(&clip.trigger.as_str())
        && clip.class.as_deref().is_none_or(named)
        && clip.label.as_deref().is_none_or(named)
        && clip.duration_ms <= 60_000
        && !clip.session.is_empty()
        && clip.session.len() <= 16
        && clip.session.chars().all(|c| c.is_ascii_alphanumeric())
        && clip.scores.len() <= 8
        && clip.scores.iter().all(|s| named(&s.class) && unit(s.score))
}

pub fn validate_inbox(inbox: &AdminSoundInbox) -> Result<()> {
    let names_ok = |names: &[String]| names.len() <= MAX_NAMES && names.iter().all(|n| named(n));
    let heads_ok = inbox.heads.len() <= MAX_HEADS
        && inbox.heads.iter().all(|h| {
            named(&h.name)
                && h.versions.len() <= MAX_VERSIONS
                && h.versions.iter().all(|v| {
                    v.labels.len() <= 16
                        && v.labels.iter().all(|l| named(l))
                        && v.accuracy.is_none_or(unit)
                        && v.trained_at_ms.get() > 0
                })
                && h.needs.as_deref().is_none_or(|n| {
                    n.chars().count() <= 200
                        && !n.chars().any(crate::sensitive::is_unsafe_admin_char)
                })
                && h.last_error.as_deref().is_none_or(|e| {
                    e.chars().count() <= 200
                        && !e.chars().any(crate::sensitive::is_unsafe_admin_char)
                })
                && h.classes.len() <= 16
                && h.classes.iter().all(|c| named(c))
        });
    let counts_ok = inbox.counts.len() <= MAX_NAMES * 4
        && inbox
            .counts
            .iter()
            .all(|c| named(&c.label) && c.class.as_deref().is_none_or(named));
    let lengths_ok = (10..=30).contains(&inbox.ring_seconds)
        && inbox.before_s.is_finite()
        && inbox.after_s.is_finite()
        && (0.0..=30.0).contains(&inbox.before_s)
        && (0.0..=30.0).contains(&inbox.after_s);
    if inbox.protocol_version != ADMIN_PROTOCOL_VERSION
        || inbox.observed_at_ms.get() == 0
        || !lengths_ok
        || inbox.clips.len() > MAX_CLIPS
        || !inbox.clips.iter().all(valid_clip)
        || !names_ok(&inbox.label_classes)
        || !names_ok(&inbox.classes)
        || !names_ok(&inbox.rooms)
        || !heads_ok
        || !counts_ok
        || !TRAINER_STATES.contains(&inbox.trainer.as_str())
        || inbox.note.as_deref().is_some_and(|n| {
            n.chars().count() > 200 || n.chars().any(crate::sensitive::is_unsafe_admin_char)
        })
    {
        anyhow::bail!("Admin sound inbox is invalid");
    }
    Ok(())
}

pub fn validate_audio(audio: &AdminSoundClipAudio) -> Result<()> {
    let b64 = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=');
    if !clip_id(&audio.id)
        || audio.parts == 0
        || audio.parts > 16
        || audio.part >= audio.parts
        || audio.wav_b64.is_empty()
        || audio.wav_b64.len() > MAX_PART_B64
        || !audio.wav_b64.chars().all(b64)
    {
        anyhow::bail!("Admin sound clip audio is invalid");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_protocol::AdminSoundScore;

    fn clip(id: &str, score: f32) -> AdminSoundClip {
        AdminSoundClip {
            id: id.to_string(),
            captured_at_ms: 9_u64.into(),
            room: Some("front-room".to_string()),
            trigger: "class".to_string(),
            class: Some("dog-bark".to_string()),
            label: Some("neighbors".to_string()),
            duration_ms: 10_000,
            session: "s1a2b3c4d".to_string(),
            scores: vec![AdminSoundScore {
                class: "dog-bark".to_string(),
                score,
                sustained_s: None,
            }],
        }
    }

    fn inbox(clips: Vec<AdminSoundClip>) -> AdminSoundInbox {
        AdminSoundInbox {
            protocol_version: ADMIN_PROTOCOL_VERSION,
            observed_at_ms: 10_u64.into(),
            capture: true,
            ring_seconds: 20,
            before_s: 7.0,
            after_s: 3.0,
            max_clips: 200,
            days: 30,
            label_classes: vec!["dog-bark".to_string()],
            classes: vec!["dog-bark".to_string()],
            rooms: vec!["front-room".to_string()],
            clips_total: clips.len() as u32,
            clips,
            counts: vec![],
            heads: vec![],
            trainer: "installed".to_string(),
            note: None,
        }
    }

    #[test]
    fn sound_inbox_bounds_hold_the_gateway_to_its_shape() {
        assert!(validate_inbox(&inbox(vec![clip("clip-1", 0.8)])).is_ok());
        assert!(validate_inbox(&inbox(vec![clip("clip-01", 0.8)])).is_err());
        assert!(validate_inbox(&inbox(vec![clip("clip-1", 1.4)])).is_err());
        let mut odd = clip("clip-2", 0.5);
        odd.label = Some("Neighbor's Dog".to_string());
        assert!(validate_inbox(&inbox(vec![odd])).is_err());
        let many = (1..=301).map(|n| clip(&format!("clip-{n}"), 0.5)).collect();
        assert!(validate_inbox(&inbox(many)).is_err());
    }

    #[test]
    fn sound_clip_audio_is_one_bounded_part() {
        let audio = |part: u32, parts: u32, b64: String| AdminSoundClipAudio {
            id: "clip-3".to_string(),
            part,
            parts,
            wav_b64: b64,
        };
        assert!(validate_audio(&audio(0, 3, "UklGRg==".to_string())).is_ok());
        assert!(validate_audio(&audio(3, 3, "UklGRg==".to_string())).is_err());
        assert!(validate_audio(&audio(0, 1, "x".repeat(MAX_PART_B64 + 1))).is_err());
        assert!(validate_audio(&audio(0, 1, "not base64!".to_string())).is_err());
    }
}
