# contracts

The versioned wire and file shapes: one file per contract. A breaking change is a new file.

A file is named `<name>.v<N>.md` and titled `# <name>.v<N> — <what crosses the boundary>`. Most wire types live in `libs/gateway/gateway-protocol`; a contract names its types and
the code that speaks it. A contract named in these files but missing from the list below is not published yet.

## Versioning and compatibility

Each extension contract carries `<major>.<minor>` (`version 1.0`) in its status header; the gateway advertises the
contracts it speaks (`THIS_BUILD_SPEAKS` in `crates/extension_pack/src/range.rs`) on `ServerEvent::Hello`
(`extension_contracts`) and enforces declared compatibility ranges at pack install/bind. A stability label is one of
`public`, `owner`, `internal` and `experimental`.

- **Minor (`1.0 -> 1.1`):** additive only — optional fields, new boundaries/slots/transports/capabilities, open enum additions, widened bounds, or new conformance cases. Never removes or renames a field, enum value, boundary, or slot; never tightens a bound or adds a required field.
- **Patch:** wording clarifications or bug fixes with no wire or manifest shape change.
- **Major (`v1 -> v2`):** breaking changes require a new file (`<name>.v<N+1>.md`). Deprecated items stay supported for at least **two minor releases or 90 days**, whichever is longer. Security exceptions that tighten a bound in a minor are named in the release notes.
- **Schemas:** a `major` change to a `public` `*.schema.json` never lands under the same filename.

## What is here

| file | what |
|---|---|
| [`answer-card.v1.md`](answer-card.v1.md) | answer-card.v1 — what a frontend shows beside a spoken answer (the render frame is live; the four card types are a draft) |
| [`capture.v1.md`](capture.v1.md) | capture.v1 — a capture: annotated keyframes, marks, narration and OCR, from a frontend to the brain |
| [`avatar-action.v1.md`](avatar-action.v1.md) | avatar-action.v1 — the five avatar verbs, their closed arguments and the rig's vocabulary |
| [`frontend.v5.md`](frontend.v5.md) | frontend.v5 — the frontend WebSocket: the hello, owner admission, features as the minor, and every frame (`public`; [schema](schema/frontend.v5.schema.json)) |
| [`admin.v6.md`](admin.v6.md) | admin.v6 — the Admin owner socket: one request, one answer, every request and projection (`owner`; [schema](schema/admin.v6.schema.json)) |
| [`decision.v1.md`](decision.v1.md) | decision.v1 — the typed-decision wire the gateway asks a local decision model over (live, off by default) |
| [`links.v1.md`](links.v1.md) | links.v1 — an operator-activated list of web links (built; experimental) |
| [`meeting.v1.md`](meeting.v1.md) | meeting.v1 — typed meeting events into the gateway's store (gateway half built, off by default) |
| [`panel-card.v1.md`](panel-card.v1.md) | panel-card.v1 — the panel the brain or a tool fills, drawn in the conversation |
| [`connector.v1.md`](connector.v1.md) | connector.v1 — a connector: an account linked on the gateway's host, walked in the app |
| [`proactive-card.v1.md`](proactive-card.v1.md) | proactive-card.v1 — what Vulpine may say unprompted, and what the operator may answer |
| [`reach-door.v1.md`](reach-door.v1.md) | reach-door.v1 — the door hello: how a browser proves a paired key to a reach door |
| [`reach-wake-relay.v1.md`](reach-wake-relay.v1.md) | reach-wake-relay.v1 — a gateway asks a hosted relay to wake one phone: a signed, textless request |
| [`reach-web-push.v1.md`](reach-web-push.v1.md) | reach-web-push.v1 — a gateway tells a browser with no link that a reply is held for it: one push with no body |
| [`reach-voice.v1.md`](reach-voice.v1.md) | reach-voice.v1 — one protocol 5 session over reach as a control stream and Opus datagrams ([schema](reach-voice.v1.schema.json)) |
| [`turn-budget.v1.md`](turn-budget.v1.md) | turn-budget.v1 — each turn leg's millisecond budget; the numbers are in [`turn-budget.v1.toml`](turn-budget.v1.toml) |
| [`utterance.v1.md`](utterance.v1.md) | utterance.v1 — one typed record per committed spoken utterance |
| [`probe.v1.md`](probe.v1.md) | probe.v1 — the per-utterance probe record beside utterance.v1: fluency, voice quality, contour scores, dial axes |
| [`tool.v1.md`](tool.v1.md) | tool.v1 — a catalog tool: one call shape, eight shared actions, one manifest, any handler (accepted) |
| [`tool-index.v1.md`](tool-index.v1.md) | tool-index.v1 — the one list of registered tools, each with its provenance record ([schema](tool-index.v1.schema.json)) |
| [`tool-pack.v1.md`](tool-pack.v1.md) | tool-pack.v1 — the unit a user downloads: one strict tar.gz, its pack.json, and the signed tools index (accepted) |
| [`extension-pack.v1.md`](extension-pack.v1.md) | extension-pack.v1 — one installable unit over the existing carriers: the manifest, its record and the one validator (accepted) |
| [`visual.v1.md`](visual.v1.md) | visual.v1 — a script visual: a sandboxed Luau program a frontend runs and draws |
| [`file.v1.md`](file.v1.md) | file.v1 — a file the gateway shows from its own disk: named on the render, fetched by its hash |
| [`page.v1.md`](page.v1.md) | page.v1 — a named web page from the gateway's registry, shown in the render panel |
| [`hardpoint.v1.md`](hardpoint.v1.md) | hardpoint.v1 — a typed runtime slot, the implementation a user binds into it, and the qualification before ready (accepted; 1.0 built for stt and tts) |
| [`hooks.v1.md`](hooks.v1.md) | hooks.v1 — a lifecycle boundary's typed event, from the subsystem that commits it to a consumer the user supplies (accepted; the session boundaries are live) |
| [`schema/`](schema/README.md) | one JSON Schema per wire (frontend protocol 5, Admin 6, decision.v1), generated from `libs/gateway/gateway-protocol` and drift-tested; never hand-edited. Each has a contract file beside it that names every frame |
