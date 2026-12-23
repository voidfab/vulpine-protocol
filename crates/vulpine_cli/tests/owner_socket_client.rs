//! The pack and messages verbs reach the gateway's owner socket through admin_socket's client
//! (`admin_markers::client`), so the crate needs no Admin crate for them.

use std::fs;
use std::path::Path;

#[test]
fn the_gateway_verbs_name_no_admin_core_item() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for file in ["ext_pack_gateway.rs", "messages_verbs.rs"] {
        let text = fs::read_to_string(src.join(file)).expect("the verb's source");
        assert!(
            !text.contains("admin_core::"),
            "{file} reaches admin_core; the owner-socket client lives in admin_markers::client"
        );
    }
}
