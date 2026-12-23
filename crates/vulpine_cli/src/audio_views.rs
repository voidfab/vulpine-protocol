//! Clean-room audio views, spoken-span highlight mapping, word-timed caption cues,
//! library-shaped visual look descriptors, and FCPXML v1.11 NLE timeline serialization.

#[path = "audio_views_cues.rs"]
pub mod cues;
#[path = "audio_views_looks.rs"]
pub mod looks;
#[path = "audio_views_nle.rs"]
pub mod nle;

#[cfg(test)]
#[path = "audio_views_tests.rs"]
mod tests;

use std::f64::consts::PI;
use std::fmt;

use serde::{Deserialize, Serialize};

pub use cues::{
    build_timed_cues, emit_cues_json, emit_srt, emit_webvtt, format_srt_timestamp,
    format_vtt_timestamp, CueConfig, CueSegment, WordTiming,
};

pub use looks::{
    compute_route_map_wires, encode_srgb, ictcp_to_linear_rec2020, linear_rec2020_to_ictcp,
    linear_rec2020_to_rec709, linear_rec709_to_rec2020, pq_decode, pq_encode, tonemap_gt7_rgb,
    tonemap_gt7_srgb8, Gt7TonemapParams, HdrTonemapLookDescriptor, RollOffKind, RouteEdge,
    RouteMapLookDescriptor, RoutePoint, RouteWireGeometry, PQ_PEAK_NITS, WHITE_NITS,
};
pub use nle::{
    build_nle_timeline, escape_xml_attr, export_nle_edl, export_nle_fcpxml, export_nle_json,
    format_smpte_timecode, format_smpte_timecode_frames, format_smpte_timecode_rational,
    format_smpte_timecode_with_mode, path_to_file_uri, BakeTake, FrameRatePreset, MarkerKind,
    NleExportFormat, NleTimeline, NleTimelineOptions, Rational, TakeMarker, TimelineClip,
    TimelineMarker, FCPXML_VERSION,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioViewError(pub String);

impl AudioViewError {
    pub fn invalid(msg: impl Into<String>) -> Self {
        Self(msg.into())
    }
}

impl fmt::Display for AudioViewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for AudioViewError {}

pub(crate) fn require_finite(name: &str, value: f64) -> Result<f64, AudioViewError> {
    if !value.is_finite() {
        return Err(AudioViewError::invalid(format!(
            "{name} must be finite, got {value}"
        )));
    }
    Ok(value)
}

pub(crate) fn require_finite_min(
    name: &str,
    value: f64,
    minimum: f64,
    strict: bool,
) -> Result<f64, AudioViewError> {
    let v = require_finite(name, value)?;
    if strict && v <= minimum {
        return Err(AudioViewError::invalid(format!(
            "{name} must be > {minimum}, got {v}"
        )));
    }
    if !strict && v < minimum {
        return Err(AudioViewError::invalid(format!(
            "{name} must be >= {minimum}, got {v}"
        )));
    }
    Ok(v)
}

pub(crate) fn f64_to_u8_clamped(value: f64) -> u8 {
    let clamped = value.round().clamp(0.0, 255.0);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "value is finite and clamped to [0.0, 255.0]"
    )]
    let byte = clamped as u8;
    byte
}

const THERMAL_STOPS: [(f64, [u8; 3]); 7] = [
    (0.00, [0, 0, 0]),
    (0.18, [12, 16, 120]),
    (0.38, [115, 22, 148]),
    (0.58, [215, 52, 36]),
    (0.78, [248, 172, 24]),
    (0.92, [255, 232, 118]),
    (1.00, [255, 255, 255]),
];

pub fn bresenham_column_splits(
    total_frames: usize,
    width: usize,
) -> Result<Vec<(usize, usize)>, AudioViewError> {
    if total_frames == 0 {
        return Err(AudioViewError::invalid("total_frames must be >= 1, got 0"));
    }
    if width == 0 {
        return Err(AudioViewError::invalid("width must be >= 1, got 0"));
    }
    let mut splits = Vec::with_capacity(width);
    if total_frames >= width {
        let step = total_frames / width;
        let rem = total_frames % width;
        let mut idx = 0usize;
        let mut err = 0usize;
        for _ in 0..width {
            let mut count = step;
            err += rem;
            if err >= width {
                count += 1;
                err -= width;
            }
            splits.push((idx, idx + count));
            idx += count;
        }
    } else {
        let mut idx = 0usize;
        let mut err = 0usize;
        for _ in 0..width {
            splits.push((idx, idx + 1));
            err += total_frames;
            if err >= width {
                err -= width;
                if idx + 1 < total_frames {
                    idx += 1;
                }
            }
        }
    }
    Ok(splits)
}

pub fn thermal_rgb_palette(level: f64) -> Result<[u8; 3], AudioViewError> {
    let x = require_finite("level", level)?.clamp(0.0, 1.0);
    if x <= 0.0 {
        return Ok([0, 0, 0]);
    }
    if x >= 1.0 {
        return Ok([255, 255, 255]);
    }
    for pair in THERMAL_STOPS.windows(2) {
        let (t0, c0) = pair[0];
        let (t1, c1) = pair[1];
        if x >= t0 && x <= t1 {
            let u = (x - t0) / (t1 - t0);
            return Ok([
                f64_to_u8_clamped(f64::from(c0[0]) + u * (f64::from(c1[0]) - f64::from(c0[0]))),
                f64_to_u8_clamped(f64::from(c0[1]) + u * (f64::from(c1[1]) - f64::from(c0[1]))),
                f64_to_u8_clamped(f64::from(c0[2]) + u * (f64::from(c1[2]) - f64::from(c0[2]))),
            ]);
        }
    }
    Ok([255, 255, 255])
}

fn fft_radix2(buf: &mut [(f64, f64)]) {
    let n = buf.len();
    let bits = n.trailing_zeros();
    for i in 0..n {
        let mut rev = 0usize;
        let mut val = i;
        for _ in 0..bits {
            rev = (rev << 1) | (val & 1);
            val >>= 1;
        }
        if i < rev {
            buf.swap(i, rev);
        }
    }
    let mut size = 2usize;
    while size <= n {
        let half = size / 2;
        #[expect(
            clippy::cast_precision_loss,
            reason = "FFT size is a small power of two"
        )]
        let step = -2.0 * PI / (size as f64);
        for start in (0..n).step_by(size) {
            for k in 0..half {
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "bin index k < fft_size is exact in f64"
                )]
                let angle = step * (k as f64);
                let (sin_a, cos_a) = angle.sin_cos();
                let (or, oi) = buf[start + k + half];
                let tw_r = cos_a * or - sin_a * oi;
                let tw_i = cos_a * oi + sin_a * or;
                let (er, ei) = buf[start + k];
                buf[start + k] = (er + tw_r, ei + tw_i);
                buf[start + k + half] = (er - tw_r, ei - tw_i);
            }
        }
        size <<= 1;
    }
}

fn compute_stft_power(samples: &[f64], fft_size: usize, hop_size: usize) -> Vec<Vec<f64>> {
    #[expect(
        clippy::cast_precision_loss,
        reason = "window indices fit comfortably in f64"
    )]
    let window: Vec<f64> = (0..fft_size)
        .map(|i| 0.5 * (1.0 - (2.0 * PI * (i as f64) / (fft_size as f64)).cos()))
        .collect();
    let coherent_sum: f64 = window.iter().sum();
    let coherent = if coherent_sum == 0.0 {
        1.0
    } else {
        coherent_sum
    };
    let mut padded = samples.to_vec();
    if padded.len() < fft_size {
        padded.resize(fft_size, 0.0);
    }
    let num_bins = fft_size / 2 + 1;
    let mut frames = Vec::new();
    let mut spec = vec![(0.0, 0.0); fft_size];
    let mut pos = 0usize;
    while pos + fft_size <= padded.len() || frames.is_empty() {
        for i in 0..fft_size {
            let s = padded.get(pos + i).copied().unwrap_or(0.0);
            spec[i] = (s * window[i], 0.0);
        }
        fft_radix2(&mut spec);
        let mut powers = Vec::with_capacity(num_bins);
        for (b, &(re, im)) in spec.iter().take(num_bins).enumerate() {
            let scale = if b == 0 || b == num_bins - 1 {
                1.0 / coherent
            } else {
                2.0 / coherent
            };
            let mag = re.hypot(im) * scale;
            powers.push(mag * mag);
        }
        frames.push(powers);
        pos += hop_size;
        if pos >= padded.len() {
            break;
        }
    }
    frames
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpectrogramConfig {
    pub width: usize,
    pub height: usize,
    pub fft_size: usize,
    pub hop_size: usize,
    pub min_db: f64,
    pub max_db: f64,
    pub silence_threshold_db: f64,
}

impl Default for SpectrogramConfig {
    fn default() -> Self {
        Self {
            width: 128,
            height: 64,
            fft_size: 256,
            hop_size: 128,
            min_db: -80.0,
            max_db: 0.0,
            silence_threshold_db: -55.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpectrogramThumbnail {
    pub width: usize,
    pub height: usize,
    pub sample_rate_hz: u32,
    pub duration_s: f64,
    pub min_db: f64,
    pub max_db: f64,
    pub peak_db: f64,
    pub is_effectively_silent: bool,
    pub column_splits: Vec<(usize, usize)>,
    pub waveform_peaks: Vec<f64>,
    pub levels: Vec<Vec<f64>>,
    pub pixels: Vec<Vec<[u8; 3]>>,
}

pub const MAX_SPECTROGRAM_DIM: usize = 8_192;
pub const MAX_SPECTROGRAM_PIXELS: usize = 16_777_216;
pub const MAX_FFT_SIZE: usize = 65_536;
/// The most time and frequency cells one picture is made from (eight bytes each: 1 GiB).
pub const MAX_STFT_CELLS: usize = 1 << 27;

impl SpectrogramThumbnail {
    pub fn to_ppm_bytes(&self) -> Vec<u8> {
        let header = format!("P6\n{} {}\n255\n", self.width, self.height);
        let pixel_bytes = self
            .pixels
            .iter()
            .map(Vec::len)
            .sum::<usize>()
            .saturating_mul(3);
        let mut out = Vec::with_capacity(header.len().saturating_add(pixel_bytes));
        out.extend_from_slice(header.as_bytes());
        for row in &self.pixels {
            for &[r, g, b] in row {
                out.push(r);
                out.push(g);
                out.push(b);
            }
        }
        out
    }
}

pub fn generate_spectrogram_thumbnail(
    samples: &[f64],
    sample_rate_hz: u32,
    config: &SpectrogramConfig,
) -> Result<SpectrogramThumbnail, AudioViewError> {
    if samples.is_empty() {
        return Err(AudioViewError::invalid("samples must not be empty"));
    }
    for &sample in samples {
        require_finite("sample", sample)?;
    }
    if sample_rate_hz == 0 {
        return Err(AudioViewError::invalid("sample_rate_hz must be >= 1"));
    }
    if config.width == 0 || config.width > MAX_SPECTROGRAM_DIM {
        return Err(AudioViewError::invalid(format!(
            "width must be in 1..={MAX_SPECTROGRAM_DIM}, got {}",
            config.width
        )));
    }
    if config.height == 0 || config.height > MAX_SPECTROGRAM_DIM {
        return Err(AudioViewError::invalid(format!(
            "height must be in 1..={MAX_SPECTROGRAM_DIM}, got {}",
            config.height
        )));
    }
    if config
        .width
        .checked_mul(config.height)
        .is_none_or(|px| px > MAX_SPECTROGRAM_PIXELS)
    {
        return Err(AudioViewError::invalid(format!(
            "width * height must be <= {MAX_SPECTROGRAM_PIXELS}"
        )));
    }
    if config.fft_size < 16 || config.fft_size > MAX_FFT_SIZE || !config.fft_size.is_power_of_two()
    {
        return Err(AudioViewError::invalid(format!(
            "fft_size must be a power of 2 in 16..={MAX_FFT_SIZE}, got {}",
            config.fft_size
        )));
    }
    if config.hop_size == 0 {
        return Err(AudioViewError::invalid("hop_size must be >= 1"));
    }
    let lo_db = require_finite("min_db", config.min_db)?;
    let hi_db = require_finite("max_db", config.max_db)?;
    if hi_db <= lo_db {
        return Err(AudioViewError::invalid(format!(
            "max_db ({hi_db}) must exceed min_db ({lo_db})"
        )));
    }
    let sil_db = require_finite("silence_threshold_db", config.silence_threshold_db)?;

    let columns = (samples.len() / config.hop_size + 1).max(config.width);
    if columns.saturating_mul(config.fft_size / 2 + 1) > MAX_STFT_CELLS {
        return Err(AudioViewError::invalid(format!(
            "hop_size {} (or width {}) with fft_size {} asks too much of {} samples; give a larger hop_size or a \
             smaller width or fft_size",
            config.hop_size,
            config.width,
            config.fft_size,
            samples.len()
        )));
    }

    let frames = compute_stft_power(samples, config.fft_size, config.hop_size);
    for frame in &frames {
        for &val in frame {
            require_finite("stft_power", val)?;
        }
    }
    let col_splits = bresenham_column_splits(frames.len(), config.width)?;
    let sample_splits = bresenham_column_splits(samples.len(), config.width)?;
    let num_bins = config.fft_size / 2 + 1;
    let row_bin_splits = bresenham_column_splits(num_bins, config.height)?;

    let waveform_peaks: Vec<f64> = sample_splits
        .iter()
        .map(|&(s0, s1)| {
            samples[s0..s1]
                .iter()
                .map(|s| s.abs())
                .fold(0.0_f64, f64::max)
        })
        .collect();

    let mut col_powers = Vec::with_capacity(config.width);
    let mut peak_power = 0.0_f64;
    for &(f0, f1) in &col_splits {
        let mut pooled = vec![0.0_f64; num_bins];
        for frame in &frames[f0..f1] {
            for (dst, &val) in pooled.iter_mut().zip(frame.iter()) {
                if val > *dst {
                    *dst = val;
                    if val > peak_power {
                        peak_power = val;
                    }
                }
            }
        }
        col_powers.push(pooled);
    }

    let db_span = require_finite("max_db - min_db", hi_db - lo_db)?;
    require_finite("peak_power", peak_power)?;
    let mut levels = Vec::with_capacity(config.height);
    let mut pixels = Vec::with_capacity(config.height);
    for y in 0..config.height {
        let (b0, b1) = row_bin_splits[config.height - 1 - y];
        let mut row_levels = Vec::with_capacity(config.width);
        let mut row_pixels = Vec::with_capacity(config.width);
        for col in &col_powers {
            let band_power = require_finite(
                "band_power",
                col[b0..b1].iter().copied().fold(0.0_f64, f64::max),
            )?;
            let db = 10.0 * band_power.max(1e-18).log10();
            let level = ((db - lo_db) / db_span).clamp(0.0, 1.0);
            row_levels.push(level);
            row_pixels.push(thermal_rgb_palette(level)?);
        }
        levels.push(row_levels);
        pixels.push(row_pixels);
    }

    let peak_db = require_finite("peak_db", 10.0 * peak_power.max(1e-18).log10())?;
    #[expect(
        clippy::cast_precision_loss,
        reason = "audio sample count precision in f64 is exact for clip lengths"
    )]
    let duration_s = (samples.len() as f64) / f64::from(sample_rate_hz);
    Ok(SpectrogramThumbnail {
        width: config.width,
        height: config.height,
        sample_rate_hz,
        duration_s,
        min_db: lo_db,
        max_db: hi_db,
        peak_db,
        is_effectively_silent: peak_db < sil_db,
        column_splits: col_splits,
        waveform_peaks,
        levels,
        pixels,
    })
}

pub fn codepoint_to_utf16_offset(text: &str, char_offset: usize) -> usize {
    text.chars().take(char_offset).map(char::len_utf16).sum()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HighlightState {
    Spoken,
    Active,
    Pending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HighlightPhase {
    Empty,
    Idle,
    Speaking,
    Complete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HighlightSpan {
    pub index: usize,
    pub text: String,
    pub start_char: usize,
    pub end_char: usize,
    pub utf16_start: usize,
    pub utf16_end: usize,
    pub state: HighlightState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CssHighlightRange {
    pub index: usize,
    pub start_char: usize,
    pub end_char: usize,
    pub utf16_start: usize,
    pub utf16_end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CssHighlightGroup {
    pub spoken: Vec<CssHighlightRange>,
    pub active: Vec<CssHighlightRange>,
    pub pending: Vec<CssHighlightRange>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CssHighlights {
    pub tokens: CssHighlightGroup,
    pub sentences: CssHighlightGroup,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpokenHighlightMap {
    pub text: String,
    pub heard_through_char: usize,
    pub raw_heard_through_char: usize,
    pub total_chars: usize,
    pub heard_utf16_offset: usize,
    pub phase: HighlightPhase,
    pub progress: f64,
    pub spoken_range: (usize, usize),
    pub spoken_utf16_range: (usize, usize),
    pub active_token_index: Option<usize>,
    pub active_sentence_index: Option<usize>,
    pub active_token: Option<HighlightSpan>,
    pub active_sentence: Option<HighlightSpan>,
    pub tokens: Vec<HighlightSpan>,
    pub sentences: Vec<HighlightSpan>,
    pub css_highlights: CssHighlights,
}

fn span_state(start_char: usize, end_char: usize, cursor: usize) -> HighlightState {
    if end_char <= cursor {
        HighlightState::Spoken
    } else if start_char < cursor && cursor < end_char {
        HighlightState::Active
    } else {
        HighlightState::Pending
    }
}

fn bracket_tag_ranges(chars: &[char]) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '[' {
            let mut j = i + 1;
            while j < chars.len() && chars[j] != '[' && chars[j] != ']' {
                j += 1;
            }
            if j > i + 1 && j < chars.len() && chars[j] == ']' {
                ranges.push((i, j + 1));
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    ranges
}

fn sentence_raw_bounds(chars: &[char]) -> Vec<(usize, usize)> {
    if chars.iter().all(|c| c.is_whitespace()) {
        return Vec::new();
    }
    let mut bounds = Vec::new();
    let mut pos = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        if matches!(chars[i], '.' | '!' | '?') {
            let mut end = i + 1;
            while end < chars.len() && matches!(chars[end], '.' | '!' | '?') {
                end += 1;
            }
            while end < chars.len() && matches!(chars[end], '"' | '\'' | ')' | ']' | '”' | '’')
            {
                end += 1;
            }
            if end == chars.len() || chars[end].is_whitespace() {
                let mut seg_start = pos;
                let mut seg_end = end;
                while seg_start < seg_end && chars[seg_start].is_whitespace() {
                    seg_start += 1;
                }
                while seg_end > seg_start && chars[seg_end - 1].is_whitespace() {
                    seg_end -= 1;
                }
                if seg_start < seg_end {
                    bounds.push((seg_start, seg_end));
                }
                pos = end;
                i = end;
                continue;
            }
            i = end;
        } else {
            i += 1;
        }
    }
    if pos < chars.len() {
        let mut seg_start = pos;
        let mut seg_end = chars.len();
        while seg_start < seg_end && chars[seg_start].is_whitespace() {
            seg_start += 1;
        }
        while seg_end > seg_start && chars[seg_end - 1].is_whitespace() {
            seg_end -= 1;
        }
        if seg_start < seg_end {
            bounds.push((seg_start, seg_end));
        }
    }
    bounds
}

fn build_css_groups(spans: &[HighlightSpan]) -> CssHighlightGroup {
    let mut spoken = Vec::new();
    let mut active = Vec::new();
    let mut pending = Vec::new();
    for span in spans {
        let range = CssHighlightRange {
            index: span.index,
            start_char: span.start_char,
            end_char: span.end_char,
            utf16_start: span.utf16_start,
            utf16_end: span.utf16_end,
        };
        match span.state {
            HighlightState::Spoken => spoken.push(range),
            HighlightState::Active => active.push(range),
            HighlightState::Pending => pending.push(range),
        }
    }
    CssHighlightGroup {
        spoken,
        active,
        pending,
    }
}

pub fn map_heard_through_char(
    text: &str,
    heard_through_char: usize,
    skip_bracket_tags: bool,
) -> SpokenHighlightMap {
    let chars: Vec<char> = text.chars().collect();
    let total_chars = chars.len();
    let cursor = heard_through_char.min(total_chars);

    let mut byte_offsets = Vec::with_capacity(total_chars + 1);
    let mut utf16_prefix = Vec::with_capacity(total_chars + 1);
    utf16_prefix.push(0usize);
    for (byte_idx, ch) in text.char_indices() {
        byte_offsets.push(byte_idx);
        let prev = *utf16_prefix.last().unwrap_or(&0);
        utf16_prefix.push(prev + ch.len_utf16());
    }
    byte_offsets.push(text.len());

    let tag_ranges = if skip_bracket_tags {
        bracket_tag_ranges(&chars)
    } else {
        Vec::new()
    };

    let mut tokens = Vec::new();
    let mut i = 0usize;
    while i < total_chars {
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        while i < total_chars && !chars[i].is_whitespace() {
            i += 1;
        }
        let end = i;
        if skip_bracket_tags && tag_ranges.iter().any(|&(t0, t1)| t0 <= start && end <= t1) {
            continue;
        }
        tokens.push(HighlightSpan {
            index: tokens.len(),
            text: text[byte_offsets[start]..byte_offsets[end]].to_owned(),
            start_char: start,
            end_char: end,
            utf16_start: utf16_prefix[start],
            utf16_end: utf16_prefix[end],
            state: span_state(start, end, cursor),
        });
    }

    let mut sentences = Vec::new();
    for (start, end) in sentence_raw_bounds(&chars) {
        sentences.push(HighlightSpan {
            index: sentences.len(),
            text: text[byte_offsets[start]..byte_offsets[end]].to_owned(),
            start_char: start,
            end_char: end,
            utf16_start: utf16_prefix[start],
            utf16_end: utf16_prefix[end],
            state: span_state(start, end, cursor),
        });
    }

    let active_token = tokens
        .iter()
        .find(|t| t.state == HighlightState::Active)
        .cloned();
    let active_sentence = sentences
        .iter()
        .find(|s| s.state == HighlightState::Active)
        .cloned();
    #[expect(
        clippy::cast_precision_loss,
        reason = "character offsets fit comfortably in f64"
    )]
    let (phase, progress) = if total_chars == 0 {
        (HighlightPhase::Empty, 1.0)
    } else if cursor == 0 {
        (HighlightPhase::Idle, 0.0)
    } else if cursor >= total_chars {
        (HighlightPhase::Complete, 1.0)
    } else {
        (
            HighlightPhase::Speaking,
            (cursor as f64) / (total_chars as f64),
        )
    };

    let css_highlights = CssHighlights {
        tokens: build_css_groups(&tokens),
        sentences: build_css_groups(&sentences),
    };
    SpokenHighlightMap {
        text: text.to_owned(),
        heard_through_char: cursor,
        raw_heard_through_char: heard_through_char,
        total_chars,
        heard_utf16_offset: utf16_prefix[cursor],
        phase,
        progress,
        spoken_range: (0, cursor),
        spoken_utf16_range: (0, utf16_prefix[cursor]),
        active_token_index: active_token.as_ref().map(|t| t.index),
        active_sentence_index: active_sentence.as_ref().map(|s| s.index),
        active_token,
        active_sentence,
        tokens,
        sentences,
        css_highlights,
    }
}
