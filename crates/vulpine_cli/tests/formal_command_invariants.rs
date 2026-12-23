//! Invariants of the audio views, the ustar reader and the dispatch.

use std::ffi::OsStr;

use vulpine_cli::audio_views::{
    bresenham_column_splits, build_nle_timeline, build_timed_cues, codepoint_to_utf16_offset,
    compute_route_map_wires, emit_cues_json, emit_srt, emit_webvtt, escape_xml_attr,
    export_nle_fcpxml, export_nle_json, format_smpte_timecode, generate_spectrogram_thumbnail,
    ictcp_to_linear_rec2020, map_heard_through_char, path_to_file_uri, thermal_rgb_palette,
    tonemap_gt7_rgb, tonemap_gt7_srgb8, BakeTake, CueConfig, Gt7TonemapParams, HighlightPhase,
    MarkerKind, NleTimelineOptions, Rational, RouteEdge, RouteMapLookDescriptor, RoutePoint,
    SpectrogramConfig, TakeMarker, WordTiming,
};
use vulpine_cli::dispatch::{self, Search};
use vulpine_cli::ustar;

#[path = "support/invariant_rng.rs"]
mod rng;
use rng::{parser_case, parser_tokens, Rng};

const CASES: usize = 256;

/// The draws only the audio invariants make.
trait AudioDraws {
    fn adv_f64(&mut self) -> f64;
    fn ms_f64(&mut self, min_ms: u32, max_ms: u32) -> f64;
    fn adv_u64(&mut self) -> u64;
}

impl AudioDraws for Rng {
    fn adv_f64(&mut self) -> f64 {
        match self.below(16) {
            0 => f64::NAN,
            1 => f64::INFINITY,
            2 => f64::NEG_INFINITY,
            3 => -0.0,
            4 => 0.0,
            5 => -1.0,
            6 => -1e308,
            7 => 1e308,
            8 => 1e-308,
            9 => 1e-15,
            10 => 1e200,
            11 => f64::MIN_POSITIVE,
            _ => {
                let raw = self.next_u64() & 0xFFFF_FFFF;
                let signed = i64::try_from(raw).unwrap_or(0) - 0x4000_0000;
                #[expect(clippy::cast_precision_loss, reason = "bounded 32-bit PRNG sample")]
                let v = (signed as f64) / 1_000_000.0;
                v
            }
        }
    }
    fn ms_f64(&mut self, min_ms: u32, max_ms: u32) -> f64 {
        let span = usize::try_from(max_ms - min_ms + 1).unwrap_or(1);
        let ms = min_ms + u32::try_from(self.below(span)).unwrap_or(0);
        f64::from(ms) / 1000.0
    }
    fn adv_u64(&mut self) -> u64 {
        match self.below(8) {
            0 => 0,
            1 => 1,
            2 => u64::MAX,
            3 => u64::MAX - 1,
            4 => 1_000_000,
            _ => self.next_u64() % 120_000,
        }
    }
}

fn verify_strict_xml(xml: &str) {
    for ch in xml.chars() {
        let ok = matches!(ch, '\n' | '\r' | '\t')
            || (!ch.is_control() && !matches!(ch, '\u{FFFE}' | '\u{FFFF}'));
        assert!(ok, "illegal XML 1.0 char U+{:04X}", u32::from(ch));
    }
    let bytes = xml.as_bytes();
    let (mut i, mut stack) = (0usize, Vec::<String>::new());
    while i < bytes.len() {
        if bytes[i] != b'<' {
            assert_ne!(bytes[i], b'>', "stray '>' outside XML tag");
            i += 1;
            continue;
        }
        let end = i + 1 + xml[i + 1..].find('>').expect("unclosed XML tag");
        let inner = &xml[i + 1..end];
        assert!(!inner.contains('<'), "nested '<' inside tag");
        if inner.starts_with('?') || inner.starts_with('!') {
            i = end + 1;
            continue;
        }
        if let Some(closing) = inner.strip_prefix('/') {
            assert_eq!(closing.trim(), stack.pop().expect("extra closing tag"));
            i = end + 1;
            continue;
        }
        let self_close = inner.ends_with('/');
        let mut rest = if self_close {
            &inner[..inner.len() - 1]
        } else {
            inner
        }
        .trim();
        let name_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let tag_name = &rest[..name_end];
        assert!(!tag_name.is_empty());
        rest = rest[name_end..].trim_start();
        while !rest.is_empty() {
            let eq = rest.find('=').expect("attr missing '='");
            assert!(!rest[..eq].trim().is_empty());
            rest = rest[eq + 1..].trim_start();
            assert!(rest.starts_with('"'));
            rest = &rest[1..];
            let q = rest.find('"').expect("unterminated attr quote");
            let val = &rest[..q];
            assert!(!val.contains(['<', '>', '\'', '\n', '\r', '\t']));
            let mut pos = 0;
            while let Some(rel) = val[pos..].find('&') {
                let tail = &val[pos + rel..];
                let ents = [
                    "&amp;", "&lt;", "&gt;", "&quot;", "&apos;", "&#9;", "&#10;", "&#13;",
                ];
                assert!(ents.iter().any(|e| tail.starts_with(e)), "bad &: {val:?}");
                pos += rel + 1;
            }
            rest = rest[q + 1..].trim_start();
        }
        if !self_close {
            stack.push(tag_name.to_owned());
        }
        i = end + 1;
    }
    assert!(stack.is_empty(), "unclosed XML tags: {stack:?}");
}

#[test]
fn prop_nle_fcpxml_xml_escaping_and_extreme_timing_totality() {
    let mut rng = Rng::new(0xF018_0006);
    let kinds = [
        MarkerKind::Standard,
        MarkerKind::Chapter,
        MarkerKind::TakeStart,
    ];
    for case in 0..CASES {
        let ra = Rational {
            num: rng.adv_u64(),
            den: rng.adv_u64(),
        };
        let rb = Rational {
            num: rng.adv_u64(),
            den: rng.adv_u64(),
        };
        let _ = (
            Rational::new(ra.num, ra.den),
            ra.checked_add(rb),
            ra.reciprocal(),
        );
        let _ = Rational::from_seconds_approx(rng.adv_f64());
        let _ = Rational::quantize_to_frame(rng.adv_f64(), ra, rng.bit());
        let _ = format_smpte_timecode(rng.adv_f64(), rng.adv_f64());

        let raw_attr = rng.adv_str(64);
        let esc = escape_xml_attr(&raw_attr);
        assert!(!esc.contains(['<', '>', '"', '\'', '\0', '\n', '\r', '\t']));
        assert!(esc
            .chars()
            .all(|c| !c.is_control() && !matches!(c, '\u{FFFE}' | '\u{FFFF}')));
        let _ = path_to_file_uri(&raw_attr);

        let bad_take = BakeTake {
            take_id: rng.adv_str(24),
            path: rng.adv_str(32),
            duration_s: rng.adv_f64(),
            label: rng.adv_str(32),
            sample_rate_hz: if rng.bit() { 48_000 } else { 0 },
            channels: if rng.bit() { 1 } else { 0 },
            pcm_format: rng.adv_str(16),
            gap_after_s: rng.adv_f64(),
            markers: vec![TakeMarker {
                offset_s: rng.adv_f64(),
                label: rng.adv_str(20),
                note: rng.adv_str(20),
                kind: *rng.pick(&kinds),
            }],
        };
        let adv_opts = NleTimelineOptions {
            project_name: rng.adv_str(32),
            event_name: rng.adv_str(32),
            fps: rng.adv_f64(),
            include_take_markers: rng.bit(),
            frame_align: rng.bit(),
            ..NleTimelineOptions::default()
        };
        if let Ok(xml) = export_nle_fcpxml(&[bad_take], &adv_opts) {
            verify_strict_xml(&xml);
        }

        let n = 1 + rng.below(4);
        let mut takes = Vec::with_capacity(n);
        for ti in 0..n {
            let dur = rng.ms_f64(50, 12_000);
            let p = format!("takes/{case}-{ti}-{}.wav", rng.adv_str(14));
            let mut take = BakeTake::new(format!("tk-{case}-{ti}"), p, dur).unwrap();
            take.label = rng.adv_str(32);
            take.gap_after_s = if rng.bit() { rng.ms_f64(0, 2_000) } else { 0.0 };
            take.channels = if rng.bit() { 2 } else { 1 };
            let ml = format!("m-{}", rng.adv_str(20));
            let mn = rng.adv_str(20);
            take.markers
                .push(TakeMarker::new(dur * 0.5, ml, mn, *rng.pick(&kinds)).unwrap());
            takes.push(take);
        }
        let opts = NleTimelineOptions {
            project_name: rng.adv_str(32),
            event_name: rng.adv_str(32),
            fps: *rng.pick(&[24.0, 25.0, 29.97, 30.0, 48.0, 60.0]),
            include_take_markers: rng.bit(),
            frame_align: rng.bit(),
            ..NleTimelineOptions::default()
        };
        let xml_a = export_nle_fcpxml(&takes, &opts).unwrap();
        assert_eq!(xml_a, export_nle_fcpxml(&takes, &opts).unwrap());
        verify_strict_xml(&xml_a);
        let json: serde_json::Value =
            serde_json::from_str(&export_nle_json(&takes, &opts).unwrap()).unwrap();
        assert_eq!(json["clip_count"].as_u64(), Some(u64::try_from(n).unwrap()));
        let tl = build_nle_timeline(&takes, &opts).unwrap();
        assert!(tl.total_duration_s.is_finite() && tl.total_duration_s >= 0.0);
    }
}

#[test]
fn prop_cues_spectrogram_highlights_and_looks_totality_no_nan_leak() {
    let mut rng = Rng::new(0xF018_0007);
    for case in 0..CASES {
        let raw_words: Vec<WordTiming> = (0..rng.below(8))
            .map(|_| WordTiming {
                word: rng.adv_str(12),
                start_ms: rng.adv_u64(),
                end_ms: rng.adv_u64(),
            })
            .collect();
        let cfg = CueConfig {
            max_chars_per_line: rng.below(48),
            max_lines: rng.below(4),
            max_duration_ms: rng.adv_u64(),
            min_duration_ms: rng.adv_u64(),
            pause_break_ms: rng.adv_u64(),
        };
        if let Ok(cues) = build_timed_cues(&raw_words, &cfg) {
            assert!(cues.iter().all(|c| c.start_ms <= c.end_ms));
            let _ = (emit_srt(&cues), emit_webvtt(&cues, rng.bit()));
            let json: serde_json::Value =
                serde_json::from_str(&emit_cues_json(&cues).unwrap()).unwrap();
            assert_eq!(
                json["cue_count"].as_u64(),
                Some(u64::try_from(cues.len()).unwrap())
            );
        }

        let (frames, width) = (rng.below(40), rng.below(40));
        if let Ok(splits) = bresenham_column_splits(frames, width) {
            assert_eq!(splits.len(), width);
            assert!(splits.iter().all(|&(a, b)| a < b && b <= frames));
        }
        let _ = thermal_rgb_palette(rng.adv_f64());

        let samples: Vec<f64> = (0..rng.below(48)).map(|_| rng.adv_f64()).collect();
        let scfg = SpectrogramConfig {
            width: rng.below(16),
            height: rng.below(12),
            fft_size: *rng.pick(&[0, 8, 15, 16, 32, 64]),
            hop_size: *rng.pick(&[0, 1, 8, 16, usize::MAX]),
            min_db: rng.adv_f64(),
            max_db: rng.adv_f64(),
            silence_threshold_db: rng.adv_f64(),
        };
        let sr = if rng.bit() { 16_000 } else { 0 };
        if let Ok(th) = generate_spectrogram_thumbnail(&samples, sr, &scfg) {
            assert!(th.duration_s.is_finite() && th.peak_db.is_finite());
            assert!(th.waveform_peaks.iter().all(|v| v.is_finite()));
            assert!(th
                .levels
                .iter()
                .flatten()
                .all(|v| v.is_finite() && (0.0..=1.0).contains(v)));
            assert!(th.to_ppm_bytes().starts_with(b"P6\n"));
        }

        let rgb = [rng.adv_f64(), rng.adv_f64(), rng.adv_f64()];
        let params = Gt7TonemapParams {
            target_peak: rng.adv_f64(),
            blend_ratio: rng.adv_f64(),
            fade_start: rng.adv_f64(),
            fade_end: rng.adv_f64(),
            white_nits: rng.adv_f64(),
            knee_ratio: rng.adv_f64(),
        };
        if let Ok(m) = tonemap_gt7_rgb(rgb, &params) {
            assert!(m
                .iter()
                .all(|&c| c.is_finite() && c >= 0.0 && c <= params.target_peak));
        }
        let _ = tonemap_gt7_srgb8(rgb, rng.adv_f64());

        let look = RouteMapLookDescriptor {
            curvature: rng.adv_f64(),
            flight_speed: rng.adv_f64(),
            dim_opacity: rng.adv_f64(),
            active_opacity: rng.adv_f64(),
            curve_samples: rng.below(8),
            hover_dim_enabled: rng.bit(),
            ..RouteMapLookDescriptor::default()
        };
        let edge = RouteEdge {
            id: format!("e-{case}"),
            source_id: "a".to_owned(),
            target_id: "b".to_owned(),
            from: RoutePoint {
                x: rng.adv_f64(),
                y: rng.adv_f64(),
            },
            to: RoutePoint {
                x: rng.adv_f64(),
                y: rng.adv_f64(),
            },
            weight: rng.adv_f64(),
            active: rng.bit(),
        };
        if let Ok(wires) = compute_route_map_wires(&[edge], &look, Some("a"), rng.adv_f64()) {
            for w in wires {
                let fp = w.flight_point;
                assert!(w.opacity.is_finite() && fp.x.is_finite() && fp.y.is_finite());
                assert!(w
                    .control_points
                    .iter()
                    .all(|p| p.x.is_finite() && p.y.is_finite()));
                assert!(w
                    .sampled_points
                    .iter()
                    .all(|p| p.x.is_finite() && p.y.is_finite()));
            }
        }

        let text = rng.adv_str(48);
        let cursor = match case % 4 {
            0 => 0,
            1 => usize::MAX,
            2 => text.chars().count(),
            _ => rng.below(text.chars().count() + 5),
        };
        let map = map_heard_through_char(&text, cursor, rng.bit());
        assert!(map.progress.is_finite() && (0.0..=1.0).contains(&map.progress));
        assert_eq!(
            map.heard_utf16_offset,
            codepoint_to_utf16_offset(&text, map.heard_through_char)
        );
        if text.is_empty() {
            assert_eq!(map.phase, HighlightPhase::Empty);
        }
    }
}

#[test]
fn prop_cli_dispatch_and_ustar_totality() {
    let mut rng = Rng::new(0xF018_0008);
    let tokens = parser_tokens();
    let empty_search = Search::default();
    for _ in 0..(CASES * 2) {
        let (argv, junk, _, raw) = parser_case(&mut rng, &tokens);
        if let Some(verb) = argv.first() {
            let resolved = dispatch::resolve(verb, &empty_search);
            let _ = dispatch::refusal(verb, &resolved, &empty_search);
            let _ = dispatch::classify(OsStr::new(verb));
        }
        let _ = ustar::path_is_safe(&junk);
        assert!(ustar::walk(raw.as_slice(), |_, _| Ok(())).is_err());
    }
}

#[test]
fn reg_escape_xml_attr_strips_illegal_control_chars_and_escapes_whitespace() {
    let got = escape_xml_attr("a\0b\x07c\x1fd\te\nf\rg\u{FFFE}<>&\"'");
    assert_eq!(got, "abcd&#9;e&#10;f&#13;g&lt;&gt;&amp;&quot;&apos;");
}

#[test]
fn reg_rational_zero_den_and_overflow_return_err_without_panic() {
    let zero_den = Rational { num: 1, den: 0 };
    assert!(zero_den.checked_add(zero_den).is_err());
    assert!(Rational::quantize_to_frame(1.0, zero_den, false).is_err());
    assert!(Rational::quantize_to_frame(1e300, Rational::new(24, 1).unwrap(), false).is_err());
}

#[test]
fn reg_looks_and_spectrogram_reject_extreme_finite_overflow_without_nan_or_inf_leak() {
    assert!(ictcp_to_linear_rec2020([0.5, 0.0, 0.0], 1e-308).is_err());
    let params = Gt7TonemapParams {
        target_peak: 1.7e308,
        white_nits: 1e-304,
        knee_ratio: 0.99,
        ..Gt7TonemapParams::default()
    };
    assert!(tonemap_gt7_rgb([1.7e308, 1.7e308, 1.7e308], &params).is_err());
    let look = RouteMapLookDescriptor {
        flight_speed: 1e100,
        ..RouteMapLookDescriptor::default()
    };
    let edge = RouteEdge {
        id: "e".into(),
        source_id: "a".into(),
        target_id: "b".into(),
        from: RoutePoint { x: -1e308, y: 0.0 },
        to: RoutePoint { x: 1e308, y: 0.0 },
        weight: 1.0,
        active: true,
    };
    assert!(compute_route_map_wires(&[edge], &look, None, 1e300).is_err());
    assert!(
        generate_spectrogram_thumbnail(&[1e200; 32], 16_000, &SpectrogramConfig::default())
            .is_err()
    );
}
