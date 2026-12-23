# decision.v1 conformance fixtures: three third-party `/v1/systemone` servers

Request bodies and reply shapes for vllm.cpp, mlx-serve and paddock, written
from their source, and the divergences decidectl's conformance check must name for each
(`crates/decidectl/src/conformance.rs`, held by `crates/decidectl/tests/conformance.rs`).

For the three third-party servers, no server was built or run and no model was loaded (the `d1-server-*` replies,
added later, are the one measured exception; see the table). Each source archive was read, never built. The archives
are not in this repository; the sha256 says which bytes were read:

| server | sha256 of the source archive |
|---|---|
| vllm.cpp | `31fd1dbdfca967a428b23d526de5920a365c069eb4808a7adfeffe4b34cebabf` |
| mlx-serve | `aa55333e09b24f0ec317a700834ec7b797ce56175969cdf4aa1bc8ed70a30a00` |
| paddock | `120de1faeb9267d4f13768ecc8e58b58f8aff5ff51289824d2a929e83c60c2c2` |

A path inside an archive is written `<server>:<path>`, leaving out the archive's top folder.

## What comes from the source, and what does not

- **From the source:** every reply's key set and key order, the type of each value, the rounding (none, two
  places or four), the probability formula and normalization, the confidence formula, which `model` the reply
  carries, the error body's shape, and each server's request limits (`cases.json` `profiles`, each with its
  `_source`).
- **Illustrative:** the logits or probabilities fed to each server's formula, token counts, latencies, and the
  model ids (`kev-4b-mlx`, `laya-mlx`, `diffusiongemma`, `laya-bundle`, `laya`, `gliner25`, `other-model`): a
  server reports the id it loaded, and these strings stand in for one. `tev1:0.8b` is the served name in
  vllm.cpp's own Tev1 page (`vllm.cpp:docs/models/tev1.md`). The `diagnostics` objects keep paddock's
  key set with short values; `routing.reason` is a placeholder for paddock's language router's text.
- The reply numbers were made by applying each server's answer builder, as read, to the illustrative logits.
  A real reply's numbers differ; its shape does
  not.

## The files

| file | what it is | source |
|---|---|---|
| `front-door.request.json` | vulpine's own wire request: `is_command`, `complete`, `family`, in pack order, `model: local`, descriptions as objects | written for this set |
| `golden-local.request.json`, `golden-tev1-named.request.json`, `golden-misnamed.request.json` | the typesafe-ai golden request (`benchmarks/fixtures/decision.v1/golden/systemone-request.json`) with `model` set to `local`, the served name, and a name the server does not serve | written for this set |
| `wide-25.request.json` | one choice of 25 options, one past Tev1's cap | written for this set |
| `vllm-cpp-tev1-{local,named,misnamed}.reply.json` | Tev1 through the request-level seam: `{model, answers, usage, latency_ms}`, `model` echoed from the request, answers unrounded in criteria order | `vllm.cpp:src/vllm/entrypoints/openai/api_server.cpp` `handle_systemone` (the `systemone_request_` branch), `vllm.cpp:src/vllm/model_executor/models/decision_scorer.cpp` `AnswerFromLogits` |
| `vllm-cpp-tev1-pack.reply.json`, `vllm-cpp-tev1-wide.reply.json` | the 400 bodies Tev1 answers vulpine's object descriptions and a 25-option question with | `decision_scorer.cpp` `CompileRequest` / `RequireWidth`, `vllm.cpp:src/vllm/model_executor/models/tev1_inference.cpp` `CompileRequest`, `api_server.cpp` `MakeError` |
| `vllm-cpp-laya.reply.json` | the Laya decision path: four-place rounding, an `rl_agent` per answer, every object's keys sorted (nlohmann `json`), `model` echoed | `vllm.cpp:src/vllm/entrypoints/openai/systemone.cpp` `BuildSystemOneAnswerDecision`, `api_server.cpp` `handle_systemone` |
| `vllm-cpp-ner.reply.json` | the NER path (GLiNER2.5) on `wide-25`: two-place rounding, so 25 probabilities sum to 1.04 | `systemone.cpp` `BuildSystemOneAnswer`, `R2` |
| `mlx-serve-kev.reply.json` | Kev on vulpine's front door: the loaded id, the contract's keys, criteria order, four places | `mlx-serve:src/kev.zig` `Engine.predict`, `appendAnswers`, `roundProb`; `mlx-serve:src/gen.zig` `handleDecisions` |
| `mlx-serve-laya.reply.json` | Laya: a `confidence` on every answer (a noul too) and `action.act_probability` | `mlx-serve:src/laya.zig` `writeAnswers` |
| `paddock-diffusiongemma.reply.json` | the block-diffusion reader: `agreement`, `outside`, a score's `level`, a top-level `diagnostics`; f32 values widened to f64 | `paddock:crates/paddock-runner/src/systemone/mod.rs` `decide`, `paddock:crates/paddock-runner/src/systemone/read.rs` `Folded::answer` |
| `paddock-laya.reply.json` | Laya on paddock: `answer_confidence`, `action`, a top-level `routing` naming the checkpoint (`english`) under the bundle's `model` | `paddock:crates/paddock-runner/src/systemone/laya/mod.rs` `decide`, `Read::answer`, the router |
| `d1-server-d1-2b-*.reply.json` | **measured, not written from source** (2026-11-05): LiquidAI d1-2B (bf16, MPS, revision `652f920e`) behind a small decision.v1 shim on a laptop, answering the five requests above. Each reads one divergence, `extra_top_level_key` (the shim's `latency_ms`), which a gateway tolerates | |
| `cases.json` | the cases: request, reply, served identity, server profile and the divergence kinds expected | written for this set; the `d1-server` profile and its five cases are measured |

`crates/decidectl/tests/fixtures/kev-serve-v1-models.json` is measured too: one `/v1/models` reply of a running
kev.serve server, with its run folders cut to `/runs/` and its counters rounded.

## Licenses

The replies were written by hand from each server's source: the key order, the rounding and the words of its errors
are the server's. No source file is copied here. The `golden-*` requests are the typesafe-ai request with its `model`
field changed.

| project | copyright | license |
|---|---|---|
| <https://github.com/Twister915/typesafe-ai> | Copyright 2026 Joseph Sacchini | Apache-2.0 |
| <https://github.com/localai-org/vllm.cpp> | Copyright 2026 Ettore Di Giacinto | Apache-2.0 |
| <https://github.com/ddalcu/mlx-serve> | Copyright (c) 2026 David Dalcu | MIT |
| <https://github.com/truespar/paddock> | Copyright (c) 2026 The Intelligence Company AB (publ) | MIT OR Apache-2.0 |
