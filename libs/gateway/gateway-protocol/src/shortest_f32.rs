use serde::Serializer;

pub(crate) fn serialize<S: Serializer>(value: &f32, serializer: S) -> Result<S::Ok, S::Error> {
    if value.is_finite() {
        if let Ok(short) = value.to_string().parse::<f64>() {
            return serializer.serialize_f64(short);
        }
    }
    serializer.serialize_f32(*value)
}

pub(crate) mod option {
    use serde::Serializer;

    pub(crate) fn serialize<S: Serializer>(
        value: &Option<f32>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(v) => super::serialize(v, serializer),
            None => serializer.serialize_none(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        AdminNoiseFloor, AdminResponse, AdminSoundScore, AdminTurnOutcome, AdminWakeScoreBin,
    };

    #[test]
    fn admin_f32_fields_serialize_shortest_round_trip() {
        let score = AdminSoundScore {
            class: "dog-bark".into(),
            score: 0.61,
            sustained_s: None,
        };
        let score_val = serde_json::to_value(&score).unwrap();
        assert_eq!(
            serde_json::to_string(&score_val).unwrap(),
            r#"{"class":"dog-bark","score":0.61}"#
        );
        assert_eq!(
            serde_json::from_value::<AdminSoundScore>(score_val).unwrap(),
            score
        );

        let floor = AdminNoiseFloor {
            floor_dbfs: -58.5,
            snr_db: Some(21.4),
            window_s: 30.0,
        };
        let floor_val = serde_json::to_value(floor).unwrap();
        assert_eq!(
            serde_json::to_string(&floor_val).unwrap(),
            r#"{"floor_dbfs":-58.5,"snr_db":21.4,"window_s":30.0}"#
        );
        assert_eq!(
            serde_json::from_value::<AdminNoiseFloor>(floor_val).unwrap(),
            floor
        );

        let bin = AdminWakeScoreBin {
            lo: 0.8,
            hi: 0.81,
            real: 1,
            false_wakes: 0,
            unlabeled: 0,
        };
        let bin_val = serde_json::to_value(&bin).unwrap();
        assert_eq!(
            serde_json::to_string(&bin_val).unwrap(),
            r#"{"false_wakes":0,"hi":0.81,"lo":0.8,"real":1,"unlabeled":0}"#
        );

        let turn: AdminTurnOutcome = serde_json::from_value(serde_json::json!({
            "key": "1:r",
            "settled_at_ms": "1",
            "settled": "committed",
            "outcome": "none",
            "is_command": 0.94,
            "complete": 0.12,
            "acted": true
        }))
        .unwrap();
        let turn_str = serde_json::to_string(&serde_json::to_value(&turn).unwrap()).unwrap();
        assert!(turn_str.contains(r#""is_command":0.94"#), "{turn_str}");
        assert!(turn_str.contains(r#""complete":0.12"#), "{turn_str}");

        let recal = AdminResponse::MicRecalibration {
            outcome: "applied".into(),
            reason: None,
            before_db: Some(-12.3),
            after_db: Some(-6.1),
            speech_peak_db: Some(-3.2),
        };
        let recal_str = serde_json::to_string(&serde_json::to_value(&recal).unwrap()).unwrap();
        assert!(recal_str.contains(r#""before_db":-12.3"#), "{recal_str}");
        assert!(recal_str.contains(r#""after_db":-6.1"#), "{recal_str}");
        assert!(
            recal_str.contains(r#""speech_peak_db":-3.2"#),
            "{recal_str}"
        );
    }
}
