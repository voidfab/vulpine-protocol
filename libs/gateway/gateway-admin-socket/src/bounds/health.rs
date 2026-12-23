//! The Health and Performance snapshots' bounds and the Glyph footprint
//! report's rule.

use std::collections::BTreeSet;

use anyhow::Result;
use vulpine_protocol::{
    AdminComponentHealth, AdminGlyphFootprintReport, AdminHealthSeverity, AdminHealthSnapshot,
    AdminObservedState, AdminPerformanceSnapshot, AdminReconnectState, AdminTransportKind,
    ADMIN_PROTOCOL_VERSION,
};

/// The most components one Health snapshot carries. The presentation cap's twelve
/// connections take four rows each, and the gateway's own components need the rest.
pub const MAX_HEALTH_COMPONENTS: usize = 96;

/// The most topology edges one Health snapshot carries.
pub const MAX_HEALTH_EDGES: usize = 128;

/// The Utterances row's devices, at most (the gateway counts later keys under `other`).
pub const MAX_UTTERANCE_DEVICES: usize = 8;

/// At most the ring's records, each a bounded plain turn id and at most one span per
/// closed stage, every span forward; the week's counts exactly seven days ending on a whole hour.
fn turn_tracks_ok(performance: &AdminPerformanceSnapshot) -> bool {
    use vulpine_protocol::{ADMIN_TURN_HOURS, ADMIN_TURN_STAGES, ADMIN_TURN_STAGE_RECORDS};
    let record_ok = |r: &vulpine_protocol::AdminTurnStages| {
        let mut seen_stages = BTreeSet::new();
        !r.turn_id.is_empty()
            && r.turn_id.len() <= 64
            && r.turn_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':'))
            && r.stages.len() <= ADMIN_TURN_STAGES.len()
            && r.stages.iter().all(|s| {
                s.start_ms <= s.end_ms
                    && ADMIN_TURN_STAGES.contains(&s.stage.as_str())
                    && seen_stages.insert(s.stage.as_str())
            })
    };
    let stages_ok = performance.turn_stages.as_ref().is_none_or(|records| {
        records.len() <= ADMIN_TURN_STAGE_RECORDS && records.iter().all(record_ok)
    });
    let hours_ok = performance
        .turn_hours
        .as_ref()
        .is_none_or(|h| h.turns.len() == ADMIN_TURN_HOURS && h.last_hour_ms.get() % 3_600_000 == 0);
    stages_ok && hours_ok
}

pub fn validate_health_snapshot(health: &AdminHealthSnapshot) -> Result<()> {
    if health.protocol_version != ADMIN_PROTOCOL_VERSION
        || health.observation_generation.get() == 0
        || health.components.len() > MAX_HEALTH_COMPONENTS
        || health.edges.len() > MAX_HEALTH_EDGES
    {
        anyhow::bail!("Admin health snapshot bounds or version are invalid");
    }
    let mut component_ids = BTreeSet::new();
    for component in &health.components {
        if !component_ids.insert(component.component_id.as_str()) {
            anyhow::bail!("Admin health component identity, generation, or probe is invalid");
        }
        validate_health_component(component, health.observation_generation.get())?;
    }
    for edge in &health.edges {
        if edge.observation_generation != health.observation_generation
            || !component_ids.contains(edge.from_component.as_str())
            || !component_ids.contains(edge.to_component.as_str())
        {
            anyhow::bail!("Admin topology edge references stale or unknown evidence");
        }
    }
    if let Some(lq) = &health.label_queue {
        if let Some(pull) = &lq.last_pull {
            let text_ok = |s: &str| {
                !s.is_empty()
                    && s.len() <= 64
                    && !s.chars().any(crate::sensitive::is_unsafe_admin_char)
            };
            if !text_ok(&pull.at) || pull.since.as_deref().is_some_and(|s| !text_ok(s)) {
                anyhow::bail!("Admin label queue pull receipt carries invalid text");
            }
        }
    }
    Ok(())
}

/// Whether a component id is one the snapshot can carry at all (non-empty, at most 128 bytes). A row whose id fails
/// this cannot be named, so a server drops it rather than serving it as a refused row.
pub fn health_component_id_ok(component_id: &str) -> bool {
    !component_id.is_empty()
        && component_id.len() <= 128
        && !component_id
            .chars()
            .any(crate::sensitive::is_unsafe_admin_char)
}

/// One row's rules, alone: everything [`validate_health_snapshot`] asks of a component except that its id is unique
/// in the snapshot. The gateway runs each row through this so one bad row is served as a
/// refused row and the rest still answer, instead of one row blanking the whole Health view.
pub fn validate_health_component(component: &AdminComponentHealth, generation: u64) -> Result<()> {
    if !health_component_id_ok(&component.component_id)
        || component.observation_generation.get() != generation
        || component.probe.is_empty()
        || component.probe.len() > 128
        || component
            .probe
            .chars()
            .any(crate::sensitive::is_unsafe_admin_char)
    {
        anyhow::bail!("Admin health component identity, generation, or probe is invalid");
    }
    if component.state == AdminObservedState::Unknown {
        if component.severity != AdminHealthSeverity::Unknown
            || component.probe != "not_observed"
            || component.observed_at_ms.get() != 0
            || component.live_identity.is_some()
            || component.reconnect.state != AdminReconnectState::Unknown
            || component.reconnect.attempts != 0
            || component.queue.capacity.is_some()
            || component.queue.drops.is_some()
        {
            anyhow::bail!("Unknown Admin health state carries invented live evidence");
        }
    } else if component.observed_at_ms.get() == 0
        || component.stale_after_ms.get() == 0
        || component.probe == "not_observed"
        || component.reconnect.state == AdminReconnectState::Unknown
        || (component.queue.capacity.is_some() && component.queue.drops.is_none())
    {
        anyhow::bail!("Observed Admin health state is missing freshness evidence");
    }
    if component.state == AdminObservedState::Reconnecting
        && (component.reconnect.state != AdminReconnectState::Attempting
            || component.reconnect.attempts == 0)
    {
        anyhow::bail!("Admin reconnect state lacks an observed attempt");
    }
    if component.state != AdminObservedState::Reconnecting
        && component.reconnect.state == AdminReconnectState::Attempting
    {
        anyhow::bail!("Admin reconnect attempt contradicts component state");
    }
    for value in [
        component.desired_identity.as_deref(),
        component.effective_identity.as_deref(),
        component.live_identity.as_deref(),
        component.degraded_capability.as_deref(),
        component.terminal_reason.as_deref(),
        component.repair_action.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if value.len() > 256 || value.chars().any(crate::sensitive::is_unsafe_admin_char) {
            // The id is a closed name, never the text: a refused snapshot says which row to shorten.
            anyhow::bail!(
                "Admin health component text exceeds its byte bound or carries unsafe characters ({}: {} bytes)",
                component.component_id,
                value.len()
            );
        }
    }
    Ok(())
}

pub fn validate_performance_snapshot(performance: &AdminPerformanceSnapshot) -> Result<()> {
    if performance.protocol_version != ADMIN_PROTOCOL_VERSION
        || performance.observation_generation.get() == 0
    {
        anyhow::bail!("Admin performance envelope is invalid");
    }
    if !matches!(performance.metrics.len(), 0 | 5) {
        anyhow::bail!("Admin performance metric set is incomplete");
    }
    if !performance.metrics.is_empty() && performance.observed_at_ms.get() == 0 {
        anyhow::bail!("Admin performance metrics lack observation time");
    }
    if let Some(usage) = &performance.brain_usage {
        if usage.turns.get() == 0
            || usage.last_at_ms.get() == 0
            || usage.session_total.get() < usage.last_total.get()
            || usage.session_cost_microdollars.get() < usage.last_cost_microdollars.get()
        {
            anyhow::bail!("Admin brain usage contradicts itself");
        }
    }
    // The Glyph's own report, within the frame's bounds
    if let Some(footprint) = &performance.glyph_footprint {
        if !glyph_footprint_is_valid(footprint) {
            anyhow::bail!("Admin Glyph footprint report contradicts itself");
        }
    }
    // The Turn budget row, each leg within its window and its p50 under its p90
    if let Some(budget) = &performance.turn_budget {
        let contradicts = |leg: &vulpine_protocol::AdminTurnBudgetLeg| {
            leg.samples > budget.window_turns
                || (leg.samples == 0) != leg.p50_ms.is_none()
                || leg.p50_ms.is_some() != leg.p90_ms.is_some()
                || leg.p50_ms > leg.p90_ms
                || leg.budget_p50_ms > leg.budget_p90_ms
        };
        if budget.legs.iter().any(contradicts) {
            anyhow::bail!("Admin turn budget contradicts itself");
        }
    }
    // The Utterances row, at most eight devices whose records add up to the day's
    if let Some(day) = &performance.utterances {
        let key_ok = |key: &str| {
            !key.is_empty()
                && key.len() <= 64
                && key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-'))
        };
        if !super::operator_affect::is_iso_date(&day.day)
            || day.devices.len() > MAX_UTTERANCE_DEVICES
            || day.devices.iter().map(|d| u64::from(d.rows)).sum::<u64>() != u64::from(day.rows)
            || day
                .devices
                .iter()
                .any(|d| d.rows == 0 || !key_ok(&d.device))
        {
            anyhow::bail!("Admin utterances row contradicts itself");
        }
    }
    // The stage records and the week of hourly counts
    if !turn_tracks_ok(performance) {
        anyhow::bail!("Admin turn stages or turn hours contradict themselves");
    }
    let mut seen = BTreeSet::new();
    let mut window_sample_count = None;
    for metric in &performance.metrics {
        if metric.component_id != "gateway"
            || metric.model_id.is_some()
            || metric.transport != Some(AdminTransportKind::WebSocket)
            || metric.voice_profile_id.is_some()
            || metric.class != vulpine_protocol::AdminLatencyClass::Unknown
            || metric.window_sample_count.get() == 0
            || metric.p50_ms.get() > metric.p95_ms.get()
        {
            anyhow::bail!("Admin performance metric contradicts current trace authority");
        }
        if !seen.insert((metric.stage, metric.class)) {
            anyhow::bail!("Admin performance metric identity is duplicated");
        }
        match window_sample_count {
            None => window_sample_count = Some(metric.window_sample_count.get()),
            Some(expected) if expected == metric.window_sample_count.get() => {}
            Some(_) => anyhow::bail!("Admin performance metric windows disagree"),
        }
    }
    if window_sample_count.is_some_and(|count| performance.accepted_turn_count.get() < count) {
        anyhow::bail!("Admin performance lifetime count is smaller than its window");
    }
    Ok(())
}

/// The largest size a footprint report may carry, in
/// tenths of a MiB (64 GiB: more than any laptop holds).
pub const MAX_FOOTPRINT_TENTHS: u32 = 64 * 1024 * 10;

/// The most processes a Glyph's coalition sums (the app, its helpers,
/// WebKit's three).
pub const MAX_FOOTPRINT_PROCESSES: u32 = 64;

/// A session id the report row carries (the Admin row's bound).
pub const MAX_FOOTPRINT_SESSION_ID: usize = 128;

pub fn session_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_FOOTPRINT_SESSION_ID
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.:".contains(c))
}

/// Why a kept report is not one the frame's bounds allow; `None` when
/// it is.
pub fn footprint_reason(report: &AdminGlyphFootprintReport) -> Option<&'static str> {
    let sizes = [
        Some(report.main_mb_tenths),
        report.webkit_mb_tenths,
        report.helpers_mb_tenths,
        Some(report.total_mb_tenths),
        report.max_mb_tenths,
    ];
    if report.total_mb_tenths == 0
        || sizes.iter().flatten().any(|n| *n > MAX_FOOTPRINT_TENTHS)
        || report
            .processes
            .is_some_and(|n| n == 0 || n > MAX_FOOTPRINT_PROCESSES)
    {
        return Some("out_of_bounds");
    }
    let parts = [
        Some(report.main_mb_tenths),
        report.webkit_mb_tenths,
        report.helpers_mb_tenths,
    ];
    if parts.iter().flatten().any(|n| *n > report.total_mb_tenths) {
        return Some("inconsistent");
    }
    None
}

/// The Admin validator's rule for the snapshot's `glyph_footprint`.
pub fn glyph_footprint_is_valid(report: &AdminGlyphFootprintReport) -> bool {
    footprint_reason(report).is_none()
        && report.reported_at_ms.get() > 0
        && report.session_id.as_deref().is_none_or(session_id_ok)
        && glyph_gpu_words(report.gpu.as_deref(), report.gpu_reason.as_deref())
            == (report.gpu.as_deref(), report.gpu_reason.as_deref())
}

/// Whether the Glyph's gpu orb draws its WGSL pass.
pub const GLYPH_GPU_WORDS: [&str; 2] = ["webgpu", "fallback"];
/// The gpu orb's fallback reasons, snake case (GpuOrb's `data-gpu-reason`).
pub const GLYPH_GPU_REASONS: [&str; 7] = [
    "no_navigator_gpu",
    "no_adapter",
    "adapter_error",
    "no_context",
    "shader_error",
    "setup_error",
    "device_lost",
];

/// A report's gpu words as the snapshot keeps them: a known `gpu` word,
/// and a known reason only beside `fallback`. An unknown word is dropped (a
/// newer Glyph's), never the report.
pub fn glyph_gpu_words(
    gpu: Option<&str>,
    reason: Option<&str>,
) -> (Option<&'static str>, Option<&'static str>) {
    let Some(gpu) = gpu.and_then(|word| GLYPH_GPU_WORDS.iter().copied().find(|w| *w == word))
    else {
        return (None, None);
    };
    let reason = (gpu == "fallback")
        .then(|| reason.and_then(|word| GLYPH_GPU_REASONS.iter().copied().find(|w| *w == word)))
        .flatten();
    (Some(gpu), reason)
}
