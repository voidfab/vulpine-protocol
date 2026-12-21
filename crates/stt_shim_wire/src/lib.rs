//! What the loopback shims in front of user speech hardpoints share.
//!
//! A shim is a separate process the gateway dials on loopback. Each one translates a different server; these parts are
//! shared across shims:
//!
//! - [`wire`] writes the STT worker wire's text frames (`status`, `interim`, `final`, `flushed`, `error`);
//! - [`loopback`] refuses an upstream that is not a plain `ws://` or `http://` url on this machine;
//! - [`resample`] turns the gateway's 24 kHz into 16 kHz one chunk at a time, for servers that take only 16 kHz;
//! - [`carrier`] runs the shared worker-wire WebSocket carrier loop behind [`carrier::ShimMapper`];
//! - [`worker_replay`] replays WAV corpora through any STT shim on the worker wire.

#[cfg(feature = "carrier")]
pub mod carrier;
pub mod loopback;
pub mod resample;
pub mod wire;
#[cfg(feature = "carrier")]
pub mod worker_protocol;
#[cfg(feature = "carrier")]
pub mod worker_replay;
