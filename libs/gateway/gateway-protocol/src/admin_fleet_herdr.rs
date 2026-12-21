//! (epic): each declared herdr host's reachability from the gateway host, the Admin
//! Fleet panel's Herdr hosts card. The gateway runs `fleetctl herdr-hosts census --json` beside its other local facts
//! (every minute). Per host: herdr's own machine state on the gateway host (registered or not, reachable, in
//! attention), the brain's ssh reach (which route answered, `lan` or `fallback`, or why none did, in hop words) and
//! the herdr version that answered, and the voice verbs its fleet.json allow list grants. Fleet labels, route kinds
//! and closed words only: never an address, an ssh alias or herdr's own error text.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// The most hosts one census carries, and hops per host.
pub const HERDR_HOSTS_MAX: usize = 32;
pub const HERDR_HOPS_MAX: usize = 4;
/// Herdr's machine state on the gateway host (`saved`: registered, status not read; `not_machine`: the block keeps
/// ssh routes and an allow list but declares no herdr machine).
pub const HERDR_MACHINE_STATES: [&str; 10] = [
    "online",
    "reachable",
    "reconnecting",
    "attention",
    "cached",
    "disabled",
    "saved",
    "unregistered",
    "unknown",
    "not_machine",
];
/// The brain's ssh reach.
pub const HERDR_REACH: [&str; 6] = [
    "lan",
    "fallback",
    "unreachable",
    "no_herdr",
    "no_route",
    "not_probed",
];
/// Why a hop failed (`herdr/hop.ts`).
pub const HERDR_HOP_REASONS: [&str; 6] = [
    "dns_failed",
    "host_unreachable",
    "ssh_refused",
    "ssh_auth",
    "slow",
    "herdr_failed",
];
/// The voice verbs an allow list may grant.
pub const HERDR_ALLOW_VERBS: [&str; 5] = ["read", "start", "prompt", "approve", "focus"];

/// The census as the gateway last read it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHerdrHosts {
    /// When the last census finished (or failed).
    pub probed_at_ms: AdminDecimalU64,
    /// The fleet label of the host the census ran on (the gateway's).
    pub from: String,
    /// Why the last run gave no census (`timeout`, `spawn_failed`, `no_census`, `unparsable`, `no_adapter`); the rows
    /// are the last good run's then.
    pub error: Option<String>,
    pub hosts: Vec<AdminHerdrHost>,
    /// The herdr runtime the gateway speaks now ([`HERDR_BACKENDS`]): `hc` (the default) or
    /// `herdr09` (the rollback switch). Absent from a gateway that predates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub backend: Option<String>,
}

/// The gateway's `[herdr] backend` words.
pub const HERDR_BACKENDS: [&str; 2] = ["hc", "herdr09"];

/// One declared herdr host.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHerdrHost {
    /// The fleet label.
    pub host: String,
    pub role: String,
    /// Declared as a herdr machine (`herdr --machine` reaches it once saved).
    pub machine: bool,
    pub enabled: bool,
    /// The voice verbs its allow list grants.
    pub allow: Vec<String>,
    /// Herdr's own view on the gateway host ([`HERDR_MACHINE_STATES`]).
    pub machine_state: String,
    /// The brain's ssh reach ([`HERDR_REACH`]).
    pub reach: String,
    /// The last hop's failure when no route gave a read ([`HERDR_HOP_REASONS`]).
    pub reason: Option<String>,
    /// The herdr version that answered on the route that did.
    pub herdr_version: Option<String>,
    /// Each route tried, in order.
    pub hops: Vec<AdminHerdrHop>,
    /// herdr-core on that host, under the hc backend only (absent under herdr09).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub hc: Option<AdminHerdrCoreState>,
}

/// herdr-core's states on a host ([`HERDR_CORE_STATES`]): `ok` (the pinned version), `too_old`, `newer`, `saved`
/// (no pin to judge by), `missing` (the last add said hc_missing), `not_saved` (no hc machine yet, no evidence).
pub const HERDR_CORE_STATES: [&str; 6] =
    ["ok", "too_old", "newer", "saved", "missing", "not_saved"];

/// One host's herdr-core, as the census read it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHerdrCoreState {
    pub state: String,
    pub version: Option<String>,
}

/// The install routes: `copy` (same OS and CPU: the gateway host's own hc goes over ssh) or `download` (another
/// platform: hc fetches that version's released build, checked by SHA-256 only).
pub const HERDR_CORE_ROUTES: [&str; 2] = ["copy", "download"];
/// Where an install request stands: `confirm` (nothing changed; a code was minted), `started`, `running`, `idle`.
pub const HERDR_CORE_STAGES: [&str; 4] = ["confirm", "started", "running", "idle"];

/// An Install herdr-core answer: what would happen (or is happening) on one host, and the last result there.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHerdrCoreInstall {
    pub host: String,
    pub stage: String,
    /// The pinned hc version that goes there.
    pub pinned_version: Option<String>,
    /// The pinned build's SHA-256 (the gateway host's own hc, which matched it).
    pub sha256: Option<String>,
    pub route: Option<String>,
    /// The host's platform, as hc names it (`linux-x86_64`).
    pub platform: Option<String>,
    /// The version hc has saved for that machine (too old), when it has one.
    pub saved_version: Option<String>,
    /// The one-time code the confirm sends back (stage `confirm` only).
    pub confirm_code: Option<String>,
    pub expires_at_ms: Option<AdminDecimalU64>,
    /// An install runs for this host now.
    pub running: bool,
    pub last: Option<AdminHerdrCoreInstallResult>,
}

/// How the last install on a host ended.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHerdrCoreInstallResult {
    pub at_ms: AdminDecimalU64,
    pub ok: bool,
    pub route: Option<String>,
    pub installed_version: Option<String>,
    /// Hc's or ssh's closed error kind (`hc_missing`, `needs_login`, `host_key`, `install_failed`, ...).
    pub error_kind: Option<String>,
    /// Why fleetctl refused (`pin_mismatch`, `route_changed`, ...).
    pub refused: Option<String>,
    /// The step a person takes (a terminal is needed).
    pub hint: Option<String>,
}

/// One route's answer: its kind, never its alias.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHerdrHop {
    /// `lan` (the first route) or `fallback`.
    pub kind: String,
    pub ok: bool,
    pub reason: Option<String>,
}

fn word_ok(word: &str) -> bool {
    !word.is_empty()
        && word.len() <= 32
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// A version word: `0.9.5`, `0.10.0-rc1+g1`.
fn version_ok(v: &str) -> bool {
    (1..=32).contains(&v.len())
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
}

fn reason_ok(reason: Option<&str>) -> bool {
    reason.is_none_or(|r| HERDR_HOP_REASONS.contains(&r))
}

/// The Admin's bound on a census: bounded rows, fleet labels, closed words, a version word.
pub fn herdr_hosts_ok(census: &AdminHerdrHosts) -> bool {
    word_ok(&census.from)
        && census.error.as_deref().is_none_or(|e| e.len() <= 32)
        && census
            .backend
            .as_deref()
            .is_none_or(|b| HERDR_BACKENDS.contains(&b))
        && census.hosts.len() <= HERDR_HOSTS_MAX
        && census.hosts.iter().all(|h| {
            word_ok(&h.host)
                && (h.role.is_empty() || word_ok(&h.role))
                && h.allow.len() <= HERDR_ALLOW_VERBS.len()
                && h.allow
                    .iter()
                    .all(|v| HERDR_ALLOW_VERBS.contains(&v.as_str()))
                && HERDR_MACHINE_STATES.contains(&h.machine_state.as_str())
                && HERDR_REACH.contains(&h.reach.as_str())
                && reason_ok(h.reason.as_deref())
                && h.herdr_version.as_deref().is_none_or(version_ok)
                && h.hc.as_ref().is_none_or(|hc| {
                    HERDR_CORE_STATES.contains(&hc.state.as_str())
                        && hc.version.as_deref().is_none_or(version_ok)
                })
                && h.hops.len() <= HERDR_HOPS_MAX
                && h.hops.iter().all(|hop| {
                    matches!(hop.kind.as_str(), "lan" | "fallback")
                        && reason_ok(hop.reason.as_deref())
                })
        })
}

/// The hint fleetctl gives when ssh needs a person (a password, a code, a host key): the only hint text shown.
pub const HERDR_CORE_TERMINAL_HINT: &str =
    "needs a terminal: run just fleet::herdr-machines-apply on the gateway host";

fn hex64(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn platform_ok(p: &str) -> bool {
    matches!(
        p.split_once('-'),
        Some(("macos" | "linux" | "windows", "aarch64" | "x86_64"))
    )
}

/// The Admin's bound on an Install herdr-core answer: a fleet label, closed words, version words, a hash, a
/// one-time code of hex, and the one known hint.
pub fn herdr_core_install_ok(i: &AdminHerdrCoreInstall) -> bool {
    let kind_ok = |k: Option<&str>| {
        k.is_none_or(|k| {
            (1..=32).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        })
    };
    let last_ok = i.last.as_ref().is_none_or(|r| {
        r.route
            .as_deref()
            .is_none_or(|r| HERDR_CORE_ROUTES.contains(&r))
            && r.installed_version.as_deref().is_none_or(version_ok)
            && kind_ok(r.error_kind.as_deref())
            && kind_ok(r.refused.as_deref())
            && r.hint
                .as_deref()
                .is_none_or(|h| h == HERDR_CORE_TERMINAL_HINT)
    });
    word_ok(&i.host)
        && HERDR_CORE_STAGES.contains(&i.stage.as_str())
        && i.pinned_version.as_deref().is_none_or(version_ok)
        && i.saved_version.as_deref().is_none_or(version_ok)
        && i.sha256.as_deref().is_none_or(hex64)
        && i.route
            .as_deref()
            .is_none_or(|r| HERDR_CORE_ROUTES.contains(&r))
        && i.platform.as_deref().is_none_or(platform_ok)
        && i.confirm_code.as_deref().is_none_or(|c| {
            (16..=64).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_hexdigit())
        })
        && last_ok
}

#[cfg(test)]
mod tests {
    use super::*;

    fn census() -> AdminHerdrHosts {
        AdminHerdrHosts {
            probed_at_ms: 1u64.into(),
            from: "hub1".into(),
            error: None,
            hosts: vec![AdminHerdrHost {
                host: "worker1".into(),
                role: "compute".into(),
                machine: true,
                enabled: true,
                allow: vec!["read".into(), "start".into()],
                machine_state: "unregistered".into(),
                reach: "fallback".into(),
                reason: None,
                herdr_version: Some("0.9.5".into()),
                hc: Some(AdminHerdrCoreState {
                    state: "too_old".into(),
                    version: Some("0.1.14".into()),
                }),
                hops: vec![
                    AdminHerdrHop {
                        kind: "lan".into(),
                        ok: false,
                        reason: Some("host_unreachable".into()),
                    },
                    AdminHerdrHop {
                        kind: "fallback".into(),
                        ok: true,
                        reason: None,
                    },
                ],
            }],
            backend: Some("hc".into()),
        }
    }

    #[test]
    fn a_census_names_labels_and_closed_words_only() {
        assert!(herdr_hosts_ok(&census()));
        let refused: [fn(&mut AdminHerdrHosts); 10] = [
            |c| c.backend = Some("herdr 0.9.5 on mini".into()),
            |c| c.hosts[0].hc.as_mut().unwrap().state = "broken".into(),
            |c| c.hosts[0].hc.as_mut().unwrap().version = Some("0.1.14 at 10.20.0.5".into()),
            |c| c.hosts[0].host = "10.20.0.5 mbp".into(),
            |c| c.hosts[0].machine_state = "flapping".into(),
            |c| c.hosts[0].reach = "maybe".into(),
            |c| c.hosts[0].reason = Some("ssh: connect to host".into()),
            |c| c.hosts[0].allow.push("close".into()),
            |c| c.hosts[0].hops[0].kind = "vulpine-worker1".into(),
            |c| c.hosts = (0..=HERDR_HOSTS_MAX).map(|_| c.hosts[0].clone()).collect(),
        ];
        for (n, spoil) in refused.iter().enumerate() {
            let mut c = census();
            spoil(&mut c);
            assert!(!herdr_hosts_ok(&c), "case {n} should be refused");
        }
    }
}
