//! probe.v1 round-trips through JSON, spells its closed words, and stays readable when a later
//! minor appends a field.

use serde_json::json;
use vulpine_protocol::{
    ProbeContour, ProbeDial, ProbeDialRange, ProbeFluency, ProbeFluencySource, ProbeFluencyUnit,
    ProbeProjection, ProbeProjectionStatus, ProbeQuality, ProbeRecord, ProbeVoiceQuality,
    ProbeVoiceShares, PROBE_CONTOUR_VERSION, PROBE_DIAL_VERSION, PROBE_FLUENCY_VERSION,
    PROBE_PROJECTION_VERSION, PROBE_QUALITY_VERSION, PROBE_SCHEMA, PROBE_VOICE_QUALITY_VERSION,
};

fn record() -> ProbeRecord {
    ProbeRecord {
        schema: PROBE_SCHEMA.to_string(),
        turn_id: "turn-1".to_string(),
        committed_at_ms: 1_763_560_000_000,
        device_key: "glyph:mic".to_string(),
        extractor: "gateway-probe@1".to_string(),
        quality: ProbeQuality {
            version: PROBE_QUALITY_VERSION.to_string(),
            audio_ms: 2_500,
            speech_ms: 2_100,
            span_ms: 2_400,
            voiced_ms: 1_900,
            reliable: true,
        },
        fluency: ProbeFluency {
            version: PROBE_FLUENCY_VERSION.to_string(),
            source: ProbeFluencySource::VadRuns,
            unit: ProbeFluencyUnit::SyllableNucleus,
            units: 9,
            pauses_ge_250ms: 3,
            pauses_ge_500ms: 2,
            pauses_ge_1000ms: 1,
            pause_total_ms: 2_100,
            mean_run_ms: Some(640),
            speech_rate: Some(2.1),
            articulation_rate: Some(4.0),
        },
        voice_quality: ProbeVoiceQuality {
            version: PROBE_VOICE_QUALITY_VERSION.to_string(),
            class: None,
            shares: Some(ProbeVoiceShares {
                modal: 0.9,
                breathy: 0.1,
                creaky: 0.0,
            }),
            frames: 96,
            hnr_db: Some(14.2),
            cpps_db: Some(16.5),
            h1h2_db: Some(4.1),
            h1h2_corrected: false,
            cpps_calibrated: false,
            rd: None,
        },
        contour: ProbeContour {
            version: PROBE_CONTOUR_VERSION.to_string(),
            basis_id: Some("fpca2-0123456789ab".to_string()),
            grid: 50,
            f0_scores: Some(vec![1.5, -0.25]),
            energy_scores: Some(vec![-3.0, 0.75]),
        },
        dial: ProbeDial {
            version: PROBE_DIAL_VERSION.to_string(),
            pace: Some(4.2),
            pause_share: Some(0.12),
            pitch_range_st: Some(3.5),
            energy_db: Some(-22.0),
            over_own_range: ProbeDialRange {
                pace: Some(2.917),
                pause_share: Some(0.545),
                pitch_range_st: Some(0.875),
                energy_db: Some(-3.667),
            },
        },
        projection: ProbeProjection {
            version: PROBE_PROJECTION_VERSION.to_string(),
            status: ProbeProjectionStatus::Unavailable,
            reason: Some("no_embedding_space".to_string()),
        },
        compute_us: 4_200,
    }
}

#[test]
fn probe_v1_round_trips_and_spells_closed_words() {
    let record = record();
    let value = serde_json::to_value(&record).unwrap();
    assert_eq!(value["schema"], "probe.v1");
    assert_eq!(value["fluency"]["source"], "vad_runs");
    assert_eq!(value["fluency"]["unit"], "syllable_nucleus");
    assert_eq!(value["projection"]["status"], "unavailable");
    assert_eq!(value["voice_quality"]["class"], serde_json::Value::Null);
    for (block, version) in [
        ("quality", "quality@1"),
        ("fluency", "fluency@1"),
        ("voice_quality", "vq-3t@1"),
        ("contour", "fpca2@1"),
        ("dial", "dial-axes@1"),
        ("projection", "projection@0"),
    ] {
        assert_eq!(value[block]["version"], version, "{block}");
    }
    let back: ProbeRecord = serde_json::from_value(value).unwrap();
    assert_eq!(back, record);
}

#[test]
fn probe_v1_reader_ignores_an_appended_field_and_reads_a_missing_option_as_absent() {
    let mut value = serde_json::to_value(record()).unwrap();
    value["fluency"]["filled_pauses"] = json!(2);
    value["later_block"] = json!({"version": "later@1"});
    value["contour"]
        .as_object_mut()
        .unwrap()
        .remove("energy_scores");
    let back: ProbeRecord = serde_json::from_value(value).unwrap();
    assert_eq!(back.contour.energy_scores, None);
    assert_eq!(back.fluency.units, 9);
}
