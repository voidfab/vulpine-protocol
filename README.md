# vulpine-protocol

The wire of a Vulpine voice gateway: the messages a gateway and its clients exchange, the Rust client that speaks
them, the TypeScript twins of both, and the `vulpine` command. A frontend (a native window, a browser tab, a terminal,
a phone) links the client and the types and needs nothing else from the gateway.

Status: 0.1.0, source only. The wire is versioned (`protocol_version` 5 today) and may still change between minor
releases. The gateway itself is not in this repository and is not public yet, so there is nothing here to connect to
out of the box: the packages are the client side of the protocol, with the contracts and fixtures that pin it. The
`vulpine` command is useful without one (see [The vulpine command](#the-vulpine-command)).

Platforms: these packages are written for macOS. Each release also builds and passes its tests in a Linux container
(arm64), but nothing here is used on Linux day to day, and nothing has been tested on Windows. The command assumes macOS in places: its default models
folder, `codesign` for a signed pack, and `launchd`.

## Packages

| folder | package | import as | language | what it is |
|---|---|---|---|---|
| `libs/gateway/gateway-protocol` | `vulpine-protocol` | `vulpine_protocol` | Rust | the wire types: the frontend frames, the Admin requests and projections, and the typed-decision contract, with their JSON Schemas |
| `libs/gateway/gateway-client` | `vulpine-gateway-client` | `vulpine_client` | Rust | the shell-neutral client: one worker owns the WebSocket, binds an owner, reconnects with backoff, watches for silence and carries binary audio |
| `libs/gateway/gateway-protocol-ts` | `@voidfab/vulpine-protocol` | the package name | TypeScript | bindings generated from the Rust types, so the two sides cannot drift |
| `libs/gateway/gateway-client-ts` | `@voidfab/vulpine-voice-client` | the package name | TypeScript | the browser-clean client core: the same bind and session rules, the audio pipeline and the reach doors |

The command and the two crates it brings:

| folder | package | import as | what it is |
|---|---|---|---|
| `crates/vulpine_cli` | `vulpine-cli` | `vulpine_cli` | the `vulpine` command: check, run, pack and verify tools, fetch pinned models, and talk to a running gateway |
| `libs/gateway/gateway-admin-socket` | `vulpine-gateway-admin-socket` | `admin_markers` | the owner socket: its marker files and path, the response bounds, the text gate, and the client that checks them (feature `client`, on by default) |
| `crates/vulpine_trashed_bundle` | `vulpine-trashed-bundle` | `vulpine_trashed_bundle` | how a macOS login item notices its app is in the Trash and removes its own registrations |

Beside them, base crates of the gateway, published early. Only `decidectl` builds on the protocol crate; the command
uses `extension_pack` and `vulpine-helper-manifest`, and `vulpine_redact` through the owner socket's crate. The span
layer and the speech-to-text wire use `vulpine_redact` too; nothing else here uses the others yet:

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

Other folders: `docs/contracts` holds the contracts these packages implement (Markdown, one file per contract; an
additive change or a clearer wording lands in the same file, a breaking change takes a new one) and
`docs/contracts/schema` the generated JSON Schemas; each package's `tests/fixtures` holds the recorded frames and
fixtures its tests read; `benchmarks/fixtures` holds the fixtures the contracts cite.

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

## The vulpine command

```sh
cargo install --locked --path crates/vulpine_cli
vulpine help
```

What works with no gateway:

- `vulpine tool check <dir>` lints a tool's `tool.toml`, runs its golden calls and prices what it adds to a prompt.
  A `cli` tool needs nothing else; a `pi_extension` or `native` tool runs through the gateway's own TypeScript runner,
  which this repository does not carry. The check runs the folder's own code, as you and with no sandbox, and so do
  `vulpine tool pack <dir>`, which checks first, and `vulpine tool adopt <program>`, which starts the program to ask for
  its manifest: read a folder and know a program before you use them. `vulpine tool verify <archive>` runs nothing
  from the archive. A program the command starts has a time limit, and it runs in a process group of its own: Ctrl-C ends
  `vulpine` and not the program, which then runs on until it finishes by itself.
- `vulpine tool index --write <path> --tools <dir>`, `list`, `why`, `describe`, `doctor`, `run`, `enable`, `disable`,
  `adopt` and `prune` keep a list of registered tools, each pinned by sha256, and run the ones you registered. `index`
  registers a folder's tools as `local`; under a tools policy (`tools.toml`) a local tool runs once `vulpine tool enable <name>`
  names it.
- `vulpine mcp serve` offers the registered tools to an MCP client on stdio. It is off until `--enable`.
- `vulpine tool pack <dir>` and `vulpine tool verify <archive>` build and check a tool pack; `vulpine pack check` and
  `build` do the same for an extension pack.
- `vulpine models list`, `fetch` and `verify` download the speech and brain models a gateway uses, each from its
  publisher's own URL at a pinned sha256. `fetch --dry-run` says what it would move. The decision model is not
  published yet, so this build has no pin for it. `--manifest <file>` reads your own list of pins instead: a file, a
  folder or a group in it is a relative path with no `..`. By default everything goes into the one models folder
  (`--root` moves it), whatever folder the list names. With `--layout manifest` the list's own folders under `--prefix`
  are used, and only these: `.local/state/vulpine/models`, `Library/Application Support/Vulpine/models` and
  `Library/Application Support/Foxline/models`, or for a row that names no folder the group's `models` folder in the
  state folder. A link inside a models folder that leads out of it is refused; the models folder itself may be a link.
- `vulpine audio` and `vulpine voice validate` work on files.
- `vulpine --version` prints this build's version, and `vulpine --help` every verb's usage and the environment
  variables the command reads.

What needs a running gateway: `vulpine messages` and the other `vulpine pack` verbs, which say so when they find none.
A gateway on another machine is `wss://<host>`. `ws://` to another machine still connects, with a warning: the session
token and the text cross the network unencrypted.
`vulpine setup`, `vulpine voice serve` and `vulpine cutoff` come with a gateway install and exit 69 here.
`vulpine models fetch --source reach` copies models from a paired gateway through the program `vulpine-reach`, which
comes with a gateway install too.

This build trusts no signer: `vulpine tool verify --index --sig` refuses a signed index until you name the keys you
trust with `--allowed-signers <file>`. Your own tools need no signer: `vulpine tool run` runs what you registered at the
sha256 you pinned. `vulpine tool verify <archive>` without an index checks that one pack is whole and well formed, not
who made it: its first line says `verified (no index: not authenticated)`, its JSON says `"authenticated": false`, and
the exit code is still 0. Only the form with `--index`, `--sig` and `--allowed-signers` authenticates a pack. The
programs in a macOS pack must be signed by an Apple team; the default team is the maintainers', and `--team-id <id>`
names your own. A pack with no macOS program in it has no signature to check, only the team its own `pack.json` claims.

`vulpine <word>` for any other word runs the program `vulpine-<word>`, found beside `vulpine`, in the state root's
`bin` folder or on `PATH`. The words `doctor` and `open` are reserved for a later version and do nothing yet.
Fifteen words are kept for a gateway install's own commands. Those programs are not in this repository, so the words exit 127
unless the same search finds a `vulpine-<word>`; one found on `PATH` runs like any other, and `vulpine help` lists it as
`first-party (PATH)`, which says whose word it is and not who wrote the program:
`audio` (its device verbs; the file verbs above work), `brain`, `call`, `fleet`, `herdr`, `home`, `provider`, `reach`,
`record`, `roll`, `room`, `screen`, `speech`, `vision` and `wechat`.

At its start the command checks whether launchd launched it from an app that now sits in the Trash, which is how a
gateway's login item removes itself. It acts only for the gateway's own launchd labels, so for you it does nothing.

## Words

- **owner**: the person a gateway serves; a client binds an owner and keeps a receipt so a restart resumes it.
- **Admin**: the owner's control surface; its requests and read-only projections are part of this protocol.
- **hardpoint**: a replaceable part of the gateway (speech to text, text to speech, the decision model, the brain)
  with a typed contract.
- **reach**: how a client finds and dials its gateway (the LAN, a relay, the door a browser pairs through).
- **brain**: the agent that answers a turn; **pi** and **herdr** are agent runtimes a gateway can drive.
- **Glyph**: the macOS app a person talks to; **Vigil**: the same in a browser. Neither is in this repository.
  `vulpine-glyphctl` is Glyph's command-line control program. Names that begin with `freya` or `convo` (`convo-gpui`,
  `convo-freya`) are trial frontends, not here either.
- **satellite**, **puck**: small room devices that carry audio to a gateway.
- Legacy names: a few values keep an older product name (`foxline`, `fox9`) so that existing installs keep working
  (the state roots and model folders a client may find on disk, the owner socket's marker files, a launchd label, a
  decision option's id), and the voice registry's schema id begins with `emobank`, the name of
  the tool that first wrote it. They are values, not dependencies.

## Rules

- The protocol crate names no UI, no runtime and no gateway code; it is types, serde and the checks that guard them.
- The client crates depend on the protocol and the async transport only, so a GPUI shell, a terminal program or a
  phone's FFI layer can share one client.
- Every crate and package here is source-only for now and is not published to a registry (`publish = false` in each
  `Cargo.toml`, `"private": true` in each `package.json`).

## Build and test

Test files named `formal_*` state a promise of the code and check it over many inputs.

You need Rust 1.91.0 (`rust-toolchain.toml` pins it) and bun 1.4.3. The command's tests also run
`/usr/bin/ssh-keygen`, `/bin/kill`, `/usr/bin/perl` and `/usr/bin/mkfifo`. macOS has all four; a slim Linux image may
need its packages for OpenSSH's client, procps, perl and coreutils. These are the commands the export runs on every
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
cargo test --locked -p vulpine-cli --all-features
cargo test --locked -p vulpine-gateway-admin-socket --all-features
cargo test --locked -p vulpine-trashed-bundle --all-features
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo fmt --all --check

bun install --frozen-lockfile
(cd libs/gateway/gateway-protocol-ts && bun test && bun run typecheck)
(cd libs/gateway/gateway-client-ts && bun test && bun run typecheck)
```

`cargo test --locked --workspace --all-features` runs the same tests in one go. Two are marked `#[ignore]`, each
with its reason: extension_pack's `the_repo_catalog_reads_as_bundled_ids` reads a tool catalog this repository does
not carry, and one in the Admin socket's `log_scrub` is a benchmark to run by hand. The update
guard's real-tools test runs on macOS only.

`cargo build` prints a few dozen `ts-rs failed to parse this attribute` warnings from the protocol crate: ts-rs
skipping serde attributes it has no TypeScript form for. They are harmless; the generated bindings are checked by the
drift tests.

Some parts assume the source tree they come from, which is not public: helper_manifest's `catalog_tool!` macro embeds
a tool manifest from a `catalog/` folder beside `crates/` (it compiles here, but only a crate in such a tree can
expand it), and extension_pack's `bundled_ids_from_repo` reads that tree's catalog index. A comment or a contract that
names a source file you cannot find here (for example `tool_manifest.ts`, `tool_v1.ts`, `receipts.ts`,
`scorer_driver.py` or `paths.py`) means that tree's own file, and the tests that hold the two sides alike run there. A
message that says to run a `just` recipe means a recipe of that tree too; the text is part of the wire, so it stays as
a gateway sends it. The pack manifests under
`crates/extension_pack/tests/fixtures` describe packs that are not shipped here; they are examples for the
validator. The decision servers decidectl's docs and fixtures name (kev.serve, jevmlx, openjev, systemone-ane, mlx-serve,
vllm.cpp, paddock) are separate servers that speak `decision.v1`, none of them in this repository;
`benchmarks/fixtures/decision.v1/third-party/README.md` says how each recorded reply was made.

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
No answer time is promised.

Report a security problem privately, not in an issue: on this repository's Security tab, choose "Report a
vulnerability".

## License

Licensed under either of the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)) or the MIT license
([LICENSE-MIT](LICENSE-MIT)), at your option. Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in this work by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.

Files that come from other people's work are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
