// The fixture is this crate's own copy of vulpine's parity file; a guard in the source tree keeps the
// two byte-equal, so the public export reads only the copy.
use decidectl::ModelIdentity;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct ModelIdentityFixture {
    schema: String,
    cases: Vec<ModelIdentityCase>,
}

#[derive(Deserialize)]
struct ModelIdentityCase {
    name: String,
    model: String,
    body: Value,
    expected: Option<ExpectedIdentity>,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct ExpectedIdentity {
    model: Option<String>,
    revision: Option<String>,
    quant: Option<String>,
    adapter: Option<String>,
    tokenizer: Option<String>,
}

#[test]
fn model_identity_parity_fixture() {
    let path = format!(
        "{}/tests/fixtures/model_identity.v1.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    let fixture: ModelIdentityFixture =
        serde_json::from_str(&raw).expect("parse model_identity fixture");
    assert_eq!(fixture.schema, "vulpine.parity.model-identity.v1");
    assert!(!fixture.cases.is_empty());

    for case in &fixture.cases {
        let got = ModelIdentity::from_models(&case.body, &case.model).map(|id| ExpectedIdentity {
            model: id.model,
            revision: id.revision,
            quant: id.quant,
            adapter: id.adapter,
            tokenizer: id.tokenizer,
        });
        assert_eq!(got, case.expected, "model_identity case '{}'", case.name);
    }
}
