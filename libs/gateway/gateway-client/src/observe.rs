//! The observer's side of observe-session mode
//! as a shell-neutral state machine, so a phone shell (the
//! `vulpine-observe` example, a GPUI pane, an FFI host) follows another live
//! session the way the TypeScript TUI does (a frontend `--observe`) and a test
//! drives it over the in-memory pipe.
//!
//! [`ObserveFollow`] asks to observe once per accepted bind (a reconnect asks
//! again), keeps the observed session's id and whether a dialog is open on
//! it, holds the observed reply per turn, and turns each event into the
//! marked lines the TUI draws (`◦ You`, `◦ Fox`, `◦ ask`). It sends nothing
//! itself: [`ObserveStep::ask`] says when to call
//! [`crate::GatewayClient::observe`], and [`ObserveFollow::answer_target`]
//! names the session an `observed_answer` would go to.

use std::collections::HashMap;

use vulpine_protocol::ServerEvent;

use crate::ClientEvent;

/// What one event asks of the shell.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ObserveStep {
    /// The lines to print, in order.
    pub lines: Vec<String>,
    /// `Some(wanted)`: send `observe_session` now (`None` inside = the sole
    /// live session that is not a ui).
    pub ask: Option<Option<String>>,
}

const MAX_TRACKED_REPLIES: usize = 64;
const MAX_REPLY_BYTES: usize = 256 * 1024;

/// The observer's state across binds.
#[derive(Debug, Clone)]
pub struct ObserveFollow {
    wanted: Option<String>,
    following: Option<String>,
    dialog: Option<String>,
    replies: HashMap<String, String>,
}

impl ObserveFollow {
    /// `wanted`: the session id to follow, or `None` for the sole live
    /// session that is not a ui (the Glyph's).
    pub fn new(wanted: Option<String>) -> Self {
        Self {
            wanted,
            following: None,
            dialog: None,
            replies: HashMap::new(),
        }
    }

    /// The session this client follows now.
    pub fn following(&self) -> Option<&str> {
        self.following.as_deref()
    }

    /// The method of the dialog open on the observed session, if any.
    pub fn open_dialog(&self) -> Option<&str> {
        self.dialog.as_deref()
    }

    /// The session an `observed_answer` would go to: the followed one, while
    /// a dialog is open on it.
    pub fn answer_target(&self) -> Option<&str> {
        self.dialog.as_ref().and(self.following.as_deref())
    }

    pub fn on_event(&mut self, event: &ClientEvent) -> ObserveStep {
        let mut step = ObserveStep::default();
        match event {
            ClientEvent::Bound { resumed, .. } => {
                step.lines.push(format!(
                    "bound ({})",
                    if *resumed { "resumed" } else { "fresh" }
                ));
                step.ask = Some(self.wanted.clone());
            }
            ClientEvent::Disconnected { reason } => {
                self.lost();
                step.lines.push(format!("disconnected: {reason:?}"));
            }
            ClientEvent::OwnerHeld { code } => step.lines.push(format!("held: {code}")),
            ClientEvent::Server(event) => self.on_server(event, &mut step.lines),
            _ => {}
        }
        step
    }

    fn lost(&mut self) {
        self.following = None;
        self.dialog = None;
        self.replies.clear();
    }

    fn on_server(&mut self, event: &ServerEvent, lines: &mut Vec<String>) {
        match event {
            ServerEvent::ObserveStarted { session_id } => {
                self.lost();
                self.following = Some(session_id.clone());
                lines.push(format!("observing {session_id}"));
            }
            ServerEvent::ObserveEnded { session_id, reason } => {
                if self.following.as_deref() == Some(session_id.as_str()) {
                    self.lost();
                }
                lines.push(format!("observe ended: {session_id} ({reason})"));
            }
            ServerEvent::Observed { session_id, event } => {
                if self.following.as_deref() == Some(session_id.as_str()) {
                    self.on_observed(event, lines);
                }
            }
            // the gateway resynced this observer after a
            // lag. A reply held in pieces lost some of them, so it is dropped
            // rather than drawn short; the dialog's state comes again with
            // the session's next presence or dialog event.
            ServerEvent::ObserveLagged {
                session_id,
                skipped,
            } if self.following.as_deref() == Some(session_id.as_str()) => {
                self.replies.clear();
                let noun = if *skipped == 1 { "event" } else { "events" };
                lines.push(format!(
                    "fell behind {session_id}: {skipped} {noun} missed; caught up to now"
                ));
            }
            ServerEvent::Error { code, message, .. } if code.starts_with("observe") => {
                lines.push(format!("error: {code}: {message}"));
            }
            _ => {}
        }
    }

    fn on_observed(&mut self, event: &ServerEvent, lines: &mut Vec<String>) {
        match event {
            ServerEvent::UserTranscript {
                text, final_: true, ..
            } => lines.push(format!("◦ You: {text}")),
            ServerEvent::AssistantDelta { turn_id, delta } => {
                if !self.replies.contains_key(turn_id) && self.replies.len() >= MAX_TRACKED_REPLIES
                {
                    return;
                }
                let entry = self.replies.entry(turn_id.clone()).or_default();
                let remaining = MAX_REPLY_BYTES.saturating_sub(entry.len());
                if remaining > 0 {
                    if delta.len() <= remaining {
                        entry.push_str(delta);
                    } else {
                        let mut end = remaining;
                        while end > 0 && !delta.is_char_boundary(end) {
                            end -= 1;
                        }
                        entry.push_str(&delta[..end]);
                    }
                }
            }
            ServerEvent::TurnCompleted { turn_id } => {
                if let Some(text) = self.replies.remove(turn_id) {
                    lines.push(format!("◦ Fox: {}", text.trim()));
                }
            }
            ServerEvent::BrainUiRequest {
                method,
                title,
                options,
                ..
            } => {
                self.dialog = Some(method.clone());
                lines.push(format!(
                    "◦ ask ({method}): {title} [{}]",
                    options.join(" | ")
                ));
            }
            ServerEvent::BrainUiAnswered {
                method,
                outcome,
                answered_by,
            } => {
                self.dialog = None;
                lines.push(format!("◦ {method}: {outcome} by {answered_by}"));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_protocol::ClientOwnerReceipt;

    fn bound() -> ClientEvent {
        ClientEvent::Bound {
            owner: ClientOwnerReceipt {
                owner_id: "o".into(),
                resume_token: "t".into(),
                lease_generation: 1,
            },
            resumed: false,
            features: Vec::new(),
            input_sample_rate_hz: 24_000,
        }
    }

    fn server(event: ServerEvent) -> ClientEvent {
        ClientEvent::Server(Box::new(event))
    }

    fn observed(event: ServerEvent) -> ClientEvent {
        server(ServerEvent::Observed {
            session_id: "g1".into(),
            event: Box::new(event),
        })
    }

    #[test]
    fn it_asks_once_per_bind_and_forgets_on_a_drop() {
        let mut follow = ObserveFollow::new(Some("g1".into()));
        assert_eq!(follow.on_event(&bound()).ask, Some(Some("g1".into())));
        follow.on_event(&server(ServerEvent::ObserveStarted {
            session_id: "g1".into(),
        }));
        assert_eq!(follow.following(), Some("g1"));
        follow.on_event(&observed(ServerEvent::BrainUiRequest {
            method: "confirm".into(),
            title: "Send it?".into(),
            options: vec!["yes".into(), "no".into()],
            timeout_ms: 30_000,
        }));
        assert_eq!(follow.answer_target(), Some("g1"));
        let step = follow.on_event(&ClientEvent::Disconnected {
            reason: crate::DisconnectReason::Closed {
                code: Some(1000),
                reason: String::new(),
            },
        });
        assert_eq!(step.ask, None);
        assert_eq!((follow.following(), follow.answer_target()), (None, None));
        assert_eq!(follow.on_event(&bound()).ask, Some(Some("g1".into())));
    }

    /// A lag is one line; the reply it cut is not drawn short.
    #[test]
    fn a_lag_is_said_and_drops_the_cut_reply() {
        let mut follow = ObserveFollow::new(None);
        follow.on_event(&server(ServerEvent::ObserveStarted {
            session_id: "g1".into(),
        }));
        follow.on_event(&observed(ServerEvent::AssistantDelta {
            turn_id: "t1".into(),
            delta: "Ten ".into(),
        }));
        let step = follow.on_event(&server(ServerEvent::ObserveLagged {
            session_id: "g1".into(),
            skipped: 40,
        }));
        assert_eq!(
            step.lines,
            vec!["fell behind g1: 40 events missed; caught up to now".to_string()]
        );
        assert_eq!(follow.following(), Some("g1"), "the observation carries on");
        let step = follow.on_event(&observed(ServerEvent::TurnCompleted {
            turn_id: "t1".into(),
        }));
        assert!(step.lines.is_empty(), "no half reply: {:?}", step.lines);
    }

    #[test]
    fn an_event_of_another_session_is_not_drawn() {
        let mut follow = ObserveFollow::new(None);
        follow.on_event(&server(ServerEvent::ObserveStarted {
            session_id: "g1".into(),
        }));
        let step = follow.on_event(&server(ServerEvent::Observed {
            session_id: "other".into(),
            event: Box::new(ServerEvent::TurnCompleted {
                turn_id: "t".into(),
            }),
        }));
        assert!(step.lines.is_empty());
    }
}
