//! The v4 state's `timing`, `channel` and `recent` objects. The gateway measures the raw
//! values at the instant it builds the state for an ask ([`RawFields`]); this module rounds and clamps them with the
//! one rule the data builders use, so what a model trains on is
//! byte for byte what the gateway sends. The shared golden is
//! `benchmarks/fixtures/decision.v1/state-fields-v4.json` (made by the Python builder, read by both test suites).
//!
//! Every member is always present on the wire and `null` when the gateway does not know it at the ask. Nothing here
//! waits: a value not measured when the state is built is `None`.

use serde::{Deserialize, Serialize};

/// `timing.onset_gap_ms` is clamped to this range after rounding.
pub const ONSET_GAP_MIN_MS: i64 = -5_000;
pub const ONSET_GAP_MAX_MS: i64 = 30_000;
/// Both timing members round to this many milliseconds.
pub const TIMING_STEP_MS: i64 = 50;
/// `channel.echo_rho` and `channel.playback_share` round to 1 / this (0.05).
pub const SHARE_STEPS: f64 = 20.0;
/// `recent.room_speech_s` is at most this many seconds (the window it counts over).
pub const RECENT_WINDOW_S: u64 = 60;
/// `recent.unanswered` is at most this many finals.: 40, was 9. A television minute sat at 9 (the
/// count at a final over 964 sessions: p50 12, p99 29, max 38), so the member could not tell a busy minute
/// from a television evening; 40 is above every count seen and still two characters on the wire.
pub const UNANSWERED_MAX: u64 = 40;

/// The gap from vulpine falling silent to the speech onset, and how much of the utterance the partial covers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateTiming {
    pub onset_gap_ms: Option<i64>,
    pub speech_ms: Option<i64>,
}

/// Vulpine's own audio in the mic (echo correlation, playback share) and the speech's level over the room's floor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct StateChannel {
    pub echo_rho: Option<f64>,
    pub playback_share: Option<f64>,
    pub level_db: Option<i64>,
}

/// The room's last minute before the onset: speech that was not vulpine, and finals nothing answered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateRecent {
    pub room_speech_s: Option<i64>,
    pub unanswered: Option<i64>,
}

/// What the gateway measured at the ask, before the shared rounding. `None` is "not known now".
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct RawFields {
    /// Milliseconds since vulpine's shipped audio fell silent, read at the ask (0 while audible); `None` when vulpine has
    /// said nothing on this session.
    pub ended_ms_ago: Option<u64>,
    /// Milliseconds from the speech onset to the ask; `None` when the span has no start.
    pub speech_ms: Option<u64>,
    /// The state carries `assistant_last_said` (vulpine said something recent).
    pub last_said: bool,
    /// `EchoRefEstimator::corroborate`'s rho; `None` when it refused.
    pub echo_rho: Option<f64>,
    /// The open span's playback share (the context block's `playback.share`).
    pub playback_share: Option<f64>,
    /// The open span's peak over the 60 s floor (the context block's `level.over_floor_db`).
    pub level_over_floor_db: Option<f64>,
    /// Milliseconds of room speech (not under vulpine's playback) in the 60 s before the onset.
    pub room_speech_ms: Option<u64>,
    /// Finals in the 60 s before the onset that neither committed nor drew a reply.
    pub unanswered: Option<u64>,
}

/// The three objects a v4 state carries.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct StateFields {
    pub timing: StateTiming,
    pub channel: StateChannel,
    pub recent: StateRecent,
}

/// Round half away from zero to a multiple of `step` (integers).
pub fn round_to_step(value: i64, step: i64) -> i64 {
    if step <= 0 {
        return value;
    }
    let step_u = step as u64;
    let q = value.unsigned_abs().saturating_add(step_u / 2) / step_u;
    let rounded = q.saturating_mul(step_u);
    if value < 0 {
        let max_neg = (i64::MIN.unsigned_abs() / step_u) * step_u;
        let clamped = rounded.min(max_neg);
        if clamped == i64::MIN.unsigned_abs() {
            i64::MIN
        } else {
            -(clamped as i64)
        }
    } else {
        let max_pos = ((i64::MAX as u64) / step_u) * step_u;
        rounded.min(max_pos) as i64
    }
}

/// Round half away from zero to a multiple of 1 / `steps`, written as k / steps so the shortest decimal is exact
/// ("0.35", never "0.35000000000000003"), the same bytes Python's `json` writes for the same k / steps; -0.0 is 0.0.
pub fn round_to_fraction(value: f64, steps: f64) -> f64 {
    if !value.is_finite() || !steps.is_finite() || steps <= 0.0 {
        return 0.0;
    }
    // `+ 0.0` writes -0.0 as 0.0 (Python's builder does the same).
    let out = (value * steps).round() / steps + 0.0;
    if out.is_finite() {
        out
    } else {
        value + 0.0
    }
}

impl RawFields {
    /// The shared rounding and clamps (table).
    pub fn rounded(&self) -> StateFields {
        let speech_ms = self
            .speech_ms
            .map(|ms| i64::try_from(ms).unwrap_or(i64::MAX));
        let onset_gap_ms = match (self.ended_ms_ago, speech_ms, self.last_said) {
            (Some(ended), Some(speech), true) => {
                let ended = i64::try_from(ended).unwrap_or(i64::MAX);
                Some(
                    round_to_step(ended.saturating_sub(speech), TIMING_STEP_MS)
                        .clamp(ONSET_GAP_MIN_MS, ONSET_GAP_MAX_MS),
                )
            }
            _ => None,
        };
        let finite = |v: Option<f64>| v.filter(|v| v.is_finite());
        StateFields {
            timing: StateTiming {
                onset_gap_ms,
                speech_ms: speech_ms.map(|ms| round_to_step(ms, TIMING_STEP_MS)),
            },
            channel: StateChannel {
                echo_rho: finite(self.echo_rho)
                    .map(|rho| round_to_fraction(rho.clamp(-1.0, 1.0), SHARE_STEPS)),
                playback_share: finite(self.playback_share)
                    .map(|share| round_to_fraction(share.clamp(0.0, 1.0), SHARE_STEPS)),
                level_db: finite(self.level_over_floor_db).map(|db| db.round() as i64),
            },
            recent: StateRecent {
                room_speech_s: self.room_speech_ms.map(|ms| {
                    let s = round_to_step(i64::try_from(ms).unwrap_or(i64::MAX), 1_000) / 1_000;
                    s.min(RECENT_WINDOW_S as i64)
                }),
                unanswered: self
                    .unanswered
                    .map(|n| i64::try_from(n.min(UNANSWERED_MAX)).unwrap_or(0)),
            },
        }
    }
}

/// Keep at most the trailing `max_len` items of a state sequence in order.
pub fn trim_state_keep_tail<T: Clone>(items: &[T], max_len: usize) -> Vec<T> {
    if max_len == 0 {
        return Vec::new();
    }
    let start = items.len().saturating_sub(max_len);
    items[start..].to_vec()
}

#[cfg(test)]
mod tests {
    use super::trim_state_keep_tail;

    #[test]
    fn trim_state_keep_tail_preserves_trailing_items() {
        assert_eq!(trim_state_keep_tail::<i32>(&[], 3), Vec::<i32>::new());
        assert_eq!(trim_state_keep_tail(&[1, 2, 3], 0), Vec::<i32>::new());
        assert_eq!(trim_state_keep_tail(&[1, 2, 3, 4, 5], 3), vec![3, 4, 5]);
        assert_eq!(trim_state_keep_tail(&[1, 2, 3], 3), vec![1, 2, 3]);
        assert_eq!(trim_state_keep_tail(&[1, 2, 3], 10), vec![1, 2, 3]);
    }
}
