use std::collections::BTreeSet;

use anyhow::Result;
use vulpine_protocol::{AdminPresentationSnapshot, ADMIN_PROTOCOL_VERSION};

use super::response::{media_routes_invalid, render_receipts_are_closed, valid_session_readiness};

pub fn validate_presentation_snapshot(presentation: &AdminPresentationSnapshot) -> Result<()> {
    if presentation.protocol_version != ADMIN_PROTOCOL_VERSION
        || presentation.observation_generation.get() == 0
        || presentation.sessions.len() > super::caps::presentation::MAX_PRESENTATION_CONNECTIONS
    {
        anyhow::bail!("Admin presentation generation is invalid");
    }
    let mut connections = BTreeSet::new();
    for session in &presentation.sessions {
        if session.connection_id.is_empty()
            || session.connection_id.len() > 128
            || session
                .connection_id
                .chars()
                .any(crate::sensitive::is_unsafe_admin_char)
            || !connections.insert(&session.connection_id)
            || session.observation_generation.get() == 0
        {
            anyhow::bail!("Admin presentation connection is invalid");
        }
        if session.stt_fault.as_ref().is_some_and(|fault| {
            fault.since_ms == 0
                || fault.reason.is_empty()
                || fault.reason.len() > 32
                || !fault
                    .reason
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b == b'_')
        }) {
            anyhow::bail!("Admin presentation STT fault is invalid");
        }
        if session.door_runs.as_ref().is_some_and(|runs| {
            usize::try_from(runs.open).unwrap_or(usize::MAX) > super::caps::tool_door::MAX_DOOR_RUNS
                || runs.longest_bound_s.is_some_and(|bound| {
                    u64::from(bound) > super::caps::tool_door::DOOR_TIMEOUT_MAX_CEILING_SECS
                })
                || runs.dispatch.as_deref().is_some_and(|word| {
                    runs.open == 0 || !vulpine_protocol::ADMIN_DOOR_DISPATCH_WORDS.contains(&word)
                })
                || runs.dispatch_busy == Some(0)
        }) {
            anyhow::bail!("Admin presentation door runs exceed the cap");
        }
        if session.noise_floor.is_some_and(|reading| {
            !(reading.floor_dbfs.is_finite()
                && (-130.0..=0.0).contains(&reading.floor_dbfs)
                && reading.snr_db.is_none_or(f32::is_finite)
                && reading.window_s.is_finite()
                && (0.0..=super::caps::noise_floor::WINDOW.as_secs_f32())
                    .contains(&reading.window_s))
        }) {
            anyhow::bail!("Admin presentation noise floor is invalid");
        }
        if session
            .stt_source
            .as_deref()
            .is_some_and(|source| !super::caps::presentation::is_closed_stt_source(source))
        {
            anyhow::bail!("Admin presentation STT source is invalid");
        }
        if !super::avatar::admin_avatar_row_is_valid(
            &session.avatar_actions,
            session.avatar_routing.as_ref(),
        ) {
            anyhow::bail!("Admin presentation avatar routing is invalid");
        }
        if session
            .avatar_rig
            .as_ref()
            .is_some_and(|rig| !super::avatar::admin_avatar_rig_is_valid(rig))
        {
            anyhow::bail!("Admin presentation avatar rig is invalid");
        }
        if let Some(render) = session.render_routing.as_ref() {
            let known = |kind: &str| vulpine_protocol::RenderComponentKind::parse(kind).is_some();
            let mut kinds = render.kinds.clone();
            kinds.sort();
            kinds.dedup();
            if kinds.len() != render.kinds.len()
                || !render.kinds.iter().all(|kind| known(kind))
                || render.last_kind.as_deref().is_some_and(|kind| !known(kind))
                || render
                    .receipts
                    .as_ref()
                    .is_some_and(|receipts| !render_receipts_are_closed(receipts))
                || render.last_producer.as_deref().is_some_and(|producer| {
                    !super::caps::render_frame::RENDER_PRODUCERS.contains(&producer)
                })
            {
                anyhow::bail!("Admin presentation render routing is invalid");
            }
        }
        if session
            .readiness
            .is_some_and(|row| !valid_session_readiness(&row))
        {
            anyhow::bail!("Admin presentation readiness is invalid");
        }
        let ui = session.role == Some(vulpine_protocol::FrontendRole::Ui);
        if session.role.is_some() != session.kind.is_some()
            || session.role.is_some() != session.text_only.is_some()
            || (session.text_only == Some(true) && !ui)
            || session.observing.as_deref().is_some_and(|id| {
                id.is_empty()
                    || id.len() > 64
                    || id.chars().any(crate::sensitive::is_unsafe_admin_char)
                    || !ui
            })
        {
            anyhow::bail!("Admin presentation frontend row is invalid");
        }
        if session
            .client
            .as_deref()
            .is_some_and(|word| !super::caps::presentation::is_word_shape(word))
            || session.room.as_deref().is_some_and(|room| {
                room.trim().is_empty()
                    || room.chars().count() > super::caps::presentation::MAX_ROOM_CHARS
                    || room.chars().any(crate::sensitive::is_unsafe_admin_char)
            })
            || session.observe_refusals.as_ref().is_some_and(|refusals| {
                refusals.count == 0
                    || !super::caps::presentation::OBSERVE_REFUSAL_CODES
                        .contains(&refusals.last_code.as_str())
            })
        {
            anyhow::bail!("Admin presentation session identity is invalid");
        }
        if session.sidecar.as_ref().is_some_and(|sidecar| {
            sidecar.reported_at_ms == 0
                || super::caps::presentation::sidecar_report_reason(
                    &sidecar.name,
                    sidecar.restarts,
                    sidecar.restart_limit,
                )
                .is_some()
        }) {
            anyhow::bail!("Admin presentation sidecar is invalid");
        }
        if session
            .media_routes
            .as_deref()
            .is_some_and(media_routes_invalid)
        {
            anyhow::bail!("Admin presentation media routes are invalid");
        }
        if session.screen_context.as_ref().is_some_and(|context| {
            context.attached_at_ms == 0
                || super::caps::presentation::screen_context_reason(
                    context.bundle_id.as_deref(),
                    context.idle_s,
                )
                .is_some()
        }) {
            anyhow::bail!("Admin presentation screen context is invalid");
        }
        if session.capture.as_ref().is_some_and(|capture| {
            capture.at_ms == 0
                || capture.images_sent as usize > vulpine_protocol::CAPTURE_MAX_IMAGES
                || capture.refused.as_deref().is_some_and(|word| {
                    word.is_empty()
                        || word.len() > 32
                        || !word.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
                })
        }) {
            anyhow::bail!("Admin presentation capture is invalid");
        }
        if session
            .model
            .as_ref()
            .is_some_and(|model| vulpine_protocol::session_model_reason(model).is_some())
        {
            anyhow::bail!("Admin presentation model is invalid");
        }
        // A row's plain faults: absent or one to eight, each the wire rule accepts.
        if session.plain_faults.as_ref().is_some_and(|faults| {
            faults.is_empty()
                || faults.len() > vulpine_protocol::ADMIN_PLAIN_FAULTS_MAX
                || !faults.iter().all(crate::plain_faults::plain_fault_is_valid)
        }) {
            anyhow::bail!("Admin presentation plain faults are invalid");
        }
        if session.satellite_playback.as_ref().is_some_and(|link| {
            super::caps::presentation::satellite_playback_reason(
                link.last_at_ms,
                link.refused,
                link.last_refusal.as_deref(),
            )
            .is_some()
        }) {
            anyhow::bail!("Admin presentation satellite playback is invalid");
        }
    }
    Ok(())
}
