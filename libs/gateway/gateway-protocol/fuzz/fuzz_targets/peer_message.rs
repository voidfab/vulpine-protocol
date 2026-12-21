#![no_main]
//! Peer messages on their own (the first byte picks the shape: send, message, ack,
//! receipt), with the body's bounds read the way the gateway reads them.

use libfuzzer_sys::fuzz_target;
use serde::de::DeserializeOwned;
use serde::Serialize;
use vulpine_protocol::{
    PeerMessage, PeerMessageAck, PeerMessageBody, PeerMessageReceipt, PeerMessageSend,
};

fn round_trip<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(
    text: &str,
) -> Option<T> {
    let value: T = serde_json::from_str(text).ok()?;
    let encoded = serde_json::to_string(&value).expect("a decoded message encodes");
    let back: T = serde_json::from_str(&encoded).expect("an encoded message decodes");
    assert_eq!(back, value, "the message survives its own encoding");
    Some(value)
}

fn bounds(body: &PeerMessageBody) {
    let valid = body.valid();
    let bytes = body.audio_bytes();
    if valid {
        if let Some(ms) = body.duration_ms() {
            assert!(
                ms > 0 && bytes > 0,
                "a valid voice note has audio and a length"
            );
        }
    }
    let _ = body.kind_word();
}

fuzz_target!(|data: &[u8]| {
    let Some((&pick, rest)) = data.split_first() else {
        return;
    };
    let Ok(text) = std::str::from_utf8(rest) else {
        return;
    };
    match pick % 4 {
        0 => {
            if let Some(send) = round_trip::<PeerMessageSend>(text) {
                bounds(&send.body);
                let _ = vulpine_protocol::peer_client_id_ok(&send.client_id);
            }
        }
        1 => {
            if let Some(message) = round_trip::<PeerMessage>(text) {
                bounds(&message.body);
            }
        }
        2 => {
            let _ = round_trip::<PeerMessageAck>(text);
        }
        _ => {
            let _ = round_trip::<PeerMessageReceipt>(text);
        }
    }
});
