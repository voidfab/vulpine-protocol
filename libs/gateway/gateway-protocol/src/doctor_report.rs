//! `vulpine-voice-gateway doctor --json` as a typed report, so Vulpine
//! Gateway.app's first-run window (admin_core's doctor client) decodes the rows instead of scraping text.
//!
//! The JSON the doctor printed before decodes unchanged: `{ok, missing, wrong, note, checks: [{name, status,
//! detail, fix}]}`. This type adds fields only: `profile` on the report, and on each row `family` (the group the window
//! shows it under), `words` (one plain sentence for a person), `action` (a closed set of fixes the app may run without
//! asking, or `none`) and `depends_on` (the rows that must turn green first). Every added field has a serde default,
//! so an older doctor's report decodes too.
//!
//! What an action may do is closed on purpose (design):
//! open a settings pane, run a named safe fix, fetch named models, or nothing. Nothing that writes config, touches a
//! secret or deletes is ever a one-click fix; such a row carries `words` and the free-text `fix` only. No field ever
//! carries a secret value: the doctor names files, keys and providers, never what is in them.

use serde::{Deserialize, Serialize};

/// The report's version (bumped only when a field changes meaning; adding a field keeps it).
pub const DOCTOR_REPORT_VERSION: u32 = 1;

/// One row's verdict. `MISSING` and `WRONG` fail the doctor; `OK` and `NOTE` never do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum DoctorStatus {
    Ok,
    Missing,
    Wrong,
    /// Worth knowing, not a fault (a guest under the 16 GB target, the fleet-only docs site off the fleet).
    Note,
}

impl DoctorStatus {
    /// The word the text report prints (`OK`, `MISSING`, `WRONG`, `NOTE`).
    pub fn word(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::Missing => "MISSING",
            Self::Wrong => "WRONG",
            Self::Note => "NOTE",
        }
    }

    /// `MISSING` and `WRONG` fail the doctor.
    pub fn fails(self) -> bool {
        matches!(self, Self::Missing | Self::Wrong)
    }
}

/// Who the doctor reports for. `repo` is a developer with the checkout (the terminal runbook); `app` is a person who
/// installed Vulpine Gateway.app and has no checkout, no git and no ffmpeg: the rows only a checkout can satisfy are
/// absent or a `NOTE` there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoctorProfile {
    #[default]
    Repo,
    App,
}

impl DoctorProfile {
    pub fn word(self) -> &'static str {
        match self {
            Self::Repo => "repo",
            Self::App => "app",
        }
    }
}

impl std::str::FromStr for DoctorProfile {
    type Err = String;

    fn from_str(word: &str) -> Result<Self, Self::Err> {
        match word {
            "repo" => Ok(Self::Repo),
            "app" => Ok(Self::App),
            other => Err(format!("unknown doctor profile `{other}` (repo or app)")),
        }
    }
}

/// The group a row is shown under in the first-run window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoctorFamily {
    /// Disk, memory and the commands this Mac has.
    ThisMac,
    /// The gateway's own folders, config, helpers and signature.
    Runtime,
    /// The model files the app downloads after install.
    Models,
    /// The background jobs (launchd agents) and the ports they serve.
    Services,
    /// The deployment secrets (presence only; never a value).
    Secrets,
    /// The macOS permissions vulpine's features ask for.
    Grants,
    /// Pi, its sign-in, its loadouts and tools.
    Brain,
    /// Rows that inform and never block setup.
    #[default]
    WorthKnowing,
}

/// A background job the app may register or start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoctorAgent {
    Gateway,
    Tts,
    Decision,
    WyomingKokoro,
    /// The reach helper (`vulpine-reach serve`), so other devices can pair.
    Reach,
}

/// A pane the app opens: its own settings sections, or the System Settings page a step needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsPane {
    /// The app's Brain section: pi, its path and its sign-in.
    Brain,
    /// The app's Models section: what is downloaded, what is next.
    Models,
    /// The app's Secrets section: which secret files exist (never their values).
    Secrets,
    /// System Settings, General, Login Items: where a background job is approved.
    LoginItems,
    /// System Settings, Privacy & Security.
    Privacy,
    /// System Settings, General, Storage.
    Storage,
}

/// A named fix the app may run without asking: none of them writes config, reads a secret or deletes anything.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "verb", rename_all = "snake_case")]
pub enum SafeFix {
    /// Register the job's LaunchAgent (SMAppService); macOS may ask the person to approve it in Login Items.
    RegisterAgent { agent: DoctorAgent },
    /// Start (kickstart) a registered job.
    StartAgent { agent: DoctorAgent },
    /// Ask macOS for a permission (the system prompt; the person answers it).
    RequestGrant { grant: String },
    /// Open pi's own sign-in (`/login`) in a window the person drives; the app never sees the credential.
    SignInBrain,
    /// Run the doctor again (a row that settles by itself: a key the gateway mints at its first start).
    Rerun,
}

/// What the app may do about a row. `none` means the row's `words` (and the free-text `fix`) are all there is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DoctorAction {
    #[default]
    None,
    OpenSettings {
        pane: SettingsPane,
    },
    RunFix {
        fix: SafeFix,
    },
    /// Download these models (section names of the model pins: `parakeet`, `tts`, `decision`, ...).
    FetchModels {
        ids: Vec<String>,
    },
}

impl DoctorAction {
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }
}

/// One check. `name`, `status`, `detail` and `fix` are the pre- fields, unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorRow {
    pub name: String,
    pub status: DoctorStatus,
    /// Paths, versions, digest prefixes and counts; never a secret value.
    pub detail: String,
    /// The terminal fix line (a command or a step), as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(default)]
    pub family: DoctorFamily,
    /// One plain sentence for a person (no paths, no commands), when the row has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    #[serde(default)]
    pub action: DoctorAction,
    /// Rows that must turn green before this one can: a failing row whose dependency also fails is waiting, not a
    /// second fault ([`DoctorReport::waiting`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<String>,
}

impl DoctorRow {
    pub fn fails(&self) -> bool {
        self.status.fails()
    }
}

/// The whole report: the counts, the profile and the rows, in the doctor's order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorReport {
    pub ok: usize,
    pub missing: usize,
    pub wrong: usize,
    pub note: usize,
    #[serde(default)]
    pub profile: DoctorProfile,
    #[serde(default = "default_version")]
    pub version: u32,
    pub checks: Vec<DoctorRow>,
}

fn default_version() -> u32 {
    DOCTOR_REPORT_VERSION
}

impl DoctorReport {
    /// The report over `checks`, with the counts taken from them.
    pub fn new(profile: DoctorProfile, checks: Vec<DoctorRow>) -> Self {
        let count = |status: DoctorStatus| checks.iter().filter(|c| c.status == status).count();
        Self {
            ok: count(DoctorStatus::Ok),
            missing: count(DoctorStatus::Missing),
            wrong: count(DoctorStatus::Wrong),
            note: count(DoctorStatus::Note),
            profile,
            version: DOCTOR_REPORT_VERSION,
            checks,
        }
    }

    pub fn row(&self, name: &str) -> Option<&DoctorRow> {
        self.checks.iter().find(|c| c.name == name)
    }

    /// No `MISSING` and no `WRONG` row: the first half of setup's done test (the other is a returned turn).
    pub fn is_clean(&self) -> bool {
        !self.checks.iter().any(DoctorRow::fails)
    }

    /// A failing row one of whose `depends_on` rows also fails: the window shows it as waiting, not red.
    pub fn waiting(&self, row: &DoctorRow) -> bool {
        row.fails()
            && row
                .depends_on
                .iter()
                .any(|name| self.row(name).is_some_and(DoctorRow::fails))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, status: DoctorStatus) -> DoctorRow {
        DoctorRow {
            name: name.to_string(),
            status,
            detail: "d".to_string(),
            fix: None,
            family: DoctorFamily::Services,
            words: None,
            action: DoctorAction::None,
            depends_on: Vec::new(),
        }
    }

    #[test]
    fn doctor_report_round_trips_every_action_and_keeps_the_pre_ip2_fields() {
        let mut gateway = row("launchd:gateway", DoctorStatus::Missing);
        gateway.fix = Some("just bootstrap --load".to_string());
        gateway.words = Some("The gateway is not registered to start yet.".to_string());
        gateway.action = DoctorAction::RunFix {
            fix: SafeFix::RegisterAgent {
                agent: DoctorAgent::Gateway,
            },
        };
        let mut port = row("port:gateway", DoctorStatus::Missing);
        port.depends_on = vec!["launchd:gateway".to_string()];
        port.action = DoctorAction::RunFix {
            fix: SafeFix::StartAgent {
                agent: DoctorAgent::Gateway,
            },
        };
        let mut model = row("model:parakeet-coreml", DoctorStatus::Missing);
        model.family = DoctorFamily::Models;
        model.action = DoctorAction::FetchModels {
            ids: vec!["parakeet".to_string()],
        };
        let mut brain = row("brain:provider", DoctorStatus::Missing);
        brain.action = DoctorAction::RunFix {
            fix: SafeFix::SignInBrain,
        };
        let mut grant = row("grants:access", DoctorStatus::Note);
        grant.action = DoctorAction::RunFix {
            fix: SafeFix::RequestGrant {
                grant: "calendar".to_string(),
            },
        };
        let mut disk = row("disk:home", DoctorStatus::Wrong);
        disk.action = DoctorAction::OpenSettings {
            pane: SettingsPane::Storage,
        };
        let mut key = row("secret:VULPINE_APPROVAL_KEY_FILE", DoctorStatus::Missing);
        key.action = DoctorAction::RunFix {
            fix: SafeFix::Rerun,
        };
        let report = DoctorReport::new(
            DoctorProfile::App,
            vec![
                gateway,
                port,
                model,
                brain,
                grant,
                disk,
                key,
                row("xdg:state", DoctorStatus::Ok),
            ],
        );
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(
            (
                json["ok"].as_u64(),
                json["missing"].as_u64(),
                json["wrong"].as_u64(),
                json["note"].as_u64()
            ),
            (Some(1), Some(5), Some(1), Some(1))
        );
        assert_eq!(json["profile"], "app");
        let first = &json["checks"][0];
        for field in ["name", "status", "detail", "fix"] {
            assert!(first.get(field).is_some(), "{first}");
        }
        assert_eq!(first["status"], "MISSING");
        assert_eq!(first["action"]["kind"], "run_fix");
        assert_eq!(first["action"]["fix"]["verb"], "register_agent");
        assert_eq!(first["action"]["fix"]["agent"], "gateway");
        assert_eq!(json["checks"][2]["action"]["ids"][0], "parakeet");
        assert_eq!(json["checks"][7]["action"]["kind"], "none");
        assert!(json["checks"][7].get("depends_on").is_none());
        let back: DoctorReport = serde_json::from_value(json).unwrap();
        assert_eq!(back, report);
        assert!(!back.is_clean());
        assert!(back.waiting(back.row("port:gateway").unwrap()));
        assert!(!back.waiting(back.row("launchd:gateway").unwrap()));
    }

    #[test]
    fn doctor_report_decodes_the_json_a_pre_ip2_doctor_printed() {
        let old = r#"{"ok":1,"missing":1,"wrong":0,"note":0,"checks":[
            {"name":"checkout","status":"OK","detail":"/x"},
            {"name":"command:git","status":"MISSING","detail":"not on PATH","fix":"xcode-select --install"}]}"#;
        let report: DoctorReport = serde_json::from_str(old).unwrap();
        assert_eq!(report.profile, DoctorProfile::Repo);
        assert_eq!(report.version, DOCTOR_REPORT_VERSION);
        let git = report.row("command:git").unwrap();
        assert_eq!(git.status, DoctorStatus::Missing);
        assert_eq!(git.action, DoctorAction::None);
        assert_eq!(git.family, DoctorFamily::WorthKnowing);
        assert!(git.depends_on.is_empty() && git.words.is_none());
        assert!(!report.is_clean());
    }

    #[test]
    fn doctor_profile_reads_its_two_words_only() {
        assert_eq!("app".parse::<DoctorProfile>(), Ok(DoctorProfile::App));
        assert_eq!("repo".parse::<DoctorProfile>(), Ok(DoctorProfile::Repo));
        assert!("bundle".parse::<DoctorProfile>().is_err());
        assert_eq!(DoctorProfile::App.word(), "app");
    }
}
