use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    AdminCaptureLast, AdminDeviceAudio, AdminLinkHealth, AdminMediaRoute, AdminObserveRefusals,
    AdminPresentationPhase, AdminPresentationSnapshot, AdminSatellitePlayback, AdminScreenContext,
    AdminSessionModel, AdminSidecarHealth, ClientReach, FrontendKind, FrontendRole,
};

pub const ADMIN_VOICE_SNAPSHOT_COMMAND: &str = "get_admin_voice_snapshot";
pub const ADMIN_VOICE_SNAPSHOT_REQUEST_TYPE: &str = "get_voice_snapshot";
pub const ADMIN_VOICE_SNAPSHOT_RESPONSE_TYPE: &str = "voice_snapshot";
pub const VOICE_DECODED_KIND: &str = "voice::decoded";
pub const LEGACY_VOICE_COMMANDS: [&str; 3] = [
    "get_admin_presentation",
    "get_admin_live_sessions",
    "get_admin_satellite_fleet",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminVoiceLiveSession {
    pub session_id: String,
    pub connection_id: String,
    pub role: Option<FrontendRole>,
    pub kind: Option<FrontendKind>,
    pub text_only: bool,
    pub observing: Option<String>,
    pub phase: AdminPresentationPhase,
    pub observable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub client: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub room: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable, type = "number")]
    pub started_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub observe_refusals: Option<AdminObserveRefusals>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub sidecar: Option<AdminSidecarHealth>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub media_routes: Option<Vec<AdminMediaRoute>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub device_audio: Option<AdminDeviceAudio>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub screen_context: Option<AdminScreenContext>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub capture: Option<AdminCaptureLast>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub link: Option<AdminLinkHealth>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub model: Option<AdminSessionModel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub reach: Option<ClientReach>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminVoiceRoomEndpoint {
    pub connection_id: String,
    pub session_id: Option<String>,
    pub client: Option<String>,
    pub room: Option<String>,
    pub role: Option<FrontendRole>,
    pub phase: AdminPresentationPhase,
    #[ts(type = "number | null")]
    pub started_at_ms: Option<u64>,
    pub playback: Option<AdminSatellitePlayback>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminVoiceSnapshot {
    pub presentation: AdminPresentationSnapshot,
    pub live_sessions: Vec<AdminVoiceLiveSession>,
    pub room_endpoints: Vec<AdminVoiceRoomEndpoint>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{AdminRequest, AdminResponse, ADMIN_PROTOCOL_VERSION};

    #[test]
    fn get_voice_snapshot_request_round_trips() {
        let wire = serde_json::to_value(AdminRequest::GetVoiceSnapshot).unwrap();
        assert_eq!(wire, json!({"type": ADMIN_VOICE_SNAPSHOT_REQUEST_TYPE}));
        let back: AdminRequest = serde_json::from_value(wire).unwrap();
        assert_eq!(back, AdminRequest::GetVoiceSnapshot);
    }

    #[test]
    fn voice_snapshot_response_round_trips_and_handles_unknown_phase() {
        let raw = json!({
            "type": ADMIN_VOICE_SNAPSHOT_RESPONSE_TYPE,
            "presentation": {
                "protocol_version": ADMIN_PROTOCOL_VERSION,
                "observation_generation": "7",
                "omitted_connections": "0",
                "sessions": [{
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
                    "phase": "future_phase",
                    "input_active": false,
                    "output_active": true,
                    "avatar_actions": [],
                    "reduced_motion": null,
                    "listener_state": "ready",
                    "persistent_error": null,
                    "role": "full",
                    "kind": "satellite",
                    "text_only": false,
                    "client": "satellite",
                    "room": "living-room",
                    "started_at_ms": 3000,
                    "satellite_playback": {
                        "acked": 3,
                        "last_audible_ms": 2164,
                        "resumed": 1,
                        "replayed_chunks": 4,
                        "refused": 0,
                        "last_at_ms": 5000
                    }
                }]
            },
            "live_sessions": [{
                "session_id": "sess-sat-living",
                "connection_id": "conn-sat-living",
                "role": "full",
                "kind": "satellite",
                "text_only": false,
                "observing": null,
                "phase": "future_phase",
                "observable": true,
                "client": "satellite",
                "room": "living-room",
                "started_at_ms": 3000
            }],
            "room_endpoints": [{
                "connection_id": "conn-sat-living",
                "session_id": "sess-sat-living",
                "client": "satellite",
                "room": "living-room",
                "role": "full",
                "phase": "future_phase",
                "started_at_ms": 3000,
                "playback": {
                    "acked": 3,
                    "last_audible_ms": 2164,
                    "resumed": 1,
                    "replayed_chunks": 4,
                    "refused": 0,
                    "last_at_ms": 5000
                }
            }]
        });
        let decoded: AdminResponse = serde_json::from_value(raw).unwrap();
        let AdminResponse::VoiceSnapshot {
            presentation,
            live_sessions,
            room_endpoints,
        } = &decoded
        else {
            panic!("expected VoiceSnapshot");
        };
        assert_eq!(presentation.protocol_version, ADMIN_PROTOCOL_VERSION);
        assert_eq!(
            presentation.sessions[0].phase,
            AdminPresentationPhase::Unknown
        );
        assert_eq!(live_sessions[0].phase, AdminPresentationPhase::Unknown);
        assert_eq!(room_endpoints[0].phase, AdminPresentationPhase::Unknown);
        let wire = serde_json::to_value(&decoded).unwrap();
        assert_eq!(wire["type"], ADMIN_VOICE_SNAPSHOT_RESPONSE_TYPE);
        let back: AdminResponse = serde_json::from_value(wire).unwrap();
        assert_eq!(back, decoded);
    }

    #[test]
    fn voice_snapshot_missing_required_fields_rejected() {
        for missing in ["presentation", "live_sessions", "room_endpoints"] {
            let mut obj = json!({
                "type": ADMIN_VOICE_SNAPSHOT_RESPONSE_TYPE,
                "presentation": {
                    "protocol_version": ADMIN_PROTOCOL_VERSION,
                    "observation_generation": "1",
                    "omitted_connections": "0",
                    "sessions": []
                },
                "live_sessions": [],
                "room_endpoints": []
            });
            obj.as_object_mut().unwrap().remove(missing);
            assert!(
                serde_json::from_value::<AdminResponse>(obj).is_err(),
                "{missing}"
            );
        }
    }
}
