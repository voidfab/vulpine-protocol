#![no_main]
//! Structure-aware `ClientControl` fuzz target. Uses `libfuzzer_sys::arbitrary`
//! to build schema-derived frames serialized to JSON and feeds them into `ClientControl` decoding
//! and round-trip checks so deep variants are reached immediately without byte-level guessing.

#[path = "../../tests/support/client_control_arb.rs"]
mod client_control_arb;

use libfuzzer_sys::arbitrary::{self, Arbitrary, Unstructured};
use libfuzzer_sys::fuzz_target;

#[derive(Debug)]
struct StructuredClientInput {
    variant: u8,
    mode: u8,
    body: Vec<u8>,
}

impl<'a> Arbitrary<'a> for StructuredClientInput {
    fn arbitrary(u: &mut Unstructured<'a>) -> arbitrary::Result<Self> {
        let variant = u.arbitrary()?;
        let mode = u.arbitrary()?;
        let len = u.int_in_range(0..=512)?;
        let body = u.bytes(len)?.to_vec();
        Ok(Self {
            variant,
            mode,
            body,
        })
    }
}

fuzz_target!(|input: StructuredClientInput| {
    let mut bytes = Vec::with_capacity(input.body.len() + 2);
    bytes.push(input.variant);
    bytes.push(input.mode);
    bytes.extend_from_slice(&input.body);
    let _ = client_control_arb::fuzz_client_control_bytes(&bytes);
});
