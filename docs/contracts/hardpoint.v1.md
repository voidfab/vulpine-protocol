# hardpoint.v1 — a typed runtime slot, the implementation a user binds into it, and the qualification before ready

<!-- docs: class=contract; status=living; verified=2026-12-17; stale_after=90d; sources=the gateway,the gateway,the gateway,the gateway,the gateway,the gateway,the gateway,libs/gateway/gateway-protocol/src/admin_hardpoints.rs,the gateway,the gateway,the gateway,the gateway,libs/gateway/gateway-protocol/src/lib.rs

- Status: **accepted; 1.0 introduced STT and TTS.** The 1.1 worktree adds startup and session selections below. It implements
. This file is the meta-contract; the
  slots' own contracts are hardpoint.stt.v1 and hardpoint.tts.v1.
- Registry: the gateway. It holds the `[hardpoints]` loadout table, admission of a
  the brain's catalog, qualification before ready, and what the Admin's Hardpoints page reads
  (`GetHardpoints`).
- Not built: per-slot `readiness` owners on the frontend wire and live p50/p90 on the Admin page.
- Scope: a **slot** is a closed, owner-defined place where exactly one runtime dependency is mounted per scope: an
  STT, a TTS, a wake detector, the decision model, the brain, a voice, an avatar, a renderer, a room device, a memory
  store or a retrieval provider. An **implementation** is a Catalog entry that declares which slot and contract range
  it fills. The slot's owner admits it, qualifies it, binds it and reports it. The Catalog and the Admin never bind.
- The plugin point: a `hardpoint` Catalog entry with a `hardpoint.toml`, and one line under the loadout's
  `[hardpoints]`.

## The slots (v1)

| slot | owner | interface contract | built-in | apply | budget leg (turn-budget.v1) |
|---|---|---|---|---|---|
| `stt` | gateway | hardpoint.stt.v1 (today's `SttAdapter`) | `parakeet-silero` | session bind | `speech_end_to_commit` |
| `tts` | gateway | hardpoint.tts.v1 (today's `TtsAdapter`) | `qwen3-worker` | session bind | `first_text_to_first_audio` |
| `wake` | gateway invocation runtime | typed detections | the wake worker | startup | `speech_end_to_commit` |
| `decision` | gateway | [decision.v1](decision.v1.md) | the decision model's endpoint | startup | `speech_end_to_commit` |
| `brain` | gateway | Pi's RPC line protocol | Pi | session bind | `commit_to_first_text` |
| `voice` | persona | voice-profile-manifest.v1 | the persona's profiles | session bind | none |
| `avatar` | each frontend | [avatar-action.v1](avatar-action.v1.md), avatar-puppet.v1 | the 2D fox, VRM, Live2D | live | `visual_paint` |
| `render` | each frontend | [panel-card.v1](panel-card.v1.md), [visual.v1](visual.v1.md) | the conversation window, the panel kit | connection | `visual_paint` |
| `room` | gateway | verbs out and events in | `roomctl`, `homectl` | startup | none (its own receipt's `ack.ms`) |
| `memory` | gateway | record v2, recall and propose | a gateway helper | startup | `tool_round` |
| `retrieval` | gateway | bounded, cited evidence | the retrieval index | session bind | `commit_to_first_text` |

In 1.1 `stt`, `tts`, `wake`, `decision`
and `brain`
accept Catalog entries. The gateway binds wake and decision at startup, not once per
speech session. Selecting one does not turn on a disabled subsystem. The answer
runtime binds for each selected session. The other six remain closed (`slot_not_open`).

For operator checks, fallback, rollback and matched turn traces, see
Check and roll back a hardpoint substitution.

## The manifest (`hardpoint.toml`)

```toml
# <catalog root>/hardpoints/my-tts/hardpoint.toml
id = "my-tts"
slot = "tts"
contract = "hardpoint.tts >= 1.0, < 2"
provenance = "user"                    # built_in | first_party | user
transport = "wyoming"                  # in_process (built-ins only) | process_stdio | unix_socket | http_loopback | wyoming
endpoint = "tcp://127.0.0.1:10250"     # loopback address; brain omits it
command = ["vulpine-openai-speech", "--upstream", "http://127.0.0.1:8027"] # optional shim helper (tts/stt) or pinned bin/*.mjs (brain)
cpus = 2                               # optional CPU budget (1..=256): taskset on Linux, thread-cap env vars everywhere
license = "MIT"                        # optional SPDX or model-family tag; NC/OML/OpenRAIL/Llama are local_only
capabilities = ["audio_out"]           # set plus audio_in, audio_out
memory_peak_mb = 900                   # projected; a model load still needs the operator's ok
budget_ms = { p50 = 400, p90 = 850 }   # against the slot's turn-budget leg
probe = "default"                      # the slot's own qualification probe
fallback = "qwen3-worker"              # a built-in, or "none"
```

| field | rule |
|---|---|
| `id` | the entry's Catalog id; unique per slot |
| `slot` | one value of the slot table, opened in the build |
| `contract` | a range that overlaps what the build speaks, or the entry is refused `contract_unsupported` |
| `provenance` | `user` for anything the operator installs; a `user` entry is never `in_process` |
| `transport` | `tts`: `wyoming`; `stt`: `http_loopback` (the STT worker wire); `decision`: `http_loopback`; `wake`: `websocket_loopback`; `brain`: `process_stdio`. An unsupported pair is refused `transport_not_allowed`. |
| `endpoint` | a loopback address: an implementation stays on the gateway's host (omitted for `brain`) |
| `command` | required pinned `bin/*.mjs` string for `brain`; optional argv array or space-separated string for `tts` and `stt` naming a known first-party shim (`vulpine-openai-speech`, `vulpine-wyoming-kokoro`, `vulpine-tts-shim`, `vulpine-realtime-stt`, `vulpine-mynah-stt`, `vulpine-mynah-stt-helper`, `vulpine-stt-shim`) or an entry-local `bin/` helper; validated without shell expansion and refused for other slots |
| `cpus` | optional positive integer (`1..=256`): sets thread-cap environment variables (`OMP_NUM_THREADS`, `RAYON_NUM_THREADS`, `OPENBLAS_NUM_THREADS`, `MKL_NUM_THREADS`, `VECLIB_MAXIMUM_THREADS`, `TOKIO_WORKER_THREADS`, `VULPINE_HARDPOINT_CPUS`) and wraps shim launches with `taskset -c` on Linux |
| `license` | optional SPDX or model-family tag: permissive families (`MIT`, `Apache-2.0`, `BSD-3-Clause`, `ISC`, `CC-BY-4.0`) are redistributable; non-commercial, OML, OpenRAIL, and Llama-family tags (`NC`, `CC-BY-NC*`, `OML`, `NVIDIA-OML`, `OpenRAIL`, `Llama*`) are classified `local_only` and refused before bundling or redistribution; unrecognized tags require review |
| `capabilities` | closed; a slot that receives PCM needs `audio_in`, and one that produces it needs `audio_out` |
| `memory_peak_mb` | shown beside the shared host's budget; it never authorizes a load |
| `budget_ms` | the implementation's declared latency budget; decision, wake and brain turn cost is measured from traces, not qualification time |
| `fallback` | what the owner binds when this one fails qualification or goes `unavailable` |
| `reference_voices` | optional, `tts` only: up to four voice names the server falls back to; the voice check after a bind compares the configured voice with each (hardpoint.tts.v1) |
| `[stt]` | optional, `stt` only: `partials` (`"re-decode"` or `"cache-aware"`) and `endpoint` (`"none"`, `"vad"`, or `"model-eou"`), surfaced in `vulpine setup hardpoint inventory`, `check`, and `hardpoint-check` readouts so operators and fixture probes know what an STT implementation supports |
| `[hardware]` | optional: host capability constraints (`cpu_isa`, `any_cpu_isa` from `avx2`, `vnni`, `amx`, `i8mm`, `neon`; `any_gpu` from `metal`, `cuda`, `vulkan`; `apple_silicon`; `os`; `arch`), evaluated by `vulpine setup hardpoint inventory` |

Decision, wake and brain entries require a matching Catalog pin at bind time.
Brain pins cover the command and its companion files as well as the manifest.
STT/TTS keep their earlier admission behavior.

## Binding

```toml
[hardpoints]
tts = "my-tts"
stt = "parakeet-silero"
```

There is exactly one effective binding per slot per scope. A missing slot means the built-in. `tts_voice` (optional)
names the voice a `tts` Catalog implementation speaks in (hardpoint.tts.v1).
`[adapters] stt` and `tts` are deprecated aliases for `[hardpoints] stt` and `tts`. A loadout that sets both forms for
one slot is refused `binding_conflict`. `[hardpoints] user` (on by default) switches every `user` implementation.

The Gateway window's Hardpoints page can set a gateway-wide selection (`[admin] config_writes` must be on).
Confirming a choice writes the config overlay; it does not replace the running implementation. Decision and wake
apply on restart. STT, TTS, the TTS voice, and brain apply to new sessions, overriding the loadout's choice.

## Qualification and states

| state | meaning |
|---|---|
| `declared` | the loadout names it |
| `admitted` | the manifest parses, its slot is open, the contract range overlaps, the capabilities are declared and allowed, and the transport and endpoint are allowed |
| `qualified` | the slot's probe passed within 5 s: TTS renders bytes without playback; STT opens its worker wire; decision checks identity and a synthetic answer; wake checks silence and a positive fixture; brain exercises RPC in confinement |
| `bound` | the owner installed it for the scope |
| `live` / `degraded` / `unavailable` | the readiness the owner reports while bound |
| `retired` | unbound at the scope's end, or replaced at the next bind |

The owner never claims ready on a binding that is not `qualified`. A failed qualification binds the `fallback` and
reports the bind `degraded {reason: qualification_failed}` in the Admin and the trace. With `fallback = "none"`, the
bind is refused. For STT/TTS, the Admin can mark a slow qualification over budget without refusing the bind.
For decision, wake and brain the probe runs outside the turn. Compare the paired trace percentiles to the
slot's turn budget; a fast qualification does not establish a fast turn.

A crash or hang is supervised like any adapter (the gateway): restart with
backoff, then `unavailable` and the fallback. A slot's failure never ends a session that its fallback can carry.

Built for `tts` (the gateway):

- A render that fails before its first audio counts one failure against `[adapters.supervision]` (`max_restarts`
  inside `window_ms`). The fallback built-in speaks that request again, and every later one the implementation still
  held. The session hears the built-in and sees no error.
- A render that fails after its audio started passes its error through.
- While the backoff runs, the fallback carries new requests. After the backoff, the next request tries the
  implementation again.
- Past the budget the implementation is `unavailable {reason: implementation_unavailable}` for the rest of the
  session. The Admin row names the fallback as what carries the slot. One `hardpoint_unavailable` trace row is
  written: slot, ids, failures, the server's words, no endpoint. The next bind qualifies it again.
- The fallback is built on the first failure, never at bind. An entry with `fallback = "none"` is not supervised: its
  errors reach the session.
- The budget is kept on the gateway's shared supervisor. The Health panel shows the implementation as
  `adapter.hardpoint.tts:<id>`: up after the bind, reconnecting with its attempts, degraded once the budget is spent.
  Each bind resets the row. With `[adapters.supervision] enabled = false` the session keeps its own budget.
- Once built, the fallback stays warm for the rest of the session, also when the implementation comes back. The
  session's TTS restart (`prewarm`) restarts it too. One `hardpoint_fallback_first_audio` trace row times the first
  moved reply, from the failure to the fallback's first audio, the fallback's start included.
- A turn that fails over stays one trace: a request's traceparent goes with it to whichever carrier speaks it, the
  fallback included when it re-speaks a failed request. Each move to the fallback writes one `tts_fallback_moved`
  row (the first held request id, ids, the moved, cut and unspoken counts, `down`, `move_ms` from the failure to the
  move), and a continuation refused because the carrier changed writes one `tts_continuation_refused` row (request
  id, `from`, `to`, `prepared_dropped`). Counts and ids only, never text.

Built for `stt` (the gateway), the same way:

- A user recognizer that fails before the utterance's transcript counts one failure against the same budget: a
  refused send, a terminal transport error, or a recognition error. The session sees none of them.
- The utterance in flight is spoken again into the built-in recognizer from the audio kept since the last transcript
  (at most about 15 s at 24 kHz). That utterance and the next are the built-in's. A cohort the implementation left
  open is closed with `speech_stopped` first, so the turn takes the built-in's cohort.
- After those two, once the backoff has passed and no utterance is open, the next audio tries the implementation
  again on a fresh connection.
- Past the budget it is `unavailable {reason: implementation_unavailable}` for the session, with the same Admin row,
  `hardpoint_unavailable` trace row and `adapter.hardpoint.stt:<id>` Health row as `tts`. A rebuild inside the session
  (a transition) keeps the wrap and starts on the built-in once the budget is spent.
- A fallback that cannot be built passes the implementation's terminal error through, and an entry with
  `fallback = "none"` is not supervised. Either way `[stt] on_fault` applies.

## Readback

- **Wire:** not built. `readiness` is to gain one `ReadinessOwner` per opened slot, additive within protocol 5; today
  its owners are the wake detector and speech output.
- **Admin:** a Hardpoints card, one row per slot:
  - desired, effective and live;
  - the provenance;
  - the contract version spoken;
  - the last qualification receipt (outcome, measured ms, when);
  - for a `tts` implementation, its voice check once it ran (its own voice, fell back, or unchecked);
  - whether the probe was over the leg's budget (live p50 and p90 are not built);
  - the fallback in use.
- **Trace:** one `hardpoint_bound` row per bind: slot, implementation id, provenance, state, ms. No path, no endpoint
  secret.

## Errors

A bind refusal names one reason: `unknown_slot`, `slot_not_open`, `unknown_implementation`, `manifest_invalid`,
`contract_unsupported`, `digest_mismatch`, `capability_undeclared`, `transport_not_allowed`, `binding_conflict`,
`qualification_failed` (only with no fallback), `switched_off` (a `user` implementation with `[hardpoints] user =
false` and no fallback). It is refused as `loadout_resolution_failed`, with the reason in the trace and the Admin.
A degraded bind carries `qualification_failed` or `switched_off` as its reason. `implementation_unavailable` is never
a refusal: it is the reason an `unavailable` row carries once a bound implementation spent its restart budget.

## Compatibility

hardpoint.v1 and each `hardpoint.<slot>.v<N>` carry their own `major.minor`. A minor may open a slot,
add a transport, add an optional manifest field or a reason value, and widen a bound. It never removes a slot or a
field, changes a state's meaning, or requires a new manifest field. The `tts` conformance sample is a stub whose PCM
goes to bytes (below). Each slot adds its own sample when it opens.

## Check your own

(the gateway binary's `hardpoint-check`) runs this bind path on a Catalog
entry under the runtime root (`--root` for another): admission, then the slot's probe within the bind's 5 s. It
prints one line. With `--json` it prints the receipt (`vulpine.hardpoint_check.v1`: admission, qualification, ms
against the leg's budget, the reason; never an endpoint). It exits 0 when the entry would bind as itself.

serves and checks the `tts` sample
(the gateway): a stub Wyoming server whose PCM is fixed silence, 50 ms per
character at 24 kHz, 16-bit mono. It is the smallest server that passes hardpoint.tts 1.0.

From the `vulpine` CLI:

- `vulpine setup hardpoint inventory [--slot <slot>] [--config <path>] [--catalog <dir>] [--json]` inspects detected
  CPU ISA (`avx2`, `vnni`, `amx`, `i8mm`, `neon`) and GPU (`metal`, `cuda`, `vulkan`) capabilities, lists each slot's
  candidates as `available` or `unavailable` with a one-line reason, surfaces `[stt]` `partials`/`endpoint`, and names
  the recommended provider per slot (`vulpine.hardpoint-inventory.v1`).
- `vulpine setup hardpoint check <id> [--slot <slot>] [--catalog <dir>] [--probe] [--json]` runs manifest admission
  and, with `--probe`, runs the slot's loopback probe and prints first-chunk ms against the slot's turn-budget leg
  (`vulpine.hardpoint-check.v1`).
