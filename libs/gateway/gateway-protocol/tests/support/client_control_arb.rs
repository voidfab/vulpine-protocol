//! Structure-aware `ClientControl` generator for fuzzing and unit tests.
//! Builds JSON frames directly from `docs/contracts/schema/frontend.v5.schema.json` using arbitrary
//! fuzzer bytes, optionally mutating fields to reach deep variants and malformed edge cases.

#[path = "schema_gen.rs"]
mod schema_gen;

use std::sync::OnceLock;

use schema_gen::{Generator, Tape};
use serde_json::{Map, Value};
use vulpine_protocol::ClientControl;

const FRONTEND_SCHEMA_JSON: &str =
    include_str!("../../../../../docs/contracts/schema/frontend.v5.schema.json");

fn schema_root() -> &'static Value {
    static ROOT: OnceLock<Value> = OnceLock::new();
    ROOT.get_or_init(|| {
        serde_json::from_str(FRONTEND_SCHEMA_JSON).expect("frontend.v5.schema.json parses")
    })
}

fn client_variants() -> &'static [Value] {
    static VARIANTS: OnceLock<Vec<Value>> = OnceLock::new();
    VARIANTS.get_or_init(|| {
        let root = schema_root();
        let reference = root["x-vulpine"]["frames"]["client_to_gateway"]
            .as_str()
            .expect("x-vulpine.frames.client_to_gateway");
        let name = reference
            .strip_prefix("#/definitions/")
            .expect("client_to_gateway definition ref");
        root["definitions"][name]["oneOf"]
            .as_array()
            .expect("ClientControl oneOf variants")
            .clone()
    })
}

#[allow(dead_code)]
pub fn variant_count() -> usize {
    client_variants().len()
}

fn bytes_to_tape(bytes: &[u8]) -> Vec<u64> {
    let mut out = Vec::with_capacity(bytes.len() / 2 + 1);
    for chunk in bytes.chunks(2) {
        let lo = u64::from(chunk[0]);
        let hi = u64::from(*chunk.get(1).unwrap_or(&0));
        out.push(lo | (hi << 8));
    }
    out
}

fn splice_string(value: &mut Value, payload: &str, step: &mut usize) {
    match value {
        Value::String(s) => {
            if (*step).is_multiple_of(2) {
                *s = payload.to_owned();
            }
            *step += 1;
        }
        Value::Array(items) => {
            for item in items {
                splice_string(item, payload, step);
            }
        }
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                if k != "type" {
                    splice_string(v, payload, step);
                }
            }
        }
        _ => {}
    }
}

fn mutate_object(value: &mut Value, mode: u8, selector: usize, payload: &str) {
    let Some(map) = value.as_object_mut() else {
        return;
    };
    match mode % 5 {
        0 => {}
        1 => {
            let mut step = selector;
            splice_string(value, payload, &mut step);
        }
        2 => {
            let keys: Vec<String> = map.keys().filter(|k| *k != "type").cloned().collect();
            if !keys.is_empty() {
                let target = &keys[selector % keys.len()];
                if selector.is_multiple_of(2) {
                    map.remove(target);
                } else {
                    map.insert(target.clone(), Value::Null);
                }
            }
        }
        3 => {
            let mut extra = Map::new();
            extra.insert("nested".to_owned(), Value::String(payload.to_owned()));
            map.insert(
                if payload.is_empty() {
                    "extra".to_owned()
                } else {
                    payload.chars().take(24).collect()
                },
                if selector.is_multiple_of(2) {
                    Value::Object(extra)
                } else {
                    Value::String(payload.to_owned())
                },
            );
        }
        _ => {
            if let Some(kind) = map.get("type").cloned() {
                let mut minimal = Map::new();
                minimal.insert("type".to_owned(), kind);
                minimal.insert("payload".to_owned(), Value::String(payload.to_owned()));
                *map = minimal;
            }
        }
    }
}

/// Build a structured `ClientControl` JSON frame from arbitrary bytes:
/// byte 0 picks the variant, byte 1 picks the mutation mode (0 = clean schema instance),
/// the first half of the remainder feeds the schema choice tape, and the rest supplies a
/// lossy UTF-8 string for field-level mutations.
pub fn build_json(bytes: &[u8]) -> String {
    let variants = client_variants();
    let variant_idx = usize::from(*bytes.first().unwrap_or(&0)) % variants.len();
    let mode = *bytes.get(1).unwrap_or(&0);
    let rest = bytes.get(2..).unwrap_or(&[]);
    let split = rest.len().min(96) / 2;
    let tape_bytes = &rest[..split];
    let payload_bytes = &rest[split..];
    let tape_values = bytes_to_tape(tape_bytes);
    let mut tape = Tape::new(&tape_values);
    let generator = Generator::new(schema_root());
    let mut frame = generator.value(&variants[variant_idx], &mut tape, 0);
    let payload = String::from_utf8_lossy(payload_bytes);
    let selector = usize::from(*tape_bytes.first().unwrap_or(&0));
    mutate_object(&mut frame, mode, selector, &payload);
    serde_json::to_string(&frame).expect("generated JSON value serializes")
}

/// Serialize a structured frame from `bytes`, decode it as `ClientControl`, exercise
/// variant validators, and verify round-trip fidelity whenever decoding succeeds.
pub fn fuzz_client_control_bytes(bytes: &[u8]) -> Option<ClientControl> {
    let text = build_json(bytes);
    let frame = serde_json::from_str::<ClientControl>(&text).ok()?;
    if let ClientControl::PeerMessageSend(send) = &frame {
        let _ = (
            send.body.valid(),
            send.body.audio_bytes(),
            send.body.duration_ms(),
        );
        let _ = vulpine_protocol::peer_client_id_ok(&send.client_id);
    }
    let encoded = serde_json::to_string(&frame).expect("a decoded frame encodes");
    let back: ClientControl = serde_json::from_str(&encoded).expect("an encoded frame decodes");
    assert_eq!(back, frame, "the frame survives its own encoding");
    Some(frame)
}
