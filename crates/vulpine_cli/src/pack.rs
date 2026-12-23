//! The tool pack (docs/contracts/tool-pack.v1.md): the unit a user
//! downloads. A pack is a gzip-wrapped ustar archive (`ustar.rs`) named `<name>-<version>-<os>-<arch>.tar.gz` that
//! holds `pack.json` plus the files it lists by sha256. Three kinds: `tool` (a tool.v1 `cli` handler with its
//! `tool.toml`), `helper` (a gateway-spawned adapter bound to a config key) and `engine` (a helper with its own
//! runtime or large payload under `runtime/`).
//!
//! This module holds the format (pack.json, the layout rules, the one validator the builder and the verifier share),
//! the tools index's types (`tools-index.v1.json`, signed with `ssh-keygen -Y sign -n vulpine-tools-index`) and
//! `vulpine tool pack <dir>`, the builder. The verifier is `pack_verify.rs`. Nothing here installs a pack.
//!
//! The builder reads `<dir>/pack.toml` (the pack's own declaration), runs `vulpine tool check` on a tool pack and
//! refuses it on any finding, hashes every other file, writes pack.json, and writes the archive deterministically
//! (the same folder gives the same bytes), then reads it back through the verifier's archive layer before it
//! renames it into place. Hidden files are skipped; a symlink, a `pack.json` in the folder or a path outside the
//! layout is refused.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::check::{check, read_folder, CheckOptions};
use crate::manifest::{is_digest, is_tool_name, parse_semver, ToolManifest};
use crate::ustar::{self, path_is_safe, Source};

pub const PACK_SCHEMA: &str = "vulpine.pack.v1";
pub const SOURCE_SCHEMA: &str = "vulpine.pack-source.v1";
pub const INDEX_SCHEMA: &str = "vulpine.tools-index.v1";
pub const PACK_RESULT_SCHEMA: &str = "vulpine.tool-pack.v1";
/// The `ssh-keygen -Y` namespace the tools index is signed under; a signature for any other namespace is refused.
pub const INDEX_SIG_NAMESPACE: &str = "vulpine-tools-index";
/// The Apple Developer Team that signs every first-party Mach-O; `--team-id` names another.
pub const PINNED_TEAM_ID: &str = "JJN98M2477";
/// The allowed-signers file compiled in, a placeholder that pins no key: `vulpine tool verify --index --sig` refuses
/// every index until `--allowed-signers` names a file (or this one holds your keys, each restricted to
/// [`INDEX_SIG_NAMESPACE`]). Public keys only.
pub const PINNED_ALLOWED_SIGNERS: &str = include_str!("../pins/tools-index.allowed_signers");
/// Its principals: none in this build.
pub const PINNED_PRINCIPALS: [&str; 0] = [];
pub const KINDS: [&str; 3] = ["tool", "helper", "engine"];
pub const OSES: [&str; 2] = ["darwin", "linux"];
pub const ARCHES: [&str; 2] = ["arm64", "x86_64"];
pub const SOURCE_FILE: &str = "pack.toml";
pub const PACK_FILE: &str = "pack.json";
/// The most a file read into memory (pack.json, tool.toml, a guide, pack.toml) may hold.
pub const MAX_SMALL_BYTES: u64 = 1 << 20;

/// A config key a helper binds, `section.key` (`ambient.worker_bin`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HelperBinding {
    pub config_key: String,
    pub exec: String,
}

/// `pack.json`, the pack's own record. A v1 reader refuses a field it does not know: a pack that needs a newer
/// field raises `min_gateway` with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackJson {
    pub schema: String,
    pub name: String,
    pub kind: String,
    pub version: String,
    pub os: String,
    pub arch: String,
    pub min_gateway: String,
    pub min_client: String,
    pub requires: Vec<String>,
    pub team_id: String,
    pub entitlements: Vec<String>,
    pub license: String,
    pub source_commit: Option<String>,
    pub check_report_digest: Option<String>,
    pub helper: Option<HelperBinding>,
    /// Every other file in the archive, by path, as `sha256:<hex>`.
    pub files: BTreeMap<String, String>,
}

impl PackJson {
    /// `<name>-<version>-<os>-<arch>.tar.gz`.
    pub fn archive_name(&self) -> String {
        format!(
            "{}-{}-{}-{}.tar.gz",
            self.name, self.version, self.os, self.arch
        )
    }

    /// The program the pack runs: a tool's `handler.exec` is checked against the manifest by the verifier, a
    /// helper's is `helper.exec`.
    pub fn helper_exec(&self) -> Option<&str> {
        self.helper.as_ref().map(|h| h.exec.as_str())
    }
}

/// One `tools[]` entry of `tools-index.v1.json`. Readers ignore fields they do not know (a minor revision adds one).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexEntry {
    pub name: String,
    pub kind: String,
    pub version: String,
    pub os: String,
    pub arch: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
    pub team_id: String,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub egress: Vec<String>,
    #[serde(default)]
    pub approval: Option<String>,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub min_gateway: Option<String>,
    #[serde(default)]
    pub attestation: Option<String>,
}

impl IndexEntry {
    /// The archive's file name: the URL's last segment.
    pub fn file_name(&self) -> &str {
        self.url.rsplit('/').next().unwrap_or(&self.url)
    }
}

/// One `revoked[]` entry: that version of that pack must not install, and an installed copy disables itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revoked {
    pub name: String,
    pub version: String,
    pub reason: String,
}

/// `tools-index.v1.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolsIndex {
    pub schema: String,
    pub generated_at: String,
    pub channel: String,
    #[serde(default)]
    pub min_app: Option<String>,
    pub tools: Vec<IndexEntry>,
    /// The index's minor revision for extension-pack.v1: the first-party extension packs, each pointing at its
    /// record. An older reader ignores the array; a `revoked[]` entry names a pack by its id.
    #[serde(default)]
    pub packs: Vec<extension_pack::PackIndexEntry>,
    #[serde(default)]
    pub revoked: Vec<Revoked>,
}

impl ToolsIndex {
    /// Decode and check an index's bytes (only after its signature verified): the schema, each entry's shape, and
    /// no (name, version, os, arch) twice; each `packs[]` entry's shape and no (id, version) twice.
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let index: Self =
            serde_json::from_slice(bytes).map_err(|e| format!("the index does not decode: {e}"))?;
        if index.schema != INDEX_SCHEMA {
            return Err(format!("the index's schema is not {INDEX_SCHEMA}"));
        }
        let mut seen = std::collections::BTreeSet::new();
        for e in &index.tools {
            let key = (&e.name, &e.version, &e.os, &e.arch);
            if !seen.insert(key) {
                return Err(format!("{} {} is listed twice", e.name, e.version));
            }
            if !KINDS.contains(&e.kind.as_str())
                || !is_pack_name(&e.kind, &e.name)
                || parse_semver(&e.version).is_none()
                || !is_digest(&e.sha256)
            {
                return Err(format!(
                    "the entry for {} does not read as a pack entry",
                    e.name
                ));
            }
        }
        let mut packs = std::collections::BTreeSet::new();
        for p in &index.packs {
            if !packs.insert((&p.id, &p.version)) {
                return Err(format!("pack {} {} is listed twice", p.id, p.version));
            }
            p.check()?;
        }
        Ok(index)
    }

    /// The entry for an archive file name.
    pub fn entry_for(&self, file_name: &str) -> Option<&IndexEntry> {
        self.tools.iter().find(|e| e.file_name() == file_name)
    }

    pub fn revoked(&self, name: &str, version: &str) -> Option<&Revoked> {
        self.revoked
            .iter()
            .find(|r| r.name == name && r.version == version)
    }
}

/// A tool pack is named by its tool (`^[a-z][a-z0-9_]{1,63}$`); a helper or engine by its program
/// (`vulpine-ambient`: lower-case, digits, `_` and `-`).
pub fn is_pack_name(kind: &str, name: &str) -> bool {
    if kind == "tool" {
        return is_tool_name(name);
    }
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
        && (2..=64).contains(&name.len())
}

fn is_token(word: &str, extra: &[u8]) -> bool {
    (1..=128).contains(&word.len())
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
}

fn is_team_id(word: &str) -> bool {
    word.len() == 10
        && word
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

fn is_config_key(word: &str) -> bool {
    let parts: Vec<&str> = word.split('.').collect();
    parts.len() >= 2
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
}

/// Whether `path` may sit in a pack of `kind`: `tool.toml`, `LICENSE` and `*.md` at the top; anything under `bin/`,
/// `golden/` or a `<Name>.app/` bundle; and, for an engine, under `runtime/`.
pub fn layout_allows(kind: &str, path: &str) -> bool {
    if !path_is_safe(path) || path == PACK_FILE {
        return false;
    }
    match path.split_once('/') {
        None => {
            path == "tool.toml"
                || path == "LICENSE"
                || (path.len() > 3
                    && path.ends_with(".md")
                    && crate::manifest::guide_name_is_local(path))
        }
        Some((top, _)) => {
            top == "bin"
                || top == "golden"
                || (top.len() > 4 && top.ends_with(".app"))
                || (kind == "engine" && top == "runtime")
        }
    }
}

/// A typed refusal: `reason` is the stable word, `detail` says which file or field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub reason: &'static str,
    pub detail: String,
}

pub(crate) fn finding(reason: &'static str, detail: impl Into<String>) -> Finding {
    Finding {
        reason,
        detail: detail.into(),
    }
}

/// The one check of a pack.json, shared by the builder and the verifier: `pack_json_invalid` for a field,
/// `layout_invalid` for a path.
pub fn validate_pack_json(p: &PackJson) -> Result<(), Finding> {
    let field = |ok: bool, what: &str| {
        if ok {
            Ok(())
        } else {
            Err(finding("pack_json_invalid", what.to_string()))
        }
    };
    field(p.schema == PACK_SCHEMA, "schema")?;
    field(KINDS.contains(&p.kind.as_str()), "kind")?;
    field(is_pack_name(&p.kind, &p.name), "name")?;
    field(parse_semver(&p.version).is_some(), "version")?;
    field(OSES.contains(&p.os.as_str()), "os")?;
    field(ARCHES.contains(&p.arch.as_str()), "arch")?;
    field(parse_semver(&p.min_gateway).is_some(), "min_gateway")?;
    field(parse_semver(&p.min_client).is_some(), "min_client")?;
    field(is_team_id(&p.team_id), "team_id")?;
    field(
        p.requires.iter().all(|r| is_token(r, b":._-@/")),
        "requires",
    )?;
    field(
        p.entitlements.iter().all(|e| is_token(e, b"._-")),
        "entitlements",
    )?;
    field(is_token(&p.license, b"._-+ ()"), "license")?;
    field(
        p.source_commit.as_deref().is_none_or(|c| {
            c.len() == 40
                && c.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }),
        "source_commit",
    )?;
    field(
        p.check_report_digest.as_deref().is_none_or(is_digest),
        "check_report_digest",
    )?;
    if p.kind == "tool" {
        field(
            p.helper.is_none(),
            "helper (a tool pack binds no config key)",
        )?;
        field(
            p.check_report_digest.is_some(),
            "check_report_digest (a tool pack carries its check report's digest)",
        )?;
        field(p.files.contains_key("tool.toml"), "files (no tool.toml)")?;
    } else {
        let Some(h) = &p.helper else {
            return Err(finding(
                "pack_json_invalid",
                "helper (a helper or engine pack binds a config key)",
            ));
        };
        field(is_config_key(&h.config_key), "helper.config_key")?;
        field(
            p.files.contains_key(&h.exec),
            "helper.exec (not a listed file)",
        )?;
    }
    field(p.files.contains_key("LICENSE"), "files (no LICENSE)")?;
    for (path, digest) in &p.files {
        if !layout_allows(&p.kind, path) {
            return Err(finding("layout_invalid", path.clone()));
        }
        field(is_digest(digest), "files (a digest is malformed)")?;
    }
    Ok(())
}

/// The digest `sha256:<hex>` of some bytes.
pub fn digest_bytes(bytes: &[u8]) -> String {
    hex_digest(Sha256::digest(bytes).as_slice())
}

pub(crate) fn hex_digest(raw: &[u8]) -> String {
    let hex: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    format!("sha256:{hex}")
}

/// Hash a reader to its end, as `sha256:<hex>`, and count its bytes.
pub fn digest_reader(r: &mut dyn Read) -> io::Result<(String, u64)> {
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = r.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    Ok((hex_digest(hasher.finalize().as_slice()), total))
}

/// The check report without its timings, as the bytes its digest is taken over (the same tool gives the same
/// digest on every run).
pub fn stable_report(report: &Value) -> Value {
    match report {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(k, _)| k.as_str() != "ms")
                .map(|(k, v)| (k.clone(), stable_report(v)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(stable_report).collect()),
        other => other.clone(),
    }
}

/// `pack.toml`: what the folder declares about its pack. A tool pack's name and version come from its tool.toml.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PackSource {
    schema: Option<String>,
    kind: String,
    name: Option<String>,
    version: Option<String>,
    os: String,
    arch: String,
    min_gateway: String,
    min_client: String,
    team_id: String,
    license: String,
    #[serde(default)]
    requires: Vec<String>,
    #[serde(default)]
    entitlements: Vec<String>,
    config_key: Option<String>,
    exec: Option<String>,
}

/// What `vulpine tool pack` is told.
#[derive(Clone, Debug)]
pub struct PackOptions {
    /// Where the archive goes.
    pub out_dir: PathBuf,
    /// The commit the pack was built from (CI passes `git rev-parse HEAD`).
    pub source_commit: Option<String>,
    /// Prefixed to the archive's name for the index entry's `url`; the bare name when `None`.
    pub url_base: Option<String>,
    /// The conformance kit's options for a tool pack.
    pub check: CheckOptions,
}

/// A built pack.
#[derive(Clone, Debug)]
pub struct BuiltPack {
    pub archive: PathBuf,
    pub sha256: String,
    pub size: u64,
    pub pack: PackJson,
    /// The `tools[]` entry CI adds to tools-index.v1.json.
    pub index_entry: Value,
    /// Files in the folder that were left out (hidden files).
    pub skipped: Vec<String>,
}

impl BuiltPack {
    pub fn to_json(&self) -> Value {
        json!({
            "schema": PACK_RESULT_SCHEMA,
            "ok": true,
            "archive": self.pack.archive_name(),
            "sha256": self.sha256,
            "size": self.size,
            "pack": self.pack,
            "index_entry": self.index_entry,
            "skipped": self.skipped,
        })
    }
}

/// Why a pack was not built: a finding about the folder (exit 1) or an I/O failure (exit 2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackError {
    Finding(Finding),
    Io(String),
}

impl PackError {
    pub fn to_json(&self) -> Value {
        match self {
            Self::Finding(f) => {
                json!({"schema": PACK_RESULT_SCHEMA, "ok": false, "reason": f.reason, "detail": f.detail})
            }
            Self::Io(e) => {
                json!({"schema": PACK_RESULT_SCHEMA, "ok": false, "reason": "io", "detail": e})
            }
        }
    }
}

fn refuse(reason: &'static str, detail: impl Into<String>) -> PackError {
    PackError::Finding(finding(reason, detail))
}

fn io_err(what: &str) -> impl Fn(io::Error) -> PackError + '_ {
    move |e| PackError::Io(format!("{what}: {e}"))
}

/// One file of the folder: its pack path, absolute path and mode.
struct Planned {
    path: String,
    abs: PathBuf,
    mode: u32,
}

fn collect(
    dir: &Path,
    rel: &str,
    out: &mut Vec<Planned>,
    skipped: &mut Vec<String>,
) -> Result<(), PackError> {
    let mut names: Vec<_> = fs::read_dir(dir)
        .map_err(io_err("a folder does not read"))?
        .collect::<Result<_, _>>()
        .map_err(io_err("a folder does not read"))?;
    names.sort_by_key(fs::DirEntry::file_name);
    for entry in names {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        if rel.is_empty() && name == SOURCE_FILE {
            continue;
        }
        if name.starts_with('.') {
            skipped.push(path);
            continue;
        }
        let meta = fs::symlink_metadata(entry.path()).map_err(io_err("a file does not read"))?;
        if meta.file_type().is_symlink() {
            return Err(refuse("symlink_in_source", path));
        }
        if meta.is_dir() {
            collect(&entry.path(), &path, out, skipped)?;
        } else if meta.is_file() {
            if path == PACK_FILE {
                return Err(refuse(
                    "layout_invalid",
                    "pack.json is written by the builder, not kept in the folder",
                ));
            }
            let mode = if meta.permissions().mode() & 0o111 != 0 {
                0o755
            } else {
                0o644
            };
            out.push(Planned {
                path,
                abs: entry.path(),
                mode,
            });
        } else {
            return Err(refuse("layout_invalid", format!("{path} is not a file")));
        }
    }
    Ok(())
}

fn read_source(dir: &Path) -> Result<PackSource, PackError> {
    let path = dir.join(SOURCE_FILE);
    let text = crate::safe_io::read_regular_string_bounded(&path, MAX_SMALL_BYTES as usize, false)
        .map_err(|error| {
            refuse(
                "source_invalid",
                format!("pack.toml cannot be read ({error})"),
            )
        })?;
    let source: PackSource = toml::from_str(&text)
        .map_err(|e| refuse("source_invalid", e.to_string().trim().to_string()))?;
    if source.schema.as_deref().is_some_and(|s| s != SOURCE_SCHEMA) {
        return Err(refuse(
            "source_invalid",
            format!("pack.toml's schema is not {SOURCE_SCHEMA}"),
        ));
    }
    Ok(source)
}

/// A tool pack's manifest, after `vulpine tool check` passed: its name, version and executable must agree with the
/// pack.
fn checked_manifest(
    dir: &Path,
    source: &PackSource,
    opts: &CheckOptions,
) -> Result<(ToolManifest, String), PackError> {
    let report = check(dir, opts).map_err(|e| PackError::Io(e.0))?;
    if !report.ok() {
        let mut what: Vec<String> = report
            .lint
            .iter()
            .filter(|l| l.severity == crate::manifest::Severity::Error)
            .map(|l| l.rule.to_string())
            .collect();
        what.extend(
            report
                .golden
                .verdicts
                .iter()
                .filter(|v| !v.pass)
                .map(|v| format!("golden {}", v.name)),
        );
        what.extend(report.golden.error.clone());
        return Err(refuse("check_failed", what.join(", ")));
    }
    let digest =
        digest_bytes(&serde_json::to_vec(&stable_report(&report.to_json())).unwrap_or_default());
    let folder = dir.file_name().map(|f| f.to_string_lossy().into_owned());
    let manifest = read_folder(dir, folder.as_deref())
        .map_err(|e| PackError::Io(e.0))?
        .manifest
        .ok_or_else(|| refuse("check_failed", "the manifest fails its lint"))?;
    if manifest.handler.kind != "cli" {
        return Err(refuse(
            "manifest_mismatch",
            "a tool pack carries a cli handler",
        ));
    }
    let exec = manifest.handler.exec.as_deref().unwrap_or("");
    if Path::new(exec).is_absolute() || !path_is_safe(exec) {
        return Err(refuse(
            "manifest_mismatch",
            "handler.exec must name a file inside the pack",
        ));
    }
    for (given, real, what) in [
        (&source.name, &manifest.name, "name"),
        (&source.version, &manifest.version, "version"),
    ] {
        if given.as_ref().is_some_and(|g| g != real) {
            return Err(refuse(
                "manifest_mismatch",
                format!("pack.toml's {what} is not tool.toml's"),
            ));
        }
    }
    Ok((manifest, digest))
}

fn index_entry(
    pack: &PackJson,
    manifest: Option<&ToolManifest>,
    sha256: &str,
    size: u64,
    url_base: Option<&str>,
) -> Value {
    let name = pack.archive_name();
    json!({
        "name": pack.name,
        "kind": pack.kind,
        "version": pack.version,
        "os": pack.os,
        "arch": pack.arch,
        "url": url_base.map_or_else(|| name.clone(), |b| format!("{}/{name}", b.trim_end_matches('/'))),
        "sha256": sha256,
        "size": size,
        "team_id": pack.team_id,
        "capabilities": manifest.map(|m| m.capabilities.clone()).unwrap_or_default(),
        "egress": manifest.map(|m| m.egress.clone()).unwrap_or_default(),
        "approval": manifest.map(|m| m.approval.as_str()),
        "requires": pack.requires,
        "min_gateway": pack.min_gateway,
        "attestation": Value::Null,
    })
}

/// `vulpine tool pack <dir>`: build the pack, write it into `opts.out_dir`, and answer what CI indexes.
pub fn build_pack(dir: &Path, opts: &PackOptions) -> Result<BuiltPack, PackError> {
    let dir = fs::canonicalize(dir).map_err(io_err("the pack folder does not read"))?;
    let source = read_source(&dir)?;
    if !KINDS.contains(&source.kind.as_str()) {
        return Err(refuse("source_invalid", "kind is tool, helper or engine"));
    }
    let mut planned = Vec::new();
    let mut skipped = Vec::new();
    collect(&dir, "", &mut planned, &mut skipped)?;

    let (manifest, name, version, digest, helper) = if source.kind == "tool" {
        if source.config_key.is_some() || source.exec.is_some() {
            return Err(refuse(
                "source_invalid",
                "a tool pack names its executable in tool.toml and binds no config key",
            ));
        }
        let (m, digest) = checked_manifest(&dir, &source, &opts.check)?;
        let (name, version) = (m.name.clone(), m.version.clone());
        (Some(m), name, version, Some(digest), None)
    } else {
        let need = |v: &Option<String>, what: &str| {
            v.clone().ok_or_else(|| {
                refuse(
                    "source_invalid",
                    format!("a {} pack names its {what}", source.kind),
                )
            })
        };
        let helper = HelperBinding {
            config_key: need(&source.config_key, "config_key")?,
            exec: need(&source.exec, "exec")?,
        };
        (
            None,
            need(&source.name, "name")?,
            need(&source.version, "version")?,
            None,
            Some(helper),
        )
    };

    let mut files = BTreeMap::new();
    for p in &planned {
        let mut f = BufReader::new(File::open(&p.abs).map_err(io_err("a file does not read"))?);
        let (d, _) = digest_reader(&mut f).map_err(io_err("a file does not read"))?;
        files.insert(p.path.clone(), d);
    }
    let pack = PackJson {
        schema: PACK_SCHEMA.into(),
        name,
        kind: source.kind.clone(),
        version,
        os: source.os.clone(),
        arch: source.arch.clone(),
        min_gateway: source.min_gateway.clone(),
        min_client: source.min_client.clone(),
        requires: source.requires.clone(),
        team_id: source.team_id.clone(),
        entitlements: source.entitlements.clone(),
        license: source.license.clone(),
        source_commit: opts.source_commit.clone(),
        check_report_digest: digest,
        helper,
        files,
    };
    validate_pack_json(&pack).map_err(PackError::Finding)?;
    if let Some(m) = &manifest {
        let exec = m.handler.exec.as_deref().unwrap_or("");
        if pack.files.get(exec) != m.handler.digest.as_ref() {
            return Err(refuse(
                "manifest_mismatch",
                "handler.exec is not a listed file with handler.digest's sha256",
            ));
        }
    }

    let mut pack_bytes =
        serde_json::to_vec_pretty(&pack).map_err(|e| PackError::Io(e.to_string()))?;
    pack_bytes.push(b'\n');
    let mut sources = vec![Source {
        path: PACK_FILE.into(),
        mode: 0o644,
        size: pack_bytes.len() as u64,
        body: Box::new(pack_bytes.as_slice()),
    }];
    for p in &planned {
        let f = File::open(&p.abs).map_err(io_err("a file does not read"))?;
        let size = f.metadata().map_err(io_err("a file does not read"))?.len();
        sources.push(Source {
            path: p.path.clone(),
            mode: p.mode,
            size,
            body: Box::new(BufReader::new(f)),
        });
    }
    fs::create_dir_all(&opts.out_dir).map_err(io_err("the output folder"))?;
    let final_path = opts.out_dir.join(pack.archive_name());
    let partial = opts
        .out_dir
        .join(format!(".{}.partial", pack.archive_name()));
    let written = (|| -> Result<(), PackError> {
        let out = crate::safe_io::open_write_nofollow(&partial, false, false, 0o644)
            .map_err(io_err("the archive cannot be written"))?;
        let out =
            ustar::write(BufWriter::new(out), sources).map_err(|e| PackError::Io(e.to_string()))?;
        out.into_inner()
            .map_err(|e| PackError::Io(e.to_string()))?
            .sync_all()
            .map_err(io_err("the archive cannot be written"))?;
        // Read it back as the verifier will: a file that changed between its hash and its copy is caught here.
        let back = crate::pack_verify::read_archive(&partial).map_err(|e| match e {
            crate::pack_verify::ArchiveError::Io(e) => PackError::Io(e),
            crate::pack_verify::ArchiveError::Finding(f) => PackError::Finding(f),
        })?;
        if back.pack != pack {
            return Err(refuse(
                "write_failed",
                "the archive does not read back as written",
            ));
        }
        if let Some(f) = crate::pack_verify::unread_universal(&back) {
            return Err(PackError::Finding(f));
        }
        Ok(())
    })();
    if let Err(e) = written {
        crate::best_effort::remove_file(&partial);
        return Err(e);
    }
    fs::rename(&partial, &final_path).map_err(io_err("the archive cannot be renamed"))?;
    let mut f = BufReader::new(File::open(&final_path).map_err(io_err("the archive"))?);
    let (sha256, size) = digest_reader(&mut f).map_err(io_err("the archive"))?;
    let index_entry = index_entry(
        &pack,
        manifest.as_ref(),
        &sha256,
        size,
        opts.url_base.as_deref(),
    );
    Ok(BuiltPack {
        archive: final_path,
        sha256,
        size,
        pack,
        index_entry,
        skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack() -> PackJson {
        PackJson {
            schema: PACK_SCHEMA.into(),
            name: "vulpine-ambient".into(),
            kind: "helper".into(),
            version: "1.0.0".into(),
            os: "darwin".into(),
            arch: "arm64".into(),
            min_gateway: "0.1.0".into(),
            min_client: "0.1.0".into(),
            requires: vec!["tcc:microphone".into()],
            team_id: PINNED_TEAM_ID.into(),
            entitlements: vec!["com.apple.security.device.audio-input".into()],
            license: "MIT".into(),
            source_commit: None,
            check_report_digest: None,
            helper: Some(HelperBinding {
                config_key: "ambient.worker_bin".into(),
                exec: "bin/vulpine-ambient".into(),
            }),
            files: [
                ("LICENSE".to_string(), digest_bytes(b"l")),
                ("bin/vulpine-ambient".to_string(), digest_bytes(b"x")),
            ]
            .into_iter()
            .collect(),
        }
    }

    /// One edit of a valid pack.json.
    type Mutate = Box<dyn Fn(&mut PackJson)>;

    #[test]
    fn pack_json_validator_names_the_field() {
        assert_eq!(validate_pack_json(&pack()), Ok(()));
        let cases: Vec<(Mutate, &str, &str)> = vec![
            (
                Box::new(|p: &mut PackJson| p.kind = "plugin".into()),
                "pack_json_invalid",
                "kind",
            ),
            (
                Box::new(|p: &mut PackJson| p.team_id = "short".into()),
                "pack_json_invalid",
                "team_id",
            ),
            (
                Box::new(|p: &mut PackJson| p.helper = None),
                "pack_json_invalid",
                "helper (a helper or engine pack binds a config key)",
            ),
            (
                Box::new(|p: &mut PackJson| {
                    p.files
                        .insert("runtime/model.bin".into(), digest_bytes(b"m"));
                }),
                "layout_invalid",
                "runtime/model.bin",
            ),
            (
                Box::new(|p: &mut PackJson| {
                    p.files.insert("pack.json".into(), digest_bytes(b"p"));
                }),
                "layout_invalid",
                "pack.json",
            ),
            (
                Box::new(|p: &mut PackJson| {
                    p.files.remove("LICENSE");
                }),
                "pack_json_invalid",
                "files (no LICENSE)",
            ),
            (
                Box::new(|p: &mut PackJson| p.kind = "tool".into()),
                "pack_json_invalid",
                "name",
            ),
        ];
        for (mutate, reason, detail) in cases {
            let mut p = pack();
            mutate(&mut p);
            assert_eq!(
                validate_pack_json(&p),
                Err(finding(reason, detail)),
                "{detail}"
            );
        }
        let mut engine = pack();
        engine.kind = "engine".into();
        engine
            .files
            .insert("runtime/model.bin".into(), digest_bytes(b"m"));
        assert_eq!(validate_pack_json(&engine), Ok(()));
    }

    #[test]
    fn pack_index_decode_refuses_twins_and_bad_entries() {
        let entry = json!({"name": "plant_pack", "kind": "tool", "version": "1.0.0", "os": "darwin",
            "arch": "arm64", "url": "https://example.invalid/r/plant_pack-1.0.0-darwin-arm64.tar.gz",
            "sha256": digest_bytes(b"a"), "size": 1, "team_id": PINNED_TEAM_ID, "future_field": 1});
        let doc = |tools: Vec<Value>| {
            serde_json::to_vec(
                &json!({"schema": INDEX_SCHEMA, "generated_at": "x", "channel": "stable",
                "tools": tools}),
            )
            .unwrap()
        };
        let index = ToolsIndex::decode(&doc(vec![entry.clone()])).unwrap();
        assert_eq!(
            index
                .entry_for("plant_pack-1.0.0-darwin-arm64.tar.gz")
                .map(|e| e.size),
            Some(1)
        );
        assert!(ToolsIndex::decode(&doc(vec![entry.clone(), entry.clone()])).is_err());
        let mut bad = entry;
        bad["sha256"] = json!("abc");
        assert!(ToolsIndex::decode(&doc(vec![bad])).is_err());
    }

    #[test]
    fn pack_stable_report_drops_every_timing() {
        let r = json!({"ms": 3.2, "golden": {"ms": 1, "verdicts": [{"name": "a", "ms": 0.4, "pass": true}]}});
        assert_eq!(
            stable_report(&r),
            json!({"golden": {"verdicts": [{"name": "a", "pass": true}]}})
        );
    }
}
