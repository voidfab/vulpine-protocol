import { describe, expect, test } from 'bun:test'

import { BAND_COUNT, BAND_WINDOW, bandCentreHz, estimateBands } from '../src/presentation'

// the band tap of the PLAYED reply, read off the playback analyser's time-domain frame (the one
// getMouth and estimatePitch read), so the Spectrogram orb look draws Vulpine's own voice as a real spectrum. Synthetic
// PCM stands in for the analyser; nothing is played.

function tones(rate: number, hz: Array<[number, number]>): Float32Array {
  const out = new Float32Array(BAND_WINDOW)
  for (let i = 0; i < BAND_WINDOW; i += 1) {
    let s = 0
    for (const [f, a] of hz) s += a * Math.sin((2 * Math.PI * f * i) / rate)
    out[i] = s
  }
  return out
}

function bandOf(hz: number): number {
  let best = 0
  for (let i = 1; i < BAND_COUNT; i += 1) if (Math.abs(bandCentreHz(i) - hz) < Math.abs(bandCentreHz(best) - hz)) best = i
  return best
}

describe('estimateBands', () => {
  for (const rate of [24_000, 44_100, 48_000]) {
    test(`a two-tone signal lights the two matching bands at ${rate} Hz`, () => {
      const a = bandOf(440)
      const b = bandOf(2200)
      const got = estimateBands(tones(rate, [[bandCentreHz(a), 0.3], [bandCentreHz(b), 0.3]]), rate)
      if (got === null) throw new Error('no bands')
      expect(got.length).toBe(BAND_COUNT)
      got.forEach((v, i) => {
        if (i === a || i === b) expect(v).toBeGreaterThan(0.8)
        else expect(v).toBeLessThan(0.4) // a Hann skirt: a faint shoulder next door, never a band
      })
    })
  }

  test('a louder tone reads louder in its band', () => {
    const at = (amp: number) => estimateBands(tones(48_000, [[1000, amp]]), 48_000)![bandOf(1000)]
    const [quiet, mid, loud] = [at(0.003), at(0.03), at(0.3)]
    expect(quiet).toBeLessThan(mid)
    expect(mid).toBeLessThan(loud)
    expect(loud).toBeGreaterThan(0.9)
    expect(quiet).toBeLessThan(0.5)
  })

  test('a sweep walks up the bands', () => {
    let last = -1
    for (const hz of [120, 250, 500, 1000, 2000, 4000]) {
      const got = estimateBands(tones(48_000, [[hz, 0.3]]), 48_000)!
      const top = got.indexOf(Math.max(...got))
      expect(top).toBe(bandOf(hz))
      expect(top).toBeGreaterThan(last)
      last = top
    }
  })

  test('silence is zeros; a short frame or no rate is null; noise lights every band', () => {
    expect(Array.from(estimateBands(new Float32Array(BAND_WINDOW), 48_000)!)).toEqual(Array.from({ length: BAND_COUNT }, () => 0))
    expect(Array.from(estimateBands(new Float32Array(BAND_WINDOW).fill(0.0004), 48_000)!)).toEqual(Array.from({ length: BAND_COUNT }, () => 0))
    expect(estimateBands(new Float32Array(100).fill(0.3), 48_000)).toBeNull()
    expect(estimateBands(new Float32Array(BAND_WINDOW).fill(0.3), 0)).toBeNull()
    const noise = new Float32Array(BAND_WINDOW)
    let seed = 1
    for (let i = 0; i < BAND_WINDOW; i += 1) {
      seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0
      noise[i] = 0.3 * (seed / 2 ** 32 - 0.5) * 2
    }
    for (const v of estimateBands(noise, 48_000)!) expect(v).toBeGreaterThan(0.2)
  })

  test('a frame costs well under a millisecond, so a 40 ms hop adds nothing a face can feel', () => {
    const frame = tones(48_000, [[300, 0.2], [1700, 0.1]])
    for (let i = 0; i < 200; i += 1) estimateBands(frame, 48_000)
    const runs = 500
    const start = performance.now()
    for (let i = 0; i < runs; i += 1) estimateBands(frame, 48_000)
    const each = (performance.now() - start) / runs
    console.log(`estimateBands: ${each.toFixed(3)} ms a frame`)
    expect(each).toBeLessThan(1)
  })
})
