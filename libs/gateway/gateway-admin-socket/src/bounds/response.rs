//! `validate_admin_response`: every
//! value bound the gateway enforces on an Admin response, checked by the gateway before a
//! response leaves the socket and by every Admin shell after it arrives.
//!
//! That is what is enforced, not every value a response has: the texts in home, room-speaker,
//! home-action, fleet-host, calendar, selection-write and mic replies are checked for length at
//! most, and the calendar has no version on the wire. The gateway's export bounds the rest after
//! this check: [`MAX_ROWS`] entries in any list, a cap on each string and on the whole, escape
//! sequences stripped, and text like a credential, a path or a URL blanked.
use std::collections::BTreeSet;

use anyhow::Result;
use serde_json::Value;
use uuid::Uuid;
use vulpine_protocol::{AdminResponse, ADMIN_PROTOCOL_VERSION};

use super::health::{validate_health_snapshot, validate_performance_snapshot};
use super::sanitize::{is_path, speech_text_exportable, validate_admin_event, MAX_ROWS};
use crate::sensitive::sensitive_admin_text;

/// The one reply check: `Err` says which kind is out of bounds, never with which value.
pub fn validate_admin_response(response: &AdminResponse) -> Result<()> {
    match response {
        AdminResponse::Snapshot { snapshot } => {
            if snapshot.protocol_version != ADMIN_PROTOCOL_VERSION {
                anyhow::bail!("Admin snapshot protocol version is invalid");
            }
            for field in &snapshot.fields {
                validate_js_safe_json_value(&field.desired)?;
                validate_js_safe_json_value(&field.effective)?;
                validate_js_safe_json_value(&field.live)?;
            }
        }
        AdminResponse::MutationPlan { plan } => {
            if plan.protocol_version != ADMIN_PROTOCOL_VERSION {
                anyhow::bail!("Admin mutation plan protocol version is invalid");
            }
            for change in &plan.changes {
                validate_js_safe_json_value(&change.value)?;
            }
        }
        // Ids and revisions are bounded portable text.
        AdminResponse::ConfigApplied {
            request_id,
            revision,
            ..
        } => {
            if request_id.len() > 128 || revision.len() > 128 {
                anyhow::bail!("Admin config applied response exceeds bounds");
            }
        }
        AdminResponse::Health { health } => validate_health_snapshot(health)?,
        AdminResponse::MicRecalibration {
            outcome,
            reason,
            before_db,
            after_db,
            speech_peak_db,
        } => {
            if outcome.len() > 32 || reason.as_deref().is_some_and(|value| value.len() > 64) {
                anyhow::bail!("Admin mic recalibration response exceeds bounds");
            }
            for value in [before_db, after_db, speech_peak_db].into_iter().flatten() {
                if !value.is_finite() {
                    anyhow::bail!("Admin mic recalibration response carries a non-finite value");
                }
            }
        }
        AdminResponse::FrontendControlAck { action, reason, .. } => {
            if action.len() > 32 || reason.as_deref().is_some_and(|value| value.len() > 64) {
                anyhow::bail!("Admin frontend control ack exceeds bounds");
            }
        }
        AdminResponse::MemoTarget { target } => {
            // Match OwnerRegistry's canonical v4 owner IDs; continuity IDs are
            // opaque bounded text, not UUIDs. Live ownership is checked by the inbox.
            if !Uuid::parse_str(&target.owner_id)
                .is_ok_and(|id| id.get_version_num() == 4 && id.to_string() == target.owner_id)
                || target.lease_generation == 0
                || target.continuity_binding.is_empty()
                || target.continuity_binding.len() > 128
                || target.continuity_binding.trim() != target.continuity_binding
                || target.continuity_binding.chars().any(char::is_control)
            {
                anyhow::bail!("Admin memo target is invalid");
            }
            if !super::caps::background_work::continuity_id_is_valid(&target.continuity_id) {
                anyhow::bail!("Admin memo target continuity is invalid");
            }
        }
        AdminResponse::SttFaultInjected { session_id, .. } => {
            if session_id.is_empty()
                || session_id.len() > 128
                || session_id.chars().any(char::is_control)
            {
                anyhow::bail!("Admin STT fault receipt is invalid");
            }
        }
        AdminResponse::BackgroundWorkQueued { request_id, .. } => {
            if request_id.is_empty() || request_id.len() > 96 {
                anyhow::bail!("Admin background work receipt exceeds bounds");
            }
        }
        AdminResponse::Performance { performance } => validate_performance_snapshot(performance)?,
        AdminResponse::Events { events } => {
            if events.protocol_version != ADMIN_PROTOCOL_VERSION
                || events.projection_generation.get() == 0
            {
                anyhow::bail!("Admin event projection generation is invalid");
            }
            for event in &events.events {
                validate_admin_event(event)?;
            }
            if let Some(dictation) = events.dictation.as_ref() {
                validate_dictation_window(dictation)?;
            }
            // A call id (a meeting.v1 id, printable ASCII, no space) and counts; never the minutes.
            if let Some(minutes) = events.last_minutes.as_ref() {
                if minutes.call_id.is_empty()
                    || minutes.call_id.len() > 128
                    || !minutes.call_id.chars().all(|c| c.is_ascii_graphic())
                    || minutes.at_ms.get() == 0
                {
                    anyhow::bail!("Admin last minutes exceed bounds");
                }
            }
            if let Some(affect) = events.operator_affect.as_ref() {
                validate_operator_affect(affect)?;
            }
            if let Some(note) = events.ambient_note.as_ref() {
                validate_ambient_note(note)?;
            }
            if let Some(row) = events.speaker_enrollment.as_ref() {
                validate_speaker_enrollment(row)?;
            }
            if let Some(brain) = events.brain.as_ref() {
                validate_brain_snapshot(brain)?;
            }
        }
        AdminResponse::Presentation { presentation } => {
            super::presentation::validate_presentation_snapshot(presentation)?;
        }
        AdminResponse::VoiceSnapshot {
            presentation,
            live_sessions,
            room_endpoints,
        } => {
            crate::voice_snapshot_bundle::validate_voice_snapshot(
                presentation,
                live_sessions,
                room_endpoints,
            )?;
        }
        AdminResponse::Presence { presence } => validate_presence_snapshot(presence)?,
        AdminResponse::Home { home } => {
            if home.protocol_version != ADMIN_PROTOCOL_VERSION
                || home.observed_at_ms.get() == 0
                || home.sources.len() > MAX_ROWS
                || home.subjects.len() > MAX_ROWS
                || home.recent.len() > MAX_ROWS
            {
                anyhow::bail!("Admin home projection is invalid");
            }
        }
        AdminResponse::Announcements { announcements } => {
            if announcements.protocol_version != ADMIN_PROTOCOL_VERSION
                || announcements.observed_at_ms.get() == 0
                || !super::camera_announce::cameras_bounded(announcements.cameras.as_ref())
            {
                anyhow::bail!("Admin announcements projection is invalid");
            }
        }
        AdminResponse::RoomSpeakers { room_speakers } => {
            if room_speakers.protocol_version != ADMIN_PROTOCOL_VERSION
                || room_speakers.observed_at_ms.get() == 0
                || room_speakers.recent.len() > MAX_ROWS
                || room_speakers.ambience.len() > MAX_ROWS
                || room_speakers.rooms.len() > MAX_ROWS
            {
                anyhow::bail!("Admin room-speaker projection is invalid");
            }
        }
        AdminResponse::Dispatch { dispatch } => {
            if dispatch.protocol_version != ADMIN_PROTOCOL_VERSION
                || dispatch.observed_at_ms.get() == 0
                // The type has no pipeline field, so no pipeline row (or
                // its task text) can ride this projection.
                || dispatch.reports.len() > super::caps::dispatch_records::MAX_REPORTS
            {
                anyhow::bail!("Admin dispatch projection is invalid");
            }
            for report in &dispatch.reports {
                for text in [report.summary.as_str()]
                    .into_iter()
                    .chain(report.blocked_on.as_deref())
                {
                    if text.len() > 2_048 || !speech_text_exportable(text) {
                        anyhow::bail!("Admin dispatch report carries forbidden text");
                    }
                }
                if report.pane.len() > 32 || sensitive_admin_text(&report.pane) {
                    anyhow::bail!("Admin dispatch report carries forbidden text");
                }
            }
        }
        AdminResponse::Catalog { catalog } => {
            if catalog.protocol_version != ADMIN_PROTOCOL_VERSION
                || catalog.validated_at_ms.get() == 0
                || catalog.packages.len() > super::caps::catalog_index::MAX_PACKAGES
                || catalog.failures.len() > super::caps::catalog_index::MAX_FAILURES
                || catalog
                    .packages
                    .iter()
                    .any(|p| p.entry_points.len() > super::caps::catalog_index::MAX_ENTRY_POINTS)
                // The bind check's mode is closed, its refusals never outnumber its binds.
                || catalog.bind_check.as_ref().is_some_and(|check| {
                    !matches!(check.mode.as_str(), "strict" | "drift" | "observe")
                        || check.refused > check.binds
                        || check.last_at_ms.is_some_and(|at| at.get() == 0)
                })
            {
                anyhow::bail!("Admin catalog projection is invalid");
            }
            let texts = [catalog.index_path.as_str()]
                .into_iter()
                .chain(catalog.inputs_digest.as_deref())
                .chain(catalog.packages.iter().flat_map(|p| {
                    [
                        p.kind.as_str(),
                        p.id.as_str(),
                        p.source.as_str(),
                        p.root.as_str(),
                    ]
                    .into_iter()
                    .chain(p.version.as_deref())
                    .chain(p.entry_points.iter().map(String::as_str))
                }))
                .chain(catalog.failures.iter().flat_map(|f| {
                    [f.kind.as_str(), f.detail.as_str(), f.by.as_str()]
                        .into_iter()
                        .chain(f.package.as_deref())
                }));
            for text in texts {
                if text.len() > 256 || sensitive_admin_text(text) {
                    anyhow::bail!("Admin catalog projection carries forbidden text");
                }
            }
        }
        AdminResponse::ToolCatalog { tool_catalog } => {
            if tool_catalog.protocol_version != ADMIN_PROTOCOL_VERSION
                || tool_catalog.observed_at_ms.get() == 0
                || tool_catalog.tools.len() > 512
                || tool_catalog.lint.len() > 512
            {
                anyhow::bail!("Admin tool catalog is invalid");
            }
            for tool in &tool_catalog.tools {
                for text in [tool.label.as_str(), tool.description.as_str()] {
                    if text.len() > 2_048 || !speech_text_exportable(text) {
                        anyhow::bail!("Admin tool catalog carries forbidden text");
                    }
                }
                for text in tool
                    .actions
                    .iter()
                    .chain(&tool.params)
                    .chain(&tool.loadouts)
                    .chain(&tool.egress)
                    .chain(&tool.receipt_fields)
                    .chain(&tool.egress_seen)
                {
                    if text.len() > 128 || sensitive_admin_text(text) {
                        anyhow::bail!("Admin tool catalog carries forbidden text");
                    }
                }
            }
            for lint in &tool_catalog.lint {
                if lint.message.len() > 2_048 || !speech_text_exportable(&lint.message) {
                    anyhow::bail!("Admin tool catalog lint carries forbidden text");
                }
            }
        }
        AdminResponse::ToolReceipts { tool_receipts } => {
            if tool_receipts.protocol_version != ADMIN_PROTOCOL_VERSION
                || tool_receipts.observed_at_ms.get() == 0
                || tool_receipts.recent.len() > super::caps::tool_receipts::RECENT_RECEIPTS
            {
                anyhow::bail!("Admin tool-receipt projection is invalid");
            }
            for receipt in &tool_receipts.recent {
                let texts = [receipt.tool.as_str()]
                    .into_iter()
                    .chain(receipt.action.as_deref())
                    .chain(receipt.code.as_deref())
                    .chain(receipt.egress_host.as_deref())
                    .chain(
                        receipt
                            .fields
                            .iter()
                            .flat_map(|f| [f.key.as_str(), f.value.as_str()]),
                    );
                for text in texts {
                    if text.len() > 256 || sensitive_admin_text(text) {
                        anyhow::bail!("Admin tool-receipt projection carries forbidden text");
                    }
                }
            }
        }
        AdminResponse::SpeechText { speech_text } => {
            if speech_text.protocol_version != ADMIN_PROTOCOL_VERSION
                || speech_text.observed_at_ms.get() == 0
                || speech_text.recent.len() > super::caps::speech_text::RECENT_RENDERS + 64
            {
                anyhow::bail!("Admin speech-text projection is invalid");
            }
            for render in &speech_text.recent {
                for text in [
                    render.written.as_str(),
                    render.spoken.as_str(),
                    render.source.as_str(),
                ]
                .into_iter()
                .chain(
                    render
                        .rewrites
                        .iter()
                        .flat_map(|r| [r.from.as_str(), r.to.as_str()]),
                ) {
                    if text.len() > 2_048 || !speech_text_exportable(text) {
                        anyhow::bail!("Admin speech-text projection carries forbidden text");
                    }
                }
            }
        }
        AdminResponse::HomeAction { action } => {
            if action.subject.is_empty() || action.subject.len() > 120 || action.verb.len() > 32 {
                anyhow::bail!("Admin home action receipt exceeds bounds");
            }
        }
        AdminResponse::SelectionWrite { selection_write } => {
            for text in selection_write
                .app
                .iter()
                .chain(&selection_write.bundle_id)
                .chain(&selection_write.role)
                .chain(&selection_write.reason)
                .chain(&selection_write.secure_input_holder)
            {
                if text.len() > 128 {
                    anyhow::bail!("Admin selection write receipt exceeds bounds");
                }
            }
            if selection_write
                .title
                .as_ref()
                .is_some_and(|t| t.len() > 512)
            {
                anyhow::bail!("Admin selection write title exceeds bounds");
            }
        }
        AdminResponse::PiSpend { pi_spend } => {
            if pi_spend.protocol_version != ADMIN_PROTOCOL_VERSION
                || pi_spend.observed_at_ms.get() == 0
                || pi_spend.recent.len() > 12
                || pi_spend.by_tool.len() > 24
                || pi_spend.by_model.len() > MAX_ROWS
                || pi_spend.by_day.len() > MAX_ROWS
            {
                anyhow::bail!("Admin pi-spend projection is invalid");
            }
            // A session's name is a person's own words (`~/notes cleanup`): only a rooted path
            // costs the card, as it always has; the gateway's export blanks the others.
            let mut names = pi_spend.recent.iter().filter_map(|s| s.name.as_ref());
            if names.any(|name| name.len() > 128 || name.starts_with('/')) {
                anyhow::bail!("Admin pi-spend projection carries a path or an oversize label");
            }
            for text in pi_spend
                .recent
                .iter()
                .flat_map(|s| [Some(&s.id), s.model.as_ref()])
                .flatten()
                .chain(pi_spend.by_model.iter().map(|m| &m.model))
                .chain(pi_spend.by_tool.iter().map(|t| &t.tool))
            {
                if text.len() > 128 || is_path(text) {
                    anyhow::bail!("Admin pi-spend projection carries a path or an oversize label");
                }
            }
        }
        AdminResponse::DecisionShadow { decision_shadow } => {
            use super::caps::decision_shadow_stats::{
                MAX_ASK_ROWS, MAX_ENTRIES, MAX_GATE_REASON, MAX_SESSIONS, MAX_SHAPES, RECENT_ASKS,
                SESSION_ASKS,
            };
            if decision_shadow.protocol_version != ADMIN_PROTOCOL_VERSION
                || decision_shadow.observed_at_ms.get() == 0
                || decision_shadow.sessions.len() > MAX_SESSIONS
                || decision_shadow.recent.asked as usize > RECENT_ASKS
            {
                anyhow::bail!("Admin decision-shadow projection is invalid");
            }
            // The pair block is bounded counts and closed
            // entry names.
            if let Some(pair) = &decision_shadow.pair {
                use super::caps::decision_shadow_stats::PAIR_ASKS;
                let agreement_ok = |a: &vulpine_protocol::AdminDecisionShadowAgreement| {
                    a.agree <= a.n && a.n <= pair.pairs
                };
                if pair.asks as usize > PAIR_ASKS
                    || pair.entries.len() > MAX_ENTRIES
                    || !agreement_ok(&pair.is_command_at_half)
                    || !pair.is_command_at_floors.as_ref().is_none_or(agreement_ok)
                    || pair.entries.iter().any(|e| {
                        e.entry.is_empty()
                            || e.entry.len() > 32
                            || !e
                                .entry
                                .chars()
                                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                            || !e.floor.is_none_or(|f| (0.0..=1.0).contains(&f))
                    })
                {
                    anyhow::bail!("Admin decision-shadow pair block is invalid");
                }
            }
            if let Some(pick) = &decision_shadow.pick {
                use super::caps::decision_shadow_stats::PICK_ASKS;
                let total = u64::from(pick.decided)
                    .saturating_add(u64::from(pick.abstained))
                    .saturating_add(u64::from(pick.gate_closed))
                    .saturating_add(u64::from(pick.skipped))
                    .saturating_add(u64::from(pick.preempted))
                    .saturating_add(u64::from(pick.cancelled))
                    .saturating_add(u64::from(pick.errors));
                if pick.offers as usize > PICK_ASKS
                    || total != u64::from(pick.offers)
                    || pick.named_a_verb > pick.decided
                    || pick.skipped_host_load > pick.skipped
                {
                    anyhow::bail!("Admin decision-shadow pick block is invalid");
                }
            }
            for window in std::iter::once(&decision_shadow.recent).chain(&decision_shadow.sessions)
            {
                let rate_ok = |rate: Option<f64>| rate.is_none_or(|r| (0.0..=1.0).contains(&r));
                if window.asked as usize > RECENT_ASKS.max(SESSION_ASKS)
                    || u64::from(window.decided)
                        .saturating_add(u64::from(window.abstained))
                        .saturating_add(u64::from(window.errors))
                        != u64::from(window.asked)
                    || window.entries.len() > MAX_ENTRIES
                    || !rate_ok(window.is_command_rate)
                    || !rate_ok(window.bleed_share)
                    || window.fired_during_playback > window.asked
                    || window.label.is_empty()
                    || window.label.len() > 8
                    || !window
                        .label
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-')
                    || window.entries.iter().any(|e| {
                        e.entry.is_empty()
                            || e.entry.len() > 32
                            || !e
                                .entry
                                .chars()
                                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                    })
                {
                    anyhow::bail!("Admin decision-shadow window is invalid");
                }
                // Ask rows and shapes are bounded closed codes.
                let label_ok = |text: &str, max: usize, extra: &[char]| {
                    !text.is_empty()
                        && text.len() <= max
                        && text
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_' || extra.contains(&c))
                };
                let asks = window.asks.as_deref().unwrap_or_default();
                let shapes = window.by_shape.as_deref().unwrap_or_default();
                if asks.len() > MAX_ASK_ROWS
                    || shapes.len() > MAX_SHAPES
                    || shapes
                        .iter()
                        .any(|s| s.asked as usize > RECENT_ASKS.max(SESSION_ASKS))
                    || asks.iter().any(|a| {
                        !matches!(a.outcome.as_str(), "decided" | "abstained" | "error")
                            || !label_ok(&a.gate_reason, MAX_GATE_REASON, &[])
                            || a.entry
                                .as_deref()
                                .is_some_and(|e| !label_ok(e, 32, &['-', '.']))
                    })
                {
                    anyhow::bail!("Admin decision-shadow ask rows are invalid");
                }
            }
        }
        AdminResponse::Calendar { calendar } => {
            if calendar.days == 0
                || calendar.days > super::caps::calendar::MAX_CALENDAR_DAYS
                || calendar.events.len() > super::caps::calendar::MAX_CALENDAR_EVENTS
                || calendar.calendars.len() > 32
            {
                anyhow::bail!("Admin calendar projection is invalid");
            }
            for text in calendar
                .events
                .iter()
                .map(|event| &event.title)
                .chain(calendar.calendars.iter())
            {
                if text.chars().count() > 200 {
                    anyhow::bail!("Admin calendar projection carries an oversize label");
                }
            }
        }
        AdminResponse::HomeActions { home_actions } => {
            if home_actions.protocol_version != ADMIN_PROTOCOL_VERSION
                || home_actions.observed_at_ms.get() == 0
                || home_actions.allow_kinds.len() > MAX_ROWS
                || home_actions.confirm_subjects.len() > MAX_ROWS
                || home_actions.recent.len() > MAX_ROWS
                || home_actions.restorable.len() > MAX_ROWS
            {
                anyhow::bail!("Admin home-actions projection is invalid");
            }
        }
        AdminResponse::Fleet { fleet } => {
            if fleet.protocol_version != ADMIN_PROTOCOL_VERSION
                || fleet.observed_at_ms.get() == 0
                || fleet.hosts.len() > MAX_ROWS
                || fleet.recent.len() > MAX_ROWS
            {
                anyhow::bail!("Admin fleet projection is invalid");
            }
            // The gateway host's jobs: bounded, the station's labels only,
            // and every host's own, from its probe.
            let jobs_ok = |jobs: &[vulpine_protocol::AdminFleetJob]| {
                jobs.len() <= vulpine_protocol::FLEET_JOBS_MAX
                    && jobs
                        .iter()
                        .all(|job| vulpine_protocol::fleet_job_label_ok(&job.label))
            };
            if !jobs_ok(fleet.gateway_jobs.as_deref().unwrap_or_default())
                || !fleet
                    .hosts
                    .iter()
                    .all(|host| jobs_ok(host.launchd_jobs.as_deref().unwrap_or_default()))
            {
                anyhow::bail!("Admin fleet jobs are invalid");
            }
            // The presence rows are bounded and name only
            // fleet labels, panes and agent words.
            let presence = fleet.agent_presence.as_deref().unwrap_or_default();
            if presence.len() > super::caps::fleet_presence::AGENT_PRESENCE_CAPACITY
                || presence.iter().any(|row| {
                    row.id.len() > 256
                        || row.agent.len() > 128
                        || row.host.len() > 128
                        || row
                            .seen_reason
                            .as_ref()
                            .is_some_and(|reason| reason.len() > 16)
                        || row.ci.as_ref().is_some_and(|ci| {
                            ci.state.is_empty()
                                || ci.state.len() > 32
                                || ci.label.as_ref().is_some_and(|label| label.len() > 64)
                        })
                        || row.attention_events.as_ref().is_some_and(|events| {
                            events.len() > vulpine_protocol::AGENT_ATTENTION_EVENTS
                                || events.iter().any(|event| {
                                    event.kind.len() > 32
                                        || event.detail.as_ref().is_some_and(|d| d.len() > 64)
                                })
                        })
                })
            {
                anyhow::bail!("Admin agent presence projection exceeds bounds");
            }
            // The gateway host's own rows are capped where they are read.
            use super::fleet_local::{
                AWAY_DOCTOR_MAX, AWAY_MASTER_WORDS, AWAY_TOKEN_WORDS, BAKES_MAX, ROLLS_SHOWN,
                ROLL_STEPS_MAX, ROUTES_MAX,
            };
            if fleet.rolls.as_ref().is_some_and(|rolls| {
                rolls.receipts.len() > ROLLS_SHOWN
                    || rolls
                        .receipts
                        .iter()
                        .any(|r| r.steps.len() > ROLL_STEPS_MAX)
            }) || fleet.host_routes.as_ref().is_some_and(|routes| {
                routes.routes.len() > ROUTES_MAX
                    // `refused` is only ever `true`, and never on a route that answered
                    || routes.routes.iter().any(|r| {
                        r.refused.is_some_and(|refused| !refused || r.answered == Some(true))
                    })
            })
                || fleet
                    .bakes
                    .as_ref()
                    .is_some_and(|bakes| bakes.len() > BAKES_MAX)
                // The doctor's words, bounded rows
                || fleet.away_doctor.as_ref().is_some_and(|rows| {
                    rows.len() > AWAY_DOCTOR_MAX
                        || rows.iter().any(|row| {
                            row.host.is_empty()
                                || row.host.len() > 64
                                || row.fallback.as_ref().is_some_and(|f| f.len() > 64)
                                || row.checked_at.len() > 64
                                // Absent from an older gateway; when present, the doctor's word
                                || row.access.as_deref().is_some_and(|w| !AWAY_TOKEN_WORDS.contains(&w))
                                || !AWAY_MASTER_WORDS.contains(&row.master.as_str())
                                // A carried file names one plain host
                                || row.from.as_deref().is_some_and(|from| {
                                    !super::fleet_local::plain_host_name(from)
                                })
                        })
                })
                // The link matrix names labels, interfaces and closed words only
                || fleet.link_matrix.as_ref().is_some_and(|m| !vulpine_protocol::link_matrix_ok(m))
                || fleet.herdr_hosts.as_ref().is_some_and(|h| !vulpine_protocol::herdr_hosts_ok(h))
            {
                anyhow::bail!("Admin fleet host facts exceed bounds");
            }
        }
        AdminResponse::Approvals { approvals } => {
            if approvals.protocol_version != ADMIN_PROTOCOL_VERSION
                || approvals.observed_at_ms.get() == 0
                || approvals.pending.len() > 64
                || approvals.recent.len() > 128
                // A closed path and a two-word pair, nothing else
                || approvals
                    .recent
                    .iter()
                    .any(|r| r.path.as_deref().is_some_and(|p| !matches!(p, "spoken" | "signed")))
                // A rule is one word of the unlock precedence;
                // or the word of a person's answer to a permission request
                || approvals
                    .recent
                    .iter()
                    .filter_map(|r| r.rule.as_deref())
                    .chain(approvals.pending.iter().filter_map(|p| p.rule.as_deref()))
                    .any(|rule| !super::approvals::is_signed_rule_word(rule))
                // A hazard class is H1 to H3
                || approvals
                    .recent
                    .iter()
                    .filter_map(|r| r.hazard_class.as_deref())
                    .chain(approvals.pending.iter().filter_map(|p| p.hazard_class.as_deref()))
                    .any(|class| !matches!(class, "H1" | "H2" | "H3"))
                || approvals.pending.iter().any(|p| {
                    p.words.as_deref().is_some_and(|w| {
                        w.len() > 40 || w.split(' ').count() != 2 || w.chars().any(|c| c.is_ascii_digit())
                    })
                })
                // A policy rule and a standing dispatch entry
                // are `agent:dispatch:` shapes, bounded.
                || approvals
                    .recent
                    .iter()
                    .filter_map(|r| r.policy_rule.as_deref())
                    .chain(approvals.standing_dispatch.iter().flatten().map(String::as_str))
                    .any(|entry| {
                        entry.len() > 160
                            || !entry
                                .to_ascii_lowercase()
                                .starts_with(super::approvals::DISPATCH_SHAPE_PREFIX)
                    })
                || approvals.standing_dispatch.as_ref().is_some_and(|s| s.len() > 64)
                // Each listed entry the standing shape, its
                // source closed, a repo word only on a repo file's, bounded
                || approvals.standing_entries.as_ref().is_some_and(|rows| {
                    rows.len() > 64
                        || rows.iter().any(|row| {
                            row.entry.len() > 160
                                || !row
                                    .entry
                                    .to_ascii_lowercase()
                                    .starts_with(super::approvals::DISPATCH_SHAPE_PREFIX)
                                // Pinned is a repo file's word only
                                || (row.source != "repo_file" && row.pinned.is_some())
                                || match (row.source.as_str(), row.repo.as_deref()) {
                                    ("operator_file", None) => false,
                                    ("repo_file", Some(repo)) => {
                                        repo.is_empty() || repo.len() > 120
                                    }
                                    _ => true,
                                }
                        })
                })
                // The day's signatures are counted from the
                // decided rows, so never more than the rows the gateway holds
                || approvals
                    .signatures_last_day
                    .is_some_and(|n| n as usize > approvals.recent.len())
                // A refused repo file is a checkout
                // word and a closed refusal word, bounded
                || approvals.repo_policy_refused.as_ref().is_some_and(|rows| {
                    rows.len() > super::approvals::REPO_POLICY_REFUSED_MAX
                        || rows.iter().any(|row| {
                            row.repo.is_empty()
                                || row.repo.len() > 120
                                || !super::approvals::REFUSAL_WORDS
                                    .contains(&row.reason.as_str())
                                // A checkout only on
                                // `differs_from_head` (or
                                // `not_pinned`), home-relative, door-shaped
                                || row.checkout.as_deref().is_some_and(|checkout| {
                                    !super::approvals::REPO_POLICY_CHECKOUT_REASONS
                                        .contains(&row.reason.as_str())
                                        || !super::approvals::checkout_shaped(checkout)
                                })
                        })
                })
            {
                anyhow::bail!("Admin approvals projection is invalid");
            }
        }
        AdminResponse::CameraFrames { camera_frames } => {
            super::camera_ptz::check_frames(camera_frames)?
        }
        AdminResponse::AnnouncementFrame { frame } => {
            if !camera_frame_is_bounded(frame) {
                anyhow::bail!("Admin announcement frame exceeds bounds");
            }
        }
        // Closed words, shaped names, bounded counts (pipelines.rs)
        AdminResponse::Pipelines { pipelines } => super::pipelines::validate_snapshot(pipelines)?,
        AdminResponse::ToolToggles { tool_toggles } => {
            super::tool_toggles::validate_snapshot(tool_toggles)?
        }
        AdminResponse::Watches { watches } => super::watches::validate_snapshot(watches)?,
        // The Sounds card (rules, proposals, live classes per room).
        AdminResponse::Sounds { sounds } => super::sounds::validate_snapshot(sounds)?,
        // The Sound inbox card and one part of a clip's audio.
        AdminResponse::SoundInbox { inbox } => super::sound_inbox::validate_inbox(inbox)?,
        AdminResponse::SoundClipAudio { audio } => super::sound_inbox::validate_audio(audio)?,
        AdminResponse::TurnOutcomes { outcomes } => super::turn_outcomes::validate(outcomes)?,
        // The Wake inbox card and one part of a wake's audio.
        AdminResponse::WakeInbox { inbox } => super::wake_inbox::validate_inbox(inbox)?,
        AdminResponse::WakeClipAudio { audio } => super::wake_inbox::validate_audio(audio)?,
        // The Label queue and one part of a turn's audio.
        AdminResponse::LabelQueue { queue } => super::label_queue::validate_queue(queue)?,
        AdminResponse::LabelClipAudio { audio } => super::label_queue::validate_audio(audio)?,
        // The Direct verbs card: the protocol, a time, the ledger's word and each row's bounds.
        AdminResponse::DirectVerbs { verbs } => {
            if verbs.protocol_version != ADMIN_PROTOCOL_VERSION
                || verbs.observed_at_ms.get() == 0
                || !["on", "off", "unavailable"].contains(&verbs.usage.as_str())
            {
                anyhow::bail!("Admin direct verbs card is invalid");
            }
            vulpine_protocol::validate_direct_verbs(&verbs.verbs)
                .map_err(|at| anyhow::anyhow!("Admin direct verbs card is invalid at {at}"))?;
        }
        // The MCP catalog card: the protocol, a time and every row's closed words and names.
        AdminResponse::McpCatalog { catalog } => {
            if catalog.protocol_version != ADMIN_PROTOCOL_VERSION
                || catalog.observed_at_ms.get() == 0
            {
                anyhow::bail!("Admin MCP catalog is invalid");
            }
            vulpine_protocol::validate_mcp_catalog(catalog)
                .map_err(|at| anyhow::anyhow!("Admin MCP catalog is invalid at {at}"))?;
        }
        // The Hardpoints card: the protocol, a time, the closed words and every name.
        AdminResponse::Hardpoints { hardpoints } => {
            super::hardpoints::validate_hardpoints_response(hardpoints)?;
        }
        // The Hook consumers card: the protocol, a time, the closed words and every id.
        AdminResponse::HookConsumers { consumers } => {
            if consumers.protocol_version != ADMIN_PROTOCOL_VERSION
                || consumers.observed_at_ms.get() == 0
            {
                anyhow::bail!("Admin hook consumers card is invalid");
            }
            vulpine_protocol::validate_hook_consumers(consumers)
                .map_err(|at| anyhow::anyhow!("Admin hook consumers card is invalid at {at}"))?;
        }
        // The Paired devices card: the protocol, a time, the closed state, every label, and the
        // invitation only in its one exact shape.
        AdminResponse::Reach { reach } => {
            if reach.protocol_version != ADMIN_PROTOCOL_VERSION || reach.observed_at_ms.get() == 0 {
                anyhow::bail!("Admin reach card is invalid");
            }
            vulpine_protocol::validate_reach(reach)
                .map_err(|at| anyhow::anyhow!("Admin reach card is invalid at {at}"))?;
        }
        // The setup census: the protocol, a time, the closed words and every text.
        AdminResponse::SetupCensus { census } => {
            if census.protocol_version != ADMIN_PROTOCOL_VERSION || census.observed_at_ms.get() == 0
            {
                anyhow::bail!("Admin setup census is invalid");
            }
            vulpine_protocol::validate_setup_census(census)
                .map_err(|at| anyhow::anyhow!("Admin setup census is invalid at {at}"))?;
        }
        // An Install herdr-core answer: a fleet label, closed words, versions, a hash, a hex code.
        AdminResponse::HerdrCoreInstall { install } => {
            if !vulpine_protocol::herdr_core_install_ok(install) {
                anyhow::bail!("Admin herdr-core install answer is invalid");
            }
        }
        // The Frontier agents card: the protocol, a time, the closed words and every bound.
        AdminResponse::FrontierAgents { agents } => {
            if agents.protocol_version != ADMIN_PROTOCOL_VERSION || agents.observed_at_ms.get() == 0
            {
                anyhow::bail!("Admin frontier agents card is invalid");
            }
            vulpine_protocol::validate_frontier_agents(agents)
                .map_err(|at| anyhow::anyhow!("Admin frontier agents card is invalid at {at}"))?;
        }
        // The message book: the protocol, a time, closed words, labels and short ids.
        AdminResponse::PeerMessages { book } => vulpine_protocol::validate_peer_book(book)
            .map_err(|at| anyhow::anyhow!("Admin message book is invalid at {at}"))?,
        // The self-report's bounds, and no secret- or path-shaped text.
        AdminResponse::VulpineReport { report } => {
            vulpine_protocol::validate_vulpine_report(report)
                .map_err(|at| anyhow::anyhow!("Admin vulpine report is invalid at {at}"))?;
            let texts = std::iter::once(report.say.as_str()).chain(
                report
                    .facts
                    .iter()
                    .flat_map(|fact| [fact.label.as_str(), fact.value.as_str()]),
            );
            if texts.into_iter().any(sensitive_admin_text) {
                anyhow::bail!("Admin vulpine report carries sensitive text");
            }
        }
        AdminResponse::NotifyMute { .. } => {}
        AdminResponse::CameraPtz { camera_ptz } => super::camera_ptz::check(camera_ptz)?,
        AdminResponse::CameraFrameBytes { frame_bytes } => {
            super::camera_ptz::check_bytes(frame_bytes)?
        }
        // A decision probe: the protocol, a time, closed words, probabilities in [0, 1], names only.
        AdminResponse::DecisionProbe { probe } => vulpine_protocol::validate_decision_probe(probe)
            .map_err(|at| anyhow::anyhow!("Admin decision probe is invalid at {at}"))?,
        // A gateway op's plan, receipt or refusal: closed words, bounded lines.
        AdminResponse::Op { op } => super::hardpoints::validate_op_response(op)?,
        // Packs: ids, versions, closed words, bare hosts; never a path, URL query or ticket.
        AdminResponse::Packs { packs } => vulpine_protocol::validate_admin_packs(packs)
            .map_err(|at| anyhow::anyhow!("Admin packs answer is invalid at {at}"))?,
        AdminResponse::Error {
            protocol_version,
            request_id,
            code,
            message,
        } => super::hardpoints::validate_error_response(
            *protocol_version,
            request_id.as_deref(),
            code,
            message,
        )?,
    }
    Ok(())
}

/// A render row's receipts carry closed words only (the
/// frontend's kind is a portable id ≤ 40 chars; a newer frontend may name a
/// kind this gateway does not know).
pub fn render_receipts_are_closed(receipts: &vulpine_protocol::AdminRenderReceipts) -> bool {
    let portable = |value: &str| {
        !value.is_empty()
            && value.len() <= 40
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    };
    receipts.last_kind.as_deref().is_none_or(portable)
        && receipts
            .last_outcome
            .as_deref()
            .is_none_or(|word| matches!(word, "drawn" | "refused" | "dropped"))
        && receipts.last_reason.as_deref().is_none_or(|word| {
            matches!(
                word,
                "unknown_kind" | "bad_body" | "render_failed" | "bad_envelope" | "no_panel"
            )
        })
}

/// A row's media routes are out of bounds: none at all (an
/// absent list says that), more than `MAX_MEDIA_ROUTES`, a generation of 0, a
/// zero `reported_at_ms`, or one known route twice. A word newer than this
/// build (`unknown`) is never the reason.
pub fn media_routes_invalid(routes: &[vulpine_protocol::AdminMediaRoute]) -> bool {
    let mut seen = BTreeSet::new();
    routes.is_empty()
        || routes.len() > super::caps::presentation::MAX_MEDIA_ROUTES
        || routes.iter().any(|route| {
            route.reported_at_ms == 0
                || super::caps::presentation::media_route_generation_reason(route.generation)
                    .is_some()
                || (route.route != vulpine_protocol::AdminMediaRouteKind::Unknown
                    && !seen.insert(route.route))
        })
}

/// A frame row names a bare JPEG in the frames directory (or
/// nothing) and stays within the socket's string budget.
pub fn camera_frame_is_bounded(frame: &vulpine_protocol::AdminCameraFrame) -> bool {
    frame.subject.len() <= 160
        && frame.place.as_deref().is_none_or(|p| p.len() <= 120)
        && frame
            .file
            .as_deref()
            .is_none_or(crate::frames::frame_file_is_safe)
        && frame.error.as_deref().is_none_or(|e| e.len() <= 400)
        // The change in one sentence, 400 bytes at most.
        && frame.camera_changed.as_ref().is_none_or(|change| {
            change.summary.as_deref().is_none_or(|s| s.len() <= 400)
                && change.confidence_pct.is_none_or(|pct| pct <= 100)
        })
        // A number the operator says, and one of the two sources.
        && frame.number.is_none_or(|number| (1..1000).contains(&number))
        && frame
            .source
            .as_deref()
            .is_none_or(|source| matches!(source, "frigate" | "ring"))
        && frame.ptz.as_ref().is_none_or(super::camera_ptz::ptz_bounded)
}

/// An Admin row's owner readiness — at least one owner;
/// each slot a counted change at a real instant; a degraded owner carries
/// its own reason (wake fails open, speech falls back to text), a ready
/// owner none.
pub fn valid_session_readiness(row: &vulpine_protocol::AdminSessionReadiness) -> bool {
    use vulpine_protocol::{AdminOwnerReadiness, ReadinessReason as R, ReadinessState as S};
    let ok = |slot: Option<AdminOwnerReadiness>, extra: Option<R>| {
        slot.is_none_or(|c| {
            c.generation > 0
                && c.since_ms > 0
                && match (c.state, c.reason) {
                    (S::Ready, None) => true,
                    (S::Degraded, Some(r)) => r == R::QualificationFailed || extra == Some(r),
                    _ => false,
                }
        })
    };
    (row.invocation.is_some() || row.tts.is_some() || row.stt.is_some())
        && ok(row.invocation, Some(R::WakeFailedOpen))
        && ok(row.tts, Some(R::TextOnly))
        && ok(row.stt, None)
}

/// The presence projection carries flags, instants, and
/// portable identifiers only — never text. Bounds mirror the event store.
pub fn validate_presence_snapshot(
    presence: &vulpine_protocol::AdminPresenceSnapshot,
) -> Result<()> {
    fn portable(value: &str, max: usize) -> bool {
        !value.is_empty()
            && value.len() <= max
            && value.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
            })
    }
    if presence.protocol_version != ADMIN_PROTOCOL_VERSION
        || presence.observation_generation.get() == 0
        || presence.observed_at_ms.get() == 0
    {
        anyhow::bail!("Admin presence generation is invalid");
    }
    if presence.history.len() > super::caps::presence::PRESENCE_HISTORY_CAPACITY {
        anyhow::bail!("Admin presence history exceeds its bound");
    }
    let states =
        std::iter::once(&presence.state).chain(presence.history.iter().map(|entry| &entry.state));
    for state in states {
        if state
            .turn_id
            .as_deref()
            .is_some_and(|id| !portable(id, 128))
        {
            anyhow::bail!("Admin presence turn identifier is invalid");
        }
        if state.idle_s > 0
            && matches!(
                state.phase,
                vulpine_protocol::AdminPresencePhase::Armed
                    | vulpine_protocol::AdminPresencePhase::Thinking
                    | vulpine_protocol::AdminPresencePhase::Speaking
            )
        {
            anyhow::bail!("Admin presence reports idle seconds while active");
        }
    }
    let mut previous = 0;
    for entry in &presence.history {
        if !portable(&entry.event, 64) {
            anyhow::bail!("Admin presence history event is not a portable identifier");
        }
        if entry.generation.get() <= previous || entry.observed_at_ms.get() == 0 {
            anyhow::bail!("Admin presence history is not monotonic");
        }
        previous = entry.generation.get();
    }
    Ok(())
}

pub fn validate_js_safe_json_value(value: &Value) -> Result<()> {
    const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

    let mut stack = vec![value];
    while let Some(current) = stack.pop() {
        match current {
            Value::Number(number) => {
                let safe = number
                    .as_i64()
                    .is_some_and(|value| (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&value))
                    || number
                        .as_u64()
                        .is_some_and(|value| value <= MAX_SAFE_INTEGER as u64)
                    || number.as_f64().is_some_and(|value| {
                        value.is_finite()
                            && (value.fract() != 0.0 || value.abs() <= MAX_SAFE_INTEGER as f64)
                    });
                if !safe {
                    anyhow::bail!("Admin JSON integer exceeds JavaScript's safe range");
                }
            }
            Value::Array(values) => stack.extend(values.iter()),
            Value::Object(values) => stack.extend(values.values()),
            Value::Null | Value::Bool(_) | Value::String(_) => {}
        }
    }
    Ok(())
}

/// The dictation window's bounds — at most 20 holds, 16 keys
/// per count list, and every label short printable ASCII with no space (a
/// request id, a bundle id or a reason word; never words).
pub fn validate_dictation_window(window: &vulpine_protocol::AdminDictationWindow) -> Result<()> {
    use super::caps::dictation_stats::{MAX_COUNT_KEYS, MAX_LABEL_CHARS, MAX_RECENT_HOLDS};
    fn label(text: &str) -> bool {
        !text.is_empty()
            && text.len() <= MAX_LABEL_CHARS
            && text.chars().all(|c| c.is_ascii_graphic())
    }
    if window.observed_at_ms.get() == 0 || window.recent.len() > MAX_RECENT_HOLDS {
        anyhow::bail!("Admin dictation window is invalid");
    }
    for counts in [
        &window.holds_by_mode,
        &window.inserts_by_binding,
        &window.refusals,
        &window.review_choices,
    ] {
        if counts.len() > MAX_COUNT_KEYS || counts.iter().any(|count| !label(&count.key)) {
            anyhow::bail!("Admin dictation counts exceed bounds");
        }
    }
    for hold in &window.recent {
        let optional = [
            hold.focus_bundle_id.as_deref(),
            hold.outcome.as_deref(),
            hold.proof_binding.as_deref(),
            hold.erase.as_deref(),
        ];
        if !label(&hold.request_id)
            || !label(&hold.mode)
            || optional.iter().flatten().any(|text| !label(text))
        {
            anyhow::bail!("Admin dictation hold exceeds bounds");
        }
    }
    Ok(())
}

/// The room note's Admin row. Closed
/// words only (the mode, the table's groups and classes, the reasons and
/// `tv_source`), a room label of at most 32 portable characters, and counts
/// that add up; never the note's prose line. Under `mode = "off"` there is
/// no note and no count.
pub fn validate_ambient_note(note: &vulpine_protocol::AdminAmbientNote) -> Result<()> {
    use super::ambient_note::{
        admin_group_is_known, admin_room_is_portable, table_entry, MAX_ADMIN_WINDOWS, NOTE_REASONS,
        SOUND_TABLE, TV_SOURCE_HOME_ASSISTANT,
    };
    fn unique<'a>(mut words: impl Iterator<Item = &'a str>) -> bool {
        let mut seen = BTreeSet::new();
        words.all(|word| seen.insert(word))
    }
    let today = &note.today;
    let off = match note.mode.as_str() {
        "off" => true,
        "shadow" => false,
        _ => anyhow::bail!("Admin ambient note mode is invalid"),
    };
    let skipped: u64 = today
        .skipped
        .iter()
        .fold(0u64, |acc, skip| acc.saturating_add(u64::from(skip.n)));
    if skipped.saturating_add(u64::from(today.carried)) > u64::from(today.computed)
        || today
            .skipped
            .iter()
            .any(|skip| skip.n == 0 || !NOTE_REASONS.contains(&skip.reason.as_str()))
        || !unique(today.skipped.iter().map(|skip| skip.reason.as_str()))
        || (off && (note.last.is_some() || today.computed > 0))
        // A dropped narration needs a carried note today (the
        // guard exists only for a turn that carried one); off drops none.
        || today
            .narration_dropped
            .is_some_and(|n| n > 0 && (off || today.carried == 0))
    {
        anyhow::bail!("Admin ambient note counts exceed bounds");
    }
    if let Some(last) = note.last.as_ref() {
        let room_bad = last
            .room
            .as_deref()
            .is_some_and(|room| !admin_room_is_portable(room) || sensitive_admin_text(room));
        if room_bad
            || last.groups.iter().any(|group| !admin_group_is_known(group))
            || !unique(last.groups.iter().map(String::as_str))
            || last.classes.len() > SOUND_TABLE.len()
            || last
                .classes
                .iter()
                .any(|class| table_entry(class).is_none())
            || !unique(last.classes.iter().map(String::as_str))
            || last.windows > MAX_ADMIN_WINDOWS
            || last.windows_playback > MAX_ADMIN_WINDOWS
            || last.carried == last.reason.is_some()
            || last
                .reason
                .as_deref()
                .is_some_and(|reason| !NOTE_REASONS.contains(&reason))
            || last
                .tv_source
                .as_deref()
                .is_some_and(|tv| tv != TV_SOURCE_HOME_ASSISTANT)
            || (last.carried && last.room.is_none())
            || last.at_ms.get() == 0
        {
            anyhow::bail!("Admin ambient note exceeds bounds");
        }
    }
    Ok(())
}

/// The Enrollment row. Closed words (the
/// state, the reason a refused or discarded row carries and only such a row
/// carries), bounded counts, and a channel whose source is `mic`; an idle
/// row has no time and no channel. Never a path, a value of the embedding or
/// any audio: the struct has no field that could hold one.
pub fn validate_speaker_enrollment(row: &vulpine_protocol::AdminSpeakerEnrollment) -> Result<()> {
    use super::speaker_enroll::{EnrollReason, EnrollState, MAX_SECONDS, MAX_WINDOWS};
    let Some(state) = EnrollState::from_word(&row.state) else {
        anyhow::bail!("Admin speaker enrollment state is invalid");
    };
    let reason_ok = match (state, row.reason.as_deref()) {
        (EnrollState::Refused | EnrollState::Discarded, Some(reason)) => {
            EnrollReason::from_word(reason).is_some()
        }
        (EnrollState::Refused | EnrollState::Discarded, None) => false,
        (_, reason) => reason.is_none(),
    };
    let idle = state == EnrollState::Idle;
    if !reason_ok
        || row.windows > MAX_WINDOWS
        || row.seconds > MAX_SECONDS
        || (idle && (row.at_ms.is_some() || row.channel.is_some() || row.windows > 0))
        || (!idle && row.at_ms.is_none_or(|at| at.get() == 0))
        || row.channel.as_ref().is_some_and(|channel| {
            channel.source != "mic"
                || !super::sanitize::admin_channel_is_safe(channel)
                || channel.room.as_deref().is_some_and(sensitive_admin_text)
        })
    {
        anyhow::bail!("Admin speaker enrollment exceeds bounds");
    }
    Ok(())
}

/// The Brain section — at most
/// [`super::brain::MAX_ROSTER_PIS`] pis, each with a 1-128 byte printable
/// continuity id, a printable model name of at most 128 bytes, a real start
/// and a closed outcome word; the four lanes once each, in their order.
pub fn validate_brain_snapshot(brain: &vulpine_protocol::AdminBrainSnapshot) -> Result<()> {
    let printable = |text: &str| {
        !text.is_empty() && text.len() <= 128 && text.chars().all(|c| c.is_ascii_graphic())
    };
    let lanes: Vec<&str> = brain.lanes.iter().map(|lane| lane.lane.as_str()).collect();
    let expected: Vec<&str> = super::brain::BrainLane::ALL
        .iter()
        .map(|lane| lane.as_str())
        .collect();
    let pis_ok = brain.pis.iter().all(|pi| {
        printable(&pi.continuity_id)
            && pi.model.as_deref().is_none_or(printable)
            && pi.started_at_ms.get() > 0
            && pi.launches > 0
            && pi.last_close.as_ref().is_none_or(|close| {
                matches!(
                    close.outcome.as_str(),
                    "hook_ran" | "killed" | "exited_before_retire"
                ) && close.at_ms.get() > 0
                    && close.exit.as_deref().is_none_or(|exit| {
                        exit.len() <= 32 && exit.chars().all(|c| c.is_ascii_graphic() || c == ' ')
                    })
            })
            // The context row and the during-work row.
            && vulpine_protocol::brain_pi_rows_ok(pi)
    });
    if brain.pis.len() > super::brain::MAX_ROSTER_PIS || lanes != expected || !pis_ok {
        anyhow::bail!("Admin brain section exceeds bounds");
    }
    Ok(())
}

/// The operator-affect section. Off carries `opt_in` alone;
/// on, a state word or a receipt of counts, a date, a tool file name and
/// finite medians — never a path (the sanitizer's word list is the check).
pub fn validate_operator_affect(affect: &vulpine_protocol::AdminOperatorAffect) -> Result<()> {
    super::operator_affect::validate_operator_affect(affect)
}
