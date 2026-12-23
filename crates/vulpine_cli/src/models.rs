//! `vulpine models` (`pins/models.toml`, `pins/staged-models.toml`): the model pins, and where each
//! one lives on disk.
//!
//! A pin is a file with a URL, a full sha256, a byte count and a license line: every `[[<group>.models]]` entry,
//! a decision model's run tarball when the manifest pins one
//! (`[decision.run]`, kind `archive`: fetched and verified here, not
//! unpacked) and every `[[model]]` of `staged-models.toml` that has a URL
//! (the group is the first segment of its path). A file may sit in subfolders (the Parakeet bundle's
//! `encoder.mlmodelc/weights/weight.bin`). A Hugging Face snapshot pinned by revision only (the decision
//! model's base) carries no per-file digest, so it is listed as `unpinned` and never fetched by this command.
//!
//! Every row also says whether a fresh install needs it (`requires`: required, optional, shadow, first_use) and whether it may be
//! redistributed. A row this command cannot fetch yet is `held`, with the words why: its sha256
//! is not known yet (`sha256 = "pending"`), or it has no URL because it is not
//! redistributable (the sound detector: convert it yourself).
//!
//! Two layouts. The default is one folder per model family under `~/Library/Application Support/Vulpine/models`
//! (`--root` or `VULPINE_MODELS_DIR` moves it). `--layout manifest` writes to the
//! manifest's prefix-relative `dir` under `--prefix` (`VULPINE_PREFIX`, else the home folder), the layout a gateway
//! reads. The manifest is compiled into the binary; `--manifest <file>` reads another. Whoever wrote it, a file goes
//! only into a models folder: the root, or one of [`MANIFEST_ROOTS`] ([`Layout::refusal`]).

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// The pins this binary was built with (`pins/models.toml`).
pub const EMBEDDED_MANIFEST: &str = include_str!("../pins/models.toml");
/// The small in-process models this binary was built with (`pins/staged-models.toml`).
pub const EMBEDDED_STAGED: &str = include_str!("../pins/staged-models.toml");
/// Where a staged model goes, relative to the prefix (the manifest layout's folder for them).
pub const STAGED_DIR: &str = "Library/Application Support/Foxline/models";
/// The folders under the prefix that the manifest layout writes in. A manifest is a file anybody may hand over, so what
/// counts as a models folder is said here: with a `dir` of its own choice it could put a file where a login or a shell
/// runs it.
pub const MANIFEST_ROOTS: &[&str] = &[
    ".local/state/vulpine/models",
    "Library/Application Support/Vulpine/models",
    STAGED_DIR,
];
/// The sha256 a row carries until somebody has read it off the file.
pub const PENDING_SHA256: &str = "pending";
/// What `vulpine models fetch` fetches when no group or id is named.
pub const DEFAULT_GROUPS: &[&str] = &["tts", "decision"];
/// The state file that records a model reused in place from the Hugging Face cache.
pub const STATE_FILE: &str = "models-state.json";
pub const STATE_SCHEMA: &str = "vulpine.models-state.v1";
/// The suffix of a download in progress; it survives a failed run so the next one resumes it.
pub const PARTIAL_SUFFIX: &str = ".partial";

const CHUNK: usize = 1 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A file used as fetched.
    File,
    /// A tarball the user unpacks (the decision model's run).
    Archive,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::File => "file",
            Kind::Archive => "archive",
        }
    }
}

/// Whether a fresh install needs a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Requires {
    /// The gateway does not run without it (STT, the voice, end of speech).
    Required,
    /// The user may tick it (the fallback voice, the sound detector, the mood bank).
    Optional,
    /// Only a shadow (evaluation-only) path reads it (the decision model); a fresh install never fetches it.
    Shadow,
    /// Fetched by the gateway when a spoken turn first needs it, never by setup (Parakeet).
    FirstUse,
}

impl Requires {
    pub fn word(self) -> &'static str {
        match self {
            Requires::Required => "required",
            Requires::Optional => "optional",
            Requires::Shadow => "shadow",
            Requires::FirstUse => "first_use",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "required" => Some(Requires::Required),
            "optional" => Some(Requires::Optional),
            "shadow" => Some(Requires::Shadow),
            "first_use" => Some(Requires::FirstUse),
            _ => None,
        }
    }
}

/// One fetchable model file at its pinned digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    /// `<group>/<file>`, unique in the manifest.
    pub id: String,
    /// The manifest table it came from (`tts`, `tts-bank`, `decision`, `wyoming-kokoro`, `parakeet`), or a staged
    /// model's first path segment (`cuelight-nano`).
    pub group: String,
    /// The file's path under its family folder: one segment, or a relative path without `.` or `..` segments.
    pub file: String,
    pub url: String,
    pub sha256: String,
    pub bytes: u64,
    pub license: String,
    /// The manifest's prefix-relative folder (the manifest layout); `None` for an entry without one.
    pub dir: Option<String>,
    pub kind: Kind,
    pub requires: Requires,
    pub redistributable: bool,
    /// Why it may not be redistributed (set when `redistributable` is false).
    pub redistributable_reason: Option<String>,
}

/// Why a row is listed but not fetched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldWhy {
    /// `sha256 = "pending"`: nobody has read the digest off the file yet.
    Pending,
    /// No URL: the bytes may not be redistributed; the user builds or stages them.
    NotRedistributable,
}

impl HeldWhy {
    pub fn word(self) -> &'static str {
        match self {
            HeldWhy::Pending => "pending",
            HeldWhy::NotRedistributable => "not_redistributable",
        }
    }
}

/// A row the catalog lists that this command does not fetch, with the words why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub id: String,
    pub group: String,
    pub file: String,
    pub bytes: u64,
    pub url: Option<String>,
    pub license: String,
    pub requires: Requires,
    pub why: HeldWhy,
    pub reason: String,
}

/// A model the manifest pins by revision only: listed, never fetched here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unpinned {
    pub group: String,
    pub repo: String,
    pub revision: String,
    pub license: Option<String>,
    pub reason: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestError(pub String);

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Manifest {
    pub pins: Vec<Pin>,
    pub unpinned: Vec<Unpinned>,
    pub held: Vec<Held>,
}

/// What a selection names: the pins to fetch and the rows held back with their reasons.
#[derive(Debug, Clone, Default)]
pub struct Selection<'m> {
    pub pins: Vec<&'m Pin>,
    pub held: Vec<&'m Held>,
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn text<'a>(table: &'a toml::Table, key: &str) -> Option<&'a str> {
    table.get(key).and_then(toml::Value::as_str)
}

/// A file path under a family folder: one or more plain segments, none empty, none starting with a dot, and no
/// backslash or control character anywhere.
fn plain_relative(file: &str) -> bool {
    !file.is_empty()
        && !file.contains(|c: char| c == '\\' || c.is_control())
        && !file.starts_with('/')
        && file
            .split('/')
            .all(|seg| !seg.is_empty() && !seg.starts_with('.'))
}

/// A `dir` under the prefix: relative, with no empty, `.` or `..` segment. Unlike a file's or a group's, a segment may
/// start with a dot: the shipped pins live under `.local/state`. Which folders may be written is [`MANIFEST_ROOTS`].
fn plain_dir(dir: &str) -> bool {
    crate::models_fetch::archive_relative_ok(dir)
}

/// Where a pin's row came from: a manifest group's file entry or a staged `[[model]]`.
struct Row<'a> {
    group: String,
    entry: &'a toml::Table,
    file: String,
    url_key: &'static str,
    kind: Kind,
    license_key: &'static str,
    dir: Option<String>,
}

impl Manifest {
    /// Parse the manifest's text; every pin must carry a full sha256, a positive byte count, an https or file URL
    /// and a license line, else the whole manifest is refused.
    pub fn parse(source: &str) -> Result<Self, ManifestError> {
        let root: toml::Table =
            toml::from_str(source).map_err(|e| ManifestError(format!("models.toml: {e}")))?;
        let mut manifest = Manifest::default();
        let mut problems = Vec::new();
        if let Some(staged) = root.get("model").and_then(toml::Value::as_array) {
            for entry in staged {
                let Some(entry) = entry.as_table() else {
                    problems.push("[[model]] holds a non-table".to_string());
                    continue;
                };
                let path = text(entry, "path").unwrap_or_default();
                let (group, file) = match path.split_once('/') {
                    Some((group, file)) => (group.to_string(), file.to_string()),
                    None => (
                        text(entry, "name").unwrap_or_default().to_string(),
                        path.to_string(),
                    ),
                };
                manifest.push_row(
                    Row {
                        dir: Some(format!("{STAGED_DIR}/{group}")),
                        group,
                        entry,
                        file,
                        url_key: "url",
                        kind: Kind::File,
                        license_key: "origin",
                    },
                    &mut problems,
                );
            }
        }
        for (group, value) in &root {
            let Some(table) = value.as_table() else {
                continue;
            };
            let models = table.get("models").and_then(toml::Value::as_array);
            for entry in models.into_iter().flatten() {
                let Some(entry) = entry.as_table() else {
                    problems.push(format!("[[{group}.models]] holds a non-table"));
                    continue;
                };
                manifest.push_row(
                    Row {
                        group: group.clone(),
                        entry,
                        file: text(entry, "file").unwrap_or_default().to_string(),
                        url_key: "url",
                        kind: Kind::File,
                        license_key: "license",
                        dir: text(entry, "dir").map(str::to_string),
                    },
                    &mut problems,
                );
            }
            if let Some(run) = table.get("run").and_then(toml::Value::as_table) {
                let name = text(run, "name").unwrap_or_default();
                manifest.push_row(
                    Row {
                        group: group.clone(),
                        entry: run,
                        file: format!("{name}.tar.gz"),
                        url_key: "source",
                        kind: Kind::Archive,
                        license_key: "license",
                        dir: text(run, "dir").map(str::to_string),
                    },
                    &mut problems,
                );
            }
            if let Some(base) = table.get("base").and_then(toml::Value::as_table) {
                manifest.push_unpinned(
                    group,
                    base,
                    "a Hugging Face snapshot pinned by revision (two files by digest): fetch it with a Hugging Face client",
                );
            }
            // A table pinned by revision whose files are not listed one by one (the Parakeet bundle has rows now).
            if table.contains_key("repo") && table.contains_key("revision") && models.is_none() {
                manifest.push_unpinned(
                    group,
                    table,
                    "pinned by revision only, no per-file digest yet: fetched by hand from its repo at that revision",
                );
            }
        }
        let mut seen = BTreeMap::new();
        let ids = manifest.pins.iter().map(|p| &p.id);
        for id in ids.chain(manifest.held.iter().map(|h| &h.id)) {
            if seen.insert(id.clone(), ()).is_some() {
                problems.push(format!("{id} is pinned twice"));
            }
        }
        if problems.is_empty() {
            Ok(manifest)
        } else {
            Err(ManifestError(format!(
                "models.toml: {}",
                problems.join("; ")
            )))
        }
    }

    fn push_row(&mut self, row: Row<'_>, problems: &mut Vec<String>) {
        let Row {
            group,
            entry,
            file,
            url_key,
            kind,
            license_key,
            dir,
        } = row;
        let id = format!("{group}/{file}");
        let url = text(entry, url_key).map(str::to_string);
        let sha256 = text(entry, "sha256").unwrap_or_default().to_string();
        let bytes = entry
            .get("bytes")
            .and_then(toml::Value::as_integer)
            .unwrap_or(0);
        let license = text(entry, license_key)
            .unwrap_or_default()
            .trim()
            .to_string();
        let requires = match entry.get("requires") {
            None => Requires::Optional,
            Some(v) => v.as_str().and_then(Requires::parse).unwrap_or_else(|| {
                problems.push(format!(
                    "{id}: requires is required, optional, shadow or first_use"
                ));
                Requires::Optional
            }),
        };
        let redistributable = entry
            .get("redistributable")
            .and_then(toml::Value::as_bool)
            .unwrap_or(true);
        let reason = text(entry, "redistributable_reason")
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .map(str::to_string);
        if !redistributable && reason.is_none() {
            problems.push(format!(
                "{id}: redistributable = false needs a redistributable_reason"
            ));
        }
        if !plain_relative(&file) {
            problems.push(format!(
                "{id}: the file name must be plain path segments (no empty, dot or dot-dot segment)"
            ));
        }
        // A `--manifest` file is not ours, and both of these become folders (`Layout::dest`).
        if !plain_relative(&group) {
            problems.push(format!(
                "{id}: the group name must be plain path segments (no empty, dot or dot-dot segment)"
            ));
        }
        if dir.as_deref().is_some_and(|d| !plain_dir(d)) {
            problems.push(format!(
                "{id}: the dir must be plain path segments under the prefix (relative, no empty, `.` or `..` segment)"
            ));
        }
        let pending = sha256 == PENDING_SHA256;
        if !pending && !is_hex64(&sha256) {
            problems.push(format!("{id}: sha256 is not a full lowercase sha256"));
        }
        if bytes <= 0 {
            problems.push(format!("{id}: bytes must be a positive count"));
        }
        if license.is_empty() {
            problems.push(format!("{id}: no license line"));
        }
        let bytes = u64::try_from(bytes).unwrap_or(0);
        // Or `archive:<relative path>`, a file in the archive folder (models_fetch::resolve_source).
        let url_ok = |u: &str| {
            u.starts_with("https://")
                || u.starts_with("file://")
                || u.strip_prefix(crate::models_fetch::ARCHIVE_SCHEME)
                    .is_some_and(crate::models_fetch::archive_relative_ok)
        };
        match &url {
            Some(u) if !url_ok(u) => problems.push(format!(
                "{id}: the URL must be https:// or file://, or archive:<relative path>"
            )),
            None if redistributable => problems.push(format!(
                "{id}: the URL must be https:// or file://, or archive:<relative path>"
            )),
            _ => {}
        }
        let held = |why: HeldWhy, reason: String| Held {
            id: id.clone(),
            group: group.clone(),
            file: file.clone(),
            bytes,
            url: url.clone(),
            license: license.clone(),
            requires,
            why,
            reason,
        };
        if url.is_none() {
            let why = reason.clone().unwrap_or_default();
            self.held.push(held(
                HeldWhy::NotRedistributable,
                format!("not offered: {why}"),
            ));
            return;
        }
        if pending {
            self.held.push(held(
                HeldWhy::Pending,
                "its sha256 is not known yet, so it is not fetched".to_string(),
            ));
            return;
        }
        self.pins.push(Pin {
            id,
            group,
            file,
            url: url.unwrap_or_default(),
            sha256,
            bytes,
            license,
            dir,
            kind,
            requires,
            redistributable,
            redistributable_reason: reason,
        });
    }

    fn push_unpinned(&mut self, group: &str, table: &toml::Table, reason: &'static str) {
        self.unpinned.push(Unpinned {
            group: group.to_string(),
            repo: text(table, "repo").unwrap_or_default().to_string(),
            revision: text(table, "revision").unwrap_or_default().to_string(),
            license: text(table, "license").map(str::to_string),
            reason,
        });
    }

    /// The embedded catalog: `models.toml` and `staged-models.toml`, as one manifest.
    pub fn embedded() -> Result<Self, ManifestError> {
        let mut manifest = Manifest::parse(EMBEDDED_MANIFEST)?;
        let staged = Manifest::parse(EMBEDDED_STAGED)
            .map_err(|e| ManifestError(e.0.replacen("models.toml", "staged-models.toml", 1)))?;
        manifest.merge(staged)?;
        Ok(manifest)
    }

    /// Add another manifest's rows; an id in both is refused.
    pub fn merge(&mut self, other: Manifest) -> Result<(), ManifestError> {
        for id in other
            .pins
            .iter()
            .map(|p| &p.id)
            .chain(other.held.iter().map(|h| &h.id))
        {
            if self.pins.iter().any(|p| &p.id == id) || self.held.iter().any(|h| &h.id == id) {
                return Err(ManifestError(format!("models.toml: {id} is pinned twice")));
            }
        }
        self.pins.extend(other.pins);
        self.unpinned.extend(other.unpinned);
        self.held.extend(other.held);
        Ok(())
    }

    /// The pins `names` select: a group name selects its pins, an id selects one; none selects [`DEFAULT_GROUPS`].
    pub fn select(&self, names: &[String]) -> Result<Vec<&Pin>, ManifestError> {
        self.choose(names, None).map(|s| s.pins)
    }

    /// The pins and held rows `names` select, narrowed to one `requires` level when given. No names selects every
    /// row of that level, or the [`DEFAULT_GROUPS`] it pins without one. A name that matches nothing is refused.
    pub fn choose(
        &self,
        names: &[String],
        requires: Option<Requires>,
    ) -> Result<Selection<'_>, ManifestError> {
        let level = |r: Requires| requires.is_none_or(|want| want == r);
        let wanted: Vec<&str> = match (names.is_empty(), requires) {
            (true, Some(_)) => {
                let mut groups: Vec<&str> = Vec::new();
                let all = self.pins.iter().map(|p| p.group.as_str());
                for g in all.chain(self.held.iter().map(|h| h.group.as_str())) {
                    if !groups.contains(&g) {
                        groups.push(g);
                    }
                }
                groups
            }
            // A default group this manifest does not pin is left out; with neither, the first one's refusal says so.
            (true, None) => {
                let pinned = |group: &&str| {
                    self.pins.iter().any(|p| p.group == *group)
                        || self.held.iter().any(|h| h.group == *group)
                };
                let here: Vec<&str> = DEFAULT_GROUPS.iter().copied().filter(pinned).collect();
                if here.is_empty() {
                    DEFAULT_GROUPS.to_vec()
                } else {
                    here
                }
            }
            (false, _) => names.iter().map(String::as_str).collect(),
        };
        let mut out = Selection::default();
        for name in wanted {
            let hit = |group: &str, id: &str| group == name || id == name;
            let pins: Vec<&Pin> = self.pins.iter().filter(|p| hit(&p.group, &p.id)).collect();
            let held: Vec<&Held> = self.held.iter().filter(|h| hit(&h.group, &h.id)).collect();
            if pins.is_empty() && held.is_empty() {
                let hint = if self.unpinned.iter().any(|u| u.group == name) {
                    " (it is pinned by revision only; see `vulpine models list`)"
                } else {
                    ""
                };
                return Err(ManifestError(format!(
                    "no model or group named {name}{hint}"
                )));
            }
            for pin in pins.into_iter().filter(|p| level(p.requires)) {
                if !out.pins.iter().any(|p| p.id == pin.id) {
                    out.pins.push(pin);
                }
            }
            for h in held.into_iter().filter(|h| level(h.requires)) {
                if !out.held.iter().any(|x| x.id == h.id) {
                    out.held.push(h);
                }
            }
        }
        Ok(out)
    }

    /// Every pin (for `list` and `verify` without names).
    pub fn all(&self) -> Vec<&Pin> {
        self.pins.iter().collect()
    }
}

/// Where the models go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Layout {
    /// One folder per model family under this root (the app's layout).
    Root(PathBuf),
    /// The manifest's own `dir` under this prefix (the folders a gateway reads).
    Manifest { prefix: PathBuf },
}

/// `~/Library/Application Support/Vulpine/models` under `home`.
pub fn default_root(home: &Path) -> PathBuf {
    home.join("Library/Application Support/Vulpine/models")
}

impl Layout {
    /// The file a pin is fetched to.
    pub fn dest(&self, pin: &Pin) -> PathBuf {
        match self {
            Layout::Root(root) => {
                let family = pin
                    .dir
                    .as_deref()
                    .and_then(|d| Path::new(d).file_name())
                    .and_then(|n| n.to_str())
                    .unwrap_or(&pin.group);
                root.join(family).join(&pin.file)
            }
            Layout::Manifest { prefix } => match &pin.dir {
                Some(dir) => prefix.join(dir).join(&pin.file),
                // An entry without a dir goes under `<state root>/<group>/models` (wyoming-kokoro).
                None => admin_markers::roots::resolve_in(prefix, admin_markers::roots::Root::State)
                    .path
                    .join(&pin.group)
                    .join("models")
                    .join(&pin.file),
            },
        }
    }

    /// The models folder a pin's file has to stay in, or why the manifest's `dir` names none.
    pub(crate) fn models_folder(&self, pin: &Pin) -> Result<PathBuf, String> {
        match (self, &pin.dir) {
            (Layout::Root(root), _) => Ok(root.clone()),
            (Layout::Manifest { prefix }, Some(dir)) => MANIFEST_ROOTS
                .iter()
                .find(|root| Path::new(dir).starts_with(root))
                .map(|root| prefix.join(root))
                .ok_or_else(|| {
                    format!(
                        "the manifest puts it in {dir}, which is not a models folder: --layout manifest writes only in {}",
                        MANIFEST_ROOTS.join(", ")
                    )
                }),
            (Layout::Manifest { prefix }, None) => Ok(admin_markers::roots::resolve_in(
                prefix,
                admin_markers::roots::Root::State,
            )
            .path),
        }
    }

    /// Whether the manifest layout knows the pin's folder; the default layout always does.
    pub fn takes(&self, pin: &Pin) -> bool {
        self.models_folder(pin).is_ok()
    }

    /// Why nothing may be written for `pin`, or `None`: its folder is no models folder, or a link below the models
    /// folder leads out of it. The models folder may itself be a link: that is the user's choice, not the manifest's.
    pub fn refusal(&self, pin: &Pin) -> Option<String> {
        let models = match self.models_folder(pin) {
            Ok(models) => models,
            Err(why) => return Some(why),
        };
        // Not there yet: nothing below it can be a link.
        let real_models = fs::canonicalize(&models).ok()?;
        let dest = self.dest(pin);
        let folder = dest.parent()?;
        let real = folder
            .ancestors()
            .find_map(|part| fs::canonicalize(part).ok())?;
        (!real.starts_with(&real_models)).then(|| {
            format!(
                "{} leads out of the models folder {} through a symbolic link: nothing is written there. Link the models folder itself, or name another one with --root",
                folder.display(),
                models.display()
            )
        })
    }

    /// The state file (reused-in-place records).
    pub fn state_file(&self) -> PathBuf {
        match self {
            Layout::Root(root) => root.join(STATE_FILE),
            Layout::Manifest { prefix } => {
                admin_markers::roots::resolve_in(prefix, admin_markers::roots::Root::State)
                    .path
                    .join(STATE_FILE)
            }
        }
    }

    /// The folder everything goes under: the root, or the prefix.
    pub fn base(&self) -> &Path {
        match self {
            Layout::Root(root) => root,
            Layout::Manifest { prefix } => prefix,
        }
    }

    pub fn word(&self) -> &'static str {
        match self {
            Layout::Root(_) => "root",
            Layout::Manifest { .. } => "manifest",
        }
    }
}

/// The download-in-progress file beside `dest`.
pub fn partial_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(PARTIAL_SUFFIX);
    dest.with_file_name(name)
}

/// sha256 of a file, read in 1 MiB blocks.
pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = crate::safe_io::open_regular(path, true)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A model reused in place from a shared cache (never moved, never rewritten).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reused {
    pub path: PathBuf,
    pub sha256: String,
}

/// The state file's records, by pin id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    pub reused: BTreeMap<String, Reused>,
}

impl State {
    /// Read the state file; a missing or unreadable one is an empty state (it only ever records reuse).
    pub fn read(path: &Path) -> Self {
        let Ok(bytes) = crate::safe_io::read_regular_bounded(path, 4 * 1024 * 1024, true) else {
            return State::default();
        };
        let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
            return State::default();
        };
        let mut state = State::default();
        if let Some(map) = value.get("reused").and_then(Value::as_object) {
            for (id, entry) in map {
                if let (Some(path), Some(sha256)) = (
                    entry.get("path").and_then(Value::as_str),
                    entry.get("sha256").and_then(Value::as_str),
                ) {
                    state.reused.insert(
                        id.clone(),
                        Reused {
                            path: PathBuf::from(path),
                            sha256: sha256.to_string(),
                        },
                    );
                }
            }
        }
        state
    }

    /// Write it atomically (a sibling file renamed over it).
    pub fn write(&self, path: &Path) -> io::Result<()> {
        let reused: serde_json::Map<String, Value> = self
            .reused
            .iter()
            .map(|(id, r)| {
                (
                    id.clone(),
                    json!({"path": r.path.to_string_lossy(), "sha256": r.sha256}),
                )
            })
            .collect();
        let body = json!({"schema": STATE_SCHEMA, "reused": reused});
        let text = format!("{body:#}\n");
        crate::safe_io::write_atomic_nofollow(path, text.as_bytes(), 0o600)
    }
}

/// What is on disk for a pin, without hashing (`list`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Presence {
    Missing,
    /// A resumable download of this many bytes.
    Partial(u64),
    /// The file has the pinned size (its digest is `verify`'s to check).
    Present,
    /// The file exists at another size.
    WrongSize(u64),
    /// Reused in place from a shared cache.
    Reused(PathBuf),
}

impl Presence {
    pub fn word(&self) -> &'static str {
        match self {
            Presence::Missing => "missing",
            Presence::Partial(_) => "partial",
            Presence::Present => "present",
            Presence::WrongSize(_) => "wrong_size",
            Presence::Reused(_) => "reused",
        }
    }
}

/// The file a pin is used from: its own dest when present, else a recorded reuse, else the dest it would go to.
pub fn effective_path(pin: &Pin, layout: &Layout, state: &State) -> PathBuf {
    let dest = layout.dest(pin);
    if dest.exists() {
        return dest;
    }
    match state.reused.get(&pin.id) {
        Some(r) if r.sha256 == pin.sha256 => r.path.clone(),
        _ => dest,
    }
}

pub fn presence(pin: &Pin, layout: &Layout, state: &State) -> Presence {
    let dest = layout.dest(pin);
    if let Ok(meta) = fs::metadata(&dest) {
        return if meta.len() == pin.bytes {
            Presence::Present
        } else {
            Presence::WrongSize(meta.len())
        };
    }
    if let Some(r) = state.reused.get(&pin.id) {
        if r.sha256 == pin.sha256 && r.path.is_file() {
            return Presence::Reused(r.path.clone());
        }
    }
    match fs::metadata(partial_path(&dest)) {
        Ok(meta) => Presence::Partial(meta.len()),
        Err(_) => Presence::Missing,
    }
}

/// The host a URL names (for the list's one-line view; the full URL is in the JSON).
pub fn url_host(url: &str) -> &str {
    if url.starts_with(crate::models_fetch::ARCHIVE_SCHEME) {
        return "archive folder";
    }
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    match rest.split('/').next() {
        Some("") | None => "local file",
        Some(host) => host,
    }
}

/// One pin as the list's JSON row.
pub fn pin_json(pin: &Pin, layout: &Layout, state: &State) -> Value {
    let presence = presence(pin, layout, state);
    let mut row = json!({
        "id": pin.id,
        "group": pin.group,
        "file": pin.file,
        "kind": pin.kind.word(),
        "bytes": pin.bytes,
        "sha256": pin.sha256,
        "license": pin.license,
        "url": pin.url,
        "path": effective_path(pin, layout, state).to_string_lossy(),
        "state": presence.word(),
        "requires": pin.requires.word(),
        "redistributable": pin.redistributable,
    });
    if let Some(reason) = &pin.redistributable_reason {
        row["redistributable_reason"] = json!(reason);
    }
    match presence {
        Presence::Partial(n) | Presence::WrongSize(n) => row["on_disk_bytes"] = json!(n),
        _ => {}
    }
    row
}

pub fn held_json(h: &Held) -> Value {
    json!({
        "id": h.id,
        "group": h.group,
        "file": h.file,
        "bytes": h.bytes,
        "url": h.url,
        "license": h.license,
        "requires": h.requires.word(),
        "state": h.why.word(),
        "reason": h.reason,
    })
}

pub fn unpinned_json(u: &Unpinned) -> Value {
    json!({
        "group": u.group,
        "repo": u.repo,
        "revision": u.revision,
        "license": u.license,
        "reason": u.reason,
    })
}

/// Bytes as the progress and list lines show them.
pub fn human_bytes(n: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    let n = n as f64;
    if n >= 1024.0 * MIB {
        format!("{:.2} GiB", n / (1024.0 * MIB))
    } else {
        format!("{:.1} MiB", n / MIB)
    }
}
