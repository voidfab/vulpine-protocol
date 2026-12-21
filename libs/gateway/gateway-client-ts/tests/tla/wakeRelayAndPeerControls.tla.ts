// TLA-ts formal model of feature-gated additive controls (`wake_token`, `wake_relay`,
// `peer_message_send`, `needs_you_answer`) and `web_push_key` admission across reconnects
// and gateway offering changes (`src/index.ts`, `src/offeredControls.ts`, `src/webPush.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/wakeRelayAndPeerControls.tla.ts -noTE

type WrpStage = 'closed' | 'awaiting_hello' | 'awaiting_caps' | 'accepted';
type WrpOfferProfile = 'full' | 'web_push_only' | 'wake_only' | 'peer_and_needs' | 'none';
type WrpWakeTokenState = 'none' | 'registered' | 'cleared';
type WrpAdditiveControl = 'wake_relay' | 'peer_message_send' | 'needs_you_answer';

const WRP_MAX_CONNS = 2;

let wrpStage: WrpStage = 'closed';
let wrpConnGen = 0;
let wrpWebPushDeclared = true;

let wrpHasWebPush = false;
let wrpHasWakeToken = false;
let wrpHasWakeRelay = false;
let wrpHasPeerMessages = false;
let wrpHasNeedsYou = false;

let wrpWakeTokenState: WrpWakeTokenState = 'none';
let wrpWebPushKeySeen = false;
let wrpWakeRelaySent = false;
let wrpPeerMsgSent = false;
let wrpNeedsYouSent = false;

let wrpTracedWakeToken = false;
let wrpTracedWakeRelay = false;
let wrpTracedPeerMsg = false;
let wrpTracedNeedsYou = false;

// Safety violation detectors.
let wrpSentUnoffered = false;
let wrpSentBeforeAccepted = false;
let wrpSentInvalidEndpoint = false;
let wrpStaleOfferExposed = false;
let wrpDuplicateUnofferedTrace = false;
let wrpUndecOrInvalidKeyEmitted = false;

const wrpClearConnection = () => {
  wrpHasWebPush = false;
  wrpHasWakeToken = false;
  wrpHasWakeRelay = false;
  wrpHasPeerMessages = false;
  wrpHasNeedsYou = false;
  wrpWakeTokenState = 'none';
  wrpWebPushKeySeen = false;
  wrpWakeRelaySent = false;
  wrpPeerMsgSent = false;
  wrpNeedsYouSent = false;
  wrpTracedWakeToken = false;
  wrpTracedWakeRelay = false;
  wrpTracedPeerMsg = false;
  wrpTracedNeedsYou = false;
};

export const wrpToggleWebPushDeclared = () => {
  if (wrpStage !== 'closed' || wrpConnGen !== 0) return;
  wrpWebPushDeclared = !wrpWebPushDeclared;
};

export const wrpConnect = () => {
  if (wrpStage !== 'closed' || wrpConnGen >= WRP_MAX_CONNS) return;
  wrpConnGen += 1;
  wrpStage = 'awaiting_hello';
};

export const wrpRecvHello = (profile: WrpOfferProfile) => {
  if (wrpStage !== 'awaiting_hello') return;
  wrpHasWebPush = profile === 'full' || profile === 'web_push_only';
  wrpHasWakeToken = profile === 'full' || profile === 'wake_only';
  wrpHasWakeRelay = profile === 'full' || profile === 'wake_only';
  wrpHasPeerMessages = profile === 'full' || profile === 'peer_and_needs';
  wrpHasNeedsYou = profile === 'full' || profile === 'peer_and_needs';
  wrpTracedWakeToken = false;
  wrpTracedWakeRelay = false;
  wrpTracedPeerMsg = false;
  wrpTracedNeedsYou = false;
  wrpStage = 'awaiting_caps';
};

export const wrpRecvCapabilitiesAccepted = () => {
  if (wrpStage !== 'awaiting_caps') return;
  wrpStage = 'accepted';
};

export const wrpRecvWebPushKey = (validKey: boolean) => {
  if (wrpStage === 'closed') return;
  if (wrpStage !== 'accepted') {
    wrpClearConnection();
    wrpStage = 'closed';
    return;
  }
  if (!wrpWebPushDeclared || !validKey) return;
  wrpWebPushKeySeen = true;
};

export const wrpRegisterWebPush = (
  endpointKind: 'valid' | 'invalid' | 'null',
  sendThrows: boolean,
) => {
  if (!wrpWebPushDeclared || !wrpHasWebPush) return;
  if (endpointKind === 'invalid') return;
  if (wrpStage !== 'accepted') return;
  if (!wrpHasWakeToken) {
    if (!wrpTracedWakeToken) wrpTracedWakeToken = true;
    return;
  }
  if (sendThrows) return;
  if (!wrpHasWakeToken) wrpSentUnoffered = true;
  if (wrpStage !== 'accepted') wrpSentBeforeAccepted = true;
  wrpWakeTokenState = endpointKind === 'valid' ? 'registered' : 'cleared';
};

export const wrpTryAdditiveControl = (control: WrpAdditiveControl, sendThrows: boolean) => {
  if (wrpStage !== 'accepted') return;
  const offered = control === 'wake_relay'
    ? wrpHasWakeRelay
    : (control === 'peer_message_send' ? wrpHasPeerMessages : wrpHasNeedsYou);
  if (!offered) {
    if (control === 'wake_relay' && !wrpTracedWakeRelay) wrpTracedWakeRelay = true;
    else if (control === 'peer_message_send' && !wrpTracedPeerMsg) wrpTracedPeerMsg = true;
    else if (control === 'needs_you_answer' && !wrpTracedNeedsYou) wrpTracedNeedsYou = true;
    return;
  }
  if (sendThrows) return;
  if (control === 'wake_relay') wrpWakeRelaySent = true;
  else if (control === 'peer_message_send') wrpPeerMsgSent = true;
  else wrpNeedsYouSent = true;
};

export const wrpQueryOffersControl = (control: WrpAdditiveControl | 'wake_token') => {
  const offered = control === 'wake_token'
    ? wrpHasWakeToken
    : (control === 'wake_relay'
      ? wrpHasWakeRelay
      : (control === 'peer_message_send' ? wrpHasPeerMessages : wrpHasNeedsYou));
  if ((wrpStage === 'closed' || wrpStage === 'awaiting_hello') && offered) {
    wrpStaleOfferExposed = true;
  }
};

export const wrpDisconnect = () => {
  if (wrpStage === 'closed') return;
  wrpClearConnection();
  wrpStage = 'closed';
};

export const invWrpNoUnofferedOrPreAcceptedSend = () =>
  !wrpSentUnoffered && !wrpSentBeforeAccepted && !wrpSentInvalidEndpoint;

export const invWrpWakeTokenRequiresFullGate = () =>
  wrpWakeTokenState === 'none'
  || (wrpStage === 'accepted' && wrpWebPushDeclared && wrpHasWebPush && wrpHasWakeToken);

export const invWrpAdditiveControlsMatchOffers = () =>
  (!wrpWakeRelaySent || (wrpStage === 'accepted' && wrpHasWakeRelay))
  && (!wrpPeerMsgSent || (wrpStage === 'accepted' && wrpHasPeerMessages))
  && (!wrpNeedsYouSent || (wrpStage === 'accepted' && wrpHasNeedsYou));

export const invWrpWebPushKeyGated = () =>
  !wrpUndecOrInvalidKeyEmitted
  && (!wrpWebPushKeySeen || (wrpStage === 'accepted' && wrpWebPushDeclared));

export const invWrpCleanOffersAndTracesAcrossDisconnect = () =>
  !wrpStaleOfferExposed
  && !wrpDuplicateUnofferedTrace
  && (
    (wrpStage !== 'closed' && wrpStage !== 'awaiting_hello')
    || (
      !wrpHasWebPush
      && !wrpHasWakeToken
      && !wrpHasWakeRelay
      && !wrpHasPeerMessages
      && !wrpHasNeedsYou
      && !wrpTracedWakeToken
      && !wrpTracedWakeRelay
      && !wrpTracedPeerMsg
      && !wrpTracedNeedsYou
      && wrpWakeTokenState === 'none'
      && !wrpWakeRelaySent
      && !wrpPeerMsgSent
      && !wrpNeedsYouSent
      && !wrpWebPushKeySeen
    )
  );

export const wakeRelayAndPeerControlsSnapshot = () => ({
  wrpStage,
  wrpConnGen,
  wrpWebPushDeclared,
  wrpHasWebPush,
  wrpHasWakeToken,
  wrpHasWakeRelay,
  wrpHasPeerMessages,
  wrpHasNeedsYou,
  wrpWakeTokenState,
  wrpWebPushKeySeen,
  wrpWakeRelaySent,
  wrpPeerMsgSent,
  wrpNeedsYouSent,
  wrpTracedWakeToken,
  wrpTracedWakeRelay,
  wrpTracedPeerMsg,
  wrpTracedNeedsYou,
});
