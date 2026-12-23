//! `vulpine voice validate | cache-key | upgrade-persona`: operator verbs backed by
//! `VoiceIdentityRegistry` for SHA-256 voice artifact pinning, deterministic KV cache key computation,
//! and legacy `(wav, txt)` persona migration without Python tooling.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::tool_verbs::Outcome;
use crate::voice_identity::{
    compute_file_sha256, upgrade_legacy_persona, upgrade_legacy_personas, KVCacheKey,
    VoiceIdentityError, VoiceIdentityRegistry, SCHEMA_VERSION,
};

pub const USAGE: &str = "usage:
  vulpine voice validate --registry <path> [--base-dir <dir>] [--voice <id>] [--json]
  vulpine voice cache-key --voice <id> --model-id <id> --runtime-dtype <dtype>
      [--model-revision <rev>] [--registry <path> | --artifact <path> | --artifact-sha256 <hex>]
      [--base-dir <dir>] [--previous-key <key>] [--json]
  vulpine voice upgrade-persona (--input <path> | --voice <id> --wav <path> [--txt <path>] [--text <text>])
      [--base-dir <dir>] [--output <path>] [--json]

  Validate SHA-256 frozen voice artifacts, compute deterministic context_kv_cache keys, or migrate legacy
  (wav, txt) persona descriptors to a pinned voice identity registry.
  Exit codes: 0 ok, 1 verification/registry error, 2 I/O or JSON error, 64 usage.";

pub fn is_verb(word: &str) -> bool {
    matches!(word, "validate" | "cache-key" | "upgrade-persona")
}

enum CmdError {
    Usage(String),
    Identity(VoiceIdentityError),
    Io(String),
}

fn format_output(payload: &Value, as_json: bool) -> String {
    if as_json {
        return format!(
            "{}\n",
            serde_json::to_string_pretty(payload).unwrap_or_else(|_| payload.to_string())
        );
    }
    let mut out = String::new();
    if let Some(map) = payload.as_object() {
        for (k, v) in map {
            match v {
                Value::String(s) => out.push_str(&format!("{k}: {s}\n")),
                Value::Bool(b) => out.push_str(&format!("{k}: {b}\n")),
                Value::Number(n) => out.push_str(&format!("{k}: {n}\n")),
                Value::Null => out.push_str(&format!("{k}: null\n")),
                other => out.push_str(&format!("{k}: {other}\n")),
            }
        }
    } else {
        out.push_str(&format!("{payload}\n"));
    }
    out
}

fn error_outcome(command: &str, as_json: bool, err: CmdError) -> Outcome {
    match err {
        CmdError::Usage(msg) => Outcome {
            code: 64,
            stdout: String::new(),
            stderr: format!("vulpine voice {command}: {msg}\n{USAGE}\n"),
        },
        CmdError::Identity(e) => {
            let payload = json!({
                "schema": SCHEMA_VERSION,
                "command": command,
                "ok": false,
                "error_type": "VoiceIdentityError",
                "error": e.to_string(),
            });
            let text = format_output(&payload, as_json);
            if as_json {
                Outcome {
                    code: 1,
                    stdout: text,
                    stderr: String::new(),
                }
            } else {
                Outcome {
                    code: 1,
                    stdout: String::new(),
                    stderr: text,
                }
            }
        }
        CmdError::Io(msg) => {
            let payload = json!({
                "schema": SCHEMA_VERSION,
                "command": command,
                "ok": false,
                "error_type": "IoError",
                "error": msg,
            });
            let text = format_output(&payload, as_json);
            if as_json {
                Outcome {
                    code: 2,
                    stdout: text,
                    stderr: String::new(),
                }
            } else {
                Outcome {
                    code: 2,
                    stdout: String::new(),
                    stderr: text,
                }
            }
        }
    }
}

fn next_flag_value<'a>(
    it: &mut std::slice::Iter<'a, String>,
    flag: &str,
) -> Result<&'a str, CmdError> {
    it.next()
        .map(String::as_str)
        .ok_or_else(|| CmdError::Usage(format!("{flag} requires a value")))
}

fn resolve_base_dir(explicit: Option<&Path>, fallback_file: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = explicit {
        return Some(fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf()));
    }
    fallback_file.and_then(|file| {
        let abs = fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
        abs.parent().map(Path::to_path_buf)
    })
}

fn cmd_validate(args: &[String]) -> Result<(u8, Value, bool), (bool, CmdError)> {
    let mut registry_path: Option<PathBuf> = None;
    let mut base_dir: Option<PathBuf> = None;
    let mut voice: Option<String> = None;
    let as_json = args.iter().any(|a| a == "--json");
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--json" => {}
            "--registry" => {
                registry_path = Some(PathBuf::from(
                    next_flag_value(&mut it, "--registry").map_err(|e| (as_json, e))?,
                ));
            }
            "--base-dir" => {
                base_dir = Some(PathBuf::from(
                    next_flag_value(&mut it, "--base-dir").map_err(|e| (as_json, e))?,
                ));
            }
            "--voice" => {
                voice = Some(
                    next_flag_value(&mut it, "--voice")
                        .map_err(|e| (as_json, e))?
                        .to_string(),
                );
            }
            other => {
                return Err((
                    as_json,
                    CmdError::Usage(format!("unknown argument {other}")),
                ));
            }
        }
    }
    let Some(reg_path) = registry_path else {
        return Err((as_json, CmdError::Usage("--registry is required".into())));
    };
    let registry = VoiceIdentityRegistry::from_json_file(&reg_path)
        .map_err(|e| (as_json, CmdError::Identity(e)))?;
    let root = resolve_base_dir(base_dir.as_deref(), Some(&reg_path));
    if let Some(vid) = voice.as_deref() {
        let entry = registry
            .resolve(Some(vid), true, root.as_deref())
            .map_err(|e| (as_json, CmdError::Identity(e)))?;
        let payload = json!({
            "schema": SCHEMA_VERSION,
            "command": "validate",
            "valid": true,
            "checked": 1,
            "verified": [{
                "voice_id": entry.voice_id,
                "source_kind": entry.source_kind.as_str(),
                "primary_sha256": entry.primary_sha256(),
            }],
            "errors": [],
        });
        return Ok((0, payload, as_json));
    }
    let report = registry.validate_all(root.as_deref());
    let code = u8::from(!report.valid);
    let mut payload = serde_json::to_value(&report).unwrap_or_else(|_| json!({}));
    if let Some(map) = payload.as_object_mut() {
        map.insert("command".into(), json!("validate"));
    }
    Ok((code, payload, as_json))
}

fn cmd_cache_key(args: &[String]) -> Result<(u8, Value, bool), (bool, CmdError)> {
    let mut voice: Option<String> = None;
    let mut model_id: Option<String> = None;
    let mut runtime_dtype: Option<String> = None;
    let mut model_revision: Option<String> = None;
    let mut registry_path: Option<PathBuf> = None;
    let mut artifact: Option<PathBuf> = None;
    let mut artifact_sha256: Option<String> = None;
    let mut base_dir: Option<PathBuf> = None;
    let mut previous_key: Option<String> = None;
    let as_json = args.iter().any(|a| a == "--json");
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--json" => {}
            "--voice" => {
                voice = Some(
                    next_flag_value(&mut it, "--voice")
                        .map_err(|e| (as_json, e))?
                        .to_string(),
                );
            }
            "--model-id" => {
                model_id = Some(
                    next_flag_value(&mut it, "--model-id")
                        .map_err(|e| (as_json, e))?
                        .to_string(),
                );
            }
            "--runtime-dtype" => {
                runtime_dtype = Some(
                    next_flag_value(&mut it, "--runtime-dtype")
                        .map_err(|e| (as_json, e))?
                        .to_string(),
                );
            }
            "--model-revision" => {
                model_revision = Some(
                    next_flag_value(&mut it, "--model-revision")
                        .map_err(|e| (as_json, e))?
                        .to_string(),
                );
            }
            "--registry" => {
                registry_path = Some(PathBuf::from(
                    next_flag_value(&mut it, "--registry").map_err(|e| (as_json, e))?,
                ));
            }
            "--artifact" => {
                artifact = Some(PathBuf::from(
                    next_flag_value(&mut it, "--artifact").map_err(|e| (as_json, e))?,
                ));
            }
            "--artifact-sha256" => {
                artifact_sha256 = Some(
                    next_flag_value(&mut it, "--artifact-sha256")
                        .map_err(|e| (as_json, e))?
                        .to_string(),
                );
            }
            "--base-dir" => {
                base_dir = Some(PathBuf::from(
                    next_flag_value(&mut it, "--base-dir").map_err(|e| (as_json, e))?,
                ));
            }
            "--previous-key" => {
                previous_key = Some(
                    next_flag_value(&mut it, "--previous-key")
                        .map_err(|e| (as_json, e))?
                        .to_string(),
                );
            }
            other => {
                return Err((
                    as_json,
                    CmdError::Usage(format!("unknown argument {other}")),
                ));
            }
        }
    }
    let Some(voice) = voice else {
        return Err((as_json, CmdError::Usage("--voice is required".into())));
    };
    let Some(model_id) = model_id else {
        return Err((as_json, CmdError::Usage("--model-id is required".into())));
    };
    let Some(runtime_dtype) = runtime_dtype else {
        return Err((
            as_json,
            CmdError::Usage("--runtime-dtype is required".into()),
        ));
    };

    if registry_path.is_some() && (artifact.is_some() || artifact_sha256.is_some()) {
        return Err((
            as_json,
            CmdError::Usage(
                "--registry names the artifact itself; give it alone, or --artifact or --artifact-sha256"
                    .into(),
            ),
        ));
    }

    let kv_key = if let Some(reg_path) = registry_path.as_deref() {
        let registry = VoiceIdentityRegistry::from_json_file(reg_path)
            .map_err(|e| (as_json, CmdError::Identity(e)))?;
        let root = resolve_base_dir(base_dir.as_deref(), Some(reg_path));
        let entry = registry
            .resolve(Some(&voice), true, root.as_deref())
            .map_err(|e| (as_json, CmdError::Identity(e)))?;
        KVCacheKey::for_entry(
            &entry,
            &model_id,
            &runtime_dtype,
            model_revision.as_deref(),
            root.as_deref(),
            false,
        )
        .map_err(|e| (as_json, CmdError::Identity(e)))?
    } else {
        let sha = match (&artifact, &artifact_sha256) {
            (Some(path), _) => {
                compute_file_sha256(path).map_err(|e| (as_json, CmdError::Identity(e)))?
            }
            (None, Some(explicit)) => explicit.clone(),
            (None, None) => {
                return Err((
                    as_json,
                    CmdError::Identity(VoiceIdentityError::Invalid(
                        "cache-key requires --registry, --artifact, or --artifact-sha256".into(),
                    )),
                ));
            }
        };
        KVCacheKey::build(
            &voice,
            &sha,
            &model_id,
            &runtime_dtype,
            model_revision.as_deref(),
        )
        .map_err(|e| (as_json, CmdError::Identity(e)))?
    };

    let mut payload = serde_json::to_value(&kv_key).unwrap_or_else(|_| json!({}));
    if let Some(map) = payload.as_object_mut() {
        map.insert("schema".into(), json!(SCHEMA_VERSION));
        map.insert("command".into(), json!("cache-key"));
        if let Some(prev) = previous_key {
            map.insert("invalidated".into(), json!(prev != kv_key.cache_key));
            map.insert("previous_key".into(), json!(prev));
        }
    }
    Ok((0, payload, as_json))
}

fn cmd_upgrade_persona(args: &[String]) -> Result<(u8, Value, bool), (bool, CmdError)> {
    let mut input: Option<PathBuf> = None;
    let mut voice: Option<String> = None;
    let mut wav: Option<String> = None;
    let mut txt: Option<String> = None;
    let mut text: Option<String> = None;
    let mut base_dir: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let as_json = args.iter().any(|a| a == "--json");
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--json" => {}
            "--input" => {
                input = Some(PathBuf::from(
                    next_flag_value(&mut it, "--input").map_err(|e| (as_json, e))?,
                ));
            }
            "--voice" => {
                voice = Some(
                    next_flag_value(&mut it, "--voice")
                        .map_err(|e| (as_json, e))?
                        .to_string(),
                );
            }
            "--wav" => {
                wav = Some(
                    next_flag_value(&mut it, "--wav")
                        .map_err(|e| (as_json, e))?
                        .to_string(),
                );
            }
            "--txt" => {
                txt = Some(
                    next_flag_value(&mut it, "--txt")
                        .map_err(|e| (as_json, e))?
                        .to_string(),
                );
            }
            "--text" => {
                text = Some(
                    next_flag_value(&mut it, "--text")
                        .map_err(|e| (as_json, e))?
                        .to_string(),
                );
            }
            "--base-dir" => {
                base_dir = Some(PathBuf::from(
                    next_flag_value(&mut it, "--base-dir").map_err(|e| (as_json, e))?,
                ));
            }
            "--output" => {
                output = Some(PathBuf::from(
                    next_flag_value(&mut it, "--output").map_err(|e| (as_json, e))?,
                ));
            }
            other => {
                return Err((
                    as_json,
                    CmdError::Usage(format!("unknown argument {other}")),
                ));
            }
        }
    }

    let registry = if let Some(input_path) = input.as_deref() {
        let raw_text =
            crate::safe_io::read_regular_string_bounded(input_path, 16 * 1024 * 1024, true)
                .map_err(|e| {
                    (
                        as_json,
                        CmdError::Io(format!("read {}: {e}", input_path.display())),
                    )
                })?;
        let raw: Value = serde_json::from_str(&raw_text).map_err(|e| {
            (
                as_json,
                CmdError::Io(format!("parse {}: {e}", input_path.display())),
            )
        })?;
        let root = resolve_base_dir(base_dir.as_deref(), Some(input_path));
        upgrade_legacy_personas(&raw, root.as_deref())
            .map_err(|e| (as_json, CmdError::Identity(e)))?
    } else {
        let (Some(vid), Some(wav_path)) = (voice.as_deref(), wav.as_deref()) else {
            return Err((
                as_json,
                CmdError::Identity(VoiceIdentityError::Invalid(
                    "upgrade-persona requires --input or both --voice and --wav".into(),
                )),
            ));
        };
        let root = resolve_base_dir(base_dir.as_deref(), None);
        let entry = upgrade_legacy_persona(
            &json!({
                "voice_id": vid,
                "wav": wav_path,
                "txt": txt,
                "ref_text": text,
            }),
            root.as_deref(),
        )
        .map_err(|e| (as_json, CmdError::Identity(e)))?;
        let mut reg = VoiceIdentityRegistry::new(root, None);
        reg.register(entry, false, None)
            .map_err(|e| (as_json, CmdError::Identity(e)))?;
        reg
    };

    let reg_json = registry.to_json_value();
    if let Some(out_path) = output.as_deref() {
        let body = format!(
            "{}\n",
            serde_json::to_string_pretty(&reg_json).unwrap_or_else(|_| reg_json.to_string())
        );
        crate::safe_io::write_atomic_nofollow(out_path, body.as_bytes(), 0o600).map_err(|e| {
            (
                as_json,
                CmdError::Io(format!("write {}: {e}", out_path.display())),
            )
        })?;
    }
    let upgraded_count = reg_json
        .get("voices")
        .and_then(Value::as_object)
        .map_or(0, serde_json::Map::len);
    Ok((
        0,
        json!({
            "schema": SCHEMA_VERSION,
            "command": "upgrade-persona",
            "upgraded_count": upgraded_count,
            "registry": reg_json,
        }),
        as_json,
    ))
}

pub fn run(argv: &[String]) -> Outcome {
    let Some((verb, rest)) = argv.split_first() else {
        return Outcome {
            code: 64,
            stdout: String::new(),
            stderr: format!("{USAGE}\n"),
        };
    };
    let result = match verb.as_str() {
        "validate" => cmd_validate(rest),
        "cache-key" => cmd_cache_key(rest),
        "upgrade-persona" => cmd_upgrade_persona(rest),
        _ => {
            return Outcome {
                code: 64,
                stdout: String::new(),
                stderr: format!("vulpine voice: unknown verb {verb}\n{USAGE}\n"),
            };
        }
    };
    match result {
        Ok((code, payload, as_json)) => Outcome {
            code,
            stdout: format_output(&payload, as_json),
            stderr: String::new(),
        },
        Err((as_json, err)) => error_outcome(verb, as_json, err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn validate_cache_key_and_upgrade_persona_round_trip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let wav = dir.path().join("persona.wav");
        let txt = dir.path().join("persona.txt");
        let reg_path = dir.path().join("registry.json");
        fs::write(&wav, b"RIFF-fake-wav-bytes").expect("write wav");
        fs::write(&txt, "Hold the line.\n").expect("write txt");

        let up = run(&argv(&[
            "upgrade-persona",
            "--voice",
            "persona",
            "--wav",
            "persona.wav",
            "--txt",
            "persona.txt",
            "--base-dir",
            dir.path().to_str().unwrap(),
            "--output",
            reg_path.to_str().unwrap(),
            "--json",
        ]));
        assert_eq!(up.code, 0, "stderr: {}", up.stderr);
        let up_json: Value = serde_json::from_str(&up.stdout).expect("upgrade json");
        assert_eq!(up_json["upgraded_count"], 1);
        assert_eq!(up_json["command"], "upgrade-persona");

        let val = run(&argv(&[
            "validate",
            "--registry",
            reg_path.to_str().unwrap(),
            "--json",
        ]));
        assert_eq!(val.code, 0, "stderr: {}", val.stderr);
        let val_json: Value = serde_json::from_str(&val.stdout).expect("validate json");
        assert_eq!(val_json["valid"], true);
        assert_eq!(val_json["checked"], 1);

        let kv = run(&argv(&[
            "cache-key",
            "--voice",
            "persona",
            "--model-id",
            "qwen3-tts-0.6b",
            "--runtime-dtype",
            "auto",
            "--registry",
            reg_path.to_str().unwrap(),
            "--previous-key",
            "kv1:stale",
            "--json",
        ]));
        assert_eq!(kv.code, 0, "stderr: {}", kv.stderr);
        let kv_json: Value = serde_json::from_str(&kv.stdout).expect("cache-key json");
        let key = kv_json["cache_key"].as_str().expect("cache_key str");
        assert!(key.starts_with("kv1:"));
        assert_eq!(kv_json["invalidated"], true);

        // Tamper the WAV artifact: validate must report invalid (exit 1).
        fs::write(&wav, b"tampered-wav-bytes").expect("tamper wav");
        let bad = run(&argv(&[
            "validate",
            "--registry",
            reg_path.to_str().unwrap(),
            "--json",
        ]));
        assert_eq!(bad.code, 1);
        let bad_json: Value = serde_json::from_str(&bad.stdout).expect("bad validate json");
        assert_eq!(bad_json["valid"], false);
        assert_eq!(bad_json["errors"].as_array().map(Vec::len), Some(1));

        // A registry names files under its folder only: another file is neither hashed nor described.
        let other = tempfile::tempdir().expect("tempdir");
        let outside = other.path().join("private.txt");
        fs::write(&outside, b"not a voice").expect("write outside");
        let mut reg: Value = serde_json::from_str(&fs::read_to_string(&reg_path).unwrap()).unwrap();
        let text = reg.to_string().replace(
            "\"persona.wav\"",
            &format!("{:?}", outside.to_str().unwrap()),
        );
        reg = serde_json::from_str(&text).unwrap();
        fs::write(&reg_path, reg.to_string()).unwrap();
        let away = run(&argv(&[
            "validate",
            "--registry",
            reg_path.to_str().unwrap(),
            "--json",
        ]));
        assert_eq!(away.code, 1);
        assert!(away.stdout.contains("base directory"), "{}", away.stdout);
        assert!(!away.stdout.contains("SHA-256 mismatch"), "{}", away.stdout);

        // --json is honored wherever it stands, and a flag --registry would ignore is refused.
        let late = run(&argv(&["cache-key", "--artifact", "/nope", "--json"]));
        assert_eq!(late.code, 64);
        let both = run(&argv(&[
            "cache-key",
            "--voice",
            "persona",
            "--model-id",
            "m",
            "--runtime-dtype",
            "auto",
            "--registry",
            reg_path.to_str().unwrap(),
            "--artifact",
            wav.to_str().unwrap(),
        ]));
        assert_eq!(both.code, 64, "{}", both.stderr);

        // Usage failure returns 64.
        let usage = run(&argv(&["validate"]));
        assert_eq!(usage.code, 64);
    }
}
