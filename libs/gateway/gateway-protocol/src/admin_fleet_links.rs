//! (epic): the link matrix from the gateway host's side, a shadow card on the
//! Admin's Fleet panel. The gateway runs `fleetctl links --json` beside its other local facts (every minute); each
//! peer is a fleet label with its state from this side (`ok`, `degraded`, `severed`, `unknown`), the best path that
//! answered and every path's answer (`reverse`, `lan` by the default route with its egress interface, `lan` bound to
//! one interface); `edge` is the Cloudflare tunnel's edge state (cloudflared's `ha_connections` gauge per metrics
//! port). Fleet labels and interface names only, never an address. Shadow: nothing alerts on it yet.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// The most peers, paths per peer and edge rows one matrix carries.
pub const LINK_PEERS_MAX: usize = 32;
pub const LINK_PATHS_MAX: usize = 12;
pub const LINK_EDGE_MAX: usize = 8;
/// Highest 0-based answering-address index carried on a path (matches `CENSUS_TARGETS_MAX`).
pub const LINK_ADDR_INDEX_MAX: u8 = 15;
/// A peer's state from the gateway's side.
pub const LINK_STATES: [&str; 4] = ["ok", "degraded", "severed", "unknown"];
/// The path kinds a row names (`lan`, `reverse`, `cf`; adds `overlay`).
pub const LINK_PATH_KINDS: [&str; 4] = ["lan", "reverse", "cf", "overlay"];
/// `link_sample` v1's closed `err` set.
pub const LINK_ERRS: [&str; 7] = [
    "timeout",
    "refused",
    "host_unreach",
    "no_route",
    "dns",
    "no_banner",
    "not_configured",
];

/// The matrix as the gateway last read it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminLinkMatrix {
    /// When the last census finished (or failed).
    pub probed_at_ms: AdminDecimalU64,
    /// The fleet label of the host the census ran on (the gateway's).
    pub from: String,
    /// Why the last run gave no matrix (`timeout`, `spawn_failed`, `no_census`, `unparsable`, `no_adapter`); the
    /// rows are the last good run's then.
    pub error: Option<String>,
    pub peers: Vec<AdminLinkPeer>,
    /// The `cf` path's edge state, one row per cloudflared metrics port.
    pub edge: Vec<AdminLinkPath>,
    /// (`warp_home.py verify` as a census row): Cloudflare WARP on the census host. Absent
    /// when WARP is not there and captured nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub warp: Option<AdminLinkWarp>,
    /// `on` when a confirmed severed (or back, flapping, long-degraded) peer is told through
    /// notify, `off` when `[fleet] link_alerts` is off. Absent from a gateway older than the alerts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub alerts: Option<String>,
    /// When the gateway host last woke from sleep (its wall clock ran ahead of its
    /// monotonic one); the census ran again at once then. Absent when it has not slept since start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub woke_at_ms: Option<AdminDecimalU64>,
}

/// A link's health over censuses (`fleet_link_health`), one step at a time: `up`;
/// `suspect` (failing, inside its tier's deadline); `down` (failing past it; back `up` after two answering censuses);
/// `waking` (the first failing census after the gateway host woke from sleep: not counted against the deadline).
pub const LINK_HEALTHS: [&str; 4] = ["up", "suspect", "down", "waking"];

/// (the helper probe): another fleet host's census answer for a peer the gateway cannot
/// reach, so a host that is down is told apart from the gateway's own link to it being severed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminLinkHelper {
    /// The helper's fleet label.
    pub from: String,
    /// The helper reached the peer on some path: the gateway's link is severed, not the host.
    pub reaches: bool,
    /// When the helper's census answered.
    pub at_ms: AdminDecimalU64,
}

/// Cloudflare WARP as the census host sees it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminLinkWarp {
    /// WARP's tunnel is up on this host (a LAN path was bound to it).
    pub present: bool,
    /// The peers whose LAN address WARP captured: their default route left through WARP's tunnel.
    pub captured: Vec<String>,
    /// WARP captured the overlay's range (an overlay path left through WARP's tunnel, not tailscaled's).
    pub overlay_captured: bool,
}

/// One peer from the gateway's side.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminLinkPeer {
    /// The peer's fleet label.
    pub to: String,
    /// `ok` (its first path answered), `degraded` (another did), `severed` (none did) or `unknown` (no sample).
    pub state: String,
    /// The first path that answered (`reverse`, `lan`, `lan:<iface>`).
    pub best: Option<String>,
    /// Every path's answer, in preference order.
    pub paths: Vec<AdminLinkPath>,
    /// The link's health over censuses ([`LINK_HEALTHS`]). Absent from an older gateway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub health: Option<String>,
    /// When `health` last changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub health_since_ms: Option<AdminDecimalU64>,
    /// The last census in which some path to the peer answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_ok_ms: Option<AdminDecimalU64>,
    /// While the peer is severed: another host's answer for it (the helper probe).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub helper: Option<AdminLinkHelper>,
}

/// One path's answer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminLinkPath {
    /// `overlay`, `reverse`, `lan` or `cf`.
    pub path: String,
    /// The interface (`en0`, `warp`), `default` for the unbound LAN route, `metrics:<port>` on `cf`.
    pub iface: Option<String>,
    pub ok: bool,
    /// The TCP connect's milliseconds when it answered.
    pub rtt_ms: Option<f64>,
    /// The closed failure word ([`LINK_ERRS`]) when it did not.
    pub err: Option<String>,
    /// On the unbound LAN route and the overlay: the interface the kernel sent it through (`warp` when Cloudflare
    /// WARP captured the address, `tailscale` for tailscaled's tunnel). Absent elsewhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub egress: Option<String>,
    /// On the overlay path, `direct` or `relay` (one `tailscale ping`). Absent elsewhere and when
    /// no pong came.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub via: Option<String>,
    /// When a peer declares several addresses and this path answered, the 0-based index of the
    /// address that answered (never the address itself), so stale manifest addresses are visible. Absent when the peer
    /// has at most one address or the path did not answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub addr_index: Option<u8>,
}

/// An overlay path's `via`.
pub const LINK_VIAS: [&str; 2] = ["direct", "relay"];

/// A fleet label or an interface word: letters, digits, `.`, `_`, `-`, `:`, at most 32 bytes.
fn word_ok(word: &str) -> bool {
    !word.is_empty()
        && word.len() <= 32
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':'))
}

fn path_ok(path: &AdminLinkPath) -> bool {
    LINK_PATH_KINDS.contains(&path.path.as_str())
        && path.iface.as_deref().is_none_or(word_ok)
        && path.egress.as_deref().is_none_or(word_ok)
        && path.err.as_deref().is_none_or(|e| LINK_ERRS.contains(&e))
        && path.via.as_deref().is_none_or(|v| LINK_VIAS.contains(&v))
        && path
            .addr_index
            .is_none_or(|idx| path.ok && idx <= LINK_ADDR_INDEX_MAX)
        && path
            .rtt_ms
            .is_none_or(|ms| ms.is_finite() && (0.0..=60_000.0).contains(&ms))
}

/// The Admin's bound on a matrix: bounded rows, the closed words, labels and interface names only.
pub fn link_matrix_ok(matrix: &AdminLinkMatrix) -> bool {
    word_ok(&matrix.from)
        && matrix.error.as_deref().is_none_or(|e| e.len() <= 32)
        && matrix.peers.len() <= LINK_PEERS_MAX
        && matrix.edge.len() <= LINK_EDGE_MAX
        && matrix.edge.iter().all(path_ok)
        && matrix
            .alerts
            .as_deref()
            .is_none_or(|a| a == "on" || a == "off")
        && matrix.warp.as_ref().is_none_or(|w| {
            w.captured.len() <= LINK_PEERS_MAX && w.captured.iter().all(|c| word_ok(c))
        })
        && matrix.peers.iter().all(|peer| {
            word_ok(&peer.to)
                && LINK_STATES.contains(&peer.state.as_str())
                && peer.best.as_deref().is_none_or(word_ok)
                && peer
                    .health
                    .as_deref()
                    .is_none_or(|h| LINK_HEALTHS.contains(&h))
                && peer.helper.as_ref().is_none_or(|h| word_ok(&h.from))
                && peer.paths.len() <= LINK_PATHS_MAX
                && peer.paths.iter().all(path_ok)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(path: &str, iface: Option<&str>, ok: bool) -> AdminLinkPath {
        AdminLinkPath {
            path: path.into(),
            iface: iface.map(Into::into),
            ok,
            rtt_ms: ok.then_some(2.5),
            err: (!ok).then(|| "timeout".into()),
            egress: None,
            via: None,
            addr_index: None,
        }
    }

    fn matrix() -> AdminLinkMatrix {
        AdminLinkMatrix {
            probed_at_ms: 1u64.into(),
            from: "hub1".into(),
            error: None,
            peers: vec![AdminLinkPeer {
                to: "laptop".into(),
                state: "degraded".into(),
                best: Some("lan:en1".into()),
                paths: vec![
                    path("lan", Some("default"), false),
                    path("lan", Some("en1"), true),
                ],
                health: None,
                health_since_ms: None,
                last_ok_ms: None,
                helper: None,
            }],
            edge: vec![path("cf", Some("metrics:20241"), true)],
            warp: None,
            alerts: None,
            woke_at_ms: None,
        }
    }

    #[test]
    fn health_and_the_helper_are_closed_and_optional_on_the_wire() {
        let mut m = matrix();
        let wire = serde_json::to_value(&m).unwrap();
        for absent in [
            "/woke_at_ms",
            "/peers/0/health",
            "/peers/0/health_since_ms",
            "/peers/0/last_ok_ms",
            "/peers/0/helper",
        ] {
            assert!(wire.pointer(absent).is_none(), "{absent}");
        }
        m.woke_at_ms = Some(9u64.into());
        m.peers[0].health = Some("suspect".into());
        m.peers[0].health_since_ms = Some(5u64.into());
        m.peers[0].last_ok_ms = Some(4u64.into());
        m.peers[0].helper = Some(AdminLinkHelper {
            from: "computer".into(),
            reaches: true,
            at_ms: 5u64.into(),
        });
        assert!(link_matrix_ok(&m));
        let wire = serde_json::to_value(&m).unwrap();
        assert_eq!(wire.pointer("/peers/0/helper/from").unwrap(), "computer");
        let back: AdminLinkMatrix = serde_json::from_value(wire).unwrap();
        assert_eq!(back, m);
        let mut odd = m.clone();
        odd.peers[0].health = Some("flapping".into());
        assert!(!link_matrix_ok(&odd));
        let mut odd = m;
        odd.peers[0].helper.as_mut().unwrap().from = "10.20.0.234 computer".into();
        assert!(!link_matrix_ok(&odd));
    }

    #[test]
    fn a_matrix_names_labels_and_closed_words_only() {
        assert!(link_matrix_ok(&matrix()));
        let mut odd = matrix();
        odd.peers[0].state = "flapping".into();
        assert!(!link_matrix_ok(&odd));
        let mut odd = matrix();
        odd.peers[0].paths[0].err = Some("EHOSTUNREACH".into());
        assert!(!link_matrix_ok(&odd));
        let mut odd = matrix();
        odd.peers[0].to = "10.20.0.28 laptop".into();
        assert!(!link_matrix_ok(&odd));
        let mut odd = matrix();
        odd.peers[0].paths[1].rtt_ms = Some(f64::NAN);
        assert!(!link_matrix_ok(&odd));
        let mut odd = matrix();
        odd.peers = (0..=LINK_PEERS_MAX).map(|_| odd.peers[0].clone()).collect();
        assert!(!link_matrix_ok(&odd));
    }

    #[test]
    fn egress_is_on_the_wire_only_when_known() {
        let mut m = matrix();
        let wire = serde_json::to_value(&m).unwrap();
        assert!(wire.pointer("/peers/0/paths/0/egress").is_none());
        m.peers[0].paths[0].egress = Some("warp".into());
        let wire = serde_json::to_value(&m).unwrap();
        assert_eq!(wire.pointer("/peers/0/paths/0/egress").unwrap(), "warp");
        let back: AdminLinkMatrix = serde_json::from_value(wire).unwrap();
        assert_eq!(back, m);
    }

    #[test]
    fn the_overlay_via_warp_and_alerts_are_closed_and_optional_on_the_wire() {
        let mut m = matrix();
        let wire = serde_json::to_value(&m).unwrap();
        for absent in ["/warp", "/alerts", "/peers/0/paths/0/via"] {
            assert!(wire.pointer(absent).is_none(), "{absent}");
        }
        m.peers[0].paths.insert(0, path("overlay", None, true));
        m.peers[0].paths[0].via = Some("relay".into());
        m.warp = Some(AdminLinkWarp {
            present: true,
            captured: vec!["server".into()],
            overlay_captured: false,
        });
        m.alerts = Some("on".into());
        assert!(link_matrix_ok(&m));
        let wire = serde_json::to_value(&m).unwrap();
        assert_eq!(wire.pointer("/peers/0/paths/0/via").unwrap(), "relay");
        assert_eq!(wire.pointer("/warp/captured/0").unwrap(), "server");
        let back: AdminLinkMatrix = serde_json::from_value(wire).unwrap();
        assert_eq!(back, m);
        let mut odd = m.clone();
        odd.peers[0].paths[0].via = Some("DERP(vulpine)".into());
        assert!(!link_matrix_ok(&odd));
        let mut odd = m.clone();
        odd.alerts = Some("loud".into());
        assert!(!link_matrix_ok(&odd));
        let mut odd = m;
        odd.warp.as_mut().unwrap().captured = vec!["10.20.0.44 server".into()];
        assert!(!link_matrix_ok(&odd));
    }

    #[test]
    fn addr_index_is_optional_bounded_and_only_when_ok() {
        let mut m = matrix();
        let wire = serde_json::to_value(&m).unwrap();
        assert!(wire.pointer("/peers/0/paths/1/addr_index").is_none());
        m.peers[0].paths[1].addr_index = Some(1);
        assert!(link_matrix_ok(&m));
        let wire = serde_json::to_value(&m).unwrap();
        assert_eq!(wire.pointer("/peers/0/paths/1/addr_index").unwrap(), 1);
        let back: AdminLinkMatrix = serde_json::from_value(wire).unwrap();
        assert_eq!(back, m);
        let mut out_of_range = m.clone();
        out_of_range.peers[0].paths[1].addr_index = Some(LINK_ADDR_INDEX_MAX + 1);
        assert!(!link_matrix_ok(&out_of_range));
        let mut on_failed = m;
        on_failed.peers[0].paths[0].addr_index = Some(0);
        assert!(!link_matrix_ok(&on_failed));
    }
}
