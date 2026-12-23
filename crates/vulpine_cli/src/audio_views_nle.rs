//! NLE timeline builder and FCPXML v1.11 / JSON serializers with XML escaping and rational frame-aligned timing.
//!
//! The outline of the FCPXML document is adapted from <https://github.com/bhubbard/auto-editor-rs> (Unlicense. No
//! copyright claimed: released into the public domain) and changed: rational times, escaping, markers, an asset per clip.

#[path = "audio_views_nle_smpte.rs"]
mod smpte;

pub use smpte::{
    export_nle_edl, format_smpte_timecode, format_smpte_timecode_frames,
    format_smpte_timecode_rational, format_smpte_timecode_with_mode, FrameRatePreset,
    NleExportFormat,
};

use serde::{Deserialize, Serialize};

use self::smpte::validate_drop_frame_rational;
use super::{require_finite_min, AudioViewError};

pub const FCPXML_VERSION: &str = "1.11";
const MAX_RATIONAL_DEN: u64 = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rational {
    pub num: u64,
    pub den: u64,
}

fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

impl Rational {
    pub fn new(num: u64, den: u64) -> Result<Self, AudioViewError> {
        if den == 0 {
            return Err(AudioViewError::invalid("rational denominator must be > 0"));
        }
        if num == 0 {
            return Ok(Self { num: 0, den: 1 });
        }
        let g = gcd_u64(num, den);
        Ok(Self {
            num: num / g,
            den: den / g,
        })
    }

    pub const fn zero() -> Self {
        Self { num: 0, den: 1 }
    }

    pub fn from_seconds_approx(seconds: f64) -> Result<Self, AudioViewError> {
        let val = require_finite_min("seconds", seconds, 0.0, false)?;
        if val == 0.0 {
            return Ok(Self::zero());
        }
        // Best rational approximation via continued fractions (matches Python Fraction.limit_denominator).
        let whole = val.floor();
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "non-negative finite value bounded before cast"
        )]
        let whole_u64 = if whole > (u64::MAX / 2) as f64 {
            return Err(AudioViewError::invalid("seconds exceeds rational range"));
        } else {
            whole as u64
        };
        let frac = val - whole;
        if frac < 1e-12 {
            return Ok(Self {
                num: whole_u64,
                den: 1,
            });
        }
        let mut p0: u64 = 0;
        let mut q0: u64 = 1;
        let mut p1: u64 = 1;
        let mut q1: u64 = 0;
        let mut x = frac;
        for _ in 0..64 {
            let a_f = x.floor();
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "continued-fraction quotient is non-negative"
            )]
            let a = a_f as u64;
            let p2 = match a.checked_mul(p1).and_then(|v| v.checked_add(p0)) {
                Some(v) => v,
                None => break,
            };
            let q2 = match a.checked_mul(q1).and_then(|v| v.checked_add(q0)) {
                Some(v) => v,
                None => break,
            };
            if q2 > MAX_RATIONAL_DEN {
                let k = (MAX_RATIONAL_DEN - q0) / q1.max(1);
                let cand_p = k * p1 + p0;
                let cand_q = k * q1 + q0;
                #[expect(clippy::cast_precision_loss, reason = "rational comparison")]
                let err_cand = ((cand_p as f64) / (cand_q as f64) - frac).abs();
                #[expect(clippy::cast_precision_loss, reason = "rational comparison")]
                let err_prev = ((p1 as f64) / (q1 as f64) - frac).abs();
                let (best_p, best_q) = if cand_q > 0 && err_cand < err_prev {
                    (cand_p, cand_q)
                } else {
                    (p1, q1)
                };
                let num = whole_u64
                    .checked_mul(best_q)
                    .and_then(|v| v.checked_add(best_p))
                    .ok_or_else(|| AudioViewError::invalid("rational numerator overflow"))?;
                return Self::new(num, best_q);
            }
            p0 = p1;
            q0 = q1;
            p1 = p2;
            q1 = q2;
            let rem = x - a_f;
            if rem < 1e-12 {
                break;
            }
            x = 1.0 / rem;
        }
        let num = whole_u64
            .checked_mul(q1)
            .and_then(|v| v.checked_add(p1))
            .ok_or_else(|| AudioViewError::invalid("rational numerator overflow"))?;
        Self::new(num, q1)
    }

    pub fn quantize_to_frame(
        seconds: f64,
        fps: Self,
        allow_zero: bool,
    ) -> Result<Self, AudioViewError> {
        if fps.den == 0 || fps.num == 0 {
            return Err(AudioViewError::invalid(
                "fps rational must be positive with denominator > 0",
            ));
        }
        let val = require_finite_min("seconds", seconds, 0.0, !allow_zero)?;
        if val == 0.0 {
            return Ok(Self::zero());
        }
        let frames_f = (val * fps.to_f64()).round();
        #[expect(
            clippy::cast_precision_loss,
            reason = "upper range guard before converting finite frame count to u64"
        )]
        let max_frames = (u64::MAX / 2) as f64;
        if !frames_f.is_finite() || frames_f > max_frames {
            return Err(AudioViewError::invalid(
                "frame-aligned time exceeds rational range",
            ));
        }
        let frames_u64 = crate::float_cast::to_u64(frames_f);
        let frames = if allow_zero {
            frames_u64
        } else {
            frames_u64.max(1)
        };
        let frame_dur = Self::new(fps.den, fps.num)?;
        let num = frames
            .checked_mul(frame_dur.num)
            .ok_or_else(|| AudioViewError::invalid("frame-aligned numerator overflow"))?;
        Self::new(num, frame_dur.den)
    }

    pub fn checked_add(self, other: Self) -> Result<Self, AudioViewError> {
        if self.den == 0 || other.den == 0 {
            return Err(AudioViewError::invalid("rational denominator must be > 0"));
        }
        let g = gcd_u64(self.den, other.den);
        let lhs = self
            .num
            .checked_mul(other.den / g)
            .ok_or_else(|| AudioViewError::invalid("rational addition overflow"))?;
        let rhs = other
            .num
            .checked_mul(self.den / g)
            .ok_or_else(|| AudioViewError::invalid("rational addition overflow"))?;
        let num = lhs
            .checked_add(rhs)
            .ok_or_else(|| AudioViewError::invalid("rational addition overflow"))?;
        let den = (self.den / g)
            .checked_mul(other.den)
            .ok_or_else(|| AudioViewError::invalid("rational denominator overflow"))?;
        Self::new(num, den)
    }

    pub fn reciprocal(self) -> Result<Self, AudioViewError> {
        if self.num == 0 {
            return Err(AudioViewError::invalid("cannot invert zero rational"));
        }
        Self::new(self.den, self.num)
    }

    pub fn to_f64(self) -> f64 {
        #[expect(clippy::cast_precision_loss, reason = "rational seconds to f64")]
        {
            (self.num as f64) / (self.den as f64)
        }
    }

    pub fn format_fcpxml(self) -> String {
        if self.num == 0 {
            "0s".to_owned()
        } else if self.den == 1 {
            format!("{}s", self.num)
        } else {
            format!("{}/{}s", self.num, self.den)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkerKind {
    Standard,
    Chapter,
    TakeStart,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TakeMarker {
    pub offset_s: f64,
    pub label: String,
    pub note: String,
    pub kind: MarkerKind,
}

impl TakeMarker {
    pub fn new(
        offset_s: f64,
        label: impl Into<String>,
        note: impl Into<String>,
        kind: MarkerKind,
    ) -> Result<Self, AudioViewError> {
        let off = require_finite_min("offset_s", offset_s, 0.0, false)?;
        let clean = label.into().trim().to_owned();
        if clean.is_empty() {
            return Err(AudioViewError::invalid("marker label must be non-empty"));
        }
        Ok(Self {
            offset_s: off,
            label: clean,
            note: note.into(),
            kind,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BakeTake {
    pub take_id: String,
    pub path: String,
    pub duration_s: f64,
    pub label: String,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub pcm_format: String,
    pub gap_after_s: f64,
    pub markers: Vec<TakeMarker>,
}

impl BakeTake {
    pub fn new(
        take_id: impl Into<String>,
        path: impl Into<String>,
        duration_s: f64,
    ) -> Result<Self, AudioViewError> {
        let id = take_id.into();
        let raw_path = path.into();
        let take = Self {
            take_id: id,
            path: raw_path,
            duration_s,
            label: String::new(),
            sample_rate_hz: 48_000,
            channels: 1,
            pcm_format: "lpcm_f32".to_owned(),
            gap_after_s: 0.0,
            markers: Vec::new(),
        };
        take.validate()?;
        Ok(take)
    }

    pub fn validate(&self) -> Result<(), AudioViewError> {
        if self.take_id.trim().is_empty() {
            return Err(AudioViewError::invalid("take_id must be non-empty"));
        }
        if self.path.trim().is_empty() {
            return Err(AudioViewError::invalid("path must be non-empty"));
        }
        let dur = require_finite_min("duration_s", self.duration_s, 0.0, true)?;
        if self.sample_rate_hz == 0 {
            return Err(AudioViewError::invalid("sample_rate_hz must be >= 1"));
        }
        if self.channels == 0 {
            return Err(AudioViewError::invalid("channels must be >= 1"));
        }
        require_finite_min("gap_after_s", self.gap_after_s, 0.0, false)?;
        for m in &self.markers {
            let off = require_finite_min("offset_s", m.offset_s, 0.0, false)?;
            if m.label.trim().is_empty() {
                return Err(AudioViewError::invalid("marker label must be non-empty"));
            }
            if off > dur {
                return Err(AudioViewError::invalid(format!(
                    "marker offset {off}s exceeds take duration {dur}s"
                )));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NleTimelineOptions {
    pub project_name: String,
    pub event_name: String,
    pub fps: f64,
    #[serde(default)]
    pub fps_preset: Option<FrameRatePreset>,
    #[serde(default)]
    pub drop_frame: bool,
    pub include_take_markers: bool,
    pub frame_align: bool,
}

impl Default for NleTimelineOptions {
    fn default() -> Self {
        Self {
            // What an editor shows when the caller names neither.
            project_name: "Vulpine Audio".to_owned(),
            event_name: "Takes".to_owned(),
            fps: 24.0,
            fps_preset: None,
            drop_frame: false,
            include_take_markers: true,
            frame_align: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineMarker {
    pub take_id: String,
    pub offset_in_clip_s: f64,
    pub offset_in_clip_fcpx: String,
    pub timeline_offset_s: f64,
    pub timeline_offset_fcpx: String,
    pub timecode_smpte: String,
    pub timecode_ms: u64,
    pub label: String,
    pub note: String,
    pub kind: MarkerKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineClip {
    pub index: usize,
    pub take_id: String,
    pub label: String,
    pub path: String,
    pub file_uri: String,
    pub offset_s: f64,
    pub duration_s: f64,
    pub end_s: f64,
    pub gap_after_s: f64,
    pub offset_fcpx: String,
    pub duration_fcpx: String,
    pub offset_smpte: String,
    pub end_smpte: String,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub pcm_format: String,
    pub markers: Vec<TimelineMarker>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NleTimeline {
    pub schema: String,
    pub fcpxml_version: String,
    pub project_name: String,
    pub event_name: String,
    pub fps: f64,
    pub fps_rational: Rational,
    pub drop_frame: bool,
    pub tc_format: String,
    pub frame_duration_fcpx: String,
    pub sample_rate_hz: u32,
    pub audio_layout: String,
    pub clip_count: usize,
    pub total_duration_s: f64,
    pub total_duration_fcpx: String,
    pub total_timecode: String,
    pub clips: Vec<TimelineClip>,
    pub markers: Vec<TimelineMarker>,
}

pub fn escape_xml_attr(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' => out.push_str("&#9;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            c if c.is_control() || matches!(c, '\u{FFFE}' | '\u{FFFF}') => {}
            _ => out.push(ch),
        }
    }
    out
}

pub fn path_to_file_uri(raw_path: &str) -> String {
    if raw_path.starts_with("file://") {
        return raw_path.to_owned();
    }
    let posix = raw_path.replace('\\', "/");
    let prefix = if posix.starts_with('/') {
        "file://"
    } else {
        "file:///"
    };
    let mut out = String::with_capacity(prefix.len() + posix.len());
    out.push_str(prefix);
    for byte in posix.as_bytes() {
        let is_unreserved =
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~' | b'/' | b':');
        if is_unreserved {
            out.push(char::from(*byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn to_timeline_rational(
    seconds: f64,
    fps_frac: Rational,
    frame_align: bool,
    allow_zero: bool,
) -> Result<Rational, AudioViewError> {
    if frame_align {
        Rational::quantize_to_frame(seconds, fps_frac, allow_zero)
    } else {
        Rational::from_seconds_approx(seconds)
    }
}

fn resolve_timeline_fps(
    opts: &NleTimelineOptions,
) -> Result<(Rational, f64, Option<FrameRatePreset>), AudioViewError> {
    let (fps_frac, rate, preset) = if let Some(preset) = opts.fps_preset {
        let r = preset.rational();
        (r, r.to_f64(), Some(preset))
    } else {
        let rate = require_finite_min("fps", opts.fps, 0.0, true)?;
        if let Some(preset) = FrameRatePreset::from_fps_approx(rate) {
            let r = preset.rational();
            let resolved_rate = if matches!(
                preset,
                FrameRatePreset::Ntsc23_976
                    | FrameRatePreset::Ntsc29_97
                    | FrameRatePreset::Ntsc59_94
            ) {
                r.to_f64()
            } else {
                rate
            };
            (r, resolved_rate, Some(preset))
        } else {
            (Rational::from_seconds_approx(rate)?, rate, None)
        }
    };
    validate_drop_frame_rational(fps_frac, opts.drop_frame)?;
    Ok((fps_frac, rate, preset))
}

pub fn build_nle_timeline(
    takes: &[BakeTake],
    opts: &NleTimelineOptions,
) -> Result<NleTimeline, AudioViewError> {
    if takes.is_empty() {
        return Err(AudioViewError::invalid("takes must not be empty"));
    }
    let (fps_frac, rate, _preset) = resolve_timeline_fps(opts)?;
    let frame_dur = fps_frac.reciprocal()?;
    let drop_frame = opts.drop_frame;

    let mut running = Rational::zero();
    let mut clips = Vec::with_capacity(takes.len());
    let mut all_markers = Vec::new();

    for (idx, take) in takes.iter().enumerate() {
        take.validate()?;
        let dur_frac = to_timeline_rational(take.duration_s, fps_frac, opts.frame_align, false)?;
        let gap_frac = to_timeline_rational(take.gap_after_s, fps_frac, opts.frame_align, true)?;
        let offset_s = running.to_f64();
        let end_frac = running.checked_add(dur_frac)?;
        let end_s = end_frac.to_f64();
        let clip_name = if take.label.is_empty() {
            take.take_id.clone()
        } else {
            take.label.clone()
        };

        let mut clip_markers = Vec::new();
        if opts.include_take_markers {
            let boundary = TimelineMarker {
                take_id: take.take_id.clone(),
                offset_in_clip_s: 0.0,
                offset_in_clip_fcpx: "0s".to_owned(),
                timeline_offset_s: offset_s,
                timeline_offset_fcpx: running.format_fcpxml(),
                timecode_smpte: format_smpte_timecode_rational(running, fps_frac, drop_frame)?,
                timecode_ms: crate::float_cast::to_u64((offset_s * 1000.0).round()),
                label: clip_name.clone(),
                note: format!("take:{}", take.take_id),
                kind: MarkerKind::TakeStart,
            };
            all_markers.push(boundary.clone());
            clip_markers.push(boundary);
        }

        for marker in &take.markers {
            let m_off_frac =
                to_timeline_rational(marker.offset_s, fps_frac, opts.frame_align, true)?;
            let m_tl_frac = running.checked_add(m_off_frac)?;
            let m_tl_s = m_tl_frac.to_f64();
            let entry = TimelineMarker {
                take_id: take.take_id.clone(),
                offset_in_clip_s: m_off_frac.to_f64(),
                offset_in_clip_fcpx: m_off_frac.format_fcpxml(),
                timeline_offset_s: m_tl_s,
                timeline_offset_fcpx: m_tl_frac.format_fcpxml(),
                timecode_smpte: format_smpte_timecode_rational(m_tl_frac, fps_frac, drop_frame)?,
                timecode_ms: crate::float_cast::to_u64((m_tl_s * 1000.0).round()),
                label: marker.label.trim().to_owned(),
                note: marker.note.clone(),
                kind: marker.kind,
            };
            all_markers.push(entry.clone());
            clip_markers.push(entry);
        }

        clips.push(TimelineClip {
            index: idx,
            take_id: take.take_id.clone(),
            label: clip_name,
            path: take.path.clone(),
            file_uri: path_to_file_uri(&take.path),
            offset_s,
            duration_s: dur_frac.to_f64(),
            end_s,
            gap_after_s: gap_frac.to_f64(),
            offset_fcpx: running.format_fcpxml(),
            duration_fcpx: dur_frac.format_fcpxml(),
            offset_smpte: format_smpte_timecode_rational(running, fps_frac, drop_frame)?,
            end_smpte: format_smpte_timecode_rational(end_frac, fps_frac, drop_frame)?,
            sample_rate_hz: take.sample_rate_hz,
            channels: take.channels,
            pcm_format: take.pcm_format.clone(),
            markers: clip_markers,
        });
        running = end_frac.checked_add(gap_frac)?;
    }

    let total_s = running.to_f64();
    let seq_rate = takes[0].sample_rate_hz;
    let seq_channels = takes.iter().map(|t| t.channels).max().unwrap_or(1);
    Ok(NleTimeline {
        schema: "vulpine.audio_views.timeline/1".to_owned(),
        fcpxml_version: FCPXML_VERSION.to_owned(),
        project_name: opts.project_name.clone(),
        event_name: opts.event_name.clone(),
        fps: rate,
        fps_rational: fps_frac,
        drop_frame,
        tc_format: if drop_frame { "DF" } else { "NDF" }.to_owned(),
        frame_duration_fcpx: frame_dur.format_fcpxml(),
        sample_rate_hz: seq_rate,
        audio_layout: if seq_channels >= 2 {
            "stereo".to_owned()
        } else {
            "mono".to_owned()
        },
        clip_count: clips.len(),
        total_duration_s: total_s,
        total_duration_fcpx: running.format_fcpxml(),
        total_timecode: format_smpte_timecode_rational(running, fps_frac, drop_frame)?,
        clips,
        markers: all_markers,
    })
}

pub fn export_nle_json(
    takes: &[BakeTake],
    opts: &NleTimelineOptions,
) -> Result<String, AudioViewError> {
    let timeline = build_nle_timeline(takes, opts)?;
    serde_json::to_string_pretty(&timeline)
        .map_err(|err| AudioViewError::invalid(format!("json encode failed: {err}")))
}

pub fn export_nle_fcpxml(
    takes: &[BakeTake],
    opts: &NleTimelineOptions,
) -> Result<String, AudioViewError> {
    let timeline = build_nle_timeline(takes, opts)?;
    let fps_int = crate::float_cast::to_u64(timeline.fps.round()).max(1);
    let format_name = opts
        .fps_preset
        .or_else(|| FrameRatePreset::from_fps_approx(timeline.fps))
        .map_or_else(
            || format!("FFVideoFormat1080p{fps_int}"),
            |p| p.fcpxml_format_name().to_owned(),
        );
    let audio_rate_label = match timeline.sample_rate_hz {
        48_000 => "48k".to_owned(),
        44_100 => "44.1k".to_owned(),
        hz => hz.to_string(),
    };

    let mut xml = String::with_capacity(512 + timeline.clips.len() * 320);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<!DOCTYPE fcpxml>\n");
    xml.push_str(&format!("<fcpxml version=\"{FCPXML_VERSION}\">\n"));
    xml.push_str("  <resources>\n");
    xml.push_str(&format!(
        "    <format id=\"r1\" name=\"{}\" frameDuration=\"{}\" width=\"1920\" height=\"1080\"/>\n",
        escape_xml_attr(&format_name),
        escape_xml_attr(&timeline.frame_duration_fcpx)
    ));

    for (idx, clip) in timeline.clips.iter().enumerate() {
        let asset_id = format!("r{}", idx + 2);
        xml.push_str(&format!(
            "    <asset id=\"{asset_id}\" name=\"{}\" src=\"{}\" start=\"0s\" duration=\"{}\" hasAudio=\"1\" audioSources=\"1\" audioChannels=\"{}\" audioRate=\"{}\"/>\n",
            escape_xml_attr(&clip.label),
            escape_xml_attr(&clip.file_uri),
            escape_xml_attr(&clip.duration_fcpx),
            clip.channels,
            clip.sample_rate_hz,
        ));
    }
    xml.push_str("  </resources>\n");
    xml.push_str("  <library>\n");
    xml.push_str(&format!(
        "    <event name=\"{}\">\n",
        escape_xml_attr(&timeline.event_name)
    ));
    xml.push_str(&format!(
        "      <project name=\"{}\">\n",
        escape_xml_attr(&timeline.project_name)
    ));
    xml.push_str(&format!(
        "        <sequence format=\"r1\" duration=\"{}\" tcStart=\"0s\" tcFormat=\"{}\" audioLayout=\"{}\" audioRate=\"{}\">\n",
        escape_xml_attr(&timeline.total_duration_fcpx),
        escape_xml_attr(&timeline.tc_format),
        escape_xml_attr(&timeline.audio_layout),
        escape_xml_attr(&audio_rate_label),
    ));
    xml.push_str("          <spine>\n");

    for (idx, clip) in timeline.clips.iter().enumerate() {
        let asset_id = format!("r{}", idx + 2);
        let clip_head = format!(
            "            <asset-clip ref=\"{asset_id}\" offset=\"{}\" name=\"{}\" start=\"0s\" duration=\"{}\" audioRole=\"dialogue\"",
            escape_xml_attr(&clip.offset_fcpx),
            escape_xml_attr(&clip.label),
            escape_xml_attr(&clip.duration_fcpx),
        );
        if clip.markers.is_empty() {
            xml.push_str(&clip_head);
            xml.push_str("/>\n");
        } else {
            xml.push_str(&clip_head);
            xml.push_str(">\n");
            for marker in &clip.markers {
                let tag = match marker.kind {
                    MarkerKind::Chapter => "chapter-marker",
                    MarkerKind::Standard | MarkerKind::TakeStart => "marker",
                };
                xml.push_str(&format!(
                    "              <{tag} start=\"{}\" duration=\"{}\" value=\"{}\"",
                    escape_xml_attr(&marker.offset_in_clip_fcpx),
                    escape_xml_attr(&timeline.frame_duration_fcpx),
                    escape_xml_attr(&marker.label),
                ));
                if !marker.note.is_empty() {
                    xml.push_str(&format!(" note=\"{}\"", escape_xml_attr(&marker.note)));
                }
                xml.push_str("/>\n");
            }
            xml.push_str("            </asset-clip>\n");
        }
    }

    xml.push_str("          </spine>\n");
    xml.push_str("        </sequence>\n");
    xml.push_str("      </project>\n");
    xml.push_str("    </event>\n");
    xml.push_str("  </library>\n");
    xml.push_str("</fcpxml>\n");
    Ok(xml)
}
