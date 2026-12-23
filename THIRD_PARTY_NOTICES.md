# Third-party notices

This repository's own code is MIT OR Apache-2.0 ([LICENSE-MIT](LICENSE-MIT),
[LICENSE-APACHE](LICENSE-APACHE)). Some files come from other people's work. This file names each one, its
license, its copyright line and what was taken. The commit is the upstream revision that was read.

Packages listed in the manifests and lockfiles, and models the command line downloads, are not in this repository.
Each keeps its own license.

## Copied files

Kept byte for byte.

### typesafe-ai contract fixtures

- Source: <https://github.com/Twister915/typesafe-ai>, read at `d4455efb1d061ae6aac47b40c42ef390182201b1`
- License: Apache-2.0
- Copyright 2026 Joseph Sacchini
- Here: `benchmarks/fixtures/decision.v1/golden`, `libs/gateway/gateway-protocol/tests/fixtures/decision.v1/golden`
- Three JSON fixtures from `tests/fixtures/contract/`, the same bytes in two folders.

## Adapted work

Rewritten for this project from the source named, and changed.

### auto-editor-rs FCPXML export

- Source: <https://github.com/bhubbard/auto-editor-rs>, read at `93a0a3677a1dec274f92f4a5032a030ccf37af7b`
- License: Unlicense
- No copyright claimed: released into the public domain
- Here: `crates/vulpine_cli/src/audio_views_nle.rs`
- The outline of the FCPXML document it writes. Changed: rational frame times, escaping, markers and one asset per clip.

### chrome-on-aituber idle gaze

- Source: <https://github.com/shinshin86/chrome-on-aituber>, read at `9e8ec06748c85ad05ef828c6898d66a089214fd9`
- License: MIT
- Copyright (c) 2026 Yuki Shindo
- Here: `libs/gateway/gateway-client-ts/src/presentation/idleLife.ts`
- The idle gaze: rest, turn, hold and return, with its rest and hold times. Changed: a seeded reducer with a spring, and the blink, breath, mood and beats are ours.

### GT7 tone mapping sample

- Source: <https://blog.selfshadow.com/publications/s2025-shading-course/pdi/supplemental/gt7_tone_mapping.cpp>, read at `version 1.0 (2025-08-10)`
- License: MIT
- Copyright (c) 2025 Polyphony Digital Inc.
- Here: `crates/vulpine_cli/src/audio_views_looks.rs`
- The two-pass blend (per channel and through ICtCp) and its blend and fade constants. Changed: the curve, the knee and the chroma fade are ours.

### mlx-serve reply shapes

- Source: <https://github.com/ddalcu/mlx-serve>, read at `dc95f491e45198b3f9c5f8bea8e3c3df7148ff8c`
- License: MIT
- Copyright (c) 2026 David Dalcu
- Here: `benchmarks/fixtures/decision.v1/third-party/mlx-serve-*.reply.json`
- Sample replies written by hand from the server source. No source file is included.

### paddock reply shapes

- Source: <https://github.com/truespar/paddock>, read at `b4b2953708aa86bc7d234af4c330da1aa8869061`
- License: MIT OR Apache-2.0
- Copyright (c) 2026 The Intelligence Company AB (publ)
- Here: `benchmarks/fixtures/decision.v1/third-party/paddock-*.reply.json`
- Sample replies written by hand from the server source. No source file is included.

### Stack-chan face state

- Source: <https://github.com/stack-chan/stack-chan>, read at `9b99e43a2e912b603e266c39ae5d62fce0b49c9e`
- License: Apache-2.0
- Copyright 2021 Shinya Ishikawa
- Here: `libs/gateway/gateway-client-ts/src/presentation/faceState.ts`
- The face-state table, its defaults and the order of the emotions. Changed: types, clamping, and the mood and capability parts are ours.

### typesafe-ai contract request, `model` changed

- Source: <https://github.com/Twister915/typesafe-ai>, read at `d4455efb1d061ae6aac47b40c42ef390182201b1`
- License: Apache-2.0
- Copyright 2026 Joseph Sacchini
- Here: `benchmarks/fixtures/decision.v1/third-party/golden-*.request.json`
- The golden request above with its `model` field changed.

### vllm.cpp reply shapes

- Source: <https://github.com/localai-org/vllm.cpp>, read at `5f1e4477e29aa908b1d3d1f112bff50bfd30f0b7`
- License: Apache-2.0
- Copyright 2026 Ettore Di Giacinto
- Here: `benchmarks/fixtures/decision.v1/third-party/vllm-cpp-*.reply.json`
- Sample replies written by hand from the server source: the key order, the rounding and the words of its errors. No source file is included. Its NOTICE file says it is a C++ port of vLLM (https://github.com/vllm-project/vllm, Apache-2.0).

### yume lip sync

- Source: <https://github.com/HoshiyoShiro/yume>, read at `25f04074faa9f55f577a30439d3dfeabe88caebd`
- License: MIT
- Copyright (c) 2026 Hoshy
- Here: `libs/gateway/gateway-client-ts/src/presentation/mouth.ts`
- The loudness envelope over a decaying peak. Changed: decibels, a noise floor, the timing, and the round-to-wide reading.

### YunusPi decision client

- Source: <https://github.com/yunusemrejr/yunuspi>, read at `b77e26a887ccc3b22132f4a4754fb12adf888ac2`
- License: MIT
- Copyright (c) 2026 YunusPi contributors
- Here: `crates/decidectl/src/lib.rs`
- The rules of its decision client (the model cascade, the breaker, the shared in-flight call, the reply guard), written anew in Rust and changed.

## Ideas

Credit, not a license condition: the idea was followed, and no code was taken.

### aiavatarkit

- Source: <https://github.com/uezo/aiavatarkit>, read at `45b2adefb311713ee687f63a3755868a47c5bbaa`
- License: Apache-2.0
- Copyright (c) 2023 uezo
- Here: `libs/gateway/gateway-client-ts/src/presentation/mouth.ts`
- A five-vowel mouth label.

### fsearch

- Source: <https://github.com/noahdunnagan/fsearch>, read at `4bc11cef48db33c45cff6578037cadb3a22bdd91`
- License: MIT
- Copyright (c) 2026 Noah Dunnagan
- Here: `docs/contracts/file.v1.md`
- The contract describes a file-name ranking that follows it. The code of that ranking is not in this repository.

### gpui-updater

- Source: <https://github.com/AprilNEA/gpui-updater>, read at `a7343f3f3c168cf02c4e0f11fbaa462451c2a8e0`
- License: MIT OR Apache-2.0
- Copyright (c) 2026 AprilNEA
- Here: `crates/update_guard/Cargo.toml`, `crates/update_guard/src/lib.rs`
- The order of the checks an update passes before it is installed.

### Kokoro-Engine band ratio

- Source: <https://github.com/chyinan/Kokoro-Engine>, read at `37eaca6b83e40d7b1d8319c69f4cb48ca78d4407`
- License: MIT
- Copyright (c) 2026 chyinan
- Here: `libs/gateway/gateway-client-ts/src/presentation/mouth.ts`
- The two frequency bands whose ratio tells a round mouth from a wide one.

### Meuxe

- Source: <https://github.com/meet447/Meuxe>, read at `478543e2ed6a4d7facae0cee5cedfdab0576d085`
- License: MIT
- Copyright (c) 2026 The Meuxe contributors
- Here: `libs/gateway/gateway-client-ts/src/presentation/mouth.ts`
- A mouth that follows the played audio.

### mochi

- Source: <https://github.com/liyu-1028/mochi>, read at `eeccd6f66310ced6cf3221a84ce1e7c327e33b0d`
- License: MIT
- Copyright (c) 2026 Mochi Contributors
- Here: `libs/gateway/gateway-client-ts/src/presentation/idleLife.ts`
- Breath and sway as slow sines at unrelated rates.

### openpets

- Source: <https://github.com/OpenPetsHQ/openpets>, read at `9b23afaeb45c7974c4d2537973e3334f4eb94fe4`
- License: MIT
- Copyright (c) 2026 OpenPets
- Here: `libs/gateway/gateway-client-ts/src/presentation/toolActivity.ts`
- A closed list of tool activities, and an error shown for five seconds.

### pioneer

- Source: <https://github.com/pioneerdotai/pioneer>, read at `29223426955970dd809ffeb3481625ce23c0291b`
- License: MIT
- Copyright (c) 2026 Alexander Oskin
- Here: `libs/gateway/gateway-client/Cargo.toml`, `libs/gateway/gateway-client/src/backoff.rs`
- A percent jitter on the reconnect delay, in a client crate no user interface owns.

### pipecat client transports

- Source: <https://github.com/pipecat-ai/pipecat-client-web-transports>, read at `48d55878ad28e3e776336164ce8da54dfc8ec53f`
- License: BSD-2-Clause
- Copyright (c) 2024, Daily
- Here: `libs/gateway/gateway-client-ts/tests/livenessWatchdog.test.ts`
- Probing a silent socket, then closing and reconnecting it.

### Scrawl

- Source: <https://github.com/kitlangton/scrawl>, read at `706ea6e45ac4486781f566e0473e04d8da30101a`
- License: MIT
- Copyright (c) 2026 Kit Langton
- Here: `docs/contracts/capture.v1.md`, `libs/gateway/gateway-protocol/src/capture.rs`
- The parts of a capture: keyframes, marks and a transcript.

### wawa-lipsync

- Source: <https://github.com/wass08/wawa-lipsync>, read at `312dc31a1ee998248aae3431474f455bfc3ae3e1`
- License: MIT
- Copyright (c) 2025 Wassim SAMAD
- Here: `libs/gateway/gateway-client-ts/src/presentation/mouth.ts`
- Mouth shapes read from the bands of the played audio.

### zeron

- Source: <https://github.com/zeronsh/zeron>, read at `1b961e6398c3ed952794c395682431f7bb188429`
- License: MIT
- Copyright (c) 2026 Wing
- Here: `docs/contracts/visual.v1.md`
- A tool that sends a small sandboxed program for the frontend to draw.

## The MIT License

For each MIT entry above, under its own copyright line:

```text
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## The Apache License, Version 2.0

For each Apache-2.0 entry above, the license text is [LICENSE-APACHE](LICENSE-APACHE).
