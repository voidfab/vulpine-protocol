//! A pack's folder on disk, the record writer (`vulpine pack build`) and the tools index's `packs[]` entry.
//!
//! Folder layout (docs/contracts/extension-pack.v1.md): `extension-pack.toml` (or a built `extension-pack.json`), each
//! inline file at `<component id>/<path>` (or, in a source, `<from>/<path>`), and each tool-pack archive a component
//! names beside the manifest when it is present. The build fills every hash it can compute, checks the result as a
//! record with the same validator, and writes a self-contained folder: the record, each inline file at its canonical
//! place and each archive present. The same source always gives the same bytes (no clock, no host, sorted keys).

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::manifest::{Component as PackComponent, ExtensionPack, RECORD_FILE, SOURCE_FILE};
use crate::range::parse_semver;
use crate::validate::{
    is_component_id, is_digest, is_inline_path, is_pack_id, is_pending, sha256_digest, validate,
    Facts, InlineFiles, Lookup, Mode, Report, INLINE_FILE_MAX,
};

/// The build's report schema.
pub const BUILD_SCHEMA: &str = "vulpine.extension-pack-build.v1";

/// Inline files read from a pack's folder: `<dir>/<from or component id>/<path>`. A symlink is refused, so a
/// folder cannot point the build at a file it does not hold.
pub struct FolderFiles {
    pub dir: PathBuf,
    /// A source reads `from`; a record's files always sit at `<component id>/<path>`.
    pub mode: Mode,
}

impl FolderFiles {
    pub fn path_of(&self, c: &PackComponent, path: &str) -> PathBuf {
        let folder = match (self.mode, c.from.as_deref()) {
            (Mode::Source, Some(from)) => from,
            _ => c.id.as_str(),
        };
        self.dir.join(folder).join(path)
    }
}

/// Hard upper bound on tool-pack archive size hashed/copied during build (512 MiB).
const MAX_ARCHIVE_BYTES: u64 = 512 * 1024 * 1024;
/// Hard upper bound on read by `bundled_ids_from_repo` (4 MiB).
const MAX_CATALOG_INDEX_BYTES: u64 = 4 * 1024 * 1024;

#[cfg(unix)]
fn open_read_flags() -> i32 {
    #[cfg(target_os = "macos")]
    {
        0x0100 | 0x0004 | 0x0100_0000
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        0x8000 | 0x0800 | 0x80000
    }
    #[cfg(all(target_os = "linux", not(target_arch = "aarch64")))]
    {
        0x20000 | 0x0800 | 0x80000
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        0
    }
}

#[cfg(unix)]
fn open_write_flags() -> i32 {
    #[cfg(target_os = "macos")]
    {
        0x0100 | 0x0100_0000
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        0x8000 | 0x80000
    }
    #[cfg(all(target_os = "linux", not(target_arch = "aarch64")))]
    {
        0x20000 | 0x80000
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        0
    }
}

fn open_regular_nofollow(path: &Path) -> io::Result<fs::File> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(open_read_flags());
    }
    let file = opts.open(path)?;
    if !file.metadata()?.file_type().is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    Ok(file)
}

fn read_bounded(path: &Path, max: u64) -> io::Result<Vec<u8>> {
    let file = open_regular_nofollow(path)?;
    let mut out = Vec::new();
    file.take(max.saturating_add(1)).read_to_end(&mut out)?;
    Ok(out)
}

fn sha256_file_streaming(path: &Path) -> io::Result<String> {
    let mut file = open_regular_nofollow(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > MAX_ARCHIVE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "archive exceeds size limit",
            ));
        }
        hasher.update(&buf[..n]);
    }
    let hex: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(format!("sha256:{hex}"))
}

fn check_no_symlinks_under(base: &Path, rel: &Path) -> Result<(), BuildError> {
    let mut cur = base.to_path_buf();
    for comp in rel.components() {
        match comp {
            Component::Normal(seg) => {
                cur.push(seg);
                if let Ok(m) = fs::symlink_metadata(&cur) {
                    if m.file_type().is_symlink() {
                        return Err(BuildError::Io(format!(
                            "{}: destination path contains a symlink",
                            cur.display()
                        )));
                    }
                }
            }
            Component::CurDir => {}
            _ => {
                return Err(BuildError::Io(format!(
                    "{}: invalid relative destination path",
                    rel.display()
                )));
            }
        }
    }
    Ok(())
}

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn reject_non_regular_target(target: &Path) -> Result<(), BuildError> {
    if let Ok(m) = fs::symlink_metadata(target) {
        if m.file_type().is_symlink() || !m.file_type().is_file() {
            return Err(BuildError::Io(format!(
                "{}: destination is not a regular file",
                target.display()
            )));
        }
    }
    Ok(())
}

fn open_staging_file(dir: &Path, stem: &str) -> Result<(PathBuf, fs::File), BuildError> {
    let pid = std::process::id();
    for _ in 0..32 {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let staging = dir.join(format!(".{stem}.{pid}.{seq}.partial"));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.custom_flags(open_write_flags());
        }
        match opts.open(&staging) {
            Ok(f) => return Ok((staging, f)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io(&staging)(e)),
        }
    }
    Err(BuildError::Io(format!(
        "{}: could not allocate staging file",
        dir.display()
    )))
}

fn atomic_write_nofollow(dir: &Path, target: &Path, bytes: &[u8]) -> Result<(), BuildError> {
    reject_non_regular_target(target)?;
    let stem = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(RECORD_FILE);
    let (staging, mut f) = open_staging_file(dir, stem)?;
    let res = f
        .write_all(bytes)
        .and_then(|()| f.sync_all())
        .and_then(|()| {
            drop(f);
            fs::rename(&staging, target)
        });
    if let Err(e) = res {
        let _ = fs::remove_file(&staging);
        return Err(io(target)(e));
    }
    Ok(())
}

fn atomic_copy_archive(
    from: &Path,
    expected_sha256: &str,
    dir: &Path,
    target: &Path,
) -> Result<(), BuildError> {
    reject_non_regular_target(target)?;
    let mut src = open_regular_nofollow(from).map_err(io(from))?;
    let stem = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("archive");
    let (staging, mut dst) = open_staging_file(dir, stem)?;
    let copy_res = (|| -> io::Result<String> {
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let n = src.read(&mut buf)?;
            if n == 0 {
                break;
            }
            total = total.saturating_add(n as u64);
            if total > MAX_ARCHIVE_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "archive exceeds size limit",
                ));
            }
            hasher.update(&buf[..n]);
            dst.write_all(&buf[..n])?;
        }
        dst.sync_all()?;
        let hex: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Ok(format!("sha256:{hex}"))
    })();
    drop(dst);
    match copy_res {
        Ok(actual) if actual == expected_sha256 => {
            if let Err(e) = fs::rename(&staging, target) {
                let _ = fs::remove_file(&staging);
                return Err(io(target)(e));
            }
            Ok(())
        }
        Ok(_) => {
            let _ = fs::remove_file(&staging);
            Err(BuildError::Io(format!(
                "{}: archive changed during build copy",
                from.display()
            )))
        }
        Err(e) => {
            let _ = fs::remove_file(&staging);
            Err(io(target)(e))
        }
    }
}

impl InlineFiles for FolderFiles {
    fn read(&self, c: &PackComponent, path: &str) -> Lookup {
        if !is_inline_path(path) {
            return Lookup::Unreadable("invalid inline path".into());
        }
        let mut cur = self.dir.clone();
        match (self.mode, c.from.as_deref()) {
            (Mode::Source, Some(from)) => {
                if from.is_empty() || from.contains('\0') {
                    return Lookup::Unreadable("invalid component folder".into());
                }
                for comp in Path::new(from).components() {
                    match comp {
                        Component::RootDir | Component::Prefix(_) => {
                            return Lookup::Unreadable("invalid component folder".into());
                        }
                        Component::CurDir => {}
                        Component::ParentDir => {
                            cur.push("..");
                            match fs::symlink_metadata(&cur) {
                                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                                    return Lookup::Missing;
                                }
                                Err(e) => return Lookup::Unreadable(e.kind().to_string()),
                                Ok(m) if !m.is_dir() => {
                                    return Lookup::Unreadable("not a directory".into());
                                }
                                Ok(_) => {}
                            }
                        }
                        Component::Normal(seg) => {
                            cur.push(seg);
                            match fs::symlink_metadata(&cur) {
                                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                                    return Lookup::Missing;
                                }
                                Err(e) => return Lookup::Unreadable(e.kind().to_string()),
                                Ok(m) if m.file_type().is_symlink() || !m.is_dir() => {
                                    return Lookup::Unreadable("not a directory".into());
                                }
                                Ok(_) => {}
                            }
                        }
                    }
                }
            }
            _ => {
                if !is_component_id(&c.id) {
                    return Lookup::Unreadable("invalid component id".into());
                }
                cur.push(&c.id);
                match fs::symlink_metadata(&cur) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => return Lookup::Missing,
                    Err(e) => return Lookup::Unreadable(e.kind().to_string()),
                    Ok(m) if m.file_type().is_symlink() || !m.is_dir() => {
                        return Lookup::Unreadable("not a directory".into());
                    }
                    Ok(_) => {}
                }
            }
        }
        let segments: Vec<&str> = path.split('/').collect();
        for (i, seg) in segments.iter().enumerate() {
            cur.push(seg);
            let last = i + 1 == segments.len();
            match fs::symlink_metadata(&cur) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Lookup::Missing,
                Err(e) => return Lookup::Unreadable(e.kind().to_string()),
                Ok(m) if last && (m.file_type().is_symlink() || !m.is_file()) => {
                    return Lookup::Unreadable("not a regular file".into());
                }
                Ok(m) if !last && (m.file_type().is_symlink() || !m.is_dir()) => {
                    return Lookup::Unreadable("not a directory".into());
                }
                Ok(_) => {}
            }
        }
        match read_bounded(&cur, INLINE_FILE_MAX) {
            Ok(bytes) => Lookup::Bytes(bytes),
            Err(e) => Lookup::Unreadable(e.kind().to_string()),
        }
    }
}

/// A manifest read from a folder (or a file path), with its mode.
pub struct Loaded {
    pub dir: PathBuf,
    pub mode: Mode,
    pub pack: ExtensionPack,
}

/// Why a folder could not be read at all (exit 2), or did not parse (exit 1, reason `parse`).
#[derive(Debug)]
pub enum LoadError {
    Io(String),
    Parse(String),
}

/// Read `extension-pack.toml` (preferred) or `extension-pack.json` from a folder, or the file a path names.
pub fn load(target: &Path) -> Result<Loaded, LoadError> {
    let (dir, file) = if target.is_dir() {
        let source = target.join(SOURCE_FILE);
        let record = target.join(RECORD_FILE);
        let file = if source.is_file() { source } else { record };
        (target.to_path_buf(), file)
    } else {
        let dir = target.parent().unwrap_or(Path::new(".")).to_path_buf();
        (dir, target.to_path_buf())
    };
    let bytes = read_bounded(&file, INLINE_FILE_MAX)
        .map_err(|e| LoadError::Io(format!("{}: {e}", file.display())))?;
    if bytes.len() as u64 > INLINE_FILE_MAX {
        return Err(LoadError::Parse("the manifest is over 1 MiB".into()));
    }
    let is_json = file.extension().is_some_and(|e| e == "json");
    let pack = if is_json {
        ExtensionPack::from_json(&bytes)
    } else {
        let text = String::from_utf8(bytes)
            .map_err(|e| LoadError::Parse(format!("not UTF-8: {}", e.utf8_error())))?;
        ExtensionPack::from_toml(&text)
    }
    .map_err(LoadError::Parse)?;
    let mode = if is_json { Mode::Record } else { Mode::Source };
    Ok(Loaded { dir, mode, pack })
}

/// Check a loaded manifest against its own folder.
pub fn check_loaded(loaded: &Loaded, facts: &Facts) -> Report {
    let files = FolderFiles {
        dir: loaded.dir.clone(),
        mode: loaded.mode,
    };
    validate(&loaded.pack, facts, &files, loaded.mode)
}

/// One `packs[]` entry of `tools-index.v1.json` (its minor revision, extension-pack.v1). Readers ignore fields they
/// do not know.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackIndexEntry {
    pub id: String,
    pub version: String,
    pub category: String,
    pub publisher: String,
    pub title: String,
    pub summary: String,
    /// Where the record is; its inline files and archives sit beside it.
    pub url: String,
    /// The record's sha256.
    pub sha256: String,
    pub size: u64,
    pub min_gateway: String,
    pub license: String,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub egress: Vec<String>,
    #[serde(default)]
    pub approval: Option<String>,
}

impl PackIndexEntry {
    /// The shape an index reader holds an entry to: only first-party packs are listed.
    pub fn check(&self) -> Result<(), String> {
        let ok = is_pack_id(&self.id)
            && parse_semver(&self.version).is_some()
            && parse_semver(&self.min_gateway).is_some()
            && self.publisher == "first_party"
            && is_digest(&self.sha256, "sha256");
        if ok {
            Ok(())
        } else {
            Err(format!(
                "the pack entry for {} does not read as a pack entry",
                self.id
            ))
        }
    }
}

/// A built pack.
#[derive(Clone, Debug)]
pub struct Built {
    pub out_dir: PathBuf,
    pub record: ExtensionPack,
    pub record_bytes: Vec<u8>,
    pub sha256: String,
    /// Hashes still `pending:` (component/path), for the owner or CI to fill.
    pub pending: Vec<String>,
    pub index_entry: PackIndexEntry,
    pub report: Report,
}

impl Built {
    pub fn to_json(&self) -> Value {
        serde_json::json!({
            "schema": BUILD_SCHEMA,
            "ok": true,
            "id": self.record.id,
            "version": self.record.version,
            "record": RECORD_FILE,
            "sha256": self.sha256,
            "size": self.record_bytes.len(),
            "pending": self.pending,
            "held": self.report.held,
            "notes": self.report.notes,
            "index_entry": self.index_entry,
        })
    }
}

/// Why a build stopped: the validator refused (exit 1) or the disk did (exit 2).
#[derive(Debug)]
pub enum BuildError {
    Refused(Report),
    Parse(String),
    Io(String),
}

/// What `vulpine pack build` is told.
#[derive(Clone, Debug, Default)]
pub struct BuildOptions {
    /// Where the built folder goes; `<source>/dist` when `None` (never the source folder itself, which a `from`
    /// source would otherwise fill with copies).
    pub out_dir: Option<PathBuf>,
    /// Prefixed to `<id>/<version>/extension-pack.json` for the index entry's `url`.
    pub url_base: Option<String>,
}

/// The record's bytes: pretty JSON, sorted maps (the types' field order), one trailing newline.
pub fn record_bytes(record: &ExtensionPack) -> Vec<u8> {
    let mut bytes = serde_json::to_vec_pretty(record).unwrap_or_default();
    bytes.push(b'\n');
    bytes
}

fn io(what: &Path) -> impl Fn(io::Error) -> BuildError + '_ {
    move |e| BuildError::Io(format!("{}: {e}", what.display()))
}

/// Build a pack from its source folder.
pub fn build(source_dir: &Path, facts: &Facts, opts: &BuildOptions) -> Result<Built, BuildError> {
    let loaded = load(&source_dir.join(SOURCE_FILE)).map_err(|e| match e {
        LoadError::Io(e) => BuildError::Io(e),
        LoadError::Parse(e) => BuildError::Parse(e),
    })?;
    let source = &loaded.pack;
    let files = FolderFiles {
        dir: loaded.dir.clone(),
        mode: Mode::Source,
    };
    let first = validate(source, facts, &files, Mode::Source);
    if !first.ok() {
        return Err(BuildError::Refused(first));
    }
    enum CopyItem {
        Inline {
            from: PathBuf,
            rel: String,
            bytes: Vec<u8>,
        },
        Archive {
            from: PathBuf,
            rel: String,
            sha256: String,
        },
    }
    // Fill what the folder lets us compute; carry the bytes to copy.
    let mut record = source.clone();
    let mut copies: Vec<CopyItem> = Vec::new();
    let mut pending = Vec::new();
    for c in &mut record.components {
        if c.carrier == "inline" {
            let mut filled = BTreeMap::new();
            for path in c.files.clone().unwrap_or_default().into_keys() {
                let from = files.path_of(c, &path);
                let Lookup::Bytes(bytes) = files.read(c, &path) else {
                    let mut report = first.clone();
                    report.refusals.push(crate::validate::Refusal {
                        reason: "file_missing",
                        subject: Some(format!("{}/{path}", c.id)),
                    });
                    return Err(BuildError::Refused(report));
                };
                // A stated hash that differs was refused by the first check; only pending ones change here.
                let digest = sha256_digest(&bytes);
                copies.push(CopyItem::Inline {
                    from,
                    rel: format!("{}/{path}", c.id),
                    bytes,
                });
                filled.insert(path, digest);
            }
            c.files = Some(filled);
        } else if let (Some(archive), "tool-pack") = (c.archive.clone(), c.carrier.as_str()) {
            let at = loaded.dir.join(&archive);
            if fs::symlink_metadata(&at).is_ok_and(|m| !m.file_type().is_symlink() && m.is_file()) {
                let digest = sha256_file_streaming(&at).map_err(io(&at))?;
                if let Some(pinned) = c.sha256.as_deref() {
                    if is_digest(pinned, "sha256") && pinned != digest {
                        let mut report = first.clone();
                        report.refusals.push(crate::validate::Refusal {
                            reason: "file_sha256_mismatch",
                            subject: Some(format!("{}/{archive}", c.id)),
                        });
                        return Err(BuildError::Refused(report));
                    }
                }
                c.sha256 = Some(digest.clone());
                copies.push(CopyItem::Archive {
                    from: at,
                    rel: archive,
                    sha256: digest,
                });
            }
        }
        c.from = None;
        for (path, hash) in c.files.iter().flatten() {
            if is_pending(hash) {
                pending.push(format!("{}/{path}", c.id));
            }
        }
        for (field, value) in [("sha256", &c.sha256), ("blake3", &c.blake3)] {
            if value.as_deref().is_some_and(is_pending) {
                pending.push(format!("{}.{field}", c.id));
            }
        }
    }
    let out_dir = opts
        .out_dir
        .clone()
        .unwrap_or_else(|| loaded.dir.join("dist"));
    if let Ok(m) = fs::symlink_metadata(&out_dir) {
        if m.file_type().is_symlink() || !m.file_type().is_dir() {
            return Err(BuildError::Io(format!(
                "{}: output directory must be a real directory",
                out_dir.display()
            )));
        }
    }
    // The record checks against the folder it is written into, after the copies land.
    for item in &copies {
        let (from, rel) = match item {
            CopyItem::Inline { from, rel, .. } | CopyItem::Archive { from, rel, .. } => {
                (from.as_path(), rel.as_str())
            }
        };
        check_no_symlinks_under(&out_dir, Path::new(rel))?;
        let to = out_dir.join(rel);
        if fs::canonicalize(from).ok() != fs::canonicalize(&to).ok() {
            let parent = to.parent().unwrap_or(&out_dir);
            fs::create_dir_all(parent).map_err(io(parent))?;
            check_no_symlinks_under(&out_dir, Path::new(rel))?;
            match item {
                CopyItem::Inline { bytes, .. } => atomic_write_nofollow(parent, &to, bytes)?,
                CopyItem::Archive { sha256, .. } => {
                    atomic_copy_archive(from, sha256, parent, &to)?;
                }
            }
        }
    }
    let report = validate(
        &record,
        facts,
        &FolderFiles {
            dir: out_dir.clone(),
            mode: Mode::Record,
        },
        Mode::Record,
    );
    if !report.ok() {
        return Err(BuildError::Refused(report));
    }
    let bytes = record_bytes(&record);
    fs::create_dir_all(&out_dir).map_err(io(&out_dir))?;
    let record_path = out_dir.join(RECORD_FILE);
    atomic_write_nofollow(&out_dir, &record_path, &bytes)?;
    let sha256 = sha256_digest(&bytes);
    let rel = format!("{}/{}/{RECORD_FILE}", record.id, record.version);
    let url = match &opts.url_base {
        Some(base) => format!("{}/{rel}", base.trim_end_matches('/')),
        None => rel,
    };
    let index_entry = PackIndexEntry {
        id: record.id.clone(),
        version: record.version.clone(),
        category: record.category.clone(),
        publisher: record.publisher.clone(),
        title: record.title.clone(),
        summary: record.summary.clone(),
        url,
        sha256: sha256.clone(),
        size: bytes.len() as u64,
        min_gateway: record.min_gateway.clone(),
        license: record.license.clone(),
        capabilities: record.permissions.capabilities.clone(),
        egress: record.permissions.egress.clone(),
        approval: Some(record.permissions.approval.clone()),
    };
    Ok(Built {
        out_dir,
        record,
        record_bytes: bytes,
        sha256,
        pending,
        index_entry,
        report,
    })
}

/// The bundled catalog's ids from a checkout of the source tree that holds the catalog (its tool index's packages,
/// its hardpoint and hook folders). `None` when the checkout does not hold them, as this repository does not.
pub fn bundled_ids_from_repo(repo: &Path) -> Option<Vec<String>> {
    let raw = read_bounded(
        &repo.join("tools/catalog/index.json"),
        MAX_CATALOG_INDEX_BYTES,
    )
    .ok()?;
    if raw.len() as u64 > MAX_CATALOG_INDEX_BYTES {
        return None;
    }
    let index: Value = serde_json::from_slice(&raw).ok()?;
    let mut ids: Vec<String> = index
        .get("packages")?
        .as_array()?
        .iter()
        .filter_map(|p| p.get("id")?.as_str().map(str::to_string))
        .collect();
    for kind in ["catalog/hardpoints", "catalog/hooks"] {
        for entry in fs::read_dir(repo.join(kind)).ok()?.flatten() {
            if entry.path().is_dir() {
                ids.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
    }
    Some(ids)
}

/// Walk up from a folder to the checkout that holds the catalog's tool index.
pub fn find_repo(from: &Path) -> Option<PathBuf> {
    let start = fs::canonicalize(from).ok()?;
    start
        .ancestors()
        .find(|d| d.join("tools/catalog/index.json").is_file())
        .map(Path::to_path_buf)
}
