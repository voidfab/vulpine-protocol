//! `vulpine <word>`: the built-in of that name, else the extension program `vulpine-<word>`, the
//! dispatch git and cargo use.
//!
//! An extension is found, in order: beside the `vulpine` binary (its real folder, so an app bundle's helper folder
//! even through a link), in the state root's `bin` (`~/.local/state/vulpine/bin`), then on `PATH` (absolute
//! entries only). It runs with the rest of the words and the environment unchanged, in place of this process, so its
//! exit code is vulpine's. A built-in's word (and a reserved one, a built-in still to land) never runs a program, and
//! the order means a program on `PATH` cannot shadow a first-party command installed beside `vulpine` or in the state
//! root. A word that is neither refuses with the near words (a "did you mean").
//!
//! The words are this file's own lists: no two first-party commands claim one word, and no command shadows a
//! built-in.
//!
//! `vulpine help` lists the built-ins, then the extensions found: first-party ones (a registry word), third-party ones
//! (any other one-word `vulpine-<word>`), and what it ignored. It never runs a program to describe it. A runtime
//! helper (`vulpine-<category>-<name>`, or one of today's one-word helpers in [`HELPERS`]) and an application
//! (`…-app`) are not listed; `vulpine <helper-name>` still runs one by hand, and `vulpine <name>-app` refuses (an
//! application opens with `vulpine open <app>`).

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// The dispatch's lines in `vulpine --help`.
pub const USAGE: &str = "usage: vulpine help | vulpine <word> [args...]

  Any word that is not a built-in runs the program vulpine-<word>, found beside vulpine, then in the state
  root's bin, then on PATH; it gets the rest of the words and the environment, and its exit code is vulpine's
  (126 it did not start, 127 a first-party command or an extension's interpreter not there, 64 an unknown
  word or an application's name). `vulpine help` lists the
  built-ins and the extensions found; `vulpine --version` prints this build's version.";

/// The words `vulpine` answers itself, with a line for `vulpine help` (the registry's `builtins`, less [`RESERVED`]).
pub const BUILTINS: &[(&str, &str)] = &[
    (
        "tool",
        "the tool registry: check, list, why, describe, doctor, run, enable, adopt, prune, pack",
    ),
    (
        "pack",
        "extension packs: check, build, list, plan, install, enable, update, remove",
    ),
    ("models", "the model pins: list, verify, path, fetch"),
    (
        "voice",
        "the voice server and frozen voice identities: serve, validate, cache-key, upgrade-persona",
    ),
    ("setup", "the Gateway's first run, headless; setup status"),
    (
        "messages",
        "the operator's message book; send and inbox as this machine",
    ),
    (
        "cutoff",
        "when the gateway cut you off, and the hold that would not have",
    ),
    (
        "mcp",
        "serve: the registered tools as an MCP server on stdio (off until --enable)",
    ),
    ("version", "this build's version (also --version)"),
    ("help", "this list: the built-ins and the extensions found"),
];

/// `vulpine audio` for files, answered by this binary; its device verbs are the first-party command `vulpine-audio`.
/// Not in [`BUILTINS`]: the word belongs to that command.
const AUDIO_FILES: (&str, &str) = (
    "audio",
    "audio files: spectrogram, cues, nle-export (device verbs need vulpine-audio)",
);

/// `vulpine --version`'s line.
pub const VERSION: &str = concat!("vulpine ", env!("CARGO_PKG_VERSION"), "\n");

/// Built-in words the registry reserves for a built-in that has not landed: never dispatched to a program.
pub const RESERVED: &[&str] = &["doctor", "open"];

/// The first-party command words with the line `vulpine help` prints.
pub const FIRST_PARTY: &[(&str, &str)] = &[
    (
        "audio",
        "output devices: list, set, volume, watch; views: spectrogram, cues, nle-export",
    ),
    ("brain", "the brain tools' helper verbs"),
    ("call", "is the operator in a call"),
    ("fleet", "the fleet adapter"),
    (
        "herdr",
        "the herdr verbs the brain tools and a person share",
    ),
    ("home", "the home bridge's adapter"),
    ("provider", "is a model provider degraded"),
    (
        "reach",
        "reach a gateway from elsewhere: pair, serve, relay",
    ),
    ("record", "record a window or region with marks"),
    ("roll", "swap or inspect the numbered gateway build"),
    ("room", "make a room speaker say or play something"),
    ("screen", "the screen reads, and the screen agent's bundle"),
    ("speech", "Apple's recognizer as the second opinion"),
    ("vision", "who is there, for one camera"),
    ("wechat", "the WeChat send channel's control plane"),
];

/// Programs whose binary is one word (`vulpine-<word>`) that nobody types, so `vulpine help` does not list them.
pub const HELPERS: &[&str] = &["gateway"];

/// The longest word `vulpine` dispatches (and suggests near words for).
pub const MAX_WORD: usize = 64;

/// Where an extension was found, in the order they are searched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Place {
    /// The folder the `vulpine` binary is in.
    Beside,
    /// The state root's `bin`.
    StateBin,
    /// A `PATH` entry.
    Path,
}

impl Place {
    pub fn label(self) -> &'static str {
        match self {
            Place::Beside => "beside vulpine",
            Place::StateBin => "state bin",
            Place::Path => "PATH",
        }
    }
}

/// The folders an extension is looked for in.
#[derive(Debug, Clone, Default)]
pub struct Search {
    pub beside: Option<PathBuf>,
    pub state_bin: Option<PathBuf>,
    pub path_var: Option<OsString>,
}

/// A `vulpine-<word>` program found on the search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub word: String,
    pub program: PathBuf,
    pub place: Place,
}

/// What `vulpine <word>` is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    Builtin,
    /// A built-in's word that has not landed yet.
    Reserved,
    /// Run this program with the rest of the words.
    Run(Found),
    /// A first-party word whose program is not installed here.
    NotInstalled,
    /// `<name>-app`: an application, opened with `vulpine open <app>`, never run as a command.
    Application,
    /// Neither a built-in nor a program found: the near words.
    Unknown(Vec<String>),
}

/// What a folder entry's name is to the dispatch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Name {
    /// `vulpine-<word>`, a word the dispatch can run.
    Word(String),
    /// `vulpine-<something>` that is not a word (not UTF-8, upper case, too long): listed as ignored, never run.
    Odd,
    /// Not a `vulpine-` name.
    NotOurs,
}

/// The name of a folder entry, read as bytes (a name need not be UTF-8).
pub fn classify(name: &OsStr) -> Name {
    let Some(rest) = name.as_bytes().strip_prefix(b"vulpine-") else {
        return Name::NotOurs;
    };
    match std::str::from_utf8(rest) {
        Ok(word) if is_word(word) => Name::Word(word.to_string()),
        _ => Name::Odd,
    }
}

impl Search {
    /// The process's search: beside the real `vulpine` binary, the state root's `bin` under `$HOME`, and `path_var`.
    pub fn from_process(path_var: Option<OsString>) -> Self {
        let beside = std::env::current_exe()
            .ok()
            .map(|exe| std::fs::canonicalize(&exe).unwrap_or(exe))
            .and_then(|exe| exe.parent().map(Path::to_path_buf));
        Search {
            beside,
            state_bin: admin_markers::roots::state_dir_from_env().map(|state| state.join("bin")),
            path_var,
        }
    }

    /// The folders, in search order. Only absolute folders: a relative one (a `PATH` entry, a relative `HOME`, an
    /// unresolved binary path) would be read against the current folder.
    pub fn dirs(&self) -> Vec<(Place, PathBuf)> {
        let mut out = Vec::new();
        if let Some(dir) = self.beside.as_ref().filter(|d| d.is_absolute()) {
            out.push((Place::Beside, dir.clone()));
        }
        if let Some(dir) = self.state_bin.as_ref().filter(|d| d.is_absolute()) {
            out.push((Place::StateBin, dir.clone()));
        }
        if let Some(path) = &self.path_var {
            out.extend(
                std::env::split_paths(path)
                    .filter(|dir| dir.is_absolute())
                    .map(|dir| (Place::Path, dir)),
            );
        }
        out
    }

    /// The first `vulpine-<word>` on the search, by the order of [`Search::dirs`].
    pub fn find(&self, word: &str) -> Option<Found> {
        let name = format!("vulpine-{word}");
        self.dirs().into_iter().find_map(|(place, dir)| {
            let program = dir.join(&name);
            is_executable(&program).then(|| Found {
                word: word.to_string(),
                program,
                place,
            })
        })
    }

    /// Every `vulpine-<word>` program on the search, the first of each name, sorted by word.
    pub fn programs(&self) -> Vec<Found> {
        self.scan().0
    }

    /// The programs, and every executable `vulpine-` name that is not a word (help lists those as ignored).
    pub fn scan(&self) -> (Vec<Found>, Vec<PathBuf>) {
        let mut seen: BTreeMap<String, Found> = BTreeMap::new();
        let mut odd = Vec::new();
        for (place, dir) in self.dirs() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            let mut names: Vec<OsString> =
                entries.filter_map(|e| Some(e.ok()?.file_name())).collect();
            names.sort();
            for name in names {
                let program = dir.join(&name);
                match classify(&name) {
                    Name::Word(word) if !seen.contains_key(&word) && is_executable(&program) => {
                        seen.insert(
                            word.clone(),
                            Found {
                                word,
                                program,
                                place,
                            },
                        );
                    }
                    Name::Odd if is_executable(&program) => odd.push(program),
                    _ => {}
                }
            }
        }
        (seen.into_values().collect(), odd)
    }
}

/// A word `vulpine` may dispatch: lowercase letters, digits and hyphens, starting with a letter or a digit (never a
/// path, never a flag), at most [`MAX_WORD`] long.
pub fn is_word(word: &str) -> bool {
    let mut chars = word.chars();
    word.len() <= MAX_WORD
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

pub fn is_builtin(word: &str) -> bool {
    BUILTINS.iter().any(|(w, _)| *w == word)
}

pub fn is_first_party(word: &str) -> bool {
    FIRST_PARTY.iter().any(|(w, _)| *w == word)
}

/// A file this process may execute (access(2) with X_OK: a file another user keeps to itself is passed over).
fn is_executable(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file())
        && rustix::fs::access(path, rustix::fs::Access::EXEC_OK).is_ok()
}

/// What `vulpine <word>` runs.
pub fn resolve(word: &str, search: &Search) -> Resolved {
    if is_builtin(word) {
        return Resolved::Builtin;
    }
    if RESERVED.contains(&word) {
        return Resolved::Reserved;
    }
    if word.ends_with("-app") {
        return Resolved::Application;
    }
    if is_word(word) {
        if let Some(found) = search.find(word) {
            return Resolved::Run(found);
        }
        if is_first_party(word) {
            return Resolved::NotInstalled;
        }
    }
    let found = search.programs();
    let candidates = BUILTINS
        .iter()
        .map(|(w, _)| *w)
        .chain(FIRST_PARTY.iter().map(|(w, _)| *w))
        .chain(
            found
                .iter()
                .filter(|f| listed(&f.word))
                .map(|f| f.word.as_str()),
        );
    Resolved::Unknown(suggest(word, candidates))
}

/// Whether `vulpine help` lists a found program as an extension: one word, not a helper's, not a built-in's.
fn listed(word: &str) -> bool {
    !word.contains('-')
        && !HELPERS.contains(&word)
        && !is_builtin(word)
        && !RESERVED.contains(&word)
}

/// The near words: a prefix of one, or within two edits (one for a word of three letters or fewer), nearest first,
/// at most three.
pub fn suggest<'a>(word: &str, candidates: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    if word.len() > MAX_WORD {
        return Vec::new();
    }
    let budget = if word.chars().count() <= 3 { 1 } else { 2 };
    let mut near: Vec<(usize, String)> = candidates
        .into_iter()
        .filter(|c| *c != word)
        .filter_map(|c| {
            let d = distance(word, c);
            let prefix = word.len() >= 2 && c.starts_with(word);
            (d <= budget || prefix).then(|| (d, c.to_string()))
        })
        .collect();
    near.sort();
    near.dedup_by(|a, b| a.1 == b.1);
    near.into_iter().take(3).map(|(_, w)| w).collect()
}

/// Levenshtein distance with transpositions (optimal string alignment), by characters.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = best;
        }
    }
    d[a.len()][b.len()]
}

/// The search in words, for a refusal.
fn where_looked(search: &Search) -> String {
    let state = search.state_bin.as_ref().map_or_else(
        || "the state root's bin".to_string(),
        |d| d.display().to_string(),
    );
    format!("beside vulpine, in {state} and on PATH")
}

/// The refusal for a word that runs nothing, and its exit code (64 usage; 127 a first-party command not installed);
/// `None` for a built-in or a program to run.
pub fn refusal(word: &str, resolved: &Resolved, search: &Search) -> Option<(String, u8)> {
    Some(match resolved {
        Resolved::Reserved => (
            format!("vulpine: '{word}' is reserved for a later version and does nothing yet\nvulpine help lists the commands."),
            64,
        ),
        Resolved::NotInstalled => (
            format!(
                "vulpine: '{word}' is a first-party command, but vulpine-{word} is not installed here (looked {})\nvulpine help lists the commands.",
                where_looked(search)
            ),
            127,
        ),
        Resolved::Unknown(near) => {
            let mut text = if is_word(word) {
                format!(
                    "vulpine: '{word}' is not a built-in, and no vulpine-{word} was found {}",
                    where_looked(search)
                )
            } else {
                format!("vulpine: '{word}' is not a command word (lowercase letters, digits and hyphens)")
            };
            if !near.is_empty() {
                text.push_str(&format!("\nDid you mean: {}?", near.join(", ")));
            }
            text.push_str("\nvulpine help lists the commands.");
            (text, 64)
        }
        Resolved::Application => (
            format!("vulpine: '{word}' names an application, and an application is not a command: open it\nfrom the Finder (`vulpine open <app>` is reserved and does nothing yet)."),
            64,
        ),
        Resolved::Builtin | Resolved::Run(_) => return None,
    })
}

/// The words for an extension that did not start, and the exit code: 127 when it (or the interpreter its `#!` line
/// names) is not there, 126 otherwise.
pub fn exec_failure(program: &Path, error: &std::io::Error) -> (String, u8) {
    let shown = program.display();
    match error.raw_os_error() {
        Some(code) if code == rustix::io::Errno::NOENT.raw_os_error() => (
            format!("vulpine: {shown} did not start: it, or the interpreter its #! line names, is not there ({error})"),
            127,
        ),
        Some(code) if code == rustix::io::Errno::NOEXEC.raw_os_error() => (
            format!("vulpine: {shown} did not start: not a program this machine runs (no #! line?) ({error})"),
            126,
        ),
        _ => (format!("vulpine: {shown} did not start ({error})"), 126),
    }
}

/// The built-ins that come with a Vulpine Gateway install (the gateway seam): the public build keeps
/// their words (they exit 69 there) and `vulpine help` marks them as stubs.
pub const GATEWAY_BUILTINS: &[&str] = &["setup", "cutoff"];

/// The `voice` line of the public build's `vulpine help` (its `serve` comes with a Gateway install).
const VOICE_PUBLIC: &str = "frozen voice identities: validate, cache-key, upgrade-persona (serve comes with a Vulpine Gateway install)";

/// A gateway built-in's line there.
const STUB_LINE: &str = "comes with a Vulpine Gateway install; exits 69 here";

/// `vulpine help`: the built-ins, then the extensions found (first-party, third-party), what is not installed, and
/// what was ignored.
pub fn help_text(search: &Search) -> String {
    help_text_for(search, crate::gateway_verbs::PRESENT)
}

/// [`help_text`] for a build with (`gateway`) or without the gateway verbs. Without them (the public build) the gateway
/// built-ins are marked as stubs and there is no "first-party, not installed here" line.
/// The words mean the same in both builds: a built-in or reserved word never runs a program, and a first-party word runs
/// the `vulpine-<word>` the search finds (one found only on `PATH` is listed as "first-party (PATH)"), else exits 127.
pub fn help_text_for(search: &Search, gateway: bool) -> String {
    let (found, odd) = search.scan();
    let mut out = String::from(
        "vulpine <word> [args...]: a built-in, else the program vulpine-<word> found beside vulpine, then in the state\nroot's bin, then on PATH. An extension gets the rest of the words and the environment unchanged,\nand its exit code is vulpine's.\n\nBuilt-ins:\n",
    );
    for (word, line) in BUILTINS.iter().chain([&AUDIO_FILES]) {
        let (kind, line) = if !gateway && GATEWAY_BUILTINS.contains(word) {
            ("stub", STUB_LINE)
        } else if !gateway && *word == "voice" {
            ("built-in", VOICE_PUBLIC)
        } else {
            ("built-in", *line)
        };
        out.push_str(&format!("  {word:<10} {kind:<18} {line}\n"));
    }
    out.push_str("\nvulpine --help prints every verb's usage and the environment variables this command reads.\n");
    let mut first = String::new();
    let mut third = String::new();
    let mut ignored = String::new();
    for f in &found {
        let row = |kind: &str, line: &str| {
            format!(
                "  {:<10} {kind:<18} {:<15} {}{}\n",
                f.word,
                f.place.label(),
                f.program.display(),
                if line.is_empty() {
                    String::new()
                } else {
                    format!("  {line}")
                }
            )
        };
        if let Some((_, line)) = FIRST_PARTY.iter().find(|(w, _)| *w == f.word) {
            let kind = if f.place == Place::Path {
                "first-party (PATH)"
            } else {
                "first-party"
            };
            first.push_str(&row(kind, line));
        } else if is_builtin(&f.word) || RESERVED.contains(&f.word.as_str()) {
            ignored.push_str(&format!(
                "  {} (a built-in's word: vulpine {} never runs it)\n",
                f.program.display(),
                f.word
            ));
        } else if listed(&f.word) {
            third.push_str(&row("third-party", ""));
        }
    }
    out.push_str("\nExtensions:\n");
    if first.is_empty() && third.is_empty() {
        out.push_str("  (none found)\n");
    }
    out.push_str(&first);
    out.push_str(&third);
    let missing: Vec<&str> = FIRST_PARTY
        .iter()
        .map(|(w, _)| *w)
        .filter(|w| !found.iter().any(|f| f.word == *w))
        .collect();
    if gateway && !missing.is_empty() {
        out.push_str(&format!(
            "\nFirst-party, not installed here: {}\n",
            missing.join(", ")
        ));
    }
    for program in &odd {
        ignored.push_str(&format!(
            "  {} (not a command word: lowercase letters, digits and hyphens, UTF-8, at most {MAX_WORD})\n",
            program.display()
        ));
    }
    if !ignored.is_empty() {
        out.push_str("\nIgnored:\n");
        out.push_str(&ignored);
    }
    out
}

#[cfg(test)]
#[path = "dispatch_tests.rs"]
mod tests;
