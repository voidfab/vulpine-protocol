/**
 * The pitch of the PLAYED reply, for the sand orb (the Chladni figure follows it). Pure: the
 * playback analyser's time-domain frame in (the one `getMouth` reads), a fundamental in Hz or null out. No Web
 * Audio, no allocation beyond a short decimated copy, and it runs on the page's poll, never on the audio thread.
 *
 * YIN (de Cheveigne and Kawahara, 2002; an algorithm, written here): the difference function over the newest
 * 256 to 512 decimated samples, its cumulative-mean normalisation, the first dip under 0.15 taken down to its floor (so a
 * vowel whose second harmonic is the loudest still reads its fundamental), a parabola through the three points around
 * it. A frame under the RMS gate, or with no dip under 0.35, is null: unvoiced, noise or silence. The frame is first
 * averaged down toward 12 kHz, which costs a few hundred thousand multiply-adds a poll (well under a millisecond).
 */

/** The lowest and highest fundamental the estimate reports, Hz (a speaking voice and its high end). */
export const PITCH_MIN_HZ = 70
export const PITCH_MAX_HZ = 1000
const TARGET_RATE = 12_000
const WINDOW = 512
/** The fewest samples (decimated) a difference is summed over: about three periods of the lowest pitch. */
const MIN_WINDOW = 256
const DIP = 0.15
const VOICED = 0.35
const GATE = 0.01

/** The newest samples of `frame` averaged down by `step`, `count` of them, or null when the frame is silent. */
function decimated(frame: Float32Array, step: number, count: number): Float32Array | null {
  if (count <= 0) return null
  const x = new Float32Array(count)
  const from = frame.length - count * step
  if (from < 0) return null
  let energy = 0
  for (let i = 0; i < count; i += 1) {
    let sum = 0
    for (let k = 0; k < step; k += 1) {
      const sample = frame[from + i * step + k]
      if (!Number.isFinite(sample)) return null
      sum += sample
    }
    x[i] = sum / step
    energy += x[i] * x[i]
  }
  return !Number.isFinite(energy) || Math.sqrt(energy / count) < GATE ? null : x
}

/** The cumulative mean normalised difference of `x` over lags 1..maxTau, summed over `window` samples. */
function normalisedDifference(x: Float32Array, window: number, maxTau: number): Float32Array {
  const d = new Float32Array(maxTau + 1)
  let running = 0
  for (let tau = 1; tau <= maxTau; tau += 1) {
    let sum = 0
    for (let j = 0; j < window; j += 1) {
      const diff = x[j] - x[j + tau]
      sum += diff * diff
    }
    running += sum
    d[tau] = running > 0 ? (sum * tau) / running : 1
  }
  return d
}

/** The lag of the first dip under DIP (taken down to its floor), else the lowest lag if voiced enough, else -1. */
function pickLag(d: Float32Array, minTau: number, maxTau: number): number {
  let low = minTau
  for (let tau = minTau; tau < maxTau; tau += 1) {
    if (d[tau] < DIP) {
      let at = tau
      while (at + 1 < maxTau && d[at + 1] < d[at]) at += 1
      return at
    }
    if (d[tau] < d[low]) low = tau
  }
  return d[low] < VOICED ? low : -1
}

/** The fundamental (Hz) in the newest samples of `frame` (mono, -1..1) at `sampleRate`, or null. */
export function estimatePitch(frame: Float32Array, sampleRate: number): number | null {
  if (!Number.isFinite(sampleRate) || sampleRate <= 0) return null
  const step = Math.max(1, Math.floor(sampleRate / TARGET_RATE))
  const rate = sampleRate / step
  const maxTau = Math.min(WINDOW, Math.floor(rate / PITCH_MIN_HZ))
  const minTau = Math.max(2, Math.floor(rate / PITCH_MAX_HZ))
  const window = Math.min(WINDOW, Math.floor(frame.length / step) - maxTau - 1)
  if (window < MIN_WINDOW || maxTau <= minTau) return null
  const x = decimated(frame, step, window + maxTau + 1)
  if (!x) return null
  const d = normalisedDifference(x, window, maxTau)
  const best = pickLag(d, minTau, maxTau)
  if (best < 0) return null
  let tau = best
  if (best > 1 && best < maxTau) {
    const bend = d[best - 1] - 2 * d[best] + d[best + 1]
    if (Number.isFinite(bend) && bend > 0) tau = best + (d[best - 1] - d[best + 1]) / (2 * bend)
  }
  const hz = tau > 0 ? rate / tau : Number.NaN
  return Number.isFinite(hz) && hz >= PITCH_MIN_HZ * 0.95 && hz <= PITCH_MAX_HZ * 1.05 ? hz : null
}
