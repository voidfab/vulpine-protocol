//! A program the command runs may leave another behind that holds its pipes. Each call still ends by its deadline, a
//! failure takes the program's whole process group with it, and a helper left on purpose lives on.

#![cfg(unix)]

use std::process::Command;
use std::time::{Duration, Instant};

use vulpine_cli::runner::{run_bounded, spawn_serialized, Outcome};
use vulpine_cli::safe_io::run_command_bounded;

const LONG: Duration = Duration::from_secs(8);
/// How long a call that must not wait for its deadline may take on a loaded machine.
const SOON: Duration = Duration::from_secs(5);

fn sh(script: &str) -> Command {
    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", script]);
    cmd
}

fn timed(script: &str, stdin: &[u8], timeout: Duration, max: usize) -> (Outcome, Duration) {
    let started = Instant::now();
    let out = run_bounded(&mut sh(script), stdin, timeout, max).unwrap();
    (out, started.elapsed())
}

/// Whether process `pid` is there (a signal 0 reaches it).
fn alive(pid: &str) -> bool {
    let mut cmd = Command::new("/bin/kill");
    cmd.args(["-0", pid]).stderr(std::process::Stdio::null());
    let mut child = spawn_serialized(|| cmd.spawn()).unwrap();
    child.wait().unwrap().success()
}

fn gone(pid: &str) -> bool {
    let until = Instant::now() + SOON;
    while Instant::now() < until {
        if !alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn first_word(out: &Outcome) -> String {
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.split_whitespace().next().unwrap_or("").to_string()
}

#[test]
fn a_child_that_exits_0_and_leaves_its_stdout_held_ends_at_the_deadline() {
    let (out, took) = timed(
        "/bin/sleep 20 & echo $!",
        b"",
        Duration::from_millis(400),
        1024,
    );
    assert!(out.timed_out, "{out:?}");
    assert!(took < SOON, "{took:?}");
    assert!(
        gone(&first_word(&out)),
        "the group is killed at the deadline"
    );
}

/// The holder leads a session of its own, so no kill of the group reaches it: the call ends all the same.
#[test]
fn a_holder_outside_the_group_does_not_keep_the_call() {
    let script = r#"exec /usr/bin/perl -MPOSIX -e '$|=1; if (!fork) { POSIX::setsid(); sleep 20; exit } print "x\n"'"#;
    let (out, took) = timed(script, b"", Duration::from_millis(600), 1024);
    assert!(out.timed_out, "{out:?}");
    assert!(took < SOON, "{took:?}");
}

#[test]
fn a_child_that_exits_1_takes_its_group_with_it_at_once() {
    let (out, took) = timed("/bin/sleep 20 & echo $!; exit 1", b"", LONG, 1024);
    assert!(!out.timed_out, "{out:?}");
    assert_eq!(out.status.and_then(|s| s.code()), Some(1));
    assert!(took < SOON, "{took:?}");
    assert!(gone(&first_word(&out)));
}

#[test]
fn a_child_that_writes_too_much_takes_its_group_with_it_at_once() {
    let (out, took) = timed(
        "/bin/sleep 20 & echo $!; while :; do echo xxxxxxxxxxxxxxxx; done",
        b"",
        LONG,
        1024,
    );
    assert!(out.overflow, "{:?}", out.status);
    assert!(took < SOON, "{took:?}");
    assert!(gone(&first_word(&out)));
}

#[test]
fn a_helper_left_on_purpose_with_its_pipes_closed_lives_on() {
    let (out, took) = timed(
        "/bin/sleep 20 >/dev/null 2>&1 </dev/null & echo $!",
        b"",
        LONG,
        1024,
    );
    let pid = first_word(&out);
    let left = alive(&pid);
    let mut kill = Command::new("/bin/kill");
    kill.args(["-KILL", &pid]);
    let _reaped = spawn_serialized(|| kill.spawn()).unwrap().wait();
    assert!(out.status.is_some_and(|s| s.success()), "{out:?}");
    assert!(took < SOON, "{took:?}");
    assert!(left, "the helper was killed");
}

/// 1 MiB is more than any pipe holds, and nobody reads it.
#[test]
fn a_child_that_never_reads_its_stdin_does_not_keep_the_writer() {
    let unread = vec![b'x'; 1024 * 1024];
    let (out, took) = timed(
        "/bin/sleep 20 <&0 >/dev/null 2>&1 & echo ok",
        &unread,
        LONG,
        1024,
    );
    assert_eq!(out.stdout, b"ok\n");
    assert!(!out.timed_out && took < SOON, "{took:?}");
}

#[test]
fn a_large_stdin_comes_back_whole_and_the_status_is_the_childs() {
    let text: Vec<u8> = (0..300_000u32).map(|i| b'a' + (i % 23) as u8).collect();
    let (out, _) = timed("/bin/cat; exit 0", &text, LONG, 400_000);
    assert_eq!(out.stdout, text);
    assert!(!out.overflow && !out.timed_out);
}

#[test]
fn the_signature_tools_runner_ends_by_its_deadline_too() {
    let started = Instant::now();
    let err = run_command_bounded(
        &mut sh("/bin/sleep 20 & echo ok"),
        None,
        Duration::from_millis(400),
        1024,
    )
    .unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
    assert!(started.elapsed() < SOON);

    let (status, out, err) = run_command_bounded(
        &mut sh("/bin/sleep 20 & echo said; echo why >&2; exit 3"),
        Some(b"in"),
        LONG,
        1024,
    )
    .unwrap();
    assert_eq!(status.code(), Some(3));
    assert_eq!(
        (out.as_slice(), err.as_slice()),
        (&b"said\n"[..], &b"why\n"[..])
    );
    assert!(started.elapsed() < SOON + SOON);

    // Past the bound the rest is read and dropped, so the child ends by itself.
    let (status, out, _) = run_command_bounded(
        &mut sh(
            "i=0; while [ $i -lt 5000 ]; do echo xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx; i=$((i+1)); done",
        ),
        None,
        LONG,
        100,
    )
    .unwrap();
    assert!(status.success());
    assert_eq!(out.len(), 100);
}
