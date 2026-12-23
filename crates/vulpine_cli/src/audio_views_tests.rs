use std::f64::consts::PI;

use super::{
    bresenham_column_splits, build_nle_timeline, build_timed_cues, codepoint_to_utf16_offset,
    compute_route_map_wires, emit_cues_json, emit_srt, emit_webvtt, escape_xml_attr,
    export_nle_fcpxml, export_nle_json, generate_spectrogram_thumbnail, map_heard_through_char,
    path_to_file_uri, thermal_rgb_palette, tonemap_gt7_rgb, tonemap_gt7_srgb8, BakeTake, CueConfig,
    Gt7TonemapParams, HdrTonemapLookDescriptor, HighlightPhase, HighlightState, MarkerKind,
    NleTimelineOptions, Rational, RollOffKind, RouteEdge, RouteMapLookDescriptor, RoutePoint,
    SpectrogramConfig, TakeMarker, WordTiming, FCPXML_VERSION,
};

#[test]
fn bresenham_column_splits_covers_frames_for_down_and_upsample() {
    let down = bresenham_column_splits(17, 5).expect("down splits");
    assert_eq!(down.len(), 5);
    assert_eq!(down[0].0, 0);
    assert_eq!(down[4].1, 17);
    for idx in 0..down.len() - 1 {
        assert_eq!(down[idx].1, down[idx + 1].0);
    }
    let widths: Vec<usize> = down.iter().map(|&(a, b)| b - a).collect();
    assert_eq!(widths.iter().sum::<usize>(), 17);
    assert!(widths.iter().max().unwrap() - widths.iter().min().unwrap() <= 1);

    let up = bresenham_column_splits(3, 7).expect("up splits");
    assert_eq!(up.len(), 7);
    assert!(up.iter().all(|&(a, b)| b - a == 1));
    assert_eq!(up[0].0, 0);
    assert_eq!(up[6].0, 2);

    assert!(bresenham_column_splits(0, 4).is_err());
    assert!(bresenham_column_splits(4, 0).is_err());
}

#[test]
fn thermal_palette_clamped_and_monotonic_luminance() {
    assert_eq!(thermal_rgb_palette(-0.5).unwrap(), [0, 0, 0]);
    assert_eq!(thermal_rgb_palette(1.5).unwrap(), [255, 255, 255]);
    assert!(thermal_rgb_palette(f64::NAN).is_err());

    let mut prev_y = -1.0_f64;
    for step in 0..=100 {
        let rgb = thermal_rgb_palette(f64::from(step) / 100.0).unwrap();
        let lum =
            0.2126 * f64::from(rgb[0]) + 0.7152 * f64::from(rgb[1]) + 0.0722 * f64::from(rgb[2]);
        assert!(lum >= prev_y - 1e-9);
        prev_y = lum;
    }
}

#[test]
fn spectrogram_thumbnail_detects_tone_band_and_silence() {
    let sr = 16_000_u32;
    let n = (sr / 2) as usize;
    let low_tone: Vec<f64> = (0..n)
        .map(|i| 0.7 * (2.0 * PI * 600.0 * (i as f64) / f64::from(sr)).sin())
        .collect();
    let high_tone: Vec<f64> = (0..n)
        .map(|i| 0.7 * (2.0 * PI * 6200.0 * (i as f64) / f64::from(sr)).sin())
        .collect();
    let silence = vec![0.0_f64; n];

    let cfg = SpectrogramConfig {
        width: 32,
        height: 16,
        fft_size: 256,
        hop_size: 128,
        ..SpectrogramConfig::default()
    };
    let thumb_low = generate_spectrogram_thumbnail(&low_tone, sr, &cfg).unwrap();
    let thumb_high = generate_spectrogram_thumbnail(&high_tone, sr, &cfg).unwrap();
    let thumb_sil = generate_spectrogram_thumbnail(&silence, sr, &cfg).unwrap();

    assert!(!thumb_low.is_effectively_silent);
    assert!(thumb_sil.is_effectively_silent);
    assert_eq!(thumb_low.pixels.len(), 16);
    assert_eq!(thumb_low.pixels[0].len(), 32);
    let ppm = thumb_low.to_ppm_bytes();
    assert!(ppm.starts_with(b"P6\n32 16\n255\n"));
    assert_eq!(ppm.len(), b"P6\n32 16\n255\n".len() + 32 * 16 * 3);

    let peak_row = |levels: &[Vec<f64>]| -> usize {
        levels
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| {
                let sa: f64 = a.iter().sum();
                let sb: f64 = b.iter().sum();
                sa.total_cmp(&sb)
            })
            .map(|(idx, _)| idx)
            .unwrap()
    };
    assert!(peak_row(&thumb_low.levels) > peak_row(&thumb_high.levels));
}

#[test]
fn heard_through_char_spoken_span_and_utf16_mapping() {
    let text = "[mood:warm] Hello 🌍. Next sentence!";
    let full = map_heard_through_char(text, 23, true);
    assert_eq!(full.phase, HighlightPhase::Speaking);
    assert_eq!(full.heard_through_char, 23);
    assert_eq!(full.spoken_range, (0, 23));
    assert_eq!(full.tokens[0].text, "Hello");
    assert_eq!(full.tokens[0].state, HighlightState::Spoken);
    assert_eq!(full.tokens[1].text, "🌍.");
    assert_eq!(full.tokens[1].state, HighlightState::Spoken);
    assert_eq!(full.tokens[2].text, "Next");
    assert_eq!(full.tokens[2].state, HighlightState::Active);
    assert_eq!(full.active_token_index, Some(2));
    assert_eq!(full.active_sentence_index, Some(1));
    assert_eq!(codepoint_to_utf16_offset(text, 20), 21);
    assert_eq!(full.tokens[2].utf16_start, full.tokens[2].start_char + 1);

    let idle = map_heard_through_char("Alpha beta.", 0, false);
    assert_eq!(idle.phase, HighlightPhase::Idle);
    assert!(idle
        .tokens
        .iter()
        .all(|t| t.state == HighlightState::Pending));

    let done = map_heard_through_char("Alpha beta.", 999, false);
    assert_eq!(done.phase, HighlightPhase::Complete);
    assert_eq!(done.heard_through_char, "Alpha beta.".chars().count());
    assert!(done
        .tokens
        .iter()
        .all(|t| t.state == HighlightState::Spoken));
}

#[test]
fn word_timed_cue_emitter_srt_vtt_and_json() {
    let words = vec![
        WordTiming::new("Good", 0, 220).unwrap(),
        WordTiming::new("morning,", 240, 560).unwrap(),
        WordTiming::new("vulpine.", 600, 1020).unwrap(),
        WordTiming::new("Check", 1700, 2000).unwrap(),
        WordTiming::new("the", 2020, 2150).unwrap(),
        WordTiming::new("lights.", 2180, 2600).unwrap(),
    ];
    let cfg = CueConfig {
        max_chars_per_line: 20,
        max_lines: 2,
        pause_break_ms: 450,
        ..CueConfig::default()
    };
    let cues = build_timed_cues(&words, &cfg).unwrap();
    assert_eq!(cues.len(), 2);
    assert_eq!((cues[0].start_ms, cues[0].end_ms), (0, 1020));
    assert_eq!((cues[1].start_ms, cues[1].end_ms), (1700, 2600));

    let srt = emit_srt(&cues);
    assert!(srt.contains("00:00:00,000 --> 00:00:01,020"));
    assert!(srt.contains("00:00:01,700 --> 00:00:02,600"));

    let vtt = emit_webvtt(&cues, true);
    assert!(vtt.starts_with("WEBVTT\n\n"));
    assert!(vtt.contains("00:00:00.000 --> 00:00:01.020"));
    assert!(vtt.contains("<00:00:00.240>morning,"));

    let parsed: serde_json::Value = serde_json::from_str(&emit_cues_json(&cues).unwrap()).unwrap();
    assert_eq!(parsed["cue_count"], 2);
    assert_eq!(parsed["cues"][0]["words"][2]["word"], "vulpine.");
}

#[test]
fn bounded_hdr_tonemap_and_look_descriptors() {
    let desc = HdrTonemapLookDescriptor::gt7_default();
    assert_eq!(desc.rolloff_kind, RollOffKind::Gt7);
    assert_eq!(desc.wgsl_pass_code, 3);

    assert_eq!(
        tonemap_gt7_rgb([0.0, 0.0, 0.0], &Gt7TonemapParams::default()).unwrap(),
        [0.0, 0.0, 0.0]
    );
    let bright_params = Gt7TonemapParams {
        target_peak: 1.5,
        ..Gt7TonemapParams::default()
    };
    let bright = tonemap_gt7_rgb([25.0, 4.0, 0.25], &bright_params).unwrap();
    assert!(bright.iter().all(|&c| (0.0..=1.5).contains(&c)));
    assert!(bright[0] > bright[1] && bright[1] > bright[2]);

    let grey = tonemap_gt7_rgb([8.0, 8.0, 8.0], &Gt7TonemapParams::default()).unwrap();
    let max_c = grey.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let min_c = grey.iter().copied().fold(f64::INFINITY, f64::min);
    assert!(max_c - min_c < 1e-4);

    let srgb = tonemap_gt7_srgb8([50.0, 12.0, 1.0], 1.0).unwrap();
    assert!(srgb[0] >= srgb[1] && srgb[1] >= srgb[2]);
    assert!(tonemap_gt7_rgb([f64::NAN, 0.5, 0.5], &Gt7TonemapParams::default()).is_err());
}

#[test]
fn route_map_look_computes_bezier_wires_flight_and_hover_dim() {
    let look = RouteMapLookDescriptor::default();
    let edges = vec![
        RouteEdge {
            id: "e1".to_owned(),
            source_id: "mic".to_owned(),
            target_id: "stt".to_owned(),
            from: RoutePoint { x: 0.0, y: 0.0 },
            to: RoutePoint { x: 100.0, y: 20.0 },
            weight: 1.0,
            active: true,
        },
        RouteEdge {
            id: "e2".to_owned(),
            source_id: "tts".to_owned(),
            target_id: "spk".to_owned(),
            from: RoutePoint { x: 0.0, y: 80.0 },
            to: RoutePoint { x: 100.0, y: 100.0 },
            weight: 0.5,
            active: true,
        },
    ];
    let wires = compute_route_map_wires(&edges, &look, Some("mic"), 0.5).unwrap();
    assert_eq!(wires.len(), 2);
    assert_eq!(wires[0].sampled_points.len(), look.curve_samples);
    assert_eq!(wires[0].sampled_points[0], edges[0].from);
    assert_eq!(*wires[0].sampled_points.last().unwrap(), edges[0].to);
    assert!(wires[0].highlighted);
    assert!(!wires[1].highlighted);
    assert!((wires[0].opacity - look.active_opacity).abs() < 1e-9);
    assert!((wires[1].opacity - look.dim_opacity).abs() < 1e-9);
    assert!(wires[0].flight_point.x > 0.0 && wires[0].flight_point.x < 100.0);
}

#[test]
fn nle_timeline_export_fcpxml_v111_cumulative_offsets_markers_and_escaping() {
    let mut t1 = BakeTake::new("take-01", "/var/vulpine/bake/take 01 & a.wav", 1.5).unwrap();
    t1.label = "Line 1 <Seed \"A\">".to_owned();
    t1.markers
        .push(TakeMarker::new(0.5, "breath & pause", "clean <ok>", MarkerKind::Standard).unwrap());

    let mut t2 = BakeTake::new("take-02", "/var/vulpine/bake/take_02.wav", 2.25).unwrap();
    t2.label = "Line 1 Seed 'B'".to_owned();
    t2.markers
        .push(TakeMarker::new(1.0, "emphasis", "", MarkerKind::Chapter).unwrap());

    let mut t3 = BakeTake::new("take-03", "/var/vulpine/bake/take_03.wav", 0.75).unwrap();
    t3.label = "Line 2 Seed A".to_owned();

    let takes = vec![t1, t2, t3];
    let opts = NleTimelineOptions {
        project_name: "Vulpine Mood Bake & Review".to_owned(),
        event_name: "Bake Takes".to_owned(),
        fps: 24.0,
        include_take_markers: true,
        frame_align: true,
        ..NleTimelineOptions::default()
    };

    let fcpxml = export_nle_fcpxml(&takes, &opts).unwrap();
    assert!(fcpxml.contains("<!DOCTYPE fcpxml>"));
    assert!(fcpxml.contains(&format!("<fcpxml version=\"{FCPXML_VERSION}\">")));
    assert!(fcpxml.contains("frameDuration=\"1/24s\""));
    assert!(fcpxml.contains("project name=\"Vulpine Mood Bake &amp; Review\""));
    assert!(fcpxml.contains("name=\"Line 1 &lt;Seed &quot;A&quot;&gt;\""));
    assert!(fcpxml.contains("name=\"Line 1 Seed &apos;B&apos;\""));
    assert!(fcpxml.contains("src=\"file:///var/vulpine/bake/take%2001%20%26%20a.wav\""));
    assert!(fcpxml.contains("offset=\"0s\""));
    assert!(fcpxml.contains("offset=\"3/2s\""));
    assert!(fcpxml.contains("offset=\"15/4s\""));
    assert!(fcpxml.contains("<marker start=\"1/2s\" duration=\"1/24s\" value=\"breath &amp; pause\" note=\"clean &lt;ok&gt;\"/>"));
    assert!(fcpxml.contains("<chapter-marker start=\"1s\" duration=\"1/24s\" value=\"emphasis\"/>"));

    let timeline = build_nle_timeline(&takes, &opts).unwrap();
    assert_eq!(timeline.total_duration_fcpx, "9/2s");
    assert!((timeline.total_duration_s - 4.5).abs() < 1e-9);
    assert_eq!(timeline.clips[1].offset_smpte, "00:00:01:12");
    assert_eq!(timeline.markers.len(), 5);
    assert_eq!(timeline.clips[0].pcm_format, "lpcm_f32");

    let parsed: serde_json::Value =
        serde_json::from_str(&export_nle_json(&takes, &opts).unwrap()).unwrap();
    assert_eq!(parsed["clip_count"], 3);
    assert_eq!(parsed["fcpxml_version"], FCPXML_VERSION);

    assert_eq!(escape_xml_attr("a&b<c>\"'"), "a&amp;b&lt;c&gt;&quot;&apos;");
    assert_eq!(
        path_to_file_uri("takes/line 1.wav"),
        "file:///takes/line%201.wav"
    );
    let aligned =
        Rational::quantize_to_frame(1.0 / 24.0 + 0.0001, Rational::new(24, 1).unwrap(), false)
            .unwrap();
    assert_eq!(aligned.format_fcpxml(), "1/24s");
}

#[test]
fn spectrogram_rejects_oversized_dimensions_and_fft_size() {
    let samples = vec![0.25_f64; 32];
    let bad_width = SpectrogramConfig {
        width: super::MAX_SPECTROGRAM_DIM + 1,
        ..SpectrogramConfig::default()
    };
    assert!(generate_spectrogram_thumbnail(&samples, 16_000, &bad_width).is_err());

    let bad_pixels = SpectrogramConfig {
        width: super::MAX_SPECTROGRAM_DIM,
        height: super::MAX_SPECTROGRAM_DIM,
        ..SpectrogramConfig::default()
    };
    assert!(generate_spectrogram_thumbnail(&samples, 16_000, &bad_pixels).is_err());

    let bad_fft = SpectrogramConfig {
        fft_size: super::MAX_FFT_SIZE * 2,
        ..SpectrogramConfig::default()
    };
    assert!(generate_spectrogram_thumbnail(&samples, 16_000, &bad_fft).is_err());
}

#[test]
fn a_word_cannot_forge_a_cue_or_a_tag() {
    let forged = "a\n\n9\n00:00:00,000 --> 00:00:09,000\nx";
    let words = [
        WordTiming::new(forged, 0, 500).unwrap(),
        WordTiming::new("<b>&", 500, 900).unwrap(),
    ];
    let cues = build_timed_cues(&words, &CueConfig::default()).unwrap();

    let srt = emit_srt(&cues);
    assert_eq!(srt.matches("-->").count(), cues.len(), "{srt}");
    assert_eq!(srt.matches("\n\n").count(), cues.len() - 1, "{srt}");
    for inline in [false, true] {
        let vtt = emit_webvtt(&cues, inline);
        assert_eq!(vtt.matches("-->").count(), cues.len(), "{vtt}");
        assert_eq!(vtt.matches("\n\n").count(), cues.len(), "{vtt}");
        assert!(vtt.contains("&lt;b&gt;&amp;"), "{vtt}");
        assert!(!vtt.contains("<b>"), "{vtt}");
    }
}

#[test]
fn spectrogram_refuses_a_hop_too_small_for_its_audio() {
    let samples = vec![0.0; 2 << 20];
    let config = SpectrogramConfig {
        hop_size: 1,
        ..SpectrogramConfig::default()
    };
    let refused = generate_spectrogram_thumbnail(&samples, 48_000, &config).unwrap_err();
    assert!(refused.to_string().contains("hop_size"), "{refused}");
}
