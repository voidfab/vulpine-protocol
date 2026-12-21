//! The v4 state's rounding is one rule on both sides. The golden
//! (`benchmarks/fixtures/decision.v1/state-fields-v4.json`) is written by the scorer's Python builder in the source
//! tree; `RawFields::rounded` must make the same three objects, byte for byte.

use decidectl::{round_to_fraction, round_to_step, RawFields, StateFields};
use serde_json::Value;

fn golden() -> Vec<Value> {
    let path = format!(
        "{}/../../benchmarks/fixtures/decision.v1/state-fields-v4.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn the_gateway_rounds_every_golden_case_as_the_python_builder_does() {
    let cases = golden();
    assert!(cases.len() >= 12, "the golden's own size");
    for case in &cases {
        let raw: RawFields = serde_json::from_value(case["raw"].clone()).unwrap();
        let fields = raw.rounded();
        let ours = serde_json::to_value(fields).unwrap();
        assert_eq!(ours, case["fields"], "{}", case["case"]);
        // Byte for byte: the compact text of each object is the same (an integer stays an integer, 0.0 stays 0.0).
        for key in ["timing", "channel", "recent"] {
            assert_eq!(
                serde_json::to_string(&ours[key]).unwrap(),
                serde_json::to_string(&case["fields"][key]).unwrap(),
                "{} {key}",
                case["case"]
            );
        }
        let back: StateFields = serde_json::from_value(case["fields"].clone()).unwrap();
        assert_eq!(back, fields, "{}", case["case"]);
    }
}

#[test]
fn rounding_goes_half_away_from_zero() {
    assert_eq!(round_to_step(25, 50), 50);
    assert_eq!(round_to_step(-25, 50), -50);
    assert_eq!(round_to_step(24, 50), 0);
    assert_eq!(round_to_fraction(0.125, 20.0), 0.15);
    assert_eq!(round_to_fraction(-0.125, 20.0), -0.15);
    assert_eq!(round_to_fraction(-0.01, 20.0).to_string(), "0");
    assert_eq!(
        serde_json::to_string(&round_to_fraction(7.0 / 20.0, 20.0)).unwrap(),
        "0.35"
    );
}
