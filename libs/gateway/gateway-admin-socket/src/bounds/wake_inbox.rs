//! The Wake inbox card's bounds, checked by the gateway before the answer leaves the socket and by
//! every Admin shell after it arrives. Ids are the bridge's (lowercase letters and digits); actions, labels and how a
//! label was set come from closed sets; scores are in [0, 1]; rooms are shaped names; the wake word and the why are
//! short plain text; at most 150 wakes, 24 hours and 21 score bins. A wake's audio is one WAV part of at most 120 KB
//! (base64), to the owner's own Admin, played in memory.

use anyhow::{bail, Result};
use vulpine_protocol::{AdminWake, AdminWakeClipAudio, AdminWakeInbox, ADMIN_PROTOCOL_VERSION};

/// Wakes listed (the gateway's `wake_inbox_admin::WAKES_SHOWN`).
pub const MAX_WAKES: usize = 150;
pub const MAX_HOURS: usize = 24;
pub const MAX_BINS: usize = 21;
pub const MAX_ROOMS: usize = 16;
/// One part's WAV bytes (`wake_inbox_admin::PART_BYTES`) as base64.
pub const MAX_PART_B64: usize = 160_000;
pub const ACTIONS: [&str; 5] = [
    "run",
    "queued_busy",
    "ignored_stop",
    "stop_word",
    "no_request",
];
pub const LABELS: [&str; 2] = ["real", "false"];
pub const LABEL_HOW: [&str; 4] = ["hand", "admin", "false_fire_voice", "false_fire_admin"];

/// A bridge wake id: 1 to 32 lowercase letters and digits.
pub fn wake_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

fn room(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 48
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
}

/// Short plain text: letters, digits, spaces and plain punctuation (never `?`, `#`, `<`, `>`, `/` or `~`).
pub fn plain_text(text: &str, max: usize) -> bool {
    !text.is_empty()
        && text.len() <= max
        && text.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(
                    c,
                    ' ' | ',' | '.' | ';' | ':' | '(' | ')' | '\'' | '-' | '_'
                )
        })
}

fn score(p: Option<f32>) -> bool {
    p.is_none_or(|p| p.is_finite() && (0.0..=1.0).contains(&p))
}

/// One wake within the card's bounds (the gateway drops a bridge row that is not).
pub fn valid_wake(wake: &AdminWake) -> bool {
    wake_id(&wake.id)
        && wake.at_ms.get() > 0
        && wake.room.as_deref().is_none_or(room)
        && wake.wake.as_deref().is_none_or(|w| plain_text(w, 32))
        && score(wake.avg)
        && score(wake.max)
        && ACTIONS.contains(&wake.action.as_str())
        && wake.why.as_deref().is_none_or(|w| plain_text(w, 160))
        && wake
            .outcome
            .as_deref()
            .is_none_or(|o| plain_text(o, 48) && !o.contains(' '))
        && wake.clip_ms.is_none_or(|ms| ms > 0 && ms <= 60_000)
        && wake.label.as_deref().is_none_or(|l| LABELS.contains(&l))
        && wake
            .label_how
            .as_deref()
            .is_none_or(|h| LABEL_HOW.contains(&h))
        && (wake.label_how.is_none() || wake.label.is_some())
}

pub fn validate_inbox(inbox: &AdminWakeInbox) -> Result<()> {
    if inbox.protocol_version != ADMIN_PROTOCOL_VERSION {
        bail!("wake inbox: protocol version");
    }
    if inbox.observed_at_ms.get() == 0 {
        bail!("wake inbox: observed_at_ms");
    }
    if inbox.wakes.len() > MAX_WAKES || !inbox.wakes.iter().all(valid_wake) {
        bail!("wake inbox: a wake is out of bounds");
    }
    if inbox.rooms.len() > MAX_ROOMS || !inbox.rooms.iter().all(|r| room(r)) {
        bail!("wake inbox: rooms");
    }
    if inbox.hours.len() > MAX_HOURS || inbox.hours.iter().any(|h| h.hour_ms.get() == 0) {
        bail!("wake inbox: hours");
    }
    let bins_ok = inbox.score_bins.iter().all(|b| {
        b.lo.is_finite()
            && b.hi.is_finite()
            && (0.0..=1.0).contains(&b.lo)
            && b.lo < b.hi
            && b.hi <= 1.0
    });
    if inbox.score_bins.len() > MAX_BINS || !bins_ok {
        bail!("wake inbox: score bins");
    }
    if inbox.note.as_deref().is_some_and(|n| {
        n.chars().count() > 200 || n.chars().any(crate::sensitive::is_unsafe_admin_char)
    }) {
        bail!("wake inbox: note");
    }
    Ok(())
}

pub fn validate_audio(audio: &AdminWakeClipAudio) -> Result<()> {
    let b64 = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=');
    if !wake_id(&audio.id)
        || audio.parts == 0
        || audio.parts > 16
        || audio.part >= audio.parts
        || audio.wav_b64.is_empty()
        || audio.wav_b64.len() > MAX_PART_B64
        || !audio.wav_b64.chars().all(b64)
    {
        bail!("Admin wake clip audio is invalid");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_protocol::{AdminWakeHour, AdminWakeScoreBin};

    fn wake(id: &str) -> AdminWake {
        AdminWake {
            id: id.to_string(),
            at_ms: 1_761_580_800_000.into(),
            room: Some("kitchen".into()),
            wake: Some("Fox Nine".into()),
            avg: Some(0.97),
            max: Some(1.0),
            action: "run".into(),
            why: Some("a wake request with the bridge idle: streamed to the gateway".into()),
            outcome: Some("played".into()),
            clip_ms: Some(6_000),
            label: Some("false".into()),
            label_how: Some("false_fire_voice".into()),
        }
    }

    fn inbox(wakes: Vec<AdminWake>) -> AdminWakeInbox {
        AdminWakeInbox {
            protocol_version: ADMIN_PROTOCOL_VERSION,
            observed_at_ms: 1.into(),
            bridges: 1,
            rooms: vec!["kitchen".into()],
            wakes,
            wakes_total: 1,
            real: 0,
            false_wakes: 1,
            unlabeled: 0,
            hours: vec![AdminWakeHour {
                hour_ms: 1_761_580_800_000.into(),
                total: 1,
                real: 0,
                false_wakes: 1,
            }],
            score_bins: vec![AdminWakeScoreBin {
                lo: 0.97,
                hi: 0.98,
                real: 0,
                false_wakes: 1,
                unlabeled: 0,
            }],
            note: None,
        }
    }

    #[test]
    fn wake_inbox_bounds_take_a_real_card_and_refuse_what_is_out_of_shape() {
        assert!(validate_inbox(&inbox(vec![wake("mh9x2k1")])).is_ok());
        for bad in [
            AdminWake {
                id: "Mh9/../x".into(),
                ..wake("a")
            },
            AdminWake {
                avg: Some(1.5),
                ..wake("a")
            },
            AdminWake {
                action: "maybe".into(),
                ..wake("a")
            },
            AdminWake {
                label: Some("dog".into()),
                ..wake("a")
            },
            AdminWake {
                why: Some("see https://x?y".into()),
                ..wake("a")
            },
            AdminWake {
                room: Some("/Users/x".into()),
                ..wake("a")
            },
            AdminWake {
                label: None,
                ..wake("a")
            },
        ] {
            assert!(
                validate_inbox(&inbox(vec![bad.clone()])).is_err(),
                "{bad:?}"
            );
        }
        assert!(validate_inbox(&inbox(vec![wake("a"); MAX_WAKES + 1])).is_err());
    }

    #[test]
    fn wake_audio_is_one_bounded_base64_part() {
        let audio = |part: u32, parts: u32, b64: &str| AdminWakeClipAudio {
            id: "mh9x2k1".into(),
            part,
            parts,
            wav_b64: b64.to_string(),
        };
        assert!(validate_audio(&audio(0, 2, "UklGRg==")).is_ok());
        assert!(validate_audio(&audio(2, 2, "UklGRg==")).is_err());
        assert!(validate_audio(&audio(0, 2, "")).is_err());
        assert!(validate_audio(&audio(0, 2, "not base64!")).is_err());
        assert!(validate_audio(&audio(0, 1, &"A".repeat(MAX_PART_B64 + 1))).is_err());
    }
}
