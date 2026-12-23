/**
 * Idle life for every face. A pure, seeded reducer over the
 * presence a skin already has (phase, mood, levels, playback) and the clock:
 *
 * - a random blink every 2–6 s with a 150–240 ms lid curve, pulled forward to
 *   a pause in the reply's speech but never sooner than 2 s after the last;
 * - an idle gaze on a spring: rest 5–14 s, turn, hold 0.6–1.8 s, come back;
 *   thinking looks away and comes back when it ends;
 * - breath and a slow sway;
 * - timer beats: deep thinking after 5 s, done held 3 s after a reply, a
 *   fidget every 7 s at rest;
 * - the reply's mood crossfaded in over 250 ms, held through playback, eased
 *   out 0.5–1.25 s after playback ends, dropped at once on a cancel;
 * - reduced motion: everything is zero.
 *
 * The idle gaze is adapted from idleGaze.ts of
 * https://github.com/shinshin86/chrome-on-aituber
 * (Copyright (c) 2026 Yuki Shindo, MIT) and changed: a seeded reducer, on a
 * spring. Ideas only, no code: mochi's slow
 * breath and sway (MIT).
 */

export type IdleBeat = 'deep_thinking' | 'done' | 'fidget' | null

export type IdleLife = {
  /** 0 open … 1 shut, along the lid curve. */
  blink: number
  /** -1..1 each way; x right, y up. */
  gaze: { x: number; y: number }
  /** -1..1, one breath every 3–4 s. */
  breath: number
  /** -0.5..0.5, a slow sway. */
  sway: number
  /** 0 neutral … 1 the reply's mood fully shown. */
  moodWeight: number
  beat: IdleBeat
}

export type IdleLifeInput = {
  phase: string
  mood: string
  outputLevel: number
  inputLevel: number
  reducedMotion: boolean
  /** The reply's audio is playing now. */
  playing: boolean
  /** The operator cancelled the reply. */
  cancelled?: boolean
}

export type GazeStage = 'rest' | 'turn' | 'hold' | 'return' | 'away'

export type IdleLifeState = {
  lastNow: number
  nextBlinkAt: number
  lastBlinkAt: number
  blinkMs: number
  gaze: { x: number; y: number; vx: number; vy: number }
  gazeTarget: { x: number; y: number }
  gazeStage: GazeStage
  gazeUntil: number
  phase: string
  phaseSince: number
  speaking: boolean
  doneUntil: number
  loud: boolean
  moodWeight: number
  playbackEndedAt: number | null
}

export const STILL_LIFE: IdleLife = { blink: 0, gaze: { x: 0, y: 0 }, breath: 0, sway: 0, moodWeight: 0, beat: null }

const BLINK_MIN_MS = 2000
const BLINK_MAX_MS = 6000
const GAZE_REST_MS: [number, number] = [5000, 14000]
const GAZE_HOLD_MS: [number, number] = [600, 1800]
const DEEP_THINKING_MS = 5000
const DONE_HOLD_MS = 3000
const FIDGET_EVERY_MS = 7000
const FIDGET_MS = 400
const MOOD_IN_MS = 250
const MOOD_HOLD_MS = 500
const MOOD_OUT_MS = 750
const SPRING_K = 40
const SPRING_C = 2 * Math.sqrt(SPRING_K)

/** mulberry32: a small seeded generator, so a face's life replays exactly. */
export function seededRng(seed: number): () => number {
  let a = seed >>> 0
  return () => {
    a = (a + 0x6d2b79f5) >>> 0
    let t = a
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

export function initialIdleLife(nowMs: number): IdleLifeState {
  const t = Number.isFinite(nowMs) ? nowMs : 0
  return {
    lastNow: t,
    nextBlinkAt: -1,
    lastBlinkAt: -1,
    blinkMs: 180,
    gaze: { x: 0, y: 0, vx: 0, vy: 0 },
    gazeTarget: { x: 0, y: 0 },
    gazeStage: 'rest',
    gazeUntil: -1,
    phase: 'idle',
    phaseSince: t,
    speaking: false,
    doneUntil: -1,
    loud: false,
    moodWeight: 0,
    playbackEndedAt: null,
  }
}

const safeUnit = (rng: () => number): number => {
  const value = rng()
  return Number.isFinite(value) ? Math.min(1 - Number.EPSILON, Math.max(0, value)) : 0.5
}
const between = (rng: () => number, [lo, hi]: [number, number]) => lo + safeUnit(rng) * (hi - lo)
const clamp01 = (v: number) => (!Number.isFinite(v) ? 0 : Math.min(1, Math.max(0, v)))
const clampSym = (v: number, bound: number) => (!Number.isFinite(v) ? 0 : Math.min(bound, Math.max(-bound, v)))
const positiveOr = (v: number, fallback: number) => (Number.isFinite(v) && v > 0 ? v : fallback)

function sanitizeIdleState(prior: IdleLifeState, nowMs: number): IdleLifeState {
  return {
    ...prior,
    gaze: {
      x: clampSym(prior.gaze.x, 1),
      y: clampSym(prior.gaze.y, 1),
      vx: clampSym(prior.gaze.vx, 100),
      vy: clampSym(prior.gaze.vy, 100),
    },
    gazeTarget: { x: clampSym(prior.gazeTarget.x, 1), y: clampSym(prior.gazeTarget.y, 1) },
    blinkMs: positiveOr(prior.blinkMs, 180),
    moodWeight: clamp01(prior.moodWeight),
    phaseSince: Number.isFinite(prior.phaseSince) ? prior.phaseSince : nowMs,
  }
}

function updatePhaseSince(s: IdleLifeState, phase: string, nowMs: number): void {
  if (phase === s.phase) return
  s.phase = phase
  s.phaseSince = nowMs
}

function shouldClearDone(speaking: boolean, cancelled: boolean, doneUntil: number, nowMs: number): boolean {
  return speaking || cancelled || doneUntil - nowMs > DONE_HOLD_MS
}

function isNaturalSpeechEnd(wasSpeaking: boolean, speaking: boolean, cancelled: boolean): boolean {
  return wasSpeaking && !speaking && !cancelled
}

function updateDoneDeadline(s: IdleLifeState, speaking: boolean, cancelled: boolean, nowMs: number): void {
  if (isNaturalSpeechEnd(s.speaking, speaking, cancelled)) s.doneUntil = nowMs + DONE_HOLD_MS
  if (shouldClearDone(speaking, cancelled, s.doneUntil, nowMs)) s.doneUntil = -1
}

function stepPhaseAndDone(s: IdleLifeState, input: IdleLifeInput, cancelled: boolean, nowMs: number): boolean {
  updatePhaseSince(s, input.phase, nowMs)
  const speaking = input.playing || input.phase === 'speaking'
  updateDoneDeadline(s, speaking, cancelled, nowMs)
  s.speaking = speaking
  return speaking
}

function needsSchedule(deadline: number, nowMs: number, maxSpan: number): boolean {
  return !Number.isFinite(deadline) || deadline < 0 || deadline - nowMs > maxSpan
}

function updateLoudFlag(s: IdleLifeState, outputLevel: number): void {
  if (outputLevel >= 0.15) s.loud = true
  else if (outputLevel < 0.05) s.loud = false
}

function detectSpeechPause(s: IdleLifeState, playing: boolean, rawLevel: number): boolean {
  const outputLevel = Number.isFinite(rawLevel) ? rawLevel : 0
  const pause = playing && s.loud && outputLevel < 0.05
  updateLoudFlag(s, outputLevel)
  return pause
}

function hasValidTimestamp(ts: number): boolean {
  return Number.isFinite(ts) && ts >= 0
}

function computeBlinkLid(lastBlinkAt: number, blinkMs: number, nowMs: number): number {
  if (!hasValidTimestamp(lastBlinkAt)) return 0
  const lid = (nowMs - lastBlinkAt) / blinkMs
  return lid >= 0 && lid < 1 ? clamp01(Math.sin(Math.PI * lid)) : 0
}

function shouldTriggerBlink(s: IdleLifeState, pause: boolean, nowMs: number): boolean {
  if (nowMs >= s.nextBlinkAt) return true
  const sinceBlink = hasValidTimestamp(s.lastBlinkAt) ? nowMs - s.lastBlinkAt : Infinity
  return pause && sinceBlink >= BLINK_MIN_MS
}

function stepBlink(s: IdleLifeState, input: IdleLifeInput, nowMs: number, rng: () => number): number {
  if (needsSchedule(s.nextBlinkAt, nowMs, BLINK_MAX_MS)) {
    s.nextBlinkAt = nowMs + between(rng, [BLINK_MIN_MS, BLINK_MAX_MS])
  }
  const pause = detectSpeechPause(s, input.playing, input.outputLevel)
  if (shouldTriggerBlink(s, pause, nowMs)) {
    s.lastBlinkAt = nowMs
    s.blinkMs = 150 + safeUnit(rng) * 90
    s.nextBlinkAt = nowMs + between(rng, [BLINK_MIN_MS, BLINK_MAX_MS])
  }
  return computeBlinkLid(s.lastBlinkAt, s.blinkMs, nowMs)
}

function enterGazeAway(s: IdleLifeState, rng: () => number): void {
  s.gazeStage = 'away'
  s.gazeTarget = { x: safeUnit(rng) < 0.5 ? -0.5 : 0.5, y: 0.3 }
}

function exitGazeAway(s: IdleLifeState): void {
  if (s.gazeStage !== 'away') return
  s.gazeStage = 'return'
  s.gazeTarget = { x: 0, y: 0 }
}

function stepGazeThinking(s: IdleLifeState, thinking: boolean, rng: () => number): void {
  if (thinking) {
    if (s.gazeStage !== 'away') enterGazeAway(s, rng)
    return
  }
  exitGazeAway(s)
}

function stepGazeRest(s: IdleLifeState, nowMs: number, rng: () => number): void {
  if (needsSchedule(s.gazeUntil, nowMs, GAZE_REST_MS[1])) {
    s.gazeUntil = nowMs + between(rng, GAZE_REST_MS)
  }
  if (nowMs >= s.gazeUntil) {
    s.gazeStage = 'turn'
    s.gazeTarget = { x: (safeUnit(rng) * 2 - 1) * 0.6, y: (safeUnit(rng) * 2 - 1) * 0.3 }
  }
}

function stepGazeReturn(s: IdleLifeState, off: number, still: boolean, nowMs: number, rng: () => number): void {
  if (s.gazeStage !== 'return' || off >= 0.02 || !still) return
  s.gazeStage = 'rest'
  s.gazeUntil = nowMs + between(rng, GAZE_REST_MS)
}

function stepGazeReturnOrHold(s: IdleLifeState, off: number, still: boolean, nowMs: number, rng: () => number): void {
  if (s.gazeStage === 'hold' && nowMs >= s.gazeUntil) {
    s.gazeStage = 'return'
    s.gazeTarget = { x: 0, y: 0 }
    return
  }
  stepGazeReturn(s, off, still, nowMs, rng)
}

function stepGazeStage(s: IdleLifeState, thinking: boolean, nowMs: number, rng: () => number): void {
  stepGazeThinking(s, thinking, rng)
  const off = Math.hypot(s.gaze.x - s.gazeTarget.x, s.gaze.y - s.gazeTarget.y)
  const still = Math.hypot(s.gaze.vx, s.gaze.vy) < 0.05
  if (s.gazeStage === 'rest') {
    stepGazeRest(s, nowMs, rng)
  } else if (s.gazeStage === 'turn' && off < 0.05) {
    s.gazeStage = 'hold'
    s.gazeUntil = nowMs + between(rng, GAZE_HOLD_MS)
  } else {
    stepGazeReturnOrHold(s, off, still, nowMs, rng)
  }
}

function stepGazeSpring(s: IdleLifeState, dtMs: number): void {
  const dt = dtMs / 1000
  const ax = SPRING_K * (s.gazeTarget.x - s.gaze.x) - SPRING_C * s.gaze.vx
  s.gaze.vx = clampSym(s.gaze.vx + ax * dt, 100)
  s.gaze.x = clampSym(s.gaze.x + s.gaze.vx * dt, 1)
  const ay = SPRING_K * (s.gazeTarget.y - s.gaze.y) - SPRING_C * s.gaze.vy
  s.gaze.vy = clampSym(s.gaze.vy + ay * dt, 100)
  s.gaze.y = clampSym(s.gaze.y + s.gaze.vy * dt, 1)
}

function decayMoodWeight(s: IdleLifeState, dtMs: number, nowMs: number): void {
  if (s.playbackEndedAt === null || !Number.isFinite(s.playbackEndedAt)) {
    s.moodWeight = clamp01(s.moodWeight - dtMs / MOOD_OUT_MS)
    return
  }
  if (nowMs - s.playbackEndedAt >= MOOD_HOLD_MS) {
    s.moodWeight = clamp01(s.moodWeight - dtMs / MOOD_OUT_MS)
  }
}

function didPlaybackJustEnd(s: IdleLifeState, priorSpeaking: boolean): boolean {
  return !s.speaking && priorSpeaking && s.playbackEndedAt === null
}

function trackPlaybackEnd(s: IdleLifeState, priorSpeaking: boolean, playing: boolean, nowMs: number): void {
  if (playing) s.playbackEndedAt = null
  else if (didPlaybackJustEnd(s, priorSpeaking)) s.playbackEndedAt = nowMs
}

function isMoodTinted(mood: string, cancelled: boolean): boolean {
  return !cancelled && mood !== '' && mood !== 'neutral'
}

function stepMoodWeight(
  s: IdleLifeState,
  priorSpeaking: boolean,
  input: IdleLifeInput,
  cancelled: boolean,
  dtMs: number,
  nowMs: number,
): void {
  trackPlaybackEnd(s, priorSpeaking, input.playing, nowMs)
  if (!isMoodTinted(input.mood, cancelled)) {
    s.moodWeight = 0
    s.playbackEndedAt = null
    return
  }
  if (input.playing) s.moodWeight = clamp01(s.moodWeight + dtMs / MOOD_IN_MS)
  else decayMoodWeight(s, dtMs, nowMs)
}

function isFidgetBeat(phase: string, inPhase: number): boolean {
  if (phase !== 'idle' && phase !== 'listening') return false
  return inPhase >= FIDGET_EVERY_MS && inPhase % FIDGET_EVERY_MS < FIDGET_MS
}

function isDoneBeat(doneUntil: number, nowMs: number): boolean {
  return Number.isFinite(doneUntil) && nowMs < doneUntil
}

function isDeepThinking(thinking: boolean, inPhase: number): boolean {
  return thinking && inPhase >= DEEP_THINKING_MS
}

function computeIdleBeat(s: IdleLifeState, phase: string, thinking: boolean, nowMs: number): IdleBeat {
  const inPhase = Math.max(0, nowMs - s.phaseSince)
  if (isDeepThinking(thinking, inPhase)) return 'deep_thinking'
  if (isDoneBeat(s.doneUntil, nowMs)) return 'done'
  return isFidgetBeat(phase, inPhase) ? 'fidget' : null
}

function buildIdleLife(s: IdleLifeState, blink: number, speaking: boolean, beat: IdleBeat, nowMs: number): IdleLife {
  const breathPeriod = speaking ? 3200 : 4000
  return {
    blink,
    gaze: { x: s.gaze.x, y: s.gaze.y },
    breath: Math.sin((2 * Math.PI * (nowMs % breathPeriod)) / breathPeriod),
    sway: 0.5 * Math.sin((2 * Math.PI * (nowMs % 9000)) / 9000 + 1.3),
    moodWeight: s.moodWeight,
    beat,
  }
}

function stepClockDelta(priorLastNow: number, nowMs: number): number {
  const priorNow = Number.isFinite(priorLastNow) ? priorLastNow : nowMs
  return Math.max(0, Math.min(100, nowMs - priorNow))
}

function isCancelledInput(input: IdleLifeInput): boolean {
  return input.cancelled === true || input.phase === 'interrupted'
}

export function stepIdleLife(
  prior: IdleLifeState,
  input: IdleLifeInput,
  nowMs: number,
  rng: () => number,
): { life: IdleLife; state: IdleLifeState } {
  if (!Number.isFinite(nowMs)) return { life: STILL_LIFE, state: prior }
  const s = sanitizeIdleState(prior, nowMs)
  const dtMs = stepClockDelta(prior.lastNow, nowMs)
  s.lastNow = nowMs
  const cancelled = isCancelledInput(input)
  const speaking = stepPhaseAndDone(s, input, cancelled, nowMs)
  const blink = stepBlink(s, input, nowMs, rng)
  const thinking = input.phase === 'thinking'
  stepGazeStage(s, thinking, nowMs, rng)
  stepGazeSpring(s, dtMs)
  stepMoodWeight(s, prior.speaking, input, cancelled, dtMs, nowMs)
  const beat = computeIdleBeat(s, input.phase, thinking, nowMs)
  return { life: input.reducedMotion ? STILL_LIFE : buildIdleLife(s, blink, speaking, beat, nowMs), state: s }
}
