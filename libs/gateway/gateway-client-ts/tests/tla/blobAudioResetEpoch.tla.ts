// TLA-ts formal model of VoiceGatewayClient binary Blob audio_chunk decode
// racing with immediate tryHandleImmediateAudioReset epoch bumps (`src/index.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/blobAudioResetEpoch.tla.ts -noTE

type BaConn = 'connected' | 'retired';
type BaStage = 'pre_admission' | 'accepted';
type BaTurn = 'none' | 't1' | 't2';
type BaActiveTurn = 't1' | 't2';
type BaBlobState = 'idle' | 'reading_ok' | 'reading_bad' | 'reading_reject';
type BaBlobOutcome = 'ok' | 'bad' | 'reject';

let baConn: BaConn = 'connected';
let baStage: BaStage = 'pre_admission';
let baEpoch = 0;
let baPendingMeta: BaTurn = 'none';
let baBlobState: BaBlobState = 'idle';
let baBlobEpoch = 0;
let baBlobHadMeta = false;
let baBlobLenMatch = true;
let baQueuedMetaTurn: BaTurn = 'none';
let baQueuedMetaEpoch = 0;
let baEmittedTurn: BaTurn = 'none';

let baSpuriousMismatch = false;
let baStaleAudioEmitted = false;
let baCrossTurnSteal = false;
let baStaleFailureRetired = false;

const baRetire = () => {
  baConn = 'retired';
  baPendingMeta = 'none';
  baQueuedMetaTurn = 'none';
  baQueuedMetaEpoch = 0;
  if (baEpoch < 3) baEpoch += 1;
};

const baDrainQueuedMeta = () => {
  if (baQueuedMetaTurn === 'none') return;
  const turn = baQueuedMetaTurn;
  const epoch = baQueuedMetaEpoch;
  baQueuedMetaTurn = 'none';
  baQueuedMetaEpoch = 0;
  if (baConn !== 'connected') return;
  if (epoch !== baEpoch) return;
  if (baPendingMeta !== 'none') {
    baRetire();
    return;
  }
  baPendingMeta = turn;
};

export const baAdmit = () => {
  if (baConn !== 'connected' || baStage !== 'pre_admission') return;
  baStage = 'accepted';
};

export const baEnqueueMeta = (turn: BaActiveTurn) => {
  if (baConn !== 'connected' || baStage !== 'accepted') return;
  if (baBlobState !== 'idle') {
    if (baQueuedMetaTurn !== 'none') return;
    baQueuedMetaTurn = turn;
    baQueuedMetaEpoch = baEpoch;
    return;
  }
  if (baPendingMeta !== 'none') {
    baRetire();
    return;
  }
  baPendingMeta = turn;
};

export const baStartBinaryArrayBuffer = (lenMatch: boolean) => {
  if (baConn !== 'connected' || baStage !== 'accepted' || baBlobState !== 'idle') return;
  if (baPendingMeta === 'none' || !lenMatch) {
    baRetire();
    return;
  }
  baEmittedTurn = baPendingMeta;
  baPendingMeta = 'none';
};

export const baStartBinaryBlob = (outcome: BaBlobOutcome, lenMatch: boolean) => {
  if (baConn !== 'connected' || baStage !== 'accepted' || baBlobState !== 'idle') return;
  baBlobEpoch = baEpoch;
  baBlobHadMeta = baPendingMeta !== 'none';
  baBlobLenMatch = lenMatch;
  baBlobState = outcome === 'ok' ? 'reading_ok' : outcome === 'bad' ? 'reading_bad' : 'reading_reject';
};

export const baImmediateAudioReset = () => {
  if (baConn !== 'connected') return;
  if (baStage === 'accepted' && baEpoch < 3) {
    baEpoch += 1;
  }
  baPendingMeta = 'none';
};

export const baBlobSettles = () => {
  if (baBlobState === 'idle') return;
  const state = baBlobState;
  const epoch = baBlobEpoch;
  const hadMeta = baBlobHadMeta;
  const lenMatch = baBlobLenMatch;
  baBlobState = 'idle';
  baBlobEpoch = 0;
  baBlobHadMeta = false;
  baBlobLenMatch = true;

  // Guard: must re-check both current connection AND messageEpoch after Blob.arrayBuffer() awaits.
  if (baConn !== 'connected' || epoch !== baEpoch) {
    baDrainQueuedMeta();
    return;
  }
  if (state === 'reading_bad' || state === 'reading_reject') {
    if (epoch !== baEpoch) baStaleFailureRetired = true;
    baRetire();
    return;
  }
  if (baPendingMeta === 'none' || !lenMatch) {
    if (hadMeta && lenMatch && epoch !== baEpoch) baSpuriousMismatch = true;
    baRetire();
    return;
  }
  if (epoch !== baEpoch) {
    baStaleAudioEmitted = true;
    baCrossTurnSteal = true;
  }
  baEmittedTurn = baPendingMeta;
  baPendingMeta = 'none';
  baDrainQueuedMeta();
};

export const baReconnect = () => {
  baConn = 'connected';
  baStage = 'pre_admission';
  baEpoch = 0;
  baPendingMeta = 'none';
  baBlobState = 'idle';
  baBlobEpoch = 0;
  baBlobHadMeta = false;
  baBlobLenMatch = true;
  baQueuedMetaTurn = 'none';
  baQueuedMetaEpoch = 0;
  baEmittedTurn = 'none';
};

export const blobAudioResetSnapshot = () => ({
  baConn,
  baStage,
  baEpoch,
  baPendingMeta,
  baBlobState,
  baBlobEpoch,
  baQueuedMetaTurn,
  baQueuedMetaEpoch,
  baEmittedTurn,
  baSpuriousMismatch,
  baStaleAudioEmitted,
  baCrossTurnSteal,
  baStaleFailureRetired,
});

export const invBaNoSpuriousMismatchOnReset = () => !baSpuriousMismatch;

export const invBaNoStaleAudioEmitted = () => !baStaleAudioEmitted;

export const invBaNoCrossTurnMetadataSteal = () => !baCrossTurnSteal;

export const invBaNoStaleBlobFailureRetire = () => !baStaleFailureRetired;

export const invBaPreAdmissionClean = () =>
  baStage !== 'pre_admission' || (baPendingMeta === 'none' && baBlobState === 'idle' && baEpoch === 0);

export const invBaRetiredClean = () =>
  baConn !== 'retired' || (baPendingMeta === 'none' && baQueuedMetaTurn === 'none');
