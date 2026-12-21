use serde::{Deserialize, Serialize};
use ts_rs::TS;

fn default_speech_codecs() -> Vec<String> {
    vec!["pcm16".to_string()]
}

fn default_speech_sample_rate() -> u32 {
    16_000
}

fn default_requested_turn_authority() -> String {
    "gateway".to_string()
}

fn default_speech_healthy() -> bool {
    true
}

/// Client-owned STT/TTS capability offer sent in `FrontendCapabilities` at `hello`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct SpeechCapabilityOffer {
    pub client_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub stt_engine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub tts_engine: Option<String>,
    #[serde(default = "default_speech_codecs")]
    pub codecs: Vec<String>,
    #[serde(default = "default_speech_sample_rate")]
    pub sample_rate: u32,
    #[serde(default)]
    pub sample_rates: Vec<u32>,
    #[serde(default = "default_requested_turn_authority")]
    pub requested_turn_authority: String,
    #[serde(default = "default_speech_healthy")]
    pub healthy: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub battery_pct: Option<f64>,
    #[serde(default)]
    pub thermal_throttled: bool,
}

impl SpeechCapabilityOffer {
    pub fn new(client_kind: impl Into<String>) -> Self {
        Self {
            client_kind: client_kind.into(),
            stt_engine: None,
            tts_engine: None,
            codecs: default_speech_codecs(),
            sample_rate: default_speech_sample_rate(),
            sample_rates: Vec::new(),
            requested_turn_authority: default_requested_turn_authority(),
            healthy: default_speech_healthy(),
            battery_pct: None,
            thermal_throttled: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{ClientControl, FrontendCapabilities};
    use serde_json::json;

    #[test]
    fn old_hello_without_speech_offer_decodes_and_omits_field() {
        let raw = json!({
            "type": "hello",
            "client": "classic-glyph",
            "owner": {"mode": "fresh"},
            "capabilities": {
                "protocol_version": 5,
                "audio": null,
                "tools": [],
                "avatar_actions": []
            }
        });
        let ClientControl::Hello { capabilities, .. } = serde_json::from_value(raw).unwrap() else {
            panic!("expected hello");
        };
        assert_eq!(capabilities.speech_offer, None);
        let serialized = serde_json::to_value(&capabilities).unwrap();
        assert!(serialized.get("speech_offer").is_none(), "{serialized}");
    }

    #[test]
    fn speech_offer_and_client_stt_round_trip() {
        let caps: FrontendCapabilities = serde_json::from_value(json!({
            "protocol_version": 5,
            "audio": null,
            "tools": [],
            "avatar_actions": [],
            "speech_offer": {
                "client_kind": "desktop",
                "stt_engine": "whisper-tiny",
                "tts_engine": "kokoro-edge"
            }
        }))
        .unwrap();
        let offer = caps.speech_offer.expect("offer present");
        assert_eq!(offer.client_kind, "desktop");
        assert_eq!(offer.stt_engine.as_deref(), Some("whisper-tiny"));
        assert_eq!(offer.tts_engine.as_deref(), Some("kokoro-edge"));
        assert_eq!(offer.requested_turn_authority, "gateway");
        assert!(offer.healthy);

        let stt = ClientControl::ClientStt {
            is_final: true,
            text: "check status".into(),
            confidence: Some(0.92),
            cohort_id: Some(7),
        };
        let wire = serde_json::to_value(&stt).unwrap();
        assert_eq!(wire["type"], "client_stt");
        assert_eq!(serde_json::from_value::<ClientControl>(wire).unwrap(), stt);
    }
}
