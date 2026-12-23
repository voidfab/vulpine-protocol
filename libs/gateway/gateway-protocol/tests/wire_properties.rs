//! Property tests on the wire. Each property states an invariant over generated frames, not an
//! example:
//!
//! 1. Every frame the emitted schema accepts (frontend ClientControl and ServerEvent, the hello in particular, the
//!    Admin request and response, the decision.v1 request and answer) decodes into its Rust type, survives the type's
//!    own encode and decode unchanged, and is written back as a frame the schema accepts. The frames come from
//!    `support/schema_gen.rs`, which builds instances of the schema the types emit (`json_schema::*`), so a variant
//!    added to a wire is covered the day it lands.
//! 2. A probability on the decision wire comes back as the same f64 the scorer wrote.
//! 3. The decision guard (`DecisionAnswer::check_reply`) accepts a reply exactly when the contract's shape holds
//!    (docs/contracts/decision.v1.md, "the reply guard"), re-stated here independently; an honest reply is always
//!    accepted, and each single break of the shape is refused with its own reason.
//!
//! Case counts keep the file under a few seconds; `PROPTEST_CASES` raises every count for the nightly, and
//! `PROPTEST_RNG_SEED` replaces the fixed seed (proptest reads both itself; this file reads no environment).

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::sync::LazyLock;

use proptest::prelude::*;
use proptest::test_runner::{RngSeed, TestCaseError};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use vulpine_protocol::json_schema;
use vulpine_protocol::{
    choice_sum_tolerance, AdminRequest, AdminResponse, ClientControl, DecisionAnswer,
    DecisionAnswerValue, DecisionQuestion, DecisionQuestionType, DecisionRequest, ServerEvent,
};

#[path = "support/schema_gen.rs"]
mod schema_gen;
#[path = "support/validator.rs"]
mod validator;

use schema_gen::{Generator, Tape};
use validator::Validator;

/// The fixed seed, so a receipt's run can be repeated.
const SEED: u64 = 0x5042_5431_0000_1121;
/// Proptest's own case count when `PROPTEST_CASES` is not set.
const PROPTEST_DEFAULT_CASES: u32 = 256;
/// The decision.v1 probability-sum floor (docs/contracts/decision.v1.md).
const SUM_FLOOR: f64 = 0.02;

fn config(cases: u32) -> ProptestConfig {
    let env = ProptestConfig::default();
    ProptestConfig {
        cases: if env.cases == PROPTEST_DEFAULT_CASES {
            cases
        } else {
            env.cases
        },
        rng_seed: if matches!(env.rng_seed, RngSeed::Random) {
            RngSeed::Fixed(SEED)
        } else {
            env.rng_seed
        },
        failure_persistence: None,
        ..env
    }
}

static FRONTEND: LazyLock<Value> = LazyLock::new(json_schema::frontend);
static ADMIN: LazyLock<Value> = LazyLock::new(json_schema::admin);
static DECISION: LazyLock<Value> = LazyLock::new(json_schema::decision);

fn tape() -> impl Strategy<Value = Vec<u64>> {
    prop::collection::vec(any::<u64>(), 0..640)
}

fn reference<'a>(schema: &'a Value, direction: &str) -> &'a str {
    schema["x-vulpine"]["frames"][direction]
        .as_str()
        .unwrap_or_else(|| panic!("no frames.{direction}"))
}

/// Property 1 for one frame: schema-valid, decodes, survives its own wire, written back schema-valid.
fn frame_round_trips<T>(schema: &Value, direction: &str, frame: &Value) -> Result<(), TestCaseError>
where
    T: Serialize + DeserializeOwned + PartialEq + Debug,
{
    let validator = Validator { root: schema };
    let root = json!({ "$ref": reference(schema, direction) });
    let errors = validator.errors(&root, frame, direction);
    prop_assert!(
        errors.is_empty(),
        "the generator built a frame its own schema refuses: {:#?}\n{}",
        errors,
        frame
    );
    let text = frame.to_string();
    let decoded: T = serde_json::from_str(&text).map_err(|error| {
        TestCaseError::fail(format!(
            "the schema accepts a {direction} frame the type refuses: {error}\n{text}"
        ))
    })?;
    let encoded = serde_json::to_string(&decoded).expect("a decoded frame encodes");
    let again: T = serde_json::from_str(&encoded).map_err(|error| {
        TestCaseError::fail(format!(
            "the type refuses its own {direction} frame: {error}\n{encoded}"
        ))
    })?;
    prop_assert_eq!(
        &decoded,
        &again,
        "a {} frame does not survive its own wire:\n{}",
        direction,
        encoded
    );
    let written: Value = serde_json::from_str(&encoded).expect("the encoding is JSON");
    let errors = validator.errors(&root, &written, direction);
    prop_assert!(
        errors.is_empty(),
        "the type writes a {} frame its schema refuses: {:#?}\n{}",
        direction,
        errors,
        encoded
    );
    Ok(())
}

fn generated(schema: &Value, direction: &str, choices: &[u64]) -> Value {
    let generator = Generator::new(schema);
    let root = generator.resolve(reference(schema, direction));
    generator.value(root, &mut Tape::new(choices), 0)
}

/// The branch of an internally tagged enum whose tag (`type`) is `tag`.
fn tagged_branch<'a>(generator: &Generator<'a>, enum_ref: &str, tag: &str) -> &'a Value {
    let schema = generator.resolve(enum_ref);
    let branches = schema
        .get("oneOf")
        .or_else(|| schema.get("anyOf"))
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("{enum_ref} is not a tagged enum"));
    branches
        .iter()
        .find(|branch| {
            let tag_schema = &branch["properties"]["type"];
            tag_schema["enum"]
                .as_array()
                .is_some_and(|names| names.iter().any(|name| name == tag))
                || tag_schema["const"] == tag
        })
        .unwrap_or_else(|| panic!("{enum_ref} has no type = {tag} branch"))
}

/// A frame of one tagged variant (`type` = `tag`) of the wire's root enum.
fn generated_variant(schema: &Value, direction: &str, tag: &str, choices: &[u64]) -> Value {
    let generator = Generator::new(schema);
    let branch = tagged_branch(&generator, reference(schema, direction), tag);
    generator.value(branch, &mut Tape::new(choices), 1)
}

proptest! {
    #![proptest_config(config(384))]

    #[test]
    fn client_frames_round_trip(choices in tape()) {
        let frame = generated(&FRONTEND, "client_to_gateway", &choices);
        frame_round_trips::<ClientControl>(&FRONTEND, "client_to_gateway", &frame)?;
    }

    #[test]
    fn server_frames_round_trip(choices in tape()) {
        let frame = generated(&FRONTEND, "gateway_to_client", &choices);
        frame_round_trips::<ServerEvent>(&FRONTEND, "gateway_to_client", &frame)?;
    }

    #[test]
    fn admin_requests_round_trip(choices in tape()) {
        let frame = generated(&ADMIN, "request", &choices);
        frame_round_trips::<AdminRequest>(&ADMIN, "request", &frame)?;
    }

    #[test]
    fn admin_responses_round_trip(choices in tape()) {
        let frame = generated(&ADMIN, "response", &choices);
        frame_round_trips::<AdminResponse>(&ADMIN, "response", &frame)?;
    }

    #[test]
    fn decision_requests_round_trip(choices in tape()) {
        let frame = generated(&DECISION, "request", &choices);
        frame_round_trips::<DecisionRequest>(&DECISION, "request", &frame)?;
    }

    #[test]
    fn decision_answers_round_trip(choices in tape()) {
        let frame = generated(&DECISION, "response", &choices);
        frame_round_trips::<DecisionAnswer>(&DECISION, "response", &frame)?;
    }
}

proptest! {
    #![proptest_config(config(256))]

    /// The handshake both ways: every hello the schema allows (any feature list, any optional member) survives.
    #[test]
    fn hellos_round_trip(client in tape(), server in tape()) {
        let hello = generated_variant(&FRONTEND, "client_to_gateway", "hello", &client);
        frame_round_trips::<ClientControl>(&FRONTEND, "client_to_gateway", &hello)?;
        let hello = generated_variant(&FRONTEND, "gateway_to_client", "hello", &server);
        frame_round_trips::<ServerEvent>(&FRONTEND, "gateway_to_client", &hello)?;
    }

    /// Property 2: a probability the scorer wrote is the probability the gateway reads, to the bit.
    #[test]
    fn decision_probabilities_survive_the_wire(
        noul in 0.0..=1.0f64,
        probabilities in prop::collection::btree_map("[a-z]{1,6}", 0.0..=1.0f64, 1..5),
        score in any::<f64>().prop_filter("JSON carries finite numbers", |x| x.is_finite()),
    ) {
        let choice = probabilities.keys().next().cloned().unwrap_or_default();
        let answer = DecisionAnswer {
            model: "m".into(),
            answers: BTreeMap::from([
                ("a".to_string(), DecisionAnswerValue::Noul { noul }),
                ("b".to_string(), DecisionAnswerValue::Choice { choice, probabilities: probabilities.clone(), confidence: Some(noul) }),
                ("c".to_string(), DecisionAnswerValue::Score { score, legend: BTreeMap::new(), probabilities, confidence: None }),
            ]),
            usage: None,
        };
        let text = serde_json::to_string(&answer).expect("an answer encodes");
        let back: DecisionAnswer = serde_json::from_str(&text).expect("an answer decodes");
        prop_assert_eq!(back, answer, "{}", text);
    }
}

// ------------------------------------------------------------------------------------------------ the decision guard

const OPTIONS: &[&str] = &[
    "none",
    "lights_on",
    "No",
    "brain turn",
    "\u{e9}t\u{e9}",
    "Lights_On",
];

fn criteria_of(options: &[&str]) -> Value {
    Value::Object(
        options
            .iter()
            .map(|o| (o.to_string(), Value::Null))
            .collect(),
    )
}

fn question() -> impl Strategy<Value = DecisionQuestion> {
    prop_oneof![
        Just(DecisionQuestion {
            kind: DecisionQuestionType::Noul,
            instructions: Some(json!("is this addressed to Vulpine")),
            criteria: None,
        }),
        prop::sample::subsequence(OPTIONS, 1..=OPTIONS.len()).prop_map(|options| {
            DecisionQuestion {
                kind: DecisionQuestionType::Choice,
                instructions: Some(json!({ "question": "which verb", "focus": "the verb" })),
                criteria: Some(criteria_of(&options)),
            }
        }),
        prop::sample::subsequence(OPTIONS, 2..=4).prop_map(|legend| DecisionQuestion {
            kind: DecisionQuestionType::Score,
            instructions: None,
            criteria: Some(json!(legend)),
        }),
    ]
}

fn request() -> impl Strategy<Value = DecisionRequest> {
    prop::collection::btree_map("q[0-9]", question(), 1..5).prop_map(|questions| DecisionRequest {
        model: "test-router".into(),
        state: json!({ "utterance": "turn the office light on" }),
        questions,
    })
}

fn option_names(question: &DecisionQuestion) -> Vec<String> {
    match &question.criteria {
        Some(Value::Object(map)) => map.keys().cloned().collect(),
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(String::from)
            .collect(),
        _ => Vec::new(),
    }
}

/// Probabilities as a real scorer sends them: normalised, each rounded to two decimals on its own.
fn rounded(weights: &[f64]) -> Vec<f64> {
    let total: f64 = weights.iter().map(|w| w + 1e-3).sum();
    weights
        .iter()
        .map(|w| ((w + 1e-3) / total * 100.0).round() / 100.0)
        .collect()
}

/// An answer that keeps every rule of the contract.
fn honest(question: &DecisionQuestion) -> BoxedStrategy<DecisionAnswerValue> {
    let names = option_names(question);
    match question.kind {
        DecisionQuestionType::Noul => (0.0..=1.0f64)
            .prop_map(|noul| DecisionAnswerValue::Noul { noul })
            .boxed(),
        DecisionQuestionType::Choice => (
            prop::collection::vec(0.0..1.0f64, names.len()),
            any::<bool>(),
        )
            .prop_map(move |(weights, with_probabilities)| {
                let p = rounded(&weights);
                let top = p.iter().copied().fold(f64::MIN, f64::max);
                let best = p.iter().position(|x| *x == top).unwrap_or(0);
                let probabilities: BTreeMap<String, f64> = if with_probabilities {
                    names.iter().cloned().zip(p.iter().copied()).collect()
                } else {
                    BTreeMap::new()
                };
                DecisionAnswerValue::Choice {
                    choice: names[best].clone(),
                    probabilities,
                    confidence: Some(top),
                }
            })
            .boxed(),
        DecisionQuestionType::Score => prop::collection::vec(0.0..1.0f64, names.len())
            .prop_map(move |weights| {
                let p = rounded(&weights);
                let index = |i: usize| i.to_string();
                DecisionAnswerValue::Score {
                    score: p.iter().enumerate().map(|(i, x)| i as f64 * x).sum(),
                    legend: names
                        .iter()
                        .enumerate()
                        .map(|(i, n)| (index(i), n.clone()))
                        .collect(),
                    probabilities: p.iter().enumerate().map(|(i, x)| (index(i), *x)).collect(),
                    confidence: None,
                }
            })
            .boxed(),
    }
}

/// Any number a broken scorer might send, NaN and out-of-range included.
fn probability() -> impl Strategy<Value = f64> {
    prop_oneof![
        3 => 0.0..=1.0f64,
        1 => Just(0.0),
        1 => Just(1.0),
        1 => -1.0..2.0f64,
        1 => Just(f64::NAN),
        1 => any::<f64>(),
    ]
}

/// An answer of any shape: mostly honest, else any type with any values.
fn loose(question: &DecisionQuestion) -> BoxedStrategy<DecisionAnswerValue> {
    let mut names = option_names(question);
    names.extend(["elsewhere".to_string(), "NONE".to_string()]);
    let name = prop::sample::select(names);
    prop_oneof![
        3 => honest(question),
        1 => probability().prop_map(|noul| DecisionAnswerValue::Noul { noul }),
        1 => (
            name.clone(),
            prop::collection::btree_map(name.clone(), probability(), 0..4),
            prop::option::of(probability()),
        )
            .prop_map(|(choice, probabilities, confidence)| DecisionAnswerValue::Choice {
                choice,
                probabilities,
                confidence,
            }),
        1 => (probability(), prop::collection::btree_map(name, probability(), 0..3)).prop_map(
            |(score, probabilities)| DecisionAnswerValue::Score {
                score,
                legend: BTreeMap::new(),
                probabilities,
                confidence: None,
            }
        ),
    ]
    .boxed()
}

fn reply(
    request: &DecisionRequest,
    each: fn(&DecisionQuestion) -> BoxedStrategy<DecisionAnswerValue>,
) -> impl Strategy<Value = DecisionAnswer> {
    let parts: Vec<_> = request
        .questions
        .iter()
        .map(|(id, question)| {
            let id = id.clone();
            each(question).prop_map(move |answer| (id.clone(), answer))
        })
        .collect();
    parts.prop_map(|answers| DecisionAnswer {
        model: "test-router".into(),
        answers: answers.into_iter().collect(),
        usage: None,
    })
}

/// The contract's reply guard, written from docs/contracts/decision.v1.md and not from `check_reply`.
fn contract_accepts(answer: &DecisionAnswer, request: &DecisionRequest) -> bool {
    let in_unit = |p: f64| (0.0..=1.0).contains(&p);
    answer.answers.keys().eq(request.questions.keys())
        && request.questions.iter().all(|(id, question)| {
            match (question.kind, &answer.answers[id]) {
                (DecisionQuestionType::Noul, DecisionAnswerValue::Noul { noul }) => in_unit(*noul),
                (
                    DecisionQuestionType::Choice,
                    DecisionAnswerValue::Choice {
                        choice,
                        probabilities,
                        ..
                    },
                ) => {
                    let Some(options) = question.criteria.as_ref().and_then(Value::as_object)
                    else {
                        return false;
                    };
                    let sum: f64 = probabilities.values().sum();
                    options.contains_key(choice)
                        && (probabilities.is_empty()
                            || (probabilities.keys().all(|k| options.contains_key(k))
                                && probabilities.values().all(|p| in_unit(*p))
                                && (sum - 1.0).abs()
                                    <= choice_sum_tolerance(SUM_FLOOR, probabilities.len())
                                && probabilities
                                    .get(choice)
                                    .is_some_and(|c| probabilities.values().all(|p| p <= c))))
                }
                (DecisionQuestionType::Score, DecisionAnswerValue::Score { .. }) => true,
                _ => false,
            }
        })
}

/// One break of an honest reply, and the reason the guard must give for it.
#[derive(Debug, Clone, Copy)]
enum Break {
    DropAnswer,
    AnswerUnasked,
    WrongType,
    NoulAbove,
    NoulBelow,
    NoulNan,
    ChoiceElsewhere,
    KeyElsewhere,
    ProbabilityAbove,
    HalfTheMass,
    ChoiceNotArgmax,
}

impl Break {
    const ALL: [Break; 11] = [
        Break::DropAnswer,
        Break::AnswerUnasked,
        Break::WrongType,
        Break::NoulAbove,
        Break::NoulBelow,
        Break::NoulNan,
        Break::ChoiceElsewhere,
        Break::KeyElsewhere,
        Break::ProbabilityAbove,
        Break::HalfTheMass,
        Break::ChoiceNotArgmax,
    ];

    fn reason(self) -> (&'static str, &'static str) {
        match self {
            Break::DropAnswer => ("q_noul", "question_unanswered"),
            Break::AnswerUnasked => ("unasked", "answer_for_unasked_question"),
            Break::WrongType => ("q_noul", "answer_type_mismatch"),
            Break::NoulAbove | Break::NoulBelow | Break::NoulNan => ("q_noul", "noul_out_of_range"),
            Break::ChoiceElsewhere => ("q_verb", "choice_not_in_criteria"),
            Break::KeyElsewhere => ("q_verb", "probability_key_not_in_criteria"),
            Break::ProbabilityAbove => ("q_verb", "probability_out_of_range"),
            Break::HalfTheMass => ("q_verb", "probabilities_do_not_sum"),
            Break::ChoiceNotArgmax => ("q_verb", "argmax_is_not_choice"),
        }
    }

    fn apply(self, answer: &mut DecisionAnswer, noul_up: f64) {
        match self {
            Break::DropAnswer => {
                answer.answers.remove("q_noul");
            }
            Break::AnswerUnasked => {
                answer
                    .answers
                    .insert("unasked".into(), DecisionAnswerValue::Noul { noul: 0.5 });
            }
            Break::WrongType => {
                answer.answers.insert(
                    "q_noul".into(),
                    DecisionAnswerValue::Choice {
                        choice: "none".into(),
                        probabilities: BTreeMap::new(),
                        confidence: None,
                    },
                );
            }
            Break::NoulAbove | Break::NoulBelow | Break::NoulNan => {
                let noul = match self {
                    Break::NoulAbove => 1.0 + noul_up,
                    Break::NoulBelow => -noul_up,
                    _ => f64::NAN,
                };
                answer
                    .answers
                    .insert("q_noul".into(), DecisionAnswerValue::Noul { noul });
            }
            _ => {
                let Some(DecisionAnswerValue::Choice {
                    choice,
                    probabilities,
                    ..
                }) = answer.answers.get_mut("q_verb")
                else {
                    unreachable!("q_verb is a choice");
                };
                match self {
                    Break::ChoiceElsewhere => *choice = "elsewhere".into(),
                    Break::KeyElsewhere => {
                        probabilities.insert("a_elsewhere".into(), 0.0);
                    }
                    Break::ProbabilityAbove => {
                        probabilities.insert(choice.clone(), 1.0 + noul_up);
                    }
                    Break::HalfTheMass => probabilities.values_mut().for_each(|p| *p *= 0.5),
                    Break::ChoiceNotArgmax => {
                        let top = probabilities.get(choice.as_str()).copied().unwrap_or(0.0);
                        if let Some(lower) = probabilities.iter().find(|(_, p)| **p < top) {
                            *choice = lower.0.clone();
                        }
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
}

/// A request that always carries a noul (`q_noul`) and a two-to-six-option choice (`q_verb`), beside random others.
fn guarded_request() -> impl Strategy<Value = DecisionRequest> {
    (
        request(),
        prop::sample::subsequence(OPTIONS, 2..=OPTIONS.len()),
    )
        .prop_map(|(mut request, options)| {
            request.questions.insert(
                "q_noul".into(),
                DecisionQuestion {
                    kind: DecisionQuestionType::Noul,
                    instructions: None,
                    criteria: None,
                },
            );
            request.questions.insert(
                "q_verb".into(),
                DecisionQuestion {
                    kind: DecisionQuestionType::Choice,
                    instructions: None,
                    criteria: Some(criteria_of(&options)),
                },
            );
            request
        })
}

proptest! {
    #![proptest_config(config(512))]

    /// An honest reply (every rule kept, probabilities rounded as a scorer rounds them) is always accepted.
    #[test]
    fn the_guard_accepts_every_honest_reply(
        (request, answer) in request().prop_flat_map(|request| {
            let answer = reply(&request, honest);
            (Just(request), answer)
        })
    ) {
        prop_assert_eq!(answer.check_reply(&request, SUM_FLOOR), Ok(()), "{:#?}", answer);
    }

    /// The guard accepts a reply exactly when the contract's shape holds: never one outside it, never refuses one
    /// inside it.
    #[test]
    fn the_guard_is_the_contract(
        (request, mut answer, gap) in request().prop_flat_map(|request| {
            let answer = reply(&request, loose);
            (Just(request), answer, 0..8u8)
        })
    ) {
        match gap {
            0 => {
                let first = answer.answers.keys().next().cloned();
                if let Some(first) = first {
                    answer.answers.remove(&first);
                }
            }
            1 => {
                answer.answers.insert("unasked".into(), DecisionAnswerValue::Noul { noul: 0.5 });
            }
            _ => {}
        }
        let guard = answer.check_reply(&request, SUM_FLOOR);
        prop_assert_eq!(
            guard.is_ok(),
            contract_accepts(&answer, &request),
            "guard {:?} on {:#?}",
            guard,
            answer
        );
    }

    /// Each single break of an honest reply is refused, naming the question and the rule.
    #[test]
    fn every_break_is_refused_with_its_reason(
        (request, mut answer) in guarded_request().prop_flat_map(|request| {
            let answer = reply(&request, honest);
            (Just(request), answer)
        }),
        which in 0..Break::ALL.len(),
        noul_up in prop_oneof![Just(f64::EPSILON), 1e-9..10.0f64],
        full in prop::collection::vec(0.0..1.0f64, 6),
    ) {
        let rule = Break::ALL[which];
        // The probability breaks need the probabilities; give `q_verb` its full map with distinct values.
        let names = option_names(&request.questions["q_verb"]);
        let mut p = rounded(&full[..names.len()]);
        p.iter_mut()
            .enumerate()
            .for_each(|(i, x)| *x = (*x - i as f64 * 1e-6).max(0.0));
        let top = p.iter().copied().fold(f64::MIN, f64::max);
        let best = p.iter().position(|x| *x == top).unwrap_or(0);
        answer.answers.insert(
            "q_verb".into(),
            DecisionAnswerValue::Choice {
                choice: names[best].clone(),
                probabilities: names.iter().cloned().zip(p).collect(),
                confidence: None,
            },
        );
        prop_assert_eq!(answer.check_reply(&request, SUM_FLOOR), Ok(()));
        rule.apply(&mut answer, noul_up);
        let (id, reason) = rule.reason();
        prop_assert_eq!(
            answer.check_reply(&request, SUM_FLOOR),
            Err((id.to_string(), reason)),
            "{:?} on {:#?}",
            rule,
            answer
        );
    }
}
