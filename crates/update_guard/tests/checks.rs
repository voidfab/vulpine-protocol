//! The policy without the system tools: each refusal from the feed and from the bundle, and the gate's memory.

use update_guard::{
    check_bundle, check_offer, compare_versions, parse_expires, BundleFacts, Decision, Gate, Offer,
    Refusal, Running, Status, MAX_FEED_LIFETIME_S,
};

const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
/// 2026-11-06T00:00:00Z.
const NOW: u64 = 1_793_923_200;
const TEAM: &str = "AAAAAAAAAA";

fn offer() -> Offer {
    Offer {
        version: "3".into(),
        short_version: "0.3.0".into(),
        url: "https://releases.invalid/vulpine/Vulpine_0.3.0.dmg".into(),
        length: 4096,
        sha256: Some(DIGEST.into()),
        expires: Some("2026-11-20T00:00:00Z".into()),
    }
}

fn running() -> Running {
    Running {
        version: "2".into(),
        short_version: "0.2.0".into(),
        team_id: Some(TEAM.into()),
    }
}

fn bundle(version: &str, short: &str, team: Option<&str>) -> BundleFacts {
    BundleFacts {
        version: version.into(),
        short_version: short.into(),
        codesign: Ok(()),
        team_id: team.map(str::to_string),
    }
}

#[test]
fn the_expiry_parses_only_the_one_spelling() {
    assert_eq!(parse_expires("2026-11-06T00:00:00Z"), Ok(NOW));
    assert_eq!(parse_expires("1970-01-01T00:00:00Z"), Ok(0));
    for bad in [
        "2026-11-06",
        "2026-11-06T00:00:00+00:00",
        "2026-13-01T00:00:00Z",
        "2026-11-06T24:00:00Z",
        "x",
    ] {
        assert!(
            matches!(parse_expires(bad), Err(Refusal::FeedBadExpiry(_))),
            "{bad}"
        );
    }
}

#[test]
fn versions_compare_as_dotted_numbers_and_anything_else_is_refused() {
    use std::cmp::Ordering::*;
    assert_eq!(compare_versions("1.10", "1.9"), Ok(Greater));
    assert_eq!(compare_versions("1.2", "1.2.0"), Ok(Equal));
    assert_eq!(compare_versions("2", "10"), Ok(Less));
    assert!(matches!(
        compare_versions("1.2b", "1"),
        Err(Refusal::BadVersion(_))
    ));
    assert!(matches!(
        compare_versions("", "1"),
        Err(Refusal::BadVersion(_))
    ));
}

#[test]
fn a_good_n_plus_one_passes_the_feed_and_the_bundle() {
    assert_eq!(check_offer(&offer(), &running(), NOW, false), Ok(()));
    assert_eq!(
        check_bundle(&bundle("3", "0.3.0", Some(TEAM)), &offer(), &running()),
        Ok(())
    );
}

#[test]
fn an_expired_feed_is_refused() {
    let mut stale = offer();
    stale.expires = Some("2026-11-05T23:59:59Z".into());
    assert_eq!(
        check_offer(&stale, &running(), NOW, false),
        Err(Refusal::FeedExpired {
            expires: "2026-11-05T23:59:59Z".into()
        })
    );
    stale.expires = None;
    assert_eq!(
        check_offer(&stale, &running(), NOW, false),
        Err(Refusal::FeedUnstamped)
    );
    stale.expires = Some("2027-06-01T00:00:00Z".into());
    assert!(matches!(
        check_offer(&stale, &running(), NOW, false),
        Err(Refusal::FeedExpiryTooFar { .. })
    ));
    // The release's 14-day stamp (DEFAULT_DAYS) is accepted.
    let mut fortnight = offer();
    fortnight.expires = Some("2026-11-20T00:00:00Z".into());
    assert_eq!(check_offer(&fortnight, &running(), NOW, false), Ok(()));
    assert_eq!(MAX_FEED_LIFETIME_S, 31 * 86_400, "feed_expiry.py MAX_DAYS");
}

#[test]
fn a_rollback_is_refused_from_the_feed_and_from_the_bundle() {
    // The feed offers an older build: never newer than the running one.
    let mut older = offer();
    older.version = "1".into();
    assert_eq!(
        check_offer(&older, &running(), NOW, false),
        Err(Refusal::NotNewer {
            offered: "1".into(),
            running: "2".into()
        })
    );
    // The feed says build 3 but the image holds an older validly signed build 1.
    assert_eq!(
        check_bundle(&bundle("1", "0.1.0", Some(TEAM)), &offer(), &running()),
        Err(Refusal::Rollback {
            bundle: "1".into(),
            running: "2".into()
        })
    );
}

#[test]
fn a_version_mismatch_is_refused() {
    assert_eq!(
        check_bundle(&bundle("3", "0.3.1", Some(TEAM)), &offer(), &running()),
        Err(Refusal::VersionMismatch {
            field: "CFBundleShortVersionString",
            bundle: "0.3.1".into(),
            appcast: "0.3.0".into()
        })
    );
    assert_eq!(
        check_bundle(&bundle("4", "0.3.0", Some(TEAM)), &offer(), &running()),
        Err(Refusal::VersionMismatch {
            field: "CFBundleVersion",
            bundle: "4".into(),
            appcast: "3".into()
        })
    );
}

#[test]
fn a_wrong_or_missing_team_id_is_refused() {
    assert_eq!(
        check_bundle(
            &bundle("3", "0.3.0", Some("BBBBBBBBBB")),
            &offer(),
            &running()
        ),
        Err(Refusal::TeamIdMismatch {
            update: "BBBBBBBBBB".into(),
            running: TEAM.into()
        })
    );
    assert_eq!(
        check_bundle(&bundle("3", "0.3.0", None), &offer(), &running()),
        Err(Refusal::NoTeamId { which: "update" })
    );
    let mut adhoc = running();
    adhoc.team_id = None;
    assert_eq!(
        check_bundle(&bundle("3", "0.3.0", None), &offer(), &adhoc),
        Err(Refusal::NoTeamId { which: "running" }),
        "two missing Team IDs are not a match"
    );
}

#[test]
fn codesign_failure_digest_size_and_transport_are_refused() {
    let mut broken = bundle("3", "0.3.0", Some(TEAM));
    broken.codesign = Err("a sealed resource is missing or invalid".into());
    assert!(matches!(
        check_bundle(&broken, &offer(), &running()),
        Err(Refusal::CodesignFailed(_))
    ));
    let mut plain = offer();
    plain.url = "http://releases.invalid/a.dmg".into();
    assert!(matches!(
        check_offer(&plain, &running(), NOW, true),
        Err(Refusal::InsecureUrl(_))
    ));
    plain.url = "http://127.0.0.1:8000/a.dmg".into();
    assert!(matches!(
        check_offer(&plain, &running(), NOW, false),
        Err(Refusal::InsecureUrl(_))
    ));
    assert_eq!(check_offer(&plain, &running(), NOW, true), Ok(()));
    let mut undigested = offer();
    undigested.sha256 = Some("abc".into());
    assert_eq!(
        check_offer(&undigested, &running(), NOW, false),
        Err(Refusal::NoDigest)
    );
    let mut huge = offer();
    huge.length = u64::MAX;
    assert!(matches!(
        check_offer(&huge, &running(), NOW, false),
        Err(Refusal::TooLarge { .. })
    ));
}

#[test]
fn every_refusal_has_a_distinct_kind_and_words() {
    let all = [
        Refusal::FeedUnstamped,
        Refusal::FeedBadExpiry("x".into()),
        Refusal::FeedExpired {
            expires: "e".into(),
        },
        Refusal::FeedExpiryTooFar {
            expires: "e".into(),
        },
        Refusal::NoDigest,
        Refusal::BadVersion("v".into()),
        Refusal::NotNewer {
            offered: "1".into(),
            running: "2".into(),
        },
        Refusal::TooLarge { length: 1, max: 0 },
        Refusal::InsecureUrl("u".into()),
        Refusal::Download("d".into()),
        Refusal::SizeMismatch {
            expected: 1,
            got: 2,
        },
        Refusal::DigestMismatch,
        Refusal::Mount("m".into()),
        Refusal::NoApp("n".into()),
        Refusal::Rollback {
            bundle: "1".into(),
            running: "2".into(),
        },
        Refusal::VersionMismatch {
            field: "f",
            bundle: "b".into(),
            appcast: "a".into(),
        },
        Refusal::CodesignFailed("c".into()),
        Refusal::NoTeamId { which: "update" },
        Refusal::TeamIdMismatch {
            update: "u".into(),
            running: "r".into(),
        },
    ];
    let kinds: std::collections::BTreeSet<_> = all.iter().map(Refusal::kind).collect();
    assert_eq!(kinds.len(), all.len());
    assert!(all.iter().all(|r| !r.words().is_empty()));
}

#[test]
fn the_gate_checks_each_offer_once_and_remembers_the_answer() {
    let gate = Gate::default();
    let good = offer();
    assert_eq!(
        gate.decide(&good, &running(), NOW, false),
        Decision::Check { start: true }
    );
    assert_eq!(
        gate.decide(&good, &running(), NOW, false),
        Decision::Check { start: false }
    );
    gate.finish(&good, Ok(()));
    assert_eq!(gate.status(&good), Some(Status::Passed));
    assert_eq!(
        gate.decide(&good, &running(), NOW, false),
        Decision::Proceed
    );
    // A passed offer is still refused once its feed expires.
    assert!(matches!(
        gate.decide(&good, &running(), NOW + 30 * 86_400, false),
        Decision::Refuse(Refusal::FeedExpired { .. })
    ));
    let mut other = offer();
    other.sha256 = Some(DIGEST.replace('0', "f"));
    assert_eq!(
        gate.decide(&other, &running(), NOW, false),
        Decision::Check { start: true }
    );
    gate.finish(&other, Err(Refusal::DigestMismatch));
    assert_eq!(
        gate.decide(&other, &running(), NOW, false),
        Decision::Refuse(Refusal::DigestMismatch)
    );
}
