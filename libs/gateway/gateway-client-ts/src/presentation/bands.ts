/**
 * A band tap of the PLAYED reply, for the Spectrogram orb look. Pure: the playback analyser's
 * time-domain frame in (the one `getMouth` and `estimatePitch` read), 16 log-spaced band energies out, low band first,
 * each 0..1. No Web Audio and no allocation beyond a few short arrays; it runs on the page's poll, never on the audio
 * thread. The Rust twin is the GPUI library (the same algorithm, so a picture drawn there from a synthetic
 * clip is the picture this draws).
 *
 * One Hann-windowed FFT of the newest 2048 samples (a plain radix-2, written here), its power summed into the bands
 * from 80 Hz to 5 kHz (a band narrower than a bin reads its nearest bin), each band's amplitude in dBFS mapped onto 0..1
 * over -60..-6 dB (a full-scale sine reads 0 dB, and a sine at a band's centre lights that band alone). A silent frame is
 * all zeros; a frame shorter than the window is null.
 */

export const BAND_COUNT = 16
export const BAND_LOW_HZ = 80
export const BAND_HIGH_HZ = 5000
export const BAND_FLOOR_DB = -60
export const BAND_CEIL_DB = -6
export const BAND_WINDOW = 2048
const GATE = 0.001

/** The lower edge of band `i` (`i` = BAND_COUNT gives the top edge), Hz. */
export function bandEdgeHz(i: number): number {
  return BAND_LOW_HZ * (BAND_HIGH_HZ / BAND_LOW_HZ) ** (i / BAND_COUNT)
}

/** The geometric centre of band `i`, Hz. */
export function bandCentreHz(i: number): number {
  return Math.sqrt(bandEdgeHz(i) * bandEdgeHz(i + 1))
}

const hann = new Float64Array(BAND_WINDOW)
for (let i = 0; i < BAND_WINDOW; i += 1) hann[i] = 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / BAND_WINDOW)
// twiddles of the largest stage; a smaller stage strides through them
const twiddleRe = new Float64Array(BAND_WINDOW / 2)
const twiddleIm = new Float64Array(BAND_WINDOW / 2)
for (let k = 0; k < BAND_WINDOW / 2; k += 1) {
  twiddleRe[k] = Math.cos((-2 * Math.PI * k) / BAND_WINDOW)
  twiddleIm[k] = Math.sin((-2 * Math.PI * k) / BAND_WINDOW)
}
const bitReverse = new Uint16Array(BAND_WINDOW)
for (let i = 0, bits = Math.log2(BAND_WINDOW); i < BAND_WINDOW; i += 1) {
  let r = 0
  for (let b = 0; b < bits; b += 1) if (i & (1 << b)) r |= 1 << (bits - 1 - b)
  bitReverse[i] = r
}

function fft(re: Float64Array, im: Float64Array): void {
  const n = re.length
  for (let len = 2; len <= n; len <<= 1) {
    const half = len >> 1
    const stride = n / len
    for (let start = 0; start < n; start += len) {
      for (let k = 0; k < half; k += 1) {
        const a = start + k
        const b = a + half
        const wr = twiddleRe[k * stride]
        const wi = twiddleIm[k * stride]
        const tr = re[b] * wr - im[b] * wi
        const ti = re[b] * wi + im[b] * wr
        re[b] = re[a] - tr
        im[b] = im[a] - ti
        re[a] += tr
        im[a] += ti
      }
    }
  }
}

/** The 16 band energies (0..1, low band first) of the newest 2048 samples of `frame` at `sampleRate`: zeros when silent, null when the frame is short or the rate is no rate. */
export function estimateBands(frame: Float32Array, sampleRate: number): Float32Array | null {
  if (!Number.isFinite(sampleRate) || sampleRate <= 0 || frame.length < BAND_WINDOW) return null
  const binHz = sampleRate / BAND_WINDOW
  if (!Number.isFinite(binHz) || binHz <= 0) return null
  const from = frame.length - BAND_WINDOW
  let energy = 0
  for (let i = 0; i < BAND_WINDOW; i += 1) {
    const sample = frame[from + i]
    const safe = Number.isFinite(sample) ? sample : 0
    energy += safe * safe
  }
  const out = new Float32Array(BAND_COUNT)
  if (!Number.isFinite(energy) || Math.sqrt(energy / BAND_WINDOW) < GATE) return out
  const re = new Float64Array(BAND_WINDOW)
  const im = new Float64Array(BAND_WINDOW)
  for (let i = 0; i < BAND_WINDOW; i += 1) {
    const sample = frame[from + i]
    re[bitReverse[i]] = (Number.isFinite(sample) ? sample : 0) * hann[i]
  }
  fft(re, im)
  // a bin's amplitude for a bin-centred sine of amplitude A is A (Hann: the window sums to N/2); the two neighbours at
  // half amplitude make the power sum 1.5 A^2, divided out below
  const scale = (4 / BAND_WINDOW) ** 2
  const power = (k: number) => (re[k] * re[k] + im[k] * im[k]) * scale
  const top = BAND_WINDOW / 2 - 1
  for (let i = 0; i < BAND_COUNT; i += 1) {
    const first = Math.max(1, Math.ceil(bandEdgeHz(i) / binHz))
    const last = Math.min(top, Math.max(0, Math.ceil(bandEdgeHz(i + 1) / binHz) - 1))
    let sum = 0
    if (first <= last) for (let k = first; k <= last; k += 1) sum += power(k)
    else sum = power(Math.min(top, Math.max(1, Math.round(bandCentreHz(i) / binHz))))
    const db = Number.isFinite(sum) ? 10 * Math.log10(Math.max(sum / 1.5, 1e-12)) : BAND_FLOOR_DB
    out[i] = Number.isFinite(db) ? Math.min(1, Math.max(0, (db - BAND_FLOOR_DB) / (BAND_CEIL_DB - BAND_FLOOR_DB))) : 0
  }
  return out
}
