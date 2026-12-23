//! `vulpine messages list | bind | unbind | grant | revoke`: the operator's door onto
//! the gateway's message book, the same owner-local Admin request (`PeerMessages`) the Admin sends, through
//! the owner-socket client (the marker check and every response bound). A client never binds or grants
//! itself: two devices message each other only after the operator binds each to a label and grants the pair here.
//!
//! JSON when stdout is not a terminal or `--json`. Exit codes: 0 done, 1 refused (the gateway's closed word), 2 I/O
//! (no socket, a bad answer), 64 usage.

use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use vulpine_protocol::{
    validate_peer_messages_op, AdminPeerBook, AdminPeerMessagesOp, AdminPeerVoice, AdminRequest,
    AdminResponse, PEER_VOICE_MAX_BYTES, PEER_VOICE_MAX_MS, PEER_VOICE_RATES,
};

use crate::ext_pack_gateway::{Link, SocketLink};
use crate::tool_verbs::Outcome;

/// Maximum WAV file bytes read from disk (1 MiB PCM cap + 64 KiB for RIFF/header chunks).
const MAX_WAV_FILE_BYTES: usize = PEER_VOICE_MAX_BYTES + 64 * 1024;

pub const USAGE: &str = "usage: vulpine messages list [--json]
       vulpine messages bind <label> [--device <short id>] [--json]
       vulpine messages unbind <label> [--json]
       vulpine messages grant <label> <label> [--json]
       vulpine messages revoke <label> <label> [--json]
       vulpine messages send <label> (<text> --admin-dir <dir> | --wav <file>) [--json]

  The gateway's message book, over its admin socket (owner-local). list shows the labels, the grants and
  the devices seated now (a client that declared peer_messages), each by its short id and the room its hello
  declared. bind names a device by a label: --device takes its short id from list; without it, the one seated
  device that declared <label> as its room. grant lets two labels message each other; unbind and revoke undo.
  send here speaks as the gateway itself: a mono 16-bit PCM WAV (16/24/48 kHz), or a typed line when --admin-dir
  names the socket folder. A typed line without --admin-dir is this machine's own (vulpine messages send --help).
  Quote a label with a space (\"the phone\"); a text that starts with a dash goes after --. --admin-dir <dir> reads another Admin socket folder.
  Exit codes: 0 done, 1 refused, 2 I/O, 64 usage.";

fn usage(message: &str) -> Outcome {
    Outcome {
        code: 64,
        stdout: String::new(),
        stderr: format!("{message}\n{USAGE}\n"),
    }
}

struct Args {
    positional: Vec<String>,
    json: bool,
    device: Option<String>,
    wav: Option<PathBuf>,
    admin_dir: Option<PathBuf>,
}

fn parse(rest: &[String], default_json: bool) -> Result<Args, String> {
    let mut args = Args {
        positional: Vec::new(),
        json: default_json,
        device: None,
        wav: None,
        admin_dir: None,
    };
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        let mut value = |flag: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match arg.as_str() {
            "--json" => args.json = true,
            "--device" => args.device = Some(value("--device")?),
            "--wav" => args.wav = Some(PathBuf::from(value("--wav")?)),
            "--admin-dir" => args.admin_dir = Some(PathBuf::from(value("--admin-dir")?)),
            // Everything after it is words: a text may start with a dash.
            "--" => args.positional.extend(it.by_ref().cloned()),
            flag if flag.starts_with('-') => return Err(format!("unknown flag {flag}")),
            word => args.positional.push(word.to_string()),
        }
    }
    Ok(args)
}

enum OpError {
    Usage(String),
    Io(String),
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn wav_u16(bytes: &[u8], off: usize) -> Result<u16, String> {
    let arr: [u8; 2] = bytes
        .get(off..off + 2)
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| "wav header is truncated".to_string())?;
    Ok(u16::from_le_bytes(arr))
}

fn wav_u32(bytes: &[u8], off: usize) -> Result<u32, String> {
    let arr: [u8; 4] = bytes
        .get(off..off + 4)
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| "wav header is truncated".to_string())?;
    Ok(u32::from_le_bytes(arr))
}

/// Parse a mono 16-bit little-endian PCM WAV at 16/24/48 kHz inside the message caps.
pub(crate) fn parse_voice_wav(bytes: &[u8]) -> Result<AdminPeerVoice, String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("wav must start with a RIFF/WAVE header".into());
    }
    let riff_size = wav_u32(bytes, 4)? as usize;
    if riff_size < 4 {
        return Err("wav RIFF size is malformed".into());
    }
    let riff_end = 8usize
        .checked_add(riff_size)
        .ok_or_else(|| "wav RIFF size overflows".to_string())?;
    if riff_end > bytes.len() {
        return Err("wav file is truncated".into());
    }
    let mut sample_rate_hz: Option<u32> = None;
    let mut pcm: Option<&[u8]> = None;
    let mut pos = 12usize;
    while pos < riff_end {
        if riff_end - pos < 8 {
            return Err("wav chunk header is truncated".into());
        }
        let chunk_id = &bytes[pos..pos + 4];
        let chunk_size = wav_u32(bytes, pos + 4)? as usize;
        let data_start = pos + 8;
        let data_end = data_start
            .checked_add(chunk_size)
            .ok_or_else(|| "wav chunk size overflows".to_string())?;
        if data_end > riff_end {
            return Err("wav chunk is truncated".into());
        }
        let data = &bytes[data_start..data_end];
        if chunk_id == b"fmt " {
            if data.len() < 16 {
                return Err("wav fmt chunk is truncated".into());
            }
            let format_tag = wav_u16(data, 0)?;
            let channels = wav_u16(data, 2)?;
            let rate = wav_u32(data, 4)?;
            let block_align = wav_u16(data, 12)?;
            let bits = wav_u16(data, 14)?;
            if format_tag != 1 {
                return Err(format!("wav must be PCM (format tag 1), got {format_tag}"));
            }
            if channels != 1 {
                return Err(format!("wav must be mono (1 channel), got {channels}"));
            }
            if bits != 16 || block_align != 2 {
                return Err(format!("wav must be 16-bit PCM, got {bits}-bit"));
            }
            if !PEER_VOICE_RATES.contains(&rate) {
                return Err(format!(
                    "wav sample rate must be 16000, 24000 or 48000 Hz, got {rate}"
                ));
            }
            sample_rate_hz = Some(rate);
        } else if chunk_id == b"data" && pcm.is_none() {
            pcm = Some(data);
        }
        pos = data_end.saturating_add(chunk_size & 1).min(riff_end);
    }
    let sample_rate_hz = sample_rate_hz.ok_or_else(|| "wav is missing a fmt chunk".to_string())?;
    let pcm = pcm.ok_or_else(|| "wav is missing a data chunk".to_string())?;
    if pcm.is_empty() {
        return Err("wav data chunk is empty".into());
    }
    if !pcm.len().is_multiple_of(2) {
        return Err("wav PCM data has an odd byte count".into());
    }
    if pcm.len() > PEER_VOICE_MAX_BYTES {
        return Err(format!(
            "wav PCM exceeds {} bytes ({} bytes)",
            PEER_VOICE_MAX_BYTES,
            pcm.len()
        ));
    }
    let samples = (pcm.len() / 2) as u64;
    let ms = (samples * 1_000 + u64::from(sample_rate_hz) / 2) / u64::from(sample_rate_hz);
    let duration_ms = u32::try_from(ms.max(1)).unwrap_or(u32::MAX);
    if duration_ms > PEER_VOICE_MAX_MS {
        return Err(format!(
            "wav duration exceeds {} ms ({duration_ms} ms)",
            PEER_VOICE_MAX_MS
        ));
    }
    Ok(AdminPeerVoice {
        audio_b64: encode_base64(pcm),
        sample_rate_hz,
        duration_ms,
    })
}

fn read_voice_wav(path: &Path) -> Result<AdminPeerVoice, OpError> {
    // The sender names the file, so a link is as good as the file it points to.
    let file = crate::safe_io::open_regular(path, true)
        .map_err(|error| OpError::Io(format!("could not read {}: {error}", path.display())))?;
    let mut bytes = Vec::new();
    file.take(MAX_WAV_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| OpError::Io(format!("could not read {}: {error}", path.display())))?;
    if bytes.len() > MAX_WAV_FILE_BYTES {
        return Err(OpError::Usage(format!(
            "wav file exceeds maximum voice-note size ({MAX_WAV_FILE_BYTES} bytes)"
        )));
    }
    parse_voice_wav(&bytes).map_err(OpError::Usage)
}

fn op_of(verb: &str, args: &Args) -> Result<AdminPeerMessagesOp, OpError> {
    if args.device.is_some() && verb != "bind" {
        return Err(OpError::Usage("--device goes with bind".into()));
    }
    if args.wav.is_some() && verb != "send" {
        return Err(OpError::Usage("--wav goes with send".into()));
    }
    let words = args.positional.as_slice();
    let op = match (verb, words, args.wav.as_deref()) {
        ("list", [], None) => AdminPeerMessagesOp::List,
        ("bind", [label], None) => AdminPeerMessagesOp::Bind {
            label: label.clone(),
            device: args.device.clone(),
        },
        ("unbind", [label], None) => AdminPeerMessagesOp::Unbind {
            label: label.clone(),
        },
        ("grant", [a, b], None) => AdminPeerMessagesOp::Grant {
            a: a.clone(),
            b: b.clone(),
        },
        ("revoke", [a, b], None) => AdminPeerMessagesOp::Revoke {
            a: a.clone(),
            b: b.clone(),
        },
        ("send", [to, text], None) => AdminPeerMessagesOp::Send {
            to: to.clone(),
            text: Some(text.clone()),
            voice: None,
        },
        ("send", [to], Some(wav_path)) => AdminPeerMessagesOp::Send {
            to: to.clone(),
            text: None,
            voice: Some(read_voice_wav(wav_path)?),
        },
        ("send", [_, _], Some(_)) => {
            return Err(OpError::Usage(
                "vulpine messages send: pass either <text> or --wav <file>, not both".into(),
            ));
        }
        ("send", _, _) => {
            return Err(OpError::Usage(
                "vulpine messages send: name a label and either <text> or --wav <file>".into(),
            ));
        }
        ("list" | "bind" | "unbind" | "grant" | "revoke", _, _) => {
            return Err(OpError::Usage(format!(
                "vulpine messages {verb}: wrong number of labels"
            )));
        }
        _ => {
            return Err(OpError::Usage(format!(
                "vulpine messages: unknown verb {verb}"
            )));
        }
    };
    validate_peer_messages_op(&op).map_err(|at| {
        if verb == "send" && matches!(at.as_str(), "text" | "voice" | "body") {
            OpError::Usage(format!("vulpine messages send: invalid {at}"))
        } else {
            OpError::Usage(format!(
                "vulpine messages {verb}: {at} is not a fleet label or short id"
            ))
        }
    })?;
    Ok(op)
}

fn text_of(book: &AdminPeerBook) -> String {
    let clean = crate::safe_io::sanitize_terminal;
    let mut out = match &book.reason {
        Some(reason) => format!("{} ({})\n", clean(&book.outcome), clean(reason)),
        None => format!("{}\n", clean(&book.outcome)),
    };
    if let Some(id) = &book.message_id {
        out.push_str(&format!("message_id: {}\n", clean(id)));
    }
    if !book.kept {
        out.push_str("note: the book is not kept in a file; a gateway restart forgets it\n");
    }
    out.push_str(&format!("labels ({}):\n", book.bindings.len()));
    for row in &book.bindings {
        let seated = if row.seated { "seated" } else { "away" };
        out.push_str(&format!(
            "  {:<20} {}  {seated}  {} queued\n",
            clean(&row.label),
            clean(&row.device),
            row.queued
        ));
    }
    out.push_str(&format!("grants ({}):\n", book.grants.len()));
    for grant in &book.grants {
        out.push_str(&format!("  {} <-> {}\n", clean(&grant.a), clean(&grant.b)));
    }
    out.push_str(&format!("seated devices ({}):\n", book.seats.len()));
    for seat in &book.seats {
        out.push_str(&format!(
            "  {}  room {}  label {}\n",
            clean(&seat.device),
            clean(seat.room.as_deref().unwrap_or("-")),
            clean(seat.label.as_deref().unwrap_or("-"))
        ));
    }
    out
}

/// Run a verb (`argv` after `messages`) over `link`.
pub fn run_with(argv: &[String], tty: bool, link: &dyn Link) -> Outcome {
    let Some((verb, rest)) = argv.split_first() else {
        return usage("vulpine messages: name a verb (list, bind, unbind, grant, revoke, send)");
    };
    let args = match parse(rest, !tty) {
        Ok(args) => args,
        Err(message) => return usage(&message),
    };
    let op = match op_of(verb, &args) {
        Ok(op) => op,
        Err(OpError::Usage(message)) => return usage(&message),
        Err(OpError::Io(message)) => {
            return Outcome {
                code: 2,
                stdout: String::new(),
                stderr: format!("vulpine messages {verb}: {message}\n"),
            }
        }
    };
    let book = match link.call(AdminRequest::PeerMessages { op }) {
        Ok(AdminResponse::PeerMessages { book }) => book,
        Ok(AdminResponse::Error { code, .. }) => {
            return Outcome {
                code: 2,
                stdout: String::new(),
                stderr: format!("vulpine messages {verb}: the gateway answered {code}\n"),
            }
        }
        Ok(_) => {
            return Outcome {
                code: 2,
                stdout: String::new(),
                stderr: format!("vulpine messages {verb}: not a message-book answer\n"),
            }
        }
        Err(message) => {
            return Outcome {
                code: 2,
                stdout: String::new(),
                stderr: format!("vulpine messages {verb}: {message}\n"),
            }
        }
    };
    let code = u8::from(book.outcome == "refused");
    let stdout = if args.json {
        let value: Value = serde_json::to_value(&*book).unwrap_or_else(|_| json!({}));
        format!(
            "{}\n",
            json!({"schema": "vulpine.messages.v1", "ok": code == 0, "book": value})
        )
    } else {
        text_of(&book)
    };
    Outcome {
        code,
        stdout,
        stderr: String::new(),
    }
}

/// Run a verb over the real admin socket (`--admin-dir`, or the default folder).
pub fn run(argv: &[String], tty: bool) -> Outcome {
    let parsed_dir = argv
        .split_first()
        .and_then(|(_, rest)| parse(rest, !tty).ok())
        .and_then(|a| a.admin_dir);
    if let Some(ref dir) = parsed_dir {
        if !crate::safe_io::safe_dir_arg(dir) {
            return usage("vulpine messages: --admin-dir contains control characters");
        }
    }
    let admin_dir = parsed_dir.or_else(|| {
        admin_markers::socket::default_admin_socket_path()
            .parent()
            .map(Path::to_path_buf)
    });
    let Some(admin_dir) = admin_dir else {
        return Outcome {
            code: 2,
            stdout: String::new(),
            stderr: "vulpine messages: no Admin socket folder\n".into(),
        };
    };
    run_with(argv, tty, &SocketLink { admin_dir })
}

#[cfg(test)]
#[path = "messages_verbs_tests.rs"]
mod tests;
