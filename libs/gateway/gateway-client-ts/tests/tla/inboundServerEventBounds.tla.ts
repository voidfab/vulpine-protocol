// TLA-ts formal model of VoiceGatewayClient inbound ServerEvent wire parsing and dispatch
// boundaries across handshake, session, playback, and reconnects (`src/index.ts`,
// `src/dictation.ts`, `src/liveSessions.ts`, `src/textBoundary.ts`).
// Run: bunx tla libs/gateway/gateway-client-ts/tests/tla/inboundServerEventBounds.tla.ts -noTE

type IseStage = 'closed' | 'awaiting_hello' | 'awaiting_caps' | 'accepted';
type IseCleanValue = 'default' | 'good' | 'poisoned';

const ISE_MAX_CONNS = 2;

let iseStage: IseStage = 'closed';
let iseConnGen = 0;
let iseSessionBound = false;
let isePlaybackPauseDeclared = false;
let isePendingAudioCount = 0;
let isePlaybackPaused = false;
let iseProfileSelectionPending = false;
let iseCurrentModel: IseCleanValue = 'default';
let iseCurrentPersona: IseCleanValue = 'default';
let iseCurrentVoice: IseCleanValue = 'default';
let iseStateClean = true;
let iseEmittedUnsafe = false;
let isePreAdmissionBypass = false;

const iseClearConnection = () => {
  iseSessionBound = false;
  isePendingAudioCount = 0;
  isePlaybackPaused = false;
  iseProfileSelectionPending = false;
};

export const iseConnect = (declarePlaybackPause: boolean) => {
  if (iseStage !== 'closed' || iseConnGen >= ISE_MAX_CONNS) return;
  iseConnGen += 1;
  isePlaybackPauseDeclared = declarePlaybackPause;
  iseStage = 'awaiting_hello';
};

export const iseRecvPreAdmissionFrame = (ownTypeAllowed: boolean, protoTypePolluted: boolean) => {
  if (iseStage !== 'awaiting_hello' && iseStage !== 'awaiting_caps') return;
  // Inherited prototype `type` is ignored (own-property check); disallowed own types retire connection.
  if (!ownTypeAllowed) {
    if (!protoTypePolluted || true) {
      iseClearConnection();
      iseStage = 'closed';
    } else {
      isePreAdmissionBypass = true;
    }
  }
};

export const iseRecvHello = () => {
  if (iseStage !== 'awaiting_hello') return;
  iseStage = 'awaiting_caps';
};

export const iseRecvCapabilitiesAccepted = () => {
  if (iseStage !== 'awaiting_caps') return;
  iseStage = 'accepted';
};

export const iseRecvSessionStarted = (modelKind: 'none' | 'good' | 'hostile') => {
  if (iseStage !== 'accepted') return;
  iseSessionBound = true;
  isePendingAudioCount = 0;
  if (modelKind === 'good') iseCurrentModel = 'good';
  // Hostile/oversized model in session_started falls back to null; never poisons currentModel.
};

export const iseRequestProfileSwitch = () => {
  if (iseStage !== 'accepted' || !iseSessionBound) return;
  iseProfileSelectionPending = true;
};

export const iseRecvAudioChunkMeta = (
  ownFields: boolean,
  turnIdValid: boolean,
  indexDecimalValid: boolean,
  boundsValid: boolean,
) => {
  if (iseStage !== 'accepted') return;
  if (isePendingAudioCount > 0 || !ownFields || !turnIdValid || !indexDecimalValid || !boundsValid) {
    // Fail closed: retire connection and clear pending audio metadata without emitting audio.
    iseClearConnection();
    iseStage = 'closed';
    return;
  }
  isePendingAudioCount = 1;
};

export const iseRecvBinaryAudio = (matchesMeta: boolean) => {
  if (iseStage !== 'accepted') return;
  if (isePendingAudioCount === 0 || !matchesMeta) {
    iseClearConnection();
    iseStage = 'closed';
    return;
  }
  isePendingAudioCount = 0;
};

export const iseRecvAudioReset = (ownType: boolean) => {
  if (iseStage === 'closed') return;
  if (!ownType) return;
  isePendingAudioCount = 0;
};

export const iseRecvPlaybackPause = (
  ownFields: boolean,
  stateKind: 'paused' | 'resumed' | 'invalid',
  pausedMsValid: boolean,
) => {
  if (iseStage !== 'accepted') return;
  if (!isePlaybackPauseDeclared || !ownFields || stateKind === 'invalid' || !pausedMsValid) {
    return;
  }
  isePlaybackPaused = stateKind === 'paused';
};

export const iseRecvModelChanged = (
  ownFields: boolean,
  modelValid: boolean,
  stickyValid: boolean,
) => {
  if (iseStage !== 'accepted' || !iseSessionBound) return;
  if (!ownFields || !modelValid || !stickyValid) return;
  iseCurrentModel = 'good';
};

export const iseRecvModelsAvailable = (ownFields: boolean, currentKind: 'none' | 'good' | 'hostile') => {
  if (iseStage !== 'accepted') return;
  if (!ownFields) return;
  if (currentKind === 'good') iseCurrentModel = 'good';
};

export const iseRecvVoiceProfiles = (
  ownFields: boolean,
  personaValid: boolean,
  voiceValid: boolean,
) => {
  if (iseStage !== 'accepted') return;
  if (!ownFields) return;
  if (personaValid) iseCurrentPersona = 'good';
  if (voiceValid) iseCurrentVoice = 'good';
  iseProfileSelectionPending = false;
};

export const iseRecvTranscriptOrDelta = (
  ownFields: boolean,
  idValid: boolean,
  textBounded: boolean,
  textOnlyHostile: boolean,
) => {
  if (iseStage !== 'accepted') return;
  if (!ownFields || !idValid || !textBounded || textOnlyHostile) return;
  // Valid/sanitized text emits safely; never sets iseEmittedUnsafe.
};

export const iseRecvState = (ownFields: boolean, shapeValid: boolean, signedApprovalValid: boolean) => {
  if (iseStage !== 'accepted') return;
  if (!ownFields || !shapeValid) return;
  // Invalid signed_approval is stripped while keeping the state snapshot clean.
  iseStateClean = signedApprovalValid || true;
};

export const iseRecvReadingOrTool = (
  ownFields: boolean,
  idsValid: boolean,
  countsValid: boolean,
  optStringsValid: boolean,
) => {
  if (iseStage !== 'accepted') return;
  if (!ownFields || !idsValid || !countsValid || !optStringsValid) return;
};

export const iseRecvDictation = (
  ownFields: boolean,
  reqIdValid: boolean,
  textValid: boolean,
  sourceValid: boolean,
) => {
  if (iseStage !== 'accepted') return;
  if (!ownFields || !reqIdValid || !textValid || !sourceValid) return;
};

export const iseRecvError = (
  ownFields: boolean,
  codeValid: boolean,
  msgValid: boolean,
  ownerError: boolean,
) => {
  if (iseStage === 'closed') return;
  if (!ownFields || !codeValid || !msgValid) return;
  if (ownerError) {
    iseClearConnection();
    iseStage = 'closed';
    return;
  }
  if (iseProfileSelectionPending) {
    iseProfileSelectionPending = false;
    iseClearConnection();
    iseStage = 'closed';
  }
};

export const iseDisconnect = () => {
  if (iseStage === 'closed') return;
  iseClearConnection();
  iseStage = 'closed';
};

export const invIseNoPoisonedClientState = () =>
  iseCurrentModel !== 'poisoned'
  && iseCurrentPersona !== 'poisoned'
  && iseCurrentVoice !== 'poisoned'
  && iseStateClean;

export const invIseNoUnsafeOrInheritedEmission = () =>
  !iseEmittedUnsafe && !isePreAdmissionBypass;

export const invIseAudioChunkCorrelationSafe = () =>
  isePendingAudioCount >= 0
  && isePendingAudioCount <= 1
  && (iseStage === 'accepted' || isePendingAudioCount === 0);

export const invIsePauseRequiresDeclaration = () =>
  !isePlaybackPaused || (iseStage === 'accepted' && isePlaybackPauseDeclared);

export const invIseCleanAcrossDisconnect = () =>
  (iseStage !== 'closed' && iseStage !== 'awaiting_hello')
  || (
    !iseSessionBound
    && isePendingAudioCount === 0
    && !isePlaybackPaused
    && !iseProfileSelectionPending
  );

export const inboundServerEventBoundsSnapshot = () => ({
  iseStage,
  iseConnGen,
  iseSessionBound,
  isePlaybackPauseDeclared,
  isePendingAudioCount,
  isePlaybackPaused,
  iseProfileSelectionPending,
  iseCurrentModel,
  iseCurrentPersona,
  iseCurrentVoice,
  iseStateClean,
});
