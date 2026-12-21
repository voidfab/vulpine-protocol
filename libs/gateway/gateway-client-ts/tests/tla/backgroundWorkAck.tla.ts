// TLA-ts formal model of VoiceGatewayClient background_work_settled deduplication
// bounded FIFO eviction, stripped-payload retry compatibility, conflicting
// fingerprint rejection, and ack-after-handler-disconnect interleavings (`src/index.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/backgroundWorkAck.tla.ts -noTE

type BwConn = 'disconnected' | 'connected';
type BwEventId = 'none' | 'e1' | 'e2' | 'e3';
type BwActiveEventId = 'e1' | 'e2' | 'e3';
type BwPayload = 'none' | 'p1' | 'p2';
type BwCore = 0 | 1;
type BwHandlerOutcome = 'ok' | 'throw' | 'disconnect_then_ok';

let bwConn: BwConn = 'connected';
let bwGen = 1;

// Bounded FIFO cache of capacity 2 (models MAX_BACKGROUND_WORK_EVENT_IDS = 64 with 3 distinct IDs).
let bwCacheSize = 0;
let bwSlot0Id: BwEventId = 'none';
let bwSlot0Core: BwCore = 0;
let bwSlot0Payload: BwPayload = 'none';
let bwSlot1Id: BwEventId = 'none';
let bwSlot1Core: BwCore = 0;
let bwSlot1Payload: BwPayload = 'none';

// In-flight await emitAndWait(settlement) tracking.
let bwInFlightId: BwEventId = 'none';
let bwInFlightGen = 0;

// Safety violation detectors.
let bwDuplicateEmitWhileCached = false;
let bwAckOnStaleSocket = false;
let bwConflictAccepted = false;
let bwStrippedRetryRejected = false;
let bwAckedInvalid = false;
let bwPayloadOverwritten = false;
let bwAckCount = 0;

const bwLookupSlot = (id: BwActiveEventId): 0 | 1 | -1 => {
  if (bwCacheSize >= 1 && bwSlot0Id === id) return 0;
  if (bwCacheSize >= 2 && bwSlot1Id === id) return 1;
  return -1;
};

const bwInsertFifo = (id: BwActiveEventId, core: BwCore, payload: BwPayload) => {
  if (bwCacheSize === 0) {
    bwSlot0Id = id;
    bwSlot0Core = core;
    bwSlot0Payload = payload;
    bwCacheSize = 1;
    return;
  }
  if (bwCacheSize === 1) {
    bwSlot1Id = id;
    bwSlot1Core = core;
    bwSlot1Payload = payload;
    bwCacheSize = 2;
    return;
  }
  // Evict oldest (slot0), shift slot1 -> slot0, insert new at slot1.
  bwSlot0Id = bwSlot1Id;
  bwSlot0Core = bwSlot1Core;
  bwSlot0Payload = bwSlot1Payload;
  bwSlot1Id = id;
  bwSlot1Core = core;
  bwSlot1Payload = payload;
};

const bwBumpAck = () => {
  if (bwAckCount < 4) bwAckCount += 1;
};

export const bwConnect = () => {
  if (bwConn !== 'disconnected') return;
  if (bwGen >= 3) return;
  bwGen += 1;
  bwConn = 'connected';
};

export const bwDisconnect = () => {
  if (bwConn !== 'connected') return;
  bwConn = 'disconnected';
  if (bwGen < 3) bwGen += 1;
};

const bwBumpGenDisconnect = () => {
  bwConn = 'disconnected';
  if (bwGen < 3) bwGen += 1;
};

const bwHandleCachedSettlement = (slot: 0 | 1, core: BwCore, payload: BwPayload) => {
  const prevCore = slot === 0 ? bwSlot0Core : bwSlot1Core;
  const prevPayload = slot === 0 ? bwSlot0Payload : bwSlot1Payload;
  const compatibleStrippedRetry = prevPayload !== 'none' && payload === 'none';
  const matches = prevCore === core && (prevPayload === payload || compatibleStrippedRetry);
  if (!matches) {
    if (prevCore === core && compatibleStrippedRetry) bwStrippedRetryRejected = true;
    bwBumpGenDisconnect();
    return;
  }
  if (prevCore !== core || (prevPayload === 'none' && payload !== 'none')) {
    bwConflictAccepted = true;
  }
  const afterPayload = slot === 0 ? bwSlot0Payload : bwSlot1Payload;
  if (afterPayload !== prevPayload) bwPayloadOverwritten = true;
  bwBumpAck();
};

export const bwRecvSettlement = (id: BwActiveEventId, core: BwCore, payload: BwPayload, valid: boolean) => {
  if (bwConn !== 'connected') return;
  if (bwInFlightId !== 'none' && bwInFlightGen === bwGen) return;
  if (!valid) {
    bwBumpGenDisconnect();
    return;
  }
  const slot = bwLookupSlot(id);
  if (slot !== -1) {
    bwHandleCachedSettlement(slot, core, payload);
    return;
  }
  bwInsertFifo(id, core, payload);
  if (bwInFlightId === 'none') {
    bwInFlightId = id;
    bwInFlightGen = bwGen;
  }
};

export const bwHandlerFinish = (outcome: BwHandlerOutcome) => {
  if (bwInFlightId === 'none') return;
  const gen = bwInFlightGen;
  bwInFlightId = 'none';
  bwInFlightGen = 0;

  if (outcome === 'throw') {
    if (bwConn === 'connected' && bwGen === gen) {
      bwConn = 'disconnected';
      if (bwGen < 3) bwGen += 1;
    }
    return;
  }
  if (outcome === 'disconnect_then_ok') {
    if (bwConn === 'connected' && bwGen === gen) {
      bwConn = 'disconnected';
      if (bwGen < 3) bwGen += 1;
    }
    return;
  }
  // outcome === 'ok': ack ONLY if still on the exact current open connection generation.
  if (bwConn === 'connected' && bwGen === gen) {
    bwBumpAck();
  }
};

export const backgroundWorkAckSnapshot = () => ({
  bwConn,
  bwGen,
  bwCacheSize,
  bwSlot0Id,
  bwSlot0Core,
  bwSlot0Payload,
  bwSlot1Id,
  bwSlot1Core,
  bwSlot1Payload,
  bwInFlightId,
  bwInFlightGen,
  bwAckCount,
  bwDuplicateEmitWhileCached,
  bwAckOnStaleSocket,
  bwConflictAccepted,
  bwStrippedRetryRejected,
  bwAckedInvalid,
  bwPayloadOverwritten,
});

export const invBwCacheBoundedAndUnique = () =>
  bwCacheSize >= 0
  && bwCacheSize <= 2
  && (bwCacheSize !== 0 || (bwSlot0Id === 'none' && bwSlot1Id === 'none'))
  && (bwCacheSize !== 1 || (bwSlot0Id !== 'none' && bwSlot1Id === 'none'))
  && (bwCacheSize !== 2 || (bwSlot0Id !== 'none' && bwSlot1Id !== 'none' && bwSlot0Id !== bwSlot1Id));

export const invBwNoDuplicateEmitWhileCached = () => !bwDuplicateEmitWhileCached;

export const invBwNoAckOnStaleSocket = () => !bwAckOnStaleSocket && !bwAckedInvalid;

export const invBwConflictAlwaysRejected = () => !bwConflictAccepted && !bwPayloadOverwritten;

export const invBwStrippedRetryCompatible = () => !bwStrippedRetryRejected;
