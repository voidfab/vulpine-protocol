// TLA-ts formal model of client speech slots and reading controls
// (`src/clientSpeechSlots.ts`, `src/index.ts`):
// - `SpeechSlotSession` negotiation, `handoffSlotToGateway`, and `failClosedAllToGateway`
//   ordering (stt before tts, idempotent when already gateway, immutable gateway turn authority),
// - `speech_offer` hello declaration & `capabilities_accepted` audio receipt matching
//   across text-only and voice clients,
// - `client_stt`, `start_read`, `reading_control`, and `reading_progress` gating across
//   pre-admission, `startSessionPending`, throwing `ws.send`, invalid inputs, and reconnects.
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/speechSlotsAndReading.tla.ts -noTE

type SsrStage = 'closed' | 'awaiting_hello' | 'awaiting_caps' | 'start_session_pending' | 'ready';
type SsrSlotOwner = 'client' | 'gateway';
type SsrOfferShape = 'none' | 'stt_only' | 'both';
type SsrFallbackSeq = 'none' | 'stt' | 'tts' | 'stt_tts' | 'tts_stt';

const SSR_MAX_CONNS = 2;

// SpeechSlotSession state (bound to the active session once negotiated).
let ssrSessionActive = false;
let ssrSttOwner: SsrSlotOwner = 'gateway';
let ssrTtsOwner: SsrSlotOwner = 'gateway';
let ssrSttEngineSet = false;
let ssrTtsEngineSet = false;
let ssrSuppressBinaryPcm = false;
let ssrTurnAuthority: 'gateway' = 'gateway';
let ssrTurnAuthorityDenied = false;
let ssrFallbackSeq: SsrFallbackSeq = 'none';

// VoiceGatewayClient handshake + speech_offer + reading state.
let ssrStage: SsrStage = 'closed';
let ssrConnGen = 0;
let ssrTextOnly = false;
let ssrOfferShape: SsrOfferShape = 'none';
let ssrExplicitSlotsFlag = false;
let ssrDeclaredSlots = false;
let ssrHelloSentOffer = false;
let ssrGatewayOffersSlots = false;
let ssrHadPriorOffer = false;
let ssrAcceptedSlots = false;
let ssrSentClientStt = false;
let ssrSentStartRead = false;
let ssrSentReadingControl = false;
let ssrSawReadingProgress = false;

// Safety violation detectors.
let ssrWrongFailClosedOrder = false;
let ssrTextOnlySentOffer = false;
let ssrBadAudioReceiptAdmitted = false;
let ssrSentBeforeReady = false;
let ssrClientSttUnoffered = false;
let ssrStaleOfferLeak = false;
let ssrBadStartReadSent = false;
let ssrBadReadingControlSent = false;
let ssrPreAdmissionProgress = false;
let ssrBadReadingProgress = false;

const ssrResetConnectionState = () => {
  if (ssrGatewayOffersSlots) ssrHadPriorOffer = true;
  ssrStage = 'closed';
  ssrAcceptedSlots = false;
  ssrHelloSentOffer = false;
  ssrSessionActive = false;
  ssrSttOwner = 'gateway';
  ssrTtsOwner = 'gateway';
  ssrSttEngineSet = false;
  ssrTtsEngineSet = false;
  ssrSuppressBinaryPcm = false;
  ssrTurnAuthorityDenied = false;
  ssrFallbackSeq = 'none';
  ssrSentClientStt = false;
  ssrSentStartRead = false;
  ssrSentReadingControl = false;
  ssrSawReadingProgress = false;
};

const ssrRecordFallbackSlot = (slot: 'stt' | 'tts') => {
  if (ssrFallbackSeq === 'none') {
    ssrFallbackSeq = slot;
  } else if (ssrFallbackSeq === 'stt' && slot === 'tts') {
    ssrFallbackSeq = 'stt_tts';
  } else if (ssrFallbackSeq === 'tts' && slot === 'stt') {
    ssrFallbackSeq = 'tts_stt';
  }
};

export const ssrConfigureClient = (
  textOnly: boolean,
  offerShape: SsrOfferShape,
  explicitSlotsFlag: boolean,
) => {
  if (ssrStage !== 'closed' || ssrConnGen > 0) return;
  ssrTextOnly = textOnly;
  ssrOfferShape = offerShape;
  ssrExplicitSlotsFlag = explicitSlotsFlag;
  ssrDeclaredSlots = explicitSlotsFlag || (!textOnly && offerShape !== 'none');
};

export const ssrConnect = () => {
  if (ssrStage !== 'closed' || ssrConnGen >= SSR_MAX_CONNS) return;
  ssrConnGen += 1;
  ssrStage = 'awaiting_hello';
};

export const ssrRecvHello = (offersSlots: boolean) => {
  if (ssrStage !== 'awaiting_hello') return;
  ssrGatewayOffersSlots = offersSlots;
  ssrHelloSentOffer = !ssrTextOnly && ssrOfferShape !== 'none';
  if (ssrTextOnly && ssrHelloSentOffer) ssrTextOnlySentOffer = true;
  ssrStage = 'awaiting_caps';
};

export const ssrRecvCapabilitiesAccepted = (
  binaryAudio: boolean,
  rateMatchesInput: boolean,
  acceptedSlots: boolean,
  awaitAskReplyBack: boolean,
) => {
  if (ssrStage !== 'awaiting_caps') return;
  let audioOk = false;
  if (ssrTextOnly) {
    audioOk = !binaryAudio;
  } else if (ssrOfferShape === 'both' && !binaryAudio) {
    audioOk = true;
  } else if (binaryAudio && (rateMatchesInput || ssrOfferShape !== 'none')) {
    audioOk = true;
  }
  if (!audioOk) {
    ssrResetConnectionState();
    return;
  }
  if (ssrTextOnly && binaryAudio) ssrBadAudioReceiptAdmitted = true;
  if (!ssrTextOnly && !binaryAudio && ssrOfferShape !== 'both') ssrBadAudioReceiptAdmitted = true;
  ssrAcceptedSlots = acceptedSlots;
  ssrStage = awaitAskReplyBack ? 'start_session_pending' : 'ready';
};

export const ssrFinishStartSession = (sendSucceeded: boolean) => {
  if (ssrStage !== 'start_session_pending') return;
  if (sendSucceeded) ssrStage = 'ready';
};

export const ssrStartSpeechSession = (
  deviceBlocked: boolean,
  requestClientAuth: boolean,
  strict: boolean,
) => {
  if (ssrStage !== 'ready' || ssrSessionActive) return;
  if (requestClientAuth && strict) return;
  ssrSessionActive = true;
  ssrTurnAuthority = 'gateway';
  ssrTurnAuthorityDenied = requestClientAuth;
  const sttOffered = ssrOfferShape === 'stt_only' || ssrOfferShape === 'both';
  const ttsOffered = ssrOfferShape === 'both';
  ssrSttOwner = !deviceBlocked && sttOffered ? 'client' : 'gateway';
  ssrTtsOwner = !deviceBlocked && ttsOffered ? 'client' : 'gateway';
  ssrSttEngineSet = ssrSttOwner === 'client';
  ssrTtsEngineSet = ssrTtsOwner === 'client';
  ssrSuppressBinaryPcm = ssrTtsOwner === 'client';
  ssrFallbackSeq = 'none';
};

export const ssrHandoffSlot = (slot: 'stt' | 'tts', nonEmptyReason: boolean) => {
  if (!ssrSessionActive || !nonEmptyReason) return;
  if (slot === 'stt') {
    if (ssrSttOwner === 'gateway' && (ssrFallbackSeq === 'stt' || ssrFallbackSeq === 'stt_tts' || ssrFallbackSeq === 'tts_stt')) return;
    ssrSttOwner = 'gateway';
    ssrSttEngineSet = false;
  } else {
    if (ssrTtsOwner === 'gateway' && (ssrFallbackSeq === 'tts' || ssrFallbackSeq === 'stt_tts' || ssrFallbackSeq === 'tts_stt')) return;
    ssrTtsOwner = 'gateway';
    ssrTtsEngineSet = false;
  }
  ssrSuppressBinaryPcm = ssrTtsOwner === 'client';
  ssrRecordFallbackSlot(slot);
};

export const ssrFailClosedAll = (nonEmptyReason: boolean) => {
  if (!ssrSessionActive || !nonEmptyReason) return;
  const bothWereClient = ssrSttOwner === 'client' && ssrTtsOwner === 'client';
  const seqBefore = ssrFallbackSeq;
  if (ssrSttOwner === 'client') {
    ssrSttOwner = 'gateway';
    ssrSttEngineSet = false;
    ssrRecordFallbackSlot('stt');
  }
  if (ssrTtsOwner === 'client') {
    ssrTtsOwner = 'gateway';
    ssrTtsEngineSet = false;
    ssrRecordFallbackSlot('tts');
  }
  ssrSuppressBinaryPcm = ssrTtsOwner === 'client';
  if (bothWereClient && seqBefore === 'none' && ssrFallbackSeq !== 'stt_tts') {
    ssrWrongFailClosedOrder = true;
  }
};

export const ssrSendClientStt = (validPayload: boolean, sendThrows: boolean) => {
  if (ssrStage !== 'ready' || !validPayload || !ssrGatewayOffersSlots || sendThrows) return;
  if (ssrStage !== 'ready') ssrSentBeforeReady = true;
  if (!ssrGatewayOffersSlots) {
    ssrClientSttUnoffered = true;
    if (ssrHadPriorOffer) ssrStaleOfferLeak = true;
  }
  ssrSentClientStt = true;
};

export const ssrSendStartRead = (hasUrl: boolean, hasText: boolean, sendThrows: boolean) => {
  if (ssrStage !== 'ready' || hasUrl === hasText || sendThrows) return;
  if (hasUrl === hasText) ssrBadStartReadSent = true;
  ssrSentStartRead = true;
};

export const ssrSendReadingControl = (validAction: boolean, sendThrows: boolean) => {
  if (ssrStage !== 'ready' || !validAction || sendThrows) return;
  if (!validAction) ssrBadReadingControlSent = true;
  ssrSentReadingControl = true;
};

export const ssrRecvReadingProgress = (
  validNumbers: boolean,
  emptyEntry: boolean,
  inactiveWithReqId: boolean,
) => {
  if (ssrStage === 'closed') return;
  if (ssrStage === 'awaiting_hello' || ssrStage === 'awaiting_caps') {
    ssrResetConnectionState();
    return;
  }
  if (!validNumbers || (emptyEntry && !inactiveWithReqId)) return;
  if (ssrStage !== 'start_session_pending' && ssrStage !== 'ready') ssrPreAdmissionProgress = true;
  if (!validNumbers || (emptyEntry && !inactiveWithReqId)) ssrBadReadingProgress = true;
  ssrSawReadingProgress = true;
};

export const ssrDisconnect = () => {
  if (ssrStage === 'closed') return;
  ssrResetConnectionState();
};

export const invSsrSpeechSlotTurnAuthorityAndCoherence = () =>
  ssrTurnAuthority === 'gateway'
  && ssrSttEngineSet === (ssrSttOwner === 'client')
  && ssrTtsEngineSet === (ssrTtsOwner === 'client')
  && ssrSuppressBinaryPcm === (ssrTtsOwner === 'client')
  && !ssrWrongFailClosedOrder;

export const invSsrHelloOfferMatchesAudioMode = () =>
  !ssrTextOnlySentOffer
  && (!ssrHelloSentOffer || (!ssrTextOnly && ssrOfferShape !== 'none' && ssrDeclaredSlots))
  && (ssrDeclaredSlots === (ssrExplicitSlotsFlag || (!ssrTextOnly && ssrOfferShape !== 'none')));

export const invSsrAudioReceiptAdmissionSound = () =>
  !ssrBadAudioReceiptAdmitted
  && (ssrStage === 'start_session_pending' || ssrStage === 'ready' || !ssrAcceptedSlots);

export const invSsrControlsGatedByReadyAndOffer = () =>
  !ssrSentBeforeReady
  && !ssrClientSttUnoffered
  && !ssrStaleOfferLeak
  && !ssrBadStartReadSent
  && !ssrBadReadingControlSent
  && (ssrStage === 'ready' || (!ssrSentClientStt && !ssrSentStartRead && !ssrSentReadingControl));

export const invSsrReadingProgressAdmittedAndValid = () =>
  !ssrPreAdmissionProgress
  && !ssrBadReadingProgress
  && (ssrStage === 'start_session_pending' || ssrStage === 'ready' || !ssrSawReadingProgress);

export const speechSlotsAndReadingSnapshot = () => ({
  ssrSessionActive,
  ssrSttOwner,
  ssrTtsOwner,
  ssrSuppressBinaryPcm,
  ssrTurnAuthority,
  ssrTurnAuthorityDenied,
  ssrFallbackSeq,
  ssrStage,
  ssrConnGen,
  ssrTextOnly,
  ssrOfferShape,
  ssrDeclaredSlots,
  ssrHelloSentOffer,
  ssrGatewayOffersSlots,
  ssrAcceptedSlots,
  ssrSentClientStt,
  ssrSentStartRead,
  ssrSentReadingControl,
  ssrSawReadingProgress,
});
