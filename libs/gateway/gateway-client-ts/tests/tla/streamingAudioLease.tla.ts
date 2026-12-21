// TLA-ts formal model of StreamingAudioPlayer pause/resume/barge-in, paused-buffer cap,
// and VoiceGatewayClient playback observation lease handoff across mic heartbeats,
// player callbacks, finishAudioPlayback, and audio_reset (`src/index.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/streamingAudioLease.tla.ts -noTE

type CtxState = 'none' | 'running' | 'suspending' | 'suspended' | 'closed';
type Turn = 'none' | 't1' | 't2';
type ActiveTurn = 't1' | 't2';
type ChunkIdx = 0 | 1;
type MicFrameKind = 'active' | 'active_uncal' | 'echo_risk' | 'silent';

const MAX_NORMAL_SCHEDULED = 2;
const MAX_PAUSED_SCHEDULED = 3;

let clientConnected = true;

let ctxState: CtxState = 'none';
let paused = false;
let pauseBackstopArmed = false;
let playing = false;
let scheduledCount = 0;
let scheduledTurn: Turn = 'none';
let audibleArmTurn: Turn = 'none';
let audibleArmTimerArmed = false;
let audibleLeaseTurn: Turn = 'none';
let clockWatchArmed = false;
let stalled = false;

let observedLeaseTurn: Turn = 'none';
let observedLeaseChunk: ChunkIdx = 0;
let echoRiskTurn: Turn = 'none';
let refUncalibrated = false;
let finishedKeyTurn: Turn = 'none';
let finishedKeyChunk: ChunkIdx = 0;

let spuriousCrossTurnStop = false;
let staleSuspendWhileUnpaused = false;
let unpausedOverflowEnqueued = false;

const clientReportObserved = (turn: ActiveTurn, active: boolean) => {
  if (!clientConnected) return;
  if (!active) {
    if (observedLeaseTurn !== 'none' && observedLeaseTurn !== turn) {
      // Guard: stale stop from an earlier turn must never cancel a newer turn's observed lease.
      return;
    }
    observedLeaseTurn = 'none';
    observedLeaseChunk = 0;
    return;
  }
  if (observedLeaseTurn === turn) return;
  finishedKeyTurn = 'none';
  finishedKeyChunk = 0;
  observedLeaseTurn = turn;
  observedLeaseChunk = 0;
};

const clientFinishPlayback = (turn: ActiveTurn, chunk: ChunkIdx) => {
  if (!clientConnected) return;
  if (finishedKeyTurn === turn && finishedKeyChunk === chunk) return;
  if (observedLeaseTurn === turn && observedLeaseChunk === chunk) {
    observedLeaseTurn = 'none';
    observedLeaseChunk = 0;
  }
  finishedKeyTurn = turn;
  finishedKeyChunk = chunk;
};

const settleAudibleReport = () => {
  clockWatchArmed = false;
  audibleArmTurn = 'none';
  audibleArmTimerArmed = false;
  const lease = audibleLeaseTurn;
  if (lease === 'none') return;
  audibleLeaseTurn = 'none';
  clientReportObserved(lease, false);
};

const stopScheduled = () => {
  const finishedTurn = scheduledTurn;
  const hadScheduled = scheduledCount > 0;
  scheduledCount = 0;
  scheduledTurn = 'none';
  playing = false;
  // Barge-in / stop closes audible edge BEFORE finishes retire the lease.
  settleAudibleReport();
  if (hadScheduled && finishedTurn !== 'none') {
    clientFinishPlayback(finishedTurn, 0);
  }
};

const clearPause = () => {
  paused = false;
  pauseBackstopArmed = false;
};

const retireContext = () => {
  if (ctxState === 'none') return;
  ctxState = 'none';
  clockWatchArmed = false;
  clearPause();
  stalled = false;
};

export const enqueueChunk = (turn: ActiveTurn) => {
  if (ctxState === 'closed') {
    stopScheduled();
    retireContext();
  }
  if (ctxState === 'none') {
    ctxState = paused ? 'suspended' : 'running';
    stalled = false;
  } else if (ctxState === 'suspended' && !paused) {
    ctxState = 'running';
  } else if (ctxState === 'running' && paused) {
    ctxState = 'suspended';
  }
  // Normal buffer cap vs paused safety ceiling.
  const cap = paused ? MAX_PAUSED_SCHEDULED : MAX_NORMAL_SCHEDULED;
  if (scheduledCount >= cap) return;
  if (!paused && scheduledCount >= MAX_NORMAL_SCHEDULED) unpausedOverflowEnqueued = true;
  scheduledCount += 1;
  scheduledTurn = turn;
  playing = true;
  const currentTurn = audibleArmTurn !== 'none' ? audibleArmTurn : audibleLeaseTurn;
  if (currentTurn !== turn) {
    audibleArmTurn = turn;
    audibleArmTimerArmed = !paused;
  }
};

export const audibleArmFire = (clockMoved: boolean) => {
  if (!audibleArmTimerArmed || audibleArmTurn === 'none' || paused) return;
  const lease = audibleArmTurn;
  audibleArmTurn = 'none';
  audibleArmTimerArmed = false;
  if (ctxState !== 'running' || !clockMoved) {
    stalled = true;
    stopScheduled();
    retireContext();
    return;
  }
  const previous = audibleLeaseTurn;
  audibleLeaseTurn = lease;
  if (previous !== 'none') {
    if (observedLeaseTurn !== 'none' && observedLeaseTurn !== previous && observedLeaseTurn === lease) {
      // Properly ignored by cross-turn guard; verify no clobber occurs.
      clientReportObserved(previous, false);
      if (observedLeaseTurn !== lease) spuriousCrossTurnStop = true;
    } else {
      clientReportObserved(previous, false);
    }
  }
  clientReportObserved(lease, true);
  if (ctxState === 'running' && !clockWatchArmed) clockWatchArmed = true;
};

export const clockWatchFire = (clockHealthy: boolean) => {
  if (!clockWatchArmed) return;
  clockWatchArmed = false;
  if (paused) return;
  if (!playing || audibleLeaseTurn === 'none') return;
  if (ctxState !== 'running' || !clockHealthy) {
    stalled = true;
    stopScheduled();
    retireContext();
    return;
  }
  clockWatchArmed = true;
};

export const pausePlayback = () => {
  if (paused) return;
  paused = true;
  pauseBackstopArmed = true;
  clockWatchArmed = false;
  audibleArmTimerArmed = false;
  if (ctxState === 'running') {
    ctxState = 'suspending';
  }
};

export const suspendSettled = () => {
  if (ctxState !== 'suspending') return;
  if (paused) {
    ctxState = 'suspended';
  } else {
    // Pause raced with resume: immediately restore running state instead of leaving ctx suspended.
    ctxState = 'running';
  }
};

export const resumePlayback = (fromBackstop: boolean) => {
  if (!paused) return;
  if (fromBackstop && !pauseBackstopArmed) return;
  clearPause();
  if (ctxState === 'suspending') {
    // Awaits pause.suspending, then resumes to running.
    ctxState = 'running';
  } else if (ctxState === 'suspended') {
    ctxState = 'running';
  }
  if (ctxState === 'running') {
    if (audibleArmTurn !== 'none' && !audibleArmTimerArmed) audibleArmTimerArmed = true;
    if (audibleLeaseTurn !== 'none' && playing && !clockWatchArmed) clockWatchArmed = true;
  } else if (ctxState === 'suspended') {
    staleSuspendWhileUnpaused = true;
  }
};

export const naturalDrain = () => {
  if (scheduledCount <= 0 || paused || ctxState !== 'running') return;
  const turn = scheduledTurn;
  scheduledCount -= 1;
  if (scheduledCount === 0) {
    playing = false;
    scheduledTurn = 'none';
    if (turn !== 'none') {
      clientFinishPlayback(turn, 0);
    }
    settleAudibleReport();
  }
};

export const bargeInAudioReset = () => {
  stopScheduled();
};

export const micFrameHeartbeat = (kind: MicFrameKind, turn: ActiveTurn, chunk: ChunkIdx) => {
  if (!clientConnected) return;
  const active = kind === 'active' || kind === 'active_uncal';
  const echoRisk = kind === 'echo_risk';
  if (active) {
    finishedKeyTurn = 'none';
    finishedKeyChunk = 0;
    observedLeaseTurn = turn;
    observedLeaseChunk = chunk;
  } else if (observedLeaseTurn !== 'none') {
    observedLeaseTurn = 'none';
    observedLeaseChunk = 0;
  }
  if (echoRisk) {
    echoRiskTurn = turn;
  } else if (echoRiskTurn !== 'none') {
    echoRiskTurn = 'none';
  }
  refUncalibrated = kind === 'active_uncal';
};

export const disconnectAndResetOutput = () => {
  clientConnected = false;
  observedLeaseTurn = 'none';
  observedLeaseChunk = 0;
  echoRiskTurn = 'none';
  refUncalibrated = false;
  finishedKeyTurn = 'none';
  finishedKeyChunk = 0;
  stopScheduled();
  retireContext();
};

export const reconnectClient = () => {
  if (clientConnected) return;
  clientConnected = true;
};

export const streamingAudioSnapshot = () => ({
  clientConnected,
  ctxState,
  paused,
  pauseBackstopArmed,
  playing,
  scheduledCount,
  scheduledTurn,
  audibleArmTurn,
  audibleArmTimerArmed,
  audibleLeaseTurn,
  clockWatchArmed,
  stalled,
  observedLeaseTurn,
  observedLeaseChunk,
  echoRiskTurn,
  refUncalibrated,
  finishedKeyTurn,
  finishedKeyChunk,
  spuriousCrossTurnStop,
  staleSuspendWhileUnpaused,
  unpausedOverflowEnqueued,
});

export const invPausedDisarmsTimers = () =>
  !paused || (!audibleArmTimerArmed && !clockWatchArmed && !stalled);

export const invContextCoherentWithPause = () =>
  (!paused || ctxState === 'none' || ctxState === 'suspended' || ctxState === 'suspending' || ctxState === 'closed') &&
  !staleSuspendWhileUnpaused;

export const invScheduledBoundedAndPlayingCoherent = () =>
  scheduledCount >= 0 &&
  scheduledCount <= MAX_PAUSED_SCHEDULED &&
  !unpausedOverflowEnqueued &&
  playing === (scheduledCount > 0);

export const invAudibleAndClockWatchCoherent = () =>
  (!audibleArmTimerArmed || (audibleArmTurn !== 'none' && !paused && playing)) &&
  (!clockWatchArmed || (audibleLeaseTurn !== 'none' && !paused && playing && ctxState === 'running')) &&
  (playing || (audibleLeaseTurn === 'none' && audibleArmTurn === 'none' && !clockWatchArmed));

export const invNoCrossTurnLeaseClobber = () => !spuriousCrossTurnStop;

export const invNoDanglingClientLeaseWhenDisconnected = () =>
  clientConnected ||
  (observedLeaseTurn === 'none' &&
    echoRiskTurn === 'none' &&
    !refUncalibrated &&
    finishedKeyTurn === 'none');
