//! (epic): utterance.v1, one typed record per committed spoken utterance
//! (`docs/contracts/utterance.v1.md`), and the Admin's per-day aggregate of those records.
//!
//! Privacy: numbers, closed words and the channel's labels only. Never audio, never a transcript word,
//! never a diagnosis word. The record is a trace row on the gateway's own host; the Admin sees the day's aggregate.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The record's schema word.
pub const UTTERANCE_SCHEMA: &str = "utterance.v1";

/// One committed spoken utterance, written after the commit, off the dispatch path.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct UtteranceRecord {
    /// Always [`UTTERANCE_SCHEMA`].
    pub schema: String,
    /// The committed turn's id (joins the session's other trace rows).
    pub turn_id: String,
    /// When the commit happened (Unix ms).
    #[ts(type = "number")]
    pub committed_at_ms: u64,
    pub device: UtteranceDevice,
    pub timing: UtteranceTiming,
    pub text: UtteranceTextCounts,
    pub level: UtteranceLevel,
    pub prosody: UtteranceProsody,
    /// The blocking task's own cost in microseconds (reading the ring and computing this record).
    pub compute_us: u32,
}

/// Where the utterance was heard. Baselines are kept per `key`, never mixed across devices.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct UtteranceDevice {
    /// The baseline key: `<kind>:<source>` from the session's channel (closed words, never an owner id),
    /// or normalized from the frontend's `InputDeviceReport` when present.
    pub key: String,
    /// The channel's kind (`glyph`, `satellite`, …), as the enrolled-gate rows name it.
    pub kind: String,
    /// The channel's role (`operator`, `guest`, …).
    pub role: String,
    /// Where the request's audio came from (`mic`, `inject`, …).
    pub source: String,
    /// The frontend's room label, when it named one.
    pub room: Option<String>,
    /// The mic stream's rate as the frontend sent it (the record reads it resampled to 16 kHz).
    pub sample_rate_hz: u32,
    /// Normalized capture device label from the session's input-device report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub device_name: Option<String>,
    /// Zero-based input channel index on a multi-channel interface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub channel: Option<u32>,
    /// Capture preamp or software gain in dB when reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub gain_db: Option<f32>,
    /// Whether OS voice processing (AEC/NS/AGC) ran on the capture path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub os_voice_processing: Option<bool>,
}

/// The utterance's clocks, from the segmenter's and the endpoint's metrics rows.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct UtteranceTiming {
    /// The last speech segment's length (the segmenter's start to its end), ms.
    #[ts(type = "number")]
    pub segment_ms: u64,
    /// Speech segments the segmenter closed since the previous commit (a request with pauses has several).
    pub segments: u32,
    /// The endpoint's closed reason (`hold_expired`, `no_hold`, `max_segment`, `flushed`, `held_chunk`).
    pub endpoint_reason: Option<String>,
    /// The end-of-utterance hold in force, ms.
    #[ts(type = "number | null")]
    pub hold_ms: Option<u64>,
    /// The segmenter's speech end to the endpoint's decision, ms (stream time).
    #[ts(type = "number | null")]
    pub decided_after_end_ms: Option<u64>,
    /// The segmenter's speech end to the commit, ms (the turn budget's `speech_end_to_commit` leg).
    #[ts(type = "number | null")]
    pub speech_end_to_commit_ms: Option<u64>,
    /// Partial transcripts seen since the previous commit (the recognizer's partial frames, deltas or restatements).
    pub partials: u32,
    /// Whether the committed text begins with the first partial's words (false: the recognizer revised its start).
    /// Absent when no partial came.
    pub first_partial_kept: Option<bool>,
    /// The previous commit of this session to this one, ms; absent on the session's first.
    #[ts(type = "number | null")]
    pub since_last_commit_ms: Option<u64>,
}

/// The committed transcript's size. Counts only: never a word.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct UtteranceTextCounts {
    pub chars: u32,
    pub words: u32,
}

/// The utterance's levels over its 16 kHz audio (dB re full scale). Absent when the ring no longer held it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct UtteranceLevel {
    /// The audio read, ms (the segment, clipped to the ring).
    #[ts(type = "number")]
    pub audio_ms: u64,
    /// The loudest sample.
    pub peak_dbfs: Option<f32>,
    /// The median 20 ms level of the active frames (within 35 dB of the loud ones).
    pub level_dbfs: Option<f32>,
    /// The 10th-percentile 20 ms level over the segment and the 250 ms before it.
    pub floor_dbfs: Option<f32>,
    /// `level_dbfs - floor_dbfs`.
    pub snr_db: Option<f32>,
    /// Samples at or over 0.999 of full scale, over all samples read.
    pub clipped_share: f32,
}

/// The live estimator's prosody (`operator_affect::prosody`, the same Rust YIN), read for the record. The f0
/// numbers wait on the pitch-tracker decision before anything reads them as behavior.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct UtteranceProsody {
    /// Active speech, ms.
    pub speech_ms: u32,
    /// Voiced frames over active frames.
    pub voiced_share: f32,
    /// The estimator's f0 gate (voiced share at least 0.4 and at least 30 ms voiced).
    pub reliable: bool,
    /// Transcript characters per second of active speech.
    pub chars_per_s: Option<f32>,
    /// Mean unvoiced gap of at least 150 ms between the first and last voiced frame.
    pub pause_mean_ms: Option<f32>,
    /// Sd of the active frames' levels, dB.
    pub monoloudness_db: Option<f32>,
    /// Sd of the 50 ms block means of voiced semitones.
    pub monotony_st: Option<f32>,
    /// Sd of the voiced frames' semitones, octave-guarded.
    pub f0_spread_st: Option<f32>,
    /// Median octave-guarded f0 in Hz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub f0_median_hz: Option<f32>,
    /// Octave-guarded f0 span (max - min) in semitones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub f0_range_st: Option<f32>,
    /// OLS pitch slope across octave-guarded voiced frames, semitones per second.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub f0_slope_st_per_s: Option<f32>,
    /// Whether the utterance tail exhibits a declarative final fall.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub f0_final_fall: Option<bool>,
    /// Final syllable span duration divided by the median of earlier spans.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub final_syllable_lengthening_ratio: Option<f32>,
    /// Voiced energy nuclei per second of active speech.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub syllable_nuclei_rate_hz: Option<f32>,
    /// Share of frames between first and last voiced frame occupied by pauses >= 150 ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub pause_ratio: Option<f32>,
    /// Speaker-verification cosine score attached from the commit's shadow row when available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub speaker_verify_score: Option<f32>,
}

/// The Admin's Utterances row, today's records (UTC day) per device. Appended to
/// [`crate::AdminPerformanceSnapshot`]; absent while `[utterance] rows` is off and from an older gateway.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminUtterances {
    /// The UTC day counted (`YYYY-MM-DD`).
    pub day: String,
    /// Records written today, all devices.
    pub rows: u32,
    /// One entry per device key, most records first (at most eight).
    pub devices: Vec<AdminUtteranceDevice>,
}

/// One device's day: medians over its newest records (at most 500). Tenths keep the row integer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminUtteranceDevice {
    /// The record's `device.key`.
    pub device: String,
    pub rows: u32,
    pub speech_ms_p50: Option<u32>,
    pub speech_end_to_commit_ms_p50: Option<u32>,
    /// The median level, tenths of a dB re full scale.
    pub level_db_tenths_p50: Option<i32>,
    /// The median signal-to-floor ratio, tenths of a dB.
    pub snr_db_tenths_p50: Option<i32>,
    /// The median speaking rate, tenths of a character per second.
    pub chars_per_s_tenths_p50: Option<u32>,
}

// probe.v1, the per-utterance probe record beside utterance.v1 (re-exported with it).
#[path = "probe.rs"]
mod probe;
pub use probe::*;
