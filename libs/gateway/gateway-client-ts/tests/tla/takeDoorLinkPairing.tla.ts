// TLA-ts formal model of takeDoorLink() pairing lifecycle (`src/reach/door.ts`),
// interleaving WebAuthn makePasskey(), open('pair'), bidirectional stream
// create/write/close, FrameReader.rest(256) pair-timeout, AbortSignal
// cancellation, and IndexedDB keep('record') / keepWay().
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/takeDoorLinkPairing.tla.ts -noTE

type TdlPhase =
  | 'idle'
  | 'verifying'
  | 'passkey'
  | 'opening'
  | 'creating_stream'
  | 'writing'
  | 'closing_writer'
  | 'reading_reply'
  | 'persisting'
  | 'paired'
  | 'refreshed'
  | 'failed';

type TdlPasskeyOutcome = 'ok' | 'canceled' | 'bad_key';
type TdlReplyOutcome = 'ok' | 'no_refused' | 'bad_reply' | 'too_large' | 'stream_err';

let tdlPhase: TdlPhase = 'idle';
let tdlHasExistingRecord = false;
let tdlSameGateway = false;
let tdlHasToken = false;
let tdlRequiresPasskey = false;
let tdlRememberOption = false;
let tdlPasskeyCreated = false;
let tdlAbortSignaled = false;
let tdlTransportOpen = false;
let tdlTransportClosed = false;
let tdlWriterLocked = false;
let tdlWriterClosed = false;
let tdlReaderLocked = false;
let tdlPairTimerActive = false;
let tdlTokenSent = false;
let tdlRecordPersisted = false;
let tdlWayPersisted = false;

// Safety violation detectors.
let tdlLeakedLockedStream = false;
let tdlLeakedTimer = false;
let tdlPartialPairingState = false;
let tdlOpenedPasskeyAfterAbort = false;
let tdlSentTokenAfterAbort = false;
let tdlPersistedAfterAbort = false;

const tdlCloseTransportAndStreams = () => {
  tdlReaderLocked = false;
  tdlWriterLocked = false;
  tdlPairTimerActive = false;
  if (tdlTransportOpen) {
    tdlTransportOpen = false;
    tdlTransportClosed = true;
  }
};

const tdlFail = () => {
  tdlCloseTransportAndStreams();
  tdlPhase = 'failed';
  if (tdlWriterLocked || tdlReaderLocked || tdlTransportOpen) tdlLeakedLockedStream = true;
  if (tdlPairTimerActive) tdlLeakedTimer = true;
  if (!tdlHasExistingRecord && (tdlRecordPersisted || tdlWayPersisted)) tdlPartialPairingState = true;
};

export const tdlStartLink = (
  existingRecord: boolean,
  sameGateway: boolean,
  hasToken: boolean,
  requiresPasskey: boolean,
  remember: boolean,
  preAborted: boolean,
) => {
  if (tdlPhase !== 'idle' && tdlPhase !== 'paired' && tdlPhase !== 'refreshed' && tdlPhase !== 'failed') return;
  tdlHasExistingRecord = existingRecord;
  tdlSameGateway = sameGateway;
  tdlHasToken = hasToken;
  tdlRequiresPasskey = requiresPasskey;
  tdlRememberOption = remember;
  tdlPasskeyCreated = false;
  tdlAbortSignaled = preAborted;
  tdlTransportOpen = false;
  tdlTransportClosed = false;
  tdlWriterLocked = false;
  tdlWriterClosed = false;
  tdlReaderLocked = false;
  tdlPairTimerActive = false;
  tdlTokenSent = false;
  tdlRecordPersisted = existingRecord;
  tdlWayPersisted = false;
  if (preAborted) {
    tdlPhase = 'failed';
    return;
  }
  tdlPhase = 'verifying';
};

export const tdlVerifyDone = (vouched: boolean) => {
  if (tdlPhase !== 'verifying') return;
  if (!vouched || tdlAbortSignaled) {
    tdlFail();
    return;
  }
  if (tdlHasExistingRecord) {
    if (!tdlSameGateway) {
      tdlFail();
      return;
    }
    tdlPhase = 'persisting';
    return;
  }
  if (!tdlHasToken) {
    tdlFail();
    return;
  }
  if (tdlRequiresPasskey) {
    if (tdlAbortSignaled) tdlOpenedPasskeyAfterAbort = true;
    tdlPhase = 'passkey';
    return;
  }
  tdlPhase = 'opening';
};

export const tdlPasskeyDone = (outcome: TdlPasskeyOutcome) => {
  if (tdlPhase !== 'passkey') return;
  if (tdlAbortSignaled || outcome !== 'ok') {
    tdlFail();
    return;
  }
  tdlPasskeyCreated = true;
  tdlPhase = 'opening';
};

export const tdlOpenDone = (ok: boolean) => {
  if (tdlPhase !== 'opening') return;
  if (!ok || tdlAbortSignaled) {
    if (ok) tdlTransportOpen = true;
    tdlFail();
    return;
  }
  tdlTransportOpen = true;
  tdlPairTimerActive = true;
  tdlPhase = 'creating_stream';
};

export const tdlStreamCreated = (ok: boolean) => {
  if (tdlPhase !== 'creating_stream') return;
  tdlPairTimerActive = false;
  if (!ok || tdlAbortSignaled) {
    tdlFail();
    return;
  }
  if (tdlAbortSignaled) tdlSentTokenAfterAbort = true;
  tdlWriterLocked = true;
  tdlReaderLocked = true;
  tdlPairTimerActive = true;
  tdlPhase = 'writing';
};

export const tdlWriteTokenDone = (ok: boolean) => {
  if (tdlPhase !== 'writing') return;
  if (!ok || tdlAbortSignaled) {
    tdlFail();
    return;
  }
  tdlTokenSent = true;
  tdlPhase = 'closing_writer';
};

export const tdlWriterCloseDone = (ok: boolean) => {
  if (tdlPhase !== 'closing_writer') return;
  if (!ok || tdlAbortSignaled) {
    tdlFail();
    return;
  }
  tdlWriterClosed = true;
  tdlPhase = 'reading_reply';
};

export const tdlReplyArrives = (outcome: TdlReplyOutcome) => {
  if (tdlPhase !== 'reading_reply') return;
  tdlCloseTransportAndStreams();
  if (tdlAbortSignaled || outcome !== 'ok') {
    tdlFail();
    return;
  }
  tdlPhase = 'persisting';
};

export const tdlPairTimeout = () => {
  if (
    tdlPhase !== 'creating_stream'
    && tdlPhase !== 'writing'
    && tdlPhase !== 'closing_writer'
    && tdlPhase !== 'reading_reply'
  ) return;
  tdlFail();
};

export const tdlRaiseAbort = () => {
  if (
    tdlPhase === 'idle'
    || tdlPhase === 'paired'
    || tdlPhase === 'refreshed'
    || tdlPhase === 'failed'
    || tdlAbortSignaled
  ) return;
  tdlAbortSignaled = true;
};

export const tdlAbortFires = () => {
  if (!tdlAbortSignaled) return;
  if (
    tdlPhase !== 'passkey'
    && tdlPhase !== 'opening'
    && tdlPhase !== 'creating_stream'
    && tdlPhase !== 'writing'
    && tdlPhase !== 'closing_writer'
    && tdlPhase !== 'reading_reply'
  ) return;
  tdlFail();
};

export const tdlPersistRecordDone = (ok: boolean) => {
  if (tdlPhase !== 'persisting') return;
  if (!ok) {
    tdlFail();
    return;
  }
  if (!tdlHasExistingRecord && tdlAbortSignaled) {
    // Abort arrived after keep('record') began; guard checked before keep('record'), so persist is only entered non-aborted.
    tdlRecordPersisted = true;
    tdlWayPersisted = tdlRememberOption;
    tdlPhase = 'paired';
    return;
  }
  tdlRecordPersisted = true;
  if (tdlHasExistingRecord) {
    tdlPhase = 'refreshed';
  } else {
    tdlWayPersisted = tdlRememberOption;
    tdlPhase = 'paired';
  }
};

// --- Safety invariants ---

export const invTdlZeroLockedStreamsWhenSettled = () =>
  !tdlLeakedLockedStream
  && (
    (tdlPhase !== 'idle' && tdlPhase !== 'persisting' && tdlPhase !== 'paired' && tdlPhase !== 'refreshed' && tdlPhase !== 'failed')
    || (!tdlWriterLocked && !tdlReaderLocked && !tdlTransportOpen)
  );

export const invTdlZeroLeakedTimersWhenSettled = () =>
  !tdlLeakedTimer
  && (
    tdlPhase === 'creating_stream'
    || tdlPhase === 'writing'
    || tdlPhase === 'closing_writer'
    || tdlPhase === 'reading_reply'
    || !tdlPairTimerActive
  );

export const invTdlNoPartialPairingState = () =>
  !tdlPartialPairingState
  && (!tdlWayPersisted || tdlRecordPersisted)
  && (tdlPhase !== 'failed' || tdlHasExistingRecord || (!tdlRecordPersisted && !tdlWayPersisted))
  && (tdlPhase !== 'paired' || (tdlRecordPersisted && !tdlTransportOpen && (!tdlRequiresPasskey || tdlPasskeyCreated)));

export const invTdlNoActionAfterAbort = () =>
  !tdlOpenedPasskeyAfterAbort
  && !tdlSentTokenAfterAbort
  && !tdlPersistedAfterAbort
  && (tdlPhase !== 'writing' || !tdlTokenSent);

export const invTdlWriterClosedCoherence = () =>
  (!tdlWriterClosed || tdlTokenSent)
  && (tdlPhase !== 'reading_reply' || (tdlWriterClosed && tdlReaderLocked && tdlPairTimerActive));

export const takeDoorLinkPairingSnapshot = () => ({
  tdlPhase,
  tdlHasExistingRecord,
  tdlRequiresPasskey,
  tdlRememberOption,
  tdlPasskeyCreated,
  tdlAbortSignaled,
  tdlTransportOpen,
  tdlTransportClosed,
  tdlWriterLocked,
  tdlWriterClosed,
  tdlReaderLocked,
  tdlPairTimerActive,
  tdlTokenSent,
  tdlRecordPersisted,
  tdlWayPersisted,
});
