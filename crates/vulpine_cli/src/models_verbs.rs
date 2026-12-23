//! `vulpine models list | verify | path | fetch`: the argv side of `models.rs` and `models_fetch.rs`.
//! JSON when stdout is not a terminal or `--json` is given, as every `vulpine` verb; the Admin and first run read it.
//! A fetch's progress goes to stderr while it runs: one rewritten line on a terminal, the JSON progress stream with
//! `--json` (one object per line: model, file, bytes_done, bytes_total, state queued / downloading / verifying / done /
//! failed, error words; `models_stream.rs`), else a line every ten percent. The summary goes to stdout.
//! Exit codes: 0 ok, 1 a refusal or a finding, 2 I/O, 64 usage.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};

use crate::models::{
    default_root, effective_path, held_json, human_bytes, pin_json, sha256_file, unpinned_json,
    url_host, HeldWhy, Layout, Manifest, Requires, Selection, State,
};
use crate::models_fetch::{fetch_all, FetchOptions, FetchState, Progress, DEFAULT_MIN_FREE_GIB};
use crate::models_plan::{plan, plan_json, plan_text, split_sourceless, Skipped};
use crate::models_reach::{fetch_over_reach, read_ticket, HelperTransfer};
use crate::tool_verbs::Outcome;

pub const LIST_SCHEMA: &str = "vulpine.models-list.v1";
pub const VERIFY_SCHEMA: &str = "vulpine.models-verify.v1";
pub const FETCH_SCHEMA: &str = "vulpine.models-fetch.v1";
pub const PATH_SCHEMA: &str = "vulpine.models-path.v1";

pub const USAGE: &str = "usage: vulpine models list [<group|id>...] [--requires <level>] [--json]
       vulpine models verify [<group|id>...] [--json]
       vulpine models path <group|id> [--json]
       vulpine models fetch [<group|id>...] [--requires <level>] [--dry-run] [--min-free-gib <n>]
                            [--source upstream | --source folder <path> | --source reach <ticket|->]
                            [--reach-helper <path>] [--decision-run-source <url|path>]
                            [--hf-cache <dir> | --no-hf-cache] [--json]
  every verb: [--root <dir> | --layout manifest [--prefix <dir>]] [--manifest <models.toml>]

  The model pins of the crate's pins/ folder (compiled in; --manifest reads
  another file instead). --requires required|optional|shadow|first_use narrows to the rows a fresh install
  needs, may tick, or only a shadow (evaluation-only) path reads (no names: every row of that level). A row whose
  sha256 is not known yet, or that may not be redistributed, is listed as held.
  fetch --dry-run lists what would download with sizes and the disk floor, and moves nothing.
  fetch --source folder <path> reads every file from a local folder (a drive, a paired gateway's
  models) instead of its URL; the sha256 rule is the same. fetch --source reach <ticket|-> fetches
  the paired gateway's models pack (`vulpine-reach blobs share --preset models` prints the ticket;
  `-` reads it from stdin) over reach, with [reach] blobs = true on both machines, and accepts each
  file only at its sha256 pin (the transfer's BLAKE3 is not the acceptance check); a cut transfer
  resumes when run again. --reach-helper names the vulpine-reach binary (else the one beside vulpine,
  else ~/.local/state/vulpine/bin/vulpine-reach).
  fetch --decision-run-source <url|path> reads the decision run, the manifest's [decision.run] row, from
  another place, at the same sha256. The list in this build has no such row: the flag goes with --manifest.
  Models go to ~/Library/Application Support/Vulpine/models, one folder per family (--root or
  VULPINE_MODELS_DIR moves it) and never outside it; --layout manifest writes the manifest's own dirs, under --prefix
  (VULPINE_PREFIX, else the home folder), and only in the models folders a gateway reads there. A link
  that leads out of a models folder is refused. fetch with no names fetches those of the tts and decision
  groups the manifest pins and skips, in one line, a model with no source this build can reach (a named
  one fails, and so does a fetch with nothing left to take).
  fetch verifies every file's sha256 (a miss removes the download and refuses), resumes a partial
  download, refuses before downloading when the free space is under what is left plus a margin
  (--min-free-gib, default 2), reuses a file already in the Hugging Face cache at its pin
  (--hf-cache, else HF_HUB_CACHE, else HF_HOME/hub, else ~/.cache/huggingface/hub), and prints each
  model's license line. A file in the way at another digest is never replaced.
  Exit codes: 0 ok, 1 a refusal or a finding, 2 I/O, 64 usage.";

/// What the verbs read from their process.
#[derive(Clone, Debug, Default)]
pub struct ModelsEnv {
    /// Stdout is a terminal (text output); else JSON.
    pub tty: bool,
    /// Stderr is a terminal (a rewritten progress line).
    pub stderr_tty: bool,
    pub home: PathBuf,
    /// The environment variables the verbs read (`VULPINE_MODELS_DIR`, `VULPINE_PREFIX`,
    /// `HF_HUB_CACHE`, `HF_HOME`).
    pub vars: BTreeMap<String, String>,
}

impl ModelsEnv {
    /// The process's own view.
    pub fn from_process(tty: bool, stderr_tty: bool) -> Self {
        let names = [
            "VULPINE_MODELS_DIR",
            "VULPINE_PREFIX",
            "HF_HUB_CACHE",
            "HF_HOME",
            // The archive an `archive:` source resolves under (a gateway build reads them).
            "VULPINE_ARCHIVE",
            "VULPINE_CONFIG",
            // The voice server's opt-in CPU backend (`vulpine voice serve`).
            "VULPINE_TTS_DEVICE",
        ];
        ModelsEnv {
            tty,
            stderr_tty,
            home: std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from),
            vars: names
                .iter()
                .filter_map(|n| {
                    std::env::var(n)
                        .ok()
                        .filter(|v| !v.is_empty())
                        .map(|v| (n.to_string(), v))
                })
                .collect(),
        }
    }

    fn var(&self, name: &str) -> Option<&str> {
        self.vars.get(name).map(String::as_str)
    }
}

fn usage(message: &str) -> Outcome {
    Outcome {
        code: 64,
        stdout: String::new(),
        stderr: format!("{message}\n{USAGE}\n"),
    }
}

fn failed(code: u8, json: bool, message: &str) -> Outcome {
    Outcome {
        code,
        stdout: if json {
            format!("{}\n", json!({"error": message}))
        } else {
            String::new()
        },
        stderr: format!("vulpine models: {message}\n"),
    }
}

struct Parsed {
    names: Vec<String>,
    json: bool,
    flags: BTreeMap<String, String>,
    no_hf_cache: bool,
    dry_run: bool,
    /// `--source folder <path>`: the folder.
    source_folder: Option<PathBuf>,
    /// `--source reach <ticket|->`: the ticket argument, as given.
    source_reach: Option<String>,
}

const VALUE_FLAGS: &[&str] = &[
    "--root",
    "--layout",
    "--prefix",
    "--manifest",
    "--min-free-gib",
    "--decision-run-source",
    "--hf-cache",
    "--requires",
    "--reach-helper",
];

fn parse(argv: &[String], tty: bool) -> Result<Parsed, String> {
    let mut parsed = Parsed {
        names: Vec::new(),
        json: !tty,
        flags: BTreeMap::new(),
        no_hf_cache: false,
        dry_run: false,
        source_folder: None,
        source_reach: None,
    };
    let mut it = argv.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--json" => parsed.json = true,
            "--no-hf-cache" => parsed.no_hf_cache = true,
            "--dry-run" => parsed.dry_run = true,
            "--source" => match it.next().map(String::as_str) {
                Some("upstream") => {
                    parsed.source_folder = None;
                    parsed.source_reach = None;
                }
                Some("folder") => {
                    let path = it.next().ok_or("--source folder needs a path")?;
                    parsed.source_folder = Some(PathBuf::from(path));
                    parsed.source_reach = None;
                }
                Some("reach") => {
                    let ticket = it.next().ok_or("--source reach needs a ticket or -")?;
                    parsed.source_reach = Some(ticket.clone());
                    parsed.source_folder = None;
                }
                Some(other) => {
                    return Err(format!(
                        "--source is upstream, folder <path> or reach <ticket|->, not {other}"
                    ))
                }
                None => {
                    return Err("--source needs upstream, folder <path> or reach <ticket|->".into())
                }
            },
            flag if VALUE_FLAGS.contains(&flag) => {
                let value = it.next().ok_or(format!("{flag} needs a value"))?;
                parsed.flags.insert(flag.to_string(), value.clone());
            }
            // Everything after it is a name, never a flag.
            "--" => parsed.names.extend(it.by_ref().cloned()),
            flag if flag.starts_with('-') => return Err(format!("unknown flag {flag}")),
            name => parsed.names.push(name.to_string()),
        }
    }
    Ok(parsed)
}

fn layout(parsed: &Parsed, env: &ModelsEnv) -> Result<Layout, String> {
    match parsed.flags.get("--layout").map(String::as_str) {
        None | Some("root") => {
            if parsed.flags.contains_key("--prefix") {
                return Err("--prefix goes with --layout manifest".into());
            }
            let root = parsed
                .flags
                .get("--root")
                .map(PathBuf::from)
                .or_else(|| env.var("VULPINE_MODELS_DIR").map(PathBuf::from))
                .unwrap_or_else(|| default_root(&env.home));
            Ok(Layout::Root(root))
        }
        Some("manifest") => {
            if parsed.flags.contains_key("--root") {
                return Err("--root goes with the default layout, not --layout manifest".into());
            }
            let prefix = parsed
                .flags
                .get("--prefix")
                .map(String::as_str)
                .or_else(|| env.var("VULPINE_PREFIX"))
                .map_or_else(|| env.home.clone(), PathBuf::from);
            Ok(Layout::Manifest { prefix })
        }
        Some(other) => Err(format!("--layout is root or manifest, not {other}")),
    }
}

fn manifest(parsed: &Parsed) -> Result<(Manifest, String), (u8, String)> {
    match parsed.flags.get("--manifest") {
        Some(path) => {
            let text =
                crate::safe_io::read_regular_string_bounded(Path::new(path), 8 * 1024 * 1024, true)
                    .map_err(|e| (2, format!("{path}: {e}")))?;
            Manifest::parse(&text)
                .map(|m| (m, path.clone()))
                .map_err(|e| (1, e.0))
        }
        None => Manifest::embedded()
            .map(|m| (m, "embedded".to_string()))
            .map_err(|e| (1, e.0)),
    }
}

/// Run one verb (`argv` after `models`); `progress` receives the fetch's stderr lines as they happen.
pub fn run(argv: &[String], env: &ModelsEnv, progress: &mut dyn FnMut(&str)) -> Outcome {
    let Some((verb, rest)) = argv.split_first() else {
        return usage("vulpine models: the verbs are list, verify, path and fetch");
    };
    let parsed = match parse(rest, env.tty) {
        Ok(p) => p,
        Err(e) => return usage(&format!("vulpine models {verb}: {e}")),
    };
    let fetch_only = [
        "--min-free-gib",
        "--decision-run-source",
        "--hf-cache",
        "--reach-helper",
    ];
    if verb != "fetch" {
        if let Some(flag) = fetch_only.iter().find(|f| parsed.flags.contains_key(**f)) {
            return usage(&format!("vulpine models {verb}: {flag} is a fetch flag"));
        }
        let switches = [
            (parsed.no_hf_cache, "--no-hf-cache"),
            (parsed.dry_run, "--dry-run"),
            (
                parsed.source_folder.is_some() || parsed.source_reach.is_some(),
                "--source",
            ),
        ];
        if let Some((_, flag)) = switches.iter().find(|(on, _)| *on) {
            return usage(&format!("vulpine models {verb}: {flag} is a fetch flag"));
        }
    }
    if parsed.flags.contains_key("--requires") && !matches!(verb.as_str(), "fetch" | "list") {
        return usage(&format!(
            "vulpine models {verb}: --requires goes with list and fetch"
        ));
    }
    let layout = match layout(&parsed, env) {
        Ok(l) => l,
        Err(e) => return usage(&format!("vulpine models {verb}: {e}")),
    };
    let (manifest, source) = match manifest(&parsed) {
        Ok(m) => m,
        Err((code, e)) => return failed(code, parsed.json, &e),
    };
    match verb.as_str() {
        "list" => list(&parsed, &layout, &manifest, &source),
        "verify" => verify(&parsed, &layout, &manifest),
        "path" => path(&parsed, &layout, &manifest),
        "fetch" => fetch(&parsed, env, &layout, &manifest, progress),
        other => usage(&format!("vulpine models: unknown verb {other}")),
    }
}

fn select<'m>(
    manifest: &'m Manifest,
    names: &[String],
    all_by_default: bool,
) -> Result<Vec<&'m crate::models::Pin>, String> {
    if names.is_empty() && all_by_default {
        return Ok(manifest.all());
    }
    manifest.select(names).map_err(|e| e.0)
}

fn printed(code: u8, json: bool, value: &Value, text: String) -> Outcome {
    Outcome {
        code,
        stdout: if json { format!("{value}\n") } else { text },
        stderr: String::new(),
    }
}

/// `--requires <level>`, parsed.
fn requires(parsed: &Parsed) -> Result<Option<Requires>, String> {
    match parsed.flags.get("--requires") {
        None => Ok(None),
        Some(word) => Requires::parse(word).map(Some).ok_or(format!(
            "--requires is required, optional, shadow or first_use, not {word}"
        )),
    }
}

/// The selection a list or fetch names (`list` with no names and no level shows every row).
fn chosen<'m>(
    manifest: &'m Manifest,
    parsed: &Parsed,
    all_by_default: bool,
) -> Result<Selection<'m>, Outcome> {
    let level = requires(parsed).map_err(|e| usage(&format!("vulpine models: {e}")))?;
    if parsed.names.is_empty() && level.is_none() && all_by_default {
        return Ok(Selection {
            pins: manifest.all(),
            held: manifest.held.iter().collect(),
        });
    }
    manifest
        .choose(&parsed.names, level)
        .map_err(|e| failed(1, parsed.json, &e.0))
}

fn list(parsed: &Parsed, layout: &Layout, manifest: &Manifest, source: &str) -> Outcome {
    let chosen = match chosen(manifest, parsed, true) {
        Ok(c) => c,
        Err(out) => return out,
    };
    let pins = chosen.pins;
    let state = State::read(&layout.state_file());
    let rows: Vec<Value> = pins.iter().map(|p| pin_json(p, layout, &state)).collect();
    let unpinned: Vec<Value> = if parsed.names.is_empty() {
        manifest.unpinned.iter().map(unpinned_json).collect()
    } else {
        Vec::new()
    };
    let mut text = format!(
        "models: layout {} at {} (manifest {source})\n",
        layout.word(),
        layout.base().display()
    );
    for (pin, row) in pins.iter().zip(&rows) {
        text.push_str(&format!(
            "  {:<52} {:>11}  {:<10} {} ({})\n",
            pin.id,
            human_bytes(pin.bytes),
            row["state"].as_str().unwrap_or_default(),
            pin.license,
            url_host(&pin.url),
        ));
    }
    for h in &chosen.held {
        text.push_str(&format!(
            "  {:<52} {:>11}  {:<10} {}\n",
            h.id,
            human_bytes(h.bytes),
            h.why.word(),
            h.reason
        ));
    }
    if parsed.names.is_empty() && !manifest.unpinned.is_empty() {
        text.push_str("not fetched by vulpine models:\n");
        for u in &manifest.unpinned {
            text.push_str(&format!(
                "  {} {} @ {} ({}): {}\n",
                u.group,
                u.repo,
                u.revision.get(..7).unwrap_or(&u.revision),
                u.license.as_deref().unwrap_or("license not recorded"),
                u.reason
            ));
        }
    }
    let value = json!({
        "schema": LIST_SCHEMA,
        "layout": layout.word(),
        "base": layout.base().to_string_lossy(),
        "manifest": source,
        "models": rows,
        "held": chosen.held.iter().map(|h| held_json(h)).collect::<Vec<_>>(),
        "unpinned": unpinned,
    });
    printed(0, parsed.json, &value, text)
}

fn verify(parsed: &Parsed, layout: &Layout, manifest: &Manifest) -> Outcome {
    let pins = match select(manifest, &parsed.names, true) {
        Ok(p) => p,
        Err(e) => return failed(1, parsed.json, &e),
    };
    let state = State::read(&layout.state_file());
    let mut rows = Vec::new();
    let mut text = String::new();
    let mut ok = true;
    for pin in pins {
        let path = effective_path(pin, layout, &state);
        let (word, actual) = match sha256_file(&path) {
            Ok(d) if d == pin.sha256 => ("ok", Some(d)),
            Ok(d) => ("wrong", Some(d)),
            Err(_) => ("missing", None),
        };
        ok &= word == "ok";
        text.push_str(&format!("{word:<8} {} {}\n", pin.id, path.display()));
        rows.push(json!({
            "id": pin.id,
            "result": word,
            "path": path.to_string_lossy(),
            "sha256": pin.sha256,
            "actual_sha256": actual,
        }));
    }
    let value = json!({"schema": VERIFY_SCHEMA, "ok": ok, "models": rows});
    printed(u8::from(!ok), parsed.json, &value, text)
}

fn path(parsed: &Parsed, layout: &Layout, manifest: &Manifest) -> Outcome {
    if parsed.names.len() != 1 {
        return usage("vulpine models path: name one group or id");
    }
    let pins = match select(manifest, &parsed.names, false) {
        Ok(p) => p,
        Err(e) => return failed(1, parsed.json, &e),
    };
    let state = State::read(&layout.state_file());
    let rows: Vec<(String, PathBuf)> = pins
        .iter()
        .map(|p| (p.id.clone(), effective_path(p, layout, &state)))
        .collect();
    let text: String = rows
        .iter()
        .map(|(_, p)| format!("{}\n", p.display()))
        .collect();
    let value = json!({
        "schema": PATH_SCHEMA,
        "paths": rows.iter().map(|(id, p)| json!({"id": id, "path": p.to_string_lossy()})).collect::<Vec<_>>(),
    });
    printed(0, parsed.json, &value, text)
}

/// The Hugging Face hub cache the fetch may reuse from.
fn hf_cache(parsed: &Parsed, env: &ModelsEnv) -> Option<PathBuf> {
    if parsed.no_hf_cache {
        return None;
    }
    parsed
        .flags
        .get("--hf-cache")
        .map(PathBuf::from)
        .or_else(|| env.var("HF_HUB_CACHE").map(PathBuf::from))
        .or_else(|| env.var("HF_HOME").map(|h| Path::new(h).join("hub")))
        .or_else(|| Some(env.home.join(".cache/huggingface/hub")))
}

fn progress_line(p: &Progress, json: bool, stderr_tty: bool) -> Option<String> {
    let pct = p.percent();
    if json {
        return Some(format!("{}\n", p.to_json()));
    }
    match p.state {
        FetchState::Downloading => {}
        FetchState::Failed => {
            let error = p.error.as_deref().unwrap_or("failed");
            let lead = if stderr_tty { "\r\x1b[K" } else { "" };
            return Some(format!("{lead}{}  failed: {error}\n", p.id));
        }
        FetchState::Queued | FetchState::Verifying | FetchState::Done => return None,
    }
    let line = format!(
        "{}  {} of {}  {pct}%",
        p.id,
        human_bytes(p.got),
        human_bytes(p.total)
    );
    if stderr_tty {
        let end = if p.got >= p.total { "\n" } else { "" };
        return Some(format!("\r{line}\x1b[K{end}"));
    }
    pct.is_multiple_of(10).then(|| format!("{line}\n"))
}

fn fetch(
    parsed: &Parsed,
    env: &ModelsEnv,
    layout: &Layout,
    manifest: &Manifest,
    progress: &mut dyn FnMut(&str),
) -> Outcome {
    let mut chosen = match chosen(manifest, parsed, false) {
        Ok(c) => c,
        Err(out) => return out,
    };
    let min_free_gib = match parsed.flags.get("--min-free-gib") {
        None => DEFAULT_MIN_FREE_GIB,
        Some(v) => match v.parse::<u64>() {
            Ok(n) if n <= 1 << 20 => n,
            _ => return usage("--min-free-gib takes a whole number of GiB"),
        },
    };
    let mut sources = BTreeMap::new();
    if let Some(source) = parsed.flags.get("--decision-run-source") {
        let url = if source.contains("://") {
            source.clone()
        } else {
            let p = Path::new(source);
            let abs = if p.is_absolute() {
                p.to_path_buf()
            } else {
                std::env::current_dir().unwrap_or_default().join(p)
            };
            // `open` percent-decodes a file:// path (as `resolve_source` escapes an archive's).
            format!("file://{}", abs.to_string_lossy().replace('%', "%25"))
        };
        for pin in manifest.pins.iter().filter(|p| p.group == "decision") {
            if pin.kind == crate::models::Kind::Archive {
                sources.insert(pin.id.clone(), url.clone());
            }
        }
        if sources.is_empty() {
            return usage(
                "vulpine models fetch: --decision-run-source goes with a manifest that has a [decision.run] row, and this one has none",
            );
        }
    }
    if let Some(folder) = &parsed.source_folder {
        if !folder.is_dir() {
            return failed(
                1,
                parsed.json,
                &format!(
                    "the source folder {} is not a folder here",
                    folder.display()
                ),
            );
        }
    }
    let opts = FetchOptions {
        min_free_bytes: min_free_gib << 30,
        hf_cache: hf_cache(parsed, env),
        sources,
        allow_loopback_http: false,
        attempts: 4,
        retry_delay: Duration::from_secs(2),
        source_folder: parsed.source_folder.clone(),
        // Through the gateway seam (the public build has no archive).
        archive: crate::gateway_verbs::archive_dir(&env.home, &|name| {
            env.var(name).map(str::to_string)
        }),
        ..FetchOptions::default()
    };
    let source = match (&parsed.source_folder, &parsed.source_reach) {
        (Some(folder), _) => format!("folder {}", folder.display()),
        // The ticket names an address: never echoed.
        (None, Some(_)) => "reach".to_string(),
        (None, None) => "upstream".to_string(),
    };
    if parsed.source_reach.is_none() && parsed.flags.contains_key("--reach-helper") {
        return usage("vulpine models fetch: --reach-helper goes with --source reach");
    }
    // A fetch that names no model takes what this build can reach; a named model, and a folder or a paired gateway as
    // the source, answers for itself.
    let mut skipped = Vec::new();
    if parsed.names.is_empty() && parsed.source_folder.is_none() && parsed.source_reach.is_none() {
        let pins = std::mem::take(&mut chosen.pins);
        (chosen.pins, skipped) = split_sourceless(pins, layout, &opts);
    }
    let pins = &chosen.pins;
    if parsed.dry_run {
        let planned = plan(pins, layout, opts.min_free_bytes, opts.free_space);
        let value = plan_json(&planned, &chosen, &skipped, &source);
        return printed(
            0,
            parsed.json,
            &value,
            plan_text(&planned, &chosen, &skipped),
        );
    }
    let (json, stderr_tty) = (parsed.json, env.stderr_tty);
    let mut sink = |p: &Progress| {
        if let Some(line) = progress_line(p, json, stderr_tty) {
            progress(&line);
        }
    };
    // A row still waiting for its sha256 cannot be accepted from any source: said once, up front.
    for h in chosen.held.iter().filter(|h| h.why == HeldWhy::Pending) {
        sink(&Progress {
            id: h.id.clone(),
            group: h.group.clone(),
            file: h.file.clone(),
            got: 0,
            total: h.bytes,
            state: FetchState::Failed,
            error: Some(h.reason.clone()),
        });
    }
    let fetched = match &parsed.source_reach {
        Some(arg) => {
            let ticket = match read_ticket(arg) {
                Ok(t) => t,
                Err(e) => return failed(1, json, &e),
            };
            let helper = parsed.flags.get("--reach-helper").map(Path::new);
            let transfer = match HelperTransfer::locate(helper, &env.home) {
                Ok(t) => t,
                Err(e) => return failed(1, json, &e),
            };
            fetch_over_reach(pins, layout, &opts, &ticket, &transfer, &mut sink)
        }
        None => fetch_all(pins, layout, &opts, &mut sink),
    };
    let results = match fetched {
        Ok(r) => r,
        Err(floor) => {
            let mut value = floor.to_json();
            value["schema"] = json!(FETCH_SCHEMA);
            value["ok"] = json!(false);
            return Outcome {
                code: 1,
                stdout: if json {
                    format!("{value}\n")
                } else {
                    String::new()
                },
                stderr: format!("vulpine models fetch: refused: {}\n", floor.message()),
            };
        }
    };
    let pending = chosen.held.iter().any(|h| h.why == HeldWhy::Pending);
    // Every model skipped: nothing was fetched and nothing was here.
    let nothing = results.is_empty() && !skipped.is_empty();
    let ok = results.iter().all(|(_, o)| o.ok()) && !pending && !nothing;
    let mut text = String::new();
    for (pin, outcome) in &results {
        let detail = match outcome {
            crate::models_fetch::Outcome::Present { path }
            | crate::models_fetch::Outcome::Reused { path } => path.display().to_string(),
            crate::models_fetch::Outcome::Fetched { path, resumed_from } if *resumed_from > 0 => {
                format!(
                    "{} (resumed at {})",
                    path.display(),
                    human_bytes(*resumed_from)
                )
            }
            crate::models_fetch::Outcome::Fetched { path, .. } => path.display().to_string(),
            crate::models_fetch::Outcome::Refused { reason } => reason.clone(),
            crate::models_fetch::Outcome::Failed {
                reason,
                partial_bytes,
            } => format!("{reason} ({} kept)", human_bytes(*partial_bytes)),
        };
        text.push_str(&format!(
            "{:<8} {}  {detail}\n         license: {}\n",
            outcome.word(),
            pin.id,
            pin.license
        ));
    }
    let value = json!({
        "schema": FETCH_SCHEMA,
        "ok": ok,
        "layout": layout.word(),
        "base": layout.base().to_string_lossy(),
        "source": source,
        "models": results.iter().map(|(p, o)| o.to_json(p)).collect::<Vec<_>>(),
        "held": chosen.held.iter().map(|h| held_json(h)).collect::<Vec<_>>(),
        "skipped": skipped.iter().map(Skipped::to_json).collect::<Vec<_>>(),
    });
    for h in &chosen.held {
        text.push_str(&format!("held     {}  {}\n", h.id, h.reason));
    }
    for s in &skipped {
        text.push_str(&format!("skipped  {}  {}\n", s.pin.id, s.reason));
    }
    printed(u8::from(!ok), json, &value, text)
}
