//! `vulpine models fetch --source reach <ticket|->`:
//! models from a paired gateway over `vulpine/blobs/1`, behind `[reach] blobs` (off by default on a fresh install).
//!
//! The gateway shares its models root with `vulpine-reach blobs share --preset models` (only the files the manifest
//! lists); the ticket it prints names that pack. Here, in order:
//!
//! 1. Files already at their pin (or reused from the Hugging Face cache) are kept, as in every fetch.
//! 2. A pack folder left by an interrupted run (`<models base>/.reach-pack`) is used first.
//! 3. The disk floor counts what is left twice (the transfer's verified-chunk store, then the exported pack) plus the
//!    margin, before anything moves.
//! 4. `vulpine-reach blobs fetch - --into <base>/.reach-pack --progress-json` moves the pack (the ticket on its stdin,
//!    never in an argv or a log). A cut transfer keeps its verified chunks in the helper's per-pack store, so the next
//!    run asks only for what is missing. Its progress becomes one `reach/pack` row in the progress stream.
//! 5. Each selected file is hashed with sha256 in the pack folder. **Only a file at its manifest pin is accepted**
//!    (renamed into place); iroh's BLAKE3 proves the bytes arrived as the gateway sent them, which is the transport's
//!    check, never the acceptance check. A miss is refused with both digests and the BLAKE3 the receipt recorded.
//! 6. The pack folder and its receipt are removed (only ever that folder: it is this command's own).
//!
//! The helper binary is `--reach-helper <path>`, else `vulpine-reach` beside this binary, else [`INSTALLED_REACH`]
//! under the home folder; never a bare name on PATH.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::models::{sha256_file, Layout, Pin};
use crate::models_fetch::{
    existing_ancestor, free_under, settle_all, tightest, FetchOptions, FloorRefused, Outcome,
};
use crate::models_plan::folder_file;
pub use crate::models_stream::{FetchState, Progress};

/// The pack folder's name under the models base (a dot folder: never a model family).
pub const STAGING: &str = ".reach-pack";
/// The progress stream's row for the pack transfer as a whole.
pub const PACK_ID: &str = "reach/pack";
/// Where an installed helper is, under the home folder.
pub const INSTALLED_REACH: &str = ".local/state/vulpine/bin/vulpine-reach";

/// How long a helper that has ended may still have words in its pipes.
const HELPER_GRACE: Duration = Duration::from_secs(2);
/// The most kept of one line the helper writes to stderr.
const MAX_HELPER_LINE: usize = 64 * 1024;

/// Give `tell` each line of `from` until it ends, each cut at `max` bytes. However much is written is read: a long
/// transfer reports its progress as often as it likes.
fn each_line(mut from: impl BufRead, max: usize, mut tell: impl FnMut(String)) {
    let mut line: Vec<u8> = Vec::new();
    loop {
        let (used, whole) = match from.fill_buf() {
            Ok([]) => break,
            Ok(buf) => {
                let end = buf.iter().position(|&b| b == b'\n');
                let part = &buf[..end.unwrap_or(buf.len())];
                line.extend_from_slice(&part[..part.len().min(max.saturating_sub(line.len()))]);
                (end.map_or(buf.len(), |i| i + 1), end.is_some())
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        from.consume(used);
        if whole {
            tell(String::from_utf8_lossy(&std::mem::take(&mut line)).into_owned());
        }
    }
    if !line.is_empty() {
        tell(String::from_utf8_lossy(&line).into_owned());
    }
}

/// The pack folder for `layout`.
pub fn staging(layout: &Layout) -> PathBuf {
    layout.base().join(STAGING)
}

/// Where `vulpine-reach` writes the receipt for a pack exported to `into`: `<into>.blobs-receipt.json`, beside it.
pub fn receipt_path(into: &Path) -> PathBuf {
    let mut name = into.file_name().unwrap_or_default().to_os_string();
    name.push(".blobs-receipt.json");
    into.with_file_name(name)
}

/// The pack transfer's progress: bytes verified of the pack's proven size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReachProgress {
    pub done: u64,
    pub total: u64,
}

/// Moves one pack from the paired gateway into `into` (absent or empty) and answers the receipt's path.
pub trait ReachTransfer {
    fn fetch(
        &self,
        ticket: &str,
        into: &Path,
        progress: &mut dyn FnMut(ReachProgress),
    ) -> Result<PathBuf, String>;
}

/// The real transfer: the `vulpine-reach` helper binary.
pub struct HelperTransfer {
    pub binary: PathBuf,
}

impl HelperTransfer {
    /// The helper binary: `explicit` (`--reach-helper`), else beside this binary, else the installed one.
    pub fn locate(explicit: Option<&Path>, home: &Path) -> Result<Self, String> {
        let exe = std::env::current_exe().ok();
        Self::locate_with_exe(explicit, exe.as_deref(), home)
    }

    fn locate_with_exe(
        explicit: Option<&Path>,
        exe: Option<&Path>,
        home: &Path,
    ) -> Result<Self, String> {
        if let Some(path) = explicit {
            return Ok(HelperTransfer {
                binary: path.to_path_buf(),
            });
        }
        let mut tried = Vec::new();
        if let Some(beside) = exe.and_then(|p| p.parent().map(|d| d.join("vulpine-reach"))) {
            if beside.is_file() {
                return Ok(HelperTransfer { binary: beside });
            }
            tried.push(beside);
        }
        let installed = home.join(INSTALLED_REACH);
        if installed.is_file() {
            return Ok(HelperTransfer { binary: installed });
        }
        tried.push(installed);
        Err(format!(
            "no vulpine-reach helper (--reach-helper <path>; looked at {})",
            tried
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ))
    }
}

/// A ticket argument: `-` reads it from stdin (at most 64 KiB).
pub fn read_ticket(arg: &str) -> Result<String, String> {
    let mut text = arg.to_string();
    if arg == "-" {
        text.clear();
        std::io::stdin()
            .take(64 * 1024 + 1)
            .read_to_string(&mut text)
            .map_err(|error| format!("stdin holds no ticket ({error})"))?;
        if text.len() > 64 * 1024 {
            return Err("reach ticket exceeds 64 KiB".into());
        }
    }
    let text = text.trim().to_string();
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("not a reach ticket (a pack ticket from `vulpine-reach blobs share`)".into());
    }
    Ok(text)
}

impl ReachTransfer for HelperTransfer {
    fn fetch(
        &self,
        ticket: &str,
        into: &Path,
        progress: &mut dyn FnMut(ReachProgress),
    ) -> Result<PathBuf, String> {
        let mut child = Command::new(&self.binary)
            .args(["blobs", "fetch", "-", "--into"])
            .arg(into)
            .arg("--progress-json")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("{}: {e}", self.binary.display()))?;
        // Each pipe has a thread of its own, so a helper that fills one never waits on another, and nothing it leaves
        // behind with a pipe in hand keeps this call: once the helper has ended, its last words get HELPER_GRACE.
        if let Some(mut stdin) = child.stdin.take() {
            let line = format!("{ticket}\n");
            std::thread::spawn(move || {
                // A helper that exits before reading its stdin says why on stderr.
                let _sent = stdin.write_all(line.as_bytes());
            });
        }
        // The receipt's path is short: what is over the bound is read and dropped.
        let (tell_out, told_out) = std::sync::mpsc::channel();
        if let Some(mut out) = child.stdout.take() {
            std::thread::spawn(move || {
                let mut text = String::new();
                let _read = (&mut out).take(64 * 1024).read_to_string(&mut text);
                let _rest = std::io::copy(&mut out, &mut std::io::sink());
                let _told = tell_out.send(text);
            });
        }
        let (tell_line, told_line) = std::sync::mpsc::sync_channel::<String>(256);
        if let Some(stderr) = child.stderr.take() {
            std::thread::spawn(move || {
                each_line(BufReader::new(stderr), MAX_HELPER_LINE, |line| {
                    let _told = tell_line.send(line);
                });
            });
        }
        let mut last_words = String::new();
        let mut ended: Option<Instant> = None;
        loop {
            match told_line.recv_timeout(Duration::from_millis(100)) {
                Ok(line) => match serde_json::from_str::<Value>(&line) {
                    Ok(v) if v["event"] == "reach_progress" => progress(ReachProgress {
                        done: v["bytes_done"].as_u64().unwrap_or(0),
                        total: v["bytes_total"].as_u64().unwrap_or(0),
                    }),
                    _ if !line.trim().is_empty() => {
                        last_words = crate::safe_io::redact_secrets(
                            line.trim().trim_start_matches("vulpine-reach: "),
                        );
                    }
                    _ => {}
                },
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
            if ended.is_none() && matches!(child.try_wait(), Ok(Some(_))) {
                ended = Some(Instant::now());
            }
            if ended.is_some_and(|at| at.elapsed() >= HELPER_GRACE) {
                break;
            }
        }
        let status = child
            .wait()
            .map_err(|e| format!("{}: {e}", self.binary.display()))?;
        let stdout = told_out.recv_timeout(HELPER_GRACE).unwrap_or_default();
        if !status.success() {
            return Err(if last_words.is_empty() {
                format!("vulpine-reach blobs fetch exited with {status}")
            } else {
                last_words
            });
        }
        stdout
            .lines()
            .last()
            .map(|l| PathBuf::from(l.trim()))
            .filter(|p| p.is_file())
            .ok_or_else(|| "vulpine-reach blobs fetch named no receipt".to_string())
    }
}

/// The BLAKE3 the receipt beside `pack` records for each file name (empty when there is no receipt).
fn receipt_blake3(pack: &Path) -> BTreeMap<String, String> {
    let Ok(bytes) =
        crate::safe_io::read_regular_bounded(&receipt_path(pack), 4 * 1024 * 1024, false)
    else {
        return BTreeMap::new();
    };
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
        return BTreeMap::new();
    };
    value["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| Some((f["name"].as_str()?.into(), f["blake3"].as_str()?.into())))
        .collect()
}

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

/// Remove the pack folder and its receipt (this command's own; nothing else).
fn clear(pack: &Path) {
    if pack.file_name().and_then(|n| n.to_str()) == Some(STAGING) {
        let _gone = fs::remove_dir_all(pack);
        let _gone = fs::remove_file(receipt_path(pack));
    }
}

/// Move `from` (a file in the pack folder) to `dest`: a rename, or a copy and remove across volumes.
fn move_into(from: &Path, dest: &Path) -> std::io::Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::rename(from, dest).is_ok() {
        return Ok(());
    }
    let partial = crate::models::partial_path(dest);
    // A copy writes through a link; the leftover goes, and with it a link somebody put there.
    crate::best_effort::remove_file(&partial);
    fs::copy(from, &partial)?;
    fs::rename(&partial, dest)?;
    let _gone = fs::remove_file(from);
    Ok(())
}

/// Accept the files the pack folder holds for `missing`, each only at its sha256 pin.
fn adopt(
    missing: &[&Pin],
    layout: &Layout,
    pack: &Path,
    progress: &mut dyn FnMut(&Progress),
) -> BTreeMap<String, Outcome> {
    let blake3 = receipt_blake3(pack);
    let mut out = BTreeMap::new();
    for pin in missing {
        let dest = layout.dest(pin);
        if dest.exists() {
            // The same file under two groups (the codec), accepted a moment ago
            let outcome = match sha256_file(&dest) {
                Ok(d) if d == pin.sha256 => Outcome::Present { path: dest },
                _ => Outcome::Refused {
                    reason: format!("{} is not at its pin", dest.display()),
                },
            };
            out.insert(pin.id.clone(), outcome);
            continue;
        }
        let found = match folder_file(pin, pack) {
            Ok(found) => found,
            Err(_) => {
                out.insert(
                    pin.id.clone(),
                    Outcome::Failed {
                        reason: format!(
                            "{} is not in the gateway's models pack (share it there with `vulpine-reach blobs share --preset models`)",
                            pin.file
                        ),
                        partial_bytes: 0,
                    },
                );
                continue;
            }
        };
        progress(&event(pin, pin.bytes, FetchState::Verifying, None));
        let name = found
            .strip_prefix(pack)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let outcome = match sha256_file(&found) {
            Ok(digest) if digest == pin.sha256 => match move_into(&found, &dest) {
                Ok(()) => Outcome::Fetched {
                    path: dest,
                    resumed_from: 0,
                },
                Err(e) => Outcome::Failed {
                    reason: format!("{}: {e}", dest.display()),
                    partial_bytes: 0,
                },
            },
            Ok(digest) => Outcome::Refused {
                reason: format!(
                    "{name} arrived over reach intact (BLAKE3 {}, the transport's check) but its sha256 {digest} does not match the pin {}: refused; the gateway's copy is not the pinned model",
                    blake3.get(&name).map_or("not recorded", String::as_str),
                    pin.sha256
                ),
            },
            Err(e) => Outcome::Failed {
                reason: format!("{}: {e}", found.display()),
                partial_bytes: 0,
            },
        };
        out.insert(pin.id.clone(), outcome);
    }
    out
}

/// Fetch `pins` into `layout` from the paired gateway's models pack named by `ticket`. Err only for the disk floor,
/// which refuses before anything moves.
pub fn fetch_over_reach(
    pins: &[&Pin],
    layout: &Layout,
    opts: &FetchOptions,
    ticket: &str,
    transfer: &dyn ReachTransfer,
    progress: &mut dyn FnMut(&Progress),
) -> Result<Vec<(Pin, Outcome)>, FloorRefused> {
    let (mut settled, _needed) = settle_all(pins, layout, opts, progress);
    let pack = staging(layout);
    let missing = |settled: &BTreeMap<String, Outcome>| -> Vec<&Pin> {
        pins.iter()
            .copied()
            .filter(|p| !settled.contains_key(&p.id))
            .collect()
    };

    // A pack left by an interrupted run goes first.
    if pack.is_dir() && !missing(&settled).is_empty() {
        let found = adopt(&missing(&settled), layout, &pack, progress);
        settled.extend(found.into_iter().filter(|(_, o)| o.ok()));
    }
    clear(&pack);

    let left = missing(&settled);
    if !left.is_empty() {
        let mut needed = 0u64;
        let mut seen: Vec<PathBuf> = Vec::new();
        for pin in &left {
            let dest = layout.dest(pin);
            if !seen.contains(&dest) {
                needed = needed.saturating_add(pin.bytes);
                seen.push(dest);
            }
        }
        // The transfer's verified-chunk store and the exported pack both hold the bytes at the peak.
        let needed = needed.saturating_mul(2);
        // The transfer lands under the base, and the files then move to their models folders: both need the room.
        let base = existing_ancestor(layout.base());
        let (free, free_unread) = free_under(opts.free_space, &base);
        let staged = (base, free, free_unread);
        let landed = tightest(opts.free_space, layout, left.iter().copied());
        let (folder, free, free_unread) = if landed.1 < staged.1 { landed } else { staged };
        if free_unread.is_some() || free < needed.saturating_add(opts.min_free_bytes) {
            return Err(FloorRefused {
                needed,
                margin: opts.min_free_bytes,
                free,
                free_unread,
                folder,
            });
        }
        for pin in &left {
            progress(&event(pin, 0, FetchState::Queued, None));
        }
        let pack_row = |p: ReachProgress| Progress {
            id: PACK_ID.into(),
            group: "reach".into(),
            file: STAGING.into(),
            got: p.done,
            total: p.total,
            state: FetchState::Downloading,
            error: None,
        };
        let moved = match fs::create_dir_all(layout.base()) {
            Ok(()) => transfer.fetch(ticket, &pack, &mut |p| progress(&pack_row(p))),
            Err(e) => Err(format!("{}: {e}", layout.base().display())),
        };
        match moved {
            Ok(_receipt) => settled.extend(adopt(&left, layout, &pack, progress)),
            Err(reason) => {
                for pin in &left {
                    settled.insert(
                        pin.id.clone(),
                        Outcome::Failed {
                            reason: format!(
                                "the reach transfer did not finish: {reason} (rerun to resume from the verified chunks)"
                            ),
                            partial_bytes: 0,
                        },
                    );
                }
            }
        }
        clear(&pack);
    }

    let mut out = Vec::new();
    for pin in pins {
        let outcome = settled.remove(&pin.id).unwrap_or(Outcome::Failed {
            reason: "not fetched".into(),
            partial_bytes: 0,
        });
        progress(&final_event(pin, &outcome));
        out.push(((*pin).clone(), outcome));
    }
    Ok(out)
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ticket_is_plain_text_and_never_empty() {
        assert_eq!(read_ticket(" blobabc123\n").unwrap(), "blobabc123");
        assert!(read_ticket("").is_err());
        assert!(read_ticket("blob abc").is_err());
        assert!(read_ticket("../x").is_err());
    }

    #[test]
    fn the_receipt_sits_beside_the_pack_and_clear_touches_only_the_pack() {
        assert_eq!(
            receipt_path(Path::new("/m/.reach-pack")),
            PathBuf::from("/m/.reach-pack.blobs-receipt.json")
        );
        let tmp = tempfile::tempdir().unwrap();
        let other = tmp.path().join("tts");
        fs::create_dir_all(&other).unwrap();
        clear(&other);
        assert!(
            other.exists(),
            "a folder not named .reach-pack is never removed"
        );
    }

    #[test]
    fn an_explicit_helper_wins_and_a_missing_one_names_where_it_looked() {
        let home = Path::new("/nowhere-home");
        let explicit = HelperTransfer::locate(Some(Path::new("/opt/r")), home);
        assert_eq!(explicit.unwrap().binary, PathBuf::from("/opt/r"));
        match HelperTransfer::locate(None, home) {
            Err(why) => {
                assert!(
                    why.contains("/nowhere-home/.local/state/vulpine/bin/vulpine-reach"),
                    "{why}"
                );
            }
            Ok(found) => assert!(found.binary.ends_with("vulpine-reach")),
        }
    }

    #[test]
    fn locate_finds_the_installed_helper_under_the_home_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let installed = tmp.path().join(INSTALLED_REACH);
        fs::create_dir_all(installed.parent().unwrap()).unwrap();
        fs::write(&installed, b"#!/bin/sh\n").unwrap();
        let found = HelperTransfer::locate_with_exe(None, None, tmp.path()).unwrap();
        assert_eq!(found.binary, installed);
    }
}
