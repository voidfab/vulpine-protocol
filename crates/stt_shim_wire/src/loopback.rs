//! The upstream rule every loopback shim keeps: raw room audio and reply text stay on this machine.
//!
//! An implementation that receives raw audio or reply text stays local until its owner trusts its
//! egress. A server elsewhere is reached through a tunnel, which the user sets up and owns.

use std::{
    error::Error,
    fmt,
    net::{Ipv4Addr, Ipv6Addr},
};

/// Maximum accepted upstream URL length (4 KiB).
pub const MAX_UPSTREAM_URL_BYTES: usize = 4096;

/// A validated loopback upstream url split into its host (without IPv6 brackets), optional explicit non-zero port, and
/// path/query suffix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopbackUrl<'a> {
    /// Loopback host: `localhost`, an IPv4 address in `127.0.0.0/8`, or `::1`.
    pub host: &'a str,
    /// Explicit non-zero port if present in the authority.
    pub port: Option<u16>,
    /// Remainder after the authority (empty, or starting with `/` or `?`).
    pub path_and_query: &'a str,
}

/// Why an upstream url was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum UpstreamUrlError {
    /// The url is not `ws://` (a `wss://` to loopback buys nothing and needs a certificate).
    NotWs { url: String },
    /// The url does not start with the required plain loopback scheme (for example `http://`).
    WrongScheme { scheme: &'static str, url: String },
    /// The url's host is not `localhost`, `127.0.0.0/8` or `[::1]`, or its authority/port is invalid.
    NotLoopback { host: String },
}

impl fmt::Display for UpstreamUrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotWs { url } => write!(
                f,
                "the upstream must be a ws:// url, not {}",
                crate::wire::redact_url(url)
            ),
            Self::WrongScheme { scheme, url } => write!(
                f,
                "the upstream must be a plain {scheme}:// url, not {}",
                crate::wire::redact_url(url)
            ),
            Self::NotLoopback { host } => write!(
                f,
                "the upstream host {} is not loopback; traffic stays on this machine (tunnel a remote server)",
                crate::wire::redact_url(host)
            ),
        }
    }
}

impl Error for UpstreamUrlError {}

fn scheme_error(scheme: &'static str, url: &str) -> UpstreamUrlError {
    let redacted = crate::wire::redact_url(url);
    if scheme == "ws" {
        UpstreamUrlError::NotWs { url: redacted }
    } else {
        UpstreamUrlError::WrongScheme {
            scheme,
            url: redacted,
        }
    }
}

fn parse_port(port: &str) -> Option<u16> {
    if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    port.parse::<u16>().ok().filter(|&p| p > 0)
}

/// Validates that `url` uses `scheme://` on a loopback host (`localhost`, `127.0.0.0/8`, or `[::1]`), with no
/// whitespace, control/bidi characters, fragments, userinfo (`@`), backslashes, or invalid/zero port.
///
/// # Errors
/// The url has forbidden characters or a wrong scheme, or its host/authority is not a valid loopback endpoint.
pub fn parse_loopback_url<'a>(
    url: &'a str,
    scheme: &'static str,
) -> Result<LoopbackUrl<'a>, UpstreamUrlError> {
    if url.len() > MAX_UPSTREAM_URL_BYTES
        || url.bytes().any(|b| b <= 0x20 || b == 0x7f || b == b'#')
        || url
            .chars()
            .any(|c| c.is_control() || crate::wire::is_bidi_control(c))
    {
        return Err(scheme_error(scheme, url));
    }
    let Some(rest) = url.strip_prefix(scheme).and_then(|s| s.strip_prefix("://")) else {
        return Err(scheme_error(scheme, url));
    };
    let (authority, path_and_query) = match rest.find(['/', '?']) {
        Some(at) => rest.split_at(at),
        None => (rest, ""),
    };
    if authority.is_empty() || authority.contains(['@', '\\']) {
        return Err(UpstreamUrlError::NotLoopback {
            host: authority.to_string(),
        });
    }
    if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((host, after)) = bracketed.split_once(']') else {
            return Err(UpstreamUrlError::NotLoopback {
                host: authority.to_string(),
            });
        };
        let port = if after.is_empty() {
            None
        } else if let Some(p) = after.strip_prefix(':') {
            let Some(port) = parse_port(p) else {
                return Err(UpstreamUrlError::NotLoopback {
                    host: authority.to_string(),
                });
            };
            Some(port)
        } else {
            return Err(UpstreamUrlError::NotLoopback {
                host: authority.to_string(),
            });
        };
        if host.parse::<Ipv6Addr>().is_ok_and(|ip| ip.is_loopback()) {
            return Ok(LoopbackUrl {
                host,
                port,
                path_and_query,
            });
        }
        return Err(UpstreamUrlError::NotLoopback {
            host: authority.to_string(),
        });
    }
    if authority.contains(['[', ']']) {
        return Err(UpstreamUrlError::NotLoopback {
            host: authority.to_string(),
        });
    }
    let (host, port) = match authority.split_once(':') {
        Some((host, p)) => {
            let Some(port) = parse_port(p) else {
                return Err(UpstreamUrlError::NotLoopback {
                    host: host.to_string(),
                });
            };
            (host, Some(port))
        }
        None => (authority, None),
    };
    let loopback = host == "localhost" || host.parse::<Ipv4Addr>().is_ok_and(|ip| ip.is_loopback());
    if loopback {
        Ok(LoopbackUrl {
            host,
            port,
            path_and_query,
        })
    } else {
        Err(UpstreamUrlError::NotLoopback {
            host: host.to_string(),
        })
    }
}

/// Validates and parses a plain `ws://` loopback upstream url.
///
/// # Errors
/// The url is not `ws://`, or its host/authority is not loopback.
pub fn parse_ws_upstream(url: &str) -> Result<LoopbackUrl<'_>, UpstreamUrlError> {
    parse_loopback_url(url, "ws")
}

/// Takes `url` only when it is `ws://` on a loopback host, in any spelling: `localhost`, an IPv4 loopback address or a
/// bracketed `[::1]`, with or without a port, path and query.
///
/// # Errors
/// The url is not `ws://`, or its host is not loopback.
pub fn check_ws_upstream(url: &str) -> Result<(), UpstreamUrlError> {
    parse_ws_upstream(url).map(|_| ())
}

/// Validates and parses a plain `http://` loopback upstream url.
///
/// # Errors
/// The url is not `http://`, or its host/authority is not loopback.
pub fn parse_http_upstream(url: &str) -> Result<LoopbackUrl<'_>, UpstreamUrlError> {
    parse_loopback_url(url, "http")
}

/// Takes `url` only when it is `http://` on a loopback host, in any spelling: `localhost`, an IPv4 loopback address or
/// a bracketed `[::1]`, with or without a port, path and query.
///
/// # Errors
/// The url is not `http://`, or its host is not loopback.
pub fn check_http_upstream(url: &str) -> Result<(), UpstreamUrlError> {
    parse_http_upstream(url).map(|_| ())
}
