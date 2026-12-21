# turn-budget.v1 — each turn leg's millisecond budget


- Status: live. A feature that adds 50 ms to a turn names the 50 ms it saves elsewhere.
- The table: `docs/contracts/turn-budget.v1.toml`. The gateway compiles it in (the gateway),
  so the Admin row and the contract cannot drift. reads the same file over traces.

## The legs

A spoken turn is cut into legs that end where the next begins. Each leg has a closed name: the table's `leg`, which
is also the Admin's wire word. No wire word carries `token`, which the Admin socket blanks.

| leg | from | to | traced by |
|---|---|---|---|
| `speech_end_to_commit` | the segmenter's speech end (`stt_endpoint_decided` minus `decided_after_end_ms`) | `turn_user_committed` | both rows |
| `commit_to_first_text` | the commit | the brain's first text (`brain_first_token`) | both rows; the `turn.brain_first_token` span and its legs |
| `first_text_to_first_audio` | the first text | the TTS worker's first audio chunk (`tts_first_audio_chunk`) | both rows; the `turn.tts_*` spans |
| `first_audio_to_audible` | the first chunk | the client's first `frontend_audio_play_observed {active}` | both rows; `turn.frontend_playback_start` |
| `tool_round` | a round's first tool call opening | its last result | `tool_round {ms, calls, tools}` |
| `visual_paint` | a render sent to the frontend | its `drawn` receipt | `render_receipt.paint_ms` |
| `barge_stop` | an interrupt's arrival (the client's barge-in, else the interrupt frame) | the gateway's `AudioReset` | `barge_stop {ms, reason}` |

### Reach legs (`[[reach_legs]]`)

A remote turn over `vulpine/voice/1` (voice addendum)
has two legs that the reach edges measure, not the gateway. They sit in the table's own `[[reach_legs]]` list,
outside the gateway's compiled leg list, the Admin's row and the gate's legs.

| leg | from | to | traced by | budget (design) |
|---|---|---|---|---|
| `reach_uplink` | the client's capture | the helper's PCM out to the gateway | not yet: it needs a clock-offset estimate between the two edges | p50 80 / p90 150 ms |
| `reach_jitter` | a reply's first frame arrival | its first slot due | `voice_media first_depth_ms` (the client relay) | p50 60 / p90 120 ms |

`reach_jitter` is part of `first_audio_to_audible`. It is reported, never added a second time. Reach is off the
in-house turn path.

### Chain legs (`[[chain_legs]]`)

One reducer reads the whole turn, from the wake to the task done:
prints each turn's chain, every leg's
p50 / p95, the slowest legs and the slowest tools. A host's traces are copied with
(numbers, tool and model names only). The legs it adds
to the seven above sit in their own `[[chain_legs]]` list, outside the gateway's compiled legs, the Admin's row and
the gate's legs. A chain leg is budgeted only from a measured read of at least 30 samples; every other one is
`budget = "unset"` with a note.

| leg | from | to | traced by |
|---|---|---|---|
| `wake_to_speech_start` | the wake detector's row | the speech start (the operator spoke after the wake) | `invocation_detected`, `utterance_window` |
| `speech_start_to_wake` | the speech start | the wake detector's row (the wake word opened the utterance) | the same |
| `speech_start_to_speech_end` | the speech start | the speech end (the operator talking: never budgeted) | `utterance_window` |
| `decision_elapsed` | the decision model asked | its answer (decision.v1's own elapsed) | `decision_shadow.elapsed_ms` |
| `commit_to_brain_request` | the commit | the brain's request (negative when speculative) | `brain_request_start`, `speculation_brain_dispatch` |
| `brain_request_to_first_thinking` | the brain's request | its first thinking frame | `brain_first_token.thinking_ms` |
| `thinking_to_first_text` | the first thinking frame | the first text | `brain_first_token.thinking_ms` |
| `tool_call` | one tool call | its result, by tool name | `tool_round.tools [{tool, ms}]` |
| `commit_to_task_done` | the commit | `brain_done`, then the reply's playback retired | `brain_done`, `turn_audio_completed`, `frontend_audio_play_finished` |
| `commit_to_answer` | the commit | the first spoken text carrying the facts asked for | not in traces (no words there): the eval's `answer_ms` |

The thinking text never reaches a trace row: only its ms (`thinking_ms`) and the provider's token count
(`brain_usage.reasoning`).

### Client legs (`[[client_legs]]`)

The Glyph's native voice session (the phone app's `continuous` feature) saves time the gateway's
legs cannot see. Two client measures report it, in their own `[[client_legs]]` list, outside the gateway's compiled
legs, the Admin's row and the gate's legs, as the reach legs are. Design budgets until an A/B measurement.

| leg | from | to | traced by | budget (design) |
|---|---|---|---|---|
| `capture_to_wire` | a capture frame's `captured_at` | its hand-off to the wire worker | the session's stats (`session/measure.rs`), read through the door below | p50 15 / p90 25 ms |
| `reset_to_silent` | `audio_reset` received | the backend's `stop_playback` returning (silent within one output buffer) | the session's stats, through the door below | p50 10 / p90 20 ms |

The door (GGDOOR): the native process writes one `session_measures` line per completed turn, naming the turn, the
gateway session it measured (the trace file's stem) and each measure's count, p50, p90 and max in microseconds, to
`~/Library/Logs/Glyph/glyph-native-session.log` (and to its stderr, which a Finder-launched app discards).
client` reads it against these budgets. The gateway's `protocol_negotiated` trace row
carries `session_origin: "native"` for a hello that declares the `session_origin_native` feature, so a native
session's trace is told from the page's and from every other client's without a blocks file.

The capture frame's saving reaches `speech_end_to_commit` in the room and not on the trace (the speech end is stream
time); `reset_to_silent` follows `barge_stop`, which ends at the gateway's reset. Neither is added to a turn leg.

### Duplex legs (proposed)

A session whose `duplex` slot is bound (
proposed; hardpoint.duplex.v1, draft) has no STT endpoint, decision ask or TTS request on
a turn the duplex implementation answers itself, so the four turn legs do not describe it. Two legs do. They are
proposed with the ADR and are not yet rows of the table: they join it as a `[[duplex_legs]]` list, outside the
gateway's compiled legs, the Admin's row and the gate's legs (as the reach, client and chain legs are), in the first
gateway slice that opens the slot, with their trace rows. Their budgets stay `unset` (TBD) until part 2
reads at least 30 samples of each.

| leg | from | to | traced by (planned) | budget |
|---|---|---|---|---|
| `speech_end_to_first_audio` | the gateway VAD's speech end (Silero in shadow on the same input; the implementation's own `input.turn {user_end}` is traced beside it, never graded) | the implementation's first audio frame of the reply or acknowledgment, as its `audio_chunk` enters the playback queue | a `duplex_first_audio` row | TBD (part 2) |
| `delegate_to_result` | a `delegate` received from the implementation | its `delegate.result` sent back: the Brain's whole round, tool rounds included | a `duplex_delegate` row; `tool_round` rows inside it as today | TBD (part 2) |

The number to beat for `speech_end_to_first_audio` is the cascade's chain p50 from speech end to the first audio chunk:
`speech_end_to_commit` + `commit_to_first_text` + `first_text_to_first_audio` (968 + 1287 + 380 ms in the measured
rows above). `first_audio_to_audible` follows both paths unchanged, because a duplex reply enters the same playback
queue. `delegate_to_result` overlaps the implementation's own speech (it acknowledges while the Brain works), so it is
reported beside the chain, never added to it.

The four turn legs sum to VART (speech end to audible). Wake to the speech end is
the operator speaking and is not a budget. A tool round and a paint sit inside or beside the brain's leg. They get
their own budgets because a new tool or panel is where a feature adds time. The rows carry milliseconds, counts and
closed words only: never a word, a turn id or a tool's name.

## The budget

Each leg has a `p50_ms` and a `p90_ms` budget and a `basis`:

- `measured`: the newest real read's nearest-rank p50/p90, rounded up to the next 50 ms. The read needs at least 30
  samples of the leg. The table keeps it under `measured` beside the budget.
- `design`: the leg had fewer than 30 samples. The budget is a design bound until a read has 30.

A leg is **over** when its p50 or its p90 is above the budget.

## The rules

1. A change on the turn path states its cost in milliseconds per leg, with a trace receipt (a `turn_budget.py` read
   before and after, or a bench that isolates the leg).
2. **A change that adds X ms to a leg names the leg that gives X ms back**, in the same item. A leg under budget has
   slack to spend, and spending it is still stated.
3. A budget moves only in the commit that carries the receipt measuring it, and only down, unless the operator rules
   otherwise on a named trade.
4. A new leg (a new seam on the turn path) gets a row, a trace row or span, and a `design` budget in the same change.

## Deadlines

Each leg without a deadline of its own is watched against its p90 times `[turn]
leg_deadline_factor` (default 3; 0 = off), the gateway. A leg still open at its
deadline reads `overdue` and writes `turn_leg_overdue {leg, phase: "passed", deadline_ms, factor}` at that moment
from its own timer, then `{phase: "settled", ms}` when it closes. Watching changes no turn.

| leg | deadline at k = 3 | its own deadline |
|---|---|---|
| `speech_end_to_commit` | 3,600 ms, from the speech end | none |
| `commit_to_first_text` | not watched | `[brain] first_reply_ms` restarts the brain |
| `first_text_to_first_audio` | 2,550 ms, when the session has a TTS | the first-byte hedge at `[tts] hedge_first_byte_ms` (a user TTS to the built-in, hardpoint.tts.v1; the built-in to a spare built-in worker), and the line stall bound `[tts] line_stall_ms` (15,000 ms with nothing from the voice: the line ends with its error, the reply shows as text, the TTS restarts at the next turn; `tts_line_stalled`) |
| `first_audio_to_audible` | 1,050 ms, once the client has acked playback | none |
| `tool_round` | 9,900 ms | per tool only |
| `visual_paint` | 300 ms, once the client has sent a drawn receipt | none |
| `barge_stop` | 450 ms | none |

Watching only writes rows. The legs that recover do so by their own deadline: the brain's first reply restarts the
brain, and the TTS's first byte is hedged and its line ended at the stall bound (the gateway),
so no spoken line waits on a voice that hangs without an error.

A new turn and a barge abandon the reply's legs without a row. The cost: one uncontended lock per leg event and one
sleeping timer task per opened leg.

## The gate

The merge enforces rules 1 and 2: a change to a turn-path file carries a `TURN-BUDGET:` block that states each
touched leg's measured delta, its receipt, and the leg that gives the time back
(prints it).

## Where it shows

- The Admin's Performance section, **Turn budget**: each leg's p50/p90 over its newest `window_turns` samples against
  the budget, over-budget legs first and marked (`AdminPerformanceSnapshot.turn_budget`, `AdminTurnBudget`). The
  samples live in the gateway's Performance store and start empty at every gateway start.
- Offline: over session traces or a `trace_rows`
  copy (`_s` rows, read directly without a split step) streams one session at a time and prints the same table with each
  leg's sample count. On traces without the `tool_round`, `render_receipt.paint_ms` and `barge_stop` rows, it pairs the
  presence, render and barge rows instead.

### Offline companion rows

Beside the seven budgeted legs in `legs` and the `first_words` block, reports four
companion blocks over the same streamed pass so felt latency and mixed-path shifts stay visible:

| block / field | what it measures | why it sits beside the table |
|---|---|---|
| `first_chunk`: `commit_to_first_chunk` beside `first_token_to_first_chunk` | `turn_user_committed` to `tts_first_audio_chunk`, next to `brain_first_token` to `tts_first_audio_chunk` (excluding flagged commit-ack audio) | changing brain thinking mode can lengthen the second while cutting the wait the user actually feels |
| `speech_end_to_commit_by_path`: `armed_hold` vs `endpoint` | `speech_end_to_commit` split by whether `armed_stt_release` preceded the commit (`armed_hold`) or it committed directly at the endpoint (`endpoint`) | the pooled median swings with path mix even when neither path moved |
| `vigil_first_audio_to_audible` (with `non_vigil`) | `first_audio_to_audible` for the `vigil` loadout beside all other loadouts | call playout runs longer than desktop playout and alone pushes pooled p90 over the 350 ms budget |
| `tts_cold_start` (`gateway_first_chunk`, `worker_ttfa`) | TTS requests starting after 15 min (900,000 ms) or more of server-wide idle | isolates idle cold-start stalls and tracks keep-alive impact |

The companion readers stream the same inputs (`trace_rows` copies or per-session traces):

- reads `trace_rows` copies directly, streams per session in a single pass, and
  carries the TTS sub-legs natively on each turn (`tts_text` split at `tts_mood_selected` into `tts_text_tag` +
  `tts_text_sentence`, plus `tts_queue`, `tts_pre`, `tts_server`, `tts_post`) and in the `tts_legs` summary block.
- streams per session, adds `p99` to every quantile block (`n`, `p50`, `p90`, `p99`), and
  adds `groups.by_session_turn` (`first` vs `warm` answered turn per session).
