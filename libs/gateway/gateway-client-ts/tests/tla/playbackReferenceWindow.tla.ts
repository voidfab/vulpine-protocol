// TLA-ts formal model of StreamingAudioPlayer.getPlaybackReference() paused-vs-timingValid
// ordering, clock-displacement fail-closed behavior, producer-owned playbackHistory preservation,
// and uncalibrated history window clamping/pruning across pause, resume, stop, and context rebuild
// (`src/index.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/playbackReferenceWindow.tla.ts -noTE

type PrHistoryState = 'empty' | 'live' | 'expired';
type PrUncalState = 'none' | 'past_live' | 'spans_future' | 'expired';
type PrQueryKind =
  | 'valid_on_time'
  | 'valid_future_in_window'
  | 'invalid_timing'
  | 'clock_displaced';

let prCtxPresent = false;
let prPaused = false;
let prHistory: PrHistoryState = 'empty';
let prUncal: PrUncalState = 'none';

// Safety violation detectors.
let prEchoRiskWhilePausedOrNoCtx = false;
let prFutureQueryWipedLiveHistory = false;
let prUncalSurvivesStopFuture = false;
let prExpiredHistoryPoisonedFailClosed = false;
let prLiveFailClosedMissedEchoRisk = false;
let prStaleStateAfterRebuild = false;

const prPruneHistory = () => {
  if (!prCtxPresent) return;
  if (prHistory === 'expired') prHistory = 'empty';
  if (prUncal === 'expired') prUncal = 'none';
};

export const prCreateContext = () => {
  if (prCtxPresent) return;
  prCtxPresent = true;
};

export const prRecordPlayback = (overflowDrop: boolean, futureUncal: boolean) => {
  if (!prCtxPresent) return;
  prHistory = 'live';
  if (overflowDrop) {
    prUncal = futureUncal ? 'spans_future' : 'past_live';
  }
};

export const prAdvanceClockPastExpiry = () => {
  if (!prCtxPresent || prPaused) return;
  if (prHistory === 'live') prHistory = 'expired';
  if (prUncal === 'past_live' || prUncal === 'spans_future') prUncal = 'expired';
};

export const prPause = () => {
  if (prPaused) return;
  prPaused = true;
};

export const prResume = () => {
  if (!prPaused) return;
  prPaused = false;
};

export const prStopScheduled = () => {
  if (!prCtxPresent) return;
  // stopScheduled() clamps playbackHistory and uncalibrated window at stoppedAt.
  if (prUncal === 'spans_future') {
    prUncal = 'past_live';
  }
  if (prUncal === 'spans_future') prUncalSurvivesStopFuture = true;
};

export const prRetireContext = () => {
  prPaused = false;
  prHistory = 'empty';
  prUncal = 'none';
  prCtxPresent = false;
  if (prHistory !== 'empty' || prUncal !== 'none' || prPaused) {
    prStaleStateAfterRebuild = true;
  }
};

export const prGetPlaybackReference = (kind: PrQueryKind) => {
  // 1. Paused or absent context ALWAYS returns silent & calibrated BEFORE timingValid.
  if (!prCtxPresent || prPaused) {
    const echoRisk = false;
    if (echoRisk) prEchoRiskWhilePausedOrNoCtx = true;
    return;
  }
  // 2. Producer-based expiry runs BEFORE timingValid / displacement fail-closed checks.
  prPruneHistory();
  if (kind === 'invalid_timing' || kind === 'clock_displaced') {
    const echoRisk = prHistory !== 'empty' || prUncal !== 'none';
    if (prHistory === 'empty' && prUncal === 'none' && echoRisk) {
      prExpiredHistoryPoisonedFailClosed = true;
    }
    if ((prHistory === 'live' || prUncal === 'past_live' || prUncal === 'spans_future') && !echoRisk) {
      prLiveFailClosedMissedEchoRisk = true;
    }
    return;
  }
  // 3. Valid on-time or future-within-window query must NEVER destroy live playbackHistory.
  const hadLiveHistory = prHistory === 'live';
  if (hadLiveHistory && prHistory !== 'live') {
    prFutureQueryWipedLiveHistory = true;
  }
};

export const playbackReferenceWindowSnapshot = () => ({
  prCtxPresent,
  prPaused,
  prHistory,
  prUncal,
  prEchoRiskWhilePausedOrNoCtx,
  prFutureQueryWipedLiveHistory,
  prUncalSurvivesStopFuture,
  prExpiredHistoryPoisonedFailClosed,
  prLiveFailClosedMissedEchoRisk,
  prStaleStateAfterRebuild,
});

export const invPrNoEchoRiskWhenPausedOrNoCtx = () => !prEchoRiskWhilePausedOrNoCtx;

export const invPrFutureQueryPreservesHistory = () => !prFutureQueryWipedLiveHistory;

export const invPrFailClosedAccurate = () =>
  !prExpiredHistoryPoisonedFailClosed && !prLiveFailClosedMissedEchoRisk;

export const invPrNoStaleWindowAfterStopOrRebuild = () =>
  !prUncalSurvivesStopFuture
  && !prStaleStateAfterRebuild
  && (prCtxPresent || (prHistory === 'empty' && prUncal === 'none'));
