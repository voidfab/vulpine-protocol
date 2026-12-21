// TLA-ts formal model of VoiceGatewayClient remaining outbound control boundaries across reconnects:
// `startRead`, `readingControl`, `invokeTool`, `observeSession`, `listSessions`,
// `sendQueueSteer`, and `sendCapture` (`src/index.ts`, `src/textBoundary.ts`).
// Run: npx --no-install tla libs/gateway/gateway-client-ts/tests/tla/outboundControlBounds.tla.ts -noTE

type OcbStage =
  | 'closed'
  | 'awaiting_hello'
  | 'awaiting_caps'
  | 'start_session_pending'
  | 'accepted';

const OCB_MAX_CONNS = 2;
const OCB_MAX_LIST_PENDING = 2;

let ocbStage: OcbStage = 'closed';
let ocbConnGen = 0;

// Per-connection gateway offers (cleared on disconnect so stale offers never leak).
let ocbOffersCapture = false;
let ocbOffersObserve = false;
let ocbOffersListSessions = false;
let ocbOffersListReqId = false;
let ocbOffersSteerQueue = false;

// Per-connection sent control and list_sessions pending-queue state.
let ocbTurnControlSentOnConn = false;
let ocbObserveSentTarget: 'none' | 'any' | 'named' = 'none';
let ocbListPendingTotal = 0;
let ocbListPendingEchoed = 0;
let ocbCaptureSentOnConn = false;
let ocbQueueSteerSentOnConn = false;

// Safety violation detectors.
let ocbInvalidControlSent = false;
let ocbTurnControlBeforeReady = false;
let ocbAuthControlBeforeAuthorized = false;
let ocbUnofferedControlSent = false;
let ocbObserveTargetDropped = false;
let ocbListPendingCorrupted = false;

const ocbIsAuthorized = () =>
  ocbStage === 'start_session_pending' || ocbStage === 'accepted';

const ocbCanSendTurnControl = () => ocbStage === 'accepted';

const ocbClearConnection = () => {
  ocbOffersCapture = false;
  ocbOffersObserve = false;
  ocbOffersListSessions = false;
  ocbOffersListReqId = false;
  ocbOffersSteerQueue = false;
  ocbTurnControlSentOnConn = false;
  ocbObserveSentTarget = 'none';
  ocbListPendingTotal = 0;
  ocbListPendingEchoed = 0;
  ocbCaptureSentOnConn = false;
  ocbQueueSteerSentOnConn = false;
};

export const ocbConnect = () => {
  if (ocbStage !== 'closed' || ocbConnGen >= OCB_MAX_CONNS) return;
  ocbConnGen += 1;
  ocbStage = 'awaiting_hello';
};

export const ocbRecvHello = (
  offersCapture: boolean,
  offersObserve: boolean,
  offersListSessions: boolean,
  offersListReqId: boolean,
  offersSteerQueue: boolean,
) => {
  if (ocbStage !== 'awaiting_hello') return;
  ocbOffersCapture = offersCapture;
  ocbOffersObserve = offersObserve;
  ocbOffersListSessions = offersListSessions;
  ocbOffersListReqId = offersListReqId;
  ocbOffersSteerQueue = offersSteerQueue;
  ocbStage = 'awaiting_caps';
};

export const ocbRecvCapabilitiesAccepted = (awaitReplay: boolean) => {
  if (ocbStage !== 'awaiting_caps') return;
  ocbStage = awaitReplay ? 'start_session_pending' : 'accepted';
};

export const ocbFinishStartSession = (sendThrows: boolean) => {
  if (ocbStage !== 'start_session_pending') return;
  if (!sendThrows) ocbStage = 'accepted';
};

export const ocbStartRead = (
  sourceKind: 'valid_url' | 'valid_text' | 'both' | 'neither' | 'invalid',
  reqIdKind: 'none' | 'valid' | 'invalid',
  restartValid: boolean,
  sendThrows: boolean,
) => {
  if ((sourceKind !== 'valid_url' && sourceKind !== 'valid_text') || reqIdKind === 'invalid' || !restartValid) return;
  if (!ocbCanSendTurnControl()) return;
  if (sendThrows) return;
  if (!ocbCanSendTurnControl()) ocbTurnControlBeforeReady = true;
  ocbTurnControlSentOnConn = true;
};

export const ocbReadingControl = (
  actionValid: boolean,
  reqIdKind: 'none' | 'valid' | 'invalid',
  sendThrows: boolean,
) => {
  if (!actionValid || reqIdKind === 'invalid') return;
  if (!ocbCanSendTurnControl()) return;
  if (sendThrows) return;
  if (!ocbCanSendTurnControl()) ocbTurnControlBeforeReady = true;
  ocbTurnControlSentOnConn = true;
};

export const ocbInvokeTool = (
  nameValid: boolean,
  reqIdValid: boolean,
  inputValid: boolean,
  timeoutKind: 'none' | 'valid' | 'invalid',
  sendThrows: boolean,
) => {
  if (!nameValid || !reqIdValid || !inputValid || timeoutKind === 'invalid') return;
  if (!ocbCanSendTurnControl()) return;
  if (sendThrows) return;
  if (!ocbCanSendTurnControl()) ocbTurnControlBeforeReady = true;
  ocbTurnControlSentOnConn = true;
};

export const ocbObserveSession = (
  targetKind: 'any' | 'valid_named' | 'invalid_named',
  sendThrows: boolean,
) => {
  if (targetKind === 'invalid_named') return;
  if (!ocbIsAuthorized()) return;
  if (!ocbOffersObserve) return;
  if (sendThrows) return;
  if (!ocbIsAuthorized()) ocbAuthControlBeforeAuthorized = true;
  if (!ocbOffersObserve) ocbUnofferedControlSent = true;
  ocbObserveSentTarget = targetKind === 'valid_named' ? 'named' : 'any';
};

export const ocbListSessions = (
  reqIdKind: 'none' | 'valid' | 'invalid',
  sendThrows: boolean,
) => {
  if (reqIdKind === 'invalid') return;
  if (!ocbIsAuthorized()) return;
  if (!ocbOffersListSessions) return;
  if (sendThrows) return;
  if (!ocbIsAuthorized()) ocbAuthControlBeforeAuthorized = true;
  if (!ocbOffersListSessions) ocbUnofferedControlSent = true;
  const echoed = reqIdKind === 'valid' && ocbOffersListReqId;
  if (ocbListPendingTotal < OCB_MAX_LIST_PENDING) {
    ocbListPendingTotal += 1;
    if (echoed) ocbListPendingEchoed += 1;
  } else if (echoed && ocbListPendingEchoed < OCB_MAX_LIST_PENDING) {
    ocbListPendingEchoed += 1;
  } else if (!echoed && ocbListPendingEchoed > 0) {
    ocbListPendingEchoed -= 1;
  }
};

export const ocbRecvListSessionsAnswer = (echoed: boolean) => {
  if (!ocbIsAuthorized()) return;
  if (echoed) {
    if (ocbListPendingEchoed > 0) {
      ocbListPendingEchoed -= 1;
      ocbListPendingTotal -= 1;
    }
  } else if (ocbListPendingTotal > ocbListPendingEchoed) {
    ocbListPendingTotal -= 1;
  }
};

export const ocbSendQueueSteer = (
  textValid: boolean,
  followUpValid: boolean,
  sendThrows: boolean,
) => {
  if (!textValid || !followUpValid) return;
  if (!ocbCanSendTurnControl() || !ocbOffersSteerQueue) return;
  if (sendThrows) return;
  if (!ocbCanSendTurnControl()) ocbTurnControlBeforeReady = true;
  if (!ocbOffersSteerQueue) ocbUnofferedControlSent = true;
  ocbTurnControlSentOnConn = true;
  ocbQueueSteerSentOnConn = true;
};

export const ocbSendCapture = (
  textKind: 'valid' | 'blank' | 'invalid',
  captureValid: boolean,
  sendThrows: boolean,
) => {
  if (!captureValid || textKind === 'invalid') return;
  if (!ocbOffersCapture) return;
  if (!ocbCanSendTurnControl()) return;
  if (sendThrows) return;
  if (!ocbCanSendTurnControl()) ocbTurnControlBeforeReady = true;
  if (!ocbOffersCapture) ocbUnofferedControlSent = true;
  ocbTurnControlSentOnConn = true;
  ocbCaptureSentOnConn = true;
};

export const ocbDisconnect = () => {
  if (ocbStage === 'closed') return;
  ocbClearConnection();
  ocbStage = 'closed';
};

export const invOcbNoInvalidOrEarlyControls = () =>
  !ocbInvalidControlSent
  && !ocbTurnControlBeforeReady
  && !ocbAuthControlBeforeAuthorized
  && (!ocbTurnControlSentOnConn || ocbStage === 'accepted')
  && (ocbObserveSentTarget === 'none' || ocbIsAuthorized())
  && (ocbListPendingTotal === 0 || ocbIsAuthorized());

export const invOcbNoUnofferedOrMisroutedControls = () =>
  !ocbUnofferedControlSent
  && !ocbObserveTargetDropped
  && (!ocbCaptureSentOnConn || ocbOffersCapture)
  && (!ocbQueueSteerSentOnConn || ocbOffersSteerQueue)
  && (ocbObserveSentTarget === 'none' || ocbOffersObserve)
  && (ocbListPendingTotal === 0 || ocbOffersListSessions)
  && (ocbListPendingEchoed === 0 || ocbOffersListReqId);

export const invOcbListPendingBoundedAndCoherent = () =>
  !ocbListPendingCorrupted
  && ocbListPendingTotal >= 0
  && ocbListPendingTotal <= OCB_MAX_LIST_PENDING
  && ocbListPendingEchoed >= 0
  && ocbListPendingEchoed <= ocbListPendingTotal;

export const invOcbCleanAcrossDisconnect = () =>
  (ocbStage !== 'closed' && ocbStage !== 'awaiting_hello')
  || (
    !ocbOffersCapture
    && !ocbOffersObserve
    && !ocbOffersListSessions
    && !ocbOffersListReqId
    && !ocbOffersSteerQueue
    && !ocbTurnControlSentOnConn
    && ocbObserveSentTarget === 'none'
    && ocbListPendingTotal === 0
    && ocbListPendingEchoed === 0
    && !ocbCaptureSentOnConn
    && !ocbQueueSteerSentOnConn
  );

export const outboundControlBoundsSnapshot = () => ({
  ocbStage,
  ocbConnGen,
  ocbOffersCapture,
  ocbOffersObserve,
  ocbOffersListSessions,
  ocbOffersListReqId,
  ocbOffersSteerQueue,
  ocbTurnControlSentOnConn,
  ocbObserveSentTarget,
  ocbListPendingTotal,
  ocbListPendingEchoed,
  ocbCaptureSentOnConn,
  ocbQueueSteerSentOnConn,
});
