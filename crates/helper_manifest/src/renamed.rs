//! A helper renamed from `<noun>ctl` to `vulpine-<noun>` keeps answering to its old name
//! for one release (the install recipe leaves the old name as a link to the new binary). Started by the old name it
//! says so once on stderr; stdout is never touched, because scripts and the gateway parse it.

use std::path::Path;

/// One renamed helper: its name now and the name it had.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Renamed {
    pub name: &'static str,
    pub old: &'static str,
}

impl Renamed {
    pub const fn new(name: &'static str, old: &'static str) -> Self {
        Self { name, old }
    }

    /// Whether `arg0` (a process's argv[0]) names the old name, by its file name.
    pub fn started_by_old_name(&self, arg0: &str) -> bool {
        Path::new(arg0).file_name().is_some_and(|f| f == self.old)
    }

    /// The one stderr line.
    pub fn note(&self) -> String {
        format!(
            "{old}: deprecated: the helper is {name} now; {old} keeps working for one release (reinstall {name})",
            old = self.old,
            name = self.name,
        )
    }

    /// What a helper's main does first: the note on stderr when argv[0] is the old name, else nothing.
    pub fn note_if_old_name(&self, arg0: Option<&str>) {
        if arg0.is_some_and(|a| self.started_by_old_name(a)) {
            eprintln!("{}", self.note());
        }
    }

    /// [`Self::note_if_old_name`] on this process's argv[0].
    pub fn note_from_process(&self) {
        let arg0 = std::env::args_os().next();
        self.note_if_old_name(arg0.as_deref().and_then(std::ffi::OsStr::to_str));
    }
}

#[cfg(test)]
mod tests {
    use super::Renamed;

    const BRAIN: Renamed = Renamed {
        name: "vulpine-brain",
        old: "brainctl",
    };

    #[test]
    fn only_the_old_file_name_is_the_old_name() {
        assert!(BRAIN.started_by_old_name("brainctl"));
        assert!(BRAIN.started_by_old_name("/h/.local/state/vulpine/bin/brainctl"));
        assert!(!BRAIN.started_by_old_name("/h/bin/vulpine-brain"));
        assert!(!BRAIN.started_by_old_name("/h/bin/brainctl.incoming"));
        assert!(!BRAIN.started_by_old_name("/h/brainctl/vulpine-brain"));
        assert_eq!(
            BRAIN.note(),
            "brainctl: deprecated: the helper is vulpine-brain now; brainctl keeps working for one release \
             (reinstall vulpine-brain)"
        );
    }
}
