//! The gateway's Admin socket renames every response key the sensitive-text gate
//! refuses (`redacted-id-N`) and blanks every such non-prose value (`[redacted]`), after the response
//! validated. A field named `token` or `output_tokens`, or an enum value `..._first_token`, therefore
//! never reaches an Admin shell, which then fails the whole tab ("missing field", "unknown variant").
//! This guard walks every generated binding reachable from `AdminResponse.ts` (the ts-rs output)
//! and asks the same gate about each key and
//! each string literal, so the next such name fails here, not on a user's screen.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::sensitive::sensitive_plain_admin_text;

fn generated_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../gateway-protocol-ts/src/generated")
}

/// The modules one binding imports, relative to it (`import type { X } from "./X";` gives `./X`,
/// `... from "./serde_json/JsonValue"` gives that path).
fn imports(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| line.starts_with("import type {"))
        .filter_map(|line| line.split_once("from \"").map(|(_, rest)| rest))
        .filter_map(|rest| rest.split_once('"').map(|(module, _)| module.to_string()))
        .collect()
}

/// The binding's declaration without its comments and imports.
fn body(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        rest = rest[start..]
            .split_once("*/")
            .map_or("", |(_, after)| after);
    }
    out.push_str(rest);
    out.lines()
        .filter(|line| !line.starts_with("import ") && !line.starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Object keys (`name:` or `name?:`) and string literals (`"text"`) in a declaration.
fn keys_and_literals(body: &str) -> (Vec<String>, Vec<String>) {
    let chars: Vec<char> = body.chars().collect();
    let (mut keys, mut literals) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            let end = chars[i + 1..]
                .iter()
                .position(|&d| d == '"')
                .map_or(chars.len(), |p| i + 1 + p);
            literals.push(chars[i + 1..end.min(chars.len())].iter().collect());
            i = end + 1;
        } else if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let mut j = i;
            if chars.get(j) == Some(&'?') {
                j += 1;
            }
            while chars.get(j).is_some_and(|d| d.is_whitespace()) {
                j += 1;
            }
            if chars.get(j) == Some(&':') {
                keys.push(word);
            }
        } else {
            i += 1;
        }
    }
    (keys, literals)
}

/// `module` (`./X`, `../Y`, `./serde_json/JsonValue`) from the binding at `from` (both relative to the
/// generated folder, without `.ts`).
fn resolve(from: &str, module: &str) -> String {
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for part in module.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts.pop();
            }
            name => parts.push(name),
        }
    }
    parts.join("/")
}

/// Every key and literal the socket's gate would rename or blank, as `Type.key` / `Type "literal"`.
fn refused_names(root: &str) -> (usize, Vec<String>) {
    let dir = generated_dir();
    let mut seen = BTreeSet::new();
    let mut todo = vec![root.to_string()];
    let mut refused = Vec::new();
    while let Some(name) = todo.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        let path = dir.join(format!("{name}.ts"));
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        todo.extend(imports(&text).iter().map(|module| resolve(&name, module)));
        let (keys, literals) = keys_and_literals(&body(&text));
        for key in keys {
            if sensitive_plain_admin_text(&key.to_ascii_lowercase()) {
                refused.push(format!("{name}.{key}"));
            }
        }
        for literal in literals {
            if sensitive_plain_admin_text(&literal.to_ascii_lowercase()) {
                refused.push(format!("{name} \"{literal}\""));
            }
        }
    }
    refused.sort();
    refused.dedup();
    (seen.len(), refused)
}

#[test]
fn the_parser_reads_keys_literals_and_imports() {
    let text = "import type { A } from \"./A\";\nimport type { B } from \"./B\";\n\n/**\n * a: not a key\n */\nexport type X = { a: A, b?: B | null, \"c\": string, d: { [key in string]?: number }, kind: \"on\" | \"off_token\", };";
    assert_eq!(imports(text), vec!["./A", "./B"]);
    assert_eq!(
        resolve("AdminFleetSnapshot", "./AdminAwayDoctor"),
        "AdminAwayDoctor"
    );
    assert_eq!(
        resolve("X", "./serde_json/JsonValue"),
        "serde_json/JsonValue"
    );
    assert_eq!(resolve("serde_json/JsonValue", "../X"), "X");
    let (keys, literals) = keys_and_literals(&body(text));
    assert_eq!(keys, vec!["a", "b", "d", "kind"]);
    assert_eq!(literals, vec!["c", "on", "off_token"]);
}

/// Before the names were changed this listed `AdminAwayDoctor.token`,
/// `AdminPiSpendSession.output_tokens`, `AdminToolToggle.prefill_tokens`,
/// `AdminToolToggleLoadout.prefill_tokens` / `prefill_tokens_saved` and the two
/// `AdminLatencyStage` first-token values.
#[test]
fn no_admin_response_name_is_one_the_socket_sanitizer_rewrites() {
    let (types, refused) = refused_names("AdminResponse");
    assert!(types > 100, "the walk reached {types} bindings");
    assert!(
        refused.is_empty(),
        "the Admin socket's sanitizer would alias or blank these (rename them on the wire): {refused:?}"
    );
}
