//! The reply guard's three gaps beside `check_choice` — a noul
//! outside [0, 1], an answer whose type is not its question's, and a reply
//! that skips a question (or answers one nobody asked). A Jev client
//! refuses all three; decision.v1 said "echoed" and "one per question asked"
//! without a check behind it.
//!
//! The two guard tables are rstest cases: each row is its own
//! named test, so a failure names the row and the rows run in parallel.

use rstest::rstest;
use serde_json::{json, Value};
use vulpine_protocol::{DecisionAnswer, DecisionAnswerValue, DecisionRequest};

fn golden(name: &str) -> Value {
    let path = format!(
        "{}/tests/fixtures/decision.v1/golden/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    serde_json::from_str(&text).expect("golden parses")
}

fn request() -> DecisionRequest {
    serde_json::from_value(golden("systemone-request")).unwrap()
}

fn response() -> DecisionAnswer {
    serde_json::from_value(golden("systemone-response")).unwrap()
}

#[rstest]
#[case::inside(0.92, Ok(()))]
#[case::zero(0.0, Ok(()))]
#[case::one(1.0, Ok(()))]
#[case::above_one(1.2, Err("noul_out_of_range"))]
#[case::below_zero(-0.01, Err("noul_out_of_range"))]
#[case::nan(f64::NAN, Err("noul_out_of_range"))]
fn a_noul_outside_zero_one_is_refused(#[case] noul: f64, #[case] want: Result<(), &'static str>) {
    assert_eq!(
        DecisionAnswerValue::Noul { noul }.check_noul(),
        want,
        "noul {noul}"
    );
}

#[test]
fn a_choice_answer_is_not_a_noul() {
    assert_eq!(
        response().answers["department"].check_noul(),
        Err("answer_is_not_a_noul")
    );
}

#[test]
fn an_answer_must_echo_its_questions_type() {
    let request = request();
    let response = response();
    for id in ["is_urgent", "department", "frustration"] {
        assert_eq!(
            response.answers[id].check_answer_type(&request.questions[id]),
            Ok(()),
            "{id}"
        );
    }
    // A choice answer to a noul question.
    assert_eq!(
        response.answers["department"].check_answer_type(&request.questions["is_urgent"]),
        Err("answer_type_mismatch")
    );
    // A noul answer to a score question.
    assert_eq!(
        response.answers["is_urgent"].check_answer_type(&request.questions["frustration"]),
        Err("answer_type_mismatch")
    );
}

#[test]
fn every_question_asked_gets_exactly_one_answer() {
    let request = request();
    let mut reply = response();
    assert_eq!(reply.check_complete_reply(&request), Ok(()));

    reply.answers.remove("frustration");
    assert_eq!(
        reply.check_complete_reply(&request),
        Err(("frustration".to_string(), "question_unanswered"))
    );

    let mut extra = response();
    extra
        .answers
        .insert("mood".into(), DecisionAnswerValue::Noul { noul: 0.4 });
    assert_eq!(
        extra.check_complete_reply(&request),
        Err(("mood".to_string(), "answer_for_unasked_question"))
    );
}

/// One way to break the golden reply, one per guard `check_reply` runs.
#[derive(Debug, Clone, Copy)]
enum Break {
    Nothing,
    NoulAboveOne,
    ChoiceForNoul,
    DropAnswer,
    ChoiceOutsideCriteria,
}

fn broken(how: Break) -> DecisionAnswer {
    let mut reply = response();
    match how {
        Break::Nothing => {}
        Break::NoulAboveOne => {
            reply
                .answers
                .insert("is_urgent".into(), DecisionAnswerValue::Noul { noul: 1.2 });
        }
        Break::ChoiceForNoul => {
            let choice = reply.answers["department"].clone();
            reply.answers.insert("is_urgent".into(), choice);
        }
        Break::DropAnswer => {
            reply.answers.remove("department");
        }
        Break::ChoiceOutsideCriteria => {
            let bad_choice: DecisionAnswerValue = serde_json::from_value(json!({
                "type": "choice", "choice": "legal", "probabilities": {}
            }))
            .unwrap();
            reply.answers.insert("department".into(), bad_choice);
        }
    }
    reply
}

#[rstest]
#[case::clean(Break::Nothing, None)]
#[case::noul_out_of_range(Break::NoulAboveOne, Some(("is_urgent", "noul_out_of_range")))]
#[case::type_mismatch(Break::ChoiceForNoul, Some(("is_urgent", "answer_type_mismatch")))]
#[case::unanswered(Break::DropAnswer, Some(("department", "question_unanswered")))]
#[case::choice_not_in_criteria(
    Break::ChoiceOutsideCriteria,
    Some(("department", "choice_not_in_criteria"))
)]
fn check_reply_runs_every_guard_and_names_the_question(
    #[case] how: Break,
    #[case] want: Option<(&str, &'static str)>,
) {
    let want = want.map_or(Ok(()), |(id, reason)| Err((id.to_string(), reason)));
    assert_eq!(broken(how).check_reply(&request(), 0.02), want, "{how:?}");
}

/// Mirrors the `check_reply_two_questions_choice_and_noul` Kani harness
/// across the Cartesian matrix of completeness, type dispatch, choice validity, and noul bounds.
#[test]
fn check_reply_two_question_choice_and_noul_exhaustive_matrix() {
    use std::collections::BTreeMap;
    use vulpine_protocol::{DecisionQuestion, DecisionQuestionType};

    let mut questions = BTreeMap::new();
    questions.insert(
        "verb".to_string(),
        DecisionQuestion {
            kind: DecisionQuestionType::Choice,
            instructions: None,
            criteria: Some(json!({ "a": null, "b": null })),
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
    let req = DecisionRequest {
        model: "m".to_string(),
        state: Value::Null,
        questions,
    };

    let mut checked = 0usize;
    for has_verb in [false, true] {
        for has_cmd in [false, true] {
            for has_extra in [false, true] {
                for verb_is_choice in [false, true] {
                    for cmd_is_noul in [false, true] {
                        for choice in ["a", "b", "unknown"] {
                            for noul in [-0.01, 0.0, 0.5, 1.0, 1.01, f64::NAN, f64::INFINITY] {
                                let mut answers = BTreeMap::new();
                                if has_verb {
                                    answers.insert(
                                        "verb".to_string(),
                                        if verb_is_choice {
                                            DecisionAnswerValue::Choice {
                                                choice: choice.to_string(),
                                                probabilities: BTreeMap::from([
                                                    (
                                                        "a".to_string(),
                                                        if choice == "a" { 0.8 } else { 0.2 },
                                                    ),
                                                    (
                                                        "b".to_string(),
                                                        if choice == "a" { 0.2 } else { 0.8 },
                                                    ),
                                                ]),
                                                confidence: None,
                                            }
                                        } else {
                                            DecisionAnswerValue::Noul { noul: 0.5 }
                                        },
                                    );
                                }
                                if has_cmd {
                                    answers.insert(
                                        "is_command".to_string(),
                                        if cmd_is_noul {
                                            DecisionAnswerValue::Noul { noul }
                                        } else {
                                            DecisionAnswerValue::Choice {
                                                choice: "a".to_string(),
                                                probabilities: BTreeMap::new(),
                                                confidence: None,
                                            }
                                        },
                                    );
                                }
                                if has_extra {
                                    answers.insert(
                                        "extra".to_string(),
                                        DecisionAnswerValue::Noul { noul: 0.5 },
                                    );
                                }
                                let reply = DecisionAnswer {
                                    model: "m".to_string(),
                                    answers,
                                    usage: None,
                                };
                                let expected_ok = has_verb
                                    && has_cmd
                                    && !has_extra
                                    && verb_is_choice
                                    && cmd_is_noul
                                    && choice != "unknown"
                                    && (0.0..=1.0).contains(&noul);
                                let actual = reply.check_reply(&req, 0.02);
                                assert_eq!(
                                    actual.is_ok(),
                                    expected_ok,
                                    "has_verb={has_verb} has_cmd={has_cmd} has_extra={has_extra} verb_is_choice={verb_is_choice} cmd_is_noul={cmd_is_noul} choice={choice} noul={noul} -> {actual:?}"
                                );
                                checked += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(checked, 672);
}
