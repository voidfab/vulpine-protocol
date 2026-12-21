use std::time::Duration;

use tokio::time::Instant;
use vulpine_protocol::link_close::{self, GatewayCloseKind};

pub const DEFAULT_REFUSAL_STAND_DOWN_THRESHOLD: u32 = 2;
pub const MAX_REFUSAL_THRESHOLD: u32 = 100;
pub const DEFAULT_RECONNECT_STABLE_UPTIME: Duration = Duration::from_secs(30);
const MAX_CLOSE_DETAIL_CHARS: usize = 123;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClosePolicyConfig {
    pub refusal_stand_down_threshold: u32,
    pub reconnect_stable_uptime: Duration,
}

impl Default for ClosePolicyConfig {
    fn default() -> Self {
        Self {
            refusal_stand_down_threshold: DEFAULT_REFUSAL_STAND_DOWN_THRESHOLD,
            reconnect_stable_uptime: DEFAULT_RECONNECT_STABLE_UPTIME,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinkRefusedReason {
    Unauthorized,
    Forbidden,
    Superseded,
    ProtocolMismatch,
}

impl LinkRefusedReason {
    pub const fn code(self) -> u16 {
        match self {
            Self::Unauthorized => link_close::UNAUTHORIZED,
            Self::Forbidden => link_close::FORBIDDEN,
            Self::Superseded => link_close::SUPERSEDED,
            Self::ProtocolMismatch => link_close::PROTOCOL_MISMATCH,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unauthorized => link_close::UNAUTHORIZED_REASON,
            Self::Forbidden => link_close::FORBIDDEN_REASON,
            Self::Superseded => link_close::SUPERSEDED_REASON,
            Self::ProtocolMismatch => link_close::PROTOCOL_MISMATCH_REASON,
        }
    }

    pub const fn retry_on_online(self) -> bool {
        !matches!(self, Self::ProtocolMismatch)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkRefusedState {
    pub code: u16,
    pub reason: LinkRefusedReason,
    pub detail: String,
    pub refusals: u32,
    pub retry_on_online: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClosePolicyState {
    pub consecutive_refusals: u32,
    pub stand_down: Option<LinkRefusedState>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClosePolicyInput<'a> {
    pub code: Option<u16>,
    pub reason: Option<&'a str>,
    pub heartbeat_fast_retry_used: bool,
    pub refusal_threshold: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClosePolicyOutcome {
    Retry {
        kind: Option<GatewayCloseKind>,
        immediate: bool,
        state: ClosePolicyState,
    },
    StandDown {
        kind: LinkRefusedReason,
        refused: LinkRefusedState,
        state: ClosePolicyState,
    },
}

pub fn normalize_refusal_threshold(value: Option<u32>) -> u32 {
    match value {
        Some(v) if v >= 1 => v.min(MAX_REFUSAL_THRESHOLD),
        _ => DEFAULT_REFUSAL_STAND_DOWN_THRESHOLD,
    }
}

pub fn sanitize_close_detail(raw: Option<&str>, fallback: &str) -> String {
    let Some(raw) = raw else {
        return fallback.to_owned();
    };
    let mut cleaned = String::with_capacity(raw.len().min(MAX_CLOSE_DETAIL_CHARS));
    let mut chars = raw.chars().peekable();
    let mut prev_space = true;
    let mut count = 0usize;
    while let Some(ch) = chars.next() {
        // Strip ANSI CSI (`ESC [` / `\u{9b}`) and 2-byte ESC sequences before filtering controls.
        if ch == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            } else {
                while let Some(&c) = chars.peek() {
                    chars.next();
                    if ('0'..='~').contains(&c) {
                        break;
                    }
                    if !(' '..='/').contains(&c) {
                        break;
                    }
                }
            }
            if !prev_space && count < MAX_CLOSE_DETAIL_CHARS {
                cleaned.push(' ');
                prev_space = true;
                count += 1;
            }
            continue;
        }
        if ch == '\u{9b}' {
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
            if !prev_space && count < MAX_CLOSE_DETAIL_CHARS {
                cleaned.push(' ');
                prev_space = true;
                count += 1;
            }
            continue;
        }
        let unsafe_ctrl = ch <= '\u{1f}' || ('\u{7f}'..='\u{9f}').contains(&ch);
        if unsafe_ctrl || ch.is_whitespace() {
            if !prev_space && count < MAX_CLOSE_DETAIL_CHARS {
                cleaned.push(' ');
                prev_space = true;
                count += 1;
            }
            continue;
        }
        if count >= MAX_CLOSE_DETAIL_CHARS {
            break;
        }
        cleaned.push(ch);
        prev_space = false;
        count += 1;
    }
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.to_owned()
    }
}

pub fn evaluate_gateway_close(
    state: &ClosePolicyState,
    input: ClosePolicyInput<'_>,
) -> ClosePolicyOutcome {
    let kind = link_close::classify(input.code, input.reason);
    match kind {
        Some(GatewayCloseKind::ProtocolMismatch) => {
            let reason = LinkRefusedReason::ProtocolMismatch;
            let refused = LinkRefusedState {
                code: reason.code(),
                reason,
                detail: sanitize_close_detail(input.reason, reason.as_str()),
                refusals: 1,
                retry_on_online: false,
            };
            ClosePolicyOutcome::StandDown {
                kind: reason,
                state: ClosePolicyState {
                    consecutive_refusals: 0,
                    stand_down: Some(refused.clone()),
                },
                refused,
            }
        }
        Some(GatewayCloseKind::Superseded) => {
            let reason = LinkRefusedReason::Superseded;
            let refused = LinkRefusedState {
                code: reason.code(),
                reason,
                detail: sanitize_close_detail(input.reason, reason.as_str()),
                refusals: 1,
                retry_on_online: true,
            };
            ClosePolicyOutcome::StandDown {
                kind: reason,
                state: ClosePolicyState {
                    consecutive_refusals: 0,
                    stand_down: Some(refused.clone()),
                },
                refused,
            }
        }
        Some(GatewayCloseKind::Unauthorized | GatewayCloseKind::Forbidden) => {
            let reason = if kind == Some(GatewayCloseKind::Unauthorized) {
                LinkRefusedReason::Unauthorized
            } else {
                LinkRefusedReason::Forbidden
            };
            let refusals = state.consecutive_refusals.saturating_add(1);
            let threshold = normalize_refusal_threshold(input.refusal_threshold);
            if refusals >= threshold {
                let refused = LinkRefusedState {
                    code: reason.code(),
                    reason,
                    detail: sanitize_close_detail(input.reason, reason.as_str()),
                    refusals,
                    retry_on_online: true,
                };
                ClosePolicyOutcome::StandDown {
                    kind: reason,
                    state: ClosePolicyState {
                        consecutive_refusals: refusals,
                        stand_down: Some(refused.clone()),
                    },
                    refused,
                }
            } else {
                ClosePolicyOutcome::Retry {
                    kind,
                    immediate: false,
                    state: ClosePolicyState {
                        consecutive_refusals: refusals,
                        stand_down: None,
                    },
                }
            }
        }
        other => {
            let immediate = other == Some(GatewayCloseKind::HeartbeatTimeout)
                && !input.heartbeat_fast_retry_used;
            ClosePolicyOutcome::Retry {
                kind: other,
                immediate,
                state: ClosePolicyState::default(),
            }
        }
    }
}

pub fn has_stable_bound_uptime(
    bound_at: Option<Instant>,
    now: Instant,
    threshold: Duration,
) -> bool {
    bound_at
        .and_then(|at| now.checked_duration_since(at))
        .is_some_and(|elapsed| elapsed >= threshold)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_refusal_stand_down_superseded_fatal_and_retryable_codes() {
        let s0 = ClosePolicyState::default();
        let ClosePolicyOutcome::Retry {
            kind,
            immediate,
            state: s1,
        } = evaluate_gateway_close(
            &s0,
            ClosePolicyInput {
                code: Some(link_close::UNAUTHORIZED),
                reason: Some("token revoked"),
                heartbeat_fast_retry_used: false,
                refusal_threshold: None,
            },
        )
        else {
            panic!("first 4401 retries");
        };
        assert_eq!(kind, Some(GatewayCloseKind::Unauthorized));
        assert!(!immediate);
        assert_eq!(s1.consecutive_refusals, 1);

        let ClosePolicyOutcome::StandDown {
            kind,
            refused,
            state: s2,
        } = evaluate_gateway_close(
            &s1,
            ClosePolicyInput {
                code: Some(link_close::FORBIDDEN),
                reason: Some("access denied"),
                heartbeat_fast_retry_used: false,
                refusal_threshold: None,
            },
        )
        else {
            panic!("second auth refusal stands down");
        };
        assert_eq!(kind, LinkRefusedReason::Forbidden);
        assert_eq!(refused.code, 4403);
        assert_eq!(refused.refusals, 2);
        assert!(refused.retry_on_online);
        assert_eq!(s2.stand_down, Some(refused));

        let ClosePolicyOutcome::StandDown { refused, .. } = evaluate_gateway_close(
            &s0,
            ClosePolicyInput {
                code: Some(link_close::SUPERSEDED),
                reason: Some("replaced"),
                heartbeat_fast_retry_used: false,
                refusal_threshold: None,
            },
        ) else {
            panic!("4409 superseded stands down immediately");
        };
        assert_eq!(refused.reason, LinkRefusedReason::Superseded);
        assert!(refused.retry_on_online);

        let ClosePolicyOutcome::Retry { kind, .. } = evaluate_gateway_close(
            &s1,
            ClosePolicyInput {
                code: Some(link_close::WRITE_STALLED),
                reason: Some(link_close::WRITE_STALLED_REASON),
                heartbeat_fast_retry_used: false,
                refusal_threshold: None,
            },
        ) else {
            panic!("4409 write_stalled never stands down");
        };
        assert_eq!(kind, None);

        let ClosePolicyOutcome::StandDown { refused, .. } = evaluate_gateway_close(
            &s0,
            ClosePolicyInput {
                code: Some(link_close::PROTOCOL_MISMATCH),
                reason: None,
                heartbeat_fast_retry_used: false,
                refusal_threshold: None,
            },
        ) else {
            panic!("4426 is fatal no-retry");
        };
        assert_eq!(refused.code, 4426);
        assert!(!refused.retry_on_online);
        assert_eq!(refused.detail, "protocol_mismatch");

        let ClosePolicyOutcome::Retry {
            kind,
            immediate,
            state,
        } = evaluate_gateway_close(
            &s1,
            ClosePolicyInput {
                code: Some(link_close::RATE_LIMITED),
                reason: Some("slow down"),
                heartbeat_fast_retry_used: false,
                refusal_threshold: None,
            },
        )
        else {
            panic!("4429 retries");
        };
        assert_eq!(kind, Some(GatewayCloseKind::RateLimited));
        assert!(!immediate);
        assert_eq!(state.consecutive_refusals, 0);
    }

    #[test]
    fn sanitizes_untrusted_close_details_and_checks_stable_bound_uptime() {
        let dirty = "\x1b[31mbad\x1b[0m\r\n\tgateway\x07  reason";
        assert_eq!(
            sanitize_close_detail(Some(dirty), "fallback"),
            "bad gateway reason"
        );
        assert_eq!(
            sanitize_close_detail(Some("   \x1b[2J  "), "fallback"),
            "fallback"
        );
        let long = "x".repeat(200);
        assert_eq!(sanitize_close_detail(Some(&long), "fallback").len(), 123);

        let start = Instant::now();
        assert!(!has_stable_bound_uptime(
            None,
            start,
            DEFAULT_RECONNECT_STABLE_UPTIME
        ));
        assert!(!has_stable_bound_uptime(
            Some(start),
            start + Duration::from_secs(29),
            DEFAULT_RECONNECT_STABLE_UPTIME,
        ));
        assert!(has_stable_bound_uptime(
            Some(start),
            start + Duration::from_secs(30),
            DEFAULT_RECONNECT_STABLE_UPTIME,
        ));
        assert!(has_stable_bound_uptime(Some(start), start, Duration::ZERO));
    }
}
