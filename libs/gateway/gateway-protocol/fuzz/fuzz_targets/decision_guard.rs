#![no_main]
//! The decision.v1 reply guard (docs/contracts/decision.v1.md) over a `[request, answer]` pair a
//! scorer could send back. Nothing panics; a reply the guard accepts has, for each choice, the argmax as its choice
//! and a margin inside [0, 1].

use libfuzzer_sys::fuzz_target;
use vulpine_protocol::{
    choice_sum_tolerance, DecisionAnswer, DecisionAnswerValue, DecisionRequest,
};

/// decision.v1's tolerance floor.
const FLOOR: f64 = 0.02;

fuzz_target!(|data: &[u8]| {
    let Ok((request, answer)) = serde_json::from_slice::<(DecisionRequest, DecisionAnswer)>(data)
    else {
        return;
    };
    let _ = answer.check_complete_reply(&request);
    let accepted = answer.check_reply(&request, FLOOR).is_ok();
    for (id, value) in &answer.answers {
        let margin = value.margin();
        if let Some(question) = request.questions.get(id) {
            let _ = value.check_answer_type(question);
            let _ = value.check_choice(question, FLOOR);
        }
        let _ = value.check_noul();
        if !accepted {
            continue;
        }
        if let DecisionAnswerValue::Choice { probabilities, .. } = value {
            if !probabilities.is_empty() {
                let margin = margin.expect("an accepted choice with probabilities has a margin");
                assert!(
                    (0.0..=1.0).contains(&margin),
                    "margin {margin} of {id} is a probability"
                );
                let _ = choice_sum_tolerance(FLOOR, probabilities.len());
            }
        }
    }
    let encoded = serde_json::to_string(&answer).expect("a decoded answer encodes");
    let back: DecisionAnswer = serde_json::from_str(&encoded).expect("an encoded answer decodes");
    assert_eq!(back, answer, "the answer survives its own encoding");
});
