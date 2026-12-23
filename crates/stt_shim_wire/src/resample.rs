//! A streaming 24 kHz to 16 kHz resampler: one chunk at a time, the same samples whatever the chunking.
//!
//! A rational 2/3 polyphase FIR: up by 2 to 48 kHz, a Kaiser-windowed sinc low-pass, down by 3. Each 16 kHz sample is
//! one dot product over the most recent [`TAPS_PER_PHASE`] input samples, so the filter's history is all the state a
//! chunk edge needs, and the output does not depend on how the input was cut (the tests feed a sine one sample at a
//! time and in 80 ms frames and compare bit for bit). mynah-asr refuses `rate=` on its stream because its own
//! resampler is whole-buffer and keeps no history (its own docs say so); this is the streaming one it
//! leaves to the client.

/// The gateway's capture rate, the STT worker wire's one audio rate.
pub const INPUT_RATE_HZ: u32 = 24_000;

/// The rate the 16 kHz recognizers take (mynah-asr refuses any other on its stream).
pub const OUTPUT_RATE_HZ: u32 = 16_000;

/// Up by 2 to 48 kHz, then down by 3.
const UP: usize = 2;
const DOWN: usize = 3;

/// Input samples each output sample reads: 160 taps at 48 kHz are what a 1.6 kHz transition at 80 dB needs (Kaiser's
/// estimate). More taps sharpen the edge and add delay (each 2 taps add about 21 µs).
const TAPS_PER_PHASE: usize = 80;

/// The low-pass's cutoff at the 48 kHz stage: halfway through the 6.4 to 8 kHz transition, so little above the new
/// Nyquist (8 kHz) folds back and speech up to 6.4 kHz passes flat.
const CUTOFF_HZ: f64 = 7_200.0;

/// Kaiser beta for about 80 dB of stopband: 0.1102 * (80 - 8.7).
const KAISER_BETA: f64 = 7.857;

/// 24 kHz to 16 kHz, carrying its filter history across calls.
#[derive(Debug, Clone)]
pub struct Resampler24kTo16k {
    /// The prototype filter, `UP * TAPS_PER_PHASE` taps at 48 kHz; phase `p` is taps `p, p + UP, p + 2 UP, ...`, each
    /// phase scaled to sum to 1, so a constant input comes out unchanged.
    taps: Vec<f32>,
    /// The input, led by `TAPS_PER_PHASE - 1` zeros (the silence before the first sample), with the first `dropped`
    /// entries of that padded sequence already gone.
    history: Vec<f32>,
    dropped: usize,
    /// Input samples received so far.
    received: usize,
    /// Output samples produced so far.
    produced: usize,
}

impl Default for Resampler24kTo16k {
    fn default() -> Self {
        Self::new()
    }
}

impl Resampler24kTo16k {
    /// A resampler that has heard nothing yet (its history is silence).
    #[must_use]
    pub fn new() -> Self {
        Self {
            taps: prototype(),
            history: vec![0.0; TAPS_PER_PHASE - 1],
            dropped: 0,
            received: 0,
            produced: 0,
        }
    }

    /// Appends to `out` every 16 kHz sample `input` completes. Output `n` sits at 48 kHz index `3 n` and reads input up
    /// to index `floor(3 n / 2)`, so `k` input samples complete `ceil(2 k / 3)` outputs in all, whatever the chunking.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        self.history
            .extend(input.iter().map(|&s| if s.is_finite() { s } else { 0.0 }));
        self.received = self.received.saturating_add(input.len());
        loop {
            let Some(at) = self.produced.checked_mul(DOWN) else {
                break;
            };
            let (newest, phase) = (at / UP, at % UP);
            if newest >= self.received {
                break;
            }
            // In the padded sequence input `i` is at `i + TAPS_PER_PHASE - 1`; output `n` reads the window that ends at
            // its newest input and pairs input `newest - j` with tap `phase + UP j`.
            let Some(window_start) = newest.checked_sub(self.dropped) else {
                break;
            };
            let Some(window_end) = window_start.checked_add(TAPS_PER_PHASE) else {
                break;
            };
            if window_end > self.history.len() {
                break;
            }
            let window = &self.history[window_start..window_end];
            let sum: f32 = window
                .iter()
                .rev()
                .zip(self.taps[phase..].iter().step_by(UP))
                .map(|(sample, tap)| sample * tap)
                .sum();
            let clean = if sum.is_finite() {
                sum
            } else if sum.is_nan() {
                0.0
            } else {
                sum.signum() * f32::MAX
            };
            out.push(clean);
            self.produced = self.produced.saturating_add(1);
        }
        // The next output's window starts at padded index `floor(3 n / 2)`: everything before it is spent.
        let spent = self
            .produced
            .saturating_mul(DOWN)
            .wrapping_div(UP)
            .saturating_sub(self.dropped)
            .min(self.history.len());
        self.history.drain(..spent);
        self.dropped = self.dropped.saturating_add(spent);
        // Normalize counters by whole UP/DOWN cycles so streaming indefinitely never overflows.
        let cycles = (self.produced / UP).min(self.dropped / DOWN);
        if cycles > 0 {
            self.produced -= cycles * UP;
            self.dropped -= cycles * DOWN;
            self.received = self.received.saturating_sub(cycles * DOWN);
        }
    }

    /// The filter's constant delay, in seconds of audio: half its length at 48 kHz.
    #[must_use]
    pub fn delay_seconds() -> f64 {
        let length = f64::from(u32::try_from(UP * TAPS_PER_PHASE).unwrap_or(u32::MAX));
        (length - 1.0) / 2.0 / (f64::from(INPUT_RATE_HZ) * 2.0)
    }
}

/// The Kaiser-windowed sinc low-pass at 48 kHz, each polyphase branch scaled to unit gain.
fn prototype() -> Vec<f32> {
    let length = UP * TAPS_PER_PHASE;
    let rate = f64::from(INPUT_RATE_HZ) * 2.0;
    let center = (f64::from(u32::try_from(length).unwrap_or(u32::MAX)) - 1.0) / 2.0;
    let normalized_cutoff = 2.0 * CUTOFF_HZ / rate;
    let window_norm = bessel_i0(KAISER_BETA);
    let raw: Vec<f64> = (0..length)
        .map(|m| {
            let x = f64::from(u32::try_from(m).unwrap_or(u32::MAX)) - center;
            let arg = std::f64::consts::PI * normalized_cutoff * x;
            // The length is even, so the center falls between two taps and `x` is never 0.
            let sinc = arg.sin() / arg;
            let ratio = x / center;
            let window =
                bessel_i0(KAISER_BETA * (1.0 - ratio * ratio).max(0.0).sqrt()) / window_norm;
            sinc * window
        })
        .collect();
    let mut taps = vec![0.0_f32; length];
    for phase in 0..UP {
        let gain: f64 = raw.iter().skip(phase).step_by(UP).sum();
        for m in (phase..length).step_by(UP) {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "filter taps lie in -1..=1, well inside f32"
            )]
            let tap = (raw[m] / gain) as f32;
            taps[m] = tap;
        }
    }
    taps
}

/// The zeroth-order modified Bessel function of the first kind, by its power series (it converges fast for beta < 20).
fn bessel_i0(x: f64) -> f64 {
    let half = x / 2.0;
    let mut term = 1.0;
    let mut sum = 1.0;
    for k in 1..64_u32 {
        let k = f64::from(k);
        term *= (half / k) * (half / k);
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}
