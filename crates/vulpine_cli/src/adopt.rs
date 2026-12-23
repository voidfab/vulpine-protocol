//! `vulpine tool adopt` and `vulpine tool check --helper`: a program registered as a tool.
//!
//! `adopt <program>` registers a program the operator names, found on PATH or given by path, pinned by its absolute
//! path and sha256. It asks the program for its own manifests (`<program> --vulpine-manifest`, the
//! `vulpine.helper-manifest.v1` stream of `crates/helper_manifest`, or one bare TOML manifest). A program that answers
//! none gets a `cli` manifest stub, registered listed-only (`invocable: false`) until the operator describes it and
//! adopts again with `--manifest <file>`. Every manifest is linted before anything is written; a `cli` manifest's
//! `handler.exec` and `handler.digest` are set to the pinned program, and its folder then runs `vulpine tool check`
//! (lint, goldens, generated negatives). A `pi_extension` or `native` manifest is linted only: its code is pi's.
//!
//! The manifests land in `adopted/<name>/` beside the index, and each record says `origin = "adopted"`, `signer =
//! "none"`, `path` the program and `sha256` its bytes. The index reader already hashes `path` on every read, so a
//! rebuilt binary (another sha256) reads `unavailable` (`sha256_mismatch`) at every door until it is adopted again.
//! Adoption never edits the tools policy: an adopted tool still needs `vulpine tool enable <name>` where a
//! `tools.toml` limits origins.
//!
//! `check --helper <program>` asks a helper for its manifests and compares each file byte for byte with the
//! catalog's copy (`<tool>/` under the tools folder), so an installed helper that is older than the catalog is caught.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde_json::{json, Value};
use toml_edit::DocumentMut;
use vulpine_helper_manifest::{parse as parse_stream, Answer, FLAG, MANIFEST_FILE, STREAM};

use crate::check::{check, CheckOptions};
use crate::manifest::{guide_name, guide_name_is_local, is_tool_name, lint_text, GuideText};
use crate::runner::{file_digest, find_repo_root, run_bounded};
use crate::tool_index::{
    default_index_path, doors_of, now_rfc3339, read_index, requires_of, validate, write_index,
    IndexError, Provenance, ToolIndex, INDEX_SCHEMA, INSTALLED_BY,
};
use crate::tool_verbs::{Env, Outcome, PATH_PREFIX};

pub const ADOPT_SCHEMA: &str = "vulpine.tool-adopt.v1";
pub const HELPER_CHECK_SCHEMA: &str = "vulpine.tool-check-helper.v1";
/// The folder beside the index that holds adopted manifests, one `<name>/` each.
pub const ADOPTED_DIR: &str = "adopted";
/// How long a program may take to print its manifests, and how much it may print.
const ASK_TIMEOUT: Duration = Duration::from_secs(5);
const ASK_MAX: usize = 1024 * 1024;

pub const USAGE: &str = "usage: vulpine tool adopt <program|path> [--index <path>] [--manifest <tool.toml>] [--name <tool>]
                          [--replace] [--installed-by admin|cli|agent|installer] [--json]
      register a program pinned by absolute path and sha256. It is asked for its manifests
      (--vulpine-manifest); with none it gets a cli stub, listed and not invocable until adopted again with
      --manifest. A bare word is looked up on PATH as itself, then as vulpine-<word>. A rebuilt program reads
      unavailable until it is adopted again. --replace takes over a name another program or origin registered.
       vulpine tool check --helper <program|path> [--tools <dir>] [--json]
      ask a helper for its manifests and compare each file with the catalog's copy (default: the
      catalog/pi/tools folder of a gateway source tree around the current folder). Exit codes: 0 ok, 1 findings or refused, 2 I/O, 64 usage.";

/// How one adopted tool's manifest was obtained.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The program printed it on `--vulpine-manifest`.
    Program,
    /// `--manifest <file>`.
    ManifestFlag,
    /// The program printed none: a stub.
    Stub,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Program => "vulpine_manifest",
            Self::ManifestFlag => "manifest_flag",
            Self::Stub => "stub",
        }
    }
}

/// One manifest to register: its name, its text and its guide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub name: String,
    pub text: String,
    pub guide: Option<(String, String)>,
}

/// What a program answered on `--vulpine-manifest`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    Manifests(Vec<Candidate>),
    /// It answered nothing usable (a non-zero exit, a timeout, no output): why.
    Nothing(String),
}

/// A refusal (exit 1) or an I/O failure (exit 2), with its reason word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: u8,
    pub reason: &'static str,
    pub message: String,
}

fn refuse(reason: &'static str, message: impl Into<String>) -> Refusal {
    Refusal {
        code: 1,
        reason,
        message: message.into(),
    }
}

fn io(reason: &'static str, message: impl Into<String>) -> Refusal {
    Refusal {
        code: 2,
        reason,
        message: message.into(),
    }
}

fn is_executable_file(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// The program `word` names: a path when it has a `/` (relative to `cwd`), else the first executable called `word`,
/// then `vulpine-<word>`, in PATH's absolute entries. Answered canonical, so the pin is the real file.
pub fn resolve_program(
    word: &str,
    path_var: Option<&OsString>,
    cwd: &Path,
) -> Result<PathBuf, Refusal> {
    let found = if word.contains('/') {
        Some(cwd.join(word))
    } else {
        let names = [word.to_string(), format!("{PATH_PREFIX}{word}")];
        let dirs: Vec<PathBuf> = path_var
            .map(std::env::split_paths)
            .into_iter()
            .flatten()
            .filter(|d| d.is_absolute())
            .collect();
        names.iter().find_map(|name| {
            dirs.iter()
                .map(|d| d.join(name))
                .find(|p| is_executable_file(p))
        })
    };
    let path = found.ok_or_else(|| refuse("not_found", format!("no program {word} on PATH")))?;
    let real = fs::canonicalize(&path)
        .map_err(|e| refuse("not_found", format!("{}: {e}", path.display())))?;
    if !is_executable_file(&real) {
        return Err(refuse(
            "not_executable",
            format!("{} is not an executable file", real.display()),
        ));
    }
    Ok(real)
}

/// The text of a manifest's top-level `name`.
fn manifest_name(text: &str) -> Option<String> {
    let table: toml::Table = toml::from_str(text).ok()?;
    table.get("name")?.as_str().map(str::to_string)
}

fn candidates_of(answer: Answer) -> Result<Vec<Candidate>, Refusal> {
    let segments = match answer {
        Answer::Plain(text) => {
            let name = manifest_name(&text).ok_or_else(|| {
                refuse(
                    "manifest_invalid",
                    "its manifest is not TOML with a top-level name",
                )
            })?;
            if !is_tool_name(&name) {
                return Err(refuse(
                    "manifest_invalid",
                    format!("invalid tool name {name:?}"),
                ));
            }
            return Ok(vec![Candidate {
                name,
                text,
                guide: None,
            }]);
        }
        Answer::Stream(segments) => segments,
    };
    let mut out: Vec<Candidate> = Vec::new();
    for s in segments {
        if !is_tool_name(&s.tool) {
            return Err(refuse(
                "stream_invalid",
                format!("invalid tool name {:?}", s.tool),
            ));
        }
        if s.file == MANIFEST_FILE {
            out.push(Candidate {
                name: s.tool,
                text: s.text,
                guide: None,
            });
            continue;
        }
        if !guide_name_is_local(&s.file) {
            return Err(refuse(
                "stream_invalid",
                format!("{} {}: guide path is not local", s.tool, s.file),
            ));
        }
        // The stream's reader already put each tool's tool.toml first.
        let Some(c) = out.iter_mut().find(|c| c.name == s.tool) else {
            return Err(refuse(
                "stream_invalid",
                format!("{} has no tool.toml", s.tool),
            ));
        };
        if guide_name(&c.text).as_deref() != Some(s.file.as_str()) || c.guide.is_some() {
            return Err(refuse(
                "stream_invalid",
                format!(
                    "{} {}: a file its manifest does not name as its guide",
                    s.tool, s.file
                ),
            ));
        }
        c.guide = Some((s.file, s.text));
    }
    Ok(out)
}

/// Ask `exe` for its manifests: `<exe> --vulpine-manifest`, no environment, no stdin, cwd `/`, 5 s, 1 MiB. A
/// malformed stream is refused; silence or a failure is `Nothing`, which `adopt` answers with a stub.
pub fn ask(exe: &Path) -> Result<Asked, Refusal> {
    let mut cmd = Command::new(exe);
    cmd.arg(FLAG).env_clear().current_dir("/");
    let ran = run_bounded(&mut cmd, b"", ASK_TIMEOUT, ASK_MAX).map_err(|e| {
        io(
            "not_runnable",
            format!("{} could not be run: {e}", exe.display()),
        )
    })?;
    let why = if ran.timed_out {
        Some("it did not answer within 5 s".to_string())
    } else if ran.overflow {
        Some("it printed more than 1 MiB".to_string())
    } else if !ran.status.is_some_and(|s| s.success()) {
        Some(format!("it exited {:?}", ran.status.and_then(|s| s.code())))
    } else if ran.stdout.iter().all(u8::is_ascii_whitespace) {
        Some("it printed nothing".to_string())
    } else {
        None
    };
    if let Some(why) = why {
        return Ok(Asked::Nothing(why));
    }
    let text = String::from_utf8(ran.stdout).map_err(|error| {
        refuse(
            "stream_invalid",
            format!("its answer is not UTF-8 ({error})"),
        )
    })?;
    let answer = parse_stream(&text)
        .map_err(|e| refuse("stream_invalid", format!("its answer is not {STREAM}: {e}")))?;
    candidates_of(answer).map(Asked::Manifests)
}

/// The name a stub gets from the program's file name: `vulpine-fix-plain` is `fix_plain`.
pub fn stub_name(exe: &Path) -> String {
    let file = exe.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let rest = file.strip_prefix(PATH_PREFIX).unwrap_or(file);
    rest.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect()
}

const STUB: &str = "# Written by `vulpine tool adopt`: the program printed no tool.v1 manifest on
# --vulpine-manifest. It is listed and not invocable until it is described: fill in purpose, the actions and their
# arguments, then run `vulpine tool adopt <the program> --manifest <this file>`.
schema = \"vulpine.tool.v1\"
name = \"stub\"
version = \"0.1.0\"
purpose = \"An adopted program that is not described yet\"
latency_budget_ms = 5000

[handler]
kind = \"cli\"
exec = \"\"
timeout_ms = 5000
env = []
digest = \"\"

[actions.act]
summary = \"not described yet\"
approval = \"always_ask\"
ops = [\"run\"]
";

/// A cli manifest stub for a program that printed none, pinned to it.
pub fn stub(name: &str, exe: &Path, sha256: &str) -> Candidate {
    let mut doc: DocumentMut = STUB.parse().unwrap_or_default();
    doc["name"] = toml_edit::value(name);
    pin_cli(&mut doc, exe, sha256);
    Candidate {
        name: name.to_string(),
        text: doc.to_string(),
        guide: None,
    }
}

fn pin_cli(doc: &mut DocumentMut, exe: &Path, sha256: &str) {
    doc["handler"]["exec"] = toml_edit::value(exe.display().to_string());
    doc["handler"]["digest"] = toml_edit::value(sha256);
}

/// A `cli` manifest runs the pinned program: its exec and digest are set to it. Any other kind keeps its bytes.
fn pinned_text(c: &Candidate, exe: &Path, sha256: &str) -> Result<(String, bool), Refusal> {
    let mut doc: DocumentMut = c.text.parse().map_err(|e| {
        refuse(
            "manifest_invalid",
            format!("{}: the manifest is not TOML: {e}", c.name),
        )
    })?;
    let is_cli = doc
        .get("handler")
        .and_then(|h| h.get("kind"))
        .and_then(|k| k.as_str())
        == Some("cli");
    if !is_cli {
        return Ok((c.text.clone(), false));
    }
    pin_cli(&mut doc, exe, sha256);
    Ok((doc.to_string(), true))
}

/// What `adopt` is told.
#[derive(Clone, Debug)]
pub struct AdoptOptions {
    pub index: PathBuf,
    /// `--manifest`: use this manifest instead of asking the program.
    pub manifest: Option<PathBuf>,
    /// `--name`: the stub's name when the program prints none.
    pub name: Option<String>,
    pub replace: bool,
    pub installed_by: String,
    /// RFC 3339 UTC.
    pub now: String,
}

/// One registered tool, as `adopt` reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adopted {
    pub name: String,
    pub kind: String,
    pub version: String,
    pub manifest: PathBuf,
    pub invocable: bool,
    pub replaced: bool,
}

/// What `adopt` did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdoptReport {
    pub program: PathBuf,
    pub sha256: String,
    pub source: Source,
    /// Why the program's own answer was not used (a stub's reason).
    pub stub_reason: Option<String>,
    pub tools: Vec<Adopted>,
}

fn read_manifest_flag(path: &Path) -> Result<Candidate, Refusal> {
    let text = crate::safe_io::read_regular_string_bounded(path, 1024 * 1024, true)
        .map_err(|e| io("manifest_unreadable", format!("{}: {e}", path.display())))?;
    let name = manifest_name(&text).ok_or_else(|| {
        refuse(
            "manifest_invalid",
            "the manifest is not TOML with a top-level name",
        )
    })?;
    let guide = match guide_name(&text) {
        Some(file) if guide_name_is_local(&file) => {
            let dir = path.parent().unwrap_or(Path::new("."));
            crate::safe_io::read_regular_string_bounded(&dir.join(&file), 1024 * 1024, true)
                .ok()
                .map(|g| (file, g))
        }
        _ => None,
    };
    Ok(Candidate { name, text, guide })
}

fn open_index(path: &Path) -> Result<Option<ToolIndex>, Refusal> {
    if !path.exists() {
        return Ok(None);
    }
    match read_index(path) {
        Ok(view) => Ok(Some(view.index)),
        Err(e @ IndexError::Unreadable(_)) => Err(io("index_unreadable", e.to_string())),
        Err(e @ IndexError::Invalid(_)) => Err(refuse("index_invalid", e.to_string())),
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    real(a) == real(b)
}

/// Write each linted candidate under `stage/<name>/` and, for a cli one, run the kit on it.
fn stage_and_check(
    stage: &Path,
    linted: &[(Candidate, bool)],
    stubbed: bool,
) -> Result<(), Refusal> {
    for (c, is_cli) in linted {
        let dir = stage.join(&c.name);
        let write = |file: &str, text: &str| {
            use std::io::Write as _;
            crate::safe_io::open_write_nofollow(&dir.join(file), false, true, 0o644)
                .and_then(|mut f| f.write_all(text.as_bytes()))
                .map_err(|e| io("write_failed", format!("{}: {e}", dir.display())))
        };
        fs::create_dir_all(&dir)
            .map_err(|e| io("write_failed", format!("{}: {e}", dir.display())))?;
        write(MANIFEST_FILE, &c.text)?;
        if let Some((file, text)) = &c.guide {
            write(file, text)?;
        }
        if *is_cli && !stubbed {
            let report =
                check(&dir, &CheckOptions::default()).map_err(|e| io("check_failed", e.0))?;
            if !report.ok() {
                return Err(refuse(
                    "check_failed",
                    format!(
                        "vulpine tool check refused {}:\n{}",
                        c.name,
                        report.to_text()
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// Register `exe` (already resolved) in the index at `opts.index`.
pub fn adopt(exe: &Path, opts: &AdoptOptions) -> Result<AdoptReport, Refusal> {
    if !INSTALLED_BY.contains(&opts.installed_by.as_str()) {
        return Err(refuse(
            "usage",
            format!("--installed-by is one of {INSTALLED_BY:?}"),
        ));
    }
    let sha256 =
        file_digest(exe).map_err(|e| io("not_readable", format!("{}: {e}", exe.display())))?;
    let (source, stub_reason, candidates) = if let Some(path) = &opts.manifest {
        (Source::ManifestFlag, None, vec![read_manifest_flag(path)?])
    } else {
        match ask(exe)? {
            Asked::Manifests(found) if !found.is_empty() => (Source::Program, None, found),
            Asked::Manifests(_) => {
                let name = opts.name.clone().unwrap_or_else(|| stub_name(exe));
                let why = "it printed an empty stream".to_string();
                (Source::Stub, Some(why), vec![stub(&name, exe, &sha256)])
            }
            Asked::Nothing(why) => {
                let name = opts.name.clone().unwrap_or_else(|| stub_name(exe));
                (Source::Stub, Some(why), vec![stub(&name, exe, &sha256)])
            }
        }
    };
    let stubbed = source == Source::Stub;
    // Lint every manifest before anything is written.
    let mut linted: Vec<(Candidate, bool)> = Vec::new();
    let mut names = BTreeSet::new();
    for c in candidates {
        if !is_tool_name(&c.name) {
            return Err(refuse(
                "name_invalid",
                format!(
                    "{:?} is not a tool name (--name <tool> names a stub)",
                    c.name
                ),
            ));
        }
        if !names.insert(c.name.clone()) {
            return Err(refuse(
                "stream_invalid",
                format!("{} is named twice", c.name),
            ));
        }
        let (text, is_cli) = pinned_text(&c, exe, &sha256)?;
        let guide = match (&c.guide, guide_name(&text)) {
            (Some((_, g)), _) => GuideText::Text(g.clone()),
            (None, Some(_)) => GuideText::Missing,
            (None, None) => GuideText::NotNamed,
        };
        let verdict = lint_text(&text, Some(&c.name), &guide);
        if verdict.manifest.is_none() {
            let rules: Vec<&str> = verdict.errors().map(|l| l.rule).collect();
            return Err(refuse(
                "manifest_invalid",
                format!("{}'s manifest fails its lint: {}", c.name, rules.join(", ")),
            ));
        }
        linted.push((Candidate { text, ..c }, is_cli));
    }
    let previous = open_index(&opts.index)?;
    let existing: Vec<&Provenance> = previous.iter().flat_map(|i| i.tools.iter()).collect();
    let mut replaced = BTreeSet::new();
    for (c, _) in &linted {
        let Some(old) = existing.iter().find(|t| t.name == c.name) else {
            continue;
        };
        let base = opts.index.parent().unwrap_or(Path::new("."));
        let old_path = if Path::new(&old.path).is_absolute() {
            PathBuf::from(&old.path)
        } else {
            base.join(&old.path)
        };
        let ours = old.origin == "adopted" && same_file(&old_path, exe);
        if !ours && !opts.replace {
            return Err(refuse(
                "already_registered",
                format!(
                    "{} is registered from {} (origin {}); --replace takes it over",
                    c.name, old.path, old.origin
                ),
            ));
        }
        replaced.insert(c.name.clone());
    }
    static STAGE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let index_dir = opts.index.parent().unwrap_or(Path::new(".")).to_path_buf();
    let adopted_dir = index_dir.join(ADOPTED_DIR);
    let seq = STAGE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let stage = adopted_dir.join(format!(".staging-{}-{seq}", std::process::id()));
    // REASON: a stage left by a crashed run of this pid is ours to clear; absence is the usual case.
    let _cleared = fs::remove_dir_all(&stage);
    let staged = stage_and_check(&stage, &linted, stubbed);
    if let Err(refusal) = staged {
        // REASON: the stage is this run's scratch; a failure to clear it leaves only an inert folder.
        let _cleared = fs::remove_dir_all(&stage);
        return Err(refusal);
    }
    // The index is written last. A move that fails part way leaves the moved folders new under the old index, whose
    // digests then refuse those tools until the same adopt is run again.
    let mut records = Vec::new();
    let mut tools = Vec::new();
    for (c, _) in &linted {
        let target = adopted_dir.join(&c.name);
        // REASON: the previous adoption's folder is replaced whole; absence is the usual case.
        let _cleared = fs::remove_dir_all(&target);
        fs::rename(stage.join(&c.name), &target)
            .map_err(|e| io("write_failed", format!("{}: {e}", target.display())))?;
        let manifest_path = fs::canonicalize(target.join(MANIFEST_FILE))
            .map_err(|e| io("write_failed", e.to_string()))?;
        let manifest_sha256 =
            file_digest(&manifest_path).map_err(|e| io("write_failed", e.to_string()))?;
        let guide = c.guide.as_ref().map(|(_, g)| GuideText::Text(g.clone()));
        let verdict = lint_text(
            &c.text,
            Some(&c.name),
            &guide.unwrap_or(GuideText::NotNamed),
        );
        let Some(manifest) = verdict.manifest else {
            return Err(refuse(
                "manifest_invalid",
                format!("{} no longer lints", c.name),
            ));
        };
        let invocable = !stubbed;
        records.push(Provenance {
            name: c.name.clone(),
            version: manifest.version.clone(),
            summary: manifest.purpose.clone(),
            kind: manifest.handler.kind.clone(),
            manifest: manifest_path.display().to_string(),
            manifest_sha256,
            origin: "adopted".into(),
            signer: "none".into(),
            path: exe.display().to_string(),
            sha256: sha256.clone(),
            installed_at: opts.now.clone(),
            installed_by: opts.installed_by.clone(),
            requires: requires_of(&manifest),
            doors: doors_of(&manifest),
            invocable,
            last_used: None,
            calls_30d: None,
            loadouts: Vec::new(),
        });
        tools.push(Adopted {
            name: c.name.clone(),
            kind: manifest.handler.kind.clone(),
            version: manifest.version.clone(),
            manifest: manifest_path,
            invocable,
            replaced: replaced.contains(&c.name),
        });
    }
    // REASON: every staged folder was renamed out; an empty stage left behind is harmless.
    let _cleared = fs::remove_dir_all(&stage);
    let mut index = previous.unwrap_or_else(|| ToolIndex {
        schema: INDEX_SCHEMA.into(),
        written_at: String::new(),
        written_by: String::new(),
        tools: Vec::new(),
    });
    index.tools.retain(|t| !names.contains(&t.name));
    index.tools.extend(records);
    index.tools.sort_by(|a, b| a.name.cmp(&b.name));
    index.written_at = opts.now.clone();
    index.written_by = "vulpine tool adopt".into();
    validate(&index).map_err(|e| refuse("index_invalid", e.to_string()))?;
    write_index(&opts.index, &index).map_err(|e| io("write_failed", e.to_string()))?;
    Ok(AdoptReport {
        program: exe.to_path_buf(),
        sha256,
        source,
        stub_reason,
        tools,
    })
}

impl AdoptReport {
    pub fn to_json(&self, index: &Path) -> Value {
        let tools: Vec<Value> = self
            .tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name, "kind": t.kind, "version": t.version,
                    "manifest": t.manifest.display().to_string(),
                    "invocable": t.invocable, "replaced": t.replaced,
                })
            })
            .collect();
        json!({
            "schema": ADOPT_SCHEMA,
            "ok": true,
            "index": index.display().to_string(),
            "program": self.program.display().to_string(),
            "sha256": self.sha256,
            "source": self.source.as_str(),
            "stub_reason": self.stub_reason,
            "tools": tools,
        })
    }

    fn to_text(&self) -> String {
        let mut out = format!(
            "adopted {} ({}), {} tool(s) pinned from {}\n",
            self.program.display(),
            self.sha256,
            self.tools.len(),
            self.source.as_str()
        );
        for t in &self.tools {
            let call = if t.invocable {
                "invocable"
            } else {
                "listed, not invocable"
            };
            out.push_str(&format!(
                "  {} {} [{}; {call}]\n",
                t.name, t.version, t.kind
            ));
        }
        if let Some(why) = &self.stub_reason {
            out.push_str(&format!(
                "  no manifest ({why}): fill in the stub, then adopt again with --manifest\n"
            ));
        }
        out
    }
}

/// One tool's verdict in `check --helper`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelperTool {
    pub name: String,
    /// `match`, `differs` or `no_catalog_copy`.
    pub manifest: &'static str,
    /// `match`, `differs`, `missing` (the catalog has it, the helper did not print it), `no_catalog_copy`, or `none`.
    pub guide: &'static str,
    pub lint_errors: Vec<String>,
}

impl HelperTool {
    fn ok(&self) -> bool {
        self.manifest == "match"
            && matches!(self.guide, "match" | "none")
            && self.lint_errors.is_empty()
    }
}

fn compare(catalog: &Path, printed: &str) -> &'static str {
    match crate::safe_io::read_regular_string_bounded(catalog, 1024 * 1024, false) {
        Ok(text) if text == printed => "match",
        Ok(_) => "differs",
        Err(_) => "no_catalog_copy",
    }
}

/// Compare each file a helper prints with the catalog's copy under `tools_dir`.
pub fn check_helper(exe: &Path, tools_dir: &Path) -> Result<Vec<HelperTool>, Refusal> {
    let found = match ask(exe)? {
        Asked::Manifests(found) => found,
        Asked::Nothing(why) => {
            return Err(refuse(
                "no_manifest",
                format!("{} printed no manifest: {why}", exe.display()),
            ))
        }
    };
    let mut out = Vec::new();
    for c in found {
        if !is_tool_name(&c.name) {
            return Err(refuse(
                "manifest_invalid",
                format!("invalid tool name {:?}", c.name),
            ));
        }
        let dir = tools_dir.join(&c.name);
        let named = guide_name(&c.text);
        let guide = match (&named, &c.guide) {
            (None, _) => "none",
            (Some(_), None) => "missing",
            (Some(file), Some((_, text))) if guide_name_is_local(file) => {
                compare(&dir.join(file), text)
            }
            (Some(_), Some(_)) => "differs",
        };
        let guide_text = match &c.guide {
            Some((_, g)) => GuideText::Text(g.clone()),
            None if named.is_some() => GuideText::Missing,
            None => GuideText::NotNamed,
        };
        let verdict = lint_text(&c.text, Some(&c.name), &guide_text);
        out.push(HelperTool {
            manifest: compare(&dir.join(MANIFEST_FILE), &c.text),
            guide,
            lint_errors: verdict.errors().map(|l| l.rule.to_string()).collect(),
            name: c.name,
        });
    }
    Ok(out)
}

fn refusal_outcome(schema: &str, r: &Refusal, as_json: bool) -> Outcome {
    if as_json {
        let value =
            json!({"schema": schema, "ok": false, "reason": r.reason, "message": r.message});
        Outcome {
            code: r.code,
            stdout: format!("{value}\n"),
            stderr: String::new(),
        }
    } else {
        Outcome {
            code: r.code,
            stdout: String::new(),
            stderr: format!("vulpine tool: {} ({})\n", r.message, r.reason),
        }
    }
}

fn usage(message: &str) -> Outcome {
    Outcome {
        code: 64,
        stdout: String::new(),
        stderr: format!("{message}\n{USAGE}\n"),
    }
}

#[derive(Default)]
struct Flags {
    positional: Vec<String>,
    index: Option<PathBuf>,
    manifest: Option<PathBuf>,
    name: Option<String>,
    installed_by: Option<String>,
    helper: Option<String>,
    tools: Option<PathBuf>,
    replace: bool,
    json: bool,
}

fn parse_flags(rest: &[String]) -> Result<Flags, String> {
    let mut f = Flags::default();
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        let mut value = |flag: &str| -> Result<String, String> {
            it.next().cloned().ok_or(format!("{flag} needs a value"))
        };
        match arg.as_str() {
            "--json" => f.json = true,
            "--replace" => f.replace = true,
            "--index" => f.index = Some(value("--index")?.into()),
            "--manifest" => f.manifest = Some(value("--manifest")?.into()),
            "--name" => f.name = Some(value("--name")?),
            "--installed-by" => f.installed_by = Some(value("--installed-by")?),
            "--helper" => f.helper = Some(value("--helper")?),
            "--tools" => f.tools = Some(value("--tools")?.into()),
            // Everything after it is a name, never a flag.
            "--" => f.positional.extend(it.by_ref().cloned()),
            flag if flag.starts_with('-') => return Err(format!("unknown flag {flag}")),
            word => f.positional.push(word.to_string()),
        }
    }
    Ok(f)
}

fn cwd() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"))
}

/// `vulpine tool adopt …` (`rest` starts after the verb).
pub fn adopt_verb(rest: &[String], env: &Env) -> Outcome {
    let f = match parse_flags(rest) {
        Ok(f) => f,
        Err(message) => return usage(&format!("vulpine tool adopt: {message}")),
    };
    let [program] = f.positional.as_slice() else {
        return usage("vulpine tool adopt: name one program");
    };
    if f.helper.is_some() || f.tools.is_some() {
        return usage("vulpine tool adopt: --helper and --tools belong to check");
    }
    let as_json = f.json || !env.tty;
    let exe = match resolve_program(program, env.path_var.as_ref(), &cwd()) {
        Ok(exe) => exe,
        Err(r) => return refusal_outcome(ADOPT_SCHEMA, &r, as_json),
    };
    let opts = AdoptOptions {
        index: f.index.unwrap_or_else(default_index_path),
        manifest: f.manifest,
        name: f.name,
        replace: f.replace,
        installed_by: f.installed_by.unwrap_or_else(|| "cli".into()),
        now: now_rfc3339(),
    };
    match adopt(&exe, &opts) {
        Ok(report) => {
            let stdout = if as_json {
                format!("{}\n", report.to_json(&opts.index))
            } else {
                report.to_text()
            };
            Outcome {
                code: 0,
                stdout,
                stderr: String::new(),
            }
        }
        Err(r) => refusal_outcome(ADOPT_SCHEMA, &r, as_json),
    }
}

/// `vulpine tool check --helper <program> [--tools <dir>] [--json]` (`rest` starts after `check`).
pub fn check_helper_verb(rest: &[String], env: &Env) -> Outcome {
    let f = match parse_flags(rest) {
        Ok(f) => f,
        Err(message) => return usage(&format!("vulpine tool check --helper: {message}")),
    };
    let Some(program) = f.helper.clone() else {
        return usage("vulpine tool check --helper <program>");
    };
    if !f.positional.is_empty() {
        return usage("vulpine tool check --helper takes no tool folder");
    }
    let as_json = f.json || !env.tty;
    let tools_dir = match f
        .tools
        .clone()
        .or_else(|| find_repo_root(&cwd()).map(|r| r.join("catalog/pi/tools")))
    {
        Some(dir) => dir,
        None => {
            return usage(
                "vulpine tool check --helper: --tools <dir> (no checkout found from here)",
            )
        }
    };
    let exe = match resolve_program(&program, env.path_var.as_ref(), &cwd()) {
        Ok(exe) => exe,
        Err(r) => return refusal_outcome(HELPER_CHECK_SCHEMA, &r, as_json),
    };
    let tools = match check_helper(&exe, &tools_dir) {
        Ok(tools) => tools,
        Err(r) => return refusal_outcome(HELPER_CHECK_SCHEMA, &r, as_json),
    };
    let ok = !tools.is_empty() && tools.iter().all(HelperTool::ok);
    let stdout = if as_json {
        let rows: Vec<Value> = tools
            .iter()
            .map(|t| {
                json!({"name": t.name, "manifest": t.manifest, "guide": t.guide, "lint_errors": t.lint_errors, "ok": t.ok()})
            })
            .collect();
        let value = json!({
            "schema": HELPER_CHECK_SCHEMA,
            "ok": ok,
            "program": exe.display().to_string(),
            "stream": STREAM,
            "tools": rows,
        });
        format!("{value}\n")
    } else {
        let mut out = format!(
            "{}: {} ({} tools)\n",
            exe.display(),
            if ok { "ok" } else { "FAIL" },
            tools.len()
        );
        for t in &tools {
            out.push_str(&format!(
                "  {}: manifest {}, guide {}{}\n",
                t.name,
                t.manifest,
                t.guide,
                if t.lint_errors.is_empty() {
                    String::new()
                } else {
                    format!(", lint {}", t.lint_errors.join(", "))
                }
            ));
        }
        out
    };
    Outcome {
        code: u8::from(!ok),
        stdout,
        stderr: String::new(),
    }
}

#[cfg(test)]
mod boundary_tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn candidates_reject_traversal_names_and_compare_refuses_symlinks() {
        let err = candidates_of(Answer::Plain("name = \"../etc\"\n".into())).unwrap_err();
        assert_eq!(err.reason, "manifest_invalid");

        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("real.toml");
        fs::write(&real, "secret").unwrap();
        let link = tmp.path().join("link.toml");
        symlink(&real, &link).unwrap();
        assert_eq!(compare(&real, "secret"), "match");
        assert_eq!(compare(&link, "secret"), "no_catalog_copy");
    }
}
