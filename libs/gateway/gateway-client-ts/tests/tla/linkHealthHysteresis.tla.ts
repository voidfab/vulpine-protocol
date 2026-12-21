// TLA-ts formal model of LinkTracker, PathSelector, and WakeDetector hysteresis:
// promotion min-stay + consecutive better ticks, direct-path flaky-hold exponential backoff,
// sleep/wake clock-drift/poll-gap cooldown + grace, and link health one-way/severed transitions
// (`src/linkHealth.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/linkHealthHysteresis.tla.ts -noTE

type ActivePath = 'none' | 'direct' | 'relay';
type DirectState = 'up' | 'degraded' | 'down';
type TrafficKind = 'rx' | 'tx_only' | 'idle' | 'counter_reset';
type WakeEventKind = 'drift' | 'poll_gap' | 'resync_drift' | 'resync_gap';
type HealthState = 'init' | 'unknown' | 'waking' | 'healthy' | 'one_way' | 'degraded' | 'severed';

const WAKE_COOLDOWN = 1;
const BETTER_TICKS_REQ = 2;
const FLAKY_WINDOW = 2;
const MIN_STAY = 3;
const MAX_STRIKES = 2;
const FLAKY_HOLD_MAX = 2;
const FAIL_DEADLINE_DIRECT = 1;
const FAIL_DEADLINE_RELAY = 2;
const RX_STALE = 2;
const ONE_WAY_SWEEPS = 2;
const RECOVER_SWEEPS = 2;

let wakeFlag = false;
let pendingWake = false;
let wakeCooldownRem = 0;
let wakingGrace = false;

let activePath: ActivePath = 'none';
let activeStayAge = 0;
let betterTicks = 0;
let directStrikes = 0;
let directHoldRem = 0;

let healthState: HealthState = 'init';
let failAge = 0;
let rxSilentAge = 0;
let oneWayStreak = 0;
let recoverStreak = 0;
let incident = false;
let hasEverRx = false;

let prematurePromotion = false;
let wakeFlakyPenalized = false;
let staleGraceSuppressedHold = false;
let spuriousHealthyWithoutRx = false;

const choosePath = (directUsable: boolean, relayUp: boolean, directHeld: boolean): PathChoice => {
  if (directUsable && !directHeld) return 'direct';
  if (relayUp) return 'relay';
  return directUsable ? 'direct' : 'none';
};

const applyDirectFailurePenalty = (grace: boolean, woke: boolean) => {
  if (activePath !== 'direct' || activeStayAge >= FLAKY_WINDOW) return;
  if (grace) {
    if (!woke) staleGraceSuppressedHold = true;
    return;
  }
  if (directStrikes < MAX_STRIKES) directStrikes += 1;
  directHoldRem = directStrikes === 1 ? 1 : FLAKY_HOLD_MAX;
  if (woke) wakeFlakyPenalized = true;
};

const stepPathSelector = (directState: DirectState, relayUp: boolean, woke: boolean) => {
  const grace = wakingGrace;
  wakingGrace = false;
  const directUsable = directState !== 'down';
  const directHeld = directHoldRem > 0;

  if (activePath === 'none') {
    activePath = choosePath(directUsable, relayUp, directHeld);
    activeStayAge = 0;
    betterTicks = 0;
    return;
  }

  const currentUp = activePath === 'direct' ? directUsable : relayUp;
  if (!currentUp) {
    applyDirectFailurePenalty(grace, woke);
    betterTicks = 0;
    activePath = choosePath(directUsable, relayUp, directHoldRem > 0);
    activeStayAge = 0;
    return;
  }

  if (activePath === 'direct' && activeStayAge >= FLAKY_WINDOW && directState === 'up') {
    directStrikes = 0;
    directHoldRem = 0;
  }

  if (activePath !== 'relay' || !directUsable || directHeld) {
    betterTicks = 0;
    return;
  }
  if (betterTicks < BETTER_TICKS_REQ) betterTicks += 1;
  if (activeStayAge >= MIN_STAY && betterTicks >= BETTER_TICKS_REQ) {
    activePath = 'direct';
    activeStayAge = 0;
    betterTicks = 0;
  }
};

const finalizeHealthIncident = (clearWakeOnHealthy: boolean) => {
  incident = healthState === 'severed' || healthState === 'one_way';
  if (incident || (clearWakeOnHealthy && healthState === 'healthy')) wakeFlag = false;
};

const stepUnreachableHealth = () => {
  const deadline = activePath === 'relay' ? FAIL_DEADLINE_RELAY : FAIL_DEADLINE_DIRECT;
  if (healthState === 'severed') {
    failAge = 0;
  } else if (healthState === 'degraded') {
    if (failAge >= deadline) {
      healthState = 'severed';
      failAge = 0;
    }
  } else {
    healthState = 'degraded';
    failAge = 0;
  }
  oneWayStreak = 0;
  recoverStreak = 0;
  finalizeHealthIncident(false);
};

const stepRxHealth = () => {
  rxSilentAge = 0;
  hasEverRx = true;
  oneWayStreak = 0;
  if (healthState === 'severed' || healthState === 'one_way') {
    const nextRecover = recoverStreak + 1;
    if (nextRecover < RECOVER_SWEEPS) {
      recoverStreak = nextRecover;
    } else {
      healthState = 'healthy';
      recoverStreak = 0;
    }
  } else {
    healthState = 'healthy';
    recoverStreak = 0;
  }
  finalizeHealthIncident(true);
};

const stepTxOnlyHealth = () => {
  if (oneWayStreak < ONE_WAY_SWEEPS) oneWayStreak += 1;
  recoverStreak = 0;
  if (oneWayStreak >= ONE_WAY_SWEEPS || rxSilentAge >= RX_STALE) {
    healthState = 'one_way';
  } else {
    healthState = healthState === 'init' ? 'unknown' : healthState;
    if (healthState === 'healthy' && !hasEverRx) spuriousHealthyWithoutRx = true;
  }
  finalizeHealthIncident(false);
};

const stepLinkHealth = (reachable: boolean, traffic: TrafficKind, woke: boolean) => {
  if (woke) {
    healthState = reachable ? 'unknown' : 'waking';
    failAge = 0;
    rxSilentAge = 0;
    oneWayStreak = 0;
    recoverStreak = 0;
    incident = false;
    return;
  }
  if (!reachable) {
    stepUnreachableHealth();
    return;
  }
  failAge = 0;
  if (traffic === 'counter_reset') {
    if (healthState !== 'severed' && healthState !== 'one_way') {
      healthState = 'unknown';
      recoverStreak = 0;
    }
    oneWayStreak = 0;
    finalizeHealthIncident(false);
    return;
  }
  if (traffic === 'rx') {
    stepRxHealth();
    return;
  }
  if (traffic === 'tx_only') {
    stepTxOnlyHealth();
    return;
  }
  if (healthState === 'init' || healthState === 'unknown' || healthState === 'waking') {
    healthState = hasEverRx ? 'healthy' : 'unknown';
  }
  finalizeHealthIncident(true);
};

export const observeWake = (kind: WakeEventKind) => {
  if (kind === 'resync_gap') return;
  if (wakeCooldownRem > 0) return;
  wakeFlag = true;
  pendingWake = true;
  wakingGrace = true;
  wakeCooldownRem = WAKE_COOLDOWN;
};

export const clearWaking = () => {
  wakeFlag = false;
  pendingWake = false;
  wakingGrace = false;
};

export const tickLink = (
  directState: DirectState,
  relayUp: boolean,
  traffic: TrafficKind,
  withPaths: boolean,
) => {
  if (wakeCooldownRem > 0) wakeCooldownRem -= 1;
  if (directHoldRem > 0) directHoldRem -= 1;
  if (activePath !== 'none' && activeStayAge < MIN_STAY) activeStayAge += 1;
  if (rxSilentAge < RX_STALE) rxSilentAge += 1;
  if (healthState === 'degraded' && failAge < FAIL_DEADLINE_RELAY) failAge += 1;

  const woke = pendingWake;
  pendingWake = false;

  if (withPaths) {
    stepPathSelector(directState, relayUp, woke);
  } else {
    wakingGrace = false;
  }

  const reachable = withPaths ? activePath !== 'none' : directState !== 'down' || relayUp;
  stepLinkHealth(reachable, traffic, woke);
};

export const linkHealthSnapshot = () => ({
  wakeFlag,
  pendingWake,
  wakeCooldownRem,
  wakingGrace,
  activePath,
  activeStayAge,
  betterTicks,
  directStrikes,
  directHoldRem,
  healthState,
  failAge,
  rxSilentAge,
  oneWayStreak,
  recoverStreak,
  incident,
  hasEverRx,
  prematurePromotion,
  wakeFlakyPenalized,
  staleGraceSuppressedHold,
  spuriousHealthyWithoutRx,
});

export const invNoPrematurePromotion = () =>
  !prematurePromotion &&
  betterTicks >= 0 &&
  betterTicks <= BETTER_TICKS_REQ &&
  (betterTicks === 0 || activePath === 'relay');

export const invFlakyHoldBoundedAndWakeSafe = () =>
  directStrikes >= 0 &&
  directStrikes <= MAX_STRIKES &&
  directHoldRem >= 0 &&
  directHoldRem <= FLAKY_HOLD_MAX &&
  !wakeFlakyPenalized;

export const invNoStaleWakingGrace = () =>
  !staleGraceSuppressedHold && (!wakingGrace || pendingWake);

export const invIncidentAndWakingMutuallyExclusive = () =>
  pendingWake || !(incident && (wakeFlag || healthState === 'waking'));

export const invIncidentCoherentWithHealthState = () =>
  incident === (healthState === 'severed' || healthState === 'one_way');

export const invNoSpuriousHealthyWithoutRx = () =>
  !spuriousHealthyWithoutRx && (healthState !== 'healthy' || hasEverRx);
