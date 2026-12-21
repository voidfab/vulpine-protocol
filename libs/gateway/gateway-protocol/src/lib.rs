//! vulpine-protocol — the wire types every Vulpine component shares: the frontend ↔ gateway frames, the Admin
//! requests and projections, and the decision.v1 types. TypeScript bindings are generated from these (`just
//! protocol-generate`, ts-rs) into libs/gateway/gateway-protocol-ts, which the frontends import.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

/// Protocol 5 requires owner admission and installed interaction-mode receipts,
/// while preserving feature-negotiated presence, procedures, mood, chips and state.
pub const PROTOCOL_VERSION: u32 = 5;
/// Optional feature negotiation never relaxes the mandatory owner/mode contract.
/// Peers predating protocol 5 cannot satisfy that admission contract.
pub const MIN_PROTOCOL_VERSION: u32 = 5;
/// The frontend protocol version under the vulpine name (folded in from the retired a gateway crate
/// re-export).
pub const VERSION: u32 = PROTOCOL_VERSION;
/// The oldest frontend protocol version still accepted, under the vulpine name.
pub const MIN_VERSION: u32 = MIN_PROTOCOL_VERSION;

// The accepted range is never empty: a build that raises MIN_VERSION past VERSION fails here, not at a handshake.
const _: () = assert!(MIN_VERSION <= VERSION);
pub const ADMIN_PROTOCOL_VERSION: u32 = 6;
mod admin_decision_pick;
pub mod offered; // the offered-controls tables, generated into libs/gateway/gateway-protocol-ts/src/wire.ts.
pub use admin_decision_pick::AdminDecisionShadowPick;
mod shortest_f32;
mod voice_snapshot;
pub use voice_snapshot::{
    AdminVoiceLiveSession, AdminVoiceRoomEndpoint, AdminVoiceSnapshot,
    ADMIN_VOICE_SNAPSHOT_COMMAND, ADMIN_VOICE_SNAPSHOT_REQUEST_TYPE,
    ADMIN_VOICE_SNAPSHOT_RESPONSE_TYPE, LEGACY_VOICE_COMMANDS, VOICE_DECODED_KIND,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminConfigChange {
    pub path: String,
    pub value: Value,
}

/// Exact server-admitted memo recipient. This is a selector, not a bearer
/// credential: the owner-local endpoint revalidates it against the live binding.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct AdapterWorkTarget {
    pub owner_id: String,
    pub lease_generation: u32,
    pub continuity_id: String,
    pub continuity_binding: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum AdminRequest {
    GetSnapshot,
    GetHealth,
    GetPerformance,
    GetEvents,
    GetPresentation,
    GetVoiceSnapshot,
    /// /: the embodiment presence projection
    /// (owner-local only, read-only).
    GetPresence,
    /// /: the home bridge projection — latest typed
    /// state per vulpine home subject (`kitchen/player`) and the recent flips,
    /// as the events-in adapter reported them (owner-local, read-only).
    GetHome,
    /// The room-speaker route's recent outcomes (owner-local,
    /// read-only).
    GetRoomSpeakers,
    /// /: the announcement governor's projection —
    /// queue, budget, per-source counters and the recent decisions
    /// (owner-local, read-only).
    GetAnnouncements,
    /// The operator says where they are ("answer me in the
    /// kitchen"). Owner-local only; stamps the room as `explicit` evidence
    /// in the presence projection and answers with the presence snapshot.
    /// `room` is a vulpine room name (lowercase kebab, 1–32 chars).
    /// `owner_id` names the client owner
    /// whose operator said it; only that owner's brain replies follow the
    /// room. Absent, the evidence is ownerless and redirects no reply.
    SetPresenceRoom {
        room: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        owner_id: Option<String>,
    },
    /// / contract 3: one verb on one home subject
    /// ("office/light" `on`, "living-room/player" `volume` 30). Owner-local
    /// only. The gateway runs the events-in adapter's `act` with its policy
    /// and answers with the receipt; every outcome is traced and projected.
    /// `subject` may be the words the operator used ("office overhead").
    HomeAct {
        subject: String,
        verb: String,
        value: Option<f64>,
        /// A confirm-tier subject answers
        /// `confirmation_required` with a one-time `confirm_code` bound to
        /// that subject, verb and value (60 s). Once the operator has said
        /// yes, the same request re-sent with the token acts; a token for a
        /// different action, an expired one, or a used one is refused.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        confirm_code: Option<String>,
        /// The room the asker is in, so a bare "the
        /// lights" has a room to mean. Absent means the adapter leaves a
        /// room-less plural phrase unresolved rather than picking one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        room: Option<String>,
    },
    /// The home-action route's recent receipts (owner-local, read-only).
    GetHomeActions,
    /// Pi spend from the session files — microdollars per day,
    /// model and session over the last week, and tool-call counts
    /// (owner-local, read-only).
    GetPiSpend,
    /// The decision shadow's live verdicts as counts — decided,
    /// abstained and errors, which entry answered, latency, the `is_command`
    /// rate and the bleed share — over the recent asks and per session.
    /// Never the words (owner-local, read-only).
    GetDecisionShadow,
    /// /: the operator's calendar for `days` days from
    /// local midnight (1-14), read through the grant holder on their machine.
    /// Owner-local only; the events are the operator's own and travel no
    /// further than this socket and the brain.
    GetCalendar {
        #[serde(default)]
        days: u32,
    },
    /// Replace the operator's current selection (or type at the
    /// caret when `require_selection` is false) through the screen agent, by
    /// Accessibility `setValue` — never a keystroke, never the pasteboard.
    /// Owner-local only. A secure field, secure keyboard entry held by
    /// anyone but the stuck loginwindow flag, and a denied app refuse; the
    /// receipt says whether the value read back contains the text.
    WriteSelection {
        text: String,
        #[serde(default)]
        require_selection: bool,
    },
    /// The latest frame of every mapped camera. The vision
    /// adapter writes them as owner-only files beside the Admin socket
    /// (`frames/<subject>.jpg`); this answers with names, sizes and capture
    /// times, never pixels — the Admin app reads the files through the same
    /// owner-only directory it authenticates the socket in. Owner-local only;
    /// the camera platform is asked at most once per `[camera_frames]
    /// min_interval_ms` however often this is polled. `force` (the Admin's
    /// refresh-now button) asks the platform inside the
    /// interval, still at most once a second. `subject` (a
    /// thumbnail's own refresh) narrows a forced read's Ring press to that one
    /// camera; absent, a forced read presses every cloud camera, as before.
    /// with `wait_ms`, the answer is held until a camera event newer than `after_event_ms` has its picture
    /// on disk (`last_event` names it) or the wait ends, so a thumbnail changes with the event, not at the next poll.
    /// a watch that names `after_refresh_ms` also answers every refresh press that ended after that moment
    /// (`ended`, each with its `at_ms`), at once when one already has, so an end is never missed between two
    /// watches. `large` names one camera whose frame is fetched at full size for the Admin's large picture
    /// (`<subject>-large.jpg`, named in the answer's `large`); nothing else is asked of the cameras for it.
    GetCameraFrames {
        #[serde(default)]
        force: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subject: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after_event_ms: Option<AdminDecimalU64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wait_ms: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after_refresh_ms: Option<AdminDecimalU64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        large: Option<String>,
    },
    /// One part of a frame file's JPEG, for an Admin on another Mac (it has no `frames/`
    /// directory: the relay carries requests, not files). `file` is a bare name a frames answer gave.
    GetCameraFrameBytes {
        file: String,
        #[serde(default)]
        part: u32,
    },
    /// Move one camera the home map opts in, from its thumbnail: `op` is `nudge` (with `direction`),
    /// `zoom` (`direction` is `in` or `out`), `recenter` or `preset` (with `preset`). Owner-local; runs
    /// `vulpine-home camera-ptz`. Answers `CameraPtz`.
    CameraPtz {
        subject: String,
        op: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        direction: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preset: Option<String>,
    },
    /// The frame behind one announcement record (the camera
    /// pipeline's own snapshot of the event that was spoken), fetched on
    /// demand into the same directory so a spoken line can be checked after
    /// the fact. `id` is the record's id from `GetAnnouncements`.
    GetAnnouncementFrame {
        id: String,
    },
    /// The fleet projection — every host in the manifest with
    /// its health, ssh sessions (peers as fleet labels) and herdr agents,
    /// as the fleet adapter's last probe reported them (owner-local,
    /// read-only).
    GetFleet,
    /// The approvals projection — agent requests waiting on
    /// the owner-local approval socket, the recent decisions, the 24-hour
    /// grants and the learned-trust shapes (owner-local, read-only).
    GetApprovals,
    /// The speech-text projection — what the voice was
    /// actually handed, render by render: the written text beside the
    /// spoken one after `normalize_tts_text`, the rewrites by stage
    /// (markdown, scrub, verbalize, lexicon) and the refused speaks
    /// (owner-local, read-only).
    GetSpeechText,
    /// The brain-tool receipt lane — one bounded record per
    /// `pi_*` call as the vulpine-tools extension spooled it and the gateway
    /// tailed it: tool, action, ok/code, ms, egress host, a closed field
    /// subset; per-tool counters (owner-local, read-only).
    GetToolReceipts,
    /// The brain-tool catalog — every tool the voice brain can
    /// be handed (extension, gateway-native, MCP, built-in) with its actions,
    /// the loadouts that allow it, its egress contract, guard coverage and
    /// write kind, joined with the live receipt counters; plus the lint
    /// (owner-local, read-only; the table is generated at build time by
    /// the brain's catalog).
    GetToolCatalog,
    /// The herdr dispatch projection — the agents' task reports
    /// on this host, as files the pane extension wrote (owner-local,
    /// read-only; no start/cancel from Admin). Its pipeline half is retired
    /// pipelines show in `GetPipelines` only.
    GetDispatch,
    /// One bounded operator-mic recalibration step (owner-local
    /// only; shares the gateway engine and rate limiter with the voice
    /// command).
    MicRecalibrate,
    /// Request-and-return frontend control (owner-local only).
    /// The gateway runs the frontend CLI in the background and records the
    /// result as an Admin event; the response only acknowledges acceptance.
    /// A turn must never block on frontend state — a synchronous frontend
    /// probe from inside a brain turn deadlocks on capture-ownership
    /// settlement.
    FrontendControl {
        action: String,
    },
    /// Resolve the server-admitted target for a selected owner; returns no
    /// bearer credential.: with no `owner_id`, the target
    /// of the SOLE live admitted owner, else `memo_target_ambiguous` (zero or
    /// several); an idle peer is never picked. Owner-local endpoint only.
    GetMemoTarget {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        owner_id: Option<String>,
    },
    /// Queue a full memo turn for this exact admitted owner/binding only.
    /// Owner-local submission authority is required separately. Source must be
    /// `voice_memo`, question at most 1200 bytes, ref_id 1-128 [A-Za-z0-9._:-].
    /// Rebind/disconnect retires queued work; a receipt is not completed delivery.
    StartBackgroundWork {
        target: AdapterWorkTarget,
        source: String,
        question: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ref_id: Option<String>,
        /// When the memo was recorded, local time as `YYYY-MM-DDTHH:MM:SS`;
        /// the turn's framing line says it in words. Unparseable = no time.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        recorded_at: Option<String>,
    },
    PlanConfigMutation {
        request_id: String,
        expected_revision: String,
        changes: Vec<AdminConfigChange>,
    },
    /// Apply a plan to the gateway's Admin config overlay. The gateway re-runs the plan's
    /// checks and refuses `config_writes_off`, `stale_revision` and `stale_plan` (the plan no longer reaches
    /// `target_revision`). Owner-local only.
    ApplyConfigMutation {
        request_id: String,
        expected_revision: String,
        target_revision: String,
        changes: Vec<AdminConfigChange>,
    },
    /// The operator has looked at the fleet's agents — advance
    /// the seen watermark of the named `AgentPresence` rows (`ids`, as the
    /// projection names them; empty = every row) to now, so "finished while
    /// you weren't looking" clears. The only thing that moves a watermark.
    /// Owner-local only; answers with the fleet projection.
    MarkAgentPresenceSeen {
        #[serde(default)]
        ids: Vec<String>,
    },
    /// Make one session's STT reader report a terminal error,
    /// once — the recogniser fault the QA read exercises on purpose. The
    /// error takes the path a real one takes (the typed `stt_error`, then
    /// `[stt] on_fault`'s handling), and the session traces
    /// `stt_fault_injected`. Owner-local only, and refused
    /// (`stt_fault_injection_disabled`) unless the gateway's config says
    /// `[stt] fault_injection = true`. `session_id` names the session (as
    /// `GetPresentation` lists it); absent, the sole live session, else
    /// `stt_fault_no_session` / `stt_fault_session_ambiguous`. `reason`
    /// defaults to `transport_closed`.
    SttFaultInject {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        session_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        reason: Option<SttErrorReason>,
    },
    /// /: the Catalog projection — every package the
    /// Catalog index lists, with its validation state (owner-local, read-only;
    /// the gateway reads, never writes it).
    GetCatalog,
    /// The herdr pipelines the brain drives, as the pipeline record
    /// files on this host say (owner-local, read-only, at most 50 rows).
    /// `include_closed` is the Pipelines section's toggle: a record the
    /// operator closed is listed only when it is set.
    GetPipelines {
        #[serde(default)]
        include_closed: bool,
    },
    /// Every loadout's tool states (owner-local, read-only).
    GetToolToggles,
    /// Set one tool's state in one loadout; applies at the next brain launch. Owner-local only; a locked
    /// safety tool is refused `locked`. Answers with `ToolToggles`.
    SetToolToggle {
        loadout: String,
        tool: String,
        state: AdminToolState,
    },
    /// The gateway's watches, open and recently settled (owner-local, read-only).
    GetWatches,
    /// Cancel one open watch by its `watch-<n>` id (owner-local only); answers `Watches`.
    CancelWatch {
        id: String,
    },
    /// Vulpine's report on itself, one topic (owner-local, read-only). `window_hours` is
    /// clamped to 1..=48 (absent: 24); `utc_offset_minutes` is the asker's local offset, so hours are named in its
    /// time (absent: UTC). Answers with `VulpineReport`.
    GetVulpineReport {
        topic: AdminReportTopic,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        window_hours: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        utc_offset_minutes: Option<i32>,
        /// Topic `host`'s fleet inventory label (absent or "this host": the gateway's own).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        host: Option<String>,
    },
    /// The Sounds card: the owner's sound rules, the brain's proposals, the classes, the rooms with a
    /// mic and their live classes (owner-local, read-only). Answers with `Sounds`.
    GetSounds,
    /// Create (no id) or replace a sound rule; saving a proposed rule approves it. Owner-local only.
    SaveSoundRule {
        rule: AdminSoundRuleInput,
    },
    /// Delete a sound rule or dismiss a proposal by its `rule-<n>` id. Owner-local only.
    DeleteSoundRule {
        id: String,
    },
    /// Run the undo of a rule's last home action. Owner-local only.
    UndoSoundAction {
        id: String,
    },
    /// The Sound inbox card: list, label, delete, play, capture now, labeling classes, train,
    /// roll back. Owner-local only. Answers with `SoundInbox` (`play`: `SoundClipAudio`).
    SoundInbox {
        op: AdminSoundInboxOp,
    },
    /// The Recent turns card: the turn-outcome records, newest first, and the owner's "Wasn't for me"
    /// label on one. Owner-local only. Answers with `TurnOutcomes`.
    TurnOutcomes {
        op: AdminTurnOutcomesOp,
    },
    /// The Wake inbox card: the puck's wakes, Play, and the owner's real / false label. Owner-local only.
    /// Answers with `WakeInbox` (`play`: `WakeClipAudio`).
    WakeInbox {
        op: AdminWakeInboxOp,
    },
    /// The Label queue: the last day's settled turns with their kept words and audio, and the owner's
    /// y / n answer on one (the verbs' labels). Owner-local only. Answers with `LabelQueue` (`play`: `LabelClipAudio`).
    LabelQueue {
        op: AdminLabelQueueOp,
    },
    /// The Direct verbs card: every closed gateway verb, its phrases, whether it is on and when it
    /// last ran. Read-only. Answers with `DirectVerbs`.
    GetDirectVerbs,
    /// The MCP catalog: each MCP server, its tools, on or off by loadout, whether it answered on
    /// the brain's host, its calls and failures. Read-only. Answers with `McpCatalog`.
    GetMcpCatalog,
    /// The Hardpoints card: each open hardpoint slot, its contract, its built-ins,
    /// the Catalog's implementations for it and its last bind. Read-only. Answers with `Hardpoints`.
    GetHardpoints,
    /// The Hook consumers card: each Catalog Observe consumer, its admission, its
    /// switch and its deliveries by disposition. Read-only. Answers with `HookConsumers`.
    GetHookConsumers,
    /// Switch one Catalog Observe consumer on or off (applies at once; owner-local only). Answers with
    /// `HookConsumers`.
    SetHookConsumer {
        id: String,
        enabled: bool,
    },
    /// Switch one Catalog hardpoint implementation on or off (applies at the next bind; owner-local only).
    SetHardpointImplementation {
        id: String,
        enabled: bool,
    },
    /// The Paired devices card: whether the gateway host's reach helper would serve,
    /// and each paired device's label, pairing time and last seen (`List`); mint a one-use invitation (`Pair`) or
    /// revoke a label (`Revoke`), both owner-local only. Answers with `Reach`.
    Reach {
        op: AdminReachOp,
    },
    /// The setup census: each connector, grant and integration with its state and
    /// next step, and every config switch that is off. Read-only. Answers with `SetupCensus`.
    GetSetupCensus,
    /// Put the pinned herdr-core on one declared fleet host that lacks it or runs one too old.
    /// Owner-local only, under `[herdr] backend = "hc"` only; never a brain, voice, roll or launchd path. Without
    /// `confirm_code` it changes nothing: it answers what would happen (the version, its SHA-256, the copy or
    /// download route) with a one-time code bound to that host and route. With the code it starts the install
    /// (`fleetctl herdr-machines install`); a `download` route also needs `confirm_download`, the card's second
    /// explicit confirm. Answers with `HerdrCoreInstall`.
    InstallHerdrCore {
        host: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        confirm_code: Option<String>,
        #[serde(default)]
        confirm_download: bool,
    },
    /// The Frontier agents card: each declared frontier agent, linked or revoked,
    /// its last call, today's calls per tool, its inbox depth and its open questions. Read-only. Answers with
    /// `FrontierAgents`.
    GetFrontierAgents,
    /// Revoke one approval at the agent door, or answer an agent's open question. Owner-local
    /// only. Answers with `FrontierAgents`.
    FrontierAgentsOp {
        op: AdminFrontierAgentsOp,
    },
    /// The message book: bind a seated device to a label, grant a pair, undo either.
    /// Owner-local only. Answers with `PeerMessages`.
    PeerMessages {
        op: AdminPeerMessagesOp,
    },
    /// Mute every notification at once (phone pushes and spoken lines). Owner-local; applies without a restart.
    SetNotifyMute {
        muted: bool,
    },
    /// One camera's announcement choices (owner-local; the next event obeys, no restart). Answers with
    /// `Announcements`, whose `cameras` carry the choices as they stand.
    SetCameraAnnounce {
        camera: String,
        speak: bool,
        events: AdminCameraEvents,
    },
    /// Ask the gateway's decision entries one typed line, once, with the gate's verdict at the
    /// lock's threshold. Owner-local; at most one at a time and one a second (`refused {too_soon | busy}`); the line
    /// is never kept or traced. Answers with `DecisionProbe`.
    ProbeDecision {
        text: String,
    },
    /// (addendum 2026-11-07): restart the gateway (R2), plan then apply. Owner-local; refused
    /// while a roll holds the gateway and unless `[admin] controls = "all"`. Answers `Op`.
    GatewayOp {
        op: AdminGatewayOp,
        stage: AdminOpStage,
    },
    /// Switch an open hardpoint slot's implementation for the next session (R2): the plan runs the slot's qualify
    /// probe (renders to bytes, never played), the apply writes `loadouts.hardpoints.<slot>` to the config overlay.
    HardpointOp {
        slot: String,
        implementation: String,
        stage: AdminOpStage,
    },
    /// Reconnect the brain link (R1) or retire a pooled pi (R2). Answers `Op`.
    BrainOp {
        op: AdminBrainOp,
        stage: AdminOpStage,
    },
    /// Restart a supervised adapter or reset its backoff (R1), by its Health row's name. Answers `Op`.
    SupervisionOp {
        adapter: String,
        op: AdminSupervisionOp,
        stage: AdminOpStage,
    },
    /// Mute a satellite's mic (R0) or turn it off (R1), by its id (the room it declared). Answers `Op`.
    SatelliteOp {
        satellite: String,
        op: AdminSatelliteOp,
        stage: AdminOpStage,
    },
    /// Packs: the Packs section's rows, index and jobs. Answers `Packs` (admin_packs.rs).
    GetPacks {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        category: Option<String>,
        #[serde(default)]
        include_available: bool,
    },
    /// Packs: refresh, plan, apply (typed `<id>@<version>`), cancel. Owner-local, write class. Answers `Packs`.
    PacksOp {
        op: AdminPacksOp,
    },
    /// Packs: the receipts, newest first, at most 64. Answers `Packs`.
    GetPackReceipts {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        id: Option<String>,
        limit: u32,
    },
    /// FXH: a roll is about to swap this gateway; it says one short line on an idle session first.
    /// Owner-local; answers `FrontendControlAck` (`action` "roll_notice", `reason` the outcome word) within 9 s.
    RollNotice,
    /// An agent asks the operator for attention by voice ("A signature on a build host needs
    /// your attention."). `host` is a spoken name or a configured fleet label (`[announcements] attention_hosts`),
    /// `detail` a few plain words. Owner-local; answers `FrontendControlAck` (`action` "request_attention", `reason`
    /// `spoken`, `queued[:why]`, `silent:<why>` or `failed:<why>`) within 9 s.
    RequestAttention {
        reason: AdminAttentionReason,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        host: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        detail: Option<String>,
        /// Ask to be heard through quiet hours; honoured only for a reason the gateway's
        /// `[announcements] attention_urgent` lists (off by default).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        urgent: Option<bool>,
    },
    RunCanary,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminFieldEditability {
    Editable,
    ReadOnly,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminApplyMode {
    Live,
    SessionRebind,
    Restart,
    ActivationOwned,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminConfigField {
    pub path: String,
    pub desired: Value,
    pub effective: Value,
    pub live: Value,
    pub editability: AdminFieldEditability,
    pub apply_mode: AdminApplyMode,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminComponentKind {
    Gateway,
    Brain,
    SpeechWorker,
    FrontendSkin,
    Transport,
    Device,
    Connector,
    Extension,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminComponentRequirement {
    Required,
    Optional,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminObservedState {
    Ready,
    Starting,
    Reconnecting,
    Degraded,
    Disconnected,
    Unknown,
    Terminal,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminHealthSeverity {
    Healthy,
    Warning,
    Critical,
    /// Also a newer gateway's word this reader does not know.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminReconnectState {
    Unknown,
    NotApplicable,
    Idle,
    Attempting,
    Exhausted,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminReconnectEvidence {
    pub state: AdminReconnectState,
    pub attempts: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminQueueEvidence {
    pub capacity: Option<u32>,
    pub drops: Option<AdminDecimalU64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminComponentHealth {
    pub component_id: String,
    pub kind: AdminComponentKind,
    pub requirement: AdminComponentRequirement,
    pub state: AdminObservedState,
    pub severity: AdminHealthSeverity,
    pub observation_generation: AdminDecimalU64,
    pub observed_at_ms: AdminDecimalU64,
    pub stale_after_ms: AdminDecimalU64,
    pub probe: String,
    pub desired_identity: Option<String>,
    pub effective_identity: Option<String>,
    pub live_identity: Option<String>,
    pub degraded_capability: Option<String>,
    pub reconnect: AdminReconnectEvidence,
    pub queue: AdminQueueEvidence,
    pub terminal_reason: Option<String>,
    pub repair_action: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminTransportKind {
    InProcess,
    UnixSocket,
    WebSocket,
    Stdio,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminTopologyEdge {
    pub from_component: String,
    pub to_component: String,
    pub transport: AdminTransportKind,
    pub state: AdminObservedState,
    pub observation_generation: AdminDecimalU64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHealthSnapshot {
    pub protocol_version: u32,
    pub observation_generation: AdminDecimalU64,
    pub observed_at_ms: AdminDecimalU64,
    pub components: Vec<AdminComponentHealth>,
    pub edges: Vec<AdminTopologyEdge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub label_queue: Option<AdminLabelQueueHealth>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminLatencyStage {
    SttFinalToFrontendPlaybackStart,
    /// The brain's first text delta (`brain_first_token` in the trace). The wire name says
    /// `text`, not `token`: the Admin socket's sanitizer redacts any value that contains
    /// `token`.
    SttFinalToBrainFirstText,
    BrainFirstTextToTtsRequestStart,
    TtsRequestStartToTtsAudioStart,
    TtsAudioStartToFrontendPlaybackStart,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminLatencyClass {
    Unknown,
    Cold,
    Warm,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminLatencyMetric {
    pub stage: AdminLatencyStage,
    pub class: AdminLatencyClass,
    pub component_id: String,
    pub model_id: Option<String>,
    pub transport: Option<AdminTransportKind>,
    pub voice_profile_id: Option<String>,
    pub p50_ms: AdminDecimalU64,
    pub p95_ms: AdminDecimalU64,
    pub window_sample_count: AdminDecimalU64,
}

/// The brain's token accounting, from pi's per-message
/// `usage` folded per turn by the gateway (`brain_usage` trace row).
/// Counts and micro-dollars only; never text. `last_*` is the most recent
/// turn that carried usage, `session_*` the sum since the gateway started.
/// Field names avoid "token": the admin socket sanitizer aliases any key
/// containing it to `redacted-id-N` (measured on v389). All counts are
/// tokens.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminBrainUsage {
    pub turns: AdminDecimalU64,
    pub last_at_ms: AdminDecimalU64,
    /// Context tokens of the last turn's messages (the prompt the provider
    /// read), summed over the turn's assistant messages.
    pub last_context: AdminDecimalU64,
    pub last_output: AdminDecimalU64,
    pub last_reasoning: AdminDecimalU64,
    pub last_total: AdminDecimalU64,
    pub last_cost_microdollars: AdminDecimalU64,
    pub last_assistant_messages: AdminDecimalU64,
    pub last_will_retry: bool,
    pub session_total: AdminDecimalU64,
    pub session_output: AdminDecimalU64,
    pub session_cost_microdollars: AdminDecimalU64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPerformanceSnapshot {
    pub protocol_version: u32,
    pub observation_generation: AdminDecimalU64,
    pub observed_at_ms: AdminDecimalU64,
    pub metrics: Vec<AdminLatencyMetric>,
    pub accepted_turn_count: AdminDecimalU64,
    pub incomplete_turn_count: AdminDecimalU64,
    pub rejected_turn_count: AdminDecimalU64,
    /// `None` until a brain turn has reported usage.
    pub brain_usage: Option<AdminBrainUsage>,
    /// The Glyph's memory footprint as
    /// the Glyph itself last reported it (`footprint_report`), read on the
    /// Glyph's own host, so an Admin on another host (the gateway host's) sees the
    /// laptop Glyph. The latest report from any session wins. Appended;
    /// absent until a Glyph reported since the gateway started, and from
    /// an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub glyph_footprint: Option<AdminGlyphFootprintReport>,
    /// Each turn leg against its ms budget. Appended; absent from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub turn_budget: Option<AdminTurnBudget>,
    /// Today's utterance.v1 records per device. Appended; absent while `[utterance] rows` is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub utterances: Option<AdminUtterances>,
    /// The last accepted turns' stages, newest last. Appended; absent until a turn was accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub turn_stages: Option<Vec<AdminTurnStages>>,
    /// Accepted turns per hour over seven days. Appended; absent while none was counted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub turn_hours: Option<AdminTurnHours>,
}

/// One Glyph footprint report as the gateway keeps it.
/// Sizes are tenths of a MiB (read rounds to 0.1 MB), so the snapshot
/// stays integer. Never a path, a process name or a pid.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminGlyphFootprintReport {
    /// The reporting session's id, when it had bound one.
    pub session_id: Option<String>,
    /// The Glyph's main process.
    pub main_mb_tenths: u32,
    /// WebKit's WebContent, GPU and Networking helpers, summed.
    pub webkit_mb_tenths: Option<u32>,
    /// The app's own helpers inside its bundle, summed.
    pub helpers_mb_tenths: Option<u32>,
    /// Everything summed.
    pub total_mb_tenths: u32,
    /// The main process's lifetime maximum.
    pub max_mb_tenths: Option<u32>,
    /// Processes summed.
    pub processes: Option<u32>,
    /// When the gateway received it.
    pub reported_at_ms: AdminDecimalU64,
    /// Whether the Glyph's gpu orb draws its WGSL
    /// pass: `webgpu`, or `fallback` (the canvas orb draws instead).
    /// Appended; absent when the gpu look was not drawn, and from an older
    /// Glyph or gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub gpu: Option<String>,
    /// The fallback's closed reason (`no_adapter`, `device_lost`, …);
    /// only beside `gpu: fallback`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub gpu_reason: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminEventSeverity {
    Debug,
    Info,
    Warning,
    Error,
    Critical,
    /// A newer gateway's word this reader does not know.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminRecoverability {
    Automatic,
    Retryable,
    ManualAction,
    None,
    /// A newer gateway's word this reader does not know.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminEventOutcome {
    Observed,
    Succeeded,
    Failed,
    Cancelled,
    Terminal,
    /// A newer gateway's word this reader does not know.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminEventRecord {
    pub event_id: String,
    pub component_id: String,
    pub continuity_id: Option<String>,
    pub operation_id: Option<String>,
    pub observation_generation: AdminDecimalU64,
    pub phase: String,
    pub severity: AdminEventSeverity,
    pub recoverability: AdminRecoverability,
    pub outcome: AdminEventOutcome,
    pub message: String,
    pub repair_action: Option<String>,
    pub observed_at_ms: AdminDecimalU64,
    pub persistent: bool,
    /// A bare JPEG name in the Admin socket's `frames/` — the
    /// camera pipeline's snapshot behind a spoken camera line — so the
    /// timeline can show what was announced. Absent for every other event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub frame: Option<String>,
    /// (enrolled gate): the channel the request came through,
    /// on the enrolled gate's request rows. Absent for every other event and
    /// from a gateway that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub channel: Option<AdminEventChannel>,
}

/// (enrolled gate): a request's channel as the Admin shows
/// it — closed words and a room label, never the owner id. `kind` and `role`
/// are the hello's `FrontendCapabilities` words (`overlay`, `vigil`,
/// `satellite`; `full`, `mic`, `speaker`, `ui`), `room` its label (32
/// characters at most, never an address), `source` where the request's
/// words came from: `mic` (the device's capture; a TV in the room is `mic`),
/// `inject` (PCM inside a Glyph inject span, `glyphctl inject-audio`) or
/// `text` (a `text_utterance`). Strings, so an older Admin reads a newer
/// gateway's word; the gateway's sanitizer keeps only the closed words.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminEventChannel {
    pub kind: String,
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub room: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminEventSnapshot {
    pub protocol_version: u32,
    pub projection_generation: AdminDecimalU64,
    pub events: Vec<AdminEventRecord>,
    pub truncated: bool,
    /// The hold-to-talk dictation window since the gateway
    /// started — counts, ids and reason words, never the words. Absent from
    /// a gateway that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub dictation: Option<AdminDictationWindow>,
    /// The last meeting minutes the brain drafted
    /// (`pi_meeting_minutes`) since the gateway started — the call id and
    /// the counts, never the minutes. Absent until one is drafted, and from
    /// a gateway that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_minutes: Option<AdminLastMinutes>,
    /// The operator-affect panel — `[operator_affect]`'s opt-in
    /// and, only when opted in, the replay receipt's aggregates. Absent from
    /// a gateway that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub operator_affect: Option<AdminOperatorAffect>,
    /// (ambient room note): the room note's Admin row —
    /// `[ambient]`'s mode and master switch, the last committed turn's note
    /// as closed words, and today's counts. Absent from a gateway that
    /// predates it. Boxed: the events response is the largest Admin
    /// response variant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub ambient_note: Option<Box<AdminAmbientNote>>,
    /// (enrolled gate): the real-voice enrollment from the
    /// Glyph mic, as the Audio section's Enrollment row shows it: the
    /// switch, the state, the windows embedded, when, and the mic channel.
    /// Never the embedding, a path or any audio. Absent from a gateway that
    /// predates it. Boxed, as `ambient_note` is: the events response is the
    /// largest Admin response variant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub speaker_enrollment: Option<Box<AdminSpeakerEnrollment>>,
    /// (ledgers 637, 638): the Brain section — the pooled
    /// pis with their continuity, start and last close report, and every
    /// lane's launches and close outcomes counted apart (pooled, background,
    /// tidy, warmup). Counts, closed words, ids and the model name; never
    /// pi's stderr (only its byte count). Absent from a gateway that
    /// predates it. Boxed, as `ambient_note` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub brain: Option<Box<AdminBrainSnapshot>>,
}

/// (enrolled gate
/// section 3b and row): the last real-voice enrollment this gateway ran
/// from a Glyph mic (`glyphctl enroll`). Closed words and counts only: the
/// embedding stays in its 0600 file, and the captured audio is deleted as
/// it is embedded.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSpeakerEnrollment {
    /// `[speaker] enrollment_from_mic` (default false: every start is
    /// refused `switch_off`).
    pub enrollment_from_mic: bool,
    /// `idle`, `capturing`, `embedded`, `discarded` or `refused`.
    pub state: String,
    /// Why it was refused or discarded: `switch_off`, `not_voice_owner`,
    /// `inject_channel`, `assets_unavailable`, `busy`, `bad_seconds`,
    /// `too_little_speech`, `embed_failed`, `write_failed`,
    /// `owner_changed` or `operator_discarded`. Absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    /// 1.5 s speech windows embedded so far (each window's audio is dropped
    /// as soon as it is embedded).
    pub windows: u32,
    /// The capture's length in seconds of mic audio, as asked.
    pub seconds: u32,
    /// When the state was last set (Unix ms). Absent while idle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub at_ms: Option<AdminDecimalU64>,
    /// The channel the capture listened on (`source` is always `mic`: an
    /// inject span refuses it). Absent while idle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub channel: Option<AdminEventChannel>,
}

/// The Admin's Brain section, as the gateway's
/// brain pool saw it since the gateway started.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminBrainSnapshot {
    /// The pooled pis, the most recently started first; at most 32 (the
    /// oldest stopped row ages out first).
    pub pis: Vec<AdminBrainPi>,
    /// Ledger 638: launches and close outcomes per lane, in the fixed order
    /// `pooled`, `background`, `tidy`, `warmup`.
    pub lanes: Vec<AdminBrainLane>,
}

/// One pooled pi.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminBrainPi {
    /// The conversation the pi runs (its `--session-id`).
    pub continuity_id: String,
    /// The `--model` it was launched with; absent when the loadout's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub model: Option<String>,
    /// A pi process is live for it now.
    pub running: bool,
    /// Its last start (Unix ms); the uptime is now minus this while running.
    pub started_at_ms: AdminDecimalU64,
    /// Starts of this continuity since the gateway started.
    pub launches: u32,
    /// Its last close report; absent before its first retire.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_close: Option<AdminBrainClose>,
    /// Its context in use and its last turn's usage; absent before its first turn with usage
    /// (and from an older gateway).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub context: Option<AdminBrainContext>,
    /// Busy in a tool now, and the lines heard while busy; absent before its first tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub during_work: Option<AdminBrainDuringWork>,
}

/// (ledgers 517, 518, 637): a close report as the Brain section shows it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminBrainClose {
    /// `hook_ran`, `killed` or `exited_before_retire`.
    pub outcome: String,
    /// From the start of the retire to the child reaped.
    pub elapsed_ms: AdminDecimalU64,
    /// `code N` or `signal N`; absent when the wait saw none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub exit: Option<String>,
    /// How many bytes pi wrote to stderr (the tail stays in the gateway log).
    pub stderr_bytes: AdminDecimalU64,
    /// When the report was made (Unix ms).
    pub at_ms: AdminDecimalU64,
}

/// One lane's launches and close outcomes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminBrainLane {
    /// `pooled`, `background`, `tidy` or `warmup`.
    pub lane: String,
    pub launches: u32,
    pub hook_ran: u32,
    pub killed: u32,
    pub exited_before_retire: u32,
}

// AdminOperatorAffect and effort histogram types live in admin_operator_affect.rs.

/// (ambient room note, design
///): the room note as
/// the Admin's Audio section shows it. Closed words, a room label and
/// counts only: never the note's prose line, a score, a window list or a
/// turn's text.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminAmbientNote {
    /// `[ambient] mode`: `off` or `shadow`. Under `off` there is no note.
    pub mode: String,
    /// `[ambient] inform_brain`, the master switch (inert under `off`).
    pub inform_brain: bool,
    /// The last committed turn's note since the gateway started. Absent
    /// before the first one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last: Option<AdminAmbientNoteLast>,
    /// Today's counts (the gateway host's UTC day).
    pub today: AdminAmbientNoteCounts,
}

/// One committed turn's `ambient_note` row, as the Admin shows it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminAmbientNoteLast {
    /// The session's room label (32 portable characters at most). Absent
    /// when the session declared none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub room: Option<String>,
    /// The phrase groups that passed: `media`, `appliance`, `alert`,
    /// `animal`.
    pub groups: Vec<String>,
    /// Their SoundAnalysis identifiers, from the pinned 15-class table only.
    pub classes: Vec<String>,
    /// Eligible windows in the span, and those dropped for overlapping
    /// vulpine's own playback.
    pub windows: u32,
    pub windows_playback: u32,
    /// True only when both switches were on and the line went into the
    /// prompt.
    pub carried: bool,
    /// Why it was not carried: `inform_brain_off`, `loadout_off`,
    /// `no_room`, `too_few_windows`, `nothing_passed` or
    /// `sidecar_unavailable`. Absent when carried.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    /// `home_assistant` when the TV phrase came from a `media_player`
    /// playing in the session's room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tv_source: Option<String>,
    /// When the turn committed (Unix ms).
    pub at_ms: AdminDecimalU64,
}

/// Today's room-note counts: notes computed, carried, and skipped by
/// reason.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminAmbientNoteCounts {
    pub computed: u32,
    pub carried: u32,
    /// One entry per reason seen today, in the reason list's order.
    pub skipped: Vec<AdminAmbientNoteSkip>,
    /// Narration sentences the guard dropped today. Absent until
    /// the guard feeds it, and from a gateway that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub narration_dropped: Option<u32>,
}

/// One skip reason and how many notes it held back today.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminAmbientNoteSkip {
    pub reason: String,
    pub n: u32,
}

/// One drafted set of meeting minutes, as counts.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminLastMinutes {
    /// The meeting.v1 call the minutes are of.
    pub call_id: String,
    pub decisions_n: u32,
    pub open_questions_n: u32,
    pub doubts_n: u32,
    /// When the minutes were drafted (Unix ms).
    pub at_ms: AdminDecimalU64,
}

/// Dictation as the gateway saw it (holds, the stream's
/// partials, the client's insert receipts, "scratch that", refusals and the
/// review's choices). Counts, request ids, bundle ids and reason words only.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDictationWindow {
    pub observed_at_ms: AdminDecimalU64,
    /// Holds pressed, and of those the literal ones.
    pub holds: u32,
    pub holds_literal: u32,
    /// Holds by mode: `literal`, `stream` (literal and type-ahead) or
    /// `cleanup` (`literal = false`).
    pub holds_by_mode: Vec<AdminDictationCount>,
    /// `dictation_partial` frames sent, and the last `stable_chars` a
    /// streamed hold sent.
    pub partials: u32,
    pub last_stable_chars: Option<u32>,
    /// The last partial's length (Unicode scalar values), read
    /// against `last_stable_chars`. Optional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub last_partial_chars: Option<u32>,
    /// Settled holds whose words went to the client (`dictation_text`).
    pub delivered: u32,
    /// The client's `dictation_inserted` receipts: all, the ones that named
    /// the last delivered dictation (`accepted`), the text-provable ones,
    /// and by proof binding (`range` / `epoch`).
    pub inserts: u32,
    pub inserts_accepted: u32,
    pub inserts_text_provable: u32,
    pub inserts_by_binding: Vec<AdminDictationCount>,
    /// "scratch that": erases sent to the client, and the ones it erased.
    pub erases_requested: u32,
    pub erased: u32,
    /// Refusals by reason word: a settle (`target_changed_app`, `empty`,
    /// `dropped`), a scratch (`nothing_to_scratch`, `edited_since`, …).
    pub refusals: Vec<AdminDictationCount>,
    /// The review's closing choices (`send`, `plain`, `scratch`, `expired`).
    pub review_choices: Vec<AdminDictationCount>,
    /// The latest holds, newest first, at most 20.
    pub recent: Vec<AdminDictationHold>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDictationCount {
    pub key: String,
    pub count: u32,
}

/// One hold, press to receipt. No words.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDictationHold {
    pub request_id: String,
    pub pressed_at_ms: AdminDecimalU64,
    pub literal: bool,
    pub mode: String,
    /// The app the client named at key-down.
    pub focus_bundle_id: Option<String>,
    pub partials: u32,
    pub stable_chars: Option<u32>,
    /// `delivered`, or the refusal's reason word; `None` while held.
    pub outcome: Option<String>,
    /// The client's receipt: its proof binding and whether the text is
    /// provable.
    pub proof_binding: Option<String>,
    pub text_provable: Option<bool>,
    /// The scratch's outcome (`requested`, `erased`, `refused`, …).
    pub erase: Option<String>,
    /// The latest partial's length as the client saw it, in
    /// Unicode scalar values (the unit of `stable_chars`). Optional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub partial_chars: Option<u32>,
    /// The hold's stream state, the `dictation_stream` trace
    /// row's word: `open`, `frozen`, `recovered`, `off`, then `reconciled`
    /// at the release. Absent when the loadout does not stream.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub stream_state: Option<String>,
    /// How long this hold paused a reply line that was sounding at the press, ms; absent when
    /// no line was paused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable, type = "number")]
    pub paused_line_ms: Option<u64>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminSpeechOwner {
    Gateway,
    Frontend,
    None,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminPresentationPhase {
    Idle,
    Listening,
    Thinking,
    Speaking,
    Error,
    Disconnected,
    /// Also a newer gateway's word this reader does not know; serde's `other` arm must be the
    /// last variant, so it moved here from the first.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminListenerState {
    Ready,
    Degraded,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPresentationSnapshot {
    pub protocol_version: u32,
    pub observation_generation: AdminDecimalU64,
    pub sessions: Vec<AdminPresentationSession>,
    pub omitted_connections: AdminDecimalU64,
    /// The satellites' switches (at most 32); absent when the gateway knows none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub satellites: Vec<AdminSatelliteSwitch>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPresentationSession {
    pub interaction_mode: Option<InteractionModeReceipt>,
    pub connection_id: String,
    pub session_id: Option<String>,
    pub observation_generation: AdminDecimalU64,
    pub agent_id: Option<String>,
    pub persona_id: Option<String>,
    pub voice_profile_id: Option<String>,
    pub voice_profile_label: Option<String>,
    pub voice_source: Option<String>,
    pub voice_selection_locked: Option<bool>,
    pub visual_theme: Option<String>,
    pub speech_owner: AdminSpeechOwner,
    pub phase: AdminPresentationPhase,
    pub input_active: Option<bool>,
    pub output_active: Option<bool>,
    pub avatar_actions: Vec<String>,
    pub reduced_motion: Option<bool>,
    pub listener_state: AdminListenerState,
    pub persistent_error: Option<String>,
    /// The session's open STT fault under `[stt] on_fault =
    /// "text_only"` — present from the recogniser's loss until a rebuilt
    /// recogniser takes a frame (`stt_recovered`). Never present under the
    /// default `end_session` (the session ends instead), and absent from an
    /// older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub stt_fault: Option<AdminSttFault>,
    /// (2026-10-04): the session's tool-door runs — present once
    /// the session has run (or been refused) a door call since its
    /// connection opened; absent before that and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub door_runs: Option<AdminDoorRuns>,
    /// (2026-10-08): the room's noise floor at the session's last
    /// capture (a hold's release or a spoken turn's commit) — present once a
    /// capture found a floor; absent before that and from an older gateway.
    /// A measurement only: nothing reads it to decide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub noise_floor: Option<AdminNoiseFloor>,
    /// (2026-10-08): the client recogniser behind the session's
    /// last client-transcribed turn (`"browser"`: Vigil's in-browser
    /// dictation) — set by a `text_utterance` that names its `stt_source`,
    /// cleared by the next spoken turn the gateway's own STT commits. Absent
    /// when the gateway's STT heard the last spoken turn, before any such
    /// turn, and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub stt_source: Option<String>,
    /// (2026-10-11): the owner-scoped readiness this
    /// session's typed `readiness` events carry (slice item 4),
    /// mirrored on its own row — present once either owner (the wake
    /// detector, speech output) changed state on this connection; absent
    /// before that, after the connection goes, and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub readiness: Option<AdminSessionReadiness>,
    /// (avatar-action.v1, 2026-10-14): the session's avatar
    /// routing — its published vocabulary, the actions routed and refused
    /// since the frontend bound, and the last one. Present once the frontend
    /// declared its capabilities; absent before that and from an older
    /// gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub avatar_routing: Option<AdminAvatarRouting>,
    /// (render frame, 2026-10-14): the session's render
    /// routing — the kinds the frontend declared at bind and the renders
    /// sent and dropped since. Present once the frontend declared its
    /// capabilities; absent before that and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub render_routing: Option<AdminRenderRouting>,
    /// The role the frontend declared in its
    /// hello (`full`, `mic`, `speaker`, `ui`). Present once the frontend
    /// declared its capabilities; absent before that and from an older
    /// gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub role: Option<FrontendRole>,
    /// The frontend's declared kind (`overlay`, `vigil`,
    /// `satellite`). Present and absent as `role`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub kind: Option<FrontendKind>,
    /// `true` when the frontend bound text-only (a role
    /// `ui` hello with no PCM: no speech in or out, no recogniser). Present
    /// and absent as `role`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub text_only: Option<bool>,
    /// The session this `ui` connection follows
    /// read-only (`observe_session`). Present while it observes one; absent
    /// otherwise and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub observing: Option<String>,
    /// The frontend's avatar rig as it last reported it
    /// (`rig_report`): kind, manifest id, state, decode path and decode
    /// time, so the Admin shows why the fox shows a still. Present once the
    /// frontend reported since its bind; absent before that, from a
    /// frontend that draws no rig, and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub avatar_rig: Option<AdminAvatarRig>,
    /// The frontend's client word from its hello
    /// (`glyph`, `vigil`, `convo-gpui`, `convo-freya`, `convo`,
    /// `satellite`, `tui`, `other`; admin_markers' `client_word`; added
    /// the two toolkit words). Present once the hello is accepted;
    /// absent before that and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub client: Option<String>,
    /// The session's room (the hello's declared room, else the
    /// gateway's configured default; 1 to 32 characters). Absent as
    /// `client`, and when neither names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub room: Option<String>,
    /// When the connection's session started or last rotated (Unix
    /// ms). Absent before a session started and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable, type = "number")]
    pub started_at_ms: Option<u64>,
    /// The `observe_session` asks refused on this connection since it
    /// bound (only a `ui` row asks). Absent until the first refusal and
    /// from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub observe_refusals: Option<AdminObserveRefusals>,
    /// The frontend's sidecar window (the Glyph's
    /// conversation window) as its last `sidecar_report` named it, so the
    /// Admin's Live sessions row reads "conversation window restarting (1 of
    /// 2)" or "conversation window stopped". Present once the frontend
    /// reported since its bind; absent before that, from a frontend with no
    /// sidecar, and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub sidecar: Option<AdminSidecarHealth>,
    /// The frontend's media routes (its microphone and,
    /// when reported, its speaker) as its last `media_route_report` for each
    /// left them: the acquisition generation and its lifecycle state, so the
    /// Admin's Live sessions row reads "microphone active · generation 3" or
    /// "microphone permission denied · generation 1". At most one per route,
    /// microphone first. Absent before a report since the bind, from a
    /// frontend that reports none, and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub media_routes: Option<Vec<AdminMediaRoute>>,
    /// The device's last `device_audio_report` and its learned profile; absent before one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub device_audio: Option<AdminDeviceAudio>,
    /// A satellite's playback link — its
    /// playback acks and its resumes after a drop — for the Admin's
    /// Satellite fleet card. Present once the session acked a playback or
    /// asked a resume since its bind; absent before that, from a frontend
    /// that declared no playback ack, and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub satellite_playback: Option<AdminSatellitePlayback>,
    /// The ScreenContext presence feed's context as the
    /// gateway last attached it to one of this session's brain turns (the
    /// front app's bundle id, category and idle seconds, and when). Absent
    /// before an attach, from a frontend whose switch is off, and from an
    /// older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub screen_context: Option<AdminScreenContext>,
    /// (docs/contracts/capture.v1.md): the last capture this session
    /// sent with a typed turn, or refused: counts and bytes only. Absent
    /// before a capture and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub capture: Option<AdminCaptureLast>,
    /// The WebSocket link's health — the gateway's own
    /// pings and the frontend's pongs, and (on an observer's row) the
    /// observe lags it resynced. Present once the gateway pinged or the
    /// observer lagged; absent before that and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub link: Option<AdminLinkHealth>,
    /// The brain model the session is pinned to, who set
    /// it (the frontend, the loadout, a switch, the spoken verb, a failover)
    /// and the one "switch back" returns to. Present once the session bound;
    /// absent before that and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub model: Option<AdminSessionModel>,
    /// Reach: the reach route the hello named, bounded
    /// (`ClientReach::bounded`). Absent when it named none, and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub reach: Option<ClientReach>,
    /// The session's faults in plain words, as the gateway words them (`AdminPlainFault`: a sentence and
    /// its next step, at most `ADMIN_PLAIN_FAULTS_MAX`), so every frontend says the same thing. Absent when nothing is
    /// wrong, and from an older gateway (a frontend then says nothing it would have composed itself).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub plain_faults: Option<Vec<AdminPlainFault>>,
}

/// The presence feed's context on its session's Admin
/// row, as the gateway attached it to the latest brain turn: the front app's
/// bundle id (absent when nothing was frontmost), its coarse category, the
/// idle seconds the frontend reported, and when the turn took it (Unix ms).
/// Never a title, never text.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminScreenContext {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub bundle_id: Option<String>,
    pub category: AdminScreenCategory,
    pub idle_s: u32,
    #[ts(type = "number")]
    pub attached_at_ms: u64,
}

/// The presence feed's coarse front-app categories:
/// `editor` (a code or text editor), `browser`, `terminal`, `chat`
/// (messaging and mail), `media` (music, video, podcasts) and `other`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminScreenCategory {
    Editor,
    Browser,
    Terminal,
    Chat,
    Media,
    Other,
    /// A newer gateway's word this reader does not know: the
    /// row still reads; serde's `other` arm must be the last variant.
    #[serde(other)]
    Unknown,
}

impl AdminScreenCategory {
    const KNOWN: [Self; 6] = [
        Self::Editor,
        Self::Browser,
        Self::Terminal,
        Self::Chat,
        Self::Media,
        Self::Other,
    ];

    /// The wire word; `None` for a word this build does not know.
    pub const fn as_str(self) -> Option<&'static str> {
        match self {
            Self::Editor => Some("editor"),
            Self::Browser => Some("browser"),
            Self::Terminal => Some("terminal"),
            Self::Chat => Some("chat"),
            Self::Media => Some("media"),
            Self::Other => Some("other"),
            Self::Unknown => None,
        }
    }

    /// A report's word as this build reads it; `None` for any other.
    pub fn parse(word: &str) -> Option<Self> {
        Self::KNOWN
            .into_iter()
            .find(|category| category.as_str() == Some(word))
    }
}

/// One satellite session's playback link
/// since its bind: the `playback_done` acks the gateway stamped and the last
/// one's `audible_ms`; the `resume_playback` asks it answered (`resumed`,
/// with the chunks replayed in all) and refused (`refused`, the latest closed
/// reason in `last_refusal`); and when the latest of those happened (Unix
/// ms). Counts and closed words only.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSatellitePlayback {
    pub acked: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable, type = "number")]
    pub last_audible_ms: Option<u64>,
    pub resumed: u32,
    pub replayed_chunks: u32,
    pub refused: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub last_refusal: Option<String>,
    #[ts(type = "number")]
    pub last_at_ms: u64,
}

/// One media route on its frontend's Admin row
/// (`ClientControl::MediaRouteReport`, bounded by the gateway): which route,
/// the frontend's acquisition generation for it (1 = its first; a new
/// acquisition, a replacement or a reacquire after a fault counts one more),
/// that generation's lifecycle state, whether an exact device was asked for
/// (never the device's id or label), and when the gateway took the report
/// (Unix ms).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminMediaRoute {
    pub route: AdminMediaRouteKind,
    pub generation: u32,
    pub state: AdminMediaRouteState,
    pub selection: AdminMediaRouteSelection,
    #[ts(type = "number")]
    pub reported_at_ms: u64,
}

/// The media routes a frontend reports: `microphone` (its
/// capture) and `speaker` (its playback output).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminMediaRouteKind {
    Microphone,
    Speaker,
    /// A newer gateway's word this reader does not know.
    #[serde(other)]
    Unknown,
}

impl AdminMediaRouteKind {
    /// The wire word; `None` for a word this build does not know.
    pub const fn as_str(self) -> Option<&'static str> {
        match self {
            Self::Microphone => Some("microphone"),
            Self::Speaker => Some("speaker"),
            Self::Unknown => None,
        }
    }

    /// A report's word as this build reads it; `None` for any other.
    pub fn parse(word: &str) -> Option<Self> {
        [Self::Microphone, Self::Speaker]
            .into_iter()
            .find(|kind| kind.as_str() == Some(word))
    }
}

/// A media route generation's closed lifecycle words.
/// `probing` (the device is being opened); `denied` (permission refused);
/// `unavailable` (no device, or it could not be opened); `stale` (the chosen
/// device is gone or no longer matches); `replacing` (retired on purpose, a
/// successor is pending: a device change, a reset, a reconnect); `active`;
/// `degraded` (the capture died under its owner, a reacquire is pending);
/// `stopping` (teardown was asked and is not yet proven: a track or context
/// would not stop); `settled` (stopped, every track and context released).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminMediaRouteState {
    Probing,
    Denied,
    Unavailable,
    Stale,
    Replacing,
    Active,
    Degraded,
    Stopping,
    Settled,
    /// A newer gateway's word this reader does not know: the
    /// row still reads; serde's `other` arm must be the last variant.
    #[serde(other)]
    Unknown,
}

impl AdminMediaRouteState {
    const KNOWN: [Self; 9] = [
        Self::Probing,
        Self::Denied,
        Self::Unavailable,
        Self::Stale,
        Self::Replacing,
        Self::Active,
        Self::Degraded,
        Self::Stopping,
        Self::Settled,
    ];

    /// The wire word; `None` for a word this build does not know.
    pub const fn as_str(self) -> Option<&'static str> {
        match self {
            Self::Probing => Some("probing"),
            Self::Denied => Some("denied"),
            Self::Unavailable => Some("unavailable"),
            Self::Stale => Some("stale"),
            Self::Replacing => Some("replacing"),
            Self::Active => Some("active"),
            Self::Degraded => Some("degraded"),
            Self::Stopping => Some("stopping"),
            Self::Settled => Some("settled"),
            Self::Unknown => None,
        }
    }

    /// A report's word as this build reads it; `None` for any other.
    pub fn parse(word: &str) -> Option<Self> {
        Self::KNOWN
            .into_iter()
            .find(|state| state.as_str() == Some(word))
    }
}

/// Whether the route's generation asked for the system
/// default device or an exact one the person chose. The choice itself (a
/// device id or label) never leaves the frontend.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminMediaRouteSelection {
    Default,
    Chosen,
    /// A newer gateway's word this reader does not know.
    #[serde(other)]
    Unknown,
}

impl AdminMediaRouteSelection {
    /// The wire word; `None` for a word this build does not know.
    pub const fn as_str(self) -> Option<&'static str> {
        match self {
            Self::Default => Some("default"),
            Self::Chosen => Some("chosen"),
            Self::Unknown => None,
        }
    }

    /// A report's word as this build reads it; `None` for any other.
    pub fn parse(word: &str) -> Option<Self> {
        [Self::Default, Self::Chosen]
            .into_iter()
            .find(|selection| selection.as_str() == Some(word))
    }
}

/// A sidecar window's health on its frontend's Admin row
/// (`ClientControl::SidecarReport`, bounded by the gateway): the window's
/// client word (`convo-gpui`, `convo-freya`, `convo`), its state, the restart
/// it is on (or the restarts used) and the restarts allowed, and when the
/// gateway took the report (Unix ms).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSidecarHealth {
    pub name: String,
    pub state: AdminSidecarState,
    pub restarts: u32,
    pub restart_limit: u32,
    #[ts(type = "number")]
    pub reported_at_ms: u64,
}

/// A sidecar window's closed state words. `running`;
/// `restarting` (it exited unexpectedly and starts again after its wait);
/// `gave_up` (it kept exiting: stopped until the person starts it);
/// `exited` (it quit cleanly, or its frontend stopped it); `failed` (it could
/// not be started: no binary, a refused setting, a failed spawn); `off` (its
/// switch is off, or it waits for its session).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminSidecarState {
    Running,
    Restarting,
    GaveUp,
    Exited,
    Failed,
    Off,
    /// A newer gateway's word this reader does not know: the
    /// row still reads; serde's `other` arm must be the last variant.
    #[serde(other)]
    Unknown,
}

impl AdminSidecarState {
    /// The wire word; `None` for a word this build does not know.
    pub const fn as_str(self) -> Option<&'static str> {
        match self {
            Self::Running => Some("running"),
            Self::Restarting => Some("restarting"),
            Self::GaveUp => Some("gave_up"),
            Self::Exited => Some("exited"),
            Self::Failed => Some("failed"),
            Self::Off => Some("off"),
            Self::Unknown => None,
        }
    }

    /// A report's word as this build reads it; `None` for any other.
    pub fn parse(word: &str) -> Option<Self> {
        [
            Self::Running,
            Self::Restarting,
            Self::GaveUp,
            Self::Exited,
            Self::Failed,
            Self::Off,
        ]
        .into_iter()
        .find(|state| state.as_str() == Some(word))
    }
}

/// (render frame): one session's render routing on its Admin
/// row. `kinds` are the declared `RenderComponentKind` ids the gateway knows
/// (unknown names are not shown); `sent` and `dropped` count since the
/// frontend bound; `last_kind` / `last_dropped` describe the latest render
/// either way.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminRenderRouting {
    pub kinds: Vec<String>,
    pub sent: u32,
    pub dropped: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub last_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub last_dropped: Option<bool>,
    /// When the latest render was routed (Unix ms; 0 = none yet), so the
    /// row's generation moves with it.
    #[serde(default)]
    #[ts(type = "number")]
    pub last_at_ms: u64,
    /// The frontend's receipts since bind: renders it
    /// painted, refused and dropped. Absent until the first receipt (an older
    /// frontend sends none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub receipts: Option<AdminRenderReceipts>,
    /// Who painted the latest render, so the Admin's Render
    /// card says who painted beside the counts: `tool` (the brain's
    /// `pi_show_render`), `preview` (`glyphctl render`), `gateway_events`
    /// (the gateway's own bar) or `brain` (a render with no producer id).
    /// Absent before the first render and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub last_producer: Option<String>,
    /// The brain's `pi_show_render` calls the gateway
    /// closed with no result because their turn ended or was cut
    /// . Absent until the first close and from an older
    /// gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub calls_closed: Option<AdminRenderCallsClosed>,
}

/// A session's `pi_show_render` calls closed with no
/// result, since the frontend bound: `turn_end` when the brain's turn ended
/// before the tool answered, `turn_cut` when the turn was cut (its lease
/// taken); `last_at_ms` is the latest close (Unix ms).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminRenderCallsClosed {
    pub turn_end: u32,
    pub turn_cut: u32,
    #[serde(default)]
    #[ts(type = "number")]
    pub last_at_ms: u64,
}

/// A session's render receipts on its Admin row.
/// `last_outcome` / `last_reason` are the closed words of the latest
/// receipt (`drawn`, `refused` + `bad_body`, ...).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminRenderReceipts {
    pub drawn: u32,
    pub refused: u32,
    pub dropped: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub last_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub last_outcome: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub last_reason: Option<String>,
}

/// (avatar-action.v1): one session's avatar routing on its Admin
/// row. `routed` and `refused` count since the frontend bound; `last` is the
/// latest action either way.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminAvatarRouting {
    pub routed: u32,
    pub refused: u32,
    /// The names the rig published at bind (`avatar_vocabulary`); absent
    /// when it published none (verbs are then checked by name only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub vocabulary: Option<AvatarVocabulary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub last: Option<AdminAvatarLast>,
    /// The last reply's `motion_plan` verdict. Absent
    /// until a reply was planned since the frontend bound, and from an
    /// older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub motion_plan: Option<AdminAvatarMotionPlan>,
    /// The frontend's per-action receipts since it bound. Absent
    /// until the first receipt (an older frontend sends none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub receipts: Option<AdminAvatarReceipts>,
    /// Whether the session plans its replies' motion
    /// now (`on`), or which switch turned it off: the frontend's
    /// (`off_by_switch`, its `motion_plan_switch`) or the station's
    /// (`off_by_config`, `[decision_shadow] motion_plan = false`). Absent
    /// from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub motion_plan_state: Option<AdminMotionPlanState>,
}

/// A session's motion plan on its Admin row: `on`, or
/// off by the frontend's switch, or off by the gateway's config.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminMotionPlanState {
    On,
    OffBySwitch,
    OffByConfig,
    /// A newer gateway's word this reader does not know: the
    /// row still reads; serde's `other` arm must be the last variant.
    #[serde(other)]
    Unknown,
}

impl AdminMotionPlanState {
    /// The session's state from the station's config and the frontend's
    /// switch (the config is the ceiling).
    pub const fn of(config_on: bool, switch_on: bool) -> Self {
        match (config_on, switch_on) {
            (false, _) => Self::OffByConfig,
            (true, false) => Self::OffBySwitch,
            (true, true) => Self::On,
        }
    }

    /// The wire word; `None` for a word this build does not know.
    pub const fn as_str(self) -> Option<&'static str> {
        match self {
            Self::On => Some("on"),
            Self::OffBySwitch => Some("off_by_switch"),
            Self::OffByConfig => Some("off_by_config"),
            Self::Unknown => None,
        }
    }
}

/// The last `avatar_motion_plan` verdict on an Admin row,
/// in the trace row's closed words: `decision` is `act`, `still`,
/// `not_asked` or the abstain reason (`low_margin`, `abstained`, ...);
/// `margin` the operation's margin when the model answered one; `fell_back`
/// whether the lexicon picked; `verb` the action's verb when one was
/// picked; `stale` a verdict for a turn that was no longer current (not
/// sent); `at_ms` when it landed (Unix ms). Never the reply.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminAvatarMotionPlan {
    pub decision: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub margin: Option<f64>,
    pub fell_back: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub verb: Option<String>,
    pub stale: bool,
    #[ts(type = "number")]
    pub at_ms: u64,
}

/// A session's per-action avatar receipts on its Admin row (the
/// frontend's `avatar_receipt` for each `avatar_action` it was sent):
/// the actions it painted and refused since bind, and the latest receipt's
/// verb, outcome and reason.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminAvatarReceipts {
    pub drawn: u32,
    pub refused: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub last_verb: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub last_outcome: Option<AvatarReceiptOutcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub last_reason: Option<AvatarReceiptReason>,
}

/// What a frontend did with one `avatar_action`: `drawn` (its rig
/// applied it) or `refused` (it would not; `AvatarReceiptReason` says why).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AvatarReceiptOutcome {
    Drawn,
    Refused,
}

impl AvatarReceiptOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Drawn => "drawn",
            Self::Refused => "refused",
        }
    }
}

/// Why a frontend refused an `avatar_action` it was sent (a closed
/// set; the trace and the Admin name it, never the argument).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AvatarReceiptReason {
    /// The frontend did not declare the verb.
    Undeclared,
    /// The name is not one its rig draws.
    UnknownArgument,
    /// The frontend has no rig on screen to draw it.
    NoRig,
}

impl AvatarReceiptReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Undeclared => "undeclared",
            Self::UnknownArgument => "unknown_argument",
            Self::NoRig => "no_rig",
        }
    }
}

/// The latest avatar action on an Admin row. `argument` is the
/// verb's name argument (the expression, the animation, the state or the
/// focus target), absent for `clear` and for an action refused before its
/// argument could be read; `at_ms` the wall-clock instant (Unix ms, a JSON
/// number).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminAvatarLast {
    pub verb: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub argument: Option<String>,
    pub outcome: AdminAvatarOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub reason: Option<AvatarRefusalReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source: Option<String>,
    #[ts(type = "number")]
    pub at_ms: u64,
}

/// The kind of avatar rig a frontend draws — `portrait`
/// (Vigil's sprite faces) or `clip` (a whole-body rig of one animated clip
/// per state, the owner's vulpi fox).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AvatarRigKind {
    Portrait,
    Clip,
    /// A face drawn from a face-state table (a face
    /// satellite: stack-chan's eight emotions folded onto the art it has).
    /// A client sends it only to a gateway that offers `rig_face`.
    Face,
}

impl AvatarRigKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Portrait => "portrait",
            Self::Clip => "clip",
            Self::Face => "face",
        }
    }
}

/// How a clip rig turns the drawn clip into pixels —
/// `img` (the browser plays the clip itself; nothing decoded), `still`
/// (reduced motion: one frame), or a frame decoder for an effects pass
/// (`image_decoder` WebCodecs, `snapshots` half-size bitmaps, `atlas` the
/// full-size fallback).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AvatarRigDecode {
    Img,
    Still,
    ImageDecoder,
    Snapshots,
    Atlas,
    /// The `<img>` still shows under the effects pass
    /// while the pass's frames decode (a client sends it only to a gateway
    /// that offers `rig_decode_under_pass`; to an older one it is `img`).
    ImgUnderPass,
    /// A face rig drawn from its face-state table (sprites
    /// or shapes per emotion). Sent only to a gateway that offers `rig_face`.
    Table,
    /// A face rig drawn as text (the fixture satellite's
    /// table as lines). Sent only to a gateway that offers `rig_face`.
    Text,
}

impl AvatarRigDecode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Img => "img",
            Self::Still => "still",
            Self::ImageDecoder => "image_decoder",
            Self::Snapshots => "snapshots",
            Self::Atlas => "atlas",
            Self::ImgUnderPass => "img_under_pass",
            Self::Table => "table",
            Self::Text => "text",
        }
    }
}

/// One session an `observe_ambiguous` (or
/// `observe_unknown_session`) refusal names, so the observer offers a picker
/// instead of guessing: its id, the frontend's client word (`glyph`,
/// `vigil`, `convo-gpui`, `convo-freya`, `convo`, `satellite`,
/// `tui` or `other`, from the hello's `client` through admin_markers'
/// `client_word`), its declared
/// kind, its room (the declared one, else the gateway's default) and when
/// its session started (Unix ms). Ids and closed words only.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct ObserveCandidate {
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub client: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub kind: Option<FrontendKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub room: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable, type = "number")]
    pub started_at_ms: Option<u64>,
}

/// The `observe_session` asks the gateway refused on
/// one observer's connection since it bound: how many, the latest closed
/// code (`observe_ambiguous`, ...) and when (Unix ms). The Admin's Live
/// sessions row says it, so a window retrying in silence shows.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminObserveRefusals {
    pub count: u32,
    pub last_code: String,
    #[ts(type = "number")]
    pub last_at_ms: u64,
}

/// The avatar rig on a session's Admin row, as the
/// frontend last reported it (`ClientControl::RigReport`): its kind, the
/// rig manifest's id, the state drawn, the decode path and the drawn clip's
/// decode time. `at_ms` is when the gateway took the report (Unix ms).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminAvatarRig {
    pub kind: AvatarRigKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub manifest_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub decode: Option<AvatarRigDecode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub decode_ms: Option<u32>,
    #[ts(type = "number")]
    pub at_ms: u64,
    /// The bytes the drawn clip's decoded frames hold
    /// (the reliable memory number: thinking 19.7 MB at a half, 4.9 MB at a
    /// quarter), so the Admin's rig line shows the decoded memory. Absent
    /// when nothing is decoded and from an older client or gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable, type = "number")]
    pub held_bytes: Option<u64>,
    /// The snapshot scale the frames are kept at, in
    /// percent of the clip's size (25, 50, 100). Absent with `held_bytes`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub scale_pct: Option<u16>,
    /// What a face rig painted for `state` when its art
    /// folds the state onto another (`sleepy` drawn as `sad`). Absent when
    /// the state is drawn as itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub drawn_as: Option<String>,
    /// A face rig's mood layer — the gateway's last mood
    /// and the emotion the rig folds it onto — so the Admin's avatar card
    /// reads "mood: wry → doubtful". Absent with no mood layer, from a rig
    /// that has none, and from an older client or gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub mood: Option<AvatarRigMood>,
}

/// A face rig's mood layer as it reports it: the mood word
/// it took from the gateway's `mood` event (`name`, ≤ 64 chars) and the face
/// emotion its fold turned it into (`folds_to`, ≤ 64 chars). Both are rig
/// words: the gateway bounds them like the rig's state.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AvatarRigMood {
    pub name: String,
    pub folds_to: String,
}

/// Whether the gateway sent the action to the frontend.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminAvatarOutcome {
    Routed,
    Refused,
}

/// (avatar-action.v1 "Refusals"): why the gateway refused an
/// avatar action.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AvatarRefusalReason {
    /// The `type` is not one of the five verbs.
    UnknownAction,
    /// The frontend did not declare the verb (an empty set declares none).
    Undeclared,
    /// An unknown key, a closed value outside its set, a missing name, or a
    /// name outside the rig's published vocabulary.
    UnknownArgument,
    /// A number outside its bound, or a name over 64 chars.
    OutOfRange,
}

impl AvatarRefusalReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UnknownAction => "unknown_action",
            Self::Undeclared => "undeclared",
            Self::UnknownArgument => "unknown_argument",
            Self::OutOfRange => "out_of_range",
        }
    }
}

/// (2026-10-08): one capture's room reading on its Admin row.
/// `floor_dbfs` is the 10th percentile of the microphone's frame level over
/// the trailing `window_s` (at most 60 s); `snr_db` the capture's peak over
/// that floor (a lower bound on its SNR), absent when the capture had no
/// level. The gateway's `capture_noise_floor` trace row carries the same
/// numbers per capture.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminNoiseFloor {
    #[serde(serialize_with = "crate::shortest_f32::serialize")]
    pub floor_dbfs: f32,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::shortest_f32::option::serialize"
    )]
    #[ts(optional = nullable)]
    pub snr_db: Option<f32>,
    #[serde(serialize_with = "crate::shortest_f32::serialize")]
    pub window_s: f32,
}

/// (2026-10-04): one session's tool-door runs on its Admin row.
/// `open` counts the runs in flight — typed `invoke_tool` calls and the read
/// verb's page fetches, at most the door's four-run cap; `busy_refused`
/// counts the calls that cap answered `busy` since the session bound.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDoorRuns {
    pub open: u32,
    pub busy_refused: u32,
    /// The longest bound (seconds) any open run lives under — the
    /// configured door, or a call's own `timeout_secs` when it asked for
    /// more. Absent with no run open, and from a gateway that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub longest_bound_s: Option<u32>,
    /// What holds the session's herdr dispatch slot, as
    /// the door's closed word for its open `pi_herdr_dispatch` calls:
    /// `mutating` (a prepare, pipeline, plain advance, close, … is open: the
    /// next mutating call is refused `busy`), else `wait` (only report waits
    /// are open), else `read` (only a list or preflight). Absent with no
    /// dispatch call open, and from a gateway that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub dispatch: Option<String>,
    /// The dispatch-conflict refusals (`busy` for a second mutating
    /// call, or a second open call on one pipeline) since the session bound,
    /// beside the four-run cap's `busy_refused`. Absent while zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub dispatch_busy: Option<u32>,
}

/// The closed words of [`AdminDoorRuns::dispatch`].
pub const ADMIN_DOOR_DISPATCH_WORDS: [&str; 3] = ["read", "wait", "mutating"];

/// One open STT fault on an Admin session row. `since_ms` is
/// the wall-clock instant the recogniser was lost (Unix ms, a JSON number);
/// `reason` the closed word that lost it — an `stt_error` reason
/// (`transport_closed`, `transport_read_failed`, `duplicate_ready`) or
/// `send_failed` when a microphone frame was refused first; `on_fault` the
/// arm that kept the session up.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSttFault {
    #[ts(type = "number")]
    pub since_ms: u64,
    pub reason: String,
    pub on_fault: AdminSttOnFault,
}

/// The `[stt] on_fault` arm an open fault runs under. Only
/// `text_only` keeps a faulted session (and so a fault row) alive.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminSttOnFault {
    TextOnly,
}

/// /: which lane produced the presence's current turn.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminPresenceSource {
    None,
    Operator,
    GatewayReport,
    DirectReadout,
    BackgroundRelay,
    HerdrNotice,
}

/// Who the current assistant speech is addressed to. A body captures its
/// look-at pose on `operator` and leaves the head free on `room`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminPresenceAnchor {
    Operator,
    Room,
}

/// How the brain's last tool call ended — pi's own `isError`
/// verdict (`tool_execution_end`), so the face shows success or error from
/// the outcome itself rather than guessing from the tool's name.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum BrainToolOutcome {
    Ok,
    Error,
}

/// (vulpine §3.2): the radio procedure words, closed
/// table plus the alias and the spoken cancel. Nothing free-form crosses
/// the wire. `niner_over` is reserved; the closer is not yet reported.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProcedureWord {
    Alias,
    Roger,
    Cancel,
    Sitrep,
    NinerOver,
    OverAndOut,
    /// The spoken restart ("start over" / "start again" /
    /// "fresh start" / "restart"); `completed` once the brain continuity
    /// has been restarted in place.
    StartOver,
    /// Spoken continuation hold ("stand by" / "wait one" / "hold on").
    StandBy,
}

/// What became of a procedure word: `heard` (matched), `completed` (its
/// effect landed), `refused` / `blocked` (reserved for the guarded cases).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProcedureOutcome {
    Heard,
    Completed,
    Refused,
    Blocked,
}

/// (vulpine §3.4): a gateway-owned chip. One live chip per
/// kind; a newer one of the same kind supersedes the older.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ChipKind {
    /// The radio-discipline family (go ahead, roger, cancelled, session
    /// closed, too long, request lost, too far).
    Radio,
    Mood,
    /// A ringing alarm (`alarm_ringing` until answered
    /// or expired, then `alarm_acked` / `alarm_snoozed` / `alarm_cancelled`
    /// / `alarm_expired`).
    Alarm,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ChipTone {
    Armed,
    Ok,
    Lost,
    Info,
    Mood,
}

/// Why a chip went away — so "expired quietly" is a reason, not a special
/// case.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ChipClearReason {
    Expired,
    Superseded,
    Consumed,
}

/// One live chip as `get_state` reports it (`ttl_ms` is the
/// remaining time, 0 = until cleared).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct FrontendChip {
    #[ts(type = "number")]
    pub id: u64,
    pub kind: ChipKind,
    pub text_key: String,
    pub tone: ChipTone,
    pub turn_id: Option<String>,
    #[ts(type = "number")]
    pub ttl_ms: u64,
    #[ts(type = "number")]
    pub seq: u64,
    /// The chip's tap action, as `chip` carried it. Additive within protocol 5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub action: Option<ChipAction>,
}

/// (vulpine §3.3): who chose the current mood — the brain's
/// reply-opening tag, or (reserved) a per-render override.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MoodSource {
    Brain,
    Render,
}

/// The operator's verdict on a mood, from the client. Lands in traces and
/// the panel only — never in the brain (data-first).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MoodVerdict {
    Fits,
    Wrong,
}

/// One touch on a satellite's controls, as the device reported
/// it. `kind` tags the control.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum SatelliteInput {
    /// The center button.
    ButtonPress { press: SatellitePress },
    /// The dial: `delta` clicks (clockwise positive), or an absolute
    /// `value` (0-100) from a device that reports a position. A frame with
    /// neither is traced and ignored.
    Dial {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        delta: Option<i32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        value: Option<u8>,
    },
    /// The hardware mute switch's new position.
    Mute { on: bool },
}

/// How the center button was pressed.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SatellitePress {
    Single,
    Double,
    Long,
}

/// What a `ReadingControl` does to the read in flight. The
/// cursor survives every one of them, `Stop` included — stopping a read parks
/// it, and starting the same page again resumes from where it stopped.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ReadingAction {
    /// Park the cursor at the next segment boundary.
    Pause,
    /// Speak on from the cursor.
    Resume,
    /// Skip the segment at the cursor.
    Next,
    /// Step the cursor back one segment.
    Previous,
    /// Cursor to the top, still paused or reading as it was.
    Restart,
    /// Park the cursor and close the read.
    Stop,
    /// Say where the read stands, without moving it.
    Where,
}

/// The two edges of the hold-to-talk key.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DictationHoldState {
    /// The key went down: the capture is dictation until `released`.
    Pressed,
    /// The key came up: endpoint, and settle the held words into one
    /// `dictation_text`.
    Released,
}

/// Where a hold's capture comes from. Absent on the
/// frame means `mic` (every client before the field). The gateway marks its
/// trace rows and the Admin dictation window with it; the capture itself is
/// the same binary PCM either way.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DictationHoldSource {
    /// The client's own microphone.
    Mic,
    /// PCM fed into the client from outside it (`glyphctl dictation feed`:
    /// a remote's microphone or a FIFO) while the client's microphone is
    /// closed.
    Remote,
}

/// How a settled hold-to-talk dictation is delivered to the client.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DictationDeliveryMode {
    /// Raw words, pasted immediately on release.
    Literal,
    /// Deterministic cleanup (plus optional LLM tidy) on release, then pasted immediately.
    CleanPaste,
    /// Hold for interactive review (Send / Plain / Scratch).
    Review,
}

impl DictationDeliveryMode {
    pub fn resolve(delivery: Option<Self>, literal: bool) -> Self {
        delivery.unwrap_or(if literal { Self::Literal } else { Self::Review })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Literal => "literal",
            Self::CleanPaste => "clean_paste",
            Self::Review => "review",
        }
    }
}

/// Raw means literal: the cleanup is opt-in per hold.
fn dictation_hold_literal_default() -> bool {
    true
}

/// The app that had the focus when the hold-to-talk key went
/// down — the Glyph's record of where the words are meant to land. Either
/// field may be absent (a focus the client could not read).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct DictationFocus {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable, type = "number")]
    pub pid: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub bundle_id: Option<String>,
}

/// /: who settled a `dictation_text`, which decides
/// who types it. `hold` = the hold-to-talk capture; the CLIENT inserts the
/// words at its own caret and answers with `dictation_inserted`. `verb` =
/// the spoken "type this" verb; the gateway's screen route typed the words
/// already, so the client must NOT insert them — it may verify the field
/// and answer with `dictation_inserted` so "scratch that" can erase them.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DictationSource {
    Hold,
    Verb,
}

/// The release's batch reconcile of a streamed hold — the
/// client typed `typed_chars` characters (Unicode scalar values) of the
/// stream ahead of the release; `append` types `text` after them (the final
/// starts with them), `replace` replaces them with the whole `text` in one
/// write. Absent when nothing was typed ahead.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct DictationStreamReconcile {
    #[ts(type = "number")]
    pub typed_chars: u32,
    pub kind: DictationReconcileKind,
}

/// `append` the rest, or `replace` the typed-ahead characters.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DictationReconcileKind {
    Append,
    Replace,
}

/// The screen agent's write receipt for one dictation, as the
/// client relays it — where the words landed and how the agent can tell,
/// later, whether they are still there untouched. The gateway keeps the
/// latest per `request_id` and hands `receipt_id` back on
/// `erase_last_insert`; whether the binding is still intact is the agent's
/// call AT ERASE TIME (it asks the field), never a stored flag.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct InsertProof {
    /// The agent's receipt id, opaque to the gateway.
    pub receipt_id: String,
    /// The inserted range in the field's own units (UTF-16 offsets).
    #[ts(type = "number")]
    pub location: i64,
    #[ts(type = "number")]
    pub length: i64,
    /// What landed, in characters.
    #[ts(type = "number")]
    pub chars: u32,
    /// The agent can read the range back and compare it (a `range`
    /// binding); `false` means it can only tell by its input epoch.
    pub text_provable: bool,
    pub binding: InsertBinding,
}

/// The screen agent refused a dictation at the moment of
/// typing, relayed on `dictation_inserted` in place of a proof. A reason
/// word and bundle ids only; never the words.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct InsertRefusal {
    /// The agent's reason word (`target_changed_app`, `secure_field`, ...;
    /// `insert_failed` when the client could not read one).
    pub reason: String,
    /// The bundle id the key went down in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub expected: Option<String>,
    /// The bundle id in front when the agent refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub actual: Option<String>,
}

/// How the agent proves an insert is untouched — by reading
/// the inserted range back (`range`, keyvox / LiveTranscribe) or by its
/// input epoch alone (`epoch`, mulligan's fallback).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum InsertBinding {
    Range,
    Epoch,
}

/// What the agent's erase did, as the client relays it on
/// `dictation_erased`. Only `erased` removed the words; the rest left the
/// field alone and the gateway says why.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum EraseOutcome {
    Erased,
    /// The binding was not intact: the field was edited or the focus moved.
    Refused,
    /// The agent could not prove what is in the range, so it did not touch it.
    Unverified,
    Interrupted,
    Failed,
}

/// The operator's answer to a review (a `literal = false` held
/// dictation shown raw beside its tidy before anything is typed). `send` =
/// type the tidy, `plain` = type the raw words, `scratch` = type nothing,
/// `timeout` = the client's review window closed with nothing typed.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DictationReviewChoice {
    Send,
    Plain,
    Scratch,
    Timeout,
}

/// The deletion-only guard's verdict on one tidy
/// (ported in `ws/dictation_tidy.rs`).
/// `passed = false` means the tidy is refused and the client offers the
/// raw words only ("plain only").
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct DictationTidyGuard {
    /// Sotto's ratio: raw words the tidy kept, over the raw words (0..1).
    pub kept_word_ratio: f64,
    /// Mindtalk's rule: every tidy word is a raw word, in raw order.
    pub deletions_only: bool,
    pub passed: bool,
    /// Why the guard refused (`new_word`, `reordered`, `collapsed`, `grew`,
    /// `retold`, `assistant_phrase`, `empty`, `timeout`, `no_brain`, …).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub reason: Option<String>,
    /// Who tidied: `rules` (no spoken restart: the deterministic pass) or
    /// `model` (the brain lane, no tools).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source: Option<String>,
}

/// The owner's five presence states (decided 2026-09-04): one enum,
/// never overlapping. `idle` = not bound (later: mic off); `listening` =
/// bound, mic open, waiting; `armed` = the request ear is open; `thinking`
/// = dispatched, no audio yet; `speaking` = audio delivered, not retired.
/// Barge-in is the `speaking → armed | listening` transition, not a state.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminPresencePhase {
    Idle,
    Listening,
    Armed,
    Thinking,
    Speaking,
}

/// `[invocation] mode` as the presence carries it, so no client guesses
/// whether un-armed speech opens the ear (`off`/`shadow`: it does;
/// `cancel_assistant`: only the wake does).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminPresenceRadioMode {
    Off,
    Shadow,
    CancelAssistant,
}

/// What put the operator in `room`. `away` = the household
/// person is not home (no room); the others name the evidence, strongest
/// first.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminRoomPresenceSource {
    Explicit,
    FrontendTurn,
    Occupancy,
    Media,
    Away,
    /// The operator's own devices heard nearest a room's BLE scanner (the puck).
    Ble,
}

/// The presence contract itself. `idle_s` is derived at read
/// time and is 0 whenever the phase is armed, thinking, or speaking.
/// `room` is coarse and bounded: the current room, what said
/// so, since when, and whether that evidence is still fresh.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPresenceState {
    pub bound: bool,
    pub phase: AdminPresencePhase,
    pub radio_mode: AdminPresenceRadioMode,
    #[ts(type = "number")]
    pub idle_s: u64,
    pub anchor: Option<AdminPresenceAnchor>,
    pub last_activity_at_ms: AdminDecimalU64,
    pub turn_id: Option<String>,
    pub source: AdminPresenceSource,
    #[serde(default)]
    pub room: Option<String>,
    #[serde(default)]
    pub room_source: Option<AdminRoomPresenceSource>,
    #[serde(default)]
    pub room_since_ms: Option<AdminDecimalU64>,
    #[serde(default)]
    pub room_fresh: bool,
    /// A call is live on the operator's machine (camera running
    /// or a call app holding the mic); proactive speech holds while true.
    #[serde(default)]
    pub in_call: bool,
    /// `call_app_mic`, `camera_and_mic`, `browser_mic`, `camera_only`.
    #[serde(default)]
    pub call_evidence: Option<String>,
    /// The app the evidence names ("Zoom"), when it names one.
    #[serde(default)]
    pub call_app: Option<String>,
    /// The tool pi is running right now, while it runs one.
    #[serde(default)]
    pub brain_tool: Option<String>,
    /// How the last tool call ended, from its end until the
    /// next tool starts or the turn ends.
    #[serde(default)]
    pub brain_tool_outcome: Option<BrainToolOutcome>,
    /// `true` while the session's mic is muted (the
    /// satellite's switch or a long press); absent otherwise, so an older
    /// Admin reads the state unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub mic_muted: Option<bool>,
    /// Where BLE presence last moved, and when.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub room_ble_flip: Option<AdminRoomBleFlip>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPresenceTransition {
    pub generation: AdminDecimalU64,
    pub observed_at_ms: AdminDecimalU64,
    pub event: String,
    pub state: AdminPresenceState,
}

/// `history` is oldest-first and bounded; `truncated` is set once older
/// transitions have fallen off the ring. (Field docs stay here: ts-rs
/// renders per-field docs with trailing whitespace the diff-check hook
/// refuses.)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPresenceSnapshot {
    pub protocol_version: u32,
    pub observation_generation: AdminDecimalU64,
    pub observed_at_ms: AdminDecimalU64,
    pub state: AdminPresenceState,
    pub history: Vec<AdminPresenceTransition>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSnapshot {
    pub protocol_version: u32,
    pub revision: String,
    pub fields: Vec<AdminConfigField>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminMutationPlan {
    pub protocol_version: u32,
    pub request_id: String,
    pub base_revision: String,
    pub target_revision: String,
    pub changes: Vec<AdminConfigChange>,
    pub apply_mode: AdminApplyMode,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum AdminResponse {
    Snapshot {
        snapshot: AdminSnapshot,
    },
    MutationPlan {
        plan: AdminMutationPlan,
    },
    /// The overlay holds the change. `revision` is the new desired revision; the change
    /// shows once the gateway reloads its config (`pending_restart`: every apply until a live config seam exists).
    ConfigApplied {
        request_id: String,
        revision: String,
        apply_mode: AdminApplyMode,
        pending_restart: bool,
    },
    Health {
        health: AdminHealthSnapshot,
    },
    MicRecalibration {
        outcome: String,
        reason: Option<String>,
        #[serde(serialize_with = "crate::shortest_f32::option::serialize")]
        before_db: Option<f32>,
        #[serde(serialize_with = "crate::shortest_f32::option::serialize")]
        after_db: Option<f32>,
        #[serde(serialize_with = "crate::shortest_f32::option::serialize")]
        speech_peak_db: Option<f32>,
    },
    /// Acknowledgement only — the actual CLI outcome lands later as an
    /// Admin runtime event (`frontend_control`).
    FrontendControlAck {
        accepted: bool,
        action: String,
        reason: Option<String>,
    },
    /// The live notification mute (`SetNotifyMute`).
    NotifyMute {
        muted: bool,
    },
    /// `StartBackgroundWork` accepted. Queued, not yet run: the
    /// memo becomes a turn when a bound session is idle (`memo_turn_injected`
    /// on that session's trace). `duplicate` = this `(source, ref_id)` was
    /// accepted before and nothing new was queued; `queued` = questions now
    /// waiting.
    MemoTarget {
        target: AdapterWorkTarget,
    },
    BackgroundWorkQueued {
        request_id: String,
        duplicate: bool,
        queued: u32,
    },
    Performance {
        performance: AdminPerformanceSnapshot,
    },
    Events {
        events: AdminEventSnapshot,
    },
    Presentation {
        presentation: AdminPresentationSnapshot,
    },
    VoiceSnapshot {
        presentation: Box<AdminPresentationSnapshot>,
        live_sessions: Vec<AdminVoiceLiveSession>,
        room_endpoints: Vec<AdminVoiceRoomEndpoint>,
    },
    Presence {
        presence: AdminPresenceSnapshot,
    },
    Home {
        home: AdminHomeSnapshot,
    },
    /// /: the announcement governor projection.
    Announcements {
        announcements: AdminAnnouncementsSnapshot,
    },
    RoomSpeakers {
        room_speakers: AdminRoomSpeakersSnapshot,
    },
    /// Contract 3: the receipt of one `HomeAct`.
    HomeAction {
        action: Box<AdminHomeAction>,
    },
    /// The receipt of one `WriteSelection`.
    SelectionWrite {
        selection_write: AdminSelectionWrite,
    },
    /// /: the operator's calendar read.
    Calendar {
        calendar: AdminCalendar,
    },
    /// Pi spend from the session files.
    PiSpend {
        pi_spend: AdminPiSpendSnapshot,
    },
    /// The decision shadow's health.
    DecisionShadow {
        decision_shadow: AdminDecisionShadowSnapshot,
    },
    HomeActions {
        home_actions: AdminHomeActionsSnapshot,
    },
    Fleet {
        fleet: AdminFleetSnapshot,
    },
    /// The approval queue and learned trust.
    Approvals {
        approvals: AdminApprovalsSnapshot,
    },
    /// The latest camera frames (names and ages, on disk).
    CameraFrames {
        camera_frames: AdminCameraFramesSnapshot,
    },
    /// What one `CameraPtz` did.
    CameraPtz {
        camera_ptz: AdminCameraPtzResult,
    },
    /// One part of a frame's JPEG.
    CameraFrameBytes {
        frame_bytes: AdminCameraFrameBytes,
    },
    /// The frame behind one announcement record.
    AnnouncementFrame {
        frame: AdminCameraFrame,
    },
    /// Written ⇄ spoken per render.
    SpeechText {
        speech_text: AdminSpeechTextSnapshot,
    },
    /// Brain-tool receipts and per-tool counters.
    ToolReceipts {
        tool_receipts: AdminToolReceiptsSnapshot,
    },
    /// The brain-tool catalog with the live counters joined.
    ToolCatalog {
        tool_catalog: AdminToolCatalogSnapshot,
    },
    /// Pipelines and task reports.
    Dispatch {
        dispatch: AdminDispatchSnapshot,
    },
    /// The receipt of one `SttFaultInject` — the fault is
    /// queued on `session_id`'s loop, which reports it on its next pass
    /// (`stt_fault_injected`, then `stt_error_sent` on that session's trace).
    SttFaultInjected {
        session_id: String,
        reason: SttErrorReason,
    },
    Error {
        protocol_version: u32,
        request_id: Option<String>,
        code: String,
        message: String,
    },
    /// The Catalog index as the gateway read and checked it.
    Catalog {
        catalog: AdminCatalogSnapshot,
    },
    /// The herdr pipelines, closed words and short names only.
    Pipelines {
        pipelines: AdminPipelinesSnapshot,
    },
    /// The per-loadout tool states.
    ToolToggles {
        tool_toggles: AdminToolTogglesSnapshot,
    },
    /// The gateway's watches.
    Watches {
        watches: AdminWatchesSnapshot,
    },
    /// One topic of vulpine's report on itself.
    VulpineReport {
        report: Box<AdminVulpineReport>,
    },
    /// The Sounds card.
    Sounds {
        sounds: Box<AdminSoundsSnapshot>,
    },
    /// The Sound inbox card.
    SoundInbox {
        inbox: Box<AdminSoundInbox>,
    },
    /// One part of a clip's audio, for the owner's Admin to play in memory.
    SoundClipAudio {
        audio: AdminSoundClipAudio,
    },
    /// The Recent turns card.
    TurnOutcomes {
        outcomes: Box<AdminTurnOutcomes>,
    },
    /// The Wake inbox card.
    WakeInbox {
        inbox: Box<AdminWakeInbox>,
    },
    /// One part of a wake's audio, for the owner's Admin to play in memory.
    WakeClipAudio {
        audio: AdminWakeClipAudio,
    },
    /// The Label queue.
    LabelQueue {
        queue: Box<AdminLabelQueue>,
    },
    /// One part of a turn's audio, for the owner's Admin to play in memory.
    LabelClipAudio {
        audio: AdminLabelClipAudio,
    },
    /// The Direct verbs card.
    DirectVerbs {
        verbs: Box<AdminDirectVerbs>,
    },
    /// The MCP catalog card.
    McpCatalog {
        catalog: Box<AdminMcpCatalog>,
    },
    /// The Hardpoints card.
    Hardpoints {
        hardpoints: Box<AdminHardpoints>,
    },
    /// The Hook consumers card.
    HookConsumers {
        consumers: Box<AdminHookConsumers>,
    },
    /// The Paired devices card (with a fresh invitation after `Pair`, a receipt after `Revoke`).
    Reach {
        reach: Box<AdminReach>,
    },
    /// The setup census (the Admin's Setup section).
    SetupCensus {
        census: Box<AdminSetupCensus>,
    },
    /// An Install herdr-core confirm, start or progress.
    HerdrCoreInstall {
        install: Box<AdminHerdrCoreInstall>,
    },
    /// The Frontier agents card.
    FrontierAgents {
        agents: Box<AdminFrontierAgents>,
    },
    /// The message book.
    PeerMessages {
        book: Box<AdminPeerBook>,
    },
    /// One decision probe's answer.
    DecisionProbe {
        probe: Box<AdminDecisionProbe>,
    },
    /// A gateway op's plan, receipt or refusal.
    Op {
        op: Box<AdminOpAnswer>,
    },
    /// Packs: every packs answer (view, plan, job, receipts, unavailable, refused).
    Packs {
        packs: Box<AdminPacks>,
    },
}

/// /: one Catalog package as the index lists it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminCatalogPackage {
    /// `agent | persona | pi_extension | retrieval_sources` (closed; anything
    /// else is an `unknown_kind` failure and still listed).
    pub kind: String,
    pub id: String,
    /// The declared version (`N`, `N.N` or `N.N.N`); null = none declared.
    pub version: Option<String>,
    /// `repo` (bytes in git) or `external` (a digest-pinned manifest).
    pub source: String,
    /// Repo-relative root of the package.
    pub root: String,
    /// Entry points relative to `root`.
    pub entry_points: Vec<String>,
    /// `sha256:<hex>` over the entry points, as the index tool computed it.
    pub digest: String,
    /// No failure names this package.
    pub valid: bool,
}

/// One typed validation failure (
/// "Validation contract").
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminCatalogFailure {
    /// `unknown_kind | duplicate_id | bad_version | missing_entry |
    /// stale_index | index_unreadable | index_missing`.
    pub kind: String,
    /// `<kind>/<id>`, or null for an index-level failure.
    pub package: Option<String>,
    pub detail: String,
    /// `tool` (recorded in the index by its writer) or `gateway` (found when
    /// the gateway read it).
    pub by: String,
}

/// /: the Catalog projection. Read-only: the gateway
/// reads the index file at request time and keeps no state.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminCatalogSnapshot {
    pub protocol_version: u32,
    /// When the gateway read and checked the index (this response).
    pub validated_at_ms: AdminDecimalU64,
    /// Repo-relative path of the index file.
    pub index_path: String,
    /// `sha256:<hex>` over every package's kind, id and digest; null when the
    /// index could not be read.
    pub inputs_digest: Option<String>,
    /// The `catalog/` namespace exists ('s move has happened).
    pub migrated: bool,
    pub packages: Vec<AdminCatalogPackage>,
    pub failures: Vec<AdminCatalogFailure>,
    /// (CAT-02): the bind-time Catalog check — its mode
    /// and what the binds since the gateway started found. The packages a
    /// bind found drifted or unindexed are `failures` with `by: "bind"`.
    /// Absent from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub bind_check: Option<AdminCatalogBindCheck>,
}

/// (CAT-02): the gateway re-checks, at every loadout
/// bind, the Catalog packages the session loads against the index beside
/// them, and refuses per its `[catalog] bind_check` mode.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminCatalogBindCheck {
    /// `strict` (refuse drift and anything the index does not name),
    /// `drift` (refuse drift, record the rest) or `observe` (refuse nothing).
    pub mode: String,
    /// Binds checked since the gateway started.
    pub binds: u32,
    /// Binds the check refused since the gateway started.
    pub refused: u32,
    /// When the last bind was checked; null before the first.
    pub last_at_ms: Option<AdminDecimalU64>,
}

/// /: one vulpine home subject (`kitchen/player`,
/// `office/light`, `camera-1/car`) as the bridge last saw it. The subject
/// is fox9-owned; what the upstream calls it lives in the adapter's map.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHomeSubject {
    pub subject: String,
    /// `media_player | light | occupancy | person | camera | other`.
    pub kind: String,
    /// The upstream's raw state string, verbatim.
    pub state: String,
    pub changed_at_ms: AdminDecimalU64,
}

/// One governor decision as Admin shows it. `summary` is the
/// spoken line (owner-local; the governor itself never saw it).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminAnnouncement {
    pub at_ms: AdminDecimalU64,
    pub id: String,
    pub source: String,
    /// `spoken | digest_spoken | digest | notify | drop`.
    pub decision: String,
    pub reason: Option<String>,
    pub tier: Option<String>,
    /// The room it was spoken in, or `frontend`.
    pub spoken_in: Option<String>,
    pub summary: String,
    /// The vulpine subject the line was about (`camera-1/events`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub subject: Option<String>,
    /// An opaque reference to the upstream event behind the
    /// line (a camera pipeline's event id), when the producer had one.
    /// `GetAnnouncementFrame { id }` fetches its snapshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub evidence: Option<String>,
}

/// One camera frame on disk beside the Admin socket. `file` is
/// a bare name inside the socket directory's `frames/` (`camera-1.jpg`,
/// `event-<evidence>.jpg`), absent when the fetch failed (`error` says why).
/// A row with both a `file` and an `error` is a held picture: the latest read
/// of a snapshot-only camera brought none, so its last one is answered again
/// with its own `captured_at_ms`, and `error` says why nothing newer was read.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminCameraFrame {
    /// The vulpine subject (`camera-1`), or the announcement id for an event frame.
    pub subject: String,
    #[serde(default)]
    pub place: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    pub bytes: u32,
    pub captured_at_ms: AdminDecimalU64,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub camera_changed: Option<AdminCameraChange>,
    /// The number the operator says for this camera
    /// ("camera three"), from the adapter's map; absent when it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub number: Option<u32>,
    /// Where the frame comes from, `frigate` (a live
    /// frame) or `ring` (the camera's last motion or doorbell snapshot);
    /// absent from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source: Option<String>,
    /// `false` for a snapshot-only camera (Ring is never opened live).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub live: Option<bool>,
    /// The home map opts this camera in to pan, tilt and presets; absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub ptz: Option<AdminCameraPtz>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminAnnouncementSource {
    pub source: String,
    pub accepted: u32,
    pub rejected: u32,
    pub ignored: u32,
    pub degraded: bool,
}

/// §panel: queue depth, budget left in the trailing hour,
/// per-source SLO, recent decisions.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminAnnouncementsSnapshot {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    pub enabled: bool,
    pub queue_len: u32,
    pub digest_len: u32,
    pub budget_remaining: u32,
    pub spoken_last_hour: u32,
    pub sources: Vec<AdminAnnouncementSource>,
    pub recent: Vec<AdminAnnouncement>,
    /// How many candidates on the board carry a
    /// proactive card, by card kind. Absent on a board that has never seen
    /// one, so an older Admin build reads the snapshot unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub cards_by_kind: Option<Vec<AdminAnnouncementCardKind>>,
    /// Lines this board held rather than dispatched,
    /// oldest first and bounded. Absent until one is held.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub held: Option<Vec<AdminAnnouncementHeld>>,
    /// The room target registry `roomctl list` fills (the room
    /// count, the last refresh, the last change). Absent with
    /// `[room_speakers]` off, so an older Admin build reads the snapshot
    /// unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub room_registry: Option<AdminRoomRegistry>,
    /// Each camera the gateway has seen an event from, with its announcement choices. Absent on a gateway
    /// without the choices, so an older Admin build reads the snapshot unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub cameras: Option<Vec<AdminCameraAnnounce>>,
}

/// The room registry as the gateway's periodic `roomctl list`
/// last left it. `refreshed_at_ms` is the last run whose list the store
/// took (absent until one answers); an empty list while the store held
/// rooms is a failed run (the rooms are kept, `refreshed_at_ms` does not
/// advance) and counts in `empty_replies_kept`. Room names only.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminRoomRegistry {
    pub rooms: u32,
    #[serde(default)]
    pub refreshed_at_ms: Option<AdminDecimalU64>,
    #[serde(default)]
    pub last_change: Option<AdminRoomRegistryChange>,
    #[serde(default)]
    pub empty_replies_kept: u32,
}

/// The last `room_registry_changed {added, removed}`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminRoomRegistryChange {
    pub at_ms: AdminDecimalU64,
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

/// One line held instead of dispatched. `reason` is
/// `wake_in_progress` (deferred while the operator's wake is armed; it
/// speaks after the turn) or `claimed_elsewhere` (a herdr report another
/// bound session claimed and speaks). `summary` is the line as the recent
/// rows carry it, when the board had one; `id` is the candidate's id or the
/// herdr pane's.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminAnnouncementHeld {
    pub at_ms: AdminDecimalU64,
    pub id: String,
    pub source: String,
    pub reason: String,
    #[serde(default)]
    pub summary: Option<String>,
}

/// One `proactive-card.v1` kind and how many queued or
/// digest-bound candidates carry it. Counts only — never a card's text.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminAnnouncementCardKind {
    /// `suggestion | alert | digest`.
    pub kind: String,
    pub count: u32,
}

/// A secondary events-in source (`frigate`) and its last
/// reported state (`connected | disconnected | refused`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHomeSource {
    pub source: String,
    pub state: String,
    /// What the source says about its own health (Frigate's
    /// stats once a minute); absent until the first report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub health: Option<AdminHomeSourceHealth>,
}

/// A secondary source's self-reported health — for Frigate the
/// detector and its inference time, the detection rate, the service's uptime
/// and version, and one row per mapped camera (vulpine subjects, never upstream
/// names). Every field is optional: the adapter reports what it has.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHomeSourceHealth {
    #[serde(default)]
    pub detector: Option<String>,
    #[serde(default)]
    pub inference_ms: Option<f64>,
    #[serde(default)]
    pub detection_fps: Option<f64>,
    #[serde(default)]
    pub uptime_s: Option<u32>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub latest_version: Option<String>,
    #[serde(default)]
    pub cameras: Vec<AdminHomeCameraHealth>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHomeCameraHealth {
    pub subject: String,
    #[serde(default)]
    pub fps: Option<f64>,
    #[serde(default)]
    pub detection_fps: Option<f64>,
    #[serde(default)]
    pub skipped_fps: Option<f64>,
}

/// One published flip (after the occupancy debounce).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHomeChange {
    pub at_ms: AdminDecimalU64,
    pub subject: String,
    pub kind: String,
    /// Human summary, e.g. `idle → playing`, `occupied (car)`, `on 100%`.
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHomeSnapshot {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    pub enabled: bool,
    pub connected: bool,
    /// The adapter's source name (`ha`, `replay`, a future `frigate`).
    pub source: Option<String>,
    /// The upstream as the adapter describes it, e.g. `Home Assistant 2026.8.2`.
    pub upstream: Option<String>,
    /// Secondary sources the adapter multiplexes and their state.
    #[serde(default)]
    pub sources: Vec<AdminHomeSource>,
    pub subjects: Vec<AdminHomeSubject>,
    pub recent: Vec<AdminHomeChange>,
    pub events_total: AdminDecimalU64,
    pub churn_dropped: AdminDecimalU64,
    pub reconnects: AdminDecimalU64,
}

/// One change the text front end made on the way to the voice.
/// `kind` names the stage — `markdown` (citations, tracker ids, fences and
/// markdown flattened), `scrub` (reference tokens removed), `verbalize`
/// (numbers, dates, versions read out), `lexicon` (respellings). `from` is
/// the written run, `to` the spoken one; either may be empty (a pure
/// removal or insertion). Bounded and redacted before export.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSpeechRewrite {
    pub kind: String,
    pub from: String,
    pub to: String,
}

/// One TTS request as the gateway handed it to the engine.
/// `source` is the dispatch path (`brain`, `speak_utterance`, `alarm`,
/// `approval_card`, …); `terminal` is `None` while the request is still
/// rendering, else `completed | cancelled | failed | superseded`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSpeechRender {
    pub request_id: u32,
    pub started_ms: AdminDecimalU64,
    pub settled_ms: Option<AdminDecimalU64>,
    pub source: String,
    pub terminal: Option<String>,
    /// The text the brain or operator wrote, before normalization
    /// (truncated to the export bound; `written_chars` is the full count).
    pub written: String,
    pub written_chars: u32,
    /// The text the engine received (after `normalize_tts_text`).
    pub spoken: String,
    pub spoken_chars: u32,
    pub rewrites: Vec<AdminSpeechRewrite>,
    /// More rewrites happened than the export carries.
    pub rewrites_truncated: bool,
    pub pcm_bytes: AdminDecimalU64,
    pub duration_ms: Option<AdminDecimalU64>,
    /// `spoken` differs from what a fresh normalization of `written` gives —
    /// a stage was skipped or a kill switch differs between paths.
    pub normalizer_mismatch: bool,
}

/// A speak the gateway refused before any render.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSpeechRefusal {
    pub at_ms: AdminDecimalU64,
    pub source: String,
    /// `brain_operation_in_progress`, `nothing_speakable_after_normalization`, …
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSpeechCounter {
    pub kind: String,
    pub count: AdminDecimalU64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSpeechTextSnapshot {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// Renders begun since the gateway started (all sources).
    pub renders_total: AdminDecimalU64,
    /// Renders whose spoken text differs from the written text.
    pub renders_rewritten: AdminDecimalU64,
    pub rewrites_by_kind: Vec<AdminSpeechCounter>,
    pub refusals_by_reason: Vec<AdminSpeechCounter>,
    /// Newest last.
    pub recent: Vec<AdminSpeechRender>,
    /// Newest last.
    pub refusals: Vec<AdminSpeechRefusal>,
}

/// One field of a tool receipt, rendered as text (numbers and
/// booleans included) so the wire stays JS-safe and the panel stays generic.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminToolReceiptField {
    pub key: String,
    pub value: String,
}

/// One `pi_*` tool call as the extension spooled it. Never the
/// content: no query, no page text, no URL beyond its host, no path.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminToolReceipt {
    pub at_ms: AdminDecimalU64,
    pub tool: String,
    pub action: Option<String>,
    pub ok: bool,
    /// Typed failure code (`AUTH_REQUIRED`, `NO_CHECKS`, `TOOL_ERROR`,
    /// `THREW`, …) when `ok` is false.
    pub code: Option<String>,
    pub ms: AdminDecimalU64,
    /// The host the call reached, when known (`api.github.com`, a page's own host).
    pub egress_host: Option<String>,
    pub fields: Vec<AdminToolReceiptField>,
}

/// Per-tool counters since the gateway started.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminToolStats {
    pub tool: String,
    pub calls: AdminDecimalU64,
    pub errors: AdminDecimalU64,
    /// Median of the last 64 durations.
    pub p50_ms: Option<AdminDecimalU64>,
    /// 95th percentile of the last 64 durations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub p95_ms: Option<AdminDecimalU64>,
    /// Sliding-window call rate in calls per minute.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub calls_per_minute: Option<f64>,
    pub last_at_ms: Option<AdminDecimalU64>,
    pub last_ok: bool,
    pub last_code: Option<String>,
    /// Distinct egress hosts seen, sorted.
    pub egress_hosts: Vec<String>,
}

/// Page-fetch counters since the gateway started.
/// retired the remote reader: `fallback` and `remote` count only receipts
/// from a brain whose tools predate that.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS, Default)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminFetchCounters {
    /// Pages reduced locally (`defuddle`).
    pub local: AdminDecimalU64,
    /// The retired remote reader ran because the local path failed.
    pub fallback: AdminDecimalU64,
    /// The retired remote reader was configured outright.
    pub remote: AdminDecimalU64,
    pub failed: AdminDecimalU64,
    pub last_fallback_at_ms: Option<AdminDecimalU64>,
    pub last_fallback_host: Option<String>,
    pub last_fallback_reason: Option<String>,
    /// Oldest valid receipt timestamp across the scanned spool
    /// and live ingestion; absent before any valid receipt has been seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub counted_since_ms: Option<AdminDecimalU64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminToolReceiptsSnapshot {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// The spool file exists on the brain host's state dir.
    pub spool_present: bool,
    pub lines_seen: AdminDecimalU64,
    /// Lines the gateway refused (malformed, unbounded, or carrying text the
    /// sanitizer forbids).
    pub lines_rejected: AdminDecimalU64,
    pub last_read_ms: Option<AdminDecimalU64>,
    /// Newest last.
    pub recent: Vec<AdminToolReceipt>,
    pub tools: Vec<AdminToolStats>,
    /// `fetch_url` outcomes by provider.
    #[serde(default)]
    pub fetches: AdminFetchCounters,
    /// The read in flight and its cursor, when one is open. The
    /// Reads panel has advertised this since the fetch counters landed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub reading: Option<AdminReading>,
}

/// Where the gateway's read verb stands. Telemetry only: the
/// page's title and site, its host, and the cursor — never a URL path, never
/// a line of the page itself.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminReading {
    /// The cursor's key, stable across restarts for the same source.
    pub entry_id: String,
    /// `reading`, `paused` or `finished`.
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub site: Option<String>,
    /// The page's host. Absent for text handed over directly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub host: Option<String>,
    /// The 1-based paragraph being spoken, or the next one when parked.
    pub part: u32,
    pub segments: u32,
    pub words_total: u32,
    pub words_remaining: u32,
    pub started_at_ms: AdminDecimalU64,
    pub updated_at_ms: AdminDecimalU64,
}

/// One stage of a dispatched pipeline.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDispatchStage {
    /// `build | review | test | fix`.
    pub role: String,
    pub kind: String,
    /// `pending | running | done | blocked | incomplete`.
    pub status: String,
    pub started_at: Option<String>,
    /// The herdr pane (`w1:p19`) — shown here, never spoken.
    pub pane: Option<String>,
    pub report_seq: Option<u32>,
    pub summary: Option<String>,
    pub verdict: Option<String>,
    pub attempts: u32,
}

/// One pipeline record (`fox9.pipeline/v1`) as the brain's
/// extension wrote it: the dispatch scanner's own state for the
/// `dispatch_stage` trace and event rows. Since it never leaves the
/// gateway (retired the snapshot's `pipelines` field) and it no longer
/// holds the task text.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDispatchPipeline {
    pub name: String,
    pub host: String,
    /// The worktree's directory name (never the full path).
    pub cwd_label: String,
    pub branch: Option<String>,
    pub created_at: String,
    /// Index of the current stage.
    pub current: u32,
    /// `DONE | BLOCKED | PARTIAL` once settled.
    pub outcome: Option<String>,
    /// The ripwire context map's rough size, when one was written.
    pub map_size: Option<u32>,
    pub auto_fix_inserted: bool,
    pub stages: Vec<AdminDispatchStage>,
    pub updated_at_ms: AdminDecimalU64,
}

/// An agent's task report (`fox9.agent-report/v1`), latest per pane.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDispatchReport {
    pub pane: String,
    pub seq: u32,
    pub at: String,
    /// `done | blocked | incomplete`.
    pub status: String,
    pub summary: String,
    pub evidence_kinds: Vec<String>,
    pub blocked_on: Option<String>,
    pub first_report: bool,
    pub cwd_label: String,
    pub has_goal: bool,
    /// What the run's tool calls proved (pi-warden's RunEvidence,
    /// recorded by the pane-side report extension). Absent on reports older
    /// than 2026-09-21.
    #[serde(default)]
    pub run_evidence: Option<AdminDispatchRunEvidence>,
}

/// The deterministic half of "verified done" — edits made,
/// checks run, and whether a check passed AFTER the last edit.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDispatchRunEvidence {
    pub mutations: u32,
    pub checks_passed: u32,
    pub checks_failed: u32,
    pub checks_before_mutation: u32,
    /// `verified | unverified | check_failed | no_mutations`.
    pub verified: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDispatchSnapshot {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    pub pipelines_dir_present: bool,
    pub reports_dir_present: bool,
    pub last_scan_ms: Option<AdminDecimalU64>,
    // The `pipelines` field left the wire: emptied it
    // (the Pipelines section, `GetPipelines`, is the one place
    // pipelines show) and every Admin rebuilt after reads it with a
    // default, so its absence parses there.
    /// Newest first.
    pub reports: Vec<AdminDispatchReport>,
    /// Files the scanner refused (malformed or unbounded).
    pub files_rejected: AdminDecimalU64,
}

/// One row of the brain-tool catalog. The static half comes from
/// the generated table (schemas × loadouts × guard × receipt subsets × egress
/// contract); the live half (`calls`, `errors`, `p50_ms`, `last_*`,
/// `egress_seen`) from the receipt lane since the gateway started.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminToolCatalogTool {
    pub tool: String,
    /// `extension | native | mcp | builtin`.
    pub kind: String,
    pub label: String,
    pub description: String,
    pub actions: Vec<String>,
    pub params: Vec<String>,
    pub loadouts: Vec<String>,
    /// Hosts the contract lets the tool reach (`page host` = operator-named).
    pub egress: Vec<String>,
    pub guarded: bool,
    /// `read | write | write-confirmed`.
    pub write_kind: String,
    /// Declared blast radius — `read | write | external |
    /// destructive`, ranked in that order. A loadout's `tools.max_risk`
    /// caps this tier at bind.
    pub risk: String,
    /// The catalog's contract says this tool may only act behind an
    /// operator yes (a schema confirm code, or a destructive tier).
    pub requires_confirm: bool,
    pub receipt_fields: Vec<String>,
    pub calls: AdminDecimalU64,
    pub errors: AdminDecimalU64,
    pub p50_ms: Option<AdminDecimalU64>,
    pub last_at_ms: Option<AdminDecimalU64>,
    pub last_ok: Option<bool>,
    pub last_code: Option<String>,
    /// Hosts actually seen on receipts.
    pub egress_seen: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminToolCatalogLint {
    /// `error | warning | info`.
    pub severity: String,
    pub rule: String,
    pub tool: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminToolCatalogSnapshot {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    pub catalog_schema: u32,
    /// Repo paths the table was generated from.
    pub sources: Vec<String>,
    pub tools: Vec<AdminToolCatalogTool>,
    pub lint: Vec<AdminToolCatalogLint>,
    pub lint_errors: u32,
    pub lint_warnings: u32,
    /// The usage ledger's counts and each tool's prefill price. Absent from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub usage: Option<AdminUsageSnapshot>,
}

/// / contract 3: one verb on one home subject, as the
/// adapter's receipt reported it. Subjects, kinds and verbs are vulpine's
/// vocabulary; `before`/`after` are the receipt's state summaries rendered
/// as text ("on, 40%"); the upstream's ids never appear.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHomeAction {
    pub at_ms: AdminDecimalU64,
    pub subject: String,
    pub kind: Option<String>,
    pub verb: String,
    pub value: Option<f64>,
    /// `auto` (acted), `confirm` (refused until confirmed), `deny`.
    pub tier: Option<String>,
    pub ok: bool,
    /// Typed refusal or failure: `unknown_subject`, `unknown_verb`,
    /// `bad_value`, `kind_not_allowed`, `confirmation_required`,
    /// `no_effect`, `upstream_refused`, `upstream_unreachable`, …
    pub reason: Option<String>,
    pub ack_source: Option<String>,
    pub ack_detail: Option<String>,
    pub ack_ms: Option<AdminDecimalU64>,
    pub before: Option<String>,
    pub after: Option<String>,
    /// The verb (and value) that puts the subject back, when there is one.
    pub undo_verb: Option<String>,
    pub undo_value: Option<f64>,
    pub error: Option<String>,
    /// Subjects the adapter offered when the name was ambiguous.
    pub candidates: Vec<String>,
    pub elapsed_ms: AdminDecimalU64,
    pub owner: Option<String>,
    /// `confirmation_required`: the one-time token that, re-sent once the
    /// operator has said yes, lets this exact action run (60 s).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_code: Option<String>,
    /// The action ran because a valid confirm code accompanied it.
    #[serde(default)]
    pub confirmed: bool,
    /// The closed-grammar phrase the gateway itself
    /// heard the operator approve with ("yes", "go ahead") — never free
    /// text. A code is redeemable only after the gateway heard an approve.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_heard: Option<String>,
    /// The plural phrase this action covered ("office
    /// lights"), when one sentence acted on a room's whole group. `subject`
    /// carries the same label so every existing reader still shows one name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The subjects the group came out to, in the order they were acted on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<String>,
    /// How many of them actually changed, and how many were already there —
    /// the two numbers a spoken reply is made of ("I turned two on; two were
    /// already on").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acted: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub already: Option<u32>,
    /// How to put this action back, per subject, as the
    /// adapter recorded each one's state BEFORE it acted. Per subject rather
    /// than one inverse verb because a group undo is genuinely mixed — a
    /// room where two lights were already on has to leave those two on and
    /// turn the other two off, and no single verb says that. Empty when the
    /// action changed nothing that can be restored.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub undos: Vec<AdminHomeUndo>,
    /// Which pass of the adapter's resolver named the subject —
    /// tier 1 the subject as written (`exact`, `room_thing`), tier 2 a match
    /// on words (`all_words`, a room `group`), tier 3 `kind_narrowed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolver_tier: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolver_matched: Option<String>,
    /// The house was already where the verb would put it, so
    /// no service call went out (a group: none of its members were called).
    #[serde(default)]
    pub already_satisfied: bool,
    /// `reason: denied_by_operator` — the operator denied the
    /// approval this action waited on (the Glyph's signed card's Deny):
    /// how and by whom. Absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub operator_denial: Option<OperatorDenial>,
}

/// One write into the operator's focused element. Counts and
/// the verification only — the words never cross the socket back.
/// /: one calendar read through the grant holder.
/// Titles and times are the operator's own: this shape exists for the
/// owner-local Admin socket and the brain tool behind it, nothing else.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminCalendar {
    pub ok: bool,
    /// Days read from local midnight (1-14).
    pub days: u32,
    pub range_start_ms: AdminDecimalU64,
    pub range_end_ms: AdminDecimalU64,
    /// Events the holder found (may exceed `events.len()` when truncated).
    pub count: u32,
    pub truncated: bool,
    /// Calendar names the holder can see.
    pub calendars: Vec<String>,
    pub events: Vec<AdminCalendarEvent>,
    /// `no_calendar_grant`, `grant_denied`, `grant_prompt_unanswered`,
    /// `adapter_missing`, `adapter_failed`, `agent_unreachable`,
    /// `bad_receipt`, `timeout`.
    pub reason: Option<String>,
    pub reason_text: Option<String>,
    /// The System Settings deep link when the grant is missing.
    pub grant_url: Option<String>,
    /// The holder's own one-line grant step (`open -b … --args calendar grant`).
    pub grant_hint: Option<String>,
    pub elapsed_ms: AdminDecimalU64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminCalendarEvent {
    pub title: String,
    pub start_ms: AdminDecimalU64,
    pub end_ms: AdminDecimalU64,
    pub all_day: bool,
    pub calendar: Option<String>,
    pub location: Option<String>,
    /// `confirmed`, `tentative`, `canceled`, or absent.
    pub status: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSelectionWrite {
    pub at_ms: AdminDecimalU64,
    pub ok: bool,
    pub app: Option<String>,
    pub bundle_id: Option<String>,
    pub title: Option<String>,
    pub role: Option<String>,
    pub chars: u32,
    pub replaced_chars: u32,
    /// The agent read the element's value back and found the text in it.
    pub verified: bool,
    pub verify_via: Option<String>,
    /// `secure_field`, `secure_input`, `denied_app`, `no_selection`,
    /// `not_writable`, `write_failed`, `no_focus`, `agent_unreachable`, …
    pub reason: Option<String>,
    /// Why, in words, when refused.
    pub reason_text: Option<String>,
    pub secure_input_holder: Option<String>,
    pub elapsed_ms: AdminDecimalU64,
}

/// Pi spend from the session files. Money is microdollars
/// (integers on the wire); ids are pi's own session ids, never paths.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPiSpendSnapshot {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    pub scanned_at_ms: AdminDecimalU64,
    /// The sessions directory exists and was readable at the last scan.
    pub sessions_dir_ok: bool,
    pub files_seen: u32,
    pub parse_failures: u32,
    pub today: AdminPiSpendDay,
    pub week_cost_microdollars: AdminDecimalU64,
    pub week_turns: AdminDecimalU64,
    /// Newest day first.
    pub by_day: Vec<AdminPiSpendDay>,
    /// Costliest first; `model` is `provider/model`.
    pub by_model: Vec<AdminPiSpendModel>,
    /// Most called first, at most 24.
    pub by_tool: Vec<AdminPiSpendTool>,
    /// Newest first, at most 12.
    pub recent: Vec<AdminPiSpendSession>,
    /// How many of `files_seen` sit under the sessions folder's
    /// `retired/` (evicted or backfilled conversations, still in the window).
    #[serde(default)]
    pub retired_files: u32,
}

/// The decision shadow (decision.v1 asked on each partial, shadow
/// only) as counts, so its health reads without opening traces.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDecisionShadowSnapshot {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// The shadow is configured on this gateway (`[decision_shadow] enabled`).
    pub enabled: bool,
    /// The most recent asks across every session (at most 200), as one window
    /// labelled `recent`.
    pub recent: AdminDecisionShadowWindow,
    /// One window per session, newest first, at most 12; the label is the
    /// first eight characters of the session's binding id.
    pub sessions: Vec<AdminDecisionShadowWindow>,
    /// The cascade and its mirror entries side by side over
    /// the last asks that planned a mirror (`[decision_shadow] mirror`):
    /// the counts prints, never the words.
    /// Absent when no mirror is configured or from a gateway that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pair: Option<AdminDecisionShadowPair>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pick: Option<AdminDecisionShadowPick>,
}

/// The shadow pair — each entry's own answers (cascade or
/// mirror) and, on the requests where two entries both decided, whether their
/// `is_command` fires agree.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDecisionShadowPair {
    /// Asks in the window that planned a mirror (at most 200).
    pub asks: u32,
    /// One row per entry seen, in name order, at most 8.
    pub entries: Vec<AdminDecisionShadowPairEntry>,
    /// Requests the cascade decided by one entry and a mirror by another.
    pub pairs: u32,
    /// `is_command` fire agreement at 0.5 (a fire is `>= 0.5`).
    pub is_command_at_half: AdminDecisionShadowAgreement,
    /// Agreement at each entry's precision-0.90 floor, over the pairs whose
    /// two entries both have one; `None` when no pair does.
    pub is_command_at_floors: Option<AdminDecisionShadowAgreement>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDecisionShadowPairEntry {
    pub entry: String,
    /// Asks this entry answered (as the cascade's decider or as a mirror).
    pub decided: u32,
    /// Mirror attempts that failed (timeout, transport, …).
    pub failed: u32,
    /// Mirror asks not sent (breaker, probe in flight, host load).
    pub skipped: u32,
    /// Asks the entry's open breaker refused (cascade skips and mirror drops).
    pub breaker_open: u32,
    /// Latency of its decided answers.
    pub latency_p50_ms: Option<u32>,
    /// Its `is_command` bar at precision 0.90; `None` until a scorecard sets one.
    pub floor: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDecisionShadowAgreement {
    pub n: u32,
    pub agree: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDecisionShadowWindow {
    pub label: String,
    pub asked: u32,
    pub decided: u32,
    pub abstained: u32,
    /// The request could not be built or sent (`not_asked`).
    pub errors: u32,
    /// Which decision.v1 entry answered the decided asks, most first.
    pub entries: Vec<AdminDecisionShadowEntry>,
    /// Latency of the answered asks (decided or abstained).
    pub latency_p50_ms: Option<u32>,
    pub latency_p95_ms: Option<u32>,
    /// Share of asks with an `is_command` answer above 0.5 (the r9 fire
    /// bar), over the asks that carried one.
    pub is_command_rate: Option<f64>,
    /// Share of asks made while vulpine's own playback was audible — the asks a
    /// bleed (the mic hearing vulpine) can reach.
    pub bleed_share: Option<f64>,
    /// Of those, the asks whose `is_command` fired above 0.5.
    pub fired_during_playback: u32,
    pub last_at_ms: Option<AdminDecimalU64>,
    /// The most recent asks (warm asks included), newest
    /// first, at most 20, each with its shape. On the `recent` window only;
    /// absent from a gateway that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub asks: Option<Vec<AdminDecisionShadowAsk>>,
    /// Latency by ask shape (questions sent, warm or not), so a
    /// 2-question front-door ask reads beside a 7-question home-stage ask.
    /// Warm asks are counted here and in `asks`, never in the counts above.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub by_shape: Option<Vec<AdminDecisionShadowShape>>,
}

/// One ask as the trace row's shape fields carry it — never
/// the words, never the state.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDecisionShadowAsk {
    pub at_ms: AdminDecimalU64,
    /// `decided`, `abstained` or `error` (never left).
    pub outcome: String,
    pub entry: Option<String>,
    pub elapsed_ms: Option<u32>,
    /// Questions the request carried (2 = the front door alone).
    pub questions_n: u32,
    pub home_stage_included: bool,
    /// Why the home stage was or was not asked (`front_door_only`,
    /// `device_named`, `always`, `home_closed`, `warm`, …).
    pub gate_reason: String,
    /// The one cheap ask sent when the wake armed.
    pub warm: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDecisionShadowShape {
    pub questions_n: u32,
    pub warm: bool,
    pub asked: u32,
    pub latency_p50_ms: Option<u32>,
    pub latency_p95_ms: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDecisionShadowEntry {
    pub entry: String,
    pub count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPiSpendDay {
    /// Local calendar day, `YYYY-MM-DD`.
    pub day: String,
    pub cost_microdollars: AdminDecimalU64,
    pub turns: AdminDecimalU64,
    pub sessions: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPiSpendModel {
    pub model: String,
    pub cost_microdollars: AdminDecimalU64,
    pub turns: AdminDecimalU64,
    pub sessions: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPiSpendTool {
    pub tool: String,
    pub calls: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPiSpendSession {
    pub id: String,
    pub name: Option<String>,
    pub started_at_ms: AdminDecimalU64,
    pub last_at_ms: AdminDecimalU64,
    pub model: Option<String>,
    pub turns: u32,
    pub cost_microdollars: AdminDecimalU64,
    pub tool_calls: u32,
    /// The session's output, in tokens. Named `output` on the wire because the Admin socket's
    /// sanitizer aliases any key that contains `token` (`output_tokens` arrived as
    /// `redacted-id-N` and the Pi spend tab failed to decode). Absent from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub output: Option<AdminDecimalU64>,
}

/// One subject's way back, from `AdminHomeAction::undos`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHomeUndo {
    pub subject: String,
    pub verb: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHomeActionsSnapshot {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    pub enabled: bool,
    pub allow_kinds: Vec<String>,
    pub confirm_subjects: Vec<String>,
    pub recent: Vec<AdminHomeAction>,
    /// How many subjects in the map take a verb (the size of
    /// `homectl subjects`' table), read from the map file at start; absent
    /// when the map could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subjects: Option<u32>,
    /// What the gateway's own home verbs turned off and still
    /// remember, oldest first — what "turn the office lights back on" would put back.
    /// Absent from an older gateway and while nothing is remembered.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub restorable: Vec<AdminHomeRestorable>,
}

/// One subject a home verb turned off, kept owner-only on the gateway's
/// host until it is turned back on, acted on again, or `expires_at_ms` passes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHomeRestorable {
    pub subject: String,
    /// When the verb turned it off.
    pub at_ms: AdminDecimalU64,
    pub expires_at_ms: AdminDecimalU64,
}

/// One fleet host as the fleet adapter last saw it. Labels are
/// vulpine's (the manifest's), never addresses; ssh peers are labels too.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminFleetHost {
    pub label: String,
    pub role: Option<String>,
    pub reachable: bool,
    /// Why the probe failed: `permission_denied`, `timeout`, `unresolved`,
    /// `refused`, `unreachable`, `host_key`, `ssh_failed`, `no_probe_output`.
    pub error: Option<String>,
    pub hostname: Option<String>,
    /// `macos 26.5.1`, `nixos 26.05`, `debian 13`.
    pub os: Option<String>,
    pub arch: Option<String>,
    pub cpus: Option<u32>,
    pub uptime_s: Option<AdminDecimalU64>,
    pub load_1m: Option<f64>,
    pub load_5m: Option<f64>,
    pub load_15m: Option<f64>,
    pub mem_total_mb: Option<u32>,
    pub mem_available_mb: Option<u32>,
    pub disk_total_gb: Option<u32>,
    pub disk_free_gb: Option<u32>,
    /// The host's newest disk snapshot's grown directories
    /// (a gateway helper, `diff.grown_dirs`), biggest first, at most
    /// five, home paths shortened to `~/…`; empty when the host has no
    /// snapshot with a diff (and from gateways older than the field).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disk_grown_dirs: Vec<AdminDiskGrownDir>,
    /// How that snapshot was taken (`dua`, `du`); absent with no rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_snapshot_method: Option<String>,
    /// Instantaneous GPU utilisation (IOAccelerator
    /// PerformanceStatistics on a Mac) and the accelerator's model; absent
    /// on hosts the probe cannot read.
    #[serde(default)]
    pub gpu_utilization_pct: Option<u32>,
    #[serde(default)]
    pub gpu_model: Option<String>,
    pub logins: Vec<AdminFleetLogin>,
    pub ssh_sessions: Vec<AdminFleetSshSession>,
    /// Listening TCP ports the manifest names (`home-assistant` on 8123), and
    /// how many ports listen in all.
    #[serde(default)]
    pub services: Vec<AdminFleetService>,
    #[serde(default)]
    pub listeners: u32,
    pub herdr_present: bool,
    pub herdr_version: Option<String>,
    /// A herdr server answered `api snapshot` on the host.
    pub herdr_server: bool,
    pub agents: Vec<AdminFleetAgent>,
    /// (b): what the coding CLIs on the host say about their own
    /// quota, from the files they keep (Claude Code's usage cache, Codex's
    /// session rollouts). Each row is stamped with when the CLI learned it.
    #[serde(default)]
    pub quota: Vec<AdminFleetQuota>,
    pub tailnet: bool,
    /// The probe's own run time on the host, and the whole round trip.
    pub probe_ms: Option<AdminDecimalU64>,
    pub elapsed_ms: Option<AdminDecimalU64>,
    /// When this host last answered a probe (0 = never).
    pub seen_at_ms: AdminDecimalU64,
    /// The host's installed in-pane pi extensions against the gateway
    /// host's checkout; absent when the host has no pi extensions folder,
    /// its probe is older than the field, or the gateway is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane_extensions: Option<AdminFleetPaneExtensions>,
    /// The `[retention]` folders (`<state>/retired/<date>/`) on the
    /// host: their size and count; absent when the host has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_retired: Option<AdminDiskRetired>,
    /// The host's own vulpine launchd jobs from its fleet probe (`launchctl print gui/<uid>`, the station's
    /// labels): a label, whether it runs, its last exit. Absent off macOS, when launchctl did not answer, while the
    /// host is down, from a probe or gateway that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub launchd_jobs: Option<Vec<AdminFleetJob>>,
    /// The archive drive `[retention] archive_root` names on the host: its free space and what
    /// the gateway's retention moved there. Absent when the host has no `archive_root`, and from a probe or gateway
    /// that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub disk_archive: Option<AdminDiskArchive>,
}

/// One host's in-pane pi extensions (`~/.pi/agent/extensions`, the
/// four installs) against the
/// checkout's. Digests are the first 8 hex characters, shown as text, never
/// spoken.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminFleetPaneExtensions {
    /// `ok`, `stale` (a file differs), `missing` (a file is not installed)
    /// or `unknown` (no checkout to compare with).
    pub state: String,
    /// The installed and the checkout bundle digests over the compared files.
    pub installed: Option<String>,
    pub checkout: Option<String>,
    /// Files compared (6; 5 when the checkout has not built the guard bundle).
    pub compared: u32,
    /// The installed paths that differ or are missing (at most 6).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub differ: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminFleetLogin {
    pub user: String,
    pub line: String,
    pub since: String,
}

/// (b): one quota window of one coding CLI on a fleet host —
/// `claude 7d 45 %`, `codex 5h 12 %` — read from the CLI's own files.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminFleetQuota {
    /// `claude`, `codex`.
    pub cli: String,
    /// `5h`, `7d`, or the API's own bucket name when its width is unknown.
    pub window: String,
    /// Percent of the window used, whole.
    pub used_pct: u32,
    pub resets_at_ms: Option<AdminDecimalU64>,
    /// When the CLI itself last learned the figure (its cache's mtime or the
    /// rollout line's stamp) — the age the Admin shows beside the number.
    pub observed_at_ms: Option<AdminDecimalU64>,
    pub plan: Option<String>,
    /// The CLI reported the window as reached / locked.
    pub locked: bool,
}

/// One directory that grew between a host's last two disk
/// snapshots — `~/Library/Caches` grew 2.1 GB — and whether it is new.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDiskGrownDir {
    pub path: String,
    pub bytes: AdminDecimalU64,
    pub new: bool,
}

/// A named listener on a host, from the fleet manifest's port → name map.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminFleetService {
    pub name: String,
    pub port: u32,
}

/// One established ssh session into a host: the peer as a fleet label
/// (`laptop`), `link-local`, `local`, `other-lan` or `other`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminFleetSshSession {
    pub peer_label: String,
    pub peer_kind: String,
}

/// One agent in a herdr server's snapshot: pane, kind, status, the cwd's
/// basename and the stripped title — never pane text.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminFleetAgent {
    pub pane: Option<String>,
    pub agent: Option<String>,
    pub status: Option<String>,
    pub cwd_base: Option<String>,
    pub title: Option<String>,
    pub focused: bool,
    pub session_source: Option<String>,
    /// The program in the pane's foreground, as the probe read
    /// it from the pane pty's foreground process group (`herdr pane
    /// process-info`): `claude`, `codex`, `pi`, `shell`, `cargo`, … — a
    /// program word, never its arguments. Absent when herdr could not
    /// answer, and on fox9-hook rows (the hook knows no pane).
    #[serde(default)]
    pub foreground: Option<String>,
    /// The CI state of the agent's branch, copied from the fleet
    /// row's optional `ci` (the probe's `gh run list`). Absent when the row
    /// carried none, and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub ci: Option<AdminFleetCi>,
    /// The agent's herdr name (`agent start --name`,
    /// the snapshot's `name`), so the Pipelines section knows a stage's
    /// agent by name the way the brain does (pipeline.ts
    /// `livePipelineAgent`). Printable ASCII, at most 64 bytes; absent for an
    /// unnamed agent, a hook row, and from an older gateway or probe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub name: Option<String>,
}

/// One CI run's state on a fleet agent: `state` a GitHub
/// status or conclusion word (`queued`, `in_progress`, `success`,
/// `failure`, `cancelled`, …) or a short one (`pending`, `running`,
/// `passed`, `failed`); `at_ms` when the run reached it; `label` a check
/// name or branch. Both are printable ASCII: the gateway drops a label over
/// 64 bytes and the whole row for a state over 32.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminFleetCi {
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub at_ms: Option<AdminDecimalU64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub label: Option<String>,
}

/// Which harness an agent runs under, read from the fleet row's
/// agent name; `herdr` is any other agent herdr hosts.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AgentHarness {
    Claude,
    Codex,
    Pi,
    Herdr,
}

/// One agent's state across harnesses. The hook states
/// (`awaiting_input`, `busy`, `idle`, `error`, `compacting`) and herdr's
/// (`blocked`, `working`, `idle`, `done`) fold into these six; `done` is an
/// agent that went idle after working and has not been seen since
/// (agentwork's done-unacknowledged).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AgentPresenceState {
    AwaitingInput,
    Busy,
    Idle,
    Error,
    Compacting,
    Done,
}

/// The cross-harness presence row Admin shows — built by the
/// gateway from the fleet adapter's rows (the vulpine hook's spool and herdr's
/// agent status), never from pane text.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AgentPresence {
    /// `host:pane:agent`, stable while the agent lives; what
    /// `MarkAgentPresenceSeen` names.
    pub id: String,
    pub host: String,
    pub agent: String,
    pub harness: AgentHarness,
    pub state: AgentPresenceState,
    /// When the agent entered `state` (the first sighting of it).
    pub since_ms: AdminDecimalU64,
    /// When the operator last marked this row seen (0 = never). Moves on
    /// `MarkAgentPresenceSeen` and when the agent's herdr pane is focused.
    pub seen_watermark_ms: AdminDecimalU64,
    /// The state changed, or a finishing attention event arrived, after the
    /// watermark: "while you weren't looking".
    pub unseen: bool,
    /// The agent's recent attention events, newest first (at
    /// most `AGENT_ATTENTION_EVENTS`): its CI runs (`ci_failed`,
    /// `ci_passed`, `ci_running`, `ci_pending`, `ci_cancelled`) and entering
    /// `awaiting_input`. Absent when there are none, or from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub attention_events: Option<Vec<AttentionEvent>>,
    /// Why the watermark last moved: `operator` (`MarkAgentPresenceSeen`) or
    /// `focus` (the agent's pane was focused). Absent while never seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub seen_reason: Option<String>,
    /// The CI state of the agent's branch as the last probe
    /// carried it — the same `AdminFleetCi` the fleet agent row holds, so
    /// Admin reads it off the snapshot. Absent when the row carried none,
    /// and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub ci: Option<AdminFleetCi>,
}

/// The most attention events one `AgentPresence` row carries.
pub const AGENT_ATTENTION_EVENTS: usize = 8;

/// One thing on an agent's presence that asks for a look — a
/// CI run's state for the agent's branch, or the agent entering
/// `awaiting_input`. `detail` is a short label (a check name or branch),
/// never pane text.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AttentionEvent {
    pub kind: String,
    pub at_ms: AdminDecimalU64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub detail: Option<String>,
}

/// A change the gateway noticed between two probes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminFleetChange {
    pub at_ms: AdminDecimalU64,
    pub host: String,
    /// `reachable`, `unreachable`, `herdr_server_up`, `herdr_server_down`,
    /// `service_up`, `service_down`, `job_stopped` (a station launchd job
    /// turned stopped with a nonzero exit), `agent_added`, `agent_removed`,
    /// `agent_status`, `quota_high` (a CLI window crossed 90 %),
    /// `quota_locked` (a CLI reported its window reached), `agent_ci` (a
    /// new CI state on an agent's row; detail `<agent> <kind>`).
    pub what: String,
    pub detail: Option<String>,
}

/// One agent request waiting for the operator.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminApprovalPending {
    pub id: String,
    /// Who asked, as the card names them ("hello-ten", "the agent in pane w1 p3").
    pub agent: String,
    /// The label(s), sealed: the card's words with each
    /// command, path or permission cut to its grant preview ("run cargo …
    /// in the vulpine repo"); the card itself still speaks the command.
    pub label: String,
    /// Hex SHA-256 of the request's full value(s) (the command
    /// for exec, the detail for cp / grant; several items' values joined by
    /// a newline); absent when no item carries one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub sha256: Option<String>,
    /// `exec`, `cp`, `create`, `update`, `delete`, `grant` per item.
    pub kinds: Vec<String>,
    pub assets: Vec<String>,
    pub received_at_ms: AdminDecimalU64,
    pub deadline_ms: AdminDecimalU64,
    /// The spoken card it rides, once one is cut (0 = not asked yet).
    pub card_seq: u32,
    /// The pi tool call the request waits inside, when it named
    /// one. The gateway session holding that call is the one that speaks the
    /// card and takes the answer; absent = any session may (`approvalctl`,
    /// the `fox9-approval` extension).
    pub call_id: Option<String>,
    /// The decision slots a typed scorer would fill —
    /// `band` (`expected` | `beyond`: what was asked vs more than was asked),
    /// `intent_p` and `danger_p` (two nouls). Filled by NOTHING tonight;
    /// nothing reads them to decide. Their only consumer is the annotation
    /// sentence behind `[approvals] annotate`, off by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub band: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub intent_p: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub danger_p: Option<f64>,
    /// The request's word pair ("amber falcon"), derived from
    /// the id the way the enroll key code is from the key: what the
    /// operator hears and reads instead of the id, never hex. Absent from
    /// an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub words: Option<String>,
    /// Only the signed path settles this request (a hazard
    /// home verb such as the lock's unlock): no card is cut for it, and it
    /// waits for the operator's signature instead. Absent = a card request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub signed_only: Option<bool>,
    /// Which rule of unlock precedence put a
    /// signed-only request on the signed path (`lockdown`, `glyph_card`,
    /// `signed_default`). Absent for every other request and from an older
    /// gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub rule: Option<String>,
    /// / (enrolled gate): the hazard class of a
    /// signed-only request — `H1` (the lock's unlock), `H2` (a hazard home
    /// subject on its on or open verb) or `H3` (an agent permission answer,
    /// `pi_herdr_answer` on a permission prompt, read off its rule). Absent for
    /// every other request and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub hazard_class: Option<String>,
}

/// A decided agent request.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminApprovalRecord {
    pub id: String,
    pub agent: String,
    /// Sealed as [`AdminApprovalPending::label`].
    pub label: String,
    /// As [`AdminApprovalPending::sha256`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub sha256: Option<String>,
    pub kinds: Vec<String>,
    /// `approved`, `denied`, `timeout`, `cancelled`, `revoked`, and
    /// `expired` (a signed-only request that lapsed unsigned).
    pub state: String,
    /// `operator`, `policy`, `grant`, `learned_trust`, `timeout`,
    /// `operator_cancel`, `disconnect`, and `deadline` (an
    /// `expired` row).
    pub by: String,
    /// `24h` when the yes also wrote a grant.
    pub remember: Option<String>,
    pub received_at_ms: AdminDecimalU64,
    pub decided_at_ms: AdminDecimalU64,
    /// How the operator's answer arrived — `spoken` (the
    /// card) or `signed` (the enrolled key's redemption).
    /// Absent for every other settlement (policy, grant, timeout, revoke)
    /// and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub path: Option<String>,
    /// As [`AdminApprovalPending::rule`] — the unlock rule
    /// that sent the request to the signed path, kept on the decided row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub rule: Option<String>,
    /// /: as [`AdminApprovalPending::hazard_class`], kept on the
    /// decided row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub hazard_class: Option<String>,
    /// The policy file's standing dispatch
    /// entry that answered a `pi_herdr_dispatch` at once (`by: policy`) —
    /// `agent:dispatch:a checkout on a client Mac`. Absent for
    /// every other row and from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub policy_rule: Option<String>,
}

/// A 24-hour grant a "remember" wrote, sealed: never the
/// command or path itself.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminApprovalGrant {
    pub shape: String,
    /// The value's first token, cut to 24 characters, `…` for the rest.
    pub preview: String,
    /// Hex SHA-256 of the full value; absent on a row re-sealed from v1.
    pub sha256: Option<String>,
    pub granted_at_ms: AdminDecimalU64,
    pub expires_at_ms: AdminDecimalU64,
}

/// One learned-trust shape (home verb, dialog or agent request).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminLearnedTrustRow {
    pub shape: String,
    pub label: String,
    /// Approvals in a row since the last reset.
    pub count: u32,
    pub trusted: bool,
    pub trusted_at_ms: Option<AdminDecimalU64>,
    pub last_used_at_ms: Option<AdminDecimalU64>,
    pub revoked_at_ms: Option<AdminDecimalU64>,
}

/// The approvals projection.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminApprovalsSnapshot {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// The agent socket is bound.
    pub socket_enabled: bool,
    /// `file`, `absent`, `invalid`: where the policy came from.
    pub policy_source: String,
    pub learned_trust_enabled: bool,
    pub approvals_to_trust: u32,
    pub pending: Vec<AdminApprovalPending>,
    pub recent: Vec<AdminApprovalRecord>,
    pub grants: Vec<AdminApprovalGrant>,
    pub learned: Vec<AdminLearnedTrustRow>,
    /// The policy file's standing dispatch
    /// entries (`agent:dispatch:the <folder> checkout on <host>` in `auto`),
    /// each answering that checkout's dispatch prepare and pipeline at once;
    /// a remove always asks. Absent from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub standing_dispatch: Option<Vec<String>>,
    /// The signatures in the last 24 hours — the decided rows
    /// the gateway holds that were approved on the signed path (the enrolled
    /// key's redemption) within a day of `observed_at_ms`; the design's
    /// "signatures per day, at a count the owner accepts". Added at the END (rule
    /// 6). Absent from an older gateway (the Admin counts `recent` then).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub signatures_last_day: Option<u32>,
    /// Every standing dispatch entry in force,
    /// with where it stands — the operator's file, or a checkout's own
    /// `.vulpine/policy.toml` as a local dispatch last read it (merged under
    /// the operator's). The operator's file is re-read on change. Added at
    /// the END (rule 6). Absent from an older gateway (the Admin lists
    /// `standing_dispatch` as the operator file's then).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub standing_entries: Option<Vec<AdminStandingEntry>>,
    /// Whether checkouts' own `.vulpine/policy.toml`
    /// files may stand. `false` when the operator switched them off
    /// (`[approvals] repo_policy = false` or `never_repo = true`, in the
    /// approval-policy file or the gateway config): no repo file is read
    /// and `standing_entries` lists the operator file's only. Added at the
    /// END (rule 6). Absent from an older gateway (repo files stood then).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub repo_policy_enabled: Option<bool>,
    /// The checkouts whose own `.vulpine/policy.toml`
    /// a dispatch read and refused at its last read (a working
    /// copy that differs from HEAD, an uncommitted file, a link, a file that
    /// does not parse), each with a closed reason word, so a refused file
    /// is named instead of silently missing from `standing_entries`. Never
    /// the path or the file's text. Added at the END (rule 6). Absent from
    /// an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub repo_policy_refused: Option<Vec<AdminRepoPolicyRefused>>,
}

/// One checkout's refused repo policy file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminRepoPolicyRefused {
    /// The checkout's folder word.
    pub repo: String,
    /// `differs_from_head | not_committed | not_top_of_repository |
    /// link_or_folder | too_large | unreadable | invalid | not_pinned`
    /// (the sha256 opt-in is on and the committed file's digest is not
    /// pinned).
    pub reason: String,
    /// The checkout as a home-relative path (the
    /// Pipelines door's `repo` shape), so the Admin can ask the door's
    /// read-only `policy_diff` verb for the file's diff from HEAD. Present
    /// only for `differs_from_head` (and `not_pinned`,
    /// for the Admin's "pin this" hint) on a checkout under the gateway's
    /// home; absent otherwise and from an older gateway. Appended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub checkout: Option<String>,
}

/// One standing dispatch entry and its source.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminStandingEntry {
    /// `agent:dispatch:the <folder> checkout on <host>`.
    pub entry: String,
    /// `operator_file` or `repo_file`.
    pub source: String,
    /// The checkout's folder word, for a repo file's entry.
    pub repo: Option<String>,
    /// For a repo file's entry, whether the file's
    /// sha256 is pinned in the operator's `trusted_repo_policies` (`true`)
    /// or it stands as committed at HEAD with that opt-in off (`false`).
    /// Absent for the operator file's entries and from an older gateway.
    /// Added at the END (rule 6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pinned: Option<bool>,
}

/// The agent-session index (moraine) as the fleet adapter
/// last probed it — the fleet digest's numbers and whether the index
/// answered at all.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminFleetSessions {
    pub probed_at_ms: AdminDecimalU64,
    /// The socket answered (an error may still be set: a backend failure).
    pub reachable: bool,
    /// `no_socket`, `timeout`, `ConnectionRefusedError`, or the backend's code.
    pub error: Option<String>,
    pub window_hours: u32,
    pub total: u32,
    /// The index's page cap was hit: `total` is a floor.
    pub truncated: bool,
    pub checkout: u32,
    pub workbenches: u32,
    pub active: u32,
    pub newest_at_ms: Option<AdminDecimalU64>,
    /// `checkout` or `workbenches`.
    pub newest_place: Option<String>,
    pub newest_turns: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminFleetSnapshot {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    pub enabled: bool,
    /// The adapter process is up and has said hello.
    pub connected: bool,
    pub adapter: Option<String>,
    pub interval_s: u32,
    /// When the last snapshot arrived (0 = none yet).
    pub at_ms: AdminDecimalU64,
    pub snapshots_total: AdminDecimalU64,
    pub hosts: Vec<AdminFleetHost>,
    pub recent: Vec<AdminFleetChange>,
    /// Absent until the adapter's first probe with a session index.
    #[serde(default)]
    pub sessions: Option<AdminFleetSessions>,
    /// The gateway's `[fleet] dispatch_quota_refuse_pct`, so a
    /// reader that refuses dispatches on its own (the brain's
    /// `pi_herdr_dispatch` onto a fleet host) uses the same bar. Absent from
    /// a gateway that predates it; the reader then takes the default (98).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub dispatch_quota_refuse_pct: Option<u32>,
    /// The cross-harness `AgentPresence` projection with seen
    /// watermarks. Absent from a gateway that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub agent_presence: Option<Vec<AgentPresence>>,
    /// The newest roll receipts (`roll-<v>.json`, the
    /// push-roll tool's shape) in the gateway host's `<state>/rolls/`, so a
    /// roll's outcome shows without its log. Absent when the folder is not
    /// there, and from a gateway that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub rolls: Option<AdminRollReceipts>,
    /// Each host's route (`lan` or `fallback`) and its
    /// fallback socket's state, from `fleetctl hosts-doctor --json` (/// the paths doctor in Rust, the same JSON) run on the gateway's host
    /// (cached, refreshed every minute). Absent before the first run, and
    /// from a gateway that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub host_routes: Option<AdminHostRoutes>,
    /// One row per bake watcher status file
    /// (`runs/*.watch.status.json`, `bake-watch-status/1`) in the checkout's
    /// bake folder. Absent when the folder is not there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub bakes: Option<Vec<AdminBakeWatch>>,
    /// One row per away-doctor status file
    /// (`<state>/away-doctor/<host>.json`, `away-doctor-status/1`, written by
    /// on the gateway's host): the Access token's
    /// state and the fallback master's, so an expired token shows before a
    /// roll fails. Absent when the folder is not there, and from a gateway
    /// that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub away_doctor: Option<Vec<AdminAwayDoctor>>,
    /// The gateway host's vulpine launchd jobs (`launchctl list`, the station's labels), read
    /// every minute beside its other local facts. Absent before the first read, on a host without launchd, and from a
    /// gateway that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub gateway_jobs: Option<Vec<AdminFleetJob>>,
    /// The link matrix from the gateway host's side (`fleetctl links --json`, every minute), a
    /// shadow card. Absent before the first census, and from a gateway that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub link_matrix: Option<AdminLinkMatrix>,
    /// Each declared herdr host's machine state and ssh reach (`fleetctl herdr-hosts census`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub herdr_hosts: Option<AdminHerdrHosts>,
}

/// One away-doctor status file, as the gateway read it.
/// Names are the paths config's host name and ssh alias, never addresses;
/// never the token, the socket's path or a probe's text.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminAwayDoctor {
    /// The paths config's host name (`hub1`).
    pub host: String,
    /// The fallback ssh alias the doctor checked.
    pub fallback: Option<String>,
    /// The fallback socket: `master running`, `no master`, `absent` or
    /// `none`.
    pub master: String,
    /// A master ran when the doctor finished.
    pub ok: bool,
    /// When the doctor ran, UTC (`YYYY-MM-DDTHH:MM:SSZ`).
    pub checked_at: String,
    /// The run is older than an hour when the gateway read it: run the
    /// doctor again before trusting the row.
    pub stale: bool,
    /// The host whose doctor wrote the file when it
    /// was carried here over the route (`paths.py away-doctor --record
    /// --ship`: a client Mac's view of the gateway host's Access token), one plain
    /// name. Absent for a file this host's own doctor wrote, and from an
    /// older gateway. Appended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub from: Option<String>,
    /// The Access token's state: `valid`, `expired` or `unknown`. Named `access` on the wire
    /// because the Admin socket's sanitizer aliases any key that contains `token` (the
    /// field was `token`, arrived as `redacted-id-N` and the Fleet tab failed to decode).
    /// Absent from an older gateway: the Admin shows it as not reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub access: Option<String>,
}

/// The roll receipts the gateway's host holds.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminRollReceipts {
    /// When the folder was last read.
    pub read_at_ms: AdminDecimalU64,
    /// Newest version first, at most five.
    pub receipts: Vec<AdminRollReceipt>,
    /// Receipt files in the folder that did not parse (counted over all of
    /// them, not only the five shown).
    pub unreadable: u32,
}

/// One `roll-<v>.json` receipt (the push-roll tool's). The sha is text
/// for the eye, never spoken.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminRollReceipt {
    pub version: u32,
    /// The push number; absent for a roll that skipped the push.
    pub push: Option<u32>,
    pub sha: Option<String>,
    /// The gateway agent's pid after the kickstart.
    pub pid: Option<u32>,
    /// `speaker assets ready` was logged after the kickstart; absent when
    /// the kickstart never ran.
    pub speaker: Option<bool>,
    /// The failing step's rc, else 0.
    pub rc: i32,
    pub failed_step: Option<String>,
    /// ISO time the run ended.
    pub finished: Option<String>,
    pub seconds: Option<f64>,
    /// The steps that ran, in order (at most twelve).
    pub steps: Vec<AdminRollStep>,
}

/// One step of a roll receipt.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminRollStep {
    pub name: String,
    pub rc: i32,
    pub seconds: f64,
}

/// The host routes as the gateway's host sees them.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHostRoutes {
    /// When the doctor last finished (or failed).
    pub probed_at_ms: AdminDecimalU64,
    /// Why the last run gave no rows: `timeout`, `spawn_failed`,
    /// `unparsable`; the rows are the last good run's then.
    pub error: Option<String>,
    pub routes: Vec<AdminHostRoute>,
}

/// One host's route. Names are the paths config's host names and ssh
/// aliases, never addresses; the socket's path is not carried.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHostRoute {
    /// The paths config's host name (`hub1`, `pc2`).
    pub name: String,
    /// The LAN ssh alias, and the fallback alias when one is configured.
    pub lan: String,
    pub fallback: Option<String>,
    /// `auto`, `lan` or `fallback`.
    pub mode: String,
    /// The route a tool would use now: `lan` or `fallback`.
    pub via: String,
    /// The chosen route answered; absent when nothing was probed.
    pub answered: Option<bool>,
    /// `none`, `absent`, `master running` or `no master`; absent when the
    /// doctor did not read a socket.
    pub socket_state: Option<String>,
    /// The fallback socket's ssh master pid
    /// (`fleetctl hosts-doctor --pids`: `ssh -O check`'s answer). Absent
    /// when no master runs, and from a gateway or fleetctl that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub master_pid: Option<u32>,
    /// The master's transport pid (its first child: the ProxyCommand,
    /// cloudflared on the Access route). Never a command line, never a
    /// token. Absent when the master has no child.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub transport_pid: Option<u32>,
    /// The doctor probed and nothing answered, so a
    /// tool's route refuses (`refused` line); the Fleet row says
    /// "refuses (run just hosts away-doctor)". Never the line itself (it
    /// carries ssh's own words). Absent when the route answered or was not
    /// probed, and from a gateway or fleetctl that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub refused: Option<bool>,
}

/// One bake watcher's status file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminBakeWatch {
    pub run: String,
    /// `running`, `done`, `failed`, `absent` or `halted`.
    pub phase: Option<String>,
    pub spend_usd: Option<f64>,
    pub stop_usd: Option<f64>,
    pub halt_at_usd: Option<f64>,
    /// A lapsed gcloud login holds the watcher (the reason stays in the
    /// file: `bake.sh --status` prints it).
    pub paused: bool,
    pub paused_at: Option<String>,
    pub halted: bool,
    pub preemptions: u32,
    pub polls_good: u32,
    pub polls_missed: u32,
    /// The last good poll, UTC.
    pub as_of: Option<String>,
    /// When the gateway read the file, the last good poll was older than
    /// three polls (at least ten minutes): is the watcher running?
    pub stale: bool,
}

/// What the client's output clock saw during one assistant playback
/// (is a jitter buffer / concealer needed at all?). A gap is a
/// chunk scheduled after the previous chunk had already finished sounding —
/// the audible underrun the gateway cannot see from its side. Counts and
/// milliseconds only.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct PlaybackPlayoutReport {
    /// PCM chunks scheduled for this playback.
    pub chunks: u32,
    /// Chunks that started after the previous one had ended (a silent gap).
    pub gaps: u32,
    /// Total silent gap inserted, ms.
    pub gap_ms: u32,
    /// Longest single gap, ms.
    pub max_gap_ms: u32,
    /// Smallest audio-ahead margin seen when a chunk was scheduled, ms
    /// (0 = the buffer had run dry).
    pub min_buffer_ahead_ms: u32,
    /// The client's output clock stalled during this playback
    /// (nothing was audible from that point; the client rebuilt its
    /// output). Absent when it did not, and from clients that predate it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub output_stalled: Option<PlaybackOutputStall>,
    /// How many of `gaps` were real drains (the buffer was dry,
    /// at or under the client's 20 ms join floor, so the start lookahead
    /// applied again); `gaps - drains` is silence inserted with audio still
    /// buffered. Absent from clients that predate it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub drains: Option<u32>,
}

/// An output-clock stall the client saw during a playback.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct PlaybackOutputStall {
    /// Where it was caught.
    pub edge: PlaybackStallEdge,
    /// How far the output clock had fallen behind (first edge: behind the
    /// buffer's scheduled start; mid reply: behind the wall clock since
    /// the previous check), ms.
    pub lag_ms: i32,
    /// The output context's state when the stall was seen.
    pub context_state: PlaybackOutputState,
}

/// Where in a playback the output stall was caught.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PlaybackStallEdge {
    /// The first buffer's start time arrived and the clock had not reached it.
    FirstEdge,
    /// The periodic check while playing found the clock frozen.
    MidReply,
    /// A newer client's edge this reader does not know.
    #[serde(other)]
    Unknown,
}

/// A WebAudio context state, as the client reported it.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PlaybackOutputState {
    Running,
    Suspended,
    Closed,
    Interrupted,
    #[serde(other)]
    Other,
}

impl PlaybackStallEdge {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FirstEdge => "first_edge",
            Self::MidReply => "mid_reply",
            Self::Unknown => "unknown",
        }
    }
}

impl PlaybackOutputState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Suspended => "suspended",
            Self::Closed => "closed",
            Self::Interrupted => "interrupted",
            Self::Other => "other",
        }
    }
}

/// Stage 1: what the client's playback-residual
/// estimator saw for one microphone frame during assistant playback. The
/// far-end reference is the PCM the client itself played over the last
/// 500 ms, sample-aligned by the audio clock; the gateway cannot rebuild it
/// (mic PCM carries no timestamps), so the numbers travel with the hint.
/// Numeric only; the audio never leaves the client.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct PlaybackResidualMetrics {
    /// Best normalised correlation between the frame and the reference over
    /// the delay search (0..=1). Near 1 = the frame is the assistant's own
    /// echo; low with a high residual = something else is in the room.
    pub correlation: f32,
    /// RMS of the frame after the best-fit echo estimate is subtracted
    /// (linear full scale, 0..=1).
    pub residual_rms: f32,
    /// RMS of the raw frame (linear full scale, 0..=1).
    pub input_rms: f32,
    /// Delay of the strongest echo tap in samples at the microphone rate,
    /// measured from the newest reference sample. None when no tap rose
    /// above the noise (reference silent or fit rejected).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub echo_delay_samples: Option<u32>,
    /// False when the client's playback clock was displaced and it fell back
    /// to a fail-closed reference (correlation 1, residual 0).
    pub reference_valid: bool,
    /// Microphone samples in the frame the metrics describe.
    pub frame_samples: u32,
}

/// Explicit client-instance admission. Credentials must never enter diagnostics. `ephemeral`: minted
/// like `fresh` but never stored, for probes and tests; sent only to a gateway that offers `ephemeral_owner`.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
#[ts(export)]
pub enum ClientOwnerHello {
    Fresh {},
    Ephemeral {},
    Resume {
        owner_id: String,
        resume_token: String,
    },
}

impl fmt::Debug for ClientOwnerHello {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fresh {} => f.write_str("Fresh"),
            Self::Ephemeral {} => f.write_str("Ephemeral"),
            Self::Resume { owner_id, .. } => f
                .debug_struct("Resume")
                .field("owner_id", owner_id)
                .field("resume_token", &"[REDACTED]")
                .finish(),
        }
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ClientOwnerReceipt {
    pub owner_id: String,
    pub resume_token: String,
    pub lease_generation: u32,
}

impl fmt::Debug for ClientOwnerReceipt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientOwnerReceipt")
            .field("owner_id", &self.owner_id)
            .field("resume_token", &"[REDACTED]")
            .field("lease_generation", &self.lease_generation)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum InteractionModeId {
    Radio,
    OpenConversation,
    PushToTalk,
    OneShot,
    BoundedFollowUp,
    Dictation,
    FullDuplex,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum InteractionModeSource {
    BuiltinDefault,
    LoadoutDefault,
    Requested,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum InteractionModeApplyClass {
    SessionRebind,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct InteractionModeReceipt {
    pub requested: Option<InteractionModeId>,
    pub effective: InteractionModeId,
    pub live: InteractionModeId,
    pub schema_version: u32,
    pub policy_digest: String,
    pub source: InteractionModeSource,
    pub apply_class: InteractionModeApplyClass,
    pub generation: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum ClientControl {
    Hello {
        owner: ClientOwnerHello,
        client: String,
        capabilities: FrontendCapabilities,
        debug_traces: Option<bool>,
    },
    StartSession {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        interaction_mode: Option<InteractionModeId>,
        agent: String,
        workspace: String,
        loadout: Option<String>,
        persona: Option<String>,
        voice: Option<String>,
        model: Option<String>,
    },
    EndSession,
    VadHint {
        speaking: bool,
        confidence: Option<f32>,
        /// Stage 1: the sample-aligned far-end residual metrics the
        /// client already computes for this hint. Evidence only — absent on
        /// clients that predate the field and on hints sent outside playback.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        residual: Option<PlaybackResidualMetrics>,
    },
    TextUtterance {
        text: String,
        /// Which recogniser produced `text` when the client
        /// transcribed speech itself — `"browser"` is Vigil's in-browser
        /// dictation while the gateway's STT is down. Optional within
        /// protocol 5: absent for typed text and from an older client; an
        /// older gateway ignores it. Evidence only: the turn runs the same.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        stt_source: Option<String>,
        /// The client's own id for this line. The
        /// gateway echoes it on the turn's `user_transcript` so a frontend
        /// matches its local echo by id, never by words. 1 to 64 of
        /// `[A-Za-z0-9._:-]`; any other value is not echoed (the turn runs).
        /// Optional within protocol 5: absent from an older client; an older
        /// gateway ignores it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        utterance_id: Option<String>,
        /// (docs/contracts/capture.v1.md): a capture the turn
        /// carries to the brain: the bundle's manifest and up to eight
        /// annotated keyframes as images. Sent only to a gateway that offers
        /// `capture_attachment` (an older one would drop it and run the words
        /// alone). Optional within protocol 5.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        capture: Option<CaptureAttachment>,
    },
    /// Read text aloud through the session's TTS voice without consulting the
    /// Brain — the direct-readout entrance for glyphctl and scripted tools.
    /// with `room` set, the readout goes to that room's speaker
    /// (the gateway's room-speaker route) instead of the session voice.
    /// Additive: absent = today's behaviour.
    Speak {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        room: Option<String>,
    },
    /// Read a page (or handed-over text) aloud with a resumable
    /// cursor. Not a turn and not a brain call: the gateway reduces the page
    /// through the same local extractor `fetch_url` uses, over the typed tool
    /// door, then walks the segments through the session's TTS one at a time.
    /// Starting the same URL again continues where the operator left off
    /// unless `restart` is set.
    StartRead {
        /// The page to read. Exactly one of `url` or `text`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        url: Option<String>,
        /// Text to read directly, for a source the gateway cannot fetch.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        text: Option<String>,
        /// Ignore a stored cursor for this entry and read from the top.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        restart: Option<bool>,
        /// Echoed on the answering `ReadingProgress` so a client can tell its
        /// own answer from the progress the read emits at every segment.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        request_id: Option<String>,
    },
    /// Move or park the read in flight. Answered with a
    /// `ReadingProgress`, or a `reading_inactive` error when nothing is open.
    /// A `stop` with no read open is answered by a `ReadingProgress` with
    /// `active: false` instead (2026-10-04) — after one
    /// `read_fetch_cancelled` error per page fetch it cancelled.
    ReadingControl {
        action: ReadingAction,
        /// Echoed on the answering `ReadingProgress`; see `StartRead`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        request_id: Option<String>,
    },
    /// Invoke ONE brain tool directly — the typed door a
    /// runsheet uses instead of a prose turn. The gateway admits it only
    /// through the two gates a brain call passes (the bound loadout's
    /// `allowed_pi`, then the extension's own `tool_call` guard, which the
    /// runner re-applies), never through the Brain: no turn, no model call,
    /// nothing spoken. Answered with exactly one `ToolReceipt` carrying
    /// `request_id`.
    InvokeTool {
        /// A `pi_*` tool name.
        name: String,
        /// The tool's typed input; the extension's schema validates it.
        input: Value,
        /// Echoed on the receipt so a client can correlate.
        request_id: String,
        /// How long this one call may run, in
        /// seconds, when the tool waits longer than `[brain]
        /// tool_door_timeout_secs` (a `pi_herdr_report {wait_s}` long-poll).
        /// It raises the door for this call only, up to `[brain]
        /// tool_door_timeout_max_secs`; a wait above that is refused with a
        /// receipt naming the max. Optional: absent, the configured door
        /// applies, and a gateway that predates it ignores it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        timeout_secs: Option<u32>,
    },
    SwitchModel {
        model: String,
    },
    Interrupt,
    /// CALL — open the call window on the
    /// bound call loadout's session (`dialogue_mode = true`), as its bind
    /// does, so after HANGUP ("over and out") the line reopens without the
    /// wake. A call already open is left as it is; a loadout that is not a
    /// call is refused `call_not_capable`. Additive: a gateway that predates
    /// it refuses the frame as unknown (`invalid_json`), and
    /// `[invocation] call_control = false` ignores it.
    Call,
    /// A satellite's physical control (the puck's center
    /// button, its dial, its mute switch), forwarded as what was touched,
    /// never as what it should mean. The gateway maps it by the turn
    /// machine's state: a single press closes an armed request ("over") or
    /// cancels a reply that is sounding, a double press starts over, a long
    /// press toggles the mute, and the dial moves the room's volume. Each
    /// control traces one `satellite_control` row. Additive within protocol
    /// 5: a gateway that predates it refuses the frame as unknown
    /// (`invalid_json`), so the bridge sends it only when told to.
    SatelliteControl {
        control: SatelliteInput,
    },
    /// Hold-to-talk dictation. While the key is held the
    /// capture goes through the recogniser ONLY — no wake arming, no verb
    /// resolution, no decision shadow, no brain turn, no TTS; the
    /// recogniser's partials come back as `dictation_partial` and, at
    /// `released`, the held words settle into one `dictation_text` with
    /// `source = hold`. Playback not yet sounding waits for the release; a
    /// line already sounding pauses (`playback_pause`) for a client
    /// that declared it.
    /// Refused (`dictation_hold_disabled`) when the bound loadout says
    /// `[dictation] hold_to_talk = false`. Additive: a gateway that predates
    /// it refuses the frame as unknown, which a client treats as "no hold".
    DictationHold {
        state: DictationHoldState,
        /// `true` (the default) types the words as spoken; `false` lets the
        /// word-preserving cleanup run on them first.
        #[serde(default = "dictation_hold_literal_default")]
        literal: bool,
        /// The frontmost app at key-down (t2t's focus identity), for the
        /// trace and the insert path's own check; the gateway never types
        /// anywhere else on its account. Optional.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        focus: Option<DictationFocus>,
        /// Where the held capture comes from (`pressed` only;
        /// absent = `mic`). Additive within protocol 5: a gateway that
        /// predates it ignores the field.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        source: Option<DictationHoldSource>,
        /// 3-mode delivery (`literal` | `clean_paste` | `review`); omitted derives from `literal`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        delivery: Option<DictationDeliveryMode>,
        /// Opt-in to run LLM tidy even when the 12-cue restart gate did not trip.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        always_llm_tidy: Option<bool>,
    },
    /// The client's receipt for a `dictation_text` it saw land
    /// (its own insert for `source = hold`, the screen route's for `verb`):
    /// the screen agent's write receipt, relayed. The gateway keeps the
    /// latest per `request_id`; a spoken "scratch that" inside the window
    /// becomes an `erase_last_insert` carrying its `receipt_id`, and the
    /// agent decides at that moment whether the words are still untouched.
    /// Additive; a client that never sends it simply gets "nothing to
    /// scratch".
    ///
    /// (2026-10-04): the agent can refuse at the moment of
    /// typing (the operator switched apps after the settle). The client then
    /// sends `refused` instead of `proof`, only to a gateway whose hello
    /// offers `dictation_insert_refused`. Both are optional (protocol 5): a
    /// frame carrying neither is traced and dropped, and a `refused` wins
    /// over a `proof` on the same frame (nothing was typed).
    DictationInserted {
        request_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        proof: Option<InsertProof>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        refused: Option<InsertRefusal>,
    },
    /// Review mode. The client asks for a guarded tidy of a
    /// settled hold (`text` is the raw `dictation_text` it received) before
    /// it types anything; the gateway answers with one `dictation_tidy`
    /// and, until the review closes, routes the closed phrases "send it" /
    /// "say it plain" / "scratch that" to `dictation_review`. Refused
    /// (`dictation_hold_disabled`) like the hold. Optional, protocol 5.
    DictationTidyRequest {
        request_id: String,
        text: String,
        /// A style word for the tidy (`clean` when absent).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        style: Option<String>,
        /// Opt-in to bypass the 12-cue restart gate and run LLM tidy.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        always_llm_tidy: Option<bool>,
    },
    /// The operator chose (a key, or the spoken choice echoed
    /// back): the review for `request_id` closes. Traced; never spoken.
    DictationReview {
        request_id: String,
        choice: DictationReviewChoice,
    },
    /// What the agent's erase did, answering an
    /// `erase_last_insert`. `erased` is silent (a chip); every other outcome
    /// is spoken as a typed reason. The optional fields are the agent's own
    /// detail, traced never spoken.
    DictationErased {
        request_id: String,
        outcome: EraseOutcome,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        reason: Option<String>,
        /// `delete_range` or `backspaces`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        method: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable, type = "number")]
        chars: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        binding_intact: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        binding_reason: Option<String>,
    },
    /// Ask for the `state` snapshot (presence, live chips,
    /// current mood, agreed features). Additive; answered at any time.
    GetState,
    /// The operator's verdict on the mood of `turn_id`. Traced
    /// and projected; it never reaches the brain.
    MoodFeedback {
        turn_id: String,
        verdict: MoodVerdict,
    },
    AudioPlaybackObserved {
        turn_id: String,
        playback_id: String,
        active: bool,
        /// (stage 2a): how far into the turn's reply
        /// audio the client's output clock had reached, in milliseconds
        /// cumulative over the reply's chunks, at the capture end of the
        /// microphone frame this heartbeat follows — mapped through
        /// `getOutputTimestamp()`. Restarts with the chunk index when the
        /// reply's audio restarts (a new output generation). It lets the
        /// gateway align the TTS PCM it sent to the mic frame it just
        /// received (a playout-stamped far-end reference). Absent on clients
        /// that predate the field, on the stop heartbeat, and when the
        /// client's clock mapping is uncalibrated.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        played_ms: Option<f64>,
        /// Chunks of the reply the client has scheduled so far (the
        /// `playback_id` chunk index plus one when nothing was dropped); a
        /// mismatch against the gateway's sent-chunk count means the client
        /// dropped chunks and `played_ms` no longer maps onto the sent PCM.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        media_chunks: Option<u32>,
    },
    AudioEchoRiskObserved {
        turn_id: String,
        playback_id: String,
        active: bool,
    },
    AudioPlaybackReferenceObserved {
        turn_id: String,
        playback_id: String,
        calibrated: bool,
    },
    AudioPlaybackFinished {
        turn_id: String,
        playback_id: String,
        /// How the playback went on the output clock (playout
        /// evidence). Absent from clients that predate it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        playout: Option<PlaybackPlayoutReport>,
    },
    /// The client whose speaker actually played
    /// the reply says so. Only clients that declared
    /// `audio.playback_ack` may send it; the Gateway stamps the turn's
    /// audibility from it and never fabricates the stamp otherwise.
    /// `audible_ms` is the device's own measure of how long the reply
    /// sounded — an estimate on players that only report fetch completion.
    PlaybackDone {
        turn_id: String,
        playback_id: String,
        #[ts(type = "number")]
        audible_ms: u64,
    },
    FrontendToolResult {
        call_id: String,
        result: Value,
    },
    HerdrPaneFocusConfirmation {
        action: String,
        capability: String,
        pane_id: String,
        session_id: String,
        nonce: String,
        #[ts(type = "number")]
        expires_at_ms: u64,
        approved: bool,
    },
    HerdrCommandConfirmation {
        action: String,
        capability: String,
        ownership_id: String,
        recipe: String,
        pane_id: String,
        session_id: String,
        nonce: String,
        #[ts(type = "number")]
        expires_at_ms: u64,
        approved: bool,
    },
    BackgroundWorkSettledAck {
        event_id: String,
    },
    /// A signed yes for ONE signed-only approval request (a
    /// hazard unlock), carried from a Glyph whose gateway runs
    /// on another host: the four fields `fox9grants approve sign` prints,
    /// exactly what `approvalctl redeem` hands the approval socket. The
    /// gateway verifies it as the socket does (the enrolled key, the
    /// sixty-second expiry, the nonce book) and answers with a
    /// `signed_approval` event. Accepted only from a client that declared
    /// the `approval.signed` confirmation action. Additive within protocol
    /// 5: an older gateway refuses the frame as unknown (`invalid_json`).
    ApprovalRedeem {
        id: String,
        nonce: String,
        #[ts(type = "number")]
        exp: u64,
        sig: String,
    },
    /// The operator's Deny on the Glyph's signed card. Settles
    /// the signed-only request `id` as denied (`by: glyph`, `path:
    /// signed`); never approves anything. Same admission as
    /// `approval_redeem`; answered with a `signed_approval` event.
    ApprovalDeny {
        id: String,
    },
    /// (enrolled gate): the Glyph opens an inject span before
    /// the first chunk of `glyphctl inject-audio` PCM and closes it after the
    /// last, so the gateway marks the speech between as `source: inject` on
    /// the enrolled gate's rows and the verb tier rows (evidence only; it
    /// refuses nothing). `span_id` pairs the close with its open. Additive
    /// within protocol 5: an older gateway refuses the frame as unknown
    /// (`invalid_json`) and the audio flows unmarked, as before.
    InjectSpan {
        open: bool,
        span_id: String,
    },
    /// (`glyphctl avatar <json>`, avatar-action.v1): the operator
    /// sends ONE typed avatar action to this session's rig, with no brain
    /// turn. The gateway runs it through the same strict parse and router a
    /// producer's action goes through (the declared verb, the published
    /// vocabulary, the bounds), stamps `source: requested_emotion` when the
    /// action names none, and either sends it back as `avatar_action` or
    /// answers an `avatar_action_refused` error naming the closed reason.
    /// Either way the frontend's Admin row counts it. Additive within
    /// protocol 5: an older gateway refuses the frame as unknown
    /// (`invalid_json`).
    ///
    /// `session_id` names another live session whose
    /// frontend bound an avatar router (as its Admin row names it): the
    /// action is queued on that session and routed by ITS router (the
    /// operator exercises Vigil's rig from the Glyph's shell). Refused (an
    /// `error`): `avatar_session_unknown` (no live bound session has that
    /// id), `avatar_session_busy` (its queue is full), `avatar_session_ui`
    /// (a role `ui` connection observes, it never puppeteers). Its own id,
    /// or absent, is this session's rig, as before.
    AvatarAction {
        action: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        session_id: Option<String>,
    },
    /// (answer-card.v1 addendum 2): what the frontend did
    /// with one `render`: `drawn`, `refused` (its registry would not draw
    /// the body: `reason` names why) or `dropped` (it never showed it). The
    /// gateway counts it on the session's Admin row, traces it
    /// (`render_receipt`, never the body) and keeps the latest outcome per
    /// render id for the producer. `kind` is the frame's kind as the
    /// frontend read it (≤ 40 chars). Additive within protocol 5: an older
    /// gateway refuses the frame as unknown (`invalid_json`) and nothing
    /// else changes.
    RenderReceipt {
        render_id: String,
        kind: String,
        outcome: RenderReceiptOutcome,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        reason: Option<RenderReceiptReason>,
    },
    /// A role `ui` client follows another
    /// live session read-only — the phone over ssh watching the Glyph. The
    /// gateway answers `observe_started` and then forwards that session's
    /// transcript, reply text and dialogs as `observed` events; an
    /// `observe_ended` closes it (the session went away). `session_id`
    /// names the session (as its Admin row does); absent = the sole live
    /// session whose frontend is not a `ui`. Refused (an `error`):
    /// `observe_not_ui`, `observe_unavailable`, `observe_no_session`,
    /// `observe_ambiguous`, `observe_unknown_session`, `observe_self`. Read
    /// only by construction: an answer the observer types reaches its own
    /// session, never the observed one's dialog. A second request replaces
    /// the first. Additive within protocol 5: an older gateway refuses the
    /// frame as unknown (`invalid_json`).
    ObserveSession {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        session_id: Option<String>,
    },
    /// What the frontend's avatar rig draws now — its
    /// kind, the rig manifest's id (≤ 64 chars), the state drawn (≤ 64
    /// chars), the decode path and the drawn clip's decode time (ms). Sent
    /// when one of them changes and again after each bind; the gateway keeps
    /// the latest on the session's Admin row (`avatar_rig`) and refuses
    /// nothing visible (an out-of-bounds report is traced and dropped).
    /// Additive within protocol 5: the gateway's hello offers the feature
    /// `rig_report`, and a client sends the frame only to a gateway that
    /// offers it (an older one would refuse it as `invalid_json`).
    RigReport {
        kind: AvatarRigKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        manifest_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        state: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        decode: Option<AvatarRigDecode>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        decode_ms: Option<u32>,
        /// The bytes the drawn clip's decoded frames hold.
        /// An older gateway ignores it (the frame's fields are not closed).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable, type = "number")]
        held_bytes: Option<u64>,
        /// The snapshot scale in percent (25, 50, 100).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        scale_pct: Option<u16>,
        /// What a face rig painted for `state` when its art
        /// folds it (`sleepy` drawn as `sad`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        drawn_as: Option<String>,
        /// A face rig's mood layer (the mood and the
        /// emotion it folds onto). An older gateway ignores it (the frame's
        /// fields are not closed), so it needs no feature of its own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        mood: Option<AvatarRigMood>,
    },
    /// An observer answers the dialog open on
    /// the session it observes (`observe_session`), as that session's owner.
    /// `owner` must be a `resume` naming the observed session's owner and its
    /// resume token (the observer's own owner is a different attachment); the
    /// gateway checks it on the answer, in the observed session, against the
    /// owner the dialog was asked of, and reads `text` there as a typed
    /// answer (1..=1000 chars). The settled dialog reaches the observer as an
    /// `observed` `brain_ui_answered` with `answered_by: observer`. Refused
    /// (an `error`): `observe_answer_not_following`, `observe_answer_invalid`,
    /// `observe_answer_busy`, `observe_answer_unavailable`,
    /// `observe_answer_not_owner`, `observe_answer_no_dialog`. Additive
    /// within protocol 5: an older gateway refuses the frame as unknown
    /// (`invalid_json`).
    ObservedAnswer {
        session_id: String,
        text: String,
        owner: ClientOwnerHello,
    },
    /// The Glyph's own memory footprint,
    /// read on its host (native read: main, WebKit's helpers, the
    /// app's helpers, the sum and the main process's lifetime max), in
    /// tenths of a MiB. The gateway keeps the latest on the Admin's
    /// Performance snapshot (`glyph_footprint`), so an Admin on another host
    /// sees this Glyph; an out-of-bounds report is traced and dropped. Never
    /// answered. Additive within protocol 5: the gateway's hello offers the
    /// feature `footprint_report`, and a client sends the frame only to a
    /// gateway that offers it (an older one would answer `invalid_json`).
    FootprintReport {
        main_mb_tenths: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        webkit_mb_tenths: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        helpers_mb_tenths: Option<u32>,
        total_mb_tenths: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        max_mb_tenths: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        processes: Option<u32>,
        /// The gpu orb's probe result, `webgpu` or
        /// `fallback`; appended, absent when the gpu look was not drawn. A
        /// word the gateway does not know is dropped, never the report.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        gpu: Option<String>,
        /// The fallback's reason in snake case (`no_adapter`, …).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        gpu_reason: Option<String>,
    },
    /// (NOT DONE): what the frontend did with one `avatar_action`
    /// it was sent, by the event's `action_id`: `drawn`, or `refused` with
    /// its closed reason. `verb` is the action's verb as the frontend read
    /// it (one of the five, or `unknown`). The gateway counts it on the
    /// session's Admin row (`avatar_routing.receipts`) and traces it
    /// (`avatar_receipt`, never the argument); a receipt for an id it did
    /// not send is traced `avatar_receipt_ignored` and dropped. Additive
    /// within protocol 5: the gateway's hello offers the feature
    /// `avatar_receipt`, and a client sends the frame only to a gateway
    /// that offers it.
    AvatarReceipt {
        action_id: String,
        verb: String,
        outcome: AvatarReceiptOutcome,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        reason: Option<AvatarReceiptReason>,
    },
    /// The frontend's rig changed the names it draws
    /// after bind (Vigil loaded a theme.json whose clip names differ from
    /// the committed table): the session's avatar router takes the new
    /// vocabulary in place of the one the hello published (the declared
    /// verbs and the counts stay), and the Admin row lists it. Ignored
    /// before the capabilities are declared. Additive within protocol 5:
    /// the gateway's hello offers the feature `avatar_redeclare`, and a
    /// client sends the frame only to a gateway that offers it.
    AvatarRedeclare {
        vocabulary: AvatarVocabulary,
    },
    /// The live sessions on this gateway, for
    /// any bound frontend (a phone's role `ui` included) without the tool
    /// door's receipt: answered by one `live_sessions` event (the Admin's
    /// "Live sessions" rows, one rule). Additive within protocol 5: the
    /// gateway's hello offers the feature `list_sessions`, and a client
    /// sends the frame only to a gateway that offers it.
    ListSessions {
        /// The asker's own id, echoed on the
        /// `live_sessions` answer (and on the `observe_unavailable` error),
        /// so two askers on one connection (the Glyph's Live sessions card
        /// and `glyphctl sessions`) never take each other's answer. Sent only
        /// to a gateway whose hello offers `list_sessions_request_id`; an
        /// older gateway parses the frame and ignores the member.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        request_id: Option<String>,
    },
    /// The frontend's sidecar window
    /// (the Glyph's conversation window) changed state: its client word
    /// (`name`: `convo-gpui`, `convo-freya`, `convo`; 1 to 32 characters of
    /// `a-z 0-9 _ -`), its state word (`running`, `restarting`, `gave_up`,
    /// `exited`, `failed`, `off`), the restart it is on while `restarting`
    /// (else the restarts used in the current count) and the restarts
    /// allowed. Sent on every change and again after each bind; the gateway
    /// keeps the latest on the session's Admin row (`sidecar`). Never
    /// answered: an out-of-bounds report, or one from a client whose hello
    /// did not declare the feature, is traced `sidecar_report_ignored` and
    /// dropped. Additive within protocol 5 behind the hello feature
    /// `sidecar_report`: the gateway offers it, the client declares it in its
    /// capabilities, and the client sends the frame only to a gateway that
    /// offered it (an older one would refuse it as `invalid_json`).
    SidecarReport {
        name: String,
        state: String,
        restarts: u32,
        restart_limit: u32,
    },
    /// One of the frontend's media routes changed state: the route (`microphone`, `speaker`), the
    /// frontend's acquisition generation for it (1 or more; one more for each acquisition, replacement or reacquire),
    /// that generation's lifecycle word (`probing`, `denied`, `unavailable`, `stale`, `replacing`, `active`,
    /// `degraded`, `stopping`, `settled`) and whether it asked for the system default or a chosen device (`default`,
    /// `chosen`; never the device's id or label). Sent on every change and again after each bind; the gateway keeps the
    /// latest per route on the session's Admin row (`media_routes`). A report older than the kept one (a lower
    /// generation: a superseded acquisition finishing late) is refused `stale_generation`. Never answered: a refused
    /// report, or one from a client whose hello did not declare the feature, is traced `media_route_report_ignored` and
    /// dropped. Additive within protocol 5 behind the hello feature `media_route_report`, as `sidecar_report`.
    MediaRouteReport {
        route: String,
        generation: u32,
        state: String,
        selection: String,
    },
    /// The frontend's audio device report (device_audio.rs); hello feature `device_audio_report`.
    DeviceAudioReport(DeviceAudioReport),
    /// After a transport drop mid-reply, the
    /// RESUMED owner (the same owner id, a new attachment) asks for the
    /// reply's audio from `next_seq` on: the `index` of the first
    /// `audio_chunk` of `turn_id` it never received. The gateway keeps the
    /// last 3 s of each owner's reply chunks (the replay ring, kept a short
    /// while after the drop); a cursor inside the ring is answered with the
    /// chunks from `next_seq` through the last one issued (each an
    /// `audio_chunk` with its original `turn_id` and `index`, then its
    /// binary frame), then one `playback_resumed`; anything else with one
    /// `playback_resume_refused` and nothing else. Nothing before `next_seq`
    /// is sent again. Additive within protocol 5 behind the hello feature
    /// `resume_playback`: the gateway offers it, the client declares it, and
    /// the client sends the frame only to a gateway that offered it.
    ResumePlayback {
        turn_id: String,
        #[ts(type = "number")]
        next_seq: u64,
    },
    /// The client holds the reply's audio of `turn_id`
    /// before `next_seq` (one past the `index` of the last `audio_chunk` it
    /// received in full). The gateway drops those chunks from the owner's
    /// replay ring, so a reply the client holds in full is not held for a
    /// wake after its link goes, and one cut off mid-stream keeps only its
    /// tail. No answer frame; traced `playback_received`. Sent while the
    /// attachment that issued the reply is still the writer. Additive within
    /// protocol 5 behind the hello feature `playback_received` (with
    /// `resume_playback`, which keeps the ring): a gateway that knew only
    /// `resume_playback` would refuse the frame.
    PlaybackReceived {
        turn_id: String,
        #[ts(type = "number")]
        next_seq: u64,
    },
    /// The phone's Push to Talk wake token, sent when it joins its channel and `null`
    /// when it leaves or forgets the pairing. The gateway keeps it for this owner, in memory only, and when a reply is
    /// held for the owner after its link is gone sends one textless `pushtotalk` push; the phone re-dials as the same
    /// owner and asks `resume_playback`. Additive within protocol 5 behind the hello feature `wake_token`.
    ///
    /// a token may name the APNs environment it was issued for and the app's bundle id, so one gateway wakes a
    /// development build and a TestFlight build alike (each push goes to the token's environment and topic, a
    /// bundle the gateway's `[push]` allows); a token without them is sent as `[push]` says, as before.
    WakeToken {
        kind: WakeTokenKind,
        token: Option<PushWakeToken>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        apns_environment: Option<WakeTokenEnvironment>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        bundle_id: Option<String>,
    },
    /// The phone's answer to [`ServerEvent::AnnounceReady`] on its live link: `taken` true when
    /// the app is running and will name Fox the speaker and ask the line back itself (`resume_playback` with the
    /// alias `announce`, on this same link), so the gateway sends no push; false with a closed `reason` word
    /// (`background`, `busy`, `not_ready`, `stale`, ...) when it will not, and the gateway sends the push at once
    /// instead of waiting out its budget. Additive within protocol 5 behind the hello feature `announce_link`.
    AnnounceTaken {
        id: String,
        taken: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        reason: Option<String>,
    },
    /// (`wake_relay.rs`): a phone's signed registration for the wake relay, for the gateway to carry.
    WakeRelay(WakeRelayForward),
    /// (`peer_message.rs`): a message for another paired device. Feature `peer_messages`.
    PeerMessageSend(PeerMessageSend),
    /// The recipient's `delivered`, `read` or `heard` for one `peer_message`.
    PeerMessageAck(PeerMessageAck),
    /// (`needs_you.rs`): answer a `needs_you` ask row: `option` (0-based), or none to skip. Feature
    /// `needs_you`; answered by `needs_you_answered`.
    NeedsYouAnswer {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        option: Option<u32>,
    },
    /// The ScreenContext presence feed — the operator's front app on the frontend's machine as typed
    /// brain input: its bundle id, a coarse category (`editor`, `browser`, `terminal`, `chat`, `media`, `other`) and
    /// the seconds since the last keyboard or pointer input. Sampled by the Glyph on change (never faster than 1 Hz)
    /// while its Operations > Brain switch "Share the front app with the brain" is on (the default since); an
    /// absent `context` is the switch turned off, and the gateway drops what it held. Never a window title, never text,
    /// never pixels. The gateway holds the latest and attaches it to each brain turn as `screen_context` (the trace's
    /// `presence_context_attached`, source `presence`; the Admin row's last attached context). Never answered: an
    /// out-of-bounds report, or one from a client whose hello did not declare the feature, is traced
    /// `screen_context_report_ignored` and dropped. Additive within protocol 5 behind the hello feature
    /// `screen_context_report`, as `sidecar_report`.
    ScreenContextReport {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        context: Option<ScreenContextFeed>,
    },
    /// The frontend's motion-plan switch (the Glyph's
    /// Operations > Look > "Fox follows replies"). Since the owner's ruling of
    /// 2026-10-22 the gateway asks the decision model's `motion_plan`
    /// question after every finished reply (`[decision_shadow] motion_plan`,
    /// on by default): `on: false` stops it for this session, `on: true`
    /// asks again. The station's config stays the ceiling (a config that is
    /// off stays off), and the session's Admin row says which of the two
    /// turned it off (`avatar_routing.motion_plan_state`). Sent on every
    /// change and again after each bind; never answered: a frame from a
    /// client whose hello did not declare the feature is traced
    /// `motion_plan_switch_ignored` and dropped. Additive within protocol 5
    /// behind the hello feature `motion_plan_switch`, as `sidecar_report`.
    MotionPlanSwitch {
        on: bool,
    },
    /// (docs/contracts/file.v1.md): the bytes of a file this connection was shown (a
    /// `file.v1` render to its own session or to the session it observes), by the SHA-256 the render named. Answered
    /// with `file_chunk` frames in order, or one `file_fetch_refused`.
    FileFetch {
        sha256: String,
    },
    /// A room a scanner this frontend runs heard the operator in (`room_observation.rs`).
    /// Never answered; additive within protocol 5 behind the hello feature `presence_observation`.
    PresenceObservation {
        source: PresenceObservationSource,
        room: String,
    },
    /// The operator tapped chip `id`, whose `chip` event declared `action` (`chip_tap.rs`). The
    /// gateway does what it offered at most once while the chip lives: `run_as_turn` runs the words it kept as a turn.
    /// A replayed tap, or one for a chip that is not the offer, does nothing; a tap that came too late is answered
    /// with the chip `missed_address_expired`. Never answered otherwise; additive within protocol 5 behind the hello
    /// feature `chip_tap`.
    ChipTap {
        #[ts(type = "number")]
        id: u64,
        action: ChipAction,
    },
    /// Push-to-talk (the Glyph's Control+fn). `pressed` cancels a sounding reply and arms a request with
    /// no wake word, held open through pauses; `released` closes it at once, as the puck's "over". Never answered;
    /// traced `talk_hold`; additive within protocol 5 behind the hello feature `talk_hold`.
    TalkHold {
        state: DictationHoldState,
    },
    /// Authoritative STT transcript frame from a client that
    /// negotiated `stt_owner = "client"` at hello. Refused (`client_stt_not_negotiated`)
    /// when the session's STT slot is gateway-owned.
    ClientStt {
        is_final: bool,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        confidence: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        cohort_id: Option<u32>,
    },
    /// (`steer_queue.rs`): queue `text` for the running brain turn: a steering message (taken in
    /// after the turn's current tool calls), or with `follow_up` one taken in once the turn ends. At most
    /// `QUEUE_STEER_CHARS` characters; nothing is queued while no brain runs. Answered by the next `queue_update`;
    /// additive within protocol 5 behind the hello feature `steer_queue`.
    QueueSteer {
        text: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        follow_up: bool,
    },
    /// Drop every message queued for the running brain turn (pi's queue clears only as a whole;
    /// a frontend that removes one message clears and queues the rest again). Answered by the next `queue_update`;
    /// additive within protocol 5 behind the hello feature `steer_queue`.
    QueueClear,
}

/// One sample of the ScreenContext presence feed as the
/// frontend sends it (`ClientControl::ScreenContextReport`): the front app's
/// bundle id (absent when nothing is frontmost), its coarse category word
/// (bounded by the gateway: `AdminScreenCategory::parse`) and the idle
/// seconds. Closed: a field the feed never carries (a title, text) refuses
/// the frame.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ScreenContextFeed {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub bundle_id: Option<String>,
    pub category: String,
    pub idle_s: u32,
}

/// What a frontend did with a render.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum RenderReceiptOutcome {
    /// Its renderer drew the body.
    Drawn,
    /// Its registry would not draw the body (a fallback card shows).
    Refused,
    /// It never showed the render (a bad envelope, or no panel).
    Dropped,
}

impl RenderReceiptOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Drawn => "drawn",
            Self::Refused => "refused",
            Self::Dropped => "dropped",
        }
    }
}

/// Why a frontend refused or dropped a render (a closed
/// set; the trace and the Admin name it, never the body).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum RenderReceiptReason {
    /// The frontend's registry does not know the kind.
    UnknownKind,
    /// The body is not the kind's shape as the frontend reads it.
    BadBody,
    /// The renderer threw.
    RenderFailed,
    /// The frame's envelope was malformed (the Client Core refused it).
    BadEnvelope,
    /// The frontend has no render panel to show it in.
    NoPanel,
}

impl RenderReceiptReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UnknownKind => "unknown_kind",
            Self::BadBody => "bad_body",
            Self::RenderFailed => "render_failed",
            Self::BadEnvelope => "bad_envelope",
            Self::NoPanel => "no_panel",
        }
    }
}

/// Where a signed-only approval request stands, as the Glyph's
/// signed card shows it.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SignedApprovalState {
    /// Waiting for a signature (the card's Approve / Deny).
    Pending,
    /// A verified signed redemption approved it.
    Approved,
    /// The operator denied it on the card.
    Denied,
    /// The redemption or the deny was refused; `reason` says why.
    Refused,
    /// Its deadline passed with no signature; it settled as
    /// `expired` (`by: deadline`, `path: signed`) and the card clears.
    /// Additive within protocol 5.
    Expired,
}

/// The signed-only request a Glyph-bound attachment's card is
/// waiting on, carried in `get_state` so a Glyph that reconnects after the
/// `signed_approval` pending event redraws the card and can still redeem or
/// deny it over its own socket. The id is what a client Mac signs (never
/// spoken or shown); `words` is what the card names. Absent once the
/// request settles (approved, denied or lapsed).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct PendingSignedApproval {
    pub id: String,
    pub words: String,
    #[ts(type = "number")]
    pub deadline_ms: u64,
}

/// An operator's deny that settled the approval a home action
/// waited on, as the action's typed refusal (`reason: denied_by_operator`):
/// `path` is how the answer arrived (`signed`: the Glyph's signed card) and
/// `by` who gave it (`glyph`).: the same shape carries a
/// signed-only request that lapsed unsigned (`reason: expired`, `by:
/// deadline`, `path: signed`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct OperatorDenial {
    pub path: String,
    pub by: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct FrontendCapabilities {
    pub protocol_version: u32,
    pub audio: Option<AudioCapabilities>,
    pub tools: Vec<String>,
    pub avatar_actions: Vec<String>,
    #[serde(default)]
    pub confirmation_actions: Vec<String>,
    /// What kind of Frontend Skin this is. Defaults reproduce
    /// today's overlay Glyph, so unchanged clients need no change.
    #[serde(default)]
    pub kind: FrontendKind,
    /// Which turn roles the client may hold. `full` is Glyph.
    #[serde(default)]
    pub role: FrontendRole,
    /// Portable room label (≤ 32 chars); never an address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub room: Option<String>,
    /// /: who owns each speech stage for this client.
    /// Absent = the gateway owns everything (today's Glyph).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub speech: Option<SpeechOwnership>,
    /// Feature names the client consumes (`presence`,
    /// `procedure`, `mood`, `chips`, `receipts`, `attention`). Unknown names
    /// are ignored; the gateway sends only what was declared.
    #[serde(default)]
    pub features: Vec<String>,
    /// (avatar-action.v1): the names the rig can draw, per
    /// verb. Absent = verbs are checked by name only; a present list is
    /// closed (the gateway refuses any other argument `unknown_argument`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub avatar_vocabulary: Option<AvatarVocabulary>,
    /// (answer-card.v1 addendum, 2026-10-14): the render
    /// component kinds this frontend can draw (`RenderComponentKind` ids,
    /// `bar.v1` ...). Absent or empty = none: the gateway sends a `render`
    /// event only for a declared kind and drops the rest (`render_dropped`).
    /// Unknown names are ignored.: the same list also names the
    /// `card.v1` block kinds the frontend draws (`PanelBlockKind` ids,
    /// `stats.v1` ...); a card's undeclared block reaches it as `text.v1`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub render_kinds: Option<Vec<String>>,
    /// Reach: the reach route this connection rides, as the
    /// shell knows it (`client_reach.rs`). Absent = not known (today's hello).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub reach: Option<ClientReach>,
    /// This build's product, version and gateway floor. Absent = no floor either way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub client_version: Option<ClientVersion>,
    /// Client-owned STT/TTS capability offer negotiated at hello.
    /// Absent = gateway owns both STT and TTS (default, backwards compatible).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub speech_offer: Option<Box<SpeechCapabilityOffer>>,
}

/// (avatar-action.v1): a rig's published names. A verb whose
/// list is absent is unconstrained by name; `set_state` and `focus` take
/// closed arguments and need no list.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AvatarVocabulary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub set_expression: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub play_animation: Option<Vec<String>>,
    /// `true` when the rig's own presence reducer
    /// already draws tool outcomes (working, attention, error), so the
    /// gateway's tool-receipt reactor sends it nothing. Absent = false.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub presence_draws_tools: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AudioCapabilities {
    pub input_pcm: bool,
    pub output_pcm: bool,
    pub sample_rates_hz: Vec<u32>,
    /// Satellites send fixed-size PCM frames (20 ms on the
    /// ESPHome puck). Absent = the client streams as it likes (Glyph).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub frame_ms: Option<u16>,
    /// A second uplink channel carries the device's own
    /// playout as the canceller's far-end reference (fulloch shape).
    #[serde(default)]
    pub reference_channel: bool,
    /// The client will send `PlaybackDone`. Without it the
    /// gateway records audibility as unknown, never estimated.
    #[serde(default)]
    pub playback_ack: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct VoiceProfile {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
}

/// The shape of a Frontend Skin.: Vigil's skin is `vigil` on the
/// wire; a hello that still says the pre-rename word reads as `vigil` for one release, and no protocol version moved.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum FrontendKind {
    #[default]
    Overlay,
    // legacy-id: the pre-rename wire word, read for one release
    #[serde(alias = "codec")]
    Vigil,
    Satellite,
}

/// The turn roles a client may hold. `speaker` and `ui`
/// clients never arm and never own a turn; `mic` clients never receive audio.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum FrontendRole {
    #[default]
    Full,
    Mic,
    Speaker,
    Ui,
}

/// Who detects the wake word for this client.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum WakeOwner {
    #[default]
    Gateway,
    Device,
}

/// Who cancels the device's own echo. `none` is refused unless
/// `role = mic` with a gateway-side reference.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AecOwner {
    #[default]
    Gateway,
    Device,
    None,
}

/// Client-owned speech stages, per client.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SpeechStageOwner {
    #[default]
    Gateway,
    Client,
}

/// Ownership of the four speech stages. Every default is the
/// gateway, i.e. today's contract.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct SpeechOwnership {
    #[serde(default)]
    pub wake: WakeOwner,
    #[serde(default)]
    pub aec: AecOwner,
    #[serde(default)]
    pub stt: SpeechStageOwner,
    #[serde(default)]
    pub tts: SpeechStageOwner,
}

/// One-shot invocation lifecycle feedback for frontends. `armed` means the
/// wake was heard and the request ear is open; the disarm kinds explain why an
/// armed window closed without a committed request. `refused_nearfield` means
/// an armed commit was dropped because its audio sat below the configured
/// near-field floor. `closed` acknowledges an over-and-out: the
/// session is rotating and a successor `session_started` follows. Kinds carry
/// no transcript text and no turn, cancellation, or commit authority.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum InvocationFeedbackKind {
    Armed,
    Acknowledged,
    /// The operator cancelled the armed window by voice.
    Cancelled,
    DroppedLongDump,
    Expired,
    Cleared,
    RefusedNearfield,
    Closed,
    /// Protocol slice item 2: the armed request was
    /// committed as a turn. Sent only to carry that request's terminal
    /// receipt; it has no chip. Additive within protocol 5.
    Committed,
}

/// Protocol slice item 2: why an
/// armed request ended. A closed set: exactly one `invocation_feedback` per
/// `armed_request_id` carries it. A near-field refusal is a turn-admission
/// refusal of a request that was `committed`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum InvocationTerminalReason {
    Acknowledged,
    Cancelled,
    Committed,
    /// The long-dump policy threw the capture away; `rearmed_request_id`
    /// names the successor when the window re-opened in the same step.
    Discarded,
    Expired,
    Cleared,
    /// Over-and-out closed the session with the request still armed.
    RadioClosed,
}

/// Protocol slice item 3: where a voice session is in
/// its life. `closed` is the terminal close receipt; `start_rejected` ends a
/// `starting` that never became a session.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SessionLifecycleStage {
    Starting,
    Started,
    StartRejected,
    Rotating,
    Closing,
    Closed,
}

/// Slice item 3: why a voice session is closing.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SessionCloseCause {
    /// The client sent `end_session`.
    EndSession,
    /// The gateway is stopping (close code 1012); the receipt that follows
    /// the socket close is the gateway's own trace, not this wire.
    GatewayStop,
}

/// Slice item 3: how a session's teardown settled, rather than the
/// optimistic `closed` trace.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SessionCloseOutcome {
    Succeeded,
    Failed,
    TimedOut,
    CleanupUncertain,
}

/// Why a session's recogniser stopped (the STT reader's
/// terminal error), a closed set.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SttErrorReason {
    /// The recogniser's connection closed (a crashed or restarted sidecar).
    TransportClosed,
    /// Reading the recogniser's connection failed.
    TransportReadFailed,
    /// The recogniser announced itself twice on one connection, so its
    /// admission was revoked.
    DuplicateReady,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct PersonaProfile {
    pub id: String,
    pub display_name: String,
    pub voices: Vec<VoiceProfile>,
    pub default_voice: Option<String>,
}

/// Gateway-authored semantic interaction phase, not local connection or
/// physical playback state. Frontends may explicitly reduce it for display.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum InteractionPhase {
    Idle,
    Listening,
    Armed,
    Thinking,
    Speaking,
    Interrupted,
}

/// The lines of a long-form request a re-decode supersedes,
/// zero-based and inclusive (nanosamurai's "replaces lines N-M").
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct TranscriptRevision {
    pub from_line: u32,
    pub to_line: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum ServerEvent {
    Hello {
        protocol_version: u32,
        binary_audio: bool,
        /// Feature names this gateway can send.
        #[serde(default)]
        features: Vec<String>,
        /// This gateway's version. Absent from an older gateway.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        gateway_version: Option<String>,
        /// The oldest version admitted, per client product (`version_floor.rs`). Absent = no floor.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        min_client: Option<std::collections::BTreeMap<String, String>>,
        /// Extension contracts and `major.minor` versions this build speaks.
        /// Optional within protocol 5; older clients ignore it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        extension_contracts: Option<std::collections::BTreeMap<String, String>>,
    },
    CapabilitiesAccepted {
        owner: ClientOwnerReceipt,
        input_sample_rate_hz: u32,
        input_channels: u16,
        binary_audio: bool,
        /// The features both sides agreed on (declared ∩ offered).
        #[serde(default)]
        features: Vec<String>,
    },
    SessionStarted {
        interaction_mode: InteractionModeReceipt,
        session_id: String,
        continuity_id: String,
        model: Option<String>,
        /// How many brain tools the bound loadout admits (its
        /// resolved `tools.allowed_pi` list), so a client can print the
        /// count. Optional within protocol 5: absent from an older gateway
        /// and from a bind with no loadout; older clients ignore it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        tools_bound: Option<u32>,
    },
    ModelsAvailable {
        models: Vec<String>,
        current: Option<String>,
    },
    VoiceProfilesAvailable {
        personas: Vec<PersonaProfile>,
        current_persona: String,
        current_voice: String,
        current_voice_label: String,
        voice_source: String,
        voice_selection_locked: bool,
    },
    ModelChanged {
        model: String,
        /// `false` on a provider failover and on its return to the primary: the gateway moved
        /// the session, so a frontend does not pin `model` for its next `start_session`. Absent means sticky.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        sticky: Option<bool>,
    },
    SessionEnded,
    /// Protocol slice item 3: the typed voice-session
    /// lifecycle. Additive within protocol 5 and sent only to a client that
    /// declared the `session_lifecycle` feature; `session_started` /
    /// `session_ended` are unchanged beside it.
    SessionLifecycle {
        stage: SessionLifecycleStage,
        /// The voice session this stage is about (absent on `starting` and
        /// `start_rejected`: no session exists yet).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        session_id: Option<String>,
        /// On `rotating` and the successor's `started`: the session it replaced.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        predecessor_session_id: Option<String>,
        /// On `started`: the Brain continuity the session is bound to.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        continuity_id: Option<String>,
        /// On `closing` and `closed`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        cause: Option<SessionCloseCause>,
        /// On `closed`: the terminal close receipt's outcome.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        outcome: Option<SessionCloseOutcome>,
    },
    /// Protocol slice item 4: one owner's readiness
    /// changed (sent on transitions only). Additive within protocol 5 and
    /// sent only to a client that declared the `readiness` feature.
    /// `generation` counts this owner's transitions on this connection.
    Readiness {
        owner: ReadinessOwner,
        state: ReadinessState,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        reason: Option<ReadinessReason>,
        generation: u32,
    },
    /// This client's speech recogniser is gone (the STT reader's terminal error). Additive within protocol
    /// 5 and sent only to the affected connection; a client that does not know the type ignores it. Under `[stt]
    /// on_fault = "end_session"` (the default) `recoverable` is `false`, the session ends on its next microphone frame,
    /// and the legacy `error {code: "stt_error"}` still goes out beside it. Under `text_only` `recoverable` is `true`,
    /// the session stays up for typed turns, the legacy error is not sent, and `stt_recovered` says when the recogniser
    /// is back.
    SttError {
        reason: SttErrorReason,
        recoverable: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        session_id: Option<String>,
    },
    /// Under `[stt] on_fault = "text_only"`, the rebuilt
    /// recogniser took its first microphone frame: the fault a recoverable
    /// `stt_error` opened is over and the mic works again. Additive within
    /// protocol 5, sent only to the affected connection; a client that does
    /// not know the type ignores it. A client clears its STT banner and mic
    /// refusal on this event, or on the next transcript.
    SttRecovered {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        session_id: Option<String>,
    },
    /// The session bound while the speech recogniser still loads (about 10 s after each gateway
    /// start): words said now are kept and recognised when the model is up. Sent once at bind, only when a load was in
    /// flight; ended by `stt_ready` (or `stt_error`). Additive within protocol 5.
    SttLoading {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        session_id: Option<String>,
    },
    /// The recogniser a session was told was loading is up. Sent once, only after `stt_loading`.
    SttReady {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        session_id: Option<String>,
    },
    /// The first spoken turn started the recogniser's download; progress in bytes (`stt_fetch_event.rs`).
    SttFetching(SttFetchingEvent),
    /// The gateway's settled state for a satellite's own
    /// controls, so the device follows ONE source of truth: `volume` is the
    /// satellite room's volume (0-60, roomctl's scale; absent when the
    /// session has no room or no room speakers), `muted` the session's mic
    /// mute (absent until a mute switch or a long press has set it). Sent
    /// only to a `kind: satellite` frontend, on bind and whenever either
    /// value settles to something new. Additive within protocol 5; a client
    /// that does not know the type ignores it.
    SatelliteState {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        volume: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        muted: Option<bool>,
    },
    Phase {
        phase: InteractionPhase,
    },
    /// /: the embodiment presence — one event per real
    /// transition, additive at protocol 3 (a client that does not know the
    /// type ignores it). `reason` is the transition's event name
    /// (`interrupted` for a barge-in); `seq` is the store generation, so a
    /// client can order and dedup against a `GetPresence` snapshot.
    Presence {
        bound: bool,
        phase: AdminPresencePhase,
        radio_mode: AdminPresenceRadioMode,
        #[ts(type = "number")]
        idle_s: u64,
        anchor: Option<AdminPresenceAnchor>,
        #[ts(type = "number")]
        last_activity_at_ms: u64,
        turn_id: Option<String>,
        source: AdminPresenceSource,
        reason: String,
        #[ts(type = "number")]
        seq: u64,
        /// The brain tool running right now (on
        /// `brain_tool_started`, while it runs); absent otherwise, so the
        /// face can name the activity without a `GetState` round trip.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        brain_tool: Option<String>,
        /// How the last tool call ended (`brain_tool_ended`),
        /// held until the next tool starts or the turn ends; absent from an
        /// older gateway and while no call has ended.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        brain_tool_outcome: Option<BrainToolOutcome>,
        /// On `brain_tool_started`, the panel the call may
        /// put up (its skeleton while it loads); absent otherwise. Additive.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        brain_tool_panel: Option<PanelShape>,
    },
    /// (vulpine §3.7): the snapshot a reconnecting client (or
    /// the panel) redraws from — the presence, the live chips, the current
    /// mood key and the features this connection agreed on. Answers
    /// `ClientControl::GetState`; `presence` is `null` while the projection
    /// is disabled.
    State {
        presence: Option<AdminPresenceState>,
        chips: Vec<FrontendChip>,
        mood_current: Option<String>,
        features: Vec<String>,
        #[ts(type = "number")]
        seq: u64,
        #[ts(type = "number")]
        at_ms: u64,
        /// The live signed-only request this attachment's
        /// signed card waits on — only for a client that declared the
        /// `approval.signed` confirmation action; absent otherwise and once
        /// it settles. Additive within protocol 5.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        signed_approval: Option<PendingSignedApproval>,
    },
    /// A chip the client should show. `text_key` is a stable
    /// key from the gateway's closed table (`go_ahead`, `roger`, `cancelled`,
    /// `session_closed`, `too_long`, `request_lost`, `too_far`,
    /// `mood:<palette key>`); the skin owns the wording. `ttl_ms` 0 means
    /// "until cleared". Sent only to a client that declared `chips`;
    /// `invocation_feedback` keeps being sent until every client reads chips.
    Chip {
        #[ts(type = "number")]
        id: u64,
        kind: ChipKind,
        text_key: String,
        tone: ChipTone,
        turn_id: Option<String>,
        #[ts(type = "number")]
        ttl_ms: u64,
        #[ts(type = "number")]
        seq: u64,
        #[ts(type = "number")]
        at_ms: u64,
        /// What tapping the chip does (`chip_tap.rs`); absent for a chip that is only shown. Sent
        /// only to a client that declared `chip_tap`. Additive within protocol 5.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        action: Option<ChipAction>,
    },
    ChipCleared {
        #[ts(type = "number")]
        id: u64,
        kind: ChipKind,
        reason: ChipClearReason,
        #[ts(type = "number")]
        seq: u64,
        #[ts(type = "number")]
        at_ms: u64,
    },
    /// A signed-only approval request (a hazard unlock) for the
    /// Glyph's signed card: its id (what a client Mac signs; never spoken or
    /// shown), its word pair (what the card shows), and where it stands.
    /// `pending` is sent once per request, beside its `signed:<pair>` chip;
    /// `approved` / `denied` / `refused` answer this client's
    /// `approval_redeem` or `approval_deny` (`reason` is a closed refusal
    /// code such as `signed_bad_signature`). Sent only to a client that
    /// declared the `approval.signed` confirmation action.
    SignedApproval {
        id: String,
        words: String,
        state: SignedApprovalState,
        #[ts(type = "number")]
        deadline_ms: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        reason: Option<String>,
    },
    /// The mood the reply carries — the palette tag the brain
    /// chose and the voice it resolved to, or `unknown` (no voice) when the
    /// brain asked for a tag the palette lacks. Never the brain's text:
    /// `mood` is a palette key or the literal `unknown`. Sent only to a
    /// client that declared `mood`.
    Mood {
        mood: String,
        voice: Option<String>,
        source: MoodSource,
        turn_id: Option<String>,
        #[ts(type = "number")]
        seq: u64,
        #[ts(type = "number")]
        at_ms: u64,
    },
    /// One radio procedure word and its outcome, additive at
    /// protocol 3, sent only to a client that declared `procedure`.
    /// `session_id` is the session the word applied to — after
    /// `over_and_out` completes it is the NEW session.
    Procedure {
        word: ProcedureWord,
        outcome: ProcedureOutcome,
        turn_id: Option<String>,
        session_id: String,
        #[ts(type = "number")]
        seq: u64,
        #[ts(type = "number")]
        at_ms: u64,
    },
    InvocationFeedback {
        kind: InvocationFeedbackKind,
        /// Protocol slice item 2: the armed request
        /// this feedback belongs to, minted by the gateway at `armed`.
        /// Optional within protocol 5; absent on feedback for no request.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        armed_request_id: Option<String>,
        /// 0 for a fresh arm, +1 for each atomic re-arm that succeeded it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        rearm_generation: Option<u32>,
        /// Set on exactly one feedback per `armed_request_id`: the request's
        /// terminal receipt.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        terminal: Option<InvocationTerminalReason>,
        /// On a `discarded` terminal: the successor request the window
        /// re-armed as, so one long dump is never counted as two losses.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        rearmed_request_id: Option<String>,
    },
    TurnStarted {
        turn_id: String,
        character: Option<String>,
        persona: Option<String>,
    },
    AssistantDelta {
        turn_id: String,
        delta: String,
    },
    UserTranscript {
        session_id: String,
        text: String,
        #[serde(rename = "final")]
        final_: bool,
        confidence: Option<f32>,
        /// A long-form re-decode revised earlier lines of this
        /// request (zero-based chunk lines): `text` supersedes them. Absent
        /// on every transcript that revises nothing; old clients ignore it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        replaces: Option<TranscriptRevision>,
        /// The `utterance_id` of the typed line
        /// this final transcribes, echoed as the client sent it. Absent on
        /// spoken turns, on a line sent without one, and from an older
        /// gateway.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        utterance_id: Option<String>,
        /// (docs/contracts/capture.v1.md): the capture the typed turn
        /// carried, as counts and its id (no image, no word). Absent on every
        /// other turn and from an older gateway.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        capture: Option<CaptureSummary>,
    },
    TurnCompleted {
        turn_id: String,
    },
    /// The turn's spoken output is complete on the gateway's side: the brain
    /// turn is done and its last TTS request has settled with nothing queued.
    /// A streaming satellite ends its clip on this; the presence
    /// retire cannot serve, it waits for the frontend's own playback ack.
    TurnAudioCompleted {
        turn_id: String,
        /// The reply ended on a question: the follow-up window is the long
        /// one and a satellite should listen again without a wake.
        asked_question: bool,
    },
    AudioReset {
        reason: Option<String>,
    },
    AudioChunk {
        turn_id: String,
        index: String,
        byte_len: u32,
        sample_rate_hz: u32,
        channels: u16,
    },
    Error {
        code: String,
        message: String,
        /// / (2026-10-04): the client command this
        /// error answers, when it answers one by id — `read_fetch_cancelled`
        /// and `read_fetch_superseded` carry the cancelled page fetch's
        /// `start_read` `request_id`. Absent on every other error (optional:
        /// an older client ignores it).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        request_id: Option<String>,
        /// On `observe_ambiguous` and
        /// `observe_unknown_session`, the observable sessions the observer
        /// could name (the Glyph's first, then the newest), so it shows a
        /// picker instead of retrying. Absent on every other error, when no
        /// session can be observed, and from an older gateway.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        candidates: Option<Vec<ObserveCandidate>>,
    },
    Trace {
        event: String,
        data: Value,
    },
    AvatarAction {
        action: Value,
        /// The id the frontend's `avatar_receipt` names (minted per
        /// sent action). Absent from an older gateway.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        action_id: Option<String>,
    },
    FrontendToolsNegotiated {
        tools: Vec<String>,
    },
    /// Where a read stands. Emitted when a read starts, each
    /// time the cursor moves, and on every reading control. Carries no page
    /// text beyond the segment being spoken.
    ReadingProgress {
        /// Set only on the progress that ANSWERS a client's reading command,
        /// echoing its `request_id`. Absent on the progress the read emits by
        /// itself at each segment boundary — without it a client waiting on
        /// its own answer settles on whichever segment happened to land first
        /// and reports the wrong position (seen live on v367).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        request_id: Option<String>,
        /// Stable across restarts for the same source: the cursor's key.
        entry_id: String,
        /// `reading`, `paused` or `finished`.
        state: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        site: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        url: Option<String>,
        /// Segments already spoken — also the index of the next one.
        #[ts(type = "number")]
        cursor: u32,
        #[ts(type = "number")]
        segments: u32,
        #[ts(type = "number")]
        words_total: u32,
        #[ts(type = "number")]
        words_remaining: u32,
        /// The one-line position the operator would hear from `where`.
        position: String,
        /// The segment now in flight, when one is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        segment: Option<String>,
        /// / (2026-10-04): `false` on the progress
        /// that answers a `reading_control stop` which found no read open
        /// (it cancelled a pending page fetch, or there was nothing to stop):
        /// no read is open, and the other fields carry no read (`entry_id`
        /// empty, `state` `stopped`, counts zero). Absent on every other
        /// progress, which describes the open read.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        active: Option<bool>,
    },
    /// The recogniser's running transcript of a held
    /// dictation, for a chip beside the key. The whole accumulated text so
    /// far, never a delta; sent only while a `dictation_hold` is up.
    DictationPartial {
        request_id: String,
        text: String,
        /// The session the hold belongs to, as `user_transcript` carries it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        session_id: Option<String>,
        /// With `[dictation] stream = true`, the stable prefix
        /// the client may type ahead of the release: `text`'s first
        /// `stable_chars` Unicode scalar values, never taken back mid-stream
        /// and never smaller than the last one sent. Absent when not
        /// streaming.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable, type = "number")]
        stable_chars: Option<u32>,
    },
    /// /: the settled words of one dictation —
    /// the hold's at release, or the spoken verb's. `source` says who
    /// types them (see `DictationSource`). `request_id` is the key the
    /// client's `dictation_inserted` and the gateway's `erase_last_insert`
    /// both carry. Additive; a frontend without a caret drops it.
    DictationText {
        request_id: String,
        text: String,
        literal: bool,
        source: DictationSource,
        /// A streamed hold's batch reconcile (see
        /// `DictationStreamReconcile`); absent when nothing was typed ahead.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        stream: Option<DictationStreamReconcile>,
        /// The dictation ended on "send it", "enter" or "niner over" (dropped from `text`):
        /// whoever types the words presses Enter after them. Absent = false.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        submit: bool,
        /// Resolved delivery mode (`literal` | `clean_paste` | `review`) for hold dictations.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        delivery: Option<DictationDeliveryMode>,
        /// `Some(true)` when focus changed during the hold (`target_changed_app`): do not auto-paste; surface for copy.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        focus_lost: Option<bool>,
        /// Key-down bundle id when `focus_lost` is true.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        expected_bundle_id: Option<String>,
        /// Frontmost bundle id at settle when `focus_lost` is true.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        actual_bundle_id: Option<String>,
    },
    /// The tidy a `dictation_tidy_request` asked for, with the
    /// guard's verdict. `text` is the tidy when `guard.passed`, else the
    /// raw words (the client then offers "plain only").
    DictationTidy {
        request_id: String,
        text: String,
        guard: DictationTidyGuard,
        /// /: the style word the tidy applied
        /// (`clean`, `email`, `chat`, `code`) after the request → config →
        /// built-in resolution. Optional; an older gateway omits it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        style: Option<String>,
    },
    /// A spoken choice on an open review ("send it", "say it
    /// plain", "scratch that"); the client applies it exactly as the key.
    DictationReview {
        request_id: String,
        choice: DictationReviewChoice,
    },
    /// "scratch that" — erase exactly the dictation
    /// `request_id` landed, by the agent's `receipt_id` from the client's
    /// proof. Sent only while a proof exists inside the scratch window;
    /// with none, the verb is refused aloud and nothing is sent. The client
    /// answers with `dictation_erased`. `allow_backspace` stays false until
    /// the owner rules on the backspace fallback.
    EraseLastInsert {
        request_id: String,
        receipt_id: String,
        allow_backspace: bool,
    },
    FollowUp(FollowUpEvent),
    /// A side is below the other's version floor; answers `hello` instead of the receipt.
    UpdateNeeded(UpdateNeeded),
    /// The room laughed shortly after a reply (`laughter_event.rs`); sent only to a client whose
    /// hello declared `laughter`. An event, never a mood: no score, class, text or audio.
    Laughter(LaughterEvent),
    /// The brain shows, hides or closes the conversation panel of the frontend whose turn asked
    /// (`panel_control.rs`); sent only to that session's frontend and only if its hello declared `panel_control`.
    PanelControl {
        panel: PanelControlPanel,
        op: PanelControlOp,
    },
    /// Pause or resume the reply audio the player already holds, sent only to a client whose
    /// hello declared `playback_pause` (`playback_pause.rs`). `paused_ms` rides the `resumed` edge.
    PlaybackPause {
        state: PlaybackPauseState,
        /// Why: `dictation_hold` today.
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable, type = "number")]
        paused_ms: Option<u64>,
    },
    /// The outcome of one `InvokeTool`. `ok` false with a
    /// `code` is a refusal or a tool error, never a transport failure.
    ToolReceipt {
        request_id: String,
        tool: String,
        ok: bool,
        #[ts(type = "number")]
        ms: u64,
        /// `not_allowed`, `unknown_tool`, `guard_blocked`, `bad_input`,
        /// `timeout`, `runner_unavailable`, `tool_error`, `busy` (a call of
        /// that gateway-answered tool is already open on the session, or the
        /// session already runs its limit of door calls).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        code: Option<String>,
        /// One sentence for the operator; never the tool's whole output.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        message: Option<String>,
        /// The tool's own result details, bounded by the gateway.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        details: Option<Value>,
    },
    FrontendToolCall {
        name: String,
        arguments: Value,
    },
    FrontendToolRejected {
        name: String,
        reason: String,
    },
    HerdrPaneFocusConfirmationRequested {
        action: String,
        capability: String,
        pane_id: String,
        session_id: String,
        nonce: String,
        #[ts(type = "number")]
        expires_at_ms: u64,
    },
    HerdrCommandConfirmationRequested {
        action: String,
        capability: String,
        ownership_id: String,
        recipe: String,
        pane_id: String,
        session_id: String,
        nonce: String,
        #[ts(type = "number")]
        expires_at_ms: u64,
    },
    HerdrAgentLifecycle {
        continuity_id: String,
        target: String,
        pane_id: String,
        status: String,
        #[ts(type = "number")]
        observer_generation: u64,
        #[ts(type = "number")]
        observed_at_ms: u64,
        fresh: bool,
        terminal: bool,
    },
    HerdrSemanticWaitSettled {
        wait_id: String,
        continuity_id: String,
        target: String,
        pane_id: String,
        #[ts(type = "number")]
        observer_generation: u64,
        outcome: String,
        agent_status: Option<String>,
    },
    /// An extension inside the brain asked the operator a
    /// question mid-turn (`select` / `confirm` / `input`); the gateway spoke
    /// it and waits `timeout_ms` for the next utterance.
    BrainUiRequest {
        method: String,
        title: String,
        options: Vec<String>,
        #[ts(type = "number")]
        timeout_ms: u64,
    },
    /// The pending question settled — `outcome` is confirmed,
    /// declined, value, cancelled, cancelled_after_misses or expired;
    /// `answered_by` is text, voice, timeout or observer (an
    /// `observed_answer` the session's owner sent from an observing client).
    /// The utterance that answered it was consumed here and is not a turn of
    /// its own.
    BrainUiAnswered {
        method: String,
        outcome: String,
        answered_by: String,
    },
    BackgroundWorkSettled {
        event_id: String,
        work_id: String,
        continuity_id: String,
        state: String,
        #[ts(type = "number")]
        generation: u64,
        #[ts(type = "number")]
        settled_at_ms: u64,
        result: Option<String>,
        failure: Option<String>,
        payload_retained: bool,
    },
    /// (answer-card.v1 addendum, 2026-10-14): one typed visual
    /// component for the frontend's render panel, sent only to a frontend
    /// that declared `kind` in `render_kinds`. `render_id` is minted by the
    /// gateway; a later render with the same id replaces the earlier one in
    /// place. `status: partial` is a body still growing (draw it, expect
    /// more); `complete` is final. `data` is the kind's closed body
    /// (`ChartSpec` for bar / sparkline / line, `TableSpec` for table) —
    /// never markup. Purely additive: the spoken reply is unchanged whether
    /// or not a panel draws it.
    Render {
        render_id: String,
        kind: RenderComponentKind,
        data: RenderData,
        status: RenderStatus,
        /// How long the panel keeps it, in ms (5 000..=600 000); absent =
        /// until replaced or dismissed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        ttl_ms: Option<u32>,
        /// (`card.v1`, docs/contracts/panel-card.v1.md): the turn this
        /// render belongs to, stamped by the gateway from the producer's
        /// open tool call (`pi_show_render`'s turn), never by the producer.
        /// Absent for the preview door and the gateway-events bar, and from
        /// an older gateway (a client then binds the render to the turn in
        /// flight). The conversation log places the panel under it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        turn_id: Option<String>,
    },
    /// `observe_session` was admitted; this
    /// connection now follows `session_id` read-only.
    ObserveStarted {
        session_id: String,
    },
    /// One event of the observed session, as its own
    /// frontend received it. Only `user_transcript`, `turn_started`,
    /// `assistant_delta`, `turn_completed`, `brain_ui_request` and
    /// `brain_ui_answered` are forwarded, and (for the
    /// conversation window's chips, panels and job rows) `presence`,
    /// `render` and `background_work_settled`; never audio, never a control
    /// receipt. The observer renders it (and never receipts an observed
    /// render); it is not a turn of its own. While the session relays to an
    /// observing window's rig, its `avatar_action`s, and its
    /// `tts_segment_started` to a declaring observer, come this way too.
    Observed {
        session_id: String,
        event: Box<ServerEvent>,
    },
    /// The observation closed: `ended` (the observed
    /// session's connection went away) or `replaced` (a later
    /// `observe_session` named another session).
    ObserveEnded {
        session_id: String,
        reason: String,
    },
    /// This observer fell behind the observed session and
    /// `skipped` of its events were dropped (the ones it lagged past and the
    /// backlog the gateway discarded to catch up). Nothing is replayed: a
    /// fresh `observed` presence follows when the session has one, and the
    /// observation carries on from now. An older gateway never sends it; a
    /// client that does not know it ignores it.
    ObserveLagged {
        session_id: String,
        #[ts(type = "number")]
        skipped: u64,
    },
    /// The answer to `list_sessions`: the
    /// live sessions as admin_markers' `LiveSession` rows (session id, role,
    /// kind, text only, observing, phase, observable; observable first, the
    /// Admin's rule), how many can be observed, and this connection's own
    /// session id.
    LiveSessions {
        sessions: Vec<Value>,
        observable: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        own_session: Option<String>,
        /// The `request_id` of the
        /// `list_sessions` this answers, echoed; absent when the ask carried
        /// none (or from an older gateway).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        request_id: Option<String>,
    },
    /// What became of an `avatar_action` this connection
    /// sent to ANOTHER session (`session_id`, `glyphctl avatar --session`):
    /// `outcome` is `routed` (that session's router sent it to its frontend;
    /// `receipt` is the frontend's `drawn` or `refused` with its `reason`,
    /// absent when no receipt came within the gateway's wait), `refused`
    /// (that session's router refused it; `reason` is the closed word),
    /// `queued` (the wait ran out before that session took it) or `gone`
    /// (the session went away before routing it). Sent once per
    /// forwarded action, to the requester only; words and ids, never the
    /// argument.
    AvatarForwarded {
        session_id: String,
        outcome: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        action_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        receipt: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        reason: Option<String>,
    },
    /// The answer to `resume_playback` once
    /// the replay is sent: `replayed` chunks of `turn_id`, `next_seq`
    /// through `through_seq` (absent when nothing was missing: the cursor
    /// was one past the last chunk issued). The reply's session ended with
    /// the drop, so nothing more of `turn_id` follows; a satellite ends its
    /// clip here.
    PlaybackResumed {
        turn_id: String,
        #[ts(type = "number")]
        next_seq: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable, type = "number")]
        through_seq: Option<u64>,
        replayed: u32,
    },
    /// `resume_playback` refused, with its
    /// closed reason: `not_declared`, `no_ring` (nothing kept for this owner,
    /// or it was already resumed), `ring_expired`, `turn_mismatch`,
    /// `cursor_outside_ring` or `reply_cut` (the reply was interrupted).
    /// Nothing is replayed; the client drops its local playback state.
    PlaybackResumeRefused {
        turn_id: String,
        reason: String,
    },
    /// The live-link announce. A line spoken to this owner's phone room is held for it (the
    /// announcement turn `id`), and this owner's link is up: the gateway says so here instead of sending a push.
    /// Textless, like the push it replaces: the id, and `sent_at` (unix ms, when the gateway sent it). The phone
    /// answers `announce_taken`; when it takes it, it names Fox the speaker and asks `resume_playback {turn_id:
    /// "announce", next_seq: 0}` on this link. No answer inside the gateway's budget, or `taken: false`, and the
    /// gateway falls back to the push. Sent only to a frontend whose hello declared `announce_link`.
    AnnounceReady {
        id: String,
        #[ts(type = "number")]
        sent_at: u64,
    },
    /// The key a browser subscribes to Web Push under; see [`WEB_PUSH_FEATURE`] in `wake_token.rs`.
    WebPushKey {
        key: String,
    },
    /// (`wake_relay.rs`): the relay's answer to one `wake_relay`.
    WakeRelayAnswer(WakeRelayAnswer),
    /// (`peer_message.rs`): one message for this device, from another paired device.
    PeerMessage(PeerMessage),
    /// Where one message this device sent is now (queued, delivered, read, heard, expired, refused).
    PeerMessageReceipt(PeerMessageReceipt),
    /// (`needs_you.rs`): the whole list of agents waiting on the operator, at session start and on
    /// every change, only to a frontend whose hello declared `needs_you`.
    NeedsYou {
        rows: Vec<NeedsYouRow>,
    },
    /// The answer to `needs_you_answer`: `outcome` is `answered`, or why not (`gone`, `write_failed`).
    NeedsYouAnswered {
        id: String,
        outcome: String,
    },
    /// (docs/contracts/frontend.v5.md "announce_cue"): the gateway has an announcement for the
    /// operator and a frontend that asked for the cue is on the session that releases it. Textless, like the push and
    /// `announce_ready`: the announcement's `id`, its governor `source` (a closed snake_case word: `herdr_lifecycle`,
    /// `camera_event`, `alarm`, ...), whether it is `critical` (it breaks quiet hours) and whether it is spoken
    /// `here` (on this client's own voice, not in a room). Sent when the line is released to be spoken and never for
    /// one held back (quiet hours, muted, disabled), so a client that draws something on it (the Glyph's orb raises a
    /// hand) never signals an announcement the operator will not get. A skin decides what to draw; this says only that
    /// there is something. Sent only to a frontend whose hello declared `announce_cue`; additive within protocol 5.
    AnnounceCue {
        id: String,
        source: String,
        critical: bool,
        here: bool,
    },
    /// (docs/contracts/avatar-action.v1.md "Live segment
    /// onsets"): the observed session's reply began its `n`-th TTS segment
    /// (counted from 0 per reply, avatar-action.v1's `segment:<n>`). Sent
    /// only inside `observed`, only while the session relays its avatar
    /// actions to an observing window's rig, and only to an observer
    /// whose hello declared `tts_segment_started`. It goes when the
    /// segment's first audio is shipped to the session's frontend;
    /// `starts_in_ms` is how much shipped audio still plays before it (the
    /// shipped-bytes playback horizon), so the rig applies a `segment:<n>`
    /// onset when the segment is heard. Ids and numbers only, never text.
    /// `text_start`..`text_end` is the segment's place in the
    /// reply's streamed text (the turn's `assistant_delta`s joined, in chars),
    /// absent when the gateway did not find it there verbatim.
    TtsSegmentStarted {
        turn_id: String,
        n: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        starts_in_ms: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        text_start: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        text_end: Option<u32>,
    },
    /// (docs/contracts/file.v1.md): one piece of a fetched file, `data` base64 of the bytes at
    /// `offset`; the file is whole at `offset + bytes == total`, and the receiver checks its SHA-256.
    FileChunk {
        sha256: String,
        #[ts(type = "number")]
        offset: u64,
        #[ts(type = "number")]
        total: u64,
        data: String,
    },
    /// `file_fetch` refused with its closed reason (`file_chunk`'s words: docs/contracts/file.v1.md).
    FileFetchRefused {
        sha256: String,
        reason: String,
    },
    /// (docs/contracts/avatar-action.v1.md "Word timings for the mouth"): the `n`-th segment's last
    /// audio shipped; `audio_ms` is the PCM shipped for it. Sent as `tts_segment_started` is, after it.
    TtsSegmentShipped {
        turn_id: String,
        n: u32,
        audio_ms: u32,
    },
    /// The gateway's closed verbs (the Admin's Direct verbs rows), once at bind, only to a client
    /// whose hello declared the `direct_verbs` feature. Additive within protocol 5; read-only.
    DirectVerbs {
        verbs: Vec<AdminDirectVerb>,
    },
    /// This session's brain context after a turn (counts only), only to a client whose hello
    /// declared the `brain_context` feature. Additive within protocol 5.
    BrainContext {
        #[ts(type = "number")]
        context_used: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number")]
        context_limit: Option<u64>,
        #[ts(type = "number")]
        input: u64,
        #[ts(type = "number")]
        output: u64,
        #[ts(type = "number")]
        cached: u64,
    },
    /// The operator asked for an orb style by voice ("change the orb to phosphor"): the
    /// orb-styles registry id the frontend's orb wears from now on. Only to a client whose hello declared the
    /// `orb_style` feature (the Glyph); additive within protocol 5.
    OrbStyle {
        style: String,
    },
    /// (`steer_queue.rs`): the brain's queue for the running turn changed: its steering messages
    /// and follow-ups, in order, each bounded (`bounded_queue`). Both empty once the queue drains or is cleared. Only
    /// to a client whose hello declared `steer_queue` (and to an observer that declared it, inside `observed`);
    /// additive within protocol 5.
    QueueUpdate {
        steering: Vec<String>,
        follow_up: Vec<String>,
    },
}

// The render frame's registry of kinds lives in its own module; re-exported here.
mod render_kind;
#[cfg(test)]
mod render_kind_wire_tests;
pub use render_kind::*;

/// Whether a render's body is still growing.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum RenderStatus {
    Partial,
    #[default]
    Complete,
}

/// A render's typed body. Untagged on the wire: the kind names which shape
/// it must be, and `validate_render` refuses a mismatch.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(untagged)]
#[ts(export)]
pub enum RenderData {
    Chart(ChartSpec),
    Table(TableSpec),
    /// The body of `heatmap.v1`.
    Heatmap(HeatmapSpec),
    /// The body of `card.v1`. The only body with `blocks`, so an
    /// untagged parse never takes a card for another body (the goldens prove
    /// each body lands in the variant its kind names).
    Card(CardSpec),
    /// The body of `visual.v1`. The only body with a
    /// `script`.
    Visual(VisualSpec),
    /// The body of `file.v1`. The only body with a `sha256`.
    File(FileSpec),
    /// The body of `page.v1`, the only body with a top-level `url`.
    Page(PageSpec),
    /// A bounded list of operator-activated links; the only body with `items` at the top level.
    Links(LinksSpec),
}

// the `card.v1` contract lives in its own module (the types, the path-naming validator, the projections).
mod panel_card;
pub use panel_card::*;
mod render_card; // every render frame as the card a kit frontend draws.
pub use render_card::render_card;

// `visual.v1`'s body and its card projection (docs/contracts/visual.v1.md).
mod visual;
pub use visual::*;

// `file.v1`'s body, its bounds and its card projection (docs/contracts/file.v1.md).
mod file_show;
pub use file_show::*;

// `page.v1`'s body, its bounds and its card projection (docs/contracts/page.v1.md).
mod page;
pub use page::*;
mod links;
pub use links::{
    link_url_ok, links_card, validate_links, LinkItem, LinksSpec, LINKS_ITEMS_MAX, LINKS_KIND,
    LINKS_URL_MAX,
};

// a capture's manifest, attachment and checks (docs/contracts/capture.v1.md).
mod capture;
pub use capture::*;
// room presence from a frontend's scanner.
mod room_observation;
pub use room_observation::*;
// the push tokens `wake_token` registers, the Needs-you alert's kind too.
mod wake_token;
pub use wake_token::*;
mod wake_relay; // a phone's registration with the wake relay, carried by its gateway.
pub use wake_relay::*;
mod chip_tap; // a chip the operator can tap.
pub use chip_tap::*;
mod steer_queue; // the brain's queue for the running turn, for a frontend that shows it.
pub use steer_queue::*;
// a hold pauses a sounding reply line and resumes it at the release.
mod playback_pause;
pub use playback_pause::*;
mod follow_up_event; // the follow-up window's `follow_up` server event.
mod stt_fetch_event;
#[cfg(test)]
mod stt_load_event_tests; // `stt_loading` / `stt_ready`.
pub use follow_up_event::*;
pub use stt_fetch_event::*;
mod laughter_event; // the `laughter` server event.
pub use laughter_event::*;
mod panel_control; // the `panel_control` server event.
pub use panel_control::*;
mod admin_decimal;
pub use admin_decimal::*;
// a session's fault in plain words, on its presentation row.
mod admin_plain_fault;
pub use admin_plain_fault::*;
// the usage ledger's Admin projection.
mod admin_usage;
pub use admin_usage::*;
// /: the room speakers' Admin projection (routed speaks, ambience plays).
mod admin_room_speakers;
pub use admin_room_speakers::*;
mod admin_camera_announce;
pub use admin_camera_announce::*;
mod admin_camera_ptz;
pub use admin_camera_ptz::*;
mod admin_camera_frames;
pub use admin_camera_frames::*;
// the per-loadout tool states the Admin reads and sets.
mod tool_toggles;
pub use tool_toggles::*;
// the watches' Admin projection.
mod admin_watches;
pub use admin_watches::*;
// the Sounds card (the owner's sound rules, proposals, live classes per room).
mod admin_sounds;
pub use admin_sounds::*;
mod admin_sound_inbox;
pub use admin_sound_inbox::*;
mod admin_turn_outcomes;
pub use admin_turn_outcomes::*;
// the Decision lab's probe.
mod admin_decision_probe;
pub use admin_decision_probe::*;
// gateway ops, plan then apply, and the relay's service frame words.
mod admin_ops;
pub use admin_ops::*;
// Packs: the Admin's extension-pack messages.
mod admin_packs;
pub use admin_packs::*;
// the puck's Wake inbox.
mod admin_wake_inbox;
pub use admin_wake_inbox::*;
// the Label queue (the router's ground truth from the owner's keys).
mod admin_label_queue;
pub use admin_label_queue::*;
// the Direct verbs card (and Vigil's `direct_verbs` event).
mod admin_direct_verbs;
pub use admin_direct_verbs::*;
// the MCP catalog card (and `brain_vulpine_report {topic: tools}`).
mod admin_mcp_catalog;
pub use admin_mcp_catalog::*;
// the Hardpoints card.
mod admin_hardpoints;
pub use admin_hardpoints::*;
mod readiness;
pub use readiness::*;
// the Frontier agents card.
mod admin_frontier_agents;
pub use admin_frontier_agents::*;
mod admin_attention;
pub use admin_attention::*;
mod admin_disk;
pub use admin_disk::*;
mod needs_you;
pub use needs_you::*;
mod peer_message; // client-to-client messages.
pub use peer_message::*;
mod admin_peer_messages; // the operator's message book.
pub use admin_peer_messages::*;
mod render_bodies;
use render_bodies::*;
// the Hook consumers card.
mod admin_hooks;
pub use admin_hooks::*;
// the Paired devices card (reach over iroh).
mod admin_reach;
pub use admin_reach::*;
// the setup census (and `brain_vulpine_report {topic: setup | features}`).
mod admin_setup_census;
pub use admin_setup_census::*;
// the Turn budget row (AdminPerformanceSnapshot.turn_budget).
mod admin_turn_budget;
pub use admin_turn_budget::*;
mod admin_operator_affect;
pub use admin_operator_affect::*;
// utterance.v1 and the Admin's Utterances row.
mod utterance;
pub use utterance::*;
// the per-turn stage record and the hourly turn counts.
mod admin_turn_tracks;
pub use admin_turn_tracks::*;
pub mod doctor_report; // `doctor --json` as a typed report (admin_core decodes it).
pub mod setup_steps; // the app setup's steps and the doctor rows each claims, one list.

// the WebSocket link's Admin row and its named close codes.
mod link_health;
pub use link_health::*;
// Reach: the reach route a hello names and the Admin's Live sessions row shows.
mod client_reach;
pub use client_reach::*;
mod speech_slots;
pub use speech_slots::*;
mod version_floor; // the hello's two-sided version floors and `update_needed`.
pub use version_floor::*;
mod device_audio; // a frontend's word on its audio device.
pub use device_audio::*;
#[cfg(test)]
mod hello_tests;
// the session's brain model on its Admin row.
mod session_model;
pub use session_model::*;
// a brain session's context and its last turn (the Brain section, Vigil's `brain_context`).
mod brain_context;
pub use brain_context::*;
// the gateway host's vulpine launchd jobs (the Fleet panel, `brain_vulpine_report {topic: host}`).
mod admin_fleet_jobs;
pub use admin_fleet_jobs::*;
mod admin_fleet_links;
pub use admin_fleet_links::*;
mod admin_fleet_herdr;
pub use admin_fleet_herdr::*;
// vulpine's report on itself (the brain's `brain_vulpine_report`).
mod vulpine_report;
pub use vulpine_report::*;
mod admin_pipelines; // the Admin's Pipelines snapshot.
pub use admin_pipelines::*;
mod decision; // decision.v1.
pub use decision::*;
mod proactive_card; // proactive-card.v1.
pub use proactive_card::*;
#[cfg(feature = "json-schema")]
pub mod json_schema; // docs/contracts/schema/, one JSON Schema per wire.
#[cfg(feature = "roots")]
pub mod roots; // the XDG roots, moved from admin_markers (which re-exports them).

/// The body of `bar.v1`, `sparkline.v1` and `line.v1`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ChartSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub title: Option<String>,
    pub series: Vec<ChartSeries>,
    /// The values' unit, as a short word (`events`, `ms`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub unit: Option<String>,
}

/// One labeled series: exactly one of `points` (x, y pairs) or `values`
/// (y only; x is the index). A bar series takes `values`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ChartSeries {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub points: Option<Vec<ChartPoint>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub values: Option<Vec<f64>>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ChartPoint {
    pub x: f64,
    pub y: f64,
}

/// The body of `table.v1`: plain-text cells, every row as wide as
/// `columns`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct TableSpec {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// The body of `heatmap.v1`: `cells[row][column]`,
/// one row per `y_labels` entry, every row as wide as `x_labels`. No color
/// and no scale: the frontend's theme maps the values.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct HeatmapSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub title: Option<String>,
    pub x_labels: Vec<String>,
    pub y_labels: Vec<String>,
    pub cells: Vec<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub unit: Option<String>,
}

/// The render frame's bounds (answer-card.v1 addendum 2026-10-14).
pub mod render_limits {
    /// A render id's length.
    pub const RENDER_ID_MAX: usize = 64;
    pub const TITLE_MAX: usize = 80;
    pub const LABEL_MAX: usize = 40;
    pub const UNIT_MAX: usize = 16;
    pub const CELL_MAX: usize = 80;
    /// Bars (series) in a `bar.v1`, and values per bar series.
    pub const BAR_SERIES_MAX: usize = 24;
    pub const BAR_VALUES_MAX: usize = 24;
    /// Series in a `line.v1` or `sparkline.v1`.
    pub const LINE_SERIES_MAX: usize = 6;
    /// Points per line or sparkline series, after the gateway's LTTB.
    pub const LINE_POINTS_MAX: usize = 600;
    pub const SPARKLINE_POINTS_MAX: usize = 120;
    pub const TABLE_COLUMNS_MAX: usize = 12;
    pub const TABLE_ROWS_MAX: usize = 50;
    pub const TTL_MS_MIN: u32 = 5_000;
    pub const TTL_MS_MAX: u32 = 600_000;
    /// Columns and rows of a `heatmap.v1`, and its cells in all.
    pub const HEATMAP_COLUMNS_MAX: usize = 48;
    pub const HEATMAP_ROWS_MAX: usize = 24;
    pub const HEATMAP_CELLS_MAX: usize = 600;
    /// (`card.v1`): the card's slots.
    pub const CARD_BLOCKS_MAX: usize = 4;
    pub const SUMMARY_MAX: usize = 160;
    pub const SUBTITLE_MAX: usize = 80;
    pub const NOTE_MAX: usize = 120;
    pub const FLAG_MAX: usize = 24;
    pub const CAPTION_MAX: usize = 60;
    /// A value sent as text (`"6d 4h"`), and a change's unit.
    pub const VALUE_TEXT_MAX: usize = 24;
    pub const DELTA_UNIT_MAX: usize = 8;
    /// The blocks' counts and texts.
    pub const TEXT_BLOCK_MAX: usize = 280;
    pub const TILES_MAX: usize = 6;
    pub const TILE_CAPTION_MAX: usize = 40;
    pub const LIST_ROWS_MAX: usize = 12;
    pub const ROW_LABEL_MAX: usize = 60;
    pub const DETAIL_MAX: usize = 80;
    pub const SHORT_DETAIL_MAX: usize = 40;
    pub const CHART_SERIES_MAX: usize = 6;
    /// Values per chart-block series after the gateway's LTTB; a line,
    /// area or step series of up to `CHART_VALUES_IN_MAX` with no `x` is
    /// downsampled to it.
    pub const CHART_VALUES_MAX: usize = 120;
    pub const CHART_VALUES_IN_MAX: usize = 600;
    pub const X_LABEL_MAX: usize = 16;
    pub const TIMELINE_ITEMS_MAX: usize = 12;
    pub const AT_MAX: usize = 24;
    pub const PROGRESS_STEPS_MAX: usize = 12;
    pub const STATUS_ITEMS_MAX: usize = 24;
    pub const STATUS_LABEL_MAX: usize = 32;
    pub const COMPARE_ROWS_MAX: usize = 12;
    pub const COMPARE_LABEL_MAX: usize = 24;
    pub const BREAKDOWN_PARTS_MAX: usize = 8;
    pub const FORECAST_DAYS_MAX: usize = 10;
    pub const DAY_LABEL_MAX: usize = 12;
    pub const FORECAST_UNIT_MAX: usize = 4;
    /// A `table.v1` block inside a card.
    pub const CARD_TABLE_COLUMNS_MAX: usize = 6;
    pub const CARD_TABLE_ROWS_MAX: usize = 12;
    /// Numbers and cells across a card's blocks (`card_number_count`).
    pub const CARD_NUMBERS_MAX: usize = 720;
    /// The projections: a block's one line, and the table's rows.
    pub const BLOCK_TEXT_MAX: usize = 160;
    pub const CARD_TABLE_PROJECTION_ROWS: usize = 50;
    /// (`template.v1`): a template's folder name, the
    /// block's one line, each compiled SVG's bytes and its side in points.
    pub const TEMPLATE_NAME_MAX: usize = 40;
    pub const TEMPLATE_TEXT_MAX: usize = 160;
    pub const TEMPLATE_SVG_MAX: usize = 384 * 1024;
    pub const TEMPLATE_SIDE_MAX: u32 = 2_000;
}

mod render_refusal; // why a render body was refused, moved out of lib.rs.
pub use render_refusal::*;

fn render_text_ok(text: &str, max: usize, required: bool) -> bool {
    let len = text.chars().count();
    (!required || !text.trim().is_empty())
        && len <= max
        && !text
            .chars()
            .any(|c| c == '<' || c.is_control() || panel_card::is_bidi_control(c))
}

/// Checks a render's envelope and body against its kind's closed shape and
/// bounds. The gateway runs it before every relay (after downsampling), so
/// a frontend never sees a body outside the contract.
pub fn validate_render(
    render_id: &str,
    kind: RenderComponentKind,
    data: &RenderData,
    ttl_ms: Option<u32>,
) -> Result<(), RenderRefusal> {
    use render_limits as lim;
    if render_id.is_empty()
        || render_id.len() > lim::RENDER_ID_MAX
        || !render_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
    {
        return Err(RenderRefusal::BadEnvelope);
    }
    if ttl_ms.is_some_and(|ttl| !(lim::TTL_MS_MIN..=lim::TTL_MS_MAX).contains(&ttl)) {
        return Err(RenderRefusal::BadEnvelope);
    }
    match (kind, data) {
        (RenderComponentKind::Table, RenderData::Table(table)) => validate_table(table),
        (RenderComponentKind::Heatmap, RenderData::Heatmap(heatmap)) => validate_heatmap(heatmap),
        // `validate_card_at` names where; the envelope check drops it.
        (RenderComponentKind::Card, RenderData::Card(card)) => {
            validate_card_at(card).map_err(|(refusal, _)| refusal)
        }
        (RenderComponentKind::Visual, RenderData::Visual(visual)) => validate_visual(visual),
        (RenderComponentKind::File, RenderData::File(file)) => validate_file(file),
        (RenderComponentKind::Page, RenderData::Page(page)) => validate_page(page),
        (RenderComponentKind::Links, RenderData::Links(links)) => validate_links(links),
        (kind, RenderData::Chart(chart)) if kind.is_chart() => validate_chart(kind, chart),
        _ => Err(RenderRefusal::ShapeMismatch),
    }
}

#[cfg(test)]
mod tests;

/// The render frame's goldens — the closed kind registry, the
/// per-kind bodies and their refusals, and the appended optional fields
/// (absent on an older frame, never serialized when unset).
#[cfg(test)]
mod render_tests;

/// The rig report frame and the Admin row's `avatar_rig`
/// — closed words, optional appended fields, absent on an older row.
#[cfg(test)]
mod rig_report_tests;

/// The Glyph's footprint report and the
/// appended Admin fields (rows 595, 535`stage.kinds`): optional,
/// absent on an older wire, never serialized when unset.
/// the gpu orb's probe result rides the footprint
/// report and the Admin's kept report, appended and optional.
#[cfg(test)]
mod gpu_probe_tests;

#[cfg(test)]
mod admin_round_tests;

/// The avatar round 3's wire — the cross-session target on
/// `avatar_action` (584), the per-action receipt and its id, the
/// re-declared vocabulary (629), the reactor's opt-out (586), the motion
/// plan on the Admin row (588) and the `img_under_pass` decode word (630).
/// Every field is appended and optional.
#[cfg(test)]
mod avatar_round3_tests;

/// The rig report's memory and face fields, the
/// face words, and the render row's last producer — appended, optional,
/// absent on an older wire, never serialized when unset.
#[cfg(test)]
mod rig_and_render_tests;

#[cfg(test)]
mod rig_mood_tests;

#[cfg(test)]
mod glyph_shell_round5_tests;

#[cfg(test)]
mod list_sessions_request_id_tests;

#[cfg(test)]
mod render_calls_closed_tests;

/// The `sidecar_report` frame and the Admin row's
/// `sidecar`, appended within protocol 5.
#[cfg(test)]
mod sidecar_report_tests;

/// The `media_route_report` frame and the Admin row's
/// `media_routes`, appended within protocol 5.
#[cfg(test)]
#[path = "media_route_report_tests.rs"]
mod media_route_report_tests;

/// The `screen_context_report` frame and the Admin row's
/// `screen_context`, appended within protocol 5.
#[cfg(test)]
#[path = "screen_context_report_tests.rs"]
mod screen_context_report_tests;

/// The `motion_plan_switch` frame and the Admin row's
/// `motion_plan_state`, appended within protocol 5.
#[cfg(test)]
#[path = "motion_plan_switch_tests.rs"]
mod motion_plan_switch_tests;

/// The `presence_observation` frame and the Admin's BLE flip.
#[cfg(test)]
#[path = "room_observation_tests.rs"]
mod room_observation_tests;

/// The `chip_tap` frame and a chip's `action`.
#[cfg(test)]
#[path = "chip_tap_tests.rs"]
mod chip_tap_tests;

/// `AdminToolStats` p95_ms and calls_per_minute wire round-trip.
#[cfg(test)]
#[path = "tool_receipts_metrics_tests.rs"]
mod tool_receipts_metrics_tests;
