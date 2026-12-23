//! `vulpine mcp serve`: the MCP stdio door over the tool index and tools policy.
//!
//! Spawns the real `vulpine` binary (serialized through `runner::spawn_serialized`) against temp tool fixtures
//! and `tests/fixtures/tool_index/` + `tests/fixtures/tool_policy/`.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};

use serde_json::{json, Value};
use vulpine_cli::runner::{file_digest, spawn_serialized};
use vulpine_cli::tool_index::{build_index, write_index, WriteOptions};

#[path = "support/isolated.rs"]
mod isolated;

const PLANTCTL: &str = r#"#!/bin/sh
read line
case "$line" in
  *'"action":"list"'*) echo '{"ok":true,"data":{"count":2,"plants":["fern","ivy"]}}' ;;
  *'"action":"get"'*)
    case "$line" in
      *'"plant":"fern"'*) echo '{"ok":true,"data":{"plant":"fern","moisture":62}}' ;;
      *) echo '{"ok":false,"error":{"code":"unknown_plant","hint":"Name a plant from list."}}' ;;
    esac
    ;;
  *) echo '{"ok":false,"error":{"code":"unknown_action","hint":"Use list or get."}}' ;;
esac
"#;

const SINGLECTL: &str = r#"#!/bin/sh
read line
echo '{"ok":true,"data":{"ping":true}}'
"#;

fn plant_manifest(digest: &str) -> String {
    format!(
        r#"schema = "vulpine.tool.v1"
name = "plant_fixture"
version = "1.0.0"
purpose = "Soil moisture of the fixture plants"
latency_budget_ms = 800

[errors]
codes = ["unknown_plant"]

[receipt]
fields = ["count"]

[handler]
kind = "cli"
exec = "bin/plantctl"
timeout_ms = 2000
env = ["PATH"]
digest = "{digest}"

[actions.list]
summary = "every plant"
approval = "free"

[actions.get]
summary = "one plant"
approval = "free"
args.plant = {{ type = "string", required = true, max = 40 }}
"#
    )
}

fn single_manifest(digest: &str) -> String {
    format!(
        r#"schema = "vulpine.tool.v1"
name = "single_fixture"
version = "1.0.0"
purpose = "Ping the single-action fixture"
latency_budget_ms = 800

[handler]
kind = "cli"
exec = "bin/singlectl"
timeout_ms = 2000
env = []
digest = "{digest}"

[actions.list]
summary = "ping once"
approval = "free"
"#
    )
}

struct Registered {
    tmp: tempfile::TempDir,
    plant_exec: PathBuf,
    index: PathBuf,
}

fn registered_plants() -> Registered {
    let tmp = tempfile::tempdir().unwrap();
    let plant_dir = tmp.path().join("tools/plant_fixture");
    let plant_exec = plant_dir.join("bin/plantctl");
    fs::create_dir_all(plant_exec.parent().unwrap()).unwrap();
    fs::write(&plant_exec, PLANTCTL).unwrap();
    fs::set_permissions(&plant_exec, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(
        plant_dir.join("tool.toml"),
        plant_manifest(&file_digest(&plant_exec).unwrap()),
    )
    .unwrap();

    let single_dir = tmp.path().join("tools/single_fixture");
    let single_exec = single_dir.join("bin/singlectl");
    fs::create_dir_all(single_exec.parent().unwrap()).unwrap();
    fs::write(&single_exec, SINGLECTL).unwrap();
    fs::set_permissions(&single_exec, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(
        single_dir.join("tool.toml"),
        single_manifest(&file_digest(&single_exec).unwrap()),
    )
    .unwrap();

    let built = build_index(
        &WriteOptions {
            tools_dir: tmp.path().join("tools"),
            catalog: None,
            origin: "local".into(),
            signer: "none".into(),
            installed_by: "cli".into(),
            now: "2026-11-02T20:00:00Z".into(),
        },
        None,
    )
    .unwrap();
    assert!(built.skipped.is_empty(), "{:?}", built.skipped);
    let index = tmp.path().join("cfg/tool-index.json");
    write_index(&index, &built.index).unwrap();
    Registered {
        tmp,
        plant_exec,
        index,
    }
}

fn fixture_index() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tool_index/index.json")
}

fn fixture_policy() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tool_policy/tools.toml")
}

fn spawn_vulpine(home: &Path, args: &[&str], envs: &[(&str, &str)]) -> Child {
    let mut cmd = isolated::command(isolated::VULPINE, home);
    cmd.args(args)
        .env("VULPINE_BUN", "/nonexistent/bun")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    spawn_serialized(|| cmd.spawn()).unwrap()
}

fn exchange(args: &[&str], envs: &[(&str, &str)], requests: &[Value]) -> (i32, Vec<Value>, String) {
    let home = tempfile::tempdir().unwrap();
    let mut child = spawn_vulpine(home.path(), args, envs);
    {
        let mut stdin = child.stdin.take().unwrap();
        for req in requests {
            writeln!(stdin, "{}", req).unwrap();
        }
        stdin.flush().unwrap();
    }
    let out = child.wait_with_output().unwrap();
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let responses: Vec<Value> = stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("bad JSON line {l:?}: {e}")))
        .collect();
    (code, responses, stderr)
}

#[test]
fn switch_off_fails_closed_with_door_disabled_and_unknown_verb_exits_64() {
    let (code, responses, stderr) = exchange(
        &[
            "mcp",
            "serve",
            "--index",
            fixture_index().to_str().unwrap(),
            "--json",
        ],
        &[],
        &[],
    );
    assert_eq!(code, 1, "{stderr}");
    assert_eq!(responses.len(), 1);
    assert_eq!(responses[0]["ok"], false);
    assert_eq!(responses[0]["error"]["code"], "refused");
    assert_eq!(responses[0]["error"]["reason"], "door_disabled");

    // Non-"1" env values also fail closed.
    let (code, responses, _) = exchange(
        &["mcp", "serve", "--json"],
        &[("VULPINE_MCP_DOOR", "0")],
        &[],
    );
    assert_eq!(code, 1);
    assert_eq!(responses[0]["error"]["reason"], "door_disabled");

    // Unknown verb exits 64.
    let (code, _, stderr) = exchange(&["mcp", "bogus"], &[], &[]);
    assert_eq!(code, 64, "{stderr}");
    let (code, _, stderr) = exchange(&["mcp"], &[], &[]);
    assert_eq!(code, 64, "{stderr}");
}

#[test]
fn initialize_and_tools_list_match_enabled_available_mcp_door_tools() {
    let session = [
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": {"name": "test-client", "version": "1.0"}
            }
        }),
        // Notification without id -> must produce no response.
        json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }),
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        }),
    ];

    // With fixture policy: fix_cli is disabled and doors.mcp = ["fix_ok"].
    let (code, responses, stderr) = exchange(
        &[
            "mcp",
            "serve",
            "--enable",
            "--index",
            fixture_index().to_str().unwrap(),
            "--policy",
            fixture_policy().to_str().unwrap(),
        ],
        &[],
        &session,
    );
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(
        responses.len(),
        2,
        "notification produced a response: {responses:?}"
    );

    let init = &responses[0];
    assert_eq!(init["jsonrpc"], "2.0");
    assert_eq!(init["id"], 1);
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(init["result"]["capabilities"]["tools"], json!({}));
    assert_eq!(init["result"]["serverInfo"]["name"], "vulpine-mcp");
    assert!(init["result"]["serverInfo"]["version"].is_string());

    let listed = &responses[1]["result"]["tools"];
    let names: Vec<&str> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["fix_ok"]);
    assert_eq!(listed[0]["inputSchema"]["required"], json!(["action"]));
    assert_eq!(
        listed[0]["inputSchema"]["properties"]["action"]["enum"],
        json!(["list"])
    );

    // With no policy file (absent policy) and VULPINE_MCP_DOOR=1: both available mcp-door tools appear,
    // while brain_fix (requires gateway / gateway-only), fix_drift (hash mismatch), and fix_gone (missing) do not.
    let tmp = tempfile::tempdir().unwrap();
    let absent_policy = tmp.path().join("absent-tools.toml");
    let (code, responses, stderr) = exchange(
        &[
            "mcp",
            "serve",
            "--index",
            fixture_index().to_str().unwrap(),
            "--policy",
            absent_policy.to_str().unwrap(),
        ],
        &[("VULPINE_MCP_DOOR", "1")],
        &session,
    );
    assert_eq!(code, 0, "{stderr}");
    let names: Vec<&str> = responses[1]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["fix_cli", "fix_ok"]);
}

#[test]
fn tools_call_invokes_cli_tool_writes_mcp_receipt_and_returns_envelope_data() {
    let r = registered_plants();
    let policy = r.tmp.path().join("cfg/tools.toml");
    let receipts = r.tmp.path().join("state/tool-receipts.jsonl");
    // Policy allows local origin (absent policy allows all origins).
    let reqs = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26"}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "plant_fixture",
                "arguments": {"action": "list", "args": {}}
            }
        }),
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "plant_fixture",
                "arguments": {"action": "get", "args": {"plant": "oak"}}
            }
        }),
        // Single-action tool with omitted action defaults cleanly to its single action.
        json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "single_fixture",
                "arguments": {}
            }
        }),
    ];
    let (code, responses, stderr) = exchange(
        &[
            "mcp",
            "serve",
            "--enable",
            "--index",
            r.index.to_str().unwrap(),
            "--policy",
            policy.to_str().unwrap(),
            "--receipts",
            receipts.to_str().unwrap(),
        ],
        &[],
        &reqs,
    );
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(responses.len(), 5);

    let ok_call = &responses[2]["result"];
    assert_eq!(ok_call["isError"], false);
    let text_env: Value =
        serde_json::from_str(ok_call["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(ok_call["structuredContent"], text_env);
    assert_eq!(ok_call["structuredContent"]["ok"], true);
    assert_eq!(ok_call["structuredContent"]["data"]["count"], 2);
    assert_eq!(
        ok_call["structuredContent"]["receipt"]["fields"]["origin"],
        "mcp"
    );
    assert_eq!(
        ok_call["structuredContent"]["receipt"]["fields"]["count"],
        2
    );

    let tool_err = &responses[3]["result"];
    assert_eq!(tool_err["isError"], true);
    assert_eq!(tool_err["structuredContent"]["ok"], false);
    assert_eq!(
        tool_err["structuredContent"]["error"]["code"],
        "unknown_plant"
    );
    assert_eq!(
        tool_err["structuredContent"]["receipt"]["fields"]["origin"],
        "mcp"
    );

    let single_call = &responses[4]["result"];
    assert_eq!(single_call["isError"], false);
    assert_eq!(single_call["structuredContent"]["data"]["ping"], true);
    assert_eq!(
        single_call["structuredContent"]["receipt"]["action"],
        "list"
    );
    assert_eq!(
        single_call["structuredContent"]["receipt"]["fields"]["origin"],
        "mcp"
    );

    let rows: Vec<Value> = fs::read_to_string(&receipts)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(rows.len(), 3);
    for row in &rows {
        assert_eq!(row["fields"]["origin"], "mcp");
    }
}

#[test]
fn tools_call_refuses_policy_denied_tampered_unsupported_and_unknown_tools() {
    let r = registered_plants();
    let policy = r.tmp.path().join("cfg/tools.toml");
    // Policy allows local, but disables single_fixture and omits plant_fixture from doors.mcp?
    // Test: disable single_fixture, allow plant_fixture, and test fixture_index too.
    fs::write(
        &policy,
        "schema = \"vulpine.tools-policy.v1\"\nallowed_origins = [\"bundled\", \"pack\", \"local\"]\ndisabled = [\"single_fixture\"]\n",
    )
    .unwrap();

    // Tamper plantctl AFTER startup (between the list and the call) to verify live hash check!
    let home = tempfile::tempdir().unwrap();
    let mut child = spawn_vulpine(
        home.path(),
        &[
            "mcp",
            "serve",
            "--enable",
            "--index",
            r.index.to_str().unwrap(),
            "--policy",
            policy.to_str().unwrap(),
        ],
        &[],
    );
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());

    let mut send_recv = |req: Value| -> Value {
        writeln!(stdin, "{req}").unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    };

    let listed = send_recv(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}));
    let names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["plant_fixture"]);

    // Tamper plantctl on disk now.
    fs::write(&r.plant_exec, format!("{PLANTCTL}\n# tampered\n")).unwrap();

    let tampered = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {"name": "plant_fixture", "arguments": {"action": "list"}}
    }));
    assert_eq!(tampered["result"]["isError"], true);
    assert_eq!(
        tampered["result"]["structuredContent"]["error"]["code"],
        "unavailable"
    );
    assert_eq!(
        tampered["result"]["structuredContent"]["error"]["reason"],
        "sha256_mismatch"
    );

    let denied = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {"name": "single_fixture", "arguments": {"action": "list"}}
    }));
    assert_eq!(denied["result"]["isError"], true);
    assert_eq!(
        denied["result"]["structuredContent"]["error"]["code"],
        "refused"
    );
    assert_eq!(
        denied["result"]["structuredContent"]["error"]["reason"],
        "tool_disabled"
    );

    let unknown = send_recv(json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {"name": "does_not_exist", "arguments": {"action": "list"}}
    }));
    assert_eq!(unknown["result"]["isError"], true);
    assert_eq!(
        unknown["result"]["structuredContent"]["error"]["code"],
        "refused"
    );
    assert_eq!(
        unknown["result"]["structuredContent"]["error"]["reason"],
        "not_registered"
    );

    drop(stdin);
    assert_eq!(child.wait().unwrap().code(), Some(0));

    // Also verify non-cli handler (fix_ok, pi_extension) returns handler_unsupported.
    let (code, responses, stderr) = exchange(
        &[
            "mcp",
            "serve",
            "--enable",
            "--index",
            fixture_index().to_str().unwrap(),
            "--policy",
            fixture_policy().to_str().unwrap(),
        ],
        &[],
        &[json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {"name": "fix_ok", "arguments": {"action": "list"}}
        })],
    );
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(responses[0]["result"]["isError"], true);
    assert_eq!(
        responses[0]["result"]["structuredContent"]["error"]["code"],
        "refused"
    );
    assert_eq!(
        responses[0]["result"]["structuredContent"]["error"]["reason"],
        "handler_unsupported"
    );
}

#[test]
fn mcp_serve_rejects_oversized_line_and_recovers() {
    let huge = format!("{}\n", "x".repeat(4 * 1024 * 1024 + 64));
    let init = json!({"jsonrpc": "2.0", "id": 2, "method": "initialize", "params": {}});
    let input = format!("{huge}{init}\n");
    let env = vulpine_cli::mcp_serve::McpEnv {
        tty: false,
        mcp_door: Some("1".into()),
        policy: None,
        path_var: None,
    };
    let argv: Vec<String> = [
        "serve",
        "--index",
        fixture_index().to_str().unwrap(),
        "--policy",
        fixture_policy().to_str().unwrap(),
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let mut out = Vec::new();
    let outcome = vulpine_cli::mcp_serve::run_with_stdio(
        &argv,
        &env,
        std::io::Cursor::new(input.into_bytes()),
        &mut out,
    );
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let lines: Vec<Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["error"]["code"], -32600);
    assert_eq!(lines[1]["id"], 2);
    assert!(lines[1]["result"]["serverInfo"]["name"].is_string());
}

#[test]
fn initialize_answers_a_protocol_version_the_door_speaks() {
    let dir = tempfile::tempdir().unwrap();
    let options = vulpine_cli::mcp_serve::McpOptions {
        index: dir.path().join("tool-index.json"),
        policy: None,
        receipts: None,
        path_var: None,
    };
    for (asked, answered) in [
        ("2024-11-05", "2024-11-05"),
        ("2025-06-18", "2025-06-18"),
        (
            "2099-01-01",
            vulpine_cli::mcp_serve::DEFAULT_PROTOCOL_VERSION,
        ),
        ("", vulpine_cli::mcp_serve::DEFAULT_PROTOCOL_VERSION),
    ] {
        let line = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": asked}});
        let reply = vulpine_cli::mcp_serve::handle_message(&options, &line).unwrap();
        assert_eq!(reply["result"]["protocolVersion"], answered, "{asked:?}");
    }
}
