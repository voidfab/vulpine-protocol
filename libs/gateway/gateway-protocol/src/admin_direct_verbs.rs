//! The
//! gateway's closed verbs as a list. A direct verb is a sentence the gateway runs itself with no brain turn ("sitrep",
//! "say that again", "I wasn't talking to you"). Each row is one verb from the gateway's catalog
//! (the gateway, bound to the grammar by its tests): what it does, phrases that run it,
//! whether it is on now, and how often it ran (the usage ledger's 30 days). The Admin's Tools section shows the rows;
//! Vigil gets the same rows once at bind (`ServerEvent::DirectVerbs`, the `direct_verbs` hello feature).
//!
//! Wire names never contain "token": the Admin socket's sanitizer rewrites any key or value that does.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// The most verbs one answer carries.
pub const DIRECT_VERBS_MAX: usize = 64;
/// The most phrases one verb shows.
pub const DIRECT_VERB_PHRASES_MAX: usize = 12;
/// A phrase's bound (characters).
pub const DIRECT_VERB_PHRASE_MAX: usize = 64;
/// The `what` and `when` bound (characters).
pub const DIRECT_VERB_TEXT_MAX: usize = 160;
/// `enabled`'s closed words: on now, switched off, or on only while its condition holds (`when`).
pub const DIRECT_VERB_ENABLED: [&str; 3] = ["on", "off", "when"];

/// One closed gateway verb.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDirectVerb {
    /// The verb's id as the turn machine routes it (`sitrep`, `say_again`, `false_fire`).
    pub id: String,
    /// What it does, in a few plain words.
    pub what: String,
    /// Phrases that run it (each one routes to this verb; the catalog's tests check that).
    pub phrases: Vec<String>,
    /// `on`, `off` (a switch turned it off) or `when` (it listens only while `when` holds).
    pub enabled: String,
    /// When it listens: `always`, or the condition (`while a reading is open`).
    pub when: String,
    /// Times it ran in the last 30 days (the usage ledger; 0 when the ledger is off).
    pub uses_30d: u32,
    /// The last time it ran (Unix ms); absent when it has not run in the ledger's days.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_used_ms: Option<AdminDecimalU64>,
}

/// The Direct verbs card.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDirectVerbs {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// The usage ledger's state: `on`, `off` (`[usage] enabled = false`) or `unavailable`.
    pub usage: String,
    /// In the order the turn machine tries them.
    pub verbs: Vec<AdminDirectVerb>,
}

/// One phrase, `what` or `when`: plain words and plain punctuation (never `?`, `/`, `<`, `#`, a control character),
/// within `max` characters.
pub fn direct_verb_text_ok(text: &str, max: usize) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= max
        && text.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(
                    c,
                    ' ' | ',' | '.' | ';' | ':' | '(' | ')' | '\'' | '-' | '_'
                )
        })
}

/// One row within its bounds.
pub fn direct_verb_ok(verb: &AdminDirectVerb) -> bool {
    !verb.id.is_empty()
        && verb.id.len() <= 32
        && verb
            .id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && direct_verb_text_ok(&verb.what, DIRECT_VERB_TEXT_MAX)
        && direct_verb_text_ok(&verb.when, DIRECT_VERB_TEXT_MAX)
        && !verb.phrases.is_empty()
        && verb.phrases.len() <= DIRECT_VERB_PHRASES_MAX
        && verb
            .phrases
            .iter()
            .all(|phrase| direct_verb_text_ok(phrase, DIRECT_VERB_PHRASE_MAX))
        && DIRECT_VERB_ENABLED.contains(&verb.enabled.as_str())
        && verb.last_used_ms.is_none_or(|ms| ms.get() > 0)
}

/// The card's bounds: at most [`DIRECT_VERBS_MAX`] rows, each [`direct_verb_ok`], ids unique.
pub fn validate_direct_verbs(verbs: &[AdminDirectVerb]) -> Result<(), String> {
    if verbs.len() > DIRECT_VERBS_MAX {
        return Err("verbs".to_string());
    }
    for (index, verb) in verbs.iter().enumerate() {
        if !direct_verb_ok(verb) {
            return Err(format!("verbs.{index}"));
        }
        if verbs[..index].iter().any(|other| other.id == verb.id) {
            return Err(format!("verbs.{index}.id"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verb(id: &str) -> AdminDirectVerb {
        AdminDirectVerb {
            id: id.to_string(),
            what: "Reads the station's status.".to_string(),
            phrases: vec!["sitrep".to_string()],
            enabled: "on".to_string(),
            when: "always".to_string(),
            uses_30d: 3,
            last_used_ms: Some(1_761_500_000_000_u64.into()),
        }
    }

    #[test]
    fn a_row_is_checked_word_by_word() {
        assert!(validate_direct_verbs(&[verb("sitrep"), verb("say_again")]).is_ok());
        assert_eq!(
            validate_direct_verbs(&[verb("sitrep"), verb("sitrep")]),
            Err("verbs.1.id".to_string())
        );
        let mut bad = verb("sitrep");
        bad.phrases = vec!["what is it?".to_string()];
        assert!(!direct_verb_ok(&bad));
        let mut bad = verb("sitrep");
        bad.enabled = "maybe".to_string();
        assert!(!direct_verb_ok(&bad));
        let mut bad = verb("Sitrep");
        bad.id = "Sitrep".to_string();
        assert!(!direct_verb_ok(&bad));
        let mut bad = verb("sitrep");
        bad.phrases.clear();
        assert!(!direct_verb_ok(&bad));
    }

    #[test]
    fn no_wire_name_says_token() {
        let wire = serde_json::to_string(&AdminDirectVerbs {
            protocol_version: 6,
            observed_at_ms: 1_u64.into(),
            usage: "on".to_string(),
            verbs: vec![verb("sitrep")],
        })
        .unwrap();
        assert!(!wire.to_ascii_lowercase().contains("token"), "{wire}");
    }
}
