// TLA-ts formal model of the cross-product of MicrophonePcmStreamer capture/retire,
// dictation-hold pause/review/refusal, StreamingAudioPlayer output pause/resume + barge-in,
// and VoiceGatewayClient mic-gate / playback observation (`src/index.ts`, `src/dictation.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/dictationCaptureGate.tla.ts -noTE

type CapturePhase = 'idle' | 'awaiting_retire' | 'opening' | 'listening' | 'faulted';
type RetireSlot = 'none' | 'closing' | 'slow_hung';
type DictationPhase = 'idle' | 'held' | 'review' | 'inserted' | 'refused';
type ReviewChoice = 'send' | 'plain' | 'scratch' | 'timeout';
type CtxState = 'none' | 'running' | 'resuming' | 'suspending' | 'suspended';

const MAX_CAPTURE_GEN = 3;

let sessionBound = true;
let gatewayOffersInsertRefused = true;

let capturePhase: CapturePhase = 'idle';
let captureGen = 0;
let activeCaptureCtx = 0;
let retireSlot: RetireSlot = 'none';
let retiringCtx = 0;
let lastRetiredCtx = 0;
let retireWaitGen = 0;

let dictationPhase: DictationPhase = 'idle';
let refusalSentOnWire = false;
let micHeldForSession = false;

let ctxState: CtxState = 'none';
let paused = false;
let pauseBackstopArmed = false;
let playing = false;
let playbackRefActive = false;
let echoRiskActive = false;
let vadSpeaking = false;

// Safety violation latches checked by invariants.
let doubleRetireDetected = false;
let spuriousSlowDiagnostic = false;
let orphanedPauseDetected = false;
let audioPlayedWhilePaused = false;

const retireCaptureContext = (ctxId: number, slowHung: boolean) => {
  if (ctxId === 0) return;
  if (ctxId === retiringCtx || ctxId === lastRetiredCtx) {
    doubleRetireDetected = true;
    return;
  }
  retiringCtx = ctxId;
  lastRetiredCtx = ctxId;
  retireSlot = slowHung ? 'slow_hung' : 'closing';
};

const clearPlayerPause = () => {
  paused = false;
  pauseBackstopArmed = false;
};

const stopPlayerPlayback = () => {
  playing = false;
  playbackRefActive = false;
  echoRiskActive = false;
  vadSpeaking = false;
};

const applyPlayerPause = () => {
  if (paused) return;
  paused = true;
  pauseBackstopArmed = true;
  if (ctxState === 'running') ctxState = 'suspending';
  // While paused, speaker is silent: playback reference and VAD echo-gate clear cleanly.
  playbackRefActive = false;
  echoRiskActive = false;
  vadSpeaking = false;
};

const applyPlayerResume = (fromBackstop: boolean) => {
  if (!paused) return;
  if (fromBackstop && !pauseBackstopArmed) return;
  clearPlayerPause();
  if (ctxState === 'suspending' || ctxState === 'suspended') {
    ctxState = 'running';
  }
};

export const captureStart = () => {
  if (capturePhase === 'listening' || captureGen >= MAX_CAPTURE_GEN) return;
  captureGen += 1;
  if (retireSlot !== 'none') {
    capturePhase = 'awaiting_retire';
    retireWaitGen = captureGen;
    return;
  }
  capturePhase = 'opening';
};

export const captureRetireWaitFinish = (timedOut: boolean) => {
  if (retireWaitGen === 0) return;
  const waitedGen = retireWaitGen;
  retireWaitGen = 0;
  // Superseded start MUST NOT emit capture_retire_slow or clobber a live successor's retire slot.
  if (capturePhase !== 'awaiting_retire' || waitedGen !== captureGen) {
    return;
  }
  if (timedOut && retireSlot === 'none') return;
  if (!timedOut && retireSlot === 'slow_hung') return;
  retireSlot = 'none';
  retiringCtx = 0;
  capturePhase = 'opening';
};

export const captureOpenFinish = (ok: boolean, slowHungOnFail: boolean) => {
  if (capturePhase !== 'opening') return;
  const candidateCtx = captureGen;
  if (!ok) {
    retireCaptureContext(candidateCtx, slowHungOnFail);
    capturePhase = 'idle';
    return;
  }
  activeCaptureCtx = candidateCtx;
  capturePhase = 'listening';
  if (sessionBound) micHeldForSession = false;
};

export const captureStop = (slowHung: boolean) => {
  if (capturePhase === 'idle') return;
  const ctxToRetire = activeCaptureCtx;
  activeCaptureCtx = 0;
  capturePhase = 'idle';
  if (captureGen < MAX_CAPTURE_GEN) captureGen += 1;
  if (ctxToRetire !== 0) retireCaptureContext(ctxToRetire, slowHung);
};

export const captureFault = () => {
  if (capturePhase !== 'listening') return;
  capturePhase = 'faulted';
};

export const retireSlotSettles = () => {
  if (retireSlot !== 'closing') return;
  retireSlot = 'none';
  retiringCtx = 0;
};

export const dictationHoldPress = () => {
  if (!sessionBound || dictationPhase === 'held') return;
  dictationPhase = 'held';
  refusalSentOnWire = false;
  if (playing) applyPlayerPause();
};

export const dictationHoldRelease = (needsReview: boolean, focusLost: boolean) => {
  if (!sessionBound || dictationPhase !== 'held') return;
  if (paused) applyPlayerResume(false);
  if (needsReview) {
    dictationPhase = 'review';
    return;
  }
  if (focusLost) {
    dictationPhase = 'refused';
    refusalSentOnWire = gatewayOffersInsertRefused;
    return;
  }
  dictationPhase = 'inserted';
};

export const dictationReviewResolve = (choice: ReviewChoice, insertOk: boolean) => {
  if (!sessionBound || dictationPhase !== 'review') return;
  if (choice === 'scratch' || choice === 'timeout') {
    dictationPhase = 'idle';
    refusalSentOnWire = false;
    return;
  }
  if (insertOk) {
    dictationPhase = 'inserted';
    refusalSentOnWire = false;
    return;
  }
  dictationPhase = 'refused';
  refusalSentOnWire = gatewayOffersInsertRefused;
};

export const dictationClearOutcome = () => {
  if (dictationPhase !== 'inserted' && dictationPhase !== 'refused') return;
  dictationPhase = 'idle';
  refusalSentOnWire = false;
};

export const playerEnqueue = (autoplaySuspended: boolean) => {
  if (!sessionBound) return;
  if (ctxState === 'none') {
    if (paused) {
      ctxState = 'suspended';
    } else if (autoplaySuspended) {
      ctxState = 'resuming';
    } else {
      ctxState = 'running';
    }
  } else if (ctxState === 'suspended' && !paused) {
    ctxState = 'running';
  } else if (ctxState === 'running' && paused) {
    ctxState = 'suspended';
  }
  if (paused && ctxState === 'running') audioPlayedWhilePaused = true;
  playing = true;
};

export const playerResumeSettles = () => {
  if (ctxState !== 'resuming') return;
  // Symmetric race guard: if pause() arrived while resumeBounded() was in flight, re-suspend immediately.
  ctxState = paused ? 'suspended' : 'running';
};

export const playerPause = () => {
  if (!sessionBound) return;
  applyPlayerPause();
};

export const playerSuspendSettles = () => {
  if (ctxState !== 'suspending') return;
  ctxState = paused ? 'suspended' : 'running';
};

export const playerResume = (fromBackstop: boolean) => {
  applyPlayerResume(fromBackstop);
};

export const bargeInReset = () => {
  stopPlayerPlayback();
};

export const micFrameTick = (speechEnergy: boolean) => {
  if (capturePhase !== 'listening') return;
  if (!sessionBound) {
    micHeldForSession = true;
    playbackRefActive = false;
    echoRiskActive = false;
    vadSpeaking = false;
    return;
  }
  micHeldForSession = false;
  if (paused || !playing || ctxState !== 'running') {
    playbackRefActive = false;
    echoRiskActive = false;
    vadSpeaking = false;
    return;
  }
  playbackRefActive = true;
  echoRiskActive = false;
  vadSpeaking = speechEnergy;
};

export const gatewayDisconnectAndResetOutput = () => {
  sessionBound = false;
  dictationPhase = 'idle';
  refusalSentOnWire = false;
  micHeldForSession = false;
  stopPlayerPlayback();
  // retireContext MUST clearPause() even when ctxState === 'none' (no orphaned pause/backstop!).
  clearPlayerPause();
  ctxState = 'none';
};

export const gatewayReconnectAndBind = (offersInsertRefused: boolean) => {
  if (sessionBound) return;
  sessionBound = true;
  gatewayOffersInsertRefused = offersInsertRefused;
  micHeldForSession = false;
  if (paused) orphanedPauseDetected = true;
};

export const dictationCaptureSnapshot = () => ({
  sessionBound,
  gatewayOffersInsertRefused,
  capturePhase,
  captureGen,
  activeCaptureCtx,
  retireSlot,
  retiringCtx,
  lastRetiredCtx,
  retireWaitGen,
  dictationPhase,
  refusalSentOnWire,
  micHeldForSession,
  ctxState,
  paused,
  pauseBackstopArmed,
  playing,
  playbackRefActive,
  echoRiskActive,
  vadSpeaking,
  doubleRetireDetected,
  spuriousSlowDiagnostic,
  orphanedPauseDetected,
  audioPlayedWhilePaused,
});

export const invNoStuckMicMute = () =>
  (!paused || (!playbackRefActive && !echoRiskActive && !vadSpeaking)) &&
  !(sessionBound && capturePhase === 'listening' && micHeldForSession);

export const invNoOrphanedDictationPause = () =>
  !orphanedPauseDetected &&
  !audioPlayedWhilePaused &&
  paused === pauseBackstopArmed &&
  (sessionBound || (!paused && !pauseBackstopArmed && ctxState === 'none')) &&
  (!paused || ctxState !== 'running') &&
  (paused || ctxState !== 'suspended');

export const invNoDoubleRetireRace = () =>
  !doubleRetireDetected &&
  !spuriousSlowDiagnostic &&
  (capturePhase !== 'listening' || activeCaptureCtx > 0) &&
  (retireSlot === 'none' || retiringCtx > 0) &&
  (capturePhase !== 'listening' || activeCaptureCtx !== retiringCtx);

export const invDictationReviewRefusalCoherent = () =>
  (!refusalSentOnWire || (sessionBound && gatewayOffersInsertRefused && dictationPhase === 'refused')) &&
  (sessionBound || dictationPhase === 'idle');
