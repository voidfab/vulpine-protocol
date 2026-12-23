//! `vulpine tool index --write` registers a folder as `local` unless it is told otherwise, so the tools policy's
//! origin rule holds for a tool nobody shipped.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Stdio;

use serde_json::Value;
use vulpine_cli::runner::spawn_serialized;

#[path = "support/isolated.rs"]
mod isolated;

fn vulpine(home: &Path, args: &[&str]) -> (i32, Value, String) {
    let mut cmd = isolated::command(isolated::VULPINE, home);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = spawn_serialized(|| cmd.spawn()).unwrap();
    let out = child.wait_with_output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        serde_json::from_slice(&out.stdout).unwrap_or(Value::Null),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn origins(index: &Path) -> Vec<String> {
    let doc: Value = serde_json::from_str(&fs::read_to_string(index).unwrap()).unwrap();
    doc["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["origin"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_folder_registers_as_local_and_the_policy_refuses_it_until_it_is_enabled() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let index = home.join("tool-index.json");
    let policy = home.join("tools.toml");
    fs::write(&policy, "schema = \"vulpine.tools-policy.v1\"\n").unwrap();
    // A copy of the fixture tool with its program executable: the fixture itself is only ever hashed.
    let from =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tool_index/tools/fix_cli");
    let tools = home.join("tools");
    let program = tools.join("fix_cli/bin/fix_cli.sh");
    fs::create_dir_all(program.parent().unwrap()).unwrap();
    fs::copy(from.join("tool.toml"), tools.join("fix_cli/tool.toml")).unwrap();
    fs::copy(from.join("bin/fix_cli.sh"), &program).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let (tools, index_arg) = (tools.to_str().unwrap(), index.to_str().unwrap());

    let write = ["tool", "index", "--write", index_arg, "--tools", tools];
    let (code, doc, stderr) = vulpine(home, &write);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(doc["origin"], "local");
    let found = origins(&index);
    assert!(
        !found.is_empty() && found.iter().all(|o| o == "local"),
        "{found:?}"
    );

    let run = [
        "tool",
        "run",
        "fix_cli",
        "list",
        "--index",
        index_arg,
        "--policy",
        policy.to_str().unwrap(),
    ];
    let (code, doc, _) = vulpine(home, &run);
    assert_eq!(code, 1);
    assert_eq!(doc["error"]["reason"], "origin_not_allowed", "{doc}");

    // Enabled by name, the same local tool runs.
    let policy_arg = policy.to_str().unwrap();
    let enable = ["tool", "enable", "fix_cli", "--policy", policy_arg];
    let (code, _, stderr) = vulpine(home, &enable);
    assert_eq!(code, 0, "{stderr}");
    let (code, doc, stderr) = vulpine(home, &run);
    assert_eq!(code, 0, "{doc} {stderr}");
    assert_eq!(doc["ok"], true, "{doc}");

    // Said out loud, the old default is still there, and going back from it is told.
    let mut bundled = write.to_vec();
    bundled.extend(["--origin", "bundled"]);
    let (code, doc, stderr) = vulpine(home, &bundled);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(doc["origin"], "bundled");
    assert!(origins(&index).iter().all(|o| o == "bundled"));
    let (code, _, stderr) = vulpine(home, &write);
    assert_eq!(code, 0);
    assert!(stderr.contains("--origin bundled"), "{stderr}");
}
