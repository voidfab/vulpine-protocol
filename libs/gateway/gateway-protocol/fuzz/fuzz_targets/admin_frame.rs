#![no_main]
//! The Admin's owner-socket frames (the first byte picks a request the gateway reads or a
//! response the Admin reads). Nothing panics, and a frame that decodes survives its own encoding.

use libfuzzer_sys::fuzz_target;
use vulpine_protocol::{AdminRequest, AdminResponse};

fuzz_target!(|data: &[u8]| {
    let Some((&pick, rest)) = data.split_first() else {
        return;
    };
    let Ok(text) = std::str::from_utf8(rest) else {
        return;
    };
    if pick % 2 == 0 {
        if let Ok(request) = serde_json::from_str::<AdminRequest>(text) {
            let encoded = serde_json::to_string(&request).expect("a decoded request encodes");
            let back: AdminRequest =
                serde_json::from_str(&encoded).expect("an encoded request decodes");
            assert_eq!(back, request, "the request survives its own encoding");
        }
    } else if let Ok(response) = serde_json::from_str::<AdminResponse>(text) {
        let encoded = serde_json::to_string(&response).expect("a decoded response encodes");
        let back: AdminResponse =
            serde_json::from_str(&encoded).expect("an encoded response decodes");
        assert_eq!(back, response, "the response survives its own encoding");
    }
});
