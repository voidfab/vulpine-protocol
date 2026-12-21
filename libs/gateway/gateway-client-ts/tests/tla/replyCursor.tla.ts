// TLA-ts formal model of VoiceGatewayClient replyCursor / resume_playback
// replay cursor across audio_reset, barge-in (interrupt/restartSession),
// duplicate chunks, refusal, and reconnect (`src/index.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/replyCursor.tla.ts -noTE

type RcConn = 'disconnected' | 'bound_fresh' | 'bound_resumed';
type RcTurn = 'none' | 't1' | 't2';
type RcActiveTurn = 't1' | 't2';
type RcSeq = 0 | 1 | 2;

let rcConn: RcConn = 'disconnected';
let rcCursorTurn: RcTurn = 'none';
let rcCursorNextSeq = 0;
let rcCursorComplete = false;
let rcResumingTurn: RcTurn = 'none';
let rcResumingNextSeq = 0;

let rcCutT1 = false;
let rcCutT2 = false;
let rcCompletedT1 = false;
let rcCompletedT2 = false;
let rcAskedT1 = false;
let rcAskedT2 = false;
let rcDeliveredMaskT1 = 0;
let rcDeliveredMaskT2 = 0;

let rcDuplicateEmitted = false;
let rcReplayedCutTurn = false;
let rcReplayedCompletedTurn = false;
let rcReplayedFreshOwner = false;
let rcReplayedTwice = false;

const rcBit = (seq: RcSeq): number => (seq === 0 ? 1 : seq === 1 ? 2 : 4);
const rcIsCut = (turn: RcActiveTurn): boolean => (turn === 't1' ? rcCutT1 : rcCutT2);
const rcMarkCut = (turn: RcActiveTurn) => {
  if (turn === 't1') rcCutT1 = true;
  else rcCutT2 = true;
};
const rcIsCompleted = (turn: RcActiveTurn): boolean => (turn === 't1' ? rcCompletedT1 : rcCompletedT2);
const rcMarkCompleted = (turn: RcActiveTurn) => {
  if (turn === 't1') rcCompletedT1 = true;
  else rcCompletedT2 = true;
};
const rcWasAsked = (turn: RcActiveTurn): boolean => (turn === 't1' ? rcAskedT1 : rcAskedT2);
const rcMarkAsked = (turn: RcActiveTurn) => {
  if (turn === 't1') rcAskedT1 = true;
  else rcAskedT2 = true;
};

const rcRecordDelivered = (turn: RcActiveTurn, seq: RcSeq) => {
  const bit = rcBit(seq);
  if (turn === 't1') {
    if ((rcDeliveredMaskT1 & bit) !== 0) rcDuplicateEmitted = true;
    rcDeliveredMaskT1 = rcDeliveredMaskT1 | bit;
  } else {
    if ((rcDeliveredMaskT2 & bit) !== 0) rcDuplicateEmitted = true;
    rcDeliveredMaskT2 = rcDeliveredMaskT2 | bit;
  }
};

const rcClearResuming = () => {
  rcResumingTurn = 'none';
  rcResumingNextSeq = 0;
};

const rcClearAll = () => {
  if (rcCursorTurn !== 'none') rcMarkCut(rcCursorTurn);
  if (rcResumingTurn !== 'none') rcMarkCut(rcResumingTurn);
  rcCursorTurn = 'none';
  rcCursorNextSeq = 0;
  rcCursorComplete = false;
  rcClearResuming();
};

export const rcBind = (resumed: boolean, offersResume: boolean) => {
  if (rcConn !== 'disconnected') return;
  rcConn = resumed ? 'bound_resumed' : 'bound_fresh';
  const turn = rcCursorTurn;
  const nextSeq = rcCursorNextSeq;
  const complete = rcCursorComplete;
  rcCursorTurn = 'none';
  rcCursorNextSeq = 0;
  rcCursorComplete = false;
  rcClearResuming();
  if (!resumed || turn === 'none' || complete) return;
  if (!offersResume) return;
  if (rcIsCut(turn)) rcReplayedCutTurn = true;
  if (rcIsCompleted(turn)) rcReplayedCompletedTurn = true;
  if (rcWasAsked(turn)) rcReplayedTwice = true;
  rcMarkAsked(turn);
  rcResumingTurn = turn;
  rcResumingNextSeq = nextSeq;
};

export const rcRecvChunk = (turn: RcActiveTurn, seq: RcSeq) => {
  if (rcConn === 'disconnected') return;
  if (rcResumingTurn !== 'none' && turn === rcResumingTurn) {
    if (seq < rcResumingNextSeq) return;
    rcResumingNextSeq = seq + 1;
    rcRecordDelivered(turn, seq);
    return;
  }
  // Once a turn is cut or completed or already asked, the gateway does not start a fresh stream under the same turnId.
  if (rcIsCut(turn) || rcWasAsked(turn)) return;
  if (rcCursorTurn === turn && (rcCursorComplete || seq < rcCursorNextSeq)) return;
  if (rcCursorTurn !== turn && rcIsCompleted(turn)) return;
  // A different turn arriving replaces an earlier uncompleted cursor; forbid reusing an already-delivered seq of a past turn.
  const mask = turn === 't1' ? rcDeliveredMaskT1 : rcDeliveredMaskT2;
  if (rcCursorTurn !== turn && mask !== 0) return;
  const held = rcCursorTurn === turn ? rcCursorNextSeq : 0;
  rcCursorTurn = turn;
  rcCursorNextSeq = seq + 1 > held ? seq + 1 : held;
  rcCursorComplete = false;
  rcRecordDelivered(turn, seq);
};

export const rcRecvTurnAudioCompleted = (turn: RcActiveTurn) => {
  if (rcConn === 'disconnected') return;
  if (rcCursorTurn !== turn || rcCursorComplete) return;
  rcCursorComplete = true;
  rcMarkCompleted(turn);
};

export const rcRecvPlaybackResumed = (answerTurn: RcActiveTurn) => {
  if (rcConn === 'disconnected') return;
  if (rcResumingTurn === 'none') return;
  if (answerTurn !== rcResumingTurn) return;
  const turn = rcResumingTurn;
  rcClearResuming();
  if (rcCursorTurn === turn) {
    rcCursorTurn = 'none';
    rcCursorNextSeq = 0;
    rcCursorComplete = false;
  }
};

export const rcRecvPlaybackResumeRefused = (answerTurn: RcActiveTurn) => {
  if (rcConn === 'disconnected') return;
  if (rcResumingTurn === 'none') return;
  if (answerTurn !== rcResumingTurn) return;
  const turn = rcResumingTurn;
  rcClearResuming();
  if (rcCursorTurn === turn) {
    rcCursorTurn = 'none';
    rcCursorNextSeq = 0;
    rcCursorComplete = false;
  }
};

export const rcRecvAudioReset = () => {
  if (rcConn === 'disconnected') return;
  rcClearAll();
};

export const rcClientInterrupt = () => {
  if (rcConn === 'disconnected') return;
  rcClearAll();
};

export const rcClientRestartSession = () => {
  if (rcConn === 'disconnected') return;
  rcClearAll();
  rcConn = 'disconnected';
};

export const rcRecvSessionEnded = () => {
  if (rcConn === 'disconnected') return;
  rcClearAll();
};

export const rcTransportDrop = () => {
  if (rcConn === 'disconnected') return;
  rcConn = 'disconnected';
  rcClearResuming();
};

export const replyCursorSnapshot = () => ({
  rcConn,
  rcCursorTurn,
  rcCursorNextSeq,
  rcCursorComplete,
  rcResumingTurn,
  rcResumingNextSeq,
  rcCutT1,
  rcCutT2,
  rcCompletedT1,
  rcCompletedT2,
  rcAskedT1,
  rcAskedT2,
  rcDeliveredMaskT1,
  rcDeliveredMaskT2,
  rcDuplicateEmitted,
  rcReplayedCutTurn,
  rcReplayedCompletedTurn,
  rcReplayedFreshOwner,
  rcReplayedTwice,
});

export const invRcNeverReplaysCutTurn = () => !rcReplayedCutTurn;

export const invRcNeverReplaysCompletedOrFresh = () =>
  !rcReplayedCompletedTurn && !rcReplayedFreshOwner && (rcConn !== 'bound_fresh' || rcResumingTurn === 'none');

export const invRcNeverDuplicatesChunksAcrossReconnects = () =>
  !rcDuplicateEmitted && !rcReplayedTwice;

export const invRcResumingClearedWhenDisconnected = () =>
  rcConn !== 'disconnected' || (rcResumingTurn === 'none' && rcResumingNextSeq === 0);

export const invRcCursorAndResumingDisjoint = () =>
  rcResumingTurn === 'none' || rcCursorTurn !== rcResumingTurn;

export const invRcCursorBoundsCoherent = () =>
  rcCursorTurn === 'none'
    ? rcCursorNextSeq === 0 && !rcCursorComplete
    : rcCursorNextSeq >= 1 && rcCursorNextSeq <= 3;
