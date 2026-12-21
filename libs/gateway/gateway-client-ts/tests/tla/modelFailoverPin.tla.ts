// TLA-ts formal model of VoiceGatewayClient model failover pin state
// (`model`, `pinBeforeSuccessor`, `unpinnedModel`) across initial/successor
// session_started, models_available, sticky vs non-sticky model_changed,
// switchModel, session_ended, and reconnects (`src/index.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/modelFailoverPin.tla.ts -noTE

type MfModel = 'none' | 'luna' | 'sonnet' | 'grok';
type MfActiveModel = 'luna' | 'sonnet' | 'grok';
type MfPendingKind = 'none' | 'failover' | 'sticky';

let mfConnected = false;
let mfSessionActive = false;
let mfHasConnectedOnce = false;

let mfPin: MfModel = 'none';
let mfLiveModel: MfModel = 'none';
let mfPinBeforePrior: MfModel = 'none';
let mfPinBeforeModel: MfModel = 'none';
let mfPinBeforeIsSuccessor = false;
let mfUnpinned: MfModel = 'none';

// Specification ghost variables tracking the authoritative pin and in-flight session_started -> model_changed pair.
let mfTruePin: MfModel = 'none';
let mfPendingKind: MfPendingKind = 'none';
let mfPendingModel: MfModel = 'none';

// Safety violation detectors.
let mfPinnedFailoverOnReconnect = false;
let mfStickyDidNotSupersede = false;
let mfStalePriorCorruptedPin = false;
let mfSwitchMutatedPinEarly = false;

const mfResetFailoverTracking = () => {
  if (mfPinBeforeModel !== 'none' && mfPinBeforeIsSuccessor && mfPin === mfPinBeforeModel) {
    mfPin = mfPinBeforePrior;
  }
  mfPinBeforePrior = 'none';
  mfPinBeforeModel = 'none';
  mfPinBeforeIsSuccessor = false;
  mfUnpinned = 'none';
  mfPendingKind = 'none';
  mfPendingModel = 'none';
};

export const mfInitExplicitPin = (m: MfActiveModel) => {
  if (mfHasConnectedOnce || mfConnected || mfPin !== 'none') return;
  mfPin = m;
  mfTruePin = m;
};

export const mfConnectAndStartSession = () => {
  if (mfConnected) return;
  mfConnected = true;
  mfHasConnectedOnce = true;
  mfSessionActive = false;
  mfLiveModel = 'none';
  // start_session sends mfPin; verify it equals the authoritative pin (never a failover model).
  if (mfPin !== mfTruePin) mfPinnedFailoverOnReconnect = true;
};

export const mfRecvSessionStarted = (m: MfActiveModel, isFailoverPair: boolean) => {
  if (!mfConnected) return;
  if (mfPendingKind !== 'none') return;
  const successor = mfSessionActive;
  // A successor session_started with a different model begins either a failover pair or a sticky switch pair.
  if (successor && !isFailoverPair && m !== mfPin && m !== mfUnpinned) {
    mfPendingKind = 'sticky';
    mfPendingModel = m;
  } else if (isFailoverPair) {
    mfPendingKind = 'failover';
    mfPendingModel = m;
  }
  mfSessionActive = true;
  mfLiveModel = m;

  mfPinBeforePrior = 'none';
  mfPinBeforeModel = 'none';
  mfPinBeforeIsSuccessor = false;
  if (m !== mfUnpinned && m !== mfPin) {
    mfPinBeforePrior = mfPin;
    mfPinBeforeModel = m;
    mfPinBeforeIsSuccessor = successor;
    mfPin = m;
  }

  // Only a non-failover initial session_started immediately establishes the baseline pin.
  if (!successor && !isFailoverPair && m !== mfUnpinned) {
    mfTruePin = m;
  }
};

export const mfRecvModelsAvailable = (m: MfActiveModel) => {
  if (!mfConnected || !mfSessionActive) return;
  if (mfPendingKind !== 'none' && m !== mfPendingModel) return;
  if (m !== mfUnpinned) {
    if (mfPinBeforeModel !== 'none' && m !== mfPinBeforeModel) {
      mfPinBeforePrior = 'none';
      mfPinBeforeModel = 'none';
      mfPinBeforeIsSuccessor = false;
    }
    mfPin = m;
    if (mfPendingKind === 'none') {
      mfTruePin = m;
    }
  }
};

export const mfRecvModelChanged = (m: MfActiveModel, sticky: boolean) => {
  if (!mfConnected || !mfSessionActive) return;
  if (mfPendingKind === 'failover' && (sticky || m !== mfPendingModel)) return;
  if (mfPendingKind === 'sticky' && (!sticky || m !== mfPendingModel)) return;
  if (!sticky && mfPendingKind === 'none' && m === mfPin && mfUnpinned === 'none') return;

  mfLiveModel = m;
  mfPendingKind = 'none';
  mfPendingModel = 'none';

  if (sticky) {
    mfPin = m;
    mfUnpinned = 'none';
    mfPinBeforePrior = 'none';
    mfPinBeforeModel = 'none';
    mfPinBeforeIsSuccessor = false;
    mfTruePin = m;
    if (mfPin !== m || mfUnpinned !== 'none') mfStickyDidNotSupersede = true;
    return;
  }

  if (mfPinBeforeModel !== 'none' && mfPinBeforeModel === m) {
    mfPin = mfPinBeforePrior;
  }
  mfUnpinned = m === mfPin ? 'none' : m;
  mfPinBeforePrior = 'none';
  mfPinBeforeModel = 'none';
  mfPinBeforeIsSuccessor = false;
  if (mfPin !== mfTruePin) mfStalePriorCorruptedPin = true;
};

export const mfSwitchModel = (m: MfActiveModel) => {
  if (!mfConnected) return;
  const before = mfPin;
  if (m === 'none' || mfPin !== before) mfSwitchMutatedPinEarly = true;
};

export const mfSessionEnded = () => {
  if (!mfConnected || !mfSessionActive) return;
  mfSessionActive = false;
  mfLiveModel = 'none';
  if (mfPendingKind === 'failover' && !mfPinBeforeIsSuccessor && mfPinBeforeModel === mfPendingModel) {
    mfTruePin = mfPin;
  }
  mfResetFailoverTracking();
};

export const mfDisconnect = () => {
  if (!mfConnected) return;
  mfConnected = false;
  mfSessionActive = false;
  mfLiveModel = 'none';
  if (mfPendingKind === 'failover' && !mfPinBeforeIsSuccessor && mfPinBeforeModel === mfPendingModel) {
    mfTruePin = mfPin;
  }
  mfResetFailoverTracking();
};

export const modelFailoverPinSnapshot = () => ({
  mfConnected,
  mfSessionActive,
  mfPin,
  mfLiveModel,
  mfPinBeforePrior,
  mfPinBeforeModel,
  mfPinBeforeIsSuccessor,
  mfUnpinned,
  mfTruePin,
  mfPendingKind,
  mfPendingModel,
  mfPinnedFailoverOnReconnect,
  mfStickyDidNotSupersede,
  mfStalePriorCorruptedPin,
  mfSwitchMutatedPinEarly,
});

export const invMfNoFailoverPinnedOnReconnect = () => !mfPinnedFailoverOnReconnect;

export const invMfStickySupersedesFailover = () => !mfStickyDidNotSupersede;

export const invMfNoStalePriorCorruption = () =>
  !mfStalePriorCorruptedPin && !mfSwitchMutatedPinEarly;

export const invMfCleanFailoverStateWhenDisconnected = () =>
  mfConnected || (!mfSessionActive && mfPinBeforeModel === 'none' && mfUnpinned === 'none');

export const invMfUnpinnedNeverEqualsPin = () =>
  mfUnpinned === 'none' || mfUnpinned !== mfPin;

export const invMfPinMatchesTruePinWhenSettled = () =>
  mfPendingKind !== 'none' || mfPin === mfTruePin;
