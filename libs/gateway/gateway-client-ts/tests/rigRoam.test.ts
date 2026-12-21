import { describe, expect, test } from 'bun:test'

import {
  initialRigClock,
  likelyOneShot,
  RIG_STATES,
  rigRoamDueAt,
  rigTravelAt,
  stepRigClock,
  type RigClock,
  type RigInput,
  type RigOptions,
} from '../src/presentation'

// (vulpi v4): roam is the travel pose. A rig with a roam clip that
// has stood idle crosses the stage on a -1 (left) … 1 (right) axis, mirrored
// while it travels left; the one-shot most likely next is named for a prefetch.

const V4: RigOptions = { oneShotMs: { attention: 3000, notification: 3000, error: 3000 }, sleepAfterMs: 300_000, roam: { afterMs: 45_000, unitMs: 2_000 } }
const rest: RigInput = { phase: 'idle', activity: null, outcome: null }

/** A bound clock (v4 has no waking clip: the bind shows idle) whose last change was at 0. */
function bound(): RigClock {
  return stepRigClock(initialRigClock, rest, 0, V4)
}

describe('roam: the travel pose', () => {
  test('roam is a rig state; a bind on a rig with no waking clip shows idle at once', () => {
    expect(RIG_STATES).toContain('roam')
    expect(bound()).toMatchObject({ state: 'idle', oneShot: null, x: 0, travel: null })
  })

  test('idle with nothing changing for afterMs, the rig crosses from the center to the right', () => {
    const c = bound()
    expect(stepRigClock(c, rest, 44_999, V4).state).toBe('idle')
    const going = stepRigClock(c, rest, 45_000, V4)
    expect(going).toMatchObject({ state: 'roam', startedAt: 45_000, travel: { from: 0, to: 1, startedAt: 45_000, until: 47_000 } })
    expect(rigTravelAt(going, 46_000)).toEqual({ x: 0.5, facing: 1 })
  })

  test('the travel ends where it was going; the rig rests there and the next roam crosses back, mirrored', () => {
    let c = stepRigClock(bound(), rest, 45_000, V4)
    c = stepRigClock(c, rest, 47_000, V4)
    expect(c).toMatchObject({ state: 'idle', x: 1, travel: null, travelEndedAt: 47_000 })
    expect(rigRoamDueAt(c, V4)).toBe(92_000)
    c = stepRigClock(c, rest, 92_000, V4)
    // a full crossing is two units
    expect(c).toMatchObject({ state: 'roam', travel: { from: 1, to: -1, until: 96_000 } })
    expect(rigTravelAt(c, 94_000)).toEqual({ x: 0, facing: -1 })
  })

  test('any input change ends a travel where it stands, and the live state draws', () => {
    const going = stepRigClock(bound(), rest, 45_000, V4)
    const stopped = stepRigClock(going, { phase: 'thinking', activity: null, outcome: null }, 46_000, V4)
    expect(stopped).toMatchObject({ state: 'thinking', travel: null, x: 0.5, travelEndedAt: 46_000 })
    expect(rigTravelAt(stopped, 50_000)).toEqual({ x: 0.5, facing: 1 })
  })

  test('a one-shot ends a travel; the doze ends one too', () => {
    const going = stepRigClock(bound(), rest, 45_000, V4)
    const done = stepRigClock(going, { phase: 'idle', activity: 'editing', outcome: 'success' }, 45_500, V4)
    expect(done).toMatchObject({ state: 'attention', travel: null })
    const late: RigOptions = { ...V4, sleepAfterMs: 46_000 }
    const roaming = stepRigClock(stepRigClock(initialRigClock, rest, 0, late), rest, 45_000, late)
    expect(roaming.state).toBe('roam')
    expect(stepRigClock(roaming, rest, 46_000, late)).toMatchObject({ state: 'sleeping', travel: null })
  })

  test('a rig with no roam never roams; a working rig never roams', () => {
    const noRoam: RigOptions = { ...V4, roam: undefined }
    const c = stepRigClock(initialRigClock, rest, 0, noRoam)
    expect(stepRigClock(c, rest, 200_000, noRoam).state).toBe('idle')
    expect(rigRoamDueAt(c, noRoam)).toBe(0)
    const busy = stepRigClock(bound(), { phase: 'thinking', activity: 'editing', outcome: 'running' }, 1_000, V4)
    expect(stepRigClock(busy, { phase: 'thinking', activity: 'editing', outcome: 'running' }, 100_000, V4).state).toBe('working')
  })

  test('an old clock with no travel fields reads as resting at the center', () => {
    const old: RigClock = { state: 'idle', startedAt: 0, oneShot: null, oneShotUntil: 0, lastChangeAt: 0, dozing: false, prior: rest }
    expect(rigTravelAt(old, 10)).toEqual({ x: 0, facing: 1 })
    expect(stepRigClock(old, rest, 45_000, V4).state).toBe('roam')
  })
})

describe('likelyOneShot: what to prefetch', () => {
  test('work ends in attention; idle and roam are interrupted by a notification; nothing else', () => {
    expect(likelyOneShot('working')).toBe('attention')
    expect(likelyOneShot('thinking')).toBe('attention')
    expect(likelyOneShot('idle')).toBe('notification')
    expect(likelyOneShot('roam')).toBe('notification')
    expect(likelyOneShot('sleeping')).toBeNull()
    expect(likelyOneShot('attention')).toBeNull()
  })
})
