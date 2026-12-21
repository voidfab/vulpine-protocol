# vulpine-gateway-client


The shell-neutral Rust client of a Vulpine voice gateway. One tokio worker owns the WebSocket and runs the bind (the
gateway hello, the client hello as a fresh or resumed owner, the accepted capabilities, then the session). It watches
for receive silence, reconnects with jittered backoff and resumes the owner it was admitted as.

A shell talks to it through `GatewayClient` (commands) and `ClientStreams` (typed events, gateway audio and render
frames). The owner receipt can be kept in a private file so a restarted program resumes.

- Depends on `vulpine-protocol` and the async transport only: no UI crate and no gateway crate.
- `wss://` is behind the `rustls-tls` feature (rustls with the ring provider and the webpki roots, no platform TLS
  library).

## Build and test

```sh
cargo test --locked
cargo test --locked --features rustls-tls
```

## License

Licensed under either of the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)) or the MIT license
([LICENSE-MIT](LICENSE-MIT)), at your option. Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in this work by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
