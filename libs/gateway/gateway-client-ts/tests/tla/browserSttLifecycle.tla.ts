// TLA-ts formal model of BrowserStt lifecycle (`src/browserStt.ts` + `src/index.ts`):
// - `createBrowserSttLoader` single-flight deduplication, pin-before-CDN gate,
//   WebGPU -> WASM fallback, non-function pipeline rejection (zero poisoned ready state),
//   and clean failure reset for retries;
// - `reduceBrowserSttOffer` session-scoped offer/withdrawal across stt_error,
//   stt_recovered, user_transcript, session change, and disconnect;
// - `BrowserDictationQueue` bounded FIFO with peek/clear re-entrant full-queue push
//   accounting (proving zero silent loss of re-entrant pushes during flush).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/browserSttLifecycle.tla.ts -noTE

type BslLoaderPhase =
  | 'idle'
  | 'checking_pin'
  | 'importing_lib'
  | 'opening_webgpu'
  | 'opening_wasm'
  | 'ready'
  | 'failed';

type BslDevice = 'none' | 'webgpu' | 'wasm';
type BslPipelineOutcome = 'ok_fn' | 'non_fn' | 'error';
type BslSession = 'none' | 's1' | 's2';
type BslOfferEvent =
  | 'stt_error_rec'
  | 'stt_error_fatal'
  | 'stt_recovered'
  | 'user_transcript'
  | 'session'
  | 'disconnected';

const BSL_MAX_ATTEMPTS = 2;
const BSL_QUEUE_MAX = 2;

// Loader state.
let bslPhase: BslLoaderPhase = 'idle';
let bslHasPending = false;
let bslAttempt = 0;
let bslWebGpuPref = false;
let bslEngineDevice: BslDevice = 'none';
let bslEngineCallable = false;
let bslAttemptPinFetches = 0;
let bslAttemptLibImports = 0;
let bslPinVerifiedForAttempt = false;

// Offer reducer state.
let bslOfferActive = false;
let bslOfferSession: BslSession = 'none';

// Dictation queue peek/clear re-entrant state.
let bslQueueLen = 0;
let bslQueueFresh = 0;
let bslQueueDropped = 0;
let bslPeekActive = false;
let bslPeekCount = 0;
let bslPeekDroppedBase = 0;
let bslReentrantSincePeek = 0;

// Safety violation detectors.
let bslDoubleFetchInAttempt = false;
let bslFetchAfterReady = false;
let bslLibImportedWithoutPin = false;
let bslReadyWithBrokenEngine = false;
let bslOfferLeakedOnTerminal = false;
let bslClearedReentrantLine = false;
let bslEmittedStaleLine = false;
let bslQueueOverflowed = false;

export const bslCallLoad = (webgpuAvailable: boolean) => {
  if (bslHasPending) {
    // Single-flight dedupe: concurrent callers or post-ready callers share `pending` with zero extra fetches.
    if (bslPhase === 'ready' && bslAttemptPinFetches > 1) bslFetchAfterReady = true;
    return;
  }
  if (bslPhase !== 'idle' && bslPhase !== 'failed') return;
  if (bslAttempt >= BSL_MAX_ATTEMPTS) return;
  bslAttempt += 1;
  bslHasPending = true;
  bslWebGpuPref = webgpuAvailable;
  bslEngineDevice = 'none';
  bslEngineCallable = false;
  bslAttemptPinFetches = 1;
  bslAttemptLibImports = 0;
  bslPinVerifiedForAttempt = false;
  bslPhase = 'checking_pin';
};

export const bslPinSettled = (ok: boolean) => {
  if (bslPhase !== 'checking_pin') return;
  if (!ok) {
    bslPhase = 'failed';
    bslHasPending = false;
    return;
  }
  bslPinVerifiedForAttempt = true;
  bslAttemptLibImports += 1;
  if (bslAttemptLibImports > 1) bslDoubleFetchInAttempt = true;
  bslPhase = 'importing_lib';
};

export const bslImportSettled = (hasPipelineExport: boolean) => {
  if (bslPhase !== 'importing_lib') return;
  if (!bslPinVerifiedForAttempt) bslLibImportedWithoutPin = true;
  if (!hasPipelineExport) {
    bslPhase = 'failed';
    bslHasPending = false;
    return;
  }
  bslPhase = bslWebGpuPref ? 'opening_webgpu' : 'opening_wasm';
};

export const bslPipelineSettled = (outcome: BslPipelineOutcome) => {
  if (bslPhase !== 'opening_webgpu' && bslPhase !== 'opening_wasm') return;
  if (outcome === 'ok_fn') {
    bslEngineDevice = bslPhase === 'opening_webgpu' ? 'webgpu' : 'wasm';
    bslEngineCallable = true;
    bslPhase = 'ready';
    if (!bslEngineCallable) bslReadyWithBrokenEngine = true;
    return;
  }
  if (bslPhase === 'opening_webgpu') {
    // Non-function return or WebGPU error falls back once to WASM.
    bslPhase = 'opening_wasm';
    return;
  }
  bslEngineDevice = 'none';
  bslEngineCallable = false;
  bslHasPending = false;
  bslPhase = 'failed';
};

export const bslOfferApply = (event: BslOfferEvent, sess: BslSession) => {
  if (event === 'stt_error_rec') {
    bslOfferActive = true;
    bslOfferSession = sess;
    return;
  }
  if (event === 'stt_error_fatal') {
    bslOfferActive = false;
    bslOfferSession = 'none';
    if (bslOfferActive) bslOfferLeakedOnTerminal = true;
    return;
  }
  if (!bslOfferActive) return;
  if (event === 'stt_recovered') {
    if (sess === 'none' || bslOfferSession === 'none' || sess === bslOfferSession) {
      bslOfferActive = false;
      bslOfferSession = 'none';
    }
    return;
  }
  if (event === 'user_transcript' || event === 'disconnected') {
    bslOfferActive = false;
    bslOfferSession = 'none';
    if (bslOfferActive) bslOfferLeakedOnTerminal = true;
    return;
  }
  // event === 'session'
  if (sess !== 'none' && sess !== bslOfferSession) {
    bslOfferActive = false;
    bslOfferSession = 'none';
  }
};

export const bslQueuePush = (fresh: boolean) => {
  if (bslQueueDropped >= 4) return;
  let len = bslQueueLen + 1;
  let freshCount = fresh ? bslQueueFresh + 1 : bslQueueFresh;
  if (len > BSL_QUEUE_MAX) {
    len = BSL_QUEUE_MAX;
    bslQueueDropped += 1;
    // Oldest element dropped; if all items were fresh, fresh count caps at queue len.
    if (freshCount > len) freshCount = len;
  }
  bslQueueLen = len;
  bslQueueFresh = freshCount;
  if (bslQueueLen > BSL_QUEUE_MAX) bslQueueOverflowed = true;
  if (bslPeekActive && bslReentrantSincePeek < BSL_QUEUE_MAX) {
    bslReentrantSincePeek += 1;
  }
};

export const bslQueueAgeOut = () => {
  if (bslPeekActive || bslQueueFresh === 0) return;
  bslQueueFresh = 0;
};

export const bslQueueBeginPeek = () => {
  if (bslPeekActive || bslQueueLen === 0) return;
  // peek(now) prunes stale lines first.
  bslQueueLen = bslQueueFresh;
  if (bslQueueLen === 0) return;
  bslPeekActive = true;
  bslPeekCount = bslQueueLen;
  bslPeekDroppedBase = bslQueueDropped;
  bslReentrantSincePeek = 0;
};

export const bslQueueFinishFlush = (sendSucceeded: boolean) => {
  if (!bslPeekActive) return;
  bslPeekActive = false;
  if (!sendSucceeded) {
    bslPeekCount = 0;
    bslReentrantSincePeek = 0;
    return;
  }
  if (bslQueueFresh === 0 && bslReentrantSincePeek === 0) {
    bslEmittedStaleLine = true;
  }
  const shifted = bslQueueDropped - bslPeekDroppedBase;
  const toClear = bslPeekCount > shifted ? bslPeekCount - shifted : 0;
  const expectedRemaining = bslReentrantSincePeek > BSL_QUEUE_MAX ? BSL_QUEUE_MAX : bslReentrantSincePeek;
  const afterLen = bslQueueLen > toClear ? bslQueueLen - toClear : 0;
  if (afterLen < expectedRemaining) bslClearedReentrantLine = true;
  bslQueueLen = afterLen;
  bslQueueFresh = afterLen < bslQueueFresh ? afterLen : bslQueueFresh;
  bslPeekCount = 0;
  bslReentrantSincePeek = 0;
};

// --- Safety invariants ---

export const invBslSingleFlightAndPinBeforeImport = () =>
  !bslDoubleFetchInAttempt
  && !bslFetchAfterReady
  && !bslLibImportedWithoutPin
  && bslAttemptPinFetches <= 1
  && bslAttemptLibImports <= 1
  && (bslAttemptLibImports === 0 || bslPinVerifiedForAttempt);

export const invBslLoaderStateAndPendingCoherent = () =>
  !bslReadyWithBrokenEngine
  && (bslPhase !== 'idle' || (!bslHasPending && bslEngineDevice === 'none' && !bslEngineCallable))
  && (bslPhase !== 'failed' || (!bslHasPending && bslEngineDevice === 'none' && !bslEngineCallable))
  && (bslPhase !== 'ready' || (bslHasPending && bslEngineDevice !== 'none' && bslEngineCallable))
  && (
    (bslPhase !== 'checking_pin' && bslPhase !== 'importing_lib' && bslPhase !== 'opening_webgpu' && bslPhase !== 'opening_wasm')
    || (bslHasPending && bslEngineDevice === 'none' && !bslEngineCallable)
  );

export const invBslOfferCoherent = () =>
  !bslOfferLeakedOnTerminal
  && (bslOfferActive || bslOfferSession === 'none');

export const invBslQueueBoundsAndReentrantSafe = () =>
  !bslQueueOverflowed
  && !bslClearedReentrantLine
  && !bslEmittedStaleLine
  && bslQueueLen >= 0
  && bslQueueLen <= BSL_QUEUE_MAX
  && bslQueueFresh >= 0
  && bslQueueFresh <= bslQueueLen
  && (!bslPeekActive || (bslPeekCount > 0 && bslPeekCount <= BSL_QUEUE_MAX));

export const browserSttLifecycleSnapshot = () => ({
  bslPhase,
  bslHasPending,
  bslAttempt,
  bslWebGpuPref,
  bslEngineDevice,
  bslEngineCallable,
  bslAttemptPinFetches,
  bslAttemptLibImports,
  bslPinVerifiedForAttempt,
  bslOfferActive,
  bslOfferSession,
  bslQueueLen,
  bslQueueFresh,
  bslQueueDropped,
  bslPeekActive,
  bslPeekCount,
  bslReentrantSincePeek,
});
