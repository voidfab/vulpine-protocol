//! (split of lib.rs): proactive-card.v1, moved out of `lib.rs` unchanged.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::*;

// ---------------------------------------------------------------------------
// proactive-card.v1. A closed grammar for anything vulpine says
// unprompted: the announcement governor decides WHETHER and WHEN
// to speak; a card says WHAT and what the operator may answer. Every action
// names a verb the gateway ALREADY implements (`GatewayReport` shapes plus
// the two card-local verbs) — a reference, never a payload — so a spoken
// "shall I?" can never dispatch something the brain invented. Contract and
// golden instances: `docs/contracts/proactive-card.v1.md`,
// `benchmarks/fixtures/proactive-card.v1/`.
// ---------------------------------------------------------------------------

/// What kind of unsolicited thing a card is. Mirrors the governor's tiers
/// loosely: a suggestion asks, an alert tells, a digest sums up.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProactiveCardKind {
    Suggestion,
    Alert,
    Digest,
}

/// The closed verb set a card action may name. Unknown verbs fail to
/// deserialise on purpose. `arg` semantics per verb are in `requires_arg`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProactiveCardVerb {
    /// Card-local: drop the card, record `ignored`.
    Dismiss,
    /// Card-local: re-offer after `arg` milliseconds (u64).
    Snooze,
    Sitrep,
    StartOver,
    MicRecalibrate,
    /// `arg` = a `ReadingAction` name (`next`, `pause`, …).
    ReadingControl,
    HomeUndo,
    /// `arg` = `"on <subject>"` or `"off <subject>"`.
    HomeVerb,
    /// `arg` = the approval card ledger `seq` (u64).
    ApprovalCard,
    /// `arg` = the report ledger `seq` (u64).
    HerdrAgentReport,
    /// `arg` = the prompt-attention item `seq` (u64).
    HerdrPromptRelay,
}

impl ProactiveCardVerb {
    pub fn requires_arg(self) -> bool {
        matches!(
            self,
            ProactiveCardVerb::Snooze
                | ProactiveCardVerb::ReadingControl
                | ProactiveCardVerb::HomeVerb
                | ProactiveCardVerb::ApprovalCard
                | ProactiveCardVerb::HerdrAgentReport
                | ProactiveCardVerb::HerdrPromptRelay
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct ProactiveCardAction {
    pub verb: ProactiveCardVerb,
    /// What the surface shows / the voice offers for this action (≤ 40 chars).
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub arg: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct ProactiveCard {
    /// Contract version; only `1` is defined.
    pub schema: u32,
    pub id: String,
    /// Which draw of the card this is. The gateway bumps it each time it offers the card again (a
    /// snooze's re-offer; a producer's update under the same id), and every action reply echoes the revision it
    /// answered, so a reply to an older draw is refused ([`ProactiveCard::accept`]). Absent reads 0: every v1 card
    /// still parses.
    #[serde(default)]
    pub revision: u32,
    pub kind: ProactiveCardKind,
    /// The governor source that produced it (`background_work`,
    /// `herdr_lifecycle`, `approval_card`, `camera_event`, `alarm`).
    pub source: String,
    pub title: String,
    /// Exactly what the voice says. No shas, UUIDs, paths or citation tokens
    /// (the no-hex doctrine is enforced by `validate`).
    pub spoken_form: String,
    /// Markdown for a text surface; may be empty.
    pub body_md: String,
    /// 1–4 actions, each an existing gateway verb.
    pub actions: Vec<ProactiveCardAction>,
    pub created_at_ms: u64,
    pub ttl_ms: u64,
}

impl ProactiveCard {
    pub const SCHEMA: u32 = 1;
    pub const MAX_TITLE_CHARS: usize = 80;
    pub const MAX_SPOKEN_CHARS: usize = 280;
    pub const MAX_BODY_CHARS: usize = 4000;
    pub const MAX_LABEL_CHARS: usize = 40;
    pub const MAX_SOURCE_BYTES: usize = 32;
    pub const MAX_ARG_BYTES: usize = 128;
    pub const MAX_ACTIONS: usize = 4;

    /// The contract's invariants, as one reason string each. Surfaces that
    /// receive a card validate before showing or speaking it.
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != Self::SCHEMA {
            return Err(format!("schema {} is not {}", self.schema, Self::SCHEMA));
        }
        if self.id.trim().is_empty() || self.id.chars().count() > 64 {
            return Err("id must be 1..=64 chars".to_string());
        }
        if self.source.is_empty()
            || self.source.len() > Self::MAX_SOURCE_BYTES
            || !self
                .source
                .chars()
                .all(|c| c.is_ascii_lowercase() || c == '_')
        {
            return Err(format!(
                "source must be a snake_case governor source (1..={} bytes)",
                Self::MAX_SOURCE_BYTES
            ));
        }
        if self.title.trim().is_empty() || self.title.chars().count() > Self::MAX_TITLE_CHARS {
            return Err(format!("title must be 1..={} chars", Self::MAX_TITLE_CHARS));
        }
        let spoken = self.spoken_form.trim();
        if spoken.is_empty() || spoken.chars().count() > Self::MAX_SPOKEN_CHARS {
            return Err(format!(
                "spoken_form must be 1..={} chars",
                Self::MAX_SPOKEN_CHARS
            ));
        }
        if let Some(token) = spoken_hex_token(spoken) {
            return Err(format!("spoken_form carries an unspeakable token: {token}"));
        }
        if self.body_md.chars().count() > Self::MAX_BODY_CHARS {
            return Err(format!("body_md exceeds {} chars", Self::MAX_BODY_CHARS));
        }
        if self.actions.is_empty() || self.actions.len() > Self::MAX_ACTIONS {
            return Err(format!("actions must be 1..={}", Self::MAX_ACTIONS));
        }
        for action in &self.actions {
            if action.label.trim().is_empty()
                || action.label.chars().count() > Self::MAX_LABEL_CHARS
            {
                return Err(format!("label must be 1..={} chars", Self::MAX_LABEL_CHARS));
            }
            if let Some(raw_arg) = action.arg.as_deref() {
                if raw_arg.len() > Self::MAX_ARG_BYTES {
                    return Err(format!("arg exceeds {} bytes", Self::MAX_ARG_BYTES));
                }
            }
            let arg = action
                .arg
                .as_deref()
                .map(str::trim)
                .filter(|a| !a.is_empty());
            if action.verb.requires_arg() && arg.is_none() {
                return Err(format!("{:?} requires an arg", action.verb));
            }
            match (action.verb, arg) {
                (
                    ProactiveCardVerb::Snooze
                    | ProactiveCardVerb::ApprovalCard
                    | ProactiveCardVerb::HerdrAgentReport
                    | ProactiveCardVerb::HerdrPromptRelay,
                    Some(a),
                ) if a.parse::<u64>().is_err() => {
                    return Err(format!("{:?} arg must be a u64, got {a:?}", action.verb));
                }
                (ProactiveCardVerb::ReadingControl, Some(a)) => {
                    if serde_json::from_value::<ReadingAction>(Value::String(a.to_string()))
                        .is_err()
                    {
                        return Err(format!("reading_control arg {a:?} is not a ReadingAction"));
                    }
                }
                (ProactiveCardVerb::HomeVerb, Some(a)) => {
                    let ok = a
                        .split_once(' ')
                        .map(|(verb, subject)| {
                            matches!(verb, "on" | "off") && !subject.trim().is_empty()
                        })
                        .unwrap_or(false);
                    if !ok {
                        return Err(format!(
                            "home_verb arg must be \"on|off <subject>\", got {a:?}"
                        ));
                    }
                }
                _ => {}
            }
        }
        if self.ttl_ms < 1_000 {
            return Err("ttl_ms must be at least 1000".to_string());
        }
        Ok(())
    }
}

/// What a surface (or the voice path) sends back when someone answers a card: the card, the revision it
/// drew, and the action chosen (a reference to one of the card's own actions, never a new one).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct ProactiveCardReply {
    pub card_id: String,
    /// The revision the answering surface drew.
    pub revision: u32,
    pub verb: ProactiveCardVerb,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub arg: Option<String>,
}

/// Why a card refused a reply.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "refused", rename_all = "snake_case")]
#[ts(export)]
pub enum CardReplyRefusal {
    /// The reply names another card.
    OtherCard,
    /// The reply answers an older (or a newer) draw than the card now offered.
    StaleRevision { drew: u32, current: u32 },
    /// No action of this card has that verb and arg.
    NotOffered,
}

impl std::fmt::Display for CardReplyRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CardReplyRefusal::OtherCard => f.write_str("the reply names another card"),
            CardReplyRefusal::StaleRevision { drew, current } => write!(
                f,
                "the reply answers revision {drew}; the card is at revision {current}"
            ),
            CardReplyRefusal::NotOffered => f.write_str("the card offers no such action"),
        }
    }
}

impl ProactiveCard {
    /// The card offered again: the same card at the next revision (a reply to the earlier draw is now stale).
    pub fn redrawn(mut self) -> Self {
        self.revision = self.revision.saturating_add(1);
        self
    }

    /// The reply a surface that drew this card sends for one of its actions.
    pub fn reply_for(&self, action: &ProactiveCardAction) -> ProactiveCardReply {
        ProactiveCardReply {
            card_id: self.id.clone(),
            revision: self.revision,
            verb: action.verb,
            arg: action.arg.clone(),
        }
    }

    /// The card's action a reply chose, or why the reply is refused: another card, a revision other than this one
    /// (a stale draw), or an action the card does not offer. One integer compare beside the id and the action match.
    pub fn accept(
        &self,
        reply: &ProactiveCardReply,
    ) -> Result<&ProactiveCardAction, CardReplyRefusal> {
        if reply.card_id != self.id {
            return Err(CardReplyRefusal::OtherCard);
        }
        if reply.revision != self.revision {
            return Err(CardReplyRefusal::StaleRevision {
                drew: reply.revision,
                current: self.revision,
            });
        }
        self.actions
            .iter()
            .find(|a| a.verb == reply.verb && a.arg == reply.arg)
            .ok_or(CardReplyRefusal::NotOffered)
    }
}

/// The no-hex-in-speech doctrine as a predicate: a token of six or more
/// characters made only of hex digits that mixes letters and digits (a sha
/// prefix, a UUID segment), a `sha256:` marker, or a bracketed citation.
pub(crate) fn spoken_hex_token(text: &str) -> Option<String> {
    if text.contains("sha256:") {
        return Some("sha256:".to_string());
    }
    for raw in text.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                ',' | '.' | ';' | ':' | '(' | ')' | '[' | ']' | '"' | '\''
            )
    }) {
        let token = raw.trim_matches(|c: char| !c.is_alphanumeric());
        let hexish = token.chars().count() >= 6
            && token.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
            && token.chars().any(|c| c.is_ascii_digit())
            && token.chars().any(|c| c.is_ascii_alphabetic());
        if hexish {
            return Some(token.to_string());
        }
    }
    None
}

#[cfg(test)]
mod proactive_card_tests {
    use super::*;
    use std::path::PathBuf;

    fn fixtures(sub: &str) -> Vec<(String, String)> {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/proactive-card.v1")
            .join(sub);
        let mut out: Vec<(String, String)> = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().and_then(|e| e.to_str()) == Some("json"))
            .map(|path| {
                (
                    path.file_name().unwrap().to_string_lossy().into_owned(),
                    std::fs::read_to_string(&path).unwrap(),
                )
            })
            .collect();
        out.sort();
        out
    }

    #[test]
    fn every_golden_card_deserialises_round_trips_and_validates() {
        let goldens = fixtures("golden");
        assert_eq!(goldens.len(), 3, "suggestion, alert, digest");
        for (name, text) in goldens {
            let card: ProactiveCard =
                serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
            card.validate().unwrap_or_else(|e| panic!("{name}: {e}"));
            let again: ProactiveCard =
                serde_json::from_str(&serde_json::to_string(&card).unwrap()).unwrap();
            assert_eq!(again, card, "{name} round trip");
            // The golden files are the canonical wire form: no field lost.
            let raw: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(
                serde_json::to_value(&card).unwrap(),
                raw,
                "{name} field set"
            );
        }
    }

    #[test]
    fn every_invalid_card_is_refused_for_the_reason_in_its_name() {
        let invalid = fixtures("invalid");
        assert_eq!(invalid.len(), 3);
        for (name, text) in invalid {
            let parsed = serde_json::from_str::<ProactiveCard>(&text);
            match name.as_str() {
                "unknown-verb.json" => {
                    assert!(parsed.is_err(), "an unknown verb must not deserialise")
                }
                "hex-in-speech.json" => {
                    let err = parsed.unwrap().validate().unwrap_err();
                    assert!(err.contains("c8453e03"), "{err}");
                }
                "arg-missing.json" => {
                    let err = parsed.unwrap().validate().unwrap_err();
                    assert!(err.contains("requires an arg"), "{err}");
                }
                other => panic!("unexpected invalid fixture {other}"),
            }
        }
    }

    #[test]
    fn a_reply_carrying_a_stale_revision_is_refused() {
        let text = &fixtures("golden")
            .into_iter()
            .find(|(n, _)| n == "suggestion.json")
            .unwrap()
            .1;
        let card: ProactiveCard = serde_json::from_str(text).unwrap();
        let read = card.reply_for(&card.actions[0]);
        assert_eq!(
            card.accept(&read).map(|a| a.verb),
            Ok(ProactiveCardVerb::HerdrAgentReport)
        );
        let again = card.clone().redrawn();
        assert_eq!(again.revision, card.revision + 1);
        assert_eq!(
            again.accept(&read),
            Err(CardReplyRefusal::StaleRevision {
                drew: card.revision,
                current: card.revision + 1
            }),
            "the earlier draw's reply is refused"
        );
        assert!(again.accept(&again.reply_for(&again.actions[0])).is_ok());
        let mut other = read.clone();
        other.card_id = "card-other".into();
        assert_eq!(card.accept(&other), Err(CardReplyRefusal::OtherCard));
        let mut invented = read.clone();
        invented.verb = ProactiveCardVerb::StartOver;
        invented.arg = None;
        assert_eq!(card.accept(&invented), Err(CardReplyRefusal::NotOffered));
        let wire = serde_json::to_value(again.accept(&read).unwrap_err()).unwrap();
        assert_eq!(
            wire,
            serde_json::json!({ "refused": "stale_revision", "drew": card.revision, "current": card.revision + 1 })
        );
        let reply: ProactiveCardReply = serde_json::from_value(
            serde_json::json!({ "card_id": card.id, "revision": card.revision, "verb": "dismiss" }),
        )
        .unwrap();
        assert_eq!(card.accept(&reply).map(|a| a.label.as_str()), Ok("Not now"));
    }

    #[test]
    fn a_card_without_a_revision_reads_revision_zero() {
        let mut raw: Value = serde_json::from_str(&fixtures("golden")[0].1).unwrap();
        raw.as_object_mut().unwrap().remove("revision");
        let card: ProactiveCard = serde_json::from_value(raw).unwrap();
        assert_eq!(card.revision, 0);
    }

    #[test]
    fn the_hex_predicate_lets_ordinary_words_and_numbers_through() {
        assert_eq!(
            spoken_hex_token("Someone is at the back gate, 82 percent, 3 seconds ago."),
            None
        );
        assert_eq!(
            spoken_hex_token("pane one three finished; deadbeef is a word"),
            None
        );
        assert_eq!(
            spoken_hex_token("commit c8453e03 landed").as_deref(),
            Some("c8453e03")
        );
        assert_eq!(
            spoken_hex_token("id 1d6e6c21-3b85-49a0-9161-4039c3a9f337").as_deref(),
            Some("1d6e6c21-3b85-49a0-9161-4039c3a9f337")
        );
    }

    #[test]
    fn proactive_card_enforces_source_and_arg_length_caps() {
        let mut card: ProactiveCard = serde_json::from_str(&fixtures("golden")[0].1).unwrap();
        card.source = "a".repeat(32);
        assert!(card.validate().is_ok());
        card.source = "a".repeat(33);
        assert!(card.validate().is_err());

        card.source = "background_work".into();
        card.actions = vec![ProactiveCardAction {
            verb: ProactiveCardVerb::HomeVerb,
            label: "Turn on".into(),
            arg: Some(format!("on {}", "x".repeat(125))),
        }];
        assert!(card.validate().is_ok());

        card.actions[0].arg = Some(format!("on {}", "x".repeat(126)));
        assert!(card.validate().is_err());

        card.actions[0] = ProactiveCardAction {
            verb: ProactiveCardVerb::ReadingControl,
            label: "Next".into(),
            arg: Some(format!("{}next", " ".repeat(125))),
        };
        assert!(card.validate().is_err());
    }
}
