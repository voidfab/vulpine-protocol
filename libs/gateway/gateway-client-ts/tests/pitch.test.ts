import { describe, expect, test } from 'bun:test'

import { estimatePitch } from '../src/presentation'

// the pitch of the PLAYED reply, read off the playback analyser's time-domain frame (the one
// getMouth reads), so the sand orb's figure follows Vulpine's own voice. Synthetic PCM stands in for the analyser:
// a gliding tone and a voiced vowel whose fundamental is weak (the octave trap).

const FRAME = 2048

function glide(rate: number, from: number, to: number, start: number): Float32Array {
  const out = new Float32Array(FRAME)
  const total = rate * 3
  let phase = 0
  for (let i = 0; i < start + FRAME; i += 1) {
    phase += (2 * Math.PI * (from + ((to - from) * i) / total)) / rate
    if (i >= start) out[i - start] = 0.4 * Math.sin(phase)
  }
  return out
}

function vowel(rate: number, f0: number): Float32Array {
  const out = new Float32Array(FRAME)
  let seed = 7
  for (let i = 0; i < FRAME; i += 1) {
    const t = i / rate
    let s = 0
    for (let h = 1; h <= 20; h += 1) {
      const f = f0 * h
      const gain = Math.exp(-(((f - 700) / 400) ** 2)) + 0.6 * Math.exp(-(((f - 1200) / 500) ** 2))
      s += ((h === 1 ? Math.max(gain, 0.05) * 0.2 : gain) * Math.sin(2 * Math.PI * f * t)) / Math.sqrt(h)
    }
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0
    out[i] = 0.15 * s + 0.004 * (seed / 2 ** 32 - 0.5)
  }
  return out
}

describe('estimatePitch', () => {
  for (const rate of [24_000, 44_100, 48_000]) {
    test(`follows a gliding tone within 4% at ${rate} Hz`, () => {
      for (const start of [0, rate / 4, rate / 2, rate]) {
        // the estimate is the pitch around the middle of what it read, a window of about 30 ms ending at the frame's end
        const want = 100 + (700 * (start + FRAME - 0.03 * rate)) / (rate * 3)
        const got = estimatePitch(glide(rate, 100, 800, start), rate)
        if (got === null) throw new Error(`no pitch at ${start}`)
        expect(Math.abs(got - want) / want).toBeLessThan(0.04)
      }
    })

    test(`reads a voiced vowel's fundamental, not a harmonic, at ${rate} Hz`, () => {
      for (const f0 of [110, 140, 190, 260]) {
        const got = estimatePitch(vowel(rate, f0), rate)
        if (got === null) throw new Error(`no pitch for ${f0}`)
        expect(Math.abs(got - f0) / f0).toBeLessThan(0.02)
      }
    })
  }

  test('silence, a hum under the gate and noise have no pitch', () => {
    expect(estimatePitch(new Float32Array(FRAME), 48_000)).toBeNull()
    expect(estimatePitch(new Float32Array(FRAME).fill(0.0005), 48_000)).toBeNull()
    const noise = new Float32Array(FRAME)
    let seed = 1
    for (let i = 0; i < FRAME; i += 1) {
      seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0
      noise[i] = 0.3 * (seed / 2 ** 32 - 0.5) * 2
    }
    expect(estimatePitch(noise, 48_000)).toBeNull()
    expect(estimatePitch(new Float32Array(8).fill(0.3), 48_000)).toBeNull()
  })

  test('an estimate costs well under a millisecond, so a 20 ms hop adds nothing a face can feel', () => {
    const frame = vowel(48_000, 140)
    for (let i = 0; i < 200; i += 1) estimatePitch(frame, 48_000)
    const runs = 500
    const start = performance.now()
    for (let i = 0; i < runs; i += 1) estimatePitch(frame, 48_000)
    const each = (performance.now() - start) / runs
    // measured 2026-11-20 on a build host: 0.05 ms at 48 kHz, 0.08 ms at 24 kHz; the bound leaves room for a busy CI host
    expect(each).toBeLessThan(1)
  })
})
