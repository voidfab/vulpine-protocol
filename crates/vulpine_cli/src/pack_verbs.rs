//! `vulpine tool pack <dir>` and `vulpine tool verify <archive>` (tool-pack.v1): the argv side of
//! `pack.rs` and `pack_verify.rs`. JSON when stdout is not a terminal or `--json` is given, as every `vulpine tool`
//! verb. Exit codes: 0 built or verified, 1 a finding or a refusal, 2 I/O, 64 usage.

use std::path::PathBuf;

use crate::check::CheckOptions;
use crate::pack::{build_pack, PackError, PackOptions, PINNED_TEAM_ID};
use crate::pack_verify::{verify, IndexInputs, PinnedSigners, VerifyOptions};
use crate::tool_verbs::{Env, Outcome};

pub const USAGE: &str = "usage: vulpine tool pack <dir> [--out <folder>] [--source-commit <sha>] [--url-base <url>] [--json]
       vulpine tool verify <archive> [--index <tools-index.json> --sig <file.sig> [--allowed-signers <file>]]
                           [--os darwin] [--arch arm64] [--team-id <id>] [--gateway-version <x.y.z>] [--json]

  pack builds <name>-<version>-<os>-<arch>.tar.gz from a folder with a pack.toml (tool-pack.v1):
  a tool pack must pass `vulpine tool check` first (it runs the folder's own code); pack.json lists every file by sha256; the
  same folder always gives the same bytes. It prints the tools-index entry CI signs into the index.
  verify runs every install-time check without installing or running anything: the index's SSH
  signature (ssh-keygen -Y verify, namespace vulpine-tools-index, against --allowed-signers; this
  build pins no index key, so without that file the signature is refused), the archive's sha256, every
  file's sha256, revoked, os and arch, the Team ID through codesign for each Mach-O, and the
  tool.toml lint. Without --index the index checks are skipped, and the first
  line says the pack is not authenticated (in the JSON, authenticated is false).
  Exit codes: 0 ok, 1 a finding or refusal, 2 I/O, 64 usage.";

fn usage(message: &str) -> Outcome {
    Outcome {
        code: 64,
        stdout: String::new(),
        stderr: format!("{message}\n{USAGE}\n"),
    }
}

fn printed(code: u8, json: bool, value: &serde_json::Value, text: String) -> Outcome {
    Outcome {
        code,
        stdout: if json { format!("{value}\n") } else { text },
        stderr: String::new(),
    }
}

/// The host's os and arch in the pack's words.
pub fn host_platform() -> (&'static str, &'static str) {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        other => other,
    };
    (os, arch)
}

/// Run `pack` or `verify` (`argv` after the verb).
pub fn run(verb: &str, argv: &[String], env: &Env, check: CheckOptions) -> Outcome {
    let mut positional = Vec::new();
    let mut flags: Vec<(String, String)> = Vec::new();
    let mut json = !env.tty;
    let mut it = argv.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--json" => json = true,
            // Everything after it is a path, never a flag.
            "--" => positional.extend(it.by_ref().map(PathBuf::from)),
            flag if flag.starts_with("--") => match it.next() {
                Some(value) => flags.push((flag.to_string(), value.clone())),
                None => return usage(&format!("{flag} needs a value")),
            },
            flag if flag.starts_with('-') => return usage(&format!("unknown flag {flag}")),
            path => positional.push(PathBuf::from(path)),
        }
    }
    let [target] = positional.as_slice() else {
        return usage(&format!(
            "vulpine tool {verb}: name one {}",
            if verb == "pack" { "folder" } else { "archive" }
        ));
    };
    let get = |name: &str| {
        flags
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    };
    let allowed: &[&str] = if verb == "pack" {
        &["--out", "--source-commit", "--url-base"]
    } else {
        &[
            "--index",
            "--sig",
            "--allowed-signers",
            "--os",
            "--arch",
            "--team-id",
            "--gateway-version",
        ]
    };
    if let Some((k, _)) = flags.iter().find(|(k, _)| !allowed.contains(&k.as_str())) {
        return usage(&format!("vulpine tool {verb}: unknown flag {k}"));
    }
    if verb == "pack" {
        let opts = PackOptions {
            out_dir: get("--out").map_or_else(|| PathBuf::from("."), PathBuf::from),
            source_commit: get("--source-commit"),
            url_base: get("--url-base"),
            check,
        };
        return match build_pack(target, &opts) {
            Ok(built) => {
                let text = format!(
                    "{}: built ({} bytes, {} files)\n  {}\n",
                    built.pack.archive_name(),
                    built.size,
                    built.pack.files.len(),
                    built.sha256
                );
                printed(0, json, &built.to_json(), text)
            }
            Err(e) => {
                let code = if matches!(e, PackError::Io(_)) { 2 } else { 1 };
                let text = match &e {
                    PackError::Finding(f) => format!("pack refused: {} ({})\n", f.reason, f.detail),
                    PackError::Io(e) => format!("pack failed: {e}\n"),
                };
                printed(code, json, &e.to_json(), text)
            }
        };
    }
    // Without --allowed-signers the compiled-in file decides; the written copy lives until verify answers.
    let mut pinned = None;
    let index = match (get("--index"), get("--sig"), get("--allowed-signers")) {
        (None, None, None) => None,
        (Some(index), Some(sig), allowed) => {
            let allowed_signers = match allowed {
                Some(allowed) => PathBuf::from(allowed),
                None => match PinnedSigners::write(None) {
                    Ok(p) => pinned.insert(p).path().to_path_buf(),
                    Err(e) => {
                        return Outcome {
                            code: 2,
                            stdout: String::new(),
                            stderr: format!("vulpine tool verify: {e}\n"),
                        }
                    }
                },
            };
            Some(IndexInputs {
                index: index.into(),
                sig: sig.into(),
                allowed_signers,
            })
        }
        _ => return usage("--index and --sig go together; --allowed-signers needs them"),
    };
    let (os, arch) = host_platform();
    let opts = VerifyOptions {
        index,
        os: get("--os").unwrap_or_else(|| os.into()),
        arch: get("--arch").unwrap_or_else(|| arch.into()),
        team_id: get("--team-id").unwrap_or_else(|| PINNED_TEAM_ID.into()),
        gateway_version: get("--gateway-version"),
        ssh_keygen: PathBuf::from("/usr/bin/ssh-keygen"),
        codesign: PathBuf::from("/usr/bin/codesign"),
        scratch: None,
    };
    match verify(target, &opts) {
        Ok(report) => printed(
            u8::from(!report.ok()),
            json,
            &report.to_json(),
            report.to_text(),
        ),
        Err(e) => Outcome {
            code: 2,
            stdout: String::new(),
            stderr: format!("vulpine tool verify: {e}\n"),
        },
    }
}
