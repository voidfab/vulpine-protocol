//! The gateway's side of a frontend's WebSocket link: what the Admin's Live sessions row shows
//! of it, and the close codes the gateway names when it ends a link itself.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A frontend's WebSocket link on its Admin row: the
/// pings the gateway sent (`[frontend] heartbeat_interval_ms`), the pongs
/// that answered one of them and when the last came (Unix ms; the Admin
/// shows its age), and the observe lags this observer resynced (each one an
/// `observe_lagged` event and a fresh presence) with the events they
/// skipped. Counts only.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminLinkHealth {
    #[ts(type = "number")]
    pub pings_sent: u64,
    #[ts(type = "number")]
    pub pongs: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable, type = "number")]
    pub last_pong_at_ms: Option<u64>,
    pub observe_resyncs: u32,
    #[ts(type = "number")]
    pub observe_skipped: u64,
}

/// /: named RFC 6455 private-range (44xx/4500) close codes the
/// gateway sends when ending a frontend link, plus their classification into
/// retryable vs fatal stand-down reasons (matching `libs/gateway/gateway-client-ts/src/closePolicy.ts`).
pub mod link_close {
    pub const PROTOCOL_ERROR: u16 = 4400;
    pub const PROTOCOL_ERROR_REASON: &str = "protocol_error";
    pub const UNAUTHORIZED: u16 = 4401;
    pub const UNAUTHORIZED_REASON: &str = "unauthorized";
    pub const FORBIDDEN: u16 = 4403;
    pub const FORBIDDEN_REASON: &str = "forbidden";
    /// No frame of any kind came back within `[frontend] pong_deadline_ms`
    /// of a gateway ping: the peer is gone or half-open.
    pub const HEARTBEAT_TIMEOUT: u16 = 4408;
    /// The close frame's reason for [`HEARTBEAT_TIMEOUT`].
    pub const HEARTBEAT_TIMEOUT_REASON: &str = "heartbeat_timeout";
    /// A newer connection superseded this frontend link.
    pub const SUPERSEDED: u16 = 4409;
    pub const SUPERSEDED_REASON: &str = "superseded";
    /// One frame could not be written within `[frontend] write_deadline_ms`:
    /// the peer stopped reading. Traced only; no close frame can be written.
    pub const WRITE_STALLED: u16 = 4409;
    /// The trace's word for [`WRITE_STALLED`].
    pub const WRITE_STALLED_REASON: &str = "write_stalled";
    /// Frontend protocol version is unsupported by the gateway (fatal, no retry).
    pub const PROTOCOL_MISMATCH: u16 = 4426;
    pub const PROTOCOL_MISMATCH_REASON: &str = "protocol_mismatch";
    pub const RATE_LIMITED: u16 = 4429;
    pub const RATE_LIMITED_REASON: &str = "rate_limited";
    pub const INTERNAL_ERROR: u16 = 4500;
    pub const INTERNAL_ERROR_REASON: &str = "internal_error";

    pub const FATAL_CODES: &[u16] = &[UNAUTHORIZED, FORBIDDEN, SUPERSEDED, PROTOCOL_MISMATCH];

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum GatewayCloseKind {
        ProtocolError,
        Unauthorized,
        Forbidden,
        HeartbeatTimeout,
        Superseded,
        ProtocolMismatch,
        RateLimited,
        InternalError,
    }

    impl GatewayCloseKind {
        pub const fn code(self) -> u16 {
            match self {
                Self::ProtocolError => PROTOCOL_ERROR,
                Self::Unauthorized => UNAUTHORIZED,
                Self::Forbidden => FORBIDDEN,
                Self::HeartbeatTimeout => HEARTBEAT_TIMEOUT,
                Self::Superseded => SUPERSEDED,
                Self::ProtocolMismatch => PROTOCOL_MISMATCH,
                Self::RateLimited => RATE_LIMITED,
                Self::InternalError => INTERNAL_ERROR,
            }
        }

        pub const fn as_str(self) -> &'static str {
            match self {
                Self::ProtocolError => PROTOCOL_ERROR_REASON,
                Self::Unauthorized => UNAUTHORIZED_REASON,
                Self::Forbidden => FORBIDDEN_REASON,
                Self::HeartbeatTimeout => HEARTBEAT_TIMEOUT_REASON,
                Self::Superseded => SUPERSEDED_REASON,
                Self::ProtocolMismatch => PROTOCOL_MISMATCH_REASON,
                Self::RateLimited => RATE_LIMITED_REASON,
                Self::InternalError => INTERNAL_ERROR_REASON,
            }
        }

        pub const fn is_fatal(self) -> bool {
            matches!(
                self,
                Self::Unauthorized | Self::Forbidden | Self::Superseded | Self::ProtocolMismatch
            )
        }
    }

    pub fn classify(code: Option<u16>, reason: Option<&str>) -> Option<GatewayCloseKind> {
        match code? {
            PROTOCOL_ERROR => Some(GatewayCloseKind::ProtocolError),
            UNAUTHORIZED => Some(GatewayCloseKind::Unauthorized),
            FORBIDDEN => Some(GatewayCloseKind::Forbidden),
            HEARTBEAT_TIMEOUT => Some(GatewayCloseKind::HeartbeatTimeout),
            SUPERSEDED => {
                // WRITE_STALLED is trace-only (4409); never misclassify it as superseded.
                if reason.is_some_and(|raw| raw.trim() == WRITE_STALLED_REASON) {
                    None
                } else {
                    Some(GatewayCloseKind::Superseded)
                }
            }
            PROTOCOL_MISMATCH => Some(GatewayCloseKind::ProtocolMismatch),
            RATE_LIMITED => Some(GatewayCloseKind::RateLimited),
            INTERNAL_ERROR => Some(GatewayCloseKind::InternalError),
            _ => None,
        }
    }

    pub fn is_fatal(code: Option<u16>, reason: Option<&str>) -> bool {
        classify(code, reason).is_some_and(GatewayCloseKind::is_fatal)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn classifies_named_codes_and_separates_fatal_from_retryable() {
            assert_eq!(FATAL_CODES, &[4401, 4403, 4409, 4426]);
            assert_eq!(
                classify(Some(4400), None),
                Some(GatewayCloseKind::ProtocolError)
            );
            assert_eq!(
                classify(Some(4401), None),
                Some(GatewayCloseKind::Unauthorized)
            );
            assert_eq!(
                classify(Some(4403), None),
                Some(GatewayCloseKind::Forbidden)
            );
            assert_eq!(
                classify(Some(4408), None),
                Some(GatewayCloseKind::HeartbeatTimeout)
            );
            assert_eq!(
                classify(Some(4409), Some("superseded")),
                Some(GatewayCloseKind::Superseded)
            );
            assert_eq!(classify(Some(4409), Some("write_stalled")), None);
            assert_eq!(classify(Some(4409), Some(" write_stalled ")), None);
            assert_eq!(
                classify(Some(4426), None),
                Some(GatewayCloseKind::ProtocolMismatch)
            );
            assert_eq!(
                classify(Some(4429), None),
                Some(GatewayCloseKind::RateLimited)
            );
            assert_eq!(
                classify(Some(4500), None),
                Some(GatewayCloseKind::InternalError)
            );

            for code in [4401, 4403, 4409, 4426] {
                assert!(is_fatal(Some(code), None), "code {code}");
            }
            assert!(!is_fatal(Some(4409), Some("write_stalled")));
            for code in [
                Some(4400),
                Some(4408),
                Some(4429),
                Some(4500),
                Some(1000),
                None,
            ] {
                assert!(!is_fatal(code, None), "code {code:?}");
            }
        }
    }
}
