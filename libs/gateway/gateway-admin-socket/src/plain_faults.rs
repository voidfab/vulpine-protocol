//! Plain-English session fault projection shared across every frontend.
//!
//! Here, beside the response bounds, so the gateway words each presentation row's faults itself
//! ([`presentation_faults`], `AdminPresentationSession::plain_faults`) and every Admin shell reads the same
//! sentences.

use std::cmp::Reverse;

use crate::sensitive::{is_unsafe_admin_char, sensitive_admin_text, strip_ansi_and_invisibles};
use serde::{Deserialize, Serialize};
use vulpine_protocol::{
    AdminLinkHealth, AdminListenerState, AdminMediaRoute, AdminMediaRouteKind,
    AdminMediaRouteState, AdminOwnerReadiness, AdminPresentationPhase, AdminPresentationSession,
    AdminSessionReadiness, AdminSidecarHealth, AdminSidecarState, AdminSttFault, AdminSttOnFault,
    ReadinessReason, ReadinessState,
};
use vulpine_protocol::{
    AdminPlainFault, AdminPlainFaultSeverity, ADMIN_PLAIN_FAULTS_MAX, ADMIN_PLAIN_FAULT_TEXT_MAX,
};

pub const MAX_SESSION_FAULTS: usize = 16;

const MAX_SURFACE_LABEL_CHARS: usize = 48;
const MAX_ROOM_LABEL_CHARS: usize = 32;
const LINK_STALE_PONG_MS: u64 = 60_000;
const FALLBACK_SURFACE_LABEL: &str = "This connection";

const RECIPES: &[&str] = &[
    "bootstrap",
    "check",
    "doctor",
    "fix",
    "install",
    "models",
    "setup",
    "verify",
];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum FaultSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum SessionFaultCode {
    SessionDisconnected,
    SttFault,
    BrainDisconnected,
    TtsDisconnected,
    ReadinessSttDegraded,
    ReadinessTtsDegraded,
    ReadinessInvocationDegraded,
    WakeSidecarUnavailable,
    MicrophoneDenied,
    MicrophoneUnavailable,
    MicrophoneStale,
    MicrophoneDegraded,
    MicrophoneStopping,
    SpeakerDenied,
    SpeakerUnavailable,
    SpeakerStale,
    SpeakerDegraded,
    SpeakerStopping,
    SidecarFailed,
    SidecarGaveUp,
    SidecarRestarting,
    LinkStalled,
    LinkLagging,
    SatellitePlaybackDropped,
    BrainFailover,
    SessionError,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionFaultNotice {
    pub code: SessionFaultCode,
    pub severity: FaultSeverity,
    pub sentence: String,
    pub next_step: String,
}

pub fn format_fault_duration(since_ms: u64, now_ms: u64) -> String {
    let secs = now_ms.saturating_sub(since_ms) / 1_000;
    if secs < 60 {
        "<1m".to_string()
    } else if secs < 3_600 {
        format!("{}m", secs / 60)
    } else if secs < 86_400 {
        format!("{}h", secs / 3_600)
    } else {
        format!("{}d", secs / 86_400)
    }
}

pub fn client_label(client: Option<&str>) -> &'static str {
    let Some(raw) = client else {
        return "Unnamed connection";
    };
    let clean = strip_controls_and_bidi(raw);
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return "Unnamed connection";
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "glyph" => "Glyph",
        "vigil" => "Vigil",
        "convo-gpui" | "convo-freya" | "convo" => "Conversation window",
        "satellite" => "Satellite",
        "tui" => "Terminal",
        "phone" => "Phone",
        _ => "Another app",
    }
}

pub fn sanitize_surface_label(raw: &str) -> String {
    let stripped = strip_controls_and_bidi(raw);
    if stripped.trim().is_empty() || sensitive_admin_text(&stripped) {
        return FALLBACK_SURFACE_LABEL.to_string();
    }
    let words = sanitize_prose_words(&stripped, true);
    let joined = join_bounded(&words, MAX_SURFACE_LABEL_CHARS);
    if joined.is_empty() {
        FALLBACK_SURFACE_LABEL.to_string()
    } else {
        joined
    }
}

pub fn session_label(session: &AdminPresentationSession) -> String {
    let client = client_label(session.client.as_deref());
    match sanitize_room(session.room.as_deref()) {
        Some(room) => format!("{client} ({room})"),
        None => client.to_string(),
    }
}

pub fn stt_fault_notice(
    label: &str,
    fault: &AdminSttFault,
    now_ms: u64,
) -> Option<SessionFaultNotice> {
    if fault.since_ms == 0 {
        return None;
    }
    let who = sanitize_surface_label(label);
    let dur = format_fault_duration(fault.since_ms, now_ms);
    let next_step = match fault.on_fault {
        AdminSttOnFault::TextOnly => "Type your message until speech recognition comes back.",
    };
    Some(SessionFaultNotice {
        code: SessionFaultCode::SttFault,
        severity: FaultSeverity::Error,
        sentence: format!("{who} cannot take speech: speech recognition has been down for {dur}."),
        next_step: next_step.to_string(),
    })
}

pub fn readiness_fault_notices(
    label: &str,
    readiness: &AdminSessionReadiness,
    now_ms: u64,
    include_stt: bool,
) -> Vec<SessionFaultNotice> {
    let who = sanitize_surface_label(label);
    let mut out = Vec::new();
    if include_stt {
        if let Some(slot) = degraded_slot(readiness.stt.as_ref()) {
            let dur = format_fault_duration(slot.since_ms, now_ms);
            let notice = match slot.reason {
                Some(ReadinessReason::QualificationFailed) => SessionFaultNotice {
                    code: SessionFaultCode::ReadinessSttDegraded,
                    severity: FaultSeverity::Warning,
                    sentence: format!(
                        "{who} is using backup speech recognition while the primary engine recovers ({dur})."
                    ),
                    next_step: "Check speech recognition in Health to restore the primary engine."
                        .to_string(),
                },
                _ => SessionFaultNotice {
                    code: SessionFaultCode::ReadinessSttDegraded,
                    severity: FaultSeverity::Error,
                    sentence: format!(
                        "{who} cannot take speech: speech recognition has been down for {dur}."
                    ),
                    next_step: "Type your message until speech recognition comes back.".to_string(),
                },
            };
            out.push(notice);
        }
    }
    if let Some(slot) = degraded_slot(readiness.tts.as_ref()) {
        let dur = format_fault_duration(slot.since_ms, now_ms);
        let notice = match slot.reason {
            Some(ReadinessReason::QualificationFailed) => SessionFaultNotice {
                code: SessionFaultCode::ReadinessTtsDegraded,
                severity: FaultSeverity::Warning,
                sentence: format!(
                    "{who} is using a backup voice while primary speech output recovers ({dur})."
                ),
                next_step: "Check speech output in Health to restore your chosen voice."
                    .to_string(),
            },
            _ => SessionFaultNotice {
                code: SessionFaultCode::ReadinessTtsDegraded,
                severity: FaultSeverity::Warning,
                sentence: format!("{who} cannot speak: speech output has been down for {dur}."),
                next_step: "Read replies as text until speech output comes back.".to_string(),
            },
        };
        out.push(notice);
    }
    if let Some(slot) = degraded_slot(readiness.invocation.as_ref()) {
        let dur = format_fault_duration(slot.since_ms, now_ms);
        out.push(SessionFaultNotice {
            code: SessionFaultCode::ReadinessInvocationDegraded,
            severity: FaultSeverity::Warning,
            sentence: format!(
                "{who} cannot hear its wake word: the wake listener has been down for {dur}."
            ),
            next_step: "Say its spoken name to wake it while the wake listener recovers."
                .to_string(),
        });
    }
    out
}

pub fn wake_sidecar_fault_notice(
    label: &str,
    since_ms: Option<u64>,
    now_ms: u64,
    stt_fallback: bool,
) -> SessionFaultNotice {
    let who = sanitize_surface_label(label);
    let dur = since_ms
        .filter(|&ms| ms > 0)
        .map(|ms| format_fault_duration(ms, now_ms));
    let (sentence, next_step) = match (stt_fallback, dur) {
        (true, Some(dur)) => (
            format!(
                "{who} cannot reach the wake listener and has used speech recognition instead for {dur}."
            ),
            "Say the wake name clearly, or check the wake listener in Health.",
        ),
        (true, None) => (
            format!("{who} cannot reach the wake listener and is using speech recognition instead."),
            "Say the wake name clearly, or check the wake listener in Health.",
        ),
        (false, Some(dur)) => (
            format!("{who} has had a degraded wake listener for {dur}."),
            "Check the wake listener in Health or speak directly to wake it.",
        ),
        (false, None) => (
            format!("{who} has a degraded wake listener."),
            "Check the wake listener in Health or speak directly to wake it.",
        ),
    };
    SessionFaultNotice {
        code: SessionFaultCode::WakeSidecarUnavailable,
        severity: FaultSeverity::Warning,
        sentence,
        next_step: next_step.to_string(),
    }
}

pub fn brain_disconnected_notice(
    label: &str,
    since_ms: Option<u64>,
    now_ms: u64,
) -> SessionFaultNotice {
    let who = sanitize_surface_label(label);
    let sentence = match since_ms.filter(|&ms| ms > 0) {
        Some(ms) => format!(
            "{who} has not been able to reach the brain for {}.",
            format_fault_duration(ms, now_ms)
        ),
        None => format!("{who} cannot reach the brain right now."),
    };
    SessionFaultNotice {
        code: SessionFaultCode::BrainDisconnected,
        severity: FaultSeverity::Error,
        sentence,
        next_step: "Check the brain service in Health, or wait for it to reconnect.".to_string(),
    }
}

pub fn tts_disconnected_notice(
    label: &str,
    since_ms: Option<u64>,
    now_ms: u64,
) -> SessionFaultNotice {
    let who = sanitize_surface_label(label);
    let sentence = match since_ms.filter(|&ms| ms > 0) {
        Some(ms) => format!(
            "{who} cannot speak: speech output has been unreachable for {}.",
            format_fault_duration(ms, now_ms)
        ),
        None => format!("{who} cannot reach speech output right now."),
    };
    SessionFaultNotice {
        code: SessionFaultCode::TtsDisconnected,
        severity: FaultSeverity::Warning,
        sentence,
        next_step: "Read replies as text and check speech output in Health.".to_string(),
    }
}

pub fn media_route_fault_notice(
    label: &str,
    route: &AdminMediaRoute,
    text_only: bool,
) -> Option<SessionFaultNotice> {
    if route.generation == 0 {
        return None;
    }
    if route.route == AdminMediaRouteKind::Microphone && text_only {
        return None;
    }
    let who = sanitize_surface_label(label);
    match (route.route, route.state) {
        (AdminMediaRouteKind::Microphone, AdminMediaRouteState::Denied) => {
            Some(SessionFaultNotice {
                code: SessionFaultCode::MicrophoneDenied,
                severity: FaultSeverity::Warning,
                sentence: format!("{who} is not allowed to use the microphone."),
                next_step: "Allow microphone access in System Settings under Privacy & Security."
                    .to_string(),
            })
        }
        (AdminMediaRouteKind::Microphone, AdminMediaRouteState::Unavailable) => {
            Some(SessionFaultNotice {
                code: SessionFaultCode::MicrophoneUnavailable,
                severity: FaultSeverity::Warning,
                sentence: format!("{who} has no microphone available."),
                next_step: "Connect a microphone or pick one in Settings.".to_string(),
            })
        }
        (AdminMediaRouteKind::Microphone, AdminMediaRouteState::Stale) => {
            Some(SessionFaultNotice {
                code: SessionFaultCode::MicrophoneStale,
                severity: FaultSeverity::Warning,
                sentence: format!("{who} lost the microphone it was set to use."),
                next_step: "Pick another microphone in Settings.".to_string(),
            })
        }
        (AdminMediaRouteKind::Microphone, AdminMediaRouteState::Degraded) => {
            Some(SessionFaultNotice {
                code: SessionFaultCode::MicrophoneDegraded,
                severity: FaultSeverity::Warning,
                sentence: format!("{who} lost its microphone and is reconnecting."),
                next_step: "Wait a moment, or check your microphone cable and Settings."
                    .to_string(),
            })
        }
        (AdminMediaRouteKind::Microphone, AdminMediaRouteState::Stopping) => {
            Some(SessionFaultNotice {
                code: SessionFaultCode::MicrophoneStopping,
                severity: FaultSeverity::Warning,
                sentence: format!("{who} is still waiting for its microphone to release."),
                next_step:
                    "Wait a moment, or close and reopen the app if the microphone stays stuck."
                        .to_string(),
            })
        }
        (AdminMediaRouteKind::Speaker, AdminMediaRouteState::Denied) => Some(SessionFaultNotice {
            code: SessionFaultCode::SpeakerDenied,
            severity: FaultSeverity::Warning,
            sentence: format!("{who} is not allowed to use the speaker."),
            next_step: "Allow audio output in System Settings.".to_string(),
        }),
        (AdminMediaRouteKind::Speaker, AdminMediaRouteState::Unavailable) => {
            Some(SessionFaultNotice {
                code: SessionFaultCode::SpeakerUnavailable,
                severity: FaultSeverity::Warning,
                sentence: format!("{who} has no speaker available."),
                next_step: "Connect a speaker or pick another output in Settings.".to_string(),
            })
        }
        (AdminMediaRouteKind::Speaker, AdminMediaRouteState::Stale) => Some(SessionFaultNotice {
            code: SessionFaultCode::SpeakerStale,
            severity: FaultSeverity::Warning,
            sentence: format!("{who} lost the speaker it was set to use."),
            next_step: "Pick another speaker in Settings.".to_string(),
        }),
        (AdminMediaRouteKind::Speaker, AdminMediaRouteState::Degraded) => {
            Some(SessionFaultNotice {
                code: SessionFaultCode::SpeakerDegraded,
                severity: FaultSeverity::Warning,
                sentence: format!("{who} lost its speaker and is reconnecting."),
                next_step: "Wait a moment, or check your speaker connection and Settings."
                    .to_string(),
            })
        }
        (AdminMediaRouteKind::Speaker, AdminMediaRouteState::Stopping) => {
            Some(SessionFaultNotice {
                code: SessionFaultCode::SpeakerStopping,
                severity: FaultSeverity::Warning,
                sentence: format!("{who} is still waiting for its speaker to release."),
                next_step: "Wait a moment, or reopen the app if audio output stays stuck."
                    .to_string(),
            })
        }
        _ => None,
    }
}

pub fn sidecar_fault_notice(
    label: &str,
    sidecar: &AdminSidecarHealth,
) -> Option<SessionFaultNotice> {
    let who = sanitize_surface_label(label);
    let what = sidecar_noun(&sidecar.name);
    match sidecar.state {
        AdminSidecarState::Restarting => {
            let attempt = if sidecar.restart_limit > 0 {
                format!(
                    " (attempt {} of {})",
                    sidecar.restarts, sidecar.restart_limit
                )
            } else {
                String::new()
            };
            Some(SessionFaultNotice {
                code: SessionFaultCode::SidecarRestarting,
                severity: FaultSeverity::Warning,
                sentence: format!("{who} is restarting its {what}{attempt}."),
                next_step: format!("Wait a moment for the {what} to come back."),
            })
        }
        AdminSidecarState::GaveUp => Some(SessionFaultNotice {
            code: SessionFaultCode::SidecarGaveUp,
            severity: FaultSeverity::Error,
            sentence: format!("{who} stopped its {what} after repeated exits."),
            next_step: format!("Open the {what} again from Vulpine or restart the app."),
        }),
        AdminSidecarState::Failed => Some(SessionFaultNotice {
            code: SessionFaultCode::SidecarFailed,
            severity: FaultSeverity::Error,
            sentence: format!("{who} could not start its {what}."),
            next_step: "Restart Vulpine or check the app installation.".to_string(),
        }),
        AdminSidecarState::Running
        | AdminSidecarState::Exited
        | AdminSidecarState::Off
        | AdminSidecarState::Unknown => None,
    }
}

pub fn link_fault_notice(
    label: &str,
    link: &AdminLinkHealth,
    now_ms: u64,
) -> Option<SessionFaultNotice> {
    let who = sanitize_surface_label(label);
    if let (true, Some(at)) = (link.pongs > 0, link.last_pong_at_ms.filter(|&ms| ms > 0)) {
        if now_ms.saturating_sub(at) > LINK_STALE_PONG_MS {
            let dur = format_fault_duration(at, now_ms);
            return Some(SessionFaultNotice {
                code: SessionFaultCode::LinkStalled,
                severity: FaultSeverity::Warning,
                sentence: format!("{who} has not answered the gateway for {dur}."),
                next_step:
                    "Check the network connection or reopen the app if it stays unresponsive."
                        .to_string(),
            });
        }
    } else if link.pings_sent > 1 && link.pongs == 0 {
        return Some(SessionFaultNotice {
            code: SessionFaultCode::LinkStalled,
            severity: FaultSeverity::Warning,
            sentence: format!("{who} has not answered recent connection checks."),
            next_step: "Check the network connection or reopen the app if it stays unresponsive."
                .to_string(),
        });
    }
    if link.observe_resyncs > 0 {
        return Some(SessionFaultNotice {
            code: SessionFaultCode::LinkLagging,
            severity: FaultSeverity::Info,
            sentence: format!("{who} fell behind and had to catch up with live updates."),
            next_step: "No action needed unless updates keep lagging.".to_string(),
        });
    }
    None
}

pub fn project_session_faults(
    session: &AdminPresentationSession,
    now_ms: u64,
) -> Vec<SessionFaultNotice> {
    let label = session_label(session);
    let mut out = Vec::new();

    if session.phase == AdminPresentationPhase::Disconnected {
        out.push(SessionFaultNotice {
            code: SessionFaultCode::SessionDisconnected,
            severity: FaultSeverity::Error,
            sentence: format!("{label} is disconnected from the gateway."),
            next_step: "Check the network connection or reopen the app to reconnect.".to_string(),
        });
    }

    let stt_notice = session
        .stt_fault
        .as_ref()
        .and_then(|fault| stt_fault_notice(&label, fault, now_ms));
    let has_stt_fault = stt_notice.is_some();
    if let Some(notice) = stt_notice {
        out.push(notice);
    }

    if let Some(readiness) = session.readiness.as_ref() {
        out.extend(readiness_fault_notices(
            &label,
            readiness,
            now_ms,
            !has_stt_fault,
        ));
    }

    let has_wake_notice = out.iter().any(|n| {
        matches!(
            n.code,
            SessionFaultCode::ReadinessInvocationDegraded
                | SessionFaultCode::WakeSidecarUnavailable
        )
    });
    if !has_wake_notice && session.listener_state == AdminListenerState::Degraded {
        out.push(wake_sidecar_fault_notice(&label, None, now_ms, false));
    }

    let text_only = session.text_only == Some(true);
    for route in session.media_routes.iter().flatten() {
        if let Some(notice) = media_route_fault_notice(&label, route, text_only) {
            out.push(notice);
        }
    }

    if let Some(sidecar) = session.sidecar.as_ref() {
        if let Some(notice) = sidecar_fault_notice(&label, sidecar) {
            out.push(notice);
        }
    }

    if let Some(link) = session.link.as_ref() {
        if let Some(notice) = link_fault_notice(&label, link, now_ms) {
            out.push(notice);
        }
    }

    if session
        .satellite_playback
        .as_ref()
        .is_some_and(|p| p.refused > 0)
    {
        out.push(SessionFaultNotice {
            code: SessionFaultCode::SatellitePlaybackDropped,
            severity: FaultSeverity::Warning,
            sentence: format!("{label} dropped out while playing a reply and could not resume it."),
            next_step: "Check the satellite power and Wi-Fi connection.".to_string(),
        });
    }

    if session
        .model
        .as_ref()
        .is_some_and(|m| m.source == "failover")
    {
        out.push(SessionFaultNotice {
            code: SessionFaultCode::BrainFailover,
            severity: FaultSeverity::Info,
            sentence: format!("{label} switched to a backup brain model."),
            next_step: "Check the primary brain model in Health if you want to switch back."
                .to_string(),
        });
    }

    if let Some(raw_err) = session.persistent_error.as_deref() {
        classify_persistent_error(&label, raw_err, now_ms, has_stt_fault, &mut out);
    }

    if session.phase == AdminPresentationPhase::Error && out.is_empty() {
        out.push(SessionFaultNotice {
            code: SessionFaultCode::SessionError,
            severity: FaultSeverity::Error,
            sentence: format!("{label} is reporting a problem."),
            next_step: "Check Health in Admin or reconnect the app.".to_string(),
        });
    }

    dedup_and_order(&mut out);
    out.truncate(MAX_SESSION_FAULTS);
    out
}

/// True when an error names pi, the agent behind the brain, as a word of its own: `pi exited`, `pi_process_failed`,
/// but not the end of `api unreachable`.
fn names_pi(lower: &str) -> bool {
    lower
        .split(|ch: char| !ch.is_alphanumeric())
        .any(|word| word == "pi")
}

fn classify_persistent_error(
    label: &str,
    raw_err: &str,
    now_ms: u64,
    has_stt_fault: bool,
    out: &mut Vec<SessionFaultNotice>,
) {
    let clean = strip_controls_and_bidi(raw_err);
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return;
    }
    let lower = trimmed.to_ascii_lowercase();
    let has_code = |codes: &[SessionFaultCode]| out.iter().any(|n| codes.contains(&n.code));

    if lower.contains("stt-fallback") || lower.contains("stt_fallback") {
        if !has_code(&[
            SessionFaultCode::ReadinessInvocationDegraded,
            SessionFaultCode::WakeSidecarUnavailable,
        ]) {
            out.push(wake_sidecar_fault_notice(label, None, now_ms, true));
        }
        return;
    }
    if lower.contains("brain") || names_pi(&lower) {
        if !has_code(&[SessionFaultCode::BrainDisconnected]) {
            out.push(brain_disconnected_notice(label, None, now_ms));
        }
        return;
    }
    if lower.contains("tts") || lower.contains("speech output") || lower.contains("voice worker") {
        if !has_code(&[
            SessionFaultCode::ReadinessTtsDegraded,
            SessionFaultCode::TtsDisconnected,
        ]) {
            out.push(tts_disconnected_notice(label, None, now_ms));
        }
        return;
    }
    if lower.contains("wake") || lower.contains("invocation") {
        if !has_code(&[
            SessionFaultCode::ReadinessInvocationDegraded,
            SessionFaultCode::WakeSidecarUnavailable,
        ]) {
            out.push(wake_sidecar_fault_notice(label, None, now_ms, false));
        }
        return;
    }
    if lower.contains("stt") || lower.contains("speech recognition") || lower.contains("recogni") {
        if !has_stt_fault
            && !has_code(&[
                SessionFaultCode::SttFault,
                SessionFaultCode::ReadinessSttDegraded,
            ])
        {
            out.push(SessionFaultNotice {
                code: SessionFaultCode::SttFault,
                severity: FaultSeverity::Error,
                sentence: format!("{label} cannot take speech right now."),
                next_step: "Type your message until speech recognition comes back.".to_string(),
            });
        }
        return;
    }
    if !has_stt_fault && !has_code(&[SessionFaultCode::SessionError]) {
        out.push(SessionFaultNotice {
            code: SessionFaultCode::SessionError,
            severity: FaultSeverity::Warning,
            sentence: format!("{label} reported a connection problem."),
            next_step: "Open Health in Admin or reconnect the app.".to_string(),
        });
    }
}

fn degraded_slot(slot: Option<&AdminOwnerReadiness>) -> Option<&AdminOwnerReadiness> {
    slot.filter(|s| s.state == ReadinessState::Degraded && s.since_ms > 0 && s.generation > 0)
}

fn sidecar_noun(name: &str) -> &'static str {
    let lower = strip_controls_and_bidi(name).to_ascii_lowercase();
    if lower.starts_with("convo") {
        "conversation window"
    } else if lower.contains("wake") || lower.contains("invocation") {
        "wake listener"
    } else if lower.contains("ambient") || lower.contains("sound") {
        "ambient sound helper"
    } else {
        "helper window"
    }
}

fn strip_controls_and_bidi(raw: &str) -> String {
    strip_ansi_and_invisibles(raw)
        .chars()
        .filter(|ch| !is_unsafe_admin_char(*ch))
        .collect()
}

fn sanitize_room(room: Option<&str>) -> Option<String> {
    let raw = room?;
    let stripped = strip_controls_and_bidi(raw);
    if stripped.trim().is_empty() || sensitive_admin_text(&stripped) {
        return None;
    }
    let words = sanitize_prose_words(&stripped, false);
    let joined = join_bounded(&words, MAX_ROOM_LABEL_CHARS);
    (!joined.is_empty()).then_some(joined)
}

fn sanitize_prose_words(input: &str, title_case_first: bool) -> Vec<String> {
    let mut cleaned = String::with_capacity(input.len());
    for ch in input.chars() {
        if ch.is_alphanumeric() || (title_case_first && matches!(ch, '(' | ')')) {
            cleaned.push(ch);
        } else {
            cleaned.push(' ');
        }
    }
    let raw_words: Vec<String> = cleaned
        .split_whitespace()
        .map(|w| w.to_ascii_lowercase())
        .filter(|w| !is_forbidden_prose_token(w))
        .collect();

    let mut out = Vec::with_capacity(raw_words.len());
    for (idx, word) in raw_words.iter().enumerate() {
        if word == "just"
            && raw_words
                .get(idx + 1)
                .is_some_and(|next| RECIPES.contains(&next.as_str()))
        {
            continue;
        }
        if out.is_empty() && title_case_first {
            out.push(title_case_word(word));
        } else {
            out.push(word.clone());
        }
    }
    out
}

fn is_forbidden_prose_token(word: &str) -> bool {
    let core = word.trim_matches(|c: char| !c.is_alphanumeric());
    core.is_empty() || matches!(core, "p50" | "p90" | "p95" | "p99" | "zscore" | "zscores")
}

fn title_case_word(word: &str) -> String {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(word.len());
    out.push(first.to_ascii_uppercase());
    for ch in chars {
        out.push(ch);
    }
    out
}

fn join_bounded(words: &[String], max_chars: usize) -> String {
    let mut out = String::new();
    let mut len = 0;
    for word in words {
        let word_len = word.chars().count();
        let sep = usize::from(!out.is_empty());
        if len + sep + word_len > max_chars {
            if out.is_empty() {
                out.extend(word.chars().take(max_chars));
            }
            break;
        }
        if sep == 1 {
            out.push(' ');
        }
        out.push_str(word);
        len += sep + word_len;
    }
    balance_parens(&out)
}

fn balance_parens(text: &str) -> String {
    let mut depth: usize = 0;
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '(' => {
                depth += 1;
                out.push(ch);
            }
            ')' => {
                if depth > 0 {
                    depth -= 1;
                    out.push(ch);
                }
            }
            _ => out.push(ch),
        }
    }
    for _ in 0..depth {
        out.push(')');
    }
    out.trim().to_string()
}

fn dedup_and_order(notices: &mut Vec<SessionFaultNotice>) {
    notices.sort_by_key(|n| (n.code, Reverse(n.severity)));
    notices.dedup_by_key(|n| n.code);
    notices.sort_by_key(|n| (Reverse(n.severity), n.code));
}

/// The faults a presentation row carries on the wire (`AdminPresentationSession::plain_faults`): the projection's
/// notices, most severe first, at most [`ADMIN_PLAIN_FAULTS_MAX`], each one the bounds accept
/// ([`plain_fault_is_valid`]); `None` when nothing is wrong, so a quiet row sends nothing.
pub fn presentation_faults(
    session: &AdminPresentationSession,
    now_ms: u64,
) -> Option<Vec<AdminPlainFault>> {
    let faults: Vec<AdminPlainFault> = project_session_faults(session, now_ms)
        .into_iter()
        .map(|notice| AdminPlainFault {
            severity: match notice.severity {
                FaultSeverity::Info => AdminPlainFaultSeverity::Info,
                FaultSeverity::Warning => AdminPlainFaultSeverity::Warning,
                FaultSeverity::Error => AdminPlainFaultSeverity::Error,
            },
            sentence: notice.sentence,
            next_step: notice.next_step,
        })
        .filter(plain_fault_is_valid)
        .take(ADMIN_PLAIN_FAULTS_MAX)
        .collect();
    (!faults.is_empty()).then_some(faults)
}

/// The wire rule for one fault: a sentence and a next step, each non-empty, at most
/// [`ADMIN_PLAIN_FAULT_TEXT_MAX`] bytes and free of the characters the Admin socket refuses.
pub fn plain_fault_is_valid(fault: &AdminPlainFault) -> bool {
    [&fault.sentence, &fault.next_step].into_iter().all(|text| {
        !text.trim().is_empty()
            && text.len() <= ADMIN_PLAIN_FAULT_TEXT_MAX
            && !text.chars().any(is_unsafe_admin_char)
    })
}

#[cfg(test)]
mod word_tests {
    use super::*;

    fn code(raw: &str) -> Option<SessionFaultCode> {
        let mut out = Vec::new();
        classify_persistent_error("Glyph", raw, 1, false, &mut out);
        out.first().map(|notice| notice.code)
    }

    #[test]
    fn a_leg_is_named_by_a_whole_word() {
        for raw in [
            "pi exited",
            "pi_process_failed",
            "the pi process is gone",
            "PI: no answer",
            "brain unreachable",
            "brain_disconnected",
        ] {
            assert_eq!(
                code(raw),
                Some(SessionFaultCode::BrainDisconnected),
                "{raw}"
            );
        }
        for raw in [
            "stt api unreachable",
            "stt api_error",
            "stt: api key refused",
            "speech recognition api timed out",
        ] {
            assert_eq!(code(raw), Some(SessionFaultCode::SttFault), "{raw}");
        }
        assert_eq!(
            code("tts api unreachable"),
            Some(SessionFaultCode::TtsDisconnected)
        );
        assert_eq!(
            code("home api unreachable"),
            Some(SessionFaultCode::SessionError)
        );
        assert_eq!(
            code("raspi link lost"),
            Some(SessionFaultCode::SessionError)
        );
    }
}
