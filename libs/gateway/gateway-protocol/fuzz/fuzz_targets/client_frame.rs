#![no_main]
//! A text frame a client sends the gateway (`ws/connection/text.rs` reads it with
//! `serde_json::from_str::<ClientControl>`). Nothing panics, and a frame that decodes survives its own encoding.

use libfuzzer_sys::fuzz_target;
use vulpine_protocol::ClientControl;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let Ok(frame) = serde_json::from_str::<ClientControl>(text) else {
        return;
    };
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
});
