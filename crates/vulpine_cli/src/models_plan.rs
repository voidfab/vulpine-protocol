//! `vulpine models fetch --dry-run` and `--source folder`:
//! what a fetch would move, with sizes and the disk floor, before anything moves; and where a file is read from
//! when the source is a local folder (a drive, or the folder a paired gateway's pack lands in, `models_reach.rs`).
//!
//! The dry run reads only sizes on disk: no hashing, no network. A file with its pinned size is counted `present`
//! (the real fetch still hashes it), a partial download counts what is left, a file at another size is `wrong_size`
//! (the fetch refuses it and never replaces it), and a held row (no sha256 yet, or not redistributable) is listed
//! with its reason and counts nothing.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::models::{
    held_json, human_bytes, presence, url_host, Layout, Pin, Presence, Selection, State,
};
use crate::models_fetch::{floor_words, resolve_source, tightest, FetchOptions};

/// A model a fetch leaves out: the reason names what it would need.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub pin: Pin,
    pub reason: String,
}

impl Skipped {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.pin.id,
            "model": self.pin.group,
            "file": self.pin.file,
            "bytes_total": self.pin.bytes,
            "requires": self.pin.requires.word(),
            "state": "skipped",
            "reason": self.reason,
        })
    }
}

/// Split off the pins this build has no source for (an `archive:` source with no archive set up, and no other source
/// named). For a fetch that names no model: a pin already here stays, and so does one whose source is set up but does
/// not answer, which fails as any other.
pub fn split_sourceless<'m>(
    pins: Vec<&'m Pin>,
    layout: &Layout,
    opts: &FetchOptions,
) -> (Vec<&'m Pin>, Vec<Skipped>) {
    let state = State::read(&layout.state_file());
    let mut keep = Vec::new();
    let mut skipped = Vec::new();
    for pin in pins {
        let url = opts.sources.get(&pin.id).unwrap_or(&pin.url);
        match resolve_source(url, &opts.archive) {
            Err(reason)
                if matches!(
                    presence(pin, layout, &state),
                    Presence::Missing | Presence::Partial(_)
                ) =>
            {
                skipped.push(Skipped {
                    pin: pin.clone(),
                    reason,
                });
            }
            _ => keep.push(pin),
        }
    }
    (keep, skipped)
}

pub const PLAN_SCHEMA: &str = "vulpine.models-plan.v1";

/// One pin in the plan: what is on disk and how many bytes are left to move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanRow {
    pub pin: Pin,
    pub presence: Presence,
    pub to_fetch: u64,
    /// Why the fetch will refuse it: its folder may not be written.
    pub refused: Option<String>,
}

/// What a fetch would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub rows: Vec<PlanRow>,
    pub needed: u64,
    pub free: u64,
    /// Why the free space could not be read (`free` is 0 then).
    pub free_unread: Option<String>,
    pub margin: u64,
    pub folder: PathBuf,
}

impl Plan {
    pub fn floor_ok(&self) -> bool {
        self.needed == 0
            || (self.free_unread.is_none() && self.free >= self.needed.saturating_add(self.margin))
    }

    /// The floor's refusal in words, when it would refuse.
    pub fn floor_words(&self) -> Option<String> {
        (!self.floor_ok()).then(|| {
            floor_words(
                self.needed,
                self.margin,
                self.free,
                self.free_unread.as_deref(),
                &self.folder,
            )
        })
    }
}

/// The plan for `pins` into `layout`: sizes only, no hashing, no network.
pub fn plan(
    pins: &[&Pin],
    layout: &Layout,
    margin: u64,
    free_space: fn(&Path) -> std::io::Result<u64>,
) -> Plan {
    let state = State::read(&layout.state_file());
    let mut rows = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut needed = 0u64;
    for pin in pins {
        let found = presence(pin, layout, &state);
        let dest = layout.dest(pin);
        let mut to_fetch = match &found {
            Presence::Missing => pin.bytes,
            Presence::Partial(n) => pin.bytes.saturating_sub(*n),
            Presence::Present | Presence::Reused(_) | Presence::WrongSize(_) => 0,
        };
        // As the fetch does: a file already there counts behind a link, and not in a folder that is no models folder.
        let refused = layout.refusal(pin).filter(|_| {
            !layout.takes(pin) || !matches!(found, Presence::Present | Presence::Reused(_))
        });
        if refused.is_some() {
            to_fetch = 0;
        } else if seen.contains(&dest) {
            to_fetch = 0; // the same file under two groups (the codec): counted once
        } else {
            seen.push(dest);
        }
        needed += to_fetch;
        rows.push(PlanRow {
            pin: (*pin).clone(),
            presence: found,
            to_fetch,
            refused,
        });
    }
    let moving = rows.iter().filter(|r| r.to_fetch > 0).map(|r| &r.pin);
    let (folder, free, free_unread) = tightest(free_space, layout, moving);
    Plan {
        rows,
        needed,
        free,
        free_unread,
        margin,
        folder,
    }
}

/// The plan as the gateway app's setup window reads it.
pub fn plan_json(
    plan: &Plan,
    selection: &Selection<'_>,
    skipped: &[Skipped],
    source: &str,
) -> Value {
    let rows: Vec<Value> = plan
        .rows
        .iter()
        .map(|r| {
            let mut row = json!({
                "id": r.pin.id,
                "model": r.pin.group,
                "file": r.pin.file,
                "requires": r.pin.requires.word(),
                "state": r.presence.word(),
                "bytes_total": r.pin.bytes,
                "bytes_to_fetch": r.to_fetch,
                "sha256": r.pin.sha256,
                "license": r.pin.license,
                "url": r.pin.url,
                "redistributable": r.pin.redistributable,
            });
            if let Presence::Partial(n) | Presence::WrongSize(n) = r.presence {
                row["on_disk_bytes"] = json!(n);
            }
            if let Some(why) = &r.refused {
                row["refused"] = json!(why);
            }
            row
        })
        .collect();
    let mut value = json!({
        "schema": PLAN_SCHEMA,
        "dry_run": true,
        "source": source,
        "models": rows,
        "held": selection.held.iter().map(|h| held_json(h)).collect::<Vec<_>>(),
        "skipped": skipped.iter().map(Skipped::to_json).collect::<Vec<_>>(),
        "bytes_to_fetch": plan.needed,
        "free_bytes": plan.free,
        "free_unread": plan.free_unread,
        "margin_bytes": plan.margin,
        "folder": plan.folder.to_string_lossy(),
        "floor_ok": plan.floor_ok(),
    });
    if let Some(words) = plan.floor_words() {
        value["reason"] = json!(words);
    }
    value
}

/// The plan as text.
pub fn plan_text(plan: &Plan, selection: &Selection<'_>, skipped: &[Skipped]) -> String {
    let mut text = String::from("would fetch (dry run: nothing moves):\n");
    for r in &plan.rows {
        text.push_str(&format!(
            "  {:<60} {:>11} of {:>11}  {:<10} {} ({})\n",
            r.pin.id,
            human_bytes(r.to_fetch),
            human_bytes(r.pin.bytes),
            r.presence.word(),
            r.pin.requires.word(),
            url_host(&r.pin.url),
        ));
        if let Some(why) = &r.refused {
            text.push_str(&format!("    refused: {why}\n"));
        }
    }
    for h in &selection.held {
        text.push_str(&format!("  {:<60} held: {}\n", h.id, h.reason));
    }
    for s in skipped {
        text.push_str(&format!("  {:<60} skipped: {}\n", s.pin.id, s.reason));
    }
    let folder = plan.folder.display();
    let free = match &plan.free_unread {
        Some(why) => format!("the free space under {folder} cannot be read ({why})"),
        None => format!("{} free under {folder}", human_bytes(plan.free)),
    };
    text.push_str(&format!("{} to download, {free}", human_bytes(plan.needed)));
    match plan.floor_words() {
        Some(words) => text.push_str(&format!("\nrefused: {words}\n")),
        None => text.push('\n'),
    }
    text
}

/// The `file://` URL of `pin` inside a source folder ([`folder_file`]).
pub fn folder_url(pin: &Pin, folder: &Path) -> Result<String, String> {
    folder_file(pin, folder)
        .map(|found| format!("file://{}", found.to_string_lossy().replace('%', "%25")))
}

/// The file of `pin` inside a source folder: the app's layout (`<family>/<file>`), then the manifest's layout
/// (`<dir>/<file>`), then the file name alone. Err names every place it looked.
pub fn folder_file(pin: &Pin, folder: &Path) -> Result<PathBuf, String> {
    let mut candidates = vec![Layout::Root(folder.to_path_buf()).dest(pin)];
    if let Some(dir) = &pin.dir {
        candidates.push(folder.join(dir).join(&pin.file));
    }
    candidates.push(folder.join(&pin.file));
    match candidates.iter().find(|c| c.is_file()) {
        Some(found) => Ok(found.clone()),
        None => Err(format!(
            "{} is not in the source folder {} (looked for {})",
            pin.file,
            folder.display(),
            candidates
                .iter()
                .map(|c| c.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}
