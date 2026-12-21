import { describe, expect, test } from 'bun:test'

import {
  initialRigClock,
  liveRigState,
  RIG_SLEEP_AFTER_MS,
  stepRigClock,
  type RigClock,
  type RigInput,
  type RigOptions,
} from '../src/presentation'

// the whole-body rig's state (the owner's vulpi v2 clips) from the
// phase, the tool activity and the clock — live loops, one-shots, the doze.

const V2: RigOptions = { oneShotMs: { waking: 2200, attention: 3200, notification: 2400, error: 3600 }, sleepAfterMs: RIG_SLEEP_AFTER_MS }
const rest: RigInput = { phase: 'idle', activity: null, outcome: null }
const run = (activity: RigInput['activity'], outcome: RigInput['outcome'] = 'running', phase = 'thinking'): RigInput => ({ phase, activity, outcome })

/** Steps through [input, at] pairs from a bound, settled clock (the waking one-shot already over). */
function settled(at = 10_000): RigClock {
  const bound = stepRigClock(initialRigClock, rest, 0, V2)
  return stepRigClock(bound, rest, at, V2)
}

describe('liveRigState: the held state', () => {
  test('working, running, editing, testing and home tools show working', () => {
    for (const a of ['working', 'running', 'editing', 'testing', 'home'] as const) expect(liveRigState(run(a))).toBe('working')
  })
  test('searching and asking show thinking; so does the thinking phase with no tool', () => {
    expect(liveRigState(run('searching'))).toBe('thinking')
    expect(liveRigState(run('asking'))).toBe('thinking')
    expect(liveRigState({ phase: 'thinking', activity: null, outcome: null })).toBe('thinking')
  })
  test('speaking shows idle (v2 has no mouth clip); asleep shows sleeping; nothing shows idle', () => {
    expect(liveRigState({ phase: 'speaking', activity: null, outcome: null })).toBe('idle')
    expect(liveRigState({ phase: 'asleep', activity: null, outcome: null })).toBe('sleeping')
    expect(liveRigState(rest)).toBe('idle')
  })
  test('a finished tool (success or error tone) no longer holds working', () => {
    expect(liveRigState(run('editing', 'success', 'idle'))).toBe('idle')
  })
})

describe('stepRigClock: one-shots', () => {
  test('the first step (a bind) plays waking for its length, then idle', () => {
    const bound = stepRigClock(initialRigClock, rest, 1_000, V2)
    expect(bound).toMatchObject({ state: 'waking', oneShot: 'waking', oneShotUntil: 3_200, startedAt: 1_000 })
    expect(stepRigClock(bound, rest, 3_199, V2).state).toBe('waking')
    const after = stepRigClock(bound, rest, 3_200, V2)
    expect(after).toMatchObject({ state: 'idle', oneShot: null, oneShotUntil: 0, startedAt: 3_200 })
  })

  test('a tool success plays attention, then returns to the live state', () => {
    let c = stepRigClock(settled(), run('editing'), 20_000, V2)
    expect(c.state).toBe('working')
    c = stepRigClock(c, run('editing', 'success', 'thinking'), 21_000, V2)
    expect(c).toMatchObject({ state: 'attention', oneShotUntil: 24_200 })
    expect(stepRigClock(c, run('editing', 'success', 'thinking'), 24_200, V2).state).toBe('thinking')
  })

  test('a tool error plays error; an approval wait plays notification once, then idle while it holds', () => {
    expect(stepRigClock(settled(), run('running', 'error', 'idle'), 20_000, V2)).toMatchObject({ state: 'error', oneShotUntil: 23_600 })
    const wait = stepRigClock(settled(), run('approval_wait', 'running', 'idle'), 20_000, V2)
    expect(wait).toMatchObject({ state: 'notification', oneShotUntil: 22_400 })
    expect(stepRigClock(wait, run('approval_wait', 'running', 'idle'), 22_400, V2).state).toBe('idle')
  })

  test('a one-shot holds through a live change; only a higher priority one replaces it', () => {
    let c = stepRigClock(settled(), run('editing', 'success', 'idle'), 20_000, V2)
    expect(c.state).toBe('attention')
    c = stepRigClock(c, run('searching'), 20_500, V2)
    expect(c.state).toBe('attention')
    c = stepRigClock(c, run('searching', 'error'), 21_000, V2)
    expect(c).toMatchObject({ state: 'error', startedAt: 21_000, oneShotUntil: 24_600 })
    // a success during the error does not interrupt it
    c = stepRigClock(c, run('searching', 'success'), 21_500, V2)
    expect(c.state).toBe('error')
  })

  test('a one-shot with no clip is skipped: the live state shows at once', () => {
    const noShots: RigOptions = { oneShotMs: {} }
    expect(stepRigClock(initialRigClock, rest, 0, noShots).state).toBe('idle')
    expect(stepRigClock(initialRigClock, run('editing'), 0, noShots).state).toBe('working')
  })

  test('startedAt moves only when the drawn state changes or a one-shot restarts', () => {
    const c = stepRigClock(settled(), run('editing'), 20_000, V2)
    expect(c.startedAt).toBe(20_000)
    expect(stepRigClock(c, run('running'), 20_100, V2).startedAt).toBe(20_000)
  })
})

describe('stepRigClock: sleep', () => {
  test('idle with nothing changing dozes after sleepAfterMs, and the next change plays waking', () => {
    const quiet = settled(10_000)
    const lastChange = quiet.lastChangeAt
    expect(stepRigClock(quiet, rest, lastChange + RIG_SLEEP_AFTER_MS - 1, V2).state).toBe('idle')
    const dozing = stepRigClock(quiet, rest, lastChange + RIG_SLEEP_AFTER_MS, V2)
    expect(dozing).toMatchObject({ state: 'sleeping', dozing: true })
    expect(stepRigClock(dozing, rest, lastChange + RIG_SLEEP_AFTER_MS + 60_000, V2).state).toBe('sleeping')
    const woke = stepRigClock(dozing, { phase: 'listening', activity: null, outcome: null }, lastChange + RIG_SLEEP_AFTER_MS + 61_000, V2)
    expect(woke).toMatchObject({ state: 'waking', dozing: false })
  })

  test('a working rig never dozes; sleepAfterMs 0 never dozes', () => {
    const busy = stepRigClock(settled(), run('editing'), 20_000, V2)
    expect(stepRigClock(busy, run('editing'), 20_000 + RIG_SLEEP_AFTER_MS * 2, V2).state).toBe('working')
    const never: RigOptions = { ...V2, sleepAfterMs: 0 }
    const quiet = stepRigClock(stepRigClock(initialRigClock, rest, 0, never), rest, 10_000, never)
    expect(stepRigClock(quiet, rest, 10_000 + RIG_SLEEP_AFTER_MS * 10, never).state).toBe('idle')
  })

  test('the asleep phase shows sleeping, and leaving it plays waking', () => {
    const asleep = stepRigClock(settled(), { phase: 'asleep', activity: null, outcome: null }, 20_000, V2)
    expect(asleep.state).toBe('sleeping')
    expect(stepRigClock(asleep, { phase: 'listening', activity: null, outcome: null }, 30_000, V2).state).toBe('waking')
  })

  test('a bind into the asleep phase does not play waking', () => {
    expect(stepRigClock(initialRigClock, { phase: 'asleep', activity: null, outcome: null }, 0, V2).state).toBe('sleeping')
  })
})
