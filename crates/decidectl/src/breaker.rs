//! The single probe allowed through a half-open breaker must be retired
//! even when the caller cancels its future before the HTTP reply arrives.
use crate::{instant_after, Breaker, Inner, Instant, Permit, SkipReason};
use std::sync::Arc;

pub(super) struct Attempt<'a> {
    inner: &'a Inner,
    index: usize,
    permit: Option<Permit>,
}

impl Attempt<'_> {
    pub(super) fn finish(mut self, failure: Option<&SkipReason>) {
        if let Some(permit) = self.permit.take() {
            self.inner.settle(self.index, permit, failure);
        }
    }
}

impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        if let Some(permit @ Permit::Probe(_)) = self.permit.take() {
            self.inner
                .settle(self.index, permit, Some(&SkipReason::DeadlineExceeded));
        }
    }
}

impl Inner {
    pub(super) fn enter(&self, index: usize) -> Result<Attempt<'_>, SkipReason> {
        self.acquire(index).map(|permit| Attempt {
            inner: self,
            index,
            permit: Some(permit),
        })
    }

    pub(super) fn acquire(&self, i: usize) -> Result<Permit, SkipReason> {
        let mut breaker = self.breakers[i].lock().unwrap();
        match *breaker {
            Breaker::Closed => Ok(Permit::Normal),
            Breaker::Probing(_) => Err(SkipReason::ProbeInFlight),
            Breaker::Open { until } => {
                let now = Instant::now();
                if now < until {
                    Err(SkipReason::BreakerOpen {
                        retry_in_ms: u64::try_from(
                            until.saturating_duration_since(now).as_millis(),
                        )
                        .unwrap_or(u64::MAX),
                    })
                } else {
                    // Only the half-open path needs a distinct lease.
                    let lease = Arc::new(());
                    *breaker = Breaker::Probing(Arc::clone(&lease));
                    Ok(Permit::Probe(lease))
                }
            }
        }
    }

    pub(super) fn settle(&self, i: usize, permit: Permit, failure: Option<&SkipReason>) {
        let mut breaker = self.breakers[i].lock().unwrap();
        let probing = match permit {
            Permit::Normal => false,
            Permit::Probe(lease) => {
                if !matches!(&*breaker, Breaker::Probing(active) if Arc::ptr_eq(active, &lease)) {
                    return;
                }
                true
            }
        };
        match failure {
            Some(reason) if reason.is_fault() => {
                *breaker = Breaker::Open {
                    until: instant_after(Instant::now(), self.config.breaker_cooldown),
                };
            }
            // The deadline ended the probe before the model said anything:
            // the next call probes again.
            Some(SkipReason::DeadlineExceeded) if probing => {
                *breaker = Breaker::Open {
                    until: Instant::now(),
                };
            }
            _ if probing => *breaker = Breaker::Closed,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DecideClient, DecideConfig, Entry};

    #[test]
    fn director_reply_a_retired_probe_cannot_release_a_newer_probe() {
        let client = DecideClient::new(DecideConfig::new(vec![Entry {
            name: "fixture".into(),
            url: "http://localhost/v1/systemone".into(),
            model: String::new(),
        }]))
        .unwrap();
        let inner = &client.inner;
        let cooldown_ended = || {
            *inner.breakers[0].lock().unwrap() = Breaker::Open {
                until: Instant::now(),
            };
        };
        for cancelled in [true, false] {
            cooldown_ended();
            let old = inner.enter(0).unwrap();
            // Another readiness check opened the breaker while the old
            // request was in flight. A new probe now owns recovery.
            cooldown_ended();
            let current = inner.enter(0).unwrap();
            if cancelled {
                drop(old);
            } else {
                old.finish(None);
            }
            assert!(matches!(inner.enter(0), Err(SkipReason::ProbeInFlight)));
            current.finish(None);
            assert!(matches!(
                *inner.breakers[0].lock().unwrap(),
                Breaker::Closed
            ));
        }
    }
}
