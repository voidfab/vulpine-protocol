//! The receive-silence watchdog (the same rule and numbers as the
//! TypeScript Client Core): every frame received stamps the clock; after 5 s
//! with nothing received the client sends `get_state` (any frame answers it),
//! and when nothing arrives within 15 s of that probe the socket is closed
//! (4014, `gateway silent`) and the ordinary reconnect re-binds with Resume.
//! Keyed on RECEIVE silence: a microphone streaming into a dead socket sends
//! constantly and would never be probed by a send-silence rule. One probe is
//! outstanding at a time.

use std::time::Duration;
use tokio::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LivenessPolicy {
    /// Receive silence before the `get_state` probe; zero turns the
    /// watchdog off.
    pub probe_idle: Duration,
    /// How long after the probe a silent socket is closed.
    pub timeout: Duration,
}

impl Default for LivenessPolicy {
    fn default() -> Self {
        Self {
            probe_idle: Duration::from_secs(5),
            timeout: Duration::from_secs(15),
        }
    }
}

impl LivenessPolicy {
    pub fn enabled(&self) -> bool {
        !self.probe_idle.is_zero()
    }
}

/// What the watchdog wants done when its deadline fires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LivenessAction {
    /// Nothing yet; re-arm on the next deadline.
    Wait,
    /// Send `get_state` now, then call [`Liveness::probe_sent`].
    Probe { silent: Duration },
    /// Close the socket as silent.
    Close { silent: Duration, probe: Duration },
}

#[derive(Debug, Clone)]
pub struct Liveness {
    policy: LivenessPolicy,
    last_frame: Instant,
    probe_sent: Option<Instant>,
}

impl Liveness {
    pub fn new(policy: LivenessPolicy, now: Instant) -> Self {
        Self {
            policy,
            last_frame: now,
            probe_sent: None,
        }
    }

    /// A frame (text, binary, ping or pong) arrived: it answers any probe.
    pub fn note_frame(&mut self, now: Instant) {
        self.last_frame = now;
        self.probe_sent = None;
    }

    /// When the watchdog next needs a tick; `None` when it is off.
    pub fn deadline(&self) -> Option<Instant> {
        if !self.policy.enabled() {
            return None;
        }
        match self.probe_sent {
            Some(sent) => sent.checked_add(self.policy.timeout),
            None => self.last_frame.checked_add(self.policy.probe_idle),
        }
    }

    pub fn tick(&self, now: Instant) -> LivenessAction {
        if !self.policy.enabled() {
            return LivenessAction::Wait;
        }
        let silent = now.saturating_duration_since(self.last_frame);
        match self.probe_sent {
            Some(sent) => {
                let probe = now.saturating_duration_since(sent);
                if probe >= self.policy.timeout {
                    LivenessAction::Close { silent, probe }
                } else {
                    LivenessAction::Wait
                }
            }
            None if silent >= self.policy.probe_idle => LivenessAction::Probe { silent },
            None => LivenessAction::Wait,
        }
    }

    /// The probe went out on the socket.
    pub fn probe_sent(&mut self, now: Instant) {
        self.probe_sent = Some(now);
    }

    /// An outside wake (the shell's `probe()`): true when a probe may go out
    /// now, i.e. none is outstanding and the watchdog is on.
    pub fn may_probe_now(&self) -> bool {
        self.policy.enabled() && self.probe_sent.is_none()
    }

    pub fn last_frame(&self) -> Instant {
        self.last_frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probes_at_five_seconds_and_closes_fifteen_seconds_after_the_probe() {
        let start = Instant::now();
        let mut live = Liveness::new(LivenessPolicy::default(), start);
        assert_eq!(live.deadline(), Some(start + Duration::from_secs(5)));
        assert_eq!(
            live.tick(start + Duration::from_millis(4_999)),
            LivenessAction::Wait
        );
        let at_probe = start + Duration::from_secs(5);
        assert_eq!(
            live.tick(at_probe),
            LivenessAction::Probe {
                silent: Duration::from_secs(5)
            }
        );
        live.probe_sent(at_probe);
        assert!(!live.may_probe_now(), "one probe outstanding at a time");
        assert_eq!(live.deadline(), Some(at_probe + Duration::from_secs(15)));
        assert_eq!(
            live.tick(at_probe + Duration::from_millis(14_999)),
            LivenessAction::Wait
        );
        assert_eq!(
            live.tick(at_probe + Duration::from_secs(15)),
            LivenessAction::Close {
                silent: Duration::from_secs(20),
                probe: Duration::from_secs(15)
            }
        );
    }

    #[test]
    fn any_frame_answers_the_probe_and_rearms_from_itself() {
        let start = Instant::now();
        let mut live = Liveness::new(LivenessPolicy::default(), start);
        live.probe_sent(start + Duration::from_secs(5));
        let answered = start + Duration::from_secs(6);
        live.note_frame(answered);
        assert!(live.may_probe_now());
        assert_eq!(live.deadline(), Some(answered + Duration::from_secs(5)));
    }

    #[test]
    fn a_zero_probe_interval_turns_the_watchdog_off() {
        let start = Instant::now();
        let live = Liveness::new(
            LivenessPolicy {
                probe_idle: Duration::ZERO,
                timeout: Duration::from_secs(15),
            },
            start,
        );
        assert_eq!(live.deadline(), None);
        assert_eq!(
            live.tick(start + Duration::from_secs(60)),
            LivenessAction::Wait
        );
        assert!(!live.may_probe_now());
    }
}
