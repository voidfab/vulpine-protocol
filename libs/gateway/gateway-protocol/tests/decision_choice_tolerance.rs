//! The choice guard's probability-sum tolerance scales with the
//! number of probabilities. Each probability is rounded to two decimals on
//! its own, so an honest reply over many options can be off by up to
//! `n * 0.005`; the fixed 0.02 refused those. The tolerance is now
//! `max(floor, n * 0.005 + 1e-9)`, with the caller's floor (0.02 for
//! decision.v1) kept for small replies.

use serde_json::{json, Value};
use std::collections::BTreeMap;
use vulpine_protocol::{DecisionAnswerValue, DecisionQuestion};

/// A choice question over `n` options named `option_00`, `option_01`, ...
fn choice_question(n: usize) -> DecisionQuestion {
    let criteria: Value = (0..n)
        .map(|i| (format!("option_{i:02}"), Value::Null))
        .collect::<serde_json::Map<String, Value>>()
        .into();
    serde_json::from_value(json!({
        "type": "choice",
        "instructions": "pick one",
        "criteria": criteria,
    }))
    .expect("choice question parses")
}

fn choice(choice: &str, pairs: &[(String, f64)]) -> DecisionAnswerValue {
    DecisionAnswerValue::Choice {
        choice: choice.into(),
        probabilities: pairs.iter().cloned().collect::<BTreeMap<String, f64>>(),
        confidence: None,
    }
}

fn option(i: usize) -> String {
    format!("option_{i:02}")
}

#[test]
fn an_honest_two_decimal_reply_over_twenty_options_is_accepted() {
    // Nineteen options at 0.05 and the top at 0.13: each rounded on its own,
    // the sum is 1.08. The rounding error (0.08) is inside 20 * 0.005 = 0.1.
    let q = choice_question(20);
    let mut pairs: Vec<(String, f64)> = (0..20).map(|i| (option(i), 0.05)).collect();
    pairs[0].1 = 0.13;
    let answer = choice(&option(0), &pairs);
    assert_eq!(
        answer.check_choice(&q, 0.02),
        Ok(()),
        "a 20-option reply rounded to 2 dp is within the scaled tolerance"
    );
}

#[test]
fn a_two_option_reply_keeps_the_two_hundredths_floor() {
    let q = choice_question(2);
    let inside = choice(&option(0), &[(option(0), 0.6), (option(1), 0.41)]);
    assert_eq!(
        inside.check_choice(&q, 0.02),
        Ok(()),
        "1 ± 0.02 still passes"
    );

    let outside = choice(&option(0), &[(option(0), 0.6), (option(1), 0.43)]);
    assert_eq!(
        outside.check_choice(&q, 0.02),
        Err("probabilities_do_not_sum"),
        "a 1.03 sum over two options is still refused"
    );
}

#[test]
fn a_clearly_wrong_sum_is_refused_even_over_many_options() {
    let q = choice_question(20);
    let pairs = vec![(option(0), 0.9), (option(1), 0.4)];
    assert_eq!(
        choice(&option(0), &pairs).check_choice(&q, 0.02),
        Err("probabilities_do_not_sum"),
        "a 1.3 sum is refused whatever the option count"
    );
}

#[test]
fn the_scaled_tolerance_has_an_edge() {
    // Twenty options: the tolerance is 0.1, so 1.11 is refused.
    let q = choice_question(20);
    let mut pairs: Vec<(String, f64)> = (0..20).map(|i| (option(i), 0.05)).collect();
    pairs[0].1 = 0.16;
    assert_eq!(
        choice(&option(0), &pairs).check_choice(&q, 0.02),
        Err("probabilities_do_not_sum"),
        "a 1.11 sum is past 20 * 0.005"
    );
}
