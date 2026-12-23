//! The Recent turns card's bounds, checked by the gateway before the answer leaves the socket and
//! by every Admin shell after it arrives. Keys are `<ms>:<request id>`; how a turn settled, its outcome and its label
//! come from closed sets; verbs, picks, reasons and playback states are plain names; probabilities are in [0, 1]; at
//! most 50 turns. Nothing here is words.

use anyhow::{bail, Result};
use vulpine_protocol::{AdminTurnOutcome, AdminTurnOutcomes, ADMIN_PROTOCOL_VERSION};

/// Turns listed (the gateway's `false_fire_admin::TURNS_SHOWN`).
pub const MAX_TURNS: usize = 50;
pub const SETTLED: [&str; 3] = ["committed", "verb", "dropped"];
pub const OUTCOMES: [&str; 10] = [
    "barge_in",
    "cancel",
    "never_mind",
    "correction",
    "repeat",
    "undo",
    "abandoned",
    "none",
    "false_fire",
    "missed_address",
];
pub const LABEL_HOW: [&str; 2] = ["voice", "admin"];

/// A label fits its turn: a false fire on what vulpine acted on, a missed address on a `not_armed` drop.
fn label_fits(turn: &AdminTurnOutcome) -> bool {
    match turn.label.as_deref() {
        None => true,
        Some("false_fire") => turn.acted,
        Some("missed_address") => !turn.acted && turn.drop_reason.as_deref() == Some("not_armed"),
        Some(_) => false,
    }
}

pub(crate) fn plain(text: &str, max: usize) -> bool {
    !text.is_empty()
        && text.len() <= max
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-'))
}

/// A turn key: `<settled ms>:<request id or ->` (the Label queue names turns the same way).
pub fn key(text: &str) -> bool {
    text.split_once(':').is_some_and(|(t, id)| {
        !t.is_empty() && t.len() <= 20 && t.chars().all(|c| c.is_ascii_digit()) && plain(id, 96)
    })
}

fn valid_turn(turn: &AdminTurnOutcome) -> bool {
    key(&turn.key)
        && turn.settled_at_ms.get() > 0
        && SETTLED.contains(&turn.settled.as_str())
        && turn.verb.as_deref().is_none_or(|v| plain(v, 64))
        && turn.drop_reason.as_deref().is_none_or(|r| plain(r, 64))
        && OUTCOMES.contains(&turn.outcome.as_str())
        && turn
            .is_command
            .is_none_or(|p| p.is_finite() && (0.0..=1.0).contains(&p))
        && turn.top.as_deref().is_none_or(|t| plain(t, 64))
        && turn.playback.as_deref().is_none_or(|p| plain(p, 64))
        && turn
            .complete
            .is_none_or(|p| p.is_finite() && (0.0..=1.0).contains(&p))
        && turn.model.as_deref().is_none_or(|m| plain(m, 64))
        && label_fits(turn)
        && turn
            .label_how
            .as_deref()
            .is_none_or(|h| LABEL_HOW.contains(&h))
        && turn.label.is_some() == turn.label_how.is_some()
        && (turn.acted == (turn.settled != "dropped"))
}

pub fn validate(outcomes: &AdminTurnOutcomes) -> Result<()> {
    if outcomes.protocol_version != ADMIN_PROTOCOL_VERSION {
        bail!("recent turns: protocol version");
    }
    if outcomes.observed_at_ms.get() == 0 {
        bail!("recent turns: observed_at_ms");
    }
    if outcomes.turns.len() > MAX_TURNS || !outcomes.turns.iter().all(valid_turn) {
        bail!("recent turns: a turn is out of bounds");
    }
    if outcomes.note.as_deref().is_some_and(|n| {
        n.chars().count() > 200 || n.chars().any(crate::sensitive::is_unsafe_admin_char)
    }) {
        bail!("recent turns: note");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn() -> AdminTurnOutcome {
        AdminTurnOutcome {
            key: "1761500000000:sess-1-2".into(),
            settled_at_ms: 1_761_500_000_000_u64.into(),
            settled: "committed".into(),
            verb: None,
            drop_reason: None,
            outcome: "barge_in".into(),
            is_command: Some(0.91),
            top: Some("home".into()),
            playback: Some("speaking".into()),
            acted: true,
            label: Some("false_fire".into()),
            label_how: Some("voice".into()),
            veto_would_drop: Some(true),
            complete: Some(0.35),
            ask_ms: Some(246),
            model: Some("r13b-ane-l".into()),
            cuelight_veto_would_drop: Some(true),
        }
    }

    fn card(turns: Vec<AdminTurnOutcome>) -> AdminTurnOutcomes {
        AdminTurnOutcomes {
            protocol_version: ADMIN_PROTOCOL_VERSION,
            observed_at_ms: 1_u64.into(),
            outcomes: true,
            false_fire: true,
            turns,
            labeled: 1,
            note: None,
            missed_address: Some(true),
        }
    }

    #[test]
    fn a_word_free_card_passes_and_anything_else_is_refused() {
        assert!(validate(&card(vec![turn()])).is_ok());
        let bad = [
            AdminTurnOutcome {
                key: "sess-1-2".into(),
                ..turn()
            },
            AdminTurnOutcome {
                settled: "spoken".into(),
                ..turn()
            },
            AdminTurnOutcome {
                outcome: "turn the den lamp on".into(),
                ..turn()
            },
            AdminTurnOutcome {
                top: Some("turn the den lamp on".into()),
                ..turn()
            },
            AdminTurnOutcome {
                is_command: Some(1.5),
                ..turn()
            },
            AdminTurnOutcome {
                label_how: None,
                ..turn()
            },
            AdminTurnOutcome {
                acted: false,
                ..turn()
            },
            AdminTurnOutcome {
                complete: Some(1.5),
                ..turn()
            },
            AdminTurnOutcome {
                model: Some("served by the den lamp".into()),
                ..turn()
            },
        ];
        for turn in bad {
            assert!(validate(&card(vec![turn.clone()])).is_err(), "{turn:?}");
        }
        assert!(validate(&card(vec![turn(); MAX_TURNS + 1])).is_err());
    }

    #[test]
    fn a_missed_address_fits_a_not_armed_drop_only() {
        let missed = AdminTurnOutcome {
            settled: "dropped".into(),
            drop_reason: Some("not_armed".into()),
            acted: false,
            outcome: "missed_address".into(),
            label: Some("missed_address".into()),
            ..turn()
        };
        assert!(validate(&card(vec![missed.clone()])).is_ok());
        for bad in [
            AdminTurnOutcome {
                drop_reason: Some("cancel_mode_unarmed".into()),
                ..missed.clone()
            },
            AdminTurnOutcome {
                label: Some("missed_address".into()),
                ..turn()
            },
            AdminTurnOutcome {
                label: Some("false_fire".into()),
                ..missed.clone()
            },
            AdminTurnOutcome {
                label: Some("the den lamp".into()),
                ..missed
            },
        ] {
            assert!(validate(&card(vec![bad.clone()])).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_note_carries_no_control_or_hidden_direction_character() {
        let noted = |note: &str| AdminTurnOutcomes {
            note: Some(note.to_string()),
            ..card(vec![turn()])
        };
        assert!(validate(&noted("Turn traces are off, so nothing is listed.")).is_ok());
        for bad in ["a\u{1b}[2Jb", "a\nb", "a\u{202e}b", "a\u{200b}b"] {
            assert!(validate(&noted(bad)).is_err(), "{bad:?}");
        }
        assert!(validate(&noted(&"x".repeat(201))).is_err());
    }
}
