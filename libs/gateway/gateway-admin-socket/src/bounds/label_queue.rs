//! The Label queue's bounds, checked by the gateway before the answer leaves the socket and by every Admin shell after
//! it arrives. Keys are the Recent turns card's (`<ms>:<request id>`), scores are in [0, 1], verbs and picks are plain
//! names, and there are at most 200 turns.
//!
//! The texts are `spoken`, the turn's words, and its `context` lines: each at most 200 characters with no control
//! characters, the gaps between them at most a day. A turn's audio is one WAV part of at most 120 KB (base64), for the
//! owner's own Admin, played in memory.
//!
//! Kinds, labels and answers come from closed sets. A decision gate drop's kind is `gate_drop`. The `0` answer has the
//! label `unsure`, and the `fox` answer ("That was Fox speaking") the label `echo`: neither says that the turn was
//! meant for the assistant or that it was not. `teach` and `offered` are words from closed sets too. The wake-less
//! block's progress is counts, the served identity a plain name, the reserved slots at most a page and the uniform ones
//! at most those.

use anyhow::{bail, Result};
use vulpine_protocol::{
    AdminLabelClipAudio, AdminLabelContext, AdminLabelQueue, AdminLabelQueueItem,
    AdminLabelWakeless, ADMIN_PROTOCOL_VERSION,
};

use super::turn_outcomes::{key, plain};

/// Turns listed (the gateway's `label_queue::ITEMS_SHOWN`).
pub const MAX_ITEMS: usize = 200;
/// A kept final's words (and each context line), in characters.
pub const MAX_SPOKEN_CHARS: usize = 200;
/// The most a context gap (the request before, the utterance after) may be.
pub const MAX_GAP_MS: u32 = 86_400_000;
/// One part's WAV bytes (`label_queue::PART_BYTES`) as base64.
pub const MAX_PART_B64: usize = 160_000;
/// Parts one turn's audio may take. The gateway's longest clip (`label_queue::AUDIO_MS_MAX` at 24 kHz) is 4 parts;
/// the bound is twice that, so a gateway that keeps longer clips does not need a newer Admin.
pub const MAX_PARTS: u32 = 8;
pub const KINDS: [&str; 4] = [
    "armed_final",
    "not_armed_final",
    "wake_candidate",
    "gate_drop",
];
pub const LABELS: [&str; 5] = [
    "false_fire",
    "missed_address",
    "confirmed",
    "unsure",
    "echo",
];
pub const ANSWERS: [&str; 4] = ["yes", "no", "unsure", "fox"];
/// The reserved slot a turn sits on (the gateway's `label_queue_quota.rs`).
pub const OFFERED: [&str; 2] = ["uniform", "wakeless"];
/// A sitting's turns (the gateway's `label_queue::PAGE_MAX`) and the most a class count may say.
pub const MAX_SLOTS: u32 = 12;
pub const MAX_COUNT: u32 = 1_000_000;
/// Why a turn is offered first (the gateway's `label_queue_rank.rs`).
pub const TEACH: [&str; 11] = [
    "barge_in",
    "cancel",
    "never_mind",
    "undo",
    "abandoned",
    "veto",
    "low_p",
    "decision_gate",
    "wake",
    "repeat",
    "high_p",
];

fn spoken(text: &str) -> bool {
    !text.is_empty()
        && text.chars().count() <= MAX_SPOKEN_CHARS
        && !text.chars().any(char::is_control)
}

/// Every line a bounded text, every gap at most a day.
fn context_fits(context: &AdminLabelContext) -> bool {
    let line = |t: &Option<String>| t.as_deref().is_none_or(spoken);
    spoken(&context.question)
        && spoken(&context.score_says)
        && [
            &context.doing,
            &context.reply_head,
            &context.before,
            &context.after,
            &context.device,
        ]
        .into_iter()
        .all(line)
        && [context.before_ms, context.after_ms]
            .into_iter()
            .all(|gap| gap.is_none_or(|ms| ms <= MAX_GAP_MS))
}

/// A label fits its turn and says what it says: a false fire is an armed final, not addressed; a missed address is a
/// drop, addressed; a confirmation keeps how the turn settled (an armed final addressed, a drop not).
fn label_fits(item: &AdminLabelQueueItem) -> bool {
    let armed = item.kind == "armed_final";
    match (item.label.as_deref(), item.addressed) {
        (None, None) => true,
        (Some("false_fire"), Some(false)) => armed,
        (Some("missed_address"), Some(true)) => !armed,
        (Some("confirmed"), Some(addressed)) => addressed == armed,
        (Some("unsure" | "echo"), None) => true,
        _ => false,
    }
}

fn valid_item(item: &AdminLabelQueueItem) -> bool {
    key(&item.key)
        && item.settled_at_ms.get() > 0
        && KINDS.contains(&item.kind.as_str())
        && item.verb.as_deref().is_none_or(|v| plain(v, 64))
        && (item.verb.is_none() || item.kind == "armed_final")
        && item
            .is_command
            .is_none_or(|p| p.is_finite() && (0.0..=1.0).contains(&p))
        && item.top.as_deref().is_none_or(|t| plain(t, 64))
        && item.spoken.as_deref().is_none_or(spoken)
        && item.span_ms.is_none_or(|ms| ms <= 600_000)
        && label_fits(item)
        && item.teach.as_deref().is_none_or(|t| TEACH.contains(&t))
        && item.context.as_ref().is_none_or(context_fits)
        && item.offered.as_deref().is_none_or(|o| OFFERED.contains(&o))
}

/// The wake-less block's progress.
fn wakeless_fits(w: &AdminLabelWakeless) -> bool {
    w.model.as_deref().is_none_or(|m| plain(m, 64))
        && w.addressed <= MAX_COUNT
        && w.not_addressed <= MAX_COUNT
        && w.per_class <= MAX_COUNT
        && w.uniform <= w.addressed.saturating_add(w.not_addressed)
        && w.slots <= MAX_SLOTS
        && w.uniform_slots <= w.slots
}

pub fn validate_queue(queue: &AdminLabelQueue) -> Result<()> {
    if queue.protocol_version != ADMIN_PROTOCOL_VERSION {
        bail!("label queue: protocol version");
    }
    if queue.observed_at_ms.get() == 0 {
        bail!("label queue: observed_at_ms");
    }
    if queue.items.len() > MAX_ITEMS || !queue.items.iter().all(valid_item) {
        bail!("label queue: a turn is out of bounds");
    }
    if queue.note.as_deref().is_some_and(|n| {
        n.chars().count() > 200 || n.chars().any(crate::sensitive::is_unsafe_admin_char)
    }) {
        bail!("label queue: note");
    }
    if !queue.wakeless.as_ref().is_none_or(wakeless_fits) {
        bail!("label queue: wake-less progress");
    }
    Ok(())
}

pub fn validate_audio(audio: &AdminLabelClipAudio) -> Result<()> {
    let b64 = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=');
    if !key(&audio.key)
        || audio.parts == 0
        || audio.parts > MAX_PARTS
        || audio.part >= audio.parts
        || audio.wav_b64.is_empty()
        || audio.wav_b64.len() > MAX_PART_B64
        || !audio.wav_b64.chars().all(b64)
    {
        bail!("Admin label clip audio is invalid");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item() -> AdminLabelQueueItem {
        AdminLabelQueueItem {
            key: "1761500000000:sess-1-2".into(),
            settled_at_ms: 1_761_500_000_000_u64.into(),
            kind: "not_armed_final".into(),
            verb: None,
            is_command: Some(0.31),
            top: Some("command".into()),
            spoken: Some("could you pass the salt, please?".into()),
            span_ms: Some(1_800),
            playable: true,
            label: None,
            addressed: None,
            teach: Some("high_p".into()),
            context: Some(context()),
            offered: None,
        }
    }

    fn context() -> AdminLabelContext {
        AdminLabelContext {
            question: "vulpine dropped this: was it for vulpine?".into(),
            score_says: "The model thought 31% likely it was for vulpine; nothing was armed, so vulpine let it go."
                .into(),
            doing: Some("vulpine was idle.".into()),
            reply_head: None,
            before: Some("what time is it".into()),
            before_ms: Some(40_000),
            after: None,
            after_ms: None,
            device: Some("the Glyph in the office".into()),
        }
    }

    fn queue(items: Vec<AdminLabelQueueItem>) -> AdminLabelQueue {
        AdminLabelQueue {
            protocol_version: ADMIN_PROTOCOL_VERSION,
            observed_at_ms: 1_u64.into(),
            outcomes: true,
            false_fire: true,
            missed_address: true,
            words: true,
            audio: true,
            items,
            false_fires: 0,
            missed_addresses: 0,
            confirmed: 0,
            unlabeled: 1,
            note: None,
            unsure: Some(0),
            echo_held: Some(0),
            echo_labeled: Some(0),
            fox_speaking: Some(0),
            wakeless: None,
        }
    }

    #[test]
    fn a_queue_in_bounds_passes_and_anything_else_is_refused() {
        assert!(validate_queue(&queue(vec![item()])).is_ok());
        let labeled = |label: &str, addressed: bool, kind: &str| AdminLabelQueueItem {
            label: Some(label.into()),
            addressed: Some(addressed),
            kind: kind.into(),
            spoken: None,
            ..item()
        };
        for good in [
            // An armed final's words are kept now.
            AdminLabelQueueItem {
                kind: "armed_final".into(),
                ..item()
            },
            AdminLabelQueueItem {
                context: None,
                ..item()
            },
            labeled("false_fire", false, "armed_final"),
            labeled("missed_address", true, "not_armed_final"),
            labeled("missed_address", true, "wake_candidate"),
            labeled("confirmed", true, "armed_final"),
            labeled("confirmed", false, "not_armed_final"),
            labeled("missed_address", true, "gate_drop"),
            labeled("confirmed", false, "gate_drop"),
            AdminLabelQueueItem {
                label: Some("unsure".into()),
                addressed: None,
                ..item()
            },
            // "That was Fox speaking" says neither way, on any kind.
            AdminLabelQueueItem {
                label: Some("echo".into()),
                addressed: None,
                ..item()
            },
            AdminLabelQueueItem {
                label: Some("echo".into()),
                addressed: None,
                kind: "armed_final".into(),
                ..item()
            },
        ] {
            assert!(
                validate_queue(&queue(vec![good.clone()])).is_ok(),
                "{good:?}"
            );
        }
        let bad = [
            AdminLabelQueueItem {
                key: "sess-1-2".into(),
                ..item()
            },
            AdminLabelQueueItem {
                kind: "maybe".into(),
                ..item()
            },
            AdminLabelQueueItem {
                context: Some(AdminLabelContext {
                    question: String::new(),
                    ..context()
                }),
                ..item()
            },
            AdminLabelQueueItem {
                context: Some(AdminLabelContext {
                    after: Some("a\nb".into()),
                    ..context()
                }),
                ..item()
            },
            AdminLabelQueueItem {
                context: Some(AdminLabelContext {
                    before_ms: Some(MAX_GAP_MS + 1),
                    ..context()
                }),
                ..item()
            },
            AdminLabelQueueItem {
                spoken: Some("x".repeat(201)),
                ..item()
            },
            AdminLabelQueueItem {
                spoken: Some("line\nbreak".into()),
                ..item()
            },
            AdminLabelQueueItem {
                is_command: Some(1.5),
                ..item()
            },
            AdminLabelQueueItem {
                top: Some("turn the den lamp on".into()),
                ..item()
            },
            labeled("false_fire", false, "not_armed_final"),
            labeled("missed_address", true, "armed_final"),
            labeled("confirmed", false, "armed_final"),
            labeled("false_fire", true, "armed_final"),
            AdminLabelQueueItem {
                label: Some("maybe".into()),
                addressed: Some(true),
                ..item()
            },
            AdminLabelQueueItem {
                label: Some("confirmed".into()),
                ..item()
            },
            labeled("unsure", true, "armed_final"),
            labeled("echo", false, "not_armed_final"),
            labeled("false_fire", false, "gate_drop"),
            AdminLabelQueueItem {
                teach: Some("because".into()),
                ..item()
            },
        ];
        for b in bad {
            assert!(validate_queue(&queue(vec![b.clone()])).is_err(), "{b:?}");
        }
        assert!(validate_queue(&queue(vec![item(); MAX_ITEMS + 1])).is_err());
        assert!(validate_queue(&AdminLabelQueue {
            protocol_version: 0,
            ..queue(vec![])
        })
        .is_err());
    }

    /// A reserved slot's word and the wake-less block's progress.
    #[test]
    fn a_reserved_slot_and_the_wakeless_progress_are_bounded() {
        let progress = AdminLabelWakeless {
            model: Some("r13b-ane-l".into()),
            addressed: 10,
            not_addressed: 46,
            per_class: 30,
            uniform: 3,
            slots: 6,
            uniform_slots: 3,
        };
        let with = |offered: Option<&str>, wakeless: AdminLabelWakeless| AdminLabelQueue {
            wakeless: Some(wakeless),
            ..queue(vec![AdminLabelQueueItem {
                offered: offered.map(str::to_string),
                ..item()
            }])
        };
        for offered in [None, Some("uniform"), Some("wakeless")] {
            assert!(
                validate_queue(&with(offered, progress.clone())).is_ok(),
                "{offered:?}"
            );
        }
        assert!(validate_queue(&with(Some("random"), progress.clone())).is_err());
        for bad in [
            AdminLabelWakeless {
                model: Some("r13b ane l".into()),
                ..progress.clone()
            },
            AdminLabelWakeless {
                slots: MAX_SLOTS + 1,
                uniform_slots: 0,
                ..progress.clone()
            },
            AdminLabelWakeless {
                uniform_slots: 7,
                ..progress.clone()
            },
            AdminLabelWakeless {
                uniform: 57,
                ..progress.clone()
            },
            AdminLabelWakeless {
                addressed: MAX_COUNT + 1,
                ..progress.clone()
            },
        ] {
            assert!(validate_queue(&with(None, bad.clone())).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn an_audio_part_is_one_bounded_base64_part_of_a_turn() {
        let audio = |key: &str, part: u32, parts: u32, b64: &str| AdminLabelClipAudio {
            key: key.into(),
            part,
            parts,
            wav_b64: b64.into(),
        };
        assert!(validate_audio(&audio("1:sess-1-2", 0, 4, "UklGRg==")).is_ok());
        assert!(validate_audio(&audio("1:sess-1-2", 4, 4, "UklGRg==")).is_err());
        assert!(validate_audio(&audio("1:sess-1-2", 0, MAX_PARTS + 1, "UklGRg==")).is_err());
        assert!(validate_audio(&audio("../x", 0, 1, "UklGRg==")).is_err());
        assert!(validate_audio(&audio("1:sess-1-2", 0, 1, "not base64!")).is_err());
        assert!(validate_audio(&audio("1:sess-1-2", 0, 1, &"A".repeat(MAX_PART_B64 + 1))).is_err());
    }
}
