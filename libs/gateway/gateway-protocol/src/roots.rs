//! (step 1): the XDG roots are `~/.config/vulpine` and `~/.local/state/vulpine`
//! (`~/.cache/vulpine` too, for the tools; the gateway keeps nothing there). For ONE release the gateway still reads
//! an install that has only the old root: the vulpine root wins when it exists, else the first old root that exists
//! (`foxline`, then the `fox9` state root opened), else the vulpine root (a new install). A fall-back is
//! logged once per root. creates the vulpine roots and points the old names at them with a symlink
//! only where no old root exists, so a new install and an old one both resolve to one real directory; moving an
//! existing operator root is docs/install.md's "Moving to the vulpine roots" (never done by the gateway).
//!
//! Moved from voice_gateway's vulpine_roots.rs so an Admin shell resolves the Admin socket without
//! the gateway; the gateway re-exports this module under its old path and keeps its tests there.
//! moved it again, from admin_markers into the protocol crate (feature `roots`), so the client
//! resolves its owner store without the Admin crate; admin_markers re-exports it as `admin_markers::roots`, and the
//! fall-back line keeps that log target.
//!
//! a gateway crate's `roots` is the same rule for the ctl crates (std only) and carries the
//! explicit migration. This copy takes no dependency on it because every detached GPUI app pins admin_markers in its
//! own Cargo.lock; the gateway's vulpine_roots tests hold the two to one answer and one fall-back line.
//!
//! The signing identity's directory (`~/.config/fox9/codesign`, kept by) is not under an old config root.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The root's directory name.
pub const VULPINE: &str = "vulpine";

/// The command a fall-back line names (`vulpine_env::roots::MIGRATE_COMMAND`).
pub const MIGRATE_COMMAND: &str = "just setup::migrate-roots <host>";

/// One XDG root the gateway resolves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Root {
    /// `~/.config/<root>`: per-host config the tools and the gateway read.
    Config,
    /// `~/.local/state/<root>`: the state config, the binaries, traces, sockets, stores.
    State,
}

impl Root {
    /// The base under the home directory.
    pub fn base(self) -> &'static str {
        match self {
            Root::Config => ".config",
            Root::State => ".local/state",
        }
    }

    /// The old roots, in the order the fall-back tries them (the alias kept for one release).
    pub fn legacy(self) -> &'static [&'static str] {
        match self {
            Root::Config => &["foxline"],
            Root::State => &["foxline", "fox9"],
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Root::Config => "config",
            Root::State => "state",
        }
    }
}

/// Where a root resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub root: Root,
    /// The directory to use.
    pub path: PathBuf,
    /// Set when `path` is an old root because the vulpine one does not exist: the vulpine path looked for.
    pub fell_back_from: Option<PathBuf>,
}

impl Resolved {
    /// The one log line a fall-back gets; `None` when the vulpine root (or a new install) resolved.
    pub fn fallback_line(&self) -> Option<String> {
        let wanted = self.fell_back_from.as_ref()?;
        Some(format!(
            "xdg {} root: {} does not exist; reading the old root {} for one release (move it: {MIGRATE_COMMAND}; docs/install.md, \"Moving to the vulpine roots\")",
            self.root.word(),
            wanted.display(),
            self.path.display(),
        ))
    }
}

/// Resolve `root` under `parent` (the directory that holds `vulpine` / `foxline`, e.g. `~/.local/state`).
pub fn resolve_under(parent: &Path, root: Root) -> Resolved {
    let wanted = parent.join(VULPINE);
    if wanted.exists() {
        return Resolved {
            root,
            path: wanted,
            fell_back_from: None,
        };
    }
    for old in root.legacy() {
        let candidate = parent.join(old);
        if candidate.is_dir() {
            return Resolved {
                root,
                path: candidate,
                fell_back_from: Some(wanted),
            };
        }
    }
    Resolved {
        root,
        path: wanted,
        fell_back_from: None,
    }
}

/// Resolve `root` under a home directory (`<home>/.config/…`, `<home>/.local/state/…`).
pub fn resolve_in(home: &Path, root: Root) -> Resolved {
    resolve_under(&home.join(root.base()), root)
}

static NOTED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// Log a fall-back's line once per old root per process; true when this call logged it.
pub fn note(resolved: &Resolved) -> bool {
    let Some(line) = resolved.fallback_line() else {
        return false;
    };
    let fresh = NOTED
        .lock()
        .map(|mut seen| seen.insert(resolved.path.clone()))
        .unwrap_or(false);
    if fresh {
        tracing::warn!(target: "admin_markers::roots", "{line}");
    }
    fresh
}

/// The root under `home`, its fall-back logged once.
pub fn dir_in(home: &Path, root: Root) -> PathBuf {
    let resolved = resolve_in(home, root);
    note(&resolved);
    resolved.path
}

fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

/// `~/.config/vulpine` (or the old root it falls back to).
pub fn config_dir() -> PathBuf {
    dir_in(&home(), Root::Config)
}

/// `~/.local/state/vulpine` (or the old root it falls back to).
pub fn state_dir() -> PathBuf {
    dir_in(&home(), Root::State)
}

/// The state root under `$HOME` (the env var, as the gateway's spool readers have always used); `None` without one.
pub fn state_dir_from_env() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty())?;
    Some(dir_in(Path::new(&home), Root::State))
}

/// A `~/…` spelling of a path under a root, for the config defaults that are expanded later.
pub fn tilde(root: Root, rest: &str) -> String {
    let home = home();
    let dir = dir_in(&home, root);
    let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or(VULPINE);
    format!("~/{}/{name}/{rest}", root.base())
}

/// The vulpine spelling of a `~/…` path that names an old root (the install skeleton is the same on every machine,
/// whichever root the machine that generated it resolves).
pub fn canonical(path: &str) -> String {
    for root in [Root::Config, Root::State] {
        for old in root.legacy() {
            let prefix = format!("~/{}/{old}", root.base());
            if let Some(rest) = path.strip_prefix(&prefix) {
                if rest.is_empty() || rest.starts_with('/') {
                    return format!("~/{}/{VULPINE}{rest}", root.base());
                }
            }
        }
    }
    path.to_string()
}
