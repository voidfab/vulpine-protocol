// TLA-ts formal model of presentation render receipts (`render`, `malformedRenderReceipt`,
// `sendRenderReceipt`), `chip`/`tapChip`, declared-feature events (`announce_cue`,
// `panel_control`, `laughter`), and `redeclareAvatarVocabulary` send-failure retry
// convergence (`src/index.ts`, `src/presentation/renderFrame.ts`, `src/presentation/chipTap.ts`,
// `src/announceCue.ts`, `src/panelControl.ts`, `src/laughterCue.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/presentationAndRenderReceipts.tla.ts -noTE

type PrrStage =
  | 'closed'
  | 'awaiting_hello'
  | 'awaiting_caps'
  | 'start_session_pending'
  | 'accepted';
type PrrOfferProfile = 'all' | 'render_only' | 'chip_only' | 'avatar_only' | 'none';
type PrrVocab = 1 | 2;
type PrrManualReceipt = 'none' | 'drawn' | 'refused';

const PRR_MAX_CONNS = 2;

let prrStage: PrrStage = 'closed';
let prrConnGen = 0;

// Client-side declarations (immutable once first connection begins).
let prrDeclaredFeatures = true;

// Gateway feature offers on current connection.
let prrOffersRenderReceipt = false;
let prrOffersChipTap = false;
let prrOffersAvatarRedeclare = false;

// Presentation and declared-feature runtime state.
let prrRenderEmitted = false;
let prrManualReceiptSent: PrrManualReceipt = 'none';
let prrAutoDropReceiptSent = false;
let prrRenderReceiptTraced = false;
let prrChipTapSent = false;
let prrAnnounceCueEmitted = false;
let prrPanelControlEmitted = false;
let prrLaughterEmitted = false;

// Avatar vocabulary local vs sent-to-gateway tracking.
let prrLocalVocab: PrrVocab = 1;
let prrSentVocab: 0 | 1 | 2 = 0;
let prrVocabRetryPending = false;

// Safety violation detectors.
let prrUnofferedControlSent = false;
let prrFalseReceiptTrace = false;
let prrUndeclaredOrInvalidEventEmitted = false;
let prrRetryPoisoned = false;
let prrMalformedControlSent = false;
let prrTapBeforeReady = false;

const prrIsAuthorized = () =>
  prrStage === 'start_session_pending' || prrStage === 'accepted';

const prrCanSendTurnControl = () => prrStage === 'accepted';

const prrClearConnection = () => {
  prrOffersRenderReceipt = false;
  prrOffersChipTap = false;
  prrOffersAvatarRedeclare = false;
  prrRenderEmitted = false;
  prrManualReceiptSent = 'none';
  prrAutoDropReceiptSent = false;
  prrRenderReceiptTraced = false;
  prrChipTapSent = false;
  prrAnnounceCueEmitted = false;
  prrPanelControlEmitted = false;
  prrLaughterEmitted = false;
  prrSentVocab = 0;
  prrVocabRetryPending = false;
};

export const prrToggleDeclaredFeatures = () => {
  if (prrStage !== 'closed' || prrConnGen !== 0) return;
  prrDeclaredFeatures = !prrDeclaredFeatures;
};

export const prrConnect = () => {
  if (prrStage !== 'closed' || prrConnGen >= PRR_MAX_CONNS) return;
  prrConnGen += 1;
  prrStage = 'awaiting_hello';
};

export const prrRecvHello = (profile: PrrOfferProfile, helloSendThrows: boolean) => {
  if (prrStage !== 'awaiting_hello') return;
  prrOffersRenderReceipt = profile === 'all' || profile === 'render_only';
  prrOffersChipTap = profile === 'all' || profile === 'chip_only';
  prrOffersAvatarRedeclare = profile === 'all' || profile === 'avatar_only';
  prrStage = 'awaiting_caps';
  if (!helloSendThrows) {
    prrSentVocab = prrLocalVocab;
    prrVocabRetryPending = false;
  } else {
    prrSentVocab = 0;
  }
};

export const prrRecvCapabilitiesAccepted = (awaitReplay: boolean, flushThrows: boolean) => {
  if (prrStage !== 'awaiting_caps') return;
  prrStage = awaitReplay ? 'start_session_pending' : 'accepted';
  // flushPendingReports -> flushAvatarVocabulary if local changed between hello and accepted.
  if (prrOffersAvatarRedeclare && prrSentVocab !== prrLocalVocab && !flushThrows) {
    prrSentVocab = prrLocalVocab;
    prrVocabRetryPending = false;
  }
};

export const prrFinishStartSession = (sendThrows: boolean) => {
  if (prrStage !== 'start_session_pending') return;
  if (!sendThrows) prrStage = 'accepted';
};

export const prrRecvRender = (
  envelopeValid: boolean,
  hasUsableRenderId: boolean,
  sendThrows: boolean,
) => {
  if (prrStage === 'closed') return;
  if (!prrIsAuthorized()) {
    prrClearConnection();
    prrStage = 'closed';
    return;
  }
  if (envelopeValid) {
    prrRenderEmitted = true;
    return;
  }
  if (!hasUsableRenderId || !prrOffersRenderReceipt || sendThrows) return;
  prrAutoDropReceiptSent = true;
};

export const prrSendRenderReceipt = (
  outcome: 'drawn' | 'refused' | 'invalid',
  sendThrows: boolean,
) => {
  if (outcome === 'invalid' || !prrIsAuthorized()) return;
  if (!prrOffersRenderReceipt || sendThrows) return;
  prrManualReceiptSent = outcome;
  prrRenderReceiptTraced = true;
};

export const prrTapChip = (validInput: boolean, sendThrows: boolean) => {
  if (!validInput || !prrDeclaredFeatures || !prrCanSendTurnControl() || !prrOffersChipTap) return;
  if (sendThrows) return;
  if (!prrCanSendTurnControl()) prrTapBeforeReady = true;
  if (!prrOffersChipTap) prrUnofferedControlSent = true;
  prrChipTapSent = true;
};

export const prrRecvDeclaredFeatureEvent = (
  kind: 'announce_cue' | 'panel_control' | 'laughter',
  validShape: boolean,
) => {
  if (prrStage === 'closed') return;
  if (!prrIsAuthorized()) {
    prrClearConnection();
    prrStage = 'closed';
    return;
  }
  if (!validShape || !prrDeclaredFeatures) return;
  if (kind === 'announce_cue') prrAnnounceCueEmitted = true;
  else if (kind === 'panel_control') prrPanelControlEmitted = true;
  else prrLaughterEmitted = true;
};

export const prrRedeclareAvatarVocab = (
  target: PrrVocab,
  validShape: boolean,
  sendThrows: boolean,
) => {
  if (!validShape) return;
  const changedLocal = target !== prrLocalVocab;
  const authorized = prrIsAuthorized();
  if (!changedLocal && (!authorized || prrSentVocab === target)) {
    if (authorized && prrOffersAvatarRedeclare && prrSentVocab !== target) {
      prrRetryPoisoned = true;
    }
    return;
  }
  prrLocalVocab = target;
  if (!authorized) return;
  if (prrSentVocab === target) {
    prrVocabRetryPending = false;
    return;
  }
  if (!prrOffersAvatarRedeclare || sendThrows) {
    prrVocabRetryPending = true;
    return;
  }
  prrSentVocab = target;
  prrVocabRetryPending = false;
};

export const prrDisconnect = () => {
  if (prrStage === 'closed') return;
  prrClearConnection();
  prrStage = 'closed';
};

export const invPrrNoUnofferedOrMalformedControls = () =>
  !prrUnofferedControlSent && !prrMalformedControlSent && !prrTapBeforeReady;

export const invPrrRenderReceiptTraceAndOfferCoherent = () =>
  !prrFalseReceiptTrace
  && (prrManualReceiptSent === 'none' || (prrIsAuthorized() && prrOffersRenderReceipt))
  && (!prrAutoDropReceiptSent || (prrIsAuthorized() && prrOffersRenderReceipt))
  && (!prrRenderReceiptTraced || prrManualReceiptSent !== 'none');

export const invPrrChipTapRequiresDeclaredOfferAndReady = () =>
  !prrChipTapSent || (prrCanSendTurnControl() && prrDeclaredFeatures && prrOffersChipTap);

export const invPrrDeclaredFeatureEventsGated = () =>
  !prrUndeclaredOrInvalidEventEmitted
  && ((!prrAnnounceCueEmitted && !prrPanelControlEmitted && !prrLaughterEmitted)
    || (prrIsAuthorized() && prrDeclaredFeatures));

export const invPrrAvatarVocabRetryNeverPoisoned = () =>
  !prrRetryPoisoned
  && ((prrStage !== 'closed' && prrStage !== 'awaiting_hello') || (prrSentVocab === 0 && !prrVocabRetryPending))
  && (!prrVocabRetryPending || prrSentVocab !== prrLocalVocab);

export const invPrrCleanAcrossDisconnect = () =>
  (prrStage !== 'closed' && prrStage !== 'awaiting_hello')
  || (
    !prrOffersRenderReceipt
    && !prrOffersChipTap
    && !prrOffersAvatarRedeclare
    && !prrRenderEmitted
    && prrManualReceiptSent === 'none'
    && !prrAutoDropReceiptSent
    && !prrRenderReceiptTraced
    && !prrChipTapSent
    && !prrAnnounceCueEmitted
    && !prrPanelControlEmitted
    && !prrLaughterEmitted
    && prrSentVocab === 0
    && !prrVocabRetryPending
  );

export const presentationAndRenderReceiptsSnapshot = () => ({
  prrStage,
  prrConnGen,
  prrDeclaredFeatures,
  prrOffersRenderReceipt,
  prrOffersChipTap,
  prrOffersAvatarRedeclare,
  prrRenderEmitted,
  prrManualReceiptSent,
  prrAutoDropReceiptSent,
  prrRenderReceiptTraced,
  prrChipTapSent,
  prrAnnounceCueEmitted,
  prrPanelControlEmitted,
  prrLaughterEmitted,
  prrLocalVocab,
  prrSentVocab,
  prrVocabRetryPending,
});
