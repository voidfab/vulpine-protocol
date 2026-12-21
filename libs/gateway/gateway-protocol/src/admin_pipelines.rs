//! (split of lib.rs): the Admin's Pipelines snapshot types, moved out of `lib.rs` unchanged.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::*;

/// The herdr pipelines the brain drives (a tool's vet batches, a
/// build-and-review run), as the Admin's Pipelines section shows them. The
/// gateway reads the pipeline record files (`fox9.pipeline/v1`) on its own
/// host when asked: the private checkout's at the top of the pipelines folder,
/// a second repository's in its `<repo>/` subfolder. Read-only and bounded;
/// closed words, counts and short names only: never the task, a stage's
/// mission, a summary or a dispute's text.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPipelinesSnapshot {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// `ok | absent | unreadable`: the pipelines folder as the read found it.
    pub store: String,
    /// The section's toggle as the request carried it.
    pub include_closed: bool,
    /// Records read, open and closed, before the toggle and the cut.
    pub records: u32,
    /// Closed records left out because the toggle is off.
    pub closed_hidden: u32,
    /// Files refused: torn, oversized, or a word outside the closed sets.
    pub files_rejected: u32,
    /// Newest first by update time; at most 50.
    pub pipelines: Vec<AdminPipelineRow>,
}

/// One pipeline record, as closed words.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPipelineRow {
    /// The record's key: `sample-tool/vet-batch-1`, or the plain slug for a
    /// pipeline in the private checkout (at most 80 characters).
    pub name: String,
    /// The repository's folder name; absent for the private checkout.
    pub repo: Option<String>,
    /// The fleet host the stages run on (`local`, `laptop`).
    pub host: String,
    /// The 1-based current stage, of `of`.
    pub stage: u32,
    pub of: u32,
    /// The current stage's role: `build | review | test | fix`.
    pub role: Option<String>,
    /// The current stage's status: `pending | running | done | blocked | incomplete`.
    pub status: Option<String>,
    /// `DONE | BLOCKED | PARTIAL` once settled.
    pub outcome: Option<String>,
    /// `abandoned | done` once the operator closed it.
    pub closed: Option<String>,
    /// `liveness == "stale"`: open, its current stage
    /// has no report, and no pane the record names is alive on its host.
    /// Kept beside `liveness` so an Admin built before still marks it.
    pub stale: bool,
    /// Stages whose report of done was disputed.
    pub disputed: u32,
    /// `herdr --version` on the host when its current stage started there.
    pub herdr_version: Option<String>,
    /// When the record file last changed.
    pub updated_at_ms: AdminDecimalU64,
    /// Whether the open record's agent is alive, from the
    /// fleet probe's herdr agents on the stage's host (read-only; the
    /// gateway runs no ssh of its own): `running` (a pane the record names
    /// is listed), `reported` (no live pane, but the current stage filed its
    /// report), `stale` (no report and the pane is gone), `unknown` (the
    /// host's herdr list is unread, unreachable or older than the stage).
    /// Absent on a settled or closed record.
    #[serde(default)]
    pub liveness: Option<String>,
    /// The live pane (`w12:p1`) when `liveness` is `running`; shown in
    /// the Admin, never spoken.
    #[serde(default)]
    pub pane: Option<String>,
    /// Whole minutes since the current stage started; open records only.
    #[serde(default)]
    pub stage_min: Option<u32>,
    /// Herdr's own word for the agent in the pane the
    /// record names (the one `pane`/`liveness` would pick), from the same
    /// fleet probe: `working | idle | done | blocked` while the pane is
    /// listed, `gone` when the host's list is read and names none of the
    /// record's panes, `unknown` when the list is unread. So "pane alive,
    /// agent done, not collected" reads `running` + `done`. Absent on a
    /// record the operator closed, and from a gateway that predates it.
    #[serde(default)]
    pub agent_status: Option<String>,
    /// The record's `panes_closed`: how many finished
    /// stages' panes the pipeline closed once it resolved or was closed.
    /// Absent before the sweep ran.
    #[serde(default)]
    pub panes_closed: Option<u32>,
    /// One entry per stage, in order: its role, status, and the
    /// dispute (a disputed done) or note (an unverified one) the record
    /// keeps, each at most 120 characters, one line, never the mission, the
    /// task or the summary. Empty from a gateway that predates it.
    #[serde(default)]
    pub stages: Vec<AdminPipelineStage>,
    /// The record's acceptance contract
    /// as counts (`acceptance_contract`): how many files must change,
    /// how many commands must pass, and whether every stage judged against
    /// it ended `done_verified`. Never the paths or the commands. Absent
    /// when the dispatch call gave no contract, and from a gateway that
    /// predates it.
    #[serde(default)]
    pub acceptance: Option<AdminPipelineAcceptance>,
    /// How many stages the stall rule ended (the
    /// agent done or gone with no report after the record's stall
    /// minutes), so the Admin filters stalled pipelines without reading the
    /// note text. Absent when none stalled, and from an older gateway.
    #[serde(default)]
    pub stalled: Option<u32>,
    /// The route the current stage's fleet host was
    /// dialed by (stage `route`): `lan` or `fallback` and the ssh
    /// alias. Absent on a local stage, a stage started before, and from
    /// an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub route: Option<AdminPipelineRoute>,
    /// (`last_event`): the record's newest stage
    /// event, so a stalled stage shows its last movement. Absent on a record
    /// written before events, and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_event: Option<AdminStageEvent>,
    /// The newest stage's acceptance-contract states
    /// as counts (stage `contract`): how many files and commands
    /// passed of how many the contract lists (`listed` and `not_run` count
    /// in the total only), for the Admin's "2/2 files, 1/3 commands".
    /// Never the paths or the commands. Absent with no stage contract, and
    /// from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub contract: Option<AdminContractCounts>,
    /// How many evidence lines the newest stage's report carried (
    /// stage `evidence`, at most 40); never the lines. Absent when no stage
    /// carries evidence, and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub evidence_lines: Option<u32>,
    /// The record's `unfenced_reports` (reports
    /// that settled a fenced stage with no fence, the time-rule fallback),
    /// so the fallback's removal is measured where the owner looks. Absent when
    /// none, and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub unfenced_reports: Option<u32>,
    /// The record's `prose_verdicts` (review
    /// verdicts read from the VERDICT: token in prose), beside
    /// `unfenced_reports`. Absent when none, and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub prose_verdicts: Option<u32>,
    /// (cadence): the call's fallback agent kinds, in order (one
    /// or two of `pi | codex | claude | opencode`). Absent with none, and
    /// from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub fallback_kinds: Option<Vec<String>>,
    /// (report-now): the minutes a stage at its stall limit with a
    /// live pane gets to answer the report-now prompt (0 to 60; 0 = no
    /// prompt). Absent when the record names none (the host default), and
    /// from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub report_grace_minutes: Option<u32>,
    /// The current stage's stage-verdict action in
    /// SHADOW (the brain's verdictShadow.ts, question pack): `today`
    /// (the stall rule as it stands) or `needs_you` (a question on its
    /// screen or a startup dialog holds it). Nothing routes on it; the Admin
    /// shows it dimmed with the word "shadow". Absent when the stage carries
    /// none, and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub verdict_shadow: Option<String>,
}

/// A stage's acceptance-contract states, as counts.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminContractCounts {
    /// Files the stage's contract found `passed`.
    pub files_passed: u32,
    /// Files the contract lists (at most 20).
    pub files_total: u32,
    /// Commands the stage's contract found `passed`.
    pub commands_passed: u32,
    /// Commands the contract lists (at most 10).
    pub commands_total: u32,
}

/// How a fleet stage's host was reached.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPipelineRoute {
    /// `lan | fallback`.
    pub via: String,
    /// The ssh alias dialed (any user dropped), at most 64 printable bytes.
    pub alias: String,
}

/// A pipeline record's newest event (pipeline-run.ts `PipelineEvent`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminStageEvent {
    /// `stage | outcome | closed`.
    pub kind: String,
    /// When, as the record wrote it (ISO 8601, at most 40 characters).
    pub at: String,
    /// The event's one line, when it carries one (/// a kept pane, `kept pane w3:p1: last pane of its workspace`), so the
    /// Admin's last-event line says why a pane is still open. One line of at
    /// most 120 characters, the Admin's prose rule applied. Absent with no
    /// note, and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub note: Option<String>,
}

/// A pipeline's acceptance contract, as counts.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPipelineAcceptance {
    /// Files the contract asks the branch to change (at most 20).
    pub files: u32,
    /// Commands the contract asks to pass (at most 10).
    pub commands: u32,
    /// Every stage that carries the contract ended `done_verified`.
    pub met: bool,
}

/// One stage of a pipeline row.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPipelineStage {
    /// `build | review | test | fix`.
    pub role: String,
    /// `pending | running | done | blocked | incomplete`.
    pub status: String,
    /// Why a done stage was disputed (at most 120 characters).
    #[serde(default)]
    pub dispute: Option<String>,
    /// Why a done stage is unverified, or a review's missing verdict (at
    /// most 120 characters).
    #[serde(default)]
    pub note: Option<String>,
    /// The agent kind the stage launched with (
    /// pins `kind` to the one that started): `pi | codex | claude |
    /// opencode`. Absent on another word, and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub agent: Option<String>,
    /// The path the stage's report took (
    /// `carrier`): `mcp` (the agent called the tool), `stop-hook` (the
    /// harness's Stop hook, a REPORT: line or the fallback), `hook-spool`
    /// (advance read a REPORT: line from the spool). Absent for a pi
    /// report, a stage with no report, and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub carrier: Option<String>,
    /// How the stage's start was proven:
    /// `proven | landed | submitted | unknown`. Absent on a stage the
    /// brain's own then-steps started, and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub start: Option<String>,
    /// What held the stall rule at the last advance
    /// (`held.by`): `subagents | shells | background | open_menu |
    /// screen_moving | maintenance`, or `startup_dialog` (a start
    /// herdr answered `agent_not_ready`); never its detail. Absent when
    /// nothing held it, and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub held_by: Option<String>,
    /// Which signal ended a stalled stage: `turn_end`
    /// (the pane's turn token; stored as `token`, which the Admin socket's
    /// sanitizer would blank) or `transcript` (`stalled.signal`,
    /// the pane's own signal), or `time` (the stall rule's minutes). Absent on
    /// a stage the stall rule did not end, and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub stall_signal: Option<String>,
    /// (cadence): the kinds the last start passed over and why
    /// (`quota | unavailable`); never the detail. At most three. Absent
    /// when none was, and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub kind_skipped: Option<Vec<AdminKindSkipped>>,
    /// The reports advance last set aside because
    /// they carried another start's fence. Absent when none, and from an
    /// older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub fence_refused: Option<u32>,
    /// (report-now): the one "report now" prompt advance sent this
    /// start: when, and whether herdr took it. Absent when none went, and
    /// from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub report_now: Option<AdminReportNow>,
    /// (NOT DONE): `kinds`, the stage's start order (its own
    /// kind or per-stage list, then the call's fallbacks): two or three
    /// agent kinds, distinct. Absent with one kind, when any word is outside
    /// the kinds, and from an older gateway. Appended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub kinds: Option<Vec<String>>,
}

/// (cadence): one agent kind a stage's start passed over.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminKindSkipped {
    /// `pi | codex | claude | opencode`.
    pub kind: String,
    /// `quota` (over its quota) or `unavailable` (the start named an
    /// availability failure).
    pub why: String,
}

/// (report-now): the report-now prompt a stage was sent.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminReportNow {
    /// When it went (ISO 8601, at most 40 characters).
    pub at: String,
    /// Herdr took the prompt.
    pub delivered: bool,
}
