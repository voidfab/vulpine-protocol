//! The `decidectl` binary is the adapter — JSON lines
//! in, one outcome line per request out, the caller's id echoed, a bad line
//! answered with a typed error instead of ending the process.

use std::process::Stdio;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::process::Command;

fn golden(name: &str) -> Value {
    let path = format!(
        "{}/../../benchmarks/fixtures/decision.v1/golden/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

/// Answers every POST with the golden decision answer.
async fn fixture() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let body = golden("systemone-response").to_string();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let body = body.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                // Read the head and the declared body, then answer.
                loop {
                    let n = sock.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&buf).to_string();
                    if let Some(end) = text.find("\r\n\r\n") {
                        let len: usize = text[..end]
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        if buf.len() >= end + 4 + len {
                            break;
                        }
                    }
                }
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(reply.as_bytes()).await;
            });
        }
    });
    format!("http://{addr}/v1/systemone")
}

#[tokio::test]
async fn the_adapter_answers_each_line_and_echoes_its_id() {
    let url = fixture().await;
    let mut child = Command::new(env!("CARGO_BIN_EXE_decidectl"))
        .args([
            "--entry",
            &format!("lora={url}@jev-lora-r4"),
            "--deadline-ms",
            "2000",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let request = golden("systemone-request");
    let mut input = String::new();
    input.push_str(&json!({"id": "a", "request": request, "request_id": "turn-1"}).to_string());
    input.push('\n');
    input.push_str("{not json\n");
    input.push_str(&json!({"id": 7, "request": {"model": "x"}}).to_string());
    input.push('\n');
    stdin.write_all(input.as_bytes()).await.unwrap();
    drop(stdin);

    let mut out = Vec::new();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    while let Some(line) = lines.next_line().await.unwrap() {
        out.push(serde_json::from_str::<Value>(&line).unwrap());
    }
    assert!(child.wait().await.unwrap().success());
    // The first line is the start-up `/ready` read (follow-up),
    // before any answer.
    assert_eq!(out.len(), 4, "{out:?}");
    assert_eq!(out[0]["ready"][0]["entry"], "lora");
    assert_eq!(out[0]["ready"][0]["ready"], true);
    assert_eq!(out[0]["ready"][0]["status"], 200);

    let decided = out
        .iter()
        .find(|v| v["id"] == "a")
        .expect("line a answered");
    assert_eq!(decided["outcome"]["outcome"], "decided");
    assert_eq!(decided["outcome"]["entry"], "lora");
    assert_eq!(decided["outcome"]["answer"], golden("systemone-response"));
    assert!(decided["elapsed_ms"].is_u64());

    let bad = out.iter().filter(|v| v["error"] == "invalid_line").count();
    assert_eq!(bad, 2, "{out:?}");
    assert!(out
        .iter()
        .any(|v| v["id"] == 7 && v["error"] == "invalid_line"));
}

#[tokio::test]
async fn the_adapter_refuses_a_bad_command_line() {
    let status = Command::new(env!("CARGO_BIN_EXE_decidectl"))
        .args(["--entry", "lora=https://h/v1@m"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .unwrap();
    assert_eq!(status.code(), Some(2));
}
