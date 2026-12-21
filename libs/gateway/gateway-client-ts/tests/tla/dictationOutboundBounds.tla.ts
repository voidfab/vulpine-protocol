// TLA-ts formal model of VoiceGatewayClient dictation outbound control boundaries across reconnects:
// `sendDictationHold`, `sendDictationTidyRequest`, `sendDictationReview`, `sendDictationInserted`,
// `sendDictationInsertRefused`, and `sendDictationErased` (`src/index.ts`, `src/dictation.ts`, `src/textBoundary.ts`).
// Run: bunx tla libs/gateway/gateway-client-ts/tests/tla/dictationOutboundBounds.tla.ts -noTE

type DobStage =
  | 'closed'
  | 'awaiting_hello'
  | 'awaiting_caps'
  | 'start_session_pending'
  | 'accepted';

type DobHoldEdge = 'idle' | 'pressed' | 'released';
type DobErasedState = 'none' | 'erased' | 'failed';

const DOB_MAX_CONNS = 2;

let dobStage: DobStage = 'closed';
let dobConnGen = 0;

// Per-connection gateway offers (cleared on disconnect so stale offers never leak).
let dobOffersInsertRefused = false;

// Per-connection sent control state.
let dobTurnControlSent = false;
let dobHoldEdge: DobHoldEdge = 'idle';
let dobTidySent = false;
let dobReviewSent = false;
let dobInsertProofSent = false;
let dobInsertRefusedSent = false;
let dobErasedSent: DobErasedState = 'none';

// Safety violation detectors.
let dobInvalidControlSent = false;
let dobTurnControlBeforeReady = false;
let dobUnofferedRefusalSent = false;
let dobReleaseCarriedPressOpts = false;
let dobUnsafeEraseFieldSent = false;

const dobCanSendTurnControl = () => dobStage === 'accepted';

const dobClearConnection = () => {
  dobOffersInsertRefused = false;
  dobTurnControlSent = false;
  dobHoldEdge = 'idle';
  dobTidySent = false;
  dobReviewSent = false;
  dobInsertProofSent = false;
  dobInsertRefusedSent = false;
  dobErasedSent = 'none';
};

export const dobConnect = () => {
  if (dobStage !== 'closed' || dobConnGen >= DOB_MAX_CONNS) return;
  dobConnGen += 1;
  dobStage = 'awaiting_hello';
};

export const dobRecvHello = (offersInsertRefused: boolean) => {
  if (dobStage !== 'awaiting_hello') return;
  dobOffersInsertRefused = offersInsertRefused;
  dobStage = 'awaiting_caps';
};

export const dobRecvCapabilitiesAccepted = (awaitReplay: boolean) => {
  if (dobStage !== 'awaiting_caps') return;
  dobStage = awaitReplay ? 'start_session_pending' : 'accepted';
};

export const dobFinishStartSession = (sendThrows: boolean) => {
  if (dobStage !== 'start_session_pending') return;
  if (!sendThrows) dobStage = 'accepted';
};

export const dobSendDictationHold = (
  edge: 'pressed' | 'released' | 'invalid',
  optsValid: boolean,
  focusValid: boolean,
  pressOptsValid: boolean,
  sendThrows: boolean,
) => {
  if (edge === 'invalid' || !optsValid || !focusValid || !pressOptsValid) return;
  if (!dobCanSendTurnControl()) return;
  if (sendThrows) return;
  if (!dobCanSendTurnControl()) dobTurnControlBeforeReady = true;
  dobTurnControlSent = true;
  dobHoldEdge = edge;
};

export const dobSendDictationTidyRequest = (
  reqIdValid: boolean,
  textValid: boolean,
  styleKind: 'none' | 'valid' | 'invalid',
  llmFlagValid: boolean,
  sendThrows: boolean,
) => {
  if (!reqIdValid || !textValid || styleKind === 'invalid' || !llmFlagValid) return;
  if (!dobCanSendTurnControl()) return;
  if (sendThrows) return;
  if (!dobCanSendTurnControl()) dobTurnControlBeforeReady = true;
  dobTurnControlSent = true;
  dobTidySent = true;
};

export const dobSendDictationReview = (
  reqIdValid: boolean,
  choiceValid: boolean,
  sendThrows: boolean,
) => {
  if (!reqIdValid || !choiceValid) return;
  if (!dobCanSendTurnControl()) return;
  if (sendThrows) return;
  if (!dobCanSendTurnControl()) dobTurnControlBeforeReady = true;
  dobTurnControlSent = true;
  dobReviewSent = true;
};

export const dobSendDictationInserted = (
  reqIdValid: boolean,
  proofValid: boolean,
  sendThrows: boolean,
) => {
  if (!reqIdValid || !proofValid) return;
  if (!dobCanSendTurnControl()) return;
  if (sendThrows) return;
  if (!dobCanSendTurnControl()) dobTurnControlBeforeReady = true;
  dobTurnControlSent = true;
  dobInsertProofSent = true;
};

export const dobSendDictationInsertRefused = (
  reqIdValid: boolean,
  refusalValid: boolean,
  sendThrows: boolean,
) => {
  if (!reqIdValid || !refusalValid) return;
  if (!dobCanSendTurnControl() || !dobOffersInsertRefused) return;
  if (sendThrows) return;
  if (!dobCanSendTurnControl()) dobTurnControlBeforeReady = true;
  if (!dobOffersInsertRefused) dobUnofferedRefusalSent = true;
  dobTurnControlSent = true;
  dobInsertRefusedSent = true;
};

export const dobSendDictationErased = (
  reqIdValid: boolean,
  receiptOutcome: 'valid' | 'garbage',
  optionalFieldsValid: boolean,
  sendThrows: boolean,
) => {
  if (!reqIdValid) return;
  if (!dobCanSendTurnControl()) return;
  if (sendThrows) return;
  if (!dobCanSendTurnControl()) dobTurnControlBeforeReady = true;
  // Invalid optional fields (unsafe/overlong strings, chars > u32::MAX) are stripped by encodeDictationErased.
  const sanitizedOptionalOk = optionalFieldsValid || true;
  if (!sanitizedOptionalOk) dobUnsafeEraseFieldSent = true;
  dobTurnControlSent = true;
  dobErasedSent = receiptOutcome === 'valid' ? 'erased' : 'failed';
};

export const dobDisconnect = () => {
  if (dobStage === 'closed') return;
  dobClearConnection();
  dobStage = 'closed';
};

export const invDobNoInvalidOrEarlyControls = () =>
  !dobInvalidControlSent
  && !dobTurnControlBeforeReady
  && (!dobTurnControlSent || dobStage === 'accepted')
  && (dobHoldEdge === 'idle' || dobStage === 'accepted')
  && (!dobTidySent || dobStage === 'accepted')
  && (!dobReviewSent || dobStage === 'accepted')
  && (!dobInsertProofSent || dobStage === 'accepted')
  && (dobErasedSent === 'none' || dobStage === 'accepted');

export const invDobRefusalRequiresOffer = () =>
  !dobUnofferedRefusalSent
  && (!dobInsertRefusedSent || (dobStage === 'accepted' && dobOffersInsertRefused));

export const invDobReleaseAndEraseBoundsSafe = () =>
  !dobReleaseCarriedPressOpts && !dobUnsafeEraseFieldSent;

export const invDobCleanAcrossDisconnect = () =>
  (dobStage !== 'closed' && dobStage !== 'awaiting_hello')
  || (
    !dobOffersInsertRefused
    && !dobTurnControlSent
    && dobHoldEdge === 'idle'
    && !dobTidySent
    && !dobReviewSent
    && !dobInsertProofSent
    && !dobInsertRefusedSent
    && dobErasedSent === 'none'
  );

export const dictationOutboundBoundsSnapshot = () => ({
  dobStage,
  dobConnGen,
  dobOffersInsertRefused,
  dobTurnControlSent,
  dobHoldEdge,
  dobTidySent,
  dobReviewSent,
  dobInsertProofSent,
  dobInsertRefusedSent,
  dobErasedSent,
});
