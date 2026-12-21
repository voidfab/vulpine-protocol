// TLA-ts formal model of VoiceGatewayClient ownerStoreOperation 2-deep write fence,
// 10s Promise.race timeout latching ownerHold, route-race cancellation on hold, and
// fallBackToFreshOwner (clear() -> retireGatewayConnection(..., 'retain')) (`src/index.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/ownerStoreFence.tla.ts -noTE

type OsfConn = 'idle' | 'racing' | 'ws_hello' | 'ws_caps' | 'ws_bound' | 'held';
type OsfStoredOwner = 'empty' | 'o1' | 'o2';
type OsfLoadedOwner = 'none' | 'o1' | 'o2';
type OsfTargetOwner = 'o1' | 'o2';
type OsfOpKind = 'none' | 'load' | 'save_o1' | 'save_o2' | 'clear';
type OsfOp0State = 'none' | 'running' | 'hung';

let osfConn: OsfConn = 'idle';
let osfStarted = false;
let osfOwnerHold = false;
let osfReconnectTimer = false;
let osfProfilePending = false;
let osfStoreSupportsClear = true;
let osfStoredOwner: OsfStoredOwner = 'empty';
let osfLoadedOwner: OsfLoadedOwner = 'none';

let osfPendingOps = 0;
let osfOp0Kind: OsfOpKind = 'none';
let osfOp0Current = false;
let osfOp0State: OsfOp0State = 'none';
let osfOp1Kind: OsfOpKind = 'none';
let osfOp1Current = false;

// Safety violation detectors.
let osfConcurrentStoreExec = false;
let osfBypassedHold = false;
let osfClearedWithoutClearSupport = false;
let osfLostProfileOnFallback = false;
let osfFreshBeforeClearDone = false;

const osfRetireGeneration = () => {
  osfOp0Current = false;
  osfOp1Current = false;
};

const osfHoldAll = () => {
  osfOwnerHold = true;
  osfReconnectTimer = false;
  osfProfilePending = false;
  osfLoadedOwner = 'none';
  if (osfConn !== 'idle' && osfConn !== 'held') osfRetireGeneration();
  osfConn = 'held';
};

const osfPromoteOp1 = () => {
  if (osfOp1Kind === 'none') return;
  const kind = osfOp1Kind;
  const current = osfOp1Current;
  osfOp1Kind = 'none';
  osfOp1Current = false;
  // Stale or held queued operation is skipped without touching the store.
  if (osfOwnerHold || !current || osfConn === 'idle' || osfConn === 'racing' || osfConn === 'held') {
    osfPendingOps -= 1;
    return;
  }
  osfOp0Kind = kind;
  osfOp0Current = true;
  osfOp0State = 'running';
};

const osfQueueOp = (kind: Exclude<OsfOpKind, 'none'>): boolean => {
  if (osfOwnerHold || osfPendingOps >= 2) {
    osfHoldAll();
    return false;
  }
  osfPendingOps += 1;
  if (osfOp0Kind === 'none') {
    osfOp0Kind = kind;
    osfOp0Current = true;
    osfOp0State = 'running';
    return true;
  }
  osfOp1Kind = kind;
  osfOp1Current = true;
  return true;
};

export const osfToggleClearSupport = () => {
  if (osfStarted || osfConn !== 'idle' || osfPendingOps !== 0) return;
  osfStoreSupportsClear = !osfStoreSupportsClear;
};

export const osfConnect = (useRace: boolean) => {
  if (osfOwnerHold) {
    if (osfConn !== 'held') osfBypassedHold = true;
    return;
  }
  if (osfConn !== 'idle') return;
  osfStarted = true;
  osfReconnectTimer = false;
  osfLoadedOwner = 'none';
  osfRetireGeneration();
  osfConn = useRace ? 'racing' : 'ws_hello';
};

export const osfRaceWin = () => {
  if (osfConn !== 'racing') return;
  if (osfOwnerHold) {
    osfBypassedHold = true;
    return;
  }
  osfConn = 'ws_hello';
};

export const osfRecvHello = () => {
  if (osfConn !== 'ws_hello') return;
  if (osfOp0Current && osfOp0Kind === 'load') return;
  if (osfOp1Current && osfOp1Kind === 'load') return;
  if (osfOp0State === 'hung') {
    osfHoldAll();
    return;
  }
  osfQueueOp('load');
};

export const osfRecvCapabilitiesAccepted = (target: OsfTargetOwner) => {
  if (osfConn !== 'ws_caps') return;
  if (osfOp0Current && (osfOp0Kind === 'save_o1' || osfOp0Kind === 'save_o2' || osfOp0Kind === 'clear')) return;
  if (osfOp1Current && (osfOp1Kind === 'save_o1' || osfOp1Kind === 'save_o2' || osfOp1Kind === 'clear')) return;
  osfQueueOp(target === 'o1' ? 'save_o1' : 'save_o2');
};

export const osfRecvOwnerRefused = () => {
  if (osfConn !== 'ws_caps') return;
  if (osfOp0Current && (osfOp0Kind === 'save_o1' || osfOp0Kind === 'save_o2' || osfOp0Kind === 'clear')) return;
  if (osfOp1Current && (osfOp1Kind === 'save_o1' || osfOp1Kind === 'save_o2' || osfOp1Kind === 'clear')) return;
  if (osfLoadedOwner === 'none' || !osfStoreSupportsClear) {
    osfHoldAll();
    return;
  }
  osfQueueOp('clear');
};

export const osfSetProfilePending = () => {
  if (osfConn !== 'ws_bound' || osfProfilePending) return;
  osfProfilePending = true;
  osfLoadedOwner = 'none';
  osfRetireGeneration();
  osfConn = 'ws_hello';
};

const osfApplyLoad = (isCurrent: boolean) => {
  if (osfOp0State !== 'none') osfConcurrentStoreExec = true;
  if (!isCurrent || osfConn !== 'ws_hello') return;
  osfLoadedOwner = osfStoredOwner === 'empty' ? 'none' : osfStoredOwner;
  osfConn = 'ws_caps';
};

const osfApplySave = (kind: 'save_o1' | 'save_o2', isCurrent: boolean) => {
  osfStoredOwner = kind === 'save_o1' ? 'o1' : 'o2';
  if (!isCurrent || osfConn !== 'ws_caps') return;
  if (osfOwnerHold) osfBypassedHold = true;
  osfConn = 'ws_bound';
  osfProfilePending = false;
};

const osfApplyClear = (isCurrent: boolean) => {
  if (!osfStoreSupportsClear) osfClearedWithoutClearSupport = true;
  osfStoredOwner = 'empty';
  if (!isCurrent || osfConn !== 'ws_caps') return;
  const hadProfile = osfProfilePending;
  osfLoadedOwner = 'none';
  osfRetireGeneration();
  osfConn = 'idle';
  osfReconnectTimer = true;
  if (hadProfile && !osfProfilePending) osfLostProfileOnFallback = true;
};

export const osfOp0Complete = (ok: boolean) => {
  if (osfOp0State !== 'running') return;
  const kind = osfOp0Kind;
  const current = osfOp0Current;
  osfOp0Kind = 'none';
  osfOp0Current = false;
  osfOp0State = 'none';
  osfPendingOps -= 1;

  if (!ok) {
    osfHoldAll();
    osfPromoteOp1();
    return;
  }

  const isCurrent = !osfOwnerHold && current && (osfConn === 'ws_hello' || osfConn === 'ws_caps');
  if (kind === 'load') osfApplyLoad(isCurrent);
  else if (kind === 'save_o1' || kind === 'save_o2') osfApplySave(kind, isCurrent);
  else if (kind === 'clear') osfApplyClear(isCurrent);
  osfPromoteOp1();
};

export const osfOp0Timeout = () => {
  if (osfOp0State !== 'running') return;
  // Hung custom store permanently latches ownerHold and never releases the write fence.
  osfOp0State = 'hung';
  osfHoldAll();
};

export const osfDisconnectOrReplace = (requeueReconnect: boolean) => {
  if (osfConn === 'idle' || osfConn === 'held') return;
  osfLoadedOwner = 'none';
  osfRetireGeneration();
  osfConn = 'idle';
  if (requeueReconnect && !osfOwnerHold) {
    osfReconnectTimer = true;
  } else {
    osfReconnectTimer = false;
    osfProfilePending = false;
  }
  if (osfOp0State === 'running' && osfOp0Kind === 'clear' && osfOp1Kind === 'load' && osfOp1Current) {
    osfFreshBeforeClearDone = true;
  }
};

export const osfReconnectTimerFire = (useRace: boolean) => {
  if (osfConn !== 'idle' || !osfReconnectTimer) return;
  if (osfOwnerHold) {
    osfBypassedHold = true;
    return;
  }
  osfReconnectTimer = false;
  osfRetireGeneration();
  osfConn = useRace ? 'racing' : 'ws_hello';
};

export const ownerStoreFenceSnapshot = () => ({
  osfConn,
  osfStarted,
  osfOwnerHold,
  osfReconnectTimer,
  osfProfilePending,
  osfStoreSupportsClear,
  osfStoredOwner,
  osfLoadedOwner,
  osfPendingOps,
  osfOp0Kind,
  osfOp0Current,
  osfOp0State,
  osfOp1Kind,
  osfOp1Current,
  osfConcurrentStoreExec,
  osfBypassedHold,
  osfClearedWithoutClearSupport,
  osfLostProfileOnFallback,
  osfFreshBeforeClearDone,
});

export const invOsfPendingOpsBounded = () => {
  const expected = (osfOp0Kind !== 'none' ? 1 : 0) + (osfOp1Kind !== 'none' ? 1 : 0);
  return osfPendingOps >= 0
    && osfPendingOps <= 2
    && osfPendingOps === expected
    && (osfOp0Kind !== 'none' || (osfOp0State === 'none' && osfOp1Kind === 'none'));
};

export const invOsfHoldBlocksActiveTransportAndTimers = () =>
  !osfOwnerHold || (osfConn === 'held' && !osfReconnectTimer && !osfProfilePending);

export const invOsfSerialWriteFence = () =>
  !osfConcurrentStoreExec && !osfFreshBeforeClearDone;

export const invOsfTimeoutFenceNeverReleases = () =>
  osfOp0State !== 'hung' || (osfOwnerHold && osfPendingOps >= 1 && osfOp0Kind !== 'none');

export const invOsfNoAdmissionOrRaceWinWhenHeld = () =>
  !osfBypassedHold && !osfClearedWithoutClearSupport;

export const invOsfFallbackRetainsProfile = () => !osfLostProfileOnFallback;
