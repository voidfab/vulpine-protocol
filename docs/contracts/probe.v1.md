# probe.v1 — the per-utterance probe record beside utterance.v1


- Status: **built, on by default** (`[utterance] probe`, which needs `[utterance] rows`). The record and its switch.
  Nothing reads it as behavior; it is the training record (lens 1: every data point the audio gives is recorded, so
  fine-tunes, models and algorithms can be built from it later).
- The types: `ProbeRecord` and its blocks in `libs/gateway/gateway-protocol/src/probe.rs`. ts-rs generates the TypeScript bindings
  into `libs/gateway/gateway-protocol-ts`.
- The writer: the gateway, called by the utterance writer
  (the gateway).

## The rules

- **On by default.** `[utterance] probe = true`; `false` turns it off. With `rows` on, each committed spoken utterance gets one
  `probe` trace row after its `utterance` row. Off, nothing is computed.
- **Off the turn path.** The probe runs on the same blocking task as the utterance row, after that row is written,
  over the same in-memory copy of the segment. The commit seam reads one more boolean. Each record carries its own
  cost (`compute_us`).
- **Numbers only.** Numbers and closed words. No audio, no transcript word, no name. The record joins its
  utterance row by `turn_id` and is kept per `device_key`, as utterance.v1 is.
- **Versioned per block.** Every block carries a `version` word. A refit basis, a calibrated rule or a new extractor
  bumps that block's word, not the record's schema. A new field is optional and appended at the end of its block
, so a probe.v1 reader keeps working.
- **Reserved, never faked.** A number this build cannot measure honestly is absent, and the block says why.

## The record

The trace row's event is `probe`; its data is the record:

| field | content |
|---|---|
| `schema` | `probe.v1` |
| `turn_id`, `committed_at_ms`, `device_key` | the utterance.v1 row's |
| `extractor` | `gateway-probe@1` |
| `quality` | `quality@1`: `audio_ms`, `speech_ms` (active frames), `span_ms`, `voiced_ms`, `reliable` (300 ms of speech and 150 ms voiced) |
| `fluency` | `fluency@1`, below |
| `voice_quality` | `vq-3t@1`, below |
| `contour` | `fpca2@1`, below |
| `dial` | `dial-axes@1`, below |
| `projection` | `projection@0`: `status` `unavailable`, `reason` `no_embedding_space` |
| `compute_us` | the probe's own cost, microseconds |

The frames are the live estimator's (`operator_affect::prosody::contour`): 10 ms frames, the 20 ms level window, the
active mask within 35 dB of the loud frames, the same YIN (semitones above 100 Hz), with an octave guard folded in.

**fluency.** `source` is `word_timing` (the recognizer's word timings) or `vad_runs` (the active mask's runs; this
build's seam, since no word timings reach the commit yet). `unit` is `word` or `syllable_nucleus` (intensity peaks in
voiced frames, 2 dB over the dip before, within 25 dB of the loudest). Then `units`, `pauses_ge_250ms`,
`pauses_ge_500ms`, `pauses_ge_1000ms`, `pause_total_ms`, `mean_run_ms`, `speech_rate` and `articulation_rate` (units
per second over the span, and over the span less its pauses). The gaps come from `coreml_stt::chunk::find_gaps` over
spans whose end is the furthest end so far, so a nested word never opens a gap.

**voice_quality.** Over at most 96 voiced frames (40 ms, Hann): `hnr_db` (the normalized autocorrelation at the
period), `cpps_db` (Hillenbrand's cepstral peak over its regression line, smoothed 3 x 3, on this extractor's scale),
`h1h2_db` (uncorrected for formants), their medians; `frames`; `shares` (modal, breathy, creaky under the
three-threshold rule: creaky HNR < 10, CPPS < 5, H1-H2 < 0; breathy HNR < 10, H1-H2 > 10). `class` is reserved and
absent until CPPS is calibrated against a Praat-scale oracle (`cpps_calibrated` false; the spike's rule read
1054 / 1056 clips modal). `h1h2_corrected` is false. `rd` (the LF shape) is reserved and absent.

**contour.** Two functional-PCA scores per channel (F0 in semitones re the utterance's voiced median, energy in dB re
its 95th-percentile frame, each resampled to `grid` = 50 points over the speech span), projected on the basis named
by `basis_id`. With no basis configured (this build), `basis_id`, `f0_scores` and `energy_scores` are absent: a
score is never written without its basis.

**dial.** The utterance on voicetune's dial measure axes: `pace` (syllable nuclei per active second),
`pause_share` (inactive frames over the span), `pitch_range_st` (voiced 90th minus 10th percentile), `energy_db`
(active frames' median), and `over_own_range`, each over the dial's own range (1.44, 0.22, 4.0, 6.0).

## Rollback

Set `[utterance] probe = false` and restart: no probe row. The utterance row is unchanged either way.
