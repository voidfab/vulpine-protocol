//! The verbs that come with a Vulpine Gateway install. `vulpine setup`, `vulpine voice serve` and `vulpine cutoff` drive
//! an installed gateway, so this build answers them with exit 69 (EX_UNAVAILABLE) and says so. A gateway install's own
//! `vulpine` puts its private module here under the same name; every other verb is the same code in both builds.
//!
//! Std only, and nothing from the rest of the crate.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The gateway verbs are not compiled in (the public build).
pub const PRESENT: bool = false;

/// The exit code of a verb that needs a Vulpine Gateway install (sysexits' EX_UNAVAILABLE).
pub const UNAVAILABLE: u8 = 69;

/// What every gateway verb says in this build.
pub const SENTENCE: &str = "comes with a Vulpine Gateway install";

/// `vulpine voice serve`'s lines in `vulpine --help`.
pub const VOICE_USAGE: &str = "usage: vulpine voice serve
  The voice server comes with a Vulpine Gateway install: run the vulpine inside Vulpine Gateway.app. This build
  exits 69.";

/// `vulpine setup`'s lines in `vulpine --help`.
pub const SETUP_USAGE: &str = "usage: vulpine setup | vulpine cutoff
  The Gateway's first run, and with it the cut-off calibration, comes with a Vulpine Gateway install: run the
  vulpine inside Vulpine Gateway.app. This build exits 69.";

/// The line and the code for a gateway verb (`setup`, `voice serve`, `cutoff`) in this build.
pub fn refusal(verb: &str) -> (String, u8) {
    (
        format!(
            "vulpine {verb}: this verb {SENTENCE} (run the vulpine inside Vulpine Gateway.app)"
        ),
        UNAVAILABLE,
    )
}

fn refuse(verb: &str) -> ExitCode {
    let (line, code) = refusal(verb);
    eprintln!("{line}");
    ExitCode::from(code)
}

/// `vulpine setup ...`: exit 69.
pub fn setup(_argv: &[String]) -> ExitCode {
    refuse("setup")
}

/// `vulpine cutoff ...`: exit 69.
pub fn cutoff(_argv: &[String]) -> ExitCode {
    refuse("cutoff")
}

/// `vulpine voice <verb>` for a verb that is not a voice identity verb (those run in both builds): `serve` exits 69;
/// any other word is a usage error (64).
pub fn voice_serve(argv: &[String]) -> ExitCode {
    match argv.first().map(String::as_str) {
        None | Some("serve") => refuse("voice serve"),
        Some(other) => {
            eprintln!(
                "vulpine voice: unknown verb {other} (validate, cache-key and upgrade-persona run here; serve {SENTENCE})"
            );
            ExitCode::from(64)
        }
    }
}

/// An `archive:` model source has no archive in this build: the setting is read by the Gateway's environment table.
pub fn archive_dir(_home: &Path, _get: &dyn Fn(&str) -> Option<String>) -> Result<PathBuf, String> {
    Err(format!("an archive: model source {SENTENCE}"))
}
