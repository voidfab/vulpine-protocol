//! The gateway host's own vulpine launchd jobs, read every minute beside its other local facts
//! (`launchctl list` on the gateway's host, filtered to the station's labels), shown on the Admin's Fleet panel and in
//! `brain_vulpine_report {topic: host}`. A label, whether it runs, and its last exit status; never a path, an argument
//! or an environment.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The most jobs one read keeps.
pub const FLEET_JOBS_MAX: usize = 64;

/// One launchd job of the station's.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminFleetJob {
    /// The job's label (`com.voidfab.vulpine.gateway`).
    pub label: String,
    /// Launchd lists a pid for it now.
    pub running: bool,
    /// The last exit status launchd keeps for it (0 when it never exited badly; a negative number is a signal).
    pub last_exit: i32,
}

/// A label launchd could list for the station: `com.voidfab.` or a `foxline` / `vulpine` / `fox9` word, printable
/// ASCII without spaces, at most 128 characters.
pub fn fleet_job_label_ok(label: &str) -> bool {
    let lowered = label.to_ascii_lowercase();
    !label.is_empty()
        && label.len() <= 128
        && label.chars().all(|c| c.is_ascii_graphic() && c != '/')
        && (lowered.starts_with("com.voidfab.")
            || ["foxline", "vulpine", "fox9"]
                .iter()
                .any(|word| lowered.contains(word)))
}

/// A label the gateway lists: one [`fleet_job_label_ok`] passes, but not an app launch
/// (`application.com.voidfab.vulpine.<n>.<n>`: macOS's row for an opened app, renumbered every launch, not a
/// job). The Admin's bound stays [`fleet_job_label_ok`], so an older gateway's answer that still lists one decodes.
pub fn fleet_job_listed(label: &str) -> bool {
    fleet_job_label_ok(label) && !label.to_ascii_lowercase().starts_with("application.")
}

/// A fleet host's jobs as its probe sent them, kept to the station's listed labels, sorted, one row per label,
/// at most [`FLEET_JOBS_MAX`].
pub fn fleet_jobs_listed(mut jobs: Vec<AdminFleetJob>) -> Vec<AdminFleetJob> {
    jobs.retain(|job| fleet_job_listed(&job.label));
    jobs.sort_by(|a, b| a.label.cmp(&b.label));
    jobs.dedup_by(|a, b| a.label == b.label);
    jobs.truncate(FLEET_JOBS_MAX);
    jobs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_launch_is_not_a_listed_job() {
        assert!(fleet_job_label_ok(
            "application.com.voidfab.vulpine.1234567890.1234567891"
        ));
        assert!(!fleet_job_listed(
            "application.com.voidfab.vulpine.1234567890.1234567891"
        ));
        assert!(fleet_job_listed("com.voidfab.example"));
        let job = |label: &str| AdminFleetJob {
            label: label.into(),
            running: true,
            last_exit: 0,
        };
        let listed = fleet_jobs_listed(vec![
            job("com.voidfab.vulpine.b"),
            job("com.apple.Finder"),
            job("com.voidfab.vulpine.a"),
            job("com.voidfab.vulpine.b"),
            job("Application.com.voidfab.vulpine.gateway.1"),
        ]);
        let labels: Vec<&str> = listed.iter().map(|j| j.label.as_str()).collect();
        assert_eq!(labels, ["com.voidfab.vulpine.a", "com.voidfab.vulpine.b"]);
        assert_eq!(
            fleet_jobs_listed(
                (0..80)
                    .map(|n| job(&format!("com.voidfab.j{n:02}")))
                    .collect()
            )
            .len(),
            FLEET_JOBS_MAX
        );
    }

    #[test]
    fn only_the_stations_labels_pass() {
        assert!(fleet_job_label_ok("com.voidfab.vulpine.gateway"));
        assert!(fleet_job_label_ok("someone.foxline.overlay"));
        assert!(!fleet_job_label_ok("com.apple.Finder"));
        assert!(!fleet_job_label_ok("com.voidfab.a/b"));
        assert!(!fleet_job_label_ok(""));
        assert!(!fleet_job_label_ok(&format!(
            "com.voidfab.{}",
            "x".repeat(128)
        )));
    }
}
