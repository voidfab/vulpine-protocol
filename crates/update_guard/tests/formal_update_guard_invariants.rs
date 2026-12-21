use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

use update_guard::mac::team_from_codesign;
use update_guard::{
    check_bundle, check_offer, compare_versions, parse_expires, single_app, verify_update,
    version_parts, BundleFacts, Decision, Gate, Offer, Refusal, Running, Status, Tools,
    MAX_FEED_LIFETIME_S, MAX_UPDATE_BYTES,
};

struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn range(&mut self, bound: usize) -> usize {
        (self.next_u64() as usize) % bound
    }
}

const VALID_DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const BASE_NOW: u64 = 1_793_923_200; // 2026-11-06T00:00:00Z
const TEAM_A: &str = "AAAAAAAAAA";

fn valid_offer() -> Offer {
    Offer {
        version: "2.0.1".into(),
        short_version: "2.0.1".into(),
        url: "https://releases.invalid/app.dmg".into(),
        length: 1024,
        sha256: Some(VALID_DIGEST.into()),
        expires: Some("2026-11-20T00:00:00Z".into()),
    }
}

fn valid_running() -> Running {
    Running {
        version: "2.0.0".into(),
        short_version: "2.0.0".into(),
        team_id: Some(TEAM_A.into()),
    }
}

fn gen_version(rng: &mut SplitMix64) -> String {
    let parts = 1 + rng.range(5);
    (0..parts)
        .map(|_| match rng.range(8) {
            0 => "0".to_string(),
            1 => u64::MAX.to_string(),
            _ => (rng.next_u64() % 10_000).to_string(),
        })
        .collect::<Vec<_>>()
        .join(".")
}

fn format_utc(year: u32, month: u32, day: u32, h: u32, m: u32, s: u32) -> String {
    format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}Z")
}

#[test]
fn formal_version_total_preorder_and_malformed_refusal() {
    let mut rng = SplitMix64::new(0x5550_4431_0001);
    for _ in 0..512 {
        let a = gen_version(&mut rng);
        let b = gen_version(&mut rng);
        let c = gen_version(&mut rng);
        assert_eq!(compare_versions(&a, &a), Ok(Ordering::Equal));
        let ab = compare_versions(&a, &b).unwrap();
        let ba = compare_versions(&b, &a).unwrap();
        assert_eq!(ab, ba.reverse());
        let bc = compare_versions(&b, &c).unwrap();
        let ac = compare_versions(&a, &c).unwrap();
        if ab == Ordering::Less && bc != Ordering::Greater {
            assert_eq!(ac, Ordering::Less);
        }
        if ab == Ordering::Greater && bc != Ordering::Less {
            assert_eq!(ac, Ordering::Greater);
        }
        assert_eq!(
            compare_versions(&a, &format!("{a}.0.0")),
            Ok(Ordering::Equal)
        );
        assert!(version_parts(&a).is_ok());
    }
    let bad_versions = [
        "",
        ".1",
        "1.",
        "1..2",
        "v1.2.3",
        "1.2.3-rc1",
        "1.2.3+build",
        "+1.2",
        "-1.2",
        " 1.2",
        "1.2 ",
        "18446744073709551616",
        "99999999999999999999999",
        "1.2\0",
        "1.\u{0661}",
    ];
    for bad in bad_versions {
        assert!(
            matches!(version_parts(bad), Err(Refusal::BadVersion(_))),
            "{bad:?}"
        );
        assert!(matches!(
            compare_versions(bad, "1.0"),
            Err(Refusal::BadVersion(_))
        ));
        assert!(matches!(
            compare_versions("1.0", bad),
            Err(Refusal::BadVersion(_))
        ));
    }
}

#[test]
fn formal_parse_expires_calendar_validity_and_monotonicity() {
    let mut rng = SplitMix64::new(0x5550_4431_0002);
    let mut prev = 0u64;
    for year in 1970u32..2035 {
        let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
        let feb29 = format_utc(year, 2, 29, 12, 0, 0);
        if leap {
            assert!(parse_expires(&feb29).is_ok(), "{feb29}");
        } else {
            assert!(
                matches!(parse_expires(&feb29), Err(Refusal::FeedBadExpiry(_))),
                "non-leap accepted: {feb29}"
            );
        }
        for bad_date in [
            format_utc(year, 2, 30, 0, 0, 0),
            format_utc(year, 2, 31, 0, 0, 0),
            format_utc(year, 4, 31, 0, 0, 0),
            format_utc(year, 6, 31, 0, 0, 0),
            format_utc(year, 9, 31, 0, 0, 0),
            format_utc(year, 11, 31, 0, 0, 0),
            format_utc(year, 0, 10, 0, 0, 0),
            format_utc(year, 13, 1, 0, 0, 0),
            format_utc(year, 1, 0, 0, 0, 0),
            format_utc(year, 1, 32, 0, 0, 0),
            format_utc(year, 1, 1, 24, 0, 0),
            format_utc(year, 1, 1, 0, 60, 0),
            format_utc(year, 1, 1, 0, 0, 60),
        ] {
            assert!(
                matches!(parse_expires(&bad_date), Err(Refusal::FeedBadExpiry(_))),
                "invalid date accepted: {bad_date}"
            );
        }
        let jan1 = parse_expires(&format_utc(year, 1, 1, 0, 0, 0)).unwrap();
        assert!(year == 1970 || jan1 > prev);
        prev = jan1;
    }
    for _ in 0..512 {
        let y1 = 1970 + rng.range(130) as u32;
        let m1 = 1 + rng.range(12) as u32;
        let d1 = 1 + rng.range(28) as u32;
        let t1 = parse_expires(&format_utc(y1, m1, d1, 0, 0, 0)).unwrap();
        let t2 = parse_expires(&format_utc(y1, m1, d1, 23, 59, 59)).unwrap();
        assert_eq!(t2 - t1, 86_399);
    }
    assert!(matches!(
        parse_expires("1969-12-31T23:59:59Z"),
        Err(Refusal::FeedBadExpiry(_))
    ));
}

#[test]
fn formal_check_offer_url_ssrf_expiry_digest_and_bounds() {
    let mut rng = SplitMix64::new(0x5550_4431_0003);
    let running = valid_running();

    let evil_urls = [
        "",
        "https://",
        "https:///app.dmg",
        "https://user@releases.invalid/app.dmg",
        "https://releases.invalid\\@evil.invalid/app.dmg",
        "https://releases.invalid/app.dmg\r\n--output",
        "https://releases.invalid/app dmg",
        "http://releases.invalid/app.dmg",
        "http://127.0.0.1:80@evil.invalid/app.dmg",
        "http://127.0.0.1:@evil.invalid/app.dmg",
        "http://[::1]:80@evil.invalid/app.dmg",
        "http://127.0.0.1:/app.dmg",
        "http://127.0.0.1:notaport/app.dmg",
        "http://127.0.0.1:65536/app.dmg",
        "http://127.0.0.1:+80/app.dmg",
        "http://[::1]:99999/app.dmg",
        "http://127.0.0.1:8080/a\nb",
        "file:///etc/passwd",
        "ftp://releases.invalid/app.dmg",
    ];
    for url in evil_urls {
        let mut o = valid_offer();
        o.url = url.into();
        assert!(
            matches!(
                check_offer(&o, &running, BASE_NOW, true),
                Err(Refusal::InsecureUrl(_))
            ),
            "accepted insecure url with loopback=true: {url:?}"
        );
        assert!(
            matches!(
                check_offer(&o, &running, BASE_NOW, false),
                Err(Refusal::InsecureUrl(_))
            ),
            "accepted insecure url with loopback=false: {url:?}"
        );
    }

    for _ in 0..512 {
        let port = 1 + rng.range(65535);
        let mut o = valid_offer();
        o.url = if rng.range(2) == 0 {
            format!("http://127.0.0.1:{port}/pkg.dmg")
        } else {
            format!("http://[::1]:{port}/pkg.dmg")
        };
        assert!(matches!(
            check_offer(&o, &running, BASE_NOW, false),
            Err(Refusal::InsecureUrl(_))
        ));
        assert_eq!(check_offer(&o, &running, BASE_NOW, true), Ok(()));

        let mut o_size = valid_offer();
        let len = if rng.range(2) == 0 {
            0
        } else {
            MAX_UPDATE_BYTES + 1 + (rng.next_u64() % 1_000_000)
        };
        o_size.length = len;
        assert!(matches!(
            check_offer(&o_size, &running, BASE_NOW, false),
            Err(Refusal::TooLarge { .. })
        ));

        let mut o_ver = valid_offer();
        let run_v = gen_version(&mut rng);
        let off_v = gen_version(&mut rng);
        let mut r = running.clone();
        r.version = run_v.clone();
        o_ver.version = off_v.clone();
        let cmp = compare_versions(&off_v, &run_v).unwrap();
        let res = check_offer(&o_ver, &r, BASE_NOW, false);
        if cmp == Ordering::Greater {
            assert_eq!(res, Ok(()));
        } else {
            assert!(matches!(res, Err(Refusal::NotNewer { .. })));
        }
    }

    let at = parse_expires("2026-11-20T00:00:00Z").unwrap();
    assert!(matches!(
        check_offer(&valid_offer(), &running, at, false),
        Err(Refusal::FeedExpired { .. })
    ));
    assert_eq!(check_offer(&valid_offer(), &running, at - 1, false), Ok(()));
    assert_eq!(
        check_offer(&valid_offer(), &running, at - MAX_FEED_LIFETIME_S, false),
        Ok(())
    );
    assert!(matches!(
        check_offer(
            &valid_offer(),
            &running,
            at - MAX_FEED_LIFETIME_S - 1,
            false
        ),
        Err(Refusal::FeedExpiryTooFar { .. })
    ));
}

#[test]
fn formal_check_bundle_and_team_from_codesign_invariants() {
    let mut rng = SplitMix64::new(0x5550_4431_0004);
    for _ in 0..512 {
        let mut o = valid_offer();
        let mut r = valid_running();
        let base = 1 + (rng.next_u64() % 500);
        r.version = format!("{base}.0");
        o.version = format!("{}.0", base + 1);
        o.short_version = format!("1.{base}");
        let mut b = BundleFacts {
            version: o.version.clone(),
            short_version: o.short_version.clone(),
            codesign: Ok(()),
            team_id: Some(TEAM_A.into()),
        };
        assert_eq!(check_bundle(&b, &o, &r), Ok(()));

        match rng.range(6) {
            0 => {
                b.version = format!("{base}.0");
                assert!(matches!(
                    check_bundle(&b, &o, &r),
                    Err(Refusal::Rollback { .. })
                ));
            }
            1 => {
                b.version = format!("{}.1", base + 1);
                assert!(matches!(
                    check_bundle(&b, &o, &r),
                    Err(Refusal::VersionMismatch {
                        field: "CFBundleVersion",
                        ..
                    })
                ));
            }
            2 => {
                b.short_version.push('x');
                assert!(matches!(
                    check_bundle(&b, &o, &r),
                    Err(Refusal::VersionMismatch {
                        field: "CFBundleShortVersionString",
                        ..
                    })
                ));
            }
            3 => {
                b.codesign = Err("tampered".into());
                assert!(matches!(
                    check_bundle(&b, &o, &r),
                    Err(Refusal::CodesignFailed(_))
                ));
            }
            4 => {
                b.team_id = Some("BBBBBBBBBB".into());
                assert!(matches!(
                    check_bundle(&b, &o, &r),
                    Err(Refusal::TeamIdMismatch { .. })
                ));
            }
            _ => {
                b.team_id = if rng.range(2) == 0 {
                    None
                } else {
                    Some(String::new())
                };
                assert!(matches!(
                    check_bundle(&b, &o, &r),
                    Err(Refusal::NoTeamId { which: "update" })
                ));
            }
        }
    }

    assert_eq!(
        team_from_codesign("TeamIdentifier=ABCDE12345\n"),
        Some("ABCDE12345".into())
    );
    assert_eq!(team_from_codesign("TeamIdentifier=not set\n"), None);
    assert_eq!(
        team_from_codesign("TeamIdentifier=SPOOF11111\nTeamIdentifier=ABCDE12345\n"),
        None,
        "duplicate TeamIdentifier lines must fail closed"
    );
}

struct MockTools {
    payload: Vec<u8>,
    plant_symlink: bool,
    digest: String,
    unmounted: AtomicUsize,
    bundle_versions: (String, String),
    team: Option<String>,
    codesign_ok: bool,
    extra_app: bool,
}

impl Tools for MockTools {
    fn download(&self, _url: &str, dest: &Path, _max_bytes: u64) -> Result<(), String> {
        if self.plant_symlink {
            let target = dest.with_file_name("real-target.dmg");
            fs::write(&target, &self.payload).map_err(|e| e.to_string())?;
            symlink(&target, dest).map_err(|e| e.to_string())?;
            return Ok(());
        }
        fs::write(dest, &self.payload).map_err(|e| e.to_string())
    }
    fn sha256(&self, _path: &Path) -> Result<String, String> {
        Ok(self.digest.clone())
    }
    fn mount(&self, _image: &Path, mountpoint: &Path) -> Result<(), String> {
        fs::create_dir_all(mountpoint.join("App.app")).map_err(|e| e.to_string())?;
        if self.extra_app {
            fs::create_dir_all(mountpoint.join("Second.app")).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    fn unmount(&self, _mountpoint: &Path) {
        self.unmounted.fetch_add(1, AtomicOrdering::SeqCst);
    }
    fn versions(&self, _app: &Path) -> Result<(String, String), String> {
        Ok(self.bundle_versions.clone())
    }
    fn codesign_verify(&self, _app: &Path) -> Result<(), String> {
        if self.codesign_ok {
            Ok(())
        } else {
            Err("invalid sig".into())
        }
    }
    fn team_id(&self, _app: &Path) -> Option<String> {
        self.team.clone()
    }
}

#[test]
fn formal_gate_key_isolation_and_verify_update_symlink_unmount() {
    let mut rng = SplitMix64::new(0x5550_4431_0005);
    let mut seen: HashMap<String, (String, String, u64, String)> = HashMap::new();
    for _ in 0..256 {
        let mut o = valid_offer();
        o.version = gen_version(&mut rng);
        o.short_version = format!("{}|{}", rng.range(10), rng.range(10));
        o.length = 1 + (rng.next_u64() % 100_000);
        let key = o.key();
        let sig = (
            o.version.clone(),
            o.short_version.clone(),
            o.length,
            o.sha256.clone().unwrap(),
        );
        if let Some(prev) = seen.insert(key, sig.clone()) {
            assert_eq!(prev, sig, "distinct offers collided on Gate key");
        }
    }

    let gate = Gate::default();
    let mut o1 = valid_offer();
    o1.sha256 = Some(VALID_DIGEST.to_ascii_uppercase());
    let o2 = valid_offer();
    assert_eq!(o1.key(), o2.key(), "hex case should normalize");
    assert_eq!(
        gate.decide(&o1, &valid_running(), BASE_NOW, false),
        Decision::Check { start: true }
    );
    gate.finish(&o1, Ok(()));
    assert_eq!(gate.status(&o2), Some(Status::Passed));
    assert_eq!(
        gate.decide(&o2, &valid_running(), BASE_NOW, false),
        Decision::Proceed
    );
    let mut o3 = valid_offer();
    o3.length += 1;
    assert_eq!(
        gate.decide(&o3, &valid_running(), BASE_NOW, false),
        Decision::Check { start: true },
        "different length must not reuse passed verdict"
    );

    let root = std::env::temp_dir().join(format!("ug-formal-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);

    let sym_tools = MockTools {
        payload: vec![7u8; 1024],
        plant_symlink: true,
        digest: VALID_DIGEST.into(),
        unmounted: AtomicUsize::new(0),
        bundle_versions: ("2.0.1".into(), "2.0.1".into()),
        team: Some(TEAM_A.into()),
        codesign_ok: true,
        extra_app: false,
    };
    let work_sym = root.join("sym");
    assert!(matches!(
        verify_update(
            &valid_offer(),
            &valid_running(),
            BASE_NOW,
            false,
            &sym_tools,
            &work_sym
        ),
        Err(Refusal::Download(_))
    ));
    assert_eq!(sym_tools.unmounted.load(AtomicOrdering::SeqCst), 0);

    let two_app_tools = MockTools {
        payload: vec![7u8; 1024],
        plant_symlink: false,
        digest: VALID_DIGEST.into(),
        unmounted: AtomicUsize::new(0),
        bundle_versions: ("2.0.1".into(), "2.0.1".into()),
        team: Some(TEAM_A.into()),
        codesign_ok: true,
        extra_app: true,
    };
    let work_two = root.join("two");
    assert!(matches!(
        verify_update(
            &valid_offer(),
            &valid_running(),
            BASE_NOW,
            false,
            &two_app_tools,
            &work_two
        ),
        Err(Refusal::NoApp(_))
    ));
    assert_eq!(
        two_app_tools.unmounted.load(AtomicOrdering::SeqCst),
        1,
        "mounted image must always unmount on failure"
    );

    let mnt_sym = root.join("mnt-sym");
    fs::create_dir_all(&mnt_sym).unwrap();
    let real_app = root.join("outside.app");
    fs::create_dir_all(&real_app).unwrap();
    symlink(&real_app, mnt_sym.join("Fake.app")).unwrap();
    assert!(matches!(single_app(&mnt_sym), Err(Refusal::NoApp(_))));

    // Loopback port 0 and non-ASCII URLs must fail closed.
    for bad_url in [
        "http://127.0.0.1:0/app.dmg",
        "http://[::1]:0/app.dmg",
        "https://releases.invalid/app-\u{00e9}.dmg",
    ] {
        let mut o = valid_offer();
        o.url = bad_url.into();
        assert!(
            matches!(
                check_offer(&o, &valid_running(), BASE_NOW, true),
                Err(Refusal::InsecureUrl(_))
            ),
            "must refuse {bad_url:?}"
        );
    }

    // Symlinked workdir and pre-existing symlink at update.dmg must fail closed.
    let real_work = root.join("real-work");
    fs::create_dir_all(&real_work).unwrap();
    let work_link = root.join("work-link");
    symlink(&real_work, &work_link).unwrap();
    let clean_tools = MockTools {
        payload: vec![7u8; 1024],
        plant_symlink: false,
        digest: VALID_DIGEST.into(),
        unmounted: AtomicUsize::new(0),
        bundle_versions: ("2.0.1".into(), "2.0.1".into()),
        team: Some(TEAM_A.into()),
        codesign_ok: true,
        extra_app: false,
    };
    assert!(matches!(
        verify_update(
            &valid_offer(),
            &valid_running(),
            BASE_NOW,
            false,
            &clean_tools,
            &work_link
        ),
        Err(Refusal::Download(_))
    ));
    let work_pre_sym = root.join("work-pre-sym");
    fs::create_dir_all(&work_pre_sym).unwrap();
    symlink(root.join("outside-dmg"), work_pre_sym.join("update.dmg")).unwrap();
    assert!(matches!(
        verify_update(
            &valid_offer(),
            &valid_running(),
            BASE_NOW,
            false,
            &clean_tools,
            &work_pre_sym
        ),
        Err(Refusal::Download(_))
    ));
    let _ = fs::remove_dir_all(&root);
}
