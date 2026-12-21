#![no_main]
//! A frame the gateway sends a client (every client reads it as a `ServerEvent`). Nothing panics,
//! and a frame that decodes survives its own encoding.

use libfuzzer_sys::fuzz_target;
use vulpine_protocol::ServerEvent;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let Ok(frame) = serde_json::from_str::<ServerEvent>(text) else {
        return;
    };
    let encoded = serde_json::to_string(&frame).expect("a decoded frame encodes");
    let back: ServerEvent = serde_json::from_str(&encoded).expect("an encoded frame decodes");
    assert_eq!(back, frame, "the frame survives its own encoding");
});
