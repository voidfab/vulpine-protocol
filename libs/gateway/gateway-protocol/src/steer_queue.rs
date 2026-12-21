//! The brain's queue while a turn runs, for a frontend that shows it. pi keeps two queues for the
//! running turn: steering messages (taken in after the turn's current tool calls) and follow-ups (taken in once it
//! ends). The gateway sends a declaring frontend each change as `queue_update { steering, follow_up }` (the texts,
//! bounded here: they are the operator's own words), and reads `queue_steer { text, follow_up }` (queue one more)
//! and `queue_clear` (drop every queued message). All three ride the hello feature `steer_queue`: offered by the
//! gateway, declared by the frontend (opt-in, since the texts are operator text); additive within protocol 5.

/// The hello feature both sides name for the queue's texts and its two controls.
pub const STEER_QUEUE_FEATURE: &str = "steer_queue";

/// The most messages of each queue a `queue_update` carries (the newest are dropped past it).
pub const QUEUE_MESSAGES_MAX: usize = 8;

/// The most characters of one queued message a `queue_update` carries (cut with an ellipsis).
pub const QUEUE_MESSAGE_CHARS: usize = 280;

/// The most characters a `queue_steer` text may have (a longer one is refused, not cut).
pub const QUEUE_STEER_CHARS: usize = 2000;

/// One queue as a `queue_update` carries it: at most [`QUEUE_MESSAGES_MAX`] messages, each on one line and at most
/// [`QUEUE_MESSAGE_CHARS`] characters.
pub fn bounded_queue<S: AsRef<str>>(messages: &[S]) -> Vec<String> {
    messages
        .iter()
        .take(QUEUE_MESSAGES_MAX)
        .map(|m| {
            let line = m.as_ref().split_whitespace().collect::<Vec<_>>().join(" ");
            if line.chars().count() <= QUEUE_MESSAGE_CHARS {
                line
            } else {
                let kept: String = line.chars().take(QUEUE_MESSAGE_CHARS - 1).collect();
                format!("{}\u{2026}", kept.trim_end())
            }
        })
        .collect()
}
