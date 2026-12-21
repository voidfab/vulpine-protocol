//! The Decision lab's probe. One line typed in the shadow Admin's Decision section is asked of a
//! decision model on the decision.v1 wire, once, and the answer comes back with what the decision gate would do with
//! it. The gateway answers `ProbeDecision` from its own decision entries (the gateway host's live helper); the shadow asks a
//! non-live lab copy itself and fills the same shape, so one card draws both.
//!
//! Privacy: the line is the owner's own typing and is never kept or traced; the answer carries no words, only the questions'
//! ids, the options' names and their probabilities. `home_device` is left out (its options are household ids).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{AdminDecimalU64, DecisionAnswer, DecisionAnswerValue};

/// The longest line a probe asks, in characters (a spoken first partial is far shorter).
pub const DECISION_PROBE_TEXT_MAX: usize = 240;

/// Questions a probe answer leaves out: their options are household ids.
const PRIVATE_QUESTIONS: &[&str] = &["home_device"];

/// One probe's answer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDecisionProbe {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// `live` (the gateway's own decision entries) or `lab` (a non-live copy the Admin asked itself).
    pub source: String,
    /// `decided`, `abstained` (the model was asked and gave no usable answer) or `refused` (nothing was asked: the
    /// rate bound, the shadow off, an empty line).
    pub outcome: String,
    /// Why, for `abstained` and `refused` (a closed word: `deadline`, `breaker_open`, `too_soon`, `busy`, …).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    /// The entry that answered (the gateway's cascade name, or `lab`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub entry: Option<String>,
    /// What the server says it serves at `/ready` (its `model`), read for this probe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub model: Option<String>,
    /// Its `revision` (the build's digest, when the server names one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub revision: Option<String>,
    /// The ask's wall time, request to guarded answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub elapsed_ms: Option<u32>,
    /// Every answer, in question id order.
    pub answers: Vec<AdminDecisionProbeAnswer>,
    /// What the decision gate would do with this answer in the follow-up window.
    pub gate: AdminDecisionProbeGate,
}

/// One question's answer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDecisionProbeAnswer {
    pub question: String,
    /// `noul`, `choice` or `score`.
    pub kind: String,
    /// A noul's p, or a score's value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub value: Option<f64>,
    /// A choice's pick.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub choice: Option<String>,
    /// A choice's or a score's options with their probabilities, most likely first.
    pub options: Vec<AdminDecisionProbeOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDecisionProbeOption {
    pub option: String,
    pub p: f64,
}

/// The gate's word on the probe: `drop` (p under the threshold), `pass`, or `abstain` with the reason
/// today's path would take (`identity`: the answering build is not the lock's; `no_lock`; `off`; …).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDecisionProbeGate {
    pub verdict: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    /// The answer's `is_command`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub p: Option<f64>,
    /// The lock's threshold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub threshold: Option<f64>,
    /// The lock's identity (the build the threshold was carded on).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub identity: Option<String>,
}

impl AdminDecisionProbeAnswer {
    /// Every answer of `answer` but the private ones, in question id order, options most likely first.
    pub fn all_of(answer: &DecisionAnswer) -> Vec<AdminDecisionProbeAnswer> {
        answer
            .answers
            .iter()
            .filter(|(question, _)| !PRIVATE_QUESTIONS.contains(&question.as_str()))
            .map(|(question, value)| Self::of(question, value))
            .collect()
    }

    fn of(question: &str, value: &DecisionAnswerValue) -> AdminDecisionProbeAnswer {
        let ranked = |probabilities: &std::collections::BTreeMap<String, f64>| {
            let mut options: Vec<AdminDecisionProbeOption> = probabilities
                .iter()
                .map(|(option, p)| AdminDecisionProbeOption {
                    option: option.clone(),
                    p: *p,
                })
                .collect();
            options.sort_by(|a, b| b.p.total_cmp(&a.p).then_with(|| a.option.cmp(&b.option)));
            options
        };
        match value {
            DecisionAnswerValue::Noul { noul } => AdminDecisionProbeAnswer {
                question: question.to_string(),
                kind: "noul".into(),
                value: Some(*noul),
                choice: None,
                options: Vec::new(),
            },
            DecisionAnswerValue::Choice {
                choice,
                probabilities,
                ..
            } => AdminDecisionProbeAnswer {
                question: question.to_string(),
                kind: "choice".into(),
                value: None,
                choice: Some(choice.clone()),
                options: ranked(probabilities),
            },
            DecisionAnswerValue::Score {
                score,
                legend,
                probabilities,
                ..
            } => AdminDecisionProbeAnswer {
                question: question.to_string(),
                kind: "score".into(),
                value: Some(*score),
                choice: None,
                options: ranked(probabilities)
                    .into_iter()
                    .map(|o| AdminDecisionProbeOption {
                        option: legend.get(&o.option).cloned().unwrap_or(o.option),
                        p: o.p,
                    })
                    .collect(),
            },
        }
    }
}

impl AdminDecisionProbeGate {
    /// The gate's rule (decision 1, `decision_gate::judge` without the switch and the auto-off, which only the
    /// gateway knows): abstain on another served identity, drop under the threshold, else pass.
    pub fn judge(
        is_command: Option<f64>,
        served: Option<&str>,
        lock_identity: &str,
        threshold: f64,
    ) -> AdminDecisionProbeGate {
        let is_command = is_command.filter(|p| p.is_finite() && (0.0..=1.0).contains(p));
        let valid_threshold = threshold.is_finite() && (0.0..=1.0).contains(&threshold);
        let abstain = |reason: &str| AdminDecisionProbeGate {
            verdict: "abstain".into(),
            reason: Some(reason.into()),
            p: is_command,
            threshold: valid_threshold.then_some(threshold),
            identity: Some(lock_identity.to_string()),
        };
        if !valid_threshold {
            return abstain("invalid_threshold");
        }
        let Some(p) = is_command else {
            return abstain("no_is_command");
        };
        if served != Some(lock_identity) {
            return abstain("identity");
        }
        AdminDecisionProbeGate {
            verdict: if p < threshold { "drop" } else { "pass" }.into(),
            reason: None,
            p: Some(p),
            threshold: Some(threshold),
            identity: Some(lock_identity.to_string()),
        }
    }
}

/// The most answers and options one probe carries, and the longest word or name in it (a pack question id, an
/// option, a model name; never a sentence).
pub const DECISION_PROBE_ANSWERS_MAX: usize = 16;
pub const DECISION_PROBE_OPTIONS_MAX: usize = 64;
pub const DECISION_PROBE_WORD_MAX: usize = 128;

/// The probe's bounds: the protocol, a time, the closed words, every probability in [0, 1], and short names only.
/// `Err` names the first field out of bounds.
pub fn validate_decision_probe(probe: &AdminDecisionProbe) -> Result<(), &'static str> {
    let word = |w: &str| {
        !w.is_empty()
            && w.chars().count() <= DECISION_PROBE_WORD_MAX
            && !w
                .chars()
                .any(|c| c.is_control() || crate::panel_card::is_bidi_control(c))
    };
    let unit = |p: f64| p.is_finite() && (0.0..=1.0).contains(&p);
    if probe.protocol_version != crate::ADMIN_PROTOCOL_VERSION || probe.observed_at_ms.get() == 0 {
        return Err("header");
    }
    if !matches!(probe.source.as_str(), "live" | "lab") {
        return Err("source");
    }
    if !matches!(probe.outcome.as_str(), "decided" | "abstained" | "refused") {
        return Err("outcome");
    }
    let names = [&probe.reason, &probe.entry, &probe.model, &probe.revision];
    if names.iter().any(|n| n.as_deref().is_some_and(|n| !word(n))) {
        return Err("names");
    }
    if probe.answers.len() > DECISION_PROBE_ANSWERS_MAX {
        return Err("answers");
    }
    for answer in &probe.answers {
        let kind_ok = matches!(answer.kind.as_str(), "noul" | "choice" | "score");
        let value_ok = match answer.kind.as_str() {
            "noul" => answer.value.is_some_and(unit),
            _ => answer.value.is_none_or(f64::is_finite),
        };
        if !kind_ok || !value_ok || !word(&answer.question) {
            return Err("answers.question");
        }
        if answer.choice.as_deref().is_some_and(|c| !word(c))
            || answer.options.len() > DECISION_PROBE_OPTIONS_MAX
            || answer
                .options
                .iter()
                .any(|o| !word(&o.option) || !unit(o.p))
        {
            return Err("answers.options");
        }
    }
    let gate = &probe.gate;
    if !matches!(gate.verdict.as_str(), "drop" | "pass" | "abstain")
        || gate.reason.as_deref().is_some_and(|r| !word(r))
        || gate.identity.as_deref().is_some_and(|i| !word(i))
        || gate.p.is_some_and(|p| !unit(p))
        || gate.threshold.is_some_and(|t| !unit(t))
    {
        return Err("gate");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn answer() -> DecisionAnswer {
        let mut answers = BTreeMap::new();
        answers.insert(
            "is_command".to_string(),
            DecisionAnswerValue::Noul { noul: 0.08 },
        );
        answers.insert(
            "intent".to_string(),
            DecisionAnswerValue::Choice {
                choice: "brain_turn".into(),
                probabilities: BTreeMap::from([
                    ("timer".to_string(), 0.1),
                    ("brain_turn".to_string(), 0.7),
                    ("cancel".to_string(), 0.2),
                ]),
                confidence: None,
            },
        );
        answers.insert(
            "home_device".to_string(),
            DecisionAnswerValue::Choice {
                choice: "light.kitchen".into(),
                probabilities: BTreeMap::from([("light.kitchen".to_string(), 1.0)]),
                confidence: None,
            },
        );
        DecisionAnswer {
            model: "local".into(),
            answers,
            usage: None,
        }
    }

    #[test]
    fn answers_keep_every_question_but_the_household_one_and_rank_the_options() {
        let all = AdminDecisionProbeAnswer::all_of(&answer());
        let questions: Vec<&str> = all.iter().map(|a| a.question.as_str()).collect();
        assert_eq!(questions, ["intent", "is_command"]);
        let options: Vec<&str> = all[0].options.iter().map(|o| o.option.as_str()).collect();
        assert_eq!(options, ["brain_turn", "cancel", "timer"]);
        assert_eq!(all[0].choice.as_deref(), Some("brain_turn"));
        assert_eq!(all[1].value, Some(0.08));
        assert!(all[1].options.is_empty());
    }

    #[test]
    fn the_gate_drops_under_the_threshold_passes_over_it_and_abstains_on_another_build() {
        let lock = "r13b-ane-l";
        let drop = AdminDecisionProbeGate::judge(Some(0.05), Some(lock), lock, 0.1191);
        assert_eq!((drop.verdict.as_str(), drop.reason), ("drop", None));
        let pass = AdminDecisionProbeGate::judge(Some(0.1191), Some(lock), lock, 0.1191);
        assert_eq!(
            pass.verdict, "pass",
            "at the threshold it passes (drop when p < t)"
        );
        let other = AdminDecisionProbeGate::judge(Some(0.05), Some("r19c-s2-ane-m"), lock, 0.1191);
        assert_eq!(
            (other.verdict.as_str(), other.reason.as_deref()),
            ("abstain", Some("identity"))
        );
        let none = AdminDecisionProbeGate::judge(None, Some(lock), lock, 0.1191);
        assert_eq!(none.reason.as_deref(), Some("no_is_command"));
        let nan = AdminDecisionProbeGate::judge(Some(f64::NAN), Some(lock), lock, 0.1191);
        assert_eq!(nan.reason.as_deref(), Some("no_is_command"));
    }
    #[test]
    fn the_bounds_take_a_whole_probe_and_refuse_an_open_word_or_a_wild_probability() {
        let lock = "r13b-ane-l";
        let mut probe = AdminDecisionProbe {
            protocol_version: crate::ADMIN_PROTOCOL_VERSION,
            observed_at_ms: 1_u64.into(),
            source: "lab".into(),
            outcome: "decided".into(),
            reason: None,
            entry: Some("lab".into()),
            model: Some(lock.into()),
            revision: None,
            elapsed_ms: Some(240),
            answers: AdminDecisionProbeAnswer::all_of(&answer()),
            gate: AdminDecisionProbeGate::judge(Some(0.08), Some(lock), lock, 0.1191),
        };
        assert_eq!(validate_decision_probe(&probe), Ok(()));
        probe.source = "hub1".into();
        assert_eq!(validate_decision_probe(&probe), Err("source"));
        probe.source = "live".into();
        probe.answers[0].options[0].p = 1.5;
        assert_eq!(validate_decision_probe(&probe), Err("answers.options"));
        probe.answers[0].options[0].p = 0.7;
        probe.gate.verdict = "maybe".into();
        assert_eq!(validate_decision_probe(&probe), Err("gate"));
        probe.gate.verdict = "drop".into();
        probe.model = Some("x".repeat(DECISION_PROBE_WORD_MAX + 1));
        assert_eq!(validate_decision_probe(&probe), Err("names"));
    }
}
