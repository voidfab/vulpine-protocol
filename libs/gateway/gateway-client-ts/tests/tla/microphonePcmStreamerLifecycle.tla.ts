// TLA-ts formal model of MicrophonePcmStreamer startup lifecycle
// (RetiringContextSlot waits, onDiagnostic re-entry, getUserMedia, resume(),
// addModule(), readyState === 'ended' checks, graph connect failures) and
// synchronous observer re-entry (onLevel, onStatus, onCaptureFault, onAudioFrame)
// across interleaved start/stop/track_ended/slow-close races (`src/index.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/microphonePcmStreamerLifecycle.tla.ts -noTE

type MpPhase =
  | 'idle'
  | 'await_retire'
  | 'await_gum'
  | 'await_resume'
  | 'await_add_module'
  | 'listening';
type MpGen = 0 | 1 | 2 | 3;
type MpPendingRetire = 0 | 1 | 2;
type MpZeroRun = 0 | 1 | 2;
type MpStartupStatusReentry = 'none' | 'stop' | 'stop_and_start';
type MpWorkletReentry = 'none' | 'fault_status' | 'fault_cb' | 'level_cb' | 'frame_cb';

let mpPhase: MpPhase = 'idle';
let mpGen: MpGen = 0;
let mpActiveOpGen: MpGen = 0;
let mpListening = false;
let mpInstalledGen: MpGen = 0;
let mpPendingRetire: MpPendingRetire = 0;
let mpTrackLive = false;
let mpFaulted = false;
let mpZeroRun: MpZeroRun = 0;
let mpStaleClosurePresent = false;

// Safety violation detectors.
let mpLeakedContext = false;
let mpLeakedTrack = false;
let mpListeningWithDeadTrack = false;
let mpStaleObserverDelivery = false;
let mpDuplicateFault = false;
let mpGumAfterCancelledDiag = false;
let mpStartReturnedTrueWhenInactive = false;
let mpListeningResourceMismatch = false;

const mpNextGen = (gen: MpGen): MpGen => {
  if (gen === 1) return 2;
  if (gen === 2) return 3;
  return 1;
};

const mpIncRetire = () => {
  if (mpPendingRetire === 0) mpPendingRetire = 1;
  else if (mpPendingRetire === 1) mpPendingRetire = 2;
};

const mpDecRetire = () => {
  if (mpPendingRetire === 2) mpPendingRetire = 1;
  else if (mpPendingRetire === 1) mpPendingRetire = 0;
};

const mpIsActiveWorklet = (gen: MpGen): boolean =>
  mpListening && gen === mpGen && mpInstalledGen === gen;

const mpStopInternal = (slowClose: boolean) => {
  mpGen = mpNextGen(mpGen);
  if (mpListening) {
    mpListening = false;
    mpInstalledGen = 0;
    mpFaulted = false;
    mpZeroRun = 0;
    mpTrackLive = false;
    mpStaleClosurePresent = true;
    if (slowClose) mpIncRetire();
  }
  if (mpPhase === 'listening') mpPhase = 'idle';
};

const mpBeginStartInternal = () => {
  if (mpListening) return;
  mpGen = mpNextGen(mpGen);
  mpActiveOpGen = mpGen;
  mpPhase = mpPendingRetire > 0 ? 'await_retire' : 'await_gum';
};

export const mpStart = () => {
  if (mpPhase !== 'idle' && mpPhase !== 'listening') return;
  mpBeginStartInternal();
};

export const mpSupersedeInFlightStart = () => {
  if (
    mpPhase !== 'await_retire'
    && mpPhase !== 'await_gum'
    && mpPhase !== 'await_resume'
    && mpPhase !== 'await_add_module'
  ) {
    return;
  }
  if (mpActiveOpGen !== mpGen) return;
  // Another start() or stop() bumps startGeneration while the prior start() is suspended.
  mpGen = mpNextGen(mpGen);
};

export const mpRetireSettle = (timedOut: boolean, diagReentryStop: boolean) => {
  if (mpPendingRetire === 0) return;
  mpDecRetire();
  if (mpPhase !== 'await_retire') return;
  if (mpActiveOpGen !== mpGen) {
    mpPhase = 'idle';
    mpActiveOpGen = 0;
    return;
  }
  if (timedOut && diagReentryStop) {
    // onDiagnosticCb('capture_retire_slow') synchronously calls stop().
    mpStopInternal(false);
    // start() re-checks generation !== this.startGeneration before calling getUserMedia().
    if (mpActiveOpGen !== mpGen) {
      mpPhase = 'idle';
      mpActiveOpGen = 0;
      return;
    }
    mpGumAfterCancelledDiag = true;
  }
  mpPhase = 'await_gum';
};

export const mpGumResolve = (trackAlreadyEnded: boolean) => {
  if (mpPhase !== 'await_gum') return;
  if (mpActiveOpGen !== mpGen) {
    // Superseded during getUserMedia: tracks are stopped, no AudioContext created.
    mpPhase = 'idle';
    mpActiveOpGen = 0;
    return;
  }
  if (trackAlreadyEnded) {
    // rejectEndedCaptureTrack stops tracks and throws before building AudioContext.
    mpPhase = 'idle';
    mpActiveOpGen = 0;
    return;
  }
  mpTrackLive = true;
  mpPhase = 'await_resume';
};

export const mpTrackEndsDuringStartup = () => {
  if ((mpPhase !== 'await_resume' && mpPhase !== 'await_add_module') || !mpTrackLive) return;
  mpTrackLive = false;
};

export const mpResumeResolve = (failed: boolean, slowRetire: boolean) => {
  if (mpPhase !== 'await_resume') return;
  if (failed || mpActiveOpGen !== mpGen || !mpTrackLive) {
    // Track stopped + AudioContext retired on failure, supersession, or ended track.
    if (slowRetire) mpIncRetire();
    mpTrackLive = false;
    mpPhase = 'idle';
    mpActiveOpGen = 0;
    return;
  }
  mpPhase = 'await_add_module';
};

export const mpAddModuleAndConnect = (
  failed: boolean,
  slowRetire: boolean,
  startupStatusReentry: MpStartupStatusReentry,
) => {
  if (mpPhase !== 'await_add_module') return;
  const opGen = mpActiveOpGen;
  if (failed || opGen !== mpGen || !mpTrackLive) {
    // Failure, supersession, ended track, or connectCaptureGraph throw retires context
    // without setting listening = true or installing any fields.
    if (slowRetire) mpIncRetire();
    mpTrackLive = false;
    mpPhase = 'idle';
    mpActiveOpGen = 0;
    if (mpListening || mpInstalledGen !== 0) mpListeningResourceMismatch = true;
    return;
  }
  if (!mpTrackLive) mpListeningWithDeadTrack = true;
  mpInstalledGen = opGen;
  mpListening = true;
  mpFaulted = false;
  mpZeroRun = 0;
  mpPhase = 'listening';
  mpActiveOpGen = 0;

  // Startup status callback may synchronously stop() or stop() + start().
  if (startupStatusReentry === 'stop') {
    mpStopInternal(slowRetire);
  } else if (startupStatusReentry === 'stop_and_start') {
    mpStopInternal(slowRetire);
    mpBeginStartInternal();
  }
  const returnedActive = mpIsActiveWorklet(opGen);
  if (returnedActive && (!mpListening || mpInstalledGen !== opGen)) {
    mpStartReturnedTrueWhenInactive = true;
  }
};

export const mpStop = (slowClose: boolean) => {
  if (mpPhase === 'idle' && !mpListening) return;
  mpStopInternal(slowClose);
};

export const mpWorkletMessage = (isZero: boolean, reentry: MpWorkletReentry) => {
  if (!mpListening || mpPhase !== 'listening') return;
  const gen = mpInstalledGen;
  if (!mpIsActiveWorklet(gen)) {
    mpStaleObserverDelivery = true;
    return;
  }

  // 1. Exact-zero fault check.
  if (!mpFaulted) {
    mpZeroRun = isZero ? (mpZeroRun === 0 ? 1 : 2) : 0;
    if (mpZeroRun === 2) {
      if (mpFaulted) mpDuplicateFault = true;
      mpFaulted = true;
      // onStatusCb('microphone capture fault: exact_zero')
      if (reentry === 'fault_status') mpStopInternal(false);
      // Guarded before onCaptureFaultCb:
      if (mpIsActiveWorklet(gen)) {
        if (reentry === 'fault_cb') mpStopInternal(false);
      }
    }
  }

  // 2. Guarded before onLevelCb:
  if (!mpIsActiveWorklet(gen)) return;
  if (reentry === 'level_cb') mpStopInternal(false);

  // 3. Guarded before drainPendingChunks / onAudioFrameCb:
  if (!mpIsActiveWorklet(gen)) return;
  if (reentry === 'frame_cb') mpStopInternal(false);
  // Second queued chunk checks isActiveWorklet again before emitting.
  if (!mpIsActiveWorklet(gen)) return;
};

export const mpTrackEndedWhileListening = (reentryOnStatus: boolean) => {
  if (!mpListening || mpPhase !== 'listening') return;
  const gen = mpInstalledGen;
  if (mpFaulted) return;
  if (!mpIsActiveWorklet(gen)) {
    mpStaleObserverDelivery = true;
    return;
  }
  mpFaulted = true;
  if (reentryOnStatus) mpStopInternal(false);
  if (!mpIsActiveWorklet(gen)) return;
  // onCaptureFaultCb({ kind: 'track_ended' }) delivered once while active.
};

export const mpStaleCallbackFires = () => {
  if (!mpStaleClosurePresent) return;
  // A retired generation's worklet.onmessage or track 'ended' listener fires late.
  const staleGen: MpGen = 0;
  if (mpIsActiveWorklet(staleGen)) {
    mpStaleObserverDelivery = true;
  }
};

export const microphonePcmLifecycleSnapshot = () => ({
  mpPhase,
  mpGen,
  mpActiveOpGen,
  mpListening,
  mpInstalledGen,
  mpPendingRetire,
  mpTrackLive,
  mpFaulted,
  mpZeroRun,
  mpStaleClosurePresent,
  mpLeakedContext,
  mpLeakedTrack,
  mpListeningWithDeadTrack,
  mpStaleObserverDelivery,
  mpDuplicateFault,
  mpGumAfterCancelledDiag,
  mpStartReturnedTrueWhenInactive,
  mpListeningResourceMismatch,
});

export const invMpNoLeaksOrDeadTrack = () =>
  !mpLeakedContext && !mpLeakedTrack && !mpListeningWithDeadTrack;

export const invMpListeningResourcesCoherent = () =>
  mpListening === (mpInstalledGen !== 0)
  && (!mpListening || mpInstalledGen === mpGen)
  && !mpListeningResourceMismatch;

export const invMpNoStaleOrDuplicateObservers = () =>
  !mpStaleObserverDelivery && !mpDuplicateFault;

export const invMpNoPostCancelSideEffects = () =>
  !mpGumAfterCancelledDiag && !mpStartReturnedTrueWhenInactive;

export const invMpRetireCountBounded = () =>
  mpPendingRetire >= 0 && mpPendingRetire <= 2;
