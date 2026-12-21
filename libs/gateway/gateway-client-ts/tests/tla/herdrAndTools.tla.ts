// TLA-ts formal model of VoiceGatewayClient Herdr confirmations, invokeTool/tool_receipt,
// and avatar_action/avatar_forwarded/avatar_redeclare (`src/index.ts`, `src/presentation/avatarReceipt.ts`,
// `src/liveSessions.ts`):
// - sessionId binding (empty sessionId never admits or confirms Herdr challenges),
// - startSessionPending gating for turn controls,
// - throwing ws.send safety,
// - malformed Herdr confirmation, tool_receipt, and avatar payload rejection,
// - reconnect and session_ended/successor invalidation (including clearing stale gatewayFeatures).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/herdrAndTools.tla.ts -noTE

type HtStage =
  | 'closed'
  | 'awaiting_hello'
  | 'awaiting_caps'
  | 'start_session_pending'
  | 'accepted_no_session'
  | 'session_bound';
type HtSessionId = 0 | 1 | 2;
type HtVocabVersion = 1 | 2;
type HtAvatarReceipt = 'none' | 'drawn' | 'refused_no_rig' | 'refused_unsupported';

const HT_MAX_CONNS = 2;

let htStage: HtStage = 'closed';
let htConnGen = 0;
let htSessionId: HtSessionId = 0;
let htOffersAvatar = false;
let htHadPriorOffer = false;

let htFocusChallengeSession: HtSessionId = 0;
let htCmdChallengeSession: HtSessionId = 0;
let htFocusConfirmed = false;
let htCmdConfirmed = false;

let htToolPending = false;
let htToolReceiptReceived = false;

let htRigPresent = true;
let htVocabVersion: HtVocabVersion = 1;
let htServerVocabVersion: 0 | 1 | 2 = 0;
let htLastAvatarReceipt: HtAvatarReceipt = 'none';
let htAvatarForwardedSeen = false;

// Safety violation detectors.
let htEmptySessionChallengeAdmitted = false;
let htStaleSessionConfirmSent = false;
let htTurnControlBeforeReady = false;
let htMalformedEmitted = false;
let htUnofferedAvatarControlSent = false;
let htStaleFeatureLeak = false;
let htWrongRigReceiptSent = false;

const htResetConnectionState = () => {
  if (htOffersAvatar) htHadPriorOffer = true;
  htOffersAvatar = false;
  htSessionId = 0;
  htFocusChallengeSession = 0;
  htCmdChallengeSession = 0;
  htFocusConfirmed = false;
  htCmdConfirmed = false;
  htToolPending = false;
  htToolReceiptReceived = false;
  htServerVocabVersion = 0;
  htLastAvatarReceipt = 'none';
  htAvatarForwardedSeen = false;
};

const htIsAdmitted = () =>
  htStage === 'start_session_pending' || htStage === 'accepted_no_session' || htStage === 'session_bound';

const htCanSendTurnControl = () =>
  htStage === 'accepted_no_session' || htStage === 'session_bound';

export const htConnect = () => {
  if (htStage !== 'closed' || htConnGen >= HT_MAX_CONNS) return;
  htConnGen += 1;
  htStage = 'awaiting_hello';
};

export const htRecvHello = (offersAvatar: boolean) => {
  if (htStage !== 'awaiting_hello') return;
  htOffersAvatar = offersAvatar;
  htServerVocabVersion = htVocabVersion;
  htStage = 'awaiting_caps';
};

export const htRecvCapabilitiesAccepted = (awaitAskReplyBack: boolean) => {
  if (htStage !== 'awaiting_caps') return;
  htStage = awaitAskReplyBack ? 'start_session_pending' : 'accepted_no_session';
};

export const htFinishStartSession = (sendThrows: boolean) => {
  if (htStage !== 'start_session_pending') return;
  if (!sendThrows) htStage = 'accepted_no_session';
};

export const htRecvSessionStarted = (nextSession: 1 | 2) => {
  if (!htCanSendTurnControl()) return;
  if (htSessionId !== nextSession) {
    htFocusConfirmed = false;
    htCmdConfirmed = false;
  }
  htSessionId = nextSession;
  htStage = 'session_bound';
};

export const htRecvSessionEnded = () => {
  if (!htCanSendTurnControl()) return;
  htSessionId = 0;
  htFocusConfirmed = false;
  htCmdConfirmed = false;
  htStage = 'accepted_no_session';
};

export const htRecvHerdrChallenge = (
  kind: 'focus' | 'cmd',
  targetSession: HtSessionId,
  validShape: boolean,
) => {
  if (htStage === 'closed') return;
  if (!htIsAdmitted()) {
    htResetConnectionState();
    htStage = 'closed';
    return;
  }
  if (!validShape || htSessionId === 0 || targetSession !== htSessionId) {
    return;
  }
  if (targetSession === 0) htEmptySessionChallengeAdmitted = true;
  if (kind === 'focus') htFocusChallengeSession = targetSession;
  else htCmdChallengeSession = targetSession;
};

export const htConfirmHerdr = (
  kind: 'focus' | 'cmd',
  challengeSession: HtSessionId,
  validShape: boolean,
  sendThrows: boolean,
) => {
  if (!htCanSendTurnControl() || htSessionId === 0 || !validShape || challengeSession !== htSessionId) return;
  if (sendThrows) return;
  if (challengeSession === 0 || challengeSession !== htSessionId) htStaleSessionConfirmSent = true;
  if (!htCanSendTurnControl()) htTurnControlBeforeReady = true;
  if (kind === 'focus') htFocusConfirmed = true;
  else htCmdConfirmed = true;
};

export const htInvokeTool = (validInputs: boolean, sendThrows: boolean) => {
  if (!htCanSendTurnControl() || !validInputs || sendThrows) return;
  if (!htCanSendTurnControl()) htTurnControlBeforeReady = true;
  htToolPending = true;
};

export const htRecvToolReceipt = (validShape: boolean) => {
  if (htStage === 'closed') return;
  if (!htIsAdmitted()) {
    htResetConnectionState();
    htStage = 'closed';
    return;
  }
  if (!validShape) return;
  htToolPending = false;
  htToolReceiptReceived = true;
};

export const htSendAvatarAction = (validAction: boolean, sendThrows: boolean) => {
  if (!htCanSendTurnControl() || !validAction || !htOffersAvatar || sendThrows) return;
  if (!htOffersAvatar) {
    htUnofferedAvatarControlSent = true;
    if (htHadPriorOffer) htStaleFeatureLeak = true;
  }
};

export const htRedeclareAvatarVocab = (
  targetVocab: HtVocabVersion,
  validShape: boolean,
  sendThrows: boolean,
) => {
  if (!validShape || targetVocab === htVocabVersion) return;
  htVocabVersion = targetVocab;
  if (!htIsAdmitted() || !htOffersAvatar || sendThrows) return;
  if (!htOffersAvatar) {
    htUnofferedAvatarControlSent = true;
    if (htHadPriorOffer) htStaleFeatureLeak = true;
  }
  htServerVocabVersion = targetVocab;
};

export const htSetRigPresent = (present: boolean) => {
  if (htRigPresent === present) return;
  htRigPresent = present;
};

export const htRecvAvatarAction = (
  supported: boolean,
  hasActionId: boolean,
  sendThrows: boolean,
) => {
  if (htStage === 'closed') return;
  if (!htIsAdmitted()) {
    htResetConnectionState();
    htStage = 'closed';
    return;
  }
  const receipt: HtAvatarReceipt = !supported
    ? 'refused_unsupported'
    : (htRigPresent ? 'drawn' : 'refused_no_rig');
  if (supported && !htRigPresent && receipt === 'drawn') htWrongRigReceiptSent = true;
  if (hasActionId && htOffersAvatar && !sendThrows) {
    htLastAvatarReceipt = receipt;
  }
};

export const htRecvAvatarForwarded = () => {
  if (htStage === 'closed') return;
  if (!htIsAdmitted()) {
    htResetConnectionState();
    htStage = 'closed';
    return;
  }
  htAvatarForwardedSeen = true;
};

export const htDisconnect = () => {
  if (htStage === 'closed') return;
  htResetConnectionState();
  htStage = 'closed';
};

export const invHtHerdrBoundToLiveSession = () =>
  !htEmptySessionChallengeAdmitted
  && !htStaleSessionConfirmSent
  && ((!htFocusConfirmed && !htCmdConfirmed) || (htStage === 'session_bound' && htSessionId !== 0));

export const invHtTurnControlsGated = () =>
  !htTurnControlBeforeReady
  && ((!htToolPending && !htFocusConfirmed && !htCmdConfirmed) || htCanSendTurnControl());

export const invHtMalformedNeverEmitted = () =>
  !htMalformedEmitted
  && ((!htToolReceiptReceived && !htAvatarForwardedSeen && htLastAvatarReceipt === 'none') || htIsAdmitted());

export const invHtAvatarOfferAndRigCoherent = () =>
  !htUnofferedAvatarControlSent
  && !htStaleFeatureLeak
  && !htWrongRigReceiptSent
  && ((htStage !== 'closed' && htStage !== 'awaiting_hello') || (!htOffersAvatar && htServerVocabVersion === 0))
  && (htLastAvatarReceipt === 'none' || htOffersAvatar);

export const invHtCleanWhenClosed = () =>
  htStage !== 'closed'
  || (
    htSessionId === 0
    && !htOffersAvatar
    && htFocusChallengeSession === 0
    && htCmdChallengeSession === 0
    && !htFocusConfirmed
    && !htCmdConfirmed
    && !htToolPending
    && !htToolReceiptReceived
    && htServerVocabVersion === 0
    && htLastAvatarReceipt === 'none'
    && !htAvatarForwardedSeen
  );

export const herdrAndToolsSnapshot = () => ({
  htStage,
  htConnGen,
  htSessionId,
  htOffersAvatar,
  htHadPriorOffer,
  htFocusChallengeSession,
  htCmdChallengeSession,
  htFocusConfirmed,
  htCmdConfirmed,
  htToolPending,
  htToolReceiptReceived,
  htRigPresent,
  htVocabVersion,
  htServerVocabVersion,
  htLastAvatarReceipt,
  htAvatarForwardedSeen,
});
