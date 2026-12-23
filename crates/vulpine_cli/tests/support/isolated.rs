//! How a test starts the `vulpine` binary: through here, always, so a run never reads or writes the home, the state
//! folder or the environment of whoever runs the tests. `tests/isolated_home.rs` refuses a test file that names the
//! binary itself.

use std::path::Path;
use std::process::Command;

/// The binary under test. A test that needs a copy beside other programs copies this file.
pub const VULPINE: &str = env!("CARGO_BIN_EXE_vulpine");

/// `program` with nothing of the caller's environment: `HOME` is the test's own folder and `PATH` the system's.
/// A test adds what it needs after this.
pub fn command(program: impl AsRef<Path>, home: &Path) -> Command {
    let mut cmd = Command::new(program.as_ref());
    cmd.env_clear()
        .env("HOME", home)
        .env("PATH", "/usr/bin:/bin");
    cmd
}
