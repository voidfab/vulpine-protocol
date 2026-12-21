import { describe, expect, test } from 'bun:test'

import { RIG_BOB_MAX_PX, rigSpeakingBob, type RigInput } from '../src/presentation'

// vulpi v2 has no talking clip, so speaking reads as
// a small body bob on the played audio's mouth opening.

const speaking: RigInput = { phase: 'speaking', activity: null, outcome: null }

describe('rigSpeakingBob: the body bob while the rig speaks', () => {
  test('lifts by the mouth opening, in whole pixels, up to the maximum', () => {
    expect(rigSpeakingBob(speaking, 0, false)).toBe(0)
    expect(rigSpeakingBob(speaking, 0.5, false)).toBe(Math.round(0.5 * RIG_BOB_MAX_PX))
    expect(rigSpeakingBob(speaking, 1, false)).toBe(RIG_BOB_MAX_PX)
    for (const open of [0.1, 0.33, 0.77]) expect(Number.isInteger(rigSpeakingBob(speaking, open, false))).toBe(true)
  })

  test('clamps the opening and reads a non-number as closed', () => {
    expect(rigSpeakingBob(speaking, 7, false)).toBe(RIG_BOB_MAX_PX)
    expect(rigSpeakingBob(speaking, -2, false)).toBe(0)
    expect(rigSpeakingBob(speaking, Number.NaN, false)).toBe(0)
    expect(rigSpeakingBob(speaking, Number.POSITIVE_INFINITY, false)).toBe(0)
  })

  test('only while speaking with the idle clip: not idle, thinking, or a tool that works', () => {
    expect(rigSpeakingBob({ phase: 'idle', activity: null, outcome: null }, 1, false)).toBe(0)
    expect(rigSpeakingBob({ phase: 'thinking', activity: null, outcome: null }, 1, false)).toBe(0)
    expect(rigSpeakingBob({ phase: 'speaking', activity: 'editing', outcome: 'running' }, 1, false)).toBe(0)
    expect(rigSpeakingBob({ phase: 'speaking', activity: 'searching', outcome: 'running' }, 1, false)).toBe(0)
    // a finished tool no longer holds the working clip: the idle clip speaks
    expect(rigSpeakingBob({ phase: 'speaking', activity: 'editing', outcome: 'success' }, 1, false)).toBe(RIG_BOB_MAX_PX)
  })

  test('never under reduced motion', () => {
    expect(rigSpeakingBob(speaking, 1, true)).toBe(0)
  })
})
