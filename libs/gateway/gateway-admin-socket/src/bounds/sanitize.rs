//! The event and speech-text rules: which text
//! may leave the socket as speech, which channel words a row may carry, and an event row's
//! byte and identifier bounds. The redaction and export helpers stay in the gateway.

use anyhow::Result;
use vulpine_protocol::{AdminEventOutcome, AdminEventRecord, AdminEventSeverity};

use crate::sensitive::{sensitive_admin_text, sensitive_plain_admin_text};

/// Speech text is prose. The socket sanitizer reads any `?` as
/// a query string and any leading `#` as a fragment, which would export
/// every brain reply that asks a question — and every markdown heading in
/// the written column — as one `[redacted]`. The probe drops sentence-final
/// `?`/`!` and a word-leading `#` run before the sanitizer looks; a `?`
/// inside a word (`a?b=c`) still trips it.
pub fn speech_text_probe(text: &str) -> String {
    text.split_whitespace()
        .map(|word| {
            word.trim_start_matches('#')
                .trim_end_matches(['?', '!', '"', '\'', ')', '\u{201D}', '\u{2019}'])
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// True when the text may leave the socket as speech text. The literal
/// patterns (`bearer …`, `://`, `/users/`, …) are checked on the whole
/// probe so multi-word shapes cannot hide across a space; the decoding
/// heuristics (base64 windows, percent and entity decoding) run per word —
/// on a whole sentence the base64 windows of a long alphanumeric run decode
/// to enough random bytes that a two-character marker (`<?`, `</`) appears
/// by chance and an ordinary paragraph is refused.
pub fn speech_text_exportable(text: &str) -> bool {
    let probe = speech_text_probe(text);
    if sensitive_plain_admin_text(&probe.to_ascii_lowercase()) {
        return false;
    }
    probe.split(' ').all(|word| !sensitive_admin_text(word))
}

/// A request row's channel carries the
/// hello's closed words, a room label of at most 32 portable characters and
/// the source word; anything else is not a channel the gateway wrote.
pub fn admin_channel_is_safe(channel: &vulpine_protocol::AdminEventChannel) -> bool {
    let room_ok = channel.room.as_deref().is_none_or(|room| {
        !room.is_empty()
            && room.len() <= 32
            && room
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b' '))
    });
    matches!(channel.kind.as_str(), "overlay" | "vigil" | "satellite")
        && matches!(channel.role.as_str(), "full" | "mic" | "speaker" | "ui")
        && matches!(channel.source.as_str(), "mic" | "inject" | "text")
        && room_ok
}

/// `validate_admin_event`'s bound on an event message: printable ASCII, at most
/// this many bytes.
pub const MAX_ADMIN_EVENT_MESSAGE_BYTES: usize = 512;

pub fn validate_admin_event(event: &AdminEventRecord) -> Result<()> {
    for (name, value, max) in [
        ("event_id", event.event_id.as_str(), 128),
        ("component_id", event.component_id.as_str(), 128),
        ("phase", event.phase.as_str(), 64),
        (
            "message",
            event.message.as_str(),
            MAX_ADMIN_EVENT_MESSAGE_BYTES,
        ),
    ] {
        if value.is_empty()
            || value.len() > max
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_graphic() || byte == b' ')
        {
            anyhow::bail!("Admin event {name} violates its byte or character bound");
        }
        if name != "message"
            && !value.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
            })
        {
            anyhow::bail!("Admin event {name} must be a portable identifier");
        }
    }
    for value in [
        event.continuity_id.as_deref(),
        event.operation_id.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if value.is_empty()
            || value.len() > 128
            || !value.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
            })
        {
            anyhow::bail!("Admin event correlation identifier is invalid");
        }
    }
    // The camera frame is a bare file name, screened here as well as at export.
    if let Some(frame) = event.frame.as_deref() {
        if !crate::frames::frame_file_is_safe(frame) {
            anyhow::bail!("Admin event frame is not a bare camera frame file name");
        }
    }
    if event
        .channel
        .as_ref()
        .is_some_and(|channel| !admin_channel_is_safe(channel))
    {
        anyhow::bail!("Admin event channel is not closed words and a room label");
    }
    if event.observation_generation.get() == 0 || event.observed_at_ms.get() == 0 {
        anyhow::bail!("Admin event lacks generation or observation time");
    }
    if event.repair_action.as_deref().is_some_and(|action| {
        action.is_empty() || action.chars().any(crate::sensitive::is_unsafe_admin_char)
    }) {
        anyhow::bail!("Admin event repair_action must not be empty or carry unsafe characters");
    }
    if matches!(
        event.severity,
        AdminEventSeverity::Error | AdminEventSeverity::Critical
    ) && matches!(
        event.outcome,
        AdminEventOutcome::Failed | AdminEventOutcome::Terminal
    ) && !event.persistent
    {
        anyhow::bail!("Consequential Admin event must remain persistent");
    }
    for value in [
        Some(event.event_id.as_str()),
        Some(event.component_id.as_str()),
        event.continuity_id.as_deref(),
        event.operation_id.as_deref(),
        Some(event.phase.as_str()),
        Some(event.message.as_str()),
        event.repair_action.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if value.len() > 512 {
            anyhow::bail!("Admin event operator text exceeds its byte bound");
        }
        if sensitive_admin_text(value) {
            anyhow::bail!("Admin event contains forbidden sensitive or unsafe text");
        }
    }
    Ok(())
}

/// The most entries a list may have where no smaller cap is known: the gateway's export refuses a
/// longer one in any reply, so no reply it can send is refused here.
pub(super) const MAX_ROWS: usize = 512;

/// True for a label that is a file path: from the root, from a home folder, or a Windows one.
pub(super) fn is_path(label: &str) -> bool {
    let label = label.trim_start();
    let drive = label.as_bytes();
    label.starts_with(['/', '\\'])
        || label == "~"
        || label.starts_with("~/")
        || label.starts_with("~\\")
        || (drive.len() > 2 && drive[0].is_ascii_alphabetic() && drive[1..].starts_with(b":\\"))
}
