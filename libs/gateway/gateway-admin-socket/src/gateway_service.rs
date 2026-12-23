//! The gateway's one launchd job, as the Admin's Stop, Start and Restart reach it. One label,
//! `com.voidfab.fox9.gateway` (the install's agent), and four closed verbs; nothing here takes a label, a path or an
//! argument from a caller, so the admin relay's `service` frame, the Admin's local Stop and Start and the gateway's own
//! restart all run exactly these argv and no other.
//!
//! An install writes the gateway's agent with `KeepAlive` off, so `stop` (launchd's SIGTERM, the gateway's graceful
//! drain) leaves it down until `start` (a kickstart) or the next install; `restart` is `kickstart -k`, the install's own
//! restart. `status` reads `launchctl print` and says `running`, `loaded` (not running) or `absent`.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The gateway's launchd label: the only one any of these verbs names.
pub const GATEWAY_LAUNCHD_LABEL: &str = "com.voidfab.fox9.gateway";
/// Launchctl by absolute path (never a bare name on PATH).
pub const LAUNCHCTL: &str = "/bin/launchctl";
/// The admin relay's laptop-side request that becomes a `service` frame (`{"type":"relay_service","verb":"stop"}`).
pub const RELAY_SERVICE_REQUEST_TYPE: &str = "relay_service";
/// The verbs the relay's `service` frame carries (a restart goes through the gateway's own `GatewayOp`).
pub const RELAY_SERVICE_VERBS: [ServiceVerb; 3] =
    [ServiceVerb::Stop, ServiceVerb::Start, ServiceVerb::Status];
/// How long one launchctl call may take.
pub const LAUNCHCTL_DEADLINE: Duration = Duration::from_secs(10);

/// What the Admin may ask launchd to do with the gateway's job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceVerb {
    Stop,
    Start,
    Restart,
    Status,
}

impl ServiceVerb {
    pub fn word(self) -> &'static str {
        match self {
            Self::Stop => "stop",
            Self::Start => "start",
            Self::Restart => "restart",
            Self::Status => "status",
        }
    }

    /// The verb a word names; `None` for any other word.
    pub fn parse(word: &str) -> Option<Self> {
        [Self::Stop, Self::Start, Self::Restart, Self::Status]
            .into_iter()
            .find(|verb| verb.word() == word)
    }
}

/// `gui/<uid>/<label>`: the job's launchd target in the owner's GUI domain.
pub fn target(uid: u32) -> String {
    format!("gui/{uid}/{GATEWAY_LAUNCHD_LABEL}")
}

/// The argv after [`LAUNCHCTL`] for `verb`.
pub fn launchctl_args(verb: ServiceVerb, uid: u32) -> Vec<String> {
    let target = target(uid);
    match verb {
        ServiceVerb::Stop => vec!["kill".into(), "SIGTERM".into(), target],
        ServiceVerb::Start => vec!["kickstart".into(), target],
        ServiceVerb::Restart => vec!["kickstart".into(), "-k".into(), target],
        ServiceVerb::Status => vec!["print".into(), target],
    }
}

/// What `launchctl print` said about the job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobState {
    Running,
    Loaded,
    Absent,
}

impl JobState {
    pub fn word(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Loaded => "loaded",
            Self::Absent => "absent",
        }
    }
}

/// The job's state from `launchctl print`'s exit code and output (`state = running` on a running job).
pub fn job_state(exit_ok: bool, stdout: &str) -> JobState {
    if !exit_ok {
        return JobState::Absent;
    }
    let running = stdout
        .lines()
        .any(|line| line.trim().replace(' ', "") == "state=running");
    if running {
        JobState::Running
    } else {
        JobState::Loaded
    }
}

/// One verb's outcome: whether launchctl said yes, and the job's state when it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceOutcome {
    pub verb: ServiceVerb,
    pub ok: bool,
    pub state: Option<JobState>,
    /// A closed word when not ok: `launchctl_failed`, `launchctl_timeout`, `launchctl_missing`.
    pub reason: Option<&'static str>,
    pub ms: u64,
}

fn quote_json_string(word: Option<&str>) -> String {
    let Some(w) = word else {
        return "null".to_string();
    };
    let mut out = String::with_capacity(w.len() + 2);
    out.push('"');
    for ch in w.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl ServiceOutcome {
    /// The relay's answer body and the Admin's reading of it: one JSON object, closed words only.
    pub fn json(&self) -> String {
        format!(
            "{{\"verb\":{},\"label\":{},\"ok\":{},\"state\":{},\"reason\":{},\"ms\":{}}}",
            quote_json_string(Some(self.verb.word())),
            quote_json_string(Some(GATEWAY_LAUNCHD_LABEL)),
            self.ok,
            quote_json_string(self.state.map(JobState::word)),
            quote_json_string(self.reason),
            self.ms
        )
    }
}

/// Run one launchctl argv; the seam the tests replace. Returns (exit ok, stdout) or a reason word.
pub trait Launchctl: Send + Sync {
    fn run(&self, args: &[String]) -> Result<(bool, String), &'static str>;
}

/// The real one: [`LAUNCHCTL`] in its own process group (so a `restart` the gateway runs on itself is not taken down
/// with the gateway's group), stdin closed, bounded by [`LAUNCHCTL_DEADLINE`].
pub struct SystemLaunchctl;

impl Launchctl for SystemLaunchctl {
    fn run(&self, args: &[String]) -> Result<(bool, String), &'static str> {
        if !Path::new(LAUNCHCTL).exists() {
            return Err("launchctl_missing");
        }
        run_bounded(LAUNCHCTL, args, LAUNCHCTL_DEADLINE)
    }
}

/// The most of a child's output that is kept; the rest is read and dropped, so a child that prints more still ends.
const MAX_LAUNCHCTL_STDOUT_BYTES: usize = 256 * 1024;
/// How long the last of the output is waited for once the child is gone. Another process may hold the pipe open for as
/// long as it likes, and its words are not the child's answer.
const LAST_OUTPUT_WAIT: Duration = Duration::from_secs(1);

/// What the reader thread has so far: the child's output, cut at the cap.
type Output = std::sync::Arc<std::sync::Mutex<Vec<u8>>>;

/// Reads `stdout` to its end on a thread of its own; the receiver hears when that happened. The thread is never joined.
fn read_output(mut stdout: std::process::ChildStdout) -> (Output, std::sync::mpsc::Receiver<()>) {
    use std::io::Read as _;
    let output = Output::default();
    let (done, ended) = std::sync::mpsc::channel();
    let kept = output.clone();
    std::thread::spawn(move || {
        let mut chunk = [0_u8; 8 * 1024];
        loop {
            match stdout.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => {
                    let mut kept = kept
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    let room = MAX_LAUNCHCTL_STDOUT_BYTES - kept.len();
                    kept.extend_from_slice(&chunk[..read.min(room)]);
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        done.send(()).unwrap_or(());
    });
    (output, ended)
}

/// Runs `program` for at most `limit`: whether it succeeded and what it printed, or a closed reason word. Past the limit
/// only the child is stopped, not a process it started: launchctl starts none.
#[allow(
    clippy::map_err_ignore,
    reason = "the answer carries closed reason words (launchctl_failed, ...), never an OS error's text"
)]
fn run_bounded(
    program: &str,
    args: &[String],
    limit: Duration,
) -> Result<(bool, String), &'static str> {
    use std::os::unix::process::CommandExt as _;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|_| "launchctl_failed")?;
    let reader = child.stdout.take().map(read_output);
    let deadline = Instant::now() + limit;
    let reason = loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let bytes = reader.map_or_else(Vec::new, |(output, ended)| {
                    ended.recv_timeout(LAST_OUTPUT_WAIT).unwrap_or(());
                    let kept = output
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    kept.clone()
                });
                let out = String::from_utf8_lossy(&bytes).into_owned();
                return Ok((status.success(), out));
            }
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(None) => break "launchctl_timeout",
            Err(_) => break "launchctl_failed",
        }
    };
    child.kill().unwrap_or(());
    child.wait().map(|_| ()).unwrap_or(());
    Err(reason)
}

/// Run `verb` for the gateway's job through `launchctl`, then read its state (a `status` reads it once). `uid` is the
/// caller's effective uid (the GUI domain the job lives in; each caller already reads it).
pub fn run(verb: ServiceVerb, uid: u32, launchctl: &dyn Launchctl) -> ServiceOutcome {
    let started = Instant::now();
    let elapsed =
        |started: Instant| u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let read_state = || {
        launchctl
            .run(&launchctl_args(ServiceVerb::Status, uid))
            .ok()
            .map(|(ok, out)| job_state(ok, &out))
    };
    if verb == ServiceVerb::Status {
        let state = read_state();
        return ServiceOutcome {
            verb,
            ok: state.is_some(),
            state,
            reason: state.is_none().then_some("launchctl_failed"),
            ms: elapsed(started),
        };
    }
    match launchctl.run(&launchctl_args(verb, uid)) {
        Ok((true, _)) => ServiceOutcome {
            verb,
            ok: true,
            state: read_state(),
            reason: None,
            ms: elapsed(started),
        },
        Ok((false, _)) => ServiceOutcome {
            verb,
            ok: false,
            state: read_state(),
            reason: Some("launchctl_failed"),
            ms: elapsed(started),
        },
        Err(reason) => ServiceOutcome {
            verb,
            ok: false,
            state: None,
            reason: Some(reason),
            ms: elapsed(started),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Fake {
        calls: Mutex<Vec<Vec<String>>>,
        print: (bool, &'static str),
    }

    impl Launchctl for Fake {
        fn run(&self, args: &[String]) -> Result<(bool, String), &'static str> {
            self.calls.lock().unwrap().push(args.to_vec());
            if args[0] == "print" {
                return Ok((self.print.0, self.print.1.to_string()));
            }
            Ok((true, String::new()))
        }
    }

    #[test]
    fn every_verb_names_the_gateways_label_and_nothing_else() {
        for verb in [
            ServiceVerb::Stop,
            ServiceVerb::Start,
            ServiceVerb::Restart,
            ServiceVerb::Status,
        ] {
            let args = launchctl_args(verb, 501);
            assert_eq!(
                args.last().map(String::as_str),
                Some("gui/501/com.voidfab.fox9.gateway")
            );
            assert_eq!(ServiceVerb::parse(verb.word()), Some(verb));
        }
        assert_eq!(
            launchctl_args(ServiceVerb::Stop, 501)[..2],
            ["kill", "SIGTERM"]
        );
        assert_eq!(
            launchctl_args(ServiceVerb::Restart, 501)[..2],
            ["kickstart", "-k"]
        );
        assert_eq!(ServiceVerb::parse("bootout"), None);
    }

    fn sh(script: &str, limit: Duration) -> (Result<(bool, String), &'static str>, Duration) {
        let started = Instant::now();
        let answer = run_bounded("/bin/sh", &["-c".into(), script.into()], limit);
        (answer, started.elapsed())
    }

    #[test]
    fn a_process_that_outlives_the_child_does_not_hold_the_answer() {
        // The background sleep keeps the pipe open after the child has said its word and exited.
        let (answer, took) = sh("sleep 8 & echo state = running", Duration::from_secs(5));
        assert!(took < Duration::from_secs(4), "{took:?}");
        assert_eq!(answer, Ok((true, "state = running\n".to_string())));
        // Nor does it hold a timeout.
        let (answer, took) = sh("sleep 8 & sleep 8", Duration::from_millis(300));
        assert!(took < Duration::from_secs(4), "{took:?}");
        assert_eq!(answer, Err("launchctl_timeout"));
    }

    #[test]
    fn a_child_that_prints_past_the_cap_still_ends_and_is_cut() {
        // The last program writes the pipe itself, so a reader that closes it early kills the child.
        let script = "echo state = running; exec head -c 900000 /dev/zero";
        let (answer, _) = sh(script, Duration::from_secs(5));
        let (ok, out) = answer.expect("the child ended by itself");
        assert!(ok);
        assert_eq!(out.len(), MAX_LAUNCHCTL_STDOUT_BYTES);
        assert_eq!(job_state(ok, &out), JobState::Running);
    }

    #[test]
    fn a_stop_runs_then_reads_the_state_back() {
        let fake = Fake {
            calls: Mutex::default(),
            print: (true, "\tstate = not running\n"),
        };
        let outcome = run(ServiceVerb::Stop, 501, &fake);
        assert!(outcome.ok);
        assert_eq!(outcome.state, Some(JobState::Loaded));
        assert_eq!(fake.calls.lock().unwrap().len(), 2);
        assert!(outcome.json().contains("\"verb\":\"stop\""));
        assert!(outcome
            .json()
            .contains("\"label\":\"com.voidfab.fox9.gateway\""));
        let running = Fake {
            calls: Mutex::default(),
            print: (true, "\tstate = running\n"),
        };
        assert_eq!(
            run(ServiceVerb::Status, 501, &running).state,
            Some(JobState::Running)
        );
        let absent = Fake {
            calls: Mutex::default(),
            print: (false, ""),
        };
        assert_eq!(
            run(ServiceVerb::Status, 501, &absent).state,
            Some(JobState::Absent)
        );
    }
}
