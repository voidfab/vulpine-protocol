// TLA-ts formal model of VoiceGatewayClient listSessionsPending FIFO correlation
// and profileSelectionPending rollback across switchPersona, route-race failure,
// owner_busy retries, CLOSING replacement, and disconnect (`src/index.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/profileAndSessionList.tla.ts -noTE

type PsPhase = 'idle' | 'racing' | 'dialing' | 'bound' | 'closing_stale' | 'owner_hold';
type PsProfile = 'pA' | 'pB';
type PsAskId = 'none' | 'r1' | 'r2' | 'bare';
type PsActiveAskId = 'r1' | 'r2' | 'bare';
type PsEchoedId = 'none' | 'r1' | 'r2';

let psPhase: PsPhase = 'idle';
let psConnId = 0;
let psOffersEcho = false;
let psReconnectPending = false;

let psConfirmed: PsProfile = 'pA';
let psRequested: PsProfile = 'pA';
let psProfilePending = false;
let psPendingEmitted = false;

// Bounded 2-slot FIFO modeling listSessionsPending (production cap: MAX_LIST_SESSIONS_PENDING = 16).
let psAskLen = 0;
let psAsk0Id: PsAskId = 'none';
let psAsk0Echoed = false;
let psAsk0Conn = 0;
let psAsk1Id: PsAskId = 'none';
let psAsk1Echoed = false;
let psAsk1Conn = 0;

// Safety violation detectors.
let psLeakedAskAcrossConn = false;
let psWrongAskerMatched = false;
let psResurrectedAfterDisconnect = false;
let psLostPendingOnOwnerBusy = false;

const psClearAsks = () => {
  psAskLen = 0;
  psAsk0Id = 'none';
  psAsk0Echoed = false;
  psAsk0Conn = 0;
  psAsk1Id = 'none';
  psAsk1Echoed = false;
  psAsk1Conn = 0;
};

const psRejectPendingProfile = (): boolean => {
  if (!psProfilePending) return false;
  psRequested = psConfirmed;
  psProfilePending = false;
  psPendingEmitted = false;
  return true;
};

const psNextConnId = () => {
  psConnId = psConnId === 2 ? 1 : psConnId + 1;
};

export const psDial = (useRace: boolean, ctorThrows: boolean) => {
  if (psPhase !== 'idle' && psPhase !== 'closing_stale') return;
  const replacingStale = psPhase === 'closing_stale';
  if (replacingStale) psRejectPendingProfile();
  psClearAsks();
  psReconnectPending = false;
  psNextConnId();
  if (useRace && ctorThrows) {
    psRejectPendingProfile();
    psPhase = 'idle';
    return;
  }
  psPhase = useRace ? 'racing' : 'dialing';
};

export const psBind = (offersEcho: boolean) => {
  if (psPhase !== 'racing' && psPhase !== 'dialing') return;
  psPhase = 'bound';
  psOffersEcho = offersEcho;
};

export const psSwitchPersona = (target: PsProfile, useRace: boolean) => {
  if (psPhase !== 'bound') return;
  psRequested = target;
  psProfilePending = true;
  psPendingEmitted = true;
  psClearAsks();
  psReconnectPending = false;
  psNextConnId();
  psPhase = useRace ? 'racing' : 'dialing';
};

export const psVoiceProfilesAvailable = () => {
  if (psPhase !== 'bound') return;
  psConfirmed = psRequested;
  psProfilePending = false;
  psPendingEmitted = false;
};

export const psOwnerBusyRetry = () => {
  if (psPhase !== 'dialing' && psPhase !== 'bound') return;
  const wasPending = psProfilePending;
  psClearAsks();
  psPhase = 'idle';
  psReconnectPending = true;
  if (wasPending && !psProfilePending) psLostPendingOnOwnerBusy = true;
};

export const psReconnectTimerFire = (useRace: boolean) => {
  if (psPhase !== 'idle' || !psReconnectPending) return;
  psReconnectPending = false;
  psClearAsks();
  psNextConnId();
  psPhase = useRace ? 'racing' : 'dialing';
};

export const psRouteRaceFail = () => {
  if (psPhase !== 'racing') return;
  psRejectPendingProfile();
  psClearAsks();
  psPhase = 'idle';
  psReconnectPending = true;
};

export const psNonOwnerError = (reentrantDisconnect: boolean, useRace: boolean) => {
  if (psPhase !== 'bound') return;
  const rejected = psRejectPendingProfile();
  if (reentrantDisconnect) {
    psClearAsks();
    psReconnectPending = false;
    psPhase = 'idle';
    // Re-entrant disconnect inside error listener must NOT be resurrected by restartSession().
    return;
  }
  if (rejected) {
    psClearAsks();
    psReconnectPending = false;
    psNextConnId();
    psPhase = useRace ? 'racing' : 'dialing';
  }
};

export const psOwnerFatalHold = () => {
  if (psPhase !== 'dialing' && psPhase !== 'bound') return;
  psRejectPendingProfile();
  psClearAsks();
  psReconnectPending = false;
  psPhase = 'owner_hold';
};

export const psDisconnect = () => {
  if (psPhase === 'owner_hold') return;
  psRejectPendingProfile();
  psClearAsks();
  psReconnectPending = false;
  psPhase = 'idle';
};

export const psEnterClosingStale = () => {
  if (psPhase !== 'bound') return;
  psPhase = 'closing_stale';
};

export const psListSessions = (askId: PsActiveAskId) => {
  if (psPhase !== 'bound') return;
  const echoed = askId !== 'bare' && psOffersEcho;
  if (psAskLen === 0) {
    psAsk0Id = askId;
    psAsk0Echoed = echoed;
    psAsk0Conn = psConnId;
    psAskLen = 1;
    return;
  }
  if (psAskLen === 1) {
    psAsk1Id = askId;
    psAsk1Echoed = echoed;
    psAsk1Conn = psConnId;
    psAskLen = 2;
    return;
  }
  // Bounded FIFO eviction of oldest pending ask.
  psAsk0Id = psAsk1Id;
  psAsk0Echoed = psAsk1Echoed;
  psAsk0Conn = psAsk1Conn;
  psAsk1Id = askId;
  psAsk1Echoed = echoed;
  psAsk1Conn = psConnId;
};

export const psRecvListAnswer = (echoedId: PsEchoedId, isRefusal: boolean) => {
  if (psPhase !== 'bound') return;
  if (isRefusal && psAskLen === 0) return;

  let matchIdx = -1;
  if (echoedId !== 'none') {
    if (psAskLen >= 1 && psAsk0Echoed && psAsk0Id === echoedId) matchIdx = 0;
    else if (psAskLen >= 2 && psAsk1Echoed && psAsk1Id === echoedId) matchIdx = 1;
  } else {
    if (psAskLen >= 1 && !psAsk0Echoed) matchIdx = 0;
    else if (psAskLen >= 2 && !psAsk1Echoed) matchIdx = 1;
  }
  if (matchIdx < 0) return;

  const matchedConn = matchIdx === 0 ? psAsk0Conn : psAsk1Conn;
  const matchedEchoed = matchIdx === 0 ? psAsk0Echoed : psAsk1Echoed;
  if (matchedConn !== psConnId) psLeakedAskAcrossConn = true;
  if ((echoedId !== 'none') !== matchedEchoed) psWrongAskerMatched = true;

  if (matchIdx === 0) {
    if (psAskLen === 2) {
      psAsk0Id = psAsk1Id;
      psAsk0Echoed = psAsk1Echoed;
      psAsk0Conn = psAsk1Conn;
      psAsk1Id = 'none';
      psAsk1Echoed = false;
      psAsk1Conn = 0;
      psAskLen = 1;
    } else {
      psClearAsks();
    }
  } else {
    psAsk1Id = 'none';
    psAsk1Echoed = false;
    psAsk1Conn = 0;
    psAskLen = 1;
  }
};

export const profileAndSessionListSnapshot = () => ({
  psPhase,
  psConnId,
  psOffersEcho,
  psReconnectPending,
  psConfirmed,
  psRequested,
  psProfilePending,
  psPendingEmitted,
  psAskLen,
  psAsk0Id,
  psAsk0Echoed,
  psAsk1Id,
  psAsk1Echoed,
  psLeakedAskAcrossConn,
  psWrongAskerMatched,
  psResurrectedAfterDisconnect,
  psLostPendingOnOwnerBusy,
});

export const invPsUiPendingMatchesState = () => psProfilePending === psPendingEmitted;

export const invPsConfirmedMatchesWhenNotPending = () =>
  psProfilePending || psRequested === psConfirmed;

export const invPsNoPendingLeakWhenIdleOrHeld = () =>
  (psPhase !== 'idle' || psReconnectPending || !psProfilePending)
  && (psPhase !== 'owner_hold' || !psProfilePending);

export const invPsNoPendingAsksWhenDisconnected = () =>
  psPhase === 'bound' || psPhase === 'closing_stale' || psAskLen === 0;

export const invPsAskQueueBoundedAndCoherent = () =>
  psAskLen >= 0
  && psAskLen <= 2
  && (psAskLen !== 0 || (psAsk0Id === 'none' && psAsk1Id === 'none'))
  && (psAskLen !== 1 || (psAsk0Id !== 'none' && psAsk1Id === 'none'))
  && (psAskLen !== 2 || (psAsk0Id !== 'none' && psAsk1Id !== 'none'));

export const invPsNoCrossConnAskLeakOrWrongMatch = () =>
  !psLeakedAskAcrossConn
  && !psWrongAskerMatched
  && !psResurrectedAfterDisconnect
  && !psLostPendingOnOwnerBusy;
