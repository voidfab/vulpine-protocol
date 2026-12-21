// TLA-ts formal model of `markInjectSpan` input-bound & `startSessionPending` gating,
// `brain_ui_request`/`brain_ui_answered` admission, declared-feature facts (`direct_verbs`,
// `orb_style` + `setOrbStyleLabs`, `brain_context`), and additive control offer lifecycle
// (`announce_taken`, `file_fetch`, `presence_observation`, `peer_message_ack`) across
// reconnects (`src/index.ts`, `src/sessionFacts.ts`, `src/orbStyle.ts`, `src/offeredControls.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/injectSpanAndDeclaredFacts.tla.ts -noTE

type IsfStage =
  | 'closed'
  | 'awaiting_hello'
  | 'awaiting_caps'
  | 'start_session_pending'
  | 'accepted';
type IsfOfferProfile = 'all' | 'announce_and_file' | 'presence_and_peer' | 'none';
type IsfAdditiveControl = 'announce_taken' | 'file_fetch' | 'presence_observation' | 'peer_message_ack';
type IsfDeclaredFact = 'direct_verbs' | 'orb_style' | 'brain_context';

const ISF_MAX_CONNS = 2;

let isfStage: IsfStage = 'closed';
let isfConnGen = 0;

// Client-side declarations (orbStyleLabs desired state can toggle before the next hello).
let isfDeclaredFacts = true;
let isfOrbStyleLabsDesired = false;
let isfHelloDeclaredOrbStyleLabs = false;

// Gateway feature offer profile on current connection.
let isfOfferProfile: IsfOfferProfile = 'none';

// Inject span state (0 = closed, 1/2 = active valid span id).
let isfGatewaySpanOpen: 0 | 1 | 2 = 0;
let isfSpanSentOnConn = false;

// Emitted declared-feature / brain_ui state on current connection.
let isfBrainUiOpen = false;
let isfDeclaredFactEmitted = false;

// Additive control send & unoffered-trace tracking (grouped by offer pair).
let isfAnnounceFileSent = false;
let isfPresencePeerSent = false;
let isfUnofferedTraced = false;

// Safety violation detectors.
let isfInvalidSpanSent = false;
let isfSpanSentBeforeReady = false;
let isfGatewaySpanWedged = false;
let isfUndeclaredOrInvalidEventEmitted = false;
let isfUnofferedAdditiveSent = false;
let isfStaleOfferExposed = false;

const isfIsAuthorized = () =>
  isfStage === 'start_session_pending' || isfStage === 'accepted';

const isfCanSendTurnControl = () => isfStage === 'accepted';

const isfOffersAnnounceOrFile = () =>
  isfOfferProfile === 'all' || isfOfferProfile === 'announce_and_file';

const isfOffersPresenceOrPeer = () =>
  isfOfferProfile === 'all' || isfOfferProfile === 'presence_and_peer';

const isfOffersControl = (control: IsfAdditiveControl) =>
  control === 'announce_taken' || control === 'file_fetch'
    ? isfOffersAnnounceOrFile()
    : isfOffersPresenceOrPeer();

const isfClearConnection = () => {
  isfHelloDeclaredOrbStyleLabs = false;
  isfOfferProfile = 'none';
  isfGatewaySpanOpen = 0;
  isfSpanSentOnConn = false;
  isfBrainUiOpen = false;
  isfDeclaredFactEmitted = false;
  isfAnnounceFileSent = false;
  isfPresencePeerSent = false;
  isfUnofferedTraced = false;
};

export const isfToggleDeclaredFacts = () => {
  if (isfStage !== 'closed' || isfConnGen !== 0) return;
  isfDeclaredFacts = !isfDeclaredFacts;
};

export const isfSetOrbStyleLabs = (on: boolean) => {
  isfOrbStyleLabsDesired = on;
};

export const isfConnect = () => {
  if (isfStage !== 'closed' || isfConnGen >= ISF_MAX_CONNS) return;
  isfConnGen += 1;
  isfStage = 'awaiting_hello';
};

export const isfRecvHello = (profile: IsfOfferProfile) => {
  if (isfStage !== 'awaiting_hello') return;
  isfOfferProfile = profile;
  isfHelloDeclaredOrbStyleLabs = isfDeclaredFacts && isfOrbStyleLabsDesired;
  isfUnofferedTraced = false;
  isfStage = 'awaiting_caps';
};

export const isfRecvCapabilitiesAccepted = (awaitReplay: boolean) => {
  if (isfStage !== 'awaiting_caps') return;
  isfStage = awaitReplay ? 'start_session_pending' : 'accepted';
};

export const isfFinishStartSession = (sendThrows: boolean) => {
  if (isfStage !== 'start_session_pending') return;
  if (!sendThrows) isfStage = 'accepted';
};

export const isfMarkInjectSpan = (
  open: boolean,
  spanKind: 'valid1' | 'valid2' | 'invalid',
  sendThrows: boolean,
) => {
  if (spanKind === 'invalid') return;
  if (!isfCanSendTurnControl()) return;
  if (sendThrows) return;
  if (!isfCanSendTurnControl()) isfSpanSentBeforeReady = true;
  isfSpanSentOnConn = true;
  const id: 1 | 2 = spanKind === 'valid1' ? 1 : 2;
  if (open) {
    isfGatewaySpanOpen = id;
  } else if (isfGatewaySpanOpen === id) {
    isfGatewaySpanOpen = 0;
  }
};

export const isfRecvBrainUi = (kind: 'request' | 'answered', validShape: boolean) => {
  if (isfStage === 'closed') return;
  if (!isfIsAuthorized()) {
    isfClearConnection();
    isfStage = 'closed';
    return;
  }
  if (!validShape) return;
  isfBrainUiOpen = kind === 'request';
};

export const isfRecvDeclaredFact = (kind: IsfDeclaredFact, validShape: boolean) => {
  if (isfStage === 'closed') return;
  if (!isfIsAuthorized()) {
    isfClearConnection();
    isfStage = 'closed';
    return;
  }
  if (!isfDeclaredFacts || !validShape) return;
  if (kind === 'direct_verbs' || kind === 'orb_style' || kind === 'brain_context') {
    isfDeclaredFactEmitted = true;
  }
};

export const isfTryAdditiveControl = (control: IsfAdditiveControl, sendThrows: boolean) => {
  if (!isfIsAuthorized()) return;
  if (!isfOffersControl(control)) {
    isfUnofferedTraced = true;
    return;
  }
  if (sendThrows) return;
  if (control === 'announce_taken' || control === 'file_fetch') isfAnnounceFileSent = true;
  else isfPresencePeerSent = true;
};

export const isfQueryOffersControl = (control: IsfAdditiveControl) => {
  if ((isfStage === 'closed' || isfStage === 'awaiting_hello') && isfOffersControl(control)) {
    isfStaleOfferExposed = true;
  }
};

export const isfDisconnect = () => {
  if (isfStage === 'closed') return;
  isfClearConnection();
  isfStage = 'closed';
};

export const invIsfNoInvalidOrEarlyInjectSpan = () =>
  !isfInvalidSpanSent
  && !isfSpanSentBeforeReady
  && !isfGatewaySpanWedged
  && (!isfSpanSentOnConn || isfStage === 'accepted');

export const invIsfGatewaySpanAlwaysClosable = () =>
  isfGatewaySpanOpen === 0 || (isfStage === 'accepted' && isfSpanSentOnConn);

export const invIsfDeclaredFactsAndBrainUiGated = () =>
  !isfUndeclaredOrInvalidEventEmitted
  && (!isfBrainUiOpen || isfIsAuthorized())
  && (!isfDeclaredFactEmitted || (isfIsAuthorized() && isfDeclaredFacts))
  && (!isfHelloDeclaredOrbStyleLabs || isfDeclaredFacts);

export const invIsfAdditiveControlsMatchOffers = () =>
  !isfUnofferedAdditiveSent
  && !isfStaleOfferExposed
  && (!isfAnnounceFileSent || (isfIsAuthorized() && isfOffersAnnounceOrFile()))
  && (!isfPresencePeerSent || (isfIsAuthorized() && isfOffersPresenceOrPeer()));

export const invIsfStartSessionPendingBlocksTurnControls = () =>
  isfStage !== 'start_session_pending' || (!isfSpanSentOnConn && isfGatewaySpanOpen === 0);

export const invIsfCleanAcrossDisconnect = () =>
  (isfStage !== 'closed' && isfStage !== 'awaiting_hello')
  || (
    !isfHelloDeclaredOrbStyleLabs
    && isfOfferProfile === 'none'
    && isfGatewaySpanOpen === 0
    && !isfSpanSentOnConn
    && !isfBrainUiOpen
    && !isfDeclaredFactEmitted
    && !isfAnnounceFileSent
    && !isfPresencePeerSent
    && !isfUnofferedTraced
  );

export const injectSpanAndDeclaredFactsSnapshot = () => ({
  isfStage,
  isfConnGen,
  isfDeclaredFacts,
  isfOrbStyleLabsDesired,
  isfHelloDeclaredOrbStyleLabs,
  isfOfferProfile,
  isfGatewaySpanOpen,
  isfSpanSentOnConn,
  isfBrainUiOpen,
  isfDeclaredFactEmitted,
  isfAnnounceFileSent,
  isfPresencePeerSent,
  isfUnofferedTraced,
});
