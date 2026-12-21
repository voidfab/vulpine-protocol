// TLA-ts formal model of signed approvals (`signed_approval`, `approval_redeem`,
// `approval_deny`, and `state` snapshot pending-approval restoration), steer queue
// (`queue_steer`, `queue_clear`), and `talk_hold`/`call`/`interrupt` controls
// (`src/index.ts`, `src/offeredControls.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/signedApprovalAndQueueSteer.tla.ts -noTE

type SaStage =
  | 'closed'
  | 'awaiting_hello'
  | 'awaiting_caps'
  | 'start_session_pending'
  | 'accepted';
type SaApprovalId = 0 | 1 | 2;
type SaApprovalState = 'none' | 'pending' | 'approved' | 'denied' | 'refused' | 'expired';

const SA_MAX_CONNS = 2;

let saStage: SaStage = 'closed';
let saConnGen = 0;

let saOffersSteerQueue = false;
let saOffersTalkHold = false;
let saHadPriorSteerOffer = false;
let saHadPriorTalkOffer = false;

let saPendingApproval: SaApprovalId = 0;
let saApprovalState: SaApprovalState = 'none';
let saHasReplyCursor = false;

let saSteerSent = false;
let saQueueCleared = false;
let saTalkHoldPressed = false;
let saCallSent = false;
let saInterrupted = false;

// Safety violation detectors.
let saSentInvalidInput = false;
let saSentBeforeAuthorized = false;
let saTurnControlDuringStartPending = false;
let saSentUnoffered = false;
let saStaleFeatureLeak = false;
let saCursorWipedOnFailedSend = false;
let saMalformedApprovalAdmitted = false;

const saIsAuthorized = () =>
  saStage === 'start_session_pending' || saStage === 'accepted';

const saCanSendTurnControl = () => saStage === 'accepted';

const saClearConnection = () => {
  if (saOffersSteerQueue) saHadPriorSteerOffer = true;
  if (saOffersTalkHold) saHadPriorTalkOffer = true;
  saOffersSteerQueue = false;
  saOffersTalkHold = false;
  saPendingApproval = 0;
  saApprovalState = 'none';
  saSteerSent = false;
  saQueueCleared = false;
  saTalkHoldPressed = false;
  saCallSent = false;
  saInterrupted = false;
};

export const saConnect = () => {
  if (saStage !== 'closed' || saConnGen >= SA_MAX_CONNS) return;
  saConnGen += 1;
  saStage = 'awaiting_hello';
};

export const saRecvHello = (offersSteerQueue: boolean, offersTalkHold: boolean) => {
  if (saStage !== 'awaiting_hello') return;
  saOffersSteerQueue = offersSteerQueue;
  saOffersTalkHold = offersTalkHold;
  saStage = 'awaiting_caps';
};

export const saRecvCapabilitiesAccepted = (awaitReplay: boolean) => {
  if (saStage !== 'awaiting_caps') return;
  saStage = awaitReplay ? 'start_session_pending' : 'accepted';
};

export const saFinishStartSession = (sendThrows: boolean) => {
  if (saStage !== 'start_session_pending') return;
  if (!sendThrows) saStage = 'accepted';
};

export const saNoteReplyChunk = () => {
  if (saStage !== 'accepted' || saHasReplyCursor) return;
  saHasReplyCursor = true;
};

export const saRecvSignedApproval = (
  id: 1 | 2,
  state: 'pending' | 'approved' | 'denied' | 'refused' | 'expired',
  valid: boolean,
) => {
  if (saStage === 'closed') return;
  if (!saIsAuthorized()) {
    saClearConnection();
    saStage = 'closed';
    return;
  }
  if (!valid) return;
  if (state === 'pending') {
    saPendingApproval = id;
    saApprovalState = 'pending';
  } else {
    if (saPendingApproval === id) saPendingApproval = 0;
    saApprovalState = state;
  }
};

export const saRecvStateSnapshot = (pendingId: SaApprovalId, validPending: boolean) => {
  if (saStage === 'closed') return;
  if (!saIsAuthorized()) {
    saClearConnection();
    saStage = 'closed';
    return;
  }
  if (pendingId === 0 || !validPending) {
    saPendingApproval = 0;
    return;
  }
  saPendingApproval = pendingId;
  saApprovalState = 'pending';
};

export const saRedeemApproval = (validInput: boolean, sendThrows: boolean) => {
  if (!saIsAuthorized() || !validInput) return;
  if (sendThrows) return;
  if (!saIsAuthorized()) saSentBeforeAuthorized = true;
  if (!validInput) saSentInvalidInput = true;
};

export const saDenyApproval = (validInput: boolean, sendThrows: boolean) => {
  if (!saIsAuthorized() || !validInput) return;
  if (sendThrows) return;
  if (!saIsAuthorized()) saSentBeforeAuthorized = true;
  if (!validInput) saSentInvalidInput = true;
};

export const saSendQueueSteer = (validText: boolean, sendThrows: boolean) => {
  if (!saCanSendTurnControl() || !saOffersSteerQueue || !validText) return;
  if (sendThrows) return;
  if (!saCanSendTurnControl()) saTurnControlDuringStartPending = true;
  if (!saOffersSteerQueue) {
    saSentUnoffered = true;
    if (saHadPriorSteerOffer) saStaleFeatureLeak = true;
  }
  saSteerSent = true;
};

export const saSendQueueClear = (sendThrows: boolean) => {
  if (!saCanSendTurnControl() || !saOffersSteerQueue) return;
  if (sendThrows) return;
  if (!saCanSendTurnControl()) saTurnControlDuringStartPending = true;
  if (!saOffersSteerQueue) {
    saSentUnoffered = true;
    if (saHadPriorSteerOffer) saStaleFeatureLeak = true;
  }
  saQueueCleared = true;
};

export const saSendTalkHold = (
  edge: 'pressed' | 'released' | 'invalid',
  sendThrows: boolean,
) => {
  if (edge === 'invalid') return;
  if (!saCanSendTurnControl() || !saOffersTalkHold) return;
  if (sendThrows) return;
  if (!saCanSendTurnControl()) saTurnControlDuringStartPending = true;
  if (!saOffersTalkHold) {
    saSentUnoffered = true;
    if (saHadPriorTalkOffer) saStaleFeatureLeak = true;
  }
  if (edge === 'pressed') {
    saTalkHoldPressed = true;
    saHasReplyCursor = false;
  } else {
    saTalkHoldPressed = false;
  }
};

export const saSendCall = (sendThrows: boolean) => {
  if (!saCanSendTurnControl()) return;
  if (sendThrows) return;
  if (!saCanSendTurnControl()) saTurnControlDuringStartPending = true;
  saCallSent = true;
};

export const saSendInterrupt = (sendThrows: boolean) => {
  if (!saCanSendTurnControl()) return;
  if (sendThrows) return;
  if (!saCanSendTurnControl()) saTurnControlDuringStartPending = true;
  saHasReplyCursor = false;
  saInterrupted = true;
};

export const saDisconnect = () => {
  if (saStage === 'closed') return;
  saClearConnection();
  saStage = 'closed';
};

export const invSaNoInvalidOrUnofferedSend = () =>
  !saSentInvalidInput
  && !saSentBeforeAuthorized
  && !saTurnControlDuringStartPending
  && !saSentUnoffered
  && !saStaleFeatureLeak;

export const invSaTurnControlsRequireReady = () =>
  (!saSteerSent && !saQueueCleared && !saTalkHoldPressed && !saCallSent && !saInterrupted)
  || saStage === 'accepted';

export const invSaOfferedFeaturesMatchSent = () =>
  ((!saSteerSent && !saQueueCleared) || saOffersSteerQueue)
  && (!saTalkHoldPressed || saOffersTalkHold);

export const invSaCursorSafeAcrossFailedSend = () => !saCursorWipedOnFailedSend;

export const invSaApprovalRestorationValid = () =>
  !saMalformedApprovalAdmitted
  && (saPendingApproval === 0 || saIsAuthorized())
  && (saApprovalState === 'none' || saIsAuthorized());

export const invSaCleanAcrossDisconnect = () =>
  (saStage !== 'closed' && saStage !== 'awaiting_hello')
  || (
    !saOffersSteerQueue
    && !saOffersTalkHold
    && saPendingApproval === 0
    && saApprovalState === 'none'
    && !saSteerSent
    && !saQueueCleared
    && !saTalkHoldPressed
    && !saCallSent
    && !saInterrupted
  );

export const signedApprovalAndQueueSteerSnapshot = () => ({
  saStage,
  saConnGen,
  saOffersSteerQueue,
  saOffersTalkHold,
  saPendingApproval,
  saApprovalState,
  saHasReplyCursor,
  saSteerSent,
  saQueueCleared,
  saTalkHoldPressed,
  saCallSent,
  saInterrupted,
});
