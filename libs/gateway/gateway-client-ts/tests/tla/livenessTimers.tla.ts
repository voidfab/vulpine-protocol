// TLA-ts formal model of VoiceGatewayClient liveness watchdog, helloTimeout,
// pong deadline, reconnect backoff, and browser online/visibility triggers
// across rapid socket churn and route races (`src/index.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/livenessTimers.tla.ts -noTE

type SocketPhase = 'none' | 'connecting' | 'open_hello' | 'open_caps' | 'bound' | 'closing';
type LivenessKind = 'none' | 'idle' | 'pong';
type StandDownKind = 'none' | 'retry_on_online' | 'fatal';
type GenId = 1 | 2 | 3;

const MAX_GEN = 3;
const MAX_BACKOFF_STEP = 4;

let connectionGeneration = 0;
let prevGeneration = 0;
let activeGen = 0;
let socketPhase: SocketPhase = 'none';
let isRouteRace = false;

let helloTimerGen = 0;
let livenessTimerKind: LivenessKind = 'none';
let livenessTimerGen = 0;
let probeOutstanding = false;
let livenessEnabled = true;

let reconnectTimerArmed = false;
let backoffStep = 1;
let standDown: StandDownKind = 'none';
let disposed = false;

// Zombie handles retained to model late callbacks racing against newer generations.
let zombieHelloGen = 0;
let zombieLivenessGen = 0;
let zombieCloseGen = 0;

// Safety violation latches checked by invariants.
let genDecreased = false;
let zombieClosedFreshSocket = false;
let duplicateCloseApplied = false;
let raceHelloBlocked = false;
let probeSpinLoop = false;

const bumpGeneration = (): boolean => {
  if (connectionGeneration >= MAX_GEN) return false;
  prevGeneration = connectionGeneration;
  connectionGeneration += 1;
  if (connectionGeneration < prevGeneration) genDecreased = true;
  return true;
};

const disarmHello = () => {
  if (helloTimerGen !== 0) zombieHelloGen = helloTimerGen;
  helloTimerGen = 0;
};

const stopLiveness = () => {
  if (livenessTimerGen !== 0) zombieLivenessGen = livenessTimerGen;
  livenessTimerKind = 'none';
  livenessTimerGen = 0;
  probeOutstanding = false;
};

const armHello = (gen: number, fromRace: boolean) => {
  if (fromRace) {
    // Route-race armRaceHello guards `if (this.helloTimer !== undefined) return;`.
    // Clean teardown before raceGatewayRoutes guarantees helloTimerGen === 0 here.
    if (helloTimerGen !== 0) {
      raceHelloBlocked = true;
      return;
    }
    helloTimerGen = gen;
    return;
  }
  disarmHello();
  helloTimerGen = gen;
};

const armLiveness = (kind: 'idle' | 'pong', gen: number) => {
  if (livenessTimerGen !== 0) zombieLivenessGen = livenessTimerGen;
  if (!livenessEnabled) {
    livenessTimerKind = 'none';
    livenessTimerGen = 0;
    return;
  }
  livenessTimerKind = kind;
  livenessTimerGen = gen;
};

const scheduleReconnect = () => {
  if (disposed || standDown !== 'none') return;
  reconnectTimerArmed = true;
  if (backoffStep < MAX_BACKOFF_STEP) {
    backoffStep = backoffStep * 2 > MAX_BACKOFF_STEP ? MAX_BACKOFF_STEP : backoffStep * 2;
  }
};

const retireCurrent = (withReconnect: boolean) => {
  if (activeGen !== 0) zombieCloseGen = activeGen;
  socketPhase = 'none';
  activeGen = 0;
  isRouteRace = false;
  stopLiveness();
  disarmHello();
  bumpGeneration();
  if (withReconnect) scheduleReconnect();
};

const probeNow = (sendOk: boolean) => {
  if (socketPhase !== 'bound' || !livenessEnabled || probeOutstanding) return;
  if (!sendOk) {
    retireCurrent(true);
    return;
  }
  probeOutstanding = true;
  armLiveness('pong', activeGen);
};

const startDial = (routeRace: boolean) => {
  if (disposed || standDown !== 'none') return;
  if (socketPhase === 'connecting' || socketPhase === 'open_hello' || socketPhase === 'open_caps') return;
  if (socketPhase === 'bound') {
    probeNow(true);
    return;
  }
  if (connectionGeneration >= MAX_GEN) return;
  // Replacing a closing predecessor clears predecessor timers before dialing.
  if (socketPhase === 'closing') {
    if (activeGen !== 0) zombieCloseGen = activeGen;
    stopLiveness();
    disarmHello();
  }
  bumpGeneration();
  reconnectTimerArmed = false;
  activeGen = connectionGeneration;
  socketPhase = 'connecting';
  isRouteRace = routeRace;
};

export const livenessDial = (routeRace: boolean) => {
  startDial(routeRace);
};

export const socketOpen = () => {
  if (socketPhase !== 'connecting') return;
  socketPhase = 'open_hello';
  armHello(activeGen, isRouteRace);
};

export const livenessRecvGatewayHello = () => {
  if (socketPhase !== 'open_hello') return;
  disarmHello();
  isRouteRace = false;
  socketPhase = 'open_caps';
};

export const livenessRecvCapabilitiesAccepted = () => {
  if (socketPhase !== 'open_caps') return;
  standDown = 'none';
  socketPhase = 'bound';
  probeOutstanding = false;
  if (livenessEnabled) armLiveness('idle', activeGen);
};

export const recvAnyFrame = () => {
  if (socketPhase !== 'bound') return;
  if (!probeOutstanding) return;
  probeOutstanding = false;
  armLiveness('idle', activeGen);
};

export const helloTimeoutFire = (gen: GenId) => {
  const isLive = helloTimerGen === gen;
  const isZombie = zombieHelloGen === gen;
  if (!isLive && !isZombie) return;
  if (isLive) helloTimerGen = 0;
  if (isZombie && !isLive) zombieHelloGen = 0;
  if (!isLive) return;
  if (gen !== activeGen || (socketPhase !== 'open_hello' && socketPhase !== 'closing')) {
    if (socketPhase === 'bound') zombieClosedFreshSocket = true;
    return;
  }
  retireCurrent(true);
};

const consumeLivenessTimer = (kind: 'idle' | 'pong', gen: GenId): boolean => {
  const isLive = livenessTimerKind === kind && livenessTimerGen === gen;
  const isZombie = zombieLivenessGen === gen;
  if (!isLive && !isZombie) return false;
  if (isLive) {
    livenessTimerKind = 'none';
    livenessTimerGen = 0;
  } else {
    zombieLivenessGen = 0;
  }
  return isLive;
};

export const livenessIdleFire = (gen: GenId, sendOk: boolean) => {
  if (!consumeLivenessTimer('idle', gen)) return;
  if (gen !== activeGen || (socketPhase !== 'bound' && socketPhase !== 'closing')) {
    if (socketPhase === 'bound') zombieClosedFreshSocket = true;
    return;
  }
  // A closing socket fails sendControl (readyState !== OPEN) and retires cleanly instead of spinning at 0ms.
  if (socketPhase === 'closing' || !sendOk) {
    retireCurrent(true);
    return;
  }
  probeOutstanding = true;
  armLiveness('pong', activeGen);
};

export const livenessPongTimeoutFire = (gen: GenId) => {
  if (!consumeLivenessTimer('pong', gen)) return;
  if (gen !== activeGen || (socketPhase !== 'bound' && socketPhase !== 'closing') || !probeOutstanding) {
    if (socketPhase === 'bound' && gen !== activeGen) zombieClosedFreshSocket = true;
    return;
  }
  retireCurrent(true);
};

export const socketEnterClosing = () => {
  if (socketPhase === 'none' || socketPhase === 'closing') return;
  socketPhase = 'closing';
};

export const socketOnClose = (gen: GenId, stableUptime: boolean, closeKind: 'normal' | 'retry_online' | 'fatal') => {
  const isCurrent = socketPhase !== 'none' && gen === activeGen;
  const isZombie = zombieCloseGen === gen;
  if (!isCurrent && !isZombie) return;
  if (!isCurrent) {
    zombieCloseGen = 0;
    return;
  }
  const wasBound = socketPhase === 'bound';
  zombieCloseGen = activeGen;
  socketPhase = 'none';
  activeGen = 0;
  isRouteRace = false;
  stopLiveness();
  disarmHello();
  bumpGeneration();
  if (wasBound && stableUptime) backoffStep = 1;
  if (closeKind === 'fatal') {
    standDown = 'fatal';
    reconnectTimerArmed = false;
    return;
  }
  if (closeKind === 'retry_online') {
    standDown = 'retry_on_online';
    reconnectTimerArmed = false;
    return;
  }
  scheduleReconnect();
};

export const livenessReconnectTimerFire = () => {
  if (!reconnectTimerArmed) return;
  reconnectTimerArmed = false;
  startDial(false);
};

export const browserOnline = (probeSendOk: boolean) => {
  if (disposed) return;
  if (standDown === 'fatal') return;
  if (standDown === 'retry_on_online') {
    standDown = 'none';
    backoffStep = 1;
    startDial(false);
    return;
  }
  if (socketPhase === 'bound') {
    probeNow(probeSendOk);
    return;
  }
  if (!reconnectTimerArmed) startDial(false);
};

export const browserVisible = (probeSendOk: boolean) => {
  if (disposed) return;
  if (socketPhase === 'bound') {
    probeNow(probeSendOk);
    return;
  }
  if (!reconnectTimerArmed) startDial(false);
};

export const livenessManualReconnect = () => {
  if (disposed) return;
  reconnectTimerArmed = false;
  if (activeGen !== 0) zombieCloseGen = activeGen;
  socketPhase = 'none';
  activeGen = 0;
  isRouteRace = false;
  stopLiveness();
  disarmHello();
  standDown = 'none';
  backoffStep = 1;
  startDial(false);
};

export const clientDisconnect = () => {
  reconnectTimerArmed = false;
  if (activeGen !== 0) zombieCloseGen = activeGen;
  socketPhase = 'none';
  activeGen = 0;
  isRouteRace = false;
  stopLiveness();
  disarmHello();
  bumpGeneration();
};

export const clientDispose = () => {
  if (disposed) return;
  disposed = true;
  clientDisconnect();
};

export const toggleLivenessEnabled = () => {
  if (connectionGeneration > 0 || socketPhase !== 'none') return;
  livenessEnabled = !livenessEnabled;
};

export const livenessTimersSnapshot = () => ({
  connectionGeneration,
  prevGeneration,
  activeGen,
  socketPhase,
  isRouteRace,
  helloTimerGen,
  livenessTimerKind,
  livenessTimerGen,
  probeOutstanding,
  livenessEnabled,
  reconnectTimerArmed,
  backoffStep,
  standDown,
  disposed,
  zombieHelloGen,
  zombieLivenessGen,
  zombieCloseGen,
  genDecreased,
  zombieClosedFreshSocket,
  duplicateCloseApplied,
  raceHelloBlocked,
  probeSpinLoop,
});

export const invGenerationMonotonic = () =>
  !genDecreased &&
  connectionGeneration >= prevGeneration &&
  connectionGeneration <= MAX_GEN &&
  (socketPhase === 'none' ? activeGen === 0 : activeGen === connectionGeneration);

export const invZombieTimersNeverCloseFreshSocket = () =>
  !zombieClosedFreshSocket && !duplicateCloseApplied;

export const invZeroLeakedTimersOnDisconnectOrClose = () =>
  (!disposed ||
    (socketPhase === 'none' &&
      helloTimerGen === 0 &&
      livenessTimerKind === 'none' &&
      livenessTimerGen === 0 &&
      !reconnectTimerArmed &&
      !probeOutstanding)) &&
  (socketPhase !== 'none' ||
    (helloTimerGen === 0 &&
      livenessTimerKind === 'none' &&
      livenessTimerGen === 0 &&
      !probeOutstanding)) &&
  (standDown === 'none' ||
    (socketPhase === 'none' &&
      !reconnectTimerArmed &&
      helloTimerGen === 0 &&
      livenessTimerKind === 'none')) &&
  (socketPhase !== 'bound' || (helloTimerGen === 0 && !reconnectTimerArmed));

export const invHelloAndLivenessTimerCoherent = () =>
  !raceHelloBlocked &&
  !probeSpinLoop &&
  (helloTimerGen === 0 ||
    ((socketPhase === 'open_hello' || socketPhase === 'closing') && helloTimerGen === activeGen)) &&
  (livenessTimerKind === 'none'
    ? livenessTimerGen === 0
    : (socketPhase === 'bound' || socketPhase === 'closing') &&
      livenessTimerGen === activeGen &&
      livenessEnabled) &&
  (!probeOutstanding ||
    ((socketPhase === 'bound' || socketPhase === 'closing') &&
      livenessTimerKind === 'pong' &&
      livenessTimerGen === activeGen));

export const invLivenessBackoffBounded = () =>
  backoffStep >= 1 && backoffStep <= MAX_BACKOFF_STEP;
