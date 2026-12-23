//! `vulpine tool check <dir>`: the lint, the golden calls, the price and `--against`, as one report.
//!
//! This runs the folder's code: a `cli` tool's program, or a `pi_extension` tool's module through bun, as the caller
//! and with no sandbox. The report says so (`golden.ran`), and `vulpine tool verify <archive>` is the check that runs
//! nothing.
//!
//! The report carries timing and completeness only (per-case ms, counts, which runner ran), never a path: the tool
//! is named by its manifest name.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::{json, Value};

use crate::bump::{against, BumpReport};
use crate::golden::{generated_negatives, read_goldens, GoldenVerdict};
use crate::manifest::{
    guide_name, guide_name_is_local, lint_text, GuideText, Lint, Severity, ToolManifest, Verdict,
};
use crate::price::{price, Price};
use crate::runner::{bind, owning_repo_root, run_pi_extension, BUN_NOT_STARTED};

pub const REPORT_SCHEMA: &str = "vulpine.tool-check.v1";

/// What the caller decides: the network, the old manifest, where bun and the repo are.
#[derive(Clone, Debug, Default)]
pub struct CheckOptions {
    /// Run the recorded golden calls of a cli tool that declares `network`.
    pub net: bool,
    /// The old `tool.toml` for `--against`.
    pub against: Option<PathBuf>,
    /// The bun executable for a `pi_extension` tool (VULPINE_BUN, else `bun` on PATH).
    pub bun: PathBuf,
    /// The checkout whose TypeScript runner to use (`VULPINE_REPO`); without it, only the tool folder's own or the one
    /// of the repository around it ([`owning_repo_root`]).
    pub repo_root: Option<PathBuf>,
}

/// An I/O failure of the kit itself (exit 2), as opposed to a finding about the tool (exit 1).
#[derive(Debug)]
pub struct IoError(pub String);

/// The golden-call part of the report.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GoldenReport {
    /// `cli`, `pi_extension`, or none when no runner ran.
    pub runner: Option<&'static str>,
    pub verdicts: Vec<GoldenVerdict>,
    /// A finding that kept the goldens from running (a digest mismatch, a runner error).
    pub error: Option<String>,
    /// Whose code was started, in words; none when nothing was.
    pub ran: Option<&'static str>,
    /// Why some or all cases were not run (not a failure).
    pub skipped: Option<String>,
    pub ms: f64,
}

/// What `golden.ran` says of a `cli` tool.
const RAN_PROGRAM: &str = "the tool folder's own program, as you and not sandboxed";
/// What it says of a `pi_extension` or `native` tool.
const RAN_MODULE: &str = "the tool's own module through bun, as you and not sandboxed";

impl GoldenReport {
    fn failed(&self) -> bool {
        self.error.is_some() || self.verdicts.iter().any(|v| !v.pass)
    }
}

/// One folder's report.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub tool: String,
    pub lint: Vec<Lint>,
    pub golden: GoldenReport,
    pub price: Option<Price>,
    pub against: Option<BumpReport>,
    pub against_error: Option<String>,
    pub ms: f64,
}

impl Report {
    pub fn lint_errors(&self) -> usize {
        self.lint
            .iter()
            .filter(|l| l.severity == Severity::Error)
            .count()
    }

    pub fn ok(&self) -> bool {
        self.lint_errors() == 0
            && !self.golden.failed()
            && self.against_error.is_none()
            && self.against.as_ref().is_none_or(|a| a.pass)
    }

    pub fn to_json(&self) -> Value {
        let passed = self.golden.verdicts.iter().filter(|v| v.pass).count();
        json!({
            "schema": REPORT_SCHEMA,
            "tool": self.tool,
            "ok": self.ok(),
            "ms": crate::price::js_number(self.ms),
            "counts": {
                "lint_errors": self.lint_errors(),
                "lint_warnings": self.lint.len() - self.lint_errors(),
                "golden_pass": passed,
                "golden_fail": self.golden.verdicts.len() - passed,
            },
            "lint": self.lint.iter().map(|l| json!({"severity": l.severity.as_str(), "rule": l.rule, "message": l.message})).collect::<Vec<_>>(),
            "golden": {
                "runner": self.golden.runner,
                "ms": crate::price::js_number(self.golden.ms),
                "verdicts": self.golden.verdicts.iter().map(GoldenVerdict::to_json).collect::<Vec<_>>(),
                "ran": self.golden.ran,
                "error": self.golden.error,
                "skipped": self.golden.skipped,
            },
            "price": self.price.as_ref().map(|p| json!({"line": p.line, "slim_tokens": p.slim_tokens, "guide_tokens": p.guide_tokens})),
            "against": self.against_json(),
        })
    }

    fn against_json(&self) -> Value {
        if let Some(error) = &self.against_error {
            return json!({"pass": false, "error": error});
        }
        self.against.as_ref().map_or(Value::Null, |a| {
            json!({
                "old_version": a.old_version,
                "new_version": a.new_version,
                "required": a.required.to_string(),
                "declared": a.declared.map(|d| d.to_string()),
                "reasons": a.reasons,
                "pass": a.pass,
            })
        })
    }

    pub fn to_text(&self) -> String {
        let mut out = vec![format!(
            "{}: {} ({} ms)",
            self.tool,
            if self.ok() { "ok" } else { "FAIL" },
            self.ms
        )];
        out.push(format!(
            "lint: {} errors, {} warnings",
            self.lint_errors(),
            self.lint.len() - self.lint_errors()
        ));
        out.extend(self.lint.iter().map(|l| format!("  {l}")));
        let g = &self.golden;
        let passed = g.verdicts.iter().filter(|v| v.pass).count();
        out.push(format!(
            "golden ({}): {passed} pass, {} fail, {} ms",
            g.runner.unwrap_or("not run"),
            g.verdicts.len() - passed,
            g.ms
        ));
        out.extend(g.ran.iter().map(|r| format!("  ran {r}")));
        out.extend(g.error.iter().map(|e| format!("  error: {e}")));
        out.extend(g.skipped.iter().map(|s| format!("  skipped: {s}")));
        for v in &g.verdicts {
            let why = v
                .why
                .as_deref()
                .map(|w| format!(": {w}"))
                .unwrap_or_default();
            out.push(format!(
                "  {} {} {} ms{why}",
                if v.pass { "pass" } else { "FAIL" },
                v.name,
                v.ms
            ));
        }
        if let Some(p) = &self.price {
            out.push(format!(
                "price: slim {} tokens, guide {} tokens",
                p.slim_tokens, p.guide_tokens
            ));
        }
        if let Some(e) = &self.against_error {
            out.push(format!("against: FAIL: {e}"));
        }
        if let Some(a) = &self.against {
            let declared = a
                .declared
                .map_or_else(|| "a downgrade".to_string(), |d| d.to_string());
            out.push(format!(
                "against {} -> {}: needs {}, declared {declared}: {}",
                a.old_version,
                a.new_version,
                a.required,
                if a.pass { "ok" } else { "FAIL" }
            ));
            out.extend(a.reasons.iter().map(|r| format!("  {r}")));
        }
        out.join("\n") + "\n"
    }
}

fn round_ms(started: Instant) -> f64 {
    (started.elapsed().as_secs_f64() * 100_000.0).round() / 100.0
}

/// The most read of a manifest or a guide.
const MAX_TEXT_BYTES: usize = 1024 * 1024;

/// One file of a tool's folder. A link is followed, as the index's digest of the same file follows it.
fn read_text(path: &Path) -> std::io::Result<String> {
    crate::safe_io::read_regular_string_bounded(path, MAX_TEXT_BYTES, true)
}

/// Read and lint the manifest in `dir` (its guide read from the folder when it names one).
pub fn read_folder(dir: &Path, folder: Option<&str>) -> Result<Verdict, IoError> {
    let text = read_text(&dir.join("tool.toml"))
        .map_err(|e| IoError(format!("tool.toml cannot be read: {e}")))?;
    Ok(lint_text(&text, folder, &read_guide(dir, &text)))
}

fn read_guide(dir: &Path, text: &str) -> GuideText {
    match guide_name(text) {
        None => GuideText::NotNamed,
        Some(name) if guide_name_is_local(&name) => {
            read_text(&dir.join(name)).map_or(GuideText::Missing, GuideText::Text)
        }
        Some(_) => GuideText::Missing,
    }
}

fn run_cli(
    manifest: &ToolManifest,
    dir: &Path,
    opts: &CheckOptions,
    extra: Vec<crate::golden::GoldenCase>,
) -> GoldenReport {
    let started = Instant::now();
    let mut report = GoldenReport {
        runner: Some("cli"),
        ..GoldenReport::default()
    };
    let tool = match bind(manifest, dir) {
        Ok(tool) => tool,
        Err(e) => {
            report.error = Some(format!("{}: {}", e.rule, e.message));
            return report;
        }
    };
    let mut cases = match read_goldens(dir) {
        Ok(cases) => cases,
        Err(e) => {
            report.error = Some(e);
            return report;
        }
    };
    cases.extend(extra);
    if manifest.capabilities.iter().any(|c| c == "network") && !opts.net {
        let recorded = cases.len();
        cases.clear();
        report.skipped = Some(format!(
            "{recorded} recorded case(s) of a network tool; pass --net to run them"
        ));
    }
    // The generated negatives are refused by the decode, before the program: only a recorded case starts it.
    report.ran = (!cases.is_empty()).then_some(RAN_PROGRAM);
    cases.extend(generated_negatives(manifest));
    report.verdicts = tool.run(&cases);
    report.ms = round_ms(started);
    report
}

/// A `pi_extension` tool, or (tool.v1) a `native` brain tool: the TypeScript runner loads either one
/// on its in-memory pi (the brain-tools extension with its dependencies offline) and reports the same way.
fn run_pi(dir: &Path, opts: &CheckOptions, runner: &'static str) -> GoldenReport {
    let started = Instant::now();
    let mut report = GoldenReport {
        runner: Some(runner),
        ..GoldenReport::default()
    };
    let root = opts.repo_root.clone().or_else(|| owning_repo_root(dir));
    let Some(root) = root else {
        report.error = Some(format!(
            "a {runner} tool's goldens run through the TypeScript runner, and neither the tool folder nor the repository around it holds one; VULPINE_REPO names a checkout that does"
        ));
        return report;
    };
    match run_pi_extension(&opts.bun, &root, dir) {
        Ok(ts) => {
            report.ran = Some(RAN_MODULE);
            report.verdicts = ts.verdicts;
            report.error = ts.error;
        }
        Err(e) => {
            report.ran = (!e.starts_with(BUN_NOT_STARTED)).then_some(RAN_MODULE);
            report.error = Some(e);
        }
    }
    report.ms = round_ms(started);
    report
}

/// Old golden cases to replay on a minor: the old manifest's folder's goldens, when it is another folder.
fn old_goldens(old_toml: &Path, dir: &Path, bump: &BumpReport) -> Vec<crate::golden::GoldenCase> {
    let Some(old_dir) = old_toml.parent() else {
        return Vec::new();
    };
    let same = fs::canonicalize(old_dir).ok() == fs::canonicalize(dir).ok();
    if same || bump.required != crate::bump::Bump::Minor {
        return Vec::new();
    }
    read_goldens(old_dir)
        .unwrap_or_default()
        .into_iter()
        .map(|mut c| {
            c.name = format!("old_{}", c.name);
            c
        })
        .collect()
}

fn compare_against(old_toml: &Path, manifest: &ToolManifest) -> Result<BumpReport, String> {
    let text = read_text(old_toml)
        .map_err(|error| format!("the old tool.toml cannot be read ({error})"))?;
    let old_dir = old_toml.parent().unwrap_or(Path::new("."));
    let verdict = lint_text(&text, None, &read_guide(old_dir, &text));
    let old = verdict.manifest.clone().ok_or_else(|| {
        let rules: Vec<&str> = verdict.errors().map(|l| l.rule).collect();
        format!("the old manifest fails its lint: {}", rules.join(", "))
    })?;
    if old.name != manifest.name {
        return Err(format!(
            "the old manifest names {}, not {}",
            old.name, manifest.name
        ));
    }
    Ok(against(&old, manifest))
}

/// Check one tool folder.
pub fn check(dir: &Path, opts: &CheckOptions) -> Result<Report, IoError> {
    let started = Instant::now();
    let dir = fs::canonicalize(dir)
        .map_err(|e| IoError(format!("the tool folder cannot be read: {e}")))?;
    let folder = dir.file_name().map(|f| f.to_string_lossy().into_owned());
    let verdict = read_folder(&dir, folder.as_deref())?;
    let mut report = Report {
        tool: verdict
            .manifest
            .as_ref()
            .map_or_else(|| folder.clone().unwrap_or_default(), |m| m.name.clone()),
        lint: verdict.lint.clone(),
        golden: GoldenReport::default(),
        price: None,
        against: None,
        against_error: None,
        ms: 0.0,
    };
    let Some(manifest) = verdict.manifest else {
        report.golden.skipped = Some("the manifest fails its lint".into());
        report.ms = round_ms(started);
        return Ok(report);
    };
    report.price = Some(price(&manifest));
    let mut replay = Vec::new();
    if let Some(old) = &opts.against {
        match compare_against(old, &manifest) {
            Ok(bump) => {
                replay = old_goldens(old, &dir, &bump);
                report.against = Some(bump);
            }
            Err(e) => report.against_error = Some(e),
        }
    }
    report.golden = match manifest.handler.kind.as_str() {
        "cli" => run_cli(&manifest, &dir, opts, replay),
        "pi_extension" => run_pi(&dir, opts, "pi_extension"),
        "native" => run_pi(&dir, opts, "native"),
        other => GoldenReport {
            skipped: Some(format!("the kit runs no {other} handler yet")),
            ..GoldenReport::default()
        },
    };
    report.ms = round_ms(started);
    Ok(report)
}
