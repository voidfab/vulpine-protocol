//! A login item that is running when its app is dragged to the Trash takes the app's login items
//! away then.
//!
//! The start-time reaping ([`super::reap_if_trashed`]) needs launchd to start a job from the trashed bundle. After a
//! reboot it does not: a clean virtual machine shows all three registrations still listed and none of them
//! started, so nothing of ours ran to remove them. The one moment a login item can still act is while it runs, which
//! is when a person drags the app to the Trash (quitting the window leaves the login items running).
//!
//! [`watch_for_trash`] starts one thread in the job's own process that asks the kernel where this process's executable
//! is now ([`super::own_path`]) every [`EVERY`]; it never lists a Trash folder (a launchd agent may be refused that
//! read). Once the path is inside a Trash folder it hands the reaping the trashed app, with the identity of the app's
//! executable recorded at the start, and the process ends. A bundle moved anywhere else is looked at less and less
//! often (up to [`SLOWEST`]); a read that fails is logged, and [`FAILED_READS`] failures in a row (an ejected disk)
//! end the watch. An update that swaps a new bundle in leaves the running one at a path that is not a Trash.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{
    has_parent_dir, is_app_component, own_path, trashed_app, Identity, Plan, When, APP_EXECUTABLE,
};

/// How often a running login item looks where its executable is.
pub const EVERY: Duration = Duration::from_secs(5);

/// The longest wait between looks once the bundle sits somewhere other than where it started.
pub const SLOWEST: Duration = Duration::from_secs(300);

/// Failed reads in a row that end the watch.
pub const FAILED_READS: u32 = 3;

/// The app bundle that holds `exe`: the outermost `*.app` folder on its path.
pub fn app_of(exe: &Path) -> Option<PathBuf> {
    if has_parent_dir(exe) {
        return None;
    }
    let mut so_far = PathBuf::new();
    for part in exe.components() {
        so_far.push(part);
        if let std::path::Component::Normal(name) = part {
            if is_app_component(name) {
                return Some(so_far);
            }
        }
    }
    None
}

/// What one look found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    /// The executable is still inside the app it started in.
    Here,
    /// The app is in a Trash folder now: the trashed app's path.
    Trashed(PathBuf),
    /// The executable is somewhere else (not a Trash): where.
    Elsewhere(PathBuf),
    /// The kernel did not answer: why.
    Failed(String),
}

/// One look: `app` is the bundle the executable started in, `now` the kernel's answer for where it is.
pub fn look(app: &Path, now: Result<PathBuf, String>) -> Look {
    match now {
        Err(why) => Look::Failed(why),
        Ok(exe) if has_parent_dir(&exe) => Look::Elsewhere(exe),
        Ok(exe) => match trashed_app(&exe) {
            Some(trashed) => Look::Trashed(trashed),
            None if exe.starts_with(app) => Look::Here,
            None => Look::Elsewhere(exe),
        },
    }
}

/// The watch's pace: how long until the next look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pace {
    wait: Duration,
    failed: u32,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            wait: EVERY,
            failed: 0,
        }
    }
}

impl Pace {
    /// The wait before the next look after `seen`, or `None` to stop watching (the reaping took over, or the reads
    /// kept failing).
    pub fn next(&mut self, seen: &Look) -> Option<Duration> {
        match seen {
            Look::Here => {
                *self = Self::default();
                Some(EVERY)
            }
            Look::Elsewhere(_) => {
                self.failed = 0;
                self.wait = self.wait.saturating_mul(2).min(SLOWEST);
                Some(self.wait)
            }
            Look::Failed(_) => {
                self.failed = self.failed.saturating_add(1);
                (self.failed < FAILED_READS).then_some(self.wait)
            }
            Look::Trashed(_) => None,
        }
    }
}

/// Starts the watch for the login item `label`; `reap` runs once the app is in the Trash (with the identity of the
/// app's executable at the start), and the process exits 0 after it. Nothing starts for a program outside an app bundle
/// (a developer's build); a failed first read is logged and starts nothing.
pub fn watch_for_trash(label: &'static str, reap: fn(&Plan, When, Option<Identity>)) {
    let start = match own_path::current() {
        Ok(path) => path,
        Err(why) => {
            super::note(label, &format!("watch not started: {why}"));
            return;
        }
    };
    let Some(app) = app_of(&start) else {
        return;
    };
    let started_from = Identity::of(&app.join(APP_EXECUTABLE));
    let spawned = std::thread::Builder::new()
        .name("vulpine-trash-watch".into())
        .spawn(move || {
            let mut pace = Pace::default();
            let mut wait = EVERY;
            loop {
                std::thread::sleep(wait);
                let seen = look(&app, own_path::current());
                match &seen {
                    Look::Trashed(trashed) => {
                        reap(
                            &Plan::for_app(label, trashed.clone()),
                            When::Dragged,
                            started_from,
                        );
                        std::process::exit(0);
                    }
                    Look::Failed(why) => super::note(label, &format!("watch read failed: {why}")),
                    Look::Here | Look::Elsewhere(_) => {}
                }
                match pace.next(&seen) {
                    Some(next) => wait = next,
                    None => {
                        super::note(
                            label,
                            &format!("watch stopped after {FAILED_READS} failed reads"),
                        );
                        return;
                    }
                }
            }
        });
    if let Err(error) = spawned {
        super::note(label, &format!("watch not started: {error}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = "/Applications/Vulpine Gateway.app";

    #[test]
    fn the_bundle_of_a_helper_is_its_outermost_app() {
        assert_eq!(
            app_of(Path::new(
                "/Applications/Vulpine Gateway.app/Contents/Helpers/vulpine-gateway"
            )),
            Some(PathBuf::from(APP))
        );
        assert_eq!(
            app_of(Path::new(
                "/A/Outer.app/Contents/Helpers/Inner.app/Contents/MacOS/x"
            )),
            Some(PathBuf::from("/A/Outer.app"))
        );
        assert_eq!(
            app_of(Path::new("/Users/x/vulpine/target/release/vulpine-gateway")),
            None
        );
    }

    /// The jobs run and a person drags the app to the Trash (Finder may rename it there).
    #[test]
    fn a_look_tells_here_the_trash_elsewhere_and_a_failed_read_apart() {
        let app = Path::new(APP);
        let exe = |p: &str| Ok(PathBuf::from(p));
        assert_eq!(
            look(
                app,
                exe("/Applications/Vulpine Gateway.app/Contents/Helpers/vulpine-reach")
            ),
            Look::Here
        );
        assert_eq!(
            look(
                app,
                exe("/Users/x/.Trash/Vulpine Gateway 17.app/Contents/Helpers/vulpine-reach")
            ),
            Look::Trashed(PathBuf::from("/Users/x/.Trash/Vulpine Gateway 17.app"))
        );
        assert_eq!(
            look(
                app,
                exe("/Users/x/Desktop/Vulpine Gateway.app/Contents/Helpers/vulpine-reach")
            ),
            Look::Elsewhere(PathBuf::from(
                "/Users/x/Desktop/Vulpine Gateway.app/Contents/Helpers/vulpine-reach"
            ))
        );
        assert_eq!(look(app, Err("gone".into())), Look::Failed("gone".into()));
    }

    #[test]
    fn the_pace_backs_off_elsewhere_and_stops_after_failed_reads() {
        let mut pace = Pace::default();
        let elsewhere = Look::Elsewhere(PathBuf::from("/x"));
        let waits: Vec<Duration> = (0..9).map(|_| pace.next(&elsewhere).unwrap()).collect();
        assert_eq!(waits[0], EVERY * 2);
        assert!(waits.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(*waits.last().unwrap(), SLOWEST);
        assert_eq!(
            pace.next(&Look::Here),
            Some(EVERY),
            "back home: the usual pace"
        );
        let failed = Look::Failed("ejected".into());
        assert!(pace.next(&failed).is_some());
        assert!(pace.next(&failed).is_some());
        assert_eq!(
            pace.next(&failed),
            None,
            "the third failed read in a row ends it"
        );
        assert_eq!(
            Pace::default().next(&Look::Trashed(PathBuf::from("/t"))),
            None
        );
    }
}
