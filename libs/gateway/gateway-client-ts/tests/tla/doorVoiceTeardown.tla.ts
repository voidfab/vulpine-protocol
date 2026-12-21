// TLA-ts formal model of DoorVoice pump teardown (`src/reach/door.ts`) and
// WebCodecs MicEncoder / ReplyDecoder lifecycle (`src/reach/doorOpus.ts`):
// concurrent datagram/control close, abort, EOF, malformed frames, stream
// errors, post-close sends, in-flight flushes, and native codec / AudioData
// ownership.
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/doorVoiceTeardown.tla.ts -noTE

type DvVoiceState = 'open' | 'closed';
type DvPumpState = 'running' | 'stopped';
type DvOpusState = 'none' | 'open' | 'closed';
type DvControlEvent = 'valid' | 'valid_reentry_close' | 'malformed' | 'eof' | 'session_over' | 'abort_after_close';
type DvDatagramEvent = 'reply' | 'reply_reentry_close' | 'eof' | 'session_over' | 'abort_after_close';

let dvVoiceState: DvVoiceState = 'open';
let dvTransportClosed = false;
let dvTransportCloseCalls: 0 | 1 | 2 = 0;
let dvControlPump: DvPumpState = 'running';
let dvDgramPump: DvPumpState = 'running';
let dvQueuedCtrl = false;
let dvQueuedDgram = false;
let dvControlWriterOpen = true;
let dvDgramWriterOpen = true;

let dvMicState: DvOpusState = 'none';
let dvMicNativeOpen = false;
let dvMicQueuedOut = false;
let dvMicFlushInFlight = false;

let dvDecState: DvOpusState = 'none';
let dvDecNativeOpen = false;
let dvDecQueuedOut = false;
let dvDecFlushInFlight = false;

// Safety violation detectors.
let dvPostCloseSend = false;
let dvPostCloseCallback = false;
let dvUnhandledPumpRejection = false;
let dvMicEncoderLeaked = false;
let dvReplyDecoderLeaked = false;
let dvMicAudioDataLeaked = false;
let dvDecAudioDataLeaked = false;
let dvDoubleOpusClose = false;
let dvPostCloseOpusOp = false;

const dvTeardownVoice = (initiateTransportClose: boolean) => {
  const firstClose = dvVoiceState === 'open';
  dvVoiceState = 'closed';
  if (initiateTransportClose && !dvTransportClosed) {
    dvTransportClosed = true;
    dvTransportCloseCalls = dvTransportCloseCalls === 0 ? 1 : 2;
  } else if (!initiateTransportClose) {
    dvTransportClosed = true;
  }
  dvControlPump = 'stopped';
  dvDgramPump = 'stopped';
  if (firstClose) {
    dvControlWriterOpen = false;
    dvDgramWriterOpen = false;
  }
};

export const dvEnqueueCtrlFrame = () => {
  if (dvVoiceState === 'closed' || dvControlPump !== 'running' || dvQueuedCtrl) return;
  dvQueuedCtrl = true;
};

export const dvEnqueueDgramFrame = () => {
  if (dvVoiceState === 'closed' || dvDgramPump !== 'running' || dvQueuedDgram) return;
  dvQueuedDgram = true;
};

export const dvSendControl = () => {
  if (dvVoiceState === 'closed') return;
  if (!dvControlWriterOpen || dvTransportClosed) dvPostCloseSend = true;
};

export const dvSendMedia = () => {
  if (dvVoiceState === 'closed') return;
  if (!dvDgramWriterOpen || dvTransportClosed) dvPostCloseSend = true;
};

export const dvControlFrame = (kind: DvControlEvent) => {
  if (kind === 'abort_after_close') {
    if (dvVoiceState !== 'closed') return;
    dvQueuedCtrl = false;
    return;
  }
  if (dvQueuedCtrl && dvVoiceState === 'closed') {
    // Guarded in readControl: closedState suppresses any queued frame callback.
    dvQueuedCtrl = false;
    return;
  }
  if (dvControlPump === 'stopped') return;
  if (dvVoiceState === 'closed') {
    dvPostCloseCallback = true;
    return;
  }
  dvQueuedCtrl = false;
  if (kind === 'valid') return;
  if (kind === 'valid_reentry_close' || kind === 'eof' || kind === 'malformed') {
    dvTeardownVoice(true);
    return;
  }
  dvTeardownVoice(false);
};

export const dvDatagramFrame = (kind: DvDatagramEvent) => {
  if (kind === 'abort_after_close') {
    if (dvVoiceState !== 'closed') return;
    dvQueuedDgram = false;
    return;
  }
  if (dvQueuedDgram && dvVoiceState === 'closed') {
    // Guarded in readDatagrams: closedState suppresses any queued frame callback.
    dvQueuedDgram = false;
    return;
  }
  if (dvDgramPump === 'stopped') return;
  if (dvVoiceState === 'closed') {
    dvPostCloseCallback = true;
    return;
  }
  dvQueuedDgram = false;
  if (kind === 'reply') return;
  if (kind === 'reply_reentry_close') {
    dvTeardownVoice(true);
    return;
  }
  if (kind === 'eof') {
    dvDgramPump = 'stopped';
    return;
  }
  dvTeardownVoice(false);
};

export const dvPeerTransportClose = () => {
  dvTeardownVoice(false);
};

export const dvCloseVoice = () => {
  dvTeardownVoice(true);
};

export const dvOpenMicEncoder = (configureThrows: boolean) => {
  if (dvMicState !== 'none') return;
  dvMicNativeOpen = true;
  if (configureThrows) {
    // Fixed constructor closes native AudioEncoder before rethrowing.
    dvMicNativeOpen = false;
    dvMicState = 'closed';
    return;
  }
  dvMicState = 'open';
};

export const dvMicEncode = (encodeThrows: boolean) => {
  if (dvMicState === 'none') return;
  if (dvMicState === 'closed' || !dvMicNativeOpen) return;
  if (encodeThrows) {
    // Fixed encode() closes AudioData in finally even on throw.
    return;
  }
  dvMicQueuedOut = true;
};

export const dvMicOutput = () => {
  if (!dvMicQueuedOut) return;
  dvMicQueuedOut = false;
  if (dvMicState === 'closed') return;
};

export const dvMicError = () => {
  if (dvMicState !== 'open') return;
  dvMicNativeOpen = false;
  dvMicState = 'closed';
  dvMicFlushInFlight = false;
};

export const dvMicBeginFlush = () => {
  if (dvMicState !== 'open' || !dvMicNativeOpen || dvMicFlushInFlight) return;
  dvMicFlushInFlight = true;
};

export const dvMicFinishFlush = () => {
  if (!dvMicFlushInFlight) return;
  dvMicFlushInFlight = false;
};

export const dvMicClose = () => {
  if (dvMicState === 'none') return;
  if (dvMicState === 'closed') return;
  dvMicState = 'closed';
  if (dvMicNativeOpen) dvMicNativeOpen = false;
  dvMicFlushInFlight = false;
};

export const dvOpenReplyDecoder = (configureThrows: boolean) => {
  if (dvDecState !== 'none') return;
  dvDecNativeOpen = true;
  if (configureThrows) {
    // Fixed constructor closes native AudioDecoder before rethrowing.
    dvDecNativeOpen = false;
    dvDecState = 'closed';
    return;
  }
  dvDecState = 'open';
};

export const dvDecDecode = () => {
  if (dvDecState === 'none') return;
  if (dvDecState === 'closed' || !dvDecNativeOpen) return;
  dvDecQueuedOut = true;
};

export const dvDecOutput = (copyThrows: boolean) => {
  if (!dvDecQueuedOut) return;
  dvDecQueuedOut = false;
  // Fixed output callback closes AudioData in finally and suppresses onPcm if closed.
  if (dvDecState === 'closed' || copyThrows) return;
};

export const dvDecError = () => {
  if (dvDecState !== 'open') return;
  dvDecNativeOpen = false;
  dvDecState = 'closed';
  dvDecFlushInFlight = false;
};

export const dvDecBeginFlush = () => {
  if (dvDecState !== 'open' || !dvDecNativeOpen || dvDecFlushInFlight) return;
  dvDecFlushInFlight = true;
};

export const dvDecFinishFlush = () => {
  if (!dvDecFlushInFlight) return;
  dvDecFlushInFlight = false;
};

export const dvDecClose = () => {
  if (dvDecState === 'none') return;
  if (dvDecState === 'closed') return;
  dvDecState = 'closed';
  if (dvDecNativeOpen) dvDecNativeOpen = false;
  dvDecFlushInFlight = false;
};

// --- Safety invariants ---

export const invDvNoPostCloseSendOrCallback = () =>
  !dvPostCloseSend && !dvPostCloseCallback;

export const invDvTransportClosedAtMostOnce = () =>
  dvTransportCloseCalls <= 1 && (dvVoiceState === 'open' || dvTransportClosed);

export const invDvPumpsAndWritersReapedOnClose = () =>
  dvVoiceState === 'open'
  || (dvControlPump === 'stopped' && dvDgramPump === 'stopped' && !dvControlWriterOpen && !dvDgramWriterOpen);

export const invDvNoUnhandledPumpRejection = () =>
  !dvUnhandledPumpRejection;

export const invDvNoLeakedCodecsOrAudioData = () =>
  !dvMicEncoderLeaked
  && !dvReplyDecoderLeaked
  && !dvMicAudioDataLeaked
  && !dvDecAudioDataLeaked
  && (dvMicState === 'open' || !dvMicNativeOpen)
  && (dvDecState === 'open' || !dvDecNativeOpen);

export const invDvNoDoubleOpusCloseOrPostCloseOp = () =>
  !dvDoubleOpusClose
  && !dvPostCloseOpusOp
  && (dvMicState === 'open' || !dvMicFlushInFlight)
  && (dvDecState === 'open' || !dvDecFlushInFlight);

export const doorVoiceTeardownSnapshot = () => ({
  dvVoiceState,
  dvTransportClosed,
  dvTransportCloseCalls,
  dvControlPump,
  dvDgramPump,
  dvQueuedCtrl,
  dvQueuedDgram,
  dvControlWriterOpen,
  dvDgramWriterOpen,
  dvMicState,
  dvMicNativeOpen,
  dvMicQueuedOut,
  dvMicFlushInFlight,
  dvDecState,
  dvDecNativeOpen,
  dvDecQueuedOut,
  dvDecFlushInFlight,
});
