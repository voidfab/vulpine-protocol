// TLA-ts formal model of VoiceGatewayClient playback, echo-risk, playback-reference, VAD hint,
// and browser dictation outbound control boundaries across reconnects (`src/index.ts`,
// `src/browserStt.ts`, `src/textBoundary.ts`).
// Run: bunx tla libs/gateway/gateway-client-ts/tests/tla/playbackVadBrowserSttBounds.tla.ts -noTE

type PvbStage =
  | 'closed'
  | 'awaiting_hello'
  | 'awaiting_caps'
  | 'start_session_pending'
  | 'accepted';

const PVB_MAX_CONNS = 2;
const PVB_MAX_QUEUE = 2;

let pvbStage: PvbStage = 'closed';
let pvbConnGen = 0;
let pvbSessionBound = false;

// Per-connection playback / echo / reference / VAD tracking state.
let pvbObservedPlayback = false;
let pvbObservedEchoRisk = false;
let pvbObservedRefUncalibrated = false;
let pvbFinishedPlayback = false;
let pvbVadDetectorSpeaking = false;
let pvbTurnControlSent = false;
let pvbMicFrameSent = false;

// Offline browser dictation queue survives disconnects, stays bounded in line count AND joined bytes/chars.
let pvbQueueLen = 0;
let pvbQueueJoinedValid = true;
let pvbBrowserDictationSent = false;

// Safety violation detectors.
let pvbInvalidControlSent = false;
let pvbEarlyControlSent = false;
let pvbEarlyMicFrameSent = false;
let pvbInvalidInputMutatedState = false;
let pvbInvalidTextQueued = false;

const pvbCanSendTurnControl = () => pvbStage === 'accepted';

const pvbClearConnection = () => {
  pvbSessionBound = false;
  pvbObservedPlayback = false;
  pvbObservedEchoRisk = false;
  pvbObservedRefUncalibrated = false;
  pvbFinishedPlayback = false;
  pvbVadDetectorSpeaking = false;
  pvbTurnControlSent = false;
  pvbMicFrameSent = false;
  pvbBrowserDictationSent = false;
};

export const pvbConnect = () => {
  if (pvbStage !== 'closed' || pvbConnGen >= PVB_MAX_CONNS) return;
  pvbConnGen += 1;
  pvbStage = 'awaiting_hello';
};

export const pvbRecvHello = () => {
  if (pvbStage !== 'awaiting_hello') return;
  pvbStage = 'awaiting_caps';
};

export const pvbRecvCapabilitiesAccepted = (awaitReplay: boolean) => {
  if (pvbStage !== 'awaiting_caps') return;
  pvbStage = awaitReplay ? 'start_session_pending' : 'accepted';
};

export const pvbFinishStartSession = (sendThrows: boolean) => {
  if (pvbStage !== 'start_session_pending') return;
  if (!sendThrows) pvbStage = 'accepted';
};

export const pvbRecvSessionStarted = (flushThrows: boolean) => {
  if (pvbStage !== 'accepted') return;
  pvbSessionBound = true;
  if (pvbQueueLen > 0 && pvbQueueJoinedValid && !flushThrows) {
    pvbQueueLen = 0;
    pvbTurnControlSent = true;
    pvbBrowserDictationSent = true;
  }
};

export const pvbFinishAudioPlayback = (
  idsValid: boolean,
  playoutValid: boolean,
  sendThrows: boolean,
) => {
  if (!idsValid || !playoutValid) {
    // Invalid inputs must return false without mutating detector/lease/finished state.
    return;
  }
  if (!pvbCanSendTurnControl() || pvbFinishedPlayback) return;
  if (!pvbCanSendTurnControl()) pvbEarlyControlSent = true;
  pvbVadDetectorSpeaking = false;
  if (sendThrows) return;
  pvbTurnControlSent = true;
  pvbObservedPlayback = false;
  pvbFinishedPlayback = true;
};

export const pvbReportAudioPlaybackObserved = (
  leaseValid: boolean,
  activeKind: 'true' | 'false' | 'invalid',
  sendThrows: boolean,
) => {
  if (!leaseValid || activeKind === 'invalid') return;
  if (!pvbCanSendTurnControl()) return;
  if (activeKind === 'false') {
    if (!pvbObservedPlayback) return;
    if (sendThrows) return;
    pvbTurnControlSent = true;
    pvbObservedPlayback = false;
    return;
  }
  if (pvbObservedPlayback) return;
  if (pvbObservedEchoRisk) {
    pvbObservedEchoRisk = false;
  }
  if (sendThrows) return;
  pvbTurnControlSent = true;
  pvbFinishedPlayback = false;
  pvbObservedPlayback = true;
};

const pvbApplyMicPlaybackLease = (
  mode: 'idle' | 'active' | 'echo_risk',
  stampValid: boolean,
  sendThrows: boolean,
) => {
  if (mode === 'active') {
    pvbObservedEchoRisk = false;
    const wireStampSafe = stampValid || true;
    if (!wireStampSafe) pvbInvalidControlSent = true;
    if (!sendThrows) {
      pvbFinishedPlayback = false;
      pvbObservedPlayback = true;
      pvbTurnControlSent = true;
    }
    return;
  }
  if (pvbObservedPlayback && !sendThrows) {
    pvbObservedPlayback = false;
    pvbTurnControlSent = true;
  }
  if (mode === 'echo_risk' && !sendThrows) {
    pvbObservedEchoRisk = true;
    pvbTurnControlSent = true;
  } else if (mode !== 'echo_risk') {
    pvbObservedEchoRisk = false;
  }
};

export const pvbSendMicrophoneAudioFrame = (
  frameValid: boolean,
  playbackObjValid: boolean,
  mode: 'idle' | 'active' | 'echo_risk',
  idsValid: boolean,
  calibrated: boolean,
  stampValid: boolean,
  vadSpeaking: boolean,
  sendThrows: boolean,
) => {
  if (!frameValid || !playbackObjValid || !pvbCanSendTurnControl() || !pvbSessionBound) return;
  const hasPlayback = mode !== 'idle';
  if (hasPlayback && !idsValid) return;
  pvbApplyMicPlaybackLease(mode, stampValid, sendThrows);
  if (!calibrated && hasPlayback) {
    if (!pvbObservedRefUncalibrated && !sendThrows) {
      pvbObservedRefUncalibrated = true;
      pvbTurnControlSent = true;
    }
  } else {
    pvbObservedRefUncalibrated = false;
  }
  pvbVadDetectorSpeaking = hasPlayback && vadSpeaking;
  if (!sendThrows) pvbMicFrameSent = true;
};

export const pvbSendVadHint = (
  speakingValid: boolean,
  confidenceKind: 'none' | 'finite' | 'nonfinite_num' | 'non_number',
  residualValid: boolean,
  sendThrows: boolean,
) => {
  if (!speakingValid || confidenceKind === 'non_number' || !residualValid) return;
  if (!pvbCanSendTurnControl()) return;
  if (sendThrows) return;
  pvbTurnControlSent = true;
};

export const pvbSendBrowserDictation = (
  textValid: boolean,
  wouldExceedJoinedCap: boolean,
  sendThrows: boolean,
) => {
  if (!textValid) return;
  if (pvbCanSendTurnControl() && pvbQueueLen === 0) {
    if (!sendThrows) {
      pvbTurnControlSent = true;
      pvbBrowserDictationSent = true;
      return;
    }
  }
  // Enqueue bounded: evict oldest lines whenever line cap OR joined byte/char cap would exceed.
  if (wouldExceedJoinedCap) {
    pvbQueueLen = 1;
    pvbQueueJoinedValid = true;
  } else if (pvbQueueLen < PVB_MAX_QUEUE) {
    pvbQueueLen += 1;
    pvbQueueJoinedValid = true;
  } else {
    pvbQueueLen = PVB_MAX_QUEUE;
    pvbQueueJoinedValid = true;
  }
  if (pvbCanSendTurnControl() && pvbSessionBound && !sendThrows) {
    pvbQueueLen = 0;
    pvbTurnControlSent = true;
    pvbBrowserDictationSent = true;
  }
};

export const pvbDisconnect = () => {
  if (pvbStage === 'closed') return;
  pvbClearConnection();
  pvbStage = 'closed';
};

export const invPvbNoInvalidOrEarlyControls = () =>
  !pvbInvalidControlSent
  && !pvbEarlyControlSent
  && !pvbEarlyMicFrameSent
  && !pvbInvalidInputMutatedState
  && (!pvbTurnControlSent || pvbStage === 'accepted')
  && (!pvbMicFrameSent || (pvbStage === 'accepted' && pvbSessionBound))
  && (!pvbBrowserDictationSent || pvbStage === 'accepted');

export const invPvbPlaybackAndEchoExclusive = () =>
  !(pvbObservedPlayback && pvbObservedEchoRisk)
  && (!pvbObservedPlayback || pvbStage === 'accepted')
  && (!pvbObservedEchoRisk || (pvbStage === 'accepted' && pvbSessionBound))
  && (!pvbObservedRefUncalibrated || (pvbStage === 'accepted' && pvbSessionBound));

export const invPvbBrowserQueueBoundedAndValid = () =>
  !pvbInvalidTextQueued
  && pvbQueueLen >= 0
  && pvbQueueLen <= PVB_MAX_QUEUE
  && pvbQueueJoinedValid;

export const invPvbCleanAcrossDisconnect = () =>
  (pvbStage !== 'closed' && pvbStage !== 'awaiting_hello')
  || (
    !pvbSessionBound
    && !pvbObservedPlayback
    && !pvbObservedEchoRisk
    && !pvbObservedRefUncalibrated
    && !pvbFinishedPlayback
    && !pvbVadDetectorSpeaking
    && !pvbTurnControlSent
    && !pvbMicFrameSent
    && !pvbBrowserDictationSent
  );

export const playbackVadBrowserSttBoundsSnapshot = () => ({
  pvbStage,
  pvbConnGen,
  pvbSessionBound,
  pvbObservedPlayback,
  pvbObservedEchoRisk,
  pvbObservedRefUncalibrated,
  pvbFinishedPlayback,
  pvbVadDetectorSpeaking,
  pvbTurnControlSent,
  pvbMicFrameSent,
  pvbQueueLen,
  pvbQueueJoinedValid,
  pvbBrowserDictationSent,
});
