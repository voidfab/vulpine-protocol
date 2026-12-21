// TLA-ts formal model of VoiceGatewayClient playback observation & echo-risk
// leases (`finishedPlaybackKey`, `observedPlaybackLease`, `observedEchoRiskLease`,
// `observedPlaybackReference`, `MicrophoneVadHintDetector`, and `playback_pause`)
// across `audio_reset`, barge-in (`interrupt`), pause/resume, `session_ended`,
// and reconnects (`disconnect`, `retireGatewayConnection`, closing predecessor
// replacement) (`src/index.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/playbackPauseAndEchoLease.tla.ts -noTE

type PeConn = 'idle' | 'closing_pred' | 'bound';
type PeSession = 'none' | 's1' | 's2';
type PeLease = 'none' | 't1_0' | 't1_1' | 't2_0';
type PeActiveLease = 't1_0' | 't2_0';
type PeMicMode = 'active' | 'active_uncal' | 'echo_risk' | 'echo_risk_uncal' | 'silent';

let peConn: PeConn = 'idle';
let peSession: PeSession = 'none';
let pePauseDeclared = false;
let pePaused = false;

let peFinishedKey: PeLease = 'none';
let peObservedLease: PeLease = 'none';
let peEchoRiskLease: PeLease = 'none';
let peRefUncalKey: PeLease = 'none';

let peVadPlaybackActive = false;
let peVadSpeaking = false;
let peVadHeartbeatFresh = false;

// Ghost state tracking gateway echo-risk lease & post-resume/reset VAD freshness.
let peGatewayEchoRisk: PeLease = 'none';
let peJustResumedOrReset = false;

// Safety violation detectors.
let peOrphanedEchoRisk = false;
let peVadHintSuppressed = false;
let peCrossSessionLeak = false;
let peDuplicateFinish = false;
let peUndeclaredPause = false;

const peLeaseTurn = (lease: PeLease): 'none' | 't1' | 't2' => {
  if (lease === 'none') return 'none';
  return lease === 't2_0' ? 't2' : 't1';
};

const peSendEchoRiskStopped = () => {
  if (peEchoRiskLease === 'none') return;
  if (peGatewayEchoRisk === peEchoRiskLease) peGatewayEchoRisk = 'none';
  peEchoRiskLease = 'none';
};

const peResetPlaybackObservation = () => {
  peVadPlaybackActive = false;
  peVadSpeaking = false;
  peVadHeartbeatFresh = false;
  peFinishedKey = 'none';
  peObservedLease = 'none';
  peEchoRiskLease = 'none';
  peRefUncalKey = 'none';
  peGatewayEchoRisk = 'none';
  peJustResumedOrReset = false;
};

const peClearTransientEchoAndVad = () => {
  peSendEchoRiskStopped();
  peRefUncalKey = 'none';
  peVadPlaybackActive = false;
  peVadSpeaking = false;
  peVadHeartbeatFresh = false;
};

export const peConnectAndStartSession = (pauseDeclared: boolean) => {
  if (peConn === 'bound') return;
  // Both fresh connect() and closing-predecessor replacement reset playback/echo/VAD state.
  peResetPlaybackObservation();
  peConn = 'bound';
  peSession = 's1';
  pePauseDeclared = pauseDeclared;
  pePaused = false;
};

export const pePlayerObserved = (lease: PeActiveLease, active: boolean) => {
  if (peConn !== 'bound' || peSession === 'none') return;
  if (!active) {
    if (peObservedLease !== 'none' && peLeaseTurn(peObservedLease) !== peLeaseTurn(lease)) return;
    peObservedLease = 'none';
    return;
  }
  if (peObservedLease !== 'none' && peLeaseTurn(peObservedLease) === peLeaseTurn(lease)) return;
  peSendEchoRiskStopped();
  peFinishedKey = 'none';
  peObservedLease = lease;
};

export const peMicFrame = (mode: PeMicMode, lease: PeActiveLease, speaking: boolean) => {
  if (peConn !== 'bound' || peSession === 'none') return;
  // While paused, StreamingAudioPlayer.getPlaybackReference() reports silent & calibrated.
  const effectiveMode: PeMicMode = pePaused ? 'silent' : mode;
  const active = effectiveMode === 'active' || effectiveMode === 'active_uncal';
  const echoRisk = effectiveMode === 'echo_risk' || effectiveMode === 'echo_risk_uncal';
  const uncalibrated = effectiveMode === 'active_uncal' || effectiveMode === 'echo_risk_uncal';

  if (active) {
    peSendEchoRiskStopped();
    peFinishedKey = 'none';
    peObservedLease = lease;
  } else if (peObservedLease !== 'none') {
    peObservedLease = 'none';
  }

  if (echoRisk) {
    if (peEchoRiskLease !== 'none' && peEchoRiskLease !== lease) {
      peSendEchoRiskStopped();
    }
    if (peGatewayEchoRisk !== 'none' && peGatewayEchoRisk !== lease) {
      peOrphanedEchoRisk = true;
    }
    peEchoRiskLease = lease;
    peGatewayEchoRisk = lease;
  } else {
    peSendEchoRiskStopped();
  }

  peRefUncalKey = uncalibrated ? lease : 'none';

  const playbackActive = active || echoRisk;
  if (!playbackActive) {
    peVadPlaybackActive = false;
    peVadSpeaking = false;
    peVadHeartbeatFresh = false;
    return;
  }

  const nextSpeaking = uncalibrated ? false : speaking;
  const enteringPlayback = !peVadPlaybackActive;
  const changed = nextSpeaking !== peVadSpeaking;
  const emitted = enteringPlayback || changed || !peVadHeartbeatFresh;

  if (peJustResumedOrReset) {
    if (!emitted) peVadHintSuppressed = true;
    peJustResumedOrReset = false;
  }

  peVadPlaybackActive = true;
  peVadSpeaking = nextSpeaking;
  if (emitted) peVadHeartbeatFresh = true;
};

export const peAdvanceVadHeartbeat = () => {
  if (!peVadHeartbeatFresh) return;
  peVadHeartbeatFresh = false;
};

export const peFinishPlayback = (lease: 't1_0' | 't1_1' | 't2_0') => {
  if (peConn !== 'bound' || peSession === 'none') return;
  if (peFinishedKey === lease) return;
  peVadPlaybackActive = false;
  peVadSpeaking = false;
  peVadHeartbeatFresh = false;
  if (peObservedLease === lease) peObservedLease = 'none';
  if (peFinishedKey === lease) peDuplicateFinish = true;
  peFinishedKey = lease;
};

export const peRecvAudioReset = () => {
  if (peConn !== 'bound') return;
  peClearTransientEchoAndVad();
  if (!pePaused && peSession !== 'none') peJustResumedOrReset = true;
};

export const peClientInterrupt = () => {
  if (peConn !== 'bound') return;
  peClearTransientEchoAndVad();
  if (!pePaused && peSession !== 'none') peJustResumedOrReset = true;
};

export const peRecvPlaybackPause = (paused: boolean) => {
  if (peConn !== 'bound') return;
  if (!pePauseDeclared) {
    if (pePaused) peUndeclaredPause = true;
    return;
  }
  if (paused) {
    peClearTransientEchoAndVad();
    pePaused = true;
    peJustResumedOrReset = false;
    return;
  }
  const wasPaused = pePaused;
  pePaused = false;
  if (wasPaused && peSession !== 'none') peJustResumedOrReset = true;
};

export const peRecvSessionEnded = () => {
  if (peConn !== 'bound' || peSession === 'none') return;
  peSession = 'none';
  pePaused = false;
  peResetPlaybackObservation();
};

export const peStartNextSessionOnSameConn = () => {
  if (peConn !== 'bound' || peSession !== 'none') return;
  if (
    peFinishedKey !== 'none'
    || peObservedLease !== 'none'
    || peEchoRiskLease !== 'none'
    || peRefUncalKey !== 'none'
    || peVadPlaybackActive
  ) {
    peCrossSessionLeak = true;
  }
  peSession = 's2';
};

export const peDisconnectOrRetire = (kind: 'disconnect' | 'retire' | 'closing_pred') => {
  if (peConn !== 'bound') return;
  peConn = kind === 'closing_pred' ? 'closing_pred' : 'idle';
  peSession = 'none';
  pePaused = false;
  if (kind !== 'closing_pred') {
    peResetPlaybackObservation();
  }
};

export const playbackEchoLeaseSnapshot = () => ({
  peConn,
  peSession,
  pePauseDeclared,
  pePaused,
  peFinishedKey,
  peObservedLease,
  peEchoRiskLease,
  peRefUncalKey,
  peVadPlaybackActive,
  peVadSpeaking,
  peVadHeartbeatFresh,
  peGatewayEchoRisk,
  peJustResumedOrReset,
  peOrphanedEchoRisk,
  peVadHintSuppressed,
  peCrossSessionLeak,
  peDuplicateFinish,
  peUndeclaredPause,
});

export const invPeNoOrphanedEchoRiskLease = () =>
  !peOrphanedEchoRisk && (peConn === 'closing_pred' || peEchoRiskLease === peGatewayEchoRisk);

export const invPeEchoRiskAndObservedMutuallyExclusive = () =>
  peObservedLease === 'none' || peEchoRiskLease === 'none';

export const invPePausedClearsEchoRiskAndVad = () =>
  !pePaused
  || (peEchoRiskLease === 'none'
    && peGatewayEchoRisk === 'none'
    && peRefUncalKey === 'none'
    && !peVadPlaybackActive
    && !peVadSpeaking);

export const invPeCleanWhenDisconnectedOrSessionEnded = () => {
  if (peConn === 'closing_pred') return true;
  if (peConn === 'bound' && peSession !== 'none') return true;
  return (
    peFinishedKey === 'none'
    && peObservedLease === 'none'
    && peEchoRiskLease === 'none'
    && peGatewayEchoRisk === 'none'
    && peRefUncalKey === 'none'
    && !peVadPlaybackActive
    && !peVadSpeaking
  );
};

export const invPeValidVadHintsNeverSuppressed = () => !peVadHintSuppressed;

export const invPeNoCrossSessionOrUndeclaredPauseErrors = () =>
  !peCrossSessionLeak && !peDuplicateFinish && !peUndeclaredPause && (pePauseDeclared || !pePaused);
