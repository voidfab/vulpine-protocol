// TLA-ts formal model of DoorVoice.open() knock/hello 15s timeout, AbortSignal
// cancellation, and refusal interleavings with RtcDoorTransport stream entry
// reaping (`src/reach/door.ts`, `src/reach/doorRtc.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/doorVoiceOpenCancel.tla.ts -noTE

type DvoPhase =
  | 'idle'
  | 'dialing'
  | 'knock_incoming'
  | 'knock_io'
  | 'voice_stream'
  | 'voice_hello'
  | 'open'
  | 'failed';

type DvoKnockFail = 'bad_challenge' | 'unpinned' | 'refused' | 'bad_verdict' | 'eof';
type DvoHelloFail = 'write_fail' | 'refused' | 'bad_json' | 'eof';
type DvoRtcPeerEvent = 'knock_fin' | 'knock_stop' | 'ctrl_fin' | 'ctrl_stop' | 'peer_close';

let dvoPhase: DvoPhase = 'idle';
let dvoTransportOpen = false;
let dvoTransportClosed = false;
let dvoAbortSignaled = false;
let dvoAbortListenerActive = false;

// Stream lock & RtcDoorTransport per-side entry state (reader open + writer open + peer stopped).
let dvoIncomingLocked = false;
let dvoKnockReadLocked = false;
let dvoKnockWriteLocked = false;
let dvoKnockEntryReaderOpen = false;
let dvoKnockEntryWriteClosed = false;
let dvoKnockEntryPeerStopped = false;
let dvoKnockEntryPresent = false;

let dvoDgramWriteLocked = false;
let dvoControlReadLocked = false;
let dvoControlWriteLocked = false;
let dvoControlEntryReaderOpen = false;
let dvoControlEntryWriteClosed = false;
let dvoControlEntryPeerStopped = false;
let dvoControlEntryPresent = false;

// Pending readers, timeout timers, and RtcDoorTransport close-linger timer.
let dvoPendingReaders = 0;
let dvoKnockTimerActive = false;
let dvoVoiceTimerActive = false;
let dvoLingerTimerActive = false;

// Safety violation detectors.
let dvoLeakedLockedStream = false;
let dvoLeakedReader = false;
let dvoLeakedTimer = false;
let dvoLeakedKnockEntry = false;
let dvoOpenedAfterAbort = false;

const dvoReapKnockEntry = () => {
  if (!dvoKnockEntryPresent) return;
  if (!dvoKnockEntryReaderOpen && (dvoKnockEntryWriteClosed || dvoKnockEntryPeerStopped)) {
    dvoKnockEntryPresent = false;
  }
};

const dvoReapControlEntry = () => {
  if (!dvoControlEntryPresent) return;
  if (!dvoControlEntryReaderOpen && (dvoControlEntryWriteClosed || dvoControlEntryPeerStopped)) {
    dvoControlEntryPresent = false;
  }
};

const dvoReleaseKnockStream = () => {
  if (dvoKnockReadLocked) {
    dvoKnockReadLocked = false;
    if (dvoPendingReaders > 0) dvoPendingReaders -= 1;
    dvoKnockEntryReaderOpen = false;
  }
  if (dvoKnockWriteLocked) {
    dvoKnockWriteLocked = false;
    dvoKnockEntryWriteClosed = true;
  }
  dvoReapKnockEntry();
};

const dvoFailAndCleanup = (withLinger: boolean) => {
  if (dvoIncomingLocked) {
    dvoIncomingLocked = false;
    if (dvoPendingReaders > 0) dvoPendingReaders -= 1;
  }
  dvoReleaseKnockStream();
  if (dvoControlReadLocked) {
    dvoControlReadLocked = false;
    if (dvoPendingReaders > 0) dvoPendingReaders -= 1;
    dvoControlEntryReaderOpen = false;
  }
  if (dvoControlWriteLocked) {
    dvoControlWriteLocked = false;
    dvoControlEntryWriteClosed = true;
  }
  dvoReapControlEntry();
  dvoDgramWriteLocked = false;
  dvoKnockTimerActive = false;
  dvoVoiceTimerActive = false;
  dvoAbortListenerActive = false;
  if (dvoTransportOpen) {
    dvoTransportOpen = false;
    dvoTransportClosed = true;
    dvoLingerTimerActive = withLinger;
  }
  // transport.close() calls release(), clearing all RtcDoorTransport entries.
  dvoKnockEntryReaderOpen = false;
  dvoKnockEntryPresent = false;
  dvoControlEntryReaderOpen = false;
  dvoControlEntryPresent = false;
  dvoPhase = 'failed';
  if (
    dvoIncomingLocked
    || dvoKnockReadLocked
    || dvoKnockWriteLocked
    || dvoDgramWriteLocked
    || dvoControlReadLocked
    || dvoControlWriteLocked
  ) {
    dvoLeakedLockedStream = true;
  }
  if (dvoPendingReaders !== 0) dvoLeakedReader = true;
  if (dvoKnockTimerActive || dvoVoiceTimerActive || dvoAbortListenerActive) dvoLeakedTimer = true;
};

export const dvoStartOpen = (preAborted: boolean) => {
  if (dvoPhase !== 'idle' && dvoPhase !== 'failed') return;
  if (dvoLingerTimerActive) return;
  dvoTransportOpen = false;
  dvoTransportClosed = false;
  dvoAbortSignaled = preAborted;
  dvoAbortListenerActive = false;
  dvoIncomingLocked = false;
  dvoKnockReadLocked = false;
  dvoKnockWriteLocked = false;
  dvoKnockEntryReaderOpen = false;
  dvoKnockEntryWriteClosed = false;
  dvoKnockEntryPeerStopped = false;
  dvoKnockEntryPresent = false;
  dvoDgramWriteLocked = false;
  dvoControlReadLocked = false;
  dvoControlWriteLocked = false;
  dvoControlEntryReaderOpen = false;
  dvoControlEntryWriteClosed = false;
  dvoControlEntryPeerStopped = false;
  dvoControlEntryPresent = false;
  dvoPendingReaders = 0;
  dvoKnockTimerActive = false;
  dvoVoiceTimerActive = false;
  if (preAborted) {
    dvoPhase = 'failed';
    return;
  }
  dvoPhase = 'dialing';
  dvoAbortListenerActive = true;
};

export const dvoDialSucceeds = () => {
  if (dvoPhase !== 'dialing') return;
  dvoTransportOpen = true;
  if (dvoAbortSignaled) {
    dvoFailAndCleanup(false);
    return;
  }
  dvoPhase = 'knock_incoming';
  dvoIncomingLocked = true;
  dvoPendingReaders += 1;
  dvoKnockTimerActive = true;
};

export const dvoDialFails = () => {
  if (dvoPhase !== 'dialing') return;
  dvoFailAndCleanup(false);
};

export const dvoKnockIncomingArrives = (eof: boolean) => {
  if (dvoPhase !== 'knock_incoming') return;
  dvoIncomingLocked = false;
  if (dvoPendingReaders > 0) dvoPendingReaders -= 1;
  if (eof || dvoAbortSignaled) {
    dvoFailAndCleanup(false);
    return;
  }
  dvoKnockEntryPresent = true;
  dvoKnockEntryReaderOpen = true;
  dvoKnockEntryWriteClosed = false;
  dvoKnockEntryPeerStopped = false;
  dvoKnockReadLocked = true;
  dvoKnockWriteLocked = true;
  dvoPendingReaders += 1;
  dvoPhase = 'knock_io';
};

export const dvoKnockFails = (_reason: DvoKnockFail) => {
  if (dvoPhase !== 'knock_io') return;
  dvoFailAndCleanup(true);
};

export const dvoKnockTimeout = () => {
  if (dvoPhase !== 'knock_incoming' && dvoPhase !== 'knock_io') return;
  dvoFailAndCleanup(true);
};

export const dvoKnockAdmitted = (hasDatagrams: boolean) => {
  if (dvoPhase !== 'knock_io') return;
  dvoKnockTimerActive = false;
  dvoReleaseKnockStream();
  if (dvoKnockEntryPresent) dvoLeakedKnockEntry = true;
  if (dvoAbortSignaled || !hasDatagrams) {
    dvoFailAndCleanup(false);
    return;
  }
  dvoDgramWriteLocked = true;
  dvoVoiceTimerActive = true;
  dvoPhase = 'voice_stream';
};

export const dvoVoiceStreamCreated = (createFails: boolean) => {
  if (dvoPhase !== 'voice_stream') return;
  dvoVoiceTimerActive = false;
  if (createFails || dvoAbortSignaled) {
    dvoFailAndCleanup(false);
    return;
  }
  dvoControlEntryPresent = true;
  dvoControlEntryReaderOpen = true;
  dvoControlEntryWriteClosed = false;
  dvoControlEntryPeerStopped = false;
  dvoControlWriteLocked = true;
  dvoControlReadLocked = true;
  dvoPendingReaders += 1;
  dvoVoiceTimerActive = true;
  dvoPhase = 'voice_hello';
};

export const dvoVoiceHelloTimeout = () => {
  if (dvoPhase !== 'voice_stream' && dvoPhase !== 'voice_hello') return;
  dvoFailAndCleanup(true);
};

export const dvoVoiceHelloFails = (_reason: DvoHelloFail) => {
  if (dvoPhase !== 'voice_hello') return;
  dvoFailAndCleanup(true);
};

export const dvoVoiceHelloAccepted = () => {
  if (dvoPhase !== 'voice_hello') return;
  dvoVoiceTimerActive = false;
  dvoAbortListenerActive = false;
  if (dvoAbortSignaled) {
    dvoFailAndCleanup(true);
    return;
  }
  if (dvoAbortSignaled) dvoOpenedAfterAbort = true;
  dvoPhase = 'open';
};

export const dvoRaiseAbort = () => {
  // Async race: AbortSignal flips before the in-flight await observes it.
  if (dvoPhase === 'idle' || dvoPhase === 'open' || dvoPhase === 'failed' || dvoAbortSignaled) return;
  dvoAbortSignaled = true;
};

export const dvoAbortHandlerRuns = () => {
  if (!dvoAbortSignaled || dvoPhase === 'idle' || dvoPhase === 'open' || dvoPhase === 'failed') return;
  dvoFailAndCleanup(true);
};

export const dvoRtcPeerFrame = (ev: DvoRtcPeerEvent) => {
  if (!dvoTransportOpen) return;
  if (ev === 'knock_fin' && dvoKnockEntryPresent) {
    dvoKnockEntryReaderOpen = false;
    dvoReapKnockEntry();
    return;
  }
  if (ev === 'knock_stop' && dvoKnockEntryPresent) {
    dvoKnockEntryPeerStopped = true;
    dvoReapKnockEntry();
    return;
  }
  if (ev === 'ctrl_fin' && dvoControlEntryPresent) {
    dvoControlEntryReaderOpen = false;
    dvoReapControlEntry();
    return;
  }
  if (ev === 'ctrl_stop' && dvoControlEntryPresent) {
    dvoControlEntryPeerStopped = true;
    dvoReapControlEntry();
    return;
  }
  if (ev === 'peer_close') {
    dvoFailAndCleanup(false);
  }
};

export const dvoLingerComplete = () => {
  if (!dvoLingerTimerActive) return;
  dvoLingerTimerActive = false;
};

export const dvoCloseOpenVoice = () => {
  if (dvoPhase !== 'open') return;
  dvoFailAndCleanup(true);
};

// --- Safety invariants ---

export const invDvoZeroLockedStreamsWhenSettled = () =>
  !dvoLeakedLockedStream
  && (
    dvoPhase !== 'failed'
    || (
      !dvoIncomingLocked
      && !dvoKnockReadLocked
      && !dvoKnockWriteLocked
      && !dvoDgramWriteLocked
      && !dvoControlReadLocked
      && !dvoControlWriteLocked
    )
  )
  && (
    (dvoPhase !== 'voice_stream' && dvoPhase !== 'voice_hello' && dvoPhase !== 'open')
    || (!dvoIncomingLocked && !dvoKnockReadLocked && !dvoKnockWriteLocked)
  );

export const invDvoZeroLingeringReadersWhenSettled = () =>
  !dvoLeakedReader
  && dvoPendingReaders >= 0
  && dvoPendingReaders <= 1
  && (dvoPhase !== 'failed' || dvoPendingReaders === 0);

export const invDvoZeroLeakedTimersWhenSettled = () =>
  !dvoLeakedTimer
  && (
    (dvoPhase !== 'idle' && dvoPhase !== 'open' && dvoPhase !== 'failed')
    || (!dvoKnockTimerActive && !dvoVoiceTimerActive && !dvoAbortListenerActive)
  );

export const invDvoRtcEntriesReapedOnFailAndKnock = () =>
  !dvoLeakedKnockEntry
  && (dvoPhase !== 'failed' || (!dvoKnockEntryPresent && !dvoControlEntryPresent && !dvoTransportOpen))
  && (
    (dvoPhase !== 'voice_stream' && dvoPhase !== 'voice_hello' && dvoPhase !== 'open')
    || !dvoKnockEntryPresent
  );

export const invDvoNoOpenVoiceAfterAbort = () =>
  !dvoOpenedAfterAbort && (dvoPhase !== 'open' || (!dvoAbortSignaled && dvoTransportOpen && !dvoKnockEntryPresent));

export const doorVoiceOpenCancelSnapshot = () => ({
  dvoPhase,
  dvoTransportOpen,
  dvoTransportClosed,
  dvoAbortSignaled,
  dvoAbortListenerActive,
  dvoIncomingLocked,
  dvoKnockReadLocked,
  dvoKnockWriteLocked,
  dvoKnockEntryPresent,
  dvoDgramWriteLocked,
  dvoControlReadLocked,
  dvoControlWriteLocked,
  dvoControlEntryPresent,
  dvoPendingReaders,
  dvoKnockTimerActive,
  dvoVoiceTimerActive,
  dvoLingerTimerActive,
});
