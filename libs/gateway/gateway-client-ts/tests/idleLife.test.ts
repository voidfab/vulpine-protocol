import { describe, expect, test } from 'bun:test'

import {
  initialIdleLife,
  seededRng,
  stepIdleLife,
  type IdleLifeInput,
  type IdleLifeState,
} from '../src/presentation'

// idle life for every face — random blinks, an idle gaze that
// turns and comes back, breath and sway, timer beats, and the reply's mood
// held through playback. Seeded, so ten simulated minutes replay exactly.

const STEP = 33
const base: IdleLifeInput = { phase: 'idle', mood: 'neutral', outputLevel: 0, inputLevel: 0, reducedMotion: false, playing: false }

function simulate(
  ms: number,
  inputAt: (t: number) => IdleLifeInput,
  seed = 7,
  start = 0,
  state: IdleLifeState = initialIdleLife(start),
) {
  const rng = seededRng(seed)
  const frames = []
  for (let t = start; t <= start + ms; t += STEP) {
    const out = stepIdleLife(state, inputAt(t), t, rng)
    state = out.state
    frames.push({ t, life: out.life, state })
  }
  return { frames, state }
}

describe('idle life', () => {
  test('blinks come every 2-6 s and never within 1.15 s of each other, for ten minutes', () => {
    for (const seed of [1, 7, 42]) {
      // a reply now and then gives the prosodic-pause blinks a chance too
      const { frames } = simulate(600_000, (t) => {
        const speaking = t % 20_000 < 8_000
        return { ...base, phase: speaking ? 'speaking' : 'listening', playing: speaking, outputLevel: speaking && t % 900 < 600 ? 0.5 : 0 }
      }, seed)
      const starts: number[] = []
      let last = -1
      for (const f of frames) {
        if (f.state.lastBlinkAt !== last && f.state.lastBlinkAt >= 0) {
          starts.push(f.state.lastBlinkAt)
          last = f.state.lastBlinkAt
        }
      }
      expect(starts.length).toBeGreaterThan(100)
      for (let i = 1; i < starts.length; i += 1) {
        const gap = starts[i] - starts[i - 1]
        expect(gap).toBeGreaterThanOrEqual(2000)
        expect(gap).toBeLessThanOrEqual(6000 + STEP)
      }
      const peak = Math.max(...frames.map((f) => f.life.blink))
      expect(peak).toBeGreaterThan(0.9)
      expect(Math.min(...frames.map((f) => f.life.blink))).toBe(0)
    }
  })

  test('the idle gaze turns, holds, and is back at centre before the next turn', () => {
    const { frames } = simulate(600_000, () => ({ ...base, phase: 'listening' }))
    let turns = 0
    for (let i = 1; i < frames.length; i += 1) {
      const prev = frames[i - 1].state.gazeStage
      const now = frames[i].state.gazeStage
      if (prev === 'rest' && now === 'turn') {
        turns += 1
        const g = frames[i - 1].life.gaze
        expect(Math.hypot(g.x, g.y)).toBeLessThan(0.05)
      }
    }
    expect(turns).toBeGreaterThan(30)
    const reach = Math.max(...frames.map((f) => Math.abs(f.life.gaze.x)))
    expect(reach).toBeGreaterThan(0.2)
  })

  test('deep thinking arrives after 5 s of thinking, not before', () => {
    const { frames } = simulate(9000, () => ({ ...base, phase: 'thinking' }))
    for (const f of frames) {
      if (f.t < 5000) expect(f.life.beat).not.toBe('deep_thinking')
      if (f.t >= 5000 + STEP) expect(f.life.beat).toBe('deep_thinking')
    }
    // thinking looks away
    expect(Math.hypot(frames[frames.length - 1].life.gaze.x, frames[frames.length - 1].life.gaze.y)).toBeGreaterThan(0.2)
  })

  test('done is held for 3 s after a reply ends', () => {
    const end = 4000
    const { frames } = simulate(9000, (t) => (t < end ? { ...base, phase: 'speaking', playing: true, outputLevel: 0.4 } : { ...base, phase: 'listening' }))
    for (const f of frames) {
      if (f.t >= end && f.t < end + 3000) expect(f.life.beat).toBe('done')
      if (f.t >= end + 3000 + STEP) expect(f.life.beat).not.toBe('done')
    }
  })

  test('the mood holds through playback, is gone 1.5 s after it ends, and at once on cancel', () => {
    const end = 5000
    const { frames } = simulate(8000, (t) => (t < end ? { ...base, phase: 'speaking', mood: 'tender', playing: true, outputLevel: 0.4 } : { ...base, phase: 'listening', mood: 'tender' }))
    for (const f of frames) {
      if (f.t >= 400 && f.t < end) expect(f.life.moodWeight).toBe(1)
      if (f.t >= end + 1500) expect(f.life.moodWeight).toBe(0)
    }
    const playing = simulate(2000, () => ({ ...base, phase: 'speaking', mood: 'tender', playing: true, outputLevel: 0.4 }))
    const cancelled = stepIdleLife(playing.state, { ...base, phase: 'interrupted', mood: 'tender', cancelled: true }, 2033, seededRng(1))
    expect(cancelled.life.moodWeight).toBe(0)
    // a neutral reply never tints
    const neutral = simulate(3000, () => ({ ...base, phase: 'speaking', playing: true }))
    expect(Math.max(...neutral.frames.map((f) => f.life.moodWeight))).toBe(0)
  })

  test('reduced motion is constant zeros', () => {
    const { frames } = simulate(60_000, (t) => ({ ...base, reducedMotion: true, phase: t % 10_000 < 6000 ? 'thinking' : 'speaking', playing: t % 10_000 >= 6000, mood: 'tender', outputLevel: 0.5 }))
    for (const f of frames) {
      expect(f.life).toEqual({ blink: 0, gaze: { x: 0, y: 0 }, breath: 0, sway: 0, moodWeight: 0, beat: null })
    }
  })

  test('the same seed replays the same life', () => {
    const a = simulate(30_000, () => ({ ...base, phase: 'listening' }), 5).frames.map((f) => f.life.blink)
    const b = simulate(30_000, () => ({ ...base, phase: 'listening' }), 5).frames.map((f) => f.life.blink)
    expect(a).toEqual(b)
  })
})
