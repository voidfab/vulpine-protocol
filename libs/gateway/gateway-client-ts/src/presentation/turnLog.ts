/**
 * The conversation log as data — every turn with the operator's
 * words, the reply, the actions taken, the jobs it started and the panels it showed. Framework-free and pure (no
 * timers, no I/O, no React), so Vigil's drawer, a native window and the TUI reduce the same Client Core events the
 * same way.
 *
 * What the wire says, and so what this reducer can know (the batch's repo scout, sections 1 to 4):
 * - `user_transcript` carries no turn id. A final line opens a turn; the next `presence` that names a turn id (or the
 *   `turn_started`, for a client without presence) binds that open turn to it. Speculation never reaches a client.
 * - `turn_started` arrives at the brain's FIRST text delta, after the turn's tool calls; those come earlier as
 *   `presence {reason: brain_tool_started | brain_tool_ended, brain_tool, brain_tool_outcome, turn_id}`.
 *   An end closes the entire open batch, not one call. Overlapping calls end as `settled` (individual outcome
 *   unknown); only a singleton with an explicit outcome gets an individual success/error chip.
 * - A gateway readout (a verb's line, a background relay, a herdr notice) looks like a brain turn on the wire; only
 *   `presence.source` tells it apart, and it is drawn with a "gateway" badge.
 * - Background work is sent only when it settles (`background_work_settled`). A job started by the gateway's
 *   admission tool (`brain_background_work_start`) is therefore INFERRED from that tool's start and labeled so until
 *   its settlement arrives (the oldest inferred job still running IN THAT STREAM takes it).
 * - Herdr panes (`herdr_agent_lifecycle`, `herdr_semantic_wait_settled`), reads (`reading_progress`) and a ringing
 *   alarm (an `alarm` chip) are sent as they change: those job rows are not inferred.
 * - A panel joins the turn its frame names (the Client Core's `RenderFrame.turnId`), else the
 *   turn in flight. A later frame with the same render id (in the same session) replaces it in place.
 * - Tools are shown by a closed map of plain words, never by their wire names.
 * The log keeps the newest TURN_LOG_MAX turns; a job owned by a dropped turn goes with it once it has settled.
 * Presence ordering and bounded settlement replay memory are independent of those visible rows.
 */
import type { VoiceClientEvent } from '../index'
import { isPlainObject, ownProp, stripUnsafeEscapesAndInvisibles } from '#textBoundary'
import type { RenderFrame } from './renderFrame'
import toolWords from './toolWords.json'

/** The newest turns the log keeps (older turns are dropped and counted). */
export const TURN_LOG_MAX = 200
/** Remember the newest 512 distinct settlement event ids per active stream generation, even after display eviction.
 * This is a bounded retry window, not unbounded correlation: an unseen settlement still uses scoped FIFO inference. */
export const TURN_LOG_REPLAY_MAX = 512
/** The most characters a job's detail line keeps (a settled result or failure is cut, never wrapped in full). */
export const JOB_DETAIL_MAX = 160
const TURN_LOG_MAX_PARKED_PANELS = 64
const TURN_LOG_MAX_JOBS = 256
const TURN_LOG_MAX_ACTIONS_PER_TURN = 128
const TURN_LOG_MAX_PANELS_PER_TURN = 64
const TURN_LOG_MAX_LINES_PER_TURN = 64
const TURN_LOG_MAX_REPLY_CHARS = 128 * 1024

/** What this client did itself, which no gateway frame echoes in time: a typed line (its echo is replaced when the
 * transcript with the same `utteranceId` arrives), a tool-door call (settled by its `tool_receipt`), and the
 * operator's own barge-in. */
export type TurnLogLocalEvent =
  | { type: 'typed_line'; text: string; utteranceId?: string | null }
  | { type: 'door_call'; requestId: string; tool: string }
  | { type: 'interrupt_sent' }

export type TurnLogInput = VoiceClientEvent | TurnLogLocalEvent

/** The readout sources `presence.source` names (anything else is the operator's own turn). */
export type LogReadout = 'gateway_report' | 'direct_readout' | 'background_relay' | 'herdr_notice'
const READOUTS: ReadonlySet<string> = new Set(['gateway_report', 'direct_readout', 'background_relay', 'herdr_notice'])
function isLogReadout(value: string | null | undefined): value is LogReadout {
  return typeof value === 'string' && READOUTS.has(value)
}

/** `settled`: the tool ended, but the wire did not establish its individual outcome. */
export type LogActionState = 'running' | 'ok' | 'error' | 'settled'
/** One action chip: a brain tool call (from presence) or this client's tool-door call (from its receipt). */
export type LogAction = {
  key: string
  /** Plain words (toolLabel), never the tool's wire name. */
  label: string
  state: LogActionState
  via: 'brain' | 'door'
  /** The door call's duration (its receipt's `ms`); null for a brain call (the wire sends none). */
  ms: number | null
  /** The door receipt's message or refusal code. */
  note: string | null
}

export type LogPanel = {
  /** Internal stream identity for parked panels; absent on legacy presentation-only builders. */
  scope?: string
  renderId: string
  kind: string
  frame: RenderFrame
  atMs: number
  /** Frames received for this id (a partial grows in place). */
  updates: number
  /** When its ttl runs out (atMs of the newest frame + ttl), or null: until replaced. */
  expiresAtMs: number | null
  /** How it found its turn: the frame named it, or it arrived while the turn was in flight. */
  boundBy: 'turn_id' | 'in_flight' | 'adopted'
}

export type LogAsk = {
  method: string
  title: string
  options: string[]
  /** The operator's line that answered it (a typed or spoken line while it was open). */
  answer: string | null
  outcome: string | null
  answeredBy: string | null
}

export type LogUser = {
  lines: string[]
  typed: boolean
  /** A typed line shown before the gateway echoed it. */
  pending: boolean
  /** A later final rewrote a line (`replaces`). */
  revised: boolean
  utteranceId: string | null
  /** The gateway committed the utterance (`invocation_feedback: committed`, or a turn id bound it). */
  committed: boolean
}

export type LogDivider = {
  /** Why a new session starts here: a rotation, a bind after a close, or a bind after another session. */
  after: 'rotation' | 'close' | 'switch'
  /** The rotation finished and a new session bound. */
  bound: boolean
}

export type LogTurnKind = 'turn' | 'door' | 'session'

export type LogTurn = {
  /** Owner-session or observation generation; ids from another stream never identify this row. */
  scope?: string
  key: string
  kind: LogTurnKind
  turnId: string | null
  atMs: number
  /** The session generation the turn belongs to (1 for the first session; a divider starts the next). */
  generation: number
  /** A line of the session this page observes (read only), never this client's own. */
  observed: boolean
  user: LogUser | null
  reply: string
  replyDone: boolean
  /** Turn_started's persona or character, for the skin's own display name. */
  speaker: string | null
  readout: LogReadout | null
  actions: LogAction[]
  panels: LogPanel[]
  ask: LogAsk | null
  interrupted: boolean
  error: { code: string | null; message: string } | null
  divider: LogDivider | null
}

export type LogJobKind = 'background' | 'herdr' | 'read' | 'alarm'
export type LogJobState = 'running' | 'paused' | 'blocked' | 'idle' | 'ringing' | 'done' | 'failed' | 'cancelled' | 'stopped'
/** The states a job is still live in (the "running jobs" strip). */
export const LIVE_JOB_STATES: readonly LogJobState[] = ['running', 'paused', 'blocked', 'idle', 'ringing']

export type LogJob = {
  /** The stream that owns this job, including while it awaits a turn to adopt it. */
  scope?: string
  /** The row's own key (unique in the log). */
  key: string
  /** The wire's identity for it (`herdr:<target>:<pane>`, `read:<entry>`, `alarm:<chip id>`, `bg:<work id>`); never
   * shown. An id that comes back live after its job settled starts a new row. */
  id: string
  kind: LogJobKind
  label: string
  state: LogJobState
  /** The shown state is inferred (a background job between its start and its settlement). */
  inferred: boolean
  /** The turn that started it; null while no turn is open (the next turn adopts it). */
  turnKey: string | null
  startedAtMs: number
  settledAtMs: number | null
  detail: string | null
}

type LogReplay = {
  scope: string
  presenceSeq: number | null
  settlements: string[]
}

export type TurnLog = {
  turns: LogTurn[]
  jobs: LogJob[]
  /** Panels that arrived while no turn was open; the next turn adopts them. */
  parkedPanels: LogPanel[]
  sessionId: string | null
  generation: number
  /** The session closed (`session_lifecycle closed`) and no new one has bound since. */
  ended: { atMs: number; cause: string | null } | null
  /** The turn id presence names while a turn is live; null once retired. */
  inFlightTurnId: string | null
  /** The turn whose operator line has no turn id yet. */
  openUserKey: string | null
  /** The same for the observed session (presence can bind it before the first text). */
  observedOpenUserKey: string | null
  /** A separate read-only stream and its cursor. Following again starts a fresh generation, even for the same id. */
  observation: { sessionId: string | null; generation: number; inFlightTurnId: string | null }
  /** Exactly two bounded cursors, not a map of historical sessions. Only the affected stream resets. */
  replay: { owner: LogReplay; observed: LogReplay }
  /** The live partial line (not a turn yet). */
  partial: string | null
  /** Turns dropped by the TURN_LOG_MAX cap. */
  dropped: number
  nextKey: number
}

export const initialTurnLog: TurnLog = {
  turns: [], jobs: [], parkedPanels: [], sessionId: null, generation: 1, ended: null, inFlightTurnId: null,
  openUserKey: null, observedOpenUserKey: null, observation: { sessionId: null, generation: 0, inFlightTurnId: null }, partial: null, dropped: 0, nextKey: 1,
  replay: { owner: emptyReplay('owner:1'), observed: emptyReplay('observed:0') },
}

// ---------------------------------------------------------------------------------------------------------------
// The closed words for tools. A tool the map does not name is "a tool" (its family's word where one fits); a label
// never carries a wire name.

// The map is DATA (toolWords.json): the freya conversation window (a frontend) embeds the same
// file, so every frontend shows one vocabulary.
const TOOL_WORDS: Readonly<Record<string, string>> = toolWords.tools

/** Family words for names the map does not list, longest prefix first. */
const FAMILY_WORDS: ReadonlyArray<readonly [string, string]> = toolWords.families.map(([prefix, word]) => [prefix, word] as const)

/** The plain words a chip shows for a tool name. Closed: an unknown name is its family's word or "a tool". */
export function toolLabel(name: string | null | undefined): string {
  if (typeof name !== 'string' || !name) return toolWords.fallback
  if (Object.hasOwn(TOOL_WORDS, name)) return TOOL_WORDS[name]
  for (const [prefix, word] of FAMILY_WORDS) if (name.startsWith(prefix)) return word
  return toolWords.fallback
}

/** The gateway's admission tool for background work: its start opens an inferred job. */
export const BACKGROUND_START_TOOL = 'brain_background_work_start'

// ---------------------------------------------------------------------------------------------------------------
// Helpers. Every update returns new arrays and new turn objects only where something changed.

type Draft = TurnLog

const scopeFor = (state: Draft, observed = false) => observed ? `observed:${state.observation.generation}` : `owner:${state.generation}`

function emptyReplay(scope: string): LogReplay {
  return { scope, presenceSeq: null, settlements: [] }
}

function replayFor(state: Draft, observed: boolean): LogReplay {
  const replay = state.replay[observed ? 'observed' : 'owner']
  return replay.scope === scopeFor(state, observed) ? replay : emptyReplay(scopeFor(state, observed))
}

function setReplay(state: Draft, replay: LogReplay, observed = false) {
  state.replay = { ...state.replay, [observed ? 'observed' : 'owner']: replay }
}

function resetReplay(state: Draft, observed = false) {
  setReplay(state, emptyReplay(scopeFor(state, observed)), observed)
}

/** Seq orders transitions AND cached snapshots. A lag notification does not start a new stream generation. */
function acceptPresence(state: Draft, seq: number | undefined, observed: boolean): boolean {
  // Old owner-side presentation consumers may lack seq: preserve their delivered transitions, without claiming
  // replay protection. Mirrored wire presence requires seq (also enforced by Core's observedPresence validator).
  if (seq === undefined) return !observed
  if (!Number.isSafeInteger(seq) || seq < 0) return false
  const replay = replayFor(state, observed)
  if (replay.presenceSeq !== null && seq <= replay.presenceSeq) return false
  setReplay(state, { ...replay, presenceSeq: seq }, observed)
  return true
}

function rememberSettlement(state: Draft, eventId: string, observed: boolean): boolean {
  const replay = replayFor(state, observed)
  if (replay.settlements.includes(eventId)) return false
  setReplay(state, { ...replay, settlements: [...replay.settlements, eventId].slice(-TURN_LOG_REPLAY_MAX) }, observed)
  return true
}

/** Optional metadata keeps static/legacy LogTurn builders compatible; live reducer rows always carry a scope. */
function inScope(state: Draft, row: { scope?: string; observed?: boolean; generation?: number }, observed = false): boolean {
  const scope = row.scope ?? (row.observed ? 'observed:0' : `owner:${row.generation ?? state.generation}`)
  return scope === scopeFor(state, observed)
}

function setInFlight(state: Draft, turnId: string | null, observed: boolean) {
  if (observed) {
    if (state.observation.inFlightTurnId !== turnId) state.observation = { ...state.observation, inFlightTurnId: turnId }
  } else state.inFlightTurnId = turnId
}

function mint(state: Draft, prefix: string): string {
  const key = `${prefix}-${state.nextKey}`
  state.nextKey += 1
  return key
}

function blankTurn(state: Draft, atMs: number, kind: LogTurnKind, turnId: string | null, observed = false): LogTurn {
  return {
    key: mint(state, kind === 'turn' ? 't' : kind), kind, turnId, atMs, generation: state.generation, observed, scope: scopeFor(state, observed),
    user: null, reply: '', replyDone: false, speaker: null, readout: null, actions: [], panels: [], ask: null,
    interrupted: false, error: null, divider: null,
  }
}

function indexOfKey(state: Draft, key: string | null): number {
  if (!key) return -1
  for (let i = state.turns.length - 1; i >= 0; i -= 1) if (state.turns[i].key === key) return i
  return -1
}

function byKey(state: Draft, key: string | null): LogTurn | null {
  const index = indexOfKey(state, key)
  return index < 0 ? null : state.turns[index]
}

function byTurnId(state: Draft, turnId: string, observed = false): LogTurn | null {
  for (let i = state.turns.length - 1; i >= 0; i -= 1) if (state.turns[i].turnId === turnId && inScope(state, state.turns[i], observed)) return state.turns[i]
  return null
}

function update(state: Draft, key: string, change: (turn: LogTurn) => LogTurn): LogTurn | null {
  const index = indexOfKey(state, key)
  if (index < 0) return null
  const next = change(state.turns[index])
  if (next === state.turns[index]) return next
  const turns = state.turns.slice()
  turns[index] = next
  state.turns = turns
  return next
}

function adoptParkedPanels(state: Draft, turn: LogTurn): LogTurn {
  if (turn.kind !== 'turn') return turn
  const parked = state.parkedPanels.filter((panel) => inScope(state, panel, turn.observed))
  if (parked.length === 0) return turn
  state.parkedPanels = state.parkedPanels.filter((panel) => !inScope(state, panel, turn.observed))
  return { ...turn, panels: [...turn.panels, ...parked.map((panel) => ({ ...panel, boundBy: 'adopted' as const }))] }
}

function adoptOrphanJobs(state: Draft, turn: LogTurn): void {
  if (turn.kind !== 'turn') return
  const hasOrphan = state.jobs.some((job) => job.turnKey === null && inScope(state, job, turn.observed))
  if (!hasOrphan) return
  state.jobs = state.jobs.map((job) => (job.turnKey === null && inScope(state, job, turn.observed) ? { ...job, turnKey: turn.key } : job))
}

function pruneEvictedTurns(state: Draft, turns: LogTurn[]): LogTurn[] {
  if (turns.length <= TURN_LOG_MAX) return turns
  const cutCount = turns.length - TURN_LOG_MAX
  const gone = new Set(turns.slice(0, cutCount).map((dropped) => dropped.key))
  state.dropped += cutCount
  // a settled job goes with its turn; a live one stays (the running-jobs strip still shows it) under its old key
  state.jobs = state.jobs.filter((job) => !job.turnKey || !gone.has(job.turnKey) || !settled(job.state))
  if (state.openUserKey && gone.has(state.openUserKey)) state.openUserKey = null
  if (state.observedOpenUserKey && gone.has(state.observedOpenUserKey)) state.observedOpenUserKey = null
  return turns.slice(cutCount)
}

/** Append a turn, adopt what arrived while no turn was open, and keep the newest TURN_LOG_MAX. */
function push(state: Draft, turn: LogTurn): LogTurn {
  const adopted = adoptParkedPanels(state, turn)
  adoptOrphanJobs(state, adopted)
  state.turns = pruneEvictedTurns(state, [...state.turns, adopted])
  return adopted
}

/** The turn a turn id names: an existing one, else the open operator turn (bound now), else a new turn. */
function turnFor(state: Draft, turnId: string, atMs: number, observed = false): LogTurn {
  const existing = byTurnId(state, turnId, observed)
  if (existing) return existing
  const openKey = observed ? state.observedOpenUserKey : state.openUserKey
  const open = byKey(state, openKey)
  if (open && open.turnId === null && inScope(state, open, observed)) {
    if (observed) state.observedOpenUserKey = null
    else state.openUserKey = null
    return update(state, open.key, (turn) => ({ ...turn, turnId, user: turn.user ? { ...turn.user, committed: true } : null })) ?? open
  }
  return push(state, blankTurn(state, atMs, 'turn', turnId, observed))
}

/** The turn something without a turn id belongs to: the turn in flight, else the open operator turn, else none. */
function currentTurn(state: Draft, observed = false): LogTurn | null {
  const inFlight = observed ? state.observation.inFlightTurnId : state.inFlightTurnId
  if (inFlight) {
    const live = byTurnId(state, inFlight, observed)
    if (live) return live
  }
  return byKey(state, observed ? state.observedOpenUserKey : state.openUserKey)
}

function cut(text: string, max = JOB_DETAIL_MAX): string {
  const flat = stripUnsafeEscapesAndInvisibles(text, 'preserve-whitespace').replace(/\s+/g, ' ').trim()
  return flat.length > max ? `${flat.slice(0, max - 1)}…` : flat
}

function upsertJob(state: Draft, job: LogJob): void {
  const index = state.jobs.findIndex((existing) => existing.key === job.key)
  const jobs = state.jobs.slice()
  if (index < 0) jobs.push(job)
  else jobs[index] = job
  while (jobs.length > TURN_LOG_MAX_JOBS) {
    const settledIdx = jobs.findIndex((entry) => settled(entry.state))
    jobs.splice(settledIdx >= 0 ? settledIdx : 0, 1)
  }
  state.jobs = jobs
}

/** A new job is owned by the turn in flight (or the open operator turn); with none, the next turn adopts it. */
function newJob(state: Draft, id: string, kind: LogJobKind, label: string, jobState: LogJobState, atMs: number, detail: string | null, inferred = false, observed = false): LogJob {
  return { key: mint(state, 'j'), id, kind, label, state: jobState, inferred, scope: scopeFor(state, observed), turnKey: currentTurn(state, observed)?.key ?? null, startedAtMs: atMs, settledAtMs: null, detail }
}

/** The row an event about wire id `id` updates: the newest row with that id, unless it settled and the event makes
 * the id live again (a new dispatch to the same pane, a new read of the same entry, a chip id rung again). */
function jobFor(state: Draft, id: string, liveAgain: boolean, create: () => LogJob): LogJob {
  for (let i = state.jobs.length - 1; i >= 0; i -= 1) {
    const job = state.jobs[i]
    if (job.id !== id || !inScope(state, job)) continue
    return settled(job.state) && liveAgain ? create() : job
  }
  return create()
}

function settled(jobState: LogJobState): boolean {
  return !LIVE_JOB_STATES.some((s) => s === jobState)
}

// ---------------------------------------------------------------------------------------------------------------
// The operator's lines.

function isValidLineRange(replaces: unknown): replaces is { fromLine: number; toLine: number } {
  if (!isPlainObject(replaces)) return false
  const fromLine = ownProp(replaces, 'fromLine')
  const toLine = ownProp(replaces, 'toLine')
  return typeof fromLine === 'number' && typeof toLine === 'number'
    && Number.isSafeInteger(fromLine) && Number.isSafeInteger(toLine)
    && fromLine >= 0 && toLine >= fromLine
}

function answerOpenAsk(state: Draft, clean: string, observed: boolean): boolean {
  const asked = [...state.turns].reverse().find((turn) => inScope(state, turn, observed) && turn.ask && turn.ask.outcome === null && turn.ask.answer === null)
  if (!asked) return false
  update(state, asked.key, (turn) => (turn.ask ? { ...turn, ask: { ...turn.ask, answer: clean } } : turn))
  return true
}

function canAppendUserLine(open: LogTurn | null, replaces: unknown): open is LogTurn & { user: LogUser } {
  return Boolean(open?.user && open.turnId === null && !open.reply && (replaces || !open.user.committed))
}

function mergeUserLines(existing: readonly string[], clean: string, replaces: unknown): string[] {
  const lines = existing.slice()
  if (isValidLineRange(replaces)) {
    const from = Math.max(0, Math.min(replaces.fromLine, lines.length))
    const to = Math.max(from, Math.min(replaces.toLine, lines.length - 1))
    lines.splice(from, to - from + 1, clean)
  } else {
    lines.push(clean)
  }
  return lines.length > TURN_LOG_MAX_LINES_PER_TURN ? lines.slice(-TURN_LOG_MAX_LINES_PER_TURN) : lines
}

function userLine(state: Draft, text: string, atMs: number, observed: boolean, replaces?: { fromLine: number; toLine: number }) {
  if (typeof text !== 'string') return
  const clean = text.trim()
  if (!clean) return
  if (!observed) state.partial = null
  // an open ask-back takes the next line as its answer (it is not a turn of its own)
  if (answerOpenAsk(state, clean, observed)) return
  const open = byKey(state, observed ? state.observedOpenUserKey : state.openUserKey)
  if (canAppendUserLine(open, replaces)) {
    update(state, open.key, (turn) => (turn.user
      ? { ...turn, user: { ...turn.user, lines: mergeUserLines(turn.user.lines, clean, replaces), revised: turn.user.revised || Boolean(replaces) } }
      : turn))
    return
  }
  const turn = blankTurn(state, atMs, 'turn', null, observed)
  // a first final that carries `replaces` rewrote what the partials said
  const user: LogUser = { lines: [clean], typed: false, pending: false, revised: Boolean(replaces), utteranceId: null, committed: false }
  const added = push(state, { ...turn, user })
  if (observed) state.observedOpenUserKey = added.key
  else state.openUserKey = added.key
}

function echoTypedUtterance(state: Draft, event: Extract<VoiceClientEvent, { type: 'user_transcript' }>, observed: boolean): boolean {
  if (typeof event.utteranceId !== 'string' || !event.utteranceId) return false
  const typed = [...state.turns].reverse().find((turn) => inScope(state, turn, observed) && turn.user?.utteranceId === event.utteranceId)
  if (!typed) return false
  if (!observed) state.partial = null
  update(state, typed.key, (turn) => (turn.user ? { ...turn, user: { ...turn.user, lines: [event.text.trim() || turn.user.lines[0]], pending: false } } : turn))
  return true
}

function onTranscript(state: Draft, event: Extract<VoiceClientEvent, { type: 'user_transcript' }>, atMs: number, observed: boolean) {
  if (typeof event.text !== 'string') return
  if (!event.final) {
    if (!observed) state.partial = event.text.trim() || null
    return
  }
  // a typed line's echo: replace the local line in place
  if (echoTypedUtterance(state, event, observed)) return
  userLine(state, event.text, atMs, observed, event.replaces ?? undefined)
}

// ---------------------------------------------------------------------------------------------------------------
// Presence: binding, tool chips, readouts, interruption.

function onBrainToolStarted(state: Draft, turn: LogTurn, tool: string | null, atMs: number, observed: boolean): void {
  const action: LogAction = { key: mint(state, 'a'), label: toolLabel(tool), state: 'running', via: 'brain', ms: null, note: null }
  update(state, turn.key, (t) => ({ ...t, actions: [...t.actions, action].slice(-TURN_LOG_MAX_ACTIONS_PER_TURN) }))
  if (tool !== BACKGROUND_START_TOOL) return
  const id = `bg:inferred:${action.key}`
  upsertJob(state, {
    ...newJob(state, id, 'background', 'Background work', 'running', atMs, 'running: inferred from its start (the wire sends only its end)', true, observed),
    turnKey: turn.key,
  })
}

function isBrainToolOutcome(value: unknown): value is 'ok' | 'error' {
  return value === 'ok' || value === 'error'
}

function onBrainToolEnded(state: Draft, turn: LogTurn, rawOutcome: unknown): void {
  update(state, turn.key, (t) => {
    // The gateway emits a start per call, but only ONE end when the open-call count reaches zero
    // (brain_frames.rs). There is no call id on that end: never assign its aggregate result to an
    // arbitrary last chip, or claim individual successes/failures for overlapping calls.
    const running = t.actions.filter((action) => action.via === 'brain' && action.state === 'running')
    if (running.length === 0) return t
    const outcome: LogActionState = running.length === 1 && isBrainToolOutcome(rawOutcome) ? rawOutcome : 'settled'
    return {
      ...t,
      actions: t.actions.map((action) => (action.via === 'brain' && action.state === 'running' ? { ...action, state: outcome } : action)),
    }
  })
}

function applyPresenceReason(state: Draft, turn: LogTurn, presence: object, atMs: number, observed: boolean): void {
  const reason = ownProp(presence, 'reason')
  if (reason === 'brain_tool_started') {
    const rawTool = ownProp(presence, 'brain_tool')
    onBrainToolStarted(state, turn, typeof rawTool === 'string' ? rawTool : null, atMs, observed)
  } else if (reason === 'brain_tool_ended') {
    onBrainToolEnded(state, turn, ownProp(presence, 'brain_tool_outcome'))
  } else if (reason === 'interrupted') {
    update(state, turn.key, (t) => ({ ...t, interrupted: true }))
  }
}

function nonEmptyOwnString(obj: object, key: string): string | null {
  const value = ownProp(obj, key)
  return typeof value === 'string' && value.length > 0 ? value : null
}

function applyPresenceReadout(state: Draft, turn: LogTurn, presence: object): LogTurn {
  const source = ownProp(presence, 'source')
  if (typeof source !== 'string' || !isLogReadout(source) || turn.readout === source) return turn
  return update(state, turn.key, (t) => ({ ...t, readout: source })) ?? turn
}

function onPresence(state: Draft, presence: Extract<VoiceClientEvent, { type: 'presence' }>['presence'], atMs: number, observed = false) {
  if (!isPlainObject(presence)) return
  const rawSeq = ownProp(presence, 'seq')
  if (!acceptPresence(state, typeof rawSeq === 'number' ? rawSeq : undefined, observed)) return
  const turnId = nonEmptyOwnString(presence, 'turn_id')
  if (!turnId) {
    setInFlight(state, null, observed)
    return
  }
  const reason = ownProp(presence, 'reason')
  // A late terminal transition belongs to its named turn, not the successor now in flight.
  if (reason !== 'brain_tool_ended' && reason !== 'interrupted') setInFlight(state, turnId, observed)
  const turn = applyPresenceReadout(state, turnFor(state, turnId, atMs, observed), presence)
  applyPresenceReason(state, turn, presence, atMs, observed)
}

function markInterrupted(state: Draft) {
  const live = state.inFlightTurnId ? byTurnId(state, state.inFlightTurnId) : null
  if (live && !live.interrupted) update(state, live.key, (t) => ({ ...t, interrupted: true }))
}

// ---------------------------------------------------------------------------------------------------------------
// Panels.

function computePanelExpiry(atMs: number, ttlMs: unknown): number | null {
  if (!Number.isFinite(atMs) || typeof ttlMs !== 'number' || !Number.isFinite(ttlMs) || ttlMs <= 0) return null
  const sum = atMs + ttlMs
  return Number.isFinite(sum) ? sum : null
}

function refreshTurnPanel(state: Draft, renderId: string, refresh: (panel: LogPanel) => LogPanel, observed: boolean): boolean {
  for (let i = state.turns.length - 1; i >= 0; i -= 1) {
    const turn = state.turns[i]
    if (!inScope(state, turn, observed)) continue
    if (turn.panels.some((panel) => panel.renderId === renderId)) {
      update(state, turn.key, (t) => ({ ...t, panels: t.panels.map((panel) => (panel.renderId === renderId ? refresh(panel) : panel)) }))
      return true
    }
  }
  return false
}

function refreshParkedPanel(state: Draft, renderId: string, refresh: (panel: LogPanel) => LogPanel, observed: boolean): boolean {
  const parked = state.parkedPanels.findIndex((panel) => panel.renderId === renderId && inScope(state, panel, observed))
  if (parked < 0) return false
  state.parkedPanels = state.parkedPanels.map((panel, index) => (index === parked ? refresh(panel) : panel))
  return true
}

function isValidRenderFrame(frame: unknown): frame is RenderFrame {
  return isPlainObject(frame) && nonEmptyOwnString(frame, 'renderId') !== null && typeof ownProp(frame, 'kind') === 'string'
}

function placeNewPanel(state: Draft, frame: RenderFrame, atMs: number, expiresAtMs: number | null, observed: boolean): void {
  const named = typeof frame.turnId === 'string' && frame.turnId.length > 0 ? frame.turnId : null
  const owner = named ? turnFor(state, named, atMs, observed) : currentTurn(state, observed)
  const panel: LogPanel = { renderId: frame.renderId, kind: frame.kind, frame, atMs, scope: scopeFor(state, observed), updates: 1, expiresAtMs, boundBy: named ? 'turn_id' : 'in_flight' }
  if (!owner) {
    state.parkedPanels = [...state.parkedPanels, panel].slice(-TURN_LOG_MAX_PARKED_PANELS)
    return
  }
  update(state, owner.key, (t) => ({ ...t, panels: [...t.panels, panel].slice(-TURN_LOG_MAX_PANELS_PER_TURN) }))
}

function onRender(state: Draft, frame: RenderFrame, atMs: number, observed = false) {
  if (!isValidRenderFrame(frame)) return
  const expiresAtMs = computePanelExpiry(atMs, frame.ttlMs)
  const refresh = (panel: LogPanel): LogPanel => ({ ...panel, kind: frame.kind, frame, atMs, updates: panel.updates + 1, expiresAtMs })
  // the same id in this session replaces in place, wherever it was drawn
  if (refreshTurnPanel(state, frame.renderId, refresh, observed)) return
  if (refreshParkedPanel(state, frame.renderId, refresh, observed)) return
  placeNewPanel(state, frame, atMs, expiresAtMs, observed)
}

/** Whether a panel is still within its ttl at `nowMs`. */
export function panelLive(panel: Pick<LogPanel, 'expiresAtMs'>, nowMs: number): boolean {
  if (panel.expiresAtMs === null) return true
  return Number.isFinite(nowMs) && Number.isFinite(panel.expiresAtMs) && nowMs < panel.expiresAtMs
}

// ---------------------------------------------------------------------------------------------------------------
// Jobs.

const HERDR_STATES: Readonly<Record<string, LogJobState>> = { working: 'running', idle: 'idle', blocked: 'blocked', done: 'done', unknown: 'idle' }
const READ_STATES: Readonly<Record<string, LogJobState>> = { reading: 'running', paused: 'paused', finished: 'done' }
const SETTLED_STATES: Readonly<Record<string, LogJobState>> = { completed: 'done', cancelled: 'cancelled', failed: 'failed' }

function lookupJobState(table: Readonly<Record<string, LogJobState>>, key: string, fallback: LogJobState): LogJobState {
  return Object.hasOwn(table, key) ? table[key]! : fallback
}

function onBackgroundSettled(state: Draft, event: Extract<VoiceClientEvent, { type: 'background_work_settled' }>, atMs: number, observed = false) {
  // First admitted delivery wins within the bounded window, retaining its result and arrival time. A stripped
  // retry must not consume another inferred start after its original turn AND job have left visible history.
  if (!rememberSettlement(state, event.eventId, observed)) return
  const jobState = lookupJobState(SETTLED_STATES, event.state, 'done')
  const detail = event.failure ? cut(event.failure) : event.result ? cut(event.result) : event.state
  const id = `bg:${event.workId}`
  // A repeated delivery updates its own row; it cannot consume the next inferred start.
  const prior = [...state.jobs].reverse().find((job) => job.id === id && inScope(state, job, observed))
  if (prior) {
    upsertJob(state, { ...prior, state: jobState, settledAtMs: prior.settledAtMs ?? atMs, detail: event.payloadRetained ? detail : (prior.detail ?? detail) })
    return
  }
  // the oldest inferred job still running takes the settlement (the wire names no tool and no turn)
  const open = state.jobs.find((job) => inScope(state, job, observed) && job.kind === 'background' && job.inferred && job.state === 'running')
  if (open) {
    upsertJob(state, { ...open, id, state: jobState, inferred: false, settledAtMs: atMs, detail })
    return
  }
  // work started elsewhere (the Admin's memo, an earlier session): a settled row, owned by the turn now open
  const job = newJob(state, id, 'background', 'Background work', jobState, atMs, detail, false, observed)
  upsertJob(state, { ...job, state: jobState, settledAtMs: atMs, detail })
}

function herdrJob(state: Draft, target: string, paneId: string, liveAgain: boolean, atMs: number, change: (job: LogJob) => LogJob) {
  const id = `herdr:${target}:${paneId}`
  upsertJob(state, change(jobFor(state, id, liveAgain, () => newJob(state, id, 'herdr', `Agent · ${cut(target, 40)}`, 'running', atMs, null))))
}

function onReading(state: Draft, event: Extract<VoiceClientEvent, { type: 'reading_progress' }>, atMs: number) {
  if (event.active === false || !event.entryId) return
  const id = `read:${event.entryId}`
  const jobState: LogJobState = lookupJobState(READ_STATES, event.state, 'cancelled')
  const label = event.title ? `Reading · ${cut(event.title, 48)}` : 'Reading'
  const base = jobFor(state, id, !settled(jobState), () => newJob(state, id, 'read', label, jobState, atMs, null))
  upsertJob(state, { ...base, label, state: jobState, settledAtMs: settled(jobState) ? atMs : null, detail: event.position ? cut(event.position, 60) : base.detail })
}

function isAlarmId(value: unknown): value is string | number {
  return (typeof value === 'string' && value.length > 0) || (typeof value === 'number' && Number.isFinite(value))
}

function onAlarmChip(state: Draft, chip: Extract<VoiceClientEvent, { type: 'chip' }>['chip'], atMs: number) {
  if (!isPlainObject(chip) || chip.kind !== 'alarm' || !isAlarmId(chip.id) || typeof chip.text_key !== 'string') return
  const id = `alarm:${chip.id}`
  const ringing = chip.text_key === 'alarm_ringing'
  const base = jobFor(state, id, ringing, () => newJob(state, id, 'alarm', 'Alarm', 'ringing', atMs, null))
  upsertJob(state, { ...base, state: ringing ? 'ringing' : 'done', settledAtMs: ringing ? null : atMs, detail: ringing ? 'ringing' : cut(chip.text_key.replace(/^alarm_/, '').replace(/_/g, ' ')) })
}

function isFoldableAlarmStopTurn(open: LogTurn | null, prior: LogJob): open is LogTurn & { user: LogUser } {
  if (!open?.user || open.turnId !== null || open.reply) return false
  return open.actions.length === 0 && open.panels.length === 0 && open.atMs >= prior.startedAtMs
}

function foldConsumedAlarmTurn(state: Draft, prior: LogJob, reason: string): string {
  if (reason !== 'consumed' || prior.state !== 'ringing') return reason === 'consumed' ? 'stopped' : cut(reason)
  const open = byKey(state, state.openUserKey)
  if (!isFoldableAlarmStopTurn(open, prior)) return 'stopped'
  state.turns = state.turns.filter((turn) => turn.key !== open.key)
  state.openUserKey = null
  return `stopped: you said “${cut(open.user.lines.join(' '), 40)}”`
}

function onAlarmCleared(state: Draft, cleared: Extract<VoiceClientEvent, { type: 'chip_cleared' }>['cleared'], atMs: number) {
  if (!isPlainObject(cleared) || cleared.kind !== 'alarm' || !isAlarmId(cleared.id) || typeof cleared.reason !== 'string') return
  const id = `alarm:${cleared.id}`
  const prior = [...state.jobs].reverse().find((job) => job.id === id && inScope(state, job))
  if (!prior || settled(prior.state)) return
  const detail = foldConsumedAlarmTurn(state, prior, cleared.reason)
  upsertJob(state, { ...prior, state: cleared.reason === 'consumed' ? 'stopped' : 'done', settledAtMs: atMs, detail })
}

// ---------------------------------------------------------------------------------------------------------------
// Sessions.

function bindSession(state: Draft, sessionId: string, atMs: number) {
  if (state.sessionId === sessionId) return
  const previous = state.sessionId
  state.sessionId = sessionId
  state.inFlightTurnId = null
  state.openUserKey = null
  state.partial = null
  if (previous === null && state.ended === null) {
    resetReplay(state)
    return
  }
  const last = state.turns[state.turns.length - 1]
  if (last?.kind === 'session' && last.divider && !last.divider.bound) {
    update(state, last.key, (t) => (t.divider ? { ...t, divider: { ...t.divider, bound: true } } : t))
  } else {
    state.generation += 1
    push(state, { ...blankTurn(state, atMs, 'session', null), divider: { after: state.ended ? 'close' : 'switch', bound: true } })
  }
  state.ended = null
  resetReplay(state)
}

function onLifecycle(state: Draft, lifecycle: Extract<VoiceClientEvent, { type: 'session_lifecycle' }>['lifecycle'], atMs: number) {
  if (!isPlainObject(lifecycle)) return
  if (lifecycle.stage === 'rotating') {
    state.generation += 1
    resetReplay(state)
    push(state, { ...blankTurn(state, atMs, 'session', null), divider: { after: 'rotation', bound: false } })
    state.inFlightTurnId = null
    state.openUserKey = null
  } else if (lifecycle.stage === 'started' && typeof lifecycle.session_id === 'string' && lifecycle.session_id) {
    bindSession(state, lifecycle.session_id, atMs)
  } else if (lifecycle.stage === 'closed') {
    state.ended = { atMs, cause: typeof lifecycle.cause === 'string' ? lifecycle.cause : null }
    state.inFlightTurnId = null
  }
}

// ---------------------------------------------------------------------------------------------------------------
// The reducer.

function onDoorCall(state: Draft, requestId: string, tool: string, atMs: number) {
  if (typeof requestId !== 'string' || !requestId) return
  const action: LogAction = { key: requestId, label: toolLabel(tool), state: 'running', via: 'door', ms: null, note: null }
  push(state, { ...blankTurn(state, atMs, 'door', null), actions: [action] })
}

function receiptNote(event: Extract<VoiceClientEvent, { type: 'tool_receipt' }>): string | null {
  const message = typeof event.message === 'string' && event.message ? cut(event.message, 80) : null
  if (event.ok) return message
  return typeof event.code === 'string' && event.code ? event.code : (message ?? 'refused')
}

function onToolReceipt(state: Draft, event: Extract<VoiceClientEvent, { type: 'tool_receipt' }>, atMs: number) {
  if (typeof event.requestId !== 'string' || !event.requestId) return
  const ms = typeof event.ms === 'number' && Number.isFinite(event.ms) && event.ms >= 0 ? event.ms : null
  const settle = (action: LogAction): LogAction => ({
    ...action, label: toolLabel(event.tool), state: event.ok ? 'ok' : 'error', ms, note: receiptNote(event),
  })
  for (let i = state.turns.length - 1; i >= 0; i -= 1) {
    const turn = state.turns[i]
    if (turn.kind === 'door' && turn.actions.some((action) => action.key === event.requestId)) {
      update(state, turn.key, (t) => ({ ...t, actions: t.actions.map((action) => (action.key === event.requestId ? settle(action) : action)) }))
      return
    }
  }
  const action = settle({ key: event.requestId, label: '', state: 'running', via: 'door', ms: null, note: null })
  push(state, { ...blankTurn(state, atMs, 'door', null), actions: [action] })
}

function sanitizeAskOptions(options: unknown): string[] {
  if (!Array.isArray(options)) return []
  const out: string[] = []
  for (let i = 0; i < options.length && out.length < 8; i += 1) {
    if (Object.hasOwn(options, i) && typeof options[i] === 'string') out.push(options[i])
  }
  return out
}

function onBrainUiRequest(state: Draft, input: Extract<VoiceClientEvent, { type: 'brain_ui_request' }>, observed = false) {
  if (typeof input.method !== 'string' || typeof input.title !== 'string') return
  const turn = currentTurn(state, observed) ?? [...state.turns].reverse().find((candidate) => inScope(state, candidate, observed))
  if (!turn) return
  update(state, turn.key, (t) => ({
    ...t,
    ask: { method: input.method, title: input.title, options: sanitizeAskOptions(input.options), answer: null, outcome: null, answeredBy: null },
  }))
}

function onBrainUiAnswered(state: Draft, input: Extract<VoiceClientEvent, { type: 'brain_ui_answered' }>, observed = false) {
  const asked = [...state.turns].reverse().find((turn) => inScope(state, turn, observed) && turn.ask && turn.ask.outcome === null)
  if (asked) update(state, asked.key, (t) => (t.ask ? { ...t, ask: { ...t.ask, outcome: input.outcome, answeredBy: input.answeredBy } } : t))
}

function onTurnStarted(state: Draft, turnId: string, character: string | null | undefined, atMs: number, observed: boolean): void {
  if (typeof turnId !== 'string' || !turnId) return
  setInFlight(state, turnId, observed)
  const turn = turnFor(state, turnId, atMs, observed)
  if (character) update(state, turn.key, (t) => ({ ...t, speaker: character }))
}

function onAssistantDelta(state: Draft, turnId: string, delta: string, atMs: number, observed: boolean): void {
  if (typeof turnId !== 'string' || !turnId || typeof delta !== 'string' || !delta) return
  const turn = turnFor(state, turnId, atMs, observed)
  update(state, turn.key, (t) => ({
    ...t,
    reply: t.reply.length >= TURN_LOG_MAX_REPLY_CHARS ? t.reply : (t.reply + delta).slice(0, TURN_LOG_MAX_REPLY_CHARS),
  }))
}

function onTurnCompleted(state: Draft, turnId: string, observed: boolean): void {
  if (typeof turnId !== 'string' || !turnId) return
  const turn = byTurnId(state, turnId, observed)
  if (turn) update(state, turn.key, (t) => ({ ...t, replyDone: true }))
}

const observedSessionId = (value: unknown): value is string => typeof value === 'string' && /^[A-Za-z0-9._:-]{1,64}$/.test(value)

type ObservedEvent = Extract<VoiceClientEvent, { type: 'observed' }>['event']
type ObservedOf<T extends string> = ObservedEvent extends infer U ? (U extends { type: infer K } ? (T extends K ? U : never) : never) : never
type ObservedHandlers = { [T in ObservedEvent['type']]?: (state: Draft, inner: ObservedOf<T>, sessionId: string, atMs: number) => void }

const OBSERVED_HANDLERS: ObservedHandlers = {
  user_transcript(state, inner, sessionId, atMs) {
    if (inner.sessionId === sessionId) onTranscript(state, inner, atMs, true)
  },
  turn_started: (state, inner, _sessionId, atMs) => onTurnStarted(state, inner.turnId, inner.character, atMs, true),
  assistant_delta: (state, inner, _sessionId, atMs) => onAssistantDelta(state, inner.turnId, inner.delta, atMs, true),
  turn_completed: (state, inner) => onTurnCompleted(state, inner.turnId, true),
  presence: (state, inner, _sessionId, atMs) => onPresence(state, inner.presence, atMs, true),
  render: (state, inner, _sessionId, atMs) => onRender(state, inner.render, atMs, true),
  background_work_settled: (state, inner, _sessionId, atMs) => onBackgroundSettled(state, inner, atMs, true),
  brain_ui_request: (state, inner) => onBrainUiRequest(state, inner, true),
  brain_ui_answered: (state, inner) => onBrainUiAnswered(state, inner, true),
}

function onObserved(state: Draft, input: Extract<VoiceClientEvent, { type: 'observed' }>, atMs: number) {
  if (!observedSessionId(input.sessionId) || input.sessionId !== state.observation.sessionId) return
  const inner = input.event
  if (!isPlainObject(inner)) return
  const type = ownProp(inner, 'type')
  if (typeof type !== 'string' || !Object.hasOwn(OBSERVED_HANDLERS, type)) return
  // SAFETY: Object.hasOwn verified type is an own handler key of OBSERVED_HANDLERS.
  const handler = Reflect.get(OBSERVED_HANDLERS, type) as ((state: Draft, inner: ObservedEvent, sessionId: string, atMs: number) => void) | undefined
  handler?.(state, inner, input.sessionId, atMs)
}

/** The input whose `type` names T (a union member may name several types). */
type InputOf<T extends string> = TurnLogInput extends infer U ? (U extends { type: infer K } ? (T extends K ? U : never) : never) : never
type Handlers = { [T in TurnLogInput['type']]?: (state: Draft, input: InputOf<T>, atMs: number) => void }

/** One handler per input the log reads; every other event changes nothing. */
const HANDLERS: Handlers = {
  typed_line(state, input, atMs) {
    if (typeof input.text !== 'string') return
    const text = input.text.trim()
    if (!text) return
    const user: LogUser = { lines: [text], typed: true, pending: true, revised: false, utteranceId: input.utteranceId ?? null, committed: true }
    state.openUserKey = push(state, { ...blankTurn(state, atMs, 'turn', null), user }).key
  },
  door_call: (state, input, atMs) => onDoorCall(state, input.requestId, input.tool, atMs),
  interrupt_sent: (state) => markInterrupted(state),
  user_transcript: (state, input, atMs) => onTranscript(state, input, atMs, false),
  invocation_feedback(state, input) {
    if (input.kind !== 'committed') return
    const open = byKey(state, state.openUserKey)
    if (open?.user && !open.user.committed) update(state, open.key, (t) => (t.user ? { ...t, user: { ...t.user, committed: true } } : t))
  },
  presence: (state, input, atMs) => onPresence(state, input.presence, atMs),
  turn_started: (state, input, atMs) => onTurnStarted(state, input.turnId, input.character, atMs, false),
  assistant_delta: (state, input, atMs) => onAssistantDelta(state, input.turnId, input.delta, atMs, false),
  turn_completed: (state, input) => onTurnCompleted(state, input.turnId, false),
  audio_reset: (state, input) => { if (input.reason === 'interrupted') markInterrupted(state) },
  phase: (state, input) => { if (input.phase === 'interrupted') markInterrupted(state) },
  render: (state, input, atMs) => onRender(state, input.render, atMs),
  brain_ui_request: (state, input) => onBrainUiRequest(state, input),
  brain_ui_answered: (state, input) => onBrainUiAnswered(state, input),
  tool_receipt: (state, input, atMs) => onToolReceipt(state, input, atMs),
  background_work_settled: (state, input, atMs) => onBackgroundSettled(state, input, atMs),
  herdr_agent_lifecycle(state, input, atMs) {
    if (typeof input.target !== 'string' || typeof input.paneId !== 'string' || typeof input.status !== 'string') return
    const jobState: LogJobState = input.terminal && input.status !== 'blocked' ? 'done' : lookupJobState(HERDR_STATES, input.status, 'idle')
    herdrJob(state, input.target, input.paneId, !settled(jobState), atMs, (job) => ({
      ...job, state: jobState, settledAtMs: settled(jobState) ? atMs : null, detail: `pane ${cut(input.paneId, 24)} · agent ${cut(input.status, 24)}`,
    }))
  },
  herdr_semantic_wait_settled(state, input, atMs) {
    if (typeof input.target !== 'string' || typeof input.paneId !== 'string' || typeof input.outcome !== 'string') return
    herdrJob(state, input.target, input.paneId, false, atMs, (job) => {
      // the wait's own reading of the agent, when it carries one
      const jobState = input.agentStatus ? lookupJobState(HERDR_STATES, input.agentStatus, job.state) : job.state
      const agent = input.agentStatus ? ` · agent ${cut(input.agentStatus, 24)}` : ''
      return {
        ...job, state: jobState, settledAtMs: settled(jobState) ? (job.settledAtMs ?? atMs) : null,
        detail: `pane ${cut(input.paneId, 24)} · wait ${cut(input.outcome.replace(/_/g, ' '), 32)}${agent}`,
      }
    })
  },
  reading_progress: (state, input, atMs) => onReading(state, input, atMs),
  chip: (state, input, atMs) => onAlarmChip(state, input.chip, atMs),
  chip_cleared: (state, input, atMs) => onAlarmCleared(state, input.cleared, atMs),
  session: (state, input, atMs) => { if (typeof input.sessionId === 'string' && input.sessionId) bindSession(state, input.sessionId, atMs) },
  session_lifecycle: (state, input, atMs) => onLifecycle(state, input.lifecycle, atMs),
  error(state, input) {
    // a link failure is the status line's, not a turn's
    if (input.reason || typeof input.message !== 'string') return
    const turn = currentTurn(state)
    if (turn) update(state, turn.key, (t) => ({ ...t, error: { code: input.code ?? null, message: cut(input.message, 200) } }))
  },
  observe_started(state, input) {
    if (!observedSessionId(input.sessionId)) return
    if (input.sessionId === state.observation.sessionId || input.sessionId === state.sessionId) return
    state.observation = { sessionId: input.sessionId, generation: state.observation.generation + 1, inFlightTurnId: null }
    resetReplay(state, true)
    state.observedOpenUserKey = null
    state.parkedPanels = state.parkedPanels.filter((panel) => !panel.scope?.startsWith('observed:'))
  },
  observe_ended(state, input) {
    if (input.sessionId !== state.observation.sessionId) return
    state.observation = { ...state.observation, sessionId: null, inFlightTurnId: null }
    resetReplay(state, true)
    state.observedOpenUserKey = null
    state.parkedPanels = state.parkedPanels.filter((panel) => !panel.scope?.startsWith('observed:'))
  },
  observed: (state, input, atMs) => onObserved(state, input, atMs),
  disconnected(state) {
    state.inFlightTurnId = null
    state.observation = { ...state.observation, sessionId: null, inFlightTurnId: null }
    resetReplay(state, true)
    state.observedOpenUserKey = null
    state.partial = null
  },
}

function apply(state: Draft, input: TurnLogInput, atMs: number) {
  const type = ownProp(input, 'type')
  if (typeof type !== 'string' || !Object.hasOwn(HANDLERS, type)) return
  // SAFETY: Object.hasOwn verified type is an own handler key of HANDLERS.
  const handler = Reflect.get(HANDLERS, type) as ((state: Draft, input: TurnLogInput, atMs: number) => void) | undefined
  handler?.(state, input, atMs)
}

/** One event (or this client's own act) into the log. Pure: returns a new log, sharing every unchanged turn, or the
 * same log when the event changes nothing (an audio chunk, a mood), so a skin redraws only for what the log shows. */
export function reduceTurnLog(log: TurnLog, input: TurnLogInput, atMs: number): TurnLog {
  if (!isPlainObject(input) || !Number.isFinite(atMs)) return log
  const type = ownProp(input, 'type')
  if (typeof type !== 'string' || !Object.hasOwn(HANDLERS, type)) return log
  const draft: Draft = { ...log }
  apply(draft, input, atMs)
  return Object.keys(draft).every((key) => Reflect.get(draft, key) === Reflect.get(log, key)) ? log : draft
}

// ---------------------------------------------------------------------------------------------------------------
// Readings for a skin.

/** The jobs a turn started, in the order they began. */
export function jobsOfTurn(log: Pick<TurnLog, 'jobs'>, turnKey: string): LogJob[] {
  return log.jobs.filter((job) => job.turnKey === turnKey)
}

/** The jobs still live (running, paused, blocked, idle or ringing), oldest first. */
export function liveJobs(log: Pick<TurnLog, 'jobs'>): LogJob[] {
  return log.jobs.filter((job) => LIVE_JOB_STATES.some((s) => s === job.state))
}

/** The words a job's state reads as ("running (inferred)" while the wire has not settled it). */
export function jobStateWord(job: Pick<LogJob, 'state' | 'inferred'>): string {
  const word: Record<LogJobState, string> = {
    running: 'running', paused: 'paused', blocked: 'blocked', idle: 'idle', ringing: 'ringing', done: 'done',
    failed: 'failed', cancelled: 'cancelled', stopped: 'stopped',
  }
  if (job.inferred && job.state === 'running') return 'running (inferred)'
  return Object.hasOwn(word, job.state) ? word[job.state] : 'idle'
}

/** The badge a readout turn wears: the gateway spoke it, not the brain. */
export function readoutWord(readout: LogReadout | null): string | null {
  if (!readout) return null
  const words: Record<LogReadout, string> = {
    gateway_report: 'gateway', direct_readout: 'gateway', background_relay: 'gateway / background', herdr_notice: 'gateway / agents',
  }
  return Object.hasOwn(words, readout) ? words[readout] : null
}

function formatActionChip(action: LogAction): string {
  return `${action.label} (${action.state === 'settled' ? 'ended, outcome unknown' : action.state})`
}

function appendTurnBodyParts(parts: string[], turn: LogTurn, speakerName: (speaker: string | null) => string): void {
  if (turn.user) parts.push(`You: ${turn.user.lines.join(' ')}`)
  if (turn.ask) parts.push(`Asked: ${turn.ask.title}${turn.ask.answer ? ` (you: ${turn.ask.answer})` : ''}`)
  const reply = turn.reply.trim()
  if (reply) parts.push(`${speakerName(turn.speaker)}: ${reply}`)
}

function appendTurnMetaParts(parts: string[], turn: LogTurn): void {
  if (turn.actions.length) parts.push(`Actions: ${turn.actions.map(formatActionChip).join(', ')}`)
  if (turn.panels.length) parts.push(`Panels: ${turn.panels.length}`)
  if (turn.interrupted) parts.push('(interrupted)')
  if (turn.error) parts.push(`Error: ${turn.error.message}`)
}

/** A turn as plain text (copy, accessible names, a native window's fallback): who said what, then what it did. */
export function turnText(turn: LogTurn, speakerName: (speaker: string | null) => string = (speaker) => speaker ?? 'Reply'): string {
  if (turn.kind === 'session') return turn.divider?.after === 'rotation' ? 'New session (rotated)' : 'New session'
  const parts: string[] = []
  appendTurnBodyParts(parts, turn, speakerName)
  appendTurnMetaParts(parts, turn)
  return parts.join('\n')
}
