//! An Admin reply read row by row when it does not decode whole.
//!
//! The Admin used to decode a reply in one `serde_json::from_slice`, so one row with a field the
//! client could not read (the gateway socket's sanitizer renamed `token`-named keys) failed
//! the whole read and the tab stayed blank or stale. [`decode_admin_response`] decodes the reply
//! whole first; only when that fails does it print the reply's payload one value per line, with
//! the JSON path of each line, decode it as its own snapshot type so the error's line names the
//! path, and drop the innermost array row on that path (or an optional top-level section). It
//! repeats, bounded, until the rest decodes, and returns a note per dropped row naming the reply
//! kind, the path and the field. A required section that cannot be read still fails the read, and
//! the error names the field instead of a line and column.

use anyhow::{anyhow, Context as _, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use vulpine_protocol::{
    AdminAnnouncementsSnapshot, AdminApprovalsSnapshot, AdminCameraFramesSnapshot,
    AdminCatalogSnapshot, AdminDecisionShadowSnapshot, AdminDispatchSnapshot, AdminEventSnapshot,
    AdminFleetSnapshot, AdminHardpoints, AdminHealthSnapshot, AdminHomeActionsSnapshot,
    AdminHomeSnapshot, AdminPerformanceSnapshot, AdminPiSpendSnapshot, AdminPipelinesSnapshot,
    AdminPresenceSnapshot, AdminPresentationSnapshot, AdminResponse, AdminRoomSpeakersSnapshot,
    AdminSnapshot, AdminSoundInbox, AdminSoundsSnapshot, AdminSpeechTextSnapshot,
    AdminToolCatalogSnapshot, AdminToolReceiptsSnapshot, AdminToolTogglesSnapshot,
    AdminTurnOutcomes, AdminWakeInbox, AdminWatchesSnapshot,
};

/// At most this many rows are dropped from one reply before the read fails.
pub const MAX_UNREADABLE_ROWS: usize = 64;
/// A note's problem text is cut to this many bytes.
const MAX_PROBLEM_BYTES: usize = 160;
/// A note's path is cut to this many bytes.
const MAX_PATH_BYTES: usize = 160;
/// Bounds on `Located` formatting so pathological JSON cannot blow up memory or stack.
const MAX_LOCATED_LINES: usize = 65_536;
const MAX_LOCATED_DEPTH: usize = 64;

/// One part of a reply the Admin could not read and left out. A note is made by the client and
/// never crosses the socket. It names fields and rows as the reply spells them and never repeats
/// a value: the decoder echoes what it could not read, and [`problem_of`] blanks that.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminUnreadable {
    /// The reply kind (the response's `type`: `fleet`, `pi_spend`, ...).
    pub kind: String,
    /// Where in that reply's payload: `away_doctor[0].master` (the row, then the field it could
    /// not read) or a section name.
    pub path: String,
    /// What the decoder said, without its line and column (`missing field \`master\``).
    pub problem: String,
    /// What was left out: `row` (one array element) or `section` (an optional top-level field).
    pub dropped: String,
}

type Check = fn(&str) -> Result<(), serde_json::Error>;

fn check<T: DeserializeOwned>(text: &str) -> Result<(), serde_json::Error> {
    serde_json::from_str::<T>(text).map(|_| ())
}

/// The read replies (the response `type`, its payload field, the payload's type). A reply kind
/// not listed here decodes whole or not at all.
const PAYLOADS: &[(&str, &str, Check)] = &[
    ("snapshot", "snapshot", check::<AdminSnapshot> as Check),
    ("health", "health", check::<AdminHealthSnapshot> as Check),
    (
        "performance",
        "performance",
        check::<AdminPerformanceSnapshot> as Check,
    ),
    ("events", "events", check::<AdminEventSnapshot> as Check),
    (
        "presentation",
        "presentation",
        check::<AdminPresentationSnapshot> as Check,
    ),
    (
        "presence",
        "presence",
        check::<AdminPresenceSnapshot> as Check,
    ),
    ("home", "home", check::<AdminHomeSnapshot> as Check),
    (
        "announcements",
        "announcements",
        check::<AdminAnnouncementsSnapshot> as Check,
    ),
    (
        "room_speakers",
        "room_speakers",
        check::<AdminRoomSpeakersSnapshot> as Check,
    ),
    (
        "pi_spend",
        "pi_spend",
        check::<AdminPiSpendSnapshot> as Check,
    ),
    (
        "decision_shadow",
        "decision_shadow",
        check::<AdminDecisionShadowSnapshot> as Check,
    ),
    (
        "home_actions",
        "home_actions",
        check::<AdminHomeActionsSnapshot> as Check,
    ),
    ("fleet", "fleet", check::<AdminFleetSnapshot> as Check),
    (
        "approvals",
        "approvals",
        check::<AdminApprovalsSnapshot> as Check,
    ),
    (
        "camera_frames",
        "camera_frames",
        check::<AdminCameraFramesSnapshot> as Check,
    ),
    (
        "speech_text",
        "speech_text",
        check::<AdminSpeechTextSnapshot> as Check,
    ),
    (
        "tool_receipts",
        "tool_receipts",
        check::<AdminToolReceiptsSnapshot> as Check,
    ),
    (
        "tool_catalog",
        "tool_catalog",
        check::<AdminToolCatalogSnapshot> as Check,
    ),
    (
        "dispatch",
        "dispatch",
        check::<AdminDispatchSnapshot> as Check,
    ),
    ("catalog", "catalog", check::<AdminCatalogSnapshot> as Check),
    (
        "pipelines",
        "pipelines",
        check::<AdminPipelinesSnapshot> as Check,
    ),
    (
        "tool_toggles",
        "tool_toggles",
        check::<AdminToolTogglesSnapshot> as Check,
    ),
    ("watches", "watches", check::<AdminWatchesSnapshot> as Check),
    ("sounds", "sounds", check::<AdminSoundsSnapshot> as Check),
    ("sound_inbox", "inbox", check::<AdminSoundInbox> as Check),
    (
        "turn_outcomes",
        "outcomes",
        check::<AdminTurnOutcomes> as Check,
    ),
    ("wake_inbox", "inbox", check::<AdminWakeInbox> as Check),
    (
        "hardpoints",
        "hardpoints",
        check::<AdminHardpoints> as Check,
    ),
];

/// The reply kinds read row by row (the response `type` values).
pub fn tolerant_kinds() -> impl Iterator<Item = &'static str> {
    PAYLOADS.iter().map(|(kind, _, _)| *kind)
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    Key(String),
    Index(usize),
}

fn sanitize_note_text(text: &str) -> String {
    crate::sensitive::strip_ansi_and_invisibles(text)
        .chars()
        .filter(|ch| !ch.is_control())
        .collect()
}

fn display_path(steps: &[Step]) -> String {
    let mut out = String::new();
    for step in steps {
        match step {
            Step::Key(key) => {
                if !out.is_empty() {
                    out.push('.');
                }
                out.push_str(&sanitize_note_text(key));
            }
            Step::Index(index) => out.push_str(&format!("[{index}]")),
        }
    }
    cut(out, MAX_PATH_BYTES)
}

fn cut(mut text: String, max: usize) -> String {
    if text.len() > max {
        let mut end = max;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

/// A value printed one scalar, one opening and one closing bracket per line, with the JSON path
/// of every line stored via a parent-linked arena (O(1) per line), so a decode error's line names
/// where it is without quadratic memory amplification.
struct Located {
    text: String,
    nodes: Vec<(Option<usize>, Step)>,
    lines: Vec<Option<usize>>,
}

impl Located {
    fn of(value: &Value) -> Result<Self> {
        let mut located = Located {
            text: String::new(),
            nodes: Vec::new(),
            lines: Vec::new(),
        };
        located.write(value, None, 0, String::new(), "")?;
        Ok(located)
    }

    fn line(&mut self, node: Option<usize>, text: &str) -> Result<()> {
        if self.lines.len() >= MAX_LOCATED_LINES {
            return Err(anyhow!(
                "Admin reply exceeds tolerant decode line budget ({MAX_LOCATED_LINES})"
            ));
        }
        self.text.push_str(text);
        self.text.push('\n');
        self.lines.push(node);
        Ok(())
    }

    fn write(
        &mut self,
        value: &Value,
        parent: Option<usize>,
        depth: usize,
        prefix: String,
        suffix: &str,
    ) -> Result<()> {
        if depth > MAX_LOCATED_DEPTH {
            return Err(anyhow!(
                "Admin reply exceeds tolerant decode depth ({MAX_LOCATED_DEPTH})"
            ));
        }
        match value {
            Value::Object(entries) => {
                self.line(parent, &format!("{prefix}{{"))?;
                let last = entries.len().saturating_sub(1);
                for (index, (key, child)) in entries.iter().enumerate() {
                    let node_id = self.nodes.len();
                    self.nodes.push((parent, Step::Key(key.clone())));
                    let key_text = serde_json::to_string(key).unwrap_or_else(|_| "\"\"".into());
                    self.write(
                        child,
                        Some(node_id),
                        depth + 1,
                        format!("{key_text}: "),
                        if index == last { "" } else { "," },
                    )?;
                }
                self.line(parent, &format!("}}{suffix}"))
            }
            Value::Array(items) => {
                self.line(parent, &format!("{prefix}["))?;
                let last = items.len().saturating_sub(1);
                for (index, child) in items.iter().enumerate() {
                    let node_id = self.nodes.len();
                    self.nodes.push((parent, Step::Index(index)));
                    self.write(
                        child,
                        Some(node_id),
                        depth + 1,
                        String::new(),
                        if index == last { "" } else { "," },
                    )?;
                }
                self.line(parent, &format!("]{suffix}"))
            }
            scalar => {
                let text = serde_json::to_string(scalar).unwrap_or_else(|_| "null".into());
                self.line(parent, &format!("{prefix}{text}{suffix}"))
            }
        }
    }

    /// The path of a 1-based error line (`serde_json::Error::line`); empty for line 0.
    fn path_at(&self, line: usize) -> Vec<Step> {
        let Some(mut cursor) = line
            .checked_sub(1)
            .and_then(|index| self.lines.get(index))
            .copied()
            .flatten()
        else {
            return Vec::new();
        };
        let mut steps = Vec::new();
        loop {
            let (parent, step) = &self.nodes[cursor];
            steps.push(step.clone());
            match parent {
                Some(next) => cursor = *next,
                None => break,
            }
        }
        steps.reverse();
        steps
    }
}

/// What a note says when the decoder's message still names something the Admin does not print.
const UNPRINTABLE_PROBLEM: &str = "a value the Admin cannot read";

/// The kinds of value serde names with the value itself beside them, and the quote around it.
const ECHOED_KINDS: [(&str, char); 5] = [
    ("string", '"'),
    ("integer", '`'),
    ("floating point", '`'),
    ("boolean", '`'),
    ("character", '`'),
];
/// The kinds serde names alone.
const BARE_KINDS: [&str; 7] = [
    "null",
    "map",
    "sequence",
    "byte array",
    "unit value",
    "Option value",
    "enum",
];

/// `invalid type: ...` and `invalid value: ...` with the echoed value blanked, whatever its kind: the
/// kind stays when it is one serde names, and nothing else does. The echo ends at the last
/// `, expected` (a value may hold those words), or at the end of the text when there is none.
fn blank_echoed_value(text: &str) -> String {
    const REDACTED: &str = crate::log_scrub::REDACTED;
    let Some(start) = ["invalid type: ", "invalid value: "]
        .iter()
        .filter_map(|marker| text.find(marker).map(|at| at + marker.len()))
        .min()
    else {
        return text.to_string();
    };
    let (head, rest) = text.split_at(start);
    let (echo, expected) = rest.split_at(rest.rfind(", expected").unwrap_or(rest.len()));
    let kept = if BARE_KINDS.contains(&echo) {
        echo.to_string()
    } else {
        ECHOED_KINDS
            .iter()
            .find(|(kind, quote)| {
                echo.strip_prefix(*kind)
                    .and_then(|value| value.strip_prefix(' '))
                    .is_some_and(|value| value.starts_with(*quote))
            })
            .map_or_else(
                || REDACTED.to_string(),
                |(kind, quote)| format!("{kind} {quote}{REDACTED}{quote}"),
            )
    };
    format!("{head}{kept}{expected}")
}

/// The decoder's message without its position and without the value it echoes: the kind of value
/// and what was expected stay. A `missing field` message names only our own field, so it is kept as it is.
fn problem_of(error: &serde_json::Error) -> String {
    let text = error.to_string();
    let text = match text.rfind(" at line ") {
        Some(at) => &text[..at],
        None => text.as_str(),
    };
    let text = sanitize_note_text(text);
    if missing_field(&text).is_some() {
        return cut(text, MAX_PROBLEM_BYTES);
    }
    let blanked = crate::log_scrub::scrub_log_line(&blank_echoed_value(&text));
    if crate::sensitive::sensitive_admin_text(&blanked) {
        return UNPRINTABLE_PROBLEM.to_string();
    }
    cut(blanked, MAX_PROBLEM_BYTES)
}

/// `missing field \`x\`` names `x`.
fn missing_field(problem: &str) -> Option<String> {
    let rest = problem.strip_prefix("missing field `")?;
    rest.split_once('`').map(|(name, _)| name.to_string())
}

/// The rows left out so far, by their array's path in the reply as sent (ascending indices).
type LeftOut = BTreeMap<Vec<Step>, Vec<usize>>;

/// `steps` in the reply as sent: each index moved past the rows of its array already left out,
/// so a note names the row the gateway sent, not its place after earlier rows went.
fn as_sent(steps: &[Step], left_out: &LeftOut) -> Vec<Step> {
    let mut sent = Vec::with_capacity(steps.len());
    for step in steps {
        let step = match step {
            Step::Index(index) => {
                let mut original = *index;
                for removed in left_out.get(&sent).map(Vec::as_slice).unwrap_or_default() {
                    if *removed <= original {
                        original += 1;
                    } else {
                        break;
                    }
                }
                Step::Index(original)
            }
            key => key.clone(),
        };
        sent.push(step);
    }
    sent
}

/// Removes the value at `steps` from `root`; false when nothing was there.
fn remove_at(root: &mut Value, steps: &[Step]) -> bool {
    let Some((last, parent_steps)) = steps.split_last() else {
        return false;
    };
    let mut parent = root;
    for step in parent_steps {
        let next = match (step, parent) {
            (Step::Key(key), Value::Object(entries)) => entries.get_mut(key),
            (Step::Index(index), Value::Array(items)) => items.get_mut(*index),
            _ => None,
        };
        match next {
            Some(value) => parent = value,
            None => return false,
        }
    }
    match (last, parent) {
        (Step::Key(key), Value::Object(entries)) => entries.remove(key).is_some(),
        (Step::Index(index), Value::Array(items)) if *index < items.len() => {
            items.remove(*index);
            true
        }
        _ => false,
    }
}

fn check_json_depth(bytes: &[u8], max_depth: usize) -> Result<()> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for &b in bytes {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'{' | b'[' => {
                depth += 1;
                if depth > max_depth {
                    return Err(anyhow!(
                        "Admin reply exceeds maximum JSON depth ({max_depth})"
                    ));
                }
            }
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    Ok(())
}

/// One Admin reply, decoded whole when it can be, else row by row: the response and a note for
/// every row or optional section left out (empty when the reply decoded whole). Fails when the
/// bytes are not a JSON reply, the reply kind is not a read, a required section cannot be read,
/// or more than [`MAX_UNREADABLE_ROWS`] rows would be left out.
pub fn decode_admin_response(bytes: &[u8]) -> Result<(AdminResponse, Vec<AdminUnreadable>)> {
    if bytes.len() as u64 > crate::markers::MAX_ADMIN_RESPONSE_BYTES {
        return Err(anyhow!(
            "Admin response exceeds {} bytes",
            crate::markers::MAX_ADMIN_RESPONSE_BYTES
        ));
    }
    check_json_depth(bytes, MAX_LOCATED_DEPTH)?;
    let whole = match serde_json::from_slice::<AdminResponse>(bytes) {
        Ok(response) => return Ok((response, Vec::new())),
        Err(error) => error,
    };
    let Ok(mut value) = serde_json::from_slice::<Value>(bytes) else {
        return Err(whole.into());
    };
    let kind = value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let Some((_, field, check)) = PAYLOADS.iter().find(|(name, _, _)| *name == kind) else {
        return Err(whole.into());
    };
    let Some(payload) = value.get_mut(*field) else {
        return Err(whole.into());
    };
    let mut notes = Vec::new();
    let mut left_out = LeftOut::new();
    loop {
        let located = Located::of(payload)?;
        let error = match check(&located.text) {
            Ok(()) => break,
            Err(error) => error,
        };
        let problem = problem_of(&error);
        let at = located.path_at(error.line());
        let mut named = as_sent(&at, &left_out);
        if let Some(field) = missing_field(&problem) {
            named.push(Step::Key(field));
        }
        let (target, dropped) = match at.iter().rposition(|step| matches!(step, Step::Index(_))) {
            Some(row) => (at[..=row].to_vec(), "row"),
            None => match at.first() {
                Some(section @ Step::Key(_)) => (vec![section.clone()], "section"),
                _ => {
                    return Err(anyhow!(
                        "{kind} could not read {}: {problem}",
                        display_path(&named)
                    ))
                }
            },
        };
        if notes.len() >= MAX_UNREADABLE_ROWS || !remove_at(payload, &target) {
            return Err(anyhow!(
                "{kind} could not read {}: {problem}",
                display_path(&named)
            ));
        }
        if let Some((Step::Index(_), array)) = target.split_last() {
            let sent = as_sent(&target, &left_out);
            if let (Some(Step::Index(original)), Some(array_sent)) =
                (sent.last(), sent.get(..array.len()))
            {
                let rows = left_out.entry(array_sent.to_vec()).or_default();
                let at = rows.partition_point(|row| row < original);
                rows.insert(at, *original);
            }
        }
        notes.push(AdminUnreadable {
            kind: kind.clone(),
            path: display_path(&named),
            problem,
            dropped: dropped.to_string(),
        });
    }
    let response = serde_json::from_value::<AdminResponse>(value)
        .with_context(|| format!("{kind} decoded row by row but not whole"))?;
    Ok((response, notes))
}

#[cfg(test)]
#[path = "tolerant_tests.rs"]
mod tests;
