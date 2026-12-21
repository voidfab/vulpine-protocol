//! Pure per-tier link health and one-way link
//! state detector (`link_tick`).
//!
//! - Per-tier deadlines: LAN/Private 12 s handshake / 60 s rx-stale;
//!   Overlay/Public 30 s handshake / 60 s rx-stale; Relay 45 s handshake / 90 s
//!   rx-stale.
//! - One-way detection: when `tx` advances while `rx` stays flat for
//!   `one_way_sweeps` (default 3) consecutive sweeps — or while `rx` has been
//!   flat past `rx_stale` with `tx` advancing — the link enters
//!   [`LinkState::OneWay`] and asks for an immediate probe/rebind.
//! - Resume-from-sleep: a sweep carrying `woke: true` drops the link to
//!   [`LinkState::Unknown`] (if reachable) or [`LinkState::Waking`] (if
//!   failing), requests an immediate probe, and never files an outage incident.

use std::time::Duration;

use crate::PathTier;

pub const DEFAULT_ONE_WAY_SWEEPS: u32 = 3;
pub const DEFAULT_RECOVER_SWEEPS: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkTierDeadlines {
    pub handshake: Duration,
    pub rx_stale: Duration,
}

impl LinkTierDeadlines {
    pub fn for_tier(tier: PathTier) -> Self {
        match tier {
            PathTier::Lan | PathTier::Private => Self {
                handshake: Duration::from_secs(12),
                rx_stale: Duration::from_secs(60),
            },
            PathTier::Overlay | PathTier::Public => Self {
                handshake: Duration::from_secs(30),
                rx_stale: Duration::from_secs(60),
            },
            PathTier::Relay => Self {
                handshake: Duration::from_secs(45),
                rx_stale: Duration::from_secs(90),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkState {
    Unknown,
    Waking,
    Healthy,
    OneWay,
    Degraded,
    Severed,
}

impl LinkState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Waking => "waking",
            Self::Healthy => "healthy",
            Self::OneWay => "one_way",
            Self::Degraded => "degraded",
            Self::Severed => "severed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkPolicy {
    pub one_way_sweeps: u32,
    pub recover_sweeps: u32,
    pub rx_stale_override: Option<Duration>,
    pub fail_deadline_override: Option<Duration>,
}

impl Default for LinkPolicy {
    fn default() -> Self {
        Self {
            one_way_sweeps: DEFAULT_ONE_WAY_SWEEPS,
            recover_sweeps: DEFAULT_RECOVER_SWEEPS,
            rx_stale_override: None,
            fail_deadline_override: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkSample {
    pub now_ms: u64,
    pub tier: PathTier,
    pub reachable: bool,
    pub tx_count: u64,
    pub rx_count: u64,
    pub woke: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LinkTracker {
    pub state: Option<LinkState>,
    pub since_ms: u64,
    pub first_fail_ms: Option<u64>,
    pub last_rx_ms: Option<u64>,
    pub last_tx_count: Option<u64>,
    pub last_rx_count: Option<u64>,
    pub one_way_streak: u32,
    pub recover_streak: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkVerdict {
    pub state: LinkState,
    pub probe_now: bool,
    pub incident: bool,
    pub one_way_streak: u32,
}

fn duration_ms(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

pub fn link_tick(
    tracker: &LinkTracker,
    sample: LinkSample,
    policy: LinkPolicy,
) -> (LinkTracker, LinkVerdict) {
    let mut next = *tracker;
    let deadlines = LinkTierDeadlines::for_tier(sample.tier);
    let fail_deadline_ms =
        duration_ms(policy.fail_deadline_override.unwrap_or(deadlines.handshake));
    let rx_stale_ms = duration_ms(policy.rx_stale_override.unwrap_or(deadlines.rx_stale));
    let one_way_req = policy.one_way_sweeps.max(1);
    let recover_req = policy.recover_sweeps.max(1);

    if sample.woke {
        let to = if sample.reachable {
            LinkState::Unknown
        } else {
            LinkState::Waking
        };
        next.first_fail_ms = None;
        next.one_way_streak = 0;
        next.recover_streak = 0;
        next.last_tx_count = Some(sample.tx_count);
        next.last_rx_count = Some(sample.rx_count);
        next.last_rx_ms = Some(sample.now_ms);
        if next.state != Some(to) {
            next.since_ms = sample.now_ms;
        }
        next.state = Some(to);
        return (
            next,
            LinkVerdict {
                state: to,
                probe_now: true,
                incident: false,
                one_way_streak: 0,
            },
        );
    }

    if !sample.reachable {
        next.one_way_streak = 0;
        next.recover_streak = 0;
        next.last_tx_count = Some(sample.tx_count);
        next.last_rx_count = Some(sample.rx_count);
        let to = match tracker.state {
            Some(LinkState::Severed) => LinkState::Severed,
            Some(LinkState::Degraded) => {
                let first = *next.first_fail_ms.get_or_insert(sample.now_ms);
                if sample.now_ms.saturating_sub(first) >= fail_deadline_ms {
                    LinkState::Severed
                } else {
                    LinkState::Degraded
                }
            }
            _ => {
                next.first_fail_ms = Some(sample.now_ms);
                if fail_deadline_ms == 0 {
                    LinkState::Severed
                } else {
                    LinkState::Degraded
                }
            }
        };
        if next.state != Some(to) {
            next.since_ms = sample.now_ms;
        }
        next.state = Some(to);
        return (
            next,
            LinkVerdict {
                state: to,
                probe_now: false,
                incident: to == LinkState::Severed,
                one_way_streak: 0,
            },
        );
    }

    next.first_fail_ms = None;
    let counter_reset = next
        .last_tx_count
        .is_some_and(|prev| sample.tx_count < prev)
        || next
            .last_rx_count
            .is_some_and(|prev| sample.rx_count < prev);
    if counter_reset {
        next.last_tx_count = Some(sample.tx_count);
        next.last_rx_count = Some(sample.rx_count);
        next.one_way_streak = 0;
        if sample.rx_count > 0 || next.last_rx_ms.is_none() {
            next.last_rx_ms = Some(sample.now_ms);
        }
        let to = match tracker.state {
            Some(LinkState::Severed | LinkState::OneWay) => tracker.state.unwrap(),
            _ => LinkState::Unknown,
        };
        if next.state != Some(to) {
            next.since_ms = sample.now_ms;
        }
        next.state = Some(to);
        return (
            next,
            LinkVerdict {
                state: to,
                probe_now: true,
                incident: matches!(to, LinkState::Severed | LinkState::OneWay),
                one_way_streak: 0,
            },
        );
    }

    let first_sample = next.last_tx_count.is_none();
    let prev_tx = next.last_tx_count.unwrap_or(sample.tx_count);
    let prev_rx = next.last_rx_count.unwrap_or(sample.rx_count);
    let tx_advanced = sample.tx_count > prev_tx;
    let rx_advanced = sample.rx_count > prev_rx;
    next.last_tx_count = Some(sample.tx_count);
    next.last_rx_count = Some(sample.rx_count);
    let last_rx_ms = *next.last_rx_ms.get_or_insert(sample.now_ms);

    let (to, probe_now) = if rx_advanced {
        next.last_rx_ms = Some(sample.now_ms);
        next.one_way_streak = 0;
        next.recover_streak = next.recover_streak.saturating_add(1);
        let state = match tracker.state {
            Some(LinkState::Severed) if next.recover_streak < recover_req => LinkState::Severed,
            Some(LinkState::OneWay) if next.recover_streak < recover_req => LinkState::OneWay,
            _ => LinkState::Healthy,
        };
        (state, false)
    } else if tx_advanced {
        next.one_way_streak = next.one_way_streak.saturating_add(1);
        next.recover_streak = 0;
        let rx_silent = sample.now_ms.saturating_sub(last_rx_ms);
        if next.one_way_streak >= one_way_req || rx_silent >= rx_stale_ms {
            (LinkState::OneWay, true)
        } else {
            let state = match tracker.state {
                Some(LinkState::OneWay) => LinkState::OneWay,
                Some(LinkState::Severed) => LinkState::Severed,
                Some(LinkState::Degraded) => LinkState::Degraded,
                _ => LinkState::Healthy,
            };
            (state, false)
        }
    } else {
        // Idle sweep (neither tx nor rx moved): never falsely flag OneWay.
        let rx_silent = sample.now_ms.saturating_sub(last_rx_ms);
        let stale = !first_sample && rx_silent >= rx_stale_ms;
        let state = match tracker.state {
            Some(LinkState::OneWay) => LinkState::OneWay,
            Some(LinkState::Severed) => LinkState::Severed,
            Some(LinkState::Degraded) => LinkState::Degraded,
            None | Some(LinkState::Unknown | LinkState::Waking) => {
                if sample.rx_count > 0 {
                    LinkState::Healthy
                } else {
                    LinkState::Unknown
                }
            }
            Some(LinkState::Healthy) => LinkState::Healthy,
        };
        (state, stale)
    };

    if next.state != Some(to) {
        next.since_ms = sample.now_ms;
    }
    next.state = Some(to);
    let incident = matches!(to, LinkState::Severed | LinkState::OneWay);
    (
        next,
        LinkVerdict {
            state: to,
            probe_now,
            incident,
            one_way_streak: next.one_way_streak,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(now_ms: u64, tier: PathTier, reachable: bool, tx: u64, rx: u64) -> LinkSample {
        LinkSample {
            now_ms,
            tier,
            reachable,
            tx_count: tx,
            rx_count: rx,
            woke: false,
        }
    }

    #[test]
    fn one_way_fires_after_three_tx_advances_with_flat_rx_and_recovers_after_two_rx() {
        let policy = LinkPolicy::default();
        let (t, v) = link_tick(
            &LinkTracker::default(),
            sample(0, PathTier::Lan, true, 1, 1),
            policy,
        );
        assert_eq!(v.state, LinkState::Healthy);

        let (t, v) = link_tick(&t, sample(2_000, PathTier::Lan, true, 2, 1), policy);
        assert_eq!((v.state, v.one_way_streak), (LinkState::Healthy, 1));
        let (t, v) = link_tick(&t, sample(4_000, PathTier::Lan, true, 3, 1), policy);
        assert_eq!((v.state, v.one_way_streak), (LinkState::Healthy, 2));
        let (t, v) = link_tick(&t, sample(6_000, PathTier::Lan, true, 4, 1), policy);
        assert_eq!(
            (v.state, v.probe_now, v.incident, v.one_way_streak),
            (LinkState::OneWay, true, true, 3)
        );

        // One rx advance is not enough to clear OneWay (needs 2).
        let (t, v) = link_tick(&t, sample(8_000, PathTier::Lan, true, 5, 2), policy);
        assert_eq!(v.state, LinkState::OneWay);
        let (_, v) = link_tick(&t, sample(10_000, PathTier::Lan, true, 6, 3), policy);
        assert_eq!((v.state, v.incident), (LinkState::Healthy, false));
    }

    #[test]
    fn idle_link_never_flags_one_way_and_per_tier_deadlines_differ() {
        let policy = LinkPolicy::default();
        let (mut t, _) = link_tick(
            &LinkTracker::default(),
            sample(0, PathTier::Lan, true, 5, 5),
            policy,
        );
        for step in 1..=10 {
            let (nt, v) = link_tick(&t, sample(step * 10_000, PathTier::Lan, true, 5, 5), policy);
            assert_eq!(v.state, LinkState::Healthy);
            t = nt;
        }

        // LAN deadline is 12 s; Relay deadline is 45 s.
        let (lan, v) = link_tick(&t, sample(200_000, PathTier::Lan, false, 5, 5), policy);
        assert_eq!(v.state, LinkState::Degraded);
        let (_, v) = link_tick(&lan, sample(212_000, PathTier::Lan, false, 5, 5), policy);
        assert_eq!((v.state, v.incident), (LinkState::Severed, true));

        let (relay, v) = link_tick(&t, sample(200_000, PathTier::Relay, false, 5, 5), policy);
        assert_eq!(v.state, LinkState::Degraded);
        let (relay, v) = link_tick(
            &relay,
            sample(230_000, PathTier::Relay, false, 5, 5),
            policy,
        );
        assert_eq!(v.state, LinkState::Degraded);
        let (_, v) = link_tick(
            &relay,
            sample(245_000, PathTier::Relay, false, 5, 5),
            policy,
        );
        assert_eq!((v.state, v.incident), (LinkState::Severed, true));
    }

    #[test]
    fn wake_sample_sets_waking_or_unknown_and_never_files_an_incident() {
        let policy = LinkPolicy::default();
        let mut s = sample(10_000, PathTier::Lan, false, 1, 1);
        s.woke = true;
        let (_, v) = link_tick(&LinkTracker::default(), s, policy);
        assert_eq!(
            (v.state, v.probe_now, v.incident),
            (LinkState::Waking, true, false)
        );
        s.reachable = true;
        let (_, v) = link_tick(&LinkTracker::default(), s, policy);
        assert_eq!(
            (v.state, v.probe_now, v.incident),
            (LinkState::Unknown, true, false)
        );
    }
}
