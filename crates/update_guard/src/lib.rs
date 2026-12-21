//! Fail-closed checks around a Sparkle 2 update.
//!
//! Sparkle 2 stays the engine: it fetches the feed, refuses a feed whose EdDSA signature does not verify
//! (`SURequireSignedFeed`), verifies the DMG's EdDSA signature and installs. This crate is the policy an app runs from
//! its `SPUUpdaterDelegate` before Sparkle is allowed to go on (`updater:shouldProceedWithUpdate:updateCheck:error:`,
//! the one hook that can refuse an update before it is offered, downloaded or installed). It is gpui-updater's five
//! ordered checks, mapped onto what a signed Sparkle feed already carries:
//!
//! 1. the feed is fresh: the item carries `vulpine:expires`, inside the EdDSA-signed feed, no later than
//!    [`MAX_FEED_LIFETIME_S`] ahead and not past (a frozen or replayed old feed is refused; the release re-signs the
//!    feed weekly);
//! 2. the offer is newer than the running app (`sparkle:version` against `CFBundleVersion`) and bounded in size;
//! 3. the download's size and SHA-256 equal the feed's `length` and `vulpine:sha256` (both signed);
//! 4. the bundle inside the DMG carries the appcast's `CFBundleVersion` and `CFBundleShortVersionString` and is newer
//!    than the running app (an older validly signed build served under a new item is a rollback);
//! 5. the bundle passes `codesign --verify --deep --strict` and its Team ID equals the running app's (both present).
//!
//! Every answer that is not a clean pass refuses with a typed [`Refusal`]; a missing fact is a refusal, never a pass.
//! [`Gate`] remembers per offer whether its download is being checked, passed or was refused, so the app checks each
//! offer once, off the main thread, and lets Sparkle proceed only with an offer that passed.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub mod mac;

/// The longest a signed feed may claim to stay fresh (seconds): a feed stamped further ahead is refused, so a leaked
/// old feed cannot be replayed for months. The release stamps 14 days and re-signs weekly.
pub const MAX_FEED_LIFETIME_S: u64 = 31 * 24 * 3600;
/// The largest update this guard downloads (bytes).
pub const MAX_UPDATE_BYTES: u64 = 1024 * 1024 * 1024;
/// Maximum top-level entries inspected inside a mounted disk image.
const MAX_MOUNT_ENTRIES: usize = 1_024;
/// The appcast item's custom elements (namespace `urn:vulpine:update`, prefix `vulpine`).
pub const EXPIRES_KEY: &str = "vulpine:expires";
pub const SHA256_KEY: &str = "vulpine:sha256";

/// What the signed appcast offers (one Sparkle item).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// `sparkle:version`: the bundle's CFBundleVersion.
    pub version: String,
    /// `sparkle:shortVersionString`: the bundle's CFBundleShortVersionString.
    pub short_version: String,
    /// The enclosure URL.
    pub url: String,
    /// The enclosure `length`.
    pub length: u64,
    /// `vulpine:sha256`, lowercase hex.
    pub sha256: Option<String>,
    /// `vulpine:expires`, `YYYY-MM-DDTHH:MM:SSZ`.
    pub expires: Option<String>,
}

impl Offer {
    /// The key [`Gate`] remembers an offer by.
    pub fn key(&self) -> String {
        let digest = self
            .sha256
            .as_deref()
            .map(|d| d.trim().to_ascii_lowercase())
            .filter(|d| !d.is_empty())
            .unwrap_or_else(|| "-".to_string());
        format!(
            "{}:{}|{}:{}|{}:{}|{}|{}",
            self.version.len(),
            self.version,
            self.short_version.len(),
            self.short_version,
            self.url.len(),
            self.url,
            self.length,
            digest
        )
    }
}

/// The running app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Running {
    /// CFBundleVersion.
    pub version: String,
    /// CFBundleShortVersionString.
    pub short_version: String,
    /// The running bundle's Team ID (`codesign -dv`'s TeamIdentifier); None when ad-hoc or unsigned.
    pub team_id: Option<String>,
}

/// Why an update was refused. [`Refusal::kind`] is the stable tag a UI or a record carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    FeedUnstamped,
    FeedBadExpiry(String),
    FeedExpired {
        expires: String,
    },
    FeedExpiryTooFar {
        expires: String,
    },
    NoDigest,
    BadVersion(String),
    NotNewer {
        offered: String,
        running: String,
    },
    TooLarge {
        length: u64,
        max: u64,
    },
    InsecureUrl(String),
    Download(String),
    SizeMismatch {
        expected: u64,
        got: u64,
    },
    DigestMismatch,
    Mount(String),
    NoApp(String),
    Rollback {
        bundle: String,
        running: String,
    },
    VersionMismatch {
        field: &'static str,
        bundle: String,
        appcast: String,
    },
    CodesignFailed(String),
    NoTeamId {
        which: &'static str,
    },
    TeamIdMismatch {
        update: String,
        running: String,
    },
}

impl Refusal {
    /// The stable tag (snake case) for records and UIs.
    pub fn kind(&self) -> &'static str {
        match self {
            Refusal::FeedUnstamped => "feed_unstamped",
            Refusal::FeedBadExpiry(_) => "feed_bad_expiry",
            Refusal::FeedExpired { .. } => "feed_expired",
            Refusal::FeedExpiryTooFar { .. } => "feed_expiry_too_far",
            Refusal::NoDigest => "no_digest",
            Refusal::BadVersion(_) => "bad_version",
            Refusal::NotNewer { .. } => "not_newer",
            Refusal::TooLarge { .. } => "too_large",
            Refusal::InsecureUrl(_) => "insecure_url",
            Refusal::Download(_) => "download_failed",
            Refusal::SizeMismatch { .. } => "size_mismatch",
            Refusal::DigestMismatch => "digest_mismatch",
            Refusal::Mount(_) => "mount_failed",
            Refusal::NoApp(_) => "no_app",
            Refusal::Rollback { .. } => "rollback",
            Refusal::VersionMismatch { .. } => "version_mismatch",
            Refusal::CodesignFailed(_) => "codesign_failed",
            Refusal::NoTeamId { .. } => "no_team_id",
            Refusal::TeamIdMismatch { .. } => "team_id_mismatch",
        }
    }

    /// One plain sentence for the operator.
    pub fn words(&self) -> String {
        match self {
            Refusal::FeedUnstamped => "the update feed carries no signed expiry (vulpine:expires)".into(),
            Refusal::FeedBadExpiry(text) => format!("the update feed's expiry {text:?} is not YYYY-MM-DDTHH:MM:SSZ"),
            Refusal::FeedExpired { expires } => {
                format!("the update feed expired at {expires}: a stale or replayed feed")
            }
            Refusal::FeedExpiryTooFar { expires } => format!(
                "the update feed claims to stay fresh until {expires}, more than {} days ahead",
                MAX_FEED_LIFETIME_S / 86_400
            ),
            Refusal::NoDigest => "the update carries no signed SHA-256 (vulpine:sha256)".into(),
            Refusal::BadVersion(text) => format!("the version {text:?} is not dotted numbers"),
            Refusal::NotNewer { offered, running } => {
                format!("the offered build {offered} is not newer than the running build {running}")
            }
            Refusal::TooLarge { length, max } => format!("the update is {length} bytes, over the {max} byte bound"),
            Refusal::InsecureUrl(url) => format!("the update is not served over https ({url})"),
            Refusal::Download(why) => format!("the update did not download: {why}"),
            Refusal::SizeMismatch { expected, got } => {
                format!("the download is {got} bytes; the signed feed says {expected}")
            }
            Refusal::DigestMismatch => "the download's SHA-256 is not the signed feed's".into(),
            Refusal::Mount(why) => format!("the update's disk image did not mount: {why}"),
            Refusal::NoApp(why) => format!("the update's disk image holds no single app: {why}"),
            Refusal::Rollback { bundle, running } => format!(
                "the update's app is build {bundle}, not newer than the running build {running}: a rollback"
            ),
            Refusal::VersionMismatch { field, bundle, appcast } => {
                format!("the update's app says {field} {bundle}; the signed feed says {appcast}")
            }
            Refusal::CodesignFailed(why) => format!("the update's app fails codesign --verify --deep --strict: {why}"),
            Refusal::NoTeamId { which } => format!("the {which} app has no Team ID"),
            Refusal::TeamIdMismatch { update, running } => {
                format!("the update is signed by Team {update}; this app by Team {running}")
            }
        }
    }
}

/// Dotted numeric version parts (`1.10.2` -> [1, 10, 2]); anything else is refused.
pub fn version_parts(text: &str) -> Result<Vec<u64>, Refusal> {
    let bad = || Refusal::BadVersion(text.to_string());
    if text.is_empty() {
        return Err(bad());
    }
    text.split('.')
        .map(|part| {
            if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                return Err(bad());
            }
            part.parse::<u64>().map_err(|_| bad())
        })
        .collect()
}

/// Compare two dotted numeric versions, missing parts reading as 0 (`1.2` == `1.2.0`).
pub fn compare_versions(a: &str, b: &str) -> Result<Ordering, Refusal> {
    let (a, b) = (version_parts(a)?, version_parts(b)?);
    let len = a.len().max(b.len());
    for i in 0..len {
        let order = a
            .get(i)
            .copied()
            .unwrap_or(0)
            .cmp(&b.get(i).copied().unwrap_or(0));
        if order != Ordering::Equal {
            return Ok(order);
        }
    }
    Ok(Ordering::Equal)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    // Howard Hinnant's days_from_civil (public domain): days since 1970-01-01.
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// `YYYY-MM-DDTHH:MM:SSZ` as Unix seconds (the only spelling the release writes).
pub fn parse_expires(text: &str) -> Result<u64, Refusal> {
    let bad = || Refusal::FeedBadExpiry(text.to_string());
    let b = text.as_bytes();
    if b.len() != 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'Z'
    {
        return Err(bad());
    }
    let num = |range: std::ops::Range<usize>| -> Result<i64, Refusal> {
        let part = &text[range];
        if !part.bytes().all(|c| c.is_ascii_digit()) {
            return Err(bad());
        }
        part.parse::<i64>().map_err(|_| bad())
    };
    let (year, month, day) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hour, minute, second) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&month)
        || !(1..=days_in_month(year, month)).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return Err(bad());
    }
    let secs = days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second;
    u64::try_from(secs).map_err(|_| bad())
}

fn is_allowed_url(url: &str, allow_loopback_http: bool) -> bool {
    if !url.is_ascii() || url.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return false;
    }
    if let Some(rest) = url.strip_prefix("https://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        return !authority.is_empty() && !authority.contains(['\\', '@']);
    }
    if allow_loopback_http {
        if let Some(rest) = url
            .strip_prefix("http://127.0.0.1:")
            .or_else(|| url.strip_prefix("http://[::1]:"))
        {
            let port = rest.split(['/', '?', '#']).next().unwrap_or("");
            return !port.is_empty()
                && port.bytes().all(|b| b.is_ascii_digit())
                && port.parse::<u16>().ok().is_some_and(|p| p > 0);
        }
    }
    false
}

fn ct_eq_ascii_ignore_case(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x.to_ascii_lowercase() ^ y.to_ascii_lowercase();
    }
    diff == 0
}

fn ensure_private_dir(dir: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(dir) {
        Ok(meta) if meta.file_type().is_dir() => Ok(()),
        Ok(_) => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{} is not a real directory", dir.display()),
        )),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let mut builder = fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            builder.mode(0o700);
            builder.create(dir)
        }
        Err(err) => Err(err),
    }
}

/// Checks 1 and 2, from the signed feed alone (no download): fresh, stamped, newer, bounded, https.
pub fn check_offer(
    offer: &Offer,
    running: &Running,
    now_unix: u64,
    allow_loopback_http: bool,
) -> Result<(), Refusal> {
    let expires = offer
        .expires
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .ok_or(Refusal::FeedUnstamped)?;
    let at = parse_expires(expires)?;
    if now_unix >= at {
        return Err(Refusal::FeedExpired {
            expires: expires.to_string(),
        });
    }
    if at - now_unix > MAX_FEED_LIFETIME_S {
        return Err(Refusal::FeedExpiryTooFar {
            expires: expires.to_string(),
        });
    }
    let digest = offer.sha256.as_deref().map(str::trim).unwrap_or("");
    if digest.len() != 64 || !digest.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(Refusal::NoDigest);
    }
    if compare_versions(&offer.version, &running.version)? != Ordering::Greater {
        return Err(Refusal::NotNewer {
            offered: offer.version.clone(),
            running: running.version.clone(),
        });
    }
    if offer.length == 0 || offer.length > MAX_UPDATE_BYTES {
        return Err(Refusal::TooLarge {
            length: offer.length,
            max: MAX_UPDATE_BYTES,
        });
    }
    if !is_allowed_url(&offer.url, allow_loopback_http) {
        return Err(Refusal::InsecureUrl(offer.url.clone()));
    }
    Ok(())
}

/// What the bundle inside the downloaded image says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleFacts {
    pub version: String,
    pub short_version: String,
    /// `codesign --verify --deep --strict`: Ok, or the tool's complaint.
    pub codesign: Result<(), String>,
    pub team_id: Option<String>,
}

/// Checks 4 and 5, on the bundle: newer than the running app, the appcast's versions, codesign, the same Team ID.
pub fn check_bundle(bundle: &BundleFacts, offer: &Offer, running: &Running) -> Result<(), Refusal> {
    if compare_versions(&bundle.version, &running.version)? != Ordering::Greater {
        return Err(Refusal::Rollback {
            bundle: bundle.version.clone(),
            running: running.version.clone(),
        });
    }
    if bundle.version != offer.version {
        return Err(Refusal::VersionMismatch {
            field: "CFBundleVersion",
            bundle: bundle.version.clone(),
            appcast: offer.version.clone(),
        });
    }
    if bundle.short_version != offer.short_version {
        return Err(Refusal::VersionMismatch {
            field: "CFBundleShortVersionString",
            bundle: bundle.short_version.clone(),
            appcast: offer.short_version.clone(),
        });
    }
    bundle.codesign.clone().map_err(Refusal::CodesignFailed)?;
    let running_team = running
        .team_id
        .as_deref()
        .filter(|t| !t.is_empty())
        .ok_or(Refusal::NoTeamId { which: "running" })?;
    let update_team = bundle
        .team_id
        .as_deref()
        .filter(|t| !t.is_empty())
        .ok_or(Refusal::NoTeamId { which: "update" })?;
    if update_team != running_team {
        return Err(Refusal::TeamIdMismatch {
            update: update_team.to_string(),
            running: running_team.to_string(),
        });
    }
    Ok(())
}

/// The system tools the download half uses; [`mac::MacTools`] is the real one, tests wrap it.
pub trait Tools {
    fn download(&self, url: &str, dest: &Path, max_bytes: u64) -> Result<(), String>;
    fn sha256(&self, path: &Path) -> Result<String, String>;
    fn mount(&self, image: &Path, mountpoint: &Path) -> Result<(), String>;
    fn unmount(&self, mountpoint: &Path);
    /// (CFBundleShortVersionString, CFBundleVersion).
    fn versions(&self, app: &Path) -> Result<(String, String), String>;
    fn codesign_verify(&self, app: &Path) -> Result<(), String>;
    fn team_id(&self, app: &Path) -> Option<String>;
}

/// The one `.app` at the top of a mounted image (a symlink such as `Applications` is skipped).
pub fn single_app(mountpoint: &Path) -> Result<PathBuf, Refusal> {
    let entries = fs::read_dir(mountpoint).map_err(|e| Refusal::NoApp(e.to_string()))?;
    let mut apps = Vec::new();
    for (seen, entry) in entries.enumerate() {
        if seen >= MAX_MOUNT_ENTRIES {
            return Err(Refusal::NoApp(format!(
                "image has more than {MAX_MOUNT_ENTRIES} top-level entries"
            )));
        }
        let entry = entry.map_err(|e| Refusal::NoApp(e.to_string()))?;
        let path = entry.path();
        let real_dir = fs::symlink_metadata(&path)
            .map(|m| m.file_type().is_dir())
            .unwrap_or(false);
        if real_dir
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
        {
            apps.push(path);
        }
    }
    apps.sort();
    match apps.len() {
        1 => Ok(apps.remove(0)),
        n => Err(Refusal::NoApp(format!("{n} apps at the top of the image"))),
    }
}

/// All five checks: the offer, then (in `workdir`, which the caller owns and removes) the download, its size and
/// digest, the mounted bundle's versions, codesign and Team ID. The image is always detached.
pub fn verify_update(
    offer: &Offer,
    running: &Running,
    now_unix: u64,
    allow_loopback_http: bool,
    tools: &dyn Tools,
    workdir: &Path,
) -> Result<(), Refusal> {
    check_offer(offer, running, now_unix, allow_loopback_http)?;
    // The running app's Team ID is checked before anything is downloaded: a build without one never updates.
    if running.team_id.as_deref().is_none_or(str::is_empty) {
        return Err(Refusal::NoTeamId { which: "running" });
    }
    ensure_private_dir(workdir).map_err(|e| Refusal::Download(format!("work folder: {e}")))?;
    let image = workdir.join("update.dmg");
    if fs::symlink_metadata(&image).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(Refusal::Download(
            "download destination is a symlink".into(),
        ));
    }
    tools
        .download(&offer.url, &image, offer.length)
        .map_err(Refusal::Download)?;
    let meta = fs::symlink_metadata(&image).map_err(|e| Refusal::Download(e.to_string()))?;
    if !meta.file_type().is_file() {
        return Err(Refusal::Download(
            "downloaded image is not a regular file".into(),
        ));
    }
    let got = meta.len();
    if got != offer.length {
        return Err(Refusal::SizeMismatch {
            expected: offer.length,
            got,
        });
    }
    let digest = tools.sha256(&image).map_err(Refusal::Download)?;
    let expected = offer.sha256.as_deref().unwrap_or("").trim();
    if !ct_eq_ascii_ignore_case(digest.as_bytes(), expected.as_bytes()) {
        return Err(Refusal::DigestMismatch);
    }
    let mountpoint = workdir.join("mnt");
    ensure_private_dir(&mountpoint).map_err(|e| Refusal::Mount(e.to_string()))?;
    tools.mount(&image, &mountpoint).map_err(Refusal::Mount)?;
    let judged = (|| {
        let app = single_app(&mountpoint)?;
        let (short_version, version) = tools.versions(&app).map_err(Refusal::NoApp)?;
        let facts = BundleFacts {
            version,
            short_version,
            codesign: tools.codesign_verify(&app),
            team_id: tools.team_id(&app),
        };
        check_bundle(&facts, offer, running)
    })();
    tools.unmount(&mountpoint);
    judged
}

/// Where one offer stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Checking,
    Passed,
    Refused(Refusal),
}

/// What the delegate answers Sparkle for an offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// The offer passed every check: let Sparkle proceed.
    Proceed,
    /// The offer is refused (now, from the feed, or earlier, from its download).
    Refuse(Refusal),
    /// The download is not checked yet: start the check (`start` true the first time) and hold Sparkle back.
    Check { start: bool },
}

/// Per-offer memory: each offer's download is checked once, off the main thread.
#[derive(Debug, Default)]
pub struct Gate {
    offers: Mutex<HashMap<String, Status>>,
}

impl Gate {
    /// Sparkle asks whether to proceed with `offer`: the feed checks run every time (a feed can expire between
    /// asks); a passed download proceeds, a refused one stays refused, an unchecked one starts its check.
    pub fn decide(
        &self,
        offer: &Offer,
        running: &Running,
        now_unix: u64,
        allow_loopback_http: bool,
    ) -> Decision {
        if let Err(refusal) = check_offer(offer, running, now_unix, allow_loopback_http) {
            return Decision::Refuse(refusal);
        }
        let mut offers = match self.offers.lock() {
            Ok(offers) => offers,
            Err(poisoned) => poisoned.into_inner(),
        };
        match offers.get(&offer.key()) {
            Some(Status::Passed) => Decision::Proceed,
            Some(Status::Refused(refusal)) => Decision::Refuse(refusal.clone()),
            Some(Status::Checking) => Decision::Check { start: false },
            None => {
                offers.insert(offer.key(), Status::Checking);
                Decision::Check { start: true }
            }
        }
    }

    /// The download check for `offer` finished.
    pub fn finish(&self, offer: &Offer, result: Result<(), Refusal>) {
        let mut offers = match self.offers.lock() {
            Ok(offers) => offers,
            Err(poisoned) => poisoned.into_inner(),
        };
        let status = match result {
            Ok(()) => Status::Passed,
            Err(refusal) => Status::Refused(refusal),
        };
        offers.insert(offer.key(), status);
    }

    pub fn status(&self, offer: &Offer) -> Option<Status> {
        self.offers
            .lock()
            .ok()
            .and_then(|offers| offers.get(&offer.key()).cloned())
    }
}
