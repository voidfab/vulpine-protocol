//! The Voice page's one read: the presentation snapshot with the two row lists every page derives from it, the live
//! sessions and the room endpoints.
//!
//! A gateway that has the `voice_snapshot` reply sends all three together, so the page shows one moment. An older one
//! answers three separate commands, and [`VoicePagePoller`] reads those instead. Either way the page gets a
//! [`VoiceDecodedBundle`] whose rows passed the same bounds. In the single reply the rows must also be exactly the
//! ones this build derives from the presentation it carries ([`validate_voice_snapshot`]); three separate reads are
//! three moments, so there the rows may differ from the presentation.

use anyhow::{bail, Context as _, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use vulpine_protocol::{
    AdminDecimalU64, AdminPresentationSnapshot, AdminRequest, AdminResponse, ADMIN_PROTOCOL_VERSION,
};

pub use vulpine_protocol::{
    ADMIN_VOICE_SNAPSHOT_COMMAND, ADMIN_VOICE_SNAPSHOT_REQUEST_TYPE,
    ADMIN_VOICE_SNAPSHOT_RESPONSE_TYPE, LEGACY_VOICE_COMMANDS, VOICE_DECODED_KIND,
};

use crate::bounds::caps::presentation::{is_word_shape, MAX_ROOM_CHARS};
use crate::bounds::presentation::validate_presentation_snapshot;
use crate::live_sessions::{live_sessions as project_live_sessions, LiveSession};
use crate::satellite_fleet::{satellite_fleet as project_satellite_fleet, SatelliteRow};

pub use crate::bounds::caps::presentation::MAX_PRESENTATION_CONNECTIONS;
/// The longest connection id of a row, in bytes.
pub const MAX_CONNECTION_ID_BYTES: usize = 128;
/// The longest session id of a row, in bytes.
pub const MAX_SESSION_ID_BYTES: usize = 64;
/// How often the poller asks an older gateway for the two row lists; between two asks it derives them.
pub const TEN_SECONDS_MS: u64 = 10_000;

/// What the Voice page draws from: one presentation and the rows derived from it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceDecodedBundle {
    /// Always [`VOICE_DECODED_KIND`], so a stored bundle says what it is.
    pub kind: String,
    pub protocol_version: u32,
    /// The presentation's own generation, never 0 in a bundle that was read.
    pub observation_generation: AdminDecimalU64,
    pub presentation: AdminPresentationSnapshot,
    pub live_sessions: Vec<LiveSession>,
    pub room_endpoints: Vec<SatelliteRow>,
}

impl VoiceDecodedBundle {
    /// The bundle of a presentation, its rows derived here. Nothing is checked.
    pub fn from_presentation(presentation: AdminPresentationSnapshot) -> Self {
        let live_sessions = project_live_sessions(&presentation);
        let room_endpoints = project_satellite_fleet(&presentation);
        Self {
            kind: VOICE_DECODED_KIND.to_string(),
            protocol_version: presentation.protocol_version,
            observation_generation: presentation.observation_generation,
            presentation,
            live_sessions,
            room_endpoints,
        }
    }

    /// The bundle of rows that arrived with their presentation; refused when any part fails [`validate_voice_snapshot`].
    pub fn from_parts(
        presentation: AdminPresentationSnapshot,
        live_sessions: Vec<LiveSession>,
        room_endpoints: Vec<SatelliteRow>,
    ) -> Result<Self> {
        validate_voice_snapshot(&presentation, &live_sessions, &room_endpoints)?;
        Ok(Self {
            kind: VOICE_DECODED_KIND.to_string(),
            protocol_version: presentation.protocol_version,
            observation_generation: presentation.observation_generation,
            presentation,
            live_sessions,
            room_endpoints,
        })
    }

    /// The room endpoints under the name the satellites page uses.
    pub fn satellite_fleet(&self) -> &[SatelliteRow] {
        &self.room_endpoints
    }

    /// The `voice_snapshot` reply that carries this bundle.
    pub fn to_wire_response(&self) -> AdminResponse {
        AdminResponse::VoiceSnapshot {
            presentation: Box::new(self.presentation.clone()),
            live_sessions: self.live_sessions.clone(),
            room_endpoints: self.room_endpoints.clone(),
        }
    }
}

fn validate_live_session_row(row: &LiveSession) -> Result<()> {
    if row.session_id.is_empty()
        || row.session_id.len() > MAX_SESSION_ID_BYTES
        || row.connection_id.is_empty()
        || row.connection_id.len() > MAX_CONNECTION_ID_BYTES
        || row.client.as_deref().is_some_and(|w| !is_word_shape(w))
        || row
            .room
            .as_deref()
            .is_some_and(|r| r.trim().is_empty() || r.chars().count() > MAX_ROOM_CHARS)
    {
        bail!("voice snapshot live_sessions row exceeds bounds");
    }
    Ok(())
}

fn validate_room_endpoint_row(row: &SatelliteRow) -> Result<()> {
    if row.connection_id.is_empty()
        || row.connection_id.len() > MAX_CONNECTION_ID_BYTES
        || row
            .session_id
            .as_deref()
            .is_some_and(|id| id.is_empty() || id.len() > MAX_SESSION_ID_BYTES)
        || row.client.as_deref().is_some_and(|w| !is_word_shape(w))
        || row
            .room
            .as_deref()
            .is_some_and(|r| r.trim().is_empty() || r.chars().count() > MAX_ROOM_CHARS)
    {
        bail!("voice snapshot room_endpoints row exceeds bounds");
    }
    Ok(())
}

/// Checks a whole snapshot: the presentation's own bounds, at most [`MAX_PRESENTATION_CONNECTIONS`] rows in each list,
/// every row's bounds, and that both lists are the ones derived from this presentation.
pub fn validate_voice_snapshot(
    presentation: &AdminPresentationSnapshot,
    live_sessions: &[LiveSession],
    room_endpoints: &[SatelliteRow],
) -> Result<()> {
    validate_presentation_snapshot(presentation)?;
    if live_sessions.len() > MAX_PRESENTATION_CONNECTIONS
        || room_endpoints.len() > MAX_PRESENTATION_CONNECTIONS
    {
        bail!("voice snapshot rows exceed max connections");
    }
    for row in live_sessions {
        validate_live_session_row(row)?;
    }
    for row in room_endpoints {
        validate_room_endpoint_row(row)?;
    }
    let expected_live = project_live_sessions(presentation);
    if live_sessions != expected_live.as_slice() {
        bail!("voice snapshot live_sessions does not match presentation snapshot");
    }
    let expected_fleet = project_satellite_fleet(presentation);
    if room_endpoints != expected_fleet.as_slice() {
        bail!("voice snapshot room_endpoints does not match presentation snapshot");
    }
    Ok(())
}

/// The gateway's side: the reply for a presentation, refused when the presentation is out of bounds.
pub fn build_voice_snapshot_response(
    presentation: AdminPresentationSnapshot,
) -> Result<AdminResponse> {
    validate_presentation_snapshot(&presentation)?;
    Ok(VoiceDecodedBundle::from_presentation(presentation).to_wire_response())
}

/// The bundle in a decoded reply; any other reply is refused by the name of its type.
pub fn decode_admin_voice_snapshot_response(response: AdminResponse) -> Result<VoiceDecodedBundle> {
    match response {
        AdminResponse::VoiceSnapshot {
            presentation,
            live_sessions,
            room_endpoints,
        } => VoiceDecodedBundle::from_parts(*presentation, live_sessions, room_endpoints),
        other => {
            // The type only: the reply itself may hold a household's words.
            let wire = serde_json::to_value(&other).unwrap_or_default();
            let kind = wire.get("type").and_then(Value::as_str);
            bail!(
                "unexpected Admin response for voice snapshot: {}",
                kind.unwrap_or("unnamed")
            )
        }
    }
}

/// The bytes of the `voice_snapshot` reply, checked first.
pub fn encode_admin_voice_snapshot_wire(bundle: &VoiceDecodedBundle) -> Result<Vec<u8>> {
    validate_voice_snapshot(
        &bundle.presentation,
        &bundle.live_sessions,
        &bundle.room_endpoints,
    )?;
    serde_json::to_vec(&bundle.to_wire_response()).context("encode voice_snapshot wire")
}

/// Reads the bytes of a `voice_snapshot` reply: bounded in size, UTF-8, and valid as a whole.
pub fn decode_admin_voice_snapshot_wire(raw: &[u8]) -> Result<VoiceDecodedBundle> {
    if raw.len() as u64 > crate::markers::MAX_ADMIN_RESPONSE_BYTES {
        bail!("voice_snapshot exceeds byte bound");
    }
    let text = std::str::from_utf8(raw).context("voice_snapshot is not valid UTF-8")?;
    let response: AdminResponse =
        serde_json::from_str(text).context("decode voice_snapshot wire")?;
    decode_admin_voice_snapshot_response(response)
}

/// The bytes of a bundle handed on after the read. Refuses what [`decode_voice_decoded_bundle`] would refuse.
pub fn encode_voice_decoded_bundle(bundle: &VoiceDecodedBundle) -> Result<Vec<u8>> {
    if bundle.kind != VOICE_DECODED_KIND {
        bail!("invalid bundle kind: {}", bundle.kind);
    }
    if bundle.protocol_version != ADMIN_PROTOCOL_VERSION {
        bail!(
            "invalid bundle protocol_version: {}",
            bundle.protocol_version
        );
    }
    if bundle.observation_generation != bundle.presentation.observation_generation {
        bail!("bundle observation_generation mismatch");
    }
    validate_voice_snapshot(
        &bundle.presentation,
        &bundle.live_sessions,
        &bundle.room_endpoints,
    )?;
    serde_json::to_vec(bundle).context("encode voice::decoded bundle")
}

/// Reads a bundle back from [`encode_voice_decoded_bundle`]'s bytes, with every check made again.
pub fn decode_voice_decoded_bundle(raw: &[u8]) -> Result<VoiceDecodedBundle> {
    if raw.len() as u64 > crate::markers::MAX_ADMIN_RESPONSE_BYTES {
        bail!("voice::decoded exceeds byte bound");
    }
    let text = std::str::from_utf8(raw).context("voice::decoded is not valid UTF-8")?;
    let bundle: VoiceDecodedBundle =
        serde_json::from_str(text).context("decode voice::decoded bundle")?;
    if bundle.kind != VOICE_DECODED_KIND {
        bail!("unexpected bundle kind: {}", bundle.kind);
    }
    if bundle.protocol_version != ADMIN_PROTOCOL_VERSION {
        bail!(
            "voice::decoded.protocol_version must be {ADMIN_PROTOCOL_VERSION}, got {}",
            bundle.protocol_version
        );
    }
    if bundle.observation_generation.get() == 0
        || bundle.observation_generation != bundle.presentation.observation_generation
    {
        bail!("voice::decoded.observation_generation mismatch");
    }
    validate_voice_snapshot(
        &bundle.presentation,
        &bundle.live_sessions,
        &bundle.room_endpoints,
    )?;
    Ok(bundle)
}

/// Asks the gateway behind the owner socket at `path` for one snapshot.
#[cfg(feature = "client")]
pub async fn request_voice_snapshot(path: &std::path::Path) -> Result<VoiceDecodedBundle> {
    let response = crate::client::request_admin(path, AdminRequest::GetVoiceSnapshot).await?;
    decode_admin_voice_snapshot_response(response)
}

/// One poll: when it ran, the commands it sent and what they answered.
#[derive(Debug, Clone, PartialEq)]
pub struct PollCycleResult {
    pub cycle_ms: u64,
    /// In the order they were sent.
    pub commands: Vec<&'static str>,
    pub commands_issued: usize,
    pub decoded: VoiceDecodedBundle,
}

/// Polls the Voice page's data over `transport`, a function from a command and its request to the reply's bytes.
pub struct VoicePagePoller<F> {
    transport: F,
    /// The gateway has the single `voice_snapshot` reply.
    consolidated: bool,
    /// The satellites page is on screen, so an older gateway is also asked for the room endpoints.
    satellites_open: bool,
    last_ten_second_read_ms: Option<u64>,
    pub total_commands_issued: usize,
}

impl<F> VoicePagePoller<F>
where
    F: FnMut(&'static str, &Value) -> Result<Vec<u8>>,
{
    pub fn new(transport: F, consolidated: bool, satellites_open: bool) -> Self {
        Self {
            transport,
            consolidated,
            satellites_open,
            last_ten_second_read_ms: None,
            total_commands_issued: 0,
        }
    }

    /// Reads once. `now_ms` is any clock that only goes forward; it paces the ten-second reads of an older gateway.
    pub fn poll(&mut self, now_ms: u64) -> Result<PollCycleResult> {
        if self.consolidated {
            let req = serde_json::to_value(AdminRequest::GetVoiceSnapshot)?;
            let raw = (self.transport)(ADMIN_VOICE_SNAPSHOT_COMMAND, &req)?;
            let decoded = decode_admin_voice_snapshot_wire(&raw)?;
            self.total_commands_issued = self.total_commands_issued.saturating_add(1);
            return Ok(PollCycleResult {
                cycle_ms: now_ms,
                commands: vec![ADMIN_VOICE_SNAPSHOT_COMMAND],
                commands_issued: 1,
                decoded,
            });
        }

        let mut commands = vec![LEGACY_VOICE_COMMANDS[0]];
        let pres_req = serde_json::to_value(AdminRequest::GetPresentation)?;
        let pres_raw = (self.transport)(LEGACY_VOICE_COMMANDS[0], &pres_req)?;
        if pres_raw.len() as u64 > crate::markers::MAX_ADMIN_RESPONSE_BYTES {
            anyhow::bail!("legacy presentation response exceeds maximum byte bound");
        }
        let presentation: AdminPresentationSnapshot =
            serde_json::from_slice(&pres_raw).context("decode legacy presentation")?;
        validate_presentation_snapshot(&presentation)?;

        let due_ten_s = self
            .last_ten_second_read_ms
            .is_none_or(|prev| now_ms.saturating_sub(prev) >= TEN_SECONDS_MS);
        let (live_sessions, room_endpoints) = if due_ten_s {
            commands.push(LEGACY_VOICE_COMMANDS[1]);
            let live_raw = (self.transport)(
                LEGACY_VOICE_COMMANDS[1],
                &serde_json::json!({"type": "get_live_sessions"}),
            )?;
            if live_raw.len() as u64 > crate::markers::MAX_ADMIN_RESPONSE_BYTES {
                anyhow::bail!("legacy live_sessions response exceeds maximum byte bound");
            }
            let live: Vec<LiveSession> =
                serde_json::from_slice(&live_raw).context("decode legacy live_sessions")?;
            if live.len() > crate::bounds::caps::presentation::MAX_PRESENTATION_CONNECTIONS {
                anyhow::bail!("legacy live_sessions exceeds maximum connection bound");
            }
            live.iter().try_for_each(validate_live_session_row)?;
            let fleet = if self.satellites_open {
                commands.push(LEGACY_VOICE_COMMANDS[2]);
                let fleet_raw = (self.transport)(
                    LEGACY_VOICE_COMMANDS[2],
                    &serde_json::json!({"type": "get_satellite_fleet"}),
                )?;
                if fleet_raw.len() as u64 > crate::markers::MAX_ADMIN_RESPONSE_BYTES {
                    anyhow::bail!("legacy satellite_fleet response exceeds maximum byte bound");
                }
                let rows = serde_json::from_slice::<Vec<SatelliteRow>>(&fleet_raw)
                    .context("decode legacy satellite_fleet")?;
                if rows.len() > crate::bounds::caps::presentation::MAX_PRESENTATION_CONNECTIONS {
                    anyhow::bail!("legacy satellite_fleet exceeds maximum connection bound");
                }
                rows.iter().try_for_each(validate_room_endpoint_row)?;
                rows
            } else {
                Vec::new()
            };
            self.last_ten_second_read_ms = Some(now_ms);
            (live, fleet)
        } else {
            (
                project_live_sessions(&presentation),
                project_satellite_fleet(&presentation),
            )
        };

        let issued = commands.len();
        self.total_commands_issued = self.total_commands_issued.saturating_add(issued);
        let decoded = VoiceDecodedBundle {
            kind: VOICE_DECODED_KIND.to_string(),
            protocol_version: presentation.protocol_version,
            observation_generation: presentation.observation_generation,
            presentation,
            live_sessions,
            room_endpoints,
        };
        Ok(PollCycleResult {
            cycle_ms: now_ms,
            commands,
            commands_issued: issued,
            decoded,
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;

    fn sample_presentation_wire() -> Value {
        json!({
            "protocol_version": ADMIN_PROTOCOL_VERSION,
            "observation_generation": "7",
            "omitted_connections": "0",
            "sessions": [
                {
                    "interaction_mode": null,
                    "connection_id": "conn-ui-1",
                    "session_id": "sess-ui-1",
                    "observation_generation": "7",
                    "agent_id": null,
                    "persona_id": null,
                    "voice_profile_id": null,
                    "voice_profile_label": null,
                    "voice_source": null,
                    "voice_selection_locked": null,
                    "visual_theme": null,
                    "speech_owner": "none",
                    "phase": "idle",
                    "input_active": null,
                    "output_active": null,
                    "avatar_actions": [],
                    "reduced_motion": null,
                    "listener_state": "unknown",
                    "persistent_error": null,
                    "role": "ui",
                    "kind": "vigil",
                    "text_only": true,
                    "observing": "sess-glyph-1",
                    "client": "vigil",
                    "room": "office",
                    "started_at_ms": 1_000
                },
                {
                    "interaction_mode": null,
                    "connection_id": "conn-glyph-1",
                    "session_id": "sess-glyph-1",
                    "observation_generation": "7",
                    "agent_id": "fox",
                    "persona_id": "default",
                    "voice_profile_id": "vp-1",
                    "voice_profile_label": "Fox",
                    "voice_source": "default",
                    "voice_selection_locked": false,
                    "visual_theme": "glyph",
                    "speech_owner": "gateway",
                    "phase": "listening",
                    "input_active": true,
                    "output_active": false,
                    "avatar_actions": ["blink"],
                    "reduced_motion": false,
                    "listener_state": "ready",
                    "persistent_error": null,
                    "role": "full",
                    "kind": "overlay",
                    "text_only": false,
                    "client": "glyph",
                    "room": "office",
                    "started_at_ms": 2_000
                },
                {
                    "interaction_mode": null,
                    "connection_id": "conn-sat-living",
                    "session_id": "sess-sat-living",
                    "observation_generation": "7",
                    "agent_id": null,
                    "persona_id": null,
                    "voice_profile_id": null,
                    "voice_profile_label": null,
                    "voice_source": null,
                    "voice_selection_locked": null,
                    "visual_theme": null,
                    "speech_owner": "gateway",
                    "phase": "speaking",
                    "input_active": false,
                    "output_active": true,
                    "avatar_actions": [],
                    "reduced_motion": null,
                    "listener_state": "ready",
                    "persistent_error": null,
                    "role": "full",
                    "kind": "satellite",
                    "text_only": false,
                    "client": "future-puck-v2",
                    "room": "living-room",
                    "started_at_ms": 3_000,
                    "satellite_playback": {
                        "acked": 3,
                        "last_audible_ms": 2164,
                        "resumed": 1,
                        "replayed_chunks": 4,
                        "refused": 0,
                        "last_at_ms": 5_000
                    }
                },
                {
                    "interaction_mode": null,
                    "connection_id": "conn-spk-bedroom",
                    "session_id": "sess-spk-bedroom",
                    "observation_generation": "7",
                    "agent_id": null,
                    "persona_id": null,
                    "voice_profile_id": null,
                    "voice_profile_label": null,
                    "voice_source": null,
                    "voice_selection_locked": null,
                    "visual_theme": null,
                    "speech_owner": "gateway",
                    "phase": "idle",
                    "input_active": false,
                    "output_active": false,
                    "avatar_actions": [],
                    "reduced_motion": null,
                    "listener_state": "ready",
                    "persistent_error": null,
                    "role": "speaker",
                    "kind": "overlay",
                    "text_only": false,
                    "client": "convo-gpui",
                    "room": "bedroom",
                    "started_at_ms": 4_000
                },
                {
                    "interaction_mode": null,
                    "connection_id": "conn-sat-disconnected",
                    "session_id": "sess-sat-disconnected",
                    "observation_generation": "7",
                    "agent_id": null,
                    "persona_id": null,
                    "voice_profile_id": null,
                    "voice_profile_label": null,
                    "voice_source": null,
                    "voice_selection_locked": null,
                    "visual_theme": null,
                    "speech_owner": "none",
                    "phase": "disconnected",
                    "input_active": null,
                    "output_active": null,
                    "avatar_actions": [],
                    "reduced_motion": null,
                    "listener_state": "unknown",
                    "persistent_error": null,
                    "role": "full",
                    "kind": "satellite",
                    "text_only": false,
                    "client": "satellite",
                    "room": "attic",
                    "started_at_ms": 500
                }
            ]
        })
    }

    fn sample_presentation() -> AdminPresentationSnapshot {
        serde_json::from_value(sample_presentation_wire()).unwrap()
    }

    #[test]
    fn request_and_voice_decoded_wire_round_trip() {
        let req_wire = serde_json::to_value(AdminRequest::GetVoiceSnapshot).unwrap();
        assert_eq!(req_wire, json!({"type": ADMIN_VOICE_SNAPSHOT_REQUEST_TYPE}));
        assert_eq!(
            serde_json::from_value::<AdminRequest>(req_wire).unwrap(),
            AdminRequest::GetVoiceSnapshot
        );

        let response = build_voice_snapshot_response(sample_presentation()).unwrap();
        crate::bounds::validate_admin_response(&response).unwrap();
        let response_json = serde_json::to_value(&response).unwrap();
        assert_eq!(response_json["type"], ADMIN_VOICE_SNAPSHOT_RESPONSE_TYPE);

        let response_bytes = serde_json::to_vec(&response).unwrap();
        let decoded = decode_admin_voice_snapshot_wire(&response_bytes).unwrap();
        assert_eq!(decoded.kind, VOICE_DECODED_KIND);
        let session_ids: Vec<&str> = decoded
            .live_sessions
            .iter()
            .map(|r| r.session_id.as_str())
            .collect();
        assert_eq!(
            session_ids,
            [
                "sess-glyph-1",
                "sess-sat-living",
                "sess-spk-bedroom",
                "sess-ui-1"
            ]
        );
        let observable: Vec<bool> = decoded.live_sessions.iter().map(|r| r.observable).collect();
        assert_eq!(observable, [true, true, true, false]);
        let rooms: Vec<Option<&str>> = decoded
            .room_endpoints
            .iter()
            .map(|r| r.room.as_deref())
            .collect();
        assert_eq!(rooms, [Some("bedroom"), Some("living-room")]);
        assert_eq!(decoded.satellite_fleet(), decoded.room_endpoints.as_slice());
        assert_eq!(decoded.room_endpoints[1].client.as_deref(), Some("other"));
        let playback = decoded.room_endpoints[1].playback.as_ref().unwrap();
        assert_eq!(
            (
                playback.acked,
                playback.last_audible_ms,
                playback.resumed,
                playback.replayed_chunks,
                playback.refused,
                playback.last_at_ms
            ),
            (3, Some(2164), 1, 4, 0, 5_000)
        );

        let wire_bytes = encode_admin_voice_snapshot_wire(&decoded).unwrap();
        assert_eq!(
            decode_admin_voice_snapshot_wire(&wire_bytes).unwrap(),
            decoded
        );

        let bundle_bytes = encode_voice_decoded_bundle(&decoded).unwrap();
        assert_eq!(decode_voice_decoded_bundle(&bundle_bytes).unwrap(), decoded);
    }

    #[test]
    fn malformed_and_inconsistent_payloads_are_rejected() {
        let base =
            serde_json::to_value(build_voice_snapshot_response(sample_presentation()).unwrap())
                .unwrap();
        type Mutator = (&'static str, fn(&mut Value));
        let mutators: &[Mutator] = &[
            ("missing type", |d| {
                d.as_object_mut().unwrap().remove("type");
            }),
            ("wrong type", |d| {
                d["type"] = json!("presentation");
            }),
            ("missing live_sessions", |d| {
                d.as_object_mut().unwrap().remove("live_sessions");
            }),
            ("missing room_endpoints", |d| {
                d.as_object_mut().unwrap().remove("room_endpoints");
            }),
            ("bad protocol_version", |d| {
                d["presentation"]["protocol_version"] = json!(999);
            }),
            ("zero observation_generation", |d| {
                d["presentation"]["observation_generation"] = json!("0");
            }),
            ("ui text_only projection drift", |d| {
                d["presentation"]["sessions"][0]["text_only"] = json!(false);
            }),
            ("non-ui text_only true", |d| {
                d["presentation"]["sessions"][1]["text_only"] = json!(true);
            }),
            ("bad client word", |d| {
                d["presentation"]["sessions"][1]["client"] = json!("Bad Client!");
            }),
            ("duplicate connection_id", |d| {
                let first = d["presentation"]["sessions"][0].clone();
                d["presentation"]["sessions"]
                    .as_array_mut()
                    .unwrap()
                    .push(first);
            }),
            ("empty live_sessions mismatch", |d| {
                d["live_sessions"] = json!([]);
            }),
            ("empty room_endpoints mismatch", |d| {
                d["room_endpoints"] = json!([]);
            }),
        ];
        for (label, mutate) in mutators {
            let mut mutated = base.clone();
            mutate(&mut mutated);
            let bytes = serde_json::to_vec(&mutated).unwrap();
            assert!(
                decode_admin_voice_snapshot_wire(&bytes).is_err(),
                "expected rejection for {label}"
            );
        }
    }

    #[test]
    fn bounds_limits_are_enforced() {
        let mut too_many = sample_presentation();
        let template = too_many.sessions[1].clone();
        too_many.sessions.clear();
        for idx in 0..=MAX_PRESENTATION_CONNECTIONS {
            let mut row = template.clone();
            row.connection_id = format!("conn-{idx}");
            row.session_id = Some(format!("sess-{idx}"));
            too_many.sessions.push(row);
        }
        assert!(build_voice_snapshot_response(too_many).is_err());

        let mut long_conn = sample_presentation();
        long_conn.sessions[1].connection_id = "c".repeat(MAX_CONNECTION_ID_BYTES + 1);
        assert!(build_voice_snapshot_response(long_conn).is_err());

        let mut long_observing = sample_presentation();
        long_observing.sessions[0].observing = Some("s".repeat(MAX_SESSION_ID_BYTES + 1));
        assert!(build_voice_snapshot_response(long_observing).is_err());

        let mut long_room = sample_presentation();
        long_room.sessions[1].room = Some("r".repeat(MAX_ROOM_CHARS + 1));
        assert!(build_voice_snapshot_response(long_room).is_err());

        let mut blank_room = sample_presentation();
        blank_room.sessions[1].room = Some("   ".to_string());
        assert!(build_voice_snapshot_response(blank_room).is_err());
    }

    #[test]
    fn non_json_and_bad_voice_decoded_bundle_rejected() {
        assert!(decode_admin_voice_snapshot_wire(&[0xff, 0xfe]).is_err());
        assert!(decode_admin_voice_snapshot_wire(b"{not-json").is_err());
        assert!(decode_voice_decoded_bundle(br#"{"kind":"other","protocol_version":6}"#).is_err());
        let mut wrong_gen =
            serde_json::to_value(VoiceDecodedBundle::from_presentation(sample_presentation()))
                .unwrap();
        wrong_gen["observation_generation"] = json!("99");
        assert!(decode_voice_decoded_bundle(&serde_json::to_vec(&wrong_gen).unwrap()).is_err());
        assert_ne!(
            serde_json::from_value::<AdminRequest>(json!({"type": "get_presentation"})).unwrap(),
            AdminRequest::GetVoiceSnapshot
        );
    }

    #[test]
    fn poll_driver_red_to_green_command_count_reduction() {
        let pres = sample_presentation();
        let pres_bytes = serde_json::to_vec(&pres).unwrap();
        let response = build_voice_snapshot_response(pres.clone()).unwrap();
        let bundle_bytes = serde_json::to_vec(&response).unwrap();
        let live_bytes = serde_json::to_vec(&project_live_sessions(&pres)).unwrap();
        let fleet_bytes = serde_json::to_vec(&project_satellite_fleet(&pres)).unwrap();

        let mut calls: Vec<&'static str> = Vec::new();
        let red_cycle = {
            let mut legacy = VoicePagePoller::new(
                |cmd, _| {
                    calls.push(cmd);
                    match cmd {
                        "get_admin_presentation" => Ok(pres_bytes.clone()),
                        "get_admin_live_sessions" => Ok(live_bytes.clone()),
                        "get_admin_satellite_fleet" => Ok(fleet_bytes.clone()),
                        other => bail!("unexpected command: {other}"),
                    }
                },
                false,
                true,
            );
            legacy.poll(0).unwrap()
        };
        assert_eq!(red_cycle.commands_issued, 3);
        assert_eq!(red_cycle.commands, LEGACY_VOICE_COMMANDS);

        calls.clear();
        let (green_t0, green_t10) = {
            let mut consolidated = VoicePagePoller::new(
                |cmd, _| {
                    calls.push(cmd);
                    match cmd {
                        "get_admin_voice_snapshot" => Ok(bundle_bytes.clone()),
                        other => bail!("unexpected command: {other}"),
                    }
                },
                true,
                true,
            );
            let t0 = consolidated.poll(0).unwrap();
            let t10 = consolidated.poll(TEN_SECONDS_MS).unwrap();
            (t0, t10)
        };
        assert_eq!(green_t0.commands_issued, 1);
        assert_eq!(green_t0.commands, vec![ADMIN_VOICE_SNAPSHOT_COMMAND]);
        assert_eq!(green_t10.commands_issued, 1);
        assert_eq!(green_t10.commands, vec![ADMIN_VOICE_SNAPSHOT_COMMAND]);
        assert_eq!(
            calls,
            vec![ADMIN_VOICE_SNAPSHOT_COMMAND, ADMIN_VOICE_SNAPSHOT_COMMAND]
        );
        assert_eq!(green_t0.decoded, red_cycle.decoded);
    }

    /// One poll of the three separate reads, with the row lists given.
    fn legacy_poll(live: &Value, fleet: &Value) -> Result<PollCycleResult> {
        let pres = serde_json::to_vec(&sample_presentation()).unwrap();
        let mut poller = VoicePagePoller::new(
            |cmd, _| {
                Ok(match cmd {
                    "get_admin_presentation" => pres.clone(),
                    "get_admin_live_sessions" => serde_json::to_vec(live).unwrap(),
                    _ => serde_json::to_vec(fleet).unwrap(),
                })
            },
            false,
            true,
        );
        poller.poll(0)
    }

    #[test]
    fn the_separate_reads_hold_their_rows_to_the_same_bounds() {
        let pres = sample_presentation();
        let live = serde_json::to_value(project_live_sessions(&pres)).unwrap();
        let fleet = serde_json::to_value(project_satellite_fleet(&pres)).unwrap();
        legacy_poll(&live, &fleet).expect("ordinary rows pass");
        let long = "s".repeat(MAX_CONNECTION_ID_BYTES + 1);
        for (field, bad) in [
            ("session_id", json!(long)),
            ("connection_id", json!(long)),
            ("client", json!("Bad Client!")),
            ("room", json!("   ")),
        ] {
            let mut rows = live.clone();
            rows[0][field] = bad.clone();
            assert!(legacy_poll(&rows, &fleet).is_err(), "live {field}");
            let mut rows = fleet.clone();
            rows[0][field] = bad;
            assert!(legacy_poll(&live, &rows).is_err(), "fleet {field}");
        }
    }

    #[test]
    fn a_wrong_answer_is_named_by_its_type_and_never_printed() {
        let other = AdminResponse::Error {
            protocol_version: ADMIN_PROTOCOL_VERSION,
            request_id: None,
            code: "busy".into(),
            message: "the household's own words".into(),
        };
        let error = decode_admin_voice_snapshot_response(other)
            .unwrap_err()
            .to_string();
        assert!(!error.contains("household"), "{error}");
        assert!(error.contains("error"), "{error}");
    }

    #[test]
    fn a_bundle_no_reader_accepts_is_not_written() {
        let mut bundle = VoiceDecodedBundle::from_presentation(sample_presentation());
        assert!(encode_voice_decoded_bundle(&bundle).is_ok());
        bundle.observation_generation = 0.into();
        bundle.presentation.observation_generation = 0.into();
        assert!(encode_voice_decoded_bundle(&bundle).is_err());
    }
}
