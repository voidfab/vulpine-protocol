// TLA-ts formal model of RtcDoorTransport QUIC-shaped bidirectional stream multiplexing,
// STREAMS_AHEAD_MAX enforcement, entry reaping across fin/reset/stop/cancel/close/abort,
// and LINGER_MS close teardown (`src/reach/doorRtc.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/rtcDoorStreams.tla.ts -noTE

type SessionState = 'open' | 'lingering' | 'closed' | 'lost';
type PromiseState = 'pending' | 'resolved' | 'rejected';
type ChannelState = 'open' | 'closed';
// Terminal read outcomes (fin/reset/cancel/release) all set entry.reader = null;
// terminal write outcomes (close/abort/errored) all prevent further writes.
type HalfState = 'unopened' | 'open' | 'done';
type StreamSlot = 'c0' | 'd0' | 'd1';
type DoorOpenTarget = 'd0' | 'd1' | 'ahead_overflow' | 'one_way_invalid';
type DoorFrameKind = 'data' | 'data_unread_overflow' | 'fin' | 'reset' | 'stop';
type WriteEndKind = 'close' | 'abort';
type ChannelEvent = 'drain' | 'channel_close';

const STREAMS_AHEAD_MAX = 2;
const LINGER_TICKS_MAX = 2;

let sessionState: SessionState = 'open';
let closedPromise: PromiseState = 'pending';
let pcClosed = false;
let listenersAttached = true;
let lingerTimerArmed = false;
let lingerTicks = 0;
let channelState: ChannelState = 'open';
let channelBuffered = false;

let nextClientOrd = 0;
let theirsOrd = 0;
let closeFrameSent = false;

let c0InEntries = false;
let c0Read: HalfState = 'unopened';
let c0Write: HalfState = 'unopened';
let c0Stopped = false;

let d0InEntries = false;
let d0Read: HalfState = 'unopened';
let d0Write: HalfState = 'unopened';
let d0Stopped = false;

let d1InEntries = false;
let d1Read: HalfState = 'unopened';
let d1Write: HalfState = 'unopened';
let d1Stopped = false;

let sentFrameAfterClose = false;
let doublePcClose = false;
let doubleSettle = false;
let reopenedOldDoorStream = false;

const isOver = () => sessionState !== 'open';

const closePc = () => {
  if (pcClosed) doublePcClose = true;
  pcClosed = true;
};

const settleClosed = (next: 'resolved' | 'rejected') => {
  if (closedPromise !== 'pending') doubleSettle = true;
  closedPromise = next;
};

const isInEntries = (slot: StreamSlot): boolean =>
  slot === 'c0' ? c0InEntries : slot === 'd0' ? d0InEntries : d1InEntries;

const getRead = (slot: StreamSlot): HalfState =>
  slot === 'c0' ? c0Read : slot === 'd0' ? d0Read : d1Read;

const setRead = (slot: StreamSlot, next: HalfState) => {
  if (slot === 'c0') c0Read = next;
  else if (slot === 'd0') d0Read = next;
  else d1Read = next;
};

const getWrite = (slot: StreamSlot): HalfState =>
  slot === 'c0' ? c0Write : slot === 'd0' ? d0Write : d1Write;

const setWrite = (slot: StreamSlot, next: HalfState) => {
  if (slot === 'c0') c0Write = next;
  else if (slot === 'd0') d0Write = next;
  else d1Write = next;
};

const getStopped = (slot: StreamSlot): boolean =>
  slot === 'c0' ? c0Stopped : slot === 'd0' ? d0Stopped : d1Stopped;

const setStopped = (slot: StreamSlot, next: boolean) => {
  if (slot === 'c0') c0Stopped = next;
  else if (slot === 'd0') d0Stopped = next;
  else d1Stopped = next;
};

const setInEntries = (slot: StreamSlot, next: boolean) => {
  if (slot === 'c0') c0InEntries = next;
  else if (slot === 'd0') d0InEntries = next;
  else d1InEntries = next;
};

const openStreamSlot = (slot: StreamSlot) => {
  setInEntries(slot, true);
  setRead(slot, 'open');
  setWrite(slot, 'open');
  setStopped(slot, false);
};

const reapEntry = (slot: StreamSlot) => {
  if (!isInEntries(slot)) return;
  const readDone = getRead(slot) !== 'open';
  const writeDone = getWrite(slot) !== 'open' || getStopped(slot);
  if (readDone && writeDone) {
    setInEntries(slot, false);
  }
};

const releaseTransport = () => {
  listenersAttached = false;
  lingerTimerArmed = false;
  if (c0InEntries) {
    if (c0Read === 'open') c0Read = 'done';
    c0InEntries = false;
  }
  if (d0InEntries) {
    if (d0Read === 'open') d0Read = 'done';
    d0InEntries = false;
  }
  if (d1InEntries) {
    if (d1Read === 'open') d1Read = 'done';
    d1InEntries = false;
  }
};

const enterLost = () => {
  if (isOver()) return;
  sessionState = 'lost';
  settleClosed('rejected');
  releaseTransport();
  closePc();
};

const enterFinish = (lingerMax: number) => {
  if (isOver()) return;
  settleClosed('resolved');
  releaseTransport();
  lingerTicks = 0;
  if (lingerMax > 0 && channelState === 'open' && channelBuffered) {
    sessionState = 'lingering';
    lingerTimerArmed = true;
  } else {
    sessionState = 'closed';
    lingerTimerArmed = false;
    closePc();
  }
};

const sendFrame = (isCloseFrame: boolean, sendThrows: boolean, causesBuffer: boolean) => {
  if (isOver()) return;
  if (channelState !== 'open') return;
  if (closeFrameSent && !isCloseFrame) {
    sentFrameAfterClose = true;
  }
  if (sendThrows) {
    enterLost();
    return;
  }
  if (isCloseFrame) closeFrameSent = true;
  if (causesBuffer) channelBuffered = true;
};

const enterFail = (buffered: boolean) => {
  if (isOver()) return;
  sendFrame(true, false, buffered);
  enterFinish(LINGER_TICKS_MAX);
};

export const clientOpenStream = () => {
  if (isOver() || nextClientOrd >= 1) return;
  nextClientOrd = 1;
  openStreamSlot('c0');
};

export const doorOpenOrProbeStream = (target: DoorOpenTarget) => {
  if (!listenersAttached || isOver()) return;
  if (target === 'one_way_invalid') return;
  if (target === 'ahead_overflow') {
    const ord = theirsOrd + STREAMS_AHEAD_MAX;
    if (ord - theirsOrd >= STREAMS_AHEAD_MAX) {
      enterFail(true);
    }
    return;
  }
  const ord = target === 'd0' ? 0 : 1;
  if (isInEntries(target)) return;
  if (ord < theirsOrd) {
    // Already opened and reaped earlier: must never reopen.
    if (getRead(target) === 'unopened') reopenedOldDoorStream = true;
    return;
  }
  if (theirsOrd === 0) openStreamSlot('d0');
  if (ord === 1 && theirsOrd <= 1) openStreamSlot('d1');
  theirsOrd = ord + 1;
};

export const doorStreamFrame = (slot: StreamSlot, kind: DoorFrameKind) => {
  if (!listenersAttached || isOver() || !isInEntries(slot)) return;
  if (kind === 'stop') {
    setStopped(slot, true);
    reapEntry(slot);
    return;
  }
  if (getRead(slot) !== 'open') return;
  if (kind === 'data') return;
  if (kind === 'data_unread_overflow') {
    enterFail(true);
    return;
  }
  setRead(slot, 'done');
  reapEntry(slot);
};

export const clientReadCancel = (slot: StreamSlot) => {
  if (getRead(slot) !== 'open') return;
  setRead(slot, 'done');
  sendFrame(false, false, false);
  reapEntry(slot);
};

export const clientWrite = (slot: StreamSlot, sendThrows: boolean) => {
  if (getWrite(slot) !== 'open') return;
  if (isOver()) {
    setWrite(slot, 'done');
    return;
  }
  if (getStopped(slot)) {
    setWrite(slot, 'done');
    reapEntry(slot);
    return;
  }
  sendFrame(false, sendThrows, true);
};

export const clientWriteEnd = (slot: StreamSlot, kind: WriteEndKind) => {
  if (getWrite(slot) !== 'open') return;
  setWrite(slot, 'done');
  sendFrame(false, false, kind === 'close');
  reapEntry(slot);
};

export const clientClose = (buffered: boolean) => {
  if (isOver()) return;
  sendFrame(true, false, buffered);
  enterFinish(LINGER_TICKS_MAX);
};

export const doorCloseFrame = () => {
  if (!listenersAttached || isOver()) return;
  enterFinish(0);
};

export const doorMalformedFrame = () => {
  if (!listenersAttached || isOver()) return;
  enterFail(false);
};

export const channelEvent = (ev: ChannelEvent) => {
  if (ev === 'drain') {
    if (!channelBuffered) return;
    channelBuffered = false;
    return;
  }
  if (channelState !== 'open') return;
  channelState = 'closed';
  if (listenersAttached && !isOver()) enterLost();
};

export const lingerTimerFire = () => {
  if (!lingerTimerArmed) return;
  lingerTimerArmed = false;
  lingerTicks += 1;
  if (channelState === 'open' && channelBuffered && lingerTicks < LINGER_TICKS_MAX) {
    lingerTimerArmed = true;
  } else {
    sessionState = 'closed';
    closePc();
  }
};

export const rtcDoorStreamsSnapshot = () => ({
  sessionState,
  closedPromise,
  pcClosed,
  listenersAttached,
  lingerTimerArmed,
  lingerTicks,
  channelState,
  channelBuffered,
  nextClientOrd,
  theirsOrd,
  closeFrameSent,
  c0InEntries,
  c0Read,
  c0Write,
  c0Stopped,
  d0InEntries,
  d0Read,
  d0Write,
  d0Stopped,
  d1InEntries,
  d1Read,
  d1Write,
  d1Stopped,
  sentFrameAfterClose,
  doublePcClose,
  doubleSettle,
  reopenedOldDoorStream,
});

const slotEntryConsistent = (slot: StreamSlot): boolean => {
  const expected =
    sessionState === 'open' &&
    getRead(slot) !== 'unopened' &&
    (getRead(slot) === 'open' || (getWrite(slot) === 'open' && !getStopped(slot)));
  return isInEntries(slot) === expected;
};

export const invEntriesReapedAndConsistent = () =>
  slotEntryConsistent('c0') && slotEntryConsistent('d0') && slotEntryConsistent('d1');

export const invEntriesEmptyWhenOver = () =>
  sessionState === 'open' || (!c0InEntries && !d0InEntries && !d1InEntries);

export const invNoFramesSentAfterClose = () => !sentFrameAfterClose;

export const invListenersDetachedWhenOver = () =>
  (sessionState === 'open') === listenersAttached;

export const invPcCloseAndSettleAtMostOnce = () =>
  !doublePcClose &&
  !doubleSettle &&
  (sessionState === 'open'
    ? closedPromise === 'pending' && !pcClosed
    : closedPromise !== 'pending');

export const invLingerBoundsAndCompletion = () =>
  (!lingerTimerArmed || (sessionState === 'lingering' && !pcClosed && lingerTicks < LINGER_TICKS_MAX)) &&
  ((sessionState !== 'closed' && sessionState !== 'lost') || (pcClosed && !lingerTimerArmed));

export const invDoorOrdinalsImplicitAndMonotonic = () =>
  theirsOrd >= 0 &&
  theirsOrd <= 2 &&
  !reopenedOldDoorStream &&
  (d1Read === 'unopened' || d0Read !== 'unopened');
