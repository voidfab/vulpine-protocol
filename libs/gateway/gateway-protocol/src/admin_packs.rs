//! Packs (plan): the Admin's
//! extension-pack messages. One read (`GetPacks`), one write family (`PacksOp`: refresh the index, plan an install,
//! enable, disable, update, rollback or remove, apply a plan with the typed `<id>@<version>` confirmation, cancel a
//! job) and the receipts read (`GetPackReceipts`), all answered by one reply kind, `Packs` ([`AdminPacks`]).
//!
//! The pack manager is not built yet: the gateway's stub answers every request with
//! [`AdminPacksAnswer::Unavailable`] (`packs_off` while `[packs] enabled = false`, `not_built` when it is on in a
//! build without the manager), so the Admin can ask and is told so honestly.
//!
//! Every answer is ids, versions, closed words, counts and ms: never a path, a URL (with or without a query), an
//! address or a fetch ticket. [`validate_admin_packs`] holds that before the socket's sanitizer is reached: a pack's
//! text refuses a slash, a backslash, `?`, `#`, `<`, `>`, `@` and any unbroken run longer than
//! [`PACK_TEXT_MAX_RUN`] characters (an iroh ticket or a base64 blob is one such run), and every other field is a
//! closed shape (an id, a semver, a contract name and its range's numbers, a bare host, a closed word). A range
//! travels as numbers, never as `>= 1.0, < 2`: the socket's sanitizer reads `<` and `>` as markup. Wire names never
//! contain "token".

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// The most pack rows one view carries (built-ins, first-party and local together).
pub const PACKS_MAX_ROWS: usize = 64;
/// The most components one pack row lists.
pub const PACK_COMPONENTS_MAX: usize = 32;
/// The most components one view lists across its rows: with the row and receipt bounds below, a full answer stays
/// inside the Admin socket's 8,192-node bound.
pub const PACK_VIEW_COMPONENTS_MAX: usize = 512;
/// The most jobs one view lists.
pub const PACK_JOBS_MAX: usize = 8;
/// The most receipts one answer carries (design §6: newest first, at most 64).
pub const PACK_RECEIPTS_MAX: usize = 64;
/// The most step rows one plan carries (its steps across its dependencies).
pub const PACK_STEPS_MAX: usize = 48;
/// The most step rows one receipt carries (one operation on one pack, a revert included).
pub const PACK_RECEIPT_STEPS_MAX: usize = 16;
/// The bound on every other list in an answer (capabilities, egress hosts, requires, depends, held, binds).
pub const PACK_LIST_MAX: usize = 32;
/// A pack title's and summary's bounds, in characters (extension-pack.v1 §4).
pub const PACK_TITLE_MAX: usize = 48;
pub const PACK_SUMMARY_MAX: usize = 200;
/// The longest unbroken run (no space) a title or summary may hold: a ticket or a blob is longer.
pub const PACK_TEXT_MAX_RUN: usize = 32;
/// A contract name's bound (`hardpoint.stt`, `tool-pack`).
pub const PACK_CONTRACT_MAX: usize = 48;
/// A contract name's dotted part's bound.
pub const PACK_CONTRACT_PART_MAX: usize = 24;
/// A bare host's bound.
pub const PACK_HOST_MAX: usize = 128;
/// A closed word's bound (a refusal, a step outcome, a tool-pack reason).
pub const PACK_WORD_MAX: usize = 48;
/// How long a plan may be applied (design §6: plans expire after 10 minutes).
pub const PACK_PLAN_TTL_MS: u64 = 600_000;

/// The Admin's browse groups (§3.2, extension_pack's `CATEGORIES`). A minor revision may add one.
pub const PACK_CATEGORIES: [&str; 9] = [
    "speech", "voice", "tools", "house", "ops", "brain", "skills", "looks", "avatars",
];
/// A component's kind (§3.1, extension_pack's `KINDS`).
pub const PACK_COMPONENT_KINDS: [&str; 15] = [
    "tool",
    "helper",
    "engine",
    "hardpoint",
    "hook_consumer",
    "skill",
    "mcp_server",
    "panel",
    "persona",
    "model",
    "voice",
    "avatar",
    "look",
    "pi_extension",
    "herdr_plugin",
];
/// A pack row's `state` .
pub const PACK_STATES: [&str; 7] = [
    "available",
    "installed",
    "enabled",
    "held",
    "update_available",
    "revoked",
    "pending_host",
];
/// A component's `state`.
pub const PACK_COMPONENT_STATES: [&str; 5] =
    ["available", "installed", "enabled", "held", "pending_host"];
/// The closed step set (§5.2, extension_pack's `STEPS`). No pack-supplied script runs at any step.
pub const PACK_STEPS: [&str; 14] = [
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
/// Capabilities plus `audio_in` and `audio_out` (extension_pack's `CAPABILITIES`).
pub const PACK_CAPABILITIES: [&str; 10] = [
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
/// A pack's `approval` (extension_pack's `APPROVALS`).
pub const PACK_APPROVALS: [&str; 3] = ["free", "confirm_before_write", "always_ask"];
/// A job's `phase`: queued, one of [`PACK_STEPS`], or how it ended.
pub const PACK_JOB_END_PHASES: [&str; 4] = ["queued", "done", "failed", "cancelled"];
/// A receipt step's `outcome`.
pub const PACK_STEP_OUTCOMES: [&str; 3] = ["ok", "skipped", "refused"];
/// A receipt's `outcome` (§5.3: an update whose enable failed is `reverted`).
pub const PACK_RECEIPT_OUTCOMES: [&str; 5] = ["ok", "refused", "failed", "reverted", "cancelled"];
/// Which door asked: the Admin, the CLI over the admin socket, or the gateway itself (a revoked version disabling).
pub const PACK_DOORS: [&str; 3] = ["admin", "cli", "gateway"];
/// Why the packs are not served: `packs_off` (`[packs] enabled = false`, the default) or `not_built` (on, in a build
/// without the pack manager).
pub const PACK_UNAVAILABLE_REASONS: [&str; 2] = ["packs_off", "not_built"];
/// Why a request changed nothing.
pub const PACK_REFUSALS: [&str; 17] = [
    "owner_local_only",
    "bad_request",
    "unknown_pack",
    "unknown_version",
    "unknown_plan",
    "plan_expired",
    "plan_stale",
    "confirm_mismatch",
    "unknown_job",
    "not_removable",
    "index_unavailable",
    "index_unreachable",
    "index_unsigned",
    "index_signature_invalid",
    "index_stale",
    "index_invalid",
    "busy",
];

/// Who publishes a pack . `built_in` is only ever synthesized by the gateway.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminPackPublisher {
    BuiltIn,
    FirstParty,
    Local,
}

/// What a plan is for . Install and enable never bind.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminPackAction {
    Install,
    Enable,
    Disable,
    Update,
    Rollback,
    Remove,
}

impl AdminPackAction {
    pub fn word(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Enable => "enable",
            Self::Disable => "disable",
            Self::Update => "update",
            Self::Rollback => "rollback",
            Self::Remove => "remove",
        }
    }
}

/// The write family (`AdminRequest::PacksOp`). Loopback only and write class on every shell.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "op", rename_all = "snake_case")]
#[ts(export)]
pub enum AdminPacksOp {
    /// Fetch and verify the signed index (egress, so a write).
    Refresh,
    /// Change nothing; answer the plan card for `id` (at `version`, else the newest the index lists).
    Plan {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        version: Option<String>,
        action: AdminPackAction,
    },
    /// Run a plan this gateway answered within [`PACK_PLAN_TTL_MS`]; `confirm` is the `<id>@<version>` the user typed.
    Apply { plan_id: String, confirm: String },
    /// Stop a job's fetch; its staged bytes are retired.
    Cancel { job_id: String },
}

/// One component of a pack row.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPackComponent {
    /// The component's id (`^[a-z0-9][a-z0-9._-]{0,63}$`).
    pub id: String,
    /// One of [`PACK_COMPONENT_KINDS`].
    pub kind: String,
    /// The contract it speaks (`hardpoint.stt`).
    pub contract: String,
    /// The range's floor, `major.minor` (`1.0` of `>= 1.0, < 2`).
    pub at_least: String,
    /// The range's ceiling major, exclusive (`2` of `>= 1.0, < 2`).
    pub below: u32,
    /// One of [`PACK_COMPONENT_STATES`].
    pub state: String,
    /// Why it is `held`, a closed word (`contract_unsupported`, `no_look_contract`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
}

/// One pack in the Packs section.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPackRow {
    /// `^[a-z][a-z0-9-]{1,47}$`.
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub summary: Option<String>,
    /// One of [`PACK_CATEGORIES`]; absent for the built-in `core` pack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub category: Option<String>,
    pub publisher: AdminPackPublisher,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub installed_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub available_version: Option<String>,
    /// One of [`PACK_STATES`].
    pub state: String,
    pub components: Vec<AdminPackComponent>,
    /// Each one of [`PACK_CAPABILITIES`].
    pub capabilities: Vec<String>,
    /// Runtime hosts it may reach, bare names (never a URL).
    pub egress: Vec<String>,
    /// One of [`PACK_APPROVALS`].
    pub approval: String,
    pub bytes: AdminDecimalU64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub memory_peak_mb: Option<u32>,
    /// Contract names it speaks at a deprecated version.
    pub deprecated_contracts: Vec<String>,
    /// The last receipt's outcome (one of [`PACK_RECEIPT_OUTCOMES`]) and time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_outcome: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_receipt_at_ms: Option<AdminDecimalU64>,
}

/// The signed index the view was read from.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPackIndex {
    /// The release channel, a closed word (`stable`).
    pub channel: String,
    pub generated_at_ms: AdminDecimalU64,
    /// The signing key's name (`vulpine-tools-2026`), never its bytes.
    pub signer: String,
    pub fresh: bool,
}

/// A running or finished job (an apply, a refresh).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPackJob {
    /// `[A-Za-z0-9-]{1,64}`.
    pub job_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pack: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub action: Option<AdminPackAction>,
    /// `queued`, one of [`PACK_STEPS`], `done`, `failed` or `cancelled`.
    pub phase: String,
    pub done_bytes: AdminDecimalU64,
    pub total_bytes: AdminDecimalU64,
    pub ms: u32,
    /// For `failed`, a closed word.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
}

/// A pack another one needs, installed first in the same plan.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPackRef {
    pub id: String,
    pub version: String,
}

/// A component installed as `held`, and why.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPackHeld {
    pub component: String,
    /// A closed word.
    pub reason: String,
}

/// The plan card: what applying would do. Nothing changed yet.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPackPlan {
    /// `[A-Za-z0-9-]{1,64}`, one use.
    pub plan_id: String,
    /// The record's sha256, lowercase hex.
    pub digest: String,
    pub pack: String,
    pub version: String,
    pub action: AdminPackAction,
    /// What the user types to confirm: `<id>@<version>`.
    pub confirm: String,
    /// Each one of [`PACK_STEPS`], in order.
    pub steps: Vec<String>,
    pub depends: Vec<AdminPackRef>,
    pub bytes: AdminDecimalU64,
    pub files: u32,
    pub capabilities_added: Vec<String>,
    pub egress_added: Vec<String>,
    pub approval: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub memory_peak_mb: Option<u32>,
    /// Tool-pack.v1's tokens: `gateway`, `tcc:<grant>`, `model:<id>`, `host:<name>`.
    pub requires: Vec<String>,
    pub held: Vec<AdminPackHeld>,
    /// Loadouts that bind one of its components (a remove's unbind is its own plan).
    pub binds_affected: Vec<String>,
    /// The apply waits for an idle gateway (`swap`).
    pub needs_idle: bool,
    pub expires_at_ms: AdminDecimalU64,
}

/// One step of a receipt.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPackReceiptStep {
    /// One of [`PACK_STEPS`].
    pub step: String,
    /// One of [`PACK_STEP_OUTCOMES`].
    pub outcome: String,
    /// For `refused`, a closed word.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    pub ms: u32,
}

/// One operation's receipt line .
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPackReceipt {
    pub receipt_id: String,
    pub action: AdminPackAction,
    pub pack: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub from_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub to_version: Option<String>,
    /// One of [`PACK_DOORS`].
    pub door: String,
    pub steps: Vec<AdminPackReceiptStep>,
    /// One of [`PACK_RECEIPT_OUTCOMES`].
    pub outcome: String,
    pub held: Vec<AdminPackHeld>,
    pub at_ms: AdminDecimalU64,
}

/// What a packs request got.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum AdminPacksAnswer {
    /// `GetPacks`: the rows, the index they came from, the jobs.
    View {
        packs: Vec<AdminPackRow>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        index: Option<AdminPackIndex>,
        jobs: Vec<AdminPackJob>,
    },
    /// `PacksOp::Plan`.
    Plan { plan: Box<AdminPackPlan> },
    /// `PacksOp::{Refresh, Apply, Cancel}`.
    Job { job: AdminPackJob },
    /// `GetPackReceipts`, newest first.
    Receipts { receipts: Vec<AdminPackReceipt> },
    /// No pack manager serves: one of [`PACK_UNAVAILABLE_REASONS`].
    Unavailable { reason: String },
    /// Nothing changed: one of [`PACK_REFUSALS`].
    Refused { reason: String },
}

/// The one reply kind (`AdminResponse::Packs`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPacks {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    pub answer: AdminPacksAnswer,
}

/// `^[a-z][a-z0-9-]{1,47}$` (extension-pack.v1's pack id).
pub fn pack_id_ok(id: &str) -> bool {
    let b = id.as_bytes();
    (2..=48).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b[1..]
            .iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// `^[a-z0-9][a-z0-9._-]{0,63}$` (extension-pack.v1's component id).
pub fn pack_component_id_ok(id: &str) -> bool {
    let b = id.as_bytes();
    (1..=64).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"._-".contains(c))
}

/// Semver `x.y.z`, digits only, no leading zero.
pub fn pack_version_ok(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    version.len() <= 32
        && parts.len() == 3
        && parts.iter().all(|part| {
            !part.is_empty()
                && part.bytes().all(|b| b.is_ascii_digit())
                && (*part == "0" || !part.starts_with('0'))
        })
}

/// A plan, job or receipt id: 1 to 64 of `[A-Za-z0-9-]`.
pub fn pack_handle_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

/// A closed word: `^[a-z][a-z0-9_]{0,47}$`.
pub fn pack_word_ok(word: &str) -> bool {
    let b = word.as_bytes();
    (1..=PACK_WORD_MAX).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
}

/// A contract name: `^[a-z][a-z0-9.-]{0,47}$` (`hardpoint.stt`, `tool-pack`, `pi`), each dotted part at most
/// [`PACK_CONTRACT_PART_MAX`] characters (`voice-profile-manifest` is the longest named today; a ticket is longer).
pub fn pack_contract_ok(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= PACK_CONTRACT_MAX
        && text.as_bytes()[0].is_ascii_lowercase()
        && text
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b".-".contains(&c))
        && text
            .split('.')
            .all(|part| !part.is_empty() && part.len() <= PACK_CONTRACT_PART_MAX)
}

/// A range's floor `major.minor` below its ceiling major (`1.0` below `2`).
pub fn pack_range_ok(at_least: &str, below: u32) -> bool {
    let number = |part: &str| {
        (!part.is_empty()
            && part.len() <= 6
            && part.bytes().all(|b| b.is_ascii_digit())
            && (part == "0" || !part.starts_with('0')))
        .then(|| part.parse::<u32>().ok())
        .flatten()
    };
    at_least.split_once('.').is_some_and(|(major, minor)| {
        number(minor).is_some() && number(major).is_some_and(|major| below > major)
    })
}

/// A bare host name or address: no scheme, port, path, query or user (`api.example.org`), each label at most 63
/// characters (DNS's rule; a ticket is one longer run).
pub fn pack_host_ok(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= PACK_HOST_MAX
        && host != "."
        && host != ".."
        && !host.contains("..")
        && !host.starts_with('-')
        && !host.ends_with('-')
        && host
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b".-:".contains(&c))
        && host.split(['.', ':']).all(|label| label.len() <= 63)
}

/// A requires token: `gateway`, `tcc:<grant>`, `model:<id>`, `host:<name>` (tool-pack.v1).
pub fn pack_requires_ok(token: &str) -> bool {
    token == "gateway"
        || ["tcc:", "model:", "host:"].iter().any(|prefix| {
            token.strip_prefix(prefix).is_some_and(|rest| {
                !rest.is_empty()
                    && rest.len() <= 64
                    && rest != "."
                    && rest != ".."
                    && !rest.contains("..")
                    && rest
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            })
        })
}

/// A title or summary: plain words within `max` characters. No path, URL, query, fragment, markup, mail address or
/// unbroken run longer than [`PACK_TEXT_MAX_RUN`] (a ticket, a key, a blob).
pub fn pack_text_ok(text: &str, max: usize) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= max
        && !text.chars().any(|c| {
            c.is_control()
                || crate::panel_card::is_bidi_control(c)
                || matches!(c, '/' | '\\' | '?' | '#' | '<' | '>' | '@')
        })
        && text
            .split(' ')
            .all(|run| run.chars().count() <= PACK_TEXT_MAX_RUN)
}

/// The `<id>@<version>` a user types to confirm an apply.
pub fn pack_confirm_ok(confirm: &str) -> bool {
    confirm
        .split_once('@')
        .is_some_and(|(id, version)| pack_id_ok(id) && pack_version_ok(version))
}

fn all<T>(items: &[T], max: usize, ok: impl Fn(&T) -> bool) -> bool {
    items.len() <= max && items.iter().all(ok)
}

fn closed(word: &str, words: &[&str]) -> bool {
    words.contains(&word)
}

fn opt(value: Option<&str>, ok: impl Fn(&str) -> bool) -> bool {
    value.is_none_or(ok)
}

/// A packs request's bounds, held by the Admin before the socket and by the gateway on receipt. `Err` names the
/// field.
pub fn validate_packs_op(op: &AdminPacksOp) -> Result<(), &'static str> {
    match op {
        AdminPacksOp::Refresh => Ok(()),
        AdminPacksOp::Plan { id, version, .. } => {
            if !pack_id_ok(id) {
                return Err("id");
            }
            if !opt(version.as_deref(), pack_version_ok) {
                return Err("version");
            }
            Ok(())
        }
        AdminPacksOp::Apply { plan_id, confirm } => {
            if !pack_handle_ok(plan_id) {
                return Err("plan_id");
            }
            if !pack_confirm_ok(confirm) {
                return Err("confirm");
            }
            Ok(())
        }
        AdminPacksOp::Cancel { job_id } => {
            if pack_handle_ok(job_id) {
                Ok(())
            } else {
                Err("job_id")
            }
        }
    }
}

/// `GetPacks`' bounds: a category is one of [`PACK_CATEGORIES`].
pub fn validate_get_packs(category: Option<&str>) -> Result<(), &'static str> {
    if opt(category, |c| closed(c, &PACK_CATEGORIES)) {
        Ok(())
    } else {
        Err("category")
    }
}

/// `GetPackReceipts`' bounds: a pack id, and 1 to [`PACK_RECEIPTS_MAX`] receipts.
pub fn validate_get_pack_receipts(id: Option<&str>, limit: u32) -> Result<(), &'static str> {
    if !opt(id, pack_id_ok) {
        return Err("id");
    }
    if limit == 0 || limit as usize > PACK_RECEIPTS_MAX {
        return Err("limit");
    }
    Ok(())
}

fn held_ok(held: &AdminPackHeld) -> bool {
    pack_component_id_ok(&held.component) && pack_word_ok(&held.reason)
}

fn component_ok(component: &AdminPackComponent) -> bool {
    pack_component_id_ok(&component.id)
        && closed(&component.kind, &PACK_COMPONENT_KINDS)
        && pack_contract_ok(&component.contract)
        && pack_range_ok(&component.at_least, component.below)
        && closed(&component.state, &PACK_COMPONENT_STATES)
        && opt(component.reason.as_deref(), pack_word_ok)
}

fn row_ok(row: &AdminPackRow) -> Result<(), &'static str> {
    if !pack_id_ok(&row.id) {
        return Err("packs.id");
    }
    if !pack_text_ok(&row.title, PACK_TITLE_MAX) {
        return Err("packs.title");
    }
    if !opt(row.summary.as_deref(), |s| {
        pack_text_ok(s, PACK_SUMMARY_MAX)
    }) {
        return Err("packs.summary");
    }
    if !opt(row.category.as_deref(), |c| closed(c, &PACK_CATEGORIES)) {
        return Err("packs.category");
    }
    if !opt(row.installed_version.as_deref(), pack_version_ok)
        || !opt(row.available_version.as_deref(), pack_version_ok)
    {
        return Err("packs.version");
    }
    if !closed(&row.state, &PACK_STATES) {
        return Err("packs.state");
    }
    if !all(&row.components, PACK_COMPONENTS_MAX, component_ok) {
        return Err("packs.components");
    }
    if !all(&row.capabilities, PACK_LIST_MAX, |c| {
        closed(c, &PACK_CAPABILITIES)
    }) {
        return Err("packs.capabilities");
    }
    if !all(&row.egress, PACK_LIST_MAX, |h| pack_host_ok(h)) {
        return Err("packs.egress");
    }
    if !closed(&row.approval, &PACK_APPROVALS) {
        return Err("packs.approval");
    }
    if !all(&row.deprecated_contracts, PACK_LIST_MAX, |c| {
        pack_contract_ok(c)
    }) {
        return Err("packs.deprecated_contracts");
    }
    if !opt(row.last_outcome.as_deref(), |o| {
        closed(o, &PACK_RECEIPT_OUTCOMES)
    }) {
        return Err("packs.last_outcome");
    }
    Ok(())
}

fn job_ok(job: &AdminPackJob) -> bool {
    pack_handle_ok(&job.job_id)
        && opt(job.pack.as_deref(), pack_id_ok)
        && (closed(&job.phase, &PACK_JOB_END_PHASES) || closed(&job.phase, &PACK_STEPS))
        && job.done_bytes <= job.total_bytes
        && opt(job.reason.as_deref(), pack_word_ok)
}

fn index_ok(index: &AdminPackIndex) -> bool {
    pack_word_ok(&index.channel) && pack_component_id_ok(&index.signer)
}

fn plan_ok(plan: &AdminPackPlan) -> Result<(), &'static str> {
    if !pack_handle_ok(&plan.plan_id) {
        return Err("plan.plan_id");
    }
    if plan.digest.len() != 64
        || !plan
            .digest
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err("plan.digest");
    }
    if !pack_id_ok(&plan.pack) || !pack_version_ok(&plan.version) {
        return Err("plan.pack");
    }
    if plan.confirm != format!("{}@{}", plan.pack, plan.version) {
        return Err("plan.confirm");
    }
    if !all(&plan.steps, PACK_STEPS_MAX, |s| closed(s, &PACK_STEPS)) {
        return Err("plan.steps");
    }
    if !all(&plan.depends, PACK_LIST_MAX, |d| {
        pack_id_ok(&d.id) && pack_version_ok(&d.version)
    }) {
        return Err("plan.depends");
    }
    if !all(&plan.capabilities_added, PACK_LIST_MAX, |c| {
        closed(c, &PACK_CAPABILITIES)
    }) {
        return Err("plan.capabilities_added");
    }
    if !all(&plan.egress_added, PACK_LIST_MAX, |h| pack_host_ok(h)) {
        return Err("plan.egress_added");
    }
    if !closed(&plan.approval, &PACK_APPROVALS) {
        return Err("plan.approval");
    }
    if !all(&plan.requires, PACK_LIST_MAX, |r| pack_requires_ok(r)) {
        return Err("plan.requires");
    }
    if !all(&plan.held, PACK_LIST_MAX, held_ok) {
        return Err("plan.held");
    }
    if !all(&plan.binds_affected, PACK_LIST_MAX, |b| {
        pack_component_id_ok(b)
    }) {
        return Err("plan.binds_affected");
    }
    Ok(())
}

fn receipt_ok(receipt: &AdminPackReceipt) -> bool {
    pack_handle_ok(&receipt.receipt_id)
        && pack_id_ok(&receipt.pack)
        && opt(receipt.from_version.as_deref(), pack_version_ok)
        && opt(receipt.to_version.as_deref(), pack_version_ok)
        && closed(&receipt.door, &PACK_DOORS)
        && all(&receipt.steps, PACK_RECEIPT_STEPS_MAX, |step| {
            closed(&step.step, &PACK_STEPS)
                && closed(&step.outcome, &PACK_STEP_OUTCOMES)
                && opt(step.reason.as_deref(), pack_word_ok)
                && (step.outcome == "refused") == step.reason.is_some()
        })
        && closed(&receipt.outcome, &PACK_RECEIPT_OUTCOMES)
        && all(&receipt.held, PACK_LIST_MAX, held_ok)
}

/// The answer's bounds, as the Admin and the gateway's response validator hold them. `Err` names the field.
pub fn validate_admin_packs(packs: &AdminPacks) -> Result<(), &'static str> {
    if packs.protocol_version != crate::ADMIN_PROTOCOL_VERSION {
        return Err("protocol_version");
    }
    match &packs.answer {
        AdminPacksAnswer::View { packs, index, jobs } => {
            if packs.len() > PACKS_MAX_ROWS {
                return Err("packs");
            }
            for row in packs {
                row_ok(row)?;
            }
            if packs.iter().map(|row| row.components.len()).sum::<usize>()
                > PACK_VIEW_COMPONENTS_MAX
            {
                return Err("packs.components");
            }
            if !index.as_ref().is_none_or(index_ok) {
                return Err("index");
            }
            if !all(jobs, PACK_JOBS_MAX, job_ok) {
                return Err("jobs");
            }
        }
        AdminPacksAnswer::Plan { plan } => plan_ok(plan)?,
        AdminPacksAnswer::Job { job } => {
            if !job_ok(job) {
                return Err("job");
            }
        }
        AdminPacksAnswer::Receipts { receipts } => {
            if !all(receipts, PACK_RECEIPTS_MAX, receipt_ok) {
                return Err("receipts");
            }
        }
        AdminPacksAnswer::Unavailable { reason } => {
            if !closed(reason, &PACK_UNAVAILABLE_REASONS) {
                return Err("reason");
            }
        }
        AdminPacksAnswer::Refused { reason } => {
            if !closed(reason, &PACK_REFUSALS) {
                return Err("reason");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "admin_packs_tests.rs"]
mod tests;
