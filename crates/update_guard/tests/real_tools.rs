//! The five checks through the real system tools (macOS): fixture apps signed ad hoc, packed into disk images by
//! hdiutil, served by a loopback HTTP server, downloaded by curl, hashed by shasum, mounted read-only, read by plutil
//! and verified by codesign. Ad-hoc signatures carry no Team ID, so the Team IDs come from a wrapper (the comparison
//! itself is tests/checks.rs's); codesign's verify and every other tool run for real.

#![cfg(target_os = "macos")]

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;

use update_guard::mac::{team_from_codesign, MacTools};
use update_guard::{verify_update, Offer, Refusal, Running, Tools};

/// 2026-11-06T00:00:00Z.
const NOW: u64 = 1_793_923_200;
const TEAM: &str = "AAAAAAAAAA";

/// The real tools with the update's Team ID given (an ad-hoc signature has none).
struct WithTeam {
    real: MacTools,
    team: Option<String>,
}

impl Tools for WithTeam {
    fn download(&self, url: &str, dest: &Path, max_bytes: u64) -> Result<(), String> {
        self.real.download(url, dest, max_bytes)
    }
    fn sha256(&self, path: &Path) -> Result<String, String> {
        self.real.sha256(path)
    }
    fn mount(&self, image: &Path, mountpoint: &Path) -> Result<(), String> {
        self.real.mount(image, mountpoint)
    }
    fn unmount(&self, mountpoint: &Path) {
        self.real.unmount(mountpoint)
    }
    fn versions(&self, app: &Path) -> Result<(String, String), String> {
        self.real.versions(app)
    }
    fn codesign_verify(&self, app: &Path) -> Result<(), String> {
        self.real.codesign_verify(app)
    }
    fn team_id(&self, app: &Path) -> Option<String> {
        assert_eq!(
            self.real.team_id(app),
            None,
            "an ad-hoc fixture carries no Team ID"
        );
        self.team.clone()
    }
}

fn ok(cmd: &mut Command) {
    let out = cmd.output().expect("spawn");
    assert!(
        out.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A minimal app at `short`/`build`, signed ad hoc; `tamper` changes a sealed file after signing.
fn fixture_image(root: &Path, name: &str, short: &str, build: &str, tamper: bool) -> PathBuf {
    let stage = root.join(format!("stage-{name}"));
    let app = stage.join("Fixture.app");
    std::fs::create_dir_all(app.join("Contents/MacOS")).expect("mkdir");
    std::fs::create_dir_all(app.join("Contents/Resources")).expect("mkdir");
    std::fs::write(
        app.join("Contents/Info.plist"),
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
             \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\
             <key>CFBundleIdentifier</key><string>dev.vulpine.fixture.updateguard</string>\
             <key>CFBundleExecutable</key><string>Fixture</string>\
             <key>CFBundlePackageType</key><string>APPL</string>\
             <key>CFBundleShortVersionString</key><string>{short}</string>\
             <key>CFBundleVersion</key><string>{build}</string></dict></plist>\n"
        ),
    )
    .expect("plist");
    std::fs::copy("/usr/bin/true", app.join("Contents/MacOS/Fixture")).expect("exe");
    std::fs::write(app.join("Contents/Resources/notes.txt"), "sealed\n").expect("resource");
    ok(Command::new("/usr/bin/codesign")
        .args(["--force", "--sign", "-"])
        .arg(&app));
    if tamper {
        std::fs::write(
            app.join("Contents/Resources/notes.txt"),
            "changed after signing\n",
        )
        .expect("tamper");
    }
    let image = root.join(format!("{name}.dmg"));
    ok(Command::new("/usr/bin/hdiutil")
        .args([
            "create",
            "-quiet",
            "-ov",
            "-format",
            "UDZO",
            "-volname",
            name,
            "-srcfolder",
        ])
        .arg(&stage)
        .arg(&image));
    image
}

/// Serve every file under `dir` on loopback until the test process exits.
fn serve(dir: PathBuf) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let dir = dir.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut first = String::new();
                let _ = reader.read_line(&mut first);
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                }
                let name = first
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/")
                    .trim_start_matches('/')
                    .to_string();
                let mut stream = stream;
                match std::fs::read(dir.join(&name)) {
                    Ok(body) => {
                        let _ = write!(
                            stream,
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(&body);
                    }
                    Err(_) => {
                        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    }
                }
            });
        }
    });
    format!("http://127.0.0.1:{port}/")
}

/// A scratch root whose real path is off `/Volumes/`: `hdiutil attach` of an image on an external disk is refused
/// ("Permission denied") in an ssh session without the removable-volumes grant, which a cargo target on an external
/// disk (or a lane target symlinked to one, 11-09 sweep on a build host) hit.
fn off_volume_scratch() -> PathBuf {
    let candidates = [
        std::env::temp_dir(),
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")),
    ];
    for dir in &candidates {
        if std::fs::create_dir_all(dir).is_ok()
            && std::fs::canonicalize(dir)
                .is_ok_and(|real| !real.to_string_lossy().contains("/Volumes/"))
        {
            return dir.clone();
        }
    }
    panic!("no scratch root off /Volumes/ (tried {candidates:?}); set TMPDIR to an internal-disk folder");
}

struct Release {
    root: PathBuf,
    url: String,
}

impl Drop for Release {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Release {
    fn new(label: &str) -> Self {
        let root =
            off_volume_scratch().join(format!("update-guard-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("www")).expect("www");
        let url = serve(root.join("www"));
        Release { root, url }
    }

    /// Publish an image holding an app at `short`/`build` and the offer a signed feed would carry for it, which
    /// claims `offered` (CFBundleVersion, CFBundleShortVersionString).
    fn publish(
        &self,
        name: &str,
        short: &str,
        build: &str,
        tamper: bool,
        offered: (&str, &str),
    ) -> Offer {
        let image = fixture_image(&self.root, name, short, build, tamper);
        let served = self.root.join("www").join(format!("{name}.dmg"));
        std::fs::rename(&image, &served).expect("publish");
        let digest = MacTools::default().sha256(&served).expect("sha256");
        Offer {
            version: offered.0.into(),
            short_version: offered.1.into(),
            url: format!("{}{name}.dmg", self.url),
            length: std::fs::metadata(&served).expect("len").len(),
            sha256: Some(digest),
            expires: Some("2026-11-20T00:00:00Z".into()),
        }
    }

    fn verify(&self, offer: &Offer, team: Option<&str>) -> Result<(), Refusal> {
        let running = Running {
            version: "2".into(),
            short_version: "0.2.0".into(),
            team_id: Some(TEAM.into()),
        };
        let tools = WithTeam {
            real: MacTools {
                allow_loopback_http: true,
            },
            team: team.map(str::to_string),
        };
        let work = self.root.join(format!(
            "work-{}",
            offer.version.replace('.', "_") + &offer.url.len().to_string()
        ));
        let _ = std::fs::remove_dir_all(&work);
        let result = verify_update(offer, &running, NOW, true, &tools, &work);
        assert!(
            !is_mounted(&work.join("mnt")),
            "the image is detached after the check"
        );
        result
    }
}

fn is_mounted(mountpoint: &Path) -> bool {
    let out = Command::new("/sbin/mount").output().expect("mount");
    let canonical = mountpoint
        .canonicalize()
        .unwrap_or_else(|_| mountpoint.to_path_buf());
    let listing = String::from_utf8_lossy(&out.stdout);
    listing.contains(&format!(" on {} ", canonical.display()))
        || listing.contains(&format!(" on {} ", mountpoint.display()))
}

#[test]
fn the_five_checks_through_the_real_tools() {
    let release = Release::new("five");

    let good = release.publish("good", "0.3.0", "3", false, ("3", "0.3.0"));
    assert_eq!(
        release.verify(&good, Some(TEAM)),
        Ok(()),
        "a good N+1 passes"
    );

    let rollback = release.publish("rollback", "0.1.0", "1", false, ("3", "0.3.0"));
    assert_eq!(
        release.verify(&rollback, Some(TEAM)),
        Err(Refusal::Rollback {
            bundle: "1".into(),
            running: "2".into()
        }),
        "an older validly signed build under a new item"
    );

    let mismatch = release.publish("mismatch", "0.3.1", "3", false, ("3", "0.3.0"));
    assert!(matches!(
        release.verify(&mismatch, Some(TEAM)),
        Err(Refusal::VersionMismatch {
            field: "CFBundleShortVersionString",
            ..
        })
    ));

    let wrong_team = release.publish("team", "0.3.0", "3", false, ("3", "0.3.0"));
    assert_eq!(
        release.verify(&wrong_team, Some("BBBBBBBBBB")),
        Err(Refusal::TeamIdMismatch {
            update: "BBBBBBBBBB".into(),
            running: TEAM.into()
        })
    );

    let tampered = release.publish("tampered", "0.3.0", "3", true, ("3", "0.3.0"));
    assert!(matches!(
        release.verify(&tampered, Some(TEAM)),
        Err(Refusal::CodesignFailed(_))
    ));

    let mut swapped = good.clone();
    swapped.url = rollback.url.clone();
    swapped.length = rollback.length;
    assert_eq!(
        release.verify(&swapped, Some(TEAM)),
        Err(Refusal::DigestMismatch),
        "other bytes than the feed signed"
    );

    let mut short = good.clone();
    short.length -= 1;
    assert!(matches!(
        release.verify(&short, Some(TEAM)),
        Err(Refusal::Download(_) | Refusal::SizeMismatch { .. })
    ));

    let mut expired = good.clone();
    expired.expires = Some("2026-11-01T00:00:00Z".into());
    assert!(matches!(
        release.verify(&expired, Some(TEAM)),
        Err(Refusal::FeedExpired { .. })
    ));

    let production = MacTools::default();
    let fetched = release.root.join("fetched-over-http.dmg");
    assert!(
        production.download(&good.url, &fetched, 1 << 30).is_err() && !fetched.exists(),
        "production curl refuses http, even on loopback"
    );

    let _ = std::fs::remove_dir_all(&release.root);
}

#[test]
fn codesign_dv_team_lines_are_read() {
    assert_eq!(
        team_from_codesign("Identifier=x\nTeamIdentifier=ABCDE12345\n"),
        Some("ABCDE12345".into())
    );
    assert_eq!(team_from_codesign("TeamIdentifier=not set\n"), None);
    assert_eq!(team_from_codesign("Signature=adhoc\n"), None);
}
