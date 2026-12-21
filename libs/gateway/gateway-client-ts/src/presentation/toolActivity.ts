/**
 * The client half: what the brain is doing with its tools, as a
 * closed vocabulary a face can show (after openpets, MIT: a closed classifier
 * and a 5 s error hold).
 *
 * What reaches a client today:
 * - the brain's tool calls, as `presence` transitions whose reason is
 *   `brain_tool_started` / `brain_tool_ended`; since the 2026-09-25 gateway
 *   the start carries `brain_tool` (the name). An older gateway leaves it
 *   out, so a skin asks for the `get_state` snapshot when it is missing;
 * - since the 2026-09-26 gateway, the end carries `brain_tool_outcome`
 *   (ok / error, pi's own `isError` verdict), so a brain tool tints the face
 *   from its real outcome; an end without it (an older gateway) just clears;
 * - the frontend's own tool-door calls, as `tool_receipt` with ok / error.
 */
import { isPlainObject, ownProp } from '#textBoundary'
import type { VoiceClientEvent } from '../index'

export type ToolActivityKind = 'editing' | 'running' | 'testing' | 'searching' | 'home' | 'asking' | 'approval_wait' | 'working'

export type ToolActivityState = {
  activity: ToolActivityKind | null
  outcome: 'running' | 'success' | 'error' | null
  /** When the shown outcome lapses (ms); 0 = until something ends it. */
  until: number
  /** An error is held until here; nothing but a disconnect clears it sooner. */
  errorUntil: number
  /**: the refused tool receipt's own code (`busy`, `timeout`, …),
   * so a skin can word a busy door apart from a failed one. Set only from a
   * `tool_receipt` that refused; absent (or null) on every other state. */
  code?: string | null
}

export type ToolActivityReading = {
  activity: ToolActivityKind | null
  word: string | null
  tone: 'running' | 'success' | 'error' | null
}

export const TOOL_ERROR_HOLD_MS = 5000
export const TOOL_SUCCESS_SHOW_MS = 1500

export const initialToolActivity: ToolActivityState = { activity: null, outcome: null, until: 0, errorUntil: 0 }

const WORDS: Record<ToolActivityKind, string> = {
  editing: 'editing',
  running: 'running',
  testing: 'testing',
  searching: 'searching',
  home: 'home',
  asking: 'asking',
  approval_wait: 'waiting for approval',
  working: 'working',
}

const EXACT_TOOL_KINDS = new Map<string, ToolActivityKind>([
  ['pi_write_selection', 'editing'],
  ['pi_herdr_report', 'testing'],
  ['pi_herdr_dispatch', 'running'],
  ['pi_file_searcher', 'searching'],
  ['pi_internet_search', 'searching'],
  ['pi_code_search', 'searching'],
  ['pi_home_act', 'home'],
  ['pi_ask_operator', 'asking'],
  ['approval_wait', 'approval_wait'],
])

const PREFIX_TOOL_KINDS: ReadonlyArray<readonly [string, ToolActivityKind]> = [
  ['brain_herdr_', 'running'],
  ['moraine_', 'searching'],
  ['approval_', 'approval_wait'],
]

function classifyToolPrefix(name: string): ToolActivityKind {
  for (const [prefix, kind] of PREFIX_TOOL_KINDS) {
    if (name.startsWith(prefix)) return kind
  }
  return 'working'
}

/** The closed classifier over tool names; anything unknown is `working`. */
export function classifyTool(name: string): ToolActivityKind {
  if (typeof name !== 'string') return 'working'
  return EXACT_TOOL_KINDS.get(name) ?? classifyToolPrefix(name)
}

const CLEAR: ToolActivityState = initialToolActivity

function isErrorHeld(state: ToolActivityState, nowMs: number): boolean {
  return Number.isFinite(state.errorUntil) && nowMs < state.errorUntil
}

function reduceToolReceipt(
  state: ToolActivityState,
  event: Extract<VoiceClientEvent, { type: 'tool_receipt' }>,
  nowMs: number,
  holding: boolean,
): ToolActivityState {
  const activity = classifyTool(event.tool)
  if (!event.ok) {
    const code = typeof event.code === 'string' ? event.code : null
    return { activity, outcome: 'error', until: nowMs + TOOL_ERROR_HOLD_MS, errorUntil: nowMs + TOOL_ERROR_HOLD_MS, code }
  }
  if (holding) return state
  return { activity, outcome: 'success', until: nowMs + TOOL_SUCCESS_SHOW_MS, errorUntil: 0 }
}

function clearIfRunning(state: ToolActivityState): ToolActivityState {
  return state.outcome === 'running' ? CLEAR : state
}

function reduceBrainToolEnded(state: ToolActivityState, presence: object, nowMs: number): ToolActivityState {
  const outcome = ownProp(presence, 'brain_tool_outcome')
  const activity = state.activity ?? 'working'
  if (outcome === 'error') return { activity, outcome: 'error', until: nowMs + TOOL_ERROR_HOLD_MS, errorUntil: nowMs + TOOL_ERROR_HOLD_MS }
  if (outcome === 'ok') return { activity, outcome: 'success', until: nowMs + TOOL_SUCCESS_SHOW_MS, errorUntil: 0 }
  return clearIfRunning(state)
}

function runningActivity(tool: unknown): ToolActivityState {
  const activity = typeof tool === 'string' && tool ? classifyTool(tool) : 'working'
  return { activity, outcome: 'running', until: 0, errorUntil: 0 }
}

function reducePresenceActivity(state: ToolActivityState, presence: unknown, nowMs: number): ToolActivityState {
  if (!isPlainObject(presence)) return state
  const reason = ownProp(presence, 'reason')
  if (reason === 'brain_tool_started') return runningActivity(ownProp(presence, 'brain_tool'))
  if (reason === 'brain_tool_ended') return reduceBrainToolEnded(state, presence, nowMs)
  return state
}

function snapshotBrainTool(snapshot: unknown): unknown {
  if (!isPlainObject(snapshot)) return null
  const statePresence = ownProp(snapshot, 'presence')
  return isPlainObject(statePresence) ? ownProp(statePresence, 'brain_tool') : null
}

function reduceStateActivity(state: ToolActivityState, snapshot: unknown): ToolActivityState {
  const tool = snapshotBrainTool(snapshot)
  if (typeof tool === 'string' && tool) return { activity: classifyTool(tool), outcome: 'running', until: 0, errorUntil: 0 }
  return clearIfRunning(state)
}

function reduceNonHoldingEvent(state: ToolActivityState, event: VoiceClientEvent, nowMs: number): ToolActivityState {
  if (event.type === 'presence') return reducePresenceActivity(state, event.presence, nowMs)
  if (event.type === 'state') return reduceStateActivity(state, event.state)
  return state
}

function reduceActiveToolEvent(state: ToolActivityState, event: VoiceClientEvent, nowMs: number): ToolActivityState {
  const holding = isErrorHeld(state, nowMs)
  if (event.type === 'tool_receipt') return reduceToolReceipt(state, event, nowMs, holding)
  return holding ? state : reduceNonHoldingEvent(state, event, nowMs)
}

export function reduceToolActivity(state: ToolActivityState, event: VoiceClientEvent, nowMs: number): ToolActivityState {
  if (!isPlainObject(event)) return state
  if (event.type === 'disconnected') return CLEAR
  if (!Number.isFinite(nowMs)) return state
  return reduceActiveToolEvent(state, event, nowMs)
}

function isWithinDeadline(until: number, nowMs: number): boolean {
  if (until === 0) return true
  return Number.isFinite(nowMs) && Number.isFinite(until) && nowMs < until
}

function hasKnownActivity(activity: ToolActivityKind | null): activity is ToolActivityKind {
  return activity !== null && Object.hasOwn(WORDS, activity)
}

const EMPTY_READING: ToolActivityReading = { activity: null, word: null, tone: null }

/** What to show now: the activity word and its tone, or nothing once it lapsed. */
export function readToolActivity(state: ToolActivityState, nowMs: number): ToolActivityReading {
  if (state.outcome === null || !isWithinDeadline(state.until, nowMs)) return EMPTY_READING
  if (!hasKnownActivity(state.activity)) return EMPTY_READING
  return { activity: state.activity, word: WORDS[state.activity], tone: state.outcome }
}
