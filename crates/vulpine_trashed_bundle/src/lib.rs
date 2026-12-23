//! A login item whose app was dragged to the Trash takes itself away.
//!
//! Dragging Vulpine Gateway.app to the Trash moves the bundle but leaves its `SMAppService` registrations
//! (`com.voidfab.vulpine.gateway.agent`, `.tts.agent`, `.reach.agent`) in macOS's background-item store, so they stay
//! listed under System Settings > General > Login Items. Only the app's own process can unregister them (its
//! `--login-item all unregister`), so a login item does it itself, at two moments:
//!
//! - **at its start**: launchd starts a job whose bundle is in the Trash; [`reap_if_trashed`] unregisters, boots
//!   the three jobs out of launchd and exits 0;
//! - **while it runs** ([`watch`]): the jobs are still running when a person drags the app to the Trash. After a
//!   reboot macOS keeps the records but starts none of them, so nothing of the app would run again;
//!   a thread in each login item asks the kernel where its own executable is now ([`own_path`]) every
//!   [`watch::EVERY`], and once that path is in a Trash folder does the same from there.
//!
//! Before it runs the trashed app's executable a reaping checks that executable ([`vet`]): the same file the login item
//! started beside (device and inode), signed by our team. Each reaping appends one line to [`LOG`] under the home
//! folder (what the unregister answered, or why it refused), before the bootouts end the process; a failed read of the
//! watch is logged there too. The children run in their own process group, so launchd's end of this job does not end
//! them midway. Everything fires only for a job launchd named (`XPC_SERVICE_NAME` is one of [`LABELS`]), and the
//! watch only in the job's own process (its parent is launchd), so a child that inherited the name never watches.

// One wrapper may call the kernel (`own_path`, proc_pidpath); everything else stays safe.
#![deny(unsafe_code)]

pub mod own_path;
pub mod watch;

use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The login items Vulpine Gateway.app registers (bundle.json `agent` and `helper_agents`): jobs of the app, gone with
/// it. A gateway installed from a checkout runs as another launchd job, which nothing here touches.
pub const LABELS: [&str; 3] = [
    "com.voidfab.vulpine.gateway.agent",
    "com.voidfab.vulpine.tts.agent",
    "com.voidfab.vulpine.reach.agent",
];

/// The app executable that answers `--login-item` (it can unregister because it is the bundle's main program).
pub const APP_EXECUTABLE: &str = "Contents/MacOS/vulpine-gateway";

/// The file under the home folder each reaping appends a line to.
pub const LOG: &str = "Library/Logs/Vulpine/login-items.log";

/// How long the trashed app gets to unregister before the jobs are booted out regardless.
const UNREGISTER_WAIT: Duration = Duration::from_secs(15);

/// How long codesign gets to check the trashed app's executable.
const VERIFY_WAIT: Duration = Duration::from_secs(60);

/// The Developer ID team that signs Vulpine Gateway.app: the only signer whose executable a reaping runs.
pub const TEAM_ID: &str = "JJN98M2477";

/// A file by its device and inode: what a move within one volume keeps, and what a replaced file does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identity {
    dev: u64,
    ino: u64,
}

impl Identity {
    /// The identity of what is at `path` (not followed through a link); `None` when nothing or not a regular file is there.
    pub fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::symlink_metadata(path).ok()?;
        if !meta.file_type().is_file() {
            return None;
        }
        Some(Self {
            dev: meta.dev(),
            ino: meta.ino(),
        })
    }
}

/// The codesign check that `exe` is signed by [`TEAM_ID`] (program first).
pub fn team_check(exe: &Path) -> Vec<String> {
    vec![
        "/usr/bin/codesign".into(),
        "--verify".into(),
        format!("-R=anchor apple generic and certificate leaf[subject.OU] = \"{TEAM_ID}\""),
        exe.to_string_lossy().into_owned(),
    ]
}

/// Whether a reaping may run the plan's executable: it is the file the login item started beside (when that was
/// recorded) and `verify` (the team check) accepts it. `Err` says why not.
pub fn vet(
    plan: &Plan,
    started_from: Option<Identity>,
    verify: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    if let Some(expected) = started_from {
        if Identity::of(&plan.unregister) != Some(expected) {
            return Err(format!(
                "{} is not the one this login item started beside",
                plan.unregister.display()
            ));
        }
    }
    verify(&plan.unregister)
}

/// Whether the job's own process should watch: launchd (pid 1) is its parent. A child of a login item inherits
/// `XPC_SERVICE_NAME`, and only the job itself watches.
pub fn should_watch(parent: u32) -> bool {
    parent == 1
}

/// The launchd label this process runs under, when it is one of [`LABELS`] (launchd sets `XPC_SERVICE_NAME`).
fn launchd_label() -> Option<&'static str> {
    let service = std::env::var("XPC_SERVICE_NAME").ok()?;
    LABELS.iter().copied().find(|label| *label == service)
}

pub(crate) fn has_parent_dir(path: &Path) -> bool {
    path.components()
        .any(|part| matches!(part, std::path::Component::ParentDir))
}

pub(crate) fn is_app_component(name: &std::ffi::OsStr) -> bool {
    let bytes = name.as_encoded_bytes();
    bytes.len() > 4 && bytes.ends_with(b".app")
}

/// The `.app` that holds `exe` when that app sits in a Trash folder (`~/.Trash`, `/.Trashes/<uid>`, a volume's).
pub fn trashed_app(exe: &Path) -> Option<PathBuf> {
    if has_parent_dir(exe) {
        return None;
    }
    let mut in_trash = false;
    let mut app: Option<PathBuf> = None;
    let mut so_far = PathBuf::new();
    for part in exe.components() {
        so_far.push(part);
        if let std::path::Component::Normal(name) = part {
            if name == ".Trash" || name == ".Trashes" {
                in_trash = true;
            } else if in_trash && app.is_none() && is_app_component(name) {
                app = Some(so_far.clone());
            }
        }
    }
    app
}

/// What a trashed login item does: the app's own unregister command, and the jobs to boot out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub label: String,
    pub app: PathBuf,
    pub unregister: PathBuf,
}

impl Plan {
    /// The plan for the login item `label` of the app now at `app`.
    pub fn for_app(label: &str, app: PathBuf) -> Self {
        Self {
            label: label.to_string(),
            unregister: app.join(APP_EXECUTABLE),
            app,
        }
    }
}

/// The plan for a process: `exe` is its own executable, `service` launchd's `XPC_SERVICE_NAME`. `None` means start
/// normally (not our job, or the app is not in the Trash).
pub fn plan(exe: &Path, service: Option<&str>) -> Option<Plan> {
    let label = LABELS.iter().find(|l| Some(**l) == service)?;
    Some(Plan::for_app(label, trashed_app(exe)?))
}

/// The commands for a plan as argument lists (program first), in order: the unregister, then one `launchctl bootout`
/// per job with this job's own last (it ends the process that runs them).
pub fn commands(plan: &Plan, uid: &str) -> Vec<Vec<String>> {
    let mut out = vec![vec![
        plan.unregister.to_string_lossy().into_owned(),
        "--login-item".into(),
        "all".into(),
        "unregister".into(),
    ]];
    let mut labels: Vec<&str> = LABELS
        .iter()
        .copied()
        .filter(|l| *l != plan.label)
        .collect();
    labels.push(plan.label.as_str());
    for label in labels {
        out.push(vec![
            "/bin/launchctl".into(),
            "bootout".into(),
            format!("gui/{uid}/{label}"),
        ]);
    }
    out
}

/// Runs a plan's unregister through `run` (which returns the command's first line of output) and returns what the
/// app answered: `ok`, `error <why>`, or `none` when it did not answer.
pub fn unregister(plan: &Plan, mut run: impl FnMut(&[String]) -> Option<String>) -> String {
    let steps = commands(plan, "0");
    steps
        .first()
        .and_then(|step| run(step))
        .unwrap_or_else(|| "none".to_string())
}

/// Runs a plan's bootouts in the domain of `uid`, this job's own last.
pub fn boot_out(plan: &Plan, uid: &str, mut run: impl FnMut(&[String])) {
    for step in commands(plan, uid).iter().skip(1) {
        run(step);
    }
}

/// When a login item reaped (the log's third word).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// Launchd started it from a trashed bundle.
    Started,
    /// It was running when its app was dragged to the Trash.
    Dragged,
}

impl When {
    pub fn word(self) -> &'static str {
        match self {
            Self::Started => "started",
            Self::Dragged => "dragged",
        }
    }
}

fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

fn sanitize_log_field(text: &str) -> String {
    text.chars()
        .filter_map(|c| {
            if matches!(c, '\n' | '\r') {
                Some(' ')
            } else if c.is_control() || is_bidi_control(c) {
                None
            } else {
                Some(c)
            }
        })
        .collect()
}

/// One line of [`LOG`]: `<unix seconds> <label> <started|dragged> unregister=<answer> app=<path>`.
pub fn log_line(now_secs: u64, plan: &Plan, when: When, answer: &str) -> String {
    let app = plan.app.display().to_string();
    format!(
        "{now_secs} {} {} unregister={} app={}",
        sanitize_log_field(&plan.label),
        when.word(),
        sanitize_log_field(answer),
        sanitize_log_field(&app)
    )
}

const MAX_LOG_LINE_BYTES: usize = 4096;

/// `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`, in that order, as each system numbers them (std names none of them): a link is
/// refused and a FIFO does not hold the open.
#[cfg(unix)]
fn open_append_flags() -> i32 {
    #[cfg(target_os = "macos")]
    {
        0x0100 | 0x0004 | 0x0100_0000
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        0x8000 | 0x0800 | 0x80000
    }
    #[cfg(all(target_os = "linux", not(target_arch = "aarch64")))]
    {
        0x20000 | 0x0800 | 0x80000
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        0
    }
}

/// Appends `line` to [`LOG`] under `home`; false when it could not (the reaping goes on without it).
pub fn append_log(home: &Path, line: &str) -> bool {
    match std::fs::symlink_metadata(home) {
        Ok(meta) if meta.file_type().is_dir() => {}
        Ok(_) => return false,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            if std::fs::create_dir_all(home).is_err() {
                return false;
            }
        }
        Err(_) => return false,
    }
    let rel = Path::new(LOG);
    let mut cur = home.to_path_buf();
    if let Some(parent) = rel.parent() {
        for part in parent.components() {
            cur.push(part);
            match std::fs::symlink_metadata(&cur) {
                Ok(meta) if meta.file_type().is_dir() => {}
                Ok(_) => return false,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    if std::fs::create_dir(&cur).is_err() {
                        return false;
                    }
                }
                Err(_) => return false,
            }
        }
    }
    let Some(file_name) = rel.file_name() else {
        return false;
    };
    let path = cur.join(file_name);
    let mut opts = OpenOptions::new();
    opts.create(true).append(true).mode(0o600);
    #[cfg(unix)]
    opts.custom_flags(open_append_flags());
    let Ok(mut log) = opts.open(&path) else {
        return false;
    };
    if !log.metadata().is_ok_and(|meta| meta.file_type().is_file()) {
        return false;
    }
    let mut clean = sanitize_log_field(line);
    if clean.len() > MAX_LOG_LINE_BYTES {
        let mut end = MAX_LOG_LINE_BYTES;
        while !clean.is_char_boundary(end) {
            end -= 1;
        }
        clean.truncate(end);
    }
    writeln!(log, "{clean}").is_ok()
}

/// What a child said: its exit code (`None` for a signal) and its first non-empty line of output.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Answer {
    code: Option<i32>,
    line: Option<String>,
}

/// Runs `argv` with no input and returns its first non-empty line of output, or `None` (it did not start, it failed
/// to say anything, or it did not end within `wait` and was stopped).
fn run_answer(argv: &[String], wait: Duration) -> Option<String> {
    run_child(argv, wait)?.line
}

/// Runs `argv` with no input, in a process group of its own (launchd ends a booted-out job's whole group, and the
/// unregister must not end midway), and returns what it said; `None` when it did not start, or when it or whoever holds
/// its stdout did not end within `wait` and the group was stopped.
fn run_child(argv: &[String], wait: Duration) -> Option<Answer> {
    let (program, args) = argv.split_first()?;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()?;
    const MAX_CHILD_STDOUT: usize = 64 * 1024;
    let mut stdout = child.stdout.take()?;
    let deadline = Instant::now() + wait;
    let (tell, told) = std::sync::mpsc::channel();
    // Not joined: a process outside the group that holds the pipe would keep it, and the caller, past the deadline.
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        while let Ok(n) = stdout.read(&mut chunk) {
            if n == 0 {
                break;
            }
            let room = MAX_CHILD_STDOUT.saturating_sub(buf.len());
            if room > 0 {
                buf.extend_from_slice(&chunk[..n.min(room)]);
            }
        }
        #[allow(
            clippy::let_underscore_must_use,
            reason = "past the deadline nobody waits for the answer"
        )]
        let _ = tell.send(buf);
    });
    // The child is reaped only after its stdout ended, so its pid, the group's number, is still its own in the kill below.
    let heard = told.recv_timeout(wait).ok();
    let status = loop {
        if heard.is_none() {
            break None;
        }
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) | Err(_) => break None,
        }
    };
    let Some((raw, status)) = heard.zip(status) else {
        own_path::kill_process_group(child.id());
        #[allow(
            clippy::let_underscore_must_use,
            reason = "best-effort kill and reap of a timed-out or errored child"
        )]
        let _ = child.kill();
        #[allow(
            clippy::let_underscore_must_use,
            reason = "best-effort kill and reap of a timed-out or errored child"
        )]
        let _ = child.wait();
        return None;
    };
    let text = String::from_utf8(raw).ok()?;
    Some(Answer {
        code: status.code(),
        line: text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(str::to_string),
    })
}

/// The team check for real: codesign's verdict on `exe`.
fn signed_by_our_team(exe: &Path) -> Result<(), String> {
    match run_child(&team_check(exe), VERIFY_WAIT) {
        Some(Answer { code: Some(0), .. }) => Ok(()),
        Some(answer) => Err(format!(
            "codesign did not find team {TEAM_ID}'s signature (exit {:?})",
            answer.code
        )),
        None => Err("codesign did not answer".into()),
    }
}

/// The seconds since 1970 now (0 if the clock is before it).
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Appends a line about `label` that is not a reaping (`<secs> <label> note <text>`) to [`LOG`]; best effort.
fn note(label: &str, text: &str) {
    let Some(home) = std::env::home_dir() else {
        return;
    };
    if !append_log(
        &home,
        &format!(
            "{} {} note {}",
            now_secs(),
            sanitize_log_field(label),
            sanitize_log_field(text)
        ),
    ) {
        eprintln!("vulpine: {label}: {text} (the login items log could not be written)");
    }
}

/// This user's id, from `/usr/bin/id -u`.
fn current_uid() -> Option<String> {
    let uid = run_answer(
        &["/usr/bin/id".to_string(), "-u".to_string()],
        Duration::from_secs(5),
    )?;
    (!uid.is_empty() && uid.bytes().all(|b| b.is_ascii_digit())).then_some(uid)
}

/// The reaping with its effects passed in (the tests give a recorder; nothing here touches launchd then). Returns
/// whether the app was trashed, that is, whether the process should exit instead of starting.
pub fn reap_with(
    exe: &Path,
    service: Option<&str>,
    uid: Option<&str>,
    mut run: impl FnMut(&[String]),
) -> bool {
    let Some(plan) = plan(exe, service) else {
        return false;
    };
    eprintln!(
        "vulpine: {} was moved to the Trash; removing its login items",
        plan.app.display()
    );
    unregister(&plan, |step| {
        run(step);
        None
    });
    // Without a uid the bootouts would name the wrong domain; the unregister alone ran.
    if let Some(uid) = uid {
        boot_out(&plan, uid, run);
    }
    true
}

/// The shell script behind [`unregister_command`]: the app's answer (its first non-empty line, or `none`), then one log
/// line in [`log_line`]'s shape appended by this child itself, by the rules [`append_log`] keeps: a home, folder or log
/// that is a link is refused, and so is a log that is not a regular file; what is missing is made. Control characters
/// are dropped from the answer, a byte outside ASCII reads `?` (which covers the direction characters), and 1024
/// characters of it are kept. A shell cannot open a file without following a link, so it looks first and then writes.
const UNREGISTER_SH: &str = r#"
answer=$("$1" --login-item all unregister 2>/dev/null | LC_ALL=C tr '\r' ' ' | LC_ALL=C tr -d '\000-\011\013-\037\177' |
  LC_ALL=C tr '\200-\377' '?' | LC_ALL=C awk 'NF {print substr($0, 1, 1024); exit}')
[ -n "$answer" ] || answer=none
at=$5
[ -L "$at" ] && exit 0
[ -d "$at" ] || mkdir -p "$at" || exit 0
set -f
IFS=/
for part in ${6%/*}; do
  at=$at/$part
  [ -L "$at" ] && exit 0
  [ -d "$at" ] || mkdir "$at" || exit 0
done
at=$at/${6##*/}
[ -L "$at" ] && exit 0
[ ! -e "$at" ] || [ -f "$at" ] || exit 0
umask 077
printf '%s %s %s unregister=%s app=%s\n' "$(date +%s)" "$2" "$3" "$answer" "$4" >>"$at"
"#;

/// The unregister as one child (program first) that runs the app's `--login-item all unregister` and
/// appends its own result line (`<secs> <label> <when> unregister=<answer> app=<path>`) to [`LOG`] under `home`. Run in a process
/// group of its own, it writes the line even when launchd ends this job before the app answers.
pub fn unregister_command(plan: &Plan, when: When, home: &Path) -> Vec<String> {
    vec![
        "/bin/sh".into(),
        "-c".into(),
        UNREGISTER_SH.into(),
        "sh".into(),
        plan.unregister.to_string_lossy().into_owned(),
        sanitize_log_field(&plan.label),
        when.word().into(),
        sanitize_log_field(&plan.app.to_string_lossy()),
        home.to_string_lossy().into_owned(),
        LOG.into(),
    ]
}

/// Carries a plan out for real: the vetted app's unregister, then the bootouts, which run either way. The log gets a
/// `pending` line first and the unregister's child writes its own result line ([`unregister_command`]), so the answer
/// is logged even when launchd ends this job before the app answers; a refusal or a child that never ended is logged
/// here.
fn reap_now(plan: &Plan, when: When, started_from: Option<Identity>) {
    eprintln!(
        "vulpine: {} was moved to the Trash; removing its login items",
        plan.app.display()
    );
    let home = std::env::home_dir();
    let log = |answer: &str| {
        if let Some(home) = &home {
            if !append_log(home, &log_line(now_secs(), plan, when, answer)) {
                eprintln!("vulpine: the login items log could not be written");
            }
        }
    };
    match (vet(plan, started_from, signed_by_our_team), &home) {
        (Err(why), _) => log(&format!("refused {why}")),
        (Ok(()), Some(home)) => {
            log("pending");
            if run_child(&unregister_command(plan, when, home), UNREGISTER_WAIT).is_none() {
                log(&format!(
                    "none (no answer in {} s)",
                    UNREGISTER_WAIT.as_secs()
                ));
            }
        }
        (Ok(()), None) => {
            unregister(plan, |step| run_answer(step, UNREGISTER_WAIT));
        }
    }
    if let Some(uid) = current_uid() {
        boot_out(plan, &uid, |step| {
            run_answer(step, UNREGISTER_WAIT);
        });
    }
}

/// Call first thing in a login item's `main`. Returns normally when the app is not in the Trash (and then, for a job
/// launchd started, watches the bundle so a later drag to the Trash reaps too); otherwise unregisters, boots the jobs
/// out and never returns (exit 0, so KeepAlive has nothing to restart).
pub fn reap_if_trashed() {
    let Some(label) = launchd_label() else {
        return;
    };
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if let Some(plan) = plan(&exe, Some(label)) {
        reap_now(&plan, When::Started, None);
        std::process::exit(0);
    }
    if should_watch(std::os::unix::process::parent_id()) {
        watch::watch_for_trash(label, reap_now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TTS: &str = "com.voidfab.vulpine.tts.agent";

    #[test]
    fn an_app_in_the_trash_is_found_and_one_in_applications_is_not() {
        let trashed =
            Path::new("/Users/x/.Trash/Vulpine Gateway 17.app/Contents/Helpers/vulpine-gateway");
        assert_eq!(
            trashed_app(trashed),
            Some(PathBuf::from("/Users/x/.Trash/Vulpine Gateway 17.app"))
        );
        let volume = Path::new("/mnt/D/.Trashes/501/Vulpine Gateway.app/Contents/Helpers/vulpine");
        assert!(trashed_app(volume).is_some());
        let live = Path::new("/Applications/Vulpine Gateway.app/Contents/Helpers/vulpine");
        assert_eq!(trashed_app(live), None);
        // A developer's target folder, or a name that only looks like a trash folder, is not the Trash.
        assert_eq!(
            trashed_app(Path::new("/Users/x/.Trashy/v.app/Contents/Helpers/vulpine")),
            None
        );
    }

    #[test]
    fn only_a_job_launchd_named_is_reaped() {
        let exe = Path::new("/Users/x/.Trash/Vulpine Gateway 3.app/Contents/Helpers/vulpine");
        assert_eq!(plan(exe, None), None, "run by hand: left alone");
        assert_eq!(plan(exe, Some("com.apple.Terminal")), None);
        let p = plan(exe, Some(TTS)).expect("a trashed login item");
        assert_eq!(p.label, TTS);
        assert_eq!(
            p.unregister,
            PathBuf::from("/Users/x/.Trash/Vulpine Gateway 3.app/Contents/MacOS/vulpine-gateway")
        );
        let live = Path::new("/Applications/Vulpine Gateway.app/Contents/Helpers/vulpine");
        assert_eq!(plan(live, Some(TTS)), None, "a normal start never reaps");
    }

    #[test]
    fn the_commands_unregister_then_boot_out_all_three_with_this_job_last() {
        let exe = Path::new("/Users/x/.Trash/Vulpine Gateway 3.app/Contents/Helpers/vulpine");
        let steps = commands(&plan(exe, Some(TTS)).unwrap(), "501");
        assert_eq!(steps.len(), 4);
        assert_eq!(steps[0][1..], ["--login-item", "all", "unregister"]);
        let booted: Vec<&str> = steps[1..].iter().map(|s| s[2].as_str()).collect();
        assert_eq!(
            booted,
            [
                "gui/501/com.voidfab.vulpine.gateway.agent",
                "gui/501/com.voidfab.vulpine.reach.agent",
                "gui/501/com.voidfab.vulpine.tts.agent",
            ]
        );
    }

    #[test]
    fn a_trashed_start_runs_the_four_commands_and_a_normal_start_runs_none() {
        let mut seen: Vec<Vec<String>> = Vec::new();
        let trashed =
            Path::new("/Users/x/.Trash/Vulpine Gateway 3.app/Contents/Helpers/vulpine-reach");
        let reaped = reap_with(
            trashed,
            Some("com.voidfab.vulpine.reach.agent"),
            Some("501"),
            |s| seen.push(s.to_vec()),
        );
        assert!(reaped);
        assert_eq!(seen.len(), 4);
        assert_eq!(
            seen.last().unwrap()[2],
            "gui/501/com.voidfab.vulpine.reach.agent"
        );
        seen.clear();
        let live = Path::new("/Applications/Vulpine Gateway.app/Contents/Helpers/vulpine-reach");
        assert!(!reap_with(
            live,
            Some("com.voidfab.vulpine.reach.agent"),
            Some("501"),
            |s| seen.push(s.to_vec())
        ));
        assert!(seen.is_empty(), "nothing runs for an installed app");
        // No uid: only the unregister runs, never a bootout into the wrong domain.
        assert!(reap_with(
            trashed,
            Some("com.voidfab.vulpine.reach.agent"),
            None,
            |s| seen.push(s.to_vec())
        ));
        assert_eq!(seen.len(), 1);
    }

    /// The unregister's answer is what the log carries; the bootouts follow it, this job last.
    #[test]
    fn the_unregister_answer_is_kept_and_the_bootouts_follow_it() {
        let plan = Plan::for_app(TTS, PathBuf::from("/Users/x/.Trash/Vulpine Gateway 3.app"));
        let mut asked: Vec<Vec<String>> = Vec::new();
        let answer = unregister(&plan, |s| {
            asked.push(s.to_vec());
            Some("error kept".into())
        });
        assert_eq!(answer, "error kept");
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0][1..], ["--login-item", "all", "unregister"]);
        assert_eq!(
            unregister(&plan, |_| None),
            "none",
            "no answer reads as none"
        );
        let mut booted: Vec<String> = Vec::new();
        boot_out(&plan, "501", |s| booted.push(s[2].clone()));
        assert_eq!(
            booted.last().unwrap(),
            "gui/501/com.voidfab.vulpine.tts.agent"
        );
        assert_eq!(booted.len(), 3);
    }

    /// One line per reaping under the home folder, appended, its folder made.
    #[test]
    fn a_reaping_appends_one_line_to_the_login_items_log() {
        let home = std::env::temp_dir().join(format!("vulpine-reap-log-{}", std::process::id()));
        if home.exists() {
            std::fs::remove_dir_all(&home).unwrap();
        }
        let plan = Plan::for_app(TTS, PathBuf::from("/Users/x/.Trash/Vulpine Gateway 3.app"));
        let line = log_line(1_796_323_500, &plan, When::Dragged, "ok\n");
        assert_eq!(
            line,
            "1796323500 com.voidfab.vulpine.tts.agent dragged unregister=ok  app=/Users/x/.Trash/Vulpine Gateway 3.app"
        );
        assert!(append_log(&home, &line));
        assert!(append_log(
            &home,
            &log_line(1, &plan, When::Started, "none")
        ));
        let text = std::fs::read_to_string(home.join(LOG)).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text
            .lines()
            .nth(1)
            .unwrap()
            .contains(" started unregister=none "));
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// A command's first line is its answer; silence and a hang are none.
    #[test]
    fn run_answer_reads_the_first_line_and_gives_up_on_a_hang() {
        let say = |s: &str| vec!["/bin/sh".to_string(), "-c".to_string(), s.to_string()];
        assert_eq!(
            run_answer(&say("echo; echo ok; echo more"), Duration::from_secs(5)),
            Some("ok".into())
        );
        assert_eq!(run_answer(&say("true"), Duration::from_secs(5)), None);
        let started = Instant::now();
        assert_eq!(
            run_answer(&say("sleep 5; echo late"), Duration::from_millis(300)),
            None
        );
        assert!(started.elapsed() < Duration::from_secs(4));
    }

    /// The reaping runs the trashed executable only if it is the one the login item started beside and
    /// our team signed it.
    #[test]
    fn a_reaping_runs_only_the_executable_it_started_beside_signed_by_our_team() {
        let root = std::env::temp_dir().join(format!("vulpine-reap-vet-{}", std::process::id()));
        if root.exists() {
            std::fs::remove_dir_all(&root).unwrap();
        }
        let app = root.join("Vulpine Gateway.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        let plan = Plan::for_app(TTS, app.clone());
        std::fs::write(&plan.unregister, "one").unwrap();
        let started = Identity::of(&plan.unregister);
        assert_eq!(vet(&plan, started, |_| Ok(())), Ok(()));
        let refused = vet(&plan, started, |_| Err("unsigned".into()));
        assert_eq!(refused, Err("unsigned".to_string()));
        // Another file put at the same path: not the one it started beside, and the team check never runs.
        std::fs::remove_file(&plan.unregister).unwrap();
        std::fs::write(&plan.unregister, "two").unwrap();
        let swapped = vet(&plan, started, |_| {
            panic!("the team check ran for a swapped file")
        });
        assert!(swapped.unwrap_err().contains("not the one"));
        std::fs::remove_file(&plan.unregister).unwrap();
        assert!(
            vet(&plan, started, |_| Ok(())).is_err(),
            "nothing there is refused"
        );
        std::fs::remove_dir_all(&root).unwrap();
        let check = team_check(Path::new("/x/vulpine-gateway"));
        assert_eq!(check[0], "/usr/bin/codesign");
        assert!(check[2].contains("certificate leaf[subject.OU] = \"JJN98M2477\""));
    }

    /// A child runs in a process group of its own, so launchd's end of the job does not end it.
    #[test]
    fn a_child_leads_its_own_process_group() {
        let line = run_answer(
            &[
                "/bin/sh".to_string(),
                "-c".to_string(),
                "echo \"$$ $(ps -o pgid= -p $$)\"".to_string(),
            ],
            Duration::from_secs(10),
        )
        .unwrap();
        let ids: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(ids.len(), 2, "{line}");
        assert_eq!(ids[0], ids[1], "the child's pid is its group's id: {line}");
    }

    /// Only the job's own process (launchd's child) watches.
    #[test]
    fn only_launchds_own_child_watches() {
        assert!(should_watch(1));
        assert!(!should_watch(4242));
    }

    /// The unregister's child writes its own result line, so a job launchd ends while the app is still
    /// answering leaves the line anyway. A job shell in a group of its own starts the child in another group (job
    /// control, as run_child's process_group(0) does) and is killed with its whole group at once, as launchd ends a
    /// booted-out job; the app answers a second later. macOS only, as the login item is: another system's sh may
    /// refuse job control without a terminal (dash does), and then the child shares the job's group.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_unregister_child_logs_its_answer_after_its_job_is_killed() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("vulpine-reap-child-{}", std::process::id()));
        if root.exists() {
            std::fs::remove_dir_all(&root).unwrap();
        }
        let app = root.join("Vulpine Gateway.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        let plan = Plan::for_app(LABELS[0], app.clone());
        std::fs::write(&plan.unregister, "#!/bin/sh\nsleep 1\necho ok\n").unwrap();
        std::fs::set_permissions(&plan.unregister, std::fs::Permissions::from_mode(0o755)).unwrap();
        let home = root.join("home");
        let log = home.join(LOG);
        let argv = unregister_command(&plan, When::Dragged, &home);
        let mut job = Command::new("/bin/sh")
            .arg("-c")
            .arg("set -m; \"$@\" & sleep 30")
            .arg("sh")
            .args(&argv)
            .process_group(0)
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let killed = Command::new("/bin/kill")
            .args(["-9", "--", &format!("-{}", job.id())])
            .status()
            .unwrap();
        assert!(killed.success());
        job.wait().unwrap();
        let want = format!(" {} dragged unregister=ok app={}", LABELS[0], app.display());
        let started = Instant::now();
        loop {
            let text = std::fs::read_to_string(&log).unwrap_or_default();
            if text.contains(&want) {
                break;
            }
            assert!(
                started.elapsed() < Duration::from_secs(8),
                "no result line after the job died: {text:?}"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// `sh` ends at once and the sleep keeps its stdout: the answer still comes by the deadline.
    #[test]
    fn run_child_ends_by_its_deadline_when_a_grandchild_holds_the_pipe() {
        let started = Instant::now();
        let out = run_answer(
            &[
                "/bin/sh".into(),
                "-c".into(),
                "/bin/sleep 20 & echo ok".into(),
            ],
            Duration::from_millis(400),
        );
        assert_eq!(out, None);
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn run_child_timeout_kills_process_group() {
        let root = std::env::temp_dir().join(format!("vulpine-reap-pgkill-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let pid_file = root.join("grandchild.pid");
        let cmd = format!("sleep 30 & echo $! > {}; wait", pid_file.display());
        let started = Instant::now();
        let out = run_answer(
            &["/bin/sh".into(), "-c".into(), cmd],
            Duration::from_millis(250),
        );
        assert_eq!(out, None);
        assert!(started.elapsed() < Duration::from_secs(3));
        if let Ok(raw) = std::fs::read_to_string(&pid_file) {
            if let Ok(gpid) = raw.trim().parse::<u32>() {
                std::thread::sleep(Duration::from_millis(100));
                let alive = Command::new("/bin/kill")
                    .args(["-0", &gpid.to_string()])
                    .status()
                    .is_ok_and(|s| s.success());
                assert!(!alive, "grandchild {gpid} survived process-group timeout");
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
