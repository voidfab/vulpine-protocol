use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use update_guard::{single_app, Decision, Gate, Offer, Running};

fn fresh_dir(tag: &str) -> std::path::PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("fv113-upd-{tag}-{}-{nonce}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn fv113_gate_cache_key_binds_offer_url() {
    let gate = Gate::default();
    let running = Running {
        version: "99".into(),
        short_version: "0.9.9".into(),
        team_id: Some("TEAMID1234".into()),
    };
    let offer_a = Offer {
        version: "100".into(),
        short_version: "1.0.0".into(),
        url: "https://good.example/a.dmg".into(),
        length: 1024,
        sha256: Some("a".repeat(64)),
        expires: Some("2023-11-20T00:00:00Z".into()),
    };
    let mut offer_b = offer_a.clone();
    offer_b.url = "https://other.example/b.dmg".into();

    assert_ne!(offer_a.key(), offer_b.key());
    assert_eq!(
        gate.decide(&offer_a, &running, 1_700_000_000, false),
        Decision::Check { start: true }
    );
    gate.finish(&offer_a, Ok(()));
    assert_eq!(
        gate.decide(&offer_a, &running, 1_700_000_000, false),
        Decision::Proceed
    );
    assert_eq!(
        gate.decide(&offer_b, &running, 1_700_000_000, false),
        Decision::Check { start: true }
    );
}

#[test]
fn fv113_single_app_treats_app_extension_case_insensitively() {
    let dir = fresh_dir("apps");
    fs::create_dir_all(dir.join("Good.app")).unwrap();
    fs::create_dir_all(dir.join("Extra.APP")).unwrap();
    assert!(single_app(&dir).is_err());
    let _ = fs::remove_dir_all(&dir);
}
