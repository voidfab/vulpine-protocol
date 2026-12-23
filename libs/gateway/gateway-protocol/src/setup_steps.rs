//! The steps of Vulpine Gateway.app's setup and the doctor rows each one turns
//! green, as ONE list. The setup engine (`admin_core::setup`) walks [`SETUP_STEPS`] in order; the doctor
//! (`vulpine-voice-gateway doctor --profile app`) reports rows; a gateway test holds the two equal: every row the app
//! doctor reports is claimed by exactly one step or named in [`ROWS_OUTSIDE_SETUP`] with its reason, and every name
//! here is a row the doctor can report. A new doctor row therefore fails that test until a step claims it.
//!
//! A row name ending in `*` matches every row with that prefix (`config:path:*`). Library-shaped: names and words
//! only, no I/O.

use serde::{Deserialize, Serialize};

/// One core step of the setup, in the order the engine runs them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupStepId {
    /// Apple silicon, macOS, memory, disk and the two ports: read, never changed.
    ThisMac,
    /// The vulpine state, config and cache roots and `gateway.toml` from the bundled skeleton.
    Folders,
    /// `gateway.env`, written from `vulpine-env.toml`'s typed rows.
    Environment,
    /// The required speech and voice models (`vulpine models fetch --requires required`).
    Models,
    /// The gateway's LaunchAgent, registered from the bundle (`SMAppService`) and approved in Login Items.
    GatewayService,
    /// The TTS server's LaunchAgent, from its engine pack.
    VoiceServer,
    /// The macOS grants, one card at a time (`vulpine_onboarding`).
    Permissions,
    /// Pi, the brain's runtime, at its pinned version, installed only after the person says yes.
    Pi,
    /// A model provider signed in to Pi (the person's own account).
    BrainSignIn,
    /// Reach on and its helper started, so another device can pair (the Admin's Reach page is
    /// the off switch).
    Reach,
    /// The doctor reads clean.
    Checks,
}

/// Who finishes a step once the engine has done its part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepHands {
    /// The app does all of it.
    None,
    /// macOS asks the person (a Login Items switch, a privacy prompt).
    MacOs,
    /// The person answers in the window first (a consent press).
    Consent,
    /// The person signs in to their own account.
    Account,
}

/// One step: its id, its rail title, its plain line, the doctor rows it turns green and whose hands finish it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetupStepSpec {
    pub id: SetupStepId,
    pub title: &'static str,
    pub lead: &'static str,
    pub rows: &'static [&'static str],
    pub hands: StepHands,
}

/// The core, in order. The engine runs them top to bottom; [`SetupStepId::Checks`] claims no row of its own (it reads
/// them all).
pub const SETUP_STEPS: &[SetupStepSpec] = &[
    SetupStepSpec {
        id: SetupStepId::ThisMac,
        title: "This Mac",
        lead: "Apple silicon, enough memory and disk, and the gateway's two ports free.",
        rows: &["disk:home", "memory:total", "memory:available"],
        hands: StepHands::None,
    },
    SetupStepSpec {
        id: SetupStepId::Folders,
        title: "Folders and settings",
        lead: "The gateway's folders and its settings file, written once and never overwritten.",
        rows: &[
            "xdg:state",
            "xdg:config",
            "config:state",
            "config:dir",
            "config:key:*",
            "config:file:*",
            "config:path:*",
        ],
        hands: StepHands::None,
    },
    SetupStepSpec {
        id: SetupStepId::Environment,
        title: "Gateway environment",
        lead: "The gateway's environment file, from the typed list of what it reads.",
        rows: &["runtime:qwen-uv", "secret-files", "secret-files:plist"],
        hands: StepHands::None,
    },
    SetupStepSpec {
        id: SetupStepId::Models,
        title: "Speech and voice models",
        lead: "About 1.3 GB. Speech recognition (0.6 GB) downloads the first time you speak. Downloads resume where they stopped and keep going if you close the window.",
        // `model:parakeet-coreml` stays claimed here: setup does not download it, the doctor notes it.
        rows: &[
            "model:parakeet-coreml",
            "model:phonon-tts",
            "model:tts-talker",
            "model:tts-codec",
            "model:daf-weights",
        ],
        hands: StepHands::None,
    },
    SetupStepSpec {
        id: SetupStepId::GatewayService,
        title: "Gateway service",
        lead: "The gateway runs in the background and starts at login once you turn it on in Login Items.",
        rows: &[
            "launchd:gateway",
            "port:gateway",
            "gateway:signature",
            "secret:VULPINE_APPROVAL_KEY_FILE",
            "runtime:*",
        ],
        hands: StepHands::MacOs,
    },
    SetupStepSpec {
        id: SetupStepId::VoiceServer,
        title: "Voice server",
        lead: "The voice server speaks the replies. It runs beside the gateway, turned on the same way.",
        rows: &["launchd:tts", "port:tts"],
        hands: StepHands::MacOs,
    },
    SetupStepSpec {
        id: SetupStepId::Permissions,
        title: "Permissions",
        lead: "One permission at a time. Optional ones can be skipped and turned on later.",
        rows: &["grants:*"],
        hands: StepHands::MacOs,
    },
    SetupStepSpec {
        id: SetupStepId::Pi,
        title: "Pi",
        lead: "The brain runs on Pi. Setup installs the pinned version once you say yes.",
        rows: &["command:pi", "panes:extensions*", "tool-door:runtime"],
        hands: StepHands::Consent,
    },
    SetupStepSpec {
        id: SetupStepId::BrainSignIn,
        title: "Sign in",
        lead: "Pi needs one model provider. You sign in with your own account; the app never sees the key.",
        rows: &["brain:provider"],
        hands: StepHands::Account,
    },
    SetupStepSpec {
        id: SetupStepId::Reach,
        title: "Reach",
        lead: "Lets your phone and your other Macs pair with this gateway. The Admin's Reach page turns it off.",
        rows: &["reach:*"],
        hands: StepHands::MacOs,
    },
    SetupStepSpec {
        id: SetupStepId::Checks,
        title: "Checks",
        lead: "Every check turns green as the pieces arrive. Gray rows are worth knowing, never a fault.",
        rows: &[],
        hands: StepHands::None,
    },
];

/// Rows the app doctor reports that no core step owns, each with why. They are NOTE rows on a fresh app install, or
/// belong to an expansion the person adds later.
pub const ROWS_OUTSIDE_SETUP: &[(&str, &str)] = &[
    (
        "command:ffmpeg",
        "the gateway spawns no ffmpeg; a NOTE under the app profile",
    ),
    (
        "command:python3",
        "each Python helper a config turns on has its own row",
    ),
    ("launchd:docs", "the docs site runs on the fleet only"),
    (
        "launchd:background-jobs",
        "background LaunchAgents checked for repo checkouts and respawn loops",
    ),
    (
        "gateway:owner-store",
        "the gateway's owner store, read once it has run; a NOTE at 80 %, nothing for setup to do",
    ),
    ("port:docs", "the docs site runs on the fleet only"),
    (
        "wyoming:kokoro",
        "the Wyoming fallback voice is an expansion",
    ),
    (
        "model:decision",
        "the decision model is a shadow, off by default",
    ),
    (
        "secret:*",
        "the optional secrets belong to the expansion that needs them",
    ),
    (
        "helper:*",
        "a house adapter's helper, added as an expansion",
    ),
    (
        "network:*",
        "the link traffic leaves by and the providers' connection times; a NOTE, nothing setup can change",
    ),
    ("herdr*", "the herdr ops expansion"),
    ("loadout*", "the brain's loadouts, read once Pi runs"),
    ("room*", "the room speakers expansion"),
];

/// Whether `pattern` (a name, or a prefix ending in `*`) matches the row `name`.
pub fn row_matches(pattern: &str, name: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => name.starts_with(prefix),
        None => pattern == name,
    }
}

/// The step that claims the row `name`, if one does. Exact names win over prefixes, so `secret:VULPINE_APPROVAL_KEY_FILE`
/// belongs to the gateway service, not to the optional `secret:*`.
pub fn step_for_row(name: &str) -> Option<SetupStepId> {
    let exact = SETUP_STEPS
        .iter()
        .find(|spec| spec.rows.contains(&name))
        .map(|spec| spec.id);
    exact.or_else(|| {
        SETUP_STEPS
            .iter()
            .find(|spec| spec.rows.iter().any(|pattern| row_matches(pattern, name)))
            .map(|spec| spec.id)
    })
}

/// Whether the row `name` is one setup deliberately leaves alone ([`ROWS_OUTSIDE_SETUP`]) and no step claims.
pub fn outside_setup(name: &str) -> bool {
    step_for_row(name).is_none()
        && ROWS_OUTSIDE_SETUP
            .iter()
            .any(|(pattern, _)| row_matches(pattern, name))
}

/// The hardpoint the quick install binds for `tts`.
pub const QUICK_TTS_HARDPOINT: &str = "xn-ptts";
/// The group holding Phonon's pinned files (fetched at the gateway's first run).
pub const QUICK_TTS_GROUP: &str = "xn-ptts-phonon";
/// Where the group lands under the home folder: `vulpine models fetch`'s default root, one folder per group.
pub const QUICK_TTS_DIR: &str = "Library/Application Support/Vulpine/models/xn-ptts-phonon";
/// The group's files, as the manifest pins them (a test reads the manifest and compares).
pub const QUICK_TTS_FILES: [&str; 4] = [
    "model.q8.gguf",
    "default-voice.safetensors",
    "config.json",
    "tokenizer.json",
];

/// What the quick-install profile does with the `tts` slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickTts {
    /// The host binds no `tts` hardpoint: bind this one. `voice: None` is the server's own stock voice.
    Pick {
        hardpoint: &'static str,
        voice: Option<&'static str>,
    },
    /// The host already binds a `tts` hardpoint (and maybe a voice): the profile leaves both as they are.
    Keep,
    /// The host binds none and no xn-ptts server answers here (vulpine does not install it): the profile leaves TTS on
    /// its default, so a fresh install is never left without a voice.
    NoServer,
}

/// Where the xn-ptts server listens (its Wyoming address, the brain's catalog).
pub const QUICK_TTS_ADDR: &str = "127.0.0.1:10220";

/// The quick-install profile's `tts` choice for a host whose `[hardpoints] tts` is `bound` and whose xn-ptts server
/// `server_answers` (a Wyoming `describe` answered with `info` at [`QUICK_TTS_ADDR`]). xn-ptts is picked only when its
/// server is there: it is not bundled, so a pick without one would leave a friend with no voice. The operator's own
/// voice is private and never a pick.
pub fn quick_install_tts(bound: Option<&str>, server_answers: bool) -> QuickTts {
    match bound {
        Some(name) if !name.is_empty() => QuickTts::Keep,
        _ if !server_answers => QuickTts::NoServer,
        _ => QuickTts::Pick {
            hardpoint: QUICK_TTS_HARDPOINT,
            voice: None,
        },
    }
}

/// The spec of `id`.
pub fn spec(id: SetupStepId) -> &'static SetupStepSpec {
    SETUP_STEPS
        .iter()
        .find(|spec| spec.id == id)
        .unwrap_or(&SETUP_STEPS[SETUP_STEPS.len() - 1])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_step_appears_once_in_order_and_ends_at_the_checks() {
        let ids: Vec<SetupStepId> = SETUP_STEPS.iter().map(|spec| spec.id).collect();
        let mut seen = std::collections::HashSet::new();
        assert!(ids.iter().all(|id| seen.insert(*id)), "{ids:?}");
        assert_eq!(ids.first(), Some(&SetupStepId::ThisMac));
        assert_eq!(ids.last(), Some(&SetupStepId::Checks));
        assert_eq!(spec(SetupStepId::Pi).hands, StepHands::Consent);
    }

    #[test]
    fn a_row_is_claimed_by_one_step_and_exact_names_beat_prefixes() {
        assert_eq!(
            step_for_row("config:path:shadow_stt.bundle_dir"),
            Some(SetupStepId::Folders)
        );
        assert_eq!(
            step_for_row("secret:VULPINE_APPROVAL_KEY_FILE"),
            Some(SetupStepId::GatewayService)
        );
        assert_eq!(step_for_row("secret:ESPHOME_NOISE_KEY"), None);
        assert!(outside_setup("secret:ESPHOME_NOISE_KEY"));
        assert!(!outside_setup("command:pi"));
        assert_eq!(
            step_for_row("grants:calendar"),
            Some(SetupStepId::Permissions)
        );
        // No two steps claim the same exact name.
        let mut names = std::collections::HashSet::new();
        for spec in SETUP_STEPS {
            for row in spec.rows {
                assert!(names.insert(*row), "{row} is claimed twice");
            }
        }
    }
    #[test]
    fn the_quick_install_binds_xn_ptts_unless_the_host_binds_a_tts() {
        assert_eq!(
            quick_install_tts(None, true),
            QuickTts::Pick {
                hardpoint: "xn-ptts",
                voice: None
            }
        );
        assert_eq!(
            quick_install_tts(Some(""), true),
            quick_install_tts(None, true)
        );
        assert_eq!(
            quick_install_tts(Some("wyoming-kokoro"), true),
            QuickTts::Keep
        );
        assert_eq!(quick_install_tts(None, false), QuickTts::NoServer);
        assert_eq!(quick_install_tts(Some("x"), false), QuickTts::Keep);
        assert_eq!(step_for_row("model:phonon-tts"), Some(SetupStepId::Models));
    }
}
