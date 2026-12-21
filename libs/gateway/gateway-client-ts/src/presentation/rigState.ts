/**
 * What a whole-body rig (the owner's vulpi fox, a clip per state) shows,
 * as a pure reducer over the presence every skin already has — the phase, the
 * tool activity (toolActivity.ts) and the clock. Vigil's clip rig draws it;
 * Glyph can reuse it unchanged.
 *
 * The state names are the rig vocabulary of the owner's vulpi v2 (a Clawd theme):
 * three live loops, one long-idle loop and four one-shots.
 *
 * - live (held while the signal holds): working ← a tool that works, runs,
 *   edits, tests or acts on the home; thinking ← a tool that searches or
 *   asks, or the thinking phase; idle otherwise. Speaking shows idle: v2 has
 *   no mouth clip.
 * - one-shots (played once from their start, then back to the live state):
 *   waking ← the first step (a bind) or leaving sleep; notification ← an
 *   approval wait begins; attention ← a tool succeeds; error ← a tool fails.
 *   A one-shot holds until it ends; only a higher-priority one-shot replaces
 *   it (error > notification > attention > waking).
 * - sleeping: the asleep phase, or nothing changed for `sleepAfterMs` while
 *   idle; the next change plays waking.
 *
 * A one-shot the rig has no clip for (its `oneShotMs` is missing or 0) is
 * skipped: the live state shows at once (vulpi v4 has no waking clip, so a
 * bind and leaving sleep show the live state directly).
 *
 * (vulpi v4): roam is the travel pose. A rig with a roam clip
 * (`options.roam`) that has stood idle with nothing changing for
 * `roam.afterMs` crosses the stage once: the clock carries the travel (from,
 * to, start, end) on a -1 (left) … 1 (right) axis, the renderer moves the art
 * along it and mirrors the clip while it travels left (v4's roam faces
 * right). The rig rests where the travel ended; the next roam crosses back.
 * Any input change, one-shot or doze ends a travel where it stands.
 */
import type { ToolActivityKind } from './toolActivity'
import { isPlainObject, ownProp } from '#textBoundary'

export type RigState = 'idle' | 'thinking' | 'working' | 'sleeping' | 'waking' | 'attention' | 'notification' | 'error' | 'roam'

export const RIG_STATES: readonly RigState[] = ['idle', 'thinking', 'working', 'sleeping', 'waking', 'attention', 'notification', 'error', 'roam']

export type RigOneShot = 'waking' | 'attention' | 'notification' | 'error'

const ONE_SHOT_PRIORITY: Record<RigOneShot, number> = { waking: 1, attention: 2, notification: 3, error: 4 }

/** Idle this long with nothing changing, the rig dozes (5 min). */
export const RIG_SLEEP_AFTER_MS = 300_000

export type RigInput = {
  /** The presentation phase (idle, listening, thinking, speaking, asleep, …). */
  phase: string
  /** toolActivity's reading: the activity while it is live, else null. */
  activity: ToolActivityKind | null
  /** toolActivity's tone: running, success, error, or null. */
  outcome: 'running' | 'success' | 'error' | null
}

/**: the travel pose's pacing; absent, the rig never roams. */
export type RigRoam = {
  /** Idle with nothing changing this long (since the last change or the last travel), the rig crosses the stage. */
  afterMs: number
  /** One unit of travel (the center to a side) takes this long; a full crossing is two units. */
  unitMs: number
}

export type RigOptions = {
  /** Each one-shot's length (ms); a missing or 0 entry skips that one-shot. */
  oneShotMs: Partial<Record<RigOneShot, number>>
  /** Idle this long → sleeping; 0 never dozes. */
  sleepAfterMs?: number
  /**: the rig has a roam clip; absent, it never roams. */
  roam?: RigRoam
}

/**: one crossing on the stage axis (-1 left … 1 right). */
export type RigTravel = { from: number; to: number; startedAt: number; until: number }

export type RigClock = {
  /** The state drawn. */
  state: RigState
  /** When the drawn clip started (ms); a renderer restarts the clip when it changes. */
  startedAt: number
  /** The one-shot playing, and when it ends (0 when none). */
  oneShot: RigOneShot | null
  oneShotUntil: number
  /** The last input change (ms), for the long-idle doze. */
  lastChangeAt: number
  /** The rig dozed off on its own (not the asleep phase). */
  dozing: boolean
  prior: RigInput | null
  /**: where the rig rests on the stage axis (-1 left … 1 right; 0 the center). */
  x?: number
  /**: the crossing under way (state `roam`), or null. */
  travel?: RigTravel | null
  /**: when the last travel ended (ms), so the next roam waits its full `afterMs`. */
  travelEndedAt?: number
}

export const initialRigClock: RigClock = { state: 'idle', startedAt: 0, oneShot: null, oneShotUntil: 0, lastChangeAt: 0, dozing: false, prior: null, x: 0, travel: null, travelEndedAt: 0 }

const TOOL_RIG_STATE: Partial<Record<ToolActivityKind, RigState>> = {
  working: 'working',
  running: 'working',
  editing: 'working',
  testing: 'working',
  home: 'working',
  searching: 'thinking',
  asking: 'thinking',
}

function runningToolState(input: RigInput): RigState | null {
  if (input.outcome !== 'running' || !input.activity) return null
  return TOOL_RIG_STATE[input.activity] ?? null
}

/** The live state for one input, before one-shots and sleep. */
export function liveRigState(input: RigInput): RigState {
  if (input.phase === 'asleep') return 'sleeping'
  return runningToolState(input) ?? (input.phase === 'thinking' ? 'thinking' : 'idle')
}

function sameInput(a: RigInput, b: RigInput): boolean {
  return a.phase === b.phase && a.activity === b.activity && a.outcome === b.outcome
}

function roseTo<T>(prev: T, next: T, target: T): boolean {
  return next === target && prev !== target
}

function toolEdgeOneShot(prior: RigInput, next: RigInput): RigOneShot | null {
  if (roseTo(prior.outcome, next.outcome, 'error')) return 'error'
  if (roseTo(prior.activity, next.activity, 'approval_wait')) return 'notification'
  if (roseTo(prior.outcome, next.outcome, 'success')) return 'attention'
  return null
}

function wakeOneShot(wasAsleep: boolean, phase: string): RigOneShot | null {
  return wasAsleep && phase !== 'asleep' ? 'waking' : null
}

/** The one-shot an input change fires, if any (the highest priority wins). */
function firedOneShot(prior: RigInput | null, next: RigInput, wasAsleep: boolean): RigOneShot | null {
  if (!prior) return wakeOneShot(true, next.phase)
  return toolEdgeOneShot(prior, next) ?? wakeOneShot(wasAsleep, next.phase)
}

function finiteOr(value: number | undefined, fallback: number): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : fallback
}

function positiveFinite(value: number | undefined): number {
  return typeof value === 'number' && Number.isFinite(value) && value > 0 ? value : 0
}

function clampAxis(value: number | undefined, fallback = 0): number {
  return typeof value === 'number' && Number.isFinite(value) ? Math.min(1, Math.max(-1, value)) : fallback
}

function travelSpan(travel: RigTravel, nowMs: number): number | null {
  if (!Number.isFinite(nowMs) || !Number.isFinite(travel.startedAt) || !Number.isFinite(travel.until)) return null
  return travel.until - travel.startedAt
}

function travelProgress(travel: RigTravel, nowMs: number): number {
  const span = travelSpan(travel, nowMs)
  if (span === null) return 0
  return span > 0 ? Math.min(1, Math.max(0, (nowMs - travel.startedAt) / span)) : 1
}

/**: where a travel stands at `nowMs` (linear from `from` to `to`). */
function travelX(travel: RigTravel, nowMs: number): number {
  const from = clampAxis(travel.from, 0)
  const to = clampAxis(travel.to, from)
  return from + (to - from) * travelProgress(travel, nowMs)
}

function validRoam(roam: RigRoam | undefined): RigRoam | null {
  if (!roam) return null
  return positiveFinite(roam.afterMs) > 0 && positiveFinite(roam.unitMs) > 0 ? roam : null
}

/**: when the next roam is due on an idle rig (0: it never roams). */
export function rigRoamDueAt(clock: RigClock, options: Pick<RigOptions, 'roam'>): number {
  const roam = validRoam(options.roam)
  if (!roam) return 0
  const base = Math.max(finiteOr(clock.lastChangeAt, 0), finiteOr(clock.travelEndedAt, 0))
  const due = base + roam.afterMs
  return Number.isFinite(due) ? due : 0
}

/**
 * Where the rig stands on the stage axis (-1 left … 1 right) and
 * which way it faces: -1 (mirrored) only while it travels left, as Clawd
 * mirrors a roam that faces right. Pure.
 */
export function rigTravelAt(clock: RigClock, nowMs: number): { x: number; facing: 1 | -1 } {
  const travel = clock.travel
  if (!travel) return { x: clampAxis(clock.x, 0), facing: 1 }
  return { x: travelX(travel, nowMs), facing: travel.to < travel.from ? -1 : 1 }
}

function shouldEndTravel(travel: RigTravel, nowMs: number, settledIdle: boolean): boolean {
  if (!settledIdle) return true
  const span = travelSpan(travel, nowMs)
  return span === null || nowMs >= travel.until || nowMs < travel.startedAt
}

function settleTravel(
  clock: RigClock,
  nowMs: number,
  settledIdle: boolean,
): { x: number; travel: RigTravel | null; travelEndedAt: number } {
  const travelEndedAt = Math.min(finiteOr(clock.travelEndedAt, 0), nowMs)
  if (clock.travel && shouldEndTravel(clock.travel, nowMs, settledIdle)) {
    return { x: travelX(clock.travel, nowMs), travel: null, travelEndedAt: nowMs }
  }
  return { x: clampAxis(clock.x, 0), travel: clock.travel ?? null, travelEndedAt }
}

function beginTravel(x: number, nowMs: number, unitMs: number): RigTravel | null {
  const to = x <= 0 ? 1 : -1
  const until = nowMs + Math.abs(to - x) * unitMs
  return Number.isFinite(until) ? { from: x, to, startedAt: nowMs, until } : null
}

function maybeStartTravel(
  clock: RigClock,
  x: number,
  travelEndedAt: number,
  nowMs: number,
  settledIdle: boolean,
  options: RigOptions,
): RigTravel | null {
  if (!settledIdle) return null
  const due = rigRoamDueAt({ ...clock, travelEndedAt }, options)
  return due > 0 && nowMs >= due ? beginTravel(x, nowMs, options.roam!.unitMs) : null
}

/** The travel after this step: ended (where it stands) on a change, a one-shot or its end; started when a roam is due. */
function stepTravel(
  clock: RigClock,
  nowMs: number,
  settledIdle: boolean,
  options: RigOptions,
): Pick<RigClock, 'x' | 'travel' | 'travelEndedAt'> {
  const settled = settleTravel(clock, nowMs, settledIdle)
  const travel = settled.travel ?? maybeStartTravel(clock, settled.x, settled.travelEndedAt, nowMs, settledIdle, options)
  return { x: settled.x, travel, travelEndedAt: settled.travelEndedAt }
}

function oneShotDuration(options: RigOptions, shot: RigOneShot): number {
  const table = isPlainObject(options.oneShotMs) ? options.oneShotMs : null
  const raw = table ? ownProp(table, shot) : undefined
  return typeof raw === 'number' ? positiveFinite(raw) : 0
}

function isOneShotActive(until: number, nowMs: number, startedAt: number): boolean {
  return Number.isFinite(until) && nowMs < until && nowMs >= startedAt
}

function expireOneShot(
  clock: RigClock,
  nowMs: number,
  startedAt: number,
): { oneShot: RigOneShot | null; oneShotUntil: number } {
  if (clock.oneShot && isOneShotActive(clock.oneShotUntil, nowMs, startedAt)) {
    return { oneShot: clock.oneShot, oneShotUntil: clock.oneShotUntil }
  }
  return { oneShot: null, oneShotUntil: 0 }
}

function canPreemptOneShot(current: RigOneShot | null, next: RigOneShot): boolean {
  return current === null || ONE_SHOT_PRIORITY[next] >= ONE_SHOT_PRIORITY[current]
}

function nextOneShotUntil(nowMs: number, durationMs: number): number | null {
  if (durationMs <= 0) return null
  const until = nowMs + durationMs
  return Number.isFinite(until) ? until : null
}

function maybeStartOneShot(
  active: { oneShot: RigOneShot | null; oneShotUntil: number },
  startedAt: number,
  fired: RigOneShot | null,
  nowMs: number,
  options: RigOptions,
): { oneShot: RigOneShot | null; oneShotUntil: number; startedAt: number } {
  if (!fired || !canPreemptOneShot(active.oneShot, fired)) return { ...active, startedAt }
  const until = nextOneShotUntil(nowMs, oneShotDuration(options, fired))
  return until !== null ? { oneShot: fired, oneShotUntil: until, startedAt: nowMs } : { ...active, startedAt }
}

function resolveOneShot(
  clock: RigClock,
  input: RigInput,
  nowMs: number,
  changed: boolean,
  options: RigOptions,
): { oneShot: RigOneShot | null; oneShotUntil: number; startedAt: number } {
  const startedAt = finiteOr(clock.startedAt, nowMs)
  const active = expireOneShot(clock, nowMs, startedAt)
  const wasAsleep = clock.dozing || clock.prior?.phase === 'asleep'
  const fired = changed ? firedOneShot(clock.prior, input, wasAsleep) : null
  return maybeStartOneShot(active, startedAt, fired, nowMs, options)
}

function isInputChanged(prior: RigInput | null, input: RigInput): boolean {
  return !prior || !sameInput(prior, input)
}

function anchorLastChange(clock: RigClock, nowMs: number, changed: boolean): number {
  if (changed) return nowMs
  return Math.min(finiteOr(clock.lastChangeAt, nowMs), nowMs)
}

function isIdleLive(oneShot: RigOneShot | null, changed: boolean, input: RigInput): boolean {
  return !oneShot && !changed && liveRigState(input) === 'idle'
}

function shouldDoze(
  clock: RigClock,
  idleLive: boolean,
  lastChangeAt: number,
  nowMs: number,
  options: RigOptions,
): boolean {
  if (!idleLive) return false
  if (clock.dozing) return true
  const sleepAfterMs = positiveFinite(options.sleepAfterMs)
  return sleepAfterMs > 0 && nowMs - lastChangeAt >= sleepAfterMs
}

function resolveRigState(
  oneShot: RigOneShot | null,
  dozing: boolean,
  travel: RigTravel | null,
  input: RigInput,
): RigState {
  if (oneShot) return oneShot
  if (dozing) return 'sleeping'
  return travel ? 'roam' : liveRigState(input)
}

function pickStartedAt(clock: RigClock, state: RigState, shotStartedAt: number, nowMs: number): number {
  return state !== clock.state && shotStartedAt === clock.startedAt ? nowMs : shotStartedAt
}

/** One step: the input now and the clock, in; the state to draw, out. Pure. */
export function stepRigClock(clock: RigClock, input: RigInput, nowMs: number, options: RigOptions): RigClock {
  if (!Number.isFinite(nowMs)) return clock
  const changed = isInputChanged(clock.prior, input)
  const lastChangeAt = anchorLastChange(clock, nowMs, changed)
  const shot = resolveOneShot(clock, input, nowMs, changed, options)
  const idleLive = isIdleLive(shot.oneShot, changed, input)
  const dozing = shouldDoze(clock, idleLive, lastChangeAt, nowMs, options)
  const travel = stepTravel({ ...clock, lastChangeAt }, nowMs, idleLive && !dozing, options)
  const state = resolveRigState(shot.oneShot, dozing, travel.travel ?? null, input)
  const startedAt = pickStartedAt(clock, state, shot.startedAt, nowMs)
  return { state, startedAt, oneShot: shot.oneShot, oneShotUntil: shot.oneShotUntil, lastChangeAt, dozing, prior: input, ...travel }
}

const LIKELY_ONE_SHOT: Partial<Record<RigState, RigOneShot>> = {
  working: 'attention',
  thinking: 'attention',
  idle: 'notification',
  roam: 'notification',
}

/**
 * The one-shot most likely to play next from a
 * drawn state, so a renderer can fetch (and decode) its clip while the page
 * is idle: a working or thinking rig most often ends in attention (the
 * completion pose); an idle or roaming rig is most often interrupted by a
 * notification (an approval wait). Null when nothing is likely (asleep, or a
 * one-shot already playing). Pure.
 */
export function likelyOneShot(state: RigState): RigOneShot | null {
  return LIKELY_ONE_SHOT[state] ?? null
}

/** The most a speaking rig lifts (px, whole pixels) at a fully open mouth. */
export const RIG_BOB_MAX_PX = 3

function clampUnit(value: number): number {
  return Number.isFinite(value) ? Math.min(1, Math.max(0, value)) : 0
}

/**
 * While the rig has no talking clip, speaking reads
 * as a small body bob: the rig lifts by the played audio's mouth opening
 * (Client Core's played-path mouth, 0..1), in whole pixels up to
 * `RIG_BOB_MAX_PX`. Only while speaking and the live state is idle (a working
 * or thinking clip carries its own motion); 0 under reduced motion and for a
 * level that is not a number. Pure.
 */
export function rigSpeakingBob(input: RigInput, mouthOpen: number, reducedMotion: boolean): number {
  if (reducedMotion || input.phase !== 'speaking' || liveRigState(input) !== 'idle') return 0
  return Math.round(clampUnit(mouthOpen) * RIG_BOB_MAX_PX)
}
