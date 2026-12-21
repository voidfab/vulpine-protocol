//! The one validator: the CLI's `vulpine pack check` and `build` call it, and the gateway's pack
//! manager calls it again at its `verify` step. It never stops at the first problem: a report lists every refusal,
//! every component this build holds and why, and notes.
//!
//! The refusal words and their order match an earlier prototype's case for
//! case; `tests/examples.rs` holds the parity.

use std::collections::BTreeSet;
use std::fmt;

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::manifest::{Component, ExtensionPack, Extra, SCHEMA};
use crate::range::{parse_semver, Range, THIS_BUILD_SPEAKS};

/// Each kind and the carrier its bytes travel in (design §3.1).
pub const KINDS: [(&str, &str); 15] = [
    ("tool", "tool-pack"),
    ("helper", "tool-pack"),
    ("engine", "tool-pack"),
    ("hardpoint", "inline"),
    ("hook_consumer", "inline"),
    ("skill", "inline"),
    ("mcp_server", "inline"),
    ("panel", "inline"),
    ("persona", "inline"),
    ("model", "asset"),
    ("voice", "asset"),
    ("avatar", "asset"),
    ("look", "inline"),
    ("pi_extension", "inline"),
    ("herdr_plugin", "inline"),
];
/// Kinds a v1 build installs only as `held`, with the reason shown.
pub const HELD_KINDS: [(&str, &str); 3] = [
    ("avatar", "no avatar-asset contract"),
    ("look", "no look contract"),
    ("herdr_plugin", "held: not supported yet"),
];
/// The Admin's browse groups. Closed; a minor revision may add one.
pub const CATEGORIES: [&str; 9] = [
    "speech", "voice", "tools", "house", "ops", "brain", "skills", "looks", "avatars",
];
/// The closed step set. No pack-supplied script runs at any step.
pub const STEPS: [&str; 14] = [
    "verify",
    "fetch_assets",
    "consent_check",
    "stage",
    "pi_load_test",
    "register_disabled",
    "helper_start",
    "helper_stop",
    "hardpoint_qualify",
    "unbind_check",
    "drain",
    "swap",
    "revert",
    "retire",
];
/// Capabilities plus `audio_in` and `audio_out`.
pub const CAPABILITIES: [&str; 10] = [
    "network",
    "files",
    "write",
    "house",
    "messaging",
    "agents",
    "screen",
    "memory",
    "audio_in",
    "audio_out",
];
pub const PUBLISHERS: [&str; 2] = ["first_party", "local"];
pub const TARGETS: [&str; 3] = ["gateway", "pane_hosts", "clients"];
pub const APPROVALS: [&str; 3] = ["free", "confirm_before_write", "always_ask"];
/// Pack ids the gateway synthesizes for its built-ins; no published or local pack may take one.
pub const BUILTIN_PACKS: [&str; 1] = ["core"];
/// An inline file's limit and a pack's inline total (§3.1 carriers).
pub const INLINE_FILE_MAX: u64 = 1 << 20;
pub const INLINE_PACK_MAX: u64 = 8 << 20;
pub const TITLE_MAX: usize = 48;
pub const SUMMARY_MAX: usize = 200;
/// Hash placeholders a source may carry until CI or the owner fills them.
pub const PENDING: [&str; 2] = ["pending:ci", "pending:owner"];

/// What the validator is told about this build and its bundled catalog.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// Every id in the bundled catalog (tools, hardpoints, hooks, agents…); a `local` pack may not reuse one.
    pub bundled_ids: BTreeSet<String>,
    /// False when the bundled catalog could not be read: the collision check is skipped and a note says so.
    pub bundled_known: bool,
}

impl Facts {
    pub fn with_bundled(ids: impl IntoIterator<Item = String>) -> Self {
        Self {
            bundled_ids: ids.into_iter().collect(),
            bundled_known: true,
        }
    }
}

/// Whether the manifest is a source (`extension-pack.toml`) or a built record (`extension-pack.json`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Source,
    Record,
}

/// What a lookup of one inline file found.
#[derive(Debug)]
pub enum Lookup {
    Bytes(Vec<u8>),
    Missing,
    /// The caller has no copy to compare (the file is checked elsewhere).
    NotChecked,
    Unreadable(String),
}

/// Where the validator reads inline files from.
pub trait InlineFiles {
    fn read(&self, component: &Component, path: &str) -> Lookup;
}

/// No file is checked (an index-only read).
pub struct NoFiles;

impl InlineFiles for NoFiles {
    fn read(&self, _: &Component, _: &str) -> Lookup {
        Lookup::NotChecked
    }
}

/// One refusal: a closed reason word and what it is about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Refusal {
    pub reason: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.subject {
            Some(s) => write!(f, "{}:{s}", self.reason),
            None => f.write_str(self.reason),
        }
    }
}

/// A component this build installs as `held`, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Held {
    pub component: String,
    pub reason: &'static str,
    pub detail: String,
}

impl fmt::Display for Held {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.reason == "held" {
            write!(f, "{}: {}", self.component, self.detail)
        } else {
            write!(f, "{}: {} ({})", self.component, self.reason, self.detail)
        }
    }
}

/// The validator's answer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    pub refusals: Vec<Refusal>,
    pub held: Vec<Held>,
    pub notes: Vec<String>,
}

impl Report {
    pub fn ok(&self) -> bool {
        self.refusals.is_empty()
    }

    /// The refusals as `reason:subject` lines (the prototype's words).
    pub fn refusal_lines(&self) -> Vec<String> {
        self.refusals.iter().map(ToString::to_string).collect()
    }

    fn refuse(&mut self, reason: &'static str, subject: impl Into<Option<String>>) {
        self.refusals.push(Refusal {
            reason,
            subject: subject.into(),
        });
    }

    fn hold(&mut self, component: &str, reason: &'static str, detail: impl Into<String>) {
        self.held.push(Held {
            component: component.into(),
            reason,
            detail: detail.into(),
        });
    }
}

/// The digest `sha256:<hex>` of some bytes.
pub fn sha256_digest(bytes: &[u8]) -> String {
    let hex: String = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("sha256:{hex}")
}

/// `<algo>:<64 lower-case hex>`.
pub fn is_digest(text: &str, algo: &str) -> bool {
    text.strip_prefix(algo)
        .and_then(|t| t.strip_prefix(':'))
        .is_some_and(|hex| {
            hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
}

pub fn is_pending(text: &str) -> bool {
    PENDING.contains(&text)
}

/// `^[a-z][a-z0-9-]{1,47}$`.
pub fn is_pack_id(id: &str) -> bool {
    let b = id.as_bytes();
    (2..=48).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b[1..]
            .iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// A component id names a folder: `^[a-z0-9][a-z0-9._-]{0,63}$`.
pub fn is_component_id(id: &str) -> bool {
    let b = id.as_bytes();
    (1..=64).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"._-".contains(c))
}

/// An inline file's path: relative, `/`-separated, no empty, `.` or `..` segment, no hidden segment.
pub fn is_inline_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 200
        && !path.bytes().any(|b| b < 0x20 || b == 0x7f)
        && path
            .split('/')
            .all(|seg| !seg.is_empty() && !seg.starts_with('.') && !seg.contains('\\'))
}

/// A Mach-O (thin either endianness, or fat) by its first four bytes.
pub fn is_macho(bytes: &[u8]) -> bool {
    matches!(
        bytes.get(..4),
        Some(
            [0xfe, 0xed, 0xfa, 0xce | 0xcf]
                | [0xce | 0xcf, 0xfa, 0xed, 0xfe]
                | [0xca, 0xfe, 0xba, 0xbe | 0xbf]
                | [0xbe | 0xbf, 0xba, 0xfe, 0xca]
        )
    )
}

fn carrier_of(kind: &str) -> Option<&'static str> {
    KINDS.iter().find(|(k, _)| *k == kind).map(|(_, c)| *c)
}

fn speaks(name: &str, range: &Range) -> bool {
    THIS_BUILD_SPEAKS
        .iter()
        .find(|(n, _)| *n == name)
        .is_some_and(|(_, have)| range.admits(*have))
}

fn unknown(report: &mut Report, extra: &Extra, prefix: &str) {
    for k in extra.keys() {
        report.refuse("unknown_field", format!("{prefix}{k}"));
    }
}

fn requires_token(token: &str) -> bool {
    if token == "gateway" {
        return true;
    }
    ["tcc:", "model:", "host:"].iter().any(|p| {
        token.strip_prefix(p).is_some_and(|rest| {
            !rest.is_empty()
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
    })
}

/// Validate one manifest. `files` answers for inline files; `mode` says whether `from` and `pending:` may appear.
pub fn validate(
    pack: &ExtensionPack,
    facts: &Facts,
    files: &dyn InlineFiles,
    mode: Mode,
) -> Report {
    let mut report = Report::default();
    check_top(pack, &mut report);
    let mut seen = BTreeSet::new();
    let mut inline_total = 0u64;
    if !facts.bundled_known {
        report
            .notes
            .push("the bundled catalog was not read: id collisions are not checked".into());
    }
    for c in &pack.components {
        if !seen.insert(c.id.as_str()) {
            report.refuse("component_duplicate", c.id.clone());
        }
        check_component(pack, c, facts, files, mode, &mut inline_total, &mut report);
    }
    if inline_total > INLINE_PACK_MAX {
        report.refuse("inline_pack_too_large", format!("{inline_total} bytes"));
    }
    report
}

fn check_top(p: &ExtensionPack, r: &mut Report) {
    unknown(r, &p.extra, "");
    if p.schema != SCHEMA {
        r.refuse("schema", None);
    }
    if !is_pack_id(&p.id) {
        r.refuse("id_invalid", None);
    }
    if BUILTIN_PACKS.contains(&p.id.as_str()) {
        r.refuse("id_collision", "pack".to_string());
    }
    for (name, value) in [("version", &p.version), ("min_gateway", &p.min_gateway)] {
        if parse_semver(value).is_none() {
            r.refuse("semver", name.to_string());
        }
    }
    if p.title.trim().is_empty() || p.title.chars().count() > TITLE_MAX {
        r.refuse("title", None);
    }
    if p.summary.trim().is_empty() || p.summary.chars().count() > SUMMARY_MAX {
        r.refuse("summary", None);
    }
    if p.license.trim().is_empty() {
        r.refuse("license", None);
    }
    if !CATEGORIES.contains(&p.category.as_str()) {
        r.refuse("category", None);
    }
    if !PUBLISHERS.contains(&p.publisher.as_str()) {
        r.refuse("publisher", None);
    }
    if !p.targets.iter().all(|t| TARGETS.contains(&t.as_str())) {
        r.refuse("targets", None);
    }
    for token in p.requires.iter().filter(|t| !requires_token(t)) {
        r.refuse("requires", token.clone());
    }
    for (name, range) in &p.contracts {
        if Range::parse(range).is_none() {
            r.refuse("range_invalid", name.clone());
        }
    }
    let perm = &p.permissions;
    unknown(r, &perm.extra, "permissions.");
    if !perm
        .capabilities
        .iter()
        .all(|c| CAPABILITIES.contains(&c.as_str()))
    {
        r.refuse("capability_unknown", None);
    }
    if !APPROVALS.contains(&perm.approval.as_str()) {
        r.refuse("approval", None);
    }
    if perm.model_load != "ask" {
        r.refuse("model_load", None);
    }
    for d in &p.depends {
        unknown(r, &d.extra, "depends.");
        if !is_pack_id(&d.id) || d.id == p.id {
            r.refuse("depends_id", d.id.clone());
        }
        if Range::parse(&d.range).is_none() {
            r.refuse("range_invalid", format!("depends.{}", d.id));
        }
    }
    unknown(r, &p.steps.extra, "steps.");
    for (phase, steps) in p.steps.phases() {
        for s in steps.iter().filter(|s| !STEPS.contains(&s.as_str())) {
            r.refuse("step_not_allowed", format!("{phase}:{s}"));
        }
    }
}

fn check_contract(p: &ExtensionPack, c: &Component, r: &mut Report) {
    if c.contract == "none" {
        if c.kind != "model" {
            r.refuse("contract_missing", c.id.clone());
        }
        return;
    }
    let (name, range_text) = c.contract.split_once(' ').unwrap_or((&c.contract, ""));
    if p.contracts.get(name).map(String::as_str) != Some(range_text) {
        r.refuse("contract_not_declared", c.id.clone());
    }
    if let Some(range) = Range::parse(range_text) {
        if !speaks(name, &range) {
            r.hold(
                &c.id,
                "contract_unsupported",
                format!("{name} not opened in this build"),
            );
        }
    }
}

fn check_component(
    p: &ExtensionPack,
    c: &Component,
    facts: &Facts,
    files: &dyn InlineFiles,
    mode: Mode,
    inline_total: &mut u64,
    r: &mut Report,
) {
    let cid = c.id.as_str();
    unknown(r, &c.extra, &format!("{cid}."));
    if !is_component_id(cid) {
        r.refuse("component_id", cid.to_string());
    }
    let Some(carrier) = carrier_of(&c.kind) else {
        r.refuse("kind_unknown", cid.to_string());
        return;
    };
    if c.carrier != carrier {
        r.refuse("carrier", cid.to_string());
    }
    if facts.bundled_ids.contains(cid) {
        if p.publisher == "local" {
            r.refuse("id_collision", cid.to_string());
        } else {
            r.notes.push(format!(
                "{cid}: also in today's bundled catalog (F1 moves it out of the bundle into this pack)"
            ));
        }
    }
    check_contract(p, c, r);
    if let Some((_, why)) = HELD_KINDS.iter().find(|(k, _)| *k == c.kind) {
        r.hold(cid, "held", *why);
    }
    if c.kind == "pi_extension" {
        if p.publisher == "local" {
            r.refuse("pi_extension_in_local_pack", cid.to_string());
        }
        match c.target.as_deref() {
            Some("pane") if !p.targets.iter().any(|t| t == "pane_hosts") => {
                r.refuse("target_undeclared", cid.to_string());
            }
            Some("pane") => {}
            Some("brain") => r.hold(cid, "held", "brain-side pi extensions held"),
            _ => r.refuse("target", cid.to_string()),
        }
    } else if c.target.is_some() {
        r.refuse("target", cid.to_string());
    }
    let audio_in = p.permissions.capabilities.iter().any(|x| x == "audio_in");
    if audio_in && matches!(c.kind.as_str(), "hardpoint" | "helper" | "engine") && !c.local_only() {
        r.refuse("audio_in_not_local_only", cid.to_string());
    }
    if c.kind == "voice" && !(c.consent.as_deref() == Some("required") && c.local_only()) {
        r.refuse("voice_consent", cid.to_string());
    }
    if c.consent.as_deref().is_some_and(|v| v != "required") {
        r.refuse("consent_form", cid.to_string());
    }
    if c.activate
        .as_deref()
        .is_some_and(|v| v != "manual" && v != "with_pack")
    {
        r.refuse("activate", cid.to_string());
    }
    if c.from.is_some() && mode == Mode::Record {
        r.refuse("from_in_record", cid.to_string());
    }
    match carrier {
        "asset" => check_asset(p, c, r),
        "tool-pack" => check_tool_pack(c, r),
        _ => {}
    }
    if is_component_id(cid) {
        check_files(c, carrier, files, inline_total, r);
    }
}

fn check_asset(p: &ExtensionPack, c: &Component, r: &mut Report) {
    let cid = c.id.as_str();
    if c.bytes.is_none() {
        r.refuse("asset_bytes", cid.to_string());
    }
    if c.sources.iter().any(|s| s.starts_with("reach:")) && c.blake3.is_none() {
        r.refuse("asset_blake3", cid.to_string());
    }
    if c.license.as_deref().is_none_or(|l| l.trim().is_empty()) {
        r.refuse("asset_license", cid.to_string());
    }
    if c.sources.is_empty() {
        r.refuse("asset_sources", cid.to_string());
    }
    for s in &c.sources {
        if let Some(rest) = s.strip_prefix("https://") {
            let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
            if host.is_empty() || host.contains('@') || s.bytes().any(|b| b <= 0x20 || b == 0x7f) {
                r.refuse("source_form", cid.to_string());
            } else if !p.permissions.fetch_hosts.iter().any(|h| h == host) {
                r.refuse("fetch_host_undeclared", format!("{cid}:{host}"));
            }
        } else if s != "reach:fleet" && s != "hf-cache" {
            r.refuse("source_form", cid.to_string());
        }
    }
    if let Some(b) = &c.blake3 {
        if !(is_digest(b, "blake3") || is_pending(b)) {
            r.refuse("hash_form", format!("{cid}.blake3"));
        }
    }
}

fn check_tool_pack(c: &Component, r: &mut Report) {
    let cid = c.id.as_str();
    let named = c.archive.as_deref().is_some_and(|a| {
        a.ends_with(".tar.gz")
            && !a.contains('/')
            && !a.contains('\\')
            && !a.starts_with('.')
            && !a.bytes().any(|b| b < 0x20 || b == 0x7f)
    });
    if !named {
        r.refuse("archive", cid.to_string());
    }
    match c.sha256.as_deref() {
        Some(h) if is_digest(h, "sha256") || is_pending(h) => {}
        _ => r.refuse("hash_form", format!("{cid}.sha256")),
    }
    if c.files.is_some() {
        r.refuse("files_on_tool_pack", cid.to_string());
    }
}

fn check_files(
    c: &Component,
    carrier: &str,
    files: &dyn InlineFiles,
    inline_total: &mut u64,
    r: &mut Report,
) {
    let cid = c.id.as_str();
    let listed = c.files.as_ref().filter(|f| !f.is_empty());
    if carrier != "tool-pack" && listed.is_none() {
        r.refuse("files_missing", cid.to_string());
    }
    for (path, hash) in listed.into_iter().flatten() {
        let subject = format!("{cid}/{path}");
        if !is_inline_path(path) {
            r.refuse("path_form", subject.clone());
            continue;
        }
        let stated = is_digest(hash, "sha256");
        if !(stated || is_pending(hash)) {
            r.refuse("hash_form", subject);
            continue;
        }
        if carrier != "inline" {
            continue;
        }
        match files.read(c, path) {
            Lookup::NotChecked => {}
            Lookup::Missing if stated => r.refuse("file_missing", subject),
            Lookup::Missing => r.notes.push(format!("{subject}: {hash}, not present yet")),
            Lookup::Unreadable(why) => r.refuse("file_unreadable", format!("{subject} ({why})")),
            Lookup::Bytes(bytes) => {
                *inline_total = inline_total.saturating_add(bytes.len() as u64);
                if bytes.len() as u64 > INLINE_FILE_MAX {
                    r.refuse("inline_file_too_large", subject.clone());
                }
                if is_macho(&bytes) {
                    r.refuse("inline_macho", subject.clone());
                }
                if stated && sha256_digest(&bytes) != *hash {
                    r.refuse("file_sha256_mismatch", subject);
                } else if stated {
                    r.notes.push(format!("{subject}: sha256 matches"));
                }
            }
        }
    }
}
