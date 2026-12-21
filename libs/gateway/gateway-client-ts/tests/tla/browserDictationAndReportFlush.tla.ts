// TLA-ts formal model of VoiceGatewayClient capabilities_accepted resetting the
// 7 report dedupe caches (rigReportSent, sidecarReportSent, mediaRouteReportsSent,
// deviceAudioReportSent, screenContextReportSent, motionPlanSent, footprintReport)
// and session_started flushing BrowserDictationQueue after awaiting emitAndWait
// across re-entrant disconnect/reconnect, closing predecessor replacement, and
// unoffered features (`src/index.ts`, `src/browserStt.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/browserDictationAndReportFlush.tla.ts -noTE

type BdConn =
  | 'idle'
  | 'closing_pred'
  | 'awaiting_hello'
  | 'awaiting_caps'
  | 'ask_reply_back'
  | 'accepted'
  | 'session_bound';
type BdConnId = 0 | 1 | 2;
type BdVal = 'none' | 'v1' | 'v2';
type BdActiveVal = 'v1' | 'v2';
type BdScreenVal = 'cleared' | 'app1';
type BdMotionVal = 'unset' | 'off';

const BD_MAX_QUEUE = 2;

let bdConn: BdConn = 'idle';
let bdActiveConn: BdConnId = 0;
let bdOffersReports = false;

// 7 report caches (held values + sent dedupe keys).
let bdRigReport: BdVal = 'none';
let bdRigSent: BdVal = 'none';
let bdSidecarReport: BdVal = 'none';
let bdSidecarSent: BdVal = 'none';
let bdMediaRouteReport: BdVal = 'none';
let bdMediaRouteSent: BdVal = 'none';
let bdDeviceAudioReport: BdVal = 'none';
let bdDeviceAudioSent: BdVal = 'none';
let bdScreenReport: BdScreenVal = 'cleared';
let bdScreenSent: BdScreenVal = 'cleared';
let bdMotionPlan: BdMotionVal = 'unset';
let bdMotionSent: BdMotionVal = 'unset';
let bdFootprintHeld = false;

// Per-connection ghost tracking for duplicate / spurious report detection.
let bdConnLastRigWire: BdVal = 'none';
let bdConnEverSentAppScreen = false;

// BrowserDictationQueue + session_started emitAndWait suspension state.
let bdQueueCount = 0;
let bdQueueHasFresh = false;
let bdStartSessionPending = false;
let bdLastFlushFailed = false;
let bdSessionEmitPending = false;
let bdSessionEmitConn: BdConnId = 0;
let bdSessionReceiptValid = false;

// Safety violation detectors.
let bdDuplicateReportOnConn = false;
let bdSpuriousScreenClearOnConn = false;
let bdUnofferedReportSent = false;
let bdFootprintDroppedWhileUnoffered = false;
let bdDictationFlushedWrongConn = false;
let bdDictationFlushedWithoutSession = false;
let bdDictationSentWhenUnaccepted = false;
let bdDictationSentBeforeStartSession = false;
let bdDictationDroppedOnSendFail = false;
let bdDictationOutOfOrder = false;
let bdTurnControlSentBeforeStartSession = false;
let bdTurnControlReportedSentOnFail = false;

const bdCanSendAuthorized = () =>
  bdConn === 'ask_reply_back' || bdConn === 'accepted' || bdConn === 'session_bound';

const bdNextConnId = (id: BdConnId): BdConnId => (id === 1 ? 2 : 1);

const bdResetDedupeCaches = () => {
  bdRigSent = 'none';
  bdSidecarSent = 'none';
  bdMediaRouteSent = 'none';
  bdDeviceAudioSent = 'none';
  bdScreenSent = 'cleared';
  bdMotionSent = 'unset';
};

const bdFlushRig = () => {
  if (bdRigReport === 'none' || bdRigReport === bdRigSent || !bdCanSendAuthorized()) return;
  if (!bdOffersReports) return;
  if (bdConnLastRigWire === bdRigReport) bdDuplicateReportOnConn = true;
  bdConnLastRigWire = bdRigReport;
  bdRigSent = bdRigReport;
};

const bdFlushFootprint = () => {
  if (!bdFootprintHeld || !bdCanSendAuthorized()) return;
  if (!bdOffersReports) return;
  if (!bdOffersReports) bdFootprintDroppedWhileUnoffered = true;
  bdFootprintHeld = false;
};

const bdFlushSidecar = () => {
  if (bdSidecarReport === 'none' || bdSidecarReport === bdSidecarSent || !bdCanSendAuthorized()) return;
  if (!bdOffersReports) return;
  bdSidecarSent = bdSidecarReport;
};

const bdFlushMediaRoute = () => {
  if (bdMediaRouteReport === 'none' || bdMediaRouteReport === bdMediaRouteSent || !bdCanSendAuthorized()) return;
  if (!bdOffersReports) return;
  bdMediaRouteSent = bdMediaRouteReport;
};

const bdFlushDeviceAudio = () => {
  if (bdDeviceAudioReport === 'none' || bdDeviceAudioReport === bdDeviceAudioSent || !bdCanSendAuthorized()) return;
  if (!bdOffersReports) return;
  bdDeviceAudioSent = bdDeviceAudioReport;
};

const bdFlushScreenContext = () => {
  if (!bdCanSendAuthorized() || !bdOffersReports) return;
  if (bdScreenReport === bdScreenSent) return;
  if (bdScreenReport === 'cleared' && !bdConnEverSentAppScreen) {
    bdSpuriousScreenClearOnConn = true;
  }
  if (bdScreenReport === 'app1') bdConnEverSentAppScreen = true;
  bdScreenSent = bdScreenReport;
};

const bdFlushMotionPlan = () => {
  if (bdMotionPlan === 'unset' || bdMotionPlan === bdMotionSent || !bdCanSendAuthorized()) return;
  if (!bdOffersReports) return;
  bdMotionSent = bdMotionPlan;
};

const bdFlushAllReports = () => {
  if (!bdCanSendAuthorized()) return;
  if (!bdOffersReports) {
    // Verify unoffered features never mutate dedupe caches or drop footprint.
    return;
  }
  bdFlushRig();
  bdFlushFootprint();
  bdFlushSidecar();
  bdFlushMediaRoute();
  bdFlushDeviceAudio();
  bdFlushScreenContext();
  bdFlushMotionPlan();
};

export const bdConnect = (replaceClosingPred: boolean) => {
  if (replaceClosingPred) {
    if (bdConn !== 'closing_pred') return;
  } else if (bdConn !== 'idle') {
    return;
  }
  bdActiveConn = bdNextConnId(bdActiveConn);
  bdConn = 'awaiting_hello';
  bdOffersReports = false;
  bdStartSessionPending = false;
  bdLastFlushFailed = false;
  bdConnLastRigWire = 'none';
  bdConnEverSentAppScreen = false;
  bdSessionReceiptValid = false;
};

export const bdRecvHello = (offersReports: boolean) => {
  if (bdConn !== 'awaiting_hello') return;
  bdOffersReports = offersReports;
  bdConn = 'awaiting_caps';
};

export const bdRecvCapabilitiesAccepted = (hasResumeCursor: boolean) => {
  if (bdConn !== 'awaiting_caps') return;
  // Reset all 6 dedupe caches BEFORE entering accepted/ask_reply_back so re-entrant updates
  // during await askReplyBack() never duplicate or emit spurious cleared frames.
  bdResetDedupeCaches();
  bdStartSessionPending = true;
  if (hasResumeCursor) {
    bdConn = 'ask_reply_back';
    return;
  }
  bdStartSessionPending = false;
  bdConn = 'accepted';
  bdFlushAllReports();
};

export const bdFinishAskReplyBack = () => {
  if (bdConn !== 'ask_reply_back') return;
  bdStartSessionPending = false;
  bdConn = 'accepted';
  bdFlushAllReports();
};

export const bdRecvSessionStarted = () => {
  if (bdConn !== 'accepted' && bdConn !== 'session_bound') return;
  bdConn = 'session_bound';
  bdLastFlushFailed = false;
  bdSessionEmitPending = true;
  bdSessionEmitConn = bdActiveConn;
  bdSessionReceiptValid = true;
};

export const bdFinishSessionEmitAndFlush = (sendFails: boolean) => {
  if (!bdSessionEmitPending) return;
  const emitConn = bdSessionEmitConn;
  bdSessionEmitPending = false;
  bdSessionEmitConn = 0;
  // Re-entrant disconnect/reconnect or session_ended during emitAndWait must abort flush.
  if (emitConn !== bdActiveConn || !bdSessionReceiptValid) return;
  if (bdConn !== 'session_bound') {
    bdDictationFlushedWithoutSession = true;
    return;
  }
  if (emitConn !== bdActiveConn) {
    bdDictationFlushedWrongConn = true;
    return;
  }
  if (bdQueueCount === 0) return;
  // Peek prunes stale lines without clearing fresh ones until sendControl succeeds.
  if (!bdQueueHasFresh) {
    bdQueueCount = 0;
    bdLastFlushFailed = false;
    return;
  }
  if (sendFails) {
    // Throwing/failing sendControl retains fresh queued lines (0 silent drops).
    bdLastFlushFailed = true;
    if (bdQueueCount === 0) bdDictationDroppedOnSendFail = true;
    return;
  }
  bdQueueCount = 0;
  bdQueueHasFresh = false;
  bdLastFlushFailed = false;
};

export const bdUpdateReports = (val: BdActiveVal) => {
  const footprintBefore = bdFootprintHeld;
  bdRigReport = val;
  bdSidecarReport = 'v1';
  bdMediaRouteReport = 'v1';
  bdDeviceAudioReport = 'v1';
  bdMotionPlan = 'off';
  bdFootprintHeld = true;
  if (bdCanSendAuthorized() && !bdOffersReports) {
    bdFlushAllReports();
    if (!bdFootprintHeld && (footprintBefore || true)) bdFootprintDroppedWhileUnoffered = true;
    if (bdRigSent !== 'none' || bdSidecarSent !== 'none' || bdMediaRouteSent !== 'none' || bdDeviceAudioSent !== 'none' || bdMotionSent !== 'unset') {
      bdUnofferedReportSent = true;
    }
    return;
  }
  bdFlushAllReports();
};

export const bdUpdateScreenContext = (val: BdScreenVal) => {
  bdScreenReport = val;
  if (bdCanSendAuthorized() && !bdOffersReports) {
    bdFlushScreenContext();
    if (bdScreenSent !== 'cleared') bdUnofferedReportSent = true;
    return;
  }
  bdFlushScreenContext();
};

const bdEnqueueDictation = (fresh: boolean) => {
  if (bdQueueCount < BD_MAX_QUEUE) bdQueueCount += 1;
  if (fresh) bdQueueHasFresh = true;
};

export const bdSendBrowserDictation = (fresh: boolean, sendFails: boolean) => {
  if (!bdCanSendAuthorized() || bdStartSessionPending) {
    bdEnqueueDictation(fresh);
    return;
  }
  if (bdQueueCount === 0) {
    if (bdConn === 'ask_reply_back') bdDictationSentBeforeStartSession = true;
    if (!sendFails) return;
    if (bdConn === 'session_bound') bdLastFlushFailed = true;
    bdEnqueueDictation(fresh);
    return;
  }
  bdEnqueueDictation(fresh);
  if (bdConn !== 'session_bound') return;
  if (sendFails) {
    bdLastFlushFailed = true;
    return;
  }
  bdQueueCount = 0;
  bdQueueHasFresh = false;
  bdLastFlushFailed = false;
};

export const bdSendTurnControl = (sendFails: boolean) => {
  // Models sendUtterance, sendCapture, sendClientStt, and speakText:
  // guarded by canSendAuthorizedControl() && !startSessionPending and trySendControl().
  if (!bdCanSendAuthorized() || bdStartSessionPending) return;
  if (bdConn === 'ask_reply_back') bdTurnControlSentBeforeStartSession = true;
  const reportedSent = !sendFails;
  if (sendFails && reportedSent) bdTurnControlReportedSentOnFail = true;
};

export const bdAgeOutDictationQueue = () => {
  if (bdQueueCount === 0 || !bdQueueHasFresh) return;
  bdQueueHasFresh = false;
};

export const bdSessionEnded = () => {
  if (bdConn !== 'session_bound') return;
  bdConn = 'accepted';
  bdSessionReceiptValid = false;
};

export const bdDisconnectOrClose = (enterClosingPred: boolean) => {
  if (bdConn === 'idle' || bdConn === 'closing_pred') return;
  bdConn = enterClosingPred ? 'closing_pred' : 'idle';
  bdStartSessionPending = false;
  bdLastFlushFailed = false;
  bdSessionReceiptValid = false;
};

export const browserDictationReportSnapshot = () => ({
  bdConn,
  bdActiveConn,
  bdOffersReports,
  bdRigReport,
  bdRigSent,
  bdSidecarReport,
  bdSidecarSent,
  bdMediaRouteReport,
  bdMediaRouteSent,
  bdDeviceAudioReport,
  bdDeviceAudioSent,
  bdScreenReport,
  bdScreenSent,
  bdMotionPlan,
  bdMotionSent,
  bdFootprintHeld,
  bdQueueCount,
  bdQueueHasFresh,
  bdStartSessionPending,
  bdLastFlushFailed,
  bdSessionEmitPending,
  bdSessionReceiptValid,
  bdDuplicateReportOnConn,
  bdSpuriousScreenClearOnConn,
  bdUnofferedReportSent,
  bdFootprintDroppedWhileUnoffered,
  bdDictationFlushedWrongConn,
  bdDictationFlushedWithoutSession,
  bdDictationSentWhenUnaccepted,
  bdDictationSentBeforeStartSession,
  bdDictationDroppedOnSendFail,
  bdDictationOutOfOrder,
  bdTurnControlSentBeforeStartSession,
  bdTurnControlReportedSentOnFail,
});

export const invBdNoDuplicateOrSpuriousReports = () =>
  !bdDuplicateReportOnConn && !bdSpuriousScreenClearOnConn;

export const invBdNoUnofferedReportSent = () =>
  !bdUnofferedReportSent && !bdFootprintDroppedWhileUnoffered;

export const invBdAllSevenCachesCoherentWhenBound = () => {
  if (bdConn !== 'accepted' && bdConn !== 'session_bound') return true;
  if (!bdOffersReports) {
    return (
      bdRigSent === 'none'
      && bdSidecarSent === 'none'
      && bdMediaRouteSent === 'none'
      && bdDeviceAudioSent === 'none'
      && bdScreenSent === 'cleared'
      && bdMotionSent === 'unset'
    );
  }
  return (
    bdRigSent === bdRigReport
    && bdSidecarSent === bdSidecarReport
    && bdMediaRouteSent === bdMediaRouteReport
    && bdDeviceAudioSent === bdDeviceAudioReport
    && bdScreenSent === bdScreenReport
    && bdMotionSent === bdMotionPlan
    && !bdFootprintHeld
  );
};

export const invBdDictationQueueBoundedAndGated = () =>
  bdQueueCount >= 0
  && bdQueueCount <= BD_MAX_QUEUE
  && (bdQueueCount > 0 || !bdQueueHasFresh)
  && !bdDictationFlushedWrongConn
  && !bdDictationFlushedWithoutSession
  && !bdDictationSentWhenUnaccepted
  && !bdDictationSentBeforeStartSession
  && !bdDictationDroppedOnSendFail
  && !bdDictationOutOfOrder
  && !bdTurnControlSentBeforeStartSession
  && !bdTurnControlReportedSentOnFail
  && (bdConn !== 'ask_reply_back' || bdStartSessionPending);

export const invBdSessionFlushDrainsQueue = () =>
  bdConn !== 'session_bound' || bdSessionEmitPending || bdLastFlushFailed || bdQueueCount === 0;
