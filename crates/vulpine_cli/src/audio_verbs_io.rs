//! Bounded WAV/JSON sample loading and safe file writes for `audio_verbs`.

use std::io::Write;
use std::path::Path;

use serde::Deserialize;

use crate::safe_io::{open_write_nofollow, read_regular_bounded};

use super::CmdError;

pub(super) const MAX_AUDIO_INPUT_BYTES: usize = 64 * 1024 * 1024;
pub(super) const MAX_JSON_INPUT_BYTES: usize = 16 * 1024 * 1024;

pub(super) fn write_output_bytes(path: &Path, bytes: &[u8]) -> Result<(), CmdError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| CmdError::Io(format!("create_dir_all {}: {e}", parent.display())))?;
        }
    }
    let mut file = open_write_nofollow(path, false, false, 0o644)
        .map_err(|e| CmdError::Io(format!("open {} for write: {e}", path.display())))?;
    file.write_all(bytes)
        .map_err(|e| CmdError::Io(format!("write {}: {e}", path.display())))
}

pub(super) fn parse_usize_flag(flag: &str, raw: &str) -> Result<usize, CmdError> {
    raw.parse::<usize>().map_err(|_| {
        CmdError::Usage(format!(
            "{flag} expects a non-negative integer, got {raw:?}"
        ))
    })
}

pub(super) fn parse_u32_flag(flag: &str, raw: &str) -> Result<u32, CmdError> {
    raw.parse::<u32>()
        .map_err(|_| CmdError::Usage(format!("{flag} expects a positive integer, got {raw:?}")))
}

pub(super) fn parse_u64_flag(flag: &str, raw: &str) -> Result<u64, CmdError> {
    raw.parse::<u64>().map_err(|_| {
        CmdError::Usage(format!(
            "{flag} expects a non-negative integer, got {raw:?}"
        ))
    })
}

pub(super) fn parse_f64_flag(flag: &str, raw: &str) -> Result<f64, CmdError> {
    let val = raw
        .parse::<f64>()
        .map_err(|_| CmdError::Usage(format!("{flag} expects a number, got {raw:?}")))?;
    if !val.is_finite() {
        return Err(CmdError::Usage(format!(
            "{flag} must be finite, got {raw:?}"
        )));
    }
    Ok(val)
}

fn le_u16(bytes: &[u8], off: usize) -> Result<u16, String> {
    let arr: [u8; 2] = bytes
        .get(off..off + 2)
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| "wav header is truncated".to_string())?;
    Ok(u16::from_le_bytes(arr))
}

fn le_u32(bytes: &[u8], off: usize) -> Result<u32, String> {
    let arr: [u8; 4] = bytes
        .get(off..off + 4)
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| "wav header is truncated".to_string())?;
    Ok(u32::from_le_bytes(arr))
}

pub(super) fn parse_wav_mono_f64(bytes: &[u8]) -> Result<(u32, Vec<f64>), String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("wav must start with a RIFF/WAVE header".into());
    }
    let riff_size = le_u32(bytes, 4)? as usize;
    let riff_end = 8usize
        .checked_add(riff_size)
        .ok_or_else(|| "wav RIFF size overflows".to_string())?
        .min(bytes.len());
    if riff_end < 12 {
        return Err("wav file is truncated".into());
    }
    let mut format_tag: Option<u16> = None;
    let mut channels: Option<u16> = None;
    let mut sample_rate_hz: Option<u32> = None;
    let mut bits_per_sample: Option<u16> = None;
    let mut data_slice: Option<&[u8]> = None;

    let mut pos = 12usize;
    while pos.saturating_add(8) <= riff_end {
        let id = &bytes[pos..pos + 4];
        let size = le_u32(bytes, pos + 4)? as usize;
        let data_start = pos + 8;
        let data_end = data_start
            .checked_add(size)
            .ok_or_else(|| "wav chunk size overflows".to_string())?;
        if data_end > riff_end {
            return Err("wav chunk is truncated".into());
        }
        let chunk = &bytes[data_start..data_end];
        if id == b"fmt " {
            if chunk.len() < 16 {
                return Err("wav fmt chunk is too short".into());
            }
            let raw_tag = le_u16(chunk, 0)?;
            let ch = le_u16(chunk, 2)?;
            let sr = le_u32(chunk, 4)?;
            let bps = le_u16(chunk, 14)?;
            let effective_tag = if raw_tag == 0xFFFE && chunk.len() >= 40 {
                le_u16(chunk, 24)?
            } else {
                raw_tag
            };
            format_tag = Some(effective_tag);
            channels = Some(ch);
            sample_rate_hz = Some(sr);
            bits_per_sample = Some(bps);
        } else if id == b"data" {
            data_slice = Some(chunk);
        }
        pos = data_end.saturating_add(size & 1);
    }

    let tag = format_tag.ok_or_else(|| "wav missing fmt chunk".to_string())?;
    let ch = usize::from(channels.unwrap_or(0));
    let sr = sample_rate_hz.unwrap_or(0);
    let bps = bits_per_sample.unwrap_or(0);
    let data = data_slice.ok_or_else(|| "wav missing data chunk".to_string())?;
    if ch == 0 || sr == 0 {
        return Err("wav fmt chunk has zero channels or sample rate".into());
    }
    let bytes_per_sample = match (tag, bps) {
        (1, 16) => 2usize,
        (1, 24) => 3usize,
        (3, 32) => 4usize,
        _ => {
            return Err(format!(
                "unsupported wav encoding (format_tag={tag}, bits_per_sample={bps}; supported: 16/24-bit PCM, 32-bit float)"
            ));
        }
    };
    let frame_bytes = ch
        .checked_mul(bytes_per_sample)
        .ok_or_else(|| "wav frame size overflow".to_string())?;
    if data.is_empty() || data.len() % frame_bytes != 0 {
        return Err("wav data chunk is empty or misaligned with frame size".into());
    }
    let frame_count = data.len() / frame_bytes;
    let mut out = Vec::with_capacity(frame_count);
    let ch_f64 = f64::from(u32::try_from(ch).map_err(|_| "too many wav channels".to_string())?);
    for frame in data.chunks_exact(frame_bytes) {
        let mut acc = 0.0_f64;
        for sample_bytes in frame.chunks_exact(bytes_per_sample) {
            let v = match (tag, bps) {
                (1, 16) => {
                    let s = i16::from_le_bytes([sample_bytes[0], sample_bytes[1]]);
                    f64::from(s) / 32_768.0
                }
                (1, 24) => {
                    let sign = if (sample_bytes[2] & 0x80) != 0 {
                        0xFF
                    } else {
                        0x00
                    };
                    let s = i32::from_le_bytes([
                        sample_bytes[0],
                        sample_bytes[1],
                        sample_bytes[2],
                        sign,
                    ]);
                    f64::from(s) / 8_388_608.0
                }
                (3, 32) => f64::from(f32::from_le_bytes([
                    sample_bytes[0],
                    sample_bytes[1],
                    sample_bytes[2],
                    sample_bytes[3],
                ])),
                _ => 0.0,
            };
            if !v.is_finite() {
                return Err("wav contains non-finite float sample".into());
            }
            acc += v;
        }
        out.push(acc / ch_f64);
    }
    Ok((sr, out))
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum SpectrogramJsonInput {
    Object {
        sample_rate_hz: Option<u32>,
        samples: Vec<f64>,
    },
    Samples(Vec<f64>),
}

pub(super) fn load_audio_samples(
    path: &Path,
    sample_rate_override: Option<u32>,
) -> Result<(u32, Vec<f64>), CmdError> {
    let bytes = read_regular_bounded(path, MAX_AUDIO_INPUT_BYTES, true)
        .map_err(|e| CmdError::Io(format!("read {}: {e}", path.display())))?;
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        let (sr, samples) = parse_wav_mono_f64(&bytes)
            .map_err(|e| CmdError::Io(format!("parse wav {}: {e}", path.display())))?;
        return Ok((sample_rate_override.unwrap_or(sr), samples));
    }
    let parsed: SpectrogramJsonInput = serde_json::from_slice(&bytes)
        .map_err(|e| CmdError::Io(format!("parse json samples {}: {e}", path.display())))?;
    match parsed {
        SpectrogramJsonInput::Object {
            sample_rate_hz,
            samples,
        } => {
            let sr = sample_rate_override.or(sample_rate_hz).ok_or_else(|| {
                CmdError::Usage(
                    "JSON sample input needs sample_rate_hz or --sample-rate <hz>".into(),
                )
            })?;
            Ok((sr, samples))
        }
        SpectrogramJsonInput::Samples(samples) => {
            let sr = sample_rate_override.ok_or_else(|| {
                CmdError::Usage("bare JSON sample array requires --sample-rate <hz>".into())
            })?;
            Ok((sr, samples))
        }
    }
}
