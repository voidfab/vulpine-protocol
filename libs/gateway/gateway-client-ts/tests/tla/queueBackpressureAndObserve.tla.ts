// TLA-ts formal model of VoiceGatewayClient enqueueGatewayMessage queue/byte
// backpressure accounting (with finally decrements across epoch-skipped
// audio_reset frames & rejections) AND observingSessionId isolation across
// observe_started/observe_ended/observe_lagged/observed, session_started,
// audio_reset, and reconnects (`src/index.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/queueBackpressureAndObserve.tla.ts -noTE

type QoConn = 'idle' | 'bound' | 'retired';
type QoSession = 'none' | 's1';
type QoObserve = 'none' | 's1' | 's2';
type QoMsgBytes = 1 | 2;
type QoFrameKind =
  | 'none'
  | 'data'
  | 'reject'
  | 'session_s1'
  | 'obs_start_s1'
  | 'obs_start_s2'
  | 'obs_end_s1'
  | 'obs_end_s2'
  | 'obs_lag_null'
  | 'observed_s1'
  | 'observed_s2';
type QoActiveFrameKind = Exclude<QoFrameKind, 'none'>;

const QO_MAX_MESSAGES = 2;
const QO_MAX_BYTES = 3;

let qoConn: QoConn = 'idle';
let qoEpoch = 0;
let qoPendingCount = 0;
let qoPendingBytes = 0;

let qoSlot0Kind: QoFrameKind = 'none';
let qoSlot0Bytes = 0;
let qoSlot0Epoch = 0;
let qoSlot1Kind: QoFrameKind = 'none';
let qoSlot1Bytes = 0;
let qoSlot1Epoch = 0;

let qoSessionId: QoSession = 'none';
let qoObservingId: QoObserve = 'none';
let qoPendingAudio = 0;

// Safety violation detectors.
let qoCountOrByteLeak = false;
let qoLeakedObservedEvent = false;
let qoObserveMutatedOwnMedia = false;
let qoSelfObserveStuck = false;

const qoRetire = () => {
  if (qoConn !== 'bound') return;
  qoConn = 'retired';
  if (qoEpoch < 2) qoEpoch += 1;
  qoSessionId = 'none';
  qoObservingId = 'none';
  qoPendingAudio = 0;
};

const qoEnqueue = (kind: QoActiveFrameKind, bytes: QoMsgBytes) => {
  if (qoConn !== 'bound') return;
  if (qoPendingCount >= QO_MAX_MESSAGES || bytes > QO_MAX_BYTES - qoPendingBytes) {
    qoRetire();
    return;
  }
  qoPendingCount += 1;
  qoPendingBytes += bytes;
  if (qoSlot0Kind === 'none') {
    qoSlot0Kind = kind;
    qoSlot0Bytes = bytes;
    qoSlot0Epoch = qoEpoch;
  } else {
    qoSlot1Kind = kind;
    qoSlot1Bytes = bytes;
    qoSlot1Epoch = qoEpoch;
  }
};

export const qoConnectAndBind = () => {
  if (qoConn === 'bound') return;
  // Fresh WebSocket has fresh WeakMap queue/epoch/backpressure entries.
  qoConn = 'bound';
  qoEpoch = 0;
  qoPendingCount = 0;
  qoPendingBytes = 0;
  qoSlot0Kind = 'none';
  qoSlot0Bytes = 0;
  qoSlot0Epoch = 0;
  qoSlot1Kind = 'none';
  qoSlot1Bytes = 0;
  qoSlot1Epoch = 0;
  qoSessionId = 'none';
  qoObservingId = 'none';
  qoPendingAudio = 0;
};

export const qoEnqueueData = (bytes: QoMsgBytes, willReject: boolean) => {
  qoEnqueue(willReject ? 'reject' : 'data', bytes);
};

export const qoEnqueueSessionS1 = () => {
  qoEnqueue('session_s1', 1);
};

export const qoEnqueueObserve = (
  kind:
    | 'obs_start_s1'
    | 'obs_start_s2'
    | 'obs_end_s1'
    | 'obs_end_s2'
    | 'obs_lag_null'
    | 'observed_s1'
    | 'observed_s2',
) => {
  qoEnqueue(kind, 1);
};

export const qoImmediateAudioReset = () => {
  if (qoConn !== 'bound') return;
  if (qoEpoch < 2) qoEpoch += 1;
  qoPendingAudio = 0;
};

const qoApplyObserveStart = (target: QoObserve) => {
  const audioBefore = qoPendingAudio;
  const sessBefore = qoSessionId;
  if (target !== qoSessionId) qoObservingId = target;
  if (qoPendingAudio !== audioBefore || qoSessionId !== sessBefore) qoObserveMutatedOwnMedia = true;
};

const qoApplyObserveEnd = (target: QoObserve) => {
  if (target !== qoSessionId && qoObservingId === target) qoObservingId = 'none';
};

const qoApplyObservedEvent = (target: QoObserve) => {
  const audioBefore = qoPendingAudio;
  const sessBefore = qoSessionId;
  if (target === qoObservingId && target !== qoSessionId) {
    if (qoObservingId === 'none' || target === qoSessionId) qoLeakedObservedEvent = true;
  }
  if (qoPendingAudio !== audioBefore || qoSessionId !== sessBefore) qoObserveMutatedOwnMedia = true;
};

const qoApplyObserveFrame = (kind: QoActiveFrameKind) => {
  if (kind === 'obs_start_s1') qoApplyObserveStart('s1');
  else if (kind === 'obs_start_s2') qoApplyObserveStart('s2');
  else if (kind === 'obs_end_s1') qoApplyObserveEnd('s1');
  else if (kind === 'obs_end_s2') qoApplyObserveEnd('s2');
  else if (kind === 'observed_s1') qoApplyObservedEvent('s1');
  else if (kind === 'observed_s2') qoApplyObservedEvent('s2');
  // obs_lag_null is always dropped because null is never a valid observed session id.
};

const qoApplyFrame = (kind: QoActiveFrameKind) => {
  if (kind === 'reject') {
    qoRetire();
  } else if (kind === 'data') {
    if (qoPendingAudio === 0) qoPendingAudio = 1;
  } else if (kind === 'session_s1') {
    qoSessionId = 's1';
    qoPendingAudio = 0;
    if (qoObservingId === qoSessionId) qoObservingId = 'none';
  } else {
    qoApplyObserveFrame(kind);
  }
  if (qoSessionId !== 'none' && qoObservingId === qoSessionId) qoSelfObserveStuck = true;
};

export const qoProcessHead = () => {
  if (qoSlot0Kind === 'none') return;
  const kind = qoSlot0Kind;
  const bytes = qoSlot0Bytes;
  const epoch = qoSlot0Epoch;

  qoSlot0Kind = qoSlot1Kind;
  qoSlot0Bytes = qoSlot1Bytes;
  qoSlot0Epoch = qoSlot1Epoch;
  qoSlot1Kind = 'none';
  qoSlot1Bytes = 0;
  qoSlot1Epoch = 0;

  if (qoConn === 'bound' && epoch === qoEpoch) {
    qoApplyFrame(kind);
  }

  // finally: always decrement pending counts and bytes on normal, skipped, or rejected processing.
  qoPendingCount -= 1;
  qoPendingBytes -= bytes;
  if (qoPendingCount < 0 || qoPendingBytes < 0) qoCountOrByteLeak = true;
};

export const qoDisconnect = () => {
  if (qoConn !== 'bound') return;
  qoConn = 'idle';
  if (qoEpoch < 2) qoEpoch += 1;
  qoSessionId = 'none';
  qoObservingId = 'none';
  qoPendingAudio = 0;
};

export const queueObserveSnapshot = () => ({
  qoConn,
  qoEpoch,
  qoPendingCount,
  qoPendingBytes,
  qoSlot0Kind,
  qoSlot0Bytes,
  qoSlot1Kind,
  qoSlot1Bytes,
  qoSessionId,
  qoObservingId,
  qoPendingAudio,
  qoCountOrByteLeak,
  qoLeakedObservedEvent,
  qoObserveMutatedOwnMedia,
  qoSelfObserveStuck,
});

export const invQoQueueBoundsExact = () => {
  const expectedCount = (qoSlot0Kind !== 'none' ? 1 : 0) + (qoSlot1Kind !== 'none' ? 1 : 0);
  const expectedBytes = qoSlot0Bytes + qoSlot1Bytes;
  return qoPendingCount >= 0
    && qoPendingCount <= QO_MAX_MESSAGES
    && qoPendingBytes >= 0
    && qoPendingBytes <= QO_MAX_BYTES
    && qoPendingCount === expectedCount
    && qoPendingBytes === expectedBytes
    && (qoSlot0Kind !== 'none' || (qoSlot0Bytes === 0 && qoSlot1Kind === 'none' && qoSlot1Bytes === 0));
};

export const invQoZeroLeakWhenDrained = () =>
  (qoSlot0Kind !== 'none' || qoSlot1Kind !== 'none') || (qoPendingCount === 0 && qoPendingBytes === 0);

export const invQoNoCountOrByteAccountingError = () => !qoCountOrByteLeak;

export const invQoObserveIsolatedFromOwnSession = () =>
  !qoSelfObserveStuck && (qoSessionId === 'none' || qoObservingId !== qoSessionId);

export const invQoObserveCleanWhenNotBound = () =>
  qoConn === 'bound' || (qoObservingId === 'none' && qoSessionId === 'none' && qoPendingAudio === 0);

export const invQoNoLeakedOrCorruptedObserveEvents = () =>
  !qoLeakedObservedEvent && !qoObserveMutatedOwnMedia;
