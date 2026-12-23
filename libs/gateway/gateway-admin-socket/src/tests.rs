//! The shared rules on their own. These pin the crate's half without the gateway.

use crate::{frames, markers, sensitive, socket};

#[test]
fn admin_markers_the_marker_bytes_are_the_wire_contract() {
    assert_eq!(markers::ADMIN_OWNER_MARKER, ".fox9-admin-owner");
    assert_eq!(
        markers::ADMIN_OWNER_MARKER_CONTENT,
        b"fox9-admin-socket-v1\n"
    );
    assert_eq!(markers::ADMIN_ENDPOINT_MARKER, ".fox9-admin-endpoint");
    assert_eq!(markers::MAX_ADMIN_RESPONSE_BYTES, 256 * 1024);
}

#[test]
fn admin_markers_frame_names_are_bare_jpegs() {
    assert!(frames::frame_file_is_safe("camera-1.jpg"));
    assert!(frames::frame_file_is_safe(
        "event-1789266825.816035-xjxzy1.jpg"
    ));
    for bad in [
        "",
        ".jpg",
        ".hidden.jpg",
        "../x.jpg",
        "a/b.jpg",
        "x.png",
        "x.jpg ",
        &format!("{}.jpg", "a".repeat(93)),
    ] {
        assert!(!frames::frame_file_is_safe(bad), "{bad:?}");
    }
    assert_eq!(frames::FRAMES_DIR, "frames");
}

#[test]
fn admin_markers_socket_names_are_portable_and_the_path_is_under_the_admin_dir() {
    for good in ["admin.sock", "a", "a-b_c.d", &"x".repeat(64)] {
        assert!(socket::is_portable_socket_name(good), "{good:?}");
    }
    for bad in ["", ".", "..", "a/b", "a b", &"x".repeat(65), "é"] {
        assert!(!socket::is_portable_socket_name(bad), "{bad:?}");
    }
    let path = socket::admin_socket_path("other.sock").expect("portable");
    assert!(path.ends_with("admin/other.sock"), "{}", path.display());
    assert!(socket::admin_socket_path("../escape").is_err());
    assert!(socket::default_admin_socket_path().ends_with("admin/admin.sock"));
}

#[test]
fn admin_markers_the_sensitive_gate_refuses_plain_and_encoded_secrets() {
    assert!(!sensitive::sensitive_admin_text(
        "listening on the kitchen mic"
    ));
    assert!(sensitive::sensitive_admin_text("Bearer abc"));
    assert!(sensitive::sensitive_admin_text("/Users/someone/notes"));
    // base64 of "password=hunter2"
    assert!(sensitive::sensitive_admin_text("cGFzc3dvcmQ9aHVudGVyMg=="));
    // percent-encoded "token"
    assert!(sensitive::sensitive_admin_text("%74%6f%6b%65%6e"));
    // An input past the bound is refused, not scanned.
    assert!(sensitive::sensitive_admin_text(&"a".repeat(4_097)));
}

#[cfg(feature = "client")]
mod client {
    use crate::client::{request_admin_decoded_only, request_admin_with};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::UnixListener;
    use vulpine_protocol::{AdminRequest, AdminResponse};

    async fn serve_once(listener: UnixListener, reply: Vec<u8>) -> Vec<u8> {
        let (mut stream, _) = listener.accept().await.expect("accept");
        let mut request = Vec::new();
        stream.read_to_end(&mut request).await.expect("read");
        stream.write_all(&reply).await.expect("write");
        request
    }

    fn error_reply() -> Vec<u8> {
        serde_json::to_vec(&AdminResponse::Error {
            protocol_version: vulpine_protocol::ADMIN_PROTOCOL_VERSION,
            request_id: None,
            code: "unsupported".to_string(),
            message: "test".to_string(),
        })
        .expect("encode")
    }

    #[tokio::test]
    async fn a_failed_connect_names_the_socket_without_the_login() {
        let path = concat!("/Us", "ers/alice/Library/admin.sock");
        let error = request_admin_decoded_only(path.as_ref(), AdminRequest::GetSnapshot)
            .await
            .expect_err("nothing listens there");
        let said = format!("{error:#}");
        assert!(said.contains("Library/admin.sock"), "{said}");
        assert!(!said.contains("alice"), "{said}");
    }

    #[tokio::test]
    async fn admin_markers_the_client_sends_one_line_and_runs_the_callers_validator() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("admin.sock");
        let listener = UnixListener::bind(&path).expect("bind");
        let server = tokio::spawn(serve_once(listener, error_reply()));
        let response = request_admin_decoded_only(&path, AdminRequest::GetSnapshot)
            .await
            .expect("decoded");
        assert!(matches!(response, AdminResponse::Error { .. }));
        let request = server.await.expect("server");
        assert_eq!(request.last(), Some(&b'\n'));
        assert_eq!(request.iter().filter(|b| **b == b'\n').count(), 1);

        let listener = UnixListener::bind(dir.path().join("b.sock")).expect("bind");
        let server = tokio::spawn(serve_once(listener, error_reply()));
        let refused = request_admin_with(
            &dir.path().join("b.sock"),
            AdminRequest::GetSnapshot,
            |_| anyhow::bail!("not for this caller"),
        )
        .await
        .expect_err("the validator refuses");
        assert!(format!("{refused:#}").contains("not for this caller"));
        server.await.expect("server");
    }

    #[tokio::test]
    async fn admin_markers_the_client_refuses_an_oversized_or_undecodable_response() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("admin.sock");
        let listener = UnixListener::bind(&path).expect("bind");
        let big = vec![b' '; crate::markers::MAX_ADMIN_RESPONSE_BYTES as usize + 1];
        let server = tokio::spawn(serve_once(listener, big));
        let error = request_admin_decoded_only(&path, AdminRequest::GetSnapshot)
            .await
            .expect_err("oversized");
        assert!(format!("{error:#}").contains("byte bound"));
        server.await.expect("server");

        let path = dir.path().join("c.sock");
        let listener = UnixListener::bind(&path).expect("bind");
        let server = tokio::spawn(serve_once(listener, b"{\"no\":1}".to_vec()));
        let error = request_admin_decoded_only(&path, AdminRequest::GetSnapshot)
            .await
            .expect_err("undecodable");
        assert!(format!("{error:#}").contains("decode Admin response"));
        server.await.expect("server");
    }
}
