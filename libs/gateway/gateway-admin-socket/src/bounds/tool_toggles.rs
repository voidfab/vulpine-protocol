//! The bounds on the tool-toggles projection (`AdminResponse::ToolToggles`), checked by the
//! gateway before it leaves the socket and by every Admin shell after it arrives.

use anyhow::Result;
use vulpine_protocol::{AdminToolTogglesSnapshot, ADMIN_PROTOCOL_VERSION};

pub const MAX_LOADOUTS: usize = 64;
pub const MAX_TOOLS: usize = 512;
pub const MAX_NAME: usize = 64;
pub const MAX_TEXT: usize = 200;

fn name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

fn text_ok(text: &str) -> bool {
    text.len() <= MAX_TEXT && !text.chars().any(char::is_control)
}

pub fn validate_snapshot(snapshot: &AdminToolTogglesSnapshot) -> Result<()> {
    if snapshot.protocol_version != ADMIN_PROTOCOL_VERSION
        || snapshot.observed_at_ms.get() == 0
        || snapshot.loadouts.len() > MAX_LOADOUTS
        || snapshot
            .overlay_error
            .as_deref()
            .is_some_and(|text| !text_ok(text))
    {
        anyhow::bail!("Admin tool toggles are invalid");
    }
    for loadout in &snapshot.loadouts {
        if !name_ok(&loadout.loadout) || loadout.tools.len() > MAX_TOOLS {
            anyhow::bail!("Admin tool toggles carry an invalid loadout");
        }
        for tool in &loadout.tools {
            if !name_ok(&tool.tool) || tool.locked.as_deref().is_some_and(|text| !text_ok(text)) {
                anyhow::bail!("Admin tool toggles carry an invalid tool row");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_protocol::{AdminToolState, AdminToolToggle, AdminToolToggleLoadout};

    fn snapshot(tool: &str) -> AdminToolTogglesSnapshot {
        AdminToolTogglesSnapshot {
            protocol_version: ADMIN_PROTOCOL_VERSION,
            observed_at_ms: 1u64.into(),
            overlay_present: true,
            overlay_error: None,
            deferred_hint: false,
            loadouts: vec![AdminToolToggleLoadout {
                loadout: "vigil".to_string(),
                prefill: Some(10),
                prefill_saved: Some(0),
                tools: vec![AdminToolToggle {
                    tool: tool.to_string(),
                    state: AdminToolState::Deferred,
                    locked: None,
                    prefill: Some(10),
                }],
            }],
        }
    }

    #[test]
    fn a_tool_toggles_projection_is_bounded() {
        assert!(validate_snapshot(&snapshot("pi_github")).is_ok());
        assert!(validate_snapshot(&snapshot("pi github\n")).is_err());
        let mut stale = snapshot("pi_github");
        stale.protocol_version = stale.protocol_version.saturating_add(1);
        assert!(validate_snapshot(&stale).is_err());
        let mut long = snapshot("pi_github");
        long.overlay_error = Some("x".repeat(MAX_TEXT + 1));
        assert!(validate_snapshot(&long).is_err());
    }
}
