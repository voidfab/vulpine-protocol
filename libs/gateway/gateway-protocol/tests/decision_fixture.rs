//! The decision.v1 goldens (typesafe-ai's System One contract
//! fixtures, copied to `benchmarks/fixtures/decision.v1/golden/`) round-trip
//! through `DecisionRequest` / `DecisionAnswer` without losing or inventing a
//! member — the same strictness the hello fixture holds the handshake to.

use serde_json::Value;
use vulpine_protocol::{
    DecisionAnswer, DecisionAnswerValue, DecisionQuestionType, DecisionRequest,
};

fn golden(name: &str) -> Value {
    let path = format!(
        "{}/tests/fixtures/decision.v1/golden/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    serde_json::from_str(&text).expect("golden parses")
}

#[test]
fn decision_request_goldens_round_trip_exactly() {
    for name in ["systemone-request", "systemone-optional-instructions"] {
        let raw = golden(name);
        let parsed: DecisionRequest = serde_json::from_value(raw.clone()).expect(name);
        let back = serde_json::to_value(&parsed).expect("serialise");
        assert_eq!(back, raw, "{name} round-trips member for member");
    }
    let request: DecisionRequest = serde_json::from_value(golden("systemone-request")).unwrap();
    assert_eq!(request.model, "jev-latest");
    assert_eq!(
        request.questions["department"].kind,
        DecisionQuestionType::Choice
    );
    assert_eq!(
        request.questions["frustration"].kind,
        DecisionQuestionType::Score
    );
    assert_eq!(
        request.questions["is_urgent"].kind,
        DecisionQuestionType::Noul
    );
    assert!(request.questions["is_urgent"].criteria.is_none());
    let optional: DecisionRequest =
        serde_json::from_value(golden("systemone-optional-instructions")).unwrap();
    assert!(optional.state.is_string(), "state may be a plain string");
    assert!(optional.questions["noul"].instructions.is_none());
    assert!(
        optional.questions["department"].criteria.as_ref().unwrap()["billing"].is_null(),
        "a criteria description may be null"
    );
}

#[test]
fn decision_answer_golden_round_trips_and_the_guard_reads_it() {
    let raw = golden("systemone-response");
    let parsed: DecisionAnswer = serde_json::from_value(raw.clone()).expect("response");
    assert_eq!(serde_json::to_value(&parsed).unwrap(), raw);
    assert_eq!(parsed.usage.map(|u| u.input_tokens), Some(312));
    let request: DecisionRequest = serde_json::from_value(golden("systemone-request")).unwrap();
    let department = &parsed.answers["department"];
    assert_eq!(
        department.check_choice(&request.questions["department"], 0.02),
        Ok(())
    );
    assert!(
        (department.margin().unwrap() - 0.77).abs() < 1e-9,
        "0.85 − 0.08"
    );
    match &parsed.answers["is_urgent"] {
        DecisionAnswerValue::Noul { noul } => assert!((noul - 0.92).abs() < 1e-9),
        other => panic!("{other:?}"),
    }
    match &parsed.answers["frustration"] {
        DecisionAnswerValue::Score { score, legend, .. } => {
            assert!((score - 1.7).abs() < 1e-9);
            assert_eq!(legend["2"], "Very angry");
        }
        other => panic!("{other:?}"),
    }

    // The guard, refusal by refusal.
    let q = &request.questions["department"];
    let wrong_choice = DecisionAnswerValue::Choice {
        choice: "legal".into(),
        probabilities: Default::default(),
        confidence: None,
    };
    assert_eq!(
        wrong_choice.check_choice(q, 0.02),
        Err("choice_not_in_criteria")
    );
    let probs = |pairs: &[(&str, f64)]| {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), *v))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let stray = DecisionAnswerValue::Choice {
        choice: "billing".into(),
        probabilities: probs(&[("billing", 0.6), ("legal", 0.4)]),
        confidence: None,
    };
    assert_eq!(
        stray.check_choice(q, 0.02),
        Err("probability_key_not_in_criteria")
    );
    let short = DecisionAnswerValue::Choice {
        choice: "billing".into(),
        probabilities: probs(&[("billing", 0.5), ("sales", 0.3)]),
        confidence: None,
    };
    assert_eq!(short.check_choice(q, 0.02), Err("probabilities_do_not_sum"));
    let not_argmax = DecisionAnswerValue::Choice {
        choice: "billing".into(),
        probabilities: probs(&[("billing", 0.4), ("sales", 0.6)]),
        confidence: None,
    };
    assert_eq!(
        not_argmax.check_choice(q, 0.02),
        Err("argmax_is_not_choice")
    );
    let within = DecisionAnswerValue::Choice {
        choice: "billing".into(),
        probabilities: probs(&[("billing", 0.6), ("sales", 0.41)]),
        confidence: None,
    };
    assert_eq!(
        within.check_choice(q, 0.02),
        Ok(()),
        "1 ± 0.02 is the tolerance"
    );
    assert_eq!(
        parsed.answers["is_urgent"].check_choice(q, 0.02),
        Err("answer_is_not_a_choice")
    );
    assert_eq!(parsed.answers["is_urgent"].margin(), None);
}
