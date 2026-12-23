//! A second redial schedule for a gateway that cannot be reached at all (B and C).
//!
//! The ordinary backoff is tuned for a person waiting on a link that just dropped: 1 s, growing to a cap of seconds.
//! On a network that lets nothing through, the same schedule dials for as long as the app runs. A shell that sets
//! [`crate::ClientConfig::unreached`] gets a slower schedule for a dial that never connected, and a point at which
//! the worker stops dialing until the shell says the network changed or the person acted
//! ([`crate::GatewayClient::reconnect`]).
//!
//! - A dial that never connected (no socket opened) waits on this schedule.
//! - Anything that ends after a socket opened (a refused bind, a dropped session) waits on the ordinary backoff.
//! - A dial that connects, or a `reconnect()`, starts this schedule and its clock over.
//!
//! Off by default: with `unreached: None` the worker redials exactly as it did before this file existed.

use std::time::Duration;

use tokio::time::Instant;

use crate::{Backoff, BackoffPolicy};

/// The schedule for dials that never connect, and when to stop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnreachedPolicy {
    /// The wait after a dial that never connected.
    pub backoff: BackoffPolicy,
    /// Stop dialing once this long has passed since the first of an unbroken run of dials that never connected;
    /// `None` never stops.
    pub give_up_after: Option<Duration>,
}

impl UnreachedPolicy {
    /// The quiet schedule: 5 s doubling to 5 min, stop after an hour. The jitter is the crate's default.
    pub fn quiet() -> Self {
        Self {
            backoff: BackoffPolicy {
                initial: Duration::from_secs(5),
                factor: 2.0,
                max: Duration::from_secs(300),
                jitter_percent: crate::DEFAULT_JITTER_PERCENT,
            },
            give_up_after: Some(Duration::from_secs(3_600)),
        }
    }
}

/// What the worker does after a dial that never connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Wait this long, then dial.
    Wait(Duration),
    /// Stop dialing; nothing connected for this long.
    Stop(Duration),
}

/// Where one worker stands on the schedule.
pub(crate) struct Unreached {
    give_up_after: Option<Duration>,
    backoff: Option<Backoff>,
    /// When the present run of dials that never connected began.
    since: Option<Instant>,
}

impl Unreached {
    pub(crate) fn new(policy: Option<UnreachedPolicy>) -> Self {
        Self {
            give_up_after: policy.and_then(|policy| policy.give_up_after),
            backoff: policy.map(|policy| Backoff::new(policy.backoff)),
            since: None,
        }
    }

    /// A dial never connected at `now`. `None` when the shell set no policy: the ordinary backoff applies.
    pub(crate) fn failed(&mut self, now: Instant) -> Option<Verdict> {
        let backoff = self.backoff.as_mut()?;
        let since = *self.since.get_or_insert(now);
        let silent = now.saturating_duration_since(since);
        match self.give_up_after {
            Some(limit) if silent >= limit => Some(Verdict::Stop(silent)),
            _ => Some(Verdict::Wait(backoff.next_delay())),
        }
    }

    /// A dial connected, or the shell asked for a dial: the schedule and its clock start over.
    pub(crate) fn restart(&mut self) {
        self.since = None;
        if let Some(backoff) = self.backoff.as_mut() {
            backoff.reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exact() -> UnreachedPolicy {
        let mut policy = UnreachedPolicy::quiet();
        policy.backoff.jitter_percent = 0;
        policy
    }

    #[test]
    fn no_policy_gives_no_verdict() {
        let mut unreached = Unreached::new(None);
        assert_eq!(unreached.failed(Instant::now()), None);
        unreached.restart();
        assert_eq!(unreached.failed(Instant::now()), None);
    }

    #[test]
    fn the_wait_doubles_from_five_seconds_to_five_minutes_and_stops_at_the_hour() {
        let mut unreached = Unreached::new(Some(exact()));
        let began = Instant::now();
        let mut now = began;
        let mut waits = Vec::new();
        let stopped = loop {
            match unreached.failed(now).unwrap() {
                Verdict::Wait(wait) => {
                    waits.push(wait.as_secs());
                    now += wait;
                }
                Verdict::Stop(silent) => break silent,
            }
        };
        assert_eq!(&waits[..8], [5, 10, 20, 40, 80, 160, 300, 300]);
        assert!(waits[8..].iter().all(|wait| *wait == 300));
        assert_eq!(waits.len(), 17, "17 waits: 18 dials in the hour");
        assert_eq!(stopped, Duration::from_secs(3_615));
    }

    #[test]
    fn a_restart_starts_the_schedule_and_the_hour_over() {
        let mut unreached = Unreached::new(Some(exact()));
        let began = Instant::now();
        for _ in 0..7 {
            let _ = unreached.failed(began + Duration::from_secs(3_000));
        }
        unreached.restart();
        let later = began + Duration::from_secs(9_000);
        assert_eq!(
            unreached.failed(later),
            Some(Verdict::Wait(Duration::from_secs(5)))
        );
        assert_eq!(
            unreached.failed(later + Duration::from_secs(3_599)),
            Some(Verdict::Wait(Duration::from_secs(10)))
        );
        assert!(matches!(
            unreached.failed(later + Duration::from_secs(3_600)),
            Some(Verdict::Stop(_))
        ));
    }

    #[test]
    fn with_no_limit_it_never_stops() {
        let mut policy = exact();
        policy.give_up_after = None;
        let mut unreached = Unreached::new(Some(policy));
        let began = Instant::now();
        let _ = unreached.failed(began);
        assert_eq!(
            unreached.failed(began + Duration::from_secs(1_000_000)),
            Some(Verdict::Wait(Duration::from_secs(10)))
        );
    }
}
