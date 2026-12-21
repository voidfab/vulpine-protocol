// TLA-ts formal model of StreamingAudioPlayer output context lifecycle:
// interleaved ensureContext() (retiring.wait + interrupted resume + build +
// reconcileContextState), pause() (backstop + serialized ctx.suspend),
// resume() (pauseEpoch fencing + serialized ctx.resume), stop(), and
// retireContext() / resetOutput() / outputStalled() rebuilds (`src/index.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/streamingOutputContextLifecycle.tla.ts -noTE

type SoCtxId = 0 | 1 | 2;
type SoCtxState = 'none' | 'running' | 'suspended' | 'interrupted' | 'closed';
type SoRetiringCount = 0 | 1 | 2;
type SoSyncOp = 'none' | 'suspending' | 'resuming' | 'resuming_interrupted';
type SoEnsurePhase = 'idle' | 'await_retire' | 'await_interrupted' | 'await_reconcile';
type SoPauseReentry = 'none' | 'resume' | 'reset';
type SoResumeReentry = 'none' | 'pause' | 'reset';

let soCtxId: SoCtxId = 0;
let soCtxState: SoCtxState = 'none';
let soRetiring: SoRetiringCount = 0;

let soPaused = false;
let soBackstopArmed = false;

let soSyncOp: SoSyncOp = 'none';
let soSyncCtx: SoCtxId = 0;
let soSyncQueued = false;

let soResumePending = false;
let soResumeCurrent = false;
let soResumeCtx: SoCtxId = 0;

let soEnsurePhase: SoEnsurePhase = 'idle';
let soEnsureGenValid = false;
let soEnsureCtx: SoCtxId = 0;

let soPlaying = false;
let soAudibleArmed = false;
let soAudibleDeferred = false;
let soClockWatchArmed = false;
let soResumeTimedOut = false;
let soLateResumeCtx: SoCtxId = 0;
let soSuspendFailed = false;

// Safety violation detectors.
let soDoubleResume = false;
let soConcurrentTransition = false;
let soTouchedRetiredCtx = false;
let soStaleResumeEmitted = false;
let soStaleEnsureReturnedCtx = false;
let soTimerArmedWhilePaused = false;
let soRunningWhilePausedSettled = false;
let soSuspendedWhileUnpausedSettled = false;

const soNextCtxId = (id: SoCtxId): SoCtxId => (id === 1 ? 2 : 1);

const soIncRetiring = () => {
  if (soRetiring === 0) soRetiring = 1;
  else if (soRetiring === 1) soRetiring = 2;
};

const soClearPause = () => {
  if (!soPaused) return;
  soPaused = false;
  soBackstopArmed = false;
  if (soResumePending) soResumeCurrent = false;
};

const soStopScheduled = () => {
  soPlaying = false;
  soAudibleArmed = false;
  soAudibleDeferred = false;
  soClockWatchArmed = false;
};

const soRetireInternal = (slowClose: boolean) => {
  soClearPause();
  soResumeTimedOut = false;
  soSuspendFailed = false;
  if (soCtxId === 0) return;
  const oldId = soCtxId;
  const wasClosed = soCtxState === 'closed';
  soCtxId = 0;
  soCtxState = 'none';
  soClockWatchArmed = false;
  if (soLateResumeCtx === oldId) soLateResumeCtx = 0;
  if (soSyncCtx === oldId) {
    soSyncOp = 'none';
    soSyncCtx = 0;
    soSyncQueued = false;
  }
  if (!wasClosed && slowClose) soIncRetiring();
};

const soResetFromReentry = () => {
  if (soEnsurePhase !== 'idle') soEnsureGenValid = false;
  soStopScheduled();
  soRetireInternal(false);
};

const soNeedsReconcileOn = (ctx: SoCtxId): boolean => {
  const activeOnCtx = soSyncOp !== 'none' && soSyncCtx === ctx;
  const needsWork = soPaused ? soCtxState === 'running' : soCtxState === 'suspended';
  return activeOnCtx || needsWork;
};

const soStartReconcileOn = (ctx: SoCtxId) => {
  if (ctx === 0 || soCtxId !== ctx || !soNeedsReconcileOn(ctx)) return;
  if (soSyncOp !== 'none' && soSyncCtx === ctx) {
    soSyncQueued = true;
    return;
  }
  if (soPaused && soCtxState === 'running') {
    soSyncOp = 'suspending';
    soSyncCtx = ctx;
    return;
  }
  if (!soPaused && soCtxState === 'suspended') {
    if (soSyncOp === 'resuming' && soSyncCtx === ctx) soDoubleResume = true;
    soSyncOp = 'resuming';
    soSyncCtx = ctx;
  }
};

const soBuildCtx = (startsSuspended: boolean) => {
  soCtxId = soNextCtxId(soCtxId);
  soCtxState = startsSuspended ? 'suspended' : 'running';
  soResumeTimedOut = false;
  soSuspendFailed = false;
};

const soScheduleReadyChunk = () => {
  soPlaying = true;
  if (!soAudibleArmed && !soAudibleDeferred) {
    if (soPaused) soAudibleDeferred = true;
    else soAudibleArmed = true;
  }
};

const soEnsureBuildOrReconcile = (startsSuspended: boolean) => {
  if (soCtxId === 0) soBuildCtx(startsSuspended);
  const ctx = soCtxId;
  if (soNeedsReconcileOn(ctx)) {
    soStartReconcileOn(ctx);
    soEnsurePhase = 'await_reconcile';
    soEnsureCtx = ctx;
    return;
  }
  soEnsurePhase = 'idle';
  soEnsureCtx = 0;
  soScheduleReadyChunk();
};

const soDropClosedAndQueueInterrupted = (): boolean => {
  if (soCtxId !== 0 && soCtxState === 'closed') {
    soStopScheduled();
    soRetireInternal(false);
  }
  if (soCtxId === 0 || soCtxState !== 'interrupted') return false;
  if (soSyncOp !== 'none' && soSyncCtx === soCtxId) {
    soSyncQueued = true;
  } else {
    soSyncOp = 'resuming_interrupted';
    soSyncCtx = soCtxId;
  }
  return true;
};

const soEmitResumedAndRearm = (reentry: SoResumeReentry) => {
  if (reentry === 'pause') {
    soEnterPauseInternal('none');
    return;
  }
  if (reentry === 'reset') {
    soResetFromReentry();
    return;
  }
  if (soPaused) {
    soTimerArmedWhilePaused = true;
    return;
  }
  if (soAudibleDeferred) {
    soAudibleDeferred = false;
    soAudibleArmed = true;
  }
  if (soPlaying && !soClockWatchArmed) soClockWatchArmed = true;
};

const soEnterPauseInternal = (reentry: SoPauseReentry) => {
  if (soPaused) return;
  soPaused = true;
  soBackstopArmed = true;
  if (soResumePending) soResumeCurrent = false;
  soClockWatchArmed = false;
  if (soAudibleArmed) {
    soAudibleArmed = false;
    soAudibleDeferred = true;
  }
  soResumeTimedOut = false;
  soSuspendFailed = false;
  if (reentry === 'resume') {
    soEnterResumeInternal(false, 'none');
    return;
  }
  if (reentry === 'reset') {
    soResetFromReentry();
    return;
  }
  if (soCtxId !== 0 && soCtxState === 'running') soStartReconcileOn(soCtxId);
};

const soEnterResumeInternal = (fromBackstop: boolean, reentry: SoResumeReentry) => {
  if (!soPaused) return;
  if (fromBackstop && !soBackstopArmed) return;
  soClearPause();
  soResumeTimedOut = false;
  soSuspendFailed = false;
  const ctx = soCtxId;
  if (ctx === 0) return;
  if (soNeedsReconcileOn(ctx)) {
    soStartReconcileOn(ctx);
    soResumePending = true;
    soResumeCurrent = true;
    soResumeCtx = ctx;
    return;
  }
  soEmitResumedAndRearm(reentry);
};

export const soBeginEnsureContext = (startsSuspended: boolean) => {
  if (soEnsurePhase !== 'idle') return;
  soEnsureGenValid = true;
  if (soDropClosedAndQueueInterrupted()) {
    soEnsurePhase = 'await_interrupted';
    soEnsureCtx = soCtxId;
    return;
  }
  if (soCtxId === 0 && soRetiring > 0) {
    soEnsurePhase = 'await_retire';
    soEnsureCtx = 0;
    return;
  }
  soEnsureBuildOrReconcile(startsSuspended);
};

export const soRetireWaitComplete = (timedOut: boolean, newRetireAdded: boolean, startsSuspended: boolean) => {
  if (soRetiring === 0) return;
  if (newRetireAdded && !timedOut && soRetiring === 1) {
    soRetiring = 1;
    return;
  }
  soRetiring = 0;
  if (soEnsurePhase !== 'await_retire') return;
  if (!soEnsureGenValid) {
    soEnsurePhase = 'idle';
    soEnsureCtx = 0;
    return;
  }
  soEnsureBuildOrReconcile(startsSuspended);
};

const soSettleSuspending = (succeeded: boolean) => {
  if (succeeded && soCtxState === 'running') {
    soCtxState = 'suspended';
    soSuspendFailed = false;
  } else if (!succeeded) {
    soSuspendFailed = true;
  }
  if (!soPaused && soCtxState === 'suspended') {
    soSyncOp = 'resuming';
    soSyncQueued = false;
    return;
  }
  soSyncOp = 'none';
  soSyncCtx = 0;
  soSyncQueued = false;
};

const soSettleResuming = (ctx: SoCtxId, succeeded: boolean) => {
  if (succeeded && soCtxState === 'suspended') {
    soCtxState = 'running';
    soResumeTimedOut = false;
    if (soLateResumeCtx === ctx) soLateResumeCtx = 0;
  } else if (!succeeded) {
    soResumeTimedOut = true;
    soLateResumeCtx = ctx;
  }
  if (soPaused && soCtxState === 'running') {
    soSyncOp = 'suspending';
    soSyncQueued = false;
    return;
  }
  soSyncOp = 'none';
  soSyncCtx = 0;
  soSyncQueued = false;
};

const soSettleInterrupted = (ctx: SoCtxId, succeeded: boolean, slowRetireOnUnresumable: boolean) => {
  if (succeeded && soCtxState === 'interrupted') soCtxState = 'running';
  const hadQueued = soSyncQueued;
  soSyncQueued = false;
  if (soCtxId === ctx && soPaused && soCtxState === 'running') {
    soSyncOp = 'suspending';
    if (soEnsurePhase === 'await_interrupted') {
      soEnsurePhase = soEnsureGenValid ? 'await_reconcile' : 'idle';
      if (!soEnsureGenValid) soEnsureCtx = 0;
    }
    return;
  }
  soSyncOp = 'none';
  soSyncCtx = 0;
  if (soEnsurePhase !== 'await_interrupted') {
    if (hadQueued && soCtxId === ctx) soStartReconcileOn(ctx);
    return;
  }
  soEnsurePhase = 'idle';
  soEnsureCtx = 0;
  if (!soEnsureGenValid) {
    if (hadQueued && soCtxId === ctx) soStartReconcileOn(ctx);
    return;
  }
  if (soCtxId === ctx && soCtxState !== 'running') {
    soStopScheduled();
    soRetireInternal(slowRetireOnUnresumable);
    return;
  }
  soPlaying = true;
};

export const soSyncSettle = (succeeded: boolean, slowRetireOnUnresumable: boolean) => {
  if (soSyncOp === 'none') return;
  const op = soSyncOp;
  const ctx = soSyncCtx;
  if (soCtxId !== ctx) {
    soSyncOp = 'none';
    soSyncCtx = 0;
    soSyncQueued = false;
    return;
  }
  if (op === 'suspending') {
    soSettleSuspending(succeeded);
    return;
  }
  if (op === 'resuming') {
    soSettleResuming(ctx, succeeded);
    return;
  }
  soSettleInterrupted(ctx, succeeded, slowRetireOnUnresumable);
};

export const soCompleteEnsureReconcile = () => {
  if (soEnsurePhase !== 'await_reconcile') return;
  if (soSyncOp !== 'none' && soSyncCtx === soEnsureCtx) return;
  const ctx = soEnsureCtx;
  const valid = soEnsureGenValid;
  soEnsurePhase = 'idle';
  soEnsureCtx = 0;
  if (!valid || soCtxId !== ctx) return;
  if (soCtxId === 0) {
    soStaleEnsureReturnedCtx = true;
    return;
  }
  if (soPaused && soCtxState === 'running' && !soSuspendFailed) soRunningWhilePausedSettled = true;
  if (!soPaused && soCtxState === 'suspended' && !soResumeTimedOut) soSuspendedWhileUnpausedSettled = true;
  soScheduleReadyChunk();
};

export const soCompletePendingResume = (reentry: SoResumeReentry) => {
  if (!soResumePending) return;
  if (soSyncOp !== 'none' && soSyncCtx === soResumeCtx) return;
  const current = soResumeCurrent;
  const ctx = soResumeCtx;
  soResumePending = false;
  soResumeCurrent = false;
  soResumeCtx = 0;
  if (!current || soPaused || ctx === 0 || soCtxId !== ctx) return;
  if (soCtxState === 'suspended' && !soResumeTimedOut) soSuspendedWhileUnpausedSettled = true;
  soEmitResumedAndRearm(reentry);
};

export const soLateResumeResolves = () => {
  if (soLateResumeCtx === 0) return;
  const ctx = soLateResumeCtx;
  soLateResumeCtx = 0;
  if (soCtxId !== ctx || soCtxState !== 'suspended') return;
  soCtxState = 'running';
  soResumeTimedOut = false;
  if (soPaused) soStartReconcileOn(ctx);
};

export const soUnlock = (startsSuspended: boolean) => {
  if (soDropClosedAndQueueInterrupted()) return;
  if (soCtxId === 0 && soRetiring > 0) return;
  if (soCtxId === 0) soBuildCtx(startsSuspended);
  soStartReconcileOn(soCtxId);
};

export const soAudibleArmFire = (clockHealthy: boolean) => {
  if (!soAudibleArmed || soPaused || soCtxId === 0) return;
  soAudibleArmed = false;
  if (soCtxState !== 'running' || !clockHealthy) {
    soStopScheduled();
    soRetireInternal(false);
    return;
  }
  if (soPlaying && !soClockWatchArmed) soClockWatchArmed = true;
};

export const soPause = (reentry: SoPauseReentry) => {
  soEnterPauseInternal(reentry);
};

export const soResume = (fromBackstop: boolean, reentry: SoResumeReentry) => {
  soEnterResumeInternal(fromBackstop, reentry);
};

export const soStop = () => {
  if (soEnsurePhase !== 'idle') soEnsureGenValid = false;
  soStopScheduled();
};

export const soResetOutput = (slowClose: boolean) => {
  if (soEnsurePhase !== 'idle') soEnsureGenValid = false;
  soStopScheduled();
  soRetireInternal(slowClose);
};

export const soEngineInterruptOrClose = (toClosed: boolean) => {
  if (soCtxId === 0 || soSyncOp !== 'none') return;
  soCtxState = toClosed ? 'closed' : 'interrupted';
};

export const soStallRebuild = (slowClose: boolean) => {
  if (soCtxId === 0 || soPaused) return;
  if (!soAudibleArmed && !soClockWatchArmed) return;
  soStopScheduled();
  soRetireInternal(slowClose);
};

export const streamingOutputContextSnapshot = () => ({
  soCtxId,
  soCtxState,
  soRetiring,
  soPaused,
  soBackstopArmed,
  soSyncOp,
  soSyncCtx,
  soSyncQueued,
  soResumePending,
  soResumeCurrent,
  soResumeCtx,
  soEnsurePhase,
  soEnsureGenValid,
  soEnsureCtx,
  soPlaying,
  soAudibleArmed,
  soAudibleDeferred,
  soClockWatchArmed,
  soResumeTimedOut,
  soLateResumeCtx,
  soSuspendFailed,
  soDoubleResume,
  soConcurrentTransition,
  soTouchedRetiredCtx,
  soStaleResumeEmitted,
  soStaleEnsureReturnedCtx,
  soTimerArmedWhilePaused,
  soRunningWhilePausedSettled,
  soSuspendedWhileUnpausedSettled,
});

export const invSoNoDoubleOrConcurrentContextOp = () =>
  !soDoubleResume && !soConcurrentTransition && !soTouchedRetiredCtx;

export const invSoNoStaleResumeOrEnsure = () =>
  !soStaleResumeEmitted && !soStaleEnsureReturnedCtx;

export const invSoPausedDisarmsTimersAndMatchesBackstop = () =>
  !soTimerArmedWhilePaused
  && (!soPaused || (!soAudibleArmed && !soClockWatchArmed && soBackstopArmed))
  && (soPaused || !soBackstopArmed);

export const invSoSettledPauseCoherence = () =>
  !soRunningWhilePausedSettled
  && !soSuspendedWhileUnpausedSettled
  && (soSyncOp !== 'none' || !soPaused || soCtxState !== 'running' || soCtxId === 0 || soSuspendFailed);

export const invSoSyncCtxCoherentWithLive = () =>
  (soSyncOp === 'none' && soSyncCtx === 0)
  || (soSyncOp !== 'none' && soSyncCtx === soCtxId && soCtxId !== 0);

export const invSoRetiringBounded = () => soRetiring >= 0 && soRetiring <= 2;
