// TLA-ts formal model of Reach Door multi-transport dial staggering, remembered-way fallback,
// cancellation races, and 16-bit RFC 1982 ReplyFence epoch wraparound
// (`src/reach/door.ts`, `src/reach/doorWire.ts`, `src/reach/doorRemember.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/reachDoorRacing.tla.ts -noTE

type DialPhase = 'idle' | 'alone' | 'racing' | 'open' | 'failed';
type Way = 'none' | 'wt_home' | 'rtc_home' | 'wt_relay';
type ConcreteWay = 'wt_home' | 'rtc_home' | 'wt_relay';
type TransportState = 'idle' | 'dialing' | 'open' | 'closed' | 'failed';
type DatagramKind = 'current' | 'stale' | 'antipode';

// Mod-8 RFC 1982 serial space (half-space = 4) is algebraically isomorphic to 16-bit 0x10000 / 0x8000;
// starting at epoch 6 exercises wraparound 6 -> 7 -> 0 -> 1 and antipode (fence + 4) % 8.
const EPOCH_MOD = 8;
const EPOCH_HALF = 4;
const INITIAL_EPOCH = 6;
const MAX_EPOCH_STEPS = 3;

let dialPhase: DialPhase = 'idle';
let rememberedWay: Way = 'none';
let skippedWay: Way = 'none';
let winnerWay: Way = 'none';

let wtHome: TransportState = 'idle';
let rtcHome: TransportState = 'idle';
let wtRelay: TransportState = 'idle';

let dialCountWtHome = 0;
let dialCountRtcHome = 0;
let dialCountWtRelay = 0;

let aloneTimerArmed = false;
let lateAlonePending = false;
let rtcStaggerArmed = false;
let relayStaggerArmed = false;
let raceAborted = false;
let leakedTransports = 0;

let serverEpoch = INITIAL_EPOCH;
let controlEpoch = INITIAL_EPOCH;
let fenceEpoch = INITIAL_EPOCH;
let epochSteps = 0;
let pendingControlAdvances = 0;
let admittedStale = false;
let droppedCurrentTurn = false;
let staleDrops = 0;

const epochAfterMod = (a: number, b: number): boolean => {
  if (a === b) return false;
  const diff = (a - b + EPOCH_MOD) % EPOCH_MOD;
  return diff < EPOCH_HALF;
};

const getWay = (way: ConcreteWay): TransportState => {
  if (way === 'wt_home') return wtHome;
  if (way === 'rtc_home') return rtcHome;
  return wtRelay;
};

const setWay = (way: ConcreteWay, state: TransportState) => {
  if (way === 'wt_home') wtHome = state;
  else if (way === 'rtc_home') rtcHome = state;
  else wtRelay = state;
};

const bumpDialCount = (way: ConcreteWay) => {
  if (way === 'wt_home' && dialCountWtHome < 2) dialCountWtHome += 1;
  else if (way === 'rtc_home' && dialCountRtcHome < 2) dialCountRtcHome += 1;
  else if (way === 'wt_relay' && dialCountWtRelay < 2) dialCountWtRelay += 1;
};

const resetDialAttempt = () => {
  wtHome = 'idle';
  rtcHome = 'idle';
  wtRelay = 'idle';
  dialCountWtHome = 0;
  dialCountRtcHome = 0;
  dialCountWtRelay = 0;
  skippedWay = 'none';
  winnerWay = 'none';
  aloneTimerArmed = false;
  lateAlonePending = false;
  rtcStaggerArmed = false;
  relayStaggerArmed = false;
  raceAborted = false;
};

const resetEpochState = () => {
  serverEpoch = INITIAL_EPOCH;
  controlEpoch = INITIAL_EPOCH;
  fenceEpoch = INITIAL_EPOCH;
  epochSteps = 0;
  pendingControlAdvances = 0;
  admittedStale = false;
  droppedCurrentTurn = false;
  staleDrops = 0;
};

const enterRace = (skip: Way) => {
  dialPhase = 'racing';
  skippedWay = skip;
  raceAborted = false;
  const canWtHome = skip !== 'wt_home';
  const canRtcHome = skip !== 'rtc_home';
  const canWtRelay = skip !== 'wt_relay';
  if (canWtHome) {
    wtHome = 'dialing';
    bumpDialCount('wt_home');
    rtcStaggerArmed = canRtcHome;
  } else if (canRtcHome) {
    rtcHome = 'dialing';
    bumpDialCount('rtc_home');
    rtcStaggerArmed = false;
  } else {
    rtcStaggerArmed = false;
  }
  const hasHome = canWtHome || canRtcHome;
  if (canWtRelay) {
    if (hasHome) {
      relayStaggerArmed = true;
    } else {
      wtRelay = 'dialing';
      bumpDialCount('wt_relay');
      relayStaggerArmed = false;
    }
  } else {
    relayStaggerArmed = false;
  }
};

const abortRaceLosers = (winner: ConcreteWay) => {
  raceAborted = true;
  rtcStaggerArmed = false;
  relayStaggerArmed = false;
  if (winner !== 'wt_home' && (wtHome === 'dialing' || wtHome === 'open')) wtHome = 'closed';
  if (winner !== 'rtc_home' && (rtcHome === 'dialing' || rtcHome === 'open')) rtcHome = 'closed';
  if (winner !== 'wt_relay' && (wtRelay === 'dialing' || wtRelay === 'open')) wtRelay = 'closed';
};

const maybeFinishFailedRace = () => {
  if (dialPhase !== 'racing') return;
  const homeActive = wtHome === 'dialing' || rtcHome === 'dialing' || rtcStaggerArmed;
  if (!homeActive && relayStaggerArmed && skippedWay !== 'wt_relay' && wtRelay === 'idle') {
    relayStaggerArmed = false;
    wtRelay = 'dialing';
    bumpDialCount('wt_relay');
    return;
  }
  const anyActive =
    wtHome === 'dialing' ||
    rtcHome === 'dialing' ||
    wtRelay === 'dialing' ||
    rtcStaggerArmed ||
    relayStaggerArmed;
  if (!anyActive) {
    dialPhase = 'failed';
    raceAborted = true;
    rememberedWay = 'none';
  }
};

export const startDial = (useRemember: boolean) => {
  if (dialPhase !== 'idle' && dialPhase !== 'failed') return;
  resetDialAttempt();
  resetEpochState();
  if (useRemember && rememberedWay !== 'none') {
    dialPhase = 'alone';
    aloneTimerArmed = true;
    setWay(rememberedWay, 'dialing');
    bumpDialCount(rememberedWay);
    return;
  }
  enterRace('none');
};

export const aloneAnswers = () => {
  if (dialPhase !== 'alone' || rememberedWay === 'none' || !aloneTimerArmed) return;
  aloneTimerArmed = false;
  setWay(rememberedWay, 'open');
  winnerWay = rememberedWay;
  dialPhase = 'open';
};

export const aloneFails = () => {
  if (dialPhase !== 'alone' || rememberedWay === 'none' || !aloneTimerArmed) return;
  const failed = rememberedWay;
  aloneTimerArmed = false;
  setWay(failed, 'failed');
  enterRace(failed);
};

export const aloneTimesOut = () => {
  if (dialPhase !== 'alone' || rememberedWay === 'none' || !aloneTimerArmed) return;
  const timedOut = rememberedWay;
  aloneTimerArmed = false;
  setWay(timedOut, 'closed');
  lateAlonePending = true;
  enterRace(timedOut);
};

export const lateAloneResolvesAndDrops = () => {
  if (!lateAlonePending) return;
  lateAlonePending = false;
};

export const rtcStaggerFire = () => {
  if (dialPhase !== 'racing' || !rtcStaggerArmed || raceAborted) return;
  rtcStaggerArmed = false;
  if (skippedWay === 'rtc_home' || rtcHome !== 'idle') return;
  rtcHome = 'dialing';
  bumpDialCount('rtc_home');
};

export const relayStaggerFire = () => {
  if (dialPhase !== 'racing' || !relayStaggerArmed || raceAborted) return;
  relayStaggerArmed = false;
  if (skippedWay === 'wt_relay' || wtRelay !== 'idle') return;
  wtRelay = 'dialing';
  bumpDialCount('wt_relay');
};

export const wayAnswers = (way: ConcreteWay) => {
  if (dialPhase !== 'racing' || raceAborted || getWay(way) !== 'dialing') return;
  setWay(way, 'open');
  winnerWay = way;
  rememberedWay = way;
  abortRaceLosers(way);
  dialPhase = 'open';
};

export const wayFails = (way: ConcreteWay) => {
  if (dialPhase !== 'racing' || getWay(way) !== 'dialing') return;
  setWay(way, 'failed');
  if (way === 'wt_home' && rtcStaggerArmed && !raceAborted && skippedWay !== 'rtc_home' && rtcHome === 'idle') {
    rtcStaggerArmed = false;
    rtcHome = 'dialing';
    bumpDialCount('rtc_home');
  }
  maybeFinishFailedRace();
};

export const serverAdvanceEpoch = () => {
  if (dialPhase !== 'open' || epochSteps >= MAX_EPOCH_STEPS || pendingControlAdvances >= 2) return;
  serverEpoch = (serverEpoch + 1) % EPOCH_MOD;
  epochSteps += 1;
  pendingControlAdvances += 1;
};

export const recvControlEpochAdvance = () => {
  if (dialPhase !== 'open' || pendingControlAdvances <= 0) return;
  pendingControlAdvances -= 1;
  controlEpoch = (controlEpoch + 1) % EPOCH_MOD;
  if (epochAfterMod(controlEpoch, fenceEpoch)) {
    fenceEpoch = controlEpoch;
  }
};

export const recvReplyDatagram = (kind: DatagramKind) => {
  if (dialPhase !== 'open') return;
  const epoch =
    kind === 'current'
      ? serverEpoch
      : kind === 'stale'
        ? (fenceEpoch + EPOCH_MOD - 1) % EPOCH_MOD
        : (fenceEpoch + EPOCH_HALF) % EPOCH_MOD;
  const fresh = epoch === fenceEpoch || epochAfterMod(epoch, fenceEpoch);
  if (!fresh) {
    if (staleDrops < 4) staleDrops += 1;
    if (kind === 'current') droppedCurrentTurn = true;
    return;
  }
  fenceEpoch = epoch;
  if (kind === 'stale' || kind === 'antipode') admittedStale = true;
};

export const closeSession = () => {
  if (dialPhase !== 'open') return;
  if (winnerWay !== 'none') setWay(winnerWay, 'closed');
  winnerWay = 'none';
  lateAlonePending = false;
  dialPhase = 'idle';
};

export const reachDoorSnapshot = () => ({
  dialPhase,
  rememberedWay,
  skippedWay,
  winnerWay,
  wtHome,
  rtcHome,
  wtRelay,
  dialCountWtHome,
  dialCountRtcHome,
  dialCountWtRelay,
  aloneTimerArmed,
  lateAlonePending,
  rtcStaggerArmed,
  relayStaggerArmed,
  raceAborted,
  leakedTransports,
  serverEpoch,
  controlEpoch,
  fenceEpoch,
  pendingControlAdvances,
  admittedStale,
  droppedCurrentTurn,
  staleDrops,
});

export const invAtMostOneWinningTransport = () => {
  const openCount =
    (wtHome === 'open' ? 1 : 0) +
    (rtcHome === 'open' ? 1 : 0) +
    (wtRelay === 'open' ? 1 : 0);
  if (dialPhase === 'open') {
    return (
      openCount === 1 &&
      winnerWay !== 'none' &&
      getWay(winnerWay) === 'open' &&
      !rtcStaggerArmed &&
      !relayStaggerArmed &&
      !aloneTimerArmed &&
      leakedTransports === 0
    );
  }
  return openCount === 0 && leakedTransports === 0;
};

export const invNoActiveDialWhenIdleOrFailed = () => {
  if (dialPhase !== 'idle' && dialPhase !== 'failed') return true;
  return (
    wtHome !== 'dialing' &&
    rtcHome !== 'dialing' &&
    wtRelay !== 'dialing' &&
    !aloneTimerArmed &&
    !rtcStaggerArmed &&
    !relayStaggerArmed
  );
};

export const invRememberedWayNotRedialed = () =>
  dialCountWtHome <= 1 &&
  dialCountRtcHome <= 1 &&
  dialCountWtRelay <= 1 &&
  (dialPhase !== 'alone' ||
    (rememberedWay !== 'none' &&
      !rtcStaggerArmed &&
      !relayStaggerArmed &&
      (rememberedWay === 'wt_home' || wtHome === 'idle') &&
      (rememberedWay === 'rtc_home' || rtcHome === 'idle') &&
      (rememberedWay === 'wt_relay' || wtRelay === 'idle')));

export const invStaggerGating = () =>
  (!rtcStaggerArmed || rtcHome === 'idle') &&
  (!relayStaggerArmed || wtRelay === 'idle');

export const invFenceNeverAheadOfServer = () =>
  dialPhase !== 'open' ||
  (!epochAfterMod(fenceEpoch, serverEpoch) && !epochAfterMod(controlEpoch, serverEpoch));

export const invFenceDominatesControl = () =>
  dialPhase !== 'open' ||
  fenceEpoch === controlEpoch ||
  epochAfterMod(fenceEpoch, controlEpoch);

export const invNoStaleOrAntipodeAdmitted = () =>
  !admittedStale && !droppedCurrentTurn;
