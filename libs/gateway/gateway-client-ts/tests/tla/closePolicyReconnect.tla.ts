// TLA-ts formal model of closePolicy + linkState + VoiceGatewayClient reconnect/stand-down
// (`src/closePolicy.ts`, `src/linkState.ts`, `src/index.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/closePolicyReconnect.tla.ts -noTE

type SocketPhase = 'closed' | 'connecting' | 'bound';
type RefusedReason = 'none' | 'unauthorized' | 'forbidden' | 'superseded' | 'protocol_mismatch';
type FailureReason = 'none' | 'unreachable' | 'no_hello';
type CloseKind =
  | 'network'
  | 'heartbeat_timeout'
  | 'write_stalled_4409'
  | 'unauthorized'
  | 'forbidden'
  | 'superseded'
  | 'protocol_mismatch';

const REFUSAL_THRESHOLD = 2;
const MAX_BACKOFF_STEP = 4;

let socketPhase: SocketPhase = 'closed';
let consecutiveRefusals = 0;
let standDownReason: RefusedReason = 'none';
let standDownRetryOnOnline = false;
let heartbeatFastRetryUsed = false;
let reconnectTimerArmed = false;
let backoffStep = 1;
let attempt = 0;
let linkLinked = false;
let linkReason: FailureReason = 'none';
let linkRefused: RefusedReason = 'none';

const scheduleReconnect = (immediate: boolean) => {
  if (standDownReason !== 'none') return;
  reconnectTimerArmed = true;
  if (!immediate && backoffStep < MAX_BACKOFF_STEP) {
    backoffStep = backoffStep * 2 > MAX_BACKOFF_STEP ? MAX_BACKOFF_STEP : backoffStep * 2;
  }
  if (attempt < 4) attempt += 1;
  linkLinked = false;
  linkRefused = 'none';
};

export const dial = () => {
  if (socketPhase !== 'closed' || standDownReason !== 'none') return;
  reconnectTimerArmed = false;
  socketPhase = 'connecting';
};

export const bindSession = () => {
  if (socketPhase !== 'connecting') return;
  socketPhase = 'bound';
  consecutiveRefusals = 0;
  standDownReason = 'none';
  standDownRetryOnOnline = false;
  heartbeatFastRetryUsed = false;
  attempt = 0;
  linkLinked = true;
  linkReason = 'none';
  linkRefused = 'none';
};

export const dialFailureError = (reason: 'unreachable' | 'no_hello') => {
  if (socketPhase !== 'connecting') return;
  linkLinked = false;
  linkReason = reason;
  linkRefused = 'none';
};

export const socketClose = (kind: CloseKind, stableUptime: boolean) => {
  if (socketPhase === 'closed') return;
  const wasBound = socketPhase === 'bound';
  socketPhase = 'closed';
  if (wasBound && stableUptime) {
    backoffStep = 1;
    attempt = 0;
  }
  linkLinked = false;
  if (kind === 'protocol_mismatch') {
    consecutiveRefusals = 0;
    standDownReason = 'protocol_mismatch';
    standDownRetryOnOnline = false;
    reconnectTimerArmed = false;
    attempt = 0;
    linkReason = 'none';
    linkRefused = 'protocol_mismatch';
    return;
  }
  if (kind === 'superseded') {
    consecutiveRefusals = 0;
    standDownReason = 'superseded';
    standDownRetryOnOnline = true;
    reconnectTimerArmed = false;
    attempt = 0;
    linkReason = 'none';
    linkRefused = 'superseded';
    return;
  }
  if (kind === 'unauthorized' || kind === 'forbidden') {
    const nextRefusals = consecutiveRefusals + 1;
    consecutiveRefusals = nextRefusals;
    if (nextRefusals >= REFUSAL_THRESHOLD) {
      standDownReason = kind;
      standDownRetryOnOnline = true;
      reconnectTimerArmed = false;
      attempt = 0;
      linkReason = 'none';
      linkRefused = kind;
      return;
    }
    scheduleReconnect(false);
    return;
  }
  // network, heartbeat_timeout, write_stalled_4409 (classified as null, never superseded)
  consecutiveRefusals = 0;
  const immediate = kind === 'heartbeat_timeout' && !heartbeatFastRetryUsed;
  if (immediate) heartbeatFastRetryUsed = true;
  scheduleReconnect(immediate);
};

export const reconnectTimerFire = () => {
  if (!reconnectTimerArmed || socketPhase !== 'closed') return;
  reconnectTimerArmed = false;
  if (standDownReason !== 'none') return;
  socketPhase = 'connecting';
};

export const windowOnline = () => {
  if (standDownReason !== 'none') {
    if (!standDownRetryOnOnline) return;
    standDownReason = 'none';
    standDownRetryOnOnline = false;
    consecutiveRefusals = 0;
    backoffStep = 1;
    attempt = 0;
    heartbeatFastRetryUsed = false;
    socketPhase = 'connecting';
    return;
  }
  if (!reconnectTimerArmed && socketPhase === 'closed') {
    socketPhase = 'connecting';
  }
};

export const documentVisible = () => {
  if (standDownReason !== 'none' || reconnectTimerArmed || socketPhase !== 'closed') return;
  socketPhase = 'connecting';
};

export const manualReconnect = () => {
  if (socketPhase === 'bound' && standDownReason === 'none') return;
  reconnectTimerArmed = false;
  standDownReason = 'none';
  standDownRetryOnOnline = false;
  consecutiveRefusals = 0;
  backoffStep = 1;
  attempt = 0;
  heartbeatFastRetryUsed = false;
  linkLinked = false;
  socketPhase = 'connecting';
};

export const snapshot = () => ({
  socketPhase,
  consecutiveRefusals,
  standDownReason,
  standDownRetryOnOnline,
  heartbeatFastRetryUsed,
  reconnectTimerArmed,
  backoffStep,
  attempt,
  linkLinked,
  linkReason,
  linkRefused,
});

export const invStandDownBlocksDialAndTimer = () =>
  standDownReason === 'none' || (socketPhase === 'closed' && !reconnectTimerArmed);

export const invProtocolMismatchNeverRetriesOnOnline = () =>
  standDownReason !== 'protocol_mismatch' || !standDownRetryOnOnline;

export const invBackoffBounded = () =>
  backoffStep >= 1 &&
  backoffStep <= MAX_BACKOFF_STEP &&
  consecutiveRefusals >= 0 &&
  consecutiveRefusals <= REFUSAL_THRESHOLD;

export const invBoundImpliesCleanPolicy = () =>
  socketPhase !== 'bound' ||
  (linkLinked &&
    standDownReason === 'none' &&
    consecutiveRefusals === 0 &&
    !heartbeatFastRetryUsed &&
    linkReason === 'none' &&
    linkRefused === 'none');

export const invLinkRefusedAndFailureMutuallyExclusive = () =>
  !(linkRefused !== 'none' && linkReason !== 'none');

export const invLinkedImpliesCleanLinkState = () =>
  !linkLinked || (linkRefused === 'none' && linkReason === 'none' && attempt === 0);
