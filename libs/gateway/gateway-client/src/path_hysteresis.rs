//! Path ranking and path-move hysteresis for
//! direct vs relay route selection.
//!
//! - Rank order: `Lan < Private < Overlay < Public < Relay`.
//! - Failover away from an unreachable active path is immediate.
//! - Voluntary promotion to a better reachable path requires staying on the
//!   current path for at least `min_stay` (default 3 min) AND observing the
//!   same better candidate for `better_ticks_required` (default 6) consecutive
//!   ticks.
//! - A direct path that fails within `flaky_window` (default 60 s) of promotion
//!   receives an exponential doubling hold (`30 s -> 60 s -> ...`, capped at
//!   30 min) so a flapping direct path cannot thrash against a stable relay.

use std::collections::HashMap;
use std::time::Duration;

use crate::RouteKind;

pub const DEFAULT_BETTER_TICKS: u32 = 6;
pub const DEFAULT_MIN_STAY: Duration = Duration::from_secs(180);
pub const DEFAULT_RTT_MARGIN_MS: u32 = 20;
pub const DEFAULT_FLAKY_HOLD_INITIAL: Duration = Duration::from_secs(30);
pub const DEFAULT_FLAKY_HOLD_MAX: Duration = Duration::from_secs(1_800);
pub const DEFAULT_FLAKY_WINDOW: Duration = Duration::from_secs(60);
const MAX_HOLD_ENTRIES: usize = 64;

/// Route preference tier; lower discriminant is strictly preferred.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PathTier {
    Lan = 0,
    Private = 1,
    Overlay = 2,
    Public = 3,
    Relay = 4,
}

impl PathTier {
    pub fn rank(self) -> u8 {
        self as u8
    }

    pub fn is_direct(self) -> bool {
        !matches!(self, Self::Relay)
    }

    pub fn from_route_kind(kind: RouteKind, relayed: bool) -> Self {
        if relayed {
            return Self::Relay;
        }
        match kind {
            RouteKind::Loopback => Self::Lan,
            RouteKind::Lan => Self::Private,
            RouteKind::Remote | RouteKind::Invalid => Self::Public,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathSample {
    pub index: usize,
    pub tier: PathTier,
    pub reachable: bool,
    pub rtt_ms: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathHysteresisPolicy {
    pub better_ticks_required: u32,
    pub min_stay: Duration,
    pub rtt_margin_ms: u32,
    pub flaky_hold_initial: Duration,
    pub flaky_hold_max: Duration,
    pub flaky_window: Duration,
}

impl Default for PathHysteresisPolicy {
    fn default() -> Self {
        Self {
            better_ticks_required: DEFAULT_BETTER_TICKS,
            min_stay: DEFAULT_MIN_STAY,
            rtt_margin_ms: DEFAULT_RTT_MARGIN_MS,
            flaky_hold_initial: DEFAULT_FLAKY_HOLD_INITIAL,
            flaky_hold_max: DEFAULT_FLAKY_HOLD_MAX,
            flaky_window: DEFAULT_FLAKY_WINDOW,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathDecision {
    Selected {
        to: usize,
    },
    Stay {
        active: usize,
    },
    Promoted {
        from: usize,
        to: usize,
    },
    Failover {
        from: usize,
        to: usize,
        flaky_hold: Option<Duration>,
    },
    NoneAvailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FlakyHold {
    strikes: u32,
    held_until_ms: u64,
}

#[derive(Debug, Clone)]
pub struct PathSelector {
    policy: PathHysteresisPolicy,
    active: Option<(usize, PathTier)>,
    active_since_ms: u64,
    pending_candidate: Option<usize>,
    better_ticks: u32,
    holds: HashMap<usize, FlakyHold>,
    waking_grace: bool,
}

fn duration_ms(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

impl PathSelector {
    pub fn new(policy: PathHysteresisPolicy) -> Self {
        Self {
            policy,
            active: None,
            active_since_ms: 0,
            pending_candidate: None,
            better_ticks: 0,
            holds: HashMap::new(),
            waking_grace: false,
        }
    }

    pub fn active(&self) -> Option<usize> {
        self.active.map(|(index, _)| index)
    }

    pub fn flaky_strikes(&self, index: usize) -> u32 {
        self.holds.get(&index).map_or(0, |h| h.strikes)
    }

    pub fn hold_remaining(&self, index: usize, now_ms: u64) -> Option<Duration> {
        let hold = self.holds.get(&index)?;
        let rem = hold.held_until_ms.saturating_sub(now_ms);
        (rem > 0).then(|| Duration::from_millis(rem))
    }

    /// Clear pending promotion streak after sleep/wake so the first failing
    /// post-wake observation does not penalize a direct path as flaky.
    pub fn on_wake(&mut self) {
        self.pending_candidate = None;
        self.better_ticks = 0;
        self.waking_grace = true;
    }

    fn is_held(&self, index: usize, now_ms: u64) -> bool {
        self.holds
            .get(&index)
            .is_some_and(|h| now_ms < h.held_until_ms)
    }

    fn record_flaky(&mut self, index: usize, now_ms: u64) -> Option<Duration> {
        if self.policy.flaky_hold_initial.is_zero() || self.policy.flaky_hold_max.is_zero() {
            return None;
        }
        if !self.holds.contains_key(&index) && self.holds.len() >= MAX_HOLD_ENTRIES {
            self.holds.retain(|_, h| now_ms < h.held_until_ms);
            if self.holds.len() >= MAX_HOLD_ENTRIES {
                return None;
            }
        }
        let entry = self.holds.entry(index).or_insert(FlakyHold {
            strikes: 0,
            held_until_ms: now_ms,
        });
        entry.strikes = entry.strikes.saturating_add(1);
        let shift = entry.strikes.saturating_sub(1).min(30);
        let base_ms = duration_ms(self.policy.flaky_hold_initial);
        let cap_ms = duration_ms(self.policy.flaky_hold_max);
        let hold_ms = base_ms
            .saturating_mul(1u64 << shift)
            .min(cap_ms)
            .max(base_ms.min(cap_ms));
        entry.held_until_ms = now_ms.saturating_add(hold_ms);
        Some(Duration::from_millis(hold_ms))
    }

    fn strictly_better(&self, candidate: PathSample, current: PathSample) -> bool {
        if candidate.index == current.index || !candidate.reachable {
            return false;
        }
        if candidate.tier != current.tier {
            return candidate.tier < current.tier;
        }
        match (candidate.rtt_ms, current.rtt_ms) {
            (Some(c), Some(cur)) => c.saturating_add(self.policy.rtt_margin_ms) <= cur,
            (Some(_), None) => true,
            _ => false,
        }
    }

    fn best_reachable(&self, samples: &[PathSample], now_ms: u64) -> Option<PathSample> {
        let cmp = |a: &&PathSample, b: &&PathSample| {
            a.tier
                .cmp(&b.tier)
                .then_with(|| {
                    a.rtt_ms
                        .unwrap_or(u32::MAX)
                        .cmp(&b.rtt_ms.unwrap_or(u32::MAX))
                })
                .then_with(|| a.index.cmp(&b.index))
        };
        samples
            .iter()
            .filter(|s| s.reachable && !self.is_held(s.index, now_ms))
            .min_by(cmp)
            .or_else(|| samples.iter().filter(|s| s.reachable).min_by(cmp))
            .copied()
    }

    pub fn tick(&mut self, samples: &[PathSample], now_ms: u64) -> PathDecision {
        let waking = std::mem::take(&mut self.waking_grace);
        let Some((active_idx, active_tier)) = self.active else {
            return match self.best_reachable(samples, now_ms) {
                Some(best) => {
                    self.active = Some((best.index, best.tier));
                    self.active_since_ms = now_ms;
                    self.pending_candidate = None;
                    self.better_ticks = 0;
                    PathDecision::Selected { to: best.index }
                }
                None => PathDecision::NoneAvailable,
            };
        };

        let active_sample = samples.iter().copied().find(|s| s.index == active_idx);
        let active_up = active_sample.filter(|s| s.reachable);

        let Some(current) = active_up else {
            // Immediate failover away from an unreachable active path.
            let stay_ms = now_ms.saturating_sub(self.active_since_ms);
            let flaky_hold = if !waking
                && active_tier.is_direct()
                && stay_ms < duration_ms(self.policy.flaky_window)
            {
                self.record_flaky(active_idx, now_ms)
            } else {
                None
            };
            self.pending_candidate = None;
            self.better_ticks = 0;
            return match self.best_reachable(samples, now_ms) {
                Some(best) => {
                    self.active = Some((best.index, best.tier));
                    self.active_since_ms = now_ms;
                    PathDecision::Failover {
                        from: active_idx,
                        to: best.index,
                        flaky_hold,
                    }
                }
                None => {
                    self.active = None;
                    PathDecision::NoneAvailable
                }
            };
        };

        // Keep active tier current and clear flaky strikes once a direct path proves stable.
        self.active = Some((current.index, current.tier));
        let stay_ms = now_ms.saturating_sub(self.active_since_ms);
        if current.tier.is_direct() && stay_ms >= duration_ms(self.policy.flaky_window) {
            self.holds.remove(&current.index);
        }

        let best = samples
            .iter()
            .copied()
            .filter(|s| {
                s.reachable && !self.is_held(s.index, now_ms) && self.strictly_better(*s, current)
            })
            .min_by(|a, b| {
                a.tier
                    .cmp(&b.tier)
                    .then_with(|| {
                        a.rtt_ms
                            .unwrap_or(u32::MAX)
                            .cmp(&b.rtt_ms.unwrap_or(u32::MAX))
                    })
                    .then_with(|| a.index.cmp(&b.index))
            });

        let Some(candidate) = best else {
            self.pending_candidate = None;
            self.better_ticks = 0;
            return PathDecision::Stay { active: active_idx };
        };

        if self.pending_candidate == Some(candidate.index) {
            self.better_ticks = self.better_ticks.saturating_add(1);
        } else {
            self.pending_candidate = Some(candidate.index);
            self.better_ticks = 1;
        }

        let required = self.policy.better_ticks_required.max(1);
        if stay_ms >= duration_ms(self.policy.min_stay) && self.better_ticks >= required {
            self.active = Some((candidate.index, candidate.tier));
            self.active_since_ms = now_ms;
            self.pending_candidate = None;
            self.better_ticks = 0;
            PathDecision::Promoted {
                from: active_idx,
                to: candidate.index,
            }
        } else {
            PathDecision::Stay { active: active_idx }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(index: usize, tier: PathTier, reachable: bool, rtt_ms: Option<u32>) -> PathSample {
        PathSample {
            index,
            tier,
            reachable,
            rtt_ms,
        }
    }

    #[test]
    fn promotion_requires_both_min_stay_and_consecutive_better_ticks() {
        let mut sel = PathSelector::new(PathHysteresisPolicy::default());
        let relay = sample(1, PathTier::Relay, true, Some(60));
        let direct = sample(0, PathTier::Lan, true, Some(5));
        assert_eq!(sel.tick(&[relay], 0), PathDecision::Selected { to: 1 });

        // 10 consecutive ticks before min_stay (180 s) must stay on relay.
        for i in 1..=10 {
            assert_eq!(
                sel.tick(&[direct, relay], i * 10_000),
                PathDecision::Stay { active: 1 }
            );
        }
        // Reset streak by dropping direct once after min_stay.
        assert_eq!(
            sel.tick(&[relay], 180_000),
            PathDecision::Stay { active: 1 }
        );
        // Needs 6 consecutive better ticks after min_stay.
        for i in 1..=5 {
            assert_eq!(
                sel.tick(&[direct, relay], 180_000 + i * 1_000),
                PathDecision::Stay { active: 1 }
            );
        }
        assert_eq!(
            sel.tick(&[direct, relay], 186_000),
            PathDecision::Promoted { from: 1, to: 0 }
        );
    }

    #[test]
    fn flaky_direct_failover_is_immediate_and_doubles_hold() {
        let mut sel = PathSelector::new(PathHysteresisPolicy::default());
        let direct_up = sample(0, PathTier::Lan, true, Some(5));
        let direct_down = sample(0, PathTier::Lan, false, None);
        let relay = sample(1, PathTier::Relay, true, Some(50));

        assert_eq!(
            sel.tick(&[direct_up, relay], 0),
            PathDecision::Selected { to: 0 }
        );
        // Fails after 10 s (< 60 s flaky_window): immediate failover + 30 s hold.
        assert_eq!(
            sel.tick(&[direct_down, relay], 10_000),
            PathDecision::Failover {
                from: 0,
                to: 1,
                flaky_hold: Some(Duration::from_secs(30)),
            }
        );
        assert_eq!(sel.flaky_strikes(0), 1);
        assert_eq!(sel.hold_remaining(0, 20_000), Some(Duration::from_secs(20)));
        assert_eq!(sel.hold_remaining(0, 40_000), None);

        // Promote back after min_stay (190 s) + 6 ticks.
        for i in 0..5 {
            assert_eq!(
                sel.tick(&[direct_up, relay], 190_000 + i * 1_000),
                PathDecision::Stay { active: 1 }
            );
        }
        assert_eq!(
            sel.tick(&[direct_up, relay], 195_000),
            PathDecision::Promoted { from: 1, to: 0 }
        );
        // Fails again after 5 s: second strike doubles hold to 60 s.
        assert_eq!(
            sel.tick(&[direct_down, relay], 200_000),
            PathDecision::Failover {
                from: 0,
                to: 1,
                flaky_hold: Some(Duration::from_secs(60)),
            }
        );
        assert_eq!(sel.flaky_strikes(0), 2);
    }

    #[test]
    fn wake_grace_prevents_penalizing_direct_path_after_sleep() {
        let mut sel = PathSelector::new(PathHysteresisPolicy::default());
        let direct_up = sample(0, PathTier::Lan, true, Some(5));
        let direct_down = sample(0, PathTier::Lan, false, None);
        let relay = sample(1, PathTier::Relay, true, Some(50));
        assert_eq!(
            sel.tick(&[direct_up, relay], 0),
            PathDecision::Selected { to: 0 }
        );
        sel.on_wake();
        assert_eq!(
            sel.tick(&[direct_down, relay], 5_000),
            PathDecision::Failover {
                from: 0,
                to: 1,
                flaky_hold: None,
            }
        );
        assert_eq!(sel.flaky_strikes(0), 0);
    }
}
