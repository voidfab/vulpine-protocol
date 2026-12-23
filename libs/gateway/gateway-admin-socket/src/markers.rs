//! The owner-socket markers and wire bounds. The gateway writes the markers beside the socket in the owner's 0700 directory;
//! an Admin shell reads them through that open directory before it trusts the socket.

use std::time::Duration;

/// The owner marker's file name.
pub const ADMIN_OWNER_MARKER: &str = ".fox9-admin-owner";
/// The owner marker's exact bytes.
pub const ADMIN_OWNER_MARKER_CONTENT: &[u8] = b"fox9-admin-socket-v1\n";
/// The endpoint marker's file name (its content is the socket's file name).
pub const ADMIN_ENDPOINT_MARKER: &str = ".fox9-admin-endpoint";
/// The largest Admin response either end accepts, in bytes.
pub const MAX_ADMIN_RESPONSE_BYTES: u64 = 256 * 1024;
/// A client request's whole deadline (connect, write, read).
pub const ADMIN_IO_TIMEOUT: Duration = Duration::from_secs(30);
/// The relay marker's file name. A client Mac's Admin relay
/// writes it beside the owner and endpoint markers, as the
/// owner's 0600 one-link file `fox9-admin-relay-v1 <host> up|down\n`, so the Admin's header names
/// the gateway it reads; a gateway never writes it.
pub const ADMIN_RELAY_MARKER: &str = ".fox9-admin-relay";
/// The admin relay's own socket in the Admin directory; Stop and Start
/// reach the relay there while the gateway is down and the endpoint marker is taken away.
pub const ADMIN_RELAY_SOCKET_NAME: &str = "admin-relay.sock";
/// The relay marker's first word.
pub const ADMIN_RELAY_MARKER_VERSION: &str = "fox9-admin-relay-v1";
/// The relay's health file, beside the relay marker as the owner's 0600
/// one-link file: one JSON line of counts, codes and milliseconds (never a request or response
/// byte), rewritten after every probe, drop and retry and taken down with the markers. The Admin's
/// relay row reads it; a gateway never writes it.
pub const ADMIN_RELAY_HEALTH_MARKER: &str = ".fox9-admin-relay-health";
/// The health file's `version`.
pub const ADMIN_RELAY_HEALTH_VERSION: &str = "fox9-admin-relay-health-v1";
/// The health file's largest size, in bytes.
pub const ADMIN_RELAY_HEALTH_MAX_BYTES: usize = 1024;
