//! The route race, the Client Core's
//! (libs/gateway/gateway-client-ts/src/index.ts `raceGatewayRoutes`) in
//! Rust. Every way to reach the same gateway (the relay hop on loopback, the
//! LAN address, a failover host) is dialed at once; the first route whose
//! FIRST frame is a gateway `hello` wins and the others are dropped. An
//! opened socket proves nothing (the relay hop accepts before its own leg
//! reaches the gateway); the hello does. A route whose first frame is
//! anything else, that closes, or that says nothing for the hello timeout is
//! out; when every route is out the dial fails as a single dial would.
//!
//! The owner receipt stays keyed on the config's `gateway_url`, and the
//! winner's reach (the shell's word on that route, bounded) rides the
//! client's hello, as the Core's does.

use std::time::Duration;

use futures_util::stream::FuturesUnordered;
use futures_util::StreamExt;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;
use vulpine_protocol::ClientReach;

use crate::worker::{connect, Socket};
use crate::{Dialer, DisconnectReason};

/// One way to reach the gateway, and the shell's word on which reach route it
/// rides (`None` when the shell does not know; then the hello names none).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayRoute {
    pub url: String,
    pub reach: Option<ClientReach>,
}

impl GatewayRoute {
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            reach: None,
        }
    }

    pub fn with_reach(mut self, reach: ClientReach) -> Self {
        self.reach = Some(reach);
        self
    }
}

/// What kind of hop a route is, for the `route_won` row (never the host
/// itself): the Core's `gatewayRouteKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteKind {
    /// The relay hop or a local gateway.
    Loopback,
    /// A private address or a `.local` name.
    Lan,
    Remote,
    Invalid,
}

impl RouteKind {
    pub fn as_str(self) -> &'static str {
        match self {
            RouteKind::Loopback => "loopback",
            RouteKind::Lan => "lan",
            RouteKind::Remote => "remote",
            RouteKind::Invalid => "invalid",
        }
    }
}

/// The kind of hop a `ws://` or `wss://` URL names.
pub fn route_kind(url: &str) -> RouteKind {
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return RouteKind::Invalid;
    }
    let Some(rest) = url
        .strip_prefix("ws://")
        .or_else(|| url.strip_prefix("wss://"))
    else {
        return RouteKind::Invalid;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if validate_authority(authority).is_err() {
        return RouteKind::Invalid;
    }
    let raw_host = match authority.strip_prefix('[') {
        Some(v6) => {
            let Some((inside, _)) = v6.split_once(']') else {
                return RouteKind::Invalid;
            };
            inside
        }
        None => authority.split(':').next().unwrap_or_default(),
    };
    let host = raw_host.to_ascii_lowercase();
    if host.is_empty() {
        return RouteKind::Invalid;
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(v4) => classify_v4(v4),
            std::net::IpAddr::V6(v6) => {
                if v6.is_loopback() {
                    RouteKind::Loopback
                } else if let Some(v4) = v6.to_ipv4_mapped() {
                    classify_v4(v4)
                } else if (v6.segments()[0] & 0xfe00) == 0xfc00
                    || (v6.segments()[0] & 0xffc0) == 0xfe80
                {
                    RouteKind::Lan
                } else {
                    RouteKind::Remote
                }
            }
        };
    }
    if host == "localhost" {
        RouteKind::Loopback
    } else if host.ends_with(".local") {
        RouteKind::Lan
    } else {
        RouteKind::Remote
    }
}

fn classify_v4(v4: std::net::Ipv4Addr) -> RouteKind {
    if v4.is_loopback() {
        RouteKind::Loopback
    } else if v4.is_private() || v4.is_link_local() {
        RouteKind::Lan
    } else {
        RouteKind::Remote
    }
}

pub(crate) fn validate_authority(authority: &str) -> Result<(), &'static str> {
    if authority.contains('@') {
        return Err("credentials never ride in the URL");
    }
    if authority.contains('\\') {
        return Err("invalid authority");
    }
    let (host, port, is_ipv6) = if let Some(v6) = authority.strip_prefix('[') {
        let (inside, after) = v6.split_once(']').ok_or("unclosed IPv6 bracket")?;
        let port = match after {
            "" => None,
            s if s.starts_with(':') => Some(&s[1..]),
            _ => return Err("malformed IPv6 authority"),
        };
        (inside, port, true)
    } else {
        match authority.split_once(':') {
            Some((h, p)) => (h, Some(p), false),
            None => (authority, None, false),
        }
    };
    if host.is_empty() {
        return Err("no host");
    }
    if is_ipv6 {
        if host.parse::<std::net::Ipv6Addr>().is_err() {
            return Err("invalid IPv6 host");
        }
    } else if host.starts_with('-')
        || host.ends_with('-')
        || host.contains("..")
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
    {
        return Err("invalid host");
    }
    if let Some(p) = port {
        let parsed = p.parse::<u16>().ok();
        if p.is_empty()
            || !p.bytes().all(|b| b.is_ascii_digit())
            || matches!(parsed, None | Some(0))
        {
            return Err("invalid port");
        }
    }
    Ok(())
}

/// The race's winner: its socket, the deciding `hello` (handed to the bind
/// as its first frame), which route it was and how the race went.
pub(crate) struct RaceWon {
    pub socket: Socket,
    pub hello: Message,
    pub index: usize,
    pub elapsed: Duration,
    pub losers: usize,
}

/// One route's leg of the race: dial it, then wait (at most `hello_timeout`
/// from its open) for its first frame. `Ok` only when that frame is a hello.
async fn leg(
    index: usize,
    url: String,
    dialer: Dialer,
    connect_timeout: Duration,
    hello_timeout: Duration,
) -> Result<(usize, Socket, Message), (usize, DisconnectReason)> {
    let mut socket = connect(url, &dialer, connect_timeout)
        .await
        .map_err(|reason| (index, reason))?;
    let first = tokio::time::timeout(hello_timeout, async {
        loop {
            match socket.next().await {
                Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_))) => continue,
                other => return other,
            }
        }
    })
    .await;
    let no_hello = |why: &str| (index, DisconnectReason::ConnectFailed(why.into()));
    match first {
        Err(_) => Err(no_hello("no_hello")),
        Ok(Some(Ok(Message::Text(text)))) => {
            let is_hello = serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .is_some_and(|value| value["type"] == "hello");
            if is_hello {
                Ok((index, socket, Message::Text(text)))
            } else {
                Err(no_hello("no_hello"))
            }
        }
        Ok(_) => Err(no_hello("no_hello")),
    }
}

/// Dials every route at once; the first gateway hello wins. The legs still
/// in flight are dropped with the race, which closes their sockets.
pub(crate) async fn race(
    routes: &[GatewayRoute],
    dialer: &Dialer,
    connect_timeout: Duration,
    hello_timeout: Duration,
) -> Result<RaceWon, DisconnectReason> {
    let started = Instant::now();
    let mut legs: FuturesUnordered<_> = routes
        .iter()
        .enumerate()
        .map(|(index, route)| {
            leg(
                index,
                route.url.clone(),
                dialer.clone(),
                connect_timeout,
                hello_timeout,
            )
        })
        .collect();
    let mut opened_any = false;
    while let Some(result) = legs.next().await {
        match result {
            Ok((index, socket, hello)) => {
                return Ok(RaceWon {
                    socket,
                    hello,
                    index,
                    elapsed: started.elapsed(),
                    losers: routes.len().saturating_sub(1),
                });
            }
            Err((_, DisconnectReason::ConnectFailed(why))) if why == "no_hello" => {
                opened_any = true;
            }
            Err(_) => {}
        }
    }
    Err(DisconnectReason::ConnectFailed(
        if opened_any {
            "route race: no route said hello"
        } else {
            "route race: no route was reachable"
        }
        .into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_kinds_match_the_core() {
        for (url, kind) in [
            ("ws://127.0.0.1:8780", RouteKind::Loopback),
            ("ws://localhost:1/ws", RouteKind::Loopback),
            ("ws://[::1]:8780", RouteKind::Loopback),
            ("ws://10.20.0.4:8780", RouteKind::Lan),
            ("ws://192.168.1.9:8780", RouteKind::Lan),
            ("ws://172.16.0.1:8780", RouteKind::Lan),
            ("ws://172.32.0.1:8780", RouteKind::Remote),
            ("ws://169.254.3.3:1", RouteKind::Lan),
            ("ws://[fd12:3456::1]:8780", RouteKind::Lan),
            ("ws://[fe80::1]:8780", RouteKind::Lan),
            ("ws://box-a.local:8780", RouteKind::Lan),
            ("wss://gateway.example", RouteKind::Remote),
            ("http://127.0.0.1", RouteKind::Invalid),
            ("ws:///x", RouteKind::Invalid),
        ] {
            assert_eq!(route_kind(url), kind, "{url}");
        }
    }
}
