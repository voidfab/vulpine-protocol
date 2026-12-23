//! The Admin's Satellite fleet — every live
//! room endpoint (a `kind: satellite` frontend such as the Voice PE puck's
//! bridge or a Stack-chan, and any `role: speaker`) with its room, its phase,
//! when its session started, and its playback link: the `playback_done` acks
//! the gateway stamped (the last one's measured `audible_ms`) and its resumes
//! after a dropped link (answered, chunks replayed, refused with the latest
//! closed reason). A projection of the presentation snapshot the gateway
//! already sends; words, counts and ids only — no address, no key.

use vulpine_protocol::{
    AdminPresentationPhase, AdminPresentationSnapshot, FrontendKind, FrontendRole,
};

pub use vulpine_protocol::AdminVoiceRoomEndpoint as SatelliteRow;

/// The rows: live satellites and speakers, by room, then session.
pub fn satellite_fleet(snapshot: &AdminPresentationSnapshot) -> Vec<SatelliteRow> {
    let mut rows: Vec<SatelliteRow> = snapshot
        .sessions
        .iter()
        .filter(|s| s.phase != AdminPresentationPhase::Disconnected)
        .filter(|s| {
            s.kind == Some(FrontendKind::Satellite) || s.role == Some(FrontendRole::Speaker)
        })
        .map(|s| SatelliteRow {
            connection_id: s.connection_id.clone(),
            session_id: s.session_id.clone().filter(|id| !id.is_empty()),
            client: s
                .client
                .as_deref()
                .map(|word| crate::bounds::caps::presentation::known_client_word(word).to_string()),
            room: s.room.clone(),
            role: s.role,
            phase: s.phase,
            started_at_ms: s.started_at_ms,
            playback: s.satellite_playback.clone(),
        })
        .collect();
    rows.sort_by(|a, b| {
        (&a.room, &a.session_id, &a.connection_id).cmp(&(&b.room, &b.session_id, &b.connection_id))
    });
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn session(
        connection: &str,
        kind: &str,
        role: &str,
        room: &str,
        phase: &str,
    ) -> serde_json::Value {
        json!({
            "interaction_mode": null, "connection_id": connection,
            "session_id": format!("s-{connection}"), "observation_generation": "1",
            "agent_id": null, "persona_id": null, "voice_profile_id": null,
            "voice_profile_label": null, "voice_source": null, "voice_selection_locked": null,
            "visual_theme": null, "speech_owner": "none", "phase": phase, "input_active": null,
            "output_active": null, "avatar_actions": [], "reduced_motion": null,
            "listener_state": "unknown", "persistent_error": null, "role": role, "kind": kind,
            "text_only": false, "client": "satellite", "room": room, "started_at_ms": 1_000,
        })
    }

    fn snapshot(sessions: Vec<serde_json::Value>) -> AdminPresentationSnapshot {
        serde_json::from_value(json!({
            "protocol_version": vulpine_protocol::ADMIN_PROTOCOL_VERSION,
            "observation_generation": "1",
            "sessions": sessions,
            "omitted_connections": "0",
        }))
        .unwrap()
    }

    #[test]
    fn the_fleet_lists_live_satellites_and_speakers_by_room_with_their_playback_link() {
        let mut puck = session("c2", "satellite", "full", "living-room", "speaking");
        puck["satellite_playback"] = json!({
            "acked": 3, "last_audible_ms": 2164, "resumed": 1, "replayed_chunks": 4,
            "refused": 1, "last_refusal": "ring_expired", "last_at_ms": 5_000
        });
        let rows = satellite_fleet(&snapshot(vec![
            session("c1", "overlay", "full", "office", "idle"),
            puck,
            session("c3", "satellite", "full", "kitchen", "idle"),
            session("c4", "overlay", "speaker", "bedroom", "idle"),
            session("c5", "satellite", "full", "attic", "disconnected"),
        ]));
        let rooms: Vec<_> = rows
            .iter()
            .map(|row| row.room.as_deref().unwrap())
            .collect();
        assert_eq!(rooms, ["bedroom", "kitchen", "living-room"]);
        let puck = &rows[2];
        assert_eq!(puck.client.as_deref(), Some("satellite"));
        assert_eq!(puck.phase, AdminPresentationPhase::Speaking);
        let link = puck.playback.as_ref().unwrap();
        assert_eq!(
            (link.acked, link.resumed, link.replayed_chunks, link.refused),
            (3, 1, 4, 1)
        );
        assert_eq!(link.last_refusal.as_deref(), Some("ring_expired"));
        assert_eq!(rows[1].playback, None, "no ack and no resume yet");
    }
}
