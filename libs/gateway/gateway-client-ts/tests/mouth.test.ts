import { describe, expect, test } from 'bun:test'

import {
  estimateMouth,
  initialMouthState,
  magnitudeSpectrum,
  mouthShape,
  type MouthEstimatorState,
} from '../src/presentation'

// the mouth follows the PLAYED audio — how open (the newest
// 33 ms in dB under a decaying peak) and its form (round to
// wide, from where the voice's energy sits). Synthetic PCM stands in for the
// playback AnalyserNode.

const RATE = 24_000
const FRAME = 2048

function tone(freqs: number[], amplitude: number, offset = 0): Float32Array {
  const out = new Float32Array(FRAME)
  for (let i = 0; i < FRAME; i += 1) {
    let v = 0
    for (const f of freqs) v += Math.sin((2 * Math.PI * f * (i + offset)) / RATE)
    out[i] = (amplitude * v) / freqs.length
  }
  return out
}

function run(frames: Float32Array[], state: MouthEstimatorState = initialMouthState()) {
  const readings = []
  for (const frame of frames) {
    const out = estimateMouth(frame, magnitudeSpectrum(frame), RATE, state)
    state = out.state
    readings.push(out.reading)
  }
  return { readings, state }
}

const repeat = (n: number, make: (i: number) => Float32Array) => Array.from({ length: n }, (_, i) => make(i))

describe('the mouth estimator', () => {
  test('silence keeps the mouth shut', () => {
    const { readings } = run(repeat(30, () => new Float32Array(FRAME)))
    for (const r of readings) {
      expect(r.open).toBe(0)
      expect(r.viseme).toBeNull()
    }
  })

  test('an open vowel (700 + 1200 Hz) opens past half', () => {
    const { readings } = run(repeat(20, (i) => tone([700, 1200], 0.4, i * FRAME)))
    const last = readings[readings.length - 1]
    expect(last.open).toBeGreaterThan(0.5)
    expect(last.viseme).not.toBeNull()
  })

  // form 0..1 (round .. wide): the 1500–4000 Hz band's energy against the
  // 200–800 Hz band's (Kokoro-Engine's band ratio). A low second formant
  // leaves the high band empty; a high one fills it.
  test('a round vowel (oo: 300 + 800 Hz) reads round', () => {
    const { readings } = run(repeat(20, (i) => tone([300, 800], 0.4, i * FRAME)))
    const last = readings[readings.length - 1]
    expect(last.open).toBeGreaterThan(0.3)
    expect(last.form).toBeLessThan(0.3)
    expect(last.viseme).toBe('ou')
  })

  test('a wide vowel (ee: 300 + 2300 Hz) reads wide', () => {
    const { readings } = run(repeat(20, (i) => tone([300, 2300], 0.4, i * FRAME)))
    const last = readings[readings.length - 1]
    expect(last.open).toBeGreaterThan(0.3)
    expect(last.form).toBeGreaterThan(0.7)
    expect(last.viseme).toBe('ee')
  })

  test('form stays inside 0..1, moves smoothly between vowels and rests at 0.5 when the mouth shuts', () => {
    const round = run(repeat(20, (i) => tone([300, 800], 0.4, i * FRAME)))
    const wide = run(repeat(6, (i) => tone([300, 2300], 0.4, i * FRAME)), round.state).readings
    for (const r of [...round.readings, ...wide]) {
      expect(r.form).toBeGreaterThanOrEqual(0)
      expect(r.form).toBeLessThanOrEqual(1)
    }
    // smoothed: the first wide poll does not jump all the way
    expect(wide[0].form).toBeLessThan(0.7)
    expect(wide[wide.length - 1].form).toBeGreaterThan(wide[0].form)
    const shut = run(repeat(3, () => new Float32Array(FRAME)), round.state).readings
    expect(shut[shut.length - 1].form).toBe(0.5)
  })

  test('the mouth follows a syllable within one poll each way, so the face can flap per syllable', () => {
    // replay:
    // the old slow release (0.15 a poll) held the mouth open ~370 ms after
    // speech and through every syllable break; the frame hold is the smoothing now.
    const voiced = repeat(10, (i) => tone([700, 1200], 0.4, i * FRAME))
    const up = run(voiced)
    expect(up.readings[0].open).toBeGreaterThan(0.5)
    const down = run(repeat(3, () => new Float32Array(FRAME)), up.state).readings
    expect(down[0].open).toBeLessThan(0.15)
    expect(down[1].open).toBe(0)
  })

  test('a dip 18 dB under the recent peak shuts the mouth mid-phrase within two polls (a stop closure, a syllable break)', () => {
    const loud = run(repeat(5, (i) => tone([700, 1200], 0.4, i * FRAME))).state
    const dip = run(repeat(2, (i) => tone([700, 1200], 0.4 / 8, i * FRAME)), loud).readings // -18 dB
    expect(mouthShape(dip[0].open, 2)).toBeLessThan(2)
    expect(mouthShape(dip[1].open, mouthShape(dip[0].open, 2))).toBe(0)
    const shallow = run([tone([700, 1200], 0.4 / 2, 0)], loud).readings[0] // -6 dB: still open
    expect(shallow.open).toBeGreaterThan(0.45)
  })

  test('a quiet stretch after loud speech still opens the mouth (the peak decays)', () => {
    const loud = run(repeat(10, (i) => tone([700, 1200], 0.8, i * FRAME))).state
    const quiet = run(repeat(120, (i) => tone([700, 1200], 0.15, i * FRAME)), loud).readings
    expect(quiet[quiet.length - 1].open).toBeGreaterThan(0.5)
  })

  test('a plosive burst opens briefly and closes again', () => {
    // the burst is the newest audio in the frame: the estimator reads the last poll's 33 ms
    const burst = new Float32Array(FRAME)
    for (let i = FRAME - 400; i < FRAME; i += 1) burst[i] = (Math.random() * 2 - 1) * 0.6
    const { readings } = run([burst, ...repeat(25, () => new Float32Array(FRAME))])
    expect(readings[0].open).toBeGreaterThan(0)
    expect(readings[readings.length - 1].open).toBe(0)
  })
})

describe('mouth shape with hysteresis', () => {
  test('a level jittering ±0.02 around a threshold never flips the shape', () => {
    for (const threshold of [0.15, 0.45]) {
      for (const start of [0, 1, 2] as const) {
        let shape = mouthShape(threshold, start)
        const settled = shape
        for (let i = 0; i < 50; i += 1) {
          shape = mouthShape(threshold + (i % 2 ? 0.02 : -0.02), shape)
          expect(shape).toBe(settled)
        }
      }
    }
  })

  test('closed, half and open follow a clear level', () => {
    expect(mouthShape(0, 2)).toBe(0)
    expect(mouthShape(0.3, 0)).toBe(1)
    expect(mouthShape(0.9, 0)).toBe(2)
    expect(mouthShape(0.3, 2)).toBe(1)
  })
})
