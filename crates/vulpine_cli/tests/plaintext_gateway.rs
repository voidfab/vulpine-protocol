//! `vulpine messages send|inbox` to a gateway on another machine: `wss://` dials, and `ws://` says once that nothing
//! on the way is encrypted, then goes on. Every address here is this machine's loopback or a name that never resolves.

use std::process::Stdio;

use vulpine_cli::runner::spawn_serialized;

#[path = "support/isolated.rs"]
mod isolated;

const WARNING: &str = "is not encrypted";

/// `inbox` against `url`: its exit code and stderr.
fn inbox(url: &str) -> (i32, String) {
    let home = tempfile::tempdir().unwrap();
    let mut cmd = isolated::command(isolated::VULPINE, home.path());
    cmd.args(["messages", "inbox", "--timeout", "1", "--gateway", url])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let child = spawn_serialized(|| cmd.spawn()).unwrap();
    let out = child.wait_with_output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn an_encrypted_gateway_url_is_dialed_and_not_warned_about() {
    // Port 9 on loopback: nothing listens there, so the dial itself fails (2), not the URL (64).
    let (code, stderr) = inbox("wss://127.0.0.1:9");
    assert_eq!(code, 2, "{stderr}");
    assert!(stderr.contains("no bind within"), "{stderr}");
    assert!(!stderr.contains(WARNING), "{stderr}");
}

#[test]
fn a_plain_url_to_another_machine_warns_once_and_still_dials() {
    let (code, stderr) = inbox("ws://gateway.invalid:8780");
    assert_eq!(code, 2, "{stderr}");
    assert_eq!(stderr.matches(WARNING).count(), 1, "{stderr}");
    assert!(stderr.contains("session token"), "{stderr}");
    assert!(stderr.contains("no bind within"), "{stderr}");
}

#[test]
fn a_plain_url_to_this_machine_is_quiet() {
    for url in ["ws://127.0.0.1:9", "ws://localhost:9", "ws://[::1]:9"] {
        let (code, stderr) = inbox(url);
        assert_eq!(code, 2, "{stderr}");
        assert!(!stderr.contains(WARNING), "{url}: {stderr}");
    }
}
