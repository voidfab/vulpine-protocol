# @voidfab/vulpine-voice-client


The browser-clean client core of a Vulpine voice gateway. It binds an owner, runs the session, keeps the link healthy
(the receive-silence watchdog, the close policy and the reconnect rules), carries the audio pipeline (capture, playback
and echo handling) and speaks through the reach doors when the gateway is not on the local network.

It touches no DOM and no Node API in its core, so a web page, a worker and a terminal program can share it. It depends
on `@voidfab/vulpine-protocol` for every wire type.

The entry points are `.` (the client core), `./presentation` and the three door modules under `./reach`.

This package is source-only for now: it is not published to a registry, and `package.json` keeps `"private": true`.

## Build and test

```sh
bun install --frozen-lockfile
bun test
bun run typecheck
```

## License

Licensed under either of the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)) or the MIT license
([LICENSE-MIT](LICENSE-MIT)), at your option. Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in this work by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
