//! The Watches card's bounds, checked by the gateway before the answer leaves the socket and by
//! every Admin shell after it arrives. The gateway keeps at most 32 open watches and 32 settled ones; a line that
//! reads like a secret is withheld before it gets here.

use anyhow::Result;
use vulpine_protocol::{AdminWatchRow, AdminWatchesSnapshot, ADMIN_PROTOCOL_VERSION};

use crate::sensitive::sensitive_admin_text;

/// Open watches the gateway keeps at once (its `MAX_OPEN`).
pub const MAX_OPEN: usize = 32;
/// Settled watches it keeps (its MAX_SETTLED).
pub const MAX_RECENT: usize = 32;
/// What a watch waits for.
pub const KINDS: [&str; 5] = ["presence", "agent", "ci", "camera", "sound"];
pub const STATES: [&str; 4] = ["open", "fired", "cancelled", "expired"];
pub const MAX_LINE: usize = 160;
pub const MAX_CONDITION: usize = 200;
pub const MAX_TIMES: u32 = 5;

fn valid_id(id: &str) -> bool {
    id.strip_prefix("watch-").is_some_and(|n| {
        !n.is_empty()
            && n.len() <= 12
            && !n.starts_with('0')
            && n.chars().all(|c| c.is_ascii_digit())
    })
}

fn valid_row(row: &AdminWatchRow) -> bool {
    valid_id(&row.id)
        && KINDS.contains(&row.kind.as_str())
        && STATES.contains(&row.state.as_str())
        && !row.condition.is_empty()
        && row.condition.chars().count() <= MAX_CONDITION
        && !row.line.is_empty()
        && row.line.chars().count() <= MAX_LINE
        && !sensitive_admin_text(&row.line)
        && (1..=MAX_TIMES).contains(&row.times)
        && row.fires <= row.times
        && row.window.as_deref().is_none_or(|w| w.len() == 11)
}

pub fn validate_snapshot(snapshot: &AdminWatchesSnapshot) -> Result<()> {
    if snapshot.protocol_version != ADMIN_PROTOCOL_VERSION
        || snapshot.observed_at_ms.get() == 0
        || snapshot.open.len() > MAX_OPEN
        || snapshot.recent.len() > MAX_RECENT
        || snapshot.open.iter().any(|row| row.state != "open")
        || snapshot.recent.iter().any(|row| row.state == "open")
        || !snapshot.open.iter().chain(&snapshot.recent).all(valid_row)
    {
        anyhow::bail!("Admin watches snapshot is invalid");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, state: &str) -> AdminWatchRow {
        AdminWatchRow {
            id: id.to_string(),
            kind: "presence".to_string(),
            condition: "you arrive home".to_string(),
            line: "Call the vet.".to_string(),
            state: state.to_string(),
            times: 1,
            fires: u32::from(state == "fired"),
            armed: false,
            created_at_ms: 1_u64.into(),
            expires_at_ms: 2_u64.into(),
            last_fired_at_ms: None,
            window: Some("07:00-22:00".to_string()),
        }
    }

    fn snapshot(open: Vec<AdminWatchRow>, recent: Vec<AdminWatchRow>) -> AdminWatchesSnapshot {
        AdminWatchesSnapshot {
            protocol_version: ADMIN_PROTOCOL_VERSION,
            observed_at_ms: 5_u64.into(),
            enabled: true,
            max_open: 32,
            unreadable: false,
            open,
            recent,
        }
    }

    #[test]
    fn watch_card_bounds_hold_the_gateway_to_its_shape() {
        let good = snapshot(vec![row("watch-1", "open")], vec![row("watch-2", "fired")]);
        assert!(validate_snapshot(&good).is_ok());
        // A settled row among the open, an open one among the settled, a hex id, an unknown kind.
        assert!(validate_snapshot(&snapshot(vec![row("watch-1", "fired")], vec![])).is_err());
        assert!(validate_snapshot(&snapshot(vec![], vec![row("watch-1", "open")])).is_err());
        assert!(validate_snapshot(&snapshot(vec![row("watch-deadbeef", "open")], vec![])).is_err());
        let mut odd = row("watch-1", "open");
        odd.kind = "url".to_string();
        assert!(validate_snapshot(&snapshot(vec![odd], vec![])).is_err());
        // Too many, more fires than times, a line over the bound.
        let many = (1..=33)
            .map(|n| row(&format!("watch-{n}"), "open"))
            .collect();
        assert!(validate_snapshot(&snapshot(many, vec![])).is_err());
        let mut over = row("watch-1", "open");
        over.fires = 2;
        assert!(validate_snapshot(&snapshot(vec![over], vec![])).is_err());
        let mut long = row("watch-1", "open");
        long.line = "x".repeat(MAX_LINE + 1);
        assert!(validate_snapshot(&snapshot(vec![long], vec![])).is_err());
    }
}
