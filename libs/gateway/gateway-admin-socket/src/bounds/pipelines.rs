//! The Pipelines section's closed words, shapes and row rules; the gateway's record parser
//! reads them from here.

use anyhow::Result;
use vulpine_protocol::{
    AdminKindSkipped, AdminPipelineRow, AdminPipelinesSnapshot, ADMIN_PROTOCOL_VERSION,
};

pub const MAX_ROWS: usize = 50;

pub const MAX_STAGES: usize = 16;

pub const MAX_NAME: usize = 80;

pub const MAX_HOST: usize = 40;

pub const MAX_VERSION: usize = 40;

pub const MAX_PANE: usize = 32;

/// A stage's dispute or note on the wire, in characters.
pub const MAX_STAGE_TEXT: usize = 120;

/// `panes_closed` above this is not a count the sweep makes.
pub const MAX_PANES_CLOSED: u32 = 256;

/// Bounds on an acceptance contract (dispute.ts
/// `ACCEPTANCE_FILES_MAX`, `ACCEPTANCE_COMMANDS_MAX`).
pub const MAX_CONTRACT_FILES: usize = 20;

pub const MAX_CONTRACT_COMMANDS: usize = 10;

/// Herdr's word for the agent in a listed pane, `gone` (the list names
/// none of the record's panes) or `unknown` (the list is unread).
pub const AGENT_STATUS: [&str; 6] = ["working", "idle", "done", "blocked", "gone", "unknown"];

pub const STORE_WORDS: [&str; 3] = ["ok", "absent", "unreadable"];

pub const ROLES: [&str; 4] = ["build", "review", "test", "fix"];

pub const STATUSES: [&str; 5] = ["pending", "running", "done", "blocked", "incomplete"];

pub const OUTCOMES: [&str; 3] = ["DONE", "BLOCKED", "PARTIAL"];

pub const CLOSE_OUTCOMES: [&str; 2] = ["abandoned", "done"];

/// An open record's agent, as one closed word.
pub const LIVENESS: [&str; 4] = ["running", "reported", "stale", "unknown"];

/// The route words (pipeline.ts `StageRoute`).
pub const ROUTE_VIAS: [&str; 2] = ["lan", "fallback"];

/// An event's kinds (pipeline-run.ts `PipelineEvent`).
pub const EVENT_KINDS: [&str; 3] = ["stage", "outcome", "closed"];

pub const MAX_ALIAS: usize = 64;

pub const MAX_EVENT_AT: usize = 40;

/// The bound on a stage's evidence (pipeline.ts
/// `STAGE_EVIDENCE_MAX_LINES`).
pub const MAX_EVIDENCE_LINES: u32 = 40;

/// The herdr pipeline record's closed words, the one table the brain,
/// this projection and the Admin read. The six arrays below are parsed from it at
/// build time by [`closed_words`], so a word added to the table and not here (or the other way)
/// is a compile error, not a failing test; `the_closed_words_are_the_shared_table` in the
/// gateway stays as the check that the file is JSON its serde reader takes.
pub const CLOSED_WORDS: &str =
    include_str!("../../../../../benchmarks/fixtures/pipeline-closed-words.v1.json");

/// The `N` strings of the array under `"key"` in `table`, at compile time. The table's shape
/// is the fixture's: a top-level key, a colon, and an array of plain strings (no escapes). A
/// missing key, another shape, or a count that is not `N` stops the build with a message.
pub const fn closed_words<const N: usize>(table: &'static str, key: &str) -> [&'static str; N] {
    let bytes = table.as_bytes();
    let mut at = after_key(bytes, key.as_bytes());
    at = skip_space(bytes, at);
    if at >= bytes.len() || bytes[at] != b':' {
        panic!("pipeline-closed-words: a key is not followed by a colon");
    }
    at = skip_space(bytes, at.saturating_add(1));
    if at >= bytes.len() || bytes[at] != b'[' {
        panic!("pipeline-closed-words: a key's value is not an array");
    }
    at = at.saturating_add(1);
    let mut out = [""; N];
    let mut count = 0;
    loop {
        at = skip_space(bytes, at);
        if at >= bytes.len() {
            panic!("pipeline-closed-words: an array is not closed");
        }
        if bytes[at] == b']' {
            break;
        }
        if count > 0 {
            if bytes[at] != b',' {
                panic!("pipeline-closed-words: array words are not comma separated");
            }
            at = skip_space(bytes, at.saturating_add(1));
        }
        if at >= bytes.len() || bytes[at] != b'"' {
            panic!("pipeline-closed-words: an array holds a value that is not a string");
        }
        let start = at.saturating_add(1);
        let mut end = start;
        while end < bytes.len() && bytes[end] != b'"' {
            if bytes[end] == b'\\' {
                panic!("pipeline-closed-words: a word carries an escape");
            }
            end = end.saturating_add(1);
        }
        if end >= bytes.len() {
            panic!("pipeline-closed-words: a string is not closed");
        }
        if count == N {
            panic!("pipeline-closed-words: the table has more words than the constant holds");
        }
        let (_, rest) = bytes.split_at(start);
        let (word, _) = rest.split_at(end.saturating_sub(start));
        out[count] = match core::str::from_utf8(word) {
            Ok(word) => word,
            Err(_) => panic!("pipeline-closed-words: a word is not UTF-8"),
        };
        count = count.saturating_add(1);
        at = end.saturating_add(1);
    }
    if count != N {
        panic!("pipeline-closed-words: the table has fewer words than the constant holds");
    }
    out
}

/// The index just past `"key"` where the next non-space byte is a colon (a key, not a value).
const fn after_key(bytes: &[u8], key: &[u8]) -> usize {
    let Some(span) = key.len().checked_add(2) else {
        panic!("pipeline-closed-words: key length overflow");
    };
    let mut at: usize = 0;
    while let Some(end) = at.checked_add(span) {
        if end > bytes.len() {
            break;
        }
        let Some(close) = end.checked_sub(1) else {
            break;
        };
        if bytes[at] == b'"' && bytes[close] == b'"' {
            let mut i: usize = 0;
            while i < key.len() && bytes[at.saturating_add(1).saturating_add(i)] == key[i] {
                i = i.saturating_add(1);
            }
            let next = skip_space(bytes, end);
            if i == key.len() && next < bytes.len() && bytes[next] == b':' {
                return end;
            }
        }
        at = at.saturating_add(1);
    }
    panic!("pipeline-closed-words: a key is missing from the table")
}

const fn skip_space(bytes: &[u8], mut at: usize) -> usize {
    while at < bytes.len() && matches!(bytes[at], b' ' | b'\n' | b'\r' | b'\t') {
        at = at.saturating_add(1);
    }
    at
}

/// The stage agent kinds (cadence.ts `STAGE_AGENT_KINDS`).
pub const AGENT_KINDS: [&str; 4] = closed_words(CLOSED_WORDS, "agent_kinds");

/// The report carriers (the report tool's harness.ts
/// `ReportCarrier`).
pub const CARRIERS: [&str; 3] = closed_words(CLOSED_WORDS, "carriers");

/// The start proofs (pipeline.ts stage `start`).
pub const START_PROOFS: [&str; 4] = closed_words(CLOSED_WORDS, "start_proofs");

/// The hold words (stallSignals.ts
/// `LivenessHoldKind`), then `startup_dialog` (a start
/// herdr answered `agent_not_ready`; stallSignals.ts `STAGE_HELD_WORDS`).
pub const HELD_BY: [&str; 7] = closed_words(CLOSED_WORDS, "held_by");

/// The stage verdict's SHADOW actions (the brain's
/// verdictShadow.ts `SHADOW_ACTIONS`, the stage-verdict pack's `needs_you`
/// rule and its `today` fallback). Nothing routes on them.
pub const VERDICT_SHADOW: [&str; 2] = ["needs_you", "today"];

/// The stall signals, and `time` for the stall
/// rule's minutes (a `stalled` object with no signal).
pub const STALL_SIGNALS: [&str; 3] = closed_words(CLOSED_WORDS, "stall_signals");

/// The word the projection sends for each [`STALL_SIGNALS`] word, in the same
/// order. The socket's sanitizer blanks a non-prose value carrying `token`, so the stored `token`
/// (a pane's turn token ended the stage) is `turn_end` on the wire.
pub const STALL_SIGNALS_WIRE: [&str; 3] = closed_words(CLOSED_WORDS, "stall_signals_wire");

/// The reasons a start passed over a kind (cadence.ts `KindSkipped`).
pub const SKIP_WHYS: [&str; 2] = closed_words(CLOSED_WORDS, "skip_whys");

/// A record keeps at most three kinds per stage, so at most three skipped.
pub const MAX_KIND_SKIPPED: usize = 3;

/// `fallback_kinds` holds one or two kinds.
pub const MAX_FALLBACK_KINDS: usize = 2;

/// A record keeps at most three kinds per stage (cadence.ts
/// `MAX_STAGE_KINDS`).
pub const MAX_STAGE_KINDS: usize = 3;

/// The `report_grace_minutes` bound (0 to 60).
pub const MAX_REPORT_GRACE: u32 = 60;

/// A report count above this is not one a record makes.
pub const MAX_REPORT_COUNT: u32 = 10_000;

pub fn word(set: &[&'static str], value: &str) -> Option<&'static str> {
    set.iter().copied().find(|w| *w == value)
}

pub fn name_shaped(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_NAME
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'/')
}

pub fn host_shaped(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_HOST
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-')
}

/// A herdr pane id (`w12:p1`, `wE:p1`): dispatch_records' shape.
pub fn pane_shaped(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_PANE
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b':' || b == b'_' || b == b'-')
}

pub fn version_shaped(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_VERSION
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'.' | b'_' | b'-' | b'+'))
}

pub fn iso_ms(value: &str) -> Option<u64> {
    let at =
        time::OffsetDateTime::parse(value.trim(), &time::format_description::well_known::Rfc3339)
            .ok()?;
    u64::try_from(at.unix_timestamp_nanos() / 1_000_000).ok()
}

/// A projected `kinds` list's bounds (the projection's and the
/// validator's rule).
pub fn stage_kinds_ok(kinds: &[String]) -> bool {
    (2..=MAX_STAGE_KINDS).contains(&kinds.len())
        && kinds.iter().all(|k| word(&AGENT_KINDS, k).is_some())
        && kinds
            .iter()
            .enumerate()
            .all(|(i, k)| !kinds[..i].contains(k))
}

/// An ssh alias as a record holds it (no user): a host name or an ssh config
/// alias.
pub fn alias_shaped(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_ALIAS
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

pub fn event_at_shaped(at: &str) -> bool {
    at.len() <= MAX_EVENT_AT && iso_ms(at).is_some()
}

pub fn stage_text_is_bounded(text: &Option<String>) -> bool {
    text.as_deref().is_none_or(|t| {
        !t.is_empty()
            && t.chars().count() <= MAX_STAGE_TEXT
            && !t
                .chars()
                .any(|c| c.is_control() || (c.is_whitespace() && c != ' '))
            && super::sanitize::speech_text_exportable(t)
    })
}

/// The validator's half for `AdminResponse::Pipelines`: closed words for
/// the store, role, status, outcome and close; short shaped names; counts in
/// range; no closed row without the toggle.
pub fn validate_snapshot(snapshot: &AdminPipelinesSnapshot) -> Result<()> {
    let bad = snapshot.protocol_version != ADMIN_PROTOCOL_VERSION
        || snapshot.observed_at_ms.get() == 0
        || word(&STORE_WORDS, &snapshot.store).is_none()
        || snapshot.pipelines.len() > MAX_ROWS
        || snapshot.pipelines.len() as u64 > u64::from(snapshot.records)
        || snapshot
            .pipelines
            .iter()
            .any(|row| !row_is_bounded(row, snapshot.include_closed));
    if bad {
        anyhow::bail!("Admin pipelines projection is invalid");
    }
    Ok(())
}

pub fn row_is_bounded(row: &AdminPipelineRow, include_closed: bool) -> bool {
    let closed_word = |set: &[&'static str], value: &Option<String>| {
        value.as_deref().is_none_or(|v| word(set, v).is_some())
    };
    name_shaped(&row.name)
        && row
            .repo
            .as_deref()
            .is_none_or(|r| name_shaped(r) && !r.contains('/'))
        && host_shaped(&row.host)
        && row.of as usize <= MAX_STAGES
        && row.stage <= row.of
        && (row.of == 0 || row.stage >= 1)
        && row.disputed <= row.of
        && closed_word(&ROLES, &row.role)
        && closed_word(&STATUSES, &row.status)
        && closed_word(&OUTCOMES, &row.outcome)
        && closed_word(&CLOSE_OUTCOMES, &row.closed)
        && (include_closed || row.closed.is_none())
        && row.herdr_version.as_deref().is_none_or(version_shaped)
        && liveness_is_bounded(row)
        && optional_fields_are_bounded(row)
        && acceptance_is_bounded(row)
        && route_and_event_are_bounded(row)
        && contract_counts_are_bounded(row)
        && stage_words_are_bounded(row)
        && row
            .verdict_shadow
            .as_deref()
            .is_none_or(|v| word(&VERDICT_SHADOW, v).is_some())
}

/// Every stage word in its closed set, the skipped kinds and the
/// fallback kinds within their bounds, the counts positive and bounded, a
/// report-now time shaped, the grace within 60 minutes.
pub fn stage_words_are_bounded(row: &AdminPipelineRow) -> bool {
    let closed = |set: &[&'static str], value: &Option<String>| {
        value.as_deref().is_none_or(|v| word(set, v).is_some())
    };
    let count = |n: Option<u32>| n.is_none_or(|n| (1..=MAX_REPORT_COUNT).contains(&n));
    let skipped_ok = |list: &Vec<AdminKindSkipped>| {
        !list.is_empty()
            && list.len() <= MAX_KIND_SKIPPED
            && list.iter().all(|s| {
                word(&AGENT_KINDS, &s.kind).is_some() && word(&SKIP_WHYS, &s.why).is_some()
            })
    };
    let stages_ok = row.stages.iter().all(|stage| {
        closed(&AGENT_KINDS, &stage.agent)
            && closed(&CARRIERS, &stage.carrier)
            && closed(&START_PROOFS, &stage.start)
            && closed(&HELD_BY, &stage.held_by)
            && closed(&STALL_SIGNALS_WIRE, &stage.stall_signal)
            && stage.kind_skipped.as_ref().is_none_or(skipped_ok)
            && count(stage.fence_refused)
            && stage
                .report_now
                .as_ref()
                .is_none_or(|r| event_at_shaped(&r.at))
            && stage.kinds.as_deref().is_none_or(stage_kinds_ok)
    });
    let fallback_ok = row.fallback_kinds.as_ref().is_none_or(|list| {
        !list.is_empty()
            && list.len() <= MAX_FALLBACK_KINDS
            && list.iter().all(|k| word(&AGENT_KINDS, k).is_some())
    });
    stages_ok
        && count(row.unfenced_reports)
        && count(row.prose_verdicts)
        && fallback_ok
        && row
            .report_grace_minutes
            .is_none_or(|n| n <= MAX_REPORT_GRACE)
}

/// The contract counts within their bounds, passed at most the total,
/// not both totals zero; the evidence count within its bound.
pub fn contract_counts_are_bounded(row: &AdminPipelineRow) -> bool {
    row.contract.as_ref().is_none_or(|c| {
        c.files_passed <= c.files_total
            && c.commands_passed <= c.commands_total
            && c.files_total as usize <= MAX_CONTRACT_FILES
            && c.commands_total as usize <= MAX_CONTRACT_COMMANDS
            && c.files_total.saturating_add(c.commands_total) > 0
    }) && row
        .evidence_lines
        .is_none_or(|n| (1..=MAX_EVIDENCE_LINES).contains(&n))
}

/// A route is one of the route words and an alias; a last event one of the
/// event kinds and a short ISO time (and its note one short line).
pub fn route_and_event_are_bounded(row: &AdminPipelineRow) -> bool {
    row.route
        .as_ref()
        .is_none_or(|r| word(&ROUTE_VIAS, &r.via).is_some() && alias_shaped(&r.alias))
        && row.last_event.as_ref().is_none_or(|e| {
            word(&EVENT_KINDS, &e.kind).is_some()
                && event_at_shaped(&e.at)
                && stage_text_is_bounded(&e.note)
        })
}

/// The acceptance counts within their bounds and not both zero; a
/// stalled count is at least one and at most the stage count.
pub fn acceptance_is_bounded(row: &AdminPipelineRow) -> bool {
    row.acceptance.as_ref().is_none_or(|a| {
        a.files as usize <= MAX_CONTRACT_FILES
            && a.commands as usize <= MAX_CONTRACT_COMMANDS
            && a.files.saturating_add(a.commands) > 0
    }) && row.stalled.is_none_or(|n| n >= 1 && n <= row.of)
}

/// `agent_status` is a closed word on every row the operator has not
/// closed and absent on a closed one, agrees with `liveness` (a running pane
/// is not gone; a stale row's pane is); `panes_closed` in range; one stage
/// entry per stage (or none, as an older parse sent), closed words, and one
/// short line of dispute or note each.
pub fn optional_fields_are_bounded(row: &AdminPipelineRow) -> bool {
    let agent_ok = match row.agent_status.as_deref() {
        None => row.closed.is_some(),
        Some(word) => row.closed.is_none() && AGENT_STATUS.contains(&word),
    };
    let agrees = match row.liveness.as_deref() {
        Some("running") => row.agent_status.as_deref() != Some("gone"),
        Some("stale") => row.agent_status.as_deref() == Some("gone"),
        _ => true,
    };
    agent_ok
        && agrees
        && row.panes_closed.is_none_or(|n| n <= MAX_PANES_CLOSED)
        && (row.stages.is_empty() || row.stages.len() == row.of as usize)
        && row.stages.iter().all(|stage| {
            word(&ROLES, &stage.role).is_some()
                && word(&STATUSES, &stage.status).is_some()
                && stage_text_is_bounded(&stage.dispute)
                && stage_text_is_bounded(&stage.note)
        })
}

/// `liveness` is a closed word on an open row and absent on a settled
/// or closed one; `stale` agrees with it; a pane rides only a `running` row
/// and is pane-shaped; `stage_min` only on an open row.
pub fn liveness_is_bounded(row: &AdminPipelineRow) -> bool {
    let open = row.outcome.is_none() && row.closed.is_none();
    let word_ok = match row.liveness.as_deref() {
        None => !open,
        Some(word) => open && LIVENESS.contains(&word),
    };
    let running = row.liveness.as_deref() == Some("running");
    word_ok
        && row.stale == (row.liveness.as_deref() == Some("stale"))
        && match row.pane.as_deref() {
            None => !running,
            Some(pane) => running && pane_shaped(pane),
        }
        && (open || row.stage_min.is_none())
}
