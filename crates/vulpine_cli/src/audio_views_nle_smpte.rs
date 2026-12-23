//! NTSC rational frame-rate presets, SMPTE ST 12M drop-frame (`;`) / non-drop-frame (`:`) timecode,
//! and CMX 3600 EDL export over `audio_views::nle`.

use serde::{Deserialize, Serialize};

use super::super::{require_finite_min, AudioViewError};
use super::{build_nle_timeline, BakeTake, MarkerKind, NleTimelineOptions, Rational};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameRatePreset {
    Ntsc23_976,
    Fps24,
    Fps25,
    Ntsc29_97,
    Fps30,
    Ntsc59_94,
    Fps60,
}

impl FrameRatePreset {
    pub fn parse(spec: &str) -> Result<Self, AudioViewError> {
        match spec.trim().to_ascii_lowercase().as_str() {
            "23.976" | "23.98" | "24000/1001" | "ntsc23_976" | "ntsc-23.976" => {
                Ok(Self::Ntsc23_976)
            }
            "24" | "24.0" | "24/1" | "fps24" => Ok(Self::Fps24),
            "25" | "25.0" | "25/1" | "fps25" => Ok(Self::Fps25),
            "29.97" | "30000/1001" | "ntsc29_97" | "ntsc-29.97" => Ok(Self::Ntsc29_97),
            "30" | "30.0" | "30/1" | "fps30" => Ok(Self::Fps30),
            "59.94" | "60000/1001" | "ntsc59_94" | "ntsc-59.94" => Ok(Self::Ntsc59_94),
            "60" | "60.0" | "60/1" | "fps60" => Ok(Self::Fps60),
            other => Err(AudioViewError::invalid(format!(
                "unsupported fps preset '{other}' (expected 23.976, 24, 25, 29.97, 30, 59.94, or 60)"
            ))),
        }
    }

    pub fn from_fps_approx(fps: f64) -> Option<Self> {
        if !fps.is_finite() || fps <= 0.0 {
            return None;
        }
        if (fps - 24_000.0 / 1_001.0).abs() < 0.005 {
            Some(Self::Ntsc23_976)
        } else if (fps - 24.0).abs() < 1e-6 {
            Some(Self::Fps24)
        } else if (fps - 25.0).abs() < 1e-6 {
            Some(Self::Fps25)
        } else if (fps - 30_000.0 / 1_001.0).abs() < 0.005 {
            Some(Self::Ntsc29_97)
        } else if (fps - 30.0).abs() < 1e-6 {
            Some(Self::Fps30)
        } else if (fps - 60_000.0 / 1_001.0).abs() < 0.005 {
            Some(Self::Ntsc59_94)
        } else if (fps - 60.0).abs() < 1e-6 {
            Some(Self::Fps60)
        } else {
            None
        }
    }

    pub const fn rational(self) -> Rational {
        match self {
            Self::Ntsc23_976 => Rational {
                num: 24_000,
                den: 1_001,
            },
            Self::Fps24 => Rational { num: 24, den: 1 },
            Self::Fps25 => Rational { num: 25, den: 1 },
            Self::Ntsc29_97 => Rational {
                num: 30_000,
                den: 1_001,
            },
            Self::Fps30 => Rational { num: 30, den: 1 },
            Self::Ntsc59_94 => Rational {
                num: 60_000,
                den: 1_001,
            },
            Self::Fps60 => Rational { num: 60, den: 1 },
        }
    }

    pub const fn frame_duration(self) -> Rational {
        let r = self.rational();
        Rational {
            num: r.den,
            den: r.num,
        }
    }

    pub const fn nominal_fps(self) -> u64 {
        match self {
            Self::Ntsc23_976 | Self::Fps24 => 24,
            Self::Fps25 => 25,
            Self::Ntsc29_97 | Self::Fps30 => 30,
            Self::Ntsc59_94 | Self::Fps60 => 60,
        }
    }

    pub const fn supports_drop_frame(self) -> bool {
        matches!(self, Self::Ntsc29_97 | Self::Ntsc59_94)
    }

    pub const fn drop_frames_per_minute(self) -> u64 {
        match self {
            Self::Ntsc29_97 => 2,
            Self::Ntsc59_94 => 4,
            _ => 0,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Ntsc23_976 => "23.976",
            Self::Fps24 => "24",
            Self::Fps25 => "25",
            Self::Ntsc29_97 => "29.97",
            Self::Fps30 => "30",
            Self::Ntsc59_94 => "59.94",
            Self::Fps60 => "60",
        }
    }

    pub const fn fcpxml_format_name(self) -> &'static str {
        match self {
            Self::Ntsc23_976 => "FFVideoFormat1080p2398",
            Self::Fps24 => "FFVideoFormat1080p24",
            Self::Fps25 => "FFVideoFormat1080p25",
            Self::Ntsc29_97 => "FFVideoFormat1080p2997",
            Self::Fps30 => "FFVideoFormat1080p30",
            Self::Ntsc59_94 => "FFVideoFormat1080p5994",
            Self::Fps60 => "FFVideoFormat1080p60",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NleExportFormat {
    Fcpxml,
    Json,
    Edl,
}

impl NleExportFormat {
    pub fn parse(spec: &str) -> Result<Self, AudioViewError> {
        match spec.trim().to_ascii_lowercase().as_str() {
            "fcpxml" | "xml" => Ok(Self::Fcpxml),
            "json" => Ok(Self::Json),
            "edl" | "cmx3600" => Ok(Self::Edl),
            other => Err(AudioViewError::invalid(format!(
                "unsupported nle-export format '{other}' (expected fcpxml, json, or edl)"
            ))),
        }
    }
}

pub fn format_smpte_timecode_frames(
    total_frames: u64,
    nominal_fps: u64,
    drop_frame: bool,
) -> Result<String, AudioViewError> {
    if nominal_fps == 0 {
        return Err(AudioViewError::invalid("nominal_fps must be >= 1"));
    }
    let (adjusted, sep) = if drop_frame {
        let drop = match nominal_fps {
            30 => 2_u64,
            60 => 4_u64,
            _ => {
                return Err(AudioViewError::invalid(
                    "drop-frame timecode is only valid for 29.97 (30 nominal) and 59.94 (60 nominal) NTSC frame rates",
                ));
            }
        };
        // SMPTE ST 12M: drop `drop` frame numbers at the start of every minute except every 10th minute.
        let frames_per_10min = 10 * 60 * nominal_fps - 9 * drop;
        let frames_per_min_non_ten = 60 * nominal_fps - drop;
        let d = total_frames / frames_per_10min;
        let m = total_frames % frames_per_10min;
        let dropped_in_block = if m < drop {
            0
        } else {
            drop.checked_mul((m - drop) / frames_per_min_non_ten)
                .ok_or_else(|| AudioViewError::invalid("drop-frame timecode overflow"))?
        };
        let ten_min_drops = (9 * drop)
            .checked_mul(d)
            .ok_or_else(|| AudioViewError::invalid("drop-frame timecode overflow"))?;
        let adj = total_frames
            .checked_add(ten_min_drops)
            .and_then(|v| v.checked_add(dropped_in_block))
            .ok_or_else(|| AudioViewError::invalid("drop-frame timecode overflow"))?;
        (adj, ';')
    } else {
        (total_frames, ':')
    };
    let total_secs = adjusted / nominal_fps;
    let frames = adjusted % nominal_fps;
    let hours = total_secs / 3600;
    let rem = total_secs % 3600;
    let minutes = rem / 60;
    let secs = rem % 60;
    Ok(format!("{hours:02}:{minutes:02}:{secs:02}{sep}{frames:02}"))
}

pub(super) fn validate_drop_frame_rational(
    fps: Rational,
    drop_frame: bool,
) -> Result<(), AudioViewError> {
    if !drop_frame {
        return Ok(());
    }
    if fps == FrameRatePreset::Ntsc29_97.rational() || fps == FrameRatePreset::Ntsc59_94.rational()
    {
        Ok(())
    } else {
        Err(AudioViewError::invalid(
            "drop-frame timecode requires 29.97 (30000/1001) or 59.94 (60000/1001) NTSC frame rate",
        ))
    }
}

pub fn format_smpte_timecode_rational(
    time: Rational,
    fps: Rational,
    drop_frame: bool,
) -> Result<String, AudioViewError> {
    if time.den == 0 || fps.den == 0 || fps.num == 0 {
        return Err(AudioViewError::invalid(
            "rational time and positive fps must have denominator > 0",
        ));
    }
    validate_drop_frame_rational(fps, drop_frame)?;
    let num = u128::from(time.num) * u128::from(fps.num);
    let den = u128::from(time.den) * u128::from(fps.den);
    let total_frames = u64::try_from((num + den / 2) / den)
        .map_err(|_| AudioViewError::invalid("timecode frame count overflow"))?;
    let nominal_fps = crate::float_cast::to_u64(fps.to_f64().round()).max(1);
    format_smpte_timecode_frames(total_frames, nominal_fps, drop_frame)
}

pub fn format_smpte_timecode_with_mode(
    seconds: f64,
    fps: Rational,
    drop_frame: bool,
) -> Result<String, AudioViewError> {
    let val = require_finite_min("seconds", seconds, 0.0, false)?;
    if fps.den == 0 || fps.num == 0 {
        return Err(AudioViewError::invalid(
            "fps rational must be positive with denominator > 0",
        ));
    }
    validate_drop_frame_rational(fps, drop_frame)?;
    let frames_f = (val * fps.to_f64()).round();
    #[expect(
        clippy::cast_precision_loss,
        reason = "upper range guard before converting finite frame count to u64"
    )]
    let max_frames = (u64::MAX / 2) as f64;
    if !frames_f.is_finite() || frames_f > max_frames {
        return Err(AudioViewError::invalid("timecode frame count overflow"));
    }
    let total_frames = crate::float_cast::to_u64(frames_f);
    let nominal_fps = crate::float_cast::to_u64(fps.to_f64().round()).max(1);
    format_smpte_timecode_frames(total_frames, nominal_fps, drop_frame)
}

pub fn format_smpte_timecode(seconds: f64, fps: f64) -> Result<String, AudioViewError> {
    let val = require_finite_min("seconds", seconds, 0.0, false)?;
    let rate = require_finite_min("fps", fps, 0.0, true)?;
    let frames_f = (val * rate).round();
    #[expect(
        clippy::cast_precision_loss,
        reason = "upper range guard before converting finite frame count to u64"
    )]
    let max_frames = (u64::MAX / 2) as f64;
    if !frames_f.is_finite() || frames_f > max_frames {
        return Err(AudioViewError::invalid("timecode frame count overflow"));
    }
    let fps_int = crate::float_cast::to_u64(rate.round()).max(1);
    let total_frames = crate::float_cast::to_u64(frames_f);
    format_smpte_timecode_frames(total_frames, fps_int, false)
}

fn sanitize_edl_text(input: &str) -> String {
    input
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_owned()
}

fn edl_reel_name(take_id: &str) -> String {
    let clean: String = take_id
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(8)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if clean.is_empty() {
        "AX".to_owned()
    } else {
        clean
    }
}

pub fn export_nle_edl(
    takes: &[BakeTake],
    opts: &NleTimelineOptions,
) -> Result<String, AudioViewError> {
    let timeline = build_nle_timeline(takes, opts)?;
    let nominal_fps = crate::float_cast::to_u64(timeline.fps.round()).max(1);
    let src_in = format_smpte_timecode_frames(0, nominal_fps, timeline.drop_frame)?;
    let fcm = if timeline.drop_frame {
        "DROP FRAME"
    } else {
        "NON-DROP FRAME"
    };
    let mut edl = String::with_capacity(256 + timeline.clips.len() * 192);
    edl.push_str(&format!(
        "TITLE: {}\nFCM: {fcm}\n\n",
        sanitize_edl_text(&timeline.project_name)
    ));
    for (idx, clip) in timeline.clips.iter().enumerate() {
        let edit_num = idx + 1;
        let reel = edl_reel_name(&clip.take_id);
        let track = if clip.channels >= 2 { "AA" } else { "A" };
        let src_out = format_smpte_timecode_with_mode(
            clip.duration_s,
            timeline.fps_rational,
            timeline.drop_frame,
        )?;
        edl.push_str(&format!(
            "{edit_num:03}  {reel:<8} {track:<5} C        {src_in} {src_out} {} {}\n",
            clip.offset_smpte, clip.end_smpte
        ));
        edl.push_str(&format!(
            "* FROM CLIP NAME: {}\n",
            sanitize_edl_text(&clip.label)
        ));
        edl.push_str(&format!(
            "* SOURCE FILE: {}\n",
            sanitize_edl_text(&clip.path)
        ));
        for marker in &clip.markers {
            let color = match marker.kind {
                MarkerKind::Chapter => "RED",
                MarkerKind::TakeStart => "GREEN",
                MarkerKind::Standard => "BLUE",
            };
            let label = sanitize_edl_text(&marker.label);
            let note = sanitize_edl_text(&marker.note);
            if note.is_empty() {
                edl.push_str(&format!(
                    "* LOC: {} {color:<6} {label}\n",
                    marker.timecode_smpte
                ));
            } else {
                edl.push_str(&format!(
                    "* LOC: {} {color:<6} {label} ({note})\n",
                    marker.timecode_smpte
                ));
            }
        }
        edl.push('\n');
    }
    Ok(edl)
}

#[cfg(test)]
mod boundary_tests {
    use super::*;

    #[test]
    fn smpte_timecode_rejects_overflowing_seconds() {
        assert!(format_smpte_timecode(f64::MAX, 30.0).is_err());
        assert!(format_smpte_timecode_with_mode(
            f64::MAX,
            FrameRatePreset::Fps30.rational(),
            false
        )
        .is_err());
    }
}
