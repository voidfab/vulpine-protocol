//! The real [`Tools`]: the system's own commands by absolute path, never a name looked up on PATH.
//!
//! - download: `/usr/bin/curl --fail --location` bounded by `--max-filesize` and `--max-time`, https only (the
//!   redirect included) unless loopback http is allowed (tests);
//! - SHA-256: `/usr/bin/shasum -a 256`;
//! - the image: `/usr/bin/hdiutil attach -readonly -nobrowse -noautoopen -mountpoint` and `detach -force`;
//! - versions: `/usr/bin/plutil -extract <key> raw` on `Contents/Info.plist`;
//! - `/usr/bin/codesign --verify --deep --strict`, and `codesign -dv --verbose=2`'s `TeamIdentifier=`.

use std::ffi::OsStr;
use std::io::Read;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::{Tools, MAX_UPDATE_BYTES};

const CURL: &str = "/usr/bin/curl";
const SHASUM: &str = "/usr/bin/shasum";
const HDIUTIL: &str = "/usr/bin/hdiutil";
const PLUTIL: &str = "/usr/bin/plutil";
const CODESIGN: &str = "/usr/bin/codesign";
/// The longest a download may take (seconds).
const DOWNLOAD_MAX_S: u64 = 1800;
/// Subprocess deadline around `curl` (slightly above `--max-time`).
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(DOWNLOAD_MAX_S + 30);
/// Subprocess deadline for local verification tools (`shasum`, `hdiutil attach`, `plutil`, `codesign`).
const TOOL_TIMEOUT: Duration = Duration::from_secs(60);
/// Subprocess deadline for `hdiutil detach`.
const UNMOUNT_TIMEOUT: Duration = Duration::from_secs(15);
/// Maximum bytes retained per stream (stdout / stderr) from any subprocess.
const MAX_TOOL_OUTPUT_BYTES: usize = 1024 * 1024;
/// Poll interval while waiting for a bounded subprocess.
const WAIT_POLL: Duration = Duration::from_millis(10);

#[cfg(unix)]
extern "C" {
    fn killpg(pgrp: i32, sig: i32) -> i32;
}

#[cfg(unix)]
const SIGKILL: i32 = 9;

fn kill_group_and_reap(child: &mut Child) {
    #[cfg(unix)]
    if let Ok(pgid) = i32::try_from(child.id()) {
        if pgid > 0 {
            // SAFETY: killpg targets only the child's own process group created via process_group(0).
            unsafe {
                killpg(pgid, SIGKILL);
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn spawn_bounded_reader(
    mut pipe: impl Read + Send + 'static,
    max_bytes: usize,
) -> JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut kept = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            match pipe.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if kept.len() < max_bytes {
                        let room = max_bytes - kept.len();
                        kept.extend_from_slice(&buf[..n.min(room)]);
                    }
                }
            }
        }
        kept
    })
}

fn validate_tool_path(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        let bytes = path.as_os_str().as_bytes();
        if bytes.is_empty() || bytes.contains(&0) || bytes[0] == b'-' {
            return Err(format!("unsafe tool path: {}", path.display()));
        }
    }
    #[cfg(not(unix))]
    {
        let text = path.to_string_lossy();
        if text.is_empty() || text.contains('\0') || text.starts_with('-') {
            return Err(format!("unsafe tool path: {}", path.display()));
        }
    }
    Ok(())
}

/// Runs `program` in its own process group with a finite deadline and bounded stdout/stderr capture.
pub(crate) fn run_bounded(
    program: &str,
    args: &[&OsStr],
    timeout: Duration,
    max_output_bytes: usize,
) -> Result<Output, String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    cmd.process_group(0);
    let mut child = cmd.spawn().map_err(|e| format!("{program}: {e}"))?;
    let out_reader = child
        .stdout
        .take()
        .map(|pipe| spawn_bounded_reader(pipe, max_output_bytes));
    let err_reader = child
        .stderr
        .take()
        .map(|pipe| spawn_bounded_reader(pipe, max_output_bytes));
    let join_reader = |handle: Option<JoinHandle<Vec<u8>>>| {
        handle.and_then(|h| h.join().ok()).unwrap_or_default()
    };
    let deadline = Instant::now().checked_add(timeout);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if deadline.is_some_and(|limit| Instant::now() >= limit) {
                    kill_group_and_reap(&mut child);
                    let _ = (join_reader(out_reader), join_reader(err_reader));
                    return Err(format!("{program}: timed out after {}s", timeout.as_secs()));
                }
                let sleep_for = deadline
                    .map(|limit| {
                        limit
                            .saturating_duration_since(Instant::now())
                            .min(WAIT_POLL)
                    })
                    .unwrap_or(WAIT_POLL);
                thread::sleep(sleep_for);
            }
            Err(e) => {
                kill_group_and_reap(&mut child);
                let _ = (join_reader(out_reader), join_reader(err_reader));
                return Err(format!("{program}: {e}"));
            }
        }
    };
    let stdout = join_reader(out_reader);
    let stderr = join_reader(err_reader);
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// The real tools. `allow_loopback_http` lets curl fetch `http://127.0.0.1` (tests only; production is https).
#[derive(Debug, Clone, Copy, Default)]
pub struct MacTools {
    pub allow_loopback_http: bool,
}

fn tail(text: &[u8]) -> String {
    let text = String::from_utf8_lossy(text);
    let text = text.trim();
    let start = text.len().saturating_sub(300);
    let start = (start..=text.len())
        .find(|i| text.is_char_boundary(*i))
        .unwrap_or(text.len());
    text[start..].to_string()
}

fn run(program: &str, args: &[&OsStr], timeout: Duration) -> Result<Output, String> {
    run_bounded(program, args, timeout, MAX_TOOL_OUTPUT_BYTES)
}

impl Tools for MacTools {
    fn download(&self, url: &str, dest: &Path, max_bytes: u64) -> Result<(), String> {
        if max_bytes == 0 || max_bytes > MAX_UPDATE_BYTES {
            return Err(format!("invalid download byte cap: {max_bytes}"));
        }
        validate_tool_path(dest)?;
        let protocols = if self.allow_loopback_http {
            "=https,http"
        } else {
            "=https"
        };
        let max = max_bytes.to_string();
        let max_time = DOWNLOAD_MAX_S.to_string();
        let args: Vec<&OsStr> = vec![
            "-q".as_ref(),
            "--fail".as_ref(),
            "--silent".as_ref(),
            "--show-error".as_ref(),
            "--location".as_ref(),
            "--globoff".as_ref(),
            "--proto".as_ref(),
            protocols.as_ref(),
            "--proto-redir".as_ref(),
            "=https".as_ref(),
            "--max-filesize".as_ref(),
            max.as_ref(),
            "--max-time".as_ref(),
            max_time.as_ref(),
            "--output".as_ref(),
            dest.as_os_str(),
            "--".as_ref(),
            url.as_ref(),
        ];
        let out = run(CURL, &args, DOWNLOAD_TIMEOUT)?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!(
                "curl exit {}: {}",
                out.status.code().unwrap_or(-1),
                tail(&out.stderr)
            ))
        }
    }

    fn sha256(&self, path: &Path) -> Result<String, String> {
        validate_tool_path(path)?;
        let out = run(
            SHASUM,
            &[
                "-a".as_ref(),
                "256".as_ref(),
                "--".as_ref(),
                path.as_os_str(),
            ],
            TOOL_TIMEOUT,
        )?;
        let text = String::from_utf8_lossy(&out.stdout);
        match text.split_whitespace().next() {
            Some(digest)
                if out.status.success()
                    && digest.len() == 64
                    && digest.bytes().all(|b| b.is_ascii_hexdigit()) =>
            {
                Ok(digest.to_ascii_lowercase())
            }
            _ => Err(format!("shasum: {}", tail(&out.stderr))),
        }
    }

    fn mount(&self, image: &Path, mountpoint: &Path) -> Result<(), String> {
        validate_tool_path(image)?;
        validate_tool_path(mountpoint)?;
        let out = run(
            HDIUTIL,
            &[
                "attach".as_ref(),
                "-readonly".as_ref(),
                "-nobrowse".as_ref(),
                "-noautoopen".as_ref(),
                "-mountpoint".as_ref(),
                mountpoint.as_os_str(),
                image.as_os_str(),
            ],
            TOOL_TIMEOUT,
        )?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!(
                "hdiutil attach exit {}: {}",
                out.status.code().unwrap_or(-1),
                tail(&out.stderr)
            ))
        }
    }

    fn unmount(&self, mountpoint: &Path) {
        if validate_tool_path(mountpoint).is_err() {
            return;
        }
        let _detached = run(
            HDIUTIL,
            &[
                "detach".as_ref(),
                "-force".as_ref(),
                "-quiet".as_ref(),
                mountpoint.as_os_str(),
            ],
            UNMOUNT_TIMEOUT,
        );
    }

    fn versions(&self, app: &Path) -> Result<(String, String), String> {
        validate_tool_path(app)?;
        let plist = app.join("Contents/Info.plist");
        let read = |key: &str| -> Result<String, String> {
            let out = run(
                PLUTIL,
                &[
                    "-extract".as_ref(),
                    key.as_ref(),
                    "raw".as_ref(),
                    "-o".as_ref(),
                    "-".as_ref(),
                    "--".as_ref(),
                    plist.as_os_str(),
                ],
                TOOL_TIMEOUT,
            )?;
            let value = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if out.status.success() && !value.is_empty() {
                Ok(value)
            } else {
                Err(format!("Info.plist has no {key}"))
            }
        };
        Ok((
            read("CFBundleShortVersionString")?,
            read("CFBundleVersion")?,
        ))
    }

    fn codesign_verify(&self, app: &Path) -> Result<(), String> {
        validate_tool_path(app)?;
        let out = run(
            CODESIGN,
            &[
                "--verify".as_ref(),
                "--deep".as_ref(),
                "--strict".as_ref(),
                "--".as_ref(),
                app.as_os_str(),
            ],
            TOOL_TIMEOUT,
        )?;
        if out.status.success() {
            Ok(())
        } else {
            Err(tail(&out.stderr))
        }
    }

    fn team_id(&self, app: &Path) -> Option<String> {
        validate_tool_path(app).ok()?;
        let out = run(
            CODESIGN,
            &[
                "-dv".as_ref(),
                "--verbose=2".as_ref(),
                "--".as_ref(),
                app.as_os_str(),
            ],
            TOOL_TIMEOUT,
        )
        .ok()?;
        if !out.status.success() {
            return None;
        }
        team_from_codesign(&String::from_utf8_lossy(&out.stderr))
    }
}

/// `TeamIdentifier=ABCDE12345` from `codesign -dv` (it writes to stderr); `not set` (ad-hoc) is None.
pub fn team_from_codesign(text: &str) -> Option<String> {
    let mut found = text
        .lines()
        .filter_map(|line| line.strip_prefix("TeamIdentifier="));
    let team = found.next()?.trim();
    if found.next().is_some() || team.is_empty() || team == "not set" {
        return None;
    }
    Some(team.to_string())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn run_bounded_kills_timed_out_process_group_and_caps_output() {
        let start = Instant::now();
        let err = run_bounded(
            "/bin/sh",
            &["-c".as_ref(), "sleep 30 & wait".as_ref()],
            Duration::from_millis(120),
            1024,
        )
        .unwrap_err();
        assert!(err.contains("timed out"), "{err}");
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "process group must be killed promptly, took {:?}",
            start.elapsed()
        );

        let out = run_bounded(
            "/bin/sh",
            &[
                "-c".as_ref(),
                "dd if=/dev/zero bs=1024 count=64 2>/dev/null".as_ref(),
            ],
            Duration::from_secs(5),
            512,
        )
        .unwrap();
        assert!(out.status.success());
        assert_eq!(out.stdout.len(), 512);
    }

    #[test]
    fn mac_tools_reject_leading_dash_paths_and_bad_caps() {
        let tools = MacTools::default();
        assert!(tools
            .download("https://releases.invalid/a.dmg", Path::new("-evil"), 1024)
            .is_err());
        assert!(tools
            .download(
                "https://releases.invalid/a.dmg",
                &std::env::temp_dir().join("a.dmg"),
                0,
            )
            .is_err());
        assert!(tools.sha256(Path::new("-evil")).is_err());
        assert!(tools
            .mount(Path::new("-evil"), &std::env::temp_dir().join("mnt"))
            .is_err());
        assert!(tools.codesign_verify(Path::new("-evil")).is_err());
        assert_eq!(tools.team_id(Path::new("-evil")), None);
    }
}
