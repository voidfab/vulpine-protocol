//! `vulpine audio spectrogram | cues | nle-export`: CLI subcommands over `audio_views`
//! for generating PPM/JSON spectrograms, SRT/WebVTT/JSON timed captions, and FCPXML v1.11 / JSON /
//! CMX 3600 EDL NLE timelines with NTSC rational frame rates and drop-frame SMPTE timecode.

#[path = "audio_verbs_io.rs"]
mod io;

use std::path::PathBuf;

use serde::Deserialize;
use serde_json::{json, Value};

use self::io::{
    load_audio_samples, parse_f64_flag, parse_u32_flag, parse_u64_flag, parse_usize_flag,
    write_output_bytes, MAX_JSON_INPUT_BYTES,
};
use crate::audio_views::{
    build_nle_timeline, build_timed_cues, emit_cues_json, emit_srt, emit_webvtt, export_nle_edl,
    export_nle_fcpxml, export_nle_json, generate_spectrogram_thumbnail, AudioViewError, BakeTake,
    CueConfig, FrameRatePreset, MarkerKind, NleExportFormat, NleTimelineOptions, SpectrogramConfig,
    TakeMarker, WordTiming,
};
use crate::safe_io::read_regular_bounded;
use crate::tool_verbs::Outcome;

pub const USAGE: &str = "usage:
  vulpine audio spectrogram (--input <wav|json> | <wav|json>) [--output <path>] [--format ppm|json]
      [--width <px>] [--height <px>] [--fft-size <n>] [--hop-size <n>]
      [--min-db <db>] [--max-db <db>] [--silence-db <db>] [--sample-rate <hz>] [--json]
  vulpine audio cues (--input <words.json> | <words.json>) [--output <path>] [--format srt|vtt|json]
      [--inline-word-timestamps] [--max-chars <n>] [--max-lines <n>]
      [--max-duration-ms <ms>] [--min-duration-ms <ms>] [--pause-break-ms <ms>] [--json]
  vulpine audio nle-export (--input <takes.json> | <takes.json>) [--output <path>] [--format fcpxml|json|edl]
      [--fps <23.976|24|25|29.97|30|59.94|60|num/den|float>] [--drop-frame | --non-drop-frame]
      [--project <name>] [--event <name>] [--no-take-markers] [--no-frame-align] [--json]

  Generate spectrograms, timed caption cues, and frame-aligned NLE timelines (FCPXML v1.11, JSON, CMX 3600 EDL)
  over vulpine_cli::audio_views. Device control verbs (list, set, volume, watch) remain on vulpine-audio.
  Exit codes: 0 ok, 1 validation error, 2 I/O or parse error, 64 usage.";

pub fn is_verb(word: &str) -> bool {
    matches!(word, "spectrogram" | "cues" | "nle-export")
}

enum CmdError {
    Usage(String),
    View(AudioViewError),
    Io(String),
}

fn outcome(code: u8, stdout: String, stderr: String) -> Outcome {
    Outcome {
        code,
        stdout,
        stderr,
    }
}

fn error_outcome(verb: &str, as_json: bool, err: CmdError) -> Outcome {
    match err {
        CmdError::Usage(msg) => outcome(
            64,
            String::new(),
            format!("vulpine audio {verb}: {msg}\n{USAGE}\n"),
        ),
        CmdError::View(e) => {
            if as_json {
                let body = json!({
                    "schema": "vulpine.audio_views.cli/1",
                    "command": verb,
                    "ok": false,
                    "error_type": "AudioViewError",
                    "error": e.to_string(),
                });
                outcome(1, format!("{}\n", pretty_json(&body)), String::new())
            } else {
                outcome(1, String::new(), format!("vulpine audio {verb}: {e}\n"))
            }
        }
        CmdError::Io(msg) => {
            if as_json {
                let body = json!({
                    "schema": "vulpine.audio_views.cli/1",
                    "command": verb,
                    "ok": false,
                    "error_type": "IoError",
                    "error": msg,
                });
                outcome(2, format!("{}\n", pretty_json(&body)), String::new())
            } else {
                outcome(2, String::new(), format!("vulpine audio {verb}: {msg}\n"))
            }
        }
    }
}

fn pretty_json(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

/// The words after `--`: the input file, when no `--input` or earlier word named one.
fn file_after(
    it: &mut std::slice::Iter<'_, String>,
    input: &mut Option<PathBuf>,
) -> Result<(), CmdError> {
    for word in it {
        if input.is_some() {
            return Err(CmdError::Usage(format!("unexpected argument {word:?}")));
        }
        *input = Some(PathBuf::from(word));
    }
    Ok(())
}

fn run_spectrogram(args: &[String]) -> Outcome {
    let mut input: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut format: Option<String> = None;
    let mut sample_rate: Option<u32> = None;
    let mut as_json = false;
    let mut cfg = SpectrogramConfig::default();

    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut need = |flag: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| CmdError::Usage(format!("{flag} needs a value")))
        };
        let step: Result<(), CmdError> = match arg.as_str() {
            "--help" | "-h" => return outcome(0, format!("{USAGE}\n"), String::new()),
            "--json" => {
                as_json = true;
                Ok(())
            }
            "--input" | "-i" => need(arg).map(|v| input = Some(PathBuf::from(v))),
            "--output" | "-o" => need(arg).map(|v| output = Some(PathBuf::from(v))),
            "--format" | "-f" => need(arg).map(|v| format = Some(v)),
            "--width" => need(arg)
                .and_then(|v| parse_usize_flag("--width", &v))
                .map(|n| cfg.width = n),
            "--height" => need(arg)
                .and_then(|v| parse_usize_flag("--height", &v))
                .map(|n| cfg.height = n),
            "--fft-size" => need(arg)
                .and_then(|v| parse_usize_flag("--fft-size", &v))
                .map(|n| cfg.fft_size = n),
            "--hop-size" => need(arg)
                .and_then(|v| parse_usize_flag("--hop-size", &v))
                .map(|n| cfg.hop_size = n),
            "--min-db" => need(arg)
                .and_then(|v| parse_f64_flag("--min-db", &v))
                .map(|n| cfg.min_db = n),
            "--max-db" => need(arg)
                .and_then(|v| parse_f64_flag("--max-db", &v))
                .map(|n| cfg.max_db = n),
            "--silence-db" => need(arg)
                .and_then(|v| parse_f64_flag("--silence-db", &v))
                .map(|n| cfg.silence_threshold_db = n),
            "--sample-rate" => need(arg)
                .and_then(|v| parse_u32_flag("--sample-rate", &v))
                .map(|n| sample_rate = Some(n)),
            // What follows it is a file's name, never a flag.
            "--" => file_after(&mut it, &mut input),
            flag if flag.starts_with('-') => Err(CmdError::Usage(format!("unknown flag {flag}"))),
            pos if input.is_none() => {
                input = Some(PathBuf::from(pos));
                Ok(())
            }
            extra => Err(CmdError::Usage(format!("unexpected argument {extra:?}"))),
        };
        if let Err(err) = step {
            return error_outcome("spectrogram", as_json, err);
        }
    }

    let Some(input_path) = input else {
        return error_outcome(
            "spectrogram",
            as_json,
            CmdError::Usage("missing --input <wav|json>".into()),
        );
    };

    let mode = match format.as_deref() {
        Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
            "ppm" => "ppm",
            "json" => "json",
            other => {
                return error_outcome(
                    "spectrogram",
                    as_json,
                    CmdError::Usage(format!(
                        "unsupported spectrogram format '{other}' (expected ppm or json)"
                    )),
                );
            }
        },
        None => {
            if output.is_some() {
                "ppm"
            } else {
                "json"
            }
        }
    };
    if mode == "ppm" && output.is_none() {
        return error_outcome(
            "spectrogram",
            as_json,
            CmdError::Usage("--format ppm requires --output <path>".into()),
        );
    }

    let (sr, samples) = match load_audio_samples(&input_path, sample_rate) {
        Ok(v) => v,
        Err(err) => return error_outcome("spectrogram", as_json, err),
    };
    let thumb = match generate_spectrogram_thumbnail(&samples, sr, &cfg) {
        Ok(t) => t,
        Err(e) => return error_outcome("spectrogram", as_json, CmdError::View(e)),
    };

    if mode == "ppm" {
        let Some(out_path) = output else {
            return error_outcome(
                "spectrogram",
                as_json,
                CmdError::Usage("--format ppm requires --output <path>".into()),
            );
        };
        let ppm = thumb.to_ppm_bytes();
        if let Err(err) = write_output_bytes(&out_path, &ppm) {
            return error_outcome("spectrogram", as_json, err);
        }
        let receipt = json!({
            "schema": "vulpine.audio_views.spectrogram/1",
            "command": "spectrogram",
            "ok": true,
            "format": "ppm",
            "output": out_path.display().to_string(),
            "bytes_written": ppm.len(),
            "width": thumb.width,
            "height": thumb.height,
            "sample_rate_hz": thumb.sample_rate_hz,
            "duration_s": thumb.duration_s,
            "peak_db": thumb.peak_db,
            "is_effectively_silent": thumb.is_effectively_silent,
        });
        let stdout = if as_json {
            format!("{}\n", pretty_json(&receipt))
        } else {
            format!(
                "wrote {} ({}x{} PPM, {} bytes, {:.3}s, peak {:.1} dB{})\n",
                out_path.display(),
                thumb.width,
                thumb.height,
                ppm.len(),
                thumb.duration_s,
                thumb.peak_db,
                if thumb.is_effectively_silent {
                    ", silent"
                } else {
                    ""
                }
            )
        };
        return outcome(0, stdout, String::new());
    }

    let json_text = match serde_json::to_string_pretty(&thumb) {
        Ok(s) => format!("{s}\n"),
        Err(e) => return error_outcome("spectrogram", as_json, CmdError::Io(e.to_string())),
    };
    if let Some(out_path) = output {
        if let Err(err) = write_output_bytes(&out_path, json_text.as_bytes()) {
            return error_outcome("spectrogram", as_json, err);
        }
        let receipt = json!({
            "schema": "vulpine.audio_views.spectrogram/1",
            "command": "spectrogram",
            "ok": true,
            "format": "json",
            "output": out_path.display().to_string(),
            "bytes_written": json_text.len(),
            "width": thumb.width,
            "height": thumb.height,
            "peak_db": thumb.peak_db,
            "is_effectively_silent": thumb.is_effectively_silent,
        });
        let stdout = if as_json {
            format!("{}\n", pretty_json(&receipt))
        } else {
            format!("wrote {} ({} bytes)\n", out_path.display(), json_text.len())
        };
        return outcome(0, stdout, String::new());
    }
    outcome(0, json_text, String::new())
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum WordsJsonInput {
    Array(Vec<WordTiming>),
    Object { words: Vec<WordTiming> },
}

fn run_cues(args: &[String]) -> Outcome {
    let mut input: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut format: Option<String> = None;
    let mut inline_words = false;
    let mut as_json = false;
    let mut cfg = CueConfig::default();

    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut need = |flag: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| CmdError::Usage(format!("{flag} needs a value")))
        };
        let step: Result<(), CmdError> = match arg.as_str() {
            "--help" | "-h" => return outcome(0, format!("{USAGE}\n"), String::new()),
            "--json" => {
                as_json = true;
                Ok(())
            }
            "--inline-word-timestamps" => {
                inline_words = true;
                Ok(())
            }
            "--input" | "-i" => need(arg).map(|v| input = Some(PathBuf::from(v))),
            "--output" | "-o" => need(arg).map(|v| output = Some(PathBuf::from(v))),
            "--format" | "-f" => need(arg).map(|v| format = Some(v)),
            "--max-chars" => need(arg)
                .and_then(|v| parse_usize_flag("--max-chars", &v))
                .map(|n| cfg.max_chars_per_line = n),
            "--max-lines" => need(arg)
                .and_then(|v| parse_usize_flag("--max-lines", &v))
                .map(|n| cfg.max_lines = n),
            "--max-duration-ms" => need(arg)
                .and_then(|v| parse_u64_flag("--max-duration-ms", &v))
                .map(|n| cfg.max_duration_ms = n),
            "--min-duration-ms" => need(arg)
                .and_then(|v| parse_u64_flag("--min-duration-ms", &v))
                .map(|n| cfg.min_duration_ms = n),
            "--pause-break-ms" => need(arg)
                .and_then(|v| parse_u64_flag("--pause-break-ms", &v))
                .map(|n| cfg.pause_break_ms = n),
            // What follows it is a file's name, never a flag.
            "--" => file_after(&mut it, &mut input),
            flag if flag.starts_with('-') => Err(CmdError::Usage(format!("unknown flag {flag}"))),
            pos if input.is_none() => {
                input = Some(PathBuf::from(pos));
                Ok(())
            }
            extra => Err(CmdError::Usage(format!("unexpected argument {extra:?}"))),
        };
        if let Err(err) = step {
            return error_outcome("cues", as_json, err);
        }
    }

    let Some(input_path) = input else {
        return error_outcome(
            "cues",
            as_json,
            CmdError::Usage("missing --input <words.json>".into()),
        );
    };

    let fmt = match format.as_deref() {
        Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
            "srt" => "srt",
            "vtt" | "webvtt" => "vtt",
            "json" => "json",
            other => {
                return error_outcome(
                    "cues",
                    as_json,
                    CmdError::Usage(format!(
                        "unsupported cues format '{other}' (expected srt, vtt, or json)"
                    )),
                );
            }
        },
        None => {
            if as_json {
                "json"
            } else {
                "srt"
            }
        }
    };

    let bytes = match read_regular_bounded(&input_path, MAX_JSON_INPUT_BYTES, true) {
        Ok(b) => b,
        Err(e) => {
            return error_outcome(
                "cues",
                as_json,
                CmdError::Io(format!("read {}: {e}", input_path.display())),
            );
        }
    };
    let words = match serde_json::from_slice::<WordsJsonInput>(&bytes) {
        Ok(WordsJsonInput::Array(w)) | Ok(WordsJsonInput::Object { words: w }) => w,
        Err(e) => {
            return error_outcome(
                "cues",
                as_json,
                CmdError::Io(format!("parse {}: {e}", input_path.display())),
            );
        }
    };
    let cues = match build_timed_cues(&words, &cfg) {
        Ok(c) => c,
        Err(e) => return error_outcome("cues", as_json, CmdError::View(e)),
    };
    let rendered = match fmt {
        "srt" => emit_srt(&cues),
        "vtt" => emit_webvtt(&cues, inline_words),
        "json" => match emit_cues_json(&cues) {
            Ok(s) => format!("{s}\n"),
            Err(e) => return error_outcome("cues", as_json, CmdError::View(e)),
        },
        _ => unreachable!(),
    };

    if let Some(out_path) = output {
        if let Err(err) = write_output_bytes(&out_path, rendered.as_bytes()) {
            return error_outcome("cues", as_json, err);
        }
        let receipt = json!({
            "schema": "vulpine.audio_views.cues_cli/1",
            "command": "cues",
            "ok": true,
            "format": fmt,
            "cue_count": cues.len(),
            "output": out_path.display().to_string(),
            "bytes_written": rendered.len(),
        });
        let stdout = if as_json {
            format!("{}\n", pretty_json(&receipt))
        } else {
            format!(
                "wrote {} ({} cues, {fmt}, {} bytes)\n",
                out_path.display(),
                cues.len(),
                rendered.len()
            )
        };
        return outcome(0, stdout, String::new());
    }
    outcome(0, rendered, String::new())
}

#[derive(Debug, Deserialize)]
struct TakeMarkerInput {
    offset_s: f64,
    label: String,
    #[serde(default)]
    note: String,
    #[serde(default = "default_marker_kind")]
    kind: MarkerKind,
}

fn default_marker_kind() -> MarkerKind {
    MarkerKind::Standard
}

fn default_sample_rate() -> u32 {
    48_000
}

fn default_channels() -> u16 {
    1
}

fn default_pcm_format() -> String {
    "lpcm_f32".to_owned()
}

#[derive(Debug, Deserialize)]
struct BakeTakeInput {
    take_id: String,
    path: String,
    duration_s: f64,
    #[serde(default)]
    label: String,
    #[serde(default = "default_sample_rate")]
    sample_rate_hz: u32,
    #[serde(default = "default_channels")]
    channels: u16,
    #[serde(default = "default_pcm_format")]
    pcm_format: String,
    #[serde(default)]
    gap_after_s: f64,
    #[serde(default)]
    markers: Vec<TakeMarkerInput>,
}

impl BakeTakeInput {
    fn into_take(self) -> BakeTake {
        BakeTake {
            take_id: self.take_id,
            path: self.path,
            duration_s: self.duration_s,
            label: self.label,
            sample_rate_hz: self.sample_rate_hz,
            channels: self.channels,
            pcm_format: self.pcm_format,
            gap_after_s: self.gap_after_s,
            markers: self
                .markers
                .into_iter()
                .map(|m| TakeMarker {
                    offset_s: m.offset_s,
                    label: m.label,
                    note: m.note,
                    kind: m.kind,
                })
                .collect(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum NleJsonInput {
    Array(Vec<BakeTakeInput>),
    Object {
        takes: Vec<BakeTakeInput>,
        #[serde(default)]
        project_name: Option<String>,
        #[serde(default)]
        event_name: Option<String>,
        #[serde(default)]
        fps: Option<Value>,
        #[serde(default)]
        drop_frame: Option<bool>,
    },
}

fn apply_fps_spec(raw: &str, opts: &mut NleTimelineOptions) -> Result<(), CmdError> {
    if let Ok(preset) = FrameRatePreset::parse(raw) {
        opts.fps_preset = Some(preset);
        opts.fps = preset.rational().to_f64();
        return Ok(());
    }
    if let Some((num_s, den_s)) = raw.split_once('/') {
        let num = num_s
            .trim()
            .parse::<u64>()
            .map_err(|_| CmdError::Usage(format!("invalid rational fps {raw:?}")))?;
        let den = den_s
            .trim()
            .parse::<u64>()
            .map_err(|_| CmdError::Usage(format!("invalid rational fps {raw:?}")))?;
        if num == 0 || den == 0 {
            return Err(CmdError::Usage(format!(
                "rational fps must be positive, got {raw:?}"
            )));
        }
        let r = crate::audio_views::Rational::new(num, den).map_err(CmdError::View)?;
        let rate = r.to_f64();
        opts.fps_preset = FrameRatePreset::from_fps_approx(rate);
        opts.fps = rate;
        return Ok(());
    }
    let rate = parse_f64_flag("--fps", raw)?;
    if rate <= 0.0 {
        return Err(CmdError::Usage(format!("--fps must be > 0, got {raw:?}")));
    }
    opts.fps_preset = FrameRatePreset::from_fps_approx(rate);
    opts.fps = rate;
    Ok(())
}

fn run_nle_export(args: &[String]) -> Outcome {
    let mut input: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut format: Option<String> = None;
    let mut fps_spec: Option<String> = None;
    let mut drop_frame_override: Option<bool> = None;
    let mut project_override: Option<String> = None;
    let mut event_override: Option<String> = None;
    let mut include_take_markers = true;
    let mut frame_align = true;
    let mut as_json = false;

    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut need = |flag: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| CmdError::Usage(format!("{flag} needs a value")))
        };
        let step: Result<(), CmdError> = match arg.as_str() {
            "--help" | "-h" => return outcome(0, format!("{USAGE}\n"), String::new()),
            "--json" => {
                as_json = true;
                Ok(())
            }
            "--drop-frame" | "--df" => {
                drop_frame_override = Some(true);
                Ok(())
            }
            "--non-drop-frame" | "--ndf" => {
                drop_frame_override = Some(false);
                Ok(())
            }
            "--no-take-markers" => {
                include_take_markers = false;
                Ok(())
            }
            "--no-frame-align" => {
                frame_align = false;
                Ok(())
            }
            "--input" | "-i" => need(arg).map(|v| input = Some(PathBuf::from(v))),
            "--output" | "-o" => need(arg).map(|v| output = Some(PathBuf::from(v))),
            "--format" | "-f" => need(arg).map(|v| format = Some(v)),
            "--fps" => need(arg).map(|v| fps_spec = Some(v)),
            "--project" => need(arg).map(|v| project_override = Some(v)),
            "--event" => need(arg).map(|v| event_override = Some(v)),
            // What follows it is a file's name, never a flag.
            "--" => file_after(&mut it, &mut input),
            flag if flag.starts_with('-') => Err(CmdError::Usage(format!("unknown flag {flag}"))),
            pos if input.is_none() => {
                input = Some(PathBuf::from(pos));
                Ok(())
            }
            extra => Err(CmdError::Usage(format!("unexpected argument {extra:?}"))),
        };
        if let Err(err) = step {
            return error_outcome("nle-export", as_json, err);
        }
    }

    let Some(input_path) = input else {
        return error_outcome(
            "nle-export",
            as_json,
            CmdError::Usage("missing --input <takes.json>".into()),
        );
    };

    let export_fmt = match format.as_deref() {
        Some(raw) => match NleExportFormat::parse(raw) {
            Ok(f) => f,
            Err(e) => return error_outcome("nle-export", as_json, CmdError::Usage(e.0)),
        },
        None => {
            if as_json {
                NleExportFormat::Json
            } else {
                NleExportFormat::Fcpxml
            }
        }
    };

    let bytes = match read_regular_bounded(&input_path, MAX_JSON_INPUT_BYTES, true) {
        Ok(b) => b,
        Err(e) => {
            return error_outcome(
                "nle-export",
                as_json,
                CmdError::Io(format!("read {}: {e}", input_path.display())),
            );
        }
    };

    let mut opts = NleTimelineOptions {
        include_take_markers,
        frame_align,
        ..NleTimelineOptions::default()
    };

    let parsed = match serde_json::from_slice::<NleJsonInput>(&bytes) {
        Ok(p) => p,
        Err(e) => {
            return error_outcome(
                "nle-export",
                as_json,
                CmdError::Io(format!("parse {}: {e}", input_path.display())),
            );
        }
    };

    let takes: Vec<BakeTake> = match parsed {
        NleJsonInput::Array(raw) => raw.into_iter().map(BakeTakeInput::into_take).collect(),
        NleJsonInput::Object {
            takes: raw,
            project_name,
            event_name,
            fps,
            drop_frame,
        } => {
            if let Some(p) = project_name {
                opts.project_name = p;
            }
            if let Some(e) = event_name {
                opts.event_name = e;
            }
            if let Some(fps_val) = fps {
                let spec = match fps_val {
                    Value::String(s) => s,
                    Value::Number(n) => n.to_string(),
                    other => {
                        return error_outcome(
                            "nle-export",
                            as_json,
                            CmdError::Io(format!("invalid fps field in JSON: {other}")),
                        );
                    }
                };
                if let Err(err) = apply_fps_spec(&spec, &mut opts) {
                    return error_outcome("nle-export", as_json, err);
                }
            }
            if let Some(df) = drop_frame {
                opts.drop_frame = df;
            }
            raw.into_iter().map(BakeTakeInput::into_take).collect()
        }
    };

    if let Some(p) = project_override {
        opts.project_name = p;
    }
    if let Some(e) = event_override {
        opts.event_name = e;
    }
    if let Some(spec) = fps_spec.as_deref() {
        if let Err(err) = apply_fps_spec(spec, &mut opts) {
            return error_outcome("nle-export", as_json, err);
        }
    }
    if let Some(df) = drop_frame_override {
        opts.drop_frame = df;
    }

    let rendered = match export_fmt {
        NleExportFormat::Fcpxml => export_nle_fcpxml(&takes, &opts),
        NleExportFormat::Json => export_nle_json(&takes, &opts).map(|s| format!("{s}\n")),
        NleExportFormat::Edl => export_nle_edl(&takes, &opts),
    };
    let payload = match rendered {
        Ok(p) => p,
        Err(e) => return error_outcome("nle-export", as_json, CmdError::View(e)),
    };

    if let Some(out_path) = output {
        if let Err(err) = write_output_bytes(&out_path, payload.as_bytes()) {
            return error_outcome("nle-export", as_json, err);
        }
        let timeline = match build_nle_timeline(&takes, &opts) {
            Ok(tl) => tl,
            Err(e) => return error_outcome("nle-export", as_json, CmdError::View(e)),
        };
        let fmt_label = match export_fmt {
            NleExportFormat::Fcpxml => "fcpxml",
            NleExportFormat::Json => "json",
            NleExportFormat::Edl => "edl",
        };
        let receipt = json!({
            "schema": "vulpine.audio_views.nle_export/1",
            "command": "nle-export",
            "ok": true,
            "format": fmt_label,
            "fps": timeline.fps,
            "fps_rational": timeline.fps_rational,
            "drop_frame": timeline.drop_frame,
            "tc_format": timeline.tc_format,
            "clip_count": timeline.clip_count,
            "total_timecode": timeline.total_timecode,
            "output": out_path.display().to_string(),
            "bytes_written": payload.len(),
        });
        let stdout = if as_json {
            format!("{}\n", pretty_json(&receipt))
        } else {
            format!(
                "wrote {} ({} clips, {fmt_label}, {}, {}, {} bytes)\n",
                out_path.display(),
                timeline.clip_count,
                timeline.tc_format,
                timeline.total_timecode,
                payload.len()
            )
        };
        return outcome(0, stdout, String::new());
    }
    outcome(0, payload, String::new())
}

pub fn run(argv: &[String]) -> Outcome {
    match argv.first().map(String::as_str) {
        Some("spectrogram") => run_spectrogram(&argv[1..]),
        Some("cues") => run_cues(&argv[1..]),
        Some("nle-export") => run_nle_export(&argv[1..]),
        Some("--help" | "-h") => outcome(0, format!("{USAGE}\n"), String::new()),
        Some(other) => outcome(
            64,
            String::new(),
            format!("vulpine audio: unknown view verb {other:?}\n{USAGE}\n"),
        ),
        None => outcome(
            64,
            String::new(),
            format!("vulpine audio: name a verb\n{USAGE}\n"),
        ),
    }
}

#[cfg(test)]
#[path = "audio_verbs_tests.rs"]
mod tests;
