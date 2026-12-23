//! The tool index (tool-index.v1): the one on-disk list
//! of registered tools, each with its provenance record, and its reader and writer.
//!
//! The reader is what every door shares: it decodes the index, checks each tool's two pinned files against the disk
//! (the manifest, and `path`, what runs) and marks a tool `unavailable` when either is missing or has another sha256.
//! It never runs anything. The gateway's TypeScript reader is held to
//! the same fixture (`tests/fixtures/tool_index/`), so the two cannot drift.
//!
//! The writer is the registration step: it builds the index from the manifests registered today (one
//! `<name>/tool.toml` folder each under the tools folder, such as a checkout's catalog).
//!
//! Where the index lives: `tool-index.json` in the vulpine config folder, resolved by admin_markers' XDG roots
//! so an install that still has only the old root reads that one for one release.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::check::read_folder;
use crate::manifest::{is_digest, is_tool_name, ToolManifest};
use crate::runner::file_digest;

pub const INDEX_SCHEMA: &str = "vulpine.tool-index.v1";
/// The index's file name in the vulpine config folder.
pub const INDEX_FILE: &str = "tool-index.json";
/// The four doors, in their order.
pub const DOORS: [&str; 4] = ["gateway", "pi", "cli", "mcp"];
/// Where a registered tool came from.
pub const ORIGINS: [&str; 4] = ["bundled", "pack", "local", "adopted"];
/// Which door installed it.
pub const INSTALLED_BY: [&str; 4] = ["admin", "cli", "agent", "installer"];
/// Default inactivity window (30 days, in seconds) for marking a non-bundled tool stale.
pub const STALE_WINDOW_SECS: u64 = 30 * 86_400;

/// One registered tool's provenance record. Field order is the wire order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Provenance {
    pub name: String,
    pub version: String,
    pub summary: String,
    /// The manifest's handler kind (`native`, `pi_extension`, `mcp`, `cli`).
    pub kind: String,
    /// The manifest file: absolute, or relative to the index's folder.
    pub manifest: String,
    pub manifest_sha256: String,
    pub origin: String,
    /// The Team ID or index key that signed it; `none` for an unsigned registration.
    pub signer: String,
    /// What runs, pinned: a cli handler's executable, else the manifest itself. Absolute or index-relative.
    pub path: String,
    pub sha256: String,
    /// RFC 3339, UTC.
    pub installed_at: String,
    pub installed_by: String,
    /// What it needs before it can answer: `gateway`, `tcc:<grant>`, `host:<name>`, `model:<id>`.
    pub requires: Vec<String>,
    /// Where it may be called from.
    pub doors: Vec<String>,
    /// False for a listed-only entry; a door further requires the tool to be available and the door in `doors`.
    pub invocable: bool,
    /// From the receipts each door writes; null until something derives it (nothing here does).
    pub last_used: Option<String>,
    pub calls_30d: Option<u64>,
    /// The loadouts that enable it, as the catalog said when the index was written (for `vulpine tool why`).
    #[serde(default)]
    pub loadouts: Vec<String>,
}

impl Provenance {
    /// Whether this tool is stale at `now_secs` under `window_secs`, by the rule `vulpine tool prune` lists by: never a
    /// bundled one; else its last use, and the day it was installed, are both before the cutoff. An install date that
    /// does not read is not old.
    pub fn is_stale_at(&self, now_secs: u64, window_secs: u64) -> bool {
        if self.origin == "bundled" || self.calls_30d.is_some_and(|n| n > 0) {
            return false;
        }
        let cutoff = now_secs.saturating_sub(window_secs);
        let last_used = self.last_used.as_deref().and_then(parse_rfc3339_secs);
        last_used.is_none_or(|secs| secs < cutoff)
            && parse_rfc3339_secs(&self.installed_at).is_some_and(|secs| secs < cutoff)
    }

    pub fn is_stale(&self) -> bool {
        self.is_stale_at(now_secs(), STALE_WINDOW_SECS)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolIndex {
    pub schema: String,
    pub written_at: String,
    pub written_by: String,
    pub tools: Vec<Provenance>,
}

/// Why a reader could not use an index at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndexError {
    /// The file is missing or cannot be read.
    Unreadable(String),
    /// It is not a tool-index.v1 document.
    Invalid(String),
}

impl std::fmt::Display for IndexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreadable(why) => write!(f, "the tool index cannot be read: {why}"),
            Self::Invalid(why) => write!(f, "the tool index is not tool-index.v1: {why}"),
        }
    }
}

/// Why a registered tool is unavailable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Problem {
    ManifestMissing,
    ManifestSha256Mismatch,
    MissingFile,
    Sha256Mismatch,
}

impl Problem {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ManifestMissing => "manifest_missing",
            Self::ManifestSha256Mismatch => "manifest_sha256_mismatch",
            Self::MissingFile => "missing_file",
            Self::Sha256Mismatch => "sha256_mismatch",
        }
    }
}

/// One record as a reader sees it: its files resolved and checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub record: Provenance,
    pub manifest_path: PathBuf,
    pub exec_path: PathBuf,
    /// Empty when the tool is available.
    pub problems: Vec<Problem>,
}

impl Entry {
    pub fn available(&self) -> bool {
        self.problems.is_empty()
    }

    pub fn status(&self) -> &'static str {
        if self.available() {
            "available"
        } else {
            "unavailable"
        }
    }

    /// Whether `door` may call it now: registered invocable, available, and the door is one of its doors.
    pub fn invocable_at(&self, door: &str) -> bool {
        self.record.invocable && self.available() && self.record.doors.iter().any(|d| d == door)
    }

    pub fn is_stale_at(&self, now_secs: u64, window_secs: u64) -> bool {
        self.record.is_stale_at(now_secs, window_secs)
    }

    pub fn is_stale(&self) -> bool {
        self.record.is_stale()
    }
}

/// A read index: where it was, what it said, and each tool checked against the disk.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexView {
    pub path: PathBuf,
    pub index: ToolIndex,
    pub entries: Vec<Entry>,
}

impl IndexView {
    pub fn entry(&self, name: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.record.name == name)
    }

    /// The tools `door` exposes: only registered, available tools whose doors name it. A program found on PATH is
    /// never in the index, so it is in no door's set by construction.
    pub fn door_tools(&self, door: &str) -> Vec<&str> {
        self.entries
            .iter()
            .filter(|e| e.invocable_at(door))
            .map(|e| e.record.name.as_str())
            .collect()
    }
}

/// `<the vulpine config folder>/tool-index.json`.
pub fn default_index_path() -> PathBuf {
    admin_markers::roots::config_dir().join(INDEX_FILE)
}

fn resolve(base: &Path, spelled: &str) -> PathBuf {
    let p = Path::new(spelled);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        base.join(p)
    }
}

fn one_of(field: &str, value: &str, allowed: &[&str]) -> Result<(), IndexError> {
    if allowed.contains(&value) {
        Ok(())
    } else {
        Err(IndexError::Invalid(format!(
            "{field} {value:?} is not one of {allowed:?}"
        )))
    }
}

pub(crate) fn validate(index: &ToolIndex) -> Result<(), IndexError> {
    if index.schema != INDEX_SCHEMA {
        return Err(IndexError::Invalid(format!(
            "schema is {:?}, not {INDEX_SCHEMA}",
            index.schema
        )));
    }
    let mut seen = BTreeMap::new();
    for tool in &index.tools {
        let name = &tool.name;
        if !is_tool_name(name) {
            return Err(IndexError::Invalid(format!("{name:?} is not a tool name")));
        }
        if seen.insert(name.clone(), ()).is_some() {
            return Err(IndexError::Invalid(format!("{name} is listed twice")));
        }
        one_of("origin", &tool.origin, &ORIGINS)?;
        one_of("installed_by", &tool.installed_by, &INSTALLED_BY)?;
        for door in &tool.doors {
            one_of("door", door, &DOORS)?;
        }
        for (field, digest) in [
            ("sha256", &tool.sha256),
            ("manifest_sha256", &tool.manifest_sha256),
        ] {
            if !is_digest(digest) {
                return Err(IndexError::Invalid(format!(
                    "{name}: {field} is not sha256:<64 hex>"
                )));
            }
        }
    }
    Ok(())
}

/// Check one pinned file: missing, another sha256, or fine. A file is hashed once even when both pins name it.
fn check_file(
    path: &Path,
    want: &str,
    missing: Problem,
    mismatch: Problem,
    cache: &mut BTreeMap<PathBuf, Option<String>>,
) -> Option<Problem> {
    let got = cache
        .entry(path.to_path_buf())
        .or_insert_with(|| file_digest(path).ok());
    match got {
        None => Some(missing),
        Some(got) if got != want => Some(mismatch),
        Some(_) => None,
    }
}

/// Decode an index from its text and check every tool against the disk; relative paths resolve against `base`.
pub fn read_index_text(text: &str, path: &Path, base: &Path) -> Result<IndexView, IndexError> {
    let value: Value =
        serde_json::from_str(text).map_err(|e| IndexError::Invalid(format!("not JSON: {e}")))?;
    let index: ToolIndex =
        serde_json::from_value(value).map_err(|e| IndexError::Invalid(e.to_string()))?;
    validate(&index)?;
    let mut cache = BTreeMap::new();
    let entries = index
        .tools
        .iter()
        .map(|record| {
            let manifest_path = resolve(base, &record.manifest);
            let exec_path = resolve(base, &record.path);
            let mut problems: Vec<Problem> = [
                check_file(
                    &manifest_path,
                    &record.manifest_sha256,
                    Problem::ManifestMissing,
                    Problem::ManifestSha256Mismatch,
                    &mut cache,
                ),
                check_file(
                    &exec_path,
                    &record.sha256,
                    Problem::MissingFile,
                    Problem::Sha256Mismatch,
                    &mut cache,
                ),
            ]
            .into_iter()
            .flatten()
            .collect();
            problems.sort();
            Entry {
                record: record.clone(),
                manifest_path,
                exec_path,
                problems,
            }
        })
        .collect();
    Ok(IndexView {
        path: path.to_path_buf(),
        index,
        entries,
    })
}

/// Read the index at `path` (relative tool paths resolve against its folder).
pub fn read_index(path: &Path) -> Result<IndexView, IndexError> {
    let text = crate::safe_io::read_regular_string_bounded(path, 16 * 1024 * 1024, true)
        .map_err(|e| IndexError::Unreadable(e.to_string()))?;
    let base = path.parent().unwrap_or_else(|| Path::new("."));
    read_index_text(&text, path, base)
}

// ---------------------------------------------------------------------------------------------------------------
// The registration step (`vulpine tool index --write <path>`).
// ---------------------------------------------------------------------------------------------------------------

/// What the registration step is told.
#[derive(Clone, Debug)]
pub struct WriteOptions {
    /// The folder holding one `<name>/tool.toml` per registered tool.
    pub tools_dir: PathBuf,
    /// The tool catalog (a JSON file) whose rows name each tool's loadouts; none leaves them empty.
    pub catalog: Option<PathBuf>,
    pub origin: String,
    pub signer: String,
    pub installed_by: String,
    /// RFC 3339 UTC: `installed_at` for a tool new to the index, and `written_at`.
    pub now: String,
}

/// What the registration step built, and the folders it left out (a manifest that does not lint).
#[derive(Clone, Debug, PartialEq)]
pub struct Built {
    pub index: ToolIndex,
    pub skipped: Vec<(String, String)>,
}

/// What a manifest needs, from the manifest alone: its own `requires` first, then the gateway for a
/// native handler when that did not name it, then each egress host.
pub fn requires_of(manifest: &ToolManifest) -> Vec<String> {
    let mut out = manifest.requires.clone();
    if manifest.handler.kind == "native" && !out.iter().any(|r| r == "gateway") {
        out.push("gateway".to_string());
    }
    out.extend(manifest.egress.iter().map(|h| format!("host:{h}")));
    out
}

/// Where a manifest may be called from: a native tool only through the gateway, every other kind through all four.
pub fn doors_of(manifest: &ToolManifest) -> Vec<String> {
    if manifest.handler.kind == "native" {
        vec!["gateway".to_string()]
    } else {
        DOORS.iter().map(|d| (*d).to_string()).collect()
    }
}

fn catalog_loadouts(path: &Path) -> Result<BTreeMap<String, Vec<String>>, IndexError> {
    let text = crate::safe_io::read_regular_string_bounded(path, 16 * 1024 * 1024, true)
        .map_err(|e| IndexError::Unreadable(e.to_string()))?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|e| IndexError::Invalid(format!("the catalog is not JSON: {e}")))?;
    let mut out = BTreeMap::new();
    for row in value["tools"].as_array().into_iter().flatten() {
        let (Some(name), Some(loadouts)) = (row["tool"].as_str(), row["loadouts"].as_array())
        else {
            continue;
        };
        let names = loadouts
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        out.insert(name.to_string(), names);
    }
    Ok(out)
}

fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Build the index from the registered manifests. `previous` keeps `installed_at` / `installed_by` of a tool whose
/// pinned bytes did not change.
pub fn build_index(opts: &WriteOptions, previous: Option<&ToolIndex>) -> Result<Built, IndexError> {
    for (field, value, allowed) in [
        ("origin", &opts.origin, &ORIGINS),
        ("installed_by", &opts.installed_by, &INSTALLED_BY),
    ] {
        one_of(field, value, allowed)?;
    }
    let loadouts = match &opts.catalog {
        Some(path) => catalog_loadouts(path)?,
        None => BTreeMap::new(),
    };
    let mut folders: Vec<PathBuf> = fs::read_dir(&opts.tools_dir)
        .map_err(|e| IndexError::Unreadable(e.to_string()))?
        .filter_map(Result::ok)
        .map(|d| d.path())
        .filter(|p| p.join("tool.toml").is_file())
        .collect();
    folders.sort();
    let (mut tools, mut skipped) = (Vec::new(), Vec::new());
    for dir in folders {
        let folder = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        let verdict = read_folder(&dir, Some(&folder)).map_err(|e| IndexError::Unreadable(e.0))?;
        let Some(manifest) = verdict.manifest else {
            let rules: Vec<&str> = verdict.errors().map(|l| l.rule).collect();
            skipped.push((folder, rules.join(", ")));
            continue;
        };
        let manifest_path = canonical(&dir.join("tool.toml"));
        let exec_path = match (manifest.handler.kind.as_str(), &manifest.handler.exec) {
            ("cli", Some(exec)) => canonical(&resolve(&dir, exec)),
            _ => manifest_path.clone(),
        };
        let digest = |p: &Path| file_digest(p).map_err(|e| IndexError::Unreadable(e.to_string()));
        let (manifest_sha256, sha256) = (digest(&manifest_path)?, digest(&exec_path)?);
        let kept = previous
            .and_then(|p| p.tools.iter().find(|t| t.name == manifest.name))
            .filter(|t| t.sha256 == sha256 && t.manifest_sha256 == manifest_sha256);
        tools.push(Provenance {
            name: manifest.name.clone(),
            version: manifest.version.clone(),
            summary: manifest.purpose.clone(),
            kind: manifest.handler.kind.clone(),
            manifest: manifest_path.display().to_string(),
            manifest_sha256,
            origin: opts.origin.clone(),
            signer: opts.signer.clone(),
            path: exec_path.display().to_string(),
            sha256,
            installed_at: kept.map_or_else(|| opts.now.clone(), |t| t.installed_at.clone()),
            installed_by: kept
                .map_or_else(|| opts.installed_by.clone(), |t| t.installed_by.clone()),
            requires: requires_of(&manifest),
            doors: doors_of(&manifest),
            invocable: true,
            last_used: kept.and_then(|t| t.last_used.clone()),
            calls_30d: kept.and_then(|t| t.calls_30d),
            loadouts: loadouts.get(&manifest.name).cloned().unwrap_or_default(),
        });
    }
    tools.sort_by(|a, b| a.name.cmp(&b.name));
    let index = ToolIndex {
        schema: INDEX_SCHEMA.to_string(),
        written_at: opts.now.clone(),
        written_by: "vulpine tool index".to_string(),
        tools,
    };
    validate(&index)?;
    Ok(Built { index, skipped })
}

/// Write the index atomically (a sibling file, then a rename), creating its folder.
pub fn write_index(path: &Path, index: &ToolIndex) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(index).map_err(std::io::Error::other)? + "\n";
    crate::safe_io::write_atomic_nofollow(path, text.as_bytes(), 0o644)
}

/// Current UNIX epoch seconds.
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Now as RFC 3339 UTC to the second (`2026-11-02T18:00:00Z`), without a date crate.
pub fn now_rfc3339() -> String {
    rfc3339(now_secs())
}

/// Seconds since the epoch as RFC 3339 UTC (Howard Hinnant's days-to-civil).
pub fn rfc3339(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3_600,
        rem % 3_600 / 60,
        rem % 60
    )
}

/// Parse an RFC 3339 UTC timestamp (`YYYY-MM-DDTHH:MM:SS[.fff](Z|+00:00)`) to epoch seconds.
pub fn parse_rfc3339_secs(s: &str) -> Option<u64> {
    let body = s.strip_suffix('Z').or_else(|| s.strip_suffix("+00:00"))?;
    let (date, time) = body.split_once('T')?;
    let hms = time.split_once('.').map_or(time, |(left, frac)| {
        if !frac.is_empty() && frac.bytes().all(|b| b.is_ascii_digit()) {
            left
        } else {
            ""
        }
    });
    let mut dp = date.split('-');
    let (ys, ms, ds) = (dp.next()?, dp.next()?, dp.next()?);
    if dp.next().is_some() || ys.len() != 4 || ms.len() != 2 || ds.len() != 2 {
        return None;
    }
    let (year, month, day): (i64, i64, i64) =
        (ys.parse().ok()?, ms.parse().ok()?, ds.parse().ok()?);
    if year < 1970 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let mut tp = hms.split(':');
    let (hs, mins, secs_s) = (tp.next()?, tp.next()?, tp.next()?);
    if tp.next().is_some() || hs.len() != 2 || mins.len() != 2 || secs_s.len() != 2 {
        return None;
    }
    let (h, m, sec): (i64, i64, i64) = (hs.parse().ok()?, mins.parse().ok()?, secs_s.parse().ok()?);
    if !(0..=23).contains(&h) || !(0..=59).contains(&m) || !(0..=59).contains(&sec) {
        return None;
    }
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let total = u64::try_from(days * 86_400 + h * 3_600 + m * 60 + sec).ok()?;
    rfc3339(total).starts_with(date).then_some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tool_index")
    }

    fn expect() -> Value {
        serde_json::from_str(&fs::read_to_string(fixture().join("expect.json")).unwrap()).unwrap()
    }

    fn names(v: &Value) -> Vec<String> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn a_tool_whose_sha256_differs_from_the_disk_is_unavailable() {
        let view = read_index(&fixture().join("index.json")).unwrap();
        let expect = expect();
        let available: Vec<String> = view
            .entries
            .iter()
            .filter(|e| e.available())
            .map(|e| e.record.name.clone())
            .collect();
        assert_eq!(available, names(&expect["available"]));
        for (name, problems) in expect["unavailable"].as_object().unwrap() {
            let entry = view.entry(name).unwrap();
            let got: Vec<&str> = entry.problems.iter().map(|p| p.as_str()).collect();
            assert_eq!(got, names(problems), "{name}");
            assert_eq!(entry.status(), "unavailable");
            assert!(DOORS.iter().all(|d| !entry.invocable_at(d)), "{name}");
        }
        for (door, tools) in expect["doors"].as_object().unwrap() {
            assert_eq!(view.door_tools(door), names(tools), "{door}");
        }
    }

    #[test]
    fn an_index_that_is_not_tool_index_v1_is_refused() {
        let base = fixture();
        let text = fs::read_to_string(base.join("index.json")).unwrap();
        let wrong = text.replace(INDEX_SCHEMA, "vulpine.tool-index.v0");
        assert!(matches!(
            read_index_text(&wrong, &base, &base),
            Err(IndexError::Invalid(_))
        ));
        let bad_origin = text.replacen("\"origin\": \"local\"", "\"origin\": \"path\"", 1);
        assert!(matches!(
            read_index_text(&bad_origin, &base, &base),
            Err(IndexError::Invalid(_))
        ));
        assert!(matches!(
            read_index(&base.join("missing.json")),
            Err(IndexError::Unreadable(_))
        ));
    }

    #[test]
    fn the_writer_registers_each_linted_manifest_and_keeps_unchanged_install_times() {
        let opts = WriteOptions {
            tools_dir: fixture().join("tools"),
            catalog: None,
            origin: "local".into(),
            signer: "none".into(),
            installed_by: "cli".into(),
            now: "2026-11-02T19:00:00Z".into(),
        };
        let built = build_index(&opts, None).unwrap();
        let got: Vec<&str> = built.index.tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(got, ["brain_fix", "fix_cli", "fix_drift", "fix_ok"]);
        let brain = &built.index.tools[0];
        assert_eq!(
            (brain.doors.clone(), brain.requires.clone()),
            (vec!["gateway".to_string()], vec!["gateway".to_string()])
        );
        let cli = &built.index.tools[1];
        assert!(cli.path.ends_with("bin/fix_cli.sh") && cli.sha256 != cli.manifest_sha256);

        let tmp = tempfile::tempdir().unwrap();
        let at = tmp.path().join("cfg").join(INDEX_FILE);
        write_index(&at, &built.index).unwrap();
        let view = read_index(&at).unwrap();
        assert!(view.entries.iter().all(Entry::available));
        let later = WriteOptions {
            now: "2026-11-03T08:00:00Z".into(),
            ..opts
        };
        let again = build_index(&later, Some(&view.index)).unwrap();
        assert!(again
            .index
            .tools
            .iter()
            .all(|t| t.installed_at == "2026-11-02T19:00:00Z"));
        assert_eq!(again.index.written_at, "2026-11-03T08:00:00Z");
    }

    #[test]
    fn rfc3339_spells_utc_seconds() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(1_793_642_400), "2026-11-02T18:00:00Z");
        assert_eq!(rfc3339(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(parse_rfc3339_secs("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_rfc3339_secs("2026-11-02T18:00:00Z"),
            Some(1_793_642_400)
        );
        assert_eq!(
            parse_rfc3339_secs("2000-02-29T00:00:00.500Z"),
            Some(951_782_400)
        );
        assert_eq!(parse_rfc3339_secs("2026-02-30T00:00:00Z"), None);
    }

    #[test]
    fn provenance_staleness_respects_origin_last_used_calls_and_install_age() {
        let now = parse_rfc3339_secs("2026-12-10T00:00:00Z").unwrap();
        let make = |origin: &str,
                    installed_at: &str,
                    last_used: Option<&str>,
                    calls_30d: Option<u64>| Provenance {
            name: "t".into(),
            version: "1.0.0".into(),
            summary: "s".into(),
            kind: "cli".into(),
            manifest: "m".into(),
            manifest_sha256: "sha256:".into(),
            origin: origin.into(),
            signer: "none".into(),
            path: "p".into(),
            sha256: "sha256:".into(),
            installed_at: installed_at.into(),
            installed_by: "cli".into(),
            requires: vec![],
            doors: vec!["cli".into()],
            invocable: true,
            last_used: last_used.map(str::to_string),
            calls_30d,
            loadouts: vec![],
        };
        assert!(!make("bundled", "2025-01-01T00:00:00Z", None, Some(0))
            .is_stale_at(now, STALE_WINDOW_SECS));
        assert!(
            !make("local", "2026-12-01T00:00:00Z", None, None).is_stale_at(now, STALE_WINDOW_SECS)
        );
        assert!(
            make("local", "2026-10-01T00:00:00Z", None, None).is_stale_at(now, STALE_WINDOW_SECS)
        );
        // Installed nine days ago and not called yet: the install date counts as its first use.
        assert!(!make("local", "2026-12-01T00:00:00Z", None, Some(0))
            .is_stale_at(now, STALE_WINDOW_SECS));
        assert!(make("local", "2026-10-01T00:00:00Z", None, Some(0))
            .is_stale_at(now, STALE_WINDOW_SECS));
        assert!(!make("local", "yesterday", None, Some(0)).is_stale_at(now, STALE_WINDOW_SECS));
        assert!(!make(
            "pack",
            "2025-01-01T00:00:00Z",
            Some("2026-12-05T00:00:00Z"),
            Some(2)
        )
        .is_stale_at(now, STALE_WINDOW_SECS));
        assert!(make(
            "adopted",
            "2025-01-01T00:00:00Z",
            Some("2026-10-01T00:00:00Z"),
            Some(0)
        )
        .is_stale_at(now, STALE_WINDOW_SECS));
    }
}
