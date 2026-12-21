//! The reconnect backoff: 1 s, then x1.5 per failed attempt, capped at 30 s,
//! back to 1 s once the gateway accepts the bind (the TypeScript Client Core
//! resets on `capabilities_accepted` the same way).
//!
//! an optional percent jitter takes up to that share off
//! each delay (pioneer's backoff.rs shape, clean-room), so several frontends
//! that lost one gateway do not redial it in lockstep when it restarts. The
//! jitter only shortens a delay: the schedule's cap stays the longest wait.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::time::Duration;

/// The reconnect schedule.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BackoffPolicy {
    pub initial: Duration,
    /// Multiplier per scheduled reconnect; values below 1.0 are read as 1.0.
    pub factor: f64,
    pub max: Duration,
    /// Up to this percent of each delay is taken off at random (0 = the
    /// exact schedule; values above 100 are read as 100).
    pub jitter_percent: u8,
}

/// The jitter a [`BackoffPolicy::default`] carries.
pub const DEFAULT_JITTER_PERCENT: u8 = 20;

impl Default for BackoffPolicy {
    fn default() -> Self {
        Self {
            initial: Duration::from_secs(1),
            factor: 1.5,
            max: Duration::from_secs(30),
            jitter_percent: DEFAULT_JITTER_PERCENT,
        }
    }
}

impl BackoffPolicy {
    /// The same schedule with no jitter (the TypeScript Core's exact delays).
    pub fn exact(self) -> Self {
        Self {
            jitter_percent: 0,
            ..self
        }
    }
}

/// Splitmix64: a small, seedable generator; the jitter needs spread, not
/// secrecy.
#[derive(Debug, Clone)]
struct SplitMix(u64);

impl SplitMix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A uniform value in [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// A seed that differs per process and per call (std's hash keys are
/// random per process).
fn fresh_seed() -> u64 {
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u64(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos() as u64)
            .unwrap_or_default(),
    );
    hasher.finish()
}

/// The delay the next reconnect waits, advanced on every schedule.
#[derive(Debug, Clone)]
pub struct Backoff {
    policy: BackoffPolicy,
    next: Duration,
    rng: SplitMix,
    heartbeat_fast_retry_used: bool,
}

impl Backoff {
    pub fn new(policy: BackoffPolicy) -> Self {
        Self::with_seed(policy, fresh_seed())
    }

    /// A backoff whose jitter follows `seed` (a test pins it).
    pub fn with_seed(policy: BackoffPolicy, seed: u64) -> Self {
        let next = policy.initial.min(policy.max);
        Self {
            policy,
            next,
            rng: SplitMix(seed),
            heartbeat_fast_retry_used: false,
        }
    }

    /// The delay to wait now; the following call returns the grown delay.
    /// The growth follows the schedule, never the jittered value.
    pub fn next_delay(&mut self) -> Duration {
        let delay = self.next;
        if delay.is_zero() {
            self.next = Duration::ZERO;
        } else {
            let factor = if self.policy.factor.is_finite() {
                self.policy.factor.max(1.0)
            } else if self.policy.factor.is_sign_positive() {
                f64::INFINITY
            } else {
                1.0
            };
            let grown = delay.as_secs_f64() * factor;
            let max = self.policy.max.as_secs_f64();
            self.next = if !grown.is_finite() || grown >= max {
                self.policy.max
            } else {
                Duration::try_from_secs_f64(grown)
                    .unwrap_or(self.policy.max)
                    .min(self.policy.max)
            };
        }
        self.jittered(delay)
    }

    fn jittered(&mut self, delay: Duration) -> Duration {
        let percent = self.policy.jitter_percent.min(100);
        if percent == 0 || delay.is_zero() {
            return delay;
        }
        let share = f64::from(percent) / 100.0 * self.rng.unit();
        let scaled = delay.as_secs_f64() * (1.0 - share);
        Duration::try_from_secs_f64(scaled)
            .unwrap_or(delay)
            .min(delay)
    }

    /// The bind was accepted: the next outage starts from the initial delay.
    pub fn reset(&mut self) {
        self.next = self.policy.initial.min(self.policy.max);
        self.heartbeat_fast_retry_used = false;
    }

    pub(crate) fn heartbeat_fast_retry_used(&self) -> bool {
        self.heartbeat_fast_retry_used
    }

    pub(crate) fn reset_heartbeat_fast_retry(&mut self) {
        self.heartbeat_fast_retry_used = false;
    }

    pub(crate) fn next_delay_for_reason(&mut self, reason: &crate::DisconnectReason) -> Duration {
        if matches!(
            reason,
            crate::DisconnectReason::Closed {
                code: Some(vulpine_protocol::link_close::HEARTBEAT_TIMEOUT),
                ..
            }
        ) && !self.heartbeat_fast_retry_used
        {
            self.heartbeat_fast_retry_used = true;
            return Duration::ZERO;
        }
        self.next_delay()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grows_by_one_and_a_half_to_the_thirty_second_cap_and_resets() {
        let mut backoff = Backoff::new(BackoffPolicy::default().exact());
        let millis: Vec<u128> = (0..12).map(|_| backoff.next_delay().as_millis()).collect();
        assert_eq!(
            millis,
            vec![1000, 1500, 2250, 3375, 5062, 7593, 11390, 17085, 25628, 30000, 30000, 30000]
        );
        backoff.reset();
        assert_eq!(backoff.next_delay(), Duration::from_secs(1));
    }

    #[test]
    fn a_factor_below_one_never_shrinks_the_delay() {
        let mut backoff = Backoff::new(BackoffPolicy {
            factor: 0.5,
            ..BackoffPolicy::default().exact()
        });
        assert_eq!(backoff.next_delay(), Duration::from_secs(1));
        assert_eq!(backoff.next_delay(), Duration::from_secs(1));
    }

    #[test]
    fn jitter_only_shortens_each_delay_by_at_most_its_percent() {
        let exact: Vec<Duration> = {
            let mut backoff = Backoff::new(BackoffPolicy::default().exact());
            (0..12).map(|_| backoff.next_delay()).collect()
        };
        for seed in 0..64 {
            let mut backoff = Backoff::with_seed(BackoffPolicy::default(), seed);
            for (step, schedule) in exact.iter().enumerate() {
                let delay = backoff.next_delay();
                assert!(delay <= *schedule, "seed {seed} step {step}: {delay:?}");
                let floor = schedule.mul_f64(0.8);
                assert!(delay >= floor, "seed {seed} step {step}: {delay:?}");
            }
        }
    }

    #[test]
    fn the_same_seed_gives_the_same_delays_and_others_spread() {
        let run = |seed| {
            let mut backoff = Backoff::with_seed(BackoffPolicy::default(), seed);
            (0..6).map(|_| backoff.next_delay()).collect::<Vec<_>>()
        };
        assert_eq!(run(7), run(7));
        // Ten frontends lost the same gateway: their first redials differ.
        let mut first: Vec<Duration> = (0..10).map(|seed| run(seed)[0]).collect();
        first.sort();
        first.dedup();
        assert!(first.len() >= 8, "{first:?}");
    }

    #[test]
    fn a_jitter_above_one_hundred_reads_as_one_hundred() {
        let mut backoff = Backoff::with_seed(
            BackoffPolicy {
                jitter_percent: 250,
                ..BackoffPolicy::default()
            },
            3,
        );
        for _ in 0..20 {
            assert!(backoff.next_delay() <= Duration::from_secs(30));
        }
    }
}
