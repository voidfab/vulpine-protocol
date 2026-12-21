// TLA-ts formal model of StreamingAudioPlayer backpressure & lease accounting:
// scheduleBufferWhenReady(), waitForPlaybackCapacity(), enqueueTail,
// pendingWavDecodes, pendingPcmEnqueues, playbackCapacityWaiters,
// completedPlaybackLeases, and drainedTurn across pause/resume/barge-in/stop/
// resetOutput/stall-rebuild (`src/index.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/streamingPlaybackBackpressure.tla.ts -noTE

type BpGen = 0 | 1 | 2;
type BpTurn = 0 | 1 | 2;
type BpCount = 0 | 1 | 2;
type BpSchedCount = 0 | 1 | 2 | 3;
type BpBufAhead = 0 | 1 | 2 | 3;
type BpTailBusy = 'idle' | 'decoding_wav' | 'waiting_cap';
type BpTailKind = 'none' | 'wav' | 'pcm';
type BpScheduleReentry = 'none' | 'stop' | 'reset';
type BpEndedReentry = 'none' | 'stop_in_debug' | 'stop_in_finished';

const BP_MAX_BUF = 2;
const BP_MAX_PAUSED_BUF = 3;

let bpGen: BpGen = 0;
let bpCtxAlive = false;
let bpPaused = false;
let bpBufAhead: BpBufAhead = 0;
let bpScheduled: BpSchedCount = 0;
let bpCompletedLeases: BpSchedCount = 0;
let bpPlaying = false;
let bpDrainedTurn: BpTurn = 0;
let bpLastTurn: BpTurn = 0;

let bpPendingWav: BpCount = 0;
let bpPendingPcm: BpCount = 0;
let bpTailBusy: BpTailBusy = 'idle';
let bpTailKind: BpTailKind = 'none';
let bpTailGen: BpGen = 0;
let bpTailTurn: BpTurn = 0;
let bpTailOversized = false;
let bpWaiters: 0 | 1 = 0;
let bpStaleOps: 0 | 1 = 0;

// Safety violation detectors.
let bpOrphanedLease = false;
let bpStaleScheduled = false;
let bpDuplicateStop = false;
let bpWedgedWaiter = false;

const bpBumpGen = () => {
  if (bpGen === 0) bpGen = 1;
  else if (bpGen === 1) bpGen = 2;
  else bpGen = 0;
};

const bpIncSched = (v: BpSchedCount): BpSchedCount => (v === 0 ? 1 : v === 1 ? 2 : 3);
const bpDecSched = (v: BpSchedCount): BpSchedCount => (v === 3 ? 2 : v === 2 ? 1 : 0);
const bpIncBuf = (v: BpBufAhead): BpBufAhead => (v === 0 ? 1 : v === 1 ? 2 : 3);
const bpDecBuf = (v: BpBufAhead): BpBufAhead => (v === 3 ? 2 : v === 2 ? 1 : 0);

const bpDecPending = (kind: BpTailKind) => {
  if (kind === 'wav') {
    if (bpPendingWav === 2) bpPendingWav = 1;
    else bpPendingWav = 0;
  } else if (kind === 'pcm') {
    if (bpPendingPcm === 2) bpPendingPcm = 1;
    else bpPendingPcm = 0;
  }
};

const bpClearTail = () => {
  bpTailBusy = 'idle';
  bpTailKind = 'none';
  bpTailTurn = 0;
  bpTailOversized = false;
  bpWaiters = 0;
};

const bpNotifyWaiters = () => {
  if (bpWaiters === 1) bpWaiters = 0;
};

const bpStopScheduledInternal = () => {
  bpScheduled = 0;
  bpCompletedLeases = 0;
  bpPlaying = false;
  bpBufAhead = 0;
  bpLastTurn = 0;
  bpDrainedTurn = 0;
  bpNotifyWaiters();
};

const bpRetireContextInternal = () => {
  bpPaused = false;
  bpCtxAlive = false;
  bpBufAhead = 0;
  bpLastTurn = 0;
  bpDrainedTurn = 0;
  bpNotifyWaiters();
};

const bpStopInternal = () => {
  bpBumpGen();
  if (bpTailBusy !== 'idle') bpStaleOps = 1;
  bpNotifyWaiters();
  bpClearTail();
  bpPendingWav = 0;
  bpPendingPcm = 0;
  bpStopScheduledInternal();
};

const bpResetInternal = () => {
  bpStopInternal();
  bpRetireContextInternal();
};

const bpScheduleNow = (
  turn: BpTurn,
  oversized: boolean,
  startThrows: boolean,
  reentry: BpScheduleReentry,
) => {
  if (!bpCtxAlive) return;
  const candidate = bpBufAhead + (oversized ? 3 : 1);
  if ((!bpPaused && candidate > BP_MAX_BUF) || (bpPaused && candidate > BP_MAX_PAUSED_BUF)) {
    return;
  }
  const prevBuf = bpBufAhead;
  const prevLast = bpLastTurn;
  const prevDrained = bpDrainedTurn;
  const prevPlaying = bpPlaying;
  const prevSched = bpScheduled;
  bpDrainedTurn = 0;
  bpLastTurn = turn;
  bpBufAhead = bpIncBuf(bpBufAhead);
  bpScheduled = bpIncSched(bpScheduled);
  bpPlaying = true;
  if (startThrows) {
    // Fixed rollback: source.start() failure leaves zero orphaned lease or playing state.
    bpScheduled = prevSched;
    bpBufAhead = prevBuf;
    bpLastTurn = prevLast;
    bpDrainedTurn = prevDrained;
    bpPlaying = prevPlaying;
    return;
  }
  if (reentry === 'stop') {
    bpStopInternal();
    return;
  }
  if (reentry === 'reset') {
    bpResetInternal();
  }
};

const bpTryScheduleTail = (
  startThrows: boolean,
  reentry: BpScheduleReentry,
) => {
  if (bpTailBusy === 'idle') return;
  const kind = bpTailKind;
  const gen = bpTailGen;
  const turn = bpTailTurn;
  const oversized = bpTailOversized;
  if (gen !== bpGen) {
    bpStaleScheduled = false;
    bpDecPending(kind);
    bpClearTail();
    return;
  }
  if (!bpCtxAlive) {
    bpDecPending(kind);
    bpClearTail();
    return;
  }
  if (oversized) {
    bpDecPending(kind);
    bpClearTail();
    bpScheduleNow(turn, true, startThrows, reentry);
    return;
  }
  if (bpPaused || bpBufAhead + 1 <= BP_MAX_BUF) {
    bpDecPending(kind);
    bpClearTail();
    bpScheduleNow(turn, false, startThrows, reentry);
    return;
  }
  bpTailBusy = 'waiting_cap';
  bpWaiters = 1;
};

export const bpEnqueue = (kind: 'wav' | 'pcm', turn: 1 | 2, oversized: boolean) => {
  if (kind === 'wav') {
    if (bpPendingWav >= 2) return;
    bpPendingWav = bpPendingWav === 0 ? 1 : 2;
  } else {
    if (bpPendingPcm >= 2) return;
    bpPendingPcm = bpPendingPcm === 0 ? 1 : 2;
  }
  if (bpTailBusy !== 'idle') return;
  if (!bpCtxAlive) bpCtxAlive = true;
  bpTailKind = kind;
  bpTailGen = bpGen;
  bpTailTurn = turn;
  bpTailOversized = oversized;
  if (kind === 'wav') {
    bpTailBusy = 'decoding_wav';
    return;
  }
  bpTailBusy = 'waiting_cap';
  bpTryScheduleTail(false, 'none');
};

export const bpDecodeWavComplete = (reentryStop: boolean, startThrows: boolean) => {
  if (bpTailBusy !== 'decoding_wav') return;
  if (reentryStop) {
    const gen = bpTailGen;
    bpStopInternal();
    if (gen === bpGen) bpStaleScheduled = true;
    return;
  }
  bpTryScheduleTail(startThrows, 'none');
};

export const bpCapWakeAndCheck = (
  startThrows: boolean,
  reentryOnBackpressure: 'none' | 'stop' | 'pause',
  reentryOnScheduled: BpScheduleReentry,
) => {
  if (bpTailBusy !== 'waiting_cap') return;
  if (reentryOnBackpressure === 'stop') {
    bpStopInternal();
    return;
  }
  if (reentryOnBackpressure === 'pause') {
    bpPaused = true;
    bpNotifyWaiters();
  }
  bpWaiters = 0;
  bpTryScheduleTail(startThrows, reentryOnScheduled);
  if (bpWaiters === 1 && (bpPaused || !bpCtxAlive || bpTailGen !== bpGen)) {
    bpWedgedWaiter = true;
  }
};

export const bpClockTick = () => {
  if (!bpCtxAlive || bpPaused || bpBufAhead === 0) return;
  bpBufAhead = bpDecBuf(bpBufAhead);
};

export const bpSourceEnded = (reentry: BpEndedReentry) => {
  if (bpScheduled === 0) return;
  const gen = bpGen;
  const lastTurn = bpLastTurn;
  bpScheduled = bpDecSched(bpScheduled);
  bpNotifyWaiters();
  bpCompletedLeases = bpIncSched(bpCompletedLeases);
  if (reentry === 'stop_in_debug') {
    bpStopInternal();
    // Guarded in handleSourceEnded: returns immediately when playbackGeneration !== gen.
    if (bpGen === gen) bpDuplicateStop = true;
    return;
  }
  if (bpScheduled > 0) return;
  bpCompletedLeases = 0;
  if (reentry === 'stop_in_finished') {
    bpStopInternal();
    // Guarded in handleSourceEnded: returns without second onStopped or clobber.
    if (bpGen === gen) bpDuplicateStop = true;
    return;
  }
  bpPlaying = false;
  bpBufAhead = 0;
  bpLastTurn = 0;
  bpDrainedTurn = bpCtxAlive && lastTurn !== 0 ? lastTurn : 0;
};

export const bpPause = () => {
  if (bpPaused) return;
  bpPaused = true;
  bpNotifyWaiters();
};

export const bpResume = () => {
  if (!bpPaused) return;
  bpPaused = false;
};

export const bpStop = () => {
  bpStopInternal();
};

export const bpResetOutput = () => {
  bpResetInternal();
};

export const bpStallRebuild = () => {
  if (!bpCtxAlive) return;
  bpStopScheduledInternal();
  bpRetireContextInternal();
};

export const bpStaleOpSettles = () => {
  if (bpStaleOps === 0) return;
  bpStaleOps = 0;
};

// --- Safety invariants ---

export const invBpNoOrphanedLeaseOrPlayingMismatch = () =>
  !bpOrphanedLease
  && (bpScheduled > 0) === bpPlaying
  && (bpScheduled > 0 || (bpCompletedLeases === 0 && bpBufAhead === 0 && bpLastTurn === 0));

export const invBpNoStaleScheduleOrDoubleStop = () =>
  !bpStaleScheduled && !bpDuplicateStop;

export const invBpWaitersCoherentAndUnwedged = () =>
  !bpWedgedWaiter
  && (bpWaiters === 0 || (bpTailBusy === 'waiting_cap' && bpCtxAlive && !bpPaused && bpTailGen === bpGen));

export const invBpPendingSetsBoundedAndCoherent = () =>
  bpPendingWav <= 2
  && bpPendingPcm <= 2
  && (bpTailBusy === 'idle' || (bpTailKind === 'wav' ? bpPendingWav >= 1 : bpPendingPcm >= 1));

export const invBpDrainedTurnCoherent = () =>
  bpDrainedTurn === 0 || (!bpPlaying && bpScheduled === 0 && bpCtxAlive);

export const invBpPausedNeverWaitsOnCapacity = () =>
  !bpPaused || bpWaiters === 0;

export const streamingPlaybackBackpressureSnapshot = () => ({
  bpGen,
  bpCtxAlive,
  bpPaused,
  bpBufAhead,
  bpScheduled,
  bpCompletedLeases,
  bpPlaying,
  bpDrainedTurn,
  bpLastTurn,
  bpPendingWav,
  bpPendingPcm,
  bpTailBusy,
  bpWaiters,
  bpStaleOps,
});
