//! `vulpine tool prune`: find and optionally prune registered non-bundled
//! tools that have no receipt within the `--unused` window (default `30d`) and were not installed within it either.
//!
//! Reads `tool-index.json` and the tool receipts spool (`tool-receipts.jsonl` plus its rotated `.1` generation if
//! present). Bundled tools (`origin == "bundled"`) are never listed and never pruned. Dry-run by default; `--apply`
//! removes pruned registrations from `tool-index.json`, cleans up any `adopted/<name>` staging copy beside the index
//! (never touching workspace source or executables), and populates derived `last_used` and `calls_30d` on remaining
//! records.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{json, Value};

use crate::adopt::ADOPTED_DIR;
use crate::receipt;
use crate::tool_index::{
    default_index_path, parse_rfc3339_secs, read_index, rfc3339, validate, write_index, IndexError,
    Provenance, ToolIndex, INDEX_SCHEMA,
};
use crate::tool_policy::{default_policy_path, read_policy, remove_enabled};
use crate::tool_verbs::{Env, Outcome};

pub const PRUNE_SCHEMA: &str = "vulpine.tool-prune.v1";
pub const DEFAULT_UNUSED: &str = "30d";
const THIRTY_DAYS_MS: u64 = 30 * 86_400 * 1_000;

pub const USAGE: &str = "usage: vulpine tool prune [--unused <window>] [--apply] [--clean-policy] [--policy <tools.toml>] [--index <path>] [--receipts <path>] [--json]

  List registered non-bundled tools with no receipt within the unused window (default 30d: d, h, m, s).
  The day a tool was installed counts as its first use, so a new tool is kept for the whole window; one whose
  install date does not read is kept too.
  Bundled tools are never listed and never pruned. Dry run by default; --apply removes pruned
  registrations from the index (and any adopted/<name> copy beside it, never workspace source)
  and records derived last_used and calls_30d for remaining tools. With --apply --clean-policy,
  also removes pruned tool names from enabled[] in tools.toml while preserving comments and disabled[].
  Exit codes: 0 ok, 2 I/O, 64 usage.";

#[derive(Clone, Debug)]
pub struct PruneOptions {
    pub index: PathBuf,
    pub receipts: Option<PathBuf>,
    pub unused_window: String,
    pub apply: bool,
    pub clean_policy: bool,
    pub policy: Option<PathBuf>,
    pub now_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PruneCandidate {
    pub name: String,
    pub origin: String,
    pub kind: String,
    pub version: String,
    pub last_used: Option<String>,
    pub calls_30d: u64,
    pub reason: &'static str,
    pub pruned: bool,
    pub adopted_dir_removed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PruneReport {
    pub applied: bool,
    pub clean_policy: bool,
    pub policy: Option<PathBuf>,
    pub policy_removed: Vec<String>,
    pub index: PathBuf,
    pub receipts: PathBuf,
    pub window: String,
    pub window_ms: u64,
    pub cutoff: String,
    pub registered: usize,
    pub bundled_skipped: usize,
    pub kept: usize,
    pub receipts_read: usize,
    pub candidates: Vec<PruneCandidate>,
}

impl PruneReport {
    pub fn to_json(&self) -> Value {
        let pruned_count = self.candidates.iter().filter(|c| c.pruned).count();
        let adopted_dirs_removed = self
            .candidates
            .iter()
            .filter(|c| c.adopted_dir_removed)
            .count();
        let rows: Vec<Value> = self
            .candidates
            .iter()
            .map(|c| {
                json!({
                    "name": c.name,
                    "origin": c.origin,
                    "kind": c.kind,
                    "version": c.version,
                    "last_used": c.last_used,
                    "calls_30d": c.calls_30d,
                    "reason": c.reason,
                    "pruned": c.pruned,
                    "adopted_dir_removed": c.adopted_dir_removed,
                })
            })
            .collect();
        json!({
            "schema": PRUNE_SCHEMA,
            "ok": true,
            "applied": self.applied,
            "clean_policy": self.clean_policy,
            "policy": self.policy.as_ref().map(|p| p.display().to_string()),
            "policy_removed": self.policy_removed,
            "index": self.index.display().to_string(),
            "receipts": self.receipts.display().to_string(),
            "window": self.window,
            "window_ms": self.window_ms,
            "cutoff": self.cutoff,
            "counts": {
                "registered": self.registered,
                "bundled_skipped": self.bundled_skipped,
                "kept": self.kept,
                "candidates": self.candidates.len(),
                "pruned": pruned_count,
                "adopted_dirs_removed": adopted_dirs_removed,
                "policy_removed": self.policy_removed.len(),
                "receipts_read": self.receipts_read,
            },
            "candidates": rows,
        })
    }

    pub fn to_text(&self) -> String {
        let mode = if self.applied { "applied" } else { "dry run" };
        let mut out = format!(
            "tool prune ({mode}, unused > {}): {} candidate(s), {} kept, {} bundled skipped, index {}\n",
            self.window,
            self.candidates.len(),
            self.kept,
            self.bundled_skipped,
            self.index.display()
        );
        if self.candidates.is_empty() {
            out.push_str("  no unused non-bundled tools to prune\n");
            return out;
        }
        for c in &self.candidates {
            let used = c
                .last_used
                .as_deref()
                .map_or_else(|| "never used".into(), |ts| format!("last used {ts}"));
            let status = if c.pruned { "pruned" } else { c.reason };
            out.push_str(&format!(
                "  {} [{}; {}] {} ({status})\n",
                c.name, c.origin, c.kind, used
            ));
        }
        if self.applied && self.clean_policy {
            if let Some(policy) = &self.policy {
                if self.policy_removed.is_empty() {
                    out.push_str(&format!(
                        "  policy ({}): no pruned tools in enabled[]\n",
                        policy.display()
                    ));
                } else {
                    out.push_str(&format!(
                        "  policy ({}): removed from enabled[]: {}\n",
                        policy.display(),
                        self.policy_removed.join(", ")
                    ));
                }
            }
        }
        if !self.applied {
            if self.clean_policy {
                out.push_str(&format!(
                    "run with --apply --clean-policy to remove {} registration(s) and clean enabled[]\n",
                    self.candidates.len()
                ));
            } else {
                out.push_str(&format!(
                    "run with --apply to remove {} registration(s)\n",
                    self.candidates.len()
                ));
            }
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PruneError {
    Usage(String),
    Io(String),
}

impl std::fmt::Display for PruneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Usage(why) | Self::Io(why) => write!(f, "{why}"),
        }
    }
}

/// Parse `<N><d|h|m|s>` into milliseconds (`30d`, `12h`, `15m`, `60s`).
pub fn parse_window(spec: &str) -> Result<u64, String> {
    let trimmed = spec.trim();
    if trimmed.len() < 2 {
        return Err(format!(
            "invalid --unused window {spec:?} (expected e.g. 30d, 12h, 15m, 60s)"
        ));
    }
    let (digits, unit) = trimmed.split_at(trimmed.len() - 1);
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!(
            "invalid --unused window {spec:?} (expected e.g. 30d, 12h, 15m, 60s)"
        ));
    }
    let count: u64 = digits
        .parse()
        .map_err(|_| format!("--unused window {spec:?} is too large"))?;
    let unit_ms: u64 = match unit {
        "d" => 86_400_000,
        "h" => 3_600_000,
        "m" => 60_000,
        "s" => 1_000,
        _ => {
            return Err(format!(
                "invalid --unused unit {unit:?} (use d, h, m, or s)"
            ))
        }
    };
    count
        .checked_mul(unit_ms)
        .ok_or_else(|| format!("--unused window {spec:?} overflows"))
}

#[derive(Deserialize)]
struct SpoolRow {
    #[serde(default)]
    schema: u64,
    #[serde(default)]
    at: u64,
    #[serde(default)]
    tool: String,
}

#[derive(Default)]
struct ToolUsage {
    max_at_ms: u64,
    calls_30d: u64,
}

fn read_spool_file(
    path: &Path,
    thirty_days_cutoff_ms: u64,
    usage: &mut BTreeMap<String, ToolUsage>,
    receipts_read: &mut usize,
) -> Result<(), String> {
    const MAX_SPOOL_LINE_BYTES: usize = 256 * 1024;
    let file = match crate::safe_io::open_regular(path, true) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("cannot read tool receipts {}: {e}", path.display())),
    };
    let mut reader = BufReader::new(file);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let n = std::io::Read::take(&mut reader, MAX_SPOOL_LINE_BYTES as u64 + 1)
            .read_until(b'\n', &mut buf)
            .map_err(|e| format!("cannot read tool receipts {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        if buf.len() > MAX_SPOOL_LINE_BYTES {
            if buf.last() != Some(&b'\n') {
                let mut discard = Vec::new();
                while std::io::Read::take(&mut reader, 8192)
                    .read_until(b'\n', &mut discard)
                    .unwrap_or(0)
                    > 0
                {
                    if discard.last() == Some(&b'\n') {
                        break;
                    }
                    discard.clear();
                }
            }
            continue;
        }
        let Ok(line) = std::str::from_utf8(&buf) else {
            continue;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(row) = serde_json::from_str::<SpoolRow>(trimmed) else {
            continue;
        };
        if row.schema != receipt::RECEIPT_SCHEMA || row.tool.is_empty() {
            continue;
        }
        *receipts_read += 1;
        let entry = usage.entry(row.tool).or_default();
        entry.max_at_ms = entry.max_at_ms.max(row.at);
        if row.at >= thirty_days_cutoff_ms {
            entry.calls_30d += 1;
        }
    }
    Ok(())
}

fn read_spool(path: &Path, now_ms: u64) -> Result<(BTreeMap<String, ToolUsage>, usize), String> {
    let thirty_days_cutoff_ms = now_ms.saturating_sub(THIRTY_DAYS_MS);
    let mut usage = BTreeMap::new();
    let mut receipts_read = 0usize;
    let mut rotated = path.as_os_str().to_owned();
    rotated.push(".1");
    read_spool_file(
        Path::new(&rotated),
        thirty_days_cutoff_ms,
        &mut usage,
        &mut receipts_read,
    )?;
    read_spool_file(path, thirty_days_cutoff_ms, &mut usage, &mut receipts_read)?;
    Ok((usage, receipts_read))
}

fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn remove_adopted_dir_if_safe(
    index_path: &Path,
    name: &str,
    manifest_path: &Path,
    kept_paths: &[PathBuf],
) -> bool {
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\']) {
        return false;
    }
    let index_dir = index_path.parent().unwrap_or_else(|| Path::new("."));
    let tool_dir = index_dir.join(ADOPTED_DIR).join(name);
    let Ok(meta) = fs::symlink_metadata(&tool_dir) else {
        return false;
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return false;
    }
    let real_tool_dir = canonical(&tool_dir);
    let real_manifest = canonical(manifest_path);
    if !real_manifest.starts_with(&real_tool_dir) {
        return false;
    }
    if kept_paths.iter().any(|p| p.starts_with(&real_tool_dir)) {
        return false;
    }
    fs::remove_dir_all(&tool_dir).is_ok()
}

pub fn prune(opts: &PruneOptions) -> Result<PruneReport, PruneError> {
    let window_ms = parse_window(&opts.unused_window).map_err(PruneError::Usage)?;
    let receipts_path = opts
        .receipts
        .clone()
        .or_else(receipt::spool_path)
        .ok_or_else(|| {
            PruneError::Io(
                "no tool receipts spool path (set VULPINE_TOOL_RECEIPTS_PATH or pass --receipts)"
                    .into(),
            )
        })?;
    let view = read_index(&opts.index).map_err(|e| {
        let hint = match e {
            IndexError::Unreadable(_) => " (write one with `vulpine tool index --write <path>`)",
            IndexError::Invalid(_) => "",
        };
        PruneError::Io(format!("vulpine tool prune: {e}{hint}"))
    })?;
    let (usage, receipts_read) = read_spool(&receipts_path, opts.now_ms).map_err(PruneError::Io)?;
    let cutoff_ms = opts.now_ms.saturating_sub(window_ms);

    let mut bundled_skipped = 0usize;
    let mut kept = 0usize;
    let mut kept_records: Vec<Provenance> = Vec::new();
    let mut kept_paths: Vec<PathBuf> = Vec::new();
    let mut candidates: Vec<PruneCandidate> = Vec::new();
    let mut candidate_manifests: Vec<PathBuf> = Vec::new();
    let mut stats_changed = false;

    for entry in &view.entries {
        let r = &entry.record;
        let spool_stat = usage.get(&r.name);
        let spool_last_ms = spool_stat.map(|s| s.max_at_ms);
        let existing_last_ms = r
            .last_used
            .as_deref()
            .and_then(parse_rfc3339_secs)
            .map(|s| s.saturating_mul(1_000));
        let effective_last_ms = match (spool_last_ms, existing_last_ms) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let last_used = effective_last_ms.map(|ms| rfc3339(ms / 1_000));
        let calls_30d = spool_stat.map_or(0, |s| s.calls_30d);

        // The day it was installed counts as its first use: a tool nobody has called yet gets the whole window. A date
        // that does not read keeps the tool, because nothing says it is old.
        let installed_inside = parse_rfc3339_secs(&r.installed_at)
            .is_none_or(|secs| secs.saturating_mul(1_000) >= cutoff_ms);
        let keep = if r.origin == "bundled" {
            bundled_skipped += 1;
            true
        } else if installed_inside || effective_last_ms.is_some_and(|ms| ms >= cutoff_ms) {
            kept += 1;
            true
        } else {
            false
        };

        if keep {
            let mut updated = r.clone();
            if updated.last_used != last_used || updated.calls_30d != Some(calls_30d) {
                stats_changed = true;
            }
            updated.last_used = last_used;
            updated.calls_30d = Some(calls_30d);
            kept_records.push(updated);
            kept_paths.push(canonical(&entry.manifest_path));
            kept_paths.push(canonical(&entry.exec_path));
        } else {
            let reason = if last_used.is_some() {
                "stale"
            } else {
                "never_used"
            };
            candidates.push(PruneCandidate {
                name: r.name.clone(),
                origin: r.origin.clone(),
                kind: r.kind.clone(),
                version: r.version.clone(),
                last_used,
                calls_30d,
                reason,
                pruned: false,
                adopted_dir_removed: false,
            });
            candidate_manifests.push(entry.manifest_path.clone());
        }
    }

    let policy_path = opts
        .clean_policy
        .then(|| opts.policy.clone().unwrap_or_else(default_policy_path));
    if opts.apply && !candidates.is_empty() {
        if let Some(path) = &policy_path {
            // Before the index changes: a policy that does not read, or a link that would have to be written through.
            let policy = read_policy(path)
                .map_err(|e| PruneError::Io(format!("vulpine tool prune: {e}")))?;
            if candidates.iter().any(|c| policy.enabled.contains(&c.name)) {
                crate::safe_io::refuse_link(path).map_err(|e| {
                    PruneError::Io(format!("vulpine tool prune: {}: {e}", path.display()))
                })?;
            }
        }
    }

    let mut policy_removed = Vec::new();
    if opts.apply && (!candidates.is_empty() || stats_changed) {
        let updated = ToolIndex {
            schema: INDEX_SCHEMA.to_string(),
            written_at: rfc3339(opts.now_ms / 1_000),
            written_by: "vulpine tool prune".to_string(),
            tools: kept_records,
        };
        validate(&updated).map_err(|e| PruneError::Io(e.to_string()))?;
        write_index(&opts.index, &updated)
            .map_err(|e| PruneError::Io(format!("cannot write {}: {e}", opts.index.display())))?;
        for (c, manifest_path) in candidates.iter_mut().zip(&candidate_manifests) {
            c.pruned = true;
            if c.origin == "adopted" {
                c.adopted_dir_removed =
                    remove_adopted_dir_if_safe(&opts.index, &c.name, manifest_path, &kept_paths);
            }
        }
        if let Some(path) = &policy_path {
            let pruned_names: BTreeSet<&str> = candidates
                .iter()
                .filter(|c| c.pruned)
                .map(|c| c.name.as_str())
                .collect();
            if !pruned_names.is_empty() {
                policy_removed = remove_enabled(path, &pruned_names)
                    .map_err(|e| PruneError::Io(format!("vulpine tool prune: {e}")))?;
            }
        }
    }

    Ok(PruneReport {
        applied: opts.apply,
        clean_policy: opts.clean_policy,
        policy: policy_path,
        policy_removed,
        index: opts.index.clone(),
        receipts: receipts_path,
        window: opts.unused_window.clone(),
        window_ms,
        cutoff: rfc3339(cutoff_ms / 1_000),
        registered: view.entries.len(),
        bundled_skipped,
        kept,
        receipts_read,
        candidates,
    })
}

fn usage(message: &str) -> Outcome {
    Outcome {
        code: 64,
        stdout: String::new(),
        stderr: format!("{message}\n{USAGE}\n"),
    }
}

/// `vulpine tool prune …` (`argv` starts after `prune`).
pub fn prune_verb(argv: &[String], env: &Env) -> Outcome {
    let (
        mut unused_window,
        mut apply,
        mut clean_policy,
        mut policy,
        mut index,
        mut receipts,
        mut as_json,
    ) = (
        DEFAULT_UNUSED.to_string(),
        false,
        false,
        env.policy.clone(),
        None,
        None,
        !env.tty,
    );
    let mut it = argv.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--apply" => apply = true,
            "--clean-policy" => clean_policy = true,
            "--json" => as_json = true,
            "--unused" => match it.next() {
                Some(v) => unused_window = v.clone(),
                None => return usage("vulpine tool prune: --unused needs a window (e.g. 30d)"),
            },
            "--policy" => match it.next() {
                Some(v) => policy = Some(PathBuf::from(v)),
                None => return usage("vulpine tool prune: --policy needs a path"),
            },
            "--index" => match it.next() {
                Some(v) => index = Some(PathBuf::from(v)),
                None => return usage("vulpine tool prune: --index needs a path"),
            },
            "--receipts" => match it.next() {
                Some(v) => receipts = Some(PathBuf::from(v)),
                None => return usage("vulpine tool prune: --receipts needs a path"),
            },
            flag if flag.starts_with('-') => {
                return usage(&format!("vulpine tool prune: unknown flag {flag}"))
            }
            other => return usage(&format!("vulpine tool prune: unexpected argument {other}")),
        }
    }
    let opts = PruneOptions {
        index: index.unwrap_or_else(default_index_path),
        receipts,
        unused_window,
        apply,
        clean_policy,
        policy,
        now_ms: receipt::now_ms(),
    };
    match prune(&opts) {
        Ok(report) => Outcome {
            code: 0,
            stdout: if as_json {
                format!("{}\n", report.to_json())
            } else {
                report.to_text()
            },
            stderr: String::new(),
        },
        Err(PruneError::Usage(message)) => usage(&format!("vulpine tool prune: {message}")),
        Err(PruneError::Io(message)) => Outcome {
            code: 2,
            stdout: String::new(),
            stderr: format!("{message}\n"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_window_accepts_days_hours_minutes_seconds_and_rejects_invalid() {
        assert_eq!(parse_window("30d"), Ok(30 * 86_400_000));
        assert_eq!(parse_window("12h"), Ok(12 * 3_600_000));
        assert_eq!(parse_window("15m"), Ok(15 * 60_000));
        assert_eq!(parse_window("60s"), Ok(60_000));
        assert_eq!(parse_window("0d"), Ok(0));
        for bad in ["", "d", "30", "-1d", "30w", "99999999999999999d"] {
            assert!(parse_window(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn spool_reader_handles_missing_rotated_and_malformed_lines() {
        let tmp = tempfile::tempdir().unwrap();
        let spool = tmp.path().join("tool-receipts.jsonl");
        let now_ms = 1_796_256_000_000;
        // Missing spool is treated as zero receipts.
        let (usage, count) = read_spool(&spool, now_ms).unwrap();
        assert!(usage.is_empty());
        assert_eq!(count, 0);

        let mut rotated = spool.as_os_str().to_owned();
        rotated.push(".1");
        fs::write(
            Path::new(&rotated),
            format!(
                "{{\"schema\":1,\"at\":{},\"tool\":\"old_tool\",\"ok\":true,\"ms\":1,\"fields\":{{}}}}\n",
                now_ms - 10 * 86_400_000
            ),
        )
        .unwrap();
        fs::write(
            &spool,
            format!(
                "not-json\n{{\"schema\":99,\"at\":{now_ms},\"tool\":\"wrong_schema\"}}\n{{\"schema\":1,\"at\":{},\"tool\":\"old_tool\",\"ok\":true,\"ms\":2,\"fields\":{{}}}}\n",
                now_ms - 1_000
            ),
        )
        .unwrap();

        let (usage, count) = read_spool(&spool, now_ms).unwrap();
        assert_eq!(count, 2);
        assert_eq!(usage["old_tool"].calls_30d, 2);
        assert_eq!(usage["old_tool"].max_at_ms, now_ms - 1_000);
    }

    #[test]
    fn verb_returns_usage_on_bad_flags_and_io_on_missing_index() {
        let out = prune_verb(&["--bogus".into()], &Env::default());
        assert_eq!(out.code, 64);
        let out = prune_verb(&["--unused".into(), "bogus".into()], &Env::default());
        assert_eq!(out.code, 64);
        let tmp = tempfile::tempdir().unwrap();
        let out = prune_verb(
            &[
                "--index".into(),
                tmp.path().join("missing.json").to_str().unwrap().into(),
                "--receipts".into(),
                tmp.path().join("receipts.jsonl").to_str().unwrap().into(),
            ],
            &Env::default(),
        );
        assert_eq!(out.code, 2);
    }

    #[test]
    fn clean_policy_flag_edits_only_enabled_and_preserves_comments_and_disabled() {
        let tmp = tempfile::tempdir().unwrap();
        let td = tmp.path().join("local/stale_tool");
        fs::create_dir_all(&td).unwrap();
        let mp = td.join("tool.toml");
        fs::write(&mp, "schema = \"vulpine.tool.v1\"\n").unwrap();
        let digest = crate::runner::file_digest(&mp).unwrap();
        let index_path = tmp.path().join("tool-index.json");
        let idx = ToolIndex {
            schema: INDEX_SCHEMA.into(),
            written_at: "2026-11-01T00:00:00Z".into(),
            written_by: "test".into(),
            tools: vec![Provenance {
                name: "stale_tool".into(),
                version: "1.0.0".into(),
                summary: "s".into(),
                kind: "pi_extension".into(),
                manifest: mp.display().to_string(),
                manifest_sha256: digest.clone(),
                origin: "local".into(),
                signer: "none".into(),
                path: mp.display().to_string(),
                sha256: digest,
                installed_at: "2026-10-01T00:00:00Z".into(),
                installed_by: "cli".into(),
                requires: vec![],
                doors: vec!["cli".into()],
                invocable: true,
                last_used: None,
                calls_30d: None,
                loadouts: vec![],
            }],
        };
        write_index(&index_path, &idx).unwrap();
        let policy_path = tmp.path().join("tools.toml");
        fs::write(
            &policy_path,
            "# keep header\nschema = \"vulpine.tools-policy.v1\"\nenabled = [\"stale_tool\", \"other_tool\"] # keep enabled\ndisabled = [\"stale_tool\"] # keep disabled\n",
        )
        .unwrap();
        let report = prune(&PruneOptions {
            index: index_path,
            receipts: Some(tmp.path().join("missing-receipts.jsonl")),
            unused_window: "30d".into(),
            apply: true,
            clean_policy: true,
            policy: Some(policy_path.clone()),
            now_ms: 1_796_256_000_000,
        })
        .unwrap();
        assert_eq!(report.policy_removed, vec!["stale_tool"]);
        let text = fs::read_to_string(&policy_path).unwrap();
        assert!(text.contains("# keep header"), "{text}");
        assert!(
            text.contains("enabled = [\"other_tool\"] # keep enabled"),
            "{text}"
        );
        assert!(
            text.contains("disabled = [\"stale_tool\"] # keep disabled"),
            "{text}"
        );
    }
}
