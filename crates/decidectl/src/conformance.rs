//! decision.v1 conformance of a `/v1/systemone` server, read
//! off one request and the reply to it, with no model and no socket.
//!
//! [`check_reply`] names every way a reply leaves `docs/contracts/decision.v1.md`:
//! the model it names (an alias, an echo of the request, a name the server
//! does not serve), keys the contract does not have, keys it needs, the
//! probabilities (missing, not summing to one, out of the criteria's order)
//! and the reply guard's own refusals. [`check_request`] names what a given
//! server's limits refuse or silently change in a request (its option cap,
//! required instructions, descriptions it cannot read). Each [`Divergence`]
//! carries a [`Severity`]: whether a gateway could live with it or must
//! refuse to route on the reply.
//!
//! Offline tooling: nothing on the cascade calls it. The fixtures it is held
//! to were written from three servers' source
//! (`benchmarks/fixtures/decision.v1/third-party/`).

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use vulpine_protocol::{DecisionAnswerValue, DecisionQuestion};

use crate::identity::is_model_alias as is_alias;
use crate::wire::KeyOrder;

/// decision.v1's probability-sum tolerance floor (scaled up by the
/// option count inside `check_choice`).
const SUM_TOLERANCE: f64 = 0.02;

/// The top-level keys of a decision.v1 reply.
const REPLY_KEYS: &[&str] = &["model", "answers", "usage"];

/// Whether a gateway could live with a divergence or must not route on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// The reply still reads as decision.v1 (the types ignore extra members).
    Tolerate,
    /// The reply, or the question, cannot be routed on.
    Refuse,
}

/// One way a request or reply leaves the decision.v1 wire.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Divergence {
    /// The reply has no `model` string.
    ModelMissing,
    /// The reply names an alias (`local`, `*-latest`), not the weights.
    ModelAlias {
        model: String,
    },
    /// The reply names a model the server says it does not serve.
    ModelNotServed {
        model: String,
        served: String,
    },
    /// The reply's model is the request's and nothing says what is served,
    /// so an echo cannot be told from a name.
    ModelEchoUnverified {
        model: String,
    },
    /// `model` names a bundle; `routing.model` names the checkpoint that
    /// answered.
    ModelNamesBundle {
        model: String,
        routed: String,
    },
    /// The server answered an error body, not a reply.
    ServerRefused {
        message: String,
    },
    /// The reply has no `answers` object.
    AnswersMissing,
    /// A top-level key decision.v1 does not have.
    ExtraTopLevelKey {
        key: String,
    },
    QuestionUnanswered {
        question: String,
    },
    /// The answer is `null` (a skipped question).
    AnswerNull {
        question: String,
    },
    AnswerForUnaskedQuestion {
        question: String,
    },
    /// The answer's `type` is missing or not the question's.
    AnswerTypeMismatch {
        question: String,
    },
    MissingAnswerKey {
        question: String,
        key: String,
    },
    ExtraAnswerKey {
        question: String,
        key: String,
    },
    /// A choice or score without `probabilities`: no margin, never routable.
    ProbabilitiesMissing {
        question: String,
    },
    ProbabilitiesNotNormalized {
        question: String,
        sum: f64,
    },
    /// The probabilities are not listed in the criteria's order.
    ProbabilityOrder {
        question: String,
    },
    /// The decision.v1 reply guard's refusal (`check_choice`, `check_noul`).
    Guard {
        question: String,
        reason: String,
    },
    /// More or fewer options than the server takes.
    OptionCap {
        question: String,
        options: usize,
        min: usize,
        max: Option<usize>,
    },
    /// The server refuses a question without instructions.
    InstructionsRequired {
        question: String,
    },
    /// The server refuses a description that is not a string.
    DescriptionNotString {
        question: String,
        option: String,
    },
    /// The server reads a noul's non-string descriptions as none.
    NoulDescriptionIgnored {
        question: String,
    },
}

impl Divergence {
    /// The divergence's snake-case name, as it is serialized.
    pub fn kind(&self) -> &'static str {
        match self {
            Divergence::ModelMissing => "model_missing",
            Divergence::ModelAlias { .. } => "model_alias",
            Divergence::ModelNotServed { .. } => "model_not_served",
            Divergence::ModelEchoUnverified { .. } => "model_echo_unverified",
            Divergence::ModelNamesBundle { .. } => "model_names_bundle",
            Divergence::ServerRefused { .. } => "server_refused",
            Divergence::AnswersMissing => "answers_missing",
            Divergence::ExtraTopLevelKey { .. } => "extra_top_level_key",
            Divergence::QuestionUnanswered { .. } => "question_unanswered",
            Divergence::AnswerNull { .. } => "answer_null",
            Divergence::AnswerForUnaskedQuestion { .. } => "answer_for_unasked_question",
            Divergence::AnswerTypeMismatch { .. } => "answer_type_mismatch",
            Divergence::MissingAnswerKey { .. } => "missing_answer_key",
            Divergence::ExtraAnswerKey { .. } => "extra_answer_key",
            Divergence::ProbabilitiesMissing { .. } => "probabilities_missing",
            Divergence::ProbabilitiesNotNormalized { .. } => "probabilities_not_normalized",
            Divergence::ProbabilityOrder { .. } => "probability_order",
            Divergence::Guard { .. } => "guard",
            Divergence::OptionCap { .. } => "option_cap",
            Divergence::InstructionsRequired { .. } => "instructions_required",
            Divergence::DescriptionNotString { .. } => "description_not_string",
            Divergence::NoulDescriptionIgnored { .. } => "noul_description_ignored",
        }
    }

    /// Whether a gateway could live with this divergence or must not route
    /// on the reply (or ask the question).
    pub fn severity(&self) -> Severity {
        match self {
            Divergence::ModelEchoUnverified { .. }
            | Divergence::ModelNamesBundle { .. }
            | Divergence::ExtraTopLevelKey { .. }
            | Divergence::ExtraAnswerKey { .. }
            | Divergence::ProbabilityOrder { .. }
            | Divergence::NoulDescriptionIgnored { .. } => Severity::Tolerate,
            _ => Severity::Refuse,
        }
    }
}

impl fmt::Display for Divergence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const IDENTITY: &str = "model must name the served identity";
        match self {
            Divergence::ModelMissing => write!(f, "{IDENTITY}: the reply has no model"),
            Divergence::ModelAlias { model } => {
                write!(f, "{IDENTITY}: {model:?} is an alias, not the weights")
            }
            Divergence::ModelNotServed { model, served } => {
                write!(f, "{IDENTITY}: the reply names {model:?}, the server serves {served:?}")
            }
            Divergence::ModelEchoUnverified { model } => write!(
                f,
                "the reply's model {model:?} is the request's; no served identity tells an echo from a name"
            ),
            Divergence::ModelNamesBundle { model, routed } => {
                write!(f, "model {model:?} names a bundle; checkpoint {routed:?} answered")
            }
            Divergence::ServerRefused { message } => write!(f, "the server refused: {message}"),
            Divergence::AnswersMissing => write!(f, "the reply has no answers object"),
            Divergence::ExtraTopLevelKey { key } => write!(f, "extra top-level key {key:?}"),
            Divergence::QuestionUnanswered { question } => {
                write!(f, "{question}: question_unanswered")
            }
            Divergence::AnswerNull { question } => write!(f, "{question}: the answer is null"),
            Divergence::AnswerForUnaskedQuestion { question } => {
                write!(f, "{question}: answer_for_unasked_question")
            }
            Divergence::AnswerTypeMismatch { question } => {
                write!(f, "{question}: answer_type_mismatch")
            }
            Divergence::MissingAnswerKey { question, key } => {
                write!(f, "{question}: the answer has no {key:?}")
            }
            Divergence::ExtraAnswerKey { question, key } => {
                write!(f, "{question}: extra answer key {key:?}")
            }
            Divergence::ProbabilitiesMissing { question } => {
                write!(f, "{question}: no probabilities, so no margin")
            }
            Divergence::ProbabilitiesNotNormalized { question, sum } => {
                write!(f, "{question}: probabilities sum to {sum:.4}, not 1 ± {SUM_TOLERANCE}")
            }
            Divergence::ProbabilityOrder { question } => {
                write!(f, "{question}: probabilities not in the criteria's order")
            }
            Divergence::Guard { question, reason } => write!(f, "{question}: {reason}"),
            Divergence::OptionCap {
                question,
                options,
                min,
                max,
            } => match max {
                Some(max) => write!(f, "{question}: {options} options; the server takes {min} to {max}"),
                None => write!(f, "{question}: {options} options; the server takes at least {min}"),
            },
            Divergence::InstructionsRequired { question } => {
                write!(f, "{question}: the server requires instructions")
            }
            Divergence::DescriptionNotString { question, option } => {
                write!(f, "{question}: description of {option:?} is not a string")
            }
            Divergence::NoulDescriptionIgnored { question } => {
                write!(f, "{question}: the server drops non-string noul descriptions")
            }
        }
    }
}

/// What a server's criteria descriptions may be.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DescriptionRule {
    /// Any JSON value is read (rendered as text).
    #[default]
    Any,
    /// A string or null; anything else is refused.
    Strings,
    /// A noul's `true`/`false` description is read only as a string; any
    /// other value is silently dropped.
    NoulStringsOnly,
}

/// A server's request limits, read from its source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerProfile {
    /// The fewest options (choice) or levels (score) a question may have.
    pub min_options: usize,
    /// The most; `None` when the server sets no bound.
    pub max_options: Option<usize>,
    #[serde(default)]
    pub instructions_required: bool,
    #[serde(default)]
    pub descriptions: DescriptionRule,
}

/// A JSON document and the order its keys were written in.
struct Ordered {
    value: Value,
    order: KeyOrder,
}

impl Ordered {
    fn parse(text: &str, what: &str) -> Result<Self, String> {
        let value: Value =
            serde_json::from_str(text).map_err(|e| format!("the {what} is not JSON: {e}"))?;
        let order: KeyOrder =
            serde_json::from_str(text).map_err(|e| format!("the {what} is not JSON: {e}"))?;
        Ok(Ordered { value, order })
    }
}

/// An object's keys in the order they were written (a key the order does
/// not name goes last, alphabetically).
fn keys_in_order<'a>(object: &'a Map<String, Value>, order: Option<&KeyOrder>) -> Vec<&'a str> {
    let mut keys: Vec<&str> = order
        .into_iter()
        .flat_map(KeyOrder::names)
        .filter_map(|name| object.get_key_value(name).map(|(k, _)| k.as_str()))
        .collect();
    for key in object.keys() {
        if !keys.contains(&key.as_str()) {
            keys.push(key);
        }
    }
    keys
}

fn questions_of(request: &Ordered) -> Result<(&Map<String, Value>, Option<&KeyOrder>), String> {
    let questions = request
        .value
        .get("questions")
        .and_then(Value::as_object)
        .ok_or("the request has no questions object")?;
    Ok((questions, request.order.child("questions")))
}

/// Names what `profile`'s server refuses or silently changes in `request`
/// (a decision.v1 request's JSON), question by question in written order.
///
/// # Errors
///
/// The request is not JSON or has no `questions` object.
pub fn check_request(request: &str, profile: &ServerProfile) -> Result<Vec<Divergence>, String> {
    let request = Ordered::parse(request, "request")?;
    let (questions, order) = questions_of(&request)?;
    let mut found = Vec::new();
    for id in keys_in_order(questions, order) {
        let question = &questions[id];
        let kind = question.get("type").and_then(Value::as_str).unwrap_or("");
        let criteria = question.get("criteria");
        if profile.instructions_required && question.get("instructions").is_none() {
            found.push(Divergence::InstructionsRequired {
                question: id.into(),
            });
        }
        let options = match (kind, criteria) {
            ("choice", Some(Value::Object(c))) => Some(c.len()),
            ("score", Some(Value::Array(c))) => Some(c.len()),
            _ => None,
        };
        if let Some(options) = options {
            let over = profile.max_options.is_some_and(|max| options > max);
            if options < profile.min_options || over {
                found.push(Divergence::OptionCap {
                    question: id.into(),
                    options,
                    min: profile.min_options,
                    max: profile.max_options,
                });
            }
        }
        let Some(Value::Object(described)) = criteria else {
            continue;
        };
        let criteria_order = order
            .and_then(|o| o.child(id))
            .and_then(|q| q.child("criteria"));
        let non_string = keys_in_order(described, criteria_order)
            .into_iter()
            .find(|option| !matches!(described[*option], Value::String(_) | Value::Null));
        match (profile.descriptions, kind, non_string) {
            (DescriptionRule::Strings, _, Some(option)) => {
                found.push(Divergence::DescriptionNotString {
                    question: id.into(),
                    option: option.into(),
                });
            }
            (DescriptionRule::NoulStringsOnly, "noul", Some(_)) => {
                found.push(Divergence::NoulDescriptionIgnored {
                    question: id.into(),
                });
            }
            _ => {}
        }
    }
    Ok(found)
}

/// The model checks: an alias, a name the server does not serve, an echo
/// nothing can verify, a bundle that routed to a checkpoint.
fn check_model(reply: &Value, request: &Value, served: Option<&str>, found: &mut Vec<Divergence>) {
    let Some(model) = reply.get("model").and_then(Value::as_str) else {
        found.push(Divergence::ModelMissing);
        return;
    };
    let echoed = request.get("model").and_then(Value::as_str) == Some(model);
    if is_alias(model) {
        found.push(Divergence::ModelAlias {
            model: model.into(),
        });
    } else if let Some(served) = served.filter(|s| *s != model) {
        found.push(Divergence::ModelNotServed {
            model: model.into(),
            served: served.into(),
        });
    } else if served.is_none() && echoed {
        found.push(Divergence::ModelEchoUnverified {
            model: model.into(),
        });
    }
    let routed = reply
        .get("routing")
        .and_then(|r| r.get("model"))
        .and_then(Value::as_str);
    if let Some(routed) = routed.filter(|r| *r != model) {
        found.push(Divergence::ModelNamesBundle {
            model: model.into(),
            routed: routed.into(),
        });
    }
}

/// The keys an answer of `kind` must carry, and those it may carry besides.
fn answer_keys(kind: &str) -> (&'static [&'static str], &'static [&'static str]) {
    match kind {
        "noul" => (&["noul"], &[]),
        "choice" => (&["choice", "probabilities"], &["confidence"]),
        _ => (&["score", "legend", "probabilities"], &["confidence"]),
    }
}

/// One answer against its question: keys, probabilities, the guard.
#[allow(
    clippy::map_err_ignore,
    reason = "a divergence names a closed reason code (question_does_not_parse, ...), never serde's message"
)]
fn check_answer(
    id: &str,
    question: &Value,
    answer: &Map<String, Value>,
    answer_order: Option<&KeyOrder>,
    criteria_order: Option<&KeyOrder>,
    found: &mut Vec<Divergence>,
) {
    let kind = question.get("type").and_then(Value::as_str).unwrap_or("");
    if answer.get("type").and_then(Value::as_str) != Some(kind) {
        found.push(Divergence::AnswerTypeMismatch {
            question: id.into(),
        });
        return;
    }
    let (required, optional) = answer_keys(kind);
    for key in keys_in_order(answer, answer_order) {
        if key != "type" && !required.contains(&key) && !optional.contains(&key) {
            found.push(Divergence::ExtraAnswerKey {
                question: id.into(),
                key: key.into(),
            });
        }
    }
    let mut complete = true;
    for key in required.iter().filter(|k| !answer.contains_key(**k)) {
        complete = false;
        found.push(if *key == "probabilities" {
            Divergence::ProbabilitiesMissing {
                question: id.into(),
            }
        } else {
            Divergence::MissingAnswerKey {
                question: id.into(),
                key: (*key).into(),
            }
        });
    }
    if !complete {
        return;
    }
    if let Some(Value::Object(probabilities)) = answer.get("probabilities") {
        let mut all_valid = !probabilities.is_empty();
        let mut sum = 0.0_f64;
        for v in probabilities.values() {
            match v.as_f64() {
                Some(p) if p.is_finite() => sum += p,
                _ => {
                    all_valid = false;
                }
            }
        }
        if !all_valid || !sum.is_finite() || (sum - 1.0).abs() > SUM_TOLERANCE {
            found.push(Divergence::ProbabilitiesNotNormalized {
                question: id.into(),
                sum: if all_valid { sum } else { f64::NAN },
            });
        }
        if let Some(Value::Object(criteria)) = question.get("criteria") {
            // Compare only the keys both sides name: a key the criteria lack
            // is the guard's to refuse.
            let listed: Vec<&str> = keys_in_order(
                probabilities,
                answer_order.and_then(|o| o.child("probabilities")),
            )
            .into_iter()
            .filter(|k| criteria.contains_key(*k))
            .collect();
            let asked: Vec<&str> = keys_in_order(criteria, criteria_order)
                .into_iter()
                .filter(|k| probabilities.contains_key(*k))
                .collect();
            if listed != asked {
                found.push(Divergence::ProbabilityOrder {
                    question: id.into(),
                });
            }
        }
    }
    let guard = serde_json::from_value::<DecisionQuestion>(question.clone())
        .map_err(|_| "question_does_not_parse")
        .and_then(|q| {
            let value =
                serde_json::from_value::<DecisionAnswerValue>(Value::Object(answer.clone()))
                    .map_err(|_| "answer_does_not_parse")?;
            match kind {
                "choice" => value.check_choice(&q, SUM_TOLERANCE),
                "noul" => value.check_noul(),
                "score" => match answer.get("probabilities") {
                    Some(Value::Object(probs))
                        if !probs.is_empty()
                            && probs.values().all(|v| {
                                v.as_f64()
                                    .is_some_and(|p| p.is_finite() && (0.0..=1.0).contains(&p))
                            }) =>
                    {
                        Ok(())
                    }
                    _ => Err("invalid_probability"),
                },
                _ => Ok(()),
            }
        });
    // A sum outside the tolerance is already named above.
    if let Err(reason) = guard {
        if reason != "probabilities_do_not_sum" {
            found.push(Divergence::Guard {
                question: id.into(),
                reason: reason.into(),
            });
        }
    }
}

/// Names every way `reply` (a server's answer to `request`, both JSON text)
/// leaves decision.v1, in this order: the model, the top-level keys, then
/// each question asked in written order, then answers to questions not
/// asked. `served` is what the server says it serves (`/ready` or
/// `/v1/models`, [`crate::ModelIdentity`]'s `model`), `None` when unknown.
/// An empty list is a conforming reply.
///
/// # Errors
///
/// Either text is not JSON, the reply is not an object, or the request has
/// no `questions` object.
pub fn check_reply(
    request: &str,
    reply: &str,
    served: Option<&str>,
) -> Result<Vec<Divergence>, String> {
    let request = Ordered::parse(request, "request")?;
    let reply = Ordered::parse(reply, "reply")?;
    let Value::Object(top) = &reply.value else {
        return Err("the reply is not a JSON object".into());
    };
    let mut found = Vec::new();
    if let (Some(error), None) = (top.get("error"), top.get("answers")) {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .map_or_else(|| error.to_string(), str::to_owned);
        found.push(Divergence::ServerRefused { message });
        return Ok(found);
    }
    check_model(&reply.value, &request.value, served, &mut found);
    for key in keys_in_order(top, Some(&reply.order)) {
        if !REPLY_KEYS.contains(&key) {
            found.push(Divergence::ExtraTopLevelKey { key: key.into() });
        }
    }
    let Some(Value::Object(answers)) = top.get("answers") else {
        found.push(Divergence::AnswersMissing);
        return Ok(found);
    };
    let answers_order = reply.order.child("answers");
    let (questions, questions_order) = questions_of(&request)?;
    for id in keys_in_order(questions, questions_order) {
        match answers.get(id) {
            None => found.push(Divergence::QuestionUnanswered {
                question: id.into(),
            }),
            Some(Value::Null) => found.push(Divergence::AnswerNull {
                question: id.into(),
            }),
            Some(Value::Object(answer)) => check_answer(
                id,
                &questions[id],
                answer,
                answers_order.and_then(|o| o.child(id)),
                questions_order
                    .and_then(|o| o.child(id))
                    .and_then(|q| q.child("criteria")),
                &mut found,
            ),
            Some(_) => found.push(Divergence::AnswerTypeMismatch {
                question: id.into(),
            }),
        }
    }
    for id in keys_in_order(answers, answers_order) {
        if !questions.contains_key(id) {
            found.push(Divergence::AnswerForUnaskedQuestion {
                question: id.into(),
            });
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_are_roles_not_weights() {
        for alias in ["local", "Local", "", "default", "jev-latest", "kev:latest"] {
            assert!(is_alias(alias), "{alias:?}");
        }
        for name in ["tev1:0.8b", "kev-4b-mlx", "latest-r13b"] {
            assert!(!is_alias(name), "{name:?}");
        }
    }
}
