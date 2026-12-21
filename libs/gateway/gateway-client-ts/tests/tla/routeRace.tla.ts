// TLA-ts formal model of VoiceGatewayClient multi-route race loser teardown,
// concurrent route-open/error/cancel interleavings, and reconnect backoff jitter
// + stable-uptime reconnectAttempt reset (`src/index.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/routeRace.tla.ts -noTE

type RouteSlot = 0 | 1;
type RouteState = 'none' | 'connecting' | 'open' | 'dropped' | 'won' | 'closed';
type ClientPhase = 'idle' | 'racing' | 'awaiting_caps' | 'bound' | 'closing';
type JitterSample = 'zero' | 'mid' | 'one' | 'nan' | 'neg' | 'overflow' | 'throw';
type ErrorHookAction = 'none' | 'disconnect' | 'reconnect';
type ActiveCloseKind = 'normal' | 'heartbeat_timeout';

const RR_MAX_STEP = 4;
const RR_MAX_ATTEMPT = 4;

let rrPhase: ClientPhase = 'idle';
let rrR0: RouteState = 'none';
let rrR1: RouteState = 'none';
let rrR0Attached = false;
let rrR1Attached = false;
let rrAnyOpened = false;
let rrHelloTimerArmed = false;
let rrReconnectTimerArmed = false;

let rrBoundTracked = false;
let rrBoundStable = false;
let rrHeartbeatFastRetryUsed = false;
let rrBackoffStep = 1;
let rrReconnectAttempt = 0;
let rrLastWaitValid = true;

let rrEventErrorCount = 0;
let rrEventDisconnectCount = 0;
let rrEventReconnectCount = 0;
let rrStaleBoundReset = false;
let rrDoubleCloseCount = 0;

const rrGetRoute = (slot: RouteSlot): RouteState => (slot === 0 ? rrR0 : rrR1);
const rrSetRoute = (slot: RouteSlot, next: RouteState) => {
  if (slot === 0) rrR0 = next;
  else rrR1 = next;
};
const rrSetAttached = (slot: RouteSlot, attached: boolean) => {
  if (slot === 0) rrR0Attached = attached;
  else rrR1Attached = attached;
};

const rrEvalJitterWait = (step: number, sample: JitterSample): number => {
  let raw = 1;
  if (sample === 'zero') raw = 0;
  else if (sample === 'mid') raw = 0.5;
  else if (sample === 'one') raw = 1;
  else if (sample === 'nan' || sample === 'throw') raw = 1;
  else if (sample === 'neg') raw = 0;
  else raw = 1;
  const half = step / 2;
  return half + half * raw;
};

const rrScheduleReconnect = (immediate: boolean, sample: JitterSample) => {
  rrReconnectTimerArmed = true;
  if (immediate) {
    rrLastWaitValid = true;
  } else {
    const wait = rrEvalJitterWait(rrBackoffStep, sample);
    rrLastWaitValid = wait >= rrBackoffStep / 2 && wait <= rrBackoffStep;
    rrBackoffStep = rrBackoffStep * 2 > RR_MAX_STEP ? RR_MAX_STEP : rrBackoffStep * 2;
  }
  if (rrReconnectAttempt < RR_MAX_ATTEMPT) rrReconnectAttempt += 1;
  rrEventReconnectCount += 1;
};

const rrSettleBoundUptime = () => {
  if (rrBoundTracked && rrBoundStable) {
    rrBackoffStep = 1;
    rrReconnectAttempt = 0;
  }
  rrBoundTracked = false;
  rrBoundStable = false;
};

const rrCloseSlot = (slot: RouteSlot) => {
  const cur = rrGetRoute(slot);
  if (cur === 'none') {
    rrSetAttached(slot, false);
    return;
  }
  if (cur === 'dropped' || cur === 'closed') {
    rrDoubleCloseCount += 1;
    rrSetAttached(slot, false);
    return;
  }
  rrSetAttached(slot, false);
  rrSetRoute(slot, 'closed');
};

const rrResetRoundCounters = () => {
  rrEventErrorCount = 0;
  rrEventDisconnectCount = 0;
  rrEventReconnectCount = 0;
};

const rrFailRace = (hookAction: ErrorHookAction, sample: JitterSample) => {
  rrPhase = 'idle';
  rrHelloTimerArmed = false;
  rrBoundTracked = false;
  rrBoundStable = false;
  rrEventErrorCount += 1;
  if (hookAction === 'disconnect') {
    rrReconnectTimerArmed = false;
    return;
  }
  if (hookAction === 'reconnect') {
    rrReconnectTimerArmed = false;
    rrBackoffStep = 1;
    rrReconnectAttempt = 0;
    rrHeartbeatFastRetryUsed = false;
    rrPhase = 'racing';
    rrR0 = 'connecting';
    rrR1 = 'connecting';
    rrR0Attached = true;
    rrR1Attached = true;
    rrAnyOpened = false;
    return;
  }
  rrScheduleReconnect(false, sample);
  rrEventDisconnectCount += 1;
};

export const rrStartRace = (r1ConstructThrows: boolean) => {
  if (rrPhase !== 'idle') return;
  rrResetRoundCounters();
  rrReconnectTimerArmed = false;
  rrSettleBoundUptime();
  if (r1ConstructThrows) {
    // Constructing r0 succeeded, r1 threw synchronously: r0 must be closed immediately with handlers detached.
    rrR0 = 'closed';
    rrR1 = 'none';
    rrR0Attached = false;
    rrR1Attached = false;
    rrAnyOpened = false;
    rrHelloTimerArmed = false;
    return;
  }
  rrPhase = 'racing';
  rrR0 = 'connecting';
  rrR1 = 'connecting';
  rrR0Attached = true;
  rrR1Attached = true;
  rrAnyOpened = false;
  rrHelloTimerArmed = false;
};

export const rrRouteOpen = (slot: RouteSlot) => {
  if (rrPhase !== 'racing') return;
  if (rrGetRoute(slot) !== 'connecting') return;
  rrSetRoute(slot, 'open');
  rrAnyOpened = true;
  rrHelloTimerArmed = true;
};

export const rrRouteNonHello = (slot: RouteSlot, hookAction: ErrorHookAction, sample: JitterSample) => {
  if (rrPhase !== 'racing') return;
  const cur = rrGetRoute(slot);
  if (cur !== 'connecting' && cur !== 'open') return;
  rrResetRoundCounters();
  rrSetAttached(slot, false);
  rrSetRoute(slot, 'dropped');
  const other: RouteSlot = slot === 0 ? 1 : 0;
  if (rrGetRoute(other) === 'dropped') {
    rrFailRace(hookAction, sample);
  }
};

export const rrRouteErrorOrClose = (slot: RouteSlot, hookAction: ErrorHookAction, sample: JitterSample) => {
  if (rrPhase !== 'racing') return;
  const cur = rrGetRoute(slot);
  if (cur !== 'connecting' && cur !== 'open') return;
  rrResetRoundCounters();
  rrSetAttached(slot, false);
  rrSetRoute(slot, 'dropped');
  const other: RouteSlot = slot === 0 ? 1 : 0;
  if (rrGetRoute(other) === 'dropped') {
    rrFailRace(hookAction, sample);
  }
};

export const rrRouteHelloWins = (slot: RouteSlot, traceCancels: boolean) => {
  if (rrPhase !== 'racing') return;
  const cur = rrGetRoute(slot);
  if (cur !== 'connecting' && cur !== 'open') return;
  rrResetRoundCounters();
  rrHelloTimerArmed = false;
  const other: RouteSlot = slot === 0 ? 1 : 0;
  if (rrGetRoute(other) !== 'dropped') {
    rrCloseSlot(other);
  } else {
    rrSetAttached(other, false);
  }
  if (traceCancels) {
    // onTrace('route_won') synchronously called disconnect(): winner must also be closed and never installed.
    rrCloseSlot(slot);
    rrPhase = 'idle';
    return;
  }
  rrSetRoute(slot, 'won');
  rrSetAttached(slot, true);
  rrPhase = 'awaiting_caps';
};

export const rrRaceHelloTimeout = (hookAction: ErrorHookAction, sample: JitterSample) => {
  if (rrPhase !== 'racing' || !rrHelloTimerArmed) return;
  rrResetRoundCounters();
  rrHelloTimerArmed = false;
  if (rrR0 !== 'dropped' && rrR0 !== 'closed') rrCloseSlot(0);
  if (rrR1 !== 'dropped' && rrR1 !== 'closed') rrCloseSlot(1);
  rrFailRace(hookAction, sample);
};

export const rrCancelDisconnect = () => {
  if (rrPhase === 'idle' && !rrReconnectTimerArmed) return;
  rrResetRoundCounters();
  rrReconnectTimerArmed = false;
  rrHelloTimerArmed = false;
  if (rrPhase === 'racing') {
    if (rrR0 !== 'dropped' && rrR0 !== 'closed') rrCloseSlot(0);
    if (rrR1 !== 'dropped' && rrR1 !== 'closed') rrCloseSlot(1);
  } else if (rrPhase === 'awaiting_caps' || rrPhase === 'bound' || rrPhase === 'closing') {
    if (rrR0 === 'won') rrCloseSlot(0);
    if (rrR1 === 'won') rrCloseSlot(1);
  }
  rrSettleBoundUptime();
  rrPhase = 'idle';
};

export const rrActiveBind = () => {
  if (rrPhase !== 'awaiting_caps') return;
  rrPhase = 'bound';
  rrBoundTracked = true;
  rrBoundStable = false;
  rrHeartbeatFastRetryUsed = false;
};

export const rrActiveStayStable = () => {
  if (rrPhase !== 'bound' || !rrBoundTracked || rrBoundStable) return;
  rrBoundStable = true;
};

export const rrActiveEnterClosing = () => {
  if (rrPhase !== 'bound') return;
  rrPhase = 'closing';
};

export const rrConnectWhileClosing = () => {
  if (rrPhase !== 'closing') return;
  rrResetRoundCounters();
  // Replacing a CLOSING predecessor settles its bound uptime right away so stale boundAtMs cannot leak into the new race.
  rrSettleBoundUptime();
  if (rrR0 === 'won') rrCloseSlot(0);
  if (rrR1 === 'won') rrCloseSlot(1);
  rrPhase = 'racing';
  rrR0 = 'connecting';
  rrR1 = 'connecting';
  rrR0Attached = true;
  rrR1Attached = true;
  rrAnyOpened = false;
  rrHelloTimerArmed = false;
};

export const rrActiveClose = (kind: ActiveCloseKind, sample: JitterSample) => {
  if (rrPhase !== 'awaiting_caps' && rrPhase !== 'bound' && rrPhase !== 'closing') return;
  rrResetRoundCounters();
  const hadStableBound = rrBoundTracked && rrBoundStable;
  if (rrPhase === 'awaiting_caps' && rrBoundTracked) {
    rrStaleBoundReset = true;
  }
  rrSettleBoundUptime();
  if (rrR0 === 'won') rrCloseSlot(0);
  if (rrR1 === 'won') rrCloseSlot(1);
  rrPhase = 'idle';
  rrHelloTimerArmed = false;
  if (hadStableBound && (rrBackoffStep !== 1 || rrReconnectAttempt !== 0)) {
    rrStaleBoundReset = true;
  }
  const immediate = kind === 'heartbeat_timeout' && !rrHeartbeatFastRetryUsed;
  if (immediate) rrHeartbeatFastRetryUsed = true;
  rrScheduleReconnect(immediate, sample);
  rrEventDisconnectCount += 1;
};

export const rrReconnectTimerFire = () => {
  if (!rrReconnectTimerArmed || rrPhase !== 'idle') return;
  rrStartRace(false);
};

export const rrManualReconnect = () => {
  rrCancelDisconnect();
  rrBackoffStep = 1;
  rrReconnectAttempt = 0;
  rrHeartbeatFastRetryUsed = false;
  rrStartRace(false);
};

export const routeRaceSnapshot = () => ({
  rrPhase,
  rrR0,
  rrR1,
  rrR0Attached,
  rrR1Attached,
  rrAnyOpened,
  rrHelloTimerArmed,
  rrReconnectTimerArmed,
  rrBoundTracked,
  rrBoundStable,
  rrHeartbeatFastRetryUsed,
  rrBackoffStep,
  rrReconnectAttempt,
  rrLastWaitValid,
  rrEventErrorCount,
  rrEventDisconnectCount,
  rrEventReconnectCount,
  rrStaleBoundReset,
  rrDoubleCloseCount,
});

export const invRrNoLeakedRaceSockets = () =>
  (rrPhase !== 'idle' ||
    ((rrR0 === 'none' || rrR0 === 'dropped' || rrR0 === 'closed') &&
      (rrR1 === 'none' || rrR1 === 'dropped' || rrR1 === 'closed'))) &&
  (rrPhase === 'racing' || rrPhase === 'idle' || !(rrR0 === 'won' && rrR1 === 'won'));

export const invRrLoserHandlersDetached = () =>
  ((rrR0 === 'none' || rrR0 === 'dropped' || rrR0 === 'closed') ? !rrR0Attached : true) &&
  ((rrR1 === 'none' || rrR1 === 'dropped' || rrR1 === 'closed') ? !rrR1Attached : true) &&
  (rrPhase !== 'racing' || !rrHelloTimerArmed || rrAnyOpened);

export const invRrNoDoubleDisconnectOrError = () =>
  rrEventErrorCount <= 1 &&
  rrEventDisconnectCount <= 1 &&
  rrEventReconnectCount <= 1 &&
  rrDoubleCloseCount === 0;

export const invRrBackoffAndJitterBounded = () =>
  rrBackoffStep >= 1 &&
  rrBackoffStep <= RR_MAX_STEP &&
  rrReconnectAttempt >= 0 &&
  rrReconnectAttempt <= RR_MAX_ATTEMPT &&
  rrLastWaitValid;

export const invRrNoStaleBoundUptimeAcrossClosingReplace = () =>
  !rrStaleBoundReset &&
  ((rrPhase === 'idle' || rrPhase === 'racing' || rrPhase === 'awaiting_caps') ? !rrBoundTracked : true);
