/**
 * The mouth from the PLAYED audio, for every skin's face. Pure:
 * one analysis frame (time domain + magnitude spectrum) and the prior state
 * in, the reading and the next state out. No Web Audio here — Client Core's
 * `StreamingAudioPlayer.getMouth()` feeds it from its playback analyser.
 *
 * - open 0..1: the RMS of the newest 33 ms of the frame (one poll's worth), in
 *   dB below a decaying peak (so a quiet reply still moves the mouth), above
 *   an adaptive noise floor: 3 dB under the peak is fully open, 18 dB under is
 *   shut. It follows each syllable within a poll both ways; the face's frame
 *   hold is the smoothing. Tuned on vulpine's own played TTS voice, measured
 *   in the web frontend. The decaying-peak envelope is adapted from lipsync.js of
 *   https://github.com/HoshiyoShiro/yume
 *   (Copyright (c) 2026 Hoshy, MIT) and changed: decibels, a noise floor and
 *   the timing. Ideas only from other projects
 *   (wawa-lipsync, aiavatarkit, Meuxe; MIT or Apache-2.0).
 * - form 0..1: round (0) to wide (1), from Kokoro-Engine's band ratio — the
 *   1500–4000 Hz band's energy against the 200–800 Hz band's, in dB, mapped
 *   from FORM_ROUND_DB (round) to FORM_WIDE_DB (wide) and smoothed per poll.
 *   A low second formant (oo: 300 + 800 Hz) leaves the high band empty and
 *   reads round; a high one (ee: 300 + 2300 Hz) reads wide. It holds through
 *   silence and reports 0.5 (neutral) while the mouth is shut. No face draws
 *   it yet (no art): it is the value a round/wide mouth frame would follow.
 * - viseme: an optional five-vowel label for faces that have the frames.
 */
import FFT from 'fft.js'

export type Viseme = 'aa' | 'ih' | 'ou' | 'ee' | 'oh'

export type MouthReading = { open: number; form: number; viseme: Viseme | null }

export type MouthEstimatorState = { open: number; form: number; peak: number; floor: number }

/** Form while the mouth is shut: neither round nor wide. */
export const NEUTRAL_FORM = 0.5

export const CLOSED_MOUTH: MouthReading = { open: 0, form: NEUTRAL_FORM, viseme: null }

// replay (2026-09-25): at 0.5 / 0.15 the mouth took ~370 ms to
// shut after speech and never closed between syllables; now it opens on the
// first voiced poll and nearly shuts on the first quiet one.
const ATTACK = 1
const RELEASE = 0.9
const FORM_RATE = 0.4
const PEAK_DECAY = 0.95 // per 33 ms poll: a loud line stops dominating in about half a second
const RMS_WINDOW_S = 0.033 // the newest poll interval of the frame, not the analyser's whole 43 ms
const OPEN_TOP_DB = -3 // this far under the peak or louder: fully open
const OPEN_SHUT_DB = -18 // this far under the peak or quieter: shut (a syllable break, a stop closure)
const MIN_PEAK = 0.02
const GATE = 0.005 // RMS below this is silence
const FLOOR_RISE = 0.0005
const SNAP_SHUT = 0.02
const FORM_LOW_HZ: [number, number] = [200, 800]
const FORM_HIGH_HZ: [number, number] = [1500, 4000]
// high band vs low band, in dB: a back vowel's second formant sits in the low
// band (-30 dB or less above it), a front vowel's in the high band (near 0 dB)
const FORM_ROUND_DB = -30
const FORM_WIDE_DB = -6

export function initialMouthState(): MouthEstimatorState {
  return { open: 0, form: NEUTRAL_FORM, peak: MIN_PEAK, floor: 0 }
}

const clamp = (v: number, lo: number, hi: number) => (!Number.isFinite(v) ? lo : Math.min(hi, Math.max(lo, v)))

/** RMS of the newest `RMS_WINDOW_S` of the frame (the analyser frame is oldest-first). */
function rmsOf(frame: Float32Array, sampleRate: number): number {
  if (frame.length === 0 || !Number.isFinite(sampleRate) || sampleRate <= 0) return 0
  const n = Math.min(frame.length, Math.max(1, Math.round(RMS_WINDOW_S * sampleRate)))
  let sum = 0
  for (let i = frame.length - n; i < frame.length; i += 1) {
    const sample = frame[i]
    if (!Number.isFinite(sample)) return 0
    sum += sample * sample
  }
  const rms = Math.sqrt(sum / n)
  return Number.isFinite(rms) ? rms : 0
}

/** Power of `spectrum` inside [lo, hi] Hz. */
function bandPower(spectrum: Float32Array, sampleRate: number, [loHz, hiHz]: [number, number]): number {
  if (spectrum.length === 0 || !Number.isFinite(sampleRate) || sampleRate <= 0) return 0
  const binHz = sampleRate / (2 * spectrum.length)
  if (!Number.isFinite(binHz) || binHz <= 0) return 0
  const lo = Math.max(1, Math.floor(loHz / binHz))
  const hi = Math.min(spectrum.length - 1, Math.ceil(hiHz / binHz))
  let power = 0
  for (let i = lo; i <= hi; i += 1) {
    const mag = spectrum[i]
    if (Number.isFinite(mag)) power += mag * mag
  }
  return Number.isFinite(power) ? power : 0
}

/** The round..wide target 0..1 from the band ratio, or null when the low band is empty. */
function formTarget(spectrum: Float32Array, sampleRate: number): number | null {
  const low = bandPower(spectrum, sampleRate, FORM_LOW_HZ)
  if (!Number.isFinite(low) || low <= 0) return null
  const high = bandPower(spectrum, sampleRate, FORM_HIGH_HZ)
  if (!Number.isFinite(high)) return null
  const db = 10 * Math.log10(Math.max(high, low * 1e-12) / low)
  return Number.isFinite(db) ? clamp((db - FORM_ROUND_DB) / (FORM_WIDE_DB - FORM_ROUND_DB), 0, 1) : null
}

export function visemeFor(open: number, form: number): Viseme | null {
  if (!Number.isFinite(open) || open < 0.1) return null
  const f = Number.isFinite(form) ? form : NEUTRAL_FORM
  if (f < 0.3) return 'ou'
  if (f < 0.45) return 'oh'
  if (f > 0.75) return 'ee'
  if (f > 0.575) return 'ih'
  return 'aa'
}

/**
 * One analysis frame. `spectrum` is linear magnitudes, bin i at
 * i · sampleRate / (2 · spectrum.length) Hz (an AnalyserNode's dB converted
 * with 10^(dB/20), or `magnitudeSpectrum(frame)`).
 */
export function estimateMouth(
  frame: Float32Array,
  spectrum: Float32Array,
  sampleRate: number,
  prior: MouthEstimatorState,
): { reading: MouthReading; state: MouthEstimatorState } {
  const safePrior = prior && typeof prior === 'object' ? prior : initialMouthState()
  const priorOpen = clamp(safePrior.open, 0, 1)
  const priorForm = Number.isFinite(safePrior.form) ? clamp(safePrior.form, 0, 1) : NEUTRAL_FORM
  const priorPeak = Number.isFinite(safePrior.peak) && safePrior.peak >= MIN_PEAK ? safePrior.peak : MIN_PEAK
  const priorFloor = Number.isFinite(safePrior.floor) && safePrior.floor >= 0 ? safePrior.floor : 0
  const rms = rmsOf(frame, sampleRate)
  const floor = rms < priorFloor ? rms : priorFloor + (rms - priorFloor) * FLOOR_RISE
  const gate = Math.max(GATE, floor * 2)
  const peak = Math.max(rms, priorPeak * PEAK_DECAY, MIN_PEAK)
  const target = rms <= gate ? 0 : clamp((20 * Math.log10(rms / peak) - OPEN_SHUT_DB) / (OPEN_TOP_DB - OPEN_SHUT_DB), 0, 1)
  let open = clamp(priorOpen + (target - priorOpen) * (target > priorOpen ? ATTACK : RELEASE), 0, 1)
  if (target === 0 && open < SNAP_SHUT) open = 0
  let form = priorForm
  if (target > 0) {
    const f = formTarget(spectrum, sampleRate)
    if (f !== null) form = clamp(form + (f - form) * FORM_RATE, 0, 1)
  }
  const state = { open, form, peak, floor }
  return { reading: { open, form: open > 0 ? form : NEUTRAL_FORM, viseme: visemeFor(open, form) }, state }
}

// Mouth shapes with hysteresis: 0 closed, 1 half, 2 open. A shape moves up
// only past its threshold plus the band and down only below it minus the
// band, so a level jittering around a threshold never flickers the face.
const SHAPE_THRESHOLDS = [0.15, 0.45] as const
const SHAPE_BAND = 0.05

export type MouthShape = 0 | 1 | 2

export function mouthShape(open: number, prior: MouthShape): MouthShape {
  let shape: number = prior === 0 || prior === 1 || prior === 2 ? prior : 0
  if (!Number.isFinite(open)) return /* SAFETY: runtime contract guarantees narrowed type at this boundary */ shape as MouthShape
  while (shape < 2 && open >= SHAPE_THRESHOLDS[shape] + SHAPE_BAND) shape += 1
  while (shape > 0 && open < SHAPE_THRESHOLDS[shape - 1] - SHAPE_BAND) shape -= 1
  return /* SAFETY: host runtime global matches expected environment contract */ shape as MouthShape
}

/** Hann-windowed magnitude spectrum of a power-of-two frame (length / 2 bins). */
export function magnitudeSpectrum(frame: Float32Array): Float32Array {
  const n = frame.length
  if (n < 2 || (n & (n - 1)) !== 0) return new Float32Array(0)
  const fft = new FFT(n)
  const input = Array.from<number>({ length: n })
  for (let i = 0; i < n; i += 1) {
    const sample = Number.isFinite(frame[i]) ? frame[i] : 0
    input[i] = sample * (0.5 - 0.5 * Math.cos((2 * Math.PI * i) / (n - 1)))
  }
  const out = /* SAFETY: runtime contract guarantees narrowed type at this boundary */ fft.createComplexArray() as number[]
  fft.realTransform(out, input)
  const mags = new Float32Array(n / 2)
  for (let i = 0; i < n / 2; i += 1) mags[i] = Math.hypot(out[2 * i], out[2 * i + 1])
  return mags
}
