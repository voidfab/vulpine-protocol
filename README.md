# vulpine-protocol

The wire of a Vulpine voice gateway: the messages a gateway and its clients exchange, the Rust client that speaks
them, and the TypeScript twins of both. A frontend (a native window, a browser tab, a terminal, a phone) links the
client and the types and needs nothing else from the gateway.

Status: 0.1.0, source only. The wire is versioned (`protocol_version` 5 today) and may still change between minor
releases. The gateway itself is not in this repository and is not public yet, so there is nothing here to connect to
out of the box: the packages are the client side of the protocol, with the contracts and fixtures that pin it.

## Packages

| folder | package | import as | language | what it is |
|---|---|---|---|---|
| `libs/gateway/gateway-protocol` | `vulpine-protocol` | `vulpine_protocol` | Rust | the wire types: the frontend frames, the Admin requests and projections, and the typed-decision contract, with their JSON Schemas |
| `libs/gateway/gateway-client` | `vulpine-gateway-client` | `vulpine_client` | Rust | the shell-neutral client: one worker owns the WebSocket, binds an owner, reconnects with backoff, watches for silence and carries binary audio |
| `libs/gateway/gateway-protocol-ts` | `@voidfab/vulpine-protocol` | the package name | TypeScript | bindings generated from the Rust types, so the two sides cannot drift |
| `libs/gateway/gateway-client-ts` | `@voidfab/vulpine-voice-client` | the package name | TypeScript | the browser-clean client core: the same bind and session rules, the audio pipeline and the reach doors |

Beside them, base crates of the gateway, published early. Only `decidectl` builds on the protocol crate; the others do
not need it, and no client in this repository uses them yet:

| folder | package | import as | what it is |
|---|---|---|---|
| `crates/decidectl` | `decidectl` | `decidectl` | the typed-decision (`decision.v1`) client: a cascade of decision servers behind a breaker, readiness and model identity, and the `decidectl` command |
| `crates/stt_shim_wire` | `vulpine-stt-shim-wire` | `stt_shim_wire` | a speech-to-text shim's wire: the worker protocol, the loopback guard, the 24 to 16 kHz resampler and the WebSocket carrier (feature `carrier`, on by default) |
| `crates/extension_pack` | `extension_pack` | `extension_pack` | the extension pack's manifest (`extension-pack.v1`), its one validator, contract ranges and the record a build writes |
| `crates/helper_manifest` | `vulpine-helper-manifest` | `vulpine_helper_manifest` | how a runtime helper answers for its tool manifests, and the old-name note of a renamed helper |
| `crates/vulpine_spans` | `vulpine_spans` | `vulpine_spans` | the span layer: fastrace spans, a JSONL reporter in the trace-row shape, sampling and a capture for tests |
| `crates/update_guard` | `update_guard` | `update_guard` | the fail-closed checks a macOS app runs on a Sparkle 2 update before it installs |
| `crates/vulpine_redact` | `vulpine_redact` | `vulpine_redact` | the secret redactor the span layer and the STT shim run on what they write |

How they relate: the protocol crate is the source of truth. The TypeScript bindings and the JSON Schemas are generated
from it, and a test fails when either is out of step. Each client depends on its language's protocol package only. The
Rust client and the TypeScript client core follow the same rules, and the TypeScript one is the reference when they
differ.

Other folders: `docs/contracts` holds the contracts these packages implement (Markdown, one version per file; a change
to a contract's bytes takes a new version) and `docs/contracts/schema` the generated JSON Schemas; each package's
`tests/fixtures` holds the recorded frames and fixtures its tests read; `benchmarks/fixtures` holds the fixtures the
contracts cite.

## A short exchange

A client opens the gateway's WebSocket and sends a `hello` naming its owner and what it can do (abbreviated from
`benchmarks/fixtures/hello-capability.v1.json`):

```json
{"type": "hello", "client": "my-client",
 "owner": {"mode": "resume", "owner_id": "11111111-1111-4111-8111-111111111111", "resume_token": "0101…"},
 "capabilities": {"protocol_version": 5, "audio": {"input_pcm": true, "output_pcm": true, "sample_rates_hz": [24000, 48000], "frame_ms": 20}}}
```

The gateway answers with its own `hello` (`protocol_version`, `binary_audio`, the `features` it offers). A typed turn
is a `text_utterance`; the reply comes back as `user_transcript`, `turn_started`, a run of `assistant_delta` pieces and
`turn_completed`, with the reply's audio, when the client asked for it, as binary PCM frames beside them. Every frame
is listed in `docs/contracts/frontend.v5.md`.

In Rust the client does the bind, the reconnects and the owner receipt for you:

```rust
use vulpine_client::{ClientConfig, GatewayClient};

let config = ClientConfig::ui("ws://127.0.0.1:8780", "my-client");
let (client, mut streams) = GatewayClient::spawn(config)?;
client.say("what is on my calendar today")?;
// read ClientEvent values from `streams` until the turn completes
```

Two runnable examples are in `libs/gateway/gateway-client/examples`: `vulpine-client` (a text client: each line on
stdin is a turn) and `vulpine-observe` (prints what a gateway sends):

```sh
cargo run -p vulpine-gateway-client --example vulpine-client -- --gateway ws://127.0.0.1:8780
```

## Words

- **owner**: the person a gateway serves; a client binds an owner and keeps a receipt so a restart resumes it.
- **Admin**: the owner's control surface; its requests and read-only projections are part of this protocol.
- **hardpoint**: a replaceable part of the gateway (speech to text, text to speech, the decision model, the brain)
  with a typed contract.
- **reach**: how a client finds and dials its gateway (the LAN, a relay, the door a browser pairs through).
- **brain**: the agent that answers a turn; **pi** and **herdr** are agent runtimes a gateway can drive.
- **satellite**, **puck**: small room devices that carry audio to a gateway.
- Legacy names: a few wire values keep an older product name (`foxline`, `fox9`) so that existing installs keep
  working (the state roots a client may find on disk, a decision option's id). They are values, not dependencies.

## Rules

- The protocol crate names no UI, no runtime and no gateway code; it is types, serde and the checks that guard them.
- The client crates depend on the protocol and the async transport only, so a GPUI shell, a terminal program or a
  phone's FFI layer can share one client.
- The TypeScript packages are source-only for now and are not published to a registry (their `package.json` says
  `"private": true`).

## Build and test

You need Rust 1.91.0 (`rust-toolchain.toml` pins it) and bun 1.4.3. These are the commands the export runs on every
release, from the repository root:

```sh
cargo build --locked --workspace --all-targets --all-features
cargo test --locked -p vulpine-protocol --all-features
cargo test --locked -p vulpine-gateway-client --all-features
cargo test --locked -p decidectl --all-features
cargo test --locked -p vulpine-stt-shim-wire --all-features
cargo test --locked -p extension_pack --all-features
cargo test --locked -p vulpine-helper-manifest --all-features
cargo test --locked -p vulpine_spans --all-features
cargo test --locked -p update_guard --all-features
cargo test --locked -p vulpine_redact --all-features
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo fmt --all --check

bun install --frozen-lockfile
(cd libs/gateway/gateway-protocol-ts && bun test && bun run typecheck)
(cd libs/gateway/gateway-client-ts && bun test && bun run typecheck)
```

`cargo test --locked --workspace --all-features` runs the same tests in one go. One is marked `#[ignore]` with
its reason: extension_pack's `the_repo_catalog_reads_as_bundled_ids` reads a tool catalog this repository does not
carry. The update guard's real-tools test runs on macOS only.

`cargo build` prints a few dozen `ts-rs failed to parse this attribute` warnings from the protocol crate: ts-rs
skipping serde attributes it has no TypeScript form for. They are harmless; the generated bindings are checked by the
drift tests.

Some parts assume the source tree they come from, which is not public: helper_manifest's `catalog_tool!` macro embeds
a tool manifest from a `catalog/` folder beside `crates/` (it compiles here, but only a crate in such a tree can
expand it), and extension_pack's `bundled_ids_from_repo` reads that tree's catalog index. The pack manifests under
`crates/extension_pack/tests/fixtures` describe packs that are not shipped here; they are examples for the
validator. The decision servers decidectl's docs and fixtures name (kev.serve, jevmlx, openjev, systemone-ane, mlx-serve,
vllm.cpp, paddock) are separate servers that speak `decision.v1`, none of them in this repository;
`benchmarks/fixtures/decision.v1/third-party/README.md` says where each recorded reply comes from.

After changing a Rust type, regenerate what is derived from it, then run the tests again:

```sh
VULPINE_BLESS_SCHEMA=1 cargo test --locked -p vulpine-protocol --all-features --test schema_in_sync
VULPINE_BLESS_WIRE_TS=1 cargo test --locked -p vulpine-protocol --all-features --test wire_ts_in_sync
(cd libs/gateway/gateway-protocol-ts && bun run generate)
```

The first rewrites the JSON Schemas under `docs/contracts/schema`, the second `gateway-protocol-ts/src/wire.ts`, the
third the generated bindings. The fuzz targets in `libs/gateway/gateway-protocol/fuzz` are a crate of their own:
`cargo +nightly fuzz run <target>` from that folder, with cargo-fuzz installed.

## Contributing

This repository is exported from the maintainers' own tree, one commit per release. Issues are welcome. A pull request
is read there, and a change that lands reaches this repository with the next export rather than as the commit sent.

## License

Licensed under either of the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)) or the MIT license
([LICENSE-MIT](LICENSE-MIT)), at your option. Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in this work by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
