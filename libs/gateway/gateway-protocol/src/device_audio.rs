//! What a frontend says of the audio device it is on, the body of the `device_audio_report`
//! frame the gateway keys a device profile by. Closed words, an
//! opaque install id and one flag: never a device's label, serial, model string or host name. Every field but the
//! class is optional, and a gateway that never hears the report keeps no profile and behaves as it did before.
//! added the frame itself (`ClientControl::DeviceAudioReport`, wire type `device_audio_report`, behind the
//! hello feature of the same name) and [`AdminDeviceAudio`], what the session's Admin row shows of the profile.
//! The frame is sent after the hello and again when the path or the voice processing changes. The gateway keys a
//! per-device audio profile by the install id and the path, reads each signal feature against that device's own
//! history (a z-score beside the raw feature in `decision_context`; shadow only) and shows the profile on the
//! session's Admin row (`device_audio`: absent before a report since the bind, from a frontend that sends none and
//! from an older gateway). Never answered: a report from a client whose hello did not declare the feature is traced
//! `device_audio_report_ignored` and dropped. Additive within protocol 5, as `media_route_report`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The hello feature word the frame is offered and declared under.
pub const DEVICE_AUDIO_REPORT_FEATURE: &str = "device_audio_report";
/// An install id: 8 to 32 of `a-z 0-9 -`.
const INSTALL_ID_CHARS: std::ops::RangeInclusive<usize> = 8..=32;

/// What kind of machine the microphone and the speaker are on. A newer client's word this reader does not know
/// reads as `other`.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DeviceClass {
    /// A desktop Mac (the Glyph on the gateway host).
    Desktop,
    Laptop,
    Phone,
    /// A room satellite (Voice PE, an ESP32).
    Satellite,
    Puck,
    #[default]
    #[serde(other)]
    Other,
}

impl DeviceClass {
    /// The wire word, as a profile keeps it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Laptop => "laptop",
            Self::Phone => "phone",
            Self::Satellite => "satellite",
            Self::Puck => "puck",
            Self::Other => "other",
        }
    }
}

/// How the device's audio currently leaves and enters it. The echo path differs for each, so a profile is kept
/// per path. A newer word reads as `other`.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DeviceAudioPath {
    /// The device's own microphone and speaker.
    #[default]
    Builtin,
    /// A wired headset or line.
    Wired,
    Bluetooth,
    /// A separate speaker or microphone (USB, a display, AirPlay).
    External,
    #[serde(other)]
    Other,
}

impl DeviceAudioPath {
    /// The wire word, as a profile keeps it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Builtin => "builtin",
            Self::Wired => "wired",
            Self::Bluetooth => "bluetooth",
            Self::External => "external",
            Self::Other => "other",
        }
    }
}

/// A frontend's word on its audio device. Sent after the hello and again whenever the path
/// or the voice processing changes (a headset connects, the phone leaves speaker mode).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct DeviceAudioReport {
    pub class: DeviceClass,
    #[serde(default)]
    pub path: DeviceAudioPath,
    /// Whether the platform's voice processing (echo cancelling, noise suppression, gain control) runs on the
    /// capture before the gateway hears it. Absent = the frontend does not know, which is not "off".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub voice_processing: Option<bool>,
    /// An opaque id this install made up once and keeps (8 to 32 of `a-z 0-9 -`), so the profile outlives the
    /// connection's owner record. Absent = the gateway keys the profile by the owner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub install: Option<String>,
}

impl DeviceAudioReport {
    /// What the gateway keeps of a sent report: the same, with an install id that is not the id's shape dropped.
    pub fn bounded(&self) -> DeviceAudioReport {
        DeviceAudioReport {
            install: self.install.clone().filter(|id| {
                INSTALL_ID_CHARS.contains(&id.len())
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                    && !id.starts_with('-')
            }),
            ..self.clone()
        }
    }
}

/// A session's audio device on its Admin row: what the frontend declared in its last
/// `device_audio_report` and what the gateway's profile of that device and path has learned. Numbers and closed
/// words only: never the install id, a device's label or its key.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDeviceAudio {
    pub class: DeviceClass,
    pub path: DeviceAudioPath,
    /// The frontend's word on the platform's voice processing. Absent = it did not say, which is not "off".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub voice_processing: Option<bool>,
    /// The device's running noise floor, dBFS: the mean over its utterances of the level between the words.
    /// Absent until an utterance closed with room around it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::shortest_f32::option::serialize"
    )]
    #[ts(optional = nullable)]
    pub floor_dbfs: Option<f32>,
    /// The long-term tilt of the room as this microphone hears it, dB per octave over six octave bands.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::shortest_f32::option::serialize"
    )]
    #[ts(optional = nullable)]
    pub tilt_db_oct: Option<f32>,
    /// The echo route's lag, ms, as the echo reference learned it during replies. Absent before a quorum.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::shortest_f32::option::serialize"
    )]
    #[ts(optional = nullable)]
    pub echo_lag_ms: Option<f32>,
    /// Closed utterances behind the profile's feature statistics (the most any one feature has seen).
    #[serde(default)]
    pub utterances: u32,
    /// Whether z-scores are offered yet (the statistics hold enough utterances).
    #[serde(default)]
    pub warm: bool,
    /// When the gateway took the frontend's last report, Unix ms.
    #[ts(type = "number")]
    pub reported_at_ms: u64,
}

/// The row's numbers are finite: the gateway leaves out one that is not, and JSON carries no NaN. The rows that
/// hold this (admin_markers' `LiveSession`) compare whole.
impl Eq for AdminDeviceAudio {}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_report_round_trips_and_only_the_class_is_required() {
        let report = DeviceAudioReport {
            class: DeviceClass::Phone,
            path: DeviceAudioPath::Bluetooth,
            voice_processing: Some(true),
            install: Some("7c1e09ab-5d2f".into()),
        };
        let wire = serde_json::to_value(&report).unwrap();
        assert_eq!(
            wire,
            json!({"class": "phone", "path": "bluetooth", "voice_processing": true,
                "install": "7c1e09ab-5d2f"})
        );
        assert_eq!(
            serde_json::from_value::<DeviceAudioReport>(wire).unwrap(),
            report
        );
        let least: DeviceAudioReport = serde_json::from_value(json!({"class": "puck"})).unwrap();
        assert_eq!(
            least,
            DeviceAudioReport {
                class: DeviceClass::Puck,
                path: DeviceAudioPath::Builtin,
                voice_processing: None,
                install: None,
            }
        );
        assert_eq!(
            serde_json::to_value(&least).unwrap(),
            json!({"class": "puck", "path": "builtin"})
        );
        assert!(serde_json::from_value::<DeviceAudioReport>(json!({"path": "wired"})).is_err());
    }

    #[test]
    fn the_words_are_closed_and_a_newer_one_reads_as_other() {
        for class in [
            DeviceClass::Desktop,
            DeviceClass::Laptop,
            DeviceClass::Phone,
            DeviceClass::Satellite,
            DeviceClass::Puck,
            DeviceClass::Other,
        ] {
            assert_eq!(serde_json::to_value(class).unwrap(), json!(class.as_str()));
        }
        for path in [
            DeviceAudioPath::Builtin,
            DeviceAudioPath::Wired,
            DeviceAudioPath::Bluetooth,
            DeviceAudioPath::External,
            DeviceAudioPath::Other,
        ] {
            assert_eq!(serde_json::to_value(path).unwrap(), json!(path.as_str()));
        }
        let newer: DeviceAudioReport =
            serde_json::from_value(json!({"class": "glasses", "path": "uwb"})).unwrap();
        assert_eq!(newer.class, DeviceClass::Other);
        assert_eq!(newer.path, DeviceAudioPath::Other);
    }

    #[test]
    fn an_install_id_that_is_not_an_id_is_dropped_and_the_rest_is_kept() {
        let with = |install: &str| DeviceAudioReport {
            class: DeviceClass::Laptop,
            install: Some(install.into()),
            ..Default::default()
        };
        for good in ["7c1e09ab", "7c1e09ab-5d2f-4b1a-9e77-0a1b2c3d"] {
            assert_eq!(with(good).bounded().install.as_deref(), Some(good));
        }
        for bad in [
            "short",
            "-7c1e09ab",
            "Has-Upper-Case",
            "a.host.name.example",
            "with space 123",
            "../../etc/passwd",
            "7c1e09ab-5d2f-4b1a-9e77-0a1b2c3d4",
        ] {
            let kept = with(bad).bounded();
            assert_eq!(kept.install, None, "{bad:?}");
            assert_eq!(kept.class, DeviceClass::Laptop);
        }
    }

    /// The frame is the report's own fields beside the type word, and only the class is required.
    #[test]
    fn the_device_audio_report_frame_round_trips_and_refuses_one_without_a_class() {
        use crate::ClientControl;
        let frame = ClientControl::DeviceAudioReport(DeviceAudioReport {
            class: DeviceClass::Phone,
            path: DeviceAudioPath::Bluetooth,
            voice_processing: Some(true),
            install: Some("7c1e09ab-5d2f".into()),
        });
        let wire = serde_json::to_value(&frame).unwrap();
        assert_eq!(
            wire,
            json!({"type": "device_audio_report", "class": "phone", "path": "bluetooth",
                "voice_processing": true, "install": "7c1e09ab-5d2f"})
        );
        assert_eq!(
            serde_json::from_value::<ClientControl>(wire).unwrap(),
            frame
        );
        let least: ClientControl =
            serde_json::from_value(json!({"type": "device_audio_report", "class": "glasses"}))
                .unwrap();
        assert_eq!(
            least,
            ClientControl::DeviceAudioReport(DeviceAudioReport {
                class: DeviceClass::Other,
                ..Default::default()
            })
        );
        for partial in [
            json!({"type": "device_audio_report"}),
            json!({"type": "device_audio_report", "path": "wired"}),
            json!({"type": "device_audio_report", "class": "phone", "voice_processing": "yes"}),
        ] {
            assert!(serde_json::from_value::<ClientControl>(partial).is_err());
        }
    }

    /// The frame is an additive control behind the feature of its own name.
    #[test]
    fn the_frame_is_offered_under_its_own_feature() {
        assert!(crate::offered::OFFERED_CONTROLS
            .contains(&(DEVICE_AUDIO_REPORT_FEATURE, DEVICE_AUDIO_REPORT_FEATURE)));
    }

    /// The Admin row's device part leaves out what it does not know, and an older gateway's row has none.
    #[test]
    fn the_admin_rows_device_part_leaves_out_what_is_not_known() {
        let cold = AdminDeviceAudio {
            class: DeviceClass::Laptop,
            path: DeviceAudioPath::Builtin,
            voice_processing: None,
            floor_dbfs: None,
            tilt_db_oct: None,
            echo_lag_ms: None,
            utterances: 0,
            warm: false,
            reported_at_ms: 1_795_000_000_000,
        };
        assert_eq!(
            serde_json::to_value(&cold).unwrap(),
            json!({"class": "laptop", "path": "builtin", "utterances": 0, "warm": false,
                "reported_at_ms": 1_795_000_000_000_u64})
        );
        let learned: AdminDeviceAudio = serde_json::from_value(json!({
            "class": "desktop", "path": "external", "voice_processing": false, "floor_dbfs": -61.5,
            "tilt_db_oct": -4.25, "echo_lag_ms": 137.0, "utterances": 212, "warm": true,
            "reported_at_ms": 1_795_000_000_000_u64,
        }))
        .unwrap();
        assert_eq!(learned.echo_lag_ms, Some(137.0));
        assert_eq!(learned.voice_processing, Some(false));
        assert_eq!(learned, learned.clone());
    }
}
