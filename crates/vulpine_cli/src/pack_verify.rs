//! `vulpine tool verify <archive>` (tool-pack.v1): every install-time check of a pack, in the order
//! the gateway's tool manager runs them, stopping at the first refusal:
//!
//! 1. `index_signature`: the tools index verifies with `ssh-keygen -Y verify -n vulpine-tools-index` against the
//!    allowed-signers file the caller names (`--allowed-signers`; the compiled-in `pins/tools-index.allowed_signers`
//!    pins no key in this build), and its bytes decode as `vulpine.tools-index.v1`. The bytes checked are the bytes
//!    parsed: the file is read once and piped to ssh-keygen.
//! 2. `archive_sha256`: the index has an entry for this archive's file name, with its sha256 and size.
//! 3. `files`: the archive reads as a strict ustar (`ustar.rs`), pack.json validates, it agrees with the index entry,
//!    and every other file is listed with its sha256 (none missing, none extra).
//! 4. `revoked`: the index does not revoke this name and version.
//! 5. `platform`: `os` and `arch` are the host's (every Mach-O's cpu types too), and `min_gateway` fits when a
//!    gateway version is given.
//! 6. `code_signature`: pack.json's Team ID is the pinned one; each Mach-O (or `.app` bundle) is extracted to a
//!    scratch folder, re-hashed, and passes `codesign --verify --strict` with that TeamIdentifier and the hardened
//!    runtime. A pack without a Mach-O (a test fixture, a script tool) passes on its pack.json alone and says so.
//! 7. `lint`: a tool pack's tool.toml passes the conformance kit's lint, names this pack's name and version and a
//!    cli handler whose exec is a listed file with `handler.digest`'s sha256. The golden calls are not run here
//!    (nothing in a pack runs before install; the manager reruns them as its preflight).
//!
//! Without `--index` the index checks (1, 2, 4) are `skipped`, and the report says the pack is not authenticated.
//! Nothing is written but the scratch folder, which is removed before verify answers. The report names files by their
//! pack paths, never by an absolute path.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, Read, Seek, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

use crate::manifest::{guide_name, guide_name_is_local, lint_text, parse_semver, GuideText};
use crate::pack::{
    digest_reader, finding, layout_allows, validate_pack_json, Finding, PackJson, ToolsIndex,
    INDEX_SIG_NAMESPACE, MAX_SMALL_BYTES, PACK_FILE, PINNED_ALLOWED_SIGNERS,
};
use crate::ustar::{self, TarError};

pub const VERIFY_SCHEMA: &str = "vulpine.tool-verify.v1";
/// The most an index may hold.
pub const MAX_INDEX_BYTES: u64 = 8 << 20;
/// The most a pack's files may come to once unpacked. A small gzip can say it holds a thousand times its size.
pub const MAX_UNPACKED_BYTES: u64 = 8 << 30;
/// Free space the check leaves on the scratch folder's volume.
const SCRATCH_MARGIN: u64 = 256 << 20;
/// How much of each file is kept to recognise a Mach-O (magic, cpu type, a fat header's arch table).
const HEAD_BYTES: usize = 4096;

/// The signed index and what checks it.
#[derive(Clone, Debug)]
pub struct IndexInputs {
    pub index: PathBuf,
    pub sig: PathBuf,
    pub allowed_signers: PathBuf,
}

/// What one verify is told.
#[derive(Clone, Debug)]
pub struct VerifyOptions {
    pub index: Option<IndexInputs>,
    /// The host: `darwin` and `arm64` for the app (a pack for another host is refused).
    pub os: String,
    pub arch: String,
    /// The pinned Apple Team ID.
    pub team_id: String,
    /// The gateway's version, for `min_gateway`; not checked when `None`.
    pub gateway_version: Option<String>,
    /// `/usr/bin/ssh-keygen`.
    pub ssh_keygen: PathBuf,
    /// `/usr/bin/codesign`.
    pub codesign: PathBuf,
    /// Where Mach-O files are extracted for codesign; the system temp folder when `None`.
    pub scratch: Option<PathBuf>,
}

/// The checks, in order.
pub const CHECKS: [&str; 7] = [
    "index_signature",
    "archive_sha256",
    "files",
    "revoked",
    "platform",
    "code_signature",
    "lint",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckLine {
    pub check: &'static str,
    /// `pass`, `fail`, `skipped`, or `not_reached` after a refusal.
    pub status: &'static str,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub check: &'static str,
    pub reason: &'static str,
    pub detail: String,
}

/// The verdict on one archive.
#[derive(Clone, Debug)]
pub struct VerifyReport {
    /// The archive's file name.
    pub archive: String,
    pub sha256: String,
    pub size: u64,
    pub pack: Option<PackJson>,
    /// The allowed-signers principal whose key signed the index.
    pub signer: Option<String>,
    pub checks: Vec<CheckLine>,
    pub refused: Option<Refusal>,
}

impl VerifyReport {
    pub fn ok(&self) -> bool {
        self.refused.is_none()
    }

    /// Whether a signed index vouches for this archive. Without one a pack can only be whole and well formed.
    pub fn authenticated(&self) -> bool {
        self.ok() && self.signer.is_some()
    }

    fn line(&mut self, check: &'static str, status: &'static str, detail: Option<String>) {
        self.checks.push(CheckLine {
            check,
            status,
            detail,
        });
    }

    fn pass(&mut self, check: &'static str, detail: Option<String>) {
        self.line(check, "pass", detail);
    }

    fn refuse(mut self, check: &'static str, f: Finding) -> Self {
        self.line(check, "fail", Some(f.detail.clone()));
        let reached = self.checks.len();
        for c in &CHECKS[reached.min(CHECKS.len())..] {
            self.line(c, "not_reached", None);
        }
        self.refused = Some(Refusal {
            check,
            reason: f.reason,
            detail: f.detail,
        });
        self
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": VERIFY_SCHEMA,
            "ok": self.ok(),
            "authenticated": self.authenticated(),
            "archive": self.archive,
            "sha256": self.sha256,
            "size": self.size,
            "pack": self.pack.as_ref().map(|p| json!({
                "name": p.name, "kind": p.kind, "version": p.version, "os": p.os, "arch": p.arch,
                "team_id": p.team_id, "min_gateway": p.min_gateway, "requires": p.requires,
            })),
            "signer": self.signer,
            "checks": self.checks.iter().map(|c| json!({"check": c.check, "status": c.status, "detail": c.detail})).collect::<Vec<_>>(),
            "refused": self.refused.as_ref().map(|r| json!({"check": r.check, "reason": r.reason, "detail": r.detail})),
        })
    }

    pub fn to_text(&self) -> String {
        let mut out = vec![match &self.refused {
            None if self.authenticated() => format!("{}: verified", self.archive),
            None => format!("{}: verified (no index: not authenticated)", self.archive),
            Some(r) => format!("{}: REFUSED {} ({})", self.archive, r.reason, r.detail),
        }];
        for c in &self.checks {
            out.push(match &c.detail {
                Some(d) => format!("  {:<15} {:<11} {d}", c.check, c.status),
                None => format!("  {:<15} {}", c.check, c.status),
            });
        }
        out.join("\n") + "\n"
    }
}

/// One file as read from the archive.
#[derive(Clone, Debug)]
pub struct FileInfo {
    pub digest: String,
    pub mode: u32,
    pub size: u64,
    /// Its first bytes (to recognise a Mach-O).
    pub head: Vec<u8>,
}

/// An archive that read: its pack.json, every other file, and the small text files (tool.toml, `*.md`) in memory.
#[derive(Clone, Debug)]
pub struct ArchiveRead {
    pub pack: PackJson,
    pub files: BTreeMap<String, FileInfo>,
    pub small: BTreeMap<String, Vec<u8>>,
}

#[derive(Debug)]
pub enum ArchiveError {
    Io(String),
    Finding(Finding),
}

fn keeps_text(path: &str) -> bool {
    path == "tool.toml" || (!path.contains('/') && path.ends_with(".md"))
}

/// Read and check an archive's layer: the strict ustar, pack.json and the per-file sha256s.
pub fn read_archive(path: &Path) -> Result<ArchiveRead, ArchiveError> {
    let file = crate::safe_io::open_regular(path, true)
        .map_err(|e| ArchiveError::Io(format!("the archive: {e}")))?;
    read_open_archive(&file, MAX_UNPACKED_BYTES)
}

/// An open archive from its first byte. One verify reads one open file, so what was hashed, checked and extracted
/// cannot be two files that had the same name.
fn from_start(mut file: &File) -> std::io::Result<BufReader<&File>> {
    file.rewind()?;
    Ok(BufReader::new(file))
}

/// [`read_archive`] on an open file, with its files' sizes summing to at most `most`.
fn read_open_archive(file: &File, most: u64) -> Result<ArchiveRead, ArchiveError> {
    let archive = from_start(file).map_err(|e| ArchiveError::Io(format!("the archive: {e}")))?;
    let mut unpacked = 0u64;
    let mut pack_bytes = None;
    let mut files = BTreeMap::new();
    let mut small = BTreeMap::new();
    ustar::walk(archive, |h, body| {
        // By the header, before the file is read.
        unpacked = unpacked.saturating_add(h.size);
        if unpacked > most {
            return Err(TarError(format!(
                "its files come to more than {} once unpacked, the most this command reads",
                crate::models::human_bytes(most)
            )));
        }
        if h.path == PACK_FILE || (keeps_text(&h.path) && h.size <= MAX_SMALL_BYTES) {
            if h.size > MAX_SMALL_BYTES {
                return Err(TarError("pack.json is too large".into()));
            }
            let mut bytes = Vec::new();
            body.read_to_end(&mut bytes)?;
            if h.path == PACK_FILE {
                pack_bytes = Some(bytes);
                return Ok(());
            }
            let (digest, _) = digest_reader(&mut bytes.as_slice())?;
            let head = bytes[..bytes.len().min(HEAD_BYTES)].to_vec();
            files.insert(
                h.path.clone(),
                FileInfo {
                    digest,
                    mode: h.mode,
                    size: h.size,
                    head,
                },
            );
            small.insert(h.path.clone(), bytes);
            return Ok(());
        }
        let mut head = Vec::new();
        Read::take(&mut *body, HEAD_BYTES as u64).read_to_end(&mut head)?;
        let (digest, _) = digest_reader(&mut head.as_slice().chain(body))?;
        files.insert(
            h.path.clone(),
            FileInfo {
                digest,
                mode: h.mode,
                size: h.size,
                head,
            },
        );
        Ok(())
    })
    .map_err(|e| ArchiveError::Finding(finding("archive_invalid", e.0)))?;
    let bytes = pack_bytes.ok_or_else(|| {
        ArchiveError::Finding(finding("pack_json_invalid", "the archive has no pack.json"))
    })?;
    let pack: PackJson = serde_json::from_slice(&bytes).map_err(|e| {
        ArchiveError::Finding(finding(
            "pack_json_invalid",
            format!("pack.json does not decode: {e}"),
        ))
    })?;
    validate_pack_json(&pack).map_err(ArchiveError::Finding)?;
    for (path, digest) in &pack.files {
        match files.get(path) {
            None => {
                return Err(ArchiveError::Finding(finding("file_missing", path.clone())));
            }
            Some(info) if &info.digest != digest => {
                return Err(ArchiveError::Finding(finding(
                    "file_sha256_mismatch",
                    path.clone(),
                )));
            }
            Some(_) => {}
        }
    }
    if let Some(extra) = files.keys().find(|p| !pack.files.contains_key(*p)) {
        let reason = if layout_allows(&pack.kind, extra) {
            "file_unlisted"
        } else {
            "layout_invalid"
        };
        return Err(ArchiveError::Finding(finding(reason, extra.clone())));
    }
    Ok(ArchiveRead { pack, files, small })
}

/// The cpu types of a Mach-O from its first bytes, or `None` when it is not one. A fat file with no arch,
/// or 20 and more, is not read here (a Java class file shares the magic): [`unread_universal`] refuses it.
pub fn macho_arches(head: &[u8]) -> Option<Vec<&'static str>> {
    let word = |o: usize, big: bool| -> Option<u32> {
        let b: [u8; 4] = head.get(o..o + 4)?.try_into().ok()?;
        Some(if big {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        })
    };
    let cpu = |t: u32| match t {
        0x0100_000c => "arm64",
        0x0100_0007 => "x86_64",
        _ => "other",
    };
    match head.get(0..4)? {
        [0xcf, 0xfa, 0xed, 0xfe] => Some(vec![cpu(word(4, false)?)]),
        [0xce, 0xfa, 0xed, 0xfe] | [0xfe, 0xed, 0xfa, 0xce] | [0xfe, 0xed, 0xfa, 0xcf] => {
            Some(vec!["other"])
        }
        [0xca, 0xfe, 0xba, b] if *b == 0xbe || *b == 0xbf => {
            let n = word(4, true)? as usize;
            if n == 0 || n >= 20 {
                return None;
            }
            let stride = if *b == 0xbe { 20 } else { 32 };
            Some(
                (0..n)
                    .map(|i| word(8 + i * stride, true).map_or("other", cpu))
                    .collect(),
            )
        }
        _ => None,
    }
}

/// A darwin pack's file with the universal Mach-O magic whose arch count [`macho_arches`] does not read. The loader has
/// no such limit, so the file may run: it is refused, never taken for a file with no code to check.
pub(crate) fn unread_universal(read: &ArchiveRead) -> Option<Finding> {
    if read.pack.os != "darwin" {
        return None;
    }
    let (path, _) = read.files.iter().find(|(_, info)| {
        matches!(info.head.as_slice(), [0xca, 0xfe, 0xba, 0xbe | 0xbf, ..])
            && macho_arches(&info.head).is_none()
    })?;
    Some(finding(
        "archive_invalid",
        format!(
            "{path} starts as a universal Mach-O does, and its architecture count is not 1 to 19 (a Java class file starts the same way: pack it in a .jar)"
        ),
    ))
}

const VERIFY_CMD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const VERIFY_CMD_MAX_OUTPUT: usize = 1024 * 1024;

/// Verify an SSH signature (`ssh-keygen -Y`) over `data`, answering the allowed-signers principal it verified for.
pub fn ssh_verify(
    ssh_keygen: &Path,
    allowed_signers: &Path,
    sig: &Path,
    data: &[u8],
) -> Result<String, String> {
    let mut find_cmd = Command::new(ssh_keygen);
    find_cmd
        .env_clear()
        .args(["-Y", "find-principals", "-s"])
        .arg(sig)
        .arg("-f")
        .arg(allowed_signers);
    let (find_status, find_stdout, _) = crate::safe_io::run_command_bounded(
        &mut find_cmd,
        None,
        VERIFY_CMD_TIMEOUT,
        VERIFY_CMD_MAX_OUTPUT,
    )
    .map_err(|e| format!("ssh-keygen does not run: {e}"))?;
    let principal = String::from_utf8_lossy(&find_stdout)
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_string);
    let Some(principal) = principal.filter(|_| find_status.success()) else {
        return Err("the signature's key is not in the allowed-signers file: trust a key with --allowed-signers <file> (ssh-keygen(1), ALLOWED SIGNERS)"
                .into());
    };
    let mut verify_cmd = Command::new(ssh_keygen);
    verify_cmd
        .env_clear()
        .args(["-Y", "verify", "-n", INDEX_SIG_NAMESPACE, "-I"])
        .arg(&principal)
        .arg("-s")
        .arg(sig)
        .arg("-f")
        .arg(allowed_signers);
    let (verify_status, _, _) = crate::safe_io::run_command_bounded(
        &mut verify_cmd,
        Some(data),
        VERIFY_CMD_TIMEOUT,
        VERIFY_CMD_MAX_OUTPUT,
    )
    .map_err(|e| format!("ssh-keygen: {e}"))?;
    if verify_status.success() {
        Ok(principal)
    } else {
        Err(format!(
            "the signature does not verify for {principal} under namespace {INDEX_SIG_NAMESPACE}"
        ))
    }
}

/// The TeamIdentifier and whether the hardened runtime is on, from `codesign -dv --verbose=2`'s output.
pub fn parse_codesign(output: &str) -> (Option<String>, bool) {
    let team = output
        .lines()
        .find_map(|l| l.trim().strip_prefix("TeamIdentifier="))
        .map(|t| t.trim().to_string());
    let runtime = output
        .lines()
        .filter(|l| l.contains("flags="))
        .any(|l| l.contains("runtime"));
    (team, runtime)
}

fn codesign_check(codesign: &Path, target: &Path, rel: &str, team: &str) -> Result<(), Finding> {
    let mut verify_cmd = Command::new(codesign);
    verify_cmd
        .env_clear()
        .args(["--verify", "--strict", "--"])
        .arg(target);
    let (verify_status, _, _) = crate::safe_io::run_command_bounded(
        &mut verify_cmd,
        None,
        VERIFY_CMD_TIMEOUT,
        VERIFY_CMD_MAX_OUTPUT,
    )
    .map_err(|e| finding("codesign_failed", format!("codesign does not run: {e}")))?;
    if !verify_status.success() {
        return Err(finding(
            "codesign_failed",
            format!("{rel} does not pass codesign --verify --strict"),
        ));
    }
    let mut show_cmd = Command::new(codesign);
    show_cmd
        .env_clear()
        .args(["-d", "--verbose=2", "--"])
        .arg(target);
    let (_, shown_stdout, shown_stderr) = crate::safe_io::run_command_bounded(
        &mut show_cmd,
        None,
        VERIFY_CMD_TIMEOUT,
        VERIFY_CMD_MAX_OUTPUT,
    )
    .map_err(|e| finding("codesign_failed", format!("codesign does not run: {e}")))?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&shown_stderr),
        String::from_utf8_lossy(&shown_stdout)
    );
    match parse_codesign(&text) {
        (Some(t), _) if t != team => Err(finding(
            "team_id_mismatch",
            format!("{rel} is signed by team {t}, not {team}"),
        )),
        (None, _) => Err(finding(
            "team_id_mismatch",
            format!("{rel} names no TeamIdentifier"),
        )),
        (_, false) => Err(finding(
            "hardened_runtime_missing",
            format!("{rel} is not signed with the hardened runtime"),
        )),
        _ => Ok(()),
    }
}

/// A scratch folder removed when dropped.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        crate::best_effort::remove_dir_all(&self.0);
    }
}

fn new_scratch(base: Option<&Path>) -> Result<Scratch, Finding> {
    static SCRATCH_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let base = base.map_or_else(std::env::temp_dir, Path::to_path_buf);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let seq = SCRATCH_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = base.join(format!(
        "vulpine-verify-{}-{nanos}-{seq}",
        std::process::id()
    ));
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&dir)
        .map_err(|e| finding("scratch_unwritable", e.to_string()))?;
    Ok(Scratch(dir))
}

/// The pinned allowed-signers file ([`PINNED_ALLOWED_SIGNERS`]) written for ssh-keygen, which reads a path: a 0600 file
/// in a fresh 0700 scratch folder, both removed when this is dropped.
pub struct PinnedSigners {
    _dir: Scratch,
    path: PathBuf,
}

impl PinnedSigners {
    /// Write the pins under `base` (the system temp folder when `None`).
    pub fn write(base: Option<&Path>) -> Result<Self, String> {
        let dir = new_scratch(base).map_err(|f| f.detail)?;
        let path = dir.0.join("tools-index.allowed_signers");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(|e| format!("the pinned allowed-signers file: {e}"))?;
        file.write_all(PINNED_ALLOWED_SIGNERS.as_bytes())
            .map_err(|e| format!("the pinned allowed-signers file: {e}"))?;
        Ok(Self { _dir: dir, path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// A path's first part: the file itself at the top of the pack, else the folder it is somewhere under.
fn top_of(path: &str) -> &str {
    path.split('/').next().unwrap_or(path)
}

/// Whether `needed` bytes may be unpacked into a scratch folder with `free` bytes under it.
fn scratch_has_room(needed: u64, free: std::io::Result<u64>) -> Result<(), Finding> {
    let words = match free {
        Ok(free) if free >= needed.saturating_add(SCRATCH_MARGIN) => return Ok(()),
        Ok(free) => format!("{} is free", crate::models::human_bytes(free)),
        Err(e) => format!("the free space cannot be read ({e})"),
    };
    Err(finding(
        "scratch_unwritable",
        format!(
            "the signature check unpacks {} to the temporary folder, and there {words}",
            crate::models::human_bytes(needed)
        ),
    ))
}

/// Extract the archive's `tops` (see [`top_of`]) into `into`, re-hashing each file against pack.json (the bytes codesign
/// reads are the bytes that were verified). A Mach-O comes with the folder it is in, which codesign may read with it.
fn extract(
    archive: &File,
    pack: &PackJson,
    tops: &BTreeSet<&str>,
    into: &Path,
) -> Result<(), Finding> {
    let archive = from_start(archive).map_err(|e| finding("archive_invalid", e.to_string()))?;
    ustar::walk(archive, |h, body| {
        if h.path == PACK_FILE || !tops.contains(top_of(&h.path)) {
            return Ok(());
        }
        let target = into.join(&h.path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = crate::safe_io::open_write_nofollow(&target, false, true, h.mode)?;
        let mut tee = Tee {
            inner: body,
            out: &mut out,
        };
        let (digest, _) = digest_reader(&mut tee)?;
        if pack.files.get(&h.path) != Some(&digest) {
            return Err(TarError(format!(
                "{} changed between the hash and the extraction",
                h.path
            )));
        }
        out.set_permissions(fs::Permissions::from_mode(h.mode))?;
        Ok(())
    })
    .map_err(|e| finding("archive_invalid", e.0))
}

/// Copies what it reads into `out`.
struct Tee<'a> {
    inner: &'a mut dyn Read,
    out: &'a mut File,
}

impl Read for Tee<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.out.write_all(&buf[..n])?;
        Ok(n)
    }
}

/// What codesign is asked about: each `.app` bundle holding a Mach-O, and each Mach-O outside a bundle.
fn signing_targets(machos: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for path in machos {
        let top = path.split('/').next().unwrap_or(path);
        let target = if top.ends_with(".app") && top != *path {
            top.to_string()
        } else {
            (*path).to_string()
        };
        if !out.contains(&target) {
            out.push(target);
        }
    }
    out
}

fn check_lint(read: &ArchiveRead) -> Result<String, Finding> {
    let pack = &read.pack;
    if pack.kind != "tool" {
        return Ok(format!("a {} pack carries no tool.toml", pack.kind));
    }
    let text = read
        .small
        .get("tool.toml")
        .and_then(|b| std::str::from_utf8(b).ok())
        .ok_or_else(|| finding("lint_failed", "tool.toml does not read as text"))?;
    let guide = match guide_name(text) {
        None => GuideText::NotNamed,
        Some(name) if guide_name_is_local(&name) => read
            .small
            .get(&name)
            .and_then(|b| String::from_utf8(b.clone()).ok())
            .map_or(GuideText::Missing, GuideText::Text),
        Some(_) => GuideText::Missing,
    };
    let verdict = lint_text(text, Some(&pack.name), &guide);
    let errors: Vec<&str> = verdict.errors().map(|l| l.rule).collect();
    let Some(m) = verdict.manifest.filter(|_| errors.is_empty()) else {
        return Err(finding("lint_failed", errors.join(", ")));
    };
    if m.name != pack.name || m.version != pack.version {
        return Err(finding(
            "manifest_mismatch",
            "tool.toml's name or version is not pack.json's",
        ));
    }
    if m.handler.kind != "cli" {
        return Err(finding(
            "manifest_mismatch",
            "a tool pack carries a cli handler",
        ));
    }
    let exec = m.handler.exec.as_deref().unwrap_or("");
    if pack.files.get(exec) != m.handler.digest.as_ref() {
        return Err(finding(
            "manifest_mismatch",
            "handler.exec is not a listed file with handler.digest's sha256",
        ));
    }
    if read.files.get(exec).is_some_and(|f| f.mode != 0o755) {
        return Err(finding(
            "manifest_mismatch",
            "handler.exec is not executable",
        ));
    }
    Ok(format!("{} lint warning(s)", verdict.lint.len()))
}

/// Verify one archive. `Err` only when the archive itself cannot be opened (exit 2); every finding is a refusal in
/// the report (exit 1).
pub fn verify(archive: &Path, opts: &VerifyOptions) -> Result<VerifyReport, String> {
    let name = archive
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let opened =
        crate::safe_io::open_regular(archive, true).map_err(|e| format!("the archive: {e}"))?;
    let (sha256, size) =
        digest_reader(&mut BufReader::new(&opened)).map_err(|e| format!("the archive: {e}"))?;
    let mut r = VerifyReport {
        archive: name.clone(),
        sha256: sha256.clone(),
        size,
        pack: None,
        signer: None,
        checks: Vec::new(),
        refused: None,
    };

    // 1. The index signature, then the index's shape.
    let index = match &opts.index {
        None => {
            r.line("index_signature", "skipped", Some("no --index".into()));
            None
        }
        Some(ix) => {
            let bytes = match read_capped(&ix.index, MAX_INDEX_BYTES) {
                Ok(b) => b,
                Err(e) => return Ok(r.refuse("index_signature", finding("index_unreadable", e))),
            };
            match ssh_verify(&opts.ssh_keygen, &ix.allowed_signers, &ix.sig, &bytes) {
                Ok(principal) => r.signer = Some(principal),
                Err(e) => {
                    return Ok(r.refuse("index_signature", finding("index_signature_invalid", e)))
                }
            }
            match ToolsIndex::decode(&bytes) {
                Ok(index) => {
                    r.pass("index_signature", r.signer.clone());
                    Some(index)
                }
                Err(e) => return Ok(r.refuse("index_signature", finding("index_invalid", e))),
            }
        }
    };

    // 2. The archive's sha256 against its entry.
    let entry = match &index {
        None => {
            r.line("archive_sha256", "skipped", Some("no --index".into()));
            None
        }
        Some(index) => {
            let Some(entry) = index.entry_for(&name) else {
                return Ok(r.refuse(
                    "archive_sha256",
                    finding("not_in_index", format!("the index lists no {name}")),
                ));
            };
            if entry.sha256 != sha256 || entry.size != size {
                return Ok(r.refuse(
                    "archive_sha256",
                    finding(
                        "archive_sha256_mismatch",
                        "the archive's sha256 or size is not the index's",
                    ),
                ));
            }
            r.pass("archive_sha256", None);
            Some(entry.clone())
        }
    };

    // 3. The archive's layer: the strict ustar, pack.json, every file's sha256.
    let read = match read_open_archive(&opened, MAX_UNPACKED_BYTES) {
        Ok(read) => read,
        Err(ArchiveError::Io(e)) => return Err(e),
        Err(ArchiveError::Finding(f)) => return Ok(r.refuse("files", f)),
    };
    r.pack = Some(read.pack.clone());
    let pack = &read.pack;
    if let Some(f) = unread_universal(&read) {
        return Ok(r.refuse("files", f));
    }
    if let Some(e) = &entry {
        let same = e.name == pack.name
            && e.version == pack.version
            && e.kind == pack.kind
            && e.os == pack.os
            && e.arch == pack.arch
            && e.team_id == pack.team_id;
        if !same || pack.archive_name() != name {
            return Ok(r.refuse(
                "files",
                finding(
                    "index_mismatch",
                    "pack.json's name, version, kind, os, arch or team_id is not the index entry's",
                ),
            ));
        }
    }
    r.pass("files", Some(format!("{} file(s)", read.files.len())));

    // 4. Revoked.
    match &index {
        None => r.line("revoked", "skipped", Some("no --index".into())),
        Some(index) => {
            if let Some(rev) = index.revoked(&pack.name, &pack.version) {
                return Ok(r.refuse("revoked", finding("revoked", rev.reason.clone())));
            }
            r.pass("revoked", None);
        }
    }

    // 5. The platform.
    if pack.os != opts.os {
        return Ok(r.refuse(
            "platform",
            finding("os_mismatch", format!("{} on {}", pack.os, opts.os)),
        ));
    }
    if pack.arch != opts.arch {
        return Ok(r.refuse(
            "platform",
            finding("arch_mismatch", format!("{} on {}", pack.arch, opts.arch)),
        ));
    }
    let mut machos: Vec<&str> = Vec::new();
    for (path, info) in &read.files {
        if let Some(arches) = macho_arches(&info.head) {
            if !arches.contains(&opts.arch.as_str()) {
                return Ok(r.refuse(
                    "platform",
                    finding(
                        "arch_mismatch",
                        format!("{path} is a Mach-O without {}", opts.arch),
                    ),
                ));
            }
            machos.push(path.as_str());
        }
    }
    if let Some(have) = &opts.gateway_version {
        let need = parse_semver(&pack.min_gateway);
        if parse_semver(have).is_none() || parse_semver(have) < need {
            return Ok(r.refuse(
                "platform",
                finding(
                    "gateway_too_old",
                    format!("needs gateway {} (have {have})", pack.min_gateway),
                ),
            ));
        }
    }
    r.pass("platform", None);

    // 6. The code signature.
    if pack.team_id != opts.team_id {
        return Ok(r.refuse(
            "code_signature",
            finding(
                "team_id_mismatch",
                format!(
                    "pack.json names team {}, not {} (--team-id <id> names yours)",
                    pack.team_id, opts.team_id
                ),
            ),
        ));
    }
    if machos.is_empty() {
        r.pass(
            "code_signature",
            Some("no Mach-O in the pack; the Team ID is pack.json's".into()),
        );
    } else {
        // What costs nothing comes before the extraction: is codesign here, and is there room.
        if !opts.codesign.is_file() {
            return Ok(r.refuse(
                "code_signature",
                finding(
                    "codesign_failed",
                    format!(
                        "codesign does not run: there is no {} (it comes with macOS)",
                        opts.codesign.display()
                    ),
                ),
            ));
        }
        let scratch = match new_scratch(opts.scratch.as_deref()) {
            Ok(s) => s,
            Err(f) => return Ok(r.refuse("code_signature", f)),
        };
        let tops: BTreeSet<&str> = machos.iter().copied().map(top_of).collect();
        let needed = read
            .files
            .iter()
            .filter(|(path, _)| tops.contains(top_of(path)))
            .fold(0u64, |sum, (_, info)| sum.saturating_add(info.size));
        let extracted = scratch_has_room(needed, crate::models_fetch::statvfs_free(&scratch.0))
            .and_then(|()| extract(&opened, pack, &tops, &scratch.0));
        if let Err(f) = extracted {
            return Ok(r.refuse("code_signature", f));
        }
        let targets = signing_targets(&machos);
        for t in &targets {
            if let Err(f) = codesign_check(&opts.codesign, &scratch.0.join(t), t, &opts.team_id) {
                return Ok(r.refuse("code_signature", f));
            }
        }
        r.pass(
            "code_signature",
            Some(format!("{} signed target(s)", targets.len())),
        );
    }

    // 7. The lint.
    match check_lint(&read) {
        Ok(detail) => r.pass("lint", Some(detail)),
        Err(f) => return Ok(r.refuse("lint", f)),
    }
    Ok(r)
}

fn read_capped(path: &Path, cap: u64) -> Result<Vec<u8>, String> {
    let file = crate::safe_io::open_regular(path, true)
        .map_err(|e| format!("the index does not read: {e}"))?;
    let mut bytes = Vec::new();
    file.take(cap + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("the index does not read: {e}"))?;
    if bytes.len() as u64 > cap {
        return Err("the index is too large".into());
    }
    Ok(bytes)
}

#[cfg(test)]
#[path = "pack_verify_tests.rs"]
mod tests;
