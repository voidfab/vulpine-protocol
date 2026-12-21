//! Vigil's frontend kind is `vigil` on the wire, and a hello from a client built
//! before the rename, which still says the old word, reads as `vigil` for one release. No protocol version moved.

use serde_json::json;
use vulpine_protocol::{FrontendCapabilities, FrontendKind, PROTOCOL_VERSION};

fn hello_capabilities(kind: &str) -> FrontendCapabilities {
    serde_json::from_value(json!({
        "protocol_version": PROTOCOL_VERSION, "audio": null, "tools": [], "avatar_actions": [],
        "kind": kind, "role": "ui"
    }))
    .unwrap_or_else(|error| panic!("kind {kind}: {error}"))
}

#[test]
fn vigil_is_the_kind_and_the_wire_word() {
    assert_eq!(hello_capabilities("vigil").kind, FrontendKind::Vigil);
    assert_eq!(
        serde_json::to_value(FrontendKind::Vigil).unwrap(),
        json!("vigil")
    );
}

#[test]
fn the_old_word_reads_as_vigil_for_one_release_and_writes_back_as_vigil() {
    // legacy-id: the pre-rename wire word
    let old = hello_capabilities("codec");
    assert_eq!(old.kind, FrontendKind::Vigil);
    assert_eq!(serde_json::to_value(old.kind).unwrap(), json!("vigil"));
}

#[test]
fn a_word_outside_the_closed_set_is_still_refused() {
    let refused = serde_json::from_value::<FrontendKind>(json!("codex"));
    assert!(refused.is_err());
}
