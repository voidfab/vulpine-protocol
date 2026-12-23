//! The Sounds card's bounds, checked by the gateway before the answer leaves the socket and by every
//! Admin shell after it arrives. The gateway keeps at most 32 rules (8 proposed), 32 rooms and 32 custom classes beside
//! its built-ins; scores are in [0, 1]; a rule's line that reads like a secret is withheld before it gets here. Class
//! labels and scores only: nothing here can carry audio.

use anyhow::Result;
use vulpine_protocol::{AdminSoundRule, AdminSoundsSnapshot, ADMIN_PROTOCOL_VERSION};

use crate::sensitive::{is_unsafe_admin_char, sensitive_admin_text};

/// Rules the gateway keeps (its `MAX_RULES`).
pub const MAX_RULES: usize = 32;
pub const MAX_ROOMS: usize = 32;
/// Built-ins plus 32 custom classes.
pub const MAX_CLASSES: usize = 64;
pub const MAX_ENGINES: usize = 16;
pub const MAX_LIVE: usize = 8;
pub const MAX_LINE: usize = 160;
pub const MAX_NAME: usize = 48;
pub const RULE_STATES: [&str; 2] = ["active", "proposed"];
pub const ORIGINS: [&str; 2] = ["admin", "brain"];
pub const ENGINE_STATES: [&str; 3] = ["running", "configured", "not_configured"];

fn valid_rule_id(id: &str) -> bool {
    id.strip_prefix("rule-").is_some_and(|n| {
        !n.is_empty()
            && n.len() <= 12
            && !n.starts_with('0')
            && n.chars().all(|c| c.is_ascii_digit())
    })
}

/// A class, room or engine name: lowercase words of `[a-z0-9]` joined by `-` (an engine may carry `head:`).
fn named(text: &str) -> bool {
    let bare = text.strip_prefix("head:").unwrap_or(text);
    !bare.is_empty()
        && text.len() <= MAX_NAME
        && bare
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn score(value: f32) -> bool {
    value.is_finite() && (0.0..=1.0).contains(&value)
}

fn valid_rule(rule: &AdminSoundRule) -> bool {
    let short = |t: &Option<String>, max: usize| {
        t.as_deref()
            .is_none_or(|t| t.chars().count() <= max && !t.chars().any(is_unsafe_admin_char))
    };
    valid_rule_id(&rule.id)
        && named(&rule.class)
        && named(&rule.room)
        && RULE_STATES.contains(&rule.state.as_str())
        && ORIGINS.contains(&rule.origin.as_str())
        && (2..=7_200).contains(&rule.for_seconds)
        && (1..=1_440).contains(&rule.cooldown_minutes)
        && rule
            .window
            .as_deref()
            .is_none_or(|w| w.len() == 11 && !w.chars().any(is_unsafe_admin_char))
        && short(&rule.say, MAX_LINE)
        && rule.say.as_deref().is_none_or(|s| !sensitive_admin_text(s))
        && short(&rule.home_subject, 80)
        && short(&rule.home_verb, 16)
        && rule.home_value.is_none_or(f64::is_finite)
        && !rule.condition.is_empty()
        && rule.condition.chars().count() <= 200
        && !rule.condition.chars().any(is_unsafe_admin_char)
        && rule.last_action.as_ref().is_none_or(|a| {
            a.subject.chars().count() <= 80
                && !a.subject.chars().any(is_unsafe_admin_char)
                && a.verb.chars().count() <= 16
                && !a.verb.chars().any(is_unsafe_admin_char)
                && a.value.is_none_or(f64::is_finite)
                && a.undo_value.is_none_or(f64::is_finite)
                && short(&a.reason, 64)
                && short(&a.after, 120)
                && short(&a.undo_verb, 16)
        })
}

pub fn validate_snapshot(snapshot: &AdminSoundsSnapshot) -> Result<()> {
    let classes_ok = snapshot.classes.len() <= MAX_CLASSES
        && snapshot.classes.iter().all(|c| {
            named(&c.name)
                && !c.words.is_empty()
                && c.words.chars().count() <= MAX_NAME
                && !c.words.chars().any(is_unsafe_admin_char)
                && c.engines.len() <= MAX_ENGINES
                && c.engines.iter().all(|e| named(e))
        });
    let engines_ok = snapshot.engines.len() <= MAX_ENGINES
        && snapshot.engines.iter().all(|e| {
            named(&e.name)
                && ENGINE_STATES.contains(&e.state.as_str())
                && e.note.chars().count() <= 200
                && !e.note.chars().any(is_unsafe_admin_char)
        });
    let rooms_ok = snapshot.rooms.len() <= MAX_ROOMS
        && snapshot.rooms.iter().all(|r| {
            named(&r.room)
                && r.engines.len() <= MAX_ENGINES
                && r.engines.iter().all(|e| named(e))
                && r.live.len() <= MAX_LIVE
                && r.live.iter().all(|s| named(&s.class) && score(s.score))
        });
    if snapshot.protocol_version != ADMIN_PROTOCOL_VERSION
        || snapshot.observed_at_ms.get() == 0
        || snapshot.rules.len() > MAX_RULES
        || usize::try_from(snapshot.max_rules).ok() != Some(MAX_RULES)
        || !classes_ok
        || !engines_ok
        || !rooms_ok
        || !snapshot.rules.iter().all(valid_rule)
    {
        anyhow::bail!("Admin sounds snapshot is invalid");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_protocol::{AdminSoundClass, AdminSoundRoom, AdminSoundScore};

    fn rule(id: &str) -> AdminSoundRule {
        AdminSoundRule {
            id: id.to_string(),
            class: "dog-bark".to_string(),
            room: "front-room".to_string(),
            for_seconds: 30,
            window: None,
            cooldown_minutes: 10,
            say: Some("Quiet please.".to_string()),
            notify: false,
            home_subject: None,
            home_verb: None,
            home_value: None,
            state: "active".to_string(),
            origin: "admin".to_string(),
            condition: "a dog barking in the front room for 30 seconds".to_string(),
            created_at_ms: 1_u64.into(),
            fires: 0,
            last_fired_at_ms: None,
            last_action: None,
        }
    }

    fn snapshot(rules: Vec<AdminSoundRule>, score: f32) -> AdminSoundsSnapshot {
        AdminSoundsSnapshot {
            protocol_version: ADMIN_PROTOCOL_VERSION,
            observed_at_ms: 5_u64.into(),
            enabled: true,
            engines: vec![],
            classes: vec![AdminSoundClass {
                name: "dog-bark".to_string(),
                words: "a dog barking".to_string(),
                engines: vec!["soundanalysis".to_string(), "head:our-dog".to_string()],
                custom: false,
            }],
            rooms: vec![AdminSoundRoom {
                room: "front-room".to_string(),
                heard: true,
                last_window_at_ms: Some(4_u64.into()),
                engines: vec!["soundanalysis".to_string()],
                live: vec![AdminSoundScore {
                    class: "dog-bark".to_string(),
                    score,
                    sustained_s: Some(12),
                }],
            }],
            rules,
            max_rules: 32,
            unreadable: false,
            custom_refused: 0,
        }
    }

    #[test]
    fn sound_card_bounds_hold_the_gateway_to_its_shape() {
        assert!(validate_snapshot(&snapshot(vec![rule("rule-1")], 0.8)).is_ok());
        // A hex id, an out-of-range score, an unknown state, too many rules.
        assert!(validate_snapshot(&snapshot(vec![rule("rule-deadbeef")], 0.8)).is_err());
        assert!(validate_snapshot(&snapshot(vec![rule("rule-1")], 1.5)).is_err());
        let mut odd = rule("rule-1");
        odd.state = "running".to_string();
        assert!(validate_snapshot(&snapshot(vec![odd], 0.8)).is_err());
        let many = (1..=33).map(|n| rule(&format!("rule-{n}"))).collect();
        assert!(validate_snapshot(&snapshot(many, 0.8)).is_err());
        let mut long = rule("rule-1");
        long.say = Some("x".repeat(MAX_LINE + 1));
        assert!(validate_snapshot(&snapshot(vec![long], 0.8)).is_err());
    }
}
