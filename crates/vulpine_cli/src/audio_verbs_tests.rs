use std::f64::consts::PI;
use std::fs;

use super::*;
use crate::audio_views::{
    format_smpte_timecode_frames, format_smpte_timecode_rational, FrameRatePreset, Rational,
};

fn argv(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| (*w).to_owned()).collect()
}

fn make_pcm16_wav(sample_rate_hz: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
    let data_bytes = samples.len() * 2;
    let riff_size = 36 + data_bytes;
    let byte_rate = sample_rate_hz * u32::from(channels) * 2;
    let block_align = channels * 2;
    let mut out = Vec::with_capacity(44 + data_bytes);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(u32::try_from(riff_size).unwrap()).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate_hz.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(u32::try_from(data_bytes).unwrap()).to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[test]
fn audio_nle_export_verb() {
    let dir = tempfile::tempdir().unwrap();
    let takes_path = dir.path().join("takes.json");
    let takes_json = json!([
        {
            "take_id": "take-01",
            "path": "bakes/take_01.wav",
            "duration_s": 60.06,
            "label": "Opening <A>",
            "markers": [
                {"offset_s": 1.0, "label": "beat 1", "note": "warm", "kind": "standard"}
            ]
        },
        {
            "take_id": "take-02",
            "path": "bakes/take_02.wav",
            "duration_s": 2.0,
            "label": "Followup",
            "channels": 2,
            "markers": [
                {"offset_s": 0.5, "label": "chapter", "kind": "chapter"}
            ]
        }
    ]);
    fs::write(&takes_path, serde_json::to_string(&takes_json).unwrap()).unwrap();
    let takes_str = takes_path.display().to_string();

    let fcpxml_out = run(&argv(&[
        "nle-export",
        "--input",
        &takes_str,
        "--fps",
        "29.97",
        "--drop-frame",
        "--project",
        "NTSC Session",
    ]));
    assert_eq!(fcpxml_out.code, 0, "stderr: {}", fcpxml_out.stderr);
    assert!(fcpxml_out.stdout.contains("<!DOCTYPE fcpxml>"));
    assert!(fcpxml_out.stdout.contains("frameDuration=\"1001/30000s\""));
    assert!(fcpxml_out
        .stdout
        .contains("name=\"FFVideoFormat1080p2997\""));
    assert!(fcpxml_out.stdout.contains("tcFormat=\"DF\""));

    let json_out = run(&argv(&[
        "nle-export",
        "--input",
        &takes_str,
        "--fps",
        "29.97",
        "--drop-frame",
        "--format",
        "json",
    ]));
    assert_eq!(json_out.code, 0, "stderr: {}", json_out.stderr);
    let tl: Value = serde_json::from_str(&json_out.stdout).unwrap();
    assert_eq!(tl["fps_rational"]["num"], 30_000);
    assert_eq!(tl["fps_rational"]["den"], 1_001);
    assert_eq!(tl["drop_frame"], true);
    assert_eq!(tl["tc_format"], "DF");
    assert_eq!(tl["clips"][0]["offset_smpte"], "00:00:00;00");
    assert_eq!(tl["clips"][1]["offset_smpte"], "00:01:00;02");

    let edl_path = dir.path().join("session.edl");
    let edl_path_str = edl_path.display().to_string();
    let edl_out = run(&argv(&[
        "nle-export",
        "--input",
        &takes_str,
        "--fps",
        "29.97",
        "--drop-frame",
        "--format",
        "edl",
        "--output",
        &edl_path_str,
        "--json",
    ]));
    assert_eq!(edl_out.code, 0, "stderr: {}", edl_out.stderr);
    let receipt: Value = serde_json::from_str(&edl_out.stdout).unwrap();
    assert_eq!(receipt["ok"], true);
    assert_eq!(receipt["format"], "edl");
    assert_eq!(receipt["tc_format"], "DF");
    let edl_text = fs::read_to_string(&edl_path).unwrap();
    assert!(edl_text.contains("FCM: DROP FRAME"), "{edl_text}");
    assert!(edl_text.contains("00:00:00;00"), "{edl_text}");
    assert!(edl_text.contains("00:01:00;02"), "{edl_text}");
    assert!(
        edl_text.contains("* FROM CLIP NAME: Opening <A>"),
        "{edl_text}"
    );
    assert!(edl_text.contains("* LOC:"), "{edl_text}");

    let ndf_23976 = run(&argv(&[
        "nle-export",
        "--input",
        &takes_str,
        "--fps",
        "23.976",
        "--format",
        "json",
    ]));
    assert_eq!(ndf_23976.code, 0, "stderr: {}", ndf_23976.stderr);
    let tl_23976: Value = serde_json::from_str(&ndf_23976.stdout).unwrap();
    assert_eq!(tl_23976["fps_rational"]["num"], 24_000);
    assert_eq!(tl_23976["fps_rational"]["den"], 1_001);
    assert_eq!(tl_23976["frame_duration_fcpx"], "1001/24000s");
    assert_eq!(tl_23976["tc_format"], "NDF");
    assert!(tl_23976["clips"][0]["offset_smpte"]
        .as_str()
        .unwrap()
        .ends_with(":00"));

    let bad_df = run(&argv(&[
        "nle-export",
        "--input",
        &takes_str,
        "--fps",
        "23.976",
        "--drop-frame",
    ]));
    assert_eq!(bad_df.code, 1);
    assert!(bad_df.stderr.contains("drop-frame"));

    let bad_flag = run(&argv(&["nle-export", "--bogus"]));
    assert_eq!(bad_flag.code, 64);
}

#[test]
fn audio_ntsc_drop_frame_timecode_minute_and_tenth_minute_boundaries() {
    let fps_2997 = FrameRatePreset::Ntsc29_97.rational();
    assert_eq!(
        fps_2997,
        Rational {
            num: 30_000,
            den: 1_001
        }
    );
    assert_eq!(
        format_smpte_timecode_frames(0, 30, true).unwrap(),
        "00:00:00;00"
    );
    assert_eq!(
        format_smpte_timecode_frames(1_799, 30, true).unwrap(),
        "00:00:59;29"
    );
    assert_eq!(
        format_smpte_timecode_frames(1_800, 30, true).unwrap(),
        "00:01:00;02"
    );
    assert_eq!(
        format_smpte_timecode_frames(3_597, 30, true).unwrap(),
        "00:01:59;29"
    );
    assert_eq!(
        format_smpte_timecode_frames(3_598, 30, true).unwrap(),
        "00:02:00;02"
    );
    assert_eq!(
        format_smpte_timecode_frames(17_981, 30, true).unwrap(),
        "00:09:59;29"
    );
    assert_eq!(
        format_smpte_timecode_frames(17_982, 30, true).unwrap(),
        "00:10:00;00"
    );
    assert_eq!(
        format_smpte_timecode_frames(17_983, 30, true).unwrap(),
        "00:10:00;01"
    );
    assert_eq!(
        format_smpte_timecode_frames(19_782, 30, true).unwrap(),
        "00:11:00;02"
    );
    assert_eq!(
        format_smpte_timecode_frames(107_892, 30, true).unwrap(),
        "01:00:00;00"
    );

    let one_min_rational = Rational::new(1_800 * 1_001, 30_000).unwrap();
    assert_eq!(
        format_smpte_timecode_rational(one_min_rational, fps_2997, true).unwrap(),
        "00:01:00;02"
    );
    assert_eq!(
        format_smpte_timecode_rational(one_min_rational, fps_2997, false).unwrap(),
        "00:01:00:00"
    );

    let fps_5994 = FrameRatePreset::Ntsc59_94.rational();
    assert_eq!(
        fps_5994,
        Rational {
            num: 60_000,
            den: 1_001
        }
    );
    assert_eq!(
        format_smpte_timecode_frames(3_599, 60, true).unwrap(),
        "00:00:59;59"
    );
    assert_eq!(
        format_smpte_timecode_frames(3_600, 60, true).unwrap(),
        "00:01:00;04"
    );
    assert_eq!(
        format_smpte_timecode_frames(35_963, 60, true).unwrap(),
        "00:09:59;59"
    );
    assert_eq!(
        format_smpte_timecode_frames(35_964, 60, true).unwrap(),
        "00:10:00;00"
    );

    for preset in [
        FrameRatePreset::Ntsc23_976,
        FrameRatePreset::Fps24,
        FrameRatePreset::Fps25,
        FrameRatePreset::Fps30,
        FrameRatePreset::Fps60,
    ] {
        assert!(!preset.supports_drop_frame());
        assert!(format_smpte_timecode_rational(Rational::zero(), preset.rational(), true).is_err());
    }
}

#[test]
fn audio_spectrogram_verb_wav_ppm_and_json() {
    let dir = tempfile::tempdir().unwrap();
    let wav_path = dir.path().join("tone.wav");
    let sr = 16_000_u32;
    let pcm: Vec<i16> = (0..4_000_i32)
        .map(|i| {
            let phase = 2.0 * PI * 880.0 * f64::from(i) / f64::from(sr);
            #[expect(clippy::cast_possible_truncation, reason = "bounded sine amplitude")]
            let s = (phase.sin() * 20_000.0) as i16;
            s
        })
        .collect();
    fs::write(&wav_path, make_pcm16_wav(sr, 1, &pcm)).unwrap();

    let ppm_path = dir.path().join("spec.ppm");
    let wav_str = wav_path.display().to_string();
    let ppm_str = ppm_path.display().to_string();
    let out = run(&argv(&[
        "spectrogram",
        "--input",
        &wav_str,
        "--output",
        &ppm_str,
        "--width",
        "24",
        "--height",
        "12",
        "--json",
    ]));
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    let receipt: Value = serde_json::from_str(&out.stdout).unwrap();
    assert_eq!(receipt["ok"], true);
    assert_eq!(receipt["width"], 24);
    assert_eq!(receipt["height"], 12);
    assert_eq!(receipt["is_effectively_silent"], false);
    let ppm_bytes = fs::read(&ppm_path).unwrap();
    assert!(ppm_bytes.starts_with(b"P6\n24 12\n255\n"));
    assert_eq!(ppm_bytes.len(), b"P6\n24 12\n255\n".len() + 24 * 12 * 3);

    let json_out = run(&argv(&[
        "spectrogram",
        &wav_str,
        "--width",
        "16",
        "--height",
        "8",
        "--json",
    ]));
    assert_eq!(json_out.code, 0, "stderr: {}", json_out.stderr);
    let thumb: Value = serde_json::from_str(&json_out.stdout).unwrap();
    assert_eq!(thumb["width"], 16);
    assert_eq!(thumb["sample_rate_hz"], sr);

    let missing_out = run(&argv(&["spectrogram", &wav_str, "--format", "ppm"]));
    assert_eq!(missing_out.code, 64);
}

#[test]
fn audio_cues_verb_srt_vtt_and_json() {
    let dir = tempfile::tempdir().unwrap();
    let words_path = dir.path().join("words.json");
    let words_json = json!({
        "words": [
            {"word": "Hello", "start_ms": 0, "end_ms": 300},
            {"word": "world.", "start_ms": 320, "end_ms": 750},
            {"word": "Second", "start_ms": 1500, "end_ms": 1800},
            {"word": "cue.", "start_ms": 1820, "end_ms": 2200}
        ]
    });
    fs::write(&words_path, serde_json::to_string(&words_json).unwrap()).unwrap();
    let words_str = words_path.display().to_string();

    let srt = run(&argv(&["cues", "--input", &words_str, "--format", "srt"]));
    assert_eq!(srt.code, 0, "stderr: {}", srt.stderr);
    assert!(srt.stdout.contains("00:00:00,000 --> 00:00:00,750"));
    assert!(srt.stdout.contains("Hello world."));

    let vtt = run(&argv(&[
        "cues",
        "--input",
        &words_str,
        "--format",
        "vtt",
        "--inline-word-timestamps",
    ]));
    assert_eq!(vtt.code, 0, "stderr: {}", vtt.stderr);
    assert!(vtt.stdout.starts_with("WEBVTT\n\n"));
    assert!(vtt.stdout.contains("<00:00:00.320>world."));

    let out_file = dir.path().join("cues.json");
    let out_str = out_file.display().to_string();
    let j = run(&argv(&[
        "cues", &words_str, "--format", "json", "--output", &out_str, "--json",
    ]));
    assert_eq!(j.code, 0, "stderr: {}", j.stderr);
    let receipt: Value = serde_json::from_str(&j.stdout).unwrap();
    assert_eq!(receipt["cue_count"], 2);
    let written: Value = serde_json::from_str(&fs::read_to_string(&out_file).unwrap()).unwrap();
    assert_eq!(written["cue_count"], 2);
}
