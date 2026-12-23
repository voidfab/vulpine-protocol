//! `vulpine models fetch`: every selected pin to its folder at its sha256.
//!
//! The rules, in the order a fetch meets them:
//!
//! 1. A file already at the dest is hashed: at its pin it is kept (`present`); at any other digest it is refused and
//!    never replaced (move it aside).
//! 2. A file already in the Hugging Face cache at the pinned revision, with the pinned size and sha256, is used in
//!    place (`reused`): the state file records its path; nothing in the cache is moved, written or deleted.
//! 3. The disk floor: when the free space under the models folder is below what is left to download plus the margin,
//!    the whole fetch is refused before one byte moves.
//! 4. Each download goes to `<file>.partial`. A connection that drops, or a body that ends short, is resumed with a
//!    `Range` request (a server that answers with the whole body starts over); a run that still ends short keeps the
//!    partial, and the next run resumes it. A body longer than the pin, or a digest that misses the pin, removes the
//!    partial and refuses. Only a file at its pin is renamed into place.
//!
//! 5. With a source folder (`--source folder <path>`, a drive), each file is read from the folder instead of its URL,
//!    under the same sha256 rule; a file the folder does not have fails with those words. A paired gateway's models
//!    (`--source reach`) go through `models_reach.rs`, which shares pass 1 ([`settle_all`]) and the same sha256 rule.
//!
//! Every step is reported to the progress sink (`models_stream.rs`: queued, downloading, verifying, done, failed).
//!
//! The only network endpoints are the pinned URLs (and the redirects they answer with): https, a `file://` path, and
//! plain http to the loopback only when a test asks for it.
//!
//! A pin whose source is `archive:<relative path>` (the decision run tarball) resolves at fetch time to
//! `file://<archive>/<relative path>` when the build has an archive folder ([`resolve_source`]). This build reads no
//! archive setting, so such a pin fails with the fix named: `--decision-run-source <url or path>`.
//! Its own list of pins has none; a `--manifest` may.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::best_effort;
use crate::models::{
    hex, human_bytes, partial_path, sha256_file, Kind, Layout, Pin, Reused, State,
};
use crate::models_plan::folder_url;
pub use crate::models_stream::{FetchState, Progress};

const CHUNK: usize = 1 << 20;
/// The User-Agent every request carries (no personal data).
pub const USER_AGENT: &str = concat!("vulpine-models/", env!("CARGO_PKG_VERSION"));
/// The default free-space margin the floor keeps beyond the bytes still to download.
pub const DEFAULT_MIN_FREE_GIB: u64 = 2;

/// How a fetch runs.
pub struct FetchOptions {
    /// Free bytes that must remain after the downloads (the floor's margin).
    pub min_free_bytes: u64,
    /// The Hugging Face hub cache (`.../huggingface/hub`) to reuse a model from; `None` reuses nothing.
    pub hf_cache: Option<PathBuf>,
    /// A pin id to another URL (`--decision-run-source`, for a manifest that pins a decision run); the pin's sha256
    /// still decides.
    pub sources: BTreeMap<String, String>,
    /// Plain http to 127.0.0.1 / localhost (tests' fixture server only; the binary never sets it).
    pub allow_loopback_http: bool,
    /// Consecutive attempts that get no further than an earlier one did before a download gives up (its partial is kept).
    pub attempts: u32,
    /// The pause between attempts.
    pub retry_delay: Duration,
    /// The free bytes under a folder (statvfs in the binary; a stub in tests).
    pub free_space: fn(&Path) -> io::Result<u64>,
    /// Read every file from this folder instead of its URL (`--source folder`); the sha256 still decides.
    pub source_folder: Option<PathBuf>,
    /// The archive root an `archive:` source resolves under, or why there is none.
    pub archive: Result<PathBuf, String>,
}

impl Default for FetchOptions {
    fn default() -> Self {
        FetchOptions {
            min_free_bytes: DEFAULT_MIN_FREE_GIB << 30,
            hf_cache: None,
            sources: BTreeMap::new(),
            allow_loopback_http: false,
            attempts: 4,
            retry_delay: Duration::from_secs(2),
            free_space: statvfs_free,
            source_folder: None,
            archive: Err("no archive setting".to_string()),
        }
    }
}

/// Free bytes available to this user on the volume holding `path`.
pub fn statvfs_free(path: &Path) -> io::Result<u64> {
    let st = rustix::fs::statvfs(path)?;
    Ok(st.f_bavail.saturating_mul(st.f_frsize))
}

/// The free bytes under `folder`; 0 with the reason when they cannot be read, so the floor refuses and says why.
pub(crate) fn free_under(
    free_space: fn(&Path) -> io::Result<u64>,
    folder: &Path,
) -> (u64, Option<String>) {
    match free_space(folder) {
        Ok(free) => (free, None),
        Err(e) => (0, Some(e.to_string())),
    }
}

/// The folder the disk floor reads for `pins`, with its free bytes and why they could not be read: of the models
/// folders the files go to, the one with the least room, as each may be a link to another disk.
pub(crate) fn tightest<'a>(
    free_space: fn(&Path) -> io::Result<u64>,
    layout: &Layout,
    pins: impl Iterator<Item = &'a Pin>,
) -> (PathBuf, u64, Option<String>) {
    let mut folders: Vec<PathBuf> = pins
        .filter_map(|pin| layout.models_folder(pin).ok())
        .map(|folder| existing_ancestor(&folder))
        .collect();
    folders.sort();
    folders.dedup();
    if folders.is_empty() {
        folders.push(existing_ancestor(layout.base()));
    }
    let read = |folder: PathBuf| {
        let (free, unread) = free_under(free_space, &folder);
        (folder, free, unread)
    };
    let mut rooms = folders.into_iter().map(read);
    let first = rooms.next().unwrap_or_else(|| read(PathBuf::from("/")));
    rooms.fold(
        first,
        |least, room| if room.1 < least.1 { room } else { least },
    )
}

/// The floor's refusal in words.
pub(crate) fn floor_words(
    needed: u64,
    margin: u64,
    free: u64,
    unread: Option<&str>,
    folder: &Path,
) -> String {
    let have = match unread {
        Some(why) => format!(
            "the free space under {} cannot be read ({why})",
            folder.display()
        ),
        None => format!("{} is free under {}", human_bytes(free), folder.display()),
    };
    format!(
        "disk floor: {} to download plus a {} margin, but {have}",
        human_bytes(needed),
        human_bytes(margin)
    )
}

/// The deepest existing folder at or above `path` (the floor reads its volume before the models folder exists).
pub fn existing_ancestor(path: &Path) -> PathBuf {
    let mut cur = path;
    loop {
        if cur.exists() {
            return cur.to_path_buf();
        }
        match cur.parent() {
            Some(p) if !p.as_os_str().is_empty() => cur = p,
            _ => return PathBuf::from("/"),
        }
    }
}

/// A progress event for `pin`.
fn event(pin: &Pin, got: u64, state: FetchState, error: Option<String>) -> Progress {
    Progress {
        id: pin.id.clone(),
        group: pin.group.clone(),
        file: pin.file.clone(),
        got,
        total: pin.bytes,
        state,
        error,
    }
}

/// The last event of a pin: `done` at its full size, or `failed` with the outcome's words.
fn final_event(pin: &Pin, outcome: &Outcome) -> Progress {
    match outcome {
        Outcome::Refused { reason } => event(pin, 0, FetchState::Failed, Some(reason.clone())),
        Outcome::Failed {
            reason,
            partial_bytes,
        } => event(
            pin,
            *partial_bytes,
            FetchState::Failed,
            Some(reason.clone()),
        ),
        _ => event(pin, pin.bytes, FetchState::Done, None),
    }
}

/// What happened to one pin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Already at its pin.
    Present { path: PathBuf },
    /// Used in place from the Hugging Face cache.
    Reused { path: PathBuf },
    /// Downloaded (resumed from `resumed_from` bytes when not 0).
    Fetched { path: PathBuf, resumed_from: u64 },
    /// Refused: a wrong digest or size (any partial removed), a file in the way, a URL not allowed.
    Refused { reason: String },
    /// Stopped short: the partial is kept for the next run.
    Failed { reason: String, partial_bytes: u64 },
}

impl Outcome {
    pub fn ok(&self) -> bool {
        matches!(
            self,
            Outcome::Present { .. } | Outcome::Reused { .. } | Outcome::Fetched { .. }
        )
    }

    pub fn word(&self) -> &'static str {
        match self {
            Outcome::Present { .. } => "present",
            Outcome::Reused { .. } => "reused",
            Outcome::Fetched { .. } => "fetched",
            Outcome::Refused { .. } => "refused",
            Outcome::Failed { .. } => "failed",
        }
    }

    pub fn to_json(&self, pin: &Pin) -> Value {
        let mut row = json!({
            "id": pin.id,
            "outcome": self.word(),
            "bytes": pin.bytes,
            "sha256": pin.sha256,
            "license": pin.license,
        });
        match self {
            Outcome::Present { path } | Outcome::Reused { path } => {
                row["path"] = json!(path.to_string_lossy());
            }
            Outcome::Fetched { path, resumed_from } => {
                row["path"] = json!(path.to_string_lossy());
                row["resumed_from"] = json!(resumed_from);
            }
            Outcome::Refused { reason } => row["reason"] = json!(reason),
            Outcome::Failed {
                reason,
                partial_bytes,
            } => {
                row["reason"] = json!(reason);
                row["partial_bytes"] = json!(partial_bytes);
            }
        }
        if pin.kind == Kind::Archive {
            row["note"] = json!("a tarball: unpack it and check its per-file pins before use");
        }
        row
    }
}

/// The disk floor refused the fetch before anything moved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FloorRefused {
    pub needed: u64,
    pub margin: u64,
    pub free: u64,
    /// Why the free space could not be read (`free` is 0 then).
    pub free_unread: Option<String>,
    pub folder: PathBuf,
}

impl FloorRefused {
    pub fn message(&self) -> String {
        floor_words(
            self.needed,
            self.margin,
            self.free,
            self.free_unread.as_deref(),
            &self.folder,
        )
    }

    pub fn to_json(&self) -> Value {
        json!({
            "free_unread": self.free_unread,
            "refused": "disk_floor",
            "needed_bytes": self.needed,
            "margin_bytes": self.margin,
            "free_bytes": self.free,
            "folder": self.folder.to_string_lossy(),
            "reason": self.message(),
        })
    }
}

/// The Hugging Face cache file a `huggingface.co/<org>/<repo>/resolve/<rev>/<path>` URL is stored as.
pub fn hf_cache_path(cache: &Path, url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("https://huggingface.co/")?;
    let mut parts = rest.splitn(5, '/');
    let (org, repo, verb, rev, file) = (
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
    );
    let seg_ok = |s: &str| {
        !s.is_empty()
            && s != "."
            && s != ".."
            && !s.contains('\\')
            && !s.chars().any(char::is_control)
    };
    if verb != "resolve"
        || !seg_ok(org)
        || !seg_ok(repo)
        || rev.len() != 40
        || !rev.bytes().all(|b| b.is_ascii_hexdigit())
        || file.split('/').any(|s| !seg_ok(s))
    {
        return None;
    }
    Some(
        cache
            .join(format!("models--{org}--{repo}"))
            .join("snapshots")
            .join(rev)
            .join(file),
    )
}

/// Pass 1 of every fetch (`--source reach` shares it): what is already at its pin here, or reusable from
/// the Hugging Face cache, by pin id; and how many bytes are left to move (a partial download counts what it lacks).
/// A pin whose folder may not be written ([`Layout::refusal`]) is refused here, before anything moves for it.
pub fn settle_all(
    pins: &[&Pin],
    layout: &Layout,
    opts: &FetchOptions,
    progress: &mut dyn FnMut(&Progress),
) -> (BTreeMap<String, Outcome>, u64) {
    let state_path = layout.state_file();
    let mut state = State::read(&state_path);
    let mut state_dirty = false;
    let mut settled: BTreeMap<String, Outcome> = BTreeMap::new();
    let mut needed = 0u64;
    let mut seen_dests: Vec<PathBuf> = Vec::new();
    for pin in pins {
        let refusal = layout.refusal(pin);
        let dest = layout.dest(pin);
        // A folder that is no models folder is not even read; behind a link, a file already at its pin still counts.
        if layout.takes(pin) {
            if dest.exists() {
                progress(&event(pin, pin.bytes, FetchState::Verifying, None));
            }
            if let Some(outcome) = settle_local(pin, &dest, opts, &mut state, &mut state_dirty) {
                settled.insert(pin.id.clone(), outcome);
                continue;
            }
        }
        if let Some(reason) = refusal {
            settled.insert(pin.id.clone(), Outcome::Refused { reason });
            continue;
        }
        if seen_dests.contains(&dest) {
            continue; // the same file under two groups (the codec): counted once
        }
        let partial = fs::symlink_metadata(partial_path(&dest))
            .ok()
            .filter(|m| m.is_file())
            .map_or(0, |m| m.len());
        needed = needed.saturating_add(pin.bytes.saturating_sub(partial.min(pin.bytes)));
        seen_dests.push(dest);
    }
    if state_dirty {
        // A failed write only loses the record; the next run re-finds the file by hash.
        best_effort::note("write the model state record", state.write(&state_path));
    }
    (settled, needed)
}

/// Fetch `pins` into `layout`. Err only for the disk floor, which refuses the whole run before any download.
pub fn fetch_all(
    pins: &[&Pin],
    layout: &Layout,
    opts: &FetchOptions,
    progress: &mut dyn FnMut(&Progress),
) -> Result<Vec<(Pin, Outcome)>, FloorRefused> {
    // Pass 1: what is already here, or reusable, and how many bytes are left to move.
    let (mut settled, needed) = settle_all(pins, layout, opts, progress);

    // Pass 2: the floor, before one byte moves.
    if needed > 0 {
        let left = pins
            .iter()
            .copied()
            .filter(|p| !settled.contains_key(&p.id));
        let (folder, free, free_unread) = tightest(opts.free_space, layout, left);
        if free_unread.is_some() || free < needed.saturating_add(opts.min_free_bytes) {
            return Err(FloorRefused {
                needed,
                margin: opts.min_free_bytes,
                free,
                free_unread,
                folder,
            });
        }
    }

    // Pass 3: download what is left, one file at a time.
    for pin in pins.iter().filter(|p| !settled.contains_key(&p.id)) {
        let partial = fs::symlink_metadata(partial_path(&layout.dest(pin))).map_or(0, |m| m.len());
        progress(&event(
            pin,
            partial.min(pin.bytes),
            FetchState::Queued,
            None,
        ));
    }
    let agent = agent(!opts.allow_loopback_http);
    let mut out = Vec::new();
    for pin in pins {
        let outcome = match settled.remove(&pin.id) {
            Some(outcome) => outcome,
            None => {
                let dest = layout.dest(pin);
                if dest.exists() {
                    // Fetched a moment ago under another group (the same file)
                    match sha256_file(&dest) {
                        Ok(d) if d == pin.sha256 => Outcome::Present { path: dest },
                        _ => Outcome::Refused {
                            reason: format!("{} is not at its pin", dest.display()),
                        },
                    }
                } else {
                    let url = match &opts.source_folder {
                        Some(folder) => folder_url(pin, folder),
                        None => resolve_source(
                            opts.sources.get(&pin.id).unwrap_or(&pin.url),
                            &opts.archive,
                        ),
                    };
                    match url {
                        Ok(url) => download(&agent, pin, &url, &dest, opts, progress),
                        Err(reason) => Outcome::Failed {
                            reason,
                            partial_bytes: 0,
                        },
                    }
                }
            }
        };
        progress(&final_event(pin, &outcome));
        out.push(((*pin).clone(), outcome));
    }
    Ok(out)
}

/// Present, refused-in-the-way or reused, without the network; `None` when a download is needed.
fn settle_local(
    pin: &Pin,
    dest: &Path,
    opts: &FetchOptions,
    state: &mut State,
    dirty: &mut bool,
) -> Option<Outcome> {
    if dest.exists() {
        return Some(match sha256_file(dest) {
            Ok(d) if d == pin.sha256 => Outcome::Present {
                path: dest.to_path_buf(),
            },
            Ok(d) => Outcome::Refused {
                reason: format!(
                    "{} exists with sha256 {d}, not the pin {}: move it aside (it is never replaced)",
                    dest.display(),
                    pin.sha256
                ),
            },
            Err(e) => Outcome::Refused {
                reason: format!("{}: {e}", dest.display()),
            },
        });
    }
    if let Some(r) = state.reused.get(&pin.id).cloned() {
        if r.sha256 == pin.sha256 && sha256_file(&r.path).is_ok_and(|d| d == pin.sha256) {
            return Some(Outcome::Reused { path: r.path });
        }
        state.reused.remove(&pin.id);
        *dirty = true;
    }
    if pin.kind != Kind::File {
        return None;
    }
    let candidate = hf_cache_path(opts.hf_cache.as_deref()?, &pin.url)?;
    let size_ok = fs::metadata(&candidate).is_ok_and(|m| m.is_file() && m.len() == pin.bytes);
    if size_ok && sha256_file(&candidate).is_ok_and(|d| d == pin.sha256) {
        state.reused.insert(
            pin.id.clone(),
            Reused {
                path: candidate.clone(),
                sha256: pin.sha256.clone(),
            },
        );
        *dirty = true;
        return Some(Outcome::Reused { path: candidate });
    }
    None
}

fn agent(https_only: bool) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .https_only(https_only)
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        // A total for one body read; a longer download is resumed by the next attempt.
        .timeout_recv_body(Some(Duration::from_secs(15 * 60)))
        .user_agent(USER_AGENT)
        .build()
        .into()
}

/// The scheme of a source in the archive folder: `archive:<relative path>` (models.toml's decision run).
pub const ARCHIVE_SCHEME: &str = "archive:";

/// A relative path with no `..`, `.` or empty segment: what an `archive:` source may name.
pub fn archive_relative_ok(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.starts_with('/')
        && !rel.contains('\\')
        && !rel.chars().any(char::is_control)
        && rel
            .split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

/// The URL a pin is fetched from: an `archive:<relative path>` source as `file://<archive>/<relative path>` (`%`
/// escaped, as a folder source's URL), any other URL as it is. Without an archive root the error names the fix.
pub fn resolve_source(url: &str, archive: &Result<PathBuf, String>) -> Result<String, String> {
    let Some(rel) = url.strip_prefix(ARCHIVE_SCHEME) else {
        return Ok(url.to_string());
    };
    if !archive_relative_ok(rel) {
        return Err(format!(
            "{url}: an archive: source is a relative path inside the archive"
        ));
    }
    match archive {
        Ok(root) => Ok(format!(
            "file://{}",
            root.join(rel).to_string_lossy().replace('%', "%25")
        )),
        Err(why) => Err(format!(
            "{url} is in the archive folder: {why} (for the decision run, --decision-run-source <url or path> names another place)"
        )),
    }
}

/// A URL as a message shows it: without its user part, its query and its fragment, where a credential may be.
pub fn shown_url(url: &str) -> String {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return url.to_string();
    }
    let bare = url.split(['?', '#']).next().unwrap_or(url);
    let more = if bare.len() < url.len() { "?..." } else { "" };
    format!("{}{more}", crate::safe_io::redact_secrets(bare))
}

enum OpenError {
    /// Worth another attempt (a reset, a timeout, a 5xx).
    Retry(String),
    /// Never worth one (a 404, a file that is not on this machine, a URL not allowed).
    Fatal(String),
}

fn is_allowed_fetch_url(url: &str, allow_loopback_http: bool) -> bool {
    if url.is_empty() || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    if let Some(after) = url.strip_prefix("https://") {
        let authority = after.split(['/', '?', '#']).next().unwrap_or("");
        return !authority.is_empty();
    }
    if !allow_loopback_http {
        return false;
    }
    let Some(after) = url.strip_prefix("http://") else {
        return false;
    };
    let authority = after.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let Some((host, port_str)) = (if let Some(rest) = authority.strip_prefix('[') {
        rest.split_once("]:")
    } else {
        authority.rsplit_once(':')
    }) else {
        return false;
    };
    let host_ok = matches!(host, "127.0.0.1" | "localhost" | "::1");
    host_ok
        && !port_str.is_empty()
        && port_str.bytes().all(|b| b.is_ascii_digit())
        && port_str.parse::<u16>().is_ok_and(|p| p >= 1)
}

/// The body of `url` from byte `offset`; the bool says whether it starts at `offset` (else at 0).
fn open(
    agent: &ureq::Agent,
    url: &str,
    offset: u64,
    opts: &FetchOptions,
) -> Result<(Box<dyn Read>, bool), OpenError> {
    if let Some(path) = url.strip_prefix("file://") {
        let decoded = percent_decode(path);
        if decoded.contains('\0') {
            return Err(OpenError::Fatal(format!("{url}: invalid file URL")));
        }
        let path = PathBuf::from(decoded);
        let mut file = crate::safe_io::open_regular(&path, true).map_err(|e| {
            OpenError::Fatal(format!(
                "{} is not readable on this machine: {e}",
                path.display()
            ))
        })?;
        file.seek(SeekFrom::Start(offset))
            .map_err(|e| OpenError::Fatal(e.to_string()))?;
        return Ok((Box::new(file), true));
    }
    let shown = shown_url(url);
    if !is_allowed_fetch_url(url, opts.allow_loopback_http) {
        return Err(OpenError::Fatal(format!(
            "{shown}: only https:// and file:// URLs are fetched"
        )));
    }
    let mut request = agent.get(url);
    if offset > 0 {
        request = request.header("Range", format!("bytes={offset}-"));
    }
    let response = request.call().map_err(|e| {
        OpenError::Retry(format!(
            "{shown}: {}",
            crate::safe_io::redact_secrets(&e.to_string())
        ))
    })?;
    let status = response.status().as_u16();
    match status {
        206 => {
            let range = response
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_string();
            if !range.starts_with(&format!("bytes {offset}-")) {
                return Err(OpenError::Fatal(format!(
                    "{shown}: asked for bytes {offset}- and got the range {range:?}"
                )));
            }
            Ok((Box::new(response.into_body().into_reader()), true))
        }
        200 => Ok((Box::new(response.into_body().into_reader()), offset == 0)),
        429 | 500..=599 => Err(OpenError::Retry(format!("{shown}: HTTP {status}"))),
        _ => Err(OpenError::Fatal(format!("{shown}: HTTP {status}"))),
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Some(b) = s
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// How often a download reports when its percent has not moved (the setup window's progress bar).
const TICK: Duration = Duration::from_millis(250);

/// Emits a `downloading` event at the start, at each new percent, every [`TICK`] while bytes move, and at the end.
struct Meter<'a> {
    pin: &'a Pin,
    last_pct: Option<u64>,
    last: (Instant, u64),
    sink: &'a mut dyn FnMut(&Progress),
}

impl Meter<'_> {
    fn tick(&mut self, got: u64) {
        let pct = got.saturating_mul(100) / self.pin.bytes.max(1);
        let stale = self.last.0.elapsed() >= TICK && got != self.last.1;
        if self.last_pct != Some(pct) || stale {
            self.last_pct = Some(pct);
            self.last = (Instant::now(), got);
            (self.sink)(&event(self.pin, got, FetchState::Downloading, None));
        }
    }

    fn verifying(&mut self, got: u64) {
        (self.sink)(&event(self.pin, got, FetchState::Verifying, None));
    }
}

fn download(
    agent: &ureq::Agent,
    pin: &Pin,
    url: &str,
    dest: &Path,
    opts: &FetchOptions,
    progress: &mut dyn FnMut(&Progress),
) -> Outcome {
    let partial = partial_path(dest);
    let shown = shown_url(url);
    if let Some(parent) = dest.parent() {
        if let Err(e) = fs::create_dir_all(parent) {
            return Outcome::Refused {
                reason: format!("{}: {e}", parent.display()),
            };
        }
    }
    let mut got = fs::symlink_metadata(&partial)
        .ok()
        .filter(|m| m.is_file())
        .map_or(0, |m| m.len());
    if got > pin.bytes {
        best_effort::remove_file(&partial);
        got = 0;
    }
    let mut hasher = Sha256::new();
    if got > 0 {
        if let Err(e) = hash_prefix(&partial, &mut hasher) {
            return Outcome::Failed {
                reason: format!("{}: {e}", partial.display()),
                partial_bytes: got,
            };
        }
    }
    let mut resumed_from = got;
    let mut meter = Meter {
        pin,
        last_pct: None,
        last: (Instant::now(), got),
        sink: progress,
    };
    meter.tick(got);
    // A server that ignores Range starts every answer from zero: bytes move, and only passing the furthest byte so far
    // is progress.
    let mut furthest = got;
    let mut idle_attempts = 0u32;
    let mut last_error = String::new();
    while got < pin.bytes {
        if idle_attempts >= opts.attempts.max(1) {
            return Outcome::Failed {
                reason: format!(
                    "{last_error} ({idle_attempts} attempts got no further; the partial is kept, rerun to resume)"
                ),
                partial_bytes: got,
            };
        }
        if idle_attempts > 0 {
            std::thread::sleep(opts.retry_delay);
        }
        let (mut reader, from_offset) = match open(agent, url, got, opts) {
            Ok(opened) => opened,
            Err(OpenError::Fatal(reason)) => {
                return Outcome::Failed {
                    reason,
                    partial_bytes: got,
                }
            }
            Err(OpenError::Retry(reason)) => {
                last_error = reason;
                idle_attempts += 1;
                continue;
            }
        };
        if !from_offset {
            // The server sent the whole body: start over.
            got = 0;
            resumed_from = 0;
            hasher = Sha256::new();
        }
        let file = crate::safe_io::open_write_nofollow(&partial, got > 0, false, 0o600);
        let mut file = match file {
            Ok(f) => f,
            Err(e) => {
                return Outcome::Refused {
                    reason: format!("{}: {e}", partial.display()),
                }
            }
        };
        last_error.clear();
        let mut buf = vec![0u8; CHUNK];
        loop {
            let n = match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    last_error = format!("{shown}: {e} at {got} bytes");
                    break;
                }
            };
            if got.saturating_add(n as u64) > pin.bytes {
                drop(file);
                best_effort::remove_file(&partial);
                return Outcome::Refused {
                    reason: format!(
                        "{shown}: the body is longer than the pin's {} bytes; the partial is removed",
                        pin.bytes
                    ),
                };
            }
            if let Err(e) = file.write_all(&buf[..n]) {
                return Outcome::Failed {
                    reason: format!("{}: {e}", partial.display()),
                    partial_bytes: got,
                };
            }
            hasher.update(&buf[..n]);
            got += n as u64;
            meter.tick(got);
        }
        best_effort::note("flush the partial", file.flush());
        if got < pin.bytes && last_error.is_empty() {
            last_error = format!("{shown}: the body ended at {got} of {} bytes", pin.bytes);
        }
        if got > furthest {
            furthest = got;
            idle_attempts = 0;
        } else {
            idle_attempts += 1;
        }
    }
    meter.verifying(got);
    let digest = hex(&hasher.finalize());
    if digest != pin.sha256 {
        best_effort::remove_file(&partial);
        return Outcome::Refused {
            reason: format!(
                "{shown}: sha256 {digest} does not match the pin {}; the partial is removed",
                pin.sha256
            ),
        };
    }
    if let Err(e) = fs::rename(&partial, dest) {
        return Outcome::Failed {
            reason: format!("{}: {e}", dest.display()),
            partial_bytes: got,
        };
    }
    Outcome::Fetched {
        path: dest.to_path_buf(),
        resumed_from,
    }
}

fn hash_prefix(path: &Path, hasher: &mut Sha256) -> io::Result<()> {
    let mut file = crate::safe_io::open_regular(path, false)?;
    let mut buf = vec![0u8; CHUNK];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        hasher.update(&buf[..n]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hf_cache_path_maps_a_resolve_url_and_refuses_others() {
        let cache = Path::new("/c");
        let url = format!(
            "https://huggingface.co/Org/Repo/resolve/{}/sub/a.gguf",
            "b".repeat(40)
        );
        assert_eq!(
            hf_cache_path(cache, &url).unwrap(),
            PathBuf::from(format!(
                "/c/models--Org--Repo/snapshots/{}/sub/a.gguf",
                "b".repeat(40)
            ))
        );
        assert!(
            hf_cache_path(cache, "https://huggingface.co/Org/Repo/resolve/main/a.gguf").is_none()
        );
        assert!(hf_cache_path(cache, "https://github.com/a/b/releases/download/v1/x").is_none());
        let up = format!("https://huggingface.co/O/R/resolve/{}/../x", "b".repeat(40));
        assert!(hf_cache_path(cache, &up).is_none());
    }

    /// models.toml names the run tarball as `archive:<relative path>`, resolved here from the
    /// archive setting; nothing else changes, and no setting is a failure that names the fix.
    #[test]
    fn archive_source_resolves_from_the_archive_setting() {
        let root: Result<PathBuf, String> = Ok(PathBuf::from("/srv/archive"));
        assert_eq!(
            resolve_source("archive:runs/bakes/a 50%.tar.gz", &root).as_deref(),
            Ok("file:///srv/archive/runs/bakes/a 50%25.tar.gz")
        );
        assert_eq!(
            resolve_source("https://example.com/a.gguf", &root).as_deref(),
            Ok("https://example.com/a.gguf")
        );
        let none: Result<PathBuf, String> =
            Err("no archive setting: set VULPINE_ARCHIVE".to_string());
        let refused = resolve_source("archive:runs/a.tar.gz", &none).unwrap_err();
        assert!(
            refused.contains("VULPINE_ARCHIVE") && refused.contains("--decision-run-source"),
            "{refused}"
        );
        for bad in [
            "archive:",
            "archive:/abs/a",
            "archive:a/../b",
            "archive:a//b",
        ] {
            assert!(resolve_source(bad, &root).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_url_in_a_message_carries_no_credential() {
        for (url, shown) in [
            (
                "https://me:S3CRETV@h.example/a.gguf?X-Amz-Signature=S3CRETV#S3CRETV",
                "https://[REDACTED]@h.example/a.gguf?...",
            ),
            ("https://h.example/a.gguf", "https://h.example/a.gguf"),
            ("file:///srv/A B/what?.gguf", "file:///srv/A B/what?.gguf"),
        ] {
            assert_eq!(shown_url(url), shown);
        }
        let opts = FetchOptions::default();
        let refused = open(
            &agent(true),
            "http://me:S3CRETV@h.example/a?sig=S3CRETV",
            0,
            &opts,
        );
        let Err(OpenError::Fatal(why)) = refused else {
            panic!("plain http is refused");
        };
        assert!(!why.contains("S3CRETV"), "{why}");
    }

    #[test]
    fn percent_decode_reads_spaces() {
        assert_eq!(percent_decode("/a%20b/c.tar.gz"), "/a b/c.tar.gz");
        assert_eq!(percent_decode("/50%"), "/50%");
    }

    #[test]
    fn allowed_fetch_url_rejects_userinfo_bypass_and_control_chars() {
        assert!(is_allowed_fetch_url("https://example.com/a.gguf", false));
        assert!(is_allowed_fetch_url("http://127.0.0.1:8080/a.gguf", true));
        assert!(is_allowed_fetch_url("http://[::1]:8080/a.gguf", true));
        assert!(!is_allowed_fetch_url("http://127.0.0.1:8080/a.gguf", false));
        assert!(!is_allowed_fetch_url(
            "http://127.0.0.1:80@evil.test/a.gguf",
            true
        ));
        assert!(!is_allowed_fetch_url(
            "http://localhost:80.evil.test/a.gguf",
            true
        ));
        assert!(!is_allowed_fetch_url(
            "https://example.com/a\r\nX-Bad: 1",
            false
        ));
    }
}
