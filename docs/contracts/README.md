# contracts

The versioned wire and file shapes: one file per contract. A breaking change is a new file.

A file is named `<name>.v<N>.md` and titled `# <name>.v<N> — <what crosses the boundary>`; the docs site shows
each one under a reader's name instead. Most wire types live in `libs/gateway/gateway-protocol`; a contract names its types and
the code that speaks it.

## Versioning and compatibility

Each extension contract carries `<major>.<minor>` (`version 1.0`) in its status header; the gateway advertises the
contracts it speaks (`THIS_BUILD_SPEAKS` in `crates/extension_pack/src/range.rs`) on `ServerEvent::Hello`
(`extension_contracts`) and enforces declared compatibility ranges at pack install/bind. Stability labels live in
`api-surfaces.toml` (`public`, `owner`, `internal`, `experimental`).

- **Minor (`1.0 -> 1.1`):** additive only — optional fields, new boundaries/slots/transports/capabilities, open enum additions, widened bounds, or new conformance cases. Never removes or renames a field, enum value, boundary, or slot; never tightens a bound or adds a required field.
- **Patch:** wording clarifications or bug fixes with no wire or manifest shape change.
- **Major (`v1 -> v2`):** breaking changes require a new file (`<name>.v<N+1>.md`). Deprecated items stay supported for at least **two minor releases or 90 days**, whichever is longer. Security exceptions that tighten a bound in a minor are named in the changelog fragment.
- **Compat checker:** diffs the checked-in `*.schema.json` schemas against the base branch and refuses any `major` change under the same filename on `public` schemas.

## What is here

| file | what |
|---|---|
| `acp-integration.v1.md` | acp-integration.v1 — accepted design for ACP role, capability, authority and lifecycle contract; no runtime activation |
| `hc-terminal-rpc.v1.md` | hc-terminal-rpc.v1 — the terminal attachment an ACP agent needs from hc (private prototype, off in both gateway roles) |
| `acp-provider-registry.v1.md` | acp-provider-registry.v1 — unshipped operator declaration codec; registration never establishes readiness |
| `adapter-degradation.v1.md` | adapter-degradation.v1 — what one client is told when its speech adapters fail |
| [`answer-card.v1.md`](answer-card.v1.md) | answer-card.v1 — what a frontend shows beside a spoken answer (the render frame is live; the four card types are a draft) |
| [`capture.v1.md`](capture.v1.md) | capture.v1 — a capture: annotated keyframes, marks, narration and OCR, from a frontend to the brain |
| [`avatar-action.v1.md`](avatar-action.v1.md) | avatar-action.v1 — the five avatar verbs, their closed arguments and the rig's vocabulary |
| `avatar-puppet.v1.md` | avatar-puppet.v1 — what a rig draws from typed picks: overrides, gaze, clips, the director and the gate |
| [`frontend.v5.md`](frontend.v5.md) | frontend.v5 — the frontend WebSocket: the hello, owner admission, features as the minor, and every frame (`public`; [schema](schema/frontend.v5.schema.json)) |
| [`admin.v6.md`](admin.v6.md) | admin.v6 — the Admin owner socket: one request, one answer, every request and projection (`owner`; [schema](schema/admin.v6.schema.json)) |
| [`decision.v1.md`](decision.v1.md) | decision.v1 — the typed-decision wire the gateway asks a local decision model over (live, off by default) |
| `duplex-brain.v1.md` | duplex-brain.v1 — protocol-neutral swap-in boundary (`DuplexSession`) for a tool-calling full-duplex speech model behind the gateway's turn and backchannel seams (experimental) |
| `sound-pack.v1.md` | sound-pack.v1 — unified cross-app earcon and interface sound pack manifest (`sound-pack/1`), acoustic/loudness bounds, curated theme registry, migration map, and stdlib validator (experimental) |
| `dictation.v1.md` | dictation.v1 — hold-to-talk, the typed words, and "scratch that" |
| `briefing-section.v1.md` | briefing-section.v1 — a section a job of your own adds to the spoken briefing (`pi_briefing`): one JSON file, read as other people's words |
| [`links.v1.md`](links.v1.md) | links.v1 — an operator-activated list of web links (built; experimental) |
| [`meeting.v1.md`](meeting.v1.md) | meeting.v1 — typed meeting events into the gateway's store (gateway half built, off by default) |
| [`panel-card.v1.md`](panel-card.v1.md) | panel-card.v1 — the panel the brain or a tool fills, drawn in the conversation |
| [`connector.v1.md`](connector.v1.md) | connector.v1 — a connector: an account linked on the gateway's host, walked in the app |
| [`proactive-card.v1.md`](proactive-card.v1.md) | proactive-card.v1 — what Vulpine may say unprompted, and what the operator may answer |
| `reading.v1.md` | reading.v1 — the read verb on the wire: `start_read`, `reading_control`, `reading_progress` |
| `reach-discovery.v1.md` | reach-discovery.v1 — finding a reach helper on the local network: one DNS-SD service, a port and a public tag |
| `reach-hop.v1.md` | reach-hop.v1 — reach through a paired device: the packets a forwarder carries and the question it asks the gateway |
| `reach-came.v1.md` | reach-came.v1 — which paired row a loopback connection came through: the question a gateway asks the reach helper, and what it answers |
| `reach-services.v1.md` | reach-services.v1 — a stream to one named service on the gateway's host: a name, then the service's own bytes |
| `reach-relay.v1.md` | reach-relay.v1 — a client Mac relay's session over reach: one stream of relay frames to the gateway's bridge |
| `reach-brain.v1.md` | reach-brain.v1 — a gateway drives a brain on another machine: one stream per brain session, an optional launch line |
| `reach-delegate.v1.md` | reach-delegate.v1 — a throwaway key for one connection: the signed record, how it is presented, and how it ends |
| `reach-presence.v1.md` | reach-presence.v1 — which paired machines are online: one signed beat from each, on one gossip topic per home |
| `reach-blobs.v1.md` | reach-blobs.v1 — one pack of files fetched from the gateway's host: the pack, the ticket, the checks and the receipt |
| `reach-door-relay.v1.md` | reach-door-relay.v1 — the relay door: a device with a public address passes a browser's sealed packets to the home door |
| [`reach-door.v1.md`](reach-door.v1.md) | reach-door.v1 — the door hello: how a browser proves a paired key to a reach door |
| `reach-pair.v1.md` | reach-pair.v1 — pairing a new key with a gateway over reach: the invitation, one stream, one answer line |
| [`reach-wake-relay.v1.md`](reach-wake-relay.v1.md) | reach-wake-relay.v1 — a gateway asks a hosted relay to wake one phone: a signed, textless request |
| [`reach-web-push.v1.md`](reach-web-push.v1.md) | reach-web-push.v1 — a gateway tells a browser with no link that a reply is held for it: one push with no body |
| `reach-ws.v1.md` | reach-ws.v1 — the frontend protocol's WebSocket carried over reach, one QUIC stream per WebSocket |
| [`reach-voice.v1.md`](reach-voice.v1.md) | reach-voice.v1 — one protocol 5 session over reach as a control stream and Opus datagrams ([schema](reach-voice.v1.schema.json)) |
| `reach-mcp.v1.md` | reach-mcp.v1 — one agent session over reach: a delegated key, a hello, then MCP JSON-RPC both ways (experimental; schema) |
| `satellite-controls.v1.md` | satellite-controls.v1 — a satellite's button, dial and mute switch on the wire |
| `train-job.v1.md` | train-job.v1 — one training job: what runs, on which accelerator, under which deadline and budget, over which inputs (offline tooling; schema) |
| `skill.v1.md` | skill.v1 — a skill: a procedure in words over catalog tools |
| `sidecar-envelope.v1.md` | sidecar-envelope.v1 — the bounded tree a sidecar window draws: one snapshot, then revisioned patches (draft) |
| `voice-profile-manifest.v1.md` | voice-profile-manifest.v1 — the consent and provenance a Voice Profile candidate must carry (draft) |
| `ports.v1.toml` | ports.v1 — every port number the repository writes down: vulpine's listeners with the layer each moves to, dev and testbed ports, other programs' ports and example placeholders; holds the tree to it |
| [`turn-budget.v1.md`](turn-budget.v1.md) | turn-budget.v1 — each turn leg's millisecond budget; the numbers are in [`turn-budget.v1.toml`](turn-budget.v1.toml) |
| [`utterance.v1.md`](utterance.v1.md) | utterance.v1 — one typed record per committed spoken utterance |
| [`probe.v1.md`](probe.v1.md) | probe.v1 — the per-utterance probe record beside utterance.v1: fluency, voice quality, contour scores, dial axes |
| `tool.v1.md` | tool.v1 — a catalog tool: one call shape, eight shared actions, one manifest, any handler (accepted) |
| `tool-index.v1.md` | tool-index.v1 — the one list of registered tools, each with its provenance record (schema) |
| [`tool-pack.v1.md`](tool-pack.v1.md) | tool-pack.v1 — the unit a user downloads: one strict tar.gz, its pack.json, and the signed tools index (accepted) |
| [`extension-pack.v1.md`](extension-pack.v1.md) | extension-pack.v1 — one installable unit over the existing carriers: the manifest, its record and the one validator (accepted) |
| [`visual.v1.md`](visual.v1.md) | visual.v1 — a script visual: a sandboxed Luau program a frontend runs and draws |
| [`file.v1.md`](file.v1.md) | file.v1 — a file the gateway shows from its own disk: named on the render, fetched by its hash |
| [`page.v1.md`](page.v1.md) | page.v1 — a named web page from the gateway's registry, shown in the render panel |
| [`hardpoint.v1.md`](hardpoint.v1.md) | hardpoint.v1 — a typed runtime slot, the implementation a user binds into it, and the qualification before ready (accepted; 1.0 built for stt and tts) |
| `hardpoint.brain.v1.md` | hardpoint.brain.v1 — session answer runtime |
| `hardpoint.duplex.v1.md` | hardpoint.duplex.v1 — the `duplex` slot: a full-duplex speech frontend whose one tool, `delegate`, hands work to the Brain (draft, proposed; not built) |
| `hardpoint.decision.v1.md` | hardpoint.decision.v1 — select the primary local decision scorer |
| `hardpoint.stt.v1.md` | hardpoint.stt.v1 — the `stt` slot: the built-ins, the STT worker wire on loopback, the probe and the fallback |
| `hardpoint.tts.v1.md` | hardpoint.tts.v1 — the `tts` slot: the built-in, a Wyoming TTS server on loopback, the probe (rendered to bytes, never played) and the fallback |
| `hardpoint.wake.v1.md` | hardpoint.wake.v1 — local wake detector |
| `hardpoint.multichannel-mic.v1.md` | hardpoint.multichannel-mic.v1 — multichannel microphone array hardpoint and bearing gate |
| `reach-supported.v1.toml` | what reach offers: every rider, transport, shape and client, and for each the evidence it has against the bar or what it lacks; rendered as the reach page. A new reach protocol needs a row, and a row cannot name evidence the tree does not have |
| `api-surfaces.toml` | the API catalog: every external surface, reach ALPN, protocol version constant and contract here, each with its stability label (public, owner, internal, experimental); rendered as the API surfaces page. A new contract file needs a row (docs-check `api_catalog`) |
| [`hooks.v1.md`](hooks.v1.md) | hooks.v1 — a lifecycle boundary's typed event, from the subsystem that commits it to a consumer the user supplies (accepted; the session boundaries are live) |
| [`schema/`](schema/README.md) | one JSON Schema per wire (frontend protocol 5, Admin 6, decision.v1), generated from `libs/gateway/gateway-protocol` and drift-tested; never hand-edited. Each has a contract file beside it that names every frame (docs-check `contract_frames`) |

## See also

- `docs/STANDARD.md`, "Templates" — the contract template.
- ARCHITECTURE — one voice turn end to end.
- Glossary — the names the contracts use.
