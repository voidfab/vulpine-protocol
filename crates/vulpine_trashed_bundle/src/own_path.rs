//! Where a process's executable is now, from the kernel.
//!
//! A login item watches for its app being dragged to the Trash by asking this, not by listing the Trash: a launchd
//! agent without Full Disk Access may be refused a read of `~/.Trash`, and the kernel's path of a running executable
//! follows a rename or a move of the file or of any folder above it. One call into libproc (`proc_pidpath`, part of
//! libSystem) behind a safe function; every failure comes back as words for the log.

use std::path::PathBuf;

/// The path of process `pid`'s executable as the kernel knows it now.
pub fn path_of(pid: u32) -> Result<PathBuf, String> {
    imp::path_of(pid)
}

/// This process's own executable, as the kernel knows it now.
pub fn current() -> Result<PathBuf, String> {
    path_of(std::process::id())
}

/// The argument that makes `kill(2)` signal the group `pid` leads. `None` for 0 and 1: `-0` is the caller's own group
/// and `-1` every process of the user.
#[cfg(unix)]
fn group_of(pid: u32) -> Option<std::ffi::c_int> {
    std::ffi::c_int::try_from(pid)
        .ok()
        .filter(|&p| p > 1)
        .and_then(std::ffi::c_int::checked_neg)
}

/// Sends `SIGKILL` to the process group led by `pid`, a child that is not reaped yet (else its number may be another's).
pub(crate) fn kill_process_group(pid: u32) {
    #[cfg(unix)]
    {
        use std::ffi::c_int;
        #[allow(unsafe_code, reason = "POSIX kill(2) for process-group timeout reap")]
        unsafe extern "C" {
            fn kill(pid: c_int, sig: c_int) -> c_int;
        }
        const SIGKILL: c_int = 9;
        if let Some(neg_pgid) = group_of(pid) {
            #[allow(
                unsafe_code,
                reason = "neg_pgid is strictly negative and targets only the child process group"
            )]
            // SAFETY: neg_pgid < -1 targets only the process group created via process_group(0).
            unsafe {
                let _ = kill(neg_pgid, SIGKILL);
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
    }
}

#[cfg(all(test, unix))]
mod group_tests {
    #[test]
    fn no_pid_names_every_process_or_the_callers_group() {
        for pid in [0, 1, u32::MAX] {
            assert_eq!(super::group_of(pid), None, "{pid}");
        }
        assert_eq!(super::group_of(4242), Some(-4242));
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::{c_int, c_void, OsStr};
    use std::os::unix::ffi::OsStrExt;
    use std::path::PathBuf;

    /// PROC_PIDPATHINFO_MAXSIZE (4 * MAXPATHLEN), the buffer libproc asks for.
    const MAX_LEN: u32 = 4096;

    #[allow(
        unsafe_code,
        reason = "the declaration of libproc's proc_pidpath (libSystem)"
    )]
    unsafe extern "C" {
        fn proc_pidpath(pid: c_int, buffer: *mut c_void, buffersize: u32) -> c_int;
    }

    #[allow(
        unsafe_code,
        reason = "the one libproc call, into a buffer this function owns and sizes"
    )]
    pub fn path_of(pid: u32) -> Result<PathBuf, String> {
        let pid = c_int::try_from(pid).map_err(|error| format!("pid {pid}: {error}"))?;
        let mut buffer = vec![0_u8; MAX_LEN as usize];
        // SAFETY: `buffer` is a live, writable allocation of MAX_LEN bytes for the whole call and MAX_LEN is passed as
        // its size; proc_pidpath writes at most that many bytes and returns how many it wrote (0 or less on failure).
        let written = unsafe { proc_pidpath(pid, buffer.as_mut_ptr().cast::<c_void>(), MAX_LEN) };
        let len = usize::try_from(written).unwrap_or(0);
        if len == 0 || len > buffer.len() {
            return Err(format!(
                "proc_pidpath({pid}): {}",
                std::io::Error::last_os_error()
            ));
        }
        buffer.truncate(len);
        if let Some(nul) = buffer.iter().position(|&b| b == 0) {
            buffer.truncate(nul);
        }
        if buffer.is_empty() {
            return Err(format!("proc_pidpath({pid}): empty path"));
        }
        Ok(PathBuf::from(OsStr::from_bytes(&buffer)))
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use std::path::PathBuf;

    pub fn path_of(pid: u32) -> Result<PathBuf, String> {
        Err(format!(
            "pid {pid}: the kernel's path of a process is read on macOS only"
        ))
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn this_process_is_where_it_was_started() {
        let exe = std::fs::canonicalize(std::env::current_exe().unwrap()).unwrap();
        assert_eq!(current().unwrap(), exe);
    }

    /// The kernel's path follows the executable's folder when it moves, as a drag to the Trash moves the app.
    #[test]
    fn the_path_follows_a_running_executable_when_its_folder_moves() {
        let root = std::env::temp_dir().join(format!("vulpine-own-path-{}", std::process::id()));
        if root.exists() {
            std::fs::remove_dir_all(&root).unwrap();
        }
        let before = root.join("Before.app/Contents/MacOS");
        std::fs::create_dir_all(&before).unwrap();
        std::fs::copy("/bin/sleep", before.join("sleeper")).unwrap();
        let mut child = std::process::Command::new(before.join("sleeper"))
            .arg("30")
            .spawn()
            .unwrap();
        let pid = child.id();
        // Until it has exec'd, the child is still this test binary.
        let started = Instant::now();
        while !path_of(pid).is_ok_and(|p| p.ends_with("sleeper")) {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "the child never ran sleeper"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        let trash = root.join(".Trash");
        std::fs::create_dir_all(&trash).unwrap();
        std::fs::rename(root.join("Before.app"), trash.join("Before 17.app")).unwrap();
        let now = path_of(pid);
        child.kill().unwrap();
        child.wait().unwrap();
        let moved =
            std::fs::canonicalize(trash.join("Before 17.app/Contents/MacOS/sleeper")).unwrap();
        assert_eq!(now.unwrap(), moved);
        std::fs::remove_dir_all(&root).unwrap();
        assert!(
            path_of(u32::MAX).is_err(),
            "no such process is an error in words"
        );
    }
}
