//! Unit tests for the structure-aware `ClientControl` fuzz generator helper.

#[path = "support/client_control_arb.rs"]
mod client_control_arb;

#[test]
fn structured_client_control_generator_covers_every_variant_and_round_trips() {
    let variants = client_control_arb::variant_count();
    assert!(
        variants >= 50,
        "expected >= 50 ClientControl variants, got {variants}"
    );

    for idx in 0..variants {
        // Mode 0 = clean schema-generated frame for variant `idx`, followed by tape bytes.
        let mut bytes = vec![idx as u8, 0u8];
        bytes.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
        let json = client_control_arb::build_json(&bytes);
        let decoded = client_control_arb::fuzz_client_control_bytes(&bytes);
        assert!(
            decoded.is_some(),
            "clean structured variant {idx} failed to decode: {json}"
        );
    }

    // Mutated and adversarial modes must never panic.
    for mode in 0u8..=4 {
        for seed in 0u8..16 {
            let bytes = [
                seed,
                mode,
                seed.wrapping_mul(37),
                seed ^ 0xA5,
                b'{',
                b'"',
                b'x',
                b'"',
                b':',
                b'1',
                b'}',
            ];
            let _ = client_control_arb::fuzz_client_control_bytes(&bytes);
        }
    }
    let _ = client_control_arb::fuzz_client_control_bytes(&[]);
}
