//! Calls whose failure cannot change a verb's outcome (a socket already shut, a scratch file already gone, a progress
//! line to a closed terminal), told instead of swallowed: `let _ = <Result>` hid every one.
//!
//! A failure is written once to stderr as `vulpine: <what>: <error>`; the caller's behaviour is as it was. The two
//! exceptions are a closed pipe (`vulpine ... | head`), which is the reader's choice and not worth a line, and a file
//! that is already gone, which is what a removal wants.

use std::fmt::Display;
use std::io::{ErrorKind, Write};
use std::path::Path;

/// The line a failed best-effort call tells, or `None` when it succeeded.
fn failure_line<T, E: Display>(what: &str, result: Result<T, E>) -> Option<String> {
    result
        .err()
        .map(|error| format!("vulpine: {what}: {error}"))
}

/// Tell a failed best-effort call on stderr; a success says nothing.
pub fn note<T, E: Display>(what: &str, result: Result<T, E>) {
    if let Some(line) = failure_line(what, result) {
        eprintln!("{line}");
    }
}

/// Remove a scratch file; a file that is not there is the goal, any other failure is told.
pub fn remove_file(path: &Path) {
    if let Err(error) = std::fs::remove_file(path) {
        if error.kind() != ErrorKind::NotFound {
            note("remove a scratch file", Err::<(), _>(error));
        }
    }
}

/// Remove a scratch folder the same way.
pub fn remove_dir_all(path: &Path) {
    if let Err(error) = std::fs::remove_dir_all(path) {
        if error.kind() != ErrorKind::NotFound {
            note("remove a scratch folder", Err::<(), _>(error));
        }
    }
}

/// Write formatted text to a verb's own stream (`vulpine setup`'s lines). A closed pipe is quiet; any other failure
/// is told on stderr.
pub fn say<W: Write + ?Sized>(out: &mut W, text: std::fmt::Arguments<'_>) {
    if let Err(error) = out.write_fmt(text) {
        if error.kind() != ErrorKind::BrokenPipe {
            note("write to the output", Err::<(), _>(error));
        }
    }
}

/// Flush a verb's own stream, the same way.
pub fn flush<W: Write + ?Sized>(out: &mut W) {
    if let Err(error) = out.flush() {
        if error.kind() != ErrorKind::BrokenPipe {
            note("flush the output", Err::<(), _>(error));
        }
    }
}

/// Write `bytes` and flush. A closed pipe counts as delivered (the reader left on purpose); any other failure is
/// `false`.
fn deliver(sink: &mut impl Write, bytes: &[u8]) -> bool {
    match sink.write_all(bytes).and_then(|()| sink.flush()) {
        Ok(()) => true,
        Err(error) => error.kind() == ErrorKind::BrokenPipe,
    }
}

/// The exit code a verb's output earns: its own, unless it asked for success and a stream could not take it
/// (74, `EX_IOERR`): a report nobody received is not a pass.
fn exit_code(code: u8, delivered: bool) -> u8 {
    if code == 0 && !delivered {
        74
    } else {
        code
    }
}

/// Print a verb's report and return its exit code (see `exit_code`).
fn report_to(
    out: &mut impl Write,
    err: &mut impl Write,
    stdout: &str,
    stderr: &str,
    code: u8,
) -> u8 {
    let printed = deliver(out, stdout.as_bytes());
    let told = deliver(err, stderr.as_bytes());
    exit_code(code, printed && told)
}

/// Print a verb's stdout and stderr to the process's own streams.
#[must_use]
pub fn report(stdout: &str, stderr: &str, code: u8) -> u8 {
    report_to(
        &mut std::io::stdout(),
        &mut std::io::stderr(),
        stdout,
        stderr,
        code,
    )
}

/// One progress line to stderr, flushed. Nothing is returned: when stderr itself cannot take it there is no
/// further channel to say so on, and the verb's report carries the outcome.
pub fn progress(line: &str) {
    deliver(&mut std::io::stderr(), line.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Error, Result};

    struct Refuses(ErrorKind);

    impl Write for Refuses {
        fn write(&mut self, _buf: &[u8]) -> Result<usize> {
            Err(Error::new(self.0, "refused"))
        }
        fn flush(&mut self) -> Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_failed_call_is_told_with_what_and_why() {
        let line = failure_line("shut the socket", Err::<(), _>("already closed"));
        assert_eq!(
            line.as_deref(),
            Some("vulpine: shut the socket: already closed")
        );
        assert_eq!(failure_line("x", Ok::<u8, String>(1)), None);
    }

    #[test]
    fn a_closed_pipe_is_delivered_and_any_other_failure_is_not() {
        assert!(deliver(&mut Refuses(ErrorKind::BrokenPipe), b"x"));
        assert!(!deliver(&mut Refuses(ErrorKind::PermissionDenied), b"x"));
        assert!(deliver(&mut Vec::new(), b"x"));
    }

    #[test]
    fn say_and_flush_are_quiet_on_a_closed_pipe_and_write_otherwise() {
        let mut sink = Vec::new();
        say(&mut sink, format_args!("a {}\n", 1));
        flush(&mut sink);
        assert_eq!(sink, b"a 1\n");
        say(&mut Refuses(ErrorKind::BrokenPipe), format_args!("x"));
        flush(&mut Refuses(ErrorKind::BrokenPipe));
    }

    #[test]
    fn a_report_nobody_received_is_not_a_pass() {
        let mut sink = Vec::new();
        let code = report_to(&mut sink, &mut Refuses(ErrorKind::Other), "out", "err", 0);
        assert_eq!((code, sink.as_slice()), (74, b"out".as_slice()));
        let code = report_to(&mut Vec::new(), &mut Refuses(ErrorKind::Other), "", "e", 3);
        assert_eq!(code, 3, "a verb's own failure code stands");
        assert_eq!(report_to(&mut Vec::new(), &mut Vec::new(), "o", "e", 0), 0);
        assert_eq!(
            report_to(
                &mut Refuses(ErrorKind::BrokenPipe),
                &mut Vec::new(),
                "o",
                "",
                0
            ),
            0
        );
    }

    #[test]
    fn removing_what_is_not_there_is_quiet_and_removing_it_works() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(".t")
            .join("best-effort");
        std::fs::create_dir_all(&dir).expect("scratch folder");
        let file = dir.join("partial");
        std::fs::write(&file, b"x").expect("write");
        remove_file(&file);
        assert!(!file.exists());
        remove_file(&file);
        remove_dir_all(&dir);
        assert!(!dir.exists());
        remove_dir_all(&dir);
    }
}
