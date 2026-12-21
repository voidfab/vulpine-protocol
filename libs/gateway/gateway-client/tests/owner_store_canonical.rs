//! `OwnerStore::load` compares canonical
//! gateway URLs, as the TypeScript reader does, so vulpine-observe's default
//! (`ws://127.0.0.1:8780`) finds the Glyph's export (`ws://127.0.0.1:8780/`).
//! Another host, port, path or scheme never does: a token goes only to the
//! gateway that admitted it. Every file is under a scratch folder in the
//! system temp folder; nothing dials.

#![cfg(unix)]

use std::path::{Path, PathBuf};

use vulpine_client::OwnerStore;
use vulpine_protocol::ClientOwnerReceipt;

fn receipt(generation: u32) -> ClientOwnerReceipt {
    ClientOwnerReceipt {
        owner_id: "glyph-owner".into(),
        resume_token: "glyph-token".into(),
        lease_generation: generation,
    }
}

/// Removes a scratch folder: one that is not there is fine, any other failure fails the test (a leftover store would
/// answer the next run's load).
fn clear(dir: &Path) {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => panic!("remove {}: {e}", dir.display()),
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "vulpine-client-canonical-{name}-{}",
        std::process::id()
    ));
    clear(&dir);
    dir
}

#[test]
fn a_bare_host_finds_the_receipt_its_slash_was_saved_under() {
    let root = scratch("slash");
    let store = OwnerStore::in_state_root(&root, "classic-glyph").unwrap();
    store.save("ws://127.0.0.1:8780/", &receipt(5)).unwrap();
    assert_eq!(store.load("ws://127.0.0.1:8780").unwrap(), Some(receipt(5)));
    assert_eq!(
        store.load("WS://127.0.0.1:8780/").unwrap(),
        Some(receipt(5))
    );
    store.save("ws://127.0.0.1:8780", &receipt(6)).unwrap();
    assert_eq!(
        store.load("ws://127.0.0.1:8780/").unwrap(),
        Some(receipt(6)),
        "and the other way round"
    );
    clear(&root);
}

#[test]
fn another_host_port_path_or_scheme_is_another_gateway() {
    let root = scratch("other");
    let store = OwnerStore::in_state_root(&root, "classic-glyph").unwrap();
    store.save("ws://127.0.0.1:8780/", &receipt(5)).unwrap();
    for other in [
        "ws://localhost:8780/",
        "ws://127.0.0.1:8781/",
        "ws://127.0.0.1:8780/voice",
        "wss://127.0.0.1:8780/",
        "ws://127.0.0.1:8780/?x=1",
    ] {
        assert_eq!(store.load(other).unwrap(), None, "{other}");
    }
    store.save("not a url", &receipt(7)).unwrap();
    assert_eq!(
        store.load("not a url").unwrap(),
        Some(receipt(7)),
        "a URL that is not ws(s) is compared as it is"
    );
    assert_eq!(store.load("not a url/").unwrap(), None);
    clear(&root);
}
