//! One program, run until it ends or until a deadline, whichever comes first.
//!
//! The program leads a process group of its own. Whatever it starts may inherit its pipes and outlive it, so the end of
//! the program is not the end of its output: a call is over when the program has ended AND its pipes have, and never
//! later than the deadline.
//!
//! - Ended with 0 and its pipes closed: nothing is killed. A helper it left on purpose, with the pipes closed, lives on.
//! - Ended with anything else, or wrote past a bound that stops it: its whole group is killed at once.
//! - The deadline: the group is killed and the call returns, also when a process outside the group (a `setsid` of its
//!   own) still holds a pipe. Our end is closed; that process is not hunted down.
//!
//! The group is its own, so Ctrl-C in a terminal reaches `vulpine` and not the program: `vulpine` ends, and what it
//! started runs on until it finishes by itself. Nobody is left to hold it to the deadline.
//!
//! The pid is safe to kill by. The program's end is read without reaping it (`waitid` with `WNOWAIT`), so while a kill
//! may still be sent it is at worst a zombie, and its pid, which is also the group's number, cannot go to another
//! process. It is reaped last. Nothing here waits on a thread: our ends of the pipes do not block, and one `poll`
//! watches them all.

use std::io::{self, Read, Write};
use std::os::fd::AsFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use rustix::event::{poll, PollFd, PollFlags, Timespec};
use rustix::fs::{fcntl_getfl, fcntl_setfl, OFlags};
use rustix::process::{kill_process_group, waitid, Pid, Signal, WaitId, WaitIdOptions};

use crate::runner::spawn_serialized;

/// How often a program that is still running is looked at while its pipes are quiet, and once they have closed.
const LOOK_OPEN: Duration = Duration::from_millis(10);
const LOOK_CLOSED: Duration = Duration::from_millis(2);
/// The most read from one pipe before the clock is looked at again: more than any pipe holds.
const READS_A_ROUND: usize = 128;

/// What one run may take.
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub timeout: Duration,
    /// How much of stdout is kept. What is past it is read and dropped.
    pub keep_stdout: usize,
    /// The same for stderr; `None` sends stderr nowhere.
    pub keep_stderr: Option<usize>,
    /// More stdout than this ends the run and kills the group.
    pub stop_past: Option<usize>,
}

/// How one run ended.
pub(crate) struct Ran {
    /// The program's own status, or a kill's.
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub timed_out: bool,
}

/// One of the program's output pipes, read without blocking.
struct Tap<R> {
    /// `None` once it has ended.
    pipe: Option<R>,
    got: Vec<u8>,
    keep: usize,
}

impl<R: Read + AsFd> Tap<R> {
    fn new(pipe: Option<R>, keep: usize) -> io::Result<Self> {
        if let Some(pipe) = &pipe {
            unblock(pipe)?;
        }
        Ok(Self {
            pipe,
            got: Vec::new(),
            keep,
        })
    }

    /// Take what is there now.
    fn drain(&mut self) {
        let mut chunk = [0u8; 16 * 1024];
        for _ in 0..READS_A_ROUND {
            let Some(pipe) = self.pipe.as_mut() else {
                return;
            };
            match pipe.read(&mut chunk) {
                Ok(n) if n > 0 => {
                    let room = self.keep.saturating_sub(self.got.len());
                    self.got.extend_from_slice(&chunk[..n.min(room)]);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                // The end, or a pipe that broke: what arrived is the answer.
                Ok(_) | Err(_) => self.pipe = None,
            }
        }
    }
}

fn unblock(pipe: &impl AsFd) -> io::Result<()> {
    let flags = fcntl_getfl(pipe)?;
    Ok(fcntl_setfl(pipe, flags | OFlags::NONBLOCK)?)
}

/// Write what the pipe takes now; close it when all is written, or when nobody reads (that is the program's own choice).
fn feed(input: &mut Option<ChildStdin>, left: &mut &[u8]) {
    while let Some(pipe) = input.as_mut() {
        if left.is_empty() {
            *input = None;
            return;
        }
        match pipe.write(left) {
            Ok(n) if n > 0 => *left = &left[n..],
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Ok(_) | Err(_) => *input = None,
        }
    }
}

/// Whether the program has ended, and if so whether with status 0. It is not reaped.
fn ended(pid: Pid) -> io::Result<Option<bool>> {
    let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    loop {
        match waitid(WaitId::Pid(pid), options) {
            Ok(status) => return Ok(status.map(|s| s.exit_status() == Some(0))),
            Err(rustix::io::Errno::INTR) => {}
            Err(e) => return Err(e.into()),
        }
    }
}

/// Kill the program's group, then the program itself (it may have left its group). Only before it is reaped.
fn kill_group(child: &mut Child) {
    // REASON: a group already gone is the outcome we want.
    let _gone = kill_process_group(Pid::from_child(child), Signal::KILL);
    // REASON: a kill racing the program's own end is harmless; the caller reaps it either way.
    let _killed = child.kill();
}

/// Run `cmd`, give it `stdin` (or an empty one) and read what it says, within `limits`.
pub(crate) fn run(cmd: &mut Command, stdin: Option<&[u8]>, limits: &Limits) -> io::Result<Ran> {
    let piped_if = |yes: bool| if yes { Stdio::piped() } else { Stdio::null() };
    cmd.process_group(0)
        .stdin(piped_if(stdin.is_some()))
        .stdout(Stdio::piped())
        .stderr(piped_if(limits.keep_stderr.is_some()));
    let deadline = Instant::now() + limits.timeout;
    let mut child = spawn_serialized(|| cmd.spawn())?;
    let ran = attend(&mut child, stdin.unwrap_or_default(), limits, deadline);
    if ran.is_err() {
        kill_group(&mut child);
        // REASON: the first error is the one to tell; this only reaps.
        let _reaped = child.wait();
    }
    ran
}

fn attend(
    child: &mut Child,
    mut left: &[u8],
    limits: &Limits,
    deadline: Instant,
) -> io::Result<Ran> {
    let pid = Pid::from_child(child);
    let mut out = Tap::new(child.stdout.take(), limits.keep_stdout)?;
    let mut err = Tap::new(child.stderr.take(), limits.keep_stderr.unwrap_or(0))?;
    let mut input = child.stdin.take();
    if let Some(pipe) = &input {
        unblock(pipe)?;
    }
    let mut timed_out = false;
    loop {
        feed(&mut input, &mut left);
        // Read before the pipes are: what the program wrote before it ended is there by then.
        let end = ended(pid)?;
        out.drain();
        err.drain();
        if end == Some(false) || limits.stop_past.is_some_and(|max| out.got.len() > max) {
            kill_group(child);
            break;
        }
        if end == Some(true) {
            // Whoever else holds its stdin is not who the call was for.
            input = None;
            if out.pipe.is_none() && err.pipe.is_none() {
                break;
            }
        }
        let time_left = deadline.saturating_duration_since(Instant::now());
        if time_left.is_zero() {
            timed_out = true;
            kill_group(child);
            break;
        }
        let mut fds = Vec::with_capacity(3);
        if let Some(pipe) = &out.pipe {
            fds.push(PollFd::new(pipe, PollFlags::IN));
        }
        if let Some(pipe) = &err.pipe {
            fds.push(PollFd::new(pipe, PollFlags::IN));
        }
        let look = if fds.is_empty() {
            LOOK_CLOSED
        } else {
            LOOK_OPEN
        };
        if let Some(pipe) = &input {
            fds.push(PollFd::new(pipe, PollFlags::OUT));
        }
        let wait = Timespec::try_from(look.min(time_left)).ok();
        // REASON: an interrupted or refused poll only makes this look come sooner; the reads above say what is there.
        let _ready = poll(&mut fds, wait.as_ref());
    }
    Ok(Ran {
        status: child.wait()?,
        stdout: out.got,
        stderr: err.got,
        timed_out,
    })
}
