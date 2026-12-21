//! Sleep/wake edge detector for the Rust gateway
//! client. Compares a wall-clock sample against a monotonic-clock sample:
//! macOS and Linux pause the monotonic clock while the host sleeps, so a wall
//! jump ahead of monotonic time past `drift_threshold` (default 20 s) or a
//! monotonic poll gap past `poll_gap` (default 45 s) signals a wake edge.
//!
//! On wake, the client resets its reconnect [`Backoff`] and redials at once
//! without counting sleep against an outage window.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::time::{sleep_until, Instant};

use crate::Backoff;

pub const DEFAULT_WAKE_DRIFT: Duration = Duration::from_secs(20);
pub const DEFAULT_WAKE_POLL_GAP: Duration = Duration::from_secs(45);
pub const DEFAULT_WAKE_POLL_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WakePolicy {
    /// Wall-minus-monotonic advance strictly above this triggers [`WakeCause::ClockDrift`].
    /// Zero disables drift detection.
    pub drift_threshold: Duration,
    /// Monotonic advance strictly above this between polls triggers [`WakeCause::PollGap`].
    /// Zero disables poll-gap detection.
    pub poll_gap: Duration,
    /// Interval between wake checks while waiting in backoff or bound.
    pub poll_interval: Duration,
}

impl Default for WakePolicy {
    fn default() -> Self {
        Self {
            drift_threshold: DEFAULT_WAKE_DRIFT,
            poll_gap: DEFAULT_WAKE_POLL_GAP,
            poll_interval: DEFAULT_WAKE_POLL_INTERVAL,
        }
    }
}

impl WakePolicy {
    pub fn enabled(&self) -> bool {
        !self.drift_threshold.is_zero() || !self.poll_gap.is_zero()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WakeCause {
    ClockDrift,
    PollGap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WakeEdge {
    pub slept: Duration,
    pub cause: WakeCause,
}

/// Injectable wall + monotonic clock pair for deterministic wake detection.
pub trait WakeClock: Send + Sync {
    fn wall_ms(&self) -> u64;
    fn mono_ms(&self) -> u64;
}

/// System clock pair backed by `SystemTime` and `std::time::Instant`.
#[derive(Debug, Clone)]
pub struct SystemWakeClock {
    origin: std::time::Instant,
}

impl Default for SystemWakeClock {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemWakeClock {
    pub fn new() -> Self {
        Self {
            origin: std::time::Instant::now(),
        }
    }
}

impl WakeClock for SystemWakeClock {
    fn wall_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
    }

    fn mono_ms(&self) -> u64 {
        u64::try_from(self.origin.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WakeDetector {
    policy: WakePolicy,
    wall_ms: u64,
    mono_ms: u64,
    waking: bool,
}

fn duration_ms(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

impl WakeDetector {
    pub fn new(policy: WakePolicy, wall_ms: u64, mono_ms: u64) -> Self {
        Self {
            policy,
            wall_ms,
            mono_ms,
            waking: false,
        }
    }

    pub fn with_clock(policy: WakePolicy, clock: &dyn WakeClock) -> Self {
        Self::new(policy, clock.wall_ms(), clock.mono_ms())
    }

    pub fn policy(&self) -> WakePolicy {
        self.policy
    }

    pub fn waking(&self) -> bool {
        self.waking
    }

    pub fn clear_waking(&mut self) {
        self.waking = false;
    }

    /// Observe one poll sample. Backward wall steps (NTP) never trigger a wake edge.
    pub fn observe(&mut self, wall_ms: u64, mono_ms: u64) -> Option<WakeEdge> {
        let wall = wall_ms.saturating_sub(self.wall_ms);
        let mono = mono_ms.saturating_sub(self.mono_ms);
        self.wall_ms = wall_ms;
        self.mono_ms = mono_ms;
        let drift = wall.saturating_sub(mono);
        if !self.policy.drift_threshold.is_zero()
            && drift > duration_ms(self.policy.drift_threshold)
        {
            self.waking = true;
            Some(WakeEdge {
                slept: Duration::from_millis(drift),
                cause: WakeCause::ClockDrift,
            })
        } else if !self.policy.poll_gap.is_zero() && mono > duration_ms(self.policy.poll_gap) {
            self.waking = true;
            Some(WakeEdge {
                slept: Duration::from_millis(mono),
                cause: WakeCause::PollGap,
            })
        } else {
            None
        }
    }

    /// Re-anchor across an operation of arbitrary duration (such as a dial):
    /// wall-vs-monotonic drift still fires, while monotonic poll-gap is ignored.
    pub fn resync(&mut self, wall_ms: u64, mono_ms: u64) -> Option<WakeEdge> {
        let wall = wall_ms.saturating_sub(self.wall_ms);
        let mono = mono_ms.saturating_sub(self.mono_ms);
        self.wall_ms = wall_ms;
        self.mono_ms = mono_ms;
        let drift = wall.saturating_sub(mono);
        if !self.policy.drift_threshold.is_zero()
            && drift > duration_ms(self.policy.drift_threshold)
        {
            self.waking = true;
            Some(WakeEdge {
                slept: Duration::from_millis(drift),
                cause: WakeCause::ClockDrift,
            })
        } else {
            None
        }
    }

    pub fn poll(&mut self, clock: &dyn WakeClock) -> Option<WakeEdge> {
        self.observe(clock.wall_ms(), clock.mono_ms())
    }

    pub fn resync_clock(&mut self, clock: &dyn WakeClock) -> Option<WakeEdge> {
        self.resync(clock.wall_ms(), clock.mono_ms())
    }

    /// Observe `(wall_ms, mono_ms)` and immediately reset `backoff` on a wake edge.
    pub fn observe_and_reset_backoff(
        &mut self,
        wall_ms: u64,
        mono_ms: u64,
        backoff: &mut Backoff,
    ) -> Option<WakeEdge> {
        let edge = self.observe(wall_ms, mono_ms)?;
        backoff.reset();
        Some(edge)
    }

    /// Poll `clock` and immediately reset `backoff` on a wake edge.
    pub fn poll_and_reset_backoff(
        &mut self,
        clock: &dyn WakeClock,
        backoff: &mut Backoff,
    ) -> Option<WakeEdge> {
        let edge = self.poll(clock)?;
        backoff.reset();
        Some(edge)
    }
}

pub(crate) struct WorkerWake {
    detector: WakeDetector,
    clock: Arc<dyn WakeClock>,
}

impl WorkerWake {
    pub(crate) fn new(policy: WakePolicy, clock: Arc<dyn WakeClock>) -> Self {
        let detector = WakeDetector::with_clock(policy, clock.as_ref());
        Self { detector, clock }
    }

    pub(crate) fn next_poll(&self, now: Instant) -> Instant {
        let step = self
            .detector
            .policy()
            .poll_interval
            .max(Duration::from_millis(10));
        now.checked_add(step).unwrap_or(now)
    }

    pub(crate) fn poll_reset(&mut self, backoff: &mut Backoff) -> Option<WakeEdge> {
        self.detector
            .poll_and_reset_backoff(self.clock.as_ref(), backoff)
    }

    pub(crate) fn resync_reset(&mut self, backoff: &mut Backoff) -> Option<WakeEdge> {
        let edge = self.detector.resync_clock(self.clock.as_ref())?;
        backoff.reset();
        Some(edge)
    }
}

pub(crate) fn poll_worker_wake(
    wake: &mut Option<WorkerWake>,
    backoff: &mut Backoff,
    unreached: &mut crate::unreached::Unreached,
) -> (bool, Option<Instant>) {
    let Some(w) = wake.as_mut() else {
        return (false, None);
    };
    let woke = w.poll_reset(backoff).is_some();
    if woke {
        unreached.restart();
    }
    (woke, Some(w.next_poll(Instant::now())))
}

pub(crate) fn resync_worker_wake(
    wake: &mut Option<WorkerWake>,
    backoff: &mut Backoff,
    unreached: &mut crate::unreached::Unreached,
) -> bool {
    let woke = wake
        .as_mut()
        .and_then(|w| w.resync_reset(backoff))
        .is_some();
    if woke {
        unreached.restart();
    }
    woke
}

pub(crate) async fn sleep_opt(at: Option<Instant>) {
    match at {
        Some(at) => sleep_until(at).await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BackoffPolicy;

    #[test]
    fn wall_jump_ahead_of_monotonic_yields_single_wake_edge_and_resets_backoff() {
        let mut detector = WakeDetector::new(WakePolicy::default(), 1_000_000, 10_000);
        let mut backoff = Backoff::new(BackoffPolicy::default().exact());
        for _ in 0..10 {
            let _ = backoff.next_delay();
        }
        assert_eq!(backoff.next_delay(), Duration::from_secs(30));

        // first RED: wall + 90 s, monotonic + 5 s -> 85 s wake drift.
        let edge = detector.observe_and_reset_backoff(1_090_000, 15_000, &mut backoff);
        assert_eq!(
            edge,
            Some(WakeEdge {
                slept: Duration::from_secs(85),
                cause: WakeCause::ClockDrift,
            })
        );
        assert!(detector.waking());
        assert_eq!(backoff.next_delay(), Duration::from_secs(1));

        // Next normal tick produces no duplicate edge.
        assert_eq!(detector.observe(1_095_000, 20_000), None);
        detector.clear_waking();
        assert!(!detector.waking());
    }

    #[test]
    fn ntp_backward_step_and_exact_thresholds_do_not_trigger_wake() {
        let mut detector = WakeDetector::new(WakePolicy::default(), 500_000, 10_000);
        assert_eq!(detector.observe(400_000, 15_000), None);
        // Exact 20 s drift is not strictly greater than threshold.
        assert_eq!(detector.observe(425_000, 20_000), None);
        // Exact 45 s mono poll gap is not strictly greater than threshold.
        assert_eq!(detector.observe(470_000, 65_000), None);
        // 45_001 ms mono poll gap fires PollGap.
        assert_eq!(
            detector.observe(515_001, 110_001),
            Some(WakeEdge {
                slept: Duration::from_millis(45_001),
                cause: WakeCause::PollGap,
            })
        );
    }

    #[test]
    fn resync_ignores_long_monotonic_gap_but_still_catches_sleep_drift() {
        let mut detector = WakeDetector::new(WakePolicy::default(), 100_000, 0);
        assert_eq!(detector.resync(200_000, 100_000), None);
        assert_eq!(
            detector.resync(260_000, 105_000),
            Some(WakeEdge {
                slept: Duration::from_secs(55),
                cause: WakeCause::ClockDrift,
            })
        );
    }
}
