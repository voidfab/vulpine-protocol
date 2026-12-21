//! (epic): probe.v1, the per-utterance probe record beside utterance.v1
//! (`docs/contracts/probe.v1.md`). (VET1119 lens 1): every data point the audio gives is probed and
//! recorded, so fine-tunes, models and algorithms can be built from it later.
//!
//! Each block carries its own version word (`fluency@1`, `vq-3t@1`, …): a refit basis or a calibrated rule bumps one
//! block, not the record. A new field is optional and appended at the end of its block (a minor adds
//! optional fields; readers ignore unknown ones).
//!
//! Privacy: numbers and closed words only. Never audio, never a transcript word, never a name. The record
//! is a trace row on the gateway's own host, written after the commit on the blocking pool.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The record's schema word.
pub const PROBE_SCHEMA: &str = "probe.v1";
/// The block versions this build writes.
pub const PROBE_QUALITY_VERSION: &str = "quality@1";
pub const PROBE_FLUENCY_VERSION: &str = "fluency@1";
pub const PROBE_VOICE_QUALITY_VERSION: &str = "vq-3t@1";
pub const PROBE_CONTOUR_VERSION: &str = "fpca2@1";
pub const PROBE_DIAL_VERSION: &str = "dial-axes@1";
pub const PROBE_PROJECTION_VERSION: &str = "projection@0";

/// One committed spoken utterance's probe record, keyed to its utterance.v1 row by `turn_id`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct ProbeRecord {
    /// Always [`PROBE_SCHEMA`].
    pub schema: String,
    /// The committed turn's id (the utterance.v1 row's `turn_id`).
    pub turn_id: String,
    /// When the commit happened (Unix ms).
    #[ts(type = "number")]
    pub committed_at_ms: u64,
    /// The utterance.v1 row's `device.key`: baselines are kept per key, never mixed.
    pub device_key: String,
    /// The extractor and its version (`gateway-probe@1`).
    pub extractor: String,
    pub quality: ProbeQuality,
    pub fluency: ProbeFluency,
    pub voice_quality: ProbeVoiceQuality,
    pub contour: ProbeContour,
    pub dial: ProbeDial,
    pub projection: ProbeProjection,
    /// The blocking task's own cost for this record, microseconds.
    pub compute_us: u32,
}

/// What the other blocks lean on: how much speech and voicing the audio held.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct ProbeQuality {
    /// Always [`PROBE_QUALITY_VERSION`] from this build.
    pub version: String,
    /// The audio read (the segment, clipped to the ring), ms.
    #[ts(type = "number")]
    pub audio_ms: u64,
    /// Active frames (within 35 dB of the loud ones), ms.
    pub speech_ms: u32,
    /// The first active frame to the last, ms.
    pub span_ms: u32,
    /// Voiced active frames, ms.
    pub voiced_ms: u32,
    /// At least 300 ms of speech and 150 ms voiced: the gate the voice-quality, contour and dial numbers need.
    pub reliable: bool,
}

/// Where the fluency block's timed spans came from.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProbeFluencySource {
    /// The recogniser's word timings.
    WordTiming,
    /// The level mask's active runs (no word timings reached the record).
    VadRuns,
}

/// The unit the rates count.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProbeFluencyUnit {
    Word,
    /// Intensity peaks in voiced speech (de Jong and Wempe's idea, re-derived).
    SyllableNucleus,
}

/// Pauses, runs and rates. Gaps are measured from the furthest span end so far, so a nested word never makes a gap.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct ProbeFluency {
    /// Always [`PROBE_FLUENCY_VERSION`] from this build.
    pub version: String,
    pub source: ProbeFluencySource,
    pub unit: ProbeFluencyUnit,
    /// Units counted (words, or syllable nuclei).
    pub units: u32,
    /// Gaps of at least 250 ms.
    pub pauses_ge_250ms: u32,
    /// Gaps of at least 500 ms.
    pub pauses_ge_500ms: u32,
    /// Gaps of at least 1000 ms.
    pub pauses_ge_1000ms: u32,
    /// The gaps of at least 250 ms, summed, ms.
    pub pause_total_ms: u32,
    /// The mean run between pauses of at least 250 ms, ms; absent with no span.
    pub mean_run_ms: Option<u32>,
    /// Units per second over the first span's start to the last span's end.
    pub speech_rate: Option<f32>,
    /// Units per second of that span less its pauses.
    pub articulation_rate: Option<f32>,
}

/// The three-threshold rule's classes (creaky, breathy, modal).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProbeVoiceClass {
    Modal,
    Breathy,
    Creaky,
}

/// The voiced frames' shares under the three-threshold rule (uncalibrated CPPS: read with `cpps_calibrated`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct ProbeVoiceShares {
    pub modal: f32,
    pub breathy: f32,
    pub creaky: f32,
}

/// Per voiced frame HNR, CPPS and H1-H2, their medians kept.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct ProbeVoiceQuality {
    /// Always [`PROBE_VOICE_QUALITY_VERSION`] from this build.
    pub version: String,
    /// RESERVED: always absent until CPPS is calibrated against a Praat-scale oracle (the spike's rule read
    /// 1054 / 1056 clips and 22 / 22 operator turns modal on this uncalibrated CPPS).
    pub class: Option<ProbeVoiceClass>,
    /// The rule's shares over the measured frames; absent with none.
    pub shares: Option<ProbeVoiceShares>,
    /// Voiced frames measured (at most 96, evenly picked).
    pub frames: u32,
    /// Median harmonics-to-noise ratio (normalised autocorrelation at the period), dB.
    pub hnr_db: Option<f32>,
    /// Median smoothed cepstral peak prominence (Hillenbrand, 3 x 3 smoothing), dB, on this extractor's scale.
    pub cpps_db: Option<f32>,
    /// Median H1-H2, dB, uncorrected for formants.
    pub h1h2_db: Option<f32>,
    /// Always false from this build.
    pub h1h2_corrected: bool,
    /// Always false from this build.
    pub cpps_calibrated: bool,
    /// RESERVED: the LF glottal-flow shape Rd; always absent from this build.
    pub rd: Option<f32>,
}

/// Functional-PCA scores of the F0 and energy contours. A score is read only with its basis.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct ProbeContour {
    /// Always [`PROBE_CONTOUR_VERSION`] from this build.
    pub version: String,
    /// The basis the scores were projected on (a hash of its mean and components); absent when no basis is
    /// configured, and then both score lists are absent too.
    pub basis_id: Option<String>,
    /// Points each contour is resampled to over the speech span.
    pub grid: u32,
    /// F0 scores (semitones re the utterance's median), one per basis component.
    pub f0_scores: Option<Vec<f32>>,
    /// Energy scores (dB re the utterance's 95th-percentile frame), one per basis component.
    pub energy_scores: Option<Vec<f32>>,
}

/// The dial's own measure axes (voicetune `dial/measures.py` units), and each over the dial's own range.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct ProbeDial {
    /// Always [`PROBE_DIAL_VERSION`] from this build.
    pub version: String,
    /// Syllable nuclei per second of active speech.
    pub pace: Option<f32>,
    /// Inactive frames over the speech span.
    pub pause_share: Option<f32>,
    /// The voiced frames' 90th minus 10th percentile, semitones.
    pub pitch_range_st: Option<f32>,
    /// The active frames' median level, dB re full scale.
    pub energy_db: Option<f32>,
    pub over_own_range: ProbeDialRange,
}

/// Each dial axis over the dial's OWN_RANGE (pace 1.44, pause_share 0.22, pitch_range_st 4.0, energy_db 6.0).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct ProbeDialRange {
    pub pace: Option<f32>,
    pub pause_share: Option<f32>,
    pub pitch_range_st: Option<f32>,
    pub energy_db: Option<f32>,
}

/// Whether the projection block holds a value.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProbeProjectionStatus {
    Unavailable,
}

/// A valence / arousal projection of the utterance's embedding onto a mood direction. Unavailable: the dial
/// directions live in the TTS prompt-row space, no utterance lands there, and an embedding needs a model load.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct ProbeProjection {
    /// Always [`PROBE_PROJECTION_VERSION`] from this build.
    pub version: String,
    pub status: ProbeProjectionStatus,
    /// A closed word (`no_embedding_space`).
    pub reason: Option<String>,
}
