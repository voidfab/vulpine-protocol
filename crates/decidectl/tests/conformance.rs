//! decision.v1 conformance of third-party `/v1/systemone`
//! servers. Every case in `benchmarks/fixtures/decision.v1/third-party/cases.json`
//! (requests and reply shapes written from vllm.cpp's, mlx-serve's and
//! paddock's source; README.md beside them) must name exactly the divergences
//! it lists, in order.

use decidectl::{check_reply, check_request, Divergence, ServerProfile, Severity};
use serde_json::Value;

fn dir() -> String {
    format!(
        "{}/../../benchmarks/fixtures/decision.v1/third-party",
        env!("CARGO_MANIFEST_DIR")
    )
}

fn read(name: &str) -> String {
    let path = format!("{}/{name}", dir());
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn manifest() -> Value {
    serde_json::from_str(&read("cases.json")).expect("cases.json parses")
}

fn kinds(found: &[Divergence]) -> Vec<&'static str> {
    found.iter().map(Divergence::kind).collect()
}

fn expected(case: &Value, key: &str) -> Vec<String> {
    case[key]
        .as_array()
        .unwrap_or_else(|| panic!("{key} is a list"))
        .iter()
        .map(|v| v.as_str().expect("a kind").to_owned())
        .collect()
}

#[test]
fn every_case_names_exactly_its_divergences() {
    let manifest = manifest();
    let cases = manifest["cases"].as_array().expect("cases");
    assert!(cases.len() >= 15, "{} cases", cases.len());
    for case in cases {
        let name = case["name"].as_str().expect("name");
        let profile: ServerProfile = serde_json::from_value(
            manifest["profiles"][case["profile"].as_str().expect("profile")].clone(),
        )
        .unwrap_or_else(|e| panic!("{name}: profile: {e}"));
        let request = read(case["request"].as_str().expect("request"));
        let found = check_request(&request, &profile).expect("request checks");
        assert_eq!(
            kinds(&found),
            expected(case, "expect_request"),
            "{name}: request {found:#?}"
        );
        let Some(reply) = case["reply"].as_str() else {
            continue;
        };
        let found =
            check_reply(&request, &read(reply), case["served"].as_str()).expect("reply checks");
        assert_eq!(
            kinds(&found),
            expected(case, "expect_reply"),
            "{name}: reply {found:#?}"
        );
    }
}

/// The RED of the slice: vllm.cpp's `/v1/systemone` echoes the request's
/// `model`, so a gateway that asks for `local` hears `local`, not the
/// loaded weights (the served-identity rule).
#[test]
fn the_vllm_cpp_echo_fails_model_must_name_the_served_identity() {
    let found = check_reply(
        &read("golden-local.request.json"),
        &read("vllm-cpp-tev1-local.reply.json"),
        Some("tev1:0.8b"),
    )
    .expect("checks");
    let identity = found
        .iter()
        .find(|d| {
            d.to_string()
                .contains("model must name the served identity")
        })
        .unwrap_or_else(|| panic!("no identity divergence in {found:#?}"));
    assert_eq!(identity.severity(), Severity::Refuse);
    assert_eq!(identity.kind(), "model_alias");
}

/// A misdirected cascade entry: vllm.cpp's Tev1 seam echoes whatever name it
/// is asked for, so only the served identity unmasks it.
#[test]
fn an_echoed_name_the_server_does_not_serve_is_refused() {
    let request = read("golden-misnamed.request.json");
    let reply = read("vllm-cpp-tev1-misnamed.reply.json");
    let unverified = check_reply(&request, &reply, None).expect("checks");
    assert_eq!(unverified[0].kind(), "model_echo_unverified");
    assert_eq!(unverified[0].severity(), Severity::Tolerate);
    let known = check_reply(&request, &reply, Some("tev1:0.8b")).expect("checks");
    assert_eq!(known[0].kind(), "model_not_served");
    assert_eq!(known[0].severity(), Severity::Refuse);
}

/// mlx-serve's Kev reply to vulpine's own front-door request is the clean
/// control: the loaded id, the contract's keys, the criteria's order.
#[test]
fn mlx_serve_kev_conforms_and_serializes_no_divergence() {
    let found = check_reply(
        &read("front-door.request.json"),
        &read("mlx-serve-kev.reply.json"),
        Some("kev-4b-mlx"),
    )
    .expect("checks");
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn a_divergence_serializes_with_its_kind() {
    let found = check_reply(
        &read("wide-25.request.json"),
        &read("vllm-cpp-ner.reply.json"),
        Some("gliner25"),
    )
    .expect("checks");
    let sum = found
        .iter()
        .find(|d| d.kind() == "probabilities_not_normalized")
        .expect("the R2 rounding breaks the sum");
    let json = serde_json::to_value(sum).expect("serializes");
    assert_eq!(json["kind"], "probabilities_not_normalized");
    assert_eq!(json["question"], "pick");
    assert!(
        (json["sum"].as_f64().expect("sum") - 1.04).abs() < 1e-9,
        "{json}"
    );
}

#[test]
fn malformed_input_is_an_error_not_a_divergence() {
    assert!(check_reply("{", "{}", None).is_err());
    assert!(check_reply(&read("golden-local.request.json"), "[]", None).is_err());
    assert!(check_request(
        "{\"model\": \"local\"}",
        &serde_json::from_str::<ServerProfile>(r#"{"min_options": 1, "max_options": null}"#)
            .expect("profile")
    )
    .is_err());
}
