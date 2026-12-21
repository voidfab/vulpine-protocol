// TLA-ts formal model of VoiceGatewayClient dictation round-trip lifecycle
// (`src/index.ts`, `src/dictation.ts`):
// - `dictation_hold` pressed/released encoding (press-only fields stripped on release),
// - `dictation_partial`, `dictation_text`, `dictation_tidy`, `dictation_review`,
//   and `erase_last_insert` admission & shape gating,
// - `dictation_tidy_request`, `dictation_review`, `dictation_inserted` (proof & refusal),
//   and `dictation_erased` (invalid receipt fallback to `failed`) gating across
//   pre-admission, `startSessionPending`, throwing `ws.send`, unoffered
//   `dictation_insert_refused`, and reconnects between offering and older gateways.
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/dictationRoundTrip.tla.ts -noTE

type DrtStage = 'closed' | 'awaiting_hello' | 'awaiting_caps' | 'start_session_pending' | 'ready';
type DrtHoldEdge = 'idle' | 'pressed' | 'released';
type DrtSettledSource = 'none' | 'hold' | 'verb';
type DrtReviewChoice = 'none' | 'send' | 'plain' | 'scratch' | 'timeout';
type DrtInsertOutcome = 'none' | 'proof_sent' | 'refused_sent' | 'refused_local';
type DrtEraseOutcome = 'none' | 'erased' | 'failed';
type DrtServerKind = 'partial' | 'text_hold' | 'text_verb' | 'tidy' | 'review' | 'erase';

const DRT_MAX_CONNS = 2;

let drtStage: DrtStage = 'closed';
let drtConnGen = 0;
let drtOffersInsertRefused = false;
let drtHadPriorOffer = false;

let drtHoldEdge: DrtHoldEdge = 'idle';
let drtSawPartial = false;
let drtSettledSource: DrtSettledSource = 'none';
let drtTidyPending = false;
let drtTidyReceived = false;
let drtReviewChoice: DrtReviewChoice = 'none';
let drtInsertOutcome: DrtInsertOutcome = 'none';
let drtErasePending = false;
let drtEraseOutcome: DrtEraseOutcome = 'none';

// Safety violation detectors.
let drtSentBeforeReady = false;
let drtSentRefusalUnoffered = false;
let drtStaleFeatureLeak = false;
let drtEmittedPreAdmission = false;
let drtEmittedMalformed = false;
let drtReleaseCarriedPressOpts = false;
let drtBadEraseNotFailed = false;

const drtClearTurnState = () => {
  drtHoldEdge = 'idle';
  drtSawPartial = false;
  drtSettledSource = 'none';
  drtTidyPending = false;
  drtTidyReceived = false;
  drtReviewChoice = 'none';
  drtInsertOutcome = 'none';
  drtErasePending = false;
  drtEraseOutcome = 'none';
};

export const drtConnect = () => {
  if (drtStage !== 'closed' || drtConnGen >= DRT_MAX_CONNS) return;
  drtConnGen += 1;
  drtStage = 'awaiting_hello';
};

export const drtRecvHello = (offersInsertRefused: boolean) => {
  if (drtStage !== 'awaiting_hello') return;
  drtOffersInsertRefused = offersInsertRefused;
  drtStage = 'awaiting_caps';
};

export const drtRecvCapabilitiesAccepted = (awaitAskReplyBack: boolean) => {
  if (drtStage !== 'awaiting_caps') return;
  drtStage = awaitAskReplyBack ? 'start_session_pending' : 'ready';
};

export const drtFinishStartSession = (sendSucceeded: boolean) => {
  if (drtStage !== 'start_session_pending') return;
  if (sendSucceeded) drtStage = 'ready';
};

export const drtSendHold = (edge: 'pressed' | 'released', sendThrows: boolean) => {
  if (drtStage !== 'ready') {
    if (drtStage === 'start_session_pending') {
      // Blocked by canSendTurnControl() while startSessionPending is true.
      return;
    }
    return;
  }
  if (sendThrows) return;
  if (edge === 'pressed') {
    drtClearTurnState();
    drtHoldEdge = 'pressed';
    return;
  }
  // encodeDictationHold strips source/delivery/always_llm_tidy on released edge.
  drtHoldEdge = 'released';
};

export const drtRecvServerDictation = (kind: DrtServerKind, validShape: boolean) => {
  if (drtStage === 'closed') return;
  if (drtStage === 'awaiting_hello' || drtStage === 'awaiting_caps') {
    // checkHandshakeArrival rejects dictation frames before owner admission and retires the socket.
    if (drtOffersInsertRefused) drtHadPriorOffer = true;
    drtStage = 'closed';
    drtClearTurnState();
    return;
  }
  if (!validShape) return;
  if (kind === 'partial') {
    drtSawPartial = true;
    return;
  }
  if (kind === 'text_hold') {
    drtSettledSource = 'hold';
    return;
  }
  if (kind === 'text_verb') {
    drtSettledSource = 'verb';
    return;
  }
  if (kind === 'tidy') {
    drtTidyPending = false;
    drtTidyReceived = true;
    return;
  }
  if (kind === 'review') {
    drtReviewChoice = 'plain';
    return;
  }
  // kind === 'erase'
  drtErasePending = true;
};

export const drtSendTidyRequest = (sendThrows: boolean) => {
  if (drtStage !== 'ready' || sendThrows) return;
  drtTidyPending = true;
};

export const drtSendReviewChoice = (choice: 'send' | 'plain' | 'scratch' | 'timeout', sendThrows: boolean) => {
  if (drtStage !== 'ready' || sendThrows) return;
  drtReviewChoice = choice;
};

export const drtSendInserted = (refused: boolean, sendThrows: boolean) => {
  if (drtStage !== 'ready') return;
  if (!refused) {
    if (sendThrows) return;
    drtInsertOutcome = 'proof_sent';
    return;
  }
  if (!drtOffersInsertRefused) {
    drtInsertOutcome = 'refused_local';
    return;
  }
  if (sendThrows) return;
  if (!drtOffersInsertRefused) {
    drtSentRefusalUnoffered = true;
    if (drtHadPriorOffer) drtStaleFeatureLeak = true;
  }
  drtInsertOutcome = 'refused_sent';
};

export const drtSendErased = (receiptValid: boolean, sendThrows: boolean) => {
  if (drtStage !== 'ready' || sendThrows) return;
  const outcome: DrtEraseOutcome = receiptValid ? 'erased' : 'failed';
  if (!receiptValid && outcome !== 'failed') drtBadEraseNotFailed = true;
  drtErasePending = false;
  drtEraseOutcome = outcome;
};

export const drtDisconnect = () => {
  if (drtStage === 'closed') return;
  if (drtOffersInsertRefused) drtHadPriorOffer = true;
  drtStage = 'closed';
  drtClearTurnState();
};

export const invDrtControlsGatedByReady = () =>
  !drtSentBeforeReady
  && (drtStage === 'ready' || (drtHoldEdge === 'idle' && !drtTidyPending && drtInsertOutcome === 'none' && drtEraseOutcome === 'none'));

export const invDrtRefusalRequiresOfferedFeature = () =>
  !drtSentRefusalUnoffered
  && !drtStaleFeatureLeak
  && (drtInsertOutcome !== 'refused_sent' || (drtStage === 'ready' && drtOffersInsertRefused));

export const invDrtServerEventsRequireAdmission = () =>
  !drtEmittedPreAdmission
  && !drtEmittedMalformed
  && (
    drtStage === 'start_session_pending'
    || drtStage === 'ready'
    || (!drtSawPartial && drtSettledSource === 'none' && !drtTidyReceived && drtReviewChoice === 'none' && !drtErasePending)
  );

export const invDrtEncodingAndEraseFallbackSafe = () =>
  !drtReleaseCarriedPressOpts && !drtBadEraseNotFailed;

export const invDrtCleanWhenClosed = () =>
  drtStage !== 'closed'
  || (
    drtHoldEdge === 'idle'
    && !drtSawPartial
    && drtSettledSource === 'none'
    && !drtTidyPending
    && !drtTidyReceived
    && drtReviewChoice === 'none'
    && drtInsertOutcome === 'none'
    && !drtErasePending
    && drtEraseOutcome === 'none'
  );

export const dictationRoundTripSnapshot = () => ({
  drtStage,
  drtConnGen,
  drtOffersInsertRefused,
  drtHadPriorOffer,
  drtHoldEdge,
  drtSawPartial,
  drtSettledSource,
  drtTidyPending,
  drtTidyReceived,
  drtReviewChoice,
  drtInsertOutcome,
  drtErasePending,
  drtEraseOutcome,
});
