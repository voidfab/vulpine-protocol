//! (split of lib.rs): the decision.v1 wire, moved out of `lib.rs` unchanged.
#![allow(
    unexpected_cfgs,
    reason = "cargo kani enables cfg(kani) for formal proof harnesses"
)]

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

// ---------------------------------------------------------------- decision.v1

/// The System One decision wire, `docs/contracts/decision.v1.md`.
/// One request carries the `state` the questions are about (a string or an
/// object — vulpine's verb pack sends the utterance plus the open gates) and a
/// map of typed questions; the answer names the model and one typed value
/// per question. The shapes are the typesafe-ai contract fixtures, copied to
/// `benchmarks/fixtures/decision.v1/golden/`, which `cargo test -p
/// vulpine-protocol decision` round-trips.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct DecisionRequest {
    pub model: String,
    /// A string, or an object of named fields the instructions may cite.
    #[ts(type = "unknown")]
    pub state: Value,
    pub questions: std::collections::BTreeMap<String, DecisionQuestion>,
}

/// `noul` (a 0..1 read of one proposition), `choice` (one of the criteria
/// keys), `score` (a position on an ordered legend).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum DecisionQuestionType {
    Noul,
    Choice,
    Score,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct DecisionQuestion {
    #[serde(rename = "type")]
    pub kind: DecisionQuestionType,
    /// A sentence, or an object (`{question, focus}` in vulpine's pack); optional
    /// — the fixture `systemone-optional-instructions` has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(type = "unknown", optional)]
    pub instructions: Option<Value>,
    /// `choice`: a map of option → description (a description may be null);
    /// `score`: the ordered legend as an array of strings; `noul`: absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(type = "unknown", optional)]
    pub criteria: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct DecisionAnswer {
    pub model: String,
    pub answers: std::collections::BTreeMap<String, DecisionAnswerValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub usage: Option<DecisionUsage>,
}

/// One answer, tagged by the question's type. `confidence` is the reply's
/// own top probability where the server sends one; vulpine's acceptance reads
/// the MARGIN (top − second) from `probabilities` instead — see the contract.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum DecisionAnswerValue {
    Noul {
        noul: f64,
    },
    Choice {
        choice: String,
        probabilities: std::collections::BTreeMap<String, f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        confidence: Option<f64>,
    },
    Score {
        score: f64,
        legend: std::collections::BTreeMap<String, String>,
        probabilities: std::collections::BTreeMap<String, f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        confidence: Option<f64>,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct DecisionUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// The server's own time for the request, in milliseconds, where it says.
    /// Optional and additive: a reply without it stays valid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub server_ms: Option<u64>,
    /// How long the request waited in the server's admission queue (jevmlx).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub queue_wait_ms: Option<u64>,
}

impl DecisionAnswer {
    /// Every question asked has an answer and every answer was
    /// asked for. `Err((question id, reason))` names the first gap in id order.
    pub fn check_complete_reply(
        &self,
        request: &DecisionRequest,
    ) -> Result<(), (String, &'static str)> {
        if let Some(id) = request
            .questions
            .keys()
            .find(|id| !self.answers.contains_key(*id))
        {
            return Err((id.clone(), "question_unanswered"));
        }
        if let Some(id) = self
            .answers
            .keys()
            .find(|id| !request.questions.contains_key(*id))
        {
            return Err((id.clone(), "answer_for_unasked_question"));
        }
        Ok(())
    }

    /// The whole reply guard: complete, each answer typed as its question,
    /// then the per-type check (`check_choice`, `check_noul`; a score has
    /// only its type checked). A refused question is an ABSTAIN for it.
    pub fn check_reply(
        &self,
        request: &DecisionRequest,
        tolerance: f64,
    ) -> Result<(), (String, &'static str)> {
        self.check_complete_reply(request)?;
        for (id, question) in &request.questions {
            let answer = &self.answers[id];
            answer
                .check_answer_type(question)
                .and_then(|()| match question.kind {
                    DecisionQuestionType::Choice => answer.check_choice(question, tolerance),
                    DecisionQuestionType::Noul => answer.check_noul(),
                    DecisionQuestionType::Score => Ok(()),
                })
                .map_err(|reason| (id.clone(), reason))?;
        }
        Ok(())
    }
}

/// The probability-sum tolerance of a `choice` answer with
/// `n_probabilities` entries. Each probability is rounded to two decimals on
/// its own, so an honest reply can be off by up to `n * 0.005`; the caller's
/// `floor` (decision.v1: 0.02) still holds for small replies.
pub fn choice_sum_tolerance(floor: f64, n_probabilities: usize) -> f64 {
    floor.max(n_probabilities as f64 * 0.005 + 1e-9)
}

impl DecisionAnswerValue {
    /// The question type this answer claims to answer.
    pub fn kind(&self) -> DecisionQuestionType {
        match self {
            DecisionAnswerValue::Noul { .. } => DecisionQuestionType::Noul,
            DecisionAnswerValue::Choice { .. } => DecisionQuestionType::Choice,
            DecisionAnswerValue::Score { .. } => DecisionQuestionType::Score,
        }
    }

    /// The answer echoes its question's type.
    pub fn check_answer_type(&self, question: &DecisionQuestion) -> Result<(), &'static str> {
        if self.kind() == question.kind {
            Ok(())
        } else {
            Err("answer_type_mismatch")
        }
    }

    /// A noul is a probability — in [0, 1], never NaN.
    pub fn check_noul(&self) -> Result<(), &'static str> {
        let DecisionAnswerValue::Noul { noul } = self else {
            return Err("answer_is_not_a_noul");
        };
        if (0.0..=1.0).contains(noul) {
            Ok(())
        } else {
            Err("noul_out_of_range")
        }
    }

    /// The reply-membership guard for a `choice` answer against the question
    /// it answers: the choice is one of the criteria, every probability key
    /// is too, each lies in [0, 1], they sum to 1 ± the scaled tolerance
    /// (see `choice_sum_tolerance`, with `tolerance` as its floor), and the
    /// argmax is the choice. `Ok(())`, or the reason the reply is refused.
    pub fn check_choice(
        &self,
        question: &DecisionQuestion,
        tolerance: f64,
    ) -> Result<(), &'static str> {
        let DecisionAnswerValue::Choice {
            choice,
            probabilities,
            ..
        } = self
        else {
            return Err("answer_is_not_a_choice");
        };
        let Some(options) = question.criteria.as_ref().and_then(Value::as_object) else {
            return Err("question_has_no_criteria");
        };
        if !options.contains_key(choice) {
            return Err("choice_not_in_criteria");
        }
        if probabilities.is_empty() {
            return Ok(());
        }
        let mut total = 0.0;
        let mut best: Option<(&String, f64)> = None;
        for (key, p) in probabilities {
            if !options.contains_key(key) {
                return Err("probability_key_not_in_criteria");
            }
            if !(0.0..=1.0).contains(p) || p.is_nan() {
                return Err("probability_out_of_range");
            }
            total += p;
            if best.is_none_or(|(_, top)| *p > top) {
                best = Some((key, *p));
            }
        }
        if !tolerance.is_finite() || tolerance < 0.0 {
            return Err("probabilities_do_not_sum");
        }
        if (total - 1.0).abs() > choice_sum_tolerance(tolerance, probabilities.len()) {
            return Err("probabilities_do_not_sum");
        }
        match best {
            Some((_, top)) if probabilities.get(choice).copied() == Some(top) => Ok(()),
            _ => Err("argmax_is_not_choice"),
        }
    }

    /// Vulpine's ONE confidence: the margin between the best and the second
    /// probability of a `choice` (a lone option's margin is its probability).
    pub fn margin(&self) -> Option<f64> {
        let DecisionAnswerValue::Choice { probabilities, .. } = self else {
            return None;
        };
        if probabilities.values().any(|p| !p.is_finite()) {
            return None;
        }
        let mut ranked: Vec<f64> = probabilities.values().copied().collect();
        ranked.sort_by(|a, b| b.total_cmp(a));
        match ranked.as_slice() {
            [] => None,
            [top] => Some(*top),
            [top, second, ..] => Some(top - second),
        }
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::*;
    use std::collections::BTreeMap;

    /// Proves `DecisionAnswer::check_reply` over two questions
    /// (one `choice`, one `noul`) enforces complete-reply membership AND
    /// per-type dispatch (`check_choice`, `check_noul`) together.
    #[kani::proof]
    #[kani::unwind(4)]
    fn check_reply_two_questions_choice_and_noul() {
        let mut criteria = serde_json::Map::new();
        criteria.insert("a".to_string(), Value::Null);
        criteria.insert("b".to_string(), Value::Null);

        let mut questions = BTreeMap::new();
        questions.insert(
            "verb".to_string(),
            DecisionQuestion {
                kind: DecisionQuestionType::Choice,
                instructions: None,
                criteria: Some(Value::Object(criteria)),
            },
        );
        questions.insert(
            "is_command".to_string(),
            DecisionQuestion {
                kind: DecisionQuestionType::Noul,
                instructions: None,
                criteria: None,
            },
        );
        let request = DecisionRequest {
            model: "m".to_string(),
            state: Value::Null,
            questions,
        };

        let has_verb: bool = kani::any();
        let has_cmd: bool = kani::any();
        let has_extra: bool = kani::any();
        let verb_is_choice: bool = kani::any();
        let cmd_is_noul: bool = kani::any();
        let choice_idx: u8 = kani::any();
        let noul: f64 = kani::any();
        let p_a: f64 = kani::any();
        let p_b: f64 = kani::any();
        let include_probs: bool = kani::any();

        let choice_key = match choice_idx % 3 {
            0 => "a",
            1 => "b",
            _ => "c",
        };
        let mut probs = BTreeMap::new();
        if include_probs {
            probs.insert("a".to_string(), p_a);
            probs.insert("b".to_string(), p_b);
        }

        let mut answers = BTreeMap::new();
        if has_verb {
            let val = if verb_is_choice {
                DecisionAnswerValue::Choice {
                    choice: choice_key.to_string(),
                    probabilities: probs,
                    confidence: None,
                }
            } else {
                DecisionAnswerValue::Noul { noul }
            };
            answers.insert("verb".to_string(), val);
        }
        if has_cmd {
            let val = if cmd_is_noul {
                DecisionAnswerValue::Noul { noul }
            } else {
                DecisionAnswerValue::Choice {
                    choice: "a".to_string(),
                    probabilities: BTreeMap::new(),
                    confidence: None,
                }
            };
            answers.insert("is_command".to_string(), val);
        }
        if has_extra {
            answers.insert("extra".to_string(), DecisionAnswerValue::Noul { noul: 0.5 });
        }

        let reply = DecisionAnswer {
            model: "m".to_string(),
            answers,
            usage: None,
        };
        let res = reply.check_reply(&request, 0.02);
        if res.is_ok() {
            assert!(has_verb && has_cmd && !has_extra);
            assert!(verb_is_choice && cmd_is_noul);
            assert!(choice_idx % 3 != 2);
            assert!((0.0..=1.0).contains(&noul));
        }
    }
}
