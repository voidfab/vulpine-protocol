import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { PROTOCOL_VERSION, type ClientOwnerReceipt } from '@voidfab/vulpine-protocol';
import {
  clearHarnessSockets,
  HARNESS_SOCKET_STATES,
  harnessSocketBase,
  harnessSockets,
  installHarnessGlobals,
  registerHarnessClient,
  restoreHarnessGlobals,
  type HarnessSocket,
} from './clientHarness';
import {
  AUDIO_CONTEXT_RETIRE_BOUND_MS,
  BrowserDictationQueue,
  CLIENT_SPEECH_SLOTS_FEATURE,
  DICTATION_INSERT_REFUSED_FEATURE,
  GATEWAY_CLOSE_CODES,
  INITIAL_CLOSE_POLICY_STATE,
  INITIAL_HARDPOINT_TRANSITION_STATE,
  INITIAL_LINK_HEALTH_TRACKER,
  INITIAL_LINK_STATE,
  LinkTracker,
  MicrophonePcmStreamer,
  OFFERED_CONTROLS,
  SpeechSlotSession,
  StreamingAudioPlayer,
  VoiceGatewayClient,
  browserDictationControl,
  canRollbackHardpoint,
  controlOffered,
  createBrowserSttLoader,
  createSpeechCapabilityOffer,
  evaluateGatewayClose,
  initialBrowserSttOffer,
  linkFailureLine,
  linkTick,
  linkWord,
  observedCoreEvent,
  parseDictationPartial,
  parseDictationText,
  parseDictationTidy,
  parseEraseLastInsert,
  parseHardpointSlotSnapshot,
  parseSttLoadState,
  parseSttRecovered,
  liveSessionsEvent,
  reduceBrowserSttOffer,
  reduceHardpointTransition,
  reduceLinkState,
  selectHardpointTransitionView,
  serializeSpeechCapabilityOffer,
  type ClosePolicyState,
  type LinkState,
  type MicrophoneAudioFrame,
  type PathSample,
  type VoiceClientEvent,
  type VoiceDiagnosticRecord,
} from '../src/index';
import { DoorVoice, takeDoorLink, type DoorRecord } from '../src/reach/door';
import { MicEncoder, OPUS_FRAME_SAMPLES, ReplyDecoder } from '../src/reach/doorOpus';
import { dialRtcDoor } from '../src/reach/doorRtc';
import {
  MEDIA_KIND_REPLY,
  ReplyFence,
  decodeRtcFrame,
  encodeMediaFrame,
  encodeRtcFrame,
  frameLen32,
  hex,
  pinsStatement,
  rtcStreamId,
  type DoorPins,
  type MediaHeader,
} from '../src/reach/doorWire';
import * as ownerModel from './tla/ownerHandshake.tla';
import * as closeModel from './tla/closePolicyReconnect.tla';
import * as hardpointModel from './tla/hardpointTransition.tla';
import * as reachDoorModel from './tla/reachDoorRacing.tla';
import * as streamingAudioModel from './tla/streamingAudioLease.tla';
import * as linkHealthModel from './tla/linkHealthHysteresis.tla';
import * as rtcDoorStreamsModel from './tla/rtcDoorStreams.tla';
import * as livenessTimersModel from './tla/livenessTimers.tla';
import * as dictationCaptureModel from './tla/dictationCaptureGate.tla';
import * as routeRaceModel from './tla/routeRace.tla';
import * as replyCursorModel from './tla/replyCursor.tla';
import * as blobAudioResetModel from './tla/blobAudioResetEpoch.tla';
import * as backgroundWorkAckModel from './tla/backgroundWorkAck.tla';
import * as profileAndSessionListModel from './tla/profileAndSessionList.tla';
import * as ownerStoreFenceModel from './tla/ownerStoreFence.tla';
import * as modelFailoverPinModel from './tla/modelFailoverPin.tla';
import * as queueObserveModel from './tla/queueBackpressureAndObserve.tla';
import * as browserDictationReportModel from './tla/browserDictationAndReportFlush.tla';
import * as playbackEchoLeaseModel from './tla/playbackPauseAndEchoLease.tla';
import * as microphonePcmLifecycleModel from './tla/microphonePcmStreamerLifecycle.tla';
import * as playbackReferenceWindowModel from './tla/playbackReferenceWindow.tla';
import * as streamingOutputLifecycleModel from './tla/streamingOutputContextLifecycle.tla';
import * as streamingBackpressureModel from './tla/streamingPlaybackBackpressure.tla';
import * as doorVoiceTeardownModel from './tla/doorVoiceTeardown.tla';
import * as doorVoiceOpenCancelModel from './tla/doorVoiceOpenCancel.tla';
import * as takeDoorLinkPairingModel from './tla/takeDoorLinkPairing.tla';
import * as browserSttLifecycleModel from './tla/browserSttLifecycle.tla';
import * as dictationRoundTripModel from './tla/dictationRoundTrip.tla';
import * as speechSlotsAndReadingModel from './tla/speechSlotsAndReading.tla';
import * as retiringContextSlotModel from './tla/retiringContextSlot.tla';
import * as herdrAndToolsModel from './tla/herdrAndTools.tla';
import * as wakeRelayAndPeerControlsModel from './tla/wakeRelayAndPeerControls.tla';
import * as signedApprovalAndQueueSteerModel from './tla/signedApprovalAndQueueSteer.tla';
import * as presentationAndRenderReceiptsModel from './tla/presentationAndRenderReceipts.tla';
import * as injectSpanAndDeclaredFactsModel from './tla/injectSpanAndDeclaredFacts.tla';
import * as sessionControlBoundsModel from './tla/sessionControlBounds.tla';
import * as outboundControlBoundsModel from './tla/outboundControlBounds.tla';
import * as dictationOutboundBoundsModel from './tla/dictationOutboundBounds.tla';
import * as playbackVadBrowserSttBoundsModel from './tla/playbackVadBrowserSttBounds.tla';
import * as inboundServerEventBoundsModel from './tla/inboundServerEventBounds.tla';
import * as passthroughStateEventBoundsModel from './tla/passthroughStateEventBounds.tla';

const OWNER_O1: ClientOwnerReceipt = {
  owner_id: 'd98b1621-112e-4f04-ab43-ec9d56344101',
  resume_token: '01'.repeat(32),
  lease_generation: 1,
};

const HELLO_FRAME = { type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true };
const ACCEPTED_FRAME = (owner: ClientOwnerReceipt = OWNER_O1) => ({
  type: 'capabilities_accepted',
  input_sample_rate_hz: 24_000,
  input_channels: 1,
  binary_audio: true,
  owner,
});
const SESSION_FRAME = {
  type: 'session_started',
  session_id: 'sess-tla-1',
  continuity_id: 'cont-tla-1',
  model: null,
  interaction_mode: {
    requested: null,
    effective: 'radio',
    live: 'radio',
    schema_version: 1,
    policy_digest: 'ab'.repeat(32),
    source: 'builtin_default',
    apply_class: 'session_rebind',
    generation: 1,
  },
};

const flushMicrotasks = async () => {
  for (let i = 0; i < 8; i += 1) await Promise.resolve();
};
const flushTick = () => new Promise<void>((resolve) => setImmediate(resolve));

function assertOwnerInvariants() {
  expect(ownerModel.invOwnerHoldBlocksAdmission()).toBe(true);
  expect(ownerModel.invSessionRequiresAccepted()).toBe(true);
  expect(ownerModel.invAudioQueueBoundedAndGated()).toBe(true);
  expect(ownerModel.invLeaseGenerationMonotonic()).toBe(true);
  expect(ownerModel.invAcceptedHasSavedOwner()).toBe(true);
  expect(ownerModel.invNoHandshakeWedge()).toBe(true);
}

function assertCloseInvariants() {
  expect(closeModel.invStandDownBlocksDialAndTimer()).toBe(true);
  expect(closeModel.invProtocolMismatchNeverRetriesOnOnline()).toBe(true);
  expect(closeModel.invBackoffBounded()).toBe(true);
  expect(closeModel.invBoundImpliesCleanPolicy()).toBe(true);
  expect(closeModel.invLinkRefusedAndFailureMutuallyExclusive()).toBe(true);
  expect(closeModel.invLinkedImpliesCleanLinkState()).toBe(true);
}

function assertHardpointInvariants() {
  expect(hardpointModel.invLockCoherence()).toBe(true);
  expect(hardpointModel.invPreviewValidAndEligible()).toBe(true);
  expect(hardpointModel.invPreviewOnlyInActivePhases()).toBe(true);
  expect(hardpointModel.invFailedPreservesRollbackTarget()).toBe(true);
  expect(hardpointModel.invTransitionCountBounded()).toBe(true);
}

function assertReachDoorInvariants() {
  expect(reachDoorModel.invAtMostOneWinningTransport()).toBe(true);
  expect(reachDoorModel.invNoActiveDialWhenIdleOrFailed()).toBe(true);
  expect(reachDoorModel.invRememberedWayNotRedialed()).toBe(true);
  expect(reachDoorModel.invStaggerGating()).toBe(true);
  expect(reachDoorModel.invFenceNeverAheadOfServer()).toBe(true);
  expect(reachDoorModel.invFenceDominatesControl()).toBe(true);
  expect(reachDoorModel.invNoStaleOrAntipodeAdmitted()).toBe(true);
}

function assertStreamingAudioInvariants() {
  expect(streamingAudioModel.invPausedDisarmsTimers()).toBe(true);
  expect(streamingAudioModel.invContextCoherentWithPause()).toBe(true);
  expect(streamingAudioModel.invScheduledBoundedAndPlayingCoherent()).toBe(true);
  expect(streamingAudioModel.invAudibleAndClockWatchCoherent()).toBe(true);
  expect(streamingAudioModel.invNoCrossTurnLeaseClobber()).toBe(true);
  expect(streamingAudioModel.invNoDanglingClientLeaseWhenDisconnected()).toBe(true);
}

function assertLinkHealthModelInvariants() {
  expect(linkHealthModel.invNoPrematurePromotion()).toBe(true);
  expect(linkHealthModel.invFlakyHoldBoundedAndWakeSafe()).toBe(true);
  expect(linkHealthModel.invNoStaleWakingGrace()).toBe(true);
  expect(linkHealthModel.invIncidentAndWakingMutuallyExclusive()).toBe(true);
  expect(linkHealthModel.invIncidentCoherentWithHealthState()).toBe(true);
  expect(linkHealthModel.invNoSpuriousHealthyWithoutRx()).toBe(true);
}

function assertRtcDoorStreamsInvariants() {
  expect(rtcDoorStreamsModel.invEntriesReapedAndConsistent()).toBe(true);
  expect(rtcDoorStreamsModel.invEntriesEmptyWhenOver()).toBe(true);
  expect(rtcDoorStreamsModel.invNoFramesSentAfterClose()).toBe(true);
  expect(rtcDoorStreamsModel.invListenersDetachedWhenOver()).toBe(true);
  expect(rtcDoorStreamsModel.invPcCloseAndSettleAtMostOnce()).toBe(true);
  expect(rtcDoorStreamsModel.invLingerBoundsAndCompletion()).toBe(true);
  expect(rtcDoorStreamsModel.invDoorOrdinalsImplicitAndMonotonic()).toBe(true);
}

function assertLivenessTimersInvariants() {
  expect(livenessTimersModel.invGenerationMonotonic()).toBe(true);
  expect(livenessTimersModel.invZombieTimersNeverCloseFreshSocket()).toBe(true);
  expect(livenessTimersModel.invZeroLeakedTimersOnDisconnectOrClose()).toBe(true);
  expect(livenessTimersModel.invHelloAndLivenessTimerCoherent()).toBe(true);
  expect(livenessTimersModel.invLivenessBackoffBounded()).toBe(true);
}

function assertDictationCaptureInvariants() {
  expect(dictationCaptureModel.invNoStuckMicMute()).toBe(true);
  expect(dictationCaptureModel.invNoOrphanedDictationPause()).toBe(true);
  expect(dictationCaptureModel.invNoDoubleRetireRace()).toBe(true);
  expect(dictationCaptureModel.invDictationReviewRefusalCoherent()).toBe(true);
}

function assertRouteRaceInvariants() {
  expect(routeRaceModel.invRrNoLeakedRaceSockets()).toBe(true);
  expect(routeRaceModel.invRrLoserHandlersDetached()).toBe(true);
  expect(routeRaceModel.invRrNoDoubleDisconnectOrError()).toBe(true);
  expect(routeRaceModel.invRrBackoffAndJitterBounded()).toBe(true);
  expect(routeRaceModel.invRrNoStaleBoundUptimeAcrossClosingReplace()).toBe(true);
}

function assertReplyCursorInvariants() {
  expect(replyCursorModel.invRcNeverReplaysCutTurn()).toBe(true);
  expect(replyCursorModel.invRcNeverReplaysCompletedOrFresh()).toBe(true);
  expect(replyCursorModel.invRcNeverDuplicatesChunksAcrossReconnects()).toBe(true);
  expect(replyCursorModel.invRcResumingClearedWhenDisconnected()).toBe(true);
  expect(replyCursorModel.invRcCursorAndResumingDisjoint()).toBe(true);
  expect(replyCursorModel.invRcCursorBoundsCoherent()).toBe(true);
}

function assertBlobAudioResetInvariants() {
  expect(blobAudioResetModel.invBaNoSpuriousMismatchOnReset()).toBe(true);
  expect(blobAudioResetModel.invBaNoStaleAudioEmitted()).toBe(true);
  expect(blobAudioResetModel.invBaNoCrossTurnMetadataSteal()).toBe(true);
  expect(blobAudioResetModel.invBaNoStaleBlobFailureRetire()).toBe(true);
  expect(blobAudioResetModel.invBaPreAdmissionClean()).toBe(true);
  expect(blobAudioResetModel.invBaRetiredClean()).toBe(true);
}

function assertBackgroundWorkAckInvariants() {
  expect(backgroundWorkAckModel.invBwCacheBoundedAndUnique()).toBe(true);
  expect(backgroundWorkAckModel.invBwNoDuplicateEmitWhileCached()).toBe(true);
  expect(backgroundWorkAckModel.invBwNoAckOnStaleSocket()).toBe(true);
  expect(backgroundWorkAckModel.invBwConflictAlwaysRejected()).toBe(true);
  expect(backgroundWorkAckModel.invBwStrippedRetryCompatible()).toBe(true);
}

function assertProfileAndSessionListInvariants() {
  expect(profileAndSessionListModel.invPsUiPendingMatchesState()).toBe(true);
  expect(profileAndSessionListModel.invPsConfirmedMatchesWhenNotPending()).toBe(true);
  expect(profileAndSessionListModel.invPsNoPendingLeakWhenIdleOrHeld()).toBe(true);
  expect(profileAndSessionListModel.invPsNoPendingAsksWhenDisconnected()).toBe(true);
  expect(profileAndSessionListModel.invPsAskQueueBoundedAndCoherent()).toBe(true);
  expect(profileAndSessionListModel.invPsNoCrossConnAskLeakOrWrongMatch()).toBe(true);
}

function assertOwnerStoreFenceInvariants() {
  expect(ownerStoreFenceModel.invOsfPendingOpsBounded()).toBe(true);
  expect(ownerStoreFenceModel.invOsfHoldBlocksActiveTransportAndTimers()).toBe(true);
  expect(ownerStoreFenceModel.invOsfSerialWriteFence()).toBe(true);
  expect(ownerStoreFenceModel.invOsfTimeoutFenceNeverReleases()).toBe(true);
  expect(ownerStoreFenceModel.invOsfNoAdmissionOrRaceWinWhenHeld()).toBe(true);
  expect(ownerStoreFenceModel.invOsfFallbackRetainsProfile()).toBe(true);
}

function assertModelFailoverPinInvariants() {
  expect(modelFailoverPinModel.invMfNoFailoverPinnedOnReconnect()).toBe(true);
  expect(modelFailoverPinModel.invMfStickySupersedesFailover()).toBe(true);
  expect(modelFailoverPinModel.invMfNoStalePriorCorruption()).toBe(true);
  expect(modelFailoverPinModel.invMfCleanFailoverStateWhenDisconnected()).toBe(true);
  expect(modelFailoverPinModel.invMfUnpinnedNeverEqualsPin()).toBe(true);
  expect(modelFailoverPinModel.invMfPinMatchesTruePinWhenSettled()).toBe(true);
}

function assertQueueObserveInvariants() {
  expect(queueObserveModel.invQoQueueBoundsExact()).toBe(true);
  expect(queueObserveModel.invQoZeroLeakWhenDrained()).toBe(true);
  expect(queueObserveModel.invQoNoCountOrByteAccountingError()).toBe(true);
  expect(queueObserveModel.invQoObserveIsolatedFromOwnSession()).toBe(true);
  expect(queueObserveModel.invQoObserveCleanWhenNotBound()).toBe(true);
  expect(queueObserveModel.invQoNoLeakedOrCorruptedObserveEvents()).toBe(true);
}

function assertBrowserDictationReportInvariants() {
  expect(browserDictationReportModel.invBdNoDuplicateOrSpuriousReports()).toBe(true);
  expect(browserDictationReportModel.invBdNoUnofferedReportSent()).toBe(true);
  expect(browserDictationReportModel.invBdAllSevenCachesCoherentWhenBound()).toBe(true);
  expect(browserDictationReportModel.invBdDictationQueueBoundedAndGated()).toBe(true);
  expect(browserDictationReportModel.invBdSessionFlushDrainsQueue()).toBe(true);
}

function assertPlaybackEchoLeaseInvariants() {
  expect(playbackEchoLeaseModel.invPeNoOrphanedEchoRiskLease()).toBe(true);
  expect(playbackEchoLeaseModel.invPeEchoRiskAndObservedMutuallyExclusive()).toBe(true);
  expect(playbackEchoLeaseModel.invPePausedClearsEchoRiskAndVad()).toBe(true);
  expect(playbackEchoLeaseModel.invPeCleanWhenDisconnectedOrSessionEnded()).toBe(true);
  expect(playbackEchoLeaseModel.invPeValidVadHintsNeverSuppressed()).toBe(true);
  expect(playbackEchoLeaseModel.invPeNoCrossSessionOrUndeclaredPauseErrors()).toBe(true);
}

function assertMicrophonePcmLifecycleInvariants() {
  expect(microphonePcmLifecycleModel.invMpNoLeaksOrDeadTrack()).toBe(true);
  expect(microphonePcmLifecycleModel.invMpListeningResourcesCoherent()).toBe(true);
  expect(microphonePcmLifecycleModel.invMpNoStaleOrDuplicateObservers()).toBe(true);
  expect(microphonePcmLifecycleModel.invMpNoPostCancelSideEffects()).toBe(true);
  expect(microphonePcmLifecycleModel.invMpRetireCountBounded()).toBe(true);
}

function assertPlaybackReferenceWindowInvariants() {
  expect(playbackReferenceWindowModel.invPrNoEchoRiskWhenPausedOrNoCtx()).toBe(true);
  expect(playbackReferenceWindowModel.invPrFutureQueryPreservesHistory()).toBe(true);
  expect(playbackReferenceWindowModel.invPrFailClosedAccurate()).toBe(true);
  expect(playbackReferenceWindowModel.invPrNoStaleWindowAfterStopOrRebuild()).toBe(true);
}

function assertStreamingOutputLifecycleInvariants() {
  expect(streamingOutputLifecycleModel.invSoNoDoubleOrConcurrentContextOp()).toBe(true);
  expect(streamingOutputLifecycleModel.invSoNoStaleResumeOrEnsure()).toBe(true);
  expect(streamingOutputLifecycleModel.invSoPausedDisarmsTimersAndMatchesBackstop()).toBe(true);
  expect(streamingOutputLifecycleModel.invSoSettledPauseCoherence()).toBe(true);
  expect(streamingOutputLifecycleModel.invSoSyncCtxCoherentWithLive()).toBe(true);
  expect(streamingOutputLifecycleModel.invSoRetiringBounded()).toBe(true);
}

function assertStreamingBackpressureInvariants() {
  expect(streamingBackpressureModel.invBpNoOrphanedLeaseOrPlayingMismatch()).toBe(true);
  expect(streamingBackpressureModel.invBpNoStaleScheduleOrDoubleStop()).toBe(true);
  expect(streamingBackpressureModel.invBpWaitersCoherentAndUnwedged()).toBe(true);
  expect(streamingBackpressureModel.invBpPendingSetsBoundedAndCoherent()).toBe(true);
  expect(streamingBackpressureModel.invBpDrainedTurnCoherent()).toBe(true);
  expect(streamingBackpressureModel.invBpPausedNeverWaitsOnCapacity()).toBe(true);
}

function assertDoorVoiceTeardownInvariants() {
  expect(doorVoiceTeardownModel.invDvNoPostCloseSendOrCallback()).toBe(true);
  expect(doorVoiceTeardownModel.invDvTransportClosedAtMostOnce()).toBe(true);
  expect(doorVoiceTeardownModel.invDvPumpsAndWritersReapedOnClose()).toBe(true);
  expect(doorVoiceTeardownModel.invDvNoUnhandledPumpRejection()).toBe(true);
  expect(doorVoiceTeardownModel.invDvNoLeakedCodecsOrAudioData()).toBe(true);
  expect(doorVoiceTeardownModel.invDvNoDoubleOpusCloseOrPostCloseOp()).toBe(true);
}

function assertDoorVoiceOpenCancelInvariants() {
  expect(doorVoiceOpenCancelModel.invDvoZeroLockedStreamsWhenSettled()).toBe(true);
  expect(doorVoiceOpenCancelModel.invDvoZeroLingeringReadersWhenSettled()).toBe(true);
  expect(doorVoiceOpenCancelModel.invDvoZeroLeakedTimersWhenSettled()).toBe(true);
  expect(doorVoiceOpenCancelModel.invDvoRtcEntriesReapedOnFailAndKnock()).toBe(true);
  expect(doorVoiceOpenCancelModel.invDvoNoOpenVoiceAfterAbort()).toBe(true);
}

function assertTakeDoorLinkPairingInvariants() {
  expect(takeDoorLinkPairingModel.invTdlZeroLockedStreamsWhenSettled()).toBe(true);
  expect(takeDoorLinkPairingModel.invTdlZeroLeakedTimersWhenSettled()).toBe(true);
  expect(takeDoorLinkPairingModel.invTdlNoPartialPairingState()).toBe(true);
  expect(takeDoorLinkPairingModel.invTdlNoActionAfterAbort()).toBe(true);
  expect(takeDoorLinkPairingModel.invTdlWriterClosedCoherence()).toBe(true);
}

function assertBrowserSttLifecycleInvariants() {
  expect(browserSttLifecycleModel.invBslSingleFlightAndPinBeforeImport()).toBe(true);
  expect(browserSttLifecycleModel.invBslLoaderStateAndPendingCoherent()).toBe(true);
  expect(browserSttLifecycleModel.invBslOfferCoherent()).toBe(true);
  expect(browserSttLifecycleModel.invBslQueueBoundsAndReentrantSafe()).toBe(true);
}

function assertDictationRoundTripInvariants() {
  expect(dictationRoundTripModel.invDrtControlsGatedByReady()).toBe(true);
  expect(dictationRoundTripModel.invDrtRefusalRequiresOfferedFeature()).toBe(true);
  expect(dictationRoundTripModel.invDrtServerEventsRequireAdmission()).toBe(true);
  expect(dictationRoundTripModel.invDrtEncodingAndEraseFallbackSafe()).toBe(true);
  expect(dictationRoundTripModel.invDrtCleanWhenClosed()).toBe(true);
}

function assertSpeechSlotsAndReadingInvariants() {
  expect(speechSlotsAndReadingModel.invSsrSpeechSlotTurnAuthorityAndCoherence()).toBe(true);
  expect(speechSlotsAndReadingModel.invSsrHelloOfferMatchesAudioMode()).toBe(true);
  expect(speechSlotsAndReadingModel.invSsrAudioReceiptAdmissionSound()).toBe(true);
  expect(speechSlotsAndReadingModel.invSsrControlsGatedByReadyAndOffer()).toBe(true);
  expect(speechSlotsAndReadingModel.invSsrReadingProgressAdmittedAndValid()).toBe(true);
}

function assertRetiringContextSlotInvariants() {
  expect(retiringContextSlotModel.invRcsZeroTimerAndCancelLeaks()).toBe(true);
  expect(retiringContextSlotModel.invRcsSingleBudgetEnforced()).toBe(true);
  expect(retiringContextSlotModel.invRcsNoFalseSettledOnUnsettled()).toBe(true);
  expect(retiringContextSlotModel.invRcsNoHungClosePoisoning()).toBe(true);
  expect(retiringContextSlotModel.invRcsCancelPreservesPending()).toBe(true);
}

function assertHerdrAndToolsInvariants() {
  expect(herdrAndToolsModel.invHtHerdrBoundToLiveSession()).toBe(true);
  expect(herdrAndToolsModel.invHtTurnControlsGated()).toBe(true);
  expect(herdrAndToolsModel.invHtMalformedNeverEmitted()).toBe(true);
  expect(herdrAndToolsModel.invHtAvatarOfferAndRigCoherent()).toBe(true);
  expect(herdrAndToolsModel.invHtCleanWhenClosed()).toBe(true);
}

function assertWakeRelayAndPeerControlsInvariants() {
  expect(wakeRelayAndPeerControlsModel.invWrpNoUnofferedOrPreAcceptedSend()).toBe(true);
  expect(wakeRelayAndPeerControlsModel.invWrpWakeTokenRequiresFullGate()).toBe(true);
  expect(wakeRelayAndPeerControlsModel.invWrpAdditiveControlsMatchOffers()).toBe(true);
  expect(wakeRelayAndPeerControlsModel.invWrpWebPushKeyGated()).toBe(true);
  expect(wakeRelayAndPeerControlsModel.invWrpCleanOffersAndTracesAcrossDisconnect()).toBe(true);
}

function assertSignedApprovalAndQueueSteerInvariants() {
  expect(signedApprovalAndQueueSteerModel.invSaNoInvalidOrUnofferedSend()).toBe(true);
  expect(signedApprovalAndQueueSteerModel.invSaTurnControlsRequireReady()).toBe(true);
  expect(signedApprovalAndQueueSteerModel.invSaOfferedFeaturesMatchSent()).toBe(true);
  expect(signedApprovalAndQueueSteerModel.invSaCursorSafeAcrossFailedSend()).toBe(true);
  expect(signedApprovalAndQueueSteerModel.invSaApprovalRestorationValid()).toBe(true);
  expect(signedApprovalAndQueueSteerModel.invSaCleanAcrossDisconnect()).toBe(true);
}

function assertPresentationAndRenderReceiptsInvariants() {
  expect(presentationAndRenderReceiptsModel.invPrrNoUnofferedOrMalformedControls()).toBe(true);
  expect(presentationAndRenderReceiptsModel.invPrrRenderReceiptTraceAndOfferCoherent()).toBe(true);
  expect(presentationAndRenderReceiptsModel.invPrrChipTapRequiresDeclaredOfferAndReady()).toBe(true);
  expect(presentationAndRenderReceiptsModel.invPrrDeclaredFeatureEventsGated()).toBe(true);
  expect(presentationAndRenderReceiptsModel.invPrrAvatarVocabRetryNeverPoisoned()).toBe(true);
  expect(presentationAndRenderReceiptsModel.invPrrCleanAcrossDisconnect()).toBe(true);
}

function assertInjectSpanAndDeclaredFactsInvariants() {
  expect(injectSpanAndDeclaredFactsModel.invIsfNoInvalidOrEarlyInjectSpan()).toBe(true);
  expect(injectSpanAndDeclaredFactsModel.invIsfGatewaySpanAlwaysClosable()).toBe(true);
  expect(injectSpanAndDeclaredFactsModel.invIsfDeclaredFactsAndBrainUiGated()).toBe(true);
  expect(injectSpanAndDeclaredFactsModel.invIsfAdditiveControlsMatchOffers()).toBe(true);
  expect(injectSpanAndDeclaredFactsModel.invIsfStartSessionPendingBlocksTurnControls()).toBe(true);
  expect(injectSpanAndDeclaredFactsModel.invIsfCleanAcrossDisconnect()).toBe(true);
}

function assertSessionControlBoundsInvariants() {
  expect(sessionControlBoundsModel.invScbNoInvalidOrEarlyTurnControls()).toBe(true);
  expect(sessionControlBoundsModel.invScbNoAvatarMisroute()).toBe(true);
  expect(sessionControlBoundsModel.invScbRoomBoundsAndHelloIsolation()).toBe(true);
  expect(sessionControlBoundsModel.invScbPersonaCoherentAcrossReconnect()).toBe(true);
  expect(sessionControlBoundsModel.invScbModelNeverMutatedPrematurely()).toBe(true);
  expect(sessionControlBoundsModel.invScbCleanAcrossDisconnect()).toBe(true);
}

function assertOutboundControlBoundsInvariants() {
  expect(outboundControlBoundsModel.invOcbNoInvalidOrEarlyControls()).toBe(true);
  expect(outboundControlBoundsModel.invOcbNoUnofferedOrMisroutedControls()).toBe(true);
  expect(outboundControlBoundsModel.invOcbListPendingBoundedAndCoherent()).toBe(true);
  expect(outboundControlBoundsModel.invOcbCleanAcrossDisconnect()).toBe(true);
}

function assertDictationOutboundBoundsInvariants() {
  expect(dictationOutboundBoundsModel.invDobNoInvalidOrEarlyControls()).toBe(true);
  expect(dictationOutboundBoundsModel.invDobRefusalRequiresOffer()).toBe(true);
  expect(dictationOutboundBoundsModel.invDobReleaseAndEraseBoundsSafe()).toBe(true);
  expect(dictationOutboundBoundsModel.invDobCleanAcrossDisconnect()).toBe(true);
}

function assertPlaybackVadBrowserSttBoundsInvariants() {
  expect(playbackVadBrowserSttBoundsModel.invPvbNoInvalidOrEarlyControls()).toBe(true);
  expect(playbackVadBrowserSttBoundsModel.invPvbPlaybackAndEchoExclusive()).toBe(true);
  expect(playbackVadBrowserSttBoundsModel.invPvbBrowserQueueBoundedAndValid()).toBe(true);
  expect(playbackVadBrowserSttBoundsModel.invPvbCleanAcrossDisconnect()).toBe(true);
}

function assertInboundServerEventBoundsInvariants() {
  expect(inboundServerEventBoundsModel.invIseNoPoisonedClientState()).toBe(true);
  expect(inboundServerEventBoundsModel.invIseNoUnsafeOrInheritedEmission()).toBe(true);
  expect(inboundServerEventBoundsModel.invIseAudioChunkCorrelationSafe()).toBe(true);
  expect(inboundServerEventBoundsModel.invIsePauseRequiresDeclaration()).toBe(true);
  expect(inboundServerEventBoundsModel.invIseCleanAcrossDisconnect()).toBe(true);
}

function helloFeaturesOf(ws: HarnessSocket): unknown {
  const hello = ws.sent.find((f) => f.type === 'hello');
  const caps = hello && typeof hello.capabilities === 'object' && hello.capabilities !== null ? hello.capabilities : null;
  return caps && Object.hasOwn(caps, 'features') ? Reflect.get(caps, 'features') : undefined;
}

describe('TLA-ts formal models parity and counterexample regressions', () => {
  beforeEach(() => installHarnessGlobals({ setTimeout: () => 1, clearTimeout() {} }));
  afterEach(restoreHarnessGlobals);

  test('regression: pre-admission audio_reset coalesced with hello or capabilities_accepted does not wedge handshake', async () => {
    let saved: ClientOwnerReceipt | null = null;
    const events: VoiceClientEvent[] = [];
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'tla-regression',
      agent: 'operator',
      ownerStore: {
        load: () => saved,
        save: (_url, r) => {
          saved = { ...r };
        },
        clear: () => {
          saved = null;
        },
      },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(client);
    client.onEvent((ev) => {
      events.push(ev);
    });
    client.connect();
    const ws = harnessSockets()[0]!;
    ws.onopen?.();

    // Coalesce hello + audio_reset synchronously before microtasks run.
    ws.receive(HELLO_FRAME);
    ws.receive({ type: 'audio_reset', reason: 'pre_admission_hello' });
    await flushMicrotasks();
    expect(ws.closed).toBe(false);
    expect(ws.sent.map((f) => f.type)).toEqual(['hello']);

    // Coalesce capabilities_accepted + audio_reset synchronously before microtasks run.
    ws.receive(ACCEPTED_FRAME(OWNER_O1));
    ws.receive({ type: 'audio_reset', reason: 'pre_admission_caps' });
    await flushMicrotasks();
    expect(ws.closed).toBe(false);
    expect(saved).toEqual(OWNER_O1);
    expect(ws.sent.map((f) => f.type)).toEqual(['hello', 'start_session']);

    ws.receive(SESSION_FRAME);
    await flushMicrotasks();
    expect(events.some((e) => e.type === 'ready')).toBe(true);
    expect(events.filter((e) => e.type === 'audio_reset')).toHaveLength(2);
  });

  test('ownerHandshake.tla.ts model parity with VoiceGatewayClient', async () => {
    let saved: ClientOwnerReceipt | null = null;
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'tla-owner-parity',
      agent: 'operator',
      ownerStore: {
        load: () => saved,
        save: (_url, r) => {
          saved = { ...r };
        },
        clear: () => {
          saved = null;
        },
      },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(client);

    ownerModel.toggleStoreSupportsClear();
    ownerModel.toggleStoreSupportsClear();
    ownerModel.connectSocket();
    assertOwnerInvariants();
    client.connect();
    const ws = harnessSockets()[0]!;
    ws.onopen?.();

    ownerModel.recvGatewayHello();
    ownerModel.recvAudioReset();
    ownerModel.processGatewayHello(false);
    assertOwnerInvariants();
    ws.receive(HELLO_FRAME);
    ws.receive({ type: 'audio_reset', reason: 'coalesced' });
    await flushMicrotasks();
    expect(ownerModel.ownerSnapshot().handshakeStage).toBe('awaiting_capabilities');

    ownerModel.recvCapabilitiesAccepted();
    ownerModel.recvAudioReset();
    ownerModel.processCapabilitiesAccepted('o1', 1, false);
    assertOwnerInvariants();
    ws.receive(ACCEPTED_FRAME(OWNER_O1));
    ws.receive({ type: 'audio_reset', reason: 'coalesced2' });
    await flushMicrotasks();
    expect(ownerModel.ownerSnapshot().handshakeStage).toBe('accepted');
    expect(ownerModel.ownerSnapshot().storedLeaseGen).toBe(1);
    expect(saved?.lease_generation).toBe(1);

    ownerModel.recvSessionStarted();
    ownerModel.recvAudioChunkMeta();
    ownerModel.recvAudioBinary(true);
    assertOwnerInvariants();
    ws.receive(SESSION_FRAME);
    await flushMicrotasks();
    ws.receive({
      type: 'audio_chunk',
      turn_id: 't1',
      index: '0',
      byte_len: 4,
      sample_rate_hz: 24_000,
      channels: 1,
    });
    ws.receiveBinary(new Uint8Array(4));
    await flushMicrotasks();
    expect(ws.closed).toBe(false);
    expect(ownerModel.ownerSnapshot().pendingAudioCount).toBe(0);

    // Exercise remaining model actions (owner error, timeout, update_needed, close) under invariants.
    ownerModel.ownerSocketClose();
    ownerModel.connectSocket();
    ownerModel.helloTimeout();
    ownerModel.connectSocket();
    ownerModel.recvGatewayHello();
    ownerModel.processGatewayHello(false);
    ownerModel.recvOwnerError('owner_refused', false);
    ownerModel.recvUpdateNeeded();
    assertOwnerInvariants();
  });

  test('closePolicyReconnect.tla.ts parity and regression: error clears stale refused in linkState', () => {
    const T = 1_800_000_000_000;
    let policy: ClosePolicyState = INITIAL_CLOSE_POLICY_STATE;
    let link: LinkState = INITIAL_LINK_STATE;

    closeModel.dial();
    assertCloseInvariants();

    // Protocol mismatch triggers immediate stand-down without retryOnOnline.
    const mismatch = evaluateGatewayClose(policy, {
      code: GATEWAY_CLOSE_CODES.protocolMismatch,
      reason: 'v99',
      heartbeatFastRetryUsed: false,
      refusalThreshold: 2,
    });
    expect(mismatch.action).toBe('stand_down');
    policy = mismatch.state;
    if (mismatch.action === 'stand_down') {
      link = reduceLinkState(link, { type: 'refused', ...mismatch.refused }, T);
    }
    closeModel.socketClose('protocol_mismatch', false);
    assertCloseInvariants();
    expect(closeModel.snapshot().standDownReason).toBe('protocol_mismatch');
    expect(closeModel.snapshot().standDownRetryOnOnline).toBe(false);
    expect(linkWord(link, T)).toBe('refused');

    // Online and visibility must not clear protocol_mismatch stand-down.
    closeModel.windowOnline();
    closeModel.documentVisible();
    assertCloseInvariants();
    expect(closeModel.snapshot().socketPhase).toBe('closed');

    // Regression: manual reconnect dials and immediately hits unreachable before reconnecting event.
    closeModel.manualReconnect();
    closeModel.dialFailureError('unreachable');
    assertCloseInvariants();
    link = reduceLinkState(link, { type: 'error', reason: 'unreachable' }, T + 100);
    expect(link.refused).toBeUndefined();
    expect(link.reason).toBe('unreachable');
    expect(linkWord(link, T + 100)).toBe('dialing');
    expect(linkFailureLine(link, 'ws://127.0.0.1:28780', T + 100)).toBe(
      'No gateway answered at ws://127.0.0.1:28780.',
    );

    // Exercise heartbeat fast retry, write_stalled 4409, timer fire, and bind recovery.
    closeModel.socketClose('heartbeat_timeout', false);
    closeModel.reconnectTimerFire();
    closeModel.socketClose('write_stalled_4409', false);
    closeModel.reconnectTimerFire();
    closeModel.bindSession();
    assertCloseInvariants();
    expect(closeModel.snapshot().linkLinked).toBe(true);
    expect(closeModel.snapshot().standDownReason).toBe('none');
  });

  test('hardpointTransition.tla.ts parity and regression: APPLY_FAILED preserves rollback target and clears preview', () => {
    const snapshot = parseHardpointSlotSnapshot({
      slot: 'stt',
      options: [
        { model_id: 'm1', provider: 'p', runtime: 'r', pin_status: 'pinned', compatible: true, is_attached: true },
        { model_id: 'm2', provider: 'p', runtime: 'r', pin_status: 'pinned', compatible: true, is_attached: false },
        { model_id: 'm3', provider: 'p', runtime: 'r', pin_status: 'unpinned', compatible: true, is_attached: false },
        {
          model_id: 'm_bad_digest',
          provider: 'p',
          runtime: 'r',
          pin_status: 'digest_mismatch',
          compatible: true,
          is_attached: false,
        },
        {
          model_id: 'm_incompat',
          provider: 'p',
          runtime: 'r',
          pin_status: 'pinned',
          compatible: false,
          is_attached: false,
        },
      ],
    });

    // Step 1: commit m1 -> m2 in lockstep (real reducer + TLA model).
    let state = reduceHardpointTransition(INITIAL_HARDPOINT_TRANSITION_STATE, { type: 'OPEN_SLOT', snapshot });
    hardpointModel.openSlot('stt');
    state = reduceHardpointTransition(state, { type: 'SELECT_CANDIDATE', modelId: 'm2' });
    hardpointModel.selectCandidate('m2');
    state = reduceHardpointTransition(state, { type: 'PREVIEW' });
    hardpointModel.preview();
    state = reduceHardpointTransition(state, { type: 'REQUEST_CONFIRM' });
    hardpointModel.requestConfirm();
    state = reduceHardpointTransition(state, { type: 'CONFIRM', confirmPhrase: state.preview!.confirm_phrase });
    hardpointModel.confirm(true, false);
    state = reduceHardpointTransition(state, { type: 'APPLY_COMMITTED', slot: 'stt', appliedModelId: 'm2' });
    hardpointModel.applyCommitted('stt');
    assertHardpointInvariants();
    expect(state.attachedModelId).toBe('m2');
    expect(state.priorWorkingModelId).toBe('m1');
    expect(canRollbackHardpoint(state)).toBe(true);

    // Step 2 (Regression): attempt m2 -> m3, then APPLY_FAILED must keep priorWorkingModelId='m1' and clear preview!
    state = reduceHardpointTransition(state, { type: 'SELECT_CANDIDATE', modelId: 'm3' });
    hardpointModel.selectCandidate('m3');
    state = reduceHardpointTransition(state, { type: 'PREVIEW' });
    hardpointModel.preview();
    state = reduceHardpointTransition(state, { type: 'CONFIRM', confirmPhrase: state.preview!.confirm_phrase });
    hardpointModel.confirm(true, false);
    state = reduceHardpointTransition(state, { type: 'APPLY_FAILED', slot: 'stt', reason: 'probe_timeout' });
    hardpointModel.applyFailed('stt');
    assertHardpointInvariants();

    expect(state.phase).toBe('failed');
    expect(state.attachedModelId).toBe('m2');
    expect(state.priorWorkingModelId).toBe('m1');
    expect(state.preview).toBeNull();
    expect(canRollbackHardpoint(state)).toBe(true);
    const failedView = selectHardpointTransitionView(state);
    expect(failedView.confirmPhrase).toBeNull();
    expect(failedView.buttons.rollback.enabled).toBe(true);
    expect(failedView.buttons.rollback.targetModelId).toBe('m1');
    expect(hardpointModel.hardpointSnapshot().priorWorking).toBe('m1');
    expect(hardpointModel.hardpointSnapshot().previewTarget).toBe('none');

    // Step 3: rollback m2 -> m1 still works after the failed m2 -> m3 attempt; also exercise auto_rolled_back & cancel.
    state = reduceHardpointTransition(state, { type: 'REQUEST_ROLLBACK' });
    hardpointModel.requestRollback();
    state = reduceHardpointTransition(state, { type: 'CONFIRM', confirmPhrase: state.preview!.confirm_phrase });
    hardpointModel.confirm(true, false);
    state = reduceHardpointTransition(state, {
      type: 'APPLY_AUTO_ROLLED_BACK',
      slot: 'stt',
      reason: 'transient',
      restoredModelId: 'm2',
    });
    hardpointModel.applyAutoRolledBack('stt');
    state = reduceHardpointTransition(state, { type: 'CANCEL' });
    hardpointModel.cancel();
    assertHardpointInvariants();
    expect(state.phase).toBe('idle');
    expect(hardpointModel.hardpointSnapshot().phase).toBe('idle');
  });

  test('reachDoorRacing.tla.ts model parity and regressions: ReplyFence antipode, early datagram wraparound, and dialWeb NotSupportedError cleanup', async () => {
    // 1. Offline TLA-ts model coverage: every action & invariant.
    reachDoorModel.startDial(false);
    assertReachDoorInvariants();
    reachDoorModel.rtcStaggerFire();
    reachDoorModel.relayStaggerFire();
    assertReachDoorInvariants();
    reachDoorModel.wayFails('wt_home');
    reachDoorModel.wayAnswers('rtc_home');
    assertReachDoorInvariants();
    expect(reachDoorModel.reachDoorSnapshot().winnerWay).toBe('rtc_home');
    expect(reachDoorModel.reachDoorSnapshot().rememberedWay).toBe('rtc_home');

    // Wraparound 6 -> 7 -> 0 -> 1 with early datagram beating control frame, plus stale & antipode drops.
    reachDoorModel.serverAdvanceEpoch();
    reachDoorModel.recvReplyDatagram('current');
    reachDoorModel.recvControlEpochAdvance();
    reachDoorModel.recvReplyDatagram('current');
    reachDoorModel.recvReplyDatagram('stale');
    reachDoorModel.recvReplyDatagram('antipode');
    assertReachDoorInvariants();
    expect(reachDoorModel.reachDoorSnapshot().fenceEpoch).toBe(7);
    expect(reachDoorModel.reachDoorSnapshot().controlEpoch).toBe(7);
    expect(reachDoorModel.reachDoorSnapshot().droppedCurrentTurn).toBe(false);
    expect(reachDoorModel.reachDoorSnapshot().admittedStale).toBe(false);

    reachDoorModel.serverAdvanceEpoch();
    reachDoorModel.recvReplyDatagram('current');
    reachDoorModel.recvControlEpochAdvance();
    reachDoorModel.recvReplyDatagram('current');
    assertReachDoorInvariants();
    expect(reachDoorModel.reachDoorSnapshot().fenceEpoch).toBe(0);

    reachDoorModel.closeSession();
    assertReachDoorInvariants();

    // Remembered-way alone success, failure fallback, and timeout + late drop.
    reachDoorModel.startDial(true);
    reachDoorModel.aloneAnswers();
    assertReachDoorInvariants();
    reachDoorModel.closeSession();

    reachDoorModel.startDial(true);
    reachDoorModel.aloneFails();
    reachDoorModel.wayFails('wt_home');
    reachDoorModel.wayAnswers('wt_relay');
    assertReachDoorInvariants();
    reachDoorModel.closeSession();

    reachDoorModel.startDial(true);
    reachDoorModel.aloneTimesOut();
    reachDoorModel.lateAloneResolvesAndDrops();
    reachDoorModel.wayFails('wt_home');
    reachDoorModel.wayFails('rtc_home');
    assertReachDoorInvariants();
    expect(reachDoorModel.reachDoorSnapshot().dialPhase).toBe('failed');

    // 2. Regression: ReplyFence.admit rejects exact 0x8000 RFC 1982 antipode without advancing fence.
    const fence = new ReplyFence();
    expect(fence.admit(0)).toBe(true);
    expect(fence.admit(0x8000)).toBe(false);
    expect(fence.epoch).toBe(0);
    expect(fence.admit(1)).toBe(true);
    expect(fence.admit(0x8001)).toBe(false);
    expect(fence.epoch).toBe(1);
    expect(fence.stale).toBe(2);

    // 3. Regression: DoorVoice early reply datagram beating turn_started across 0xffff -> 0x0000 does not double-increment replyEpoch,
    // and dialWeb closes earlier WebTransport handles when a later host throws NotSupportedError.
    const origIndexedDB = Object.getOwnPropertyDescriptor(globalThis, 'indexedDB');
    const origWebTransport = Object.getOwnPropertyDescriptor(globalThis, 'WebTransport');
    try {
      const pair = await crypto.subtle.generateKey({ name: 'Ed25519' }, false, ['sign', 'verify']);
      const pin = new Uint8Array(32).fill(0x42);
      const record: DoorRecord = {
        label: 'tla-door',
        pins: { gateway: new Uint8Array(32).fill(0x11), port: 28844, pins: [{ sha256: pin, notAfter: Math.floor(Date.now() / 1000) + 3600 }] },
        hosts: ['192.0.2.1', '192.0.2.2'],
        rtcPort: null,
        passkey: null,
        relay: null,
      };
      const storeMap = new Map<string, unknown>([
        ['keys', pair],
        ['record', record],
      ]);
      type FakeIdbReq = { result: unknown; onsuccess: (() => void) | null; onerror: (() => void) | null; onupgradeneeded?: (() => void) | null };
      const fakeIdb = {
        open() {
          const req: FakeIdbReq = { result: null, onsuccess: null, onerror: null, onupgradeneeded: null };
          const db = {
            close() {},
            transaction() {
              return {
                objectStore() {
                  return {
                    get(k: string) {
                      const r: FakeIdbReq = { result: storeMap.get(k), onsuccess: null, onerror: null };
                      queueMicrotask(() => r.onsuccess?.());
                      return r;
                    },
                    put(v: unknown, k: string) {
                      storeMap.set(k, v);
                      const r: FakeIdbReq = { result: undefined, onsuccess: null, onerror: null };
                      queueMicrotask(() => r.onsuccess?.());
                      return r;
                    },
                    delete(k: string) {
                      storeMap.delete(k);
                      const r: FakeIdbReq = { result: undefined, onsuccess: null, onerror: null };
                      queueMicrotask(() => r.onsuccess?.());
                      return r;
                    },
                  };
                },
              };
            },
          };
          req.result = db;
          queueMicrotask(() => req.onsuccess?.());
          return req;
        },
      };
      Object.defineProperty(globalThis, 'indexedDB', { configurable: true, value: fakeIdb });

      // 3a. dialWeb NotSupportedError on host 2 closes host 1 transport (zero leak).
      const closedUrls: string[] = [];
      class ThrowSecondWT {
        readonly ready = new Promise<void>(() => {});
        readonly closed = new Promise<void>(() => {});
        constructor(readonly url: string) {
          if (url.includes('192.0.2.2')) throw new DOMException('pinning unsupported', 'NotSupportedError');
        }
        close() {
          closedUrls.push(this.url);
        }
      }
      Object.defineProperty(globalThis, 'WebTransport', { configurable: true, value: ThrowSecondWT });
      await expect(DoorVoice.open()).rejects.toThrow('door: webtransport');
      expect(closedUrls).toEqual(['https://192.0.2.1:28844/reach/1']);

      // 3b. Full DoorVoice session: early datagram epoch 0 beats turn_started after accept.epoch=0xffff.
      let controlCtrl!: ReadableStreamDefaultController<Uint8Array>;
      let dgramCtrl!: ReadableStreamDefaultController<Uint8Array>;
      let closeSessionWT!: () => void;
      class FakeVoiceWT {
        readonly ready = Promise.resolve();
        readonly closed = new Promise<{ closeCode?: number; reason?: string }>((resolve) => {
          closeSessionWT = () => resolve({ closeCode: 0, reason: 'done' });
        });
        readonly incomingBidirectionalStreams: ReadableStream<{ readable: ReadableStream<Uint8Array>; writable: WritableStream<Uint8Array> }>;
        readonly datagrams = {
          readable: new ReadableStream<Uint8Array>({ start: (c) => { dgramCtrl = c; } }),
          writable: new WritableStream<Uint8Array>({ write() {} }),
          maxDatagramSize: 1200,
        };
        constructor() {
          const challenge = new Uint8Array(65);
          challenge[0] = 1;
          challenge.fill(7, 1, 33);
          challenge.set(pin, 33);
          const verdict = new Uint8Array([1, 1, 0, 0, 0, 0, 2, 0x6f, 0x6b]);
          const knockStream = {
            readable: new ReadableStream<Uint8Array>({
              start(c) {
                c.enqueue(frameLen32(challenge));
                c.enqueue(frameLen32(verdict));
                c.close();
              },
            }),
            writable: new WritableStream<Uint8Array>({ write() {} }),
          };
          this.incomingBidirectionalStreams = new ReadableStream({
            start(c) {
              c.enqueue(knockStream);
            },
          });
        }
        async createBidirectionalStream() {
          return {
            readable: new ReadableStream<Uint8Array>({
              start(c) {
                controlCtrl = c;
                const accept = new TextEncoder().encode(JSON.stringify({ codec: 'opus', media: 'datagram', epoch: 0xffff, uplink_kbps: 24, reply_kbps: 24 }));
                c.enqueue(frameLen32(accept));
              },
            }),
            writable: new WritableStream<Uint8Array>({ write() {} }),
          };
        }
        close() {
          closeSessionWT();
        }
      }
      storeMap.set('record', { ...record, hosts: ['192.0.2.1'] });
      Object.defineProperty(globalThis, 'WebTransport', { configurable: true, value: FakeVoiceWT });

      const replies: MediaHeader[] = [];
      const controls: string[] = [];
      const voice = await DoorVoice.open({
        onControl: (text) => controls.push(text),
        onReply: (header) => replies.push(header),
      });

      // Datagram of epoch 0 beats turn_started control frame!
      dgramCtrl.enqueue(encodeMediaFrame({ kind: MEDIA_KIND_REPLY, flags: 0, epoch: 0, seq: 1, mediaTs: 0 }, Uint8Array.of(1))!);
      await flushMicrotasks();
      // Now delayed turn_started arrives (control epoch wraps 0xffff -> 0, NOT 0 -> 1!).
      controlCtrl.enqueue(frameLen32(new TextEncoder().encode(JSON.stringify({ type: 'turn_started', turn_id: 't1' }))));
      await flushMicrotasks();
      // Subsequent datagram of epoch 0 MUST still be admitted; stale 0xffff and antipode 0x8000 MUST drop.
      dgramCtrl.enqueue(encodeMediaFrame({ kind: MEDIA_KIND_REPLY, flags: 0, epoch: 0, seq: 2, mediaTs: 480 }, Uint8Array.of(2))!);
      dgramCtrl.enqueue(encodeMediaFrame({ kind: MEDIA_KIND_REPLY, flags: 0, epoch: 0xffff, seq: 3, mediaTs: 960 }, Uint8Array.of(3))!);
      dgramCtrl.enqueue(encodeMediaFrame({ kind: MEDIA_KIND_REPLY, flags: 0, epoch: 0x8000, seq: 4, mediaTs: 1440 }, Uint8Array.of(4))!);
      await flushMicrotasks();

      expect(controls).toHaveLength(1);
      expect(replies.map((r) => `${r.epoch}:${r.seq}`)).toEqual(['0:1', '0:2']);
      expect(voice.staleReplies).toBe(2);
      voice.close();
      await flushMicrotasks();
    } finally {
      if (origIndexedDB) Object.defineProperty(globalThis, 'indexedDB', origIndexedDB);
      else Reflect.deleteProperty(globalThis, 'indexedDB');
      if (origWebTransport) Object.defineProperty(globalThis, 'WebTransport', origWebTransport);
      else Reflect.deleteProperty(globalThis, 'WebTransport');
    }
  });

  test('streamingAudioLease.tla.ts model parity and regressions: pause/resume suspend race, pause-before-context, re-entrant drain, and cross-turn lease guard', async () => {
    // 1. Offline TLA-ts model coverage: every action & invariant.
    streamingAudioModel.enqueueChunk('t1');
    streamingAudioModel.audibleArmFire(true);
    streamingAudioModel.clockWatchFire(true);
    assertStreamingAudioInvariants();

    // Pause -> enqueue up to paused ceiling -> resume -> suspendSettled race -> natural drain.
    streamingAudioModel.pausePlayback();
    streamingAudioModel.enqueueChunk('t1');
    streamingAudioModel.enqueueChunk('t1');
    streamingAudioModel.resumePlayback(false);
    streamingAudioModel.suspendSettled();
    assertStreamingAudioInvariants();
    expect(streamingAudioModel.streamingAudioSnapshot().ctxState).toBe('running');

    // Cross-turn mic heartbeat beats player's audibleArm for t2 -> no spurious cross-turn stop.
    streamingAudioModel.enqueueChunk('t2');
    streamingAudioModel.micFrameHeartbeat('active', 't2', 0);
    streamingAudioModel.audibleArmFire(true);
    assertStreamingAudioInvariants();
    expect(streamingAudioModel.streamingAudioSnapshot().observedLeaseTurn).toBe('t2');
    expect(streamingAudioModel.streamingAudioSnapshot().spuriousCrossTurnStop).toBe(false);

    // Exercise echo_risk, active_uncal, silent, backstop resume, bargeIn, disconnect/reconnect.
    streamingAudioModel.micFrameHeartbeat('active_uncal', 't2', 1);
    streamingAudioModel.micFrameHeartbeat('echo_risk', 't2', 1);
    streamingAudioModel.micFrameHeartbeat('silent', 't2', 1);
    streamingAudioModel.pausePlayback();
    streamingAudioModel.suspendSettled();
    streamingAudioModel.resumePlayback(true);
    streamingAudioModel.bargeInAudioReset();
    streamingAudioModel.enqueueChunk('t1');
    streamingAudioModel.naturalDrain();
    streamingAudioModel.disconnectAndResetOutput();
    assertStreamingAudioInvariants();
    streamingAudioModel.reconnectClient();
    assertStreamingAudioInvariants();

    // 2. Real StreamingAudioPlayer regressions (pause/resume async suspend race, pause-before-context, re-entrant drain).
    const origAudioContext = Object.getOwnPropertyDescriptor(globalThis, 'AudioContext');
    try {
      type MiniSource = { onended: (() => void) | null; connect: () => void; start: () => void; stop: () => void };
      const ctxs: MiniCtx[] = [];
      let suspendGate: Promise<void> | null = null;
      class MiniCtx {
        state: 'running' | 'suspended' | 'closed' = 'running';
        currentTime = 0;
        sampleRate = 24_000;
        destination = {};
        sources: MiniSource[] = [];
        constructor() { ctxs.push(this); }
        createAnalyser() { return { fftSize: 0, smoothingTimeConstant: 0, frequencyBinCount: 0, connect() {}, getByteTimeDomainData() {} }; }
        createBuffer(_ch: number, len: number, sr: number) {
          const buf = new Float32Array(len);
          return { duration: len / sr, sampleRate: sr, length: len, getChannelData: () => buf };
        }
        createBufferSource() {
          const src: MiniSource = { onended: null, connect() {}, start() {}, stop() { this.onended?.(); } };
          this.sources.push(src);
          return src;
        }
        async suspend() {
          if (suspendGate) await suspendGate;
          if (this.state === 'running') this.state = 'suspended';
        }
        async resume() { if (this.state !== 'closed') this.state = 'running'; }
        async close() { this.state = 'closed'; }
      }
      Object.defineProperty(globalThis, 'AudioContext', { configurable: true, value: MiniCtx });
      const pcm = btoa(String.fromCharCode(...new Uint8Array(4800)));

      // 2a. Pause before first chunk suspends newly created AudioContext.
      const prePaused = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
      await prePaused.pause('dictation_hold');
      await prePaused.enqueuePcm16(pcm, 24_000, 'turn-pre', '0');
      expect(ctxs[0]!.state).toBe('suspended');
      await prePaused.resume('dictation_hold');
      expect(ctxs[0]!.state).toBe('running');
      prePaused.close();

      // 2b. Pause with slow ctx.suspend() raced by resume() restores ctx.state === 'running' cleanly.
      ctxs.length = 0;
      const racePlayer = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
      await racePlayer.enqueuePcm16(pcm, 24_000, 'turn-race', '0');
      let releaseSuspend!: () => void;
      suspendGate = new Promise<void>((resolve) => { releaseSuspend = resolve; });
      const pausing = racePlayer.pause('dictation_hold');
      const resuming = racePlayer.resume('dictation_hold');
      releaseSuspend();
      await Promise.all([pausing, resuming]);
      expect(racePlayer.paused).toBe(false);
      expect(ctxs[0]!.state).toBe('running');
      suspendGate = null;

      // 2c. Re-entrant stop() inside onPlaybackFinished during natural drain does not duplicate finish callbacks.
      const finishes: string[] = [];
      racePlayer.onPlaybackFinished = (lease) => {
        finishes.push(`${lease.turnId}:${lease.playbackId}`);
        racePlayer.stop();
      };
      ctxs[0]!.sources[0]!.onended?.();
      expect(finishes).toEqual(['turn-race:0']);
      racePlayer.close();
    } finally {
      if (origAudioContext) Object.defineProperty(globalThis, 'AudioContext', origAudioContext);
      else Reflect.deleteProperty(globalThis, 'AudioContext');
    }

    // 3. Real VoiceGatewayClient regression: cross-turn reportAudioPlaybackObserved(turn-1, false) never clobbers turn-2 lease,
    // and disconnect() clears observedPlaybackReference.
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'tla-lease-parity',
      agent: 'operator',
      ownerStore: { load: () => null, save: () => {} },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(client);
    client.connect();
    const ws = harnessSockets()[0]!;
    ws.onopen?.();
    ws.receive(HELLO_FRAME);
    await flushMicrotasks();
    ws.receive(ACCEPTED_FRAME(OWNER_O1));
    await flushMicrotasks();
    ws.receive(SESSION_FRAME);
    await flushMicrotasks();

    const frame: MicrophoneAudioFrame = {
      chunksSent: 1,
      samples: 256,
      level: 0.2,
      float32: new Float32Array(256),
      pcm16: new ArrayBuffer(512),
      capturedAtPerformanceMs: 0,
      mode: 'live',
    };
    expect(client.reportAudioPlaybackObserved({ turnId: 'turn-1', playbackId: '0' }, true)).toBe(true);
    // Mic heartbeat advances to turn-2 before player's audibleArm fires (turn-1, false) + (turn-2, true).
    expect(client.sendMicrophoneAudioFrame(frame, {
      turnId: 'turn-2',
      playbackId: '0',
      active: true,
      calibrated: false,
      samples: new Float32Array(256),
    }, 0)).toBe(true);
    expect(client.reportAudioPlaybackObserved({ turnId: 'turn-1', playbackId: '0' }, false)).toBe(false);
    expect(client.reportAudioPlaybackObserved({ turnId: 'turn-2', playbackId: '0' }, true)).toBe(false);
    expect(client.reportAudioPlaybackObserved({ turnId: 'turn-2', playbackId: '0' }, false)).toBe(true);
    const observed = ws.sent.filter((f) => f.type === 'audio_playback_observed');
    expect(observed).toEqual([
      { type: 'audio_playback_observed', turn_id: 'turn-1', playback_id: '0', active: true },
      { type: 'audio_playback_observed', turn_id: 'turn-2', playback_id: '0', active: true },
      { type: 'audio_playback_observed', turn_id: 'turn-2', playback_id: '0', active: false },
    ]);
    client.disconnect();
  });

  test('linkHealthHysteresis.tla.ts model parity and regressions: no healthy without rx, no stale wake grace, and incident clears waking', () => {
    // 1. Offline TLA-ts model coverage: exercise every exported action & invariant.
    assertLinkHealthModelInvariants();
    linkHealthModel.observeWake('resync_gap');
    expect(linkHealthModel.linkHealthSnapshot().wakeFlag).toBe(false);
    linkHealthModel.observeWake('drift');
    expect(linkHealthModel.linkHealthSnapshot().wakingGrace).toBe(true);
    linkHealthModel.clearWaking();
    expect(linkHealthModel.linkHealthSnapshot().wakingGrace).toBe(false);
    assertLinkHealthModelInvariants();

    // Initial tx_only must not jump to healthy without rx (and selects direct path).
    linkHealthModel.tickLink('up', true, 'tx_only', true);
    assertLinkHealthModelInvariants();
    expect(linkHealthModel.linkHealthSnapshot().healthState).toBe('unknown');
    expect(linkHealthModel.linkHealthSnapshot().activePath).toBe('direct');

    // Direct failover within flaky window (activeStayAge=1 < FLAKY_WINDOW=2) applies strike/hold;
    // relay promotion waits for minStay (3) + betterTicks (2) + unheld.
    linkHealthModel.tickLink('down', true, 'rx', true);
    expect(linkHealthModel.linkHealthSnapshot().activePath).toBe('relay');
    expect(linkHealthModel.linkHealthSnapshot().directStrikes).toBe(1);
    linkHealthModel.tickLink('up', true, 'rx', true);
    linkHealthModel.tickLink('up', true, 'rx', true);
    linkHealthModel.tickLink('up', true, 'rx', true);
    assertLinkHealthModelInvariants();
    expect(linkHealthModel.linkHealthSnapshot().activePath).toBe('direct');

    // Wake without paths clears wakingGrace; prolonged unreachable severs and clears wakeFlag.
    linkHealthModel.observeWake('poll_gap');
    linkHealthModel.tickLink('down', false, 'idle', false);
    assertLinkHealthModelInvariants();
    expect(linkHealthModel.linkHealthSnapshot().wakingGrace).toBe(false);
    linkHealthModel.tickLink('down', false, 'idle', true);
    linkHealthModel.tickLink('down', false, 'idle', true);
    assertLinkHealthModelInvariants();
    expect(linkHealthModel.linkHealthSnapshot().healthState).toBe('severed');
    expect(linkHealthModel.linkHealthSnapshot().wakeFlag).toBe(false);

    // Counter reset + recovery sweeps + resync_drift + degraded direct.
    linkHealthModel.tickLink('degraded', true, 'counter_reset', true);
    linkHealthModel.tickLink('degraded', true, 'rx', true);
    linkHealthModel.tickLink('degraded', true, 'rx', true);
    linkHealthModel.observeWake('resync_drift');
    linkHealthModel.tickLink('up', true, 'rx', true);
    assertLinkHealthModelInvariants();

    // 2a. Real linkTick regression: unknown / waking + unanswered txAdvanced must NOT become healthy.
    let step = linkTick(INITIAL_LINK_HEALTH_TRACKER, {
      nowMs: 0,
      tier: 'lan',
      reachable: true,
      txCount: 0,
      rxCount: 0,
      woke: false,
    });
    expect(step.verdict.state).toBe('unknown');
    step = linkTick(step.tracker, {
      nowMs: 1_000,
      tier: 'lan',
      reachable: true,
      txCount: 1,
      rxCount: 0,
      woke: false,
    });
    expect(step.verdict.state).toBe('unknown');

    step = linkTick(step.tracker, {
      nowMs: 2_000,
      tier: 'lan',
      reachable: false,
      txCount: 1,
      rxCount: 0,
      woke: true,
    });
    expect(step.verdict.state).toBe('waking');
    step = linkTick(step.tracker, {
      nowMs: 3_000,
      tier: 'lan',
      reachable: true,
      txCount: 2,
      rxCount: 0,
      woke: false,
    });
    expect(step.verdict.state).toBe('waking');

    // 2b. Real LinkTracker regression: clearWaking() and pathless ticks must not leak stale PathSelector wake grace.
    const lanUp: PathSample = { index: 0, tier: 'lan', reachable: true, rttMs: 4 };
    const lanDown: PathSample = { index: 0, tier: 'lan', reachable: false, rttMs: null };
    const relayUp: PathSample = { index: 1, tier: 'relay', reachable: true, rttMs: 50 };

    const t1 = new LinkTracker({ initialWallMs: 1_000_000, initialMonoMs: 10_000 });
    t1.tick({ nowMs: 0, reachable: true, txCount: 1, rxCount: 1, paths: [lanUp, relayUp] });
    expect(t1.observeWake(1_090_000, 15_000)?.cause).toBe('clock_drift');
    t1.clearWaking();
    const failAfterClear = t1.tick({ nowMs: 5_000, reachable: true, txCount: 2, rxCount: 2, paths: [lanDown, relayUp] });
    expect(failAfterClear.pathDecision).toEqual({ kind: 'failover', from: 0, to: 1, flakyHoldMs: 30_000 });

    const t2 = new LinkTracker({ initialWallMs: 1_000_000, initialMonoMs: 10_000 });
    t2.tick({ nowMs: 0, reachable: true, txCount: 1, rxCount: 1, paths: [lanUp, relayUp] });
    expect(t2.observeWake(1_090_000, 15_000)?.cause).toBe('clock_drift');
    // Consume wake on a pathless tick, then later fail direct path on a normal tick -> flaky hold must apply.
    t2.tick({ nowMs: 2_000, reachable: true, txCount: 2, rxCount: 2 });
    const failAfterPathless = t2.tick({ nowMs: 5_000, reachable: true, txCount: 3, rxCount: 3, paths: [lanDown, relayUp] });
    expect(failAfterPathless.pathDecision).toEqual({ kind: 'failover', from: 0, to: 1, flakyHoldMs: 30_000 });

    // 2c. Real LinkTracker regression: severed/one_way outage after wake clears waking flag.
    const t3 = new LinkTracker({ initialWallMs: 1_000_000, initialMonoMs: 10_000 });
    t3.tick({ nowMs: 0, wallMs: 1_090_000, monoMs: 15_000, reachable: false, txCount: 1, rxCount: 1 });
    expect(t3.snapshot().waking).toBe(true);
    t3.tick({ nowMs: 1_000, reachable: false, txCount: 1, rxCount: 1 });
    const severed = t3.tick({ nowMs: 15_000, reachable: false, txCount: 1, rxCount: 1 });
    expect(severed.snapshot.state).toBe('severed');
    expect(severed.snapshot.incident).toBe(true);
    expect(severed.snapshot.waking).toBe(false);
  });

  test('rtcDoorStreams.tla.ts model parity and regressions: stop entry reaping, post-close frame guard during linger, and fast dial close', async () => {
    // 1. Offline TLA-ts model coverage: exercise every exported action & invariant.
    assertRtcDoorStreamsInvariants();
    rtcDoorStreamsModel.clientOpenStream();
    rtcDoorStreamsModel.doorOpenOrProbeStream('one_way_invalid');
    rtcDoorStreamsModel.doorOpenOrProbeStream('d1'); // implicitly opens d0 + d1
    assertRtcDoorStreamsInvariants();
    expect(rtcDoorStreamsModel.rtcDoorStreamsSnapshot().theirsOrd).toBe(2);
    expect(rtcDoorStreamsModel.rtcDoorStreamsSnapshot().d0InEntries).toBe(true);
    expect(rtcDoorStreamsModel.rtcDoorStreamsSnapshot().d1InEntries).toBe(true);

    // c0: door stop + door fin reaps immediately even before client writes; write errors cleanly.
    rtcDoorStreamsModel.doorStreamFrame('c0', 'stop');
    rtcDoorStreamsModel.doorStreamFrame('c0', 'fin');
    assertRtcDoorStreamsInvariants();
    expect(rtcDoorStreamsModel.rtcDoorStreamsSnapshot().c0InEntries).toBe(false);
    rtcDoorStreamsModel.clientWrite('c0', false);
    assertRtcDoorStreamsInvariants();

    // d0: data + read cancel + write end reaps; re-probing old ordinal does not reopen.
    rtcDoorStreamsModel.doorStreamFrame('d0', 'data');
    rtcDoorStreamsModel.clientReadCancel('d0');
    rtcDoorStreamsModel.clientWrite('d0', false);
    rtcDoorStreamsModel.clientWriteEnd('d0', 'close');
    rtcDoorStreamsModel.doorOpenOrProbeStream('d0');
    assertRtcDoorStreamsInvariants();
    expect(rtcDoorStreamsModel.rtcDoorStreamsSnapshot().d0InEntries).toBe(false);

    // Close with buffered close frame -> lingers; stream abort during linger must NOT send frames after close.
    rtcDoorStreamsModel.clientClose(true);
    expect(rtcDoorStreamsModel.rtcDoorStreamsSnapshot().sessionState).toBe('lingering');
    rtcDoorStreamsModel.clientWriteEnd('d1', 'abort');
    rtcDoorStreamsModel.channelEvent('drain');
    rtcDoorStreamsModel.lingerTimerFire();
    assertRtcDoorStreamsInvariants();
    expect(rtcDoorStreamsModel.rtcDoorStreamsSnapshot().sessionState).toBe('closed');
    expect(rtcDoorStreamsModel.rtcDoorStreamsSnapshot().sentFrameAfterClose).toBe(false);

    // Call remaining actions (no-ops once closed) so every exported action is covered offline.
    rtcDoorStreamsModel.doorCloseFrame();
    rtcDoorStreamsModel.doorMalformedFrame();
    rtcDoorStreamsModel.channelEvent('channel_close');
    assertRtcDoorStreamsInvariants();

    // 2. Real RtcDoorTransport regressions via FakePeerConnection.
    const origRtc = Object.getOwnPropertyDescriptor(globalThis, 'RTCPeerConnection');
    try {
      class FakeChannel extends EventTarget {
        readyState: RTCDataChannelState = 'open';
        binaryType: BinaryType = 'arraybuffer';
        bufferedAmount = 0;
        sent: Uint8Array[] = [];
        send(data: Uint8Array) {
          this.sent.push(new Uint8Array(data));
        }
        deliverFrame(bytes: Uint8Array) {
          const buf = new ArrayBuffer(bytes.byteLength);
          new Uint8Array(buf).set(bytes);
          this.dispatchEvent(new MessageEvent('message', { data: buf }));
        }
      }
      let channels: FakeChannel[] = [];
      let pcClosed = 0;
      let onPcClose: (() => void) | null = null;
      let initialChannelState: RTCDataChannelState = 'open';
      class FakePeerConnection extends EventTarget {
        connectionState: RTCPeerConnectionState = 'connected';
        iceConnectionState: RTCIceConnectionState = 'connected';
        createDataChannel() {
          const ch = new FakeChannel();
          ch.readyState = initialChannelState;
          channels.push(ch);
          return ch;
        }
        async createOffer() {
          return { type: 'offer' as const, sdp: 'v=0\r\na=mid:0\r\n' };
        }
        async setLocalDescription() {}
        async setRemoteDescription() {}
        close() {
          pcClosed += 1;
          this.connectionState = 'closed';
          onPcClose?.();
        }
      }
      const getEntriesMap = (t: object): Map<number, unknown> => {
        const raw: unknown = Reflect.get(t, 'entries');
        if (!(raw instanceof Map)) throw new Error('expected entries Map');
        return raw;
      };
      Object.defineProperty(globalThis, 'RTCPeerConnection', { configurable: true, value: FakePeerConnection });

      // 2a. Entry reaping on stop + fin (with and without errored write / 0-byte write), plus no frames sent during linger.
      channels = [];
      pcClosed = 0;
      const transport = await dialRtcDoor('127.0.0.1', 28845, new Uint8Array(32).fill(9), 1_000);
      const [streams] = channels;
      const internalEntries = getEntriesMap(transport);

      const s0 = await transport.createBidirectionalStream();
      await transport.createBidirectionalStream();
      const s2 = await transport.createBidirectionalStream();
      expect(internalEntries.size).toBe(3);

      // s0 (id=0): door sends stop(5), client tries 0-byte write (must reject!), then door sends fin -> reaped!
      streams!.deliverFrame(encodeRtcFrame({ kind: 'stop', stream: rtcStreamId(0, false, false), code: 5 })!);
      const w0 = s0.writable.getWriter();
      await expect(w0.write(new Uint8Array(0))).rejects.toThrow('door: stopped 5');
      streams!.deliverFrame(encodeRtcFrame({ kind: 'fin', stream: rtcStreamId(0, false, false) })!);
      expect(internalEntries.has(rtcStreamId(0, false, false))).toBe(false);

      // s1 (id=4): door sends fin first, then stop(9) with untouched writable -> reaped immediately!
      streams!.deliverFrame(encodeRtcFrame({ kind: 'fin', stream: rtcStreamId(1, false, false) })!);
      expect(internalEntries.has(rtcStreamId(1, false, false))).toBe(true);
      streams!.deliverFrame(encodeRtcFrame({ kind: 'stop', stream: rtcStreamId(1, false, false), code: 9 })!);
      expect(internalEntries.has(rtcStreamId(1, false, false))).toBe(false);

      // s2 (id=8): initiate graceful close with bufferedAmount > 0 -> transport lingers;
      // closing/aborting/canceling s2 during linger MUST NOT send any frame after the close frame!
      streams!.bufferedAmount = 64;
      const pcClosedPromise = new Promise<void>((resolve) => {
        onPcClose = resolve;
      });
      const closedPromise = transport.closed;
      transport.close({ closeCode: 0, reason: 'bye' });
      expect(pcClosed).toBe(0);
      const sentAtClose = streams!.sent.length;
      expect(decodeRtcFrame(streams!.sent[sentAtClose - 1]!)).toEqual({ kind: 'close', code: 0, reason: 'bye' });
      await s2.writable.abort();
      await expect(s2.readable.cancel()).rejects.toThrow('door: closed');
      expect(streams!.sent.length).toBe(sentAtClose);
      expect(internalEntries.size).toBe(0);

      // Drain channel buffer -> event-driven bufferedamountlow completes linger and closes RTCPeerConnection once.
      streams!.bufferedAmount = 0;
      streams!.dispatchEvent(new Event('bufferedamountlow'));
      await pcClosedPromise;
      onPcClose = null;
      expect(await closedPromise).toEqual({ closeCode: 0, reason: 'bye' });
      expect(pcClosed).toBe(1);

      // 2b. STREAMS_AHEAD_MAX overflow closes transport with code 7 / 'streams' and clears entries.
      channels = [];
      pcClosed = 0;
      const tOverflow = await dialRtcDoor('127.0.0.1', 28845, new Uint8Array(32).fill(9), 1_000);
      const [overflowStreams] = channels;
      const overflowEntries = getEntriesMap(tOverflow);
      // Implicitly open door streams 0 and 1 via frame for ordinal 1, then overflow with ordinal 258.
      overflowStreams!.deliverFrame(encodeRtcFrame({ kind: 'data', stream: rtcStreamId(1, false, true), bytes: Uint8Array.of(1) })!);
      expect(overflowEntries.size).toBe(2);
      overflowStreams!.deliverFrame(encodeRtcFrame({ kind: 'data', stream: rtcStreamId(2 + 256, false, true), bytes: Uint8Array.of(2) })!);
      expect(await tOverflow.closed).toEqual({ closeCode: 7, reason: 'streams' });
      expect(overflowEntries.size).toBe(0);
      expect(pcClosed).toBe(1);

      // 2c. Fast dial failure when data channel closes without pc emitting connectionstatechange.
      channels = [];
      initialChannelState = 'connecting';
      const started = performance.now();
      const dialPromise = dialRtcDoor('127.0.0.1', 28845, new Uint8Array(32).fill(9), 5_000);
      await flushMicrotasks();
      channels[0]!.readyState = 'closed';
      channels[0]!.dispatchEvent(new Event('close'));
      await expect(dialPromise).rejects.toThrow('door:');
      expect(performance.now() - started).toBeLessThan(500);
    } finally {
      if (origRtc) Object.defineProperty(globalThis, 'RTCPeerConnection', origRtc);
      else Reflect.deleteProperty(globalThis, 'RTCPeerConnection');
    }
  });

  test('livenessTimers.tla.ts model parity and regressions: closing-socket churn, duplicate onclose, and probe send failure', async () => {
    // 1. Offline TLA-ts model coverage: exercise every exported action & invariant.
    assertLivenessTimersInvariants();
    livenessTimersModel.toggleLivenessEnabled();
    livenessTimersModel.toggleLivenessEnabled();
    livenessTimersModel.livenessDial(true);
    livenessTimersModel.socketOpen();
    livenessTimersModel.livenessRecvGatewayHello();
    livenessTimersModel.livenessRecvCapabilitiesAccepted();
    assertLivenessTimersInvariants();
    expect(livenessTimersModel.livenessTimersSnapshot().socketPhase).toBe('bound');

    // Idle probe -> frame answers -> browserVisible probes -> closing -> pong timeout retires cleanly.
    livenessTimersModel.livenessIdleFire(1, true);
    assertLivenessTimersInvariants();
    expect(livenessTimersModel.livenessTimersSnapshot().probeOutstanding).toBe(true);
    livenessTimersModel.recvAnyFrame();
    assertLivenessTimersInvariants();
    expect(livenessTimersModel.livenessTimersSnapshot().probeOutstanding).toBe(false);

    livenessTimersModel.browserVisible(true);
    livenessTimersModel.socketEnterClosing();
    livenessTimersModel.livenessPongTimeoutFire(1);
    assertLivenessTimersInvariants();
    expect(livenessTimersModel.livenessTimersSnapshot().socketPhase).toBe('none');
    expect(livenessTimersModel.livenessTimersSnapshot().reconnectTimerArmed).toBe(true);

    // Reconnect timer fires -> stale zombie callbacks from gen 1 cannot harm gen 2.
    livenessTimersModel.livenessReconnectTimerFire();
    livenessTimersModel.socketOpen();
    livenessTimersModel.helloTimeoutFire(1);
    livenessTimersModel.livenessIdleFire(1, false);
    livenessTimersModel.livenessPongTimeoutFire(1);
    livenessTimersModel.socketOnClose(1, false, 'normal');
    assertLivenessTimersInvariants();
    expect(livenessTimersModel.livenessTimersSnapshot().activeGen).toBe(3);

    // Hello timeout + stand-down online recovery + manualReconnect + disconnect + dispose.
    livenessTimersModel.helloTimeoutFire(3);
    livenessTimersModel.socketOnClose(3, true, 'retry_online');
    livenessTimersModel.browserOnline(true);
    livenessTimersModel.livenessManualReconnect();
    livenessTimersModel.clientDisconnect();
    livenessTimersModel.clientDispose();
    assertLivenessTimersInvariants();
    expect(livenessTimersModel.livenessTimersSnapshot().disposed).toBe(true);

    // 2. Real VoiceGatewayClient regressions with manual timer table.
    type TimerRec = { id: number; fn: () => void; delay: number; cleared: boolean };
    const timerList: TimerRec[] = [];
    const schedule = (fn: () => void, delay = 0) => {
      const rec: TimerRec = { id: timerList.length + 1, fn, delay, cleared: false };
      timerList.push(rec);
      return rec.id;
    };
    const cancel = (id?: unknown) => {
      const rec = timerList.find((r) => r.id === id);
      if (rec) rec.cleared = true;
    };
    const liveTimers = () => timerList.filter((r) => !r.cleared);
    Object.defineProperty(globalThis, 'window', {
      configurable: true,
      value: { addEventListener() {}, removeEventListener() {}, setTimeout: schedule, clearTimeout: cancel },
    });

    // 2a. Replacing a CLOSING predecessor socket before onclose disarms its helloTimer so a new route race arms cleanly.
    const churnClient = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      routes: ['ws://127.0.0.1:28780', 'ws://192.168.1.20:28780'],
      clientId: 'tla-liveness-churn',
      agent: 'operator',
      ownerStore: { load: () => null, save: () => {} },
      helloTimeoutMs: 5_000,
      livenessProbeIdleMs: 5_000,
      livenessTimers: { set: schedule, clear: cancel },
      reconnectJitter: () => 1,
    });
    registerHarnessClient(churnClient);
    churnClient.connect();
    const [r1a] = harnessSockets();
    r1a!.onopen?.();
    r1a!.receive(HELLO_FRAME);
    await flushMicrotasks();
    r1a!.receive(ACCEPTED_FRAME(OWNER_O1));
    await flushMicrotasks();
    expect(liveTimers()).toHaveLength(1);
    // Socket transitions to CLOSING before onclose arrives; connect() replaces it with a fresh route race.
    r1a!.readyState = 2;
    churnClient.connect();
    expect(liveTimers()).toHaveLength(0);
    const r2a = harnessSockets()[2]!;
    r2a.onopen?.();
    expect(liveTimers().map((t) => t.delay)).toEqual([5_000]);
    // Firing the fresh race's hello timeout retires both race routes cleanly.
    const raceHelloTimer = liveTimers()[0]!;
    raceHelloTimer.cleared = true;
    raceHelloTimer.fn();
    expect(r2a.closed).toBe(true);
    churnClient.disconnect();
    expect(liveTimers()).toHaveLength(0);

    // 2b. Duplicate onclose on the same socket never double-schedules reconnect or doubles backoff.
    clearHarnessSockets();
    timerList.length = 0;
    const reconnects: Array<{ attempt: number; delayMs: number }> = [];
    const dupClient = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'tla-dup-close',
      agent: 'operator',
      ownerStore: { load: () => null, save: () => {} },
      helloTimeoutMs: 5_000,
      livenessProbeIdleMs: 0,
      livenessTimers: { set: schedule, clear: cancel },
      reconnectJitter: () => 1,
    });
    registerHarnessClient(dupClient);
    dupClient.onEvent((ev) => {
      if (ev.type === 'reconnecting') reconnects.push({ attempt: ev.attempt, delayMs: ev.delayMs });
    });
    dupClient.connect();
    const s0 = harnessSockets()[0]!;
    s0.onopen?.();
    s0.onclose?.(new CloseEvent('close', { code: 1006, wasClean: false }));
    s0.onclose?.(new CloseEvent('close', { code: 1006, wasClean: false }));
    expect(reconnects).toEqual([{ attempt: 1, delayMs: 1_000 }]);
    dupClient.disconnect();
    expect(liveTimers()).toHaveLength(0);

    // 2c. Liveness probe whose ws.send throws retires the dead socket cleanly instead of spinning at 0ms.
    clearHarnessSockets();
    timerList.length = 0;
    const throwClient = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'tla-probe-throw',
      agent: 'operator',
      ownerStore: { load: () => null, save: () => {} },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 10,
      livenessTimers: { set: schedule, clear: cancel },
      reconnectJitter: () => 1,
    });
    registerHarnessClient(throwClient);
    throwClient.connect();
    const sThrow = harnessSockets()[0]!;
    sThrow.onopen?.();
    sThrow.receive(HELLO_FRAME);
    await flushMicrotasks();
    sThrow.receive(ACCEPTED_FRAME(OWNER_O1));
    await flushMicrotasks();
    sThrow.send = () => { throw new Error('broken pipe'); };
    // Simulate visibility wake probing the dead socket: retires socket and arms reconnect (not a 0ms probe loop).
    throwClient.connect();
    expect(sThrow.closed).toBe(true);
    expect(liveTimers().map((t) => t.delay)).toEqual([1_000]);
    throwClient.disconnect();
    expect(liveTimers()).toHaveLength(0);
  });

  test('dictationCaptureGate.tla.ts model parity and regressions: pre-ctx pause reset, resume/pause race, paused playback ref, and capture double-retire', async () => {
    // 1. Offline TLA-ts model coverage: exercise every exported action & invariant.
    assertDictationCaptureInvariants();
    dictationCaptureModel.captureStart();
    dictationCaptureModel.captureOpenFinish(false, false);
    dictationCaptureModel.captureStart();
    dictationCaptureModel.captureRetireWaitFinish(false);
    dictationCaptureModel.captureOpenFinish(true, false);
    assertDictationCaptureInvariants();
    expect(dictationCaptureModel.dictationCaptureSnapshot().capturePhase).toBe('listening');

    // Enqueue with autoplaySuspended -> pause mid-resume -> resumeSettles re-suspends cleanly!
    dictationCaptureModel.playerEnqueue(true);
    dictationCaptureModel.dictationHoldPress();
    dictationCaptureModel.playerResumeSettles();
    dictationCaptureModel.micFrameTick(true);
    assertDictationCaptureInvariants();
    expect(dictationCaptureModel.dictationCaptureSnapshot().ctxState).toBe('suspended');
    expect(dictationCaptureModel.dictationCaptureSnapshot().playbackRefActive).toBe(false);
    expect(dictationCaptureModel.dictationCaptureSnapshot().vadSpeaking).toBe(false);

    // Release into review -> resolve -> clear; then pause -> suspendSettles -> bargeIn -> backstop resume.
    dictationCaptureModel.dictationHoldRelease(true, false);
    dictationCaptureModel.dictationReviewResolve('send', false);
    assertDictationCaptureInvariants();
    expect(dictationCaptureModel.dictationCaptureSnapshot().refusalSentOnWire).toBe(true);
    dictationCaptureModel.dictationClearOutcome();
    dictationCaptureModel.playerPause();
    dictationCaptureModel.playerSuspendSettles();
    dictationCaptureModel.bargeInReset();
    dictationCaptureModel.playerResume(true);
    assertDictationCaptureInvariants();

    // Capture fault + stop + retireSlotSettles + disconnect clearing pre-ctx pause + reconnect.
    dictationCaptureModel.captureFault();
    dictationCaptureModel.captureStop(false);
    dictationCaptureModel.retireSlotSettles();
    dictationCaptureModel.playerPause();
    dictationCaptureModel.gatewayDisconnectAndResetOutput();
    assertDictationCaptureInvariants();
    expect(dictationCaptureModel.dictationCaptureSnapshot().paused).toBe(false);
    expect(dictationCaptureModel.dictationCaptureSnapshot().pauseBackstopArmed).toBe(false);
    dictationCaptureModel.gatewayReconnectAndBind(false);
    assertDictationCaptureInvariants();

    // 2. Real StreamingAudioPlayer regressions.
    const origAudioContext = Object.getOwnPropertyDescriptor(globalThis, 'AudioContext');
    const origNavigator = Object.getOwnPropertyDescriptor(globalThis, 'navigator');
    const origWorklet = Object.getOwnPropertyDescriptor(globalThis, 'AudioWorkletNode');
    try {
      const liveHandles = new Set<ReturnType<typeof globalThis.setTimeout>>();
      let resumeGate: Promise<void> | null = null;
      const ctxs: FakeCtx[] = [];
      class FakeCtx {
        state: 'running' | 'suspended' | 'closed' = 'running';
        currentTime = 0;
        sampleRate = 24_000;
        destination = {};
        audioWorklet = { addModule: async () => {} };
        closeCalls = 0;
        constructor() { ctxs.push(this); }
        createAnalyser() {
          return {
            channelCount: 1, channelCountMode: 'explicit', channelInterpretation: 'discrete',
            fftSize: 0, smoothingTimeConstant: 0, frequencyBinCount: 0,
            connect() {}, disconnect() {}, getByteTimeDomainData() {}, getByteFrequencyData() {},
          };
        }
        createMediaStreamSource() { return { channelInterpretation: 'speakers', connect() {}, disconnect() {} }; }
        createChannelSplitter() { return { connect() {}, disconnect() {} }; }
        createGain() { return { gain: { value: 0 }, connect() {} }; }
        createBuffer(_ch: number, len: number, sr: number) {
          const buf = new Float32Array(len);
          return { duration: len / sr, sampleRate: sr, length: len, getChannelData: () => buf };
        }
        createBufferSource() {
          const source: { onended: (() => void) | null; connect(): void; start(): void; stop(): void } = {
            onended: null,
            connect() {},
            start() {},
            stop() { this.onended?.(); },
          };
          return source;
        }
        async suspend() { if (this.state === 'running') this.state = 'suspended'; }
        async resume() {
          if (resumeGate) await resumeGate;
          if (this.state !== 'closed') this.state = 'running';
        }
        async close() {
          this.closeCalls += 1;
          this.state = 'closed';
        }
      }
      Object.defineProperty(globalThis, 'AudioContext', { configurable: true, value: FakeCtx });
      const pcm = btoa(String.fromCharCode(...new Uint8Array(4800)));

      // 2a. Pre-context pause cleared by resetOutput() and close() with zero leaked backstop timer.
      const prePausePlayer = new StreamingAudioPlayer({
        pcmLookaheadSeconds: 0,
        scheduleAudible: () => {
          const h = globalThis.setTimeout(() => {}, 60_000);
          liveHandles.add(h);
          return h;
        },
        cancelScheduledAudible: (h) => {
          liveHandles.delete(h);
          globalThis.clearTimeout(h);
        },
      });
      await prePausePlayer.pause('dictation_hold');
      expect(prePausePlayer.paused).toBe(true);
      expect(liveHandles.size).toBe(1);
      prePausePlayer.resetOutput('gateway_reconnect');
      expect(prePausePlayer.paused).toBe(false);
      expect(liveHandles.size).toBe(0);
      await prePausePlayer.enqueuePcm16(pcm, 24_000, 'turn-after-reconnect', '0');
      expect(ctxs[0]!.state).toBe('running');
      prePausePlayer.close();
      expect(liveHandles.size).toBe(0);

      // 2b. pause() landing while ensureContext's resumeBounded() is in flight leaves ctx suspended, not running!
      ctxs.length = 0;
      class SuspendedStartCtx extends FakeCtx {
        constructor() {
          super();
          this.state = 'suspended';
        }
      }
      Object.defineProperty(globalThis, 'AudioContext', { configurable: true, value: SuspendedStartCtx });
      let releaseResume!: () => void;
      resumeGate = new Promise<void>((resolve) => { releaseResume = resolve; });
      const racePlayer = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
      const enqueuing = racePlayer.enqueuePcm16(pcm, 24_000, 'turn-race-resume', '0');
      await flushMicrotasks();
      await racePlayer.pause('dictation_hold');
      releaseResume();
      await enqueuing;
      expect(racePlayer.paused).toBe(true);
      expect(ctxs[0]!.state).toBe('suspended');
      // 2c. getPlaybackReference() while paused reports silent/calibrated so mic-gate never sticks muted.
      const pausedRef = racePlayer.getPlaybackReference(256, 24_000, performance.now() + 60_000);
      expect(pausedRef.active).toBe(false);
      expect(pausedRef.echoRisk).toBe(false);
      expect(pausedRef.calibrated).toBe(true);
      await racePlayer.resume('dictation_hold');
      expect(ctxs[0]!.state).toBe('running');
      racePlayer.close();
      resumeGate = null;

      // 3. Real MicrophonePcmStreamer regressions: superseded start during slow retire does not emit capture_retire_slow
      // and double-retire on the same AudioContext calls close() at most once.
      let releaseSlowClose!: () => void;
      let slowClose = false;
      class SlowCloseCtx extends FakeCtx {
        override close() {
          this.closeCalls += 1;
          if (slowClose) {
            return new Promise<void>((resolve) => {
              releaseSlowClose = () => { this.state = 'closed'; resolve(); };
            });
          }
          this.state = 'closed';
          return Promise.resolve();
        }
      }
      const fakeTrack = { getSettings: () => ({ channelCount: 1 }), stop() {}, addEventListener() {}, removeEventListener() {} };
      Object.defineProperty(globalThis, 'navigator', {
        configurable: true,
        value: { mediaDevices: { getUserMedia: async () => ({ getAudioTracks: () => [fakeTrack], getTracks: () => [fakeTrack] }) } },
      });
      Object.defineProperty(globalThis, 'AudioContext', { configurable: true, value: SlowCloseCtx });
      Object.defineProperty(globalThis, 'AudioWorkletNode', {
        configurable: true,
        value: class { port = { onmessage: null }; connect() {} disconnect() {} },
      });

      ctxs.length = 0;
      const diagnostics: string[] = [];
      const mic1 = new MicrophonePcmStreamer({ rawCapture: true });
      expect(await mic1.start()).toBe(true);
      const firstCtx = ctxs[0]!;
      slowClose = true;
      mic1.stop();
      // Calling internal retire again on the same still-closing AudioContext must be a no-op (no double close).
      const retireFn: (ctx: AudioContext) => void = Reflect.get(MicrophonePcmStreamer, 'retire');
      Reflect.apply(retireFn, MicrophonePcmStreamer, [firstCtx]);
      expect(firstCtx.closeCalls).toBe(1);

      const mic2 = new MicrophonePcmStreamer({ rawCapture: true });
      mic2.onDiagnostic((ev) => diagnostics.push(ev));
      const pendingMic2 = mic2.start();
      mic2.stop();
      releaseSlowClose();
      expect(await pendingMic2).toBe(false);
      expect(diagnostics).toEqual([]);
      expect(AUDIO_CONTEXT_RETIRE_BOUND_MS).toBeGreaterThan(0);
    } finally {
      if (origAudioContext) Object.defineProperty(globalThis, 'AudioContext', origAudioContext);
      else Reflect.deleteProperty(globalThis, 'AudioContext');
      if (origNavigator) Object.defineProperty(globalThis, 'navigator', origNavigator);
      else Reflect.deleteProperty(globalThis, 'navigator');
      if (origWorklet) Object.defineProperty(globalThis, 'AudioWorkletNode', origWorklet);
      else Reflect.deleteProperty(globalThis, 'AudioWorkletNode');
    }
  });

  test('routeRace.tla.ts model parity and regressions: constructor throw cleanup, detached losers, re-entrant trace/error hooks, and stable-uptime reset across CLOSING replace', async () => {
    // 1. Offline TLA-ts model coverage: exercise every exported action & invariant.
    assertRouteRaceInvariants();
    routeRaceModel.rrStartRace(true);
    assertRouteRaceInvariants();
    routeRaceModel.rrStartRace(false);
    routeRaceModel.rrRouteOpen(0);
    routeRaceModel.rrRouteNonHello(0, 'none', 'zero');
    routeRaceModel.rrRouteHelloWins(1, true);
    assertRouteRaceInvariants();
    expect(routeRaceModel.routeRaceSnapshot().rrPhase).toBe('idle');

    routeRaceModel.rrStartRace(false);
    routeRaceModel.rrRouteOpen(0);
    routeRaceModel.rrRaceHelloTimeout('reconnect', 'mid');
    assertRouteRaceInvariants();
    expect(routeRaceModel.routeRaceSnapshot().rrPhase).toBe('racing');
    routeRaceModel.rrRouteErrorOrClose(0, 'none', 'nan');
    routeRaceModel.rrRouteErrorOrClose(1, 'none', 'overflow');
    assertRouteRaceInvariants();
    expect(routeRaceModel.routeRaceSnapshot().rrReconnectAttempt).toBe(1);

    routeRaceModel.rrReconnectTimerFire();
    routeRaceModel.rrRouteOpen(0);
    routeRaceModel.rrRouteHelloWins(0, false);
    routeRaceModel.rrActiveBind();
    routeRaceModel.rrActiveEnterClosing();
    // Unstable CLOSING replace preserves backoff & clears boundTracked so failed successor cannot fake stable uptime.
    routeRaceModel.rrConnectWhileClosing();
    assertRouteRaceInvariants();
    expect(routeRaceModel.routeRaceSnapshot().rrBoundTracked).toBe(false);
    routeRaceModel.rrRouteHelloWins(1, false);
    routeRaceModel.rrActiveBind();
    routeRaceModel.rrActiveStayStable();
    routeRaceModel.rrActiveClose('normal', 'throw');
    assertRouteRaceInvariants();
    expect(routeRaceModel.routeRaceSnapshot().rrReconnectAttempt).toBe(1);
    expect(routeRaceModel.routeRaceSnapshot().rrBackoffStep).toBe(2);

    routeRaceModel.rrManualReconnect();
    routeRaceModel.rrRouteHelloWins(0, false);
    routeRaceModel.rrActiveBind();
    routeRaceModel.rrActiveClose('heartbeat_timeout', 'neg');
    routeRaceModel.rrCancelDisconnect();
    assertRouteRaceInvariants();

    // 2. Real VoiceGatewayClient regressions.
    type RaceTimer = { id: number; fn: () => void; ms: number; cleared: boolean };
    const raceTimers: RaceTimer[] = [];
    const setRaceTimer = (fn: () => void, ms = 0) => {
      const rec: RaceTimer = { id: raceTimers.length + 1, fn, ms, cleared: false };
      raceTimers.push(rec);
      return rec.id;
    };
    const clearRaceTimer = (id?: unknown) => {
      const rec = raceTimers.find((t) => t.id === id);
      if (rec) rec.cleared = true;
    };
    const activeRaceTimers = () => raceTimers.filter((t) => !t.cleared);
    const fireRaceTimer = () => {
      const next = activeRaceTimers()[0]!;
      next.cleared = true;
      next.fn();
    };

    const raceSockets: RaceSocket[] = [];
    let throwOnSecondUrl = false;
    class RaceSocket extends harnessSocketBase() {
      override readyState = HARNESS_SOCKET_STATES.CONNECTING;
      closeCount = 0;
      constructor(url: string) {
        if (throwOnSecondUrl && url.includes('192.168.1.99')) throw new Error('SecurityError');
        super(url);
        raceSockets.push(this);
      }
      override close() {
        this.closeCount += 1;
        super.close();
      }
    }
    Object.defineProperty(globalThis, 'window', {
      configurable: true,
      value: { addEventListener() {}, removeEventListener() {}, setTimeout: setRaceTimer, clearTimeout: clearRaceTimer },
    });
    Object.defineProperty(globalThis, 'WebSocket', { configurable: true, value: RaceSocket });

    // 2a. Constructor throw on second route closes first route socket cleanly (no leak).
    raceSockets.length = 0;
    throwOnSecondUrl = true;
    const ctorThrowClient = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      routes: ['ws://127.0.0.1:28780', 'ws://192.168.1.99:28780'],
      clientId: 'tla-rr-ctor',
      agent: 'operator',
      ownerStore: { load: () => null, save: () => {} },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(ctorThrowClient);
    expect(() => ctorThrowClient.connect()).toThrow('SecurityError');
    expect(raceSockets).toHaveLength(1);
    expect(raceSockets[0]!.closed).toBe(true);
    expect(raceSockets[0]!.onopen).toBeNull();
    throwOnSecondUrl = false;

    // 2b. Dropped loser is detached and NOT double-closed when winner wins; re-entrant disconnect in onTrace('route_won') closes winner.
    raceSockets.length = 0;
    let cancelOnWon = false;
    let wonClient!: VoiceGatewayClient;
    wonClient = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      routes: ['ws://127.0.0.1:28780', 'ws://192.168.1.20:28780'],
      clientId: 'tla-rr-won',
      agent: 'operator',
      ownerStore: { load: () => null, save: () => {} },
      helloTimeoutMs: 5_000,
      livenessProbeIdleMs: 0,
      livenessTimers: { set: setRaceTimer, clear: clearRaceTimer },
      onTrace: (ev) => {
        if (ev === 'route_won' && cancelOnWon) wonClient.disconnect();
      },
    });
    registerHarnessClient(wonClient);
    wonClient.connect();
    const sA = raceSockets[0]!;
    const sB = raceSockets[1]!;
    sA.onerror?.();
    expect(sA.closeCount).toBe(1);
    expect(sA.onmessage).toBeNull();
    cancelOnWon = true;
    sB.readyState = HARNESS_SOCKET_STATES.OPEN;
    sB.onopen?.();
    sB.receive(HELLO_FRAME);
    await flushMicrotasks();
    expect(sA.closeCount).toBe(1);
    expect(sB.closed).toBe(true);
    expect(activeRaceTimers()).toHaveLength(0);

    // 2c. Re-entrant reconnect() inside error listener on race failure does not double-schedule reconnect or emit stale disconnected.
    raceSockets.length = 0;
    raceTimers.length = 0;
    const rrEvents: VoiceClientEvent[] = [];
    let reconnectedInError = false;
    let failClient!: VoiceGatewayClient;
    failClient = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      routes: ['ws://127.0.0.1:28780', 'ws://192.168.1.20:28780'],
      clientId: 'tla-rr-fail',
      agent: 'operator',
      ownerStore: { load: () => null, save: () => {} },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
      reconnectJitter: () => 1,
    });
    registerHarnessClient(failClient);
    failClient.onEvent((ev) => {
      rrEvents.push(ev);
      if (ev.type === 'error' && !reconnectedInError) {
        reconnectedInError = true;
        failClient.reconnect();
      }
    });
    failClient.connect();
    const [f0, f1] = raceSockets;
    f0!.onerror?.();
    f1!.onerror?.();
    expect(rrEvents.filter((e) => e.type === 'error')).toHaveLength(1);
    expect(rrEvents.filter((e) => e.type === 'disconnected')).toHaveLength(0);
    expect(rrEvents.filter((e) => e.type === 'reconnecting')).toHaveLength(0);
    expect(activeRaceTimers()).toHaveLength(0);
    expect(raceSockets).toHaveLength(4);
    failClient.disconnect();

    // 2d. Replacing a short-lived CLOSING predecessor settles boundAtMs immediately so a later failed dial cannot fake stable uptime.
    const origDateNow = Date.now;
    let fakeNow = 1_800_000_000_000;
    Date.now = () => fakeNow;
    try {
      raceSockets.length = 0;
      raceTimers.length = 0;
      const attempts: Array<{ attempt: number; delayMs: number }> = [];
      const uptimeClient = new VoiceGatewayClient({
        url: 'ws://127.0.0.1:28780',
        clientId: 'tla-rr-uptime',
        agent: 'operator',
        ownerStore: { load: () => null, save: () => {} },
        helloTimeoutMs: 0,
        livenessProbeIdleMs: 0,
        reconnectStableUptimeMs: 30_000,
        reconnectJitter: () => 1,
      });
      registerHarnessClient(uptimeClient);
      uptimeClient.onEvent((ev) => {
        if (ev.type === 'reconnecting') attempts.push({ attempt: ev.attempt, delayMs: ev.delayMs });
      });
      uptimeClient.connect();
      raceSockets[0]!.onclose?.(new CloseEvent('close', { code: 1006, wasClean: false }));
      expect(attempts).toEqual([{ attempt: 1, delayMs: 1_000 }]);
      fireRaceTimer();
      const sBound = raceSockets[1]!;
      sBound.readyState = HARNESS_SOCKET_STATES.OPEN;
      sBound.onopen?.();
      sBound.receive(HELLO_FRAME);
      await flushMicrotasks();
      sBound.receive(ACCEPTED_FRAME(OWNER_O1));
      await flushMicrotasks();
      fakeNow += 5_000;
      sBound.readyState = 2;
      uptimeClient.connect();
      fakeNow += 40_000;
      raceSockets[2]!.onclose?.(new CloseEvent('close', { code: 1006, wasClean: false }));
      expect(attempts).toEqual([
        { attempt: 1, delayMs: 1_000 },
        { attempt: 2, delayMs: 2_000 },
      ]);
      fireRaceTimer();
      const sStable = raceSockets[3]!;
      sStable.readyState = HARNESS_SOCKET_STATES.OPEN;
      sStable.onopen?.();
      sStable.receive(HELLO_FRAME);
      await flushMicrotasks();
      sStable.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 2 }));
      await flushMicrotasks();
      fakeNow += 30_000;
      sStable.onclose?.(new CloseEvent('close', { code: 1006, wasClean: false }));
      expect(attempts.at(-1)).toEqual({ attempt: 1, delayMs: 1_000 });
      uptimeClient.disconnect();
    } finally {
      Date.now = origDateNow;
    }
  });

  test('replyCursor.tla.ts model parity and regressions: barge-in/interrupt cut, duplicate chunk dedup, disconnect clearing resumingTurn, and mismatched resume answer', async () => {
    // 1. Offline TLA-ts model coverage: exercise every exported action & invariant.
    assertReplyCursorInvariants();
    replyCursorModel.rcBind(false, true);
    replyCursorModel.rcRecvChunk('t1', 0);
    replyCursorModel.rcRecvChunk('t1', 0);
    replyCursorModel.rcRecvChunk('t1', 1);
    replyCursorModel.rcTransportDrop();
    assertReplyCursorInvariants();
    expect(replyCursorModel.replyCursorSnapshot().rcCursorNextSeq).toBe(2);

    replyCursorModel.rcBind(true, true);
    replyCursorModel.rcRecvChunk('t1', 1);
    replyCursorModel.rcRecvChunk('t1', 2);
    replyCursorModel.rcRecvChunk('t1', 2);
    replyCursorModel.rcRecvPlaybackResumed('t2');
    replyCursorModel.rcTransportDrop();
    assertReplyCursorInvariants();
    expect(replyCursorModel.replyCursorSnapshot().rcResumingTurn).toBe('none');

    replyCursorModel.rcBind(true, true);
    assertReplyCursorInvariants();
    expect(replyCursorModel.replyCursorSnapshot().rcResumingTurn).toBe('none');
    replyCursorModel.rcRecvChunk('t2', 0);
    replyCursorModel.rcClientInterrupt();
    replyCursorModel.rcTransportDrop();
    replyCursorModel.rcBind(true, true);
    assertReplyCursorInvariants();
    expect(replyCursorModel.replyCursorSnapshot().rcResumingTurn).toBe('none');

    replyCursorModel.rcRecvTurnAudioCompleted('t2');
    replyCursorModel.rcRecvAudioReset();
    replyCursorModel.rcRecvSessionEnded();
    replyCursorModel.rcRecvPlaybackResumeRefused('t1');
    replyCursorModel.rcClientRestartSession();
    assertReplyCursorInvariants();

    // 2. Real VoiceGatewayClient regressions.
    let saved: ClientOwnerReceipt | null = null;
    const rcEvents: VoiceClientEvent[] = [];
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'tla-rc-regression',
      agent: 'operator',
      resumeReplies: true,
      ownerStore: {
        load: () => saved,
        save: (_url, r) => { saved = { ...r }; },
        clear: () => { saved = null; },
      },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(client);
    client.onEvent((ev) => { rcEvents.push(ev); });

    const admit = async (leaseGen: number) => {
      const ws = harnessSockets().at(-1)!;
      ws.onopen?.();
      ws.receive({
        type: 'hello',
        protocol_version: PROTOCOL_VERSION,
        binary_audio: true,
        features: ['resume_playback', 'playback_received'],
      });
      await flushMicrotasks();
      ws.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: leaseGen }));
      await flushMicrotasks();
      return ws;
    };
    const sendChunk = (ws: HarnessSocket, turnId: string, index: number) => {
      const pcm = new Uint8Array([1, 0, 2, 0]);
      ws.receive({ type: 'audio_chunk', turn_id: turnId, index: String(index), byte_len: pcm.byteLength, sample_rate_hz: 24_000, channels: 1 });
      ws.receiveBinary(pcm);
    };

    const drain = async () => {
      for (let i = 0; i < 40; i += 1) await Promise.resolve();
    };
    // 2a. Client-initiated interrupt() clears replyCursor even if socket drops before gateway's audio_reset arrives.
    client.connect();
    const w1 = await admit(1);
    sendChunk(w1, 'turn-cut', 0);
    await drain();
    client.interrupt();
    w1.onclose?.(new CloseEvent('close', { code: 1006, wasClean: false }));
    client.connect();
    const w2 = await admit(2);
    expect(w2.sent.filter((f) => f.type === 'resume_playback')).toEqual([]);

    // 2b. Overlapping/duplicate chunks during replay are dropped; disconnect mid-replay clears resumingTurn; mismatched playback_resumed does not wipe new turn's cursor.
    sendChunk(w2, 'turn-dup', 0);
    sendChunk(w2, 'turn-dup', 0);
    sendChunk(w2, 'turn-dup', 1);
    await drain();
    expect(rcEvents.filter((e) => e.type === 'audio_pcm' && e.turnId === 'turn-dup').map((e) => e.index)).toEqual([0, 1]);

    w2.onclose?.(new CloseEvent('close', { code: 1006, wasClean: false }));
    client.connect();
    const w3 = await admit(3);
    expect(w3.sent.filter((f) => f.type === 'resume_playback')).toEqual([{ type: 'resume_playback', turn_id: 'turn-dup', next_seq: 2 }]);
    sendChunk(w3, 'turn-dup', 1);
    sendChunk(w3, 'turn-dup', 2);
    sendChunk(w3, 'turn-dup', 2);
    await drain();
    expect(rcEvents.filter((e) => e.type === 'audio_pcm' && e.turnId === 'turn-dup').map((e) => e.index)).toEqual([0, 1, 2]);

    w3.onclose?.(new CloseEvent('close', { code: 1006, wasClean: false }));
    client.connect();
    const w4 = await admit(4);
    expect(w4.sent.filter((f) => f.type === 'resume_playback')).toEqual([]);
    sendChunk(w4, 'turn-next', 0);
    w4.receive({ type: 'playback_resumed', turn_id: 'turn-dup', next_seq: 2, through_seq: 2, replayed: 1 });
    await drain();
    expect(rcEvents.filter((e) => e.type === 'playback_resume' && e.state === 'finished')).toEqual([]);
    w4.onclose?.(new CloseEvent('close', { code: 1006, wasClean: false }));
    client.connect();
    const w5 = await admit(5);
    expect(w5.sent.filter((f) => f.type === 'resume_playback')).toEqual([{ type: 'resume_playback', turn_id: 'turn-next', next_seq: 1 }]);

    // 2c. Late chunk after turn_audio_completed does not reopen completed turn for replay; newSession() clears replyCursor.
    w5.receive({ type: 'playback_resume_refused', turn_id: 'turn-next', reason: 'ring_expired' });
    sendChunk(w5, 'turn-done', 0);
    w5.receive({ type: 'turn_audio_completed', turn_id: 'turn-done', asked_question: false });
    sendChunk(w5, 'turn-done', 0);
    await drain();
    w5.onclose?.(new CloseEvent('close', { code: 1006, wasClean: false }));
    client.connect();
    const w6 = await admit(6);
    expect(w6.sent.filter((f) => f.type === 'resume_playback')).toEqual([]);
    sendChunk(w6, 'turn-old-session', 0);
    await drain();
    client.newSession();
    const w7 = await admit(7);
    expect(w7.sent.filter((f) => f.type === 'resume_playback')).toEqual([]);
  });

  test('blobAudioResetEpoch.tla.ts parity and regression: Blob arrayBuffer() vs immediate audio_reset epoch race', async () => {
    // 1. Offline TLA-ts model coverage: every action & invariant.
    assertBlobAudioResetInvariants();
    blobAudioResetModel.baImmediateAudioReset();
    blobAudioResetModel.baAdmit();
    blobAudioResetModel.baEnqueueMeta('t1');
    blobAudioResetModel.baStartBinaryBlob('ok', true);
    blobAudioResetModel.baImmediateAudioReset();
    blobAudioResetModel.baEnqueueMeta('t2');
    blobAudioResetModel.baBlobSettles();
    assertBlobAudioResetInvariants();
    expect(blobAudioResetModel.blobAudioResetSnapshot().baConn).toBe('connected');
    expect(blobAudioResetModel.blobAudioResetSnapshot().baPendingMeta).toBe('t2');
    blobAudioResetModel.baStartBinaryArrayBuffer(true);
    assertBlobAudioResetInvariants();
    expect(blobAudioResetModel.blobAudioResetSnapshot().baEmittedTurn).toBe('t2');

    blobAudioResetModel.baEnqueueMeta('t1');
    blobAudioResetModel.baStartBinaryBlob('reject', true);
    blobAudioResetModel.baImmediateAudioReset();
    blobAudioResetModel.baBlobSettles();
    assertBlobAudioResetInvariants();
    expect(blobAudioResetModel.blobAudioResetSnapshot().baConn).toBe('connected');

    blobAudioResetModel.baEnqueueMeta('t1');
    blobAudioResetModel.baStartBinaryBlob('bad', false);
    blobAudioResetModel.baBlobSettles();
    assertBlobAudioResetInvariants();
    expect(blobAudioResetModel.blobAudioResetSnapshot().baConn).toBe('retired');
    blobAudioResetModel.baReconnect();
    assertBlobAudioResetInvariants();

    // 2. Real VoiceGatewayClient regressions.
    const events: VoiceClientEvent[] = [];
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'tla-blob-reset',
      agent: 'operator',
      ownerStore: { load: () => null, save: () => {} },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(client);
    client.onEvent((ev) => { events.push(ev); });
    client.connect();
    const ws = harnessSockets()[0]!;
    ws.onopen?.();
    ws.receive(HELLO_FRAME);
    await flushMicrotasks();
    ws.receive(ACCEPTED_FRAME(OWNER_O1));
    await flushMicrotasks();
    ws.receive(SESSION_FRAME);
    await flushMicrotasks();

    // 2a. Blob arrayBuffer() suspended when immediate audio_reset arrives, followed by post-reset turn2 metadata+binary.
    let resolveBlob1!: (buf: ArrayBuffer) => void;
    const blob1 = { arrayBuffer: () => new Promise<ArrayBuffer>((resolve) => { resolveBlob1 = resolve; }) };
    ws.receive({ type: 'audio_chunk', turn_id: 't1', index: '0', byte_len: 4, sample_rate_hz: 24_000, channels: 1 });
    ws.onmessage?.(new MessageEvent('message', { data: blob1 }));
    await flushMicrotasks();

    ws.receive({ type: 'audio_reset', reason: 'barge_in' });
    ws.receive({ type: 'audio_chunk', turn_id: 't2', index: '0', byte_len: 4, sample_rate_hz: 24_000, channels: 1 });
    ws.receiveBinary(new Uint8Array([9, 8, 7, 6]));
    resolveBlob1(new Uint8Array([1, 2, 3, 4]).buffer);
    for (let i = 0; i < 4; i += 1) await flushMicrotasks();

    expect(ws.closed).toBe(false);
    expect(events.filter((e) => e.type === 'error')).toEqual([]);
    const pcm = events.filter((e) => e.type === 'audio_pcm');
    expect(pcm).toHaveLength(1);
    expect(pcm[0]).toMatchObject({ turnId: 't2', index: 0 });

    // 2b. Stale Blob arrayBuffer() rejecting AFTER immediate audio_reset must NOT retire healthy socket.
    let rejectBlob2!: (err: Error) => void;
    const blob2 = { arrayBuffer: () => new Promise<ArrayBuffer>((_resolve, reject) => { rejectBlob2 = reject; }) };
    ws.receive({ type: 'audio_chunk', turn_id: 't3', index: '0', byte_len: 4, sample_rate_hz: 24_000, channels: 1 });
    ws.onmessage?.(new MessageEvent('message', { data: blob2 }));
    await flushMicrotasks();
    ws.receive({ type: 'audio_reset', reason: 'barge_in_2' });
    rejectBlob2(new Error('stale blob aborted'));
    await flushMicrotasks();
    expect(ws.closed).toBe(false);
    expect(events.filter((e) => e.type === 'error')).toEqual([]);

    // 2c. Genuine non-reset Blob length mismatch still retires the socket cleanly.
    const badBlob = { arrayBuffer: async () => new Uint8Array([1, 2]).buffer };
    ws.receive({ type: 'audio_chunk', turn_id: 't4', index: '0', byte_len: 4, sample_rate_hz: 24_000, channels: 1 });
    ws.onmessage?.(new MessageEvent('message', { data: badBlob }));
    await flushMicrotasks();
    expect(ws.closed).toBe(true);
    expect(events.some((e) => e.type === 'error' && e.message.includes('audio_chunk_mismatch'))).toBe(true);
  });

  test('backgroundWorkAck.tla.ts parity and regressions: bounded FIFO eviction, stripped retry, conflict rejection, and ack-after-handler-disconnect', async () => {
    // 1. Offline TLA-ts model coverage: every action & invariant.
    assertBackgroundWorkAckInvariants();
    backgroundWorkAckModel.bwRecvSettlement('e1', 0, 'p1', true);
    backgroundWorkAckModel.bwDisconnect();
    backgroundWorkAckModel.bwConnect();
    // Retry of e1 arrives on new connection while old handler is still awaiting!
    backgroundWorkAckModel.bwRecvSettlement('e1', 0, 'none', true);
    backgroundWorkAckModel.bwHandlerFinish('ok');
    assertBackgroundWorkAckInvariants();
    expect(backgroundWorkAckModel.backgroundWorkAckSnapshot().bwAckCount).toBe(1);

    // Fill FIFO capacity (2) -> e3 evicts e1, keeping e2 & e3.
    backgroundWorkAckModel.bwRecvSettlement('e2', 1, 'p2', true);
    backgroundWorkAckModel.bwHandlerFinish('ok');
    backgroundWorkAckModel.bwRecvSettlement('e3', 0, 'none', true);
    backgroundWorkAckModel.bwHandlerFinish('disconnect_then_ok');
    assertBackgroundWorkAckInvariants();
    expect(backgroundWorkAckModel.backgroundWorkAckSnapshot().bwSlot0Id).toBe('e2');
    expect(backgroundWorkAckModel.backgroundWorkAckSnapshot().bwSlot1Id).toBe('e3');
    backgroundWorkAckModel.bwConnect();
    backgroundWorkAckModel.bwRecvSettlement('e3', 0, 'p1', true);
    assertBackgroundWorkAckInvariants();
    expect(backgroundWorkAckModel.backgroundWorkAckSnapshot().bwConn).toBe('disconnected');

    // 2. Real VoiceGatewayClient regressions.
    const makeBg = (
      n: number,
      overrides: { result?: string | null; failure?: string | null; payload_retained?: boolean } = {},
    ) => ({
      type: 'background_work_settled',
      event_id: `fox9-bg-event-${n.toString(16).padStart(32, '0')}`,
      work_id: `fox9-work-${n.toString(16).padStart(32, '0')}`,
      continuity_id: 'cont-bg',
      state: 'completed',
      generation: 1,
      settled_at_ms: 100 + n,
      result: `res-${n}`,
      failure: null,
      payload_retained: true,
      ...overrides,
    });

    let gateHandler: (() => void) | null = null;
    const receivedIds: string[] = [];
    const errors: string[] = [];
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'tla-bg-ack',
      agent: 'operator',
      ownerStore: { load: () => null, save: () => {} },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(client);
    client.onEvent(async (ev) => {
      if (ev.type === 'error') errors.push(ev.message);
      if (ev.type === 'background_work_settled') {
        receivedIds.push(ev.eventId);
        if (ev.eventId.endsWith('0001') && gateHandler === null) {
          await new Promise<void>((resolve) => { gateHandler = resolve; });
        }
      }
    });

    const openBound = async (leaseGen: number) => {
      client.connect();
      const ws = harnessSockets().at(-1)!;
      ws.onopen?.();
      ws.receive(HELLO_FRAME);
      await flushMicrotasks();
      ws.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: leaseGen }));
      await flushMicrotasks();
      return ws;
    };

    // 2a. Handler suspends on E1 -> disconnect & reconnect -> stripped retry on ws2 dedups & acks on ws2 -> old handler finishes without acking ws1.
    const ws1 = await openBound(1);
    ws1.receive(makeBg(1));
    await flushMicrotasks();
    expect(ws1.sent.filter((f) => f.type === 'background_work_settled_ack')).toEqual([]);
    client.disconnect();
    const ws2 = await openBound(2);
    ws2.receive(makeBg(1, { result: null, payload_retained: false }));
    await flushMicrotasks();
    gateHandler?.();
    await flushMicrotasks();

    expect(receivedIds).toHaveLength(1);
    expect(ws1.sent.filter((f) => f.type === 'background_work_settled_ack')).toEqual([]);
    expect(ws2.sent.filter((f) => f.type === 'background_work_settled_ack')).toEqual([
      { type: 'background_work_settled_ack', event_id: makeBg(1).event_id },
    ]);

    // 2b. Fill FIFO past 64 entries (2..65): E1 is evicted and re-accepted, while E2 is still cached and deduplicated.
    for (let i = 2; i <= 65; i += 1) {
      ws2.receive(makeBg(i));
      await flushMicrotasks();
    }
    const countBefore = receivedIds.length;
    ws2.receive(makeBg(2, { result: null, payload_retained: false }));
    await flushMicrotasks();
    expect(receivedIds.length).toBe(countBefore);
    ws2.receive(makeBg(1));
    await flushMicrotasks();
    expect(receivedIds.length).toBe(countBefore + 1);

    // 2c. Stripped-then-retained fabrication conflicts and retires the connection without acking.
    ws2.receive(makeBg(200, { result: null, payload_retained: false }));
    await flushMicrotasks();
    const acksBeforeConflict = ws2.sent.filter((f) => f.type === 'background_work_settled_ack').length;
    ws2.receive(makeBg(200, { result: 'fabricated', payload_retained: true }));
    await flushMicrotasks();
    expect(ws2.closed).toBe(true);
    expect(ws2.sent.filter((f) => f.type === 'background_work_settled_ack')).toHaveLength(acksBeforeConflict);
    expect(errors.some((m) => m.includes('conflicting event id'))).toBe(true);
  });

  test('profileAndSessionList.tla.ts parity and regressions: listSessionsPending CLOSING cleanup, empty request_id guard, and profileSelectionPending rollback on race failure/disconnect/re-entrant error', async () => {
    // 1. Offline TLA-ts model coverage: every action & invariant.
    assertProfileAndSessionListInvariants();
    profileAndSessionListModel.psDial(true, true);
    profileAndSessionListModel.psDial(false, false);
    profileAndSessionListModel.psBind(false);
    profileAndSessionListModel.psListSessions('r1');
    profileAndSessionListModel.psListSessions('r2');
    profileAndSessionListModel.psListSessions('bare');
    profileAndSessionListModel.psEnterClosingStale();
    profileAndSessionListModel.psDial(false, false);
    profileAndSessionListModel.psBind(true);
    profileAndSessionListModel.psListSessions('r1');
    profileAndSessionListModel.psRecvListAnswer('r1', false);
    profileAndSessionListModel.psSwitchPersona('pB', true);
    profileAndSessionListModel.psRouteRaceFail();
    profileAndSessionListModel.psReconnectTimerFire(false);
    profileAndSessionListModel.psBind(true);
    profileAndSessionListModel.psSwitchPersona('pB', false);
    profileAndSessionListModel.psOwnerBusyRetry();
    profileAndSessionListModel.psReconnectTimerFire(false);
    profileAndSessionListModel.psBind(true);
    profileAndSessionListModel.psVoiceProfilesAvailable();
    profileAndSessionListModel.psSwitchPersona('pA', false);
    profileAndSessionListModel.psBind(true);
    profileAndSessionListModel.psNonOwnerError(true, false);
    profileAndSessionListModel.psDial(false, false);
    profileAndSessionListModel.psBind(true);
    profileAndSessionListModel.psSwitchPersona('pA', false);
    profileAndSessionListModel.psDisconnect();
    profileAndSessionListModel.psDial(false, false);
    profileAndSessionListModel.psOwnerFatalHold();
    assertProfileAndSessionListInvariants();
    expect(profileAndSessionListModel.profileAndSessionListSnapshot().psConfirmed).toBe('pB');
    expect(profileAndSessionListModel.profileAndSessionListSnapshot().psProfilePending).toBe(false);

    // 2a. Regression: listSessionsPending cleared when connect() replaces a CLOSING predecessor socket,
    // and empty request_id on live_sessions falls back to legacy queue instead of leaking requestId: "".
    const listEvents: VoiceClientEvent[] = [];
    const listClient = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'tla-list-closing',
      agent: 'operator',
      ownerStore: { load: () => null, save: () => {} },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(listClient);
    listClient.onEvent((ev) => { listEvents.push(ev); });
    const bindLegacy = async (leaseGen: number) => {
      listClient.connect();
      const ws = harnessSockets().at(-1)!;
      ws.onopen?.();
      ws.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true, features: ['list_sessions'] });
      await flushMicrotasks();
      ws.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: leaseGen }));
      await flushMicrotasks();
      return ws;
    };
    const l1 = await bindLegacy(1);
    expect(listClient.listSessions('stale-ask')).toBe(true);
    l1.readyState = 2; // CLOSING before onclose fires
    const l2 = await bindLegacy(2);
    expect(listClient.listSessions('fresh-ask')).toBe(true);
    l2.receive({ type: 'live_sessions', sessions: [], observable: 0, request_id: '' });
    await flushMicrotasks();
    const liveAnswers = listEvents.filter((e) => e.type === 'live_sessions');
    expect(liveAnswers).toHaveLength(1);
    expect(liveAnswers[0]).toMatchObject({ type: 'live_sessions', requestId: 'fresh-ask' });
    listClient.disconnect();

    // 2b. Regression: profileSelectionPending rolls back on route-race failure, disconnect(), and does not resurrect on re-entrant disconnect in error listener.
    type PsTimer = { id: number; fn: () => void; cleared: boolean };
    const psTimers: PsTimer[] = [];
    Object.defineProperty(globalThis, 'window', {
      configurable: true,
      value: {
        addEventListener() {},
        removeEventListener() {},
        setTimeout: (fn: () => void) => {
          const t: PsTimer = { id: psTimers.length + 1, fn, cleared: false };
          psTimers.push(t);
          return t.id;
        },
        clearTimeout: (id?: unknown) => {
          const t = psTimers.find((item) => item.id === id);
          if (t) t.cleared = true;
        },
      },
    });
    const failSockets: FailSocket[] = [];
    class FailSocket extends harnessSocketBase() {
      constructor(url: string) {
        super(url);
        failSockets.push(this);
      }
    }
    Object.defineProperty(globalThis, 'WebSocket', { configurable: true, value: FailSocket });

    clearHarnessSockets();
    const psEvents: VoiceClientEvent[] = [];
    let disconnectOnError = false;
    let psClient!: VoiceGatewayClient;
    psClient = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      routes: ['ws://127.0.0.1:28780', 'ws://192.168.1.20:28780'],
      clientId: 'tla-profile-race',
      agent: 'operator',
      persona: 'original',
      voice: 'default',
      ownerStore: { load: () => null, save: () => {} },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(psClient);
    psClient.onEvent((ev) => {
      psEvents.push(ev);
      if (ev.type === 'error' && disconnectOnError) {
        disconnectOnError = false;
        psClient.disconnect();
      }
    });

    psClient.connect();
    const r0 = failSockets[0]!;
    r0.onopen?.();
    r0.receive(HELLO_FRAME);
    await flushMicrotasks();
    r0.receive(ACCEPTED_FRAME(OWNER_O1));
    await flushMicrotasks();
    r0.receive({
      type: 'voice_profiles_available',
      personas: [],
      current_persona: 'original',
      current_voice: 'default',
      current_voice_label: 'Default',
      voice_source: 'persona',
      voice_selection_locked: false,
    });
    await flushMicrotasks();

    // Switch persona -> both routes fail -> pending profile rolls back to original/default!
    expect(psClient.switchPersonaVoice('replacement', 'alt')).toBe(true);
    const raceFailA = failSockets[2]!;
    const raceFailB = failSockets[3]!;
    raceFailA.onerror?.();
    raceFailB.onerror?.();
    await flushMicrotasks();
    expect(psEvents.filter((e) => e.type === 'pending_profile_selection')).toEqual([
      { type: 'pending_profile_selection', selection: { persona: 'replacement', voice: 'alt' } },
      { type: 'pending_profile_selection', selection: null },
    ]);

    // Fire reconnect timer -> start_session must carry rolled-back original/default, not replacement/alt.
    psTimers.find((t) => !t.cleared)!.fn();
    const recovered = failSockets[4]!;
    recovered.onopen?.();
    recovered.receive(HELLO_FRAME);
    await flushMicrotasks();
    recovered.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 2 }));
    await flushMicrotasks();
    expect(recovered.sent.at(-1)).toMatchObject({ type: 'start_session', persona: 'original', voice: 'default' });

    // Switch persona -> disconnect() must roll back pending profile selection cleanly.
    const pendingBeforeDisc = psEvents.filter((e) => e.type === 'pending_profile_selection').length;
    expect(psClient.switchPersona('replacement')).toBe(true);
    psClient.disconnect();
    expect(psEvents.filter((e) => e.type === 'pending_profile_selection').slice(pendingBeforeDisc)).toEqual([
      { type: 'pending_profile_selection', selection: { persona: 'replacement', voice: null } },
      { type: 'pending_profile_selection', selection: null },
    ]);

    // Switch persona -> non-owner error where listener calls disconnect() must NOT resurrect via restartSession().
    psClient.connect();
    const sBound = failSockets.at(-2)!;
    sBound.onopen?.();
    sBound.receive(HELLO_FRAME);
    await flushMicrotasks();
    sBound.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 3 }));
    await flushMicrotasks();
    expect(psClient.switchPersonaVoice('replacement', 'alt')).toBe(true);
    const sSwitch = failSockets.at(-2)!;
    sSwitch.onopen?.();
    sSwitch.receive(HELLO_FRAME);
    await flushMicrotasks();
    sSwitch.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 4 }));
    await flushMicrotasks();
    const countBeforeErr = failSockets.length;
    disconnectOnError = true;
    sSwitch.receive({ type: 'error', code: 'unknown_voice', message: 'bad voice' });
    await flushMicrotasks();
    expect(failSockets.length).toBe(countBeforeErr);
  });

  test('ownerStoreFence.tla.ts parity and regressions: route-race cancellation on retired store failure/timeout, 2-deep write fence, and fallBackToFreshOwner clear ordering', async () => {
    // 1. Offline TLA-ts model coverage: every action & invariant.
    assertOwnerStoreFenceInvariants();
    ownerStoreFenceModel.osfToggleClearSupport();
    ownerStoreFenceModel.osfToggleClearSupport();
    ownerStoreFenceModel.osfConnect(true);
    ownerStoreFenceModel.osfRaceWin();
    ownerStoreFenceModel.osfRecvHello();
    ownerStoreFenceModel.osfOp0Complete(true);
    ownerStoreFenceModel.osfRecvCapabilitiesAccepted('o1');
    ownerStoreFenceModel.osfOp0Complete(true);
    ownerStoreFenceModel.osfSetProfilePending();
    ownerStoreFenceModel.osfRecvHello();
    ownerStoreFenceModel.osfOp0Complete(true);
    ownerStoreFenceModel.osfRecvOwnerRefused();
    ownerStoreFenceModel.osfOp0Complete(true);
    ownerStoreFenceModel.osfReconnectTimerFire(true);
    ownerStoreFenceModel.osfDisconnectOrReplace(false);
    ownerStoreFenceModel.osfConnect(false);
    ownerStoreFenceModel.osfRecvHello();
    ownerStoreFenceModel.osfOp0Timeout();
    assertOwnerStoreFenceInvariants();
    expect(ownerStoreFenceModel.ownerStoreFenceSnapshot().osfOwnerHold).toBe(true);
    expect(ownerStoreFenceModel.ownerStoreFenceSnapshot().osfOp0State).toBe('hung');

    // 2a. Regression: retired socket's save failure during an active route race cancels race sockets and blocks winning.
    let saved: ClientOwnerReceipt | null = null;
    let releaseSave!: () => void;
    let rejectSave!: (err: Error) => void;
    let saveGate = new Promise<void>((resolve, reject) => {
      releaseSave = resolve;
      rejectSave = reject;
    });
    const raceEvents: VoiceClientEvent[] = [];
    const raceClient = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      routes: ['ws://127.0.0.1:28780', 'ws://192.168.1.20:28780'],
      clientId: 'tla-osf-race',
      agent: 'operator',
      ownerStore: {
        load: () => saved,
        save: async (_url, r) => {
          await saveGate;
          saved = { ...r };
        },
        clear: () => {
          saved = null;
        },
      },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(raceClient);
    raceClient.onEvent((ev) => { raceEvents.push(ev); });
    raceClient.connect();
    const w0 = harnessSockets()[0]!;
    w0.onopen?.();
    w0.receive(HELLO_FRAME);
    await flushMicrotasks();
    w0.receive(ACCEPTED_FRAME(OWNER_O1));
    await flushMicrotasks();
    // Disconnect while save is still pending, then start a new route race.
    raceClient.disconnect();
    raceClient.connect();
    const raceA = harnessSockets()[2]!;
    const raceB = harnessSockets()[3]!;
    expect(raceA.closed).toBe(false);
    expect(raceB.closed).toBe(false);
    // Retired socket's save now fails -> must immediately hold and close both racing sockets.
    rejectSave(new Error('disk full'));
    await flushMicrotasks();
    expect(raceA.closed).toBe(true);
    expect(raceB.closed).toBe(true);
    expect(raceEvents.some((e) => e.type === 'error' && e.message.includes('owner_store_operation_failed'))).toBe(true);
    // Late hello on a race socket must NOT win or admit after ownerHold latched.
    raceA.receive(HELLO_FRAME);
    await flushMicrotasks();
    expect(raceA.sent).toEqual([]);
    raceClient.connect();
    expect(harnessSockets()).toHaveLength(4);
    releaseSave();

    // 2b. Regression: fallBackToFreshOwner clear() serializes ahead of successor load(), and 2-deep write fence holds on 3rd op.
    clearHarnessSockets();
    let stored: ClientOwnerReceipt | null = { ...OWNER_O1 };
    let resolveClear!: () => void;
    const clearGate = new Promise<void>((resolve) => { resolveClear = resolve; });
    const fbClient = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'tla-osf-fallback',
      agent: 'operator',
      ownerStore: {
        load: () => stored,
        save: (_url, r) => { stored = { ...r }; },
        clear: async () => {
          await clearGate;
          stored = null;
        },
      },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(fbClient);
    fbClient.connect();
    const f1 = harnessSockets()[0]!;
    f1.onopen?.();
    f1.receive(HELLO_FRAME);
    await flushMicrotasks();
    expect(f1.sent[0]).toMatchObject({ type: 'hello', owner: { mode: 'resume' } });
    // Gateway refuses resume -> fallBackToFreshOwner starts async clear() (pending = 1).
    f1.receive({ type: 'error', code: 'owner_refused', message: 'quarantined' });
    await flushMicrotasks();
    // Socket disconnects while clear() is still in flight; successor connects & receives hello (pending = 2).
    fbClient.disconnect();
    fbClient.connect();
    const f2 = harnessSockets()[1]!;
    f2.onopen?.();
    f2.receive(HELLO_FRAME);
    await flushMicrotasks();
    // Successor load() MUST wait behind clear() before sending hello.
    expect(f2.sent).toEqual([]);
    resolveClear();
    await flushTick();
    expect(stored).toBeNull();
    expect(f2.sent[0]).toMatchObject({ type: 'hello', owner: { mode: 'fresh' } });

    // 2c. Regression: 10s Promise.race timeout on hung store latches ownerHold and cancels an active route race.
    clearHarnessSockets();
    const origSetTimeout = globalThis.setTimeout;
    const origClearTimeout = globalThis.clearTimeout;
    const capturedTimeouts: Array<{ fn: () => void; delay: number; cleared: boolean }> = [];
    try {
      Object.defineProperty(globalThis, 'setTimeout', {
        configurable: true,
        value: (fn: () => void, delay = 0) => {
          const entry = { fn, delay, cleared: false };
          capturedTimeouts.push(entry);
          return capturedTimeouts.length;
        },
      });
      Object.defineProperty(globalThis, 'clearTimeout', {
        configurable: true,
        value: (id?: number) => {
          if (typeof id === 'number' && capturedTimeouts[id - 1]) capturedTimeouts[id - 1]!.cleared = true;
        },
      });
      const timeoutEvents: VoiceClientEvent[] = [];
      const hungClient = new VoiceGatewayClient({
        url: 'ws://127.0.0.1:28780',
        routes: ['ws://127.0.0.1:28780', 'ws://192.168.1.20:28780'],
        clientId: 'tla-osf-timeout',
        agent: 'operator',
        ownerStore: {
          load: () => null,
          save: () => new Promise<void>(() => {}),
        },
        helloTimeoutMs: 0,
        livenessProbeIdleMs: 0,
      });
      registerHarnessClient(hungClient);
      hungClient.onEvent((ev) => { timeoutEvents.push(ev); });
      hungClient.connect();
      const h0 = harnessSockets()[0]!;
      h0.onopen?.();
      h0.receive(HELLO_FRAME);
      await flushMicrotasks();
      h0.receive(ACCEPTED_FRAME(OWNER_O1));
      await flushMicrotasks();
      hungClient.disconnect();
      hungClient.connect();
      const hr0 = harnessSockets()[2]!;
      const hr1 = harnessSockets()[3]!;
      const storeTimer = capturedTimeouts.find((t) => t.delay === 10000 && !t.cleared);
      expect(storeTimer).toBeDefined();
      storeTimer!.fn();
      await flushMicrotasks();
      expect(hr0.closed).toBe(true);
      expect(hr1.closed).toBe(true);
      expect(timeoutEvents.some((e) => e.type === 'error' && e.message.includes('owner_store_timeout'))).toBe(true);
      hungClient.connect();
      expect(harnessSockets()).toHaveLength(4);
    } finally {
      Object.defineProperty(globalThis, 'setTimeout', { configurable: true, value: origSetTimeout });
      Object.defineProperty(globalThis, 'clearTimeout', { configurable: true, value: origClearTimeout });
    }
  });

  test('modelFailoverPin.tla.ts parity and regressions: boot-time failover, mid-failover drop, stale pinBeforeSuccessor, and sticky supersede', async () => {
    // 1. Offline TLA-ts model coverage: every action & invariant.
    assertModelFailoverPinInvariants();
    modelFailoverPinModel.mfInitExplicitPin('luna');
    modelFailoverPinModel.mfConnectAndStartSession();
    modelFailoverPinModel.mfRecvSessionStarted('sonnet', true);
    modelFailoverPinModel.mfRecvModelsAvailable('sonnet');
    modelFailoverPinModel.mfRecvModelChanged('sonnet', false);
    modelFailoverPinModel.mfSwitchModel('grok');
    modelFailoverPinModel.mfRecvSessionStarted('grok', false);
    modelFailoverPinModel.mfRecvModelChanged('grok', true);
    modelFailoverPinModel.mfSessionEnded();
    modelFailoverPinModel.mfDisconnect();
    modelFailoverPinModel.mfConnectAndStartSession();
    assertModelFailoverPinInvariants();
    expect(modelFailoverPinModel.modelFailoverPinSnapshot().mfPin).toBe('grok');

    const startPayload = (ws: HarnessSocket) => ws.sent.filter((f) => f.type === 'start_session').at(-1);
    const makeSession = (id: string, model: string | null, gen = 1) => ({
      ...SESSION_FRAME,
      session_id: id,
      continuity_id: `${id}-cont`,
      model,
      interaction_mode: { ...SESSION_FRAME.interaction_mode, generation: gen },
    });
    const bindClient = async (c: VoiceGatewayClient, leaseGen: number) => {
      c.connect();
      const ws = harnessSockets().at(-1)!;
      ws.onopen?.();
      ws.receive(HELLO_FRAME);
      await flushMicrotasks();
      ws.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: leaseGen }));
      await flushMicrotasks();
      return ws;
    };

    // 2a. Regression: boot-time failover on initial session_started restores explicit pin across reconnect.
    let savedPin: ClientOwnerReceipt | null = null;
    const bootClient = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'tla-mf-boot',
      agent: 'operator',
      model: 'luna',
      ownerStore: { load: () => savedPin, save: (_u, r) => { savedPin = { ...r }; } },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(bootClient);
    const b1 = await bindClient(bootClient, 1);
    expect(startPayload(b1)).toMatchObject({ model: 'luna' });
    // Gateway boots directly into failover model sonnet.
    b1.receive(makeSession('mf-s1', 'sonnet', 1));
    b1.receive({ type: 'model_changed', model: 'sonnet', sticky: false });
    await flushMicrotasks();
    bootClient.disconnect();
    const b2 = await bindClient(bootClient, 2);
    expect(startPayload(b2)).toMatchObject({ model: 'luna' });
    // After reconnect, unpinnedModel is cleared: a non-failover initial session on sonnet is cleanly learned.
    b2.receive(makeSession('mf-s2', 'sonnet', 1));
    await flushMicrotasks();
    bootClient.disconnect();
    const b3 = await bindClient(bootClient, 3);
    expect(startPayload(b3)).toMatchObject({ model: 'sonnet' });

    // 2b. Regression: mid-failover disconnect before model_changed restores prior pin (never pins unconfirmed successor).
    let savedMid: ClientOwnerReceipt | null = null;
    const midClient = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'tla-mf-mid',
      agent: 'operator',
      ownerStore: { load: () => savedMid, save: (_u, r) => { savedMid = { ...r }; } },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(midClient);
    const m1 = await bindClient(midClient, 1);
    m1.receive(makeSession('mid-s1', 'luna', 1));
    await flushMicrotasks();
    // Successor session_started arrives, then socket drops BEFORE model_changed arrives.
    m1.receive(makeSession('mid-s2', 'sonnet', 2));
    await flushMicrotasks();
    midClient.disconnect();
    const m2 = await bindClient(midClient, 2);
    expect(startPayload(m2)).toMatchObject({ model: 'luna' });

    // 2c. Regression: rotation + models_available + in-place non-sticky failover does not revert to stale prior,
    // and same-model rotation followed by non-sticky model_changed does not wipe initial pin.
    m2.receive(makeSession('mid-s3', 'luna', 1));
    m2.receive(makeSession('mid-s4', 'luna', 2));
    m2.receive({ type: 'models_available', models: ['luna', 'grok', 'sonnet'], current: 'grok' });
    m2.receive({ type: 'model_changed', model: 'sonnet', sticky: false });
    await flushTick();
    midClient.disconnect();
    const m3 = await bindClient(midClient, 3);
    expect(startPayload(m3)).toMatchObject({ model: 'grok' });
    // Sticky model_changed supersedes failover state.
    m3.receive(makeSession('mid-s5', 'grok', 1));
    m3.receive(makeSession('mid-s6', 'sonnet', 2));
    m3.receive({ type: 'model_changed', model: 'sonnet', sticky: false });
    m3.receive({ type: 'model_changed', model: 'sonnet', sticky: true });
    await flushTick();
    midClient.disconnect();
    const m4 = await bindClient(midClient, 4);
    expect(startPayload(m4)).toMatchObject({ model: 'sonnet' });
  });

  test('queueBackpressureAndObserve.tla.ts parity and regressions: finally decrements on audio_reset/rejection, observe_lagged null guard, session collision, and retire cleanup', async () => {
    // 1. Offline TLA-ts model coverage: every action & invariant.
    assertQueueObserveInvariants();
    queueObserveModel.qoConnectAndBind();
    queueObserveModel.qoEnqueueObserve('obs_start_s1');
    queueObserveModel.qoProcessHead();
    queueObserveModel.qoEnqueueSessionS1();
    queueObserveModel.qoProcessHead();
    queueObserveModel.qoEnqueueObserve('obs_start_s2');
    queueObserveModel.qoProcessHead();
    queueObserveModel.qoEnqueueObserve('obs_lag_null');
    queueObserveModel.qoEnqueueObserve('observed_s2');
    queueObserveModel.qoProcessHead();
    queueObserveModel.qoProcessHead();
    queueObserveModel.qoEnqueueData(2, false);
    queueObserveModel.qoEnqueueData(1, false);
    queueObserveModel.qoImmediateAudioReset();
    queueObserveModel.qoProcessHead();
    queueObserveModel.qoProcessHead();
    queueObserveModel.qoEnqueueObserve('obs_end_s2');
    queueObserveModel.qoProcessHead();
    queueObserveModel.qoEnqueueData(1, true);
    queueObserveModel.qoProcessHead();
    queueObserveModel.qoConnectAndBind();
    queueObserveModel.qoDisconnect();
    assertQueueObserveInvariants();
    expect(queueObserveModel.queueObserveSnapshot().qoPendingCount).toBe(0);
    expect(queueObserveModel.queueObserveSnapshot().qoPendingBytes).toBe(0);

    // 2a. Regression: observe_lagged with null session_id while not observing is dropped,
    // and observe_started('') followed by session_started('') clears observingSessionId.
    const obsEvents: VoiceClientEvent[] = [];
    const obsClient = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'tla-qo-obs',
      agent: 'operator',
      ownerStore: { load: () => null, save: () => {} },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(obsClient);
    obsClient.onEvent((ev) => { obsEvents.push(ev); });
    obsClient.connect();
    const o1 = harnessSockets()[0]!;
    o1.onopen?.();
    o1.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true, features: ['observe_session'] });
    await flushMicrotasks();
    o1.receive(ACCEPTED_FRAME(OWNER_O1));
    await flushMicrotasks();

    // Null sentinel on observe_lagged must NEVER match observingSessionId === null!
    o1.receive({ type: 'observe_lagged', session_id: null, skipped: 5 });
    await flushMicrotasks();
    expect(obsEvents.filter((e) => e.type === 'observe_lagged')).toEqual([]);

    // observe_started('sess-tla-1') before session_started('sess-tla-1') must clear observingSessionId on collision.
    o1.receive({ type: 'observe_started', session_id: 'sess-tla-1' });
    o1.receive(SESSION_FRAME);
    o1.receive({ type: 'observed', session_id: 'sess-tla-1', event: { type: 'assistant_delta', turn_id: 't1', delta: 'leaked' } });
    o1.receive({ type: 'observe_lagged', session_id: 'sess-tla-1', skipped: 2 });
    await flushTick();
    expect(obsEvents.filter((e) => e.type === 'observed' || e.type === 'observe_lagged')).toEqual([]);

    // Observing a distinct session 'other-sess' still works, and audio_reset preserves observingSessionId.
    o1.receive({ type: 'observe_started', session_id: 'other-sess' });
    await flushTick();
    o1.receive({ type: 'audio_reset', reason: 'barge_in' });
    o1.receive({ type: 'observed', session_id: 'other-sess', event: { type: 'assistant_delta', turn_id: 't2', delta: 'ok' } });
    o1.receive({ type: 'observe_lagged', session_id: 'other-sess', skipped: 1 });
    await flushTick();
    expect(obsEvents.filter((e) => e.type === 'observed')).toHaveLength(1);
    expect(obsEvents.filter((e) => e.type === 'observe_lagged')).toEqual([
      { type: 'observe_lagged', sessionId: 'other-sess', skipped: 1 },
    ]);

    // 2b. Regression: enqueueGatewayMessage finally decrements across epoch-skipped audio_reset frames so queue never leaks.
    let releaseFirst!: () => void;
    const firstGate = new Promise<void>((resolve) => { releaseFirst = resolve; });
    let blockedOnce = false;
    const qClient = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'tla-qo-queue',
      agent: 'operator',
      ownerStore: { load: () => null, save: () => {} },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(qClient);
    qClient.onEvent(async (ev) => {
      if (ev.type === 'phase' && !blockedOnce) {
        blockedOnce = true;
        await firstGate;
      }
    });
    qClient.connect();
    const q1 = harnessSockets().at(-1)!;
    q1.onopen?.();
    q1.receive(HELLO_FRAME);
    await flushMicrotasks();
    q1.receive(ACCEPTED_FRAME(OWNER_O1));
    await flushMicrotasks();
    // Queue a blocked frame + 3 frames behind it, then trigger immediate audio_reset to skip the 3 queued frames.
    q1.receive({ type: 'phase', phase: 'listening' });
    q1.receive({ type: 'phase', phase: 'thinking' });
    q1.receive({ type: 'phase', phase: 'speaking' });
    q1.receive({ type: 'phase', phase: 'idle' });
    q1.receive({ type: 'audio_reset', reason: 'flush' });
    releaseFirst();
    await flushMicrotasks();
    expect(q1.closed).toBe(false);
    // Verify socket still accepts fresh frames cleanly after skipped frames drained their finally decrements.
    q1.receive({ type: 'phase', phase: 'listening' });
    await flushMicrotasks();
    expect(q1.closed).toBe(false);
  });

  test('browserDictationAndReportFlush.tla.ts parity and regressions: 7 report dedupe caches across askReplyBack/closing-pred/unoffered and BrowserDictationQueue flush after emitAndWait', async () => {
    // 1. Offline TLA-ts model coverage: every action & invariant.
    assertBrowserDictationReportInvariants();
    browserDictationReportModel.bdSendBrowserDictation(true, false);
    browserDictationReportModel.bdUpdateReports('v1');
    browserDictationReportModel.bdUpdateScreenContext('app1');
    browserDictationReportModel.bdConnect(false);
    browserDictationReportModel.bdRecvHello(false);
    browserDictationReportModel.bdRecvCapabilitiesAccepted(false);
    browserDictationReportModel.bdDisconnectOrClose(true);
    browserDictationReportModel.bdConnect(true);
    browserDictationReportModel.bdRecvHello(true);
    browserDictationReportModel.bdRecvCapabilitiesAccepted(true);
    browserDictationReportModel.bdSendBrowserDictation(true, false);
    browserDictationReportModel.bdSendTurnControl(false);
    browserDictationReportModel.bdSendTurnControl(true);
    browserDictationReportModel.bdUpdateReports('v2');
    browserDictationReportModel.bdUpdateScreenContext('cleared');
    browserDictationReportModel.bdFinishAskReplyBack();
    browserDictationReportModel.bdRecvSessionStarted();
    browserDictationReportModel.bdFinishSessionEmitAndFlush(true);
    browserDictationReportModel.bdSendBrowserDictation(true, false);
    browserDictationReportModel.bdSessionEnded();
    browserDictationReportModel.bdDisconnectOrClose(false);
    browserDictationReportModel.bdSendBrowserDictation(true, false);
    browserDictationReportModel.bdAgeOutDictationQueue();
    assertBrowserDictationReportInvariants();
    expect(browserDictationReportModel.browserDictationReportSnapshot().bdFootprintHeld).toBe(false);

    const ALL_REPORT_FEATURES = [
      'presence',
      'resume_playback',
      'rig_report',
      'footprint_report',
      'sidecar_report',
      'media_route_report',
      'device_audio_report',
      'screen_context_report',
      'motion_plan_switch',
    ];
    const REPORT_TYPES = [
      'rig_report',
      'footprint_report',
      'sidecar_report',
      'media_route_report',
      'device_audio_report',
      'screen_context_report',
      'motion_plan_switch',
    ];
    const countType = (ws: HarnessSocket, type: string) => ws.sent.filter((f) => f.type === type).length;

    // 2a. Regression: capabilities_accepted resets all 7 report dedupe caches BEFORE await askReplyBack(),
    // so re-entrant report updates during playback_resume never duplicate and screenContext(null) sends no spurious clear.
    let savedOwner: ClientOwnerReceipt | null = null;
    let resumeGateResolve: (() => void) | null = null;
    const resumeGate = new Promise<void>((resolve) => { resumeGateResolve = resolve; });
    const reportClient = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'tla-bd-reports',
      agent: 'operator',
      ownerStore: { load: () => savedOwner, save: (_u, r) => { savedOwner = { ...r }; } },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
      resumeReplies: true,
      sidecarReport: true,
      mediaRouteReport: true,
      deviceAudioReport: true,
      screenContextReport: true,
      motionPlanSwitch: true,
    });
    registerHarnessClient(reportClient);
    let inAskReplyBack = false;
    reportClient.onEvent(async (ev) => {
      if (ev.type === 'playback_resume' && ev.state === 'started') {
        inAskReplyBack = true;
        // Re-entrant report updates during await askReplyBack(): must send once, never duplicated after start_session.
        reportClient.reportRig({ kind: 'clip', manifestId: 'vulpi v4', state: 'thinking', decode: 'snapshots' });
        reportClient.reportSidecar({ name: 'convo-gpui', state: 'running', restarts: 0, restartLimit: 2 });
        reportClient.reportMediaRoute({ route: 'microphone', generation: 2, state: 'active', selection: 'default' });
        reportClient.reportDeviceAudio({ class: 'laptop', path: 'builtin', voice_processing: true, install: '7c1e09ab-5d2f' });
        reportClient.setMotionPlan(false);
        // Switching screen context OFF on a fresh bind must NOT send a spurious clearing frame.
        reportClient.reportScreenContext(null);
        await resumeGate;
      }
    });

    reportClient.connect();
    const r1 = harnessSockets()[0]!;
    r1.onopen?.();
    r1.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true, features: ALL_REPORT_FEATURES });
    await flushMicrotasks();
    r1.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 1 }));
    await flushMicrotasks();
    r1.receive(SESSION_FRAME);
    await flushMicrotasks();
    // Seed all 7 reports on connection 1 + create an incomplete reply cursor so reconnect runs askReplyBack(true).
    expect(reportClient.reportRig({ kind: 'portrait' })).toBe(true);
    expect(reportClient.reportFootprint({ mainMb: 120.5, totalMb: 185.7 })).toBe(true);
    expect(reportClient.reportSidecar({ name: 'convo-gpui', state: 'restarting', restarts: 1, restartLimit: 2 })).toBe(true);
    expect(reportClient.reportMediaRoute({ route: 'microphone', generation: 1, state: 'active', selection: 'default' })).toBe(true);
    expect(reportClient.reportDeviceAudio({ class: 'laptop', path: 'bluetooth', voice_processing: true, install: '7c1e09ab-5d2f' })).toBe(true);
    expect(reportClient.reportScreenContext({ bundleId: 'com.mitchellh.ghostty', category: 'terminal', idleS: 4 })).toBe(true);
    reportClient.setMotionPlan(true);
    for (const t of REPORT_TYPES) expect(countType(r1, t)).toBe(1);
    r1.receive({ type: 'audio_chunk', turn_id: 't-resume', index: '0', byte_len: 4, sample_rate_hz: 24_000, channels: 1 });
    r1.receiveBinary(new Uint8Array(4));
    await flushMicrotasks();

    // Closing-predecessor replacement (readyState = CLOSING before onclose) reconnects to r2 with resume cursor.
    r1.readyState = 2;
    reportClient.connect();
    const r2 = harnessSockets()[1]!;
    r2.onopen?.();
    r2.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true, features: ALL_REPORT_FEATURES });
    await flushMicrotasks();
    r2.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 2 }));
    await flushMicrotasks();
    expect(inAskReplyBack).toBe(true);
    resumeGateResolve!();
    await flushTick();
    // Every report updated during askReplyBack went ONCE (never duplicated after start_session);
    // screen_context_report(null) sent ZERO spurious clearing frames on r2!
    expect(countType(r2, 'rig_report')).toBe(1);
    expect(countType(r2, 'sidecar_report')).toBe(1);
    expect(countType(r2, 'media_route_report')).toBe(1);
    expect(countType(r2, 'device_audio_report')).toBe(1);
    expect(countType(r2, 'motion_plan_switch')).toBe(1);
    expect(countType(r2, 'screen_context_report')).toBe(0);
    expect(countType(r2, 'footprint_report')).toBe(0);

    // 2b. Unoffered features on r3: send ZERO report frames and preserve held footprintReport until r4 offers it.
    reportClient.disconnect();
    expect(reportClient.reportFootprint({ mainMb: 90, totalMb: 90 })).toBe(true);
    reportClient.connect();
    const r3 = harnessSockets()[2]!;
    r3.onopen?.();
    r3.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true, features: ['presence'] });
    await flushMicrotasks();
    r3.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 3 }));
    await flushMicrotasks();
    for (const t of REPORT_TYPES) expect(countType(r3, t)).toBe(0);

    // Reconnect to r4 that offers all report features: held footprintReport + all stateful reports flush once.
    reportClient.disconnect();
    reportClient.connect();
    const r4 = harnessSockets()[3]!;
    r4.onopen?.();
    r4.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true, features: ALL_REPORT_FEATURES });
    await flushMicrotasks();
    r4.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 4 }));
    await flushMicrotasks();
    expect(countType(r4, 'rig_report')).toBe(1);
    expect(countType(r4, 'footprint_report')).toBe(1);
    expect(countType(r4, 'sidecar_report')).toBe(1);
    expect(countType(r4, 'media_route_report')).toBe(1);
    expect(countType(r4, 'device_audio_report')).toBe(1);
    expect(countType(r4, 'motion_plan_switch')).toBe(1);
    expect(countType(r4, 'screen_context_report')).toBe(0);

    // 2c. Regression: session_started flushes BrowserDictationQueue AFTER awaiting emitAndWait({ type: 'session' }),
    // and re-entrant disconnect/reconnect inside the session handler aborts flush on the stale connection.
    const dictClient = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'tla-bd-dict',
      agent: 'operator',
      ownerStore: { load: () => null, save: () => {} },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(dictClient);
    expect(dictClient.sendBrowserDictation('queued offline words')).toBe('queued');
    let reenteredOnce = false;
    dictClient.onEvent(async (ev) => {
      if (ev.type === 'session' && !reenteredOnce) {
        reenteredOnce = true;
        dictClient.disconnect();
        dictClient.connect();
      }
    });
    dictClient.connect();
    const d1 = harnessSockets().at(-1)!;
    d1.onopen?.();
    d1.receive(HELLO_FRAME);
    await flushMicrotasks();
    d1.receive(ACCEPTED_FRAME(OWNER_O1));
    await flushMicrotasks();
    d1.receive(SESSION_FRAME);
    await flushTick();
    // Stale socket d1 must NOT flush the queued dictation!
    expect(d1.sent.filter((f) => f.type === 'text_utterance')).toEqual([]);
    // Successor socket d2 completes handshake + session_started and flushes the queued dictation exactly once.
    const d2 = harnessSockets().at(-1)!;
    expect(d2).not.toBe(d1);
    d2.onopen?.();
    d2.receive(HELLO_FRAME);
    await flushMicrotasks();
    d2.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 2 }));
    await flushMicrotasks();
    d2.receive({ ...SESSION_FRAME, session_id: 'sess-tla-2' });
    await flushTick();
    expect(d2.sent.filter((f) => f.type === 'text_utterance')).toEqual([
      { type: 'text_utterance', text: 'queued offline words', stt_source: 'browser' },
    ]);
  });

  test('playbackPauseAndEchoLease.tla.ts parity and regressions: barge-in, pause/resume, session_ended, retire, and closing-pred never leave stale echo-risk leases or suppress valid VAD hints', async () => {
    // 1. Offline TLA-ts model coverage: every action & invariant.
    assertPlaybackEchoLeaseInvariants();
    playbackEchoLeaseModel.peConnectAndStartSession(true);
    playbackEchoLeaseModel.pePlayerObserved('t1_0', true);
    playbackEchoLeaseModel.peMicFrame('echo_risk_uncal', 't1_0', false);
    playbackEchoLeaseModel.peMicFrame('echo_risk', 't2_0', true);
    playbackEchoLeaseModel.peRecvPlaybackPause(true);
    playbackEchoLeaseModel.peRecvPlaybackPause(false);
    playbackEchoLeaseModel.peMicFrame('active', 't2_0', true);
    playbackEchoLeaseModel.peRecvAudioReset();
    playbackEchoLeaseModel.peMicFrame('active', 't2_0', false);
    playbackEchoLeaseModel.peClientInterrupt();
    playbackEchoLeaseModel.peMicFrame('active', 't1_0', false);
    playbackEchoLeaseModel.peAdvanceVadHeartbeat();
    playbackEchoLeaseModel.peFinishPlayback('t1_0');
    playbackEchoLeaseModel.peRecvSessionEnded();
    playbackEchoLeaseModel.peStartNextSessionOnSameConn();
    playbackEchoLeaseModel.peDisconnectOrRetire('closing_pred');
    playbackEchoLeaseModel.peConnectAndStartSession(false);
    playbackEchoLeaseModel.peRecvPlaybackPause(true);
    playbackEchoLeaseModel.peDisconnectOrRetire('retire');
    assertPlaybackEchoLeaseInvariants();
    expect(playbackEchoLeaseModel.playbackEchoLeaseSnapshot().peEchoRiskLease).toBe('none');

    const makeFrame = (): MicrophoneAudioFrame => ({
      chunksSent: 1,
      samples: 256,
      level: 0.4,
      float32: Float32Array.from({ length: 256 }, (_, i) => Math.sin(i * 0.25) * 0.4),
      pcm16: new ArrayBuffer(512),
      capturedAtPerformanceMs: 0,
      mode: 'live',
    });
    const echoSamples = Float32Array.from({ length: 512 }, (_, i) => Math.cos(i * 0.13) * 0.2);

    const bindPauseClient = async (leaseGen: number) => {
      const c = new VoiceGatewayClient({
        url: 'ws://127.0.0.1:28780',
        clientId: `tla-pe-${leaseGen}`,
        agent: 'operator',
        ownerStore: { load: () => null, save: () => {} },
        helloTimeoutMs: 0,
        livenessProbeIdleMs: 0,
        playbackPause: true,
      });
      registerHarnessClient(c);
      c.connect();
      const ws = harnessSockets().at(-1)!;
      ws.onopen?.();
      ws.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true, features: ['presence', 'playback_pause'] });
      await flushMicrotasks();
      ws.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: leaseGen }));
      await flushMicrotasks();
      ws.receive(SESSION_FRAME);
      await flushMicrotasks();
      return { c, ws };
    };

    // 2a. Regression: playback_pause { paused } closes active observedEchoRiskLease, clears observedPlaybackReference,
    // and resets MicrophoneVadHintDetector so resume emits a fresh valid VAD hint immediately (even within 250ms).
    const { c: pClient, ws: pWs } = await bindPauseClient(1);
    const frame = makeFrame();
    expect(pClient.sendMicrophoneAudioFrame(frame, {
      turnId: 't1',
      playbackId: '0',
      active: false,
      echoRisk: true,
      calibrated: false,
      samples: echoSamples,
    }, 1000)).toBe(true);
    const beforePauseLen = pWs.sent.length;
    pWs.receive({ type: 'playback_pause', state: 'paused', reason: 'dictation_hold' });
    await flushMicrotasks();
    // Paused MUST close the stale echo-risk lease immediately even with no subsequent mic frames.
    expect(pWs.sent.slice(beforePauseLen).filter((f) => f.type === 'audio_echo_risk_observed')).toEqual([
      { type: 'audio_echo_risk_observed', turn_id: 't1', playback_id: '0', active: false },
    ]);
    pWs.receive({ type: 'playback_pause', state: 'resumed', reason: 'dictation_hold', paused_ms: 50 });
    await flushMicrotasks();
    const beforeResumeFrame = pWs.sent.length;
    // Only 50ms later (< 250ms heartbeat): resumed uncalibrated playback MUST re-report reference AND emit a valid VAD hint.
    expect(pClient.sendMicrophoneAudioFrame(frame, {
      turnId: 't1',
      playbackId: '0',
      active: false,
      echoRisk: true,
      calibrated: false,
      samples: echoSamples,
    }, 1050)).toBe(true);
    const afterResume = pWs.sent.slice(beforeResumeFrame);
    expect(afterResume.some((f) => f.type === 'audio_playback_reference_observed')).toBe(true);
    expect(afterResume.some((f) => f.type === 'vad_hint')).toBe(true);

    // 2b. Regression: switching echo-risk lease directly from t1 to t2 closes t1 before opening t2,
    // and audio_reset + interrupt() close stale echo-risk leases and clear VAD without suppressing post-reset hints.
    const beforeSwitch = pWs.sent.length;
    expect(pClient.sendMicrophoneAudioFrame(frame, {
      turnId: 't2',
      playbackId: '0',
      active: false,
      echoRisk: true,
      samples: echoSamples,
    }, 1060)).toBe(true);
    expect(pWs.sent.slice(beforeSwitch).filter((f) => f.type === 'audio_echo_risk_observed')).toEqual([
      { type: 'audio_echo_risk_observed', turn_id: 't1', playback_id: '0', active: false },
      { type: 'audio_echo_risk_observed', turn_id: 't2', playback_id: '0', active: true },
    ]);
    const beforeReset = pWs.sent.length;
    pWs.receive({ type: 'audio_reset', reason: 'barge_in' });
    await flushMicrotasks();
    expect(pWs.sent.slice(beforeReset).filter((f) => f.type === 'audio_echo_risk_observed')).toEqual([
      { type: 'audio_echo_risk_observed', turn_id: 't2', playback_id: '0', active: false },
    ]);
    // Post-reset active frame within 250ms still emits a fresh VAD hint!
    const beforePostResetFrame = pWs.sent.length;
    expect(pClient.sendMicrophoneAudioFrame(frame, {
      turnId: 't2',
      playbackId: '0',
      active: true,
      samples: echoSamples,
    }, 1080)).toBe(true);
    expect(pWs.sent.slice(beforePostResetFrame).some((f) => f.type === 'vad_hint')).toBe(true);

    // 2c. Regression: reportAudioPlaybackObserved(t2, true) closes a prior t1 echo-risk lease,
    // and interrupt() closes echo-risk + clears speaking VAD hint before sending interrupt.
    expect(pClient.sendMicrophoneAudioFrame(frame, {
      turnId: 't1',
      playbackId: '0',
      active: false,
      echoRisk: true,
      samples: echoSamples,
    }, 1100)).toBe(true);
    const beforeObservedStart = pWs.sent.length;
    expect(pClient.reportAudioPlaybackObserved({ turnId: 't2', playbackId: '0' }, true)).toBe(true);
    expect(pWs.sent.slice(beforeObservedStart).filter((f) => f.type === 'audio_echo_risk_observed')).toEqual([
      { type: 'audio_echo_risk_observed', turn_id: 't1', playback_id: '0', active: false },
    ]);
    expect(pClient.sendMicrophoneAudioFrame(frame, {
      turnId: 't2',
      playbackId: '0',
      active: false,
      echoRisk: true,
      samples: echoSamples,
    }, 1120)).toBe(true);
    const beforeInterrupt = pWs.sent.length;
    pClient.interrupt();
    const afterInterrupt = pWs.sent.slice(beforeInterrupt);
    expect(afterInterrupt.filter((f) => f.type === 'audio_echo_risk_observed')).toEqual([
      { type: 'audio_echo_risk_observed', turn_id: 't2', playback_id: '0', active: false },
    ]);
    expect(afterInterrupt.at(-1)).toEqual({ type: 'interrupt' });

    // 2d. Regression: session_ended clears finishedPlaybackKey, observedPlaybackLease, observedEchoRiskLease,
    // observedPlaybackReference, and VAD state so a successor session on the SAME socket has zero leaks.
    expect(pClient.sendMicrophoneAudioFrame(frame, {
      turnId: 't1',
      playbackId: '0',
      active: false,
      echoRisk: true,
      calibrated: false,
      samples: echoSamples,
    }, 1200)).toBe(true);
    expect(pClient.finishAudioPlayback('t1', '0')).toBe(true);
    pWs.receive({ type: 'session_ended' });
    await flushMicrotasks();
    pWs.receive({ ...SESSION_FRAME, session_id: 'sess-tla-next' });
    await flushMicrotasks();
    const beforeS2Silent = pWs.sent.length;
    expect(pClient.sendMicrophoneAudioFrame(frame, {
      turnId: null,
      playbackId: null,
      active: false,
      samples: new Float32Array(),
    }, 1220)).toBe(true);
    // Zero stale active:false echo/playback/vad_hint frames leaked into the new session!
    expect(pWs.sent.slice(beforeS2Silent)).toEqual([]);
    // Same (t1, 0) finish is accepted in the new session because finishedPlaybackKey was cleared on session_ended!
    expect(pClient.finishAudioPlayback('t1', '0')).toBe(true);

    // 2e. Regression: retireGatewayConnection (protocol error) clears playback/echo/VAD state cleanly.
    expect(pClient.sendMicrophoneAudioFrame(frame, {
      turnId: 't1',
      playbackId: '0',
      active: false,
      echoRisk: true,
      samples: echoSamples,
    }, 1300)).toBe(true);
    // Trigger retireGatewayConnection via invalid interaction phase.
    pWs.receive({ type: 'phase', phase: 'not_a_real_phase' });
    await flushMicrotasks();
    expect(pWs.closed).toBe(true);
    pClient.connect();
    const pWs2 = harnessSockets().at(-1)!;
    expect(pWs2).not.toBe(pWs);
    pWs2.onopen?.();
    pWs2.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true, features: ['presence', 'playback_pause'] });
    await flushMicrotasks();
    pWs2.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 2 }));
    await flushMicrotasks();
    pWs2.receive({ ...SESSION_FRAME, session_id: 'sess-after-retire' });
    await flushMicrotasks();
    const beforeAfterRetire = pWs2.sent.length;
    expect(pClient.sendMicrophoneAudioFrame(frame, {
      turnId: null,
      playbackId: null,
      active: false,
      samples: new Float32Array(),
    }, 1400)).toBe(true);
    expect(pWs2.sent.slice(beforeAfterRetire)).toEqual([]);
  });

  test('sendBrowserDictation queues during await askReplyBack (before start_session) and survives throwing ws.send on flush', async () => {
    let savedOwner: ClientOwnerReceipt | null = null;
    let releaseResume: (() => void) | null = null;
    const resumeGate = new Promise<void>((resolve) => { releaseResume = resolve; });
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'tla-bd-pre-start',
      agent: 'operator',
      ownerStore: { load: () => savedOwner, save: (_u, r) => { savedOwner = { ...r }; } },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
      resumeReplies: true,
    });
    registerHarnessClient(client);
    let queuedDuringResume: string | null = null;
    client.onEvent(async (ev) => {
      if (ev.type === 'playback_resume' && ev.state === 'started') {
        // Before start_session is sent, dictation MUST queue instead of sending out-of-order.
        queuedDuringResume = client.sendBrowserDictation('during resume');
        await resumeGate;
      }
    });
    // Bind socket 1 and seed an incomplete reply cursor so socket 2 enters await askReplyBack().
    client.connect();
    const s1 = harnessSockets()[0]!;
    s1.onopen?.();
    s1.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true, features: ['presence', 'resume_playback'] });
    await flushMicrotasks();
    s1.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 1 }));
    await flushMicrotasks();
    s1.receive(SESSION_FRAME);
    await flushMicrotasks();
    s1.receive({ type: 'audio_chunk', turn_id: 't-r', index: '0', byte_len: 4, sample_rate_hz: 24_000, channels: 1 });
    s1.receiveBinary(new Uint8Array(4));
    await flushMicrotasks();
    client.disconnect();

    // Socket 2: enters await askReplyBack(); ws.send will throw on text_utterance during session_started flush!
    client.connect();
    const s2 = harnessSockets()[1]!;
    const origSend = s2.send.bind(s2);
    s2.send = (data: string | ArrayBuffer) => {
      if (typeof data === 'string' && data.includes('"stt_source":"browser"')) throw new Error('send failed');
      origSend(data);
    };
    s2.onopen?.();
    s2.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true, features: ['presence', 'resume_playback'] });
    await flushMicrotasks();
    s2.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 2 }));
    await flushMicrotasks();
    expect(queuedDuringResume).toBe('queued');
    expect(s2.sent.some((f) => f.type === 'start_session')).toBe(false);
    expect(s2.sent.some((f) => f.type === 'text_utterance')).toBe(false);
    releaseResume!();
    await flushTick();
    // After start_session, before session_started, a second dictation queues behind the first in FIFO order.
    expect(s2.sent.some((f) => f.type === 'start_session')).toBe(true);
    expect(client.sendBrowserDictation('before bound')).toBe('queued');
    // session_started triggers flush, ws.send throws -> lines MUST remain queued (0 silent drops!).
    s2.receive(SESSION_FRAME);
    await flushMicrotasks();
    expect(s2.sent.some((f) => f.type === 'text_utterance')).toBe(false);

    // Reconnect on socket 3: retained lines flush cleanly in exact FIFO order!
    client.disconnect();
    client.connect();
    const s3 = harnessSockets()[2]!;
    s3.onopen?.();
    s3.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true, features: ['presence', 'resume_playback'] });
    await flushMicrotasks();
    s3.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 3 }));
    await flushMicrotasks();
    s3.receive({ ...SESSION_FRAME, session_id: 'sess-tla-3' });
    await flushMicrotasks();
    expect(s3.sent.filter((f) => f.type === 'text_utterance')).toEqual([
      { type: 'text_utterance', text: 'during resume before bound', stt_source: 'browser' },
    ]);
  });

  test('microphonePcmStreamerLifecycle.tla.ts and playbackReferenceWindow.tla.ts offline model parity', () => {
    assertMicrophonePcmLifecycleInvariants();
    microphonePcmLifecycleModel.mpStart();
    microphonePcmLifecycleModel.mpGumResolve(false);
    microphonePcmLifecycleModel.mpResumeResolve(false, false);
    microphonePcmLifecycleModel.mpAddModuleAndConnect(false, true, 'stop_and_start');
    microphonePcmLifecycleModel.mpRetireSettle(true, true);
    microphonePcmLifecycleModel.mpStart();
    microphonePcmLifecycleModel.mpGumResolve(true);
    microphonePcmLifecycleModel.mpStart();
    microphonePcmLifecycleModel.mpGumResolve(false);
    microphonePcmLifecycleModel.mpTrackEndsDuringStartup();
    microphonePcmLifecycleModel.mpResumeResolve(false, false);
    microphonePcmLifecycleModel.mpStart();
    microphonePcmLifecycleModel.mpGumResolve(false);
    microphonePcmLifecycleModel.mpResumeResolve(false, false);
    microphonePcmLifecycleModel.mpAddModuleAndConnect(false, false, 'none');
    microphonePcmLifecycleModel.mpWorkletMessage(true, 'none');
    microphonePcmLifecycleModel.mpWorkletMessage(true, 'fault_status');
    microphonePcmLifecycleModel.mpStaleCallbackFires();
    microphonePcmLifecycleModel.mpStart();
    microphonePcmLifecycleModel.mpSupersedeInFlightStart();
    microphonePcmLifecycleModel.mpGumResolve(false);
    microphonePcmLifecycleModel.mpStart();
    microphonePcmLifecycleModel.mpGumResolve(false);
    microphonePcmLifecycleModel.mpResumeResolve(false, false);
    microphonePcmLifecycleModel.mpAddModuleAndConnect(false, false, 'none');
    microphonePcmLifecycleModel.mpTrackEndedWhileListening(true);
    microphonePcmLifecycleModel.mpStop(false);
    assertMicrophonePcmLifecycleInvariants();
    expect(microphonePcmLifecycleModel.microphonePcmLifecycleSnapshot().mpListening).toBe(false);

    assertPlaybackReferenceWindowInvariants();
    playbackReferenceWindowModel.prGetPlaybackReference('invalid_timing');
    playbackReferenceWindowModel.prCreateContext();
    playbackReferenceWindowModel.prRecordPlayback(true, true);
    playbackReferenceWindowModel.prPause();
    playbackReferenceWindowModel.prGetPlaybackReference('invalid_timing');
    playbackReferenceWindowModel.prResume();
    playbackReferenceWindowModel.prGetPlaybackReference('valid_future_in_window');
    playbackReferenceWindowModel.prStopScheduled();
    playbackReferenceWindowModel.prAdvanceClockPastExpiry();
    playbackReferenceWindowModel.prGetPlaybackReference('clock_displaced');
    playbackReferenceWindowModel.prRetireContext();
    assertPlaybackReferenceWindowInvariants();
    expect(playbackReferenceWindowModel.playbackReferenceWindowSnapshot().prCtxPresent).toBe(false);
  });

  test('streamingOutputContextLifecycle.tla.ts parity and regressions: serialized suspend/resume prevents double-resume, stale resume emit, late resume leak, interrupted-pause race, and re-entrant debug/segment traps', async () => {
    // 1. Offline TLA-ts model coverage: every exported action & invariant.
    assertStreamingOutputLifecycleInvariants();
    streamingOutputLifecycleModel.soBeginEnsureContext(true);
    streamingOutputLifecycleModel.soPause('none');
    streamingOutputLifecycleModel.soSyncSettle(false, false);
    streamingOutputLifecycleModel.soLateResumeResolves();
    streamingOutputLifecycleModel.soSyncSettle(true, false);
    streamingOutputLifecycleModel.soCompleteEnsureReconcile();
    streamingOutputLifecycleModel.soResume(true, 'none');
    streamingOutputLifecycleModel.soSyncSettle(true, false);
    streamingOutputLifecycleModel.soCompletePendingResume('none');
    streamingOutputLifecycleModel.soAudibleArmFire(true);
    streamingOutputLifecycleModel.soStallRebuild(true);
    streamingOutputLifecycleModel.soBeginEnsureContext(false);
    streamingOutputLifecycleModel.soRetireWaitComplete(false, true, false);
    streamingOutputLifecycleModel.soRetireWaitComplete(false, false, false);
    streamingOutputLifecycleModel.soEngineInterruptOrClose(false);
    streamingOutputLifecycleModel.soBeginEnsureContext(false);
    streamingOutputLifecycleModel.soPause('none');
    streamingOutputLifecycleModel.soStop();
    streamingOutputLifecycleModel.soSyncSettle(true, false);
    streamingOutputLifecycleModel.soSyncSettle(true, false);
    streamingOutputLifecycleModel.soUnlock(false);
    streamingOutputLifecycleModel.soResetOutput(false);
    assertStreamingOutputLifecycleInvariants();
    expect(streamingOutputLifecycleModel.streamingOutputContextSnapshot().soCtxId).toBe(0);

    // 2. Real StreamingAudioPlayer regressions.
    const origAudioContext = Object.getOwnPropertyDescriptor(globalThis, 'AudioContext');
    try {
      const pcm = btoa(String.fromCharCode(...new Uint8Array(4800)));
      let suspendGate: Promise<void> | null = null;
      let resumeGate: Promise<void> | null = null;
      let nextInitialState: 'running' | 'suspended' = 'running';
      const built: LifecycleCtx[] = [];
      class LifecycleCtx {
        state: 'running' | 'suspended' | 'interrupted' | 'closed' = nextInitialState;
        currentTime = 0;
        sampleRate = 24_000;
        destination = {};
        suspendCalls = 0;
        resumeCalls = 0;
        constructor() { built.push(this); }
        createAnalyser() {
          return { fftSize: 0, smoothingTimeConstant: 0, frequencyBinCount: 0, connect() {}, getByteTimeDomainData() {} };
        }
        createBuffer(_ch: number, len: number, sr: number) {
          const buf = new Float32Array(len);
          return { duration: len / sr, sampleRate: sr, length: len, getChannelData: () => buf };
        }
        createBufferSource() {
          const src: { onended: (() => void) | null; connect(): void; start(): void; stop(): void } = {
            onended: null, connect() {}, start() {}, stop() { this.onended?.(); },
          };
          return src;
        }
        async suspend() {
          this.suspendCalls += 1;
          if (suspendGate) await suspendGate;
          if (this.state === 'running') this.state = 'suspended';
        }
        async resume() {
          this.resumeCalls += 1;
          if (resumeGate) await resumeGate;
          if (this.state !== 'closed') this.state = 'running';
        }
        async close() { this.state = 'closed'; }
      }
      Object.defineProperty(globalThis, 'AudioContext', { configurable: true, value: LifecycleCtx });

      // 2a. pause() -> immediate resume() while ctx.suspend() is in flight: ZERO double-resume, single playback_resumed.
      const debugA: string[] = [];
      const playerA = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
      playerA.onDebug = (ev) => debugA.push(ev);
      await playerA.enqueuePcm16(pcm, 24_000, 't-a', '0');
      let releaseSuspend!: () => void;
      suspendGate = new Promise<void>((resolve) => { releaseSuspend = resolve; });
      const p1 = playerA.pause('dictation_hold');
      await flushMicrotasks();
      const r1 = playerA.resume('dictation_hold');
      await flushMicrotasks();
      releaseSuspend();
      suspendGate = null;
      await Promise.all([p1, r1]);
      expect(built[0]!.suspendCalls).toBe(1);
      expect(built[0]!.resumeCalls).toBe(1);
      expect(built[0]!.state).toBe('running');
      expect(debugA.filter((e) => e === 'playback_resumed')).toHaveLength(1);

      // 2b. resume1 -> pause2 -> resume2 while ctx.resume() is in flight: pauseEpoch fences stale resume1 (single playback_resumed).
      debugA.length = 0;
      await playerA.pause('dictation_hold');
      let releaseResume!: () => void;
      resumeGate = new Promise<void>((resolve) => { releaseResume = resolve; });
      const rFirst = playerA.resume('first');
      await flushMicrotasks();
      const pSecond = playerA.pause('second');
      await flushMicrotasks();
      const rSecond = playerA.resume('second');
      await flushMicrotasks();
      releaseResume();
      resumeGate = null;
      await Promise.all([rFirst, pSecond, rSecond]);
      expect(built[0]!.state).toBe('running');
      expect(debugA.filter((e) => e === 'playback_resumed')).toHaveLength(1);

      // 2c. Late-resolving ctx.resume() after resumeTimeoutMs while paused re-suspends instead of running while paused.
      await playerA.pause('dictation_hold');
      const shortPlayer = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0, resumeTimeoutMs: 5 });
      nextInitialState = 'suspended';
      let releaseLate!: () => void;
      resumeGate = new Promise<void>((resolve) => { releaseLate = resolve; });
      const enqLate = shortPlayer.enqueuePcm16(pcm, 24_000, 't-late', '0');
      const lateCtxIndex = built.length;
      await enqLate;
      const lateCtx = built[lateCtxIndex]!;
      expect(lateCtx.state).toBe('suspended');
      await shortPlayer.pause('dictation_hold');
      releaseLate();
      resumeGate = null;
      await flushMicrotasks();
      expect(shortPlayer.paused).toBe(true);
      expect(lateCtx.state).toBe('suspended');
      shortPlayer.close();

      // 2d. Interrupted ctx resumed while paused + stop() cancels ensureContext(): ctx still reconciles to suspended.
      nextInitialState = 'running';
      const intPlayer = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
      await intPlayer.enqueuePcm16(pcm, 24_000, 't-int', '0');
      const intCtx = built.at(-1)!;
      intCtx.state = 'interrupted';
      await intPlayer.pause('dictation_hold');
      let releaseInt!: () => void;
      resumeGate = new Promise<void>((resolve) => { releaseInt = resolve; });
      const intEnq = intPlayer.enqueuePcm16(pcm, 24_000, 't-int-2', '0');
      await flushMicrotasks();
      intPlayer.stop();
      releaseInt();
      resumeGate = null;
      await intEnq;
      await flushMicrotasks();
      expect(intPlayer.paused).toBe(true);
      expect(intCtx.state).toBe('suspended');
      intPlayer.close();

      // 2e. Re-entrant onDebug('playback_paused' -> resume, 'playback_resumed' -> pause) and onPlaybackSegments -> resetOutput.
      const timers: Array<{ delayMs: number; cancelled: boolean }> = [];
      const byHandle = new Map<unknown, { delayMs: number; cancelled: boolean }>();
      const reentrantPlayer = new StreamingAudioPlayer({
        pcmLookaheadSeconds: 0.3,
        scheduleAudible: (_cb, delayMs) => {
          const entry = { delayMs, cancelled: false };
          timers.push(entry);
          const h = globalThis.setTimeout(() => {}, 60_000);
          globalThis.clearTimeout(h);
          byHandle.set(h, entry);
          return h;
        },
        cancelScheduledAudible: (h) => {
          const entry = byHandle.get(h);
          if (entry) entry.cancelled = true;
        },
      });
      let resetOnSegOnce = true;
      reentrantPlayer.onPlaybackSegments = () => {
        if (resetOnSegOnce) {
          resetOnSegOnce = false;
          reentrantPlayer.resetOutput('reentrant_segment');
        }
      };
      // Must NOT throw TypeError when onPlaybackSegments calls resetOutput() on first context creation.
      await expect(reentrantPlayer.enqueuePcm16(pcm, 24_000, 't-re', '0')).resolves.toBeUndefined();
      await reentrantPlayer.enqueuePcm16(pcm, 24_000, 't-re-2', '0');
      const reCtx = built.at(-1)!;
      let mode: 'resume_on_pause' | 'pause_on_resume' | 'none' = 'resume_on_pause';
      reentrantPlayer.onDebug = (ev) => {
        if (ev === 'playback_paused' && mode === 'resume_on_pause') {
          mode = 'none';
          void reentrantPlayer.resume('reentrant');
        } else if (ev === 'playback_resumed' && mode === 'pause_on_resume') {
          mode = 'none';
          void reentrantPlayer.pause('reentrant');
        }
      };
      await reentrantPlayer.pause('dictation_hold');
      await flushMicrotasks();
      expect(reentrantPlayer.paused).toBe(false);
      expect(reCtx.suspendCalls).toBe(0);

      await reentrantPlayer.pause('dictation_hold');
      mode = 'pause_on_resume';
      await reentrantPlayer.resume('dictation_hold');
      await flushMicrotasks();
      expect(reentrantPlayer.paused).toBe(true);
      // Only the backstop timer may be live while paused; audibleArm/clockWatch must NOT be armed!
      const liveNonBackstop = timers.filter((t) => !t.cancelled && t.delayMs !== StreamingAudioPlayer.pauseBackstopMs);
      expect(liveNonBackstop).toEqual([]);
      reentrantPlayer.close();
      playerA.close();
    } finally {
      if (origAudioContext) Object.defineProperty(globalThis, 'AudioContext', origAudioContext);
      else Reflect.deleteProperty(globalThis, 'AudioContext');
    }
  });

  test('turn-producing controls (sendUtterance, sendCapture, sendClientStt, speakText) are blocked during await askReplyBack and handle throwing ws.send cleanly', async () => {
    let savedOwner: ClientOwnerReceipt | null = null;
    let releaseResume: (() => void) | null = null;
    const resumeGate = new Promise<void>((resolve) => { releaseResume = resolve; });
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'tla-turn-controls',
      agent: 'operator',
      ownerStore: { load: () => savedOwner, save: (_u, r) => { savedOwner = { ...r }; } },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
      resumeReplies: true,
    });
    registerHarnessClient(client);
    const capture = {
      manifest: {
        version: 1 as const,
        id: 'cap-tla-1',
        created_at_ms: 1,
        duration_ms: 0,
        target: { mode: 'region' as const },
        keyframes: [],
        marks: [],
        transcript: [],
        note: 'check',
      },
      images: [],
    };

    const duringResumeResults: Array<boolean | string> = [];
    client.onEvent(async (ev) => {
      if (ev.type === 'playback_resume' && ev.state === 'started') {
        duringResumeResults.push(
          client.sendUtterance('u-blocked'),
          client.sendCapture('c-blocked', capture),
          client.sendClientStt('s-blocked'),
          client.speakText('p-blocked'),
        );
        await resumeGate;
      }
    });

    const features = ['presence', 'resume_playback', 'capture_attachment', 'client_speech_slots'];
    client.connect();
    const s1 = harnessSockets()[0]!;
    s1.onopen?.();
    s1.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true, features });
    await flushMicrotasks();
    s1.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 1 }));
    await flushMicrotasks();
    s1.receive(SESSION_FRAME);
    await flushMicrotasks();
    s1.receive({ type: 'audio_chunk', turn_id: 't-turn-ctrl', index: '0', byte_len: 4, sample_rate_hz: 24_000, channels: 1 });
    s1.receiveBinary(new Uint8Array(4));
    await flushMicrotasks();
    client.disconnect();

    // Socket 2: enters await askReplyBack() before start_session.
    client.connect();
    const s2 = harnessSockets()[1]!;
    s2.onopen?.();
    s2.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true, features });
    await flushMicrotasks();
    s2.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 2 }));
    await flushMicrotasks();

    // All four turn-producing controls MUST be refused before start_session is sent.
    expect(duringResumeResults).toEqual([false, 'not_connected', false, false]);
    expect(s2.sent.filter((f) => f.type === 'text_utterance' || f.type === 'client_stt' || f.type === 'speak')).toEqual([]);
    expect(s2.sent.some((f) => f.type === 'start_session')).toBe(false);

    releaseResume!();
    await flushTick();
    expect(s2.sent.some((f) => f.type === 'start_session')).toBe(true);

    // Throwing ws.send MUST return false / 'not_connected' instead of throwing or falsely returning true.
    let failSend = true;
    const origSend = s2.send.bind(s2);
    s2.send = (data: string | ArrayBuffer) => {
      if (failSend) throw new Error('transport write failed');
      origSend(data);
    };
    expect(client.sendUtterance('u-throw')).toBe(false);
    expect(client.sendCapture('c-throw', capture)).toBe('not_connected');
    expect(client.sendClientStt('s-throw')).toBe(false);
    expect(client.speakText('p-throw')).toBe(false);

    // Once transport recovers, all four succeed cleanly.
    failSend = false;
    expect(client.sendUtterance('u-ok')).toBe(true);
    expect(client.sendCapture('c-ok', capture)).toBe('sent');
    expect(client.sendClientStt('s-ok')).toBe(true);
    expect(client.speakText('p-ok')).toBe(true);
    expect(s2.sent.filter((f) => f.type === 'text_utterance' || f.type === 'client_stt' || f.type === 'speak').map((f) => f.type)).toEqual([
      'text_utterance',
      'text_utterance',
      'client_stt',
      'speak',
    ]);
  });

  test('remaining session-scoped controls (startRead, readingControl, invokeTool, tapChip, sendAudioPcm16, sendVadHint) are blocked during await askReplyBack and handle throwing ws.send cleanly', async () => {
    let savedOwner: ClientOwnerReceipt | null = null;
    let releaseResume: (() => void) | null = null;
    const resumeGate = new Promise<void>((resolve) => { releaseResume = resolve; });
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'tla-session-controls',
      agent: 'operator',
      ownerStore: { load: () => savedOwner, save: (_u, r) => { savedOwner = { ...r }; } },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
      resumeReplies: true,
      chipTap: true,
    });
    registerHarnessClient(client);

    const pcm = new ArrayBuffer(64);
    const duringResumeResults: boolean[] = [];
    client.onEvent(async (ev) => {
      if (ev.type === 'playback_resume' && ev.state === 'started') {
        duringResumeResults.push(
          client.startRead({ text: 'blocked read', requestId: 'sr-1' }),
          client.readingControl('pause', 'rc-1'),
          client.invokeTool('pi_recall_window', { from: '00:00' }, 'it-1'),
          client.tapChip(1, 'run_as_turn'),
          client.sendAudioPcm16(pcm),
          client.sendVadHint(true, 0.9),
        );
        await resumeGate;
      }
    });

    const features = ['presence', 'resume_playback', 'chips', 'chip_tap'];
    client.connect();
    const s1 = harnessSockets()[0]!;
    s1.onopen?.();
    s1.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true, features });
    await flushMicrotasks();
    s1.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 1 }));
    await flushMicrotasks();
    s1.receive(SESSION_FRAME);
    await flushMicrotasks();
    s1.receive({ type: 'audio_chunk', turn_id: 't-sess-ctrl', index: '0', byte_len: 4, sample_rate_hz: 24_000, channels: 1 });
    s1.receiveBinary(new Uint8Array(4));
    await flushMicrotasks();
    client.disconnect();

    // Socket 2: enters await askReplyBack() before start_session.
    client.connect();
    const s2 = harnessSockets()[1]!;
    let binarySent = 0;
    const origSend = s2.send.bind(s2);
    let failSend = false;
    s2.send = (data: string | ArrayBuffer) => {
      if (failSend) throw new Error('transport write failed');
      if (typeof data !== 'string') binarySent += 1;
      origSend(data);
    };
    s2.onopen?.();
    s2.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true, features });
    await flushMicrotasks();
    s2.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 2 }));
    await flushMicrotasks();

    // All six session-scoped controls MUST be refused before start_session is sent.
    expect(duringResumeResults).toEqual([false, false, false, false, false, false]);
    const gatedTypes = new Set(['start_read', 'reading_control', 'invoke_tool', 'chip_tap', 'vad_hint']);
    expect(s2.sent.filter((f) => gatedTypes.has(String(f.type)))).toEqual([]);
    expect(binarySent).toBe(0);
    expect(s2.sent.some((f) => f.type === 'start_session')).toBe(false);

    releaseResume!();
    await flushTick();
    expect(s2.sent.some((f) => f.type === 'start_session')).toBe(true);
    s2.receive(SESSION_FRAME);
    await flushMicrotasks();

    // Throwing ws.send MUST return false for every control and binary PCM16 without throwing.
    failSend = true;
    expect(client.startRead({ text: 'throw read', requestId: 'sr-2' })).toBe(false);
    expect(client.readingControl('pause', 'rc-2')).toBe(false);
    expect(client.invokeTool('pi_recall_window', { from: '00:00' }, 'it-2')).toBe(false);
    expect(client.tapChip(2, 'run_as_turn')).toBe(false);
    expect(client.sendAudioPcm16(pcm)).toBe(false);
    expect(client.sendVadHint(true, 0.8)).toBe(false);
    expect(binarySent).toBe(0);

    // Once transport recovers, all six succeed cleanly.
    failSend = false;
    expect(client.startRead({ text: 'ok read', requestId: 'sr-3' })).toBe(true);
    expect(client.readingControl('where', 'rc-3')).toBe(true);
    expect(client.invokeTool('pi_recall_window', { from: '00:00' }, 'it-3')).toBe(true);
    expect(client.tapChip(3, 'run_as_turn')).toBe(true);
    expect(client.sendAudioPcm16(pcm)).toBe(true);
    expect(client.sendVadHint(true, 0.7)).toBe(true);
    expect(binarySent).toBe(1);
    expect(s2.sent.filter((f) => gatedTypes.has(String(f.type))).map((f) => f.type)).toEqual([
      'start_read',
      'reading_control',
      'invoke_tool',
      'chip_tap',
      'vad_hint',
    ]);
  });

  test('streamingPlaybackBackpressure.tla.ts model parity and regressions: throwing source.start rollback, waiter wake on pause/stall, single onStopped on re-entrant stop, and oversized WAV gen fence', async () => {
    // 1. Offline TLA-ts model coverage: exercise every action & invariant.
    streamingBackpressureModel.bpEnqueue('pcm', 1, false);
    streamingBackpressureModel.bpEnqueue('pcm', 1, false);
    streamingBackpressureModel.bpEnqueue('pcm', 1, false);
    assertStreamingBackpressureInvariants();
    expect(streamingBackpressureModel.streamingPlaybackBackpressureSnapshot().bpWaiters).toBe(1);

    streamingBackpressureModel.bpPause();
    assertStreamingBackpressureInvariants();
    expect(streamingBackpressureModel.streamingPlaybackBackpressureSnapshot().bpWaiters).toBe(0);
    streamingBackpressureModel.bpCapWakeAndCheck(false, 'none', 'none');
    streamingBackpressureModel.bpResume();
    streamingBackpressureModel.bpClockTick();
    streamingBackpressureModel.bpSourceEnded('none');
    streamingBackpressureModel.bpSourceEnded('stop_in_debug');
    streamingBackpressureModel.bpStaleOpSettles();
    assertStreamingBackpressureInvariants();

    streamingBackpressureModel.bpEnqueue('wav', 2, true);
    streamingBackpressureModel.bpDecodeWavComplete(true, false);
    streamingBackpressureModel.bpStaleOpSettles();
    streamingBackpressureModel.bpEnqueue('pcm', 2, false);
    streamingBackpressureModel.bpEnqueue('pcm', 2, false);
    streamingBackpressureModel.bpEnqueue('pcm', 2, false);
    streamingBackpressureModel.bpStallRebuild();
    streamingBackpressureModel.bpCapWakeAndCheck(true, 'none', 'none');
    streamingBackpressureModel.bpEnqueue('pcm', 2, false);
    streamingBackpressureModel.bpStop();
    streamingBackpressureModel.bpStaleOpSettles();
    streamingBackpressureModel.bpEnqueue('pcm', 2, false);
    streamingBackpressureModel.bpSourceEnded('stop_in_finished');
    streamingBackpressureModel.bpResetOutput();
    assertStreamingBackpressureInvariants();
    expect(streamingBackpressureModel.streamingPlaybackBackpressureSnapshot().bpScheduled).toBe(0);

    // 2. Real StreamingAudioPlayer regressions.
    const origAudioContext = Object.getOwnPropertyDescriptor(globalThis, 'AudioContext');
    try {
      const pcm = btoa(String.fromCharCode(...new Uint8Array(24_000))); // 0.5s at 24 kHz mono
      let throwNextStart = false;
      let asyncStopOnended = false;
      const built: BpCtx[] = [];
      type BpSource = { onended: (() => void) | null; connect(): void; start(): void; stop(): void };
      class BpCtx {
        state: 'running' | 'suspended' | 'closed' = 'running';
        currentTime = 0;
        sampleRate = 24_000;
        destination = {};
        sources: BpSource[] = [];
        constructor() { built.push(this); }
        createAnalyser() {
          return { fftSize: 0, smoothingTimeConstant: 0, frequencyBinCount: 0, connect() {}, getByteTimeDomainData() {} };
        }
        createBuffer(_ch: number, len: number, sr: number) {
          const buf = new Float32Array(len);
          return { duration: len / sr, sampleRate: sr, length: len, getChannelData: () => buf };
        }
        async decodeAudioData() {
          const buf = new Float32Array(24_000);
          return { duration: 1.0, sampleRate: 24_000, length: 24_000, getChannelData: () => buf };
        }
        createBufferSource() {
          const src: BpSource = {
            onended: null,
            connect() {},
            start() {
              if (throwNextStart) {
                throwNextStart = false;
                throw new DOMException('context closed', 'InvalidStateError');
              }
            },
            stop() {
              if (!asyncStopOnended) this.onended?.();
            },
          };
          this.sources.push(src);
          return src;
        }
        async suspend() { if (this.state === 'running') this.state = 'suspended'; }
        async resume() { if (this.state !== 'closed') this.state = 'running'; }
        async close() { this.state = 'closed'; }
      }
      Object.defineProperty(globalThis, 'AudioContext', { configurable: true, value: BpCtx });

      // 2a. Throwing source.start() rolls back scheduled lease cleanly (no orphaned lease blocking drain).
      const playerA = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0, maxBufferedPlaybackSeconds: 2 });
      const finishedA: string[] = [];
      let stoppedA = 0;
      playerA.onPlaybackFinished = (lease) => finishedA.push(`${lease.turnId}:${lease.playbackId}`);
      playerA.onStopped = () => { stoppedA += 1; };
      await playerA.enqueuePcm16(pcm, 24_000, 't-roll', '0');
      throwNextStart = true;
      await expect(playerA.enqueuePcm16(pcm, 24_000, 't-roll', '1')).resolves.toBeUndefined();
      // Chunk 0 ending MUST drain the player cleanly without being wedged by failed Chunk 1!
      built[0]!.sources[0]!.onended?.();
      expect(finishedA).toEqual(['t-roll:0']);
      expect(stoppedA).toBe(1);
      playerA.close();

      // 2b. pause() wakes parked playbackCapacityWaiters immediately and queues chunk onto stopped clock;
      // stall rebuild with async source.stop() also wakes parked capacity waiters cleanly.
      const waiterSize = (p: StreamingAudioPlayer) => {
        const w: unknown = Reflect.get(p, 'playbackCapacityWaiters');
        return w instanceof Set ? w.size : -1;
      };
      const playerB = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0, maxBufferedPlaybackSeconds: 0.75 });
      await playerB.enqueuePcm16(pcm, 24_000, 't-bp', '0'); // 0.5s buffered
      const parked = playerB.enqueuePcm16(pcm, 24_000, 't-bp', '1'); // 1.0s > 0.75s -> parked in waitForPlaybackCapacity
      await flushMicrotasks();
      expect(waiterSize(playerB)).toBe(1);
      await playerB.pause('dictation_hold');
      await parked;
      expect(waiterSize(playerB)).toBe(0);
      expect(built.at(-1)!.sources).toHaveLength(2);
      await playerB.resume('dictation_hold');
      asyncStopOnended = true;
      const parked2 = playerB.enqueuePcm16(pcm, 24_000, 't-bp', '2');
      await flushMicrotasks();
      expect(waiterSize(playerB)).toBe(1);
      // Simulate outputStalled -> stopScheduled + retireContext without bumping playbackGeneration.
      Reflect.apply(Reflect.get(playerB, 'outputStalled'), playerB, [{ turnId: 't-bp', playbackId: '0' }, 'mid_reply', 'suspended', 1]);
      await parked2;
      expect(waiterSize(playerB)).toBe(0);
      // Following chunk on enqueueTail rebuilds a fresh context and schedules cleanly (enqueueTail not wedged).
      await playerB.enqueuePcm16(pcm, 24_000, 't-bp', '3');
      expect(built.at(-1)!.sources).toHaveLength(1);
      asyncStopOnended = false;
      playerB.close();

      // 2c. Re-entrant stop() inside onDebug('pcm_ended') and inside onPlaybackFinished emits onStopped ONCE.
      for (const hook of ['pcm_ended', 'finished'] as const) {
        const playerC = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
        let stopCount = 0;
        const fin: string[] = [];
        playerC.onStopped = () => { stopCount += 1; };
        playerC.onPlaybackFinished = (lease) => {
          fin.push(`${lease.turnId}:${lease.playbackId}`);
          if (hook === 'finished') playerC.stop();
        };
        playerC.onDebug = (ev) => {
          if (ev === 'pcm_ended' && hook === 'pcm_ended') playerC.stop();
        };
        await playerC.enqueuePcm16(pcm, 24_000, `t-${hook}`, '0');
        built.at(-1)!.sources[0]!.onended?.();
        expect(fin).toEqual([`t-${hook}:0`]);
        expect(stopCount).toBe(1);
        expect(Reflect.get(playerC, 'drainedTurn')).toBeNull();
        playerC.close();
      }

      // 2d. Re-entrant stop() inside onDebug('wav_enqueued') prevents oversized WAV fast-path from scheduling.
      const playerD = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0, maxBufferedPlaybackSeconds: 0.5 });
      playerD.onDebug = (ev) => {
        if (ev === 'wav_enqueued') playerD.stop();
      };
      await playerD.enqueueBase64Wav(btoa('RIFF'), 't-wav-stop', '0');
      expect(built.at(-1)!.sources).toHaveLength(0);
      playerD.close();

      // 2e. Re-entrant resetOutput() inside onPlaybackSegments during scheduleBuffer never throws TypeError.
      const playerE = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
      await playerE.enqueuePcm16(pcm, 24_000, 't-seg', '0');
      let resetOnSeg = true;
      playerE.onPlaybackSegments = () => {
        if (resetOnSeg) {
          resetOnSeg = false;
          playerE.resetOutput('reentrant_schedule');
        }
      };
      await expect(playerE.enqueuePcm16(pcm, 24_000, 't-seg', '1')).resolves.toBeDefined();
      expect(Reflect.get(playerE, 'audibleArm')).toBeNull();
      playerE.close();
    } finally {
      if (origAudioContext) Object.defineProperty(globalThis, 'AudioContext', origAudioContext);
      else Reflect.deleteProperty(globalThis, 'AudioContext');
    }
  });

  test('doorVoiceTeardown.tla.ts model parity and regressions: DoorVoice pump teardown, post-close send refusal, and doorOpus WebCodecs leak guards', async () => {
    // 1. Offline TLA-ts model coverage: exercise every action & invariant.
    doorVoiceTeardownModel.dvEnqueueCtrlFrame();
    doorVoiceTeardownModel.dvEnqueueDgramFrame();
    doorVoiceTeardownModel.dvSendControl();
    doorVoiceTeardownModel.dvSendMedia();
    doorVoiceTeardownModel.dvControlFrame('valid');
    doorVoiceTeardownModel.dvDatagramFrame('reply');
    doorVoiceTeardownModel.dvOpenMicEncoder(true);
    doorVoiceTeardownModel.dvOpenReplyDecoder(true);
    doorVoiceTeardownModel.dvMicEncode(false);
    doorVoiceTeardownModel.dvMicOutput();
    doorVoiceTeardownModel.dvMicBeginFlush();
    doorVoiceTeardownModel.dvMicFinishFlush();
    doorVoiceTeardownModel.dvMicError();
    doorVoiceTeardownModel.dvMicClose();
    doorVoiceTeardownModel.dvDecDecode();
    doorVoiceTeardownModel.dvDecOutput(false);
    doorVoiceTeardownModel.dvDecBeginFlush();
    doorVoiceTeardownModel.dvDecFinishFlush();
    doorVoiceTeardownModel.dvDecError();
    doorVoiceTeardownModel.dvDecClose();
    assertDoorVoiceTeardownInvariants();

    doorVoiceTeardownModel.dvEnqueueCtrlFrame();
    doorVoiceTeardownModel.dvEnqueueDgramFrame();
    doorVoiceTeardownModel.dvCloseVoice();
    doorVoiceTeardownModel.dvCloseVoice();
    doorVoiceTeardownModel.dvSendControl();
    doorVoiceTeardownModel.dvSendMedia();
    doorVoiceTeardownModel.dvControlFrame('abort_after_close');
    doorVoiceTeardownModel.dvDatagramFrame('abort_after_close');
    doorVoiceTeardownModel.dvPeerTransportClose();
    assertDoorVoiceTeardownInvariants();
    expect(doorVoiceTeardownModel.doorVoiceTeardownSnapshot().dvTransportCloseCalls).toBe(1);

    // 2. Real DoorVoice regressions: post-close send refusal, double-close idempotency, EOF teardown, queued-frame suppression.
    const origIndexedDB = Object.getOwnPropertyDescriptor(globalThis, 'indexedDB');
    const origWebTransport = Object.getOwnPropertyDescriptor(globalThis, 'WebTransport');
    const origAudioEncoder = Object.getOwnPropertyDescriptor(globalThis, 'AudioEncoder');
    const origAudioDecoder = Object.getOwnPropertyDescriptor(globalThis, 'AudioDecoder');
    const origAudioData = Object.getOwnPropertyDescriptor(globalThis, 'AudioData');
    const origEncodedAudioChunk = Object.getOwnPropertyDescriptor(globalThis, 'EncodedAudioChunk');
    try {
      const pair = await crypto.subtle.generateKey({ name: 'Ed25519' }, false, ['sign', 'verify']);
      const pin = new Uint8Array(32).fill(0x55);
      const record: DoorRecord = {
        label: 'tla-teardown',
        pins: { gateway: new Uint8Array(32).fill(0x22), port: 28844, pins: [{ sha256: pin, notAfter: Math.floor(Date.now() / 1000) + 3600 }] },
        hosts: ['192.0.2.1'],
        rtcPort: null,
        passkey: null,
        relay: null,
      };
      const storeMap = new Map<string, unknown>([['keys', pair], ['record', record]]);
      type FakeReq = { result: unknown; onsuccess: (() => void) | null; onerror: (() => void) | null; onupgradeneeded?: (() => void) | null };
      Object.defineProperty(globalThis, 'indexedDB', {
        configurable: true,
        value: {
          open() {
            const req: FakeReq = { result: null, onsuccess: null, onerror: null, onupgradeneeded: null };
            const db = {
              close() {},
              transaction: () => ({
                objectStore: () => ({
                  get(k: string) {
                    const r: FakeReq = { result: storeMap.get(k), onsuccess: null, onerror: null };
                    queueMicrotask(() => r.onsuccess?.());
                    return r;
                  },
                }),
              }),
            };
            req.result = db;
            queueMicrotask(() => req.onsuccess?.());
            return req;
          },
        },
      });

      let controlCtrl!: ReadableStreamDefaultController<Uint8Array>;
      let dgramCtrl!: ReadableStreamDefaultController<Uint8Array>;
      let closeCalls = 0;
      let ctrlWrites = 0;
      let dgramWrites = 0;
      let resolveClosed!: () => void;
      class TeardownWT {
        readonly ready = Promise.resolve();
        readonly closed = new Promise<{ closeCode?: number; reason?: string }>((resolve) => {
          resolveClosed = () => resolve({ closeCode: 0, reason: 'done' });
        });
        readonly incomingBidirectionalStreams: ReadableStream<{ readable: ReadableStream<Uint8Array>; writable: WritableStream<Uint8Array> }>;
        readonly datagrams = {
          readable: new ReadableStream<Uint8Array>({ start: (c) => { dgramCtrl = c; } }),
          writable: new WritableStream<Uint8Array>({ write() { dgramWrites += 1; } }),
          maxDatagramSize: 1200,
        };
        constructor() {
          const challenge = new Uint8Array(65);
          challenge[0] = 1;
          challenge.fill(9, 1, 33);
          challenge.set(pin, 33);
          const verdict = new Uint8Array([1, 1, 0, 0, 0, 0, 2, 0x6f, 0x6b]);
          const knockStream = {
            readable: new ReadableStream<Uint8Array>({
              start(c) {
                c.enqueue(frameLen32(challenge));
                c.enqueue(frameLen32(verdict));
                c.close();
              },
            }),
            writable: new WritableStream<Uint8Array>({ write() {} }),
          };
          this.incomingBidirectionalStreams = new ReadableStream({ start(c) { c.enqueue(knockStream); } });
        }
        async createBidirectionalStream() {
          return {
            readable: new ReadableStream<Uint8Array>({
              start(c) {
                controlCtrl = c;
                const accept = new TextEncoder().encode(JSON.stringify({ codec: 'opus', media: 'datagram', epoch: 1, uplink_kbps: 24, reply_kbps: 24 }));
                c.enqueue(frameLen32(accept));
              },
            }),
            writable: new WritableStream<Uint8Array>({ write() { ctrlWrites += 1; } }),
          };
        }
        close() {
          closeCalls += 1;
          resolveClosed();
        }
      }
      Object.defineProperty(globalThis, 'WebTransport', { configurable: true, value: TeardownWT });

      // 2a. Local close() inside onControl: second queued control frame is suppressed, double close calls transport.close once,
      // and post-close sendControl/sendMedia reject without writing.
      const seenCtrl: string[] = [];
      const voiceA = await DoorVoice.open({
        onControl: (t) => {
          seenCtrl.push(t);
          voiceA.close();
        },
      });
      const baselineCtrlWrites = ctrlWrites;
      controlCtrl.enqueue(frameLen32(new TextEncoder().encode(JSON.stringify({ type: 'state', id: 1 }))));
      controlCtrl.enqueue(frameLen32(new TextEncoder().encode(JSON.stringify({ type: 'state', id: 2 }))));
      await flushMicrotasks();
      voiceA.close();
      expect(seenCtrl).toHaveLength(1);
      expect(closeCalls).toBe(1);
      await expect(voiceA.sendControl('{"type":"get_state"}')).rejects.toThrow('door: closed');
      await expect(voiceA.sendMedia(Uint8Array.of(1, 2, 3))).rejects.toThrow('door: closed');
      expect(ctrlWrites).toBe(baselineCtrlWrites);
      expect(dgramWrites).toBe(0);

      // 2b. Re-entrant close() inside onReply suppresses subsequent queued reply datagrams.
      closeCalls = 0;
      const seenReply: MediaHeader[] = [];
      const voiceR = await DoorVoice.open({
        onReply: (h) => {
          seenReply.push(h);
          voiceR.close();
        },
      });
      dgramCtrl.enqueue(encodeMediaFrame({ kind: MEDIA_KIND_REPLY, flags: 0, epoch: 1, seq: 1, mediaTs: 0 }, Uint8Array.of(7))!);
      dgramCtrl.enqueue(encodeMediaFrame({ kind: MEDIA_KIND_REPLY, flags: 0, epoch: 1, seq: 2, mediaTs: 480 }, Uint8Array.of(8))!);
      await flushMicrotasks();
      expect(seenReply.map((r) => r.seq)).toEqual([1]);
      expect(closeCalls).toBe(1);

      // 2c. Control stream EOF tears down the session and rejects post-close sends.
      closeCalls = 0;
      const voiceB = await DoorVoice.open();
      controlCtrl.close();
      await flushMicrotasks();
      expect(closeCalls).toBe(1);
      await expect(voiceB.sendMedia(Uint8Array.of(9))).rejects.toThrow('door: closed');

      // 3. Real MicEncoder & ReplyDecoder (doorOpus.ts) lifecycle & leak regressions.
      let openAudioData = 0;
      let encOpenCount = 0;
      let encDoubleClose = false;
      let encCfgShouldThrow = false;
      let encEncodeShouldThrow = false;
      let lastEncCallbacks: { output: (chunk: { byteLength: number; copyTo: (d: Uint8Array) => void }) => void; error: (e: unknown) => void } | null = null;
      class FakeAudioData {
        closed = false;
        numberOfFrames = OPUS_FRAME_SAMPLES;
        copyShouldThrow = false;
        constructor() { openAudioData += 1; }
        copyTo(dest: Float32Array) {
          if (this.copyShouldThrow) throw new Error('copy failed');
          dest.fill(0.25);
        }
        close() {
          if (!this.closed) {
            this.closed = true;
            openAudioData -= 1;
          }
        }
      }
      class FakeEncodedAudioChunk {
        constructor(readonly init: { type: string; timestamp: number; data: Uint8Array }) {}
      }
      class FakeAudioEncoder {
        state: 'unconfigured' | 'configured' | 'closed' = 'unconfigured';
        constructor(callbacks: { output: (chunk: { byteLength: number; copyTo: (d: Uint8Array) => void }) => void; error: (e: unknown) => void }) {
          lastEncCallbacks = callbacks;
          encOpenCount += 1;
        }
        configure() {
          if (encCfgShouldThrow) throw new DOMException('bad cfg', 'NotSupportedError');
          this.state = 'configured';
        }
        encode() {
          if (this.state === 'closed') throw new DOMException('closed', 'InvalidStateError');
          if (encEncodeShouldThrow) throw new Error('encode failed');
        }
        async flush() {
          if (this.state === 'closed') throw new DOMException('closed', 'InvalidStateError');
        }
        close() {
          if (this.state === 'closed') {
            encDoubleClose = true;
            throw new DOMException('already closed', 'InvalidStateError');
          }
          this.state = 'closed';
          encOpenCount -= 1;
        }
      }
      let decOpenCount = 0;
      let decDoubleClose = false;
      let decCfgShouldThrow = false;
      let lastDecCallbacks: { output: (data: FakeAudioData) => void; error: (e: unknown) => void } | null = null;
      class FakeAudioDecoder {
        state: 'unconfigured' | 'configured' | 'closed' = 'unconfigured';
        constructor(callbacks: { output: (data: FakeAudioData) => void; error: (e: unknown) => void }) {
          lastDecCallbacks = callbacks;
          decOpenCount += 1;
        }
        configure() {
          if (decCfgShouldThrow) throw new DOMException('bad cfg', 'NotSupportedError');
          this.state = 'configured';
        }
        decode() {
          if (this.state === 'closed') throw new DOMException('closed', 'InvalidStateError');
        }
        async flush() {
          if (this.state === 'closed') throw new DOMException('closed', 'InvalidStateError');
        }
        close() {
          if (this.state === 'closed') {
            decDoubleClose = true;
            throw new DOMException('already closed', 'InvalidStateError');
          }
          this.state = 'closed';
          decOpenCount -= 1;
        }
      }
      Object.defineProperty(globalThis, 'AudioData', { configurable: true, value: FakeAudioData });
      Object.defineProperty(globalThis, 'EncodedAudioChunk', { configurable: true, value: FakeEncodedAudioChunk });
      Object.defineProperty(globalThis, 'AudioEncoder', { configurable: true, value: FakeAudioEncoder });
      Object.defineProperty(globalThis, 'AudioDecoder', { configurable: true, value: FakeAudioDecoder });

      // 3a. configure() throw closes native AudioEncoder & AudioDecoder (0 leaked codecs).
      encCfgShouldThrow = true;
      expect(() => new MicEncoder(24, () => {})).toThrow();
      encCfgShouldThrow = false;
      expect(encOpenCount).toBe(0);

      decCfgShouldThrow = true;
      expect(() => new ReplyDecoder(() => {})).toThrow();
      decCfgShouldThrow = false;
      expect(decOpenCount).toBe(0);

      // 3b. encode() throw closes AudioData; post-close encode/flush/double-close/late-output are safe.
      const packets: Uint8Array[] = [];
      const mic = new MicEncoder(24, (p) => packets.push(p));
      encEncodeShouldThrow = true;
      expect(() => mic.encode(new Int16Array(OPUS_FRAME_SAMPLES))).toThrow();
      encEncodeShouldThrow = false;
      expect(openAudioData).toBe(0);
      mic.close();
      mic.close();
      mic.encode(new Int16Array(OPUS_FRAME_SAMPLES));
      await mic.flush();
      lastEncCallbacks!.output({ byteLength: 3, copyTo: (d) => d.set([1, 2, 3]) });
      expect(packets).toEqual([]);
      expect(encOpenCount).toBe(0);
      expect(encDoubleClose).toBe(false);
      expect(openAudioData).toBe(0);

      // 3c. ReplyDecoder copyTo() throw closes AudioData; post-close output closes AudioData and suppresses onPcm.
      const pcms: Float32Array[] = [];
      const dec = new ReplyDecoder((p) => pcms.push(p));
      const throwingData = new FakeAudioData();
      throwingData.copyShouldThrow = true;
      expect(() => lastDecCallbacks!.output(throwingData)).toThrow();
      expect(openAudioData).toBe(0);
      dec.close();
      dec.close();
      dec.decode(Uint8Array.of(1, 2));
      await dec.flush();
      lastDecCallbacks!.output(new FakeAudioData());
      expect(pcms).toEqual([]);
      expect(decOpenCount).toBe(0);
      expect(decDoubleClose).toBe(false);
      expect(openAudioData).toBe(0);
    } finally {
      for (const [k, d] of [
        ['indexedDB', origIndexedDB],
        ['WebTransport', origWebTransport],
        ['AudioEncoder', origAudioEncoder],
        ['AudioDecoder', origAudioDecoder],
        ['AudioData', origAudioData],
        ['EncodedAudioChunk', origEncodedAudioChunk],
      ] as const) {
        if (d) Object.defineProperty(globalThis, k, d);
        else Reflect.deleteProperty(globalThis, k);
      }
    }
  });

  test('all remaining VoiceGatewayClient controls respect startSessionPending and survive throwing ws.send cleanly', async () => {
    const ALL_FEATURES = [
      'capture_attachment',
      'list_sessions',
      'list_sessions_request_id',
      'observed_answer',
      'web_push',
      'resume_playback',
      'playback_received',
      'rig_report',
      'footprint_report',
      'sidecar_report',
      'media_route_report',
      'device_audio_report',
      'screen_context_report',
      'motion_plan_switch',
      'chip_tap',
      'talk_hold',
      'steer_queue',
      'dictation_insert_refused',
      'avatar_action',
      'avatar_redeclare',
      'observe_session',
      'render_receipt',
      'mood_feedback',
    ];
    let saved: ClientOwnerReceipt | null = { ...OWNER_O1 };
    let resolveResume!: () => void;
    let resumeGated = false;
    let duringResumeResults: boolean[] = [];

    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'remaining-controls-hardening',
      agent: 'operator',
      resumeReplies: true,
      webPush: true,
      sidecarReport: true,
      mediaRouteReport: true,
      deviceAudioReport: true,
      screenContextReport: true,
      motionPlanSwitch: true,
      chipTap: true,
      ownerStore: {
        load: () => saved,
        save: (_u, r) => {
          saved = { ...r };
        },
        clear: () => {
          saved = null;
        },
      },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(client);

    const focusChallenge = {
      action: 'herdr.pane.focus' as const,
      capability: 'herdr.pane.focus' as const,
      paneId: 'pane-1',
      sessionId: 'sess-tla-1',
      nonce: 'nonce-1',
      expiresAtMs: Date.now() + 30_000,
    };
    const cmdChallenge = {
      action: 'herdr.pane.command' as const,
      capability: 'herdr.pane.command' as const,
      ownershipId: 'own-1',
      recipe: 'git_status_short' as const,
      paneId: 'pane-1',
      sessionId: 'sess-tla-1',
      nonce: 'nonce-2',
      expiresAtMs: Date.now() + 30_000,
    };
    const insertProof = {
      method: 'accessibility' as const,
      targetApp: 'com.example.App',
      targetPid: 42,
      chars: 5,
    };

    const callSessionControls = (): boolean[] => [
      client.switchModel('sonnet'),
      client.confirmHerdrPaneFocus(focusChallenge, true),
      client.confirmHerdrCommand(cmdChallenge, true),
      client.sendMoodFeedback('turn-1', 'fits'),
      client.sendQueueSteer('steer msg'),
      client.sendQueueClear(),
      client.sendDictationHold('pressed'),
      client.sendDictationTidyRequest('req-1', 'hello'),
      client.sendDictationReview('req-1', 'send'),
      client.sendDictationInserted('req-1', insertProof),
      client.sendDictationInsertRefused('req-1', { reason: 'target_changed_app' }),
      client.sendDictationErased('req-1', { ok: true }),
      client.sendTalkHold('pressed'),
      client.call(),
      client.interrupt(),
      client.finishAudioPlayback('turn-1', 'pb-1'),
      client.reportAudioPlaybackObserved({ turnId: 'turn-1', playbackId: 'pb-1' }, true),
      client.markInjectSpan(true, 'span-1'),
      client.sendAvatarAction({ kind: 'wave' }),
    ];

    client.onEvent(async (ev) => {
      if (ev.type === 'playback_resume' && ev.state === 'started') {
        resumeGated = true;
        duringResumeResults = callSessionControls();
        await new Promise<void>((r) => {
          resolveResume = r;
        });
      }
    });

    // Bind connection 1 and record an incomplete reply chunk so connection 2 enters await askReplyBack().
    client.connect();
    const w1 = harnessSockets()[0]!;
    w1.onopen?.();
    w1.receive({ ...HELLO_FRAME, features: ALL_FEATURES });
    await flushMicrotasks();
    w1.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 2 }));
    await flushMicrotasks();
    w1.receive(SESSION_FRAME);
    await flushMicrotasks();
    w1.receive({
      type: 'audio_chunk',
      turn_id: 'turn-resume',
      index: '0',
      byte_len: 4,
      sample_rate_hz: 24_000,
      channels: 1,
    });
    w1.receiveBinary(new Uint8Array(4));
    await flushMicrotasks();

    // Reconnect on connection 2 -> pauses inside await askReplyBack() with startSessionPending = true.
    client.disconnect();
    client.connect();
    const w2 = harnessSockets()[1]!;
    w2.onopen?.();
    w2.receive({ ...HELLO_FRAME, features: ALL_FEATURES });
    await flushMicrotasks();
    w2.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 3 }));
    await flushMicrotasks();

    expect(resumeGated).toBe(true);
    expect(duringResumeResults.every((r) => r === false)).toBe(true);
    expect(w2.sent.map((f) => f.type)).toEqual(['hello', 'resume_playback']);

    // Complete askReplyBack() and bind session_started on connection 2.
    resolveResume();
    await flushMicrotasks();
    w2.receive(SESSION_FRAME);
    await flushMicrotasks();
    expect(w2.sent.map((f) => f.type)).toEqual(['hello', 'resume_playback', 'start_session']);

    // Now make ws.send throw: NONE of the controls or flush*Report methods may throw or corrupt state.
    let failSend = true;
    const origSend = w2.send.bind(w2);
    w2.send = (data: string | ArrayBuffer) => {
      if (failSend) throw new Error('socket write failed');
      origSend(data);
    };

    const throwResults = callSessionControls();
    expect(throwResults.every((r) => r === false)).toBe(true);
    expect(client.observeSession('sess-other')).toBe(false);
    expect(client.listSessions('ask-1')).toBe(false);
    expect(client.answerObserved('sess-other', 'yes', OWNER_O1)).toBe(false);
    expect(client.registerWebPush('https://push.example/sub')).toBe(false);
    expect(client.sendRenderReceipt('rnd-1', 'card', { outcome: 'drawn' })).toBe(false);
    expect(client.redeemSignedApproval({
      id: 'app-1',
      nonce: '0f'.repeat(32),
      exp: 1_788_747_882,
      sig: 'MEUCIQ==',
    })).toBe(false);
    expect(client.denySignedApproval('app-1')).toBe(false);
    expect(client.redeclareAvatarVocabulary({ play_animation: ['bow'] })).toBe(false);
    expect(client.requestState()).toBe(false);

    // All 7 report methods retain unsent reports without throwing or poisoning dedupe caches.
    expect(client.reportRig({ kind: 'portrait' })).toBe(true);
    expect(client.reportFootprint({ mainMb: 120.5, totalMb: 185.7 })).toBe(true);
    expect(client.reportSidecar({ name: 'convo-gpui', state: 'running', restarts: 0, restartLimit: 2 })).toBe(true);
    expect(client.reportMediaRoute({ route: 'microphone', generation: 1, state: 'active', selection: 'default' })).toBe(true);
    expect(client.reportDeviceAudio({ class: 'laptop', path: 'builtin', voice_processing: true, install: '7c1e09ab-5d2f' })).toBe(true);
    expect(client.reportScreenContext({ bundleId: 'com.example.App', category: 'editor', idleS: 0 })).toBe(true);
    client.setMotionPlan(false);
    expect(w2.sent.map((f) => f.type)).toEqual(['hello', 'resume_playback', 'start_session']);

    // Recover ws.send: previously failed playback lease / finish key / reports are NOT falsely marked sent!
    failSend = false;
    expect(client.reportAudioPlaybackObserved({ turnId: 'turn-1', playbackId: 'pb-1' }, true)).toBe(true);
    expect(client.finishAudioPlayback('turn-1', 'pb-1')).toBe(true);
    expect(client.switchModel('sonnet')).toBe(true);
    expect(client.confirmHerdrPaneFocus(focusChallenge, true)).toBe(true);
    expect(client.confirmHerdrCommand(cmdChallenge, true)).toBe(true);
    expect(client.sendMoodFeedback('turn-1', 'fits')).toBe(true);
    expect(client.sendQueueSteer('steer msg')).toBe(true);
    expect(client.sendQueueClear()).toBe(true);
    expect(client.sendTalkHold('pressed')).toBe(true);
    expect(client.call()).toBe(true);
    expect(client.interrupt()).toBe(true);
    expect(client.reportRig({ kind: 'portrait' })).toBe(true);
    expect(client.reportFootprint({ mainMb: 120.5, totalMb: 185.7 })).toBe(true);
    expect(client.reportSidecar({ name: 'convo-gpui', state: 'running', restarts: 0, restartLimit: 2 })).toBe(true);
    expect(client.reportMediaRoute({ route: 'microphone', generation: 1, state: 'active', selection: 'default' })).toBe(true);
    expect(client.reportDeviceAudio({ class: 'laptop', path: 'builtin', voice_processing: true, install: '7c1e09ab-5d2f' })).toBe(true);
    expect(client.reportScreenContext({ bundleId: 'com.example.App', category: 'editor', idleS: 0 })).toBe(true);
    client.setMotionPlan(false);

    const typesAfterRecovery = w2.sent.slice(3).map((f) => f.type);
    expect(typesAfterRecovery).toEqual(expect.arrayContaining([
      'audio_playback_observed',
      'audio_playback_finished',
      'switch_model',
      'herdr_pane_focus_confirmation',
      'herdr_command_confirmation',
      'mood_feedback',
      'queue_steer',
      'queue_clear',
      'talk_hold',
      'call',
      'interrupt',
      'rig_report',
      'footprint_report',
      'sidecar_report',
      'media_route_report',
      'device_audio_report',
      'screen_context_report',
      'motion_plan_switch',
    ]));
  });

  test('doorVoiceOpenCancel.tla.ts model parity and regressions: knock/hello 15s timeout, AbortSignal cancellation, refusal, and RtcDoorTransport entry reaping', async () => {
    // 1. Offline TLA-ts model coverage across every action & invariant.
    doorVoiceOpenCancelModel.dvoStartOpen(true);
    assertDoorVoiceOpenCancelInvariants();
    expect(doorVoiceOpenCancelModel.doorVoiceOpenCancelSnapshot().dvoPhase).toBe('failed');

    doorVoiceOpenCancelModel.dvoStartOpen(false);
    doorVoiceOpenCancelModel.dvoDialFails();
    assertDoorVoiceOpenCancelInvariants();

    doorVoiceOpenCancelModel.dvoStartOpen(false);
    doorVoiceOpenCancelModel.dvoDialSucceeds();
    doorVoiceOpenCancelModel.dvoKnockTimeout();
    doorVoiceOpenCancelModel.dvoLingerComplete();
    assertDoorVoiceOpenCancelInvariants();

    doorVoiceOpenCancelModel.dvoStartOpen(false);
    doorVoiceOpenCancelModel.dvoDialSucceeds();
    doorVoiceOpenCancelModel.dvoKnockIncomingArrives(false);
    doorVoiceOpenCancelModel.dvoRtcPeerFrame('knock_fin');
    doorVoiceOpenCancelModel.dvoKnockFails('refused');
    doorVoiceOpenCancelModel.dvoLingerComplete();
    assertDoorVoiceOpenCancelInvariants();

    doorVoiceOpenCancelModel.dvoStartOpen(false);
    doorVoiceOpenCancelModel.dvoDialSucceeds();
    doorVoiceOpenCancelModel.dvoKnockIncomingArrives(false);
    doorVoiceOpenCancelModel.dvoKnockAdmitted(false);
    assertDoorVoiceOpenCancelInvariants();

    doorVoiceOpenCancelModel.dvoStartOpen(false);
    doorVoiceOpenCancelModel.dvoDialSucceeds();
    doorVoiceOpenCancelModel.dvoKnockIncomingArrives(false);
    doorVoiceOpenCancelModel.dvoKnockAdmitted(true);
    doorVoiceOpenCancelModel.dvoVoiceStreamCreated(false);
    doorVoiceOpenCancelModel.dvoRaiseAbort();
    doorVoiceOpenCancelModel.dvoAbortHandlerRuns();
    doorVoiceOpenCancelModel.dvoLingerComplete();
    assertDoorVoiceOpenCancelInvariants();
    expect(doorVoiceOpenCancelModel.doorVoiceOpenCancelSnapshot().dvoPhase).toBe('failed');

    doorVoiceOpenCancelModel.dvoStartOpen(false);
    doorVoiceOpenCancelModel.dvoDialSucceeds();
    doorVoiceOpenCancelModel.dvoKnockIncomingArrives(false);
    doorVoiceOpenCancelModel.dvoKnockAdmitted(true);
    doorVoiceOpenCancelModel.dvoVoiceStreamCreated(false);
    doorVoiceOpenCancelModel.dvoRaiseAbort();
    doorVoiceOpenCancelModel.dvoVoiceHelloAccepted();
    doorVoiceOpenCancelModel.dvoLingerComplete();
    assertDoorVoiceOpenCancelInvariants();
    expect(doorVoiceOpenCancelModel.doorVoiceOpenCancelSnapshot().dvoPhase).toBe('failed');

    doorVoiceOpenCancelModel.dvoStartOpen(false);
    doorVoiceOpenCancelModel.dvoDialSucceeds();
    doorVoiceOpenCancelModel.dvoKnockIncomingArrives(false);
    doorVoiceOpenCancelModel.dvoRtcPeerFrame('knock_stop');
    doorVoiceOpenCancelModel.dvoKnockAdmitted(true);
    doorVoiceOpenCancelModel.dvoVoiceStreamCreated(false);
    doorVoiceOpenCancelModel.dvoVoiceHelloTimeout();
    doorVoiceOpenCancelModel.dvoLingerComplete();
    assertDoorVoiceOpenCancelInvariants();

    doorVoiceOpenCancelModel.dvoStartOpen(false);
    doorVoiceOpenCancelModel.dvoDialSucceeds();
    doorVoiceOpenCancelModel.dvoKnockIncomingArrives(false);
    doorVoiceOpenCancelModel.dvoKnockAdmitted(true);
    doorVoiceOpenCancelModel.dvoVoiceStreamCreated(false);
    doorVoiceOpenCancelModel.dvoVoiceHelloFails('refused');
    doorVoiceOpenCancelModel.dvoLingerComplete();
    assertDoorVoiceOpenCancelInvariants();

    doorVoiceOpenCancelModel.dvoStartOpen(false);
    doorVoiceOpenCancelModel.dvoDialSucceeds();
    doorVoiceOpenCancelModel.dvoKnockIncomingArrives(false);
    doorVoiceOpenCancelModel.dvoKnockAdmitted(true);
    doorVoiceOpenCancelModel.dvoVoiceStreamCreated(false);
    doorVoiceOpenCancelModel.dvoVoiceHelloAccepted();
    doorVoiceOpenCancelModel.dvoRtcPeerFrame('ctrl_fin');
    doorVoiceOpenCancelModel.dvoRtcPeerFrame('ctrl_stop');
    doorVoiceOpenCancelModel.dvoCloseOpenVoice();
    doorVoiceOpenCancelModel.dvoLingerComplete();
    assertDoorVoiceOpenCancelInvariants();

    // 2. Real DoorVoice.open() + RtcDoorTransport & WebTransport regressions.
    const origIndexedDB = Object.getOwnPropertyDescriptor(globalThis, 'indexedDB');
    const origWebTransport = Object.getOwnPropertyDescriptor(globalThis, 'WebTransport');
    const origRtc = Object.getOwnPropertyDescriptor(globalThis, 'RTCPeerConnection');
    const origSetTimeout = globalThis.setTimeout;
    const origClearTimeout = globalThis.clearTimeout;
    try {
      const pair = await crypto.subtle.generateKey({ name: 'Ed25519' }, false, ['sign', 'verify']);
      const pin = new Uint8Array(32).fill(0x55);
      const record: DoorRecord = {
        label: 'tla-open-cancel',
        pins: { gateway: new Uint8Array(32).fill(0x22), port: 28844, pins: [{ sha256: pin, notAfter: Math.floor(Date.now() / 1000) + 3600 }] },
        hosts: ['127.0.0.1'],
        rtcPort: 28845,
        passkey: null,
        relay: null,
      };
      const storeMap = new Map<string, unknown>([
        ['keys', pair],
        ['record', record],
      ]);
      type FakeIdbReq = { result: unknown; onsuccess: (() => void) | null; onerror: (() => void) | null };
      const fakeIdb = {
        open() {
          const req: FakeIdbReq = { result: null, onsuccess: null, onerror: null };
          req.result = {
            close() {},
            transaction() {
              return {
                objectStore() {
                  return {
                    get(k: string) {
                      const r: FakeIdbReq = { result: storeMap.get(k), onsuccess: null, onerror: null };
                      queueMicrotask(() => r.onsuccess?.());
                      return r;
                    },
                  };
                },
              };
            },
          };
          queueMicrotask(() => req.onsuccess?.());
          return req;
        },
      };
      Object.defineProperty(globalThis, 'indexedDB', { configurable: true, value: fakeIdb });

      const makeChallenge = () => {
        const challenge = new Uint8Array(65);
        challenge[0] = 1;
        challenge.fill(3, 1, 33);
        challenge.set(pin, 33);
        return challenge;
      };
      const makeVerdict = () => new Uint8Array([1, 1, 0, 0, 0, 0, 2, 0x6f, 0x6b]);

      // 2a. Pre-aborted AbortSignal rejects immediately without touching any transport.
      let constructedWT = 0;
      const preAborted = new AbortController();
      preAborted.abort();
      class NeverCalledWT {
        readonly ready = new Promise<void>(() => {});
        readonly closed = new Promise<void>(() => {});
        constructor() {
          constructedWT += 1;
        }
        close() {}
      }
      Object.defineProperty(globalThis, 'WebTransport', { configurable: true, value: NeverCalledWT });
      await expect(DoorVoice.open({}, { signal: preAborted.signal })).rejects.toThrow('door: aborted');
      expect(constructedWT).toBe(0);

      // 2b. Real RtcDoorTransport: successful DoorVoice.open() reaps knock stream 1 (fin + stop) immediately!
      class FakeRtcChannel extends EventTarget {
        readyState: RTCDataChannelState = 'open';
        binaryType: BinaryType = 'arraybuffer';
        bufferedAmount = 0;
        sent: Uint8Array[] = [];
        onSend?: (bytes: Uint8Array) => void;
        send(data: Uint8Array) {
          const copy = new Uint8Array(data);
          this.sent.push(copy);
          this.onSend?.(copy);
        }
      }
      const rtcChannels: FakeRtcChannel[] = [];
      let rtcPcClosed = 0;
      class FakeRtcPC extends EventTarget {
        connectionState: RTCPeerConnectionState = 'connected';
        iceConnectionState: RTCIceConnectionState = 'connected';
        createDataChannel() {
          const ch = new FakeRtcChannel();
          rtcChannels.push(ch);
          return ch;
        }
        async createOffer() {
          return { type: 'offer' as const, sdp: 'v=0\r\na=mid:0\r\n' };
        }
        async setLocalDescription() {}
        async setRemoteDescription() {}
        close() {
          rtcPcClosed += 1;
          this.connectionState = 'closed';
        }
      }
      Object.defineProperty(globalThis, 'RTCPeerConnection', { configurable: true, value: FakeRtcPC });
      const knockStreamId = rtcStreamId(0, false, true);
      const voiceStreamId = rtcStreamId(0, false, false);
      const deliverRtc = (ch: FakeRtcChannel, frame: Parameters<typeof encodeRtcFrame>[0]) => {
        const bytes = encodeRtcFrame(frame)!;
        ch.dispatchEvent(new MessageEvent('message', { data: bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) }));
      };
      const openRtcPromise = DoorVoice.open({}, { via: 'webrtc' });
      await flushTick();
      const streamsCh = rtcChannels[0]!;
      let sentAccept = false;
      streamsCh.onSend = (bytes) => {
        const decoded = decodeRtcFrame(bytes);
        if (decoded?.kind === 'data' && decoded.stream === knockStreamId) {
          deliverRtc(streamsCh, { kind: 'data', stream: knockStreamId, bytes: frameLen32(makeVerdict()) });
        } else if (decoded?.kind === 'data' && decoded.stream === voiceStreamId && !sentAccept) {
          sentAccept = true;
          const accept = new TextEncoder().encode(JSON.stringify({ codec: 'opus', media: 'datagram', epoch: 0, uplink_kbps: 24, reply_kbps: 24 }));
          deliverRtc(streamsCh, { kind: 'data', stream: voiceStreamId, bytes: frameLen32(accept) });
        }
      };
      deliverRtc(streamsCh, { kind: 'data', stream: knockStreamId, bytes: frameLen32(makeChallenge()) });
      const rtcVoice = await openRtcPromise;
      await flushTick();
      const knockFramesSent = streamsCh.sent.map((b) => decodeRtcFrame(b)).filter((f) => f !== null && 'stream' in f && f.stream === knockStreamId);
      expect(knockFramesSent.some((f) => f?.kind === 'stop')).toBe(true);
      expect(knockFramesSent.some((f) => f?.kind === 'fin')).toBe(true);
      rtcVoice.close();
      await flushTick();
      expect(rtcPcClosed).toBe(1);

      // 2c. Voice hello refusal, 15s timeout, and AbortSignal cancellation leave ZERO locked streams & ZERO leaked timers.
      const activeTimers = new Map<number, { fn: () => void; ms: number }>();
      let nextTimerId = 1;
      const fakeSetTimeout = (fn: () => void, ms?: number) => {
        const id = nextTimerId++;
        activeTimers.set(id, { fn, ms: ms ?? 0 });
        return id;
      };
      const fakeClearTimeout = (id?: number) => {
        if (id !== undefined) activeTimers.delete(id);
      };
      Reflect.set(globalThis, 'setTimeout', fakeSetTimeout);
      Reflect.set(globalThis, 'clearTimeout', fakeClearTimeout);

      type Mode = 'refuse' | 'hang_hello' | 'hang_knock_incoming';
      let mode: Mode = 'refuse';
      let lastIncoming!: ReadableStream<{ readable: ReadableStream<Uint8Array>; writable: WritableStream<Uint8Array> }>;
      let lastKnockReadable!: ReadableStream<Uint8Array>;
      let lastKnockWritable!: WritableStream<Uint8Array>;
      let lastCtrlReadable!: ReadableStream<Uint8Array>;
      let lastCtrlWritable!: WritableStream<Uint8Array>;
      let lastDgramWritable!: WritableStream<Uint8Array>;
      let wtClosed = 0;

      class InspectableWT {
        readonly ready = Promise.resolve();
        readonly closed = new Promise<void>(() => {});
        readonly incomingBidirectionalStreams: ReadableStream<{ readable: ReadableStream<Uint8Array>; writable: WritableStream<Uint8Array> }>;
        readonly datagrams: { readable: ReadableStream<Uint8Array>; writable: WritableStream<Uint8Array>; maxDatagramSize: number };
        constructor() {
          lastDgramWritable = new WritableStream<Uint8Array>({ write() {} });
          this.datagrams = {
            readable: new ReadableStream<Uint8Array>(),
            writable: lastDgramWritable,
            maxDatagramSize: 1200,
          };
          lastKnockReadable = new ReadableStream<Uint8Array>({
            start(c) {
              c.enqueue(frameLen32(makeChallenge()));
              c.enqueue(frameLen32(makeVerdict()));
            },
          });
          lastKnockWritable = new WritableStream<Uint8Array>({ write() {} });
          lastIncoming = new ReadableStream({
            start(c) {
              if (mode !== 'hang_knock_incoming') {
                c.enqueue({ readable: lastKnockReadable, writable: lastKnockWritable });
              }
            },
          });
          this.incomingBidirectionalStreams = lastIncoming;
        }
        async createBidirectionalStream() {
          lastCtrlReadable = new ReadableStream<Uint8Array>({
            start(c) {
              if (mode === 'refuse') {
                c.enqueue(frameLen32(new TextEncoder().encode(JSON.stringify({ refuse: 'busy' }))));
              }
            },
          });
          lastCtrlWritable = new WritableStream<Uint8Array>({ write() {} });
          return { readable: lastCtrlReadable, writable: lastCtrlWritable };
        }
        close() {
          wtClosed += 1;
        }
      }
      Object.defineProperty(globalThis, 'WebTransport', { configurable: true, value: InspectableWT });

      // Refusal case:
      mode = 'refuse';
      wtClosed = 0;
      await expect(DoorVoice.open({}, { via: 'webtransport' })).rejects.toThrow('door: refused-busy');
      await flushTick();
      expect(wtClosed).toBe(1);
      expect(activeTimers.size).toBe(0);
      expect(lastIncoming.locked).toBe(false);
      expect(lastKnockReadable.locked).toBe(false);
      expect(lastKnockWritable.locked).toBe(false);
      expect(lastCtrlReadable.locked).toBe(false);
      expect(lastCtrlWritable.locked).toBe(false);
      expect(lastDgramWritable.locked).toBe(false);

      const waitUntil = async (pred: () => boolean) => {
        for (let i = 0; i < 100 && !pred(); i += 1) {
          await new Promise<void>((resolve) => origSetTimeout(resolve, 2));
        }
      };

      // 15s voice-hello timeout case (fires captured 15_000ms timer deterministically):
      mode = 'hang_hello';
      wtClosed = 0;
      const timeoutPromise = DoorVoice.open({}, { via: 'webtransport' });
      await waitUntil(() => [...activeTimers.values()].some((t) => t.ms === 15_000));
      const helloTimer = [...activeTimers.values()].find((t) => t.ms === 15_000);
      expect(helloTimer).toBeDefined();
      helloTimer!.fn();
      await expect(timeoutPromise).rejects.toThrow('door: hello-timeout');
      await flushTick();
      expect(wtClosed).toBe(1);
      expect(activeTimers.size).toBe(0);
      expect(lastKnockReadable.locked).toBe(false);
      expect(lastKnockWritable.locked).toBe(false);
      expect(lastCtrlReadable.locked).toBe(false);
      expect(lastCtrlWritable.locked).toBe(false);
      expect(lastDgramWritable.locked).toBe(false);

      // AbortSignal cancellation during voice hello:
      mode = 'hang_hello';
      wtClosed = 0;
      const voiceAbort = new AbortController();
      const abortVoicePromise = DoorVoice.open({}, { via: 'webtransport', signal: voiceAbort.signal });
      await waitUntil(() => [...activeTimers.values()].some((t) => t.ms === 15_000));
      expect(activeTimers.size).toBe(1);
      voiceAbort.abort();
      await expect(abortVoicePromise).rejects.toThrow('door: aborted');
      await flushTick();
      expect(wtClosed).toBe(1);
      expect(activeTimers.size).toBe(0);
      expect(lastCtrlReadable.locked).toBe(false);
      expect(lastCtrlWritable.locked).toBe(false);
      expect(lastDgramWritable.locked).toBe(false);

      // AbortSignal cancellation during knock incoming.read():
      mode = 'hang_knock_incoming';
      wtClosed = 0;
      const knockAbort = new AbortController();
      const abortKnockPromise = DoorVoice.open({}, { via: 'webtransport', signal: knockAbort.signal });
      await waitUntil(() => lastIncoming !== undefined && lastIncoming.locked);
      expect(lastIncoming.locked).toBe(true);
      knockAbort.abort();
      await expect(abortKnockPromise).rejects.toThrow('door: aborted');
      await flushTick();
      expect(wtClosed).toBe(1);
      expect(activeTimers.size).toBe(0);
      expect(lastIncoming.locked).toBe(false);
    } finally {
      Reflect.set(globalThis, 'setTimeout', origSetTimeout);
      Reflect.set(globalThis, 'clearTimeout', origClearTimeout);
      for (const [k, d] of [
        ['indexedDB', origIndexedDB],
        ['WebTransport', origWebTransport],
        ['RTCPeerConnection', origRtc],
      ] as const) {
        if (d) Object.defineProperty(globalThis, k, d);
        else Reflect.deleteProperty(globalThis, k);
      }
    }
  });

  test('takeDoorLinkPairing.tla.ts model parity and regressions: passkey, write/read pair-timeout, AbortSignal, and atomic IDB persistence', async () => {
    // 1. Offline TLA-ts model action & invariant coverage.
    takeDoorLinkPairingModel.tdlStartLink(false, true, true, true, true, true);
    assertTakeDoorLinkPairingInvariants();
    expect(takeDoorLinkPairingModel.takeDoorLinkPairingSnapshot().tdlPhase).toBe('failed');

    // Happy path with passkey + remember:
    takeDoorLinkPairingModel.tdlStartLink(false, true, true, true, true, false);
    takeDoorLinkPairingModel.tdlVerifyDone(true);
    takeDoorLinkPairingModel.tdlPasskeyDone('ok');
    takeDoorLinkPairingModel.tdlOpenDone(true);
    takeDoorLinkPairingModel.tdlStreamCreated(true);
    takeDoorLinkPairingModel.tdlWriteTokenDone(true);
    takeDoorLinkPairingModel.tdlWriterCloseDone(true);
    takeDoorLinkPairingModel.tdlReplyArrives('ok');
    takeDoorLinkPairingModel.tdlPersistRecordDone(true);
    assertTakeDoorLinkPairingInvariants();
    expect(takeDoorLinkPairingModel.takeDoorLinkPairingSnapshot().tdlPhase).toBe('paired');
    expect(takeDoorLinkPairingModel.takeDoorLinkPairingSnapshot().tdlWayPersisted).toBe(true);

    // Pair-timeout during write and during reply read:
    takeDoorLinkPairingModel.tdlStartLink(false, true, true, false, true, false);
    takeDoorLinkPairingModel.tdlVerifyDone(true);
    takeDoorLinkPairingModel.tdlOpenDone(true);
    takeDoorLinkPairingModel.tdlStreamCreated(true);
    takeDoorLinkPairingModel.tdlPairTimeout();
    assertTakeDoorLinkPairingInvariants();
    expect(takeDoorLinkPairingModel.takeDoorLinkPairingSnapshot().tdlWayPersisted).toBe(false);

    takeDoorLinkPairingModel.tdlStartLink(false, true, true, false, true, false);
    takeDoorLinkPairingModel.tdlVerifyDone(true);
    takeDoorLinkPairingModel.tdlOpenDone(true);
    takeDoorLinkPairingModel.tdlStreamCreated(true);
    takeDoorLinkPairingModel.tdlWriteTokenDone(true);
    takeDoorLinkPairingModel.tdlWriterCloseDone(true);
    takeDoorLinkPairingModel.tdlPairTimeout();
    assertTakeDoorLinkPairingInvariants();
    expect(takeDoorLinkPairingModel.takeDoorLinkPairingSnapshot().tdlRecordPersisted).toBe(false);

    // Abort during passkey and IDB persist failure leaving zero partial pairing state:
    takeDoorLinkPairingModel.tdlStartLink(false, true, true, true, true, false);
    takeDoorLinkPairingModel.tdlVerifyDone(true);
    takeDoorLinkPairingModel.tdlRaiseAbort();
    takeDoorLinkPairingModel.tdlAbortFires();
    assertTakeDoorLinkPairingInvariants();

    takeDoorLinkPairingModel.tdlStartLink(false, true, true, false, true, false);
    takeDoorLinkPairingModel.tdlVerifyDone(true);
    takeDoorLinkPairingModel.tdlOpenDone(true);
    takeDoorLinkPairingModel.tdlStreamCreated(true);
    takeDoorLinkPairingModel.tdlWriteTokenDone(true);
    takeDoorLinkPairingModel.tdlWriterCloseDone(true);
    takeDoorLinkPairingModel.tdlReplyArrives('ok');
    takeDoorLinkPairingModel.tdlPersistRecordDone(false);
    assertTakeDoorLinkPairingInvariants();
    expect(takeDoorLinkPairingModel.takeDoorLinkPairingSnapshot().tdlRecordPersisted).toBe(false);
    expect(takeDoorLinkPairingModel.takeDoorLinkPairingSnapshot().tdlWayPersisted).toBe(false);

    // Refresh path:
    takeDoorLinkPairingModel.tdlStartLink(true, true, false, false, false, false);
    takeDoorLinkPairingModel.tdlVerifyDone(true);
    takeDoorLinkPairingModel.tdlPersistRecordDone(true);
    assertTakeDoorLinkPairingInvariants();
    expect(takeDoorLinkPairingModel.takeDoorLinkPairingSnapshot().tdlPhase).toBe('refreshed');

    // 2. Real takeDoorLink() regressions over inspectable WebTransport + IDB + WebAuthn doubles.
    const origIndexedDB = Object.getOwnPropertyDescriptor(globalThis, 'indexedDB');
    const origWebTransport = Object.getOwnPropertyDescriptor(globalThis, 'WebTransport');
    const origPublicKeyCredential = Object.getOwnPropertyDescriptor(globalThis, 'PublicKeyCredential');
    const origAttestation = Object.getOwnPropertyDescriptor(globalThis, 'AuthenticatorAttestationResponse');
    const origNavigator = Object.getOwnPropertyDescriptor(globalThis, 'navigator');
    const origLocation = Object.getOwnPropertyDescriptor(globalThis, 'location');
    const origSetTimeout = globalThis.setTimeout;
    const origClearTimeout = globalThis.clearTimeout;

    try {
      const gatewayKeys = await crypto.subtle.generateKey({ name: 'Ed25519' }, true, ['sign', 'verify']);
      const gatewayPub = new Uint8Array(await crypto.subtle.exportKey('raw', gatewayKeys.publicKey));
      const browserKeys = await crypto.subtle.generateKey({ name: 'Ed25519' }, false, ['sign', 'verify']);
      const pin = new Uint8Array(32).fill(0x77);
      const notAfter = Math.floor(Date.now() / 1000) + 3600;
      const pins: DoorPins = { gateway: gatewayPub, port: 28844, pins: [{ sha256: pin, notAfter }] };
      const sig = new Uint8Array(await crypto.subtle.sign({ name: 'Ed25519' }, gatewayKeys.privateKey, pinsStatement(pins)!));
      const token = new Uint8Array(32).fill(0xab);
      const baseFragment = `v=1&g=${hex(gatewayPub)}&p=28844&h=127.0.0.1&c=${hex(pin)}.${notAfter}&s=${hex(sig)}&t=${hex(token)}`;
      const passkeyFragment = `${baseFragment}&k=2`;

      const storeMap = new Map<string, unknown>([['keys', browserKeys]]);
      let failRecordPut = false;
      type FakeIdbReq = { result: unknown; onsuccess: (() => void) | null; onerror: (() => void) | null };
      const fakeIdb = {
        open() {
          const req: FakeIdbReq = { result: null, onsuccess: null, onerror: null };
          req.result = {
            close() {},
            transaction() {
              return {
                objectStore() {
                  return {
                    get(k: string) {
                      const r: FakeIdbReq = { result: storeMap.get(k), onsuccess: null, onerror: null };
                      queueMicrotask(() => r.onsuccess?.());
                      return r;
                    },
                    put(v: unknown, k: string) {
                      const r: FakeIdbReq = { result: undefined, onsuccess: null, onerror: null };
                      if (k === 'record' && failRecordPut) {
                        queueMicrotask(() => r.onerror?.());
                        return r;
                      }
                      storeMap.set(k, v);
                      queueMicrotask(() => r.onsuccess?.());
                      return r;
                    },
                    delete(k: string) {
                      storeMap.delete(k);
                      const r: FakeIdbReq = { result: undefined, onsuccess: null, onerror: null };
                      queueMicrotask(() => r.onsuccess?.());
                      return r;
                    },
                  };
                },
              };
            },
          };
          queueMicrotask(() => req.onsuccess?.());
          return req;
        },
      };
      Object.defineProperty(globalThis, 'indexedDB', { configurable: true, value: fakeIdb });
      Object.defineProperty(globalThis, 'location', { configurable: true, value: { hostname: 'vulpine.test' } });

      const activeTimers = new Map<number, { fn: () => void; ms: number }>();
      let nextTimerId = 1;
      Reflect.set(globalThis, 'setTimeout', (fn: () => void, ms?: number) => {
        const id = nextTimerId++;
        activeTimers.set(id, { fn, ms: ms ?? 0 });
        return id;
      });
      Reflect.set(globalThis, 'clearTimeout', (id?: number) => {
        if (id !== undefined) activeTimers.delete(id);
      });

      const makeChallenge = () => {
        const challenge = new Uint8Array(65);
        challenge[0] = 1;
        challenge.fill(4, 1, 33);
        challenge.set(pin, 33);
        return challenge;
      };
      const makeVerdict = () => new Uint8Array([1, 1, 0, 0, 0, 0, 2, 0x6f, 0x6b]);

      type PairMode = 'ok' | 'hang_write' | 'hang_reply' | 'refuse' | 'too_large';
      let mode: PairMode = 'ok';
      let lastPairReadable!: ReadableStream<Uint8Array>;
      let lastPairWritable!: WritableStream<Uint8Array>;
      let pairWrites: Uint8Array[] = [];
      let wtClosed = 0;

      class InspectablePairWT {
        readonly ready = Promise.resolve();
        readonly closed = new Promise<void>(() => {});
        readonly incomingBidirectionalStreams: ReadableStream<{ readable: ReadableStream<Uint8Array>; writable: WritableStream<Uint8Array> }>;
        readonly datagrams = { readable: new ReadableStream<Uint8Array>(), maxDatagramSize: 1200 };
        constructor() {
          const knockReadable = new ReadableStream<Uint8Array>({
            start(c) {
              c.enqueue(frameLen32(makeChallenge()));
              c.enqueue(frameLen32(makeVerdict()));
            },
          });
          const knockWritable = new WritableStream<Uint8Array>({ write() {} });
          this.incomingBidirectionalStreams = new ReadableStream({
            start(c) {
              c.enqueue({ readable: knockReadable, writable: knockWritable });
            },
          });
        }
        async createBidirectionalStream() {
          pairWrites = [];
          lastPairWritable = new WritableStream<Uint8Array>({
            write(chunk) {
              pairWrites.push(new Uint8Array(chunk));
              if (mode === 'hang_write') return new Promise<void>(() => {});
              return undefined;
            },
          });
          lastPairReadable = new ReadableStream<Uint8Array>({
            start(c) {
              if (mode === 'ok') {
                c.enqueue(new TextEncoder().encode('ok desk-browser\n'));
                c.close();
              } else if (mode === 'refuse') {
                c.enqueue(new TextEncoder().encode('no expired\n'));
                c.close();
              } else if (mode === 'too_large') {
                c.enqueue(new Uint8Array(300).fill(0x61));
                c.close();
              }
            },
          });
          return { readable: lastPairReadable, writable: lastPairWritable };
        }
        close() {
          wtClosed += 1;
        }
      }
      Object.defineProperty(globalThis, 'WebTransport', { configurable: true, value: InspectablePairWT });

      const waitUntil = async (pred: () => boolean) => {
        for (let i = 0; i < 100 && !pred(); i += 1) {
          await new Promise<void>((resolve) => origSetTimeout(resolve, 2));
        }
      };

      // 2a. Pre-aborted signal rejects immediately without touching WebAuthn or WebTransport.
      let passkeyCreateCalls = 0;
      const spkiHead = Uint8Array.of(
        0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
      );
      const fakeSpki = new Uint8Array(spkiHead.length + 65);
      fakeSpki.set(spkiHead);
      fakeSpki[spkiHead.length] = 4;
      fakeSpki.fill(9, spkiHead.length + 1);

      class FakeAttestationResponse {
        getPublicKeyAlgorithm() {
          return -7;
        }
        getPublicKey() {
          return fakeSpki.buffer.slice(0);
        }
      }
      class FakePublicKeyCredential {
        readonly rawId = new Uint8Array([1, 2, 3, 4]).buffer;
        readonly response = new FakeAttestationResponse();
      }
      let passkeyHang = false;
      Object.defineProperty(globalThis, 'AuthenticatorAttestationResponse', { configurable: true, value: FakeAttestationResponse });
      Object.defineProperty(globalThis, 'PublicKeyCredential', { configurable: true, value: FakePublicKeyCredential });
      Object.defineProperty(globalThis, 'navigator', {
        configurable: true,
        value: {
          credentials: {
            create(opts?: { signal?: AbortSignal }) {
              passkeyCreateCalls += 1;
              if (!passkeyHang) return Promise.resolve(new FakePublicKeyCredential());
              return new Promise((_resolve, reject) => {
                opts?.signal?.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError')), { once: true });
              });
            },
          },
        },
      });

      const preAbort = new AbortController();
      preAbort.abort();
      await expect(takeDoorLink(passkeyFragment, { signal: preAbort.signal, remember: true })).rejects.toThrow('door: aborted');
      expect(passkeyCreateCalls).toBe(0);
      expect(storeMap.has('record')).toBe(false);
      expect(storeMap.has('way')).toBe(false);

      // 2b. AbortSignal during makePasskey cancels WebAuthn prompt cleanly as door: aborted (no transport opened).
      passkeyHang = true;
      wtClosed = 0;
      const pkAbort = new AbortController();
      const pkPromise = takeDoorLink(passkeyFragment, { signal: pkAbort.signal, remember: true });
      await waitUntil(() => passkeyCreateCalls === 1);
      pkAbort.abort();
      await expect(pkPromise).rejects.toThrow('door: aborted');
      expect(wtClosed).toBe(0);
      expect(storeMap.has('record')).toBe(false);
      expect(storeMap.has('way')).toBe(false);
      passkeyHang = false;

      // 2c. Hung pairing writer hits 5s pair-timeout -> unlocks stream, closes transport, zero timers, zero partial IDB state!
      mode = 'hang_write';
      wtClosed = 0;
      const writeTimeoutPromise = takeDoorLink(baseFragment, { via: 'webtransport', remember: true });
      await waitUntil(() => pairWrites.length === 1 && activeTimers.size === 1);
      expect(lastPairWritable.locked).toBe(true);
      const writeTimer = [...activeTimers.values()][0]!;
      expect(writeTimer.ms).toBe(5_000);
      writeTimer.fn();
      await expect(writeTimeoutPromise).rejects.toThrow('door: pair-timeout');
      await flushTick();
      expect(wtClosed).toBe(1);
      expect(activeTimers.size).toBe(0);
      expect(lastPairReadable.locked).toBe(false);
      expect(lastPairWritable.locked).toBe(false);
      expect(storeMap.has('record')).toBe(false);
      expect(storeMap.has('way')).toBe(false);

      // 2d. Hung FrameReader.rest(256) hits AbortSignal -> unlocks closed writer & reader, closes transport, zero partial IDB state!
      mode = 'hang_reply';
      wtClosed = 0;
      const replyAbort = new AbortController();
      const replyAbortPromise = takeDoorLink(baseFragment, { via: 'webtransport', remember: true, signal: replyAbort.signal });
      await waitUntil(() => lastPairReadable !== undefined && lastPairReadable.locked && activeTimers.size === 1);
      replyAbort.abort();
      await expect(replyAbortPromise).rejects.toThrow('door: aborted');
      await flushTick();
      expect(wtClosed).toBe(1);
      expect(activeTimers.size).toBe(0);
      expect(lastPairReadable.locked).toBe(false);
      expect(lastPairWritable.locked).toBe(false);
      expect(storeMap.has('record')).toBe(false);
      expect(storeMap.has('way')).toBe(false);

      // 2e. Gateway refusal ('no expired') and IDB keep('record') storage failure leave zero partial state ('way' NOT persisted).
      mode = 'refuse';
      wtClosed = 0;
      await expect(takeDoorLink(baseFragment, { via: 'webtransport', remember: true })).rejects.toThrow('door: expired');
      await flushTick();
      expect(wtClosed).toBe(1);
      expect(storeMap.has('record')).toBe(false);
      expect(storeMap.has('way')).toBe(false);

      mode = 'ok';
      failRecordPut = true;
      wtClosed = 0;
      await expect(takeDoorLink(baseFragment, { via: 'webtransport', remember: true })).rejects.toThrow('door: storage');
      await flushTick();
      expect(wtClosed).toBe(1);
      expect(activeTimers.size).toBe(0);
      expect(lastPairReadable.locked).toBe(false);
      expect(lastPairWritable.locked).toBe(false);
      expect(storeMap.has('record')).toBe(false);
      expect(storeMap.has('way')).toBe(false);
      failRecordPut = false;

      // 2f. Happy passkey pairing with remember: true sends token + passkey block, closes transport, persists record + way cleanly.
      mode = 'ok';
      wtClosed = 0;
      const paired = await takeDoorLink(passkeyFragment, { via: 'webtransport', remember: true });
      await flushTick();
      expect(paired.label).toBe('desk-browser');
      expect(paired.passkey).not.toBeNull();
      expect(pairWrites).toHaveLength(2);
      expect(wtClosed).toBe(1);
      expect(activeTimers.size).toBe(0);
      expect(lastPairReadable.locked).toBe(false);
      expect(lastPairWritable.locked).toBe(false);
      expect(storeMap.has('record')).toBe(true);
      expect(storeMap.has('way')).toBe(true);
    } finally {
      Reflect.set(globalThis, 'setTimeout', origSetTimeout);
      Reflect.set(globalThis, 'clearTimeout', origClearTimeout);
      for (const [k, d] of [
        ['indexedDB', origIndexedDB],
        ['WebTransport', origWebTransport],
        ['PublicKeyCredential', origPublicKeyCredential],
        ['AuthenticatorAttestationResponse', origAttestation],
        ['navigator', origNavigator],
        ['location', origLocation],
      ] as const) {
        if (d) Object.defineProperty(globalThis, k, d);
        else Reflect.deleteProperty(globalThis, k);
      }
    }
  });

  test('browserSttLifecycle.tla.ts model parity and regressions: non-function pipeline fallback/retry, offer session scoping, and full-queue re-entrant flush safety', async () => {
    // 1. Offline TLA-ts model coverage across every exported action and invariant.
    assertBrowserSttLifecycleInvariants();
    // Attempt 1: pin check fails -> failed cleanly without importing CDN.
    browserSttLifecycleModel.bslCallLoad(true);
    browserSttLifecycleModel.bslCallLoad(true); // single-flight dedupe
    browserSttLifecycleModel.bslPinSettled(false);
    assertBrowserSttLifecycleInvariants();
    expect(browserSttLifecycleModel.browserSttLifecycleSnapshot().bslPhase).toBe('failed');
    expect(browserSttLifecycleModel.browserSttLifecycleSnapshot().bslAttemptLibImports).toBe(0);

    // Attempt 2: pin ok -> import ok -> WebGPU non-fn -> WASM ok_fn -> ready -> cached load() reuses engine.
    browserSttLifecycleModel.bslCallLoad(true);
    browserSttLifecycleModel.bslPinSettled(true);
    browserSttLifecycleModel.bslImportSettled(true);
    browserSttLifecycleModel.bslPipelineSettled('non_fn');
    assertBrowserSttLifecycleInvariants();
    expect(browserSttLifecycleModel.browserSttLifecycleSnapshot().bslPhase).toBe('opening_wasm');
    browserSttLifecycleModel.bslPipelineSettled('ok_fn');
    browserSttLifecycleModel.bslCallLoad(false);
    assertBrowserSttLifecycleInvariants();
    expect(browserSttLifecycleModel.browserSttLifecycleSnapshot().bslPhase).toBe('ready');
    expect(browserSttLifecycleModel.browserSttLifecycleSnapshot().bslEngineDevice).toBe('wasm');

    // Offer transitions across recoverable error, wrong-session recovery, session switch, and fatal error.
    browserSttLifecycleModel.bslOfferApply('stt_error_rec', 's1');
    browserSttLifecycleModel.bslOfferApply('stt_recovered', 's2');
    expect(browserSttLifecycleModel.browserSttLifecycleSnapshot().bslOfferActive).toBe(true);
    browserSttLifecycleModel.bslOfferApply('session', 's2');
    expect(browserSttLifecycleModel.browserSttLifecycleSnapshot().bslOfferActive).toBe(false);
    browserSttLifecycleModel.bslOfferApply('stt_error_rec', 's2');
    browserSttLifecycleModel.bslOfferApply('stt_error_fatal', 's2');
    browserSttLifecycleModel.bslOfferApply('disconnected', 'none');
    assertBrowserSttLifecycleInvariants();

    // Queue full-batch peek + re-entrant push overflow + finish flush preserves re-entrant item.
    browserSttLifecycleModel.bslQueuePush(true);
    browserSttLifecycleModel.bslQueuePush(true);
    browserSttLifecycleModel.bslQueueBeginPeek();
    browserSttLifecycleModel.bslQueuePush(true); // shifts oldest while peek is active
    browserSttLifecycleModel.bslQueueFinishFlush(true);
    assertBrowserSttLifecycleInvariants();
    expect(browserSttLifecycleModel.browserSttLifecycleSnapshot().bslQueueLen).toBe(1);
    browserSttLifecycleModel.bslQueueAgeOut();
    browserSttLifecycleModel.bslQueueBeginPeek();
    assertBrowserSttLifecycleInvariants();
    expect(browserSttLifecycleModel.browserSttLifecycleSnapshot().bslQueueLen).toBe(0);

    // 2a. Regression: non-function pipeline on WebGPU falls back to WASM; non-function on WASM fails retryably (never poisoned ready!).
    const devicesTried: string[] = [];
    let attemptNum = 0;
    const loader = createBrowserSttLoader({
      hasWebGpu: () => true,
      fetch: async () => new Response(null, { status: 200 }),
      importModule: async () => ({
        pipeline: async (_task: string, _model: string, opts: { device: string }) => {
          devicesTried.push(opts.device);
          if (opts.device === 'webgpu') return { notAFunction: true };
          attemptNum += 1;
          if (attemptNum === 1) return null;
          return async () => ({ text: '  recovered wasm  ' });
        },
      }),
    });
    await expect(loader.load()).rejects.toThrow('browser STT wasm pipeline did not return a function');
    expect(loader.state).toBe('failed');
    expect(devicesTried).toEqual(['webgpu', 'wasm']);

    const engine = await loader.load();
    expect(loader.state).toBe('ready');
    expect(engine.device).toBe('wasm');
    expect(await engine.transcribe(new Float32Array([0.1, Number.NaN, -0.1]))).toBe('recovered wasm');

    // 2b. Regression: throwing navigator.gpu probe falls back cleanly to WASM instead of failing load.
    const wasmOnly = createBrowserSttLoader({
      hasWebGpu: () => {
        throw new Error('gpu access blocked');
      },
      fetch: async () => new Response(null, { status: 200 }),
      importModule: async () => ({
        pipeline: async (_task: string, _model: string, opts: { device: string }) => {
          expect(opts.device).toBe('wasm');
          return async () => ({ text: 'ok' });
        },
      }),
    });
    const fallbackEngine = await wasmOnly.load();
    expect(fallbackEngine.device).toBe('wasm');

    // 2c. Regression: reduceBrowserSttOffer parity & BrowserDictationQueue.clear finite guard.
    let offer = reduceBrowserSttOffer(initialBrowserSttOffer, {
      type: 'stt_error',
      sttError: { reason: 'down', recoverable: true, session_id: 's1' },
    });
    expect(offer).toEqual({ offered: true, reason: 'down', sessionId: 's1' });
    offer = reduceBrowserSttOffer(offer, { type: 'stt_recovered', sttRecovered: { session_id: 's2' } });
    expect(offer.offered).toBe(true);
    offer = reduceBrowserSttOffer(offer, { type: 'session', sessionId: 's2', model: null });
    expect(offer.offered).toBe(false);

    const queue = new BrowserDictationQueue();
    queue.push('one', 1_000);
    queue.clear(Number.NaN);
    queue.clear(Number.POSITIVE_INFINITY);
    queue.clear(-1);
    expect(queue.size).toBe(1);
    expect(queue.take(1_001)).toBe('one');
  });

  test('dictationRoundTrip.tla.ts model parity: hold/tidy/review/insert-refusal/erase across startSessionPending and offering->unoffered reconnects', async () => {
    // 1. Offline TLA-ts model coverage across every exported action and invariant.
    assertDictationRoundTripInvariants();
    // Connection 1: offering gateway, startSessionPending blocks controls until start_session succeeds.
    dictationRoundTripModel.drtConnect();
    dictationRoundTripModel.drtRecvHello(true);
    dictationRoundTripModel.drtRecvCapabilitiesAccepted(true);
    dictationRoundTripModel.drtSendHold('pressed', false);
    dictationRoundTripModel.drtSendTidyRequest(false);
    dictationRoundTripModel.drtSendReviewChoice('send', false);
    dictationRoundTripModel.drtSendInserted(true, false);
    dictationRoundTripModel.drtSendErased(true, false);
    assertDictationRoundTripInvariants();
    expect(dictationRoundTripModel.dictationRoundTripSnapshot().drtHoldEdge).toBe('idle');
    expect(dictationRoundTripModel.dictationRoundTripSnapshot().drtInsertOutcome).toBe('none');

    // Throwing start_session keeps startSessionPending; succeeding transitions to ready.
    dictationRoundTripModel.drtFinishStartSession(false);
    expect(dictationRoundTripModel.dictationRoundTripSnapshot().drtStage).toBe('start_session_pending');
    dictationRoundTripModel.drtFinishStartSession(true);
    expect(dictationRoundTripModel.dictationRoundTripSnapshot().drtStage).toBe('ready');

    // Full dictation round-trip: hold -> partial -> release -> text -> tidy -> review -> proof/refusal -> erase.
    dictationRoundTripModel.drtSendHold('pressed', true); // throw ignored
    dictationRoundTripModel.drtSendHold('pressed', false);
    dictationRoundTripModel.drtRecvServerDictation('partial', true);
    dictationRoundTripModel.drtRecvServerDictation('partial', false);
    dictationRoundTripModel.drtSendHold('released', false);
    dictationRoundTripModel.drtRecvServerDictation('text_hold', true);
    dictationRoundTripModel.drtRecvServerDictation('text_verb', true);
    dictationRoundTripModel.drtSendTidyRequest(false);
    dictationRoundTripModel.drtRecvServerDictation('tidy', true);
    dictationRoundTripModel.drtRecvServerDictation('review', true);
    dictationRoundTripModel.drtSendReviewChoice('plain', false);
    dictationRoundTripModel.drtSendInserted(false, false);
    dictationRoundTripModel.drtSendInserted(true, false);
    dictationRoundTripModel.drtRecvServerDictation('erase', true);
    dictationRoundTripModel.drtSendErased(false, false);
    dictationRoundTripModel.drtSendErased(true, false);
    assertDictationRoundTripInvariants();
    expect(dictationRoundTripModel.dictationRoundTripSnapshot().drtInsertOutcome).toBe('refused_sent');
    expect(dictationRoundTripModel.dictationRoundTripSnapshot().drtEraseOutcome).toBe('erased');

    // Reconnect to older gateway without dictation_insert_refused: refusal must stay local (zero stale feature leak).
    dictationRoundTripModel.drtDisconnect();
    assertDictationRoundTripInvariants();
    dictationRoundTripModel.drtConnect();
    dictationRoundTripModel.drtRecvHello(false);
    dictationRoundTripModel.drtRecvCapabilitiesAccepted(false);
    dictationRoundTripModel.drtSendInserted(true, false);
    assertDictationRoundTripInvariants();
    expect(dictationRoundTripModel.dictationRoundTripSnapshot().drtInsertOutcome).toBe('refused_local');
    dictationRoundTripModel.drtDisconnect();
    assertDictationRoundTripInvariants();

    // 2. Real VoiceGatewayClient behavioral parity:
    // 2a. Pre-admission server dictation frame retires socket with 4002 and emits no dictation event.
    const preEvents: VoiceClientEvent[] = [];
    const preClient = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'drt-preadmit',
      agent: 'operator',
      ownerStore: { load: () => null, save: () => {} },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(preClient);
    preClient.onEvent((ev) => { preEvents.push(ev); });
    preClient.connect();
    const preWs = harnessSockets().at(-1)!;
    preWs.onopen?.();
    preWs.receive({ type: 'dictation_partial', text: 'early', session_id: 's-1' });
    await flushMicrotasks();
    expect(preWs.closed).toBe(true);
    expect(preEvents.some((e) => e.type === 'dictation_partial')).toBe(false);

    // 2b. startSessionPending blocks all 6 dictation controls during await askReplyBack, then unblocks after start_session.
    let savedReceipt: ClientOwnerReceipt | null = { ...OWNER_O1 };
    let releaseReplay!: () => void;
    const replayGate = new Promise<void>((resolve) => { releaseReplay = resolve; });
    const events: VoiceClientEvent[] = [];
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'drt-parity',
      agent: 'operator',
      resumeReplies: true,
      ownerStore: {
        load: () => savedReceipt,
        save: (_url, r) => { savedReceipt = { ...r }; },
      },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(client);
    // First connection establishes an incomplete reply cursor so reconnect runs askReplyBack().
    client.connect();
    const ws0 = harnessSockets().at(-1)!;
    ws0.onopen?.();
    ws0.receive({ ...HELLO_FRAME, features: [DICTATION_INSERT_REFUSED_FEATURE, 'resume_playback'] });
    await flushMicrotasks();
    ws0.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 2 }));
    await flushMicrotasks();
    ws0.receive(SESSION_FRAME);
    await flushMicrotasks();
    ws0.receive({ type: 'audio_chunk', turn_id: 'turn-resume', index: '0', byte_len: 4, sample_rate_hz: 24_000, channels: 1 });
    ws0.receiveBinary(new Uint8Array(4));
    await flushMicrotasks();
    client.disconnect();

    let blockedDuringPending: boolean[] = [];
    const proof = { receipt_id: 'r-1', location: 0, length: 4, chars: 4, text_provable: true, binding: 'range' as const };
    client.onEvent(async (ev) => {
      events.push(ev);
      if (ev.type === 'playback_resume' && ev.state === 'started') {
        blockedDuringPending = [
          client.sendDictationHold('pressed'),
          client.sendDictationTidyRequest('d1', 'um hi'),
          client.sendDictationReview('d1', 'send'),
          client.sendDictationInserted('d1', proof),
          client.sendDictationInsertRefused('d1', { reason: 'target_changed_app' }),
          client.sendDictationErased('d1', { outcome: 'erased' }),
        ];
        await replayGate;
      }
    });

    client.connect();
    const ws1 = harnessSockets().at(-1)!;
    ws1.onopen?.();
    ws1.receive({ ...HELLO_FRAME, features: [DICTATION_INSERT_REFUSED_FEATURE, 'resume_playback'] });
    await flushMicrotasks();
    ws1.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 3 }));
    await flushMicrotasks();
    expect(blockedDuringPending).toEqual([false, false, false, false, false, false]);
    releaseReplay();
    await flushMicrotasks();

    // After start_session, full dictation round-trip works and malformed frames are ignored without closing.
    ws1.sentRaw.length = 0;
    events.length = 0;
    expect(client.sendDictationHold('pressed', { source: 'remote', delivery: 'review', alwaysLlmTidy: true })).toBe(true);
    expect(client.sendDictationHold('released', { source: 'remote', delivery: 'review', alwaysLlmTidy: true })).toBe(true);
    expect(ws1.sent).toEqual([
      { type: 'dictation_hold', state: 'pressed', literal: true, source: 'remote', delivery: 'review', always_llm_tidy: true },
      { type: 'dictation_hold', state: 'released', literal: true },
    ]);

    ws1.receive({ type: 'dictation_partial', text: 'hello', stable_chars: 3, session_id: 's1' });
    ws1.receive({ type: 'dictation_text', request_id: 'd1', text: 'hello', literal: true, source: 'hold' });
    ws1.receive({ type: 'dictation_tidy', request_id: 'd1', text: 'Hello.', guard: { kept_word_ratio: 1, deletions_only: true, passed: true } });
    ws1.receive({ type: 'dictation_review', request_id: 'd1', choice: 'plain' });
    ws1.receive({ type: 'dictation_review', request_id: 'd1', choice: 'invalid_choice' }); // malformed -> ignored
    ws1.receive({ type: 'erase_last_insert', request_id: 'd1', receipt_id: 'r-1' });
    await flushTick();
    expect(ws1.closed).toBe(false);
    expect(events.map((e) => e.type)).toEqual([
      'dictation_partial',
      'dictation_text',
      'dictation_tidy',
      'dictation_review',
      'erase_last_insert',
    ]);

    ws1.sentRaw.length = 0;
    expect(client.sendDictationTidyRequest('d1', 'um hello', 'coding', true)).toBe(true);
    expect(client.sendDictationReview('d1', 'send')).toBe(true);
    expect(client.sendDictationInserted('d1', proof)).toBe(true);
    expect(client.sendDictationInsertRefused('d1', { reason: 'target_changed_app', expected: 'a.b', actual: 'c.d' })).toBe(true);
    expect(client.sendDictationErased('d1', { outcome: 'garbage' })).toBe(true);
    expect(ws1.sent).toEqual([
      { type: 'dictation_tidy_request', request_id: 'd1', text: 'um hello', style: 'coding', always_llm_tidy: true },
      { type: 'dictation_review', request_id: 'd1', choice: 'send' },
      { type: 'dictation_inserted', request_id: 'd1', proof },
      { type: 'dictation_inserted', request_id: 'd1', refused: { reason: 'target_changed_app', expected: 'a.b', actual: 'c.d' } },
      { type: 'dictation_erased', request_id: 'd1', outcome: 'failed' },
    ]);

    // 2c. Reconnect to an older gateway without dictation_insert_refused: refusal is NOT sent on wire.
    client.disconnect();
    client.connect();
    const ws2 = harnessSockets().at(-1)!;
    ws2.onopen?.();
    ws2.receive({ ...HELLO_FRAME, features: ['presence'] });
    await flushMicrotasks();
    ws2.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 4 }));
    await flushMicrotasks();
    ws2.sentRaw.length = 0;
    expect(client.sendDictationInsertRefused('d2', { reason: 'secure_field' })).toBe(false);
    expect(ws2.sent).toEqual([]);
  });

  test('speechSlotsAndReading.tla.ts model parity and regressions: SpeechSlotSession fallback order, textOnly offer suppression, reading validation, and reconnect gating', async () => {
    // 1. Offline TLA-ts model coverage across every exported action and invariant.
    assertSpeechSlotsAndReadingInvariants();
    speechSlotsAndReadingModel.ssrConfigureClient(false, 'both', false);
    speechSlotsAndReadingModel.ssrConnect();
    speechSlotsAndReadingModel.ssrRecvHello(true);
    speechSlotsAndReadingModel.ssrRecvCapabilitiesAccepted(false, false, true, true);
    assertSpeechSlotsAndReadingInvariants();
    expect(speechSlotsAndReadingModel.speechSlotsAndReadingSnapshot().ssrStage).toBe('start_session_pending');

    // Blocked while start_session_pending; throwing start_session stays pending.
    speechSlotsAndReadingModel.ssrSendClientStt(true, false);
    speechSlotsAndReadingModel.ssrSendStartRead(true, false, false);
    speechSlotsAndReadingModel.ssrSendReadingControl(true, false);
    speechSlotsAndReadingModel.ssrFinishStartSession(false);
    assertSpeechSlotsAndReadingInvariants();
    expect(speechSlotsAndReadingModel.speechSlotsAndReadingSnapshot().ssrSentClientStt).toBe(false);

    speechSlotsAndReadingModel.ssrFinishStartSession(true);
    speechSlotsAndReadingModel.ssrStartSpeechSession(false, true, true); // strict rejects client turn authority
    expect(speechSlotsAndReadingModel.speechSlotsAndReadingSnapshot().ssrSessionActive).toBe(false);
    speechSlotsAndReadingModel.ssrStartSpeechSession(false, true, false); // non-strict denies turn authority but keeps gateway
    speechSlotsAndReadingModel.ssrHandoffSlot('tts', false); // empty reason ignored
    speechSlotsAndReadingModel.ssrHandoffSlot('tts', true);
    speechSlotsAndReadingModel.ssrFailClosedAll(true);
    assertSpeechSlotsAndReadingInvariants();
    expect(speechSlotsAndReadingModel.speechSlotsAndReadingSnapshot().ssrFallbackSeq).toBe('tts_stt');
    expect(speechSlotsAndReadingModel.speechSlotsAndReadingSnapshot().ssrSuppressBinaryPcm).toBe(false);

    // Controls and reading_progress work when ready, and invalid payloads/throws are ignored.
    speechSlotsAndReadingModel.ssrSendClientStt(false, false);
    speechSlotsAndReadingModel.ssrSendClientStt(true, true);
    speechSlotsAndReadingModel.ssrSendClientStt(true, false);
    speechSlotsAndReadingModel.ssrSendStartRead(true, true, false);
    speechSlotsAndReadingModel.ssrSendStartRead(false, true, false);
    speechSlotsAndReadingModel.ssrSendReadingControl(false, false);
    speechSlotsAndReadingModel.ssrSendReadingControl(true, false);
    speechSlotsAndReadingModel.ssrRecvReadingProgress(false, false, false);
    speechSlotsAndReadingModel.ssrRecvReadingProgress(true, true, false);
    speechSlotsAndReadingModel.ssrRecvReadingProgress(true, true, true);
    assertSpeechSlotsAndReadingInvariants();
    expect(speechSlotsAndReadingModel.speechSlotsAndReadingSnapshot().ssrSentClientStt).toBe(true);
    expect(speechSlotsAndReadingModel.speechSlotsAndReadingSnapshot().ssrSentStartRead).toBe(true);
    expect(speechSlotsAndReadingModel.speechSlotsAndReadingSnapshot().ssrSentReadingControl).toBe(true);
    expect(speechSlotsAndReadingModel.speechSlotsAndReadingSnapshot().ssrSawReadingProgress).toBe(true);

    // Reconnect to older gateway without client_speech_slots clears accepted feature and blocks client_stt.
    speechSlotsAndReadingModel.ssrDisconnect();
    speechSlotsAndReadingModel.ssrConnect();
    speechSlotsAndReadingModel.ssrRecvHello(false);
    speechSlotsAndReadingModel.ssrRecvCapabilitiesAccepted(true, true, false, false);
    speechSlotsAndReadingModel.ssrSendClientStt(true, false);
    assertSpeechSlotsAndReadingInvariants();
    expect(speechSlotsAndReadingModel.speechSlotsAndReadingSnapshot().ssrSentClientStt).toBe(false);
    expect(speechSlotsAndReadingModel.speechSlotsAndReadingSnapshot().ssrAcceptedSlots).toBe(false);
    speechSlotsAndReadingModel.ssrDisconnect();
    assertSpeechSlotsAndReadingInvariants();

    // 2. Real production regressions:
    // 2a. SpeechSlotSession failClosedAllToGateway orders stt before tts and is idempotent on repeat calls.
    const session = SpeechSlotSession.start({
      client_kind: 'browser',
      stt_engine: 'whisper-tiny',
      tts_engine: 'browser-tts',
    });
    expect(session.failClosedAllToGateway('disconnect').fallback_reasons).toEqual(['stt:disconnect', 'tts:disconnect']);
    expect(session.failClosedAllToGateway('disconnect_again').fallback_reasons).toEqual(['stt:disconnect', 'tts:disconnect']);
    expect(session.suppressBinaryPcm).toBe(false);
    expect(session.turnAuthority).toBe('gateway');

    // 2b. Text-only client with speechOffer does not advertise client_speech_slots unless explicitly requested.
    const offer = createSpeechCapabilityOffer({ client_kind: 'browser', stt_engine: 'whisper-tiny', tts_engine: 'browser-tts' });
    const textOnlyClient = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'ssr-text-only',
      agent: 'operator',
      audio: null,
      speechOffer: offer,
      ownerStore: { load: () => null, save: () => {} },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(textOnlyClient);
    expect(textOnlyClient.helloWords().features).not.toContain(CLIENT_SPEECH_SLOTS_FEATURE);
    textOnlyClient.connect();
    const wsText = harnessSockets().at(-1)!;
    wsText.onopen?.();
    wsText.receive({ ...HELLO_FRAME, features: [CLIENT_SPEECH_SLOTS_FEATURE] });
    await flushMicrotasks();
    const sentHello = wsText.sent.find((f) => f.type === 'hello');
    expect(sentHello?.capabilities?.features).not.toContain(CLIENT_SPEECH_SLOTS_FEATURE);
    expect(sentHello?.capabilities?.speech_offer).toBeUndefined();

    // 2c. Voice client with speechOffer sends speech_offer, validates reading controls & reading_progress, handles throwing send & reconnect.
    const events: VoiceClientEvent[] = [];
    let saved: ClientOwnerReceipt | null = null;
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'ssr-voice',
      agent: 'operator',
      speechOffer: offer,
      ownerStore: {
        load: () => saved,
        save: (_u, r) => { saved = { ...r }; },
      },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(client);
    client.onEvent((ev) => { events.push(ev); });
    client.connect();
    const ws1 = harnessSockets().at(-1)!;
    ws1.onopen?.();
    // Pre-admission reading_progress retires socket cleanly.
    ws1.receive({
      type: 'reading_progress',
      entry_id: 'e1',
      state: 'reading',
      cursor: 0,
      segments: 2,
      words_total: 10,
      words_remaining: 10,
      position: '0/2',
    });
    await flushMicrotasks();
    expect(ws1.closed).toBe(true);
    expect(events.some((e) => e.type === 'reading_progress')).toBe(false);

    client.reconnect();
    const ws2 = harnessSockets().at(-1)!;
    ws2.onopen?.();
    ws2.receive({ ...HELLO_FRAME, features: [CLIENT_SPEECH_SLOTS_FEATURE] });
    await flushMicrotasks();
    const voiceHello = ws2.sent.find((f) => f.type === 'hello');
    expect(voiceHello?.capabilities?.speech_offer).toEqual(serializeSpeechCapabilityOffer(offer));
    ws2.receive({
      type: 'capabilities_accepted',
      input_sample_rate_hz: 16_000,
      input_channels: 1,
      binary_audio: false,
      features: [CLIENT_SPEECH_SLOTS_FEATURE],
      owner: OWNER_O1,
    });
    await flushMicrotasks();
    expect(client.hasAcceptedFeature(CLIENT_SPEECH_SLOTS_FEATURE)).toBe(true);

    // Invalid readingControl action and empty-requestId inactive reading_progress are rejected cleanly.
    ws2.sentRaw.length = 0;
    events.length = 0;
    expect(Reflect.apply(client.readingControl, client, ['bogus', 'req-1'])).toBe(false);
    expect(client.startRead({ url: 'https://example.com', text: 'both' })).toBe(false);
    expect(client.startRead({ text: '  hello world  ', requestId: '  req-r1  ' })).toBe(true);
    expect(client.readingControl('pause', '   ')).toBe(true);
    expect(client.sendClientStt('hey there')).toBe(true);
    expect(ws2.sent).toEqual([
      { type: 'start_read', text: 'hello world', request_id: 'req-r1' },
      { type: 'reading_control', action: 'pause' },
      { type: 'client_stt', is_final: true, text: 'hey there' },
    ]);

    ws2.receive({
      type: 'reading_progress',
      request_id: '',
      active: false,
      entry_id: '',
      state: 'finished',
      cursor: 0,
      segments: 0,
      words_total: 0,
      words_remaining: 0,
      position: 'none',
    });
    ws2.receive({
      type: 'reading_progress',
      request_id: 'req-r1',
      active: false,
      entry_id: '',
      state: 'finished',
      cursor: 0,
      segments: 0,
      words_total: 0,
      words_remaining: 0,
      position: 'none',
    });
    await flushTick();
    expect(events.filter((e) => e.type === 'reading_progress')).toHaveLength(1);

    // Reconnect to older gateway without client_speech_slots clears accepted feature and blocks sendClientStt.
    client.reconnect();
    const ws3 = harnessSockets().at(-1)!;
    ws3.onopen?.();
    ws3.receive({ ...HELLO_FRAME, features: [] });
    await flushMicrotasks();
    ws3.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 2 }));
    await flushMicrotasks();
    expect(client.hasAcceptedFeature(CLIENT_SPEECH_SLOTS_FEATURE)).toBe(false);
    expect(client.sendClientStt('blocked-after-reconnect')).toBe(false);
  });

  test('retiringContextSlot.tla.ts model parity: concurrent add/wait/settle/timeout/cancel and budget exhaustion with unsettled entry', () => {
    assertRetiringContextSlotInvariants();
    // Scenario: E1 added at t=0 (deadline 2), W1 starts at t=0 (budgetEnd 2), W2 sync-cancels at t=0.
    retiringContextSlotModel.rcsAdd(1);
    retiringContextSlotModel.rcsStartWait(1, false);
    retiringContextSlotModel.rcsStartWait(2, true);
    assertRetiringContextSlotInvariants();
    expect(retiringContextSlotModel.retiringContextSlotSnapshot().rcsW2State).toBe('done_cancelled');

    // Mid-wait at t=1: E2 added (deadline 3). At t=2 (W1's budgetEnd): E1 settles (rejected),
    // leaving E2 unsettled -> W1 MUST exit done_slow (never false done_settled) with 0 timers!
    retiringContextSlotModel.rcsAdvanceTick();
    retiringContextSlotModel.rcsAdd(2);
    retiringContextSlotModel.rcsAdvanceTick();
    retiringContextSlotModel.rcsEntrySettle(1);
    retiringContextSlotModel.rcsCompleteWaitBatch(1);
    assertRetiringContextSlotInvariants();
    const snap = retiringContextSlotModel.retiringContextSlotSnapshot();
    expect(snap.rcsW1State).toBe('done_slow');
    expect(snap.rcsW1Timer1).toBe(false);
    expect(snap.rcsW1Timer2).toBe(false);
    expect(snap.rcsE2State).toBe('pending');
    retiringContextSlotModel.rcsCancelWait(1);
    retiringContextSlotModel.rcsEntryTimerFire(1, 2);
    retiringContextSlotModel.rcsEntrySettle(2);
    assertRetiringContextSlotInvariants();
    expect(retiringContextSlotModel.retiringContextSlotSnapshot().rcsE2State).toBe('settled');
  });

  test('herdrAndTools.tla.ts model parity and regressions: empty-session Herdr rejection, tool_receipt/invokeTool bounds, avatar rig/vocab/offer lifecycle', async () => {
    // 1. Offline TLA-ts model run across reconnect, session transitions, startSessionPending, throwing ws.send, and rig toggling.
    herdrAndToolsModel.htConnect();
    herdrAndToolsModel.htRecvHello(true);
    herdrAndToolsModel.htRecvCapabilitiesAccepted(true);
    herdrAndToolsModel.htInvokeTool(true, false);
    herdrAndToolsModel.htConfirmHerdr('focus', 0, true, false);
    assertHerdrAndToolsInvariants();
    expect(herdrAndToolsModel.herdrAndToolsSnapshot().htToolPending).toBe(false);

    herdrAndToolsModel.htFinishStartSession(true);
    herdrAndToolsModel.htFinishStartSession(false);
    herdrAndToolsModel.htRecvHerdrChallenge('focus', 0, true);
    herdrAndToolsModel.htConfirmHerdr('focus', 0, true, false);
    assertHerdrAndToolsInvariants();
    expect(herdrAndToolsModel.herdrAndToolsSnapshot().htFocusChallengeSession).toBe(0);

    herdrAndToolsModel.htRecvSessionStarted(1);
    herdrAndToolsModel.htRecvHerdrChallenge('focus', 1, true);
    herdrAndToolsModel.htRecvHerdrChallenge('cmd', 1, true);
    herdrAndToolsModel.htConfirmHerdr('focus', 1, true, false);
    herdrAndToolsModel.htConfirmHerdr('cmd', 1, true, false);
    herdrAndToolsModel.htInvokeTool(true, false);
    herdrAndToolsModel.htRecvToolReceipt(false);
    expect(herdrAndToolsModel.herdrAndToolsSnapshot().htToolPending).toBe(true);
    herdrAndToolsModel.htRecvToolReceipt(true);
    herdrAndToolsModel.htSetRigPresent(false);
    herdrAndToolsModel.htRecvAvatarAction(true, true, false);
    expect(herdrAndToolsModel.herdrAndToolsSnapshot().htLastAvatarReceipt).toBe('refused_no_rig');
    herdrAndToolsModel.htRedeclareAvatarVocab(2, true, false);
    herdrAndToolsModel.htSendAvatarAction(true, false);
    herdrAndToolsModel.htRecvAvatarForwarded();
    assertHerdrAndToolsInvariants();

    herdrAndToolsModel.htRecvSessionEnded();
    herdrAndToolsModel.htConfirmHerdr('focus', 1, true, false);
    assertHerdrAndToolsInvariants();
    expect(herdrAndToolsModel.herdrAndToolsSnapshot().htFocusConfirmed).toBe(false);

    herdrAndToolsModel.htDisconnect();
    assertHerdrAndToolsInvariants();
    herdrAndToolsModel.htConnect();
    herdrAndToolsModel.htRecvHello(false);
    herdrAndToolsModel.htRecvCapabilitiesAccepted(false);
    herdrAndToolsModel.htSendAvatarAction(true, false);
    herdrAndToolsModel.htRedeclareAvatarVocab(1, true, false);
    assertHerdrAndToolsInvariants();
    herdrAndToolsModel.htDisconnect();
    assertHerdrAndToolsInvariants();

    // 2. Runtime parity & regressions on VoiceGatewayClient.
    const events: VoiceClientEvent[] = [];
    const traces: Array<{ event: string; data?: VoiceDiagnosticRecord }> = [];
    let saved: ClientOwnerReceipt | null = null;
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'ht-parity',
      agent: 'operator',
      avatarActions: ['play_animation', 'clear'],
      avatarVocabulary: { play_animation: ['idle'] },
      ownerStore: {
        load: () => saved,
        save: (_u, r) => { saved = { ...r }; },
      },
      onTrace: (event, data) => { traces.push({ event, data }); },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(client);
    client.onEvent((ev) => { events.push(ev); });
    client.connect();
    const ws1 = harnessSockets().at(-1)!;
    ws1.onopen?.();
    ws1.receive({
      ...HELLO_FRAME,
      features: ['avatar_action', 'avatar_receipt', 'avatar_redeclare'],
    });
    await flushMicrotasks();
    ws1.receive(ACCEPTED_FRAME(OWNER_O1));
    await flushMicrotasks();

    // Regression: before session_started (this.sessionId === ''), empty-sessionId Herdr challenges & confirmations MUST be rejected.
    ws1.sentRaw.length = 0;
    events.length = 0;
    ws1.receive({
      type: 'herdr_pane_focus_confirmation_requested',
      action: 'herdr.pane.focus',
      capability: 'herdr.pane.focus',
      pane_id: 'ws:p1',
      session_id: '',
      nonce: 'n-empty',
      expires_at_ms: 1_725_000_000_000,
    });
    ws1.receive({
      type: 'herdr_command_confirmation_requested',
      action: 'herdr.pane.command',
      capability: 'herdr.pane.command',
      ownership_id: 'own-1',
      recipe: 'working_directory',
      pane_id: 'ws:p1',
      session_id: '',
      nonce: 'n-empty-2',
      expires_at_ms: 1_725_000_000_000,
    });
    await flushTick();
    expect(events).toEqual([]);
    expect(client.confirmHerdrPaneFocus({
      action: 'herdr.pane.focus',
      capability: 'herdr.pane.focus',
      paneId: 'ws:p1',
      sessionId: '',
      nonce: 'n-empty',
      expiresAtMs: 1_725_000_000_000,
    }, true)).toBe(false);
    expect(client.confirmHerdrCommand({
      action: 'herdr.pane.command',
      capability: 'herdr.pane.command',
      ownershipId: 'own-1',
      recipe: 'working_directory',
      paneId: 'ws:p1',
      sessionId: '',
      nonce: 'n-empty-2',
      expiresAtMs: 1_725_000_000_000,
    }, true)).toBe(false);

    // Regression: invokeTool trims and enforces 1..64 bounds; whitespace-only / oversized inputs rejected; bad tool_receipt rejected.
    expect(client.invokeTool('   ', {}, 'req-1')).toBe(false);
    expect(client.invokeTool('x'.repeat(65), {}, 'req-1')).toBe(false);
    expect(client.invokeTool('pi_fleet_status', {}, '   ')).toBe(false);
    expect(client.invokeTool('pi_fleet_status', {}, 'r'.repeat(65))).toBe(false);
    expect(client.invokeTool('  pi_fleet_status  ', { a: 1 }, '  req-ok  ', 15)).toBe(true);
    expect(ws1.sent).toEqual([{
      type: 'invoke_tool',
      name: 'pi_fleet_status',
      input: { a: 1 },
      request_id: 'req-ok',
      timeout_secs: 15,
    }]);

    ws1.receive({ type: 'tool_receipt', request_id: '   ', tool: 'pi_fleet_status', ok: true, ms: 5 });
    ws1.receive({ type: 'tool_receipt', request_id: 'req-ok', tool: 'pi_fleet_status', ok: true, ms: -1 });
    ws1.receive({ type: 'tool_receipt', request_id: 'req-ok', tool: 'pi_fleet_status', ok: true, ms: 12, code: 123, message: { bad: true } });
    await flushTick();
    expect(events.filter((e) => e.type === 'tool_receipt')).toEqual([{
      type: 'tool_receipt',
      requestId: 'req-ok',
      tool: 'pi_fleet_status',
      ok: true,
      ms: 12,
      code: null,
      message: null,
      details: null,
    }]);

    // Regression: malformed redeclareAvatarVocabulary never throws; rig absent refuses with no_rig; avatar_forwarded normalizes malformed fields.
    expect(Reflect.apply(client.redeclareAvatarVocabulary, client, [null])).toBe(false);
    expect(Reflect.apply(client.redeclareAvatarVocabulary, client, [[]])).toBe(false);
    client.setAvatarRigPresent(false);
    ws1.sentRaw.length = 0;
    ws1.receive({ type: 'avatar_action', action: { type: 'clear' }, action_id: 'act-1' });
    ws1.receive({ type: 'avatar_forwarded', session_id: 'other', outcome: 'bogus_outcome' });
    await flushTick();
    expect(ws1.sent).toEqual([{ type: 'avatar_receipt', action_id: 'act-1', verb: 'clear', outcome: 'refused', reason: 'no_rig' }]);
    expect(events.at(-1)).toMatchObject({ type: 'avatar_forwarded', sessionId: 'other', outcome: 'gone' });

    // Bind session -> Herdr confirmation works, then session_ended invalidates it; disconnect clears stale gatewayFeatures.
    ws1.receive(SESSION_FRAME);
    await flushTick();
    const validChallenge = {
      action: 'herdr.pane.focus' as const,
      capability: 'herdr.pane.focus' as const,
      paneId: 'ws:p1',
      sessionId: SESSION_FRAME.session_id,
      nonce: 'n-live',
      expiresAtMs: 1_725_000_000_000,
    };
    expect(client.confirmHerdrPaneFocus({ ...validChallenge, expiresAtMs: -1 }, true)).toBe(false);
    expect(client.confirmHerdrPaneFocus(validChallenge, true)).toBe(true);
    ws1.receive({ type: 'session_ended' });
    await flushTick();
    expect(client.confirmHerdrPaneFocus(validChallenge, true)).toBe(false);

    expect(client.offersControl('avatar_action')).toBe(true);
    client.disconnect();
    expect(client.offersControl('avatar_action')).toBe(false);
    expect(client.offersControl('avatar_redeclare')).toBe(false);
    expect(traces.some((t) => t.event === 'tool_receipt_invalid')).toBe(true);
  });

  test('wakeRelayAndPeerControls.tla.ts model parity and regressions: feature-gated wake_token/wake_relay/peer_message_send/needs_you_answer across reconnects', async () => {
    // 1. Offline TLA-ts model coverage across all offering profiles and reconnects.
    wakeRelayAndPeerControlsModel.wrpToggleWebPushDeclared();
    wakeRelayAndPeerControlsModel.wrpToggleWebPushDeclared();
    wakeRelayAndPeerControlsModel.wrpQueryOffersControl('wake_token');
    wakeRelayAndPeerControlsModel.wrpConnect();
    wakeRelayAndPeerControlsModel.wrpRecvHello('full');
    wakeRelayAndPeerControlsModel.wrpRecvCapabilitiesAccepted();
    wakeRelayAndPeerControlsModel.wrpRecvWebPushKey(true);
    wakeRelayAndPeerControlsModel.wrpRegisterWebPush('invalid', false);
    wakeRelayAndPeerControlsModel.wrpRegisterWebPush('valid', false);
    wakeRelayAndPeerControlsModel.wrpTryAdditiveControl('wake_relay', false);
    wakeRelayAndPeerControlsModel.wrpTryAdditiveControl('peer_message_send', false);
    wakeRelayAndPeerControlsModel.wrpTryAdditiveControl('needs_you_answer', false);
    assertWakeRelayAndPeerControlsInvariants();
    expect(wakeRelayAndPeerControlsModel.wakeRelayAndPeerControlsSnapshot()).toMatchObject({
      wrpWakeTokenState: 'registered',
      wrpWakeRelaySent: true,
      wrpPeerMsgSent: true,
      wrpNeedsYouSent: true,
    });

    wakeRelayAndPeerControlsModel.wrpDisconnect();
    wakeRelayAndPeerControlsModel.wrpQueryOffersControl('wake_relay');
    wakeRelayAndPeerControlsModel.wrpQueryOffersControl('peer_message_send');
    wakeRelayAndPeerControlsModel.wrpQueryOffersControl('needs_you_answer');
    assertWakeRelayAndPeerControlsInvariants();

    wakeRelayAndPeerControlsModel.wrpConnect();
    wakeRelayAndPeerControlsModel.wrpRecvHello('web_push_only');
    wakeRelayAndPeerControlsModel.wrpRecvCapabilitiesAccepted();
    wakeRelayAndPeerControlsModel.wrpRegisterWebPush('valid', false);
    wakeRelayAndPeerControlsModel.wrpTryAdditiveControl('wake_relay', false);
    assertWakeRelayAndPeerControlsInvariants();
    expect(wakeRelayAndPeerControlsModel.wakeRelayAndPeerControlsSnapshot()).toMatchObject({
      wrpWakeTokenState: 'none',
      wrpTracedWakeToken: true,
      wrpTracedWakeRelay: true,
    });
    wakeRelayAndPeerControlsModel.wrpDisconnect();
    assertWakeRelayAndPeerControlsInvariants();

    // 2. Runtime parity & regressions: OFFERED_CONTROLS map, stale gatewayFeatures cleared on disconnect/reconnect, endpoint validation.
    expect(OFFERED_CONTROLS.wake_token).toBe('wake_token');
    expect(OFFERED_CONTROLS.wake_relay).toBe('wake_relay');
    expect(OFFERED_CONTROLS.peer_message_send).toBe('peer_messages');
    expect(OFFERED_CONTROLS.needs_you_answer).toBe('needs_you');
    expect(controlOffered('wake_relay', new Set())).toBe(false);
    expect(controlOffered('peer_message_send', new Set(['peer_messages']))).toBe(true);
    expect(controlOffered('needs_you_answer', new Set(['needs_you']))).toBe(true);

    let saved: ClientOwnerReceipt | null = null;
    const traces: Array<{ event: string; data?: VoiceDiagnosticRecord }> = [];
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'wrp-parity',
      agent: 'operator',
      webPush: true,
      ownerStore: {
        load: () => saved,
        save: (_u, r) => { saved = { ...r }; },
      },
      onTrace: (event, data) => { traces.push({ event, data }); },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(client);

    // Before hello: none of the four additive controls are offered.
    expect(client.offersControl('wake_token')).toBe(false);
    expect(client.offersControl('wake_relay')).toBe(false);
    expect(client.offersControl('peer_message_send')).toBe(false);
    expect(client.offersControl('needs_you_answer')).toBe(false);

    // Conn 1: full feature offer.
    client.connect();
    const ws1 = harnessSockets().at(-1)!;
    ws1.onopen?.();
    ws1.receive({
      ...HELLO_FRAME,
      features: ['web_push', 'wake_token', 'wake_relay', 'peer_messages', 'needs_you'],
    });
    await flushMicrotasks();
    ws1.receive(ACCEPTED_FRAME(OWNER_O1));
    await flushMicrotasks();

    expect(client.offersControl('wake_token')).toBe(true);
    expect(client.offersControl('wake_relay')).toBe(true);
    expect(client.offersControl('peer_message_send')).toBe(true);
    expect(client.offersControl('needs_you_answer')).toBe(true);

    // Regression: registerWebPush rejects malformed/non-https/credentialed endpoints fail-closed before sending wake_token.
    ws1.sentRaw.length = 0;
    expect(client.registerWebPush('')).toBe(false);
    expect(client.registerWebPush('http://insecure.example/sub')).toBe(false);
    expect(client.registerWebPush('https://user:pass@push.example/sub')).toBe(false);
    expect(client.registerWebPush('https://push.example/sub\r\n')).toBe(false);
    expect(ws1.sent).toEqual([]);
    expect(client.registerWebPush('https://push.example/sub')).toBe(true);
    expect(client.registerWebPush(null)).toBe(true);
    expect(ws1.sent).toEqual([
      { type: 'wake_token', kind: 'webpush', token: 'https://push.example/sub' },
      { type: 'wake_token', kind: 'webpush', token: null },
    ]);

    // Regression: disconnect immediately clears stale gatewayFeatures (never leaks offers across reconnect!).
    client.disconnect();
    expect(client.offersControl('wake_token')).toBe(false);
    expect(client.offersControl('wake_relay')).toBe(false);
    expect(client.offersControl('peer_message_send')).toBe(false);
    expect(client.offersControl('needs_you_answer')).toBe(false);

    // Conn 2: gateway offers web_push WITHOUT wake_token, and peer_messages WITHOUT wake_relay/needs_you.
    client.connect();
    const ws2 = harnessSockets().at(-1)!;
    ws2.onopen?.();
    ws2.receive({ ...HELLO_FRAME, features: ['web_push', 'peer_messages'] });
    await flushMicrotasks();
    ws2.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 2 }));
    await flushMicrotasks();

    expect(client.offersControl('wake_token')).toBe(false);
    expect(client.offersControl('wake_relay')).toBe(false);
    expect(client.offersControl('peer_message_send')).toBe(true);
    expect(client.offersControl('needs_you_answer')).toBe(false);

    // registerWebPush blocked by controlOffered('wake_token') and traced once.
    ws2.sentRaw.length = 0;
    expect(client.registerWebPush('https://push.example/sub')).toBe(false);
    expect(client.registerWebPush('https://push.example/sub')).toBe(false);
    expect(ws2.sent).toEqual([]);
    expect(traces.filter((t) => t.event === 'control_not_offered' && t.data?.type === 'wake_token')).toHaveLength(1);
  });

  test('signedApprovalAndQueueSteer.tla.ts model parity and regressions: bounds, startSessionPending, state snapshot restoration, and failed-send cursor preservation', async () => {
    // 1. Offline TLA-ts model coverage across reconnects, offers, approval restoration, and failed sends.
    signedApprovalAndQueueSteerModel.saConnect();
    signedApprovalAndQueueSteerModel.saRecvHello(true, true);
    signedApprovalAndQueueSteerModel.saRecvCapabilitiesAccepted(true);
    // During start_session_pending: turn controls blocked, owner-scoped approvals allowed.
    signedApprovalAndQueueSteerModel.saSendQueueSteer(true, false);
    signedApprovalAndQueueSteerModel.saSendTalkHold('pressed', false);
    signedApprovalAndQueueSteerModel.saSendCall(false);
    signedApprovalAndQueueSteerModel.saSendInterrupt(false);
    signedApprovalAndQueueSteerModel.saRecvStateSnapshot(1, true);
    signedApprovalAndQueueSteerModel.saRedeemApproval(true, false);
    assertSignedApprovalAndQueueSteerInvariants();
    expect(signedApprovalAndQueueSteerModel.signedApprovalAndQueueSteerSnapshot()).toMatchObject({
      saStage: 'start_session_pending',
      saPendingApproval: 1,
      saSteerSent: false,
      saTalkHoldPressed: false,
      saCallSent: false,
      saInterrupted: false,
    });

    signedApprovalAndQueueSteerModel.saFinishStartSession(false);
    signedApprovalAndQueueSteerModel.saNoteReplyChunk();
    signedApprovalAndQueueSteerModel.saSendInterrupt(true);
    signedApprovalAndQueueSteerModel.saSendTalkHold('invalid', false);
    signedApprovalAndQueueSteerModel.saSendTalkHold('pressed', true);
    assertSignedApprovalAndQueueSteerInvariants();
    expect(signedApprovalAndQueueSteerModel.signedApprovalAndQueueSteerSnapshot().saHasReplyCursor).toBe(true);

    signedApprovalAndQueueSteerModel.saSendQueueSteer(false, false);
    signedApprovalAndQueueSteerModel.saSendQueueSteer(true, false);
    signedApprovalAndQueueSteerModel.saSendQueueClear(false);
    signedApprovalAndQueueSteerModel.saSendCall(false);
    signedApprovalAndQueueSteerModel.saSendTalkHold('pressed', false);
    signedApprovalAndQueueSteerModel.saSendTalkHold('released', false);
    signedApprovalAndQueueSteerModel.saRecvSignedApproval(1, 'approved', true);
    signedApprovalAndQueueSteerModel.saRecvSignedApproval(2, 'pending', false);
    signedApprovalAndQueueSteerModel.saDenyApproval(false, false);
    signedApprovalAndQueueSteerModel.saDenyApproval(true, false);
    assertSignedApprovalAndQueueSteerInvariants();

    signedApprovalAndQueueSteerModel.saDisconnect();
    assertSignedApprovalAndQueueSteerInvariants();

    // Reconnect to gateway without steer_queue or talk_hold offers: stale offers must never leak.
    signedApprovalAndQueueSteerModel.saConnect();
    signedApprovalAndQueueSteerModel.saRecvHello(false, false);
    signedApprovalAndQueueSteerModel.saRecvCapabilitiesAccepted(false);
    signedApprovalAndQueueSteerModel.saSendQueueSteer(true, false);
    signedApprovalAndQueueSteerModel.saSendQueueClear(false);
    signedApprovalAndQueueSteerModel.saSendTalkHold('pressed', false);
    signedApprovalAndQueueSteerModel.saSendInterrupt(false);
    signedApprovalAndQueueSteerModel.saRecvStateSnapshot(2, false);
    assertSignedApprovalAndQueueSteerInvariants();
    expect(signedApprovalAndQueueSteerModel.signedApprovalAndQueueSteerSnapshot()).toMatchObject({
      saOffersSteerQueue: false,
      saOffersTalkHold: false,
      saSteerSent: false,
      saQueueCleared: false,
      saTalkHoldPressed: false,
      saPendingApproval: 0,
    });
    signedApprovalAndQueueSteerModel.saDisconnect();
    assertSignedApprovalAndQueueSteerInvariants();

    // 2. Runtime parity & regressions on VoiceGatewayClient.
    let saved: ClientOwnerReceipt | null = null;
    const events: VoiceClientEvent[] = [];
    const traces: Array<{ event: string; data?: VoiceDiagnosticRecord }> = [];
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'sa-qs-parity',
      agent: 'operator',
      resumeReplies: true,
      ownerStore: {
        load: () => saved,
        save: (_u, r) => { saved = { ...r }; },
      },
      onTrace: (event, data) => { traces.push({ event, data }); },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(client);
    client.onEvent((ev) => { events.push(ev); });

    client.connect();
    const ws1 = harnessSockets().at(-1)!;
    ws1.onopen?.();
    ws1.receive({ ...HELLO_FRAME, features: ['steer_queue', 'talk_hold', 'resume_playback'] });
    await flushMicrotasks();
    ws1.receive(ACCEPTED_FRAME(OWNER_O1));
    await flushMicrotasks();
    ws1.receive(SESSION_FRAME);
    await flushMicrotasks();

    ws1.sentRaw.length = 0;
    events.length = 0;

    // Regression: redeemSignedApproval & denySignedApproval enforce gateway byte bounds, inline safety, and exact 4 fields (no key smuggling / type override).
    const validRedemption = { id: 'a7deadbeef', nonce: '0f'.repeat(32), exp: 1_788_747_882, sig: 'MEUCIQ==' };
    expect(client.redeemSignedApproval({ ...validRedemption, id: '' })).toBe(false);
    expect(client.redeemSignedApproval({ ...validRedemption, id: 'x'.repeat(129) })).toBe(false);
    expect(client.redeemSignedApproval({ ...validRedemption, id: 'bad\nid' })).toBe(false);
    expect(client.redeemSignedApproval({ ...validRedemption, nonce: '   ' })).toBe(false);
    expect(client.redeemSignedApproval({ ...validRedemption, nonce: 'n'.repeat(257) })).toBe(false);
    expect(client.redeemSignedApproval({ ...validRedemption, exp: -1 })).toBe(false);
    expect(client.redeemSignedApproval({ ...validRedemption, exp: Number.NaN })).toBe(false);
    expect(client.redeemSignedApproval({ ...validRedemption, sig: '' })).toBe(false);
    expect(client.redeemSignedApproval({ ...validRedemption, sig: 's'.repeat(4097) })).toBe(false);
    expect(Reflect.apply(client.redeemSignedApproval, client, [null])).toBe(false);
    expect(client.denySignedApproval('')).toBe(false);
    expect(client.denySignedApproval('   ')).toBe(false);
    expect(client.denySignedApproval('x'.repeat(129))).toBe(false);
    expect(client.denySignedApproval('bad\rid')).toBe(false);
    expect(ws1.sent).toEqual([]);

    // Smuggled extra keys (including a malicious `type`) must never overwrite or leak onto the wire.
    const pollutedRedemption = Object.assign({ type: 'end_session', extra: 'drop' }, validRedemption);
    expect(client.redeemSignedApproval(pollutedRedemption)).toBe(true);
    expect(client.denySignedApproval('a7deadbeef')).toBe(true);
    expect(ws1.sent).toEqual([
      { type: 'approval_redeem', ...validRedemption },
      { type: 'approval_deny', id: 'a7deadbeef' },
    ]);

    // Regression: sendQueueSteer trims and enforces 1..2000 char bounds; sendTalkHold rejects invalid edge words.
    ws1.sentRaw.length = 0;
    expect(client.sendQueueSteer('')).toBe(false);
    expect(client.sendQueueSteer('   \t  ')).toBe(false);
    expect(client.sendQueueSteer('x'.repeat(2001))).toBe(false);
    expect(Reflect.apply(client.sendTalkHold, client, ['held'])).toBe(false);
    expect(ws1.sent).toEqual([]);
    expect(client.sendQueueSteer('  focus on tests  ', true)).toBe(true);
    expect(client.sendQueueClear()).toBe(true);
    expect(client.sendTalkHold('pressed')).toBe(true);
    expect(client.sendTalkHold('released')).toBe(true);
    expect(client.call()).toBe(true);
    expect(ws1.sent).toEqual([
      { type: 'queue_steer', text: 'focus on tests', follow_up: true },
      { type: 'queue_clear' },
      { type: 'talk_hold', state: 'pressed' },
      { type: 'talk_hold', state: 'released' },
      { type: 'call' },
    ]);

    // Regression: malformed signed_approval events are dropped; state snapshot strips invalid pending signed_approval while preserving valid restoration.
    ws1.receive({ type: 'signed_approval', id: '', words: 'golden mountain', state: 'pending', deadline_ms: 1 });
    ws1.receive({ type: 'signed_approval', id: 'a1', words: 'golden mountain', state: 'bogus', deadline_ms: 1 });
    ws1.receive({ type: 'signed_approval', id: 'a1', words: 'golden mountain', state: 'pending', deadline_ms: -5 });
    ws1.receive({
      type: 'state',
      presence: null,
      chips: [],
      mood_current: null,
      features: [],
      seq: 1,
      at_ms: 1_788_747_842_131,
      signed_approval: { id: '', words: 'bad', deadline_ms: -1 },
    });
    ws1.receive({
      type: 'state',
      presence: null,
      chips: [],
      mood_current: null,
      features: [],
      seq: 2,
      at_ms: 1_788_747_842_200,
      signed_approval: { id: 'a7deadbeef', words: 'golden mountain', deadline_ms: 1_788_747_902_131 },
    });
    await flushTick();
    expect(events.filter((e) => e.type === 'signed_approval')).toEqual([]);
    const stateEvents = events.filter((e) => e.type === 'state');
    expect(stateEvents).toHaveLength(2);
    expect(stateEvents[0]?.type === 'state' ? stateEvents[0].state.signed_approval : 'bad').toBeUndefined();
    expect(stateEvents[1]?.type === 'state' ? stateEvents[1].state.signed_approval : null).toEqual({
      id: 'a7deadbeef',
      words: 'golden mountain',
      deadline_ms: 1_788_747_902_131,
    });
    expect(traces.some((t) => t.event === 'signed_approval_invalid')).toBe(true);
    expect(traces.some((t) => t.event === 'state_signed_approval_invalid')).toBe(true);

    // Regression: failed interrupt() (throwing ws.send) must NOT wipe replyCursor, so reconnect still asks resume_playback!
    ws1.receive({
      type: 'audio_chunk',
      turn_id: 'turn-keep',
      index: '0',
      byte_len: 4,
      sample_rate_hz: 24_000,
      channels: 1,
    });
    ws1.receiveBinary(new Uint8Array(4));
    await flushMicrotasks();
    ws1.send = () => {
      throw new Error('transient send failure');
    };
    expect(client.interrupt()).toBe(false);
    expect(client.sendTalkHold('pressed')).toBe(false);

    // Reconnect to a gateway that no longer offers steer_queue or talk_hold.
    client.disconnect();
    client.connect();
    const ws2 = harnessSockets().at(-1)!;
    ws2.onopen?.();
    ws2.receive({ ...HELLO_FRAME, features: ['resume_playback'] });
    await flushMicrotasks();
    ws2.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 2 }));
    await flushMicrotasks();
    // replyCursor survived the failed interrupt() and requested replay on reconnect!
    expect(ws2.sent.filter((f) => f.type === 'resume_playback')).toEqual([
      { type: 'resume_playback', turn_id: 'turn-keep', next_seq: 1 },
    ]);
    // Stale steer_queue / talk_hold offers did NOT leak across reconnect.
    ws2.sentRaw.length = 0;
    expect(client.sendQueueSteer('late steer')).toBe(false);
    expect(client.sendQueueClear()).toBe(false);
    expect(client.sendTalkHold('pressed')).toBe(false);
    expect(ws2.sent).toEqual([]);
  });

  test('presentationAndRenderReceipts.tla.ts model parity and regressions: redeclareAvatarVocabulary send-failure retry, render receipts, chip_tap, and declared-feature events', async () => {
    // 1. Offline TLA-ts model coverage across declarations, offers, render receipts, and vocabulary send-failure retry.
    presentationAndRenderReceiptsModel.prrToggleDeclaredFeatures();
    presentationAndRenderReceiptsModel.prrToggleDeclaredFeatures();
    presentationAndRenderReceiptsModel.prrConnect();
    presentationAndRenderReceiptsModel.prrRecvHello('all', false);
    presentationAndRenderReceiptsModel.prrRecvCapabilitiesAccepted(true, false);
    presentationAndRenderReceiptsModel.prrTapChip(true, false);
    assertPresentationAndRenderReceiptsInvariants();
    expect(presentationAndRenderReceiptsModel.presentationAndRenderReceiptsSnapshot().prrChipTapSent).toBe(false);
    presentationAndRenderReceiptsModel.prrFinishStartSession(false);
    // Transient send failure on redeclareAvatarVocab(2) must NOT poison subsequent retry of vocab 2!
    presentationAndRenderReceiptsModel.prrRedeclareAvatarVocab(2, true, true);
    assertPresentationAndRenderReceiptsInvariants();
    expect(presentationAndRenderReceiptsModel.presentationAndRenderReceiptsSnapshot()).toMatchObject({
      prrLocalVocab: 2,
      prrSentVocab: 1,
      prrVocabRetryPending: true,
    });
    presentationAndRenderReceiptsModel.prrRedeclareAvatarVocab(2, true, false);
    assertPresentationAndRenderReceiptsInvariants();
    expect(presentationAndRenderReceiptsModel.presentationAndRenderReceiptsSnapshot()).toMatchObject({
      prrLocalVocab: 2,
      prrSentVocab: 2,
      prrVocabRetryPending: false,
    });
    // Render, malformed render drop, manual receipt, chip tap, and declared feature events.
    presentationAndRenderReceiptsModel.prrRecvRender(true, true, false);
    presentationAndRenderReceiptsModel.prrRecvRender(false, true, false);
    presentationAndRenderReceiptsModel.prrSendRenderReceipt('drawn', true);
    presentationAndRenderReceiptsModel.prrSendRenderReceipt('drawn', false);
    presentationAndRenderReceiptsModel.prrTapChip(false, false);
    presentationAndRenderReceiptsModel.prrTapChip(true, false);
    presentationAndRenderReceiptsModel.prrRecvDeclaredFeatureEvent('announce_cue', true);
    presentationAndRenderReceiptsModel.prrRecvDeclaredFeatureEvent('panel_control', true);
    presentationAndRenderReceiptsModel.prrRecvDeclaredFeatureEvent('laughter', true);
    assertPresentationAndRenderReceiptsInvariants();
    presentationAndRenderReceiptsModel.prrDisconnect();
    assertPresentationAndRenderReceiptsInvariants();

    // Conn 2: no offers -> receipts/taps/redeclare suppressed cleanly.
    presentationAndRenderReceiptsModel.prrConnect();
    presentationAndRenderReceiptsModel.prrRecvHello('none', false);
    presentationAndRenderReceiptsModel.prrRecvCapabilitiesAccepted(false, false);
    presentationAndRenderReceiptsModel.prrSendRenderReceipt('refused', false);
    presentationAndRenderReceiptsModel.prrTapChip(true, false);
    presentationAndRenderReceiptsModel.prrRedeclareAvatarVocab(1, true, false);
    assertPresentationAndRenderReceiptsInvariants();
    presentationAndRenderReceiptsModel.prrDisconnect();
    assertPresentationAndRenderReceiptsInvariants();

    // 2. Runtime parity & regressions on VoiceGatewayClient.
    let saved: ClientOwnerReceipt | null = null;
    const events: VoiceClientEvent[] = [];
    const traces: Array<{ event: string; data?: VoiceDiagnosticRecord }> = [];
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'prr-parity',
      agent: 'operator',
      chipTap: true,
      announceCue: true,
      panelControl: true,
      laughter: true,
      avatarActions: ['play_animation', 'clear'],
      avatarVocabulary: { play_animation: ['idle'] },
      ownerStore: {
        load: () => saved,
        save: (_u, r) => { saved = { ...r }; },
      },
      onTrace: (event, data) => { traces.push({ event, data }); },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(client);
    client.onEvent((ev) => { events.push(ev); });

    client.connect();
    const ws1 = harnessSockets().at(-1)!;
    ws1.onopen?.();
    ws1.receive({
      ...HELLO_FRAME,
      features: ['render_receipt', 'chip_tap', 'avatar_redeclare', 'announce_cue', 'panel_control', 'laughter'],
    });
    await flushMicrotasks();
    ws1.receive(ACCEPTED_FRAME(OWNER_O1));
    await flushMicrotasks();
    ws1.receive(SESSION_FRAME);
    await flushMicrotasks();

    // Regression 1: transient throwing ws.send in redeclareAvatarVocabulary MUST NOT poison subsequent retry!
    ws1.sentRaw.length = 0;
    let failSend = true;
    const origSend = ws1.send.bind(ws1);
    ws1.send = (data: string | ArrayBuffer) => {
      if (failSend) throw new Error('transient ws write failure');
      origSend(data);
    };
    const nextVocab = { play_animation: ['idle', 'pounce'], presence_draws_tools: true };
    expect(client.redeclareAvatarVocabulary(nextVocab)).toBe(false);
    expect(ws1.sent).toEqual([]);

    // Also verify sendRenderReceipt does NOT emit a false render_receipt_sent trace when ws.send throws or inputs are null.
    traces.length = 0;
    expect(client.sendRenderReceipt('rnd-1', 'bar.v1', { outcome: 'drawn' })).toBe(false);
    expect(Reflect.apply(client.sendRenderReceipt, client, [null, 'bar.v1', { outcome: 'drawn' }])).toBe(false);
    expect(Reflect.apply(client.sendRenderReceipt, client, ['rnd-1', 'bar.v1', null])).toBe(false);
    expect(traces.filter((t) => t.event === 'render_receipt_sent')).toEqual([]);

    // Recover ws.send: retrying the SAME nextVocab MUST succeed once, and a second identical call dedupes to false!
    failSend = false;
    expect(client.redeclareAvatarVocabulary(nextVocab)).toBe(true);
    expect(client.redeclareAvatarVocabulary({ ...nextVocab, play_animation: [...nextVocab.play_animation] })).toBe(false);
    expect(ws1.sent).toEqual([{ type: 'avatar_redeclare', vocabulary: nextVocab }]);

    // sendRenderReceipt traces render_receipt_sent once sent succeeds; malformed render sends bad_envelope drop receipt.
    ws1.sentRaw.length = 0;
    traces.length = 0;
    events.length = 0;
    expect(client.sendRenderReceipt('rnd-1', 'bar.v1', { outcome: 'drawn' })).toBe(true);
    expect(traces.filter((t) => t.event === 'render_receipt_sent')).toHaveLength(1);
    ws1.receive({ type: 'render', render_id: 'rnd-bad', kind: 'bar.v1', status: 'bogus', data: {} });
    ws1.receive({ type: 'render', render_id: 'rnd-ok', kind: 'bar.v1', status: 'complete', data: { series: [] } });
    // Declared-feature events: valid pass, malformed dropped.
    ws1.receive({ type: 'announce_cue', id: 'cue-1', source: 'alarm', critical: true, here: true });
    ws1.receive({ type: 'announce_cue', id: '', source: 'alarm', critical: true, here: true });
    ws1.receive({ type: 'panel_control', panel: 'conversation', op: 'show' });
    ws1.receive({ type: 'panel_control', panel: 'conversation', op: 'explode' });
    ws1.receive({ type: 'laughter', after_reply: true, since_reply_ms: 450 });
    ws1.receive({ type: 'laughter', after_reply: true, since_reply_ms: 60_001 });
    await flushTick();

    expect(ws1.sent).toEqual([
      { type: 'render_receipt', render_id: 'rnd-1', kind: 'bar.v1', outcome: 'drawn' },
      { type: 'render_receipt', render_id: 'rnd-bad', kind: 'bar.v1', outcome: 'dropped', reason: 'bad_envelope' },
    ]);
    expect(events.map((e) => e.type)).toEqual(['render', 'announce_cue', 'panel_control', 'laughter']);

    // chip_tap: invalid id/action rejected, valid tap sent once.
    ws1.sentRaw.length = 0;
    expect(client.tapChip(-1, 'run_as_turn')).toBe(false);
    expect(Reflect.apply(client.tapChip, client, [4, 'bogus'])).toBe(false);
    expect(client.tapChip(4, 'run_as_turn')).toBe(true);
    expect(ws1.sent).toEqual([{ type: 'chip_tap', id: 4, action: 'run_as_turn' }]);

    // Regression 2: vocabulary redeclared between hello and capabilities_accepted flushes automatically on bind!
    client.disconnect();
    client.connect();
    const ws2 = harnessSockets().at(-1)!;
    ws2.onopen?.();
    ws2.receive({ ...HELLO_FRAME, features: ['avatar_redeclare'] });
    await flushMicrotasks();
    // hello sent nextVocab; now change vocab while awaiting_capabilities.
    const inFlightVocab = { play_animation: ['idle', 'wave'], presence_draws_tools: false };
    expect(client.redeclareAvatarVocabulary(inFlightVocab)).toBe(false);
    ws2.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 2 }));
    await flushMicrotasks();
    expect(ws2.sent.filter((f) => f.type === 'avatar_redeclare')).toEqual([
      { type: 'avatar_redeclare', vocabulary: inFlightVocab },
    ]);
    // Unoffered render_receipt on ws2 must NOT emit render_receipt_sent trace.
    traces.length = 0;
    expect(client.sendRenderReceipt('rnd-2', 'bar.v1', { outcome: 'drawn' })).toBe(false);
    expect(traces.filter((t) => t.event === 'render_receipt_sent')).toEqual([]);
  });

  test('injectSpanAndDeclaredFacts.tla.ts model parity and regressions: markInjectSpan bounds, brain_ui/facts validation, startSessionPending gating, and additive control offers across reconnects', async () => {
    // 1. Offline TLA-ts model coverage across reconnects, start_session_pending, and offers.
    injectSpanAndDeclaredFactsModel.isfToggleDeclaredFacts();
    injectSpanAndDeclaredFactsModel.isfToggleDeclaredFacts();
    injectSpanAndDeclaredFactsModel.isfSetOrbStyleLabs(true);
    injectSpanAndDeclaredFactsModel.isfQueryOffersControl('announce_taken');
    injectSpanAndDeclaredFactsModel.isfQueryOffersControl('file_fetch');
    injectSpanAndDeclaredFactsModel.isfQueryOffersControl('presence_observation');
    injectSpanAndDeclaredFactsModel.isfQueryOffersControl('peer_message_ack');
    injectSpanAndDeclaredFactsModel.isfConnect();
    injectSpanAndDeclaredFactsModel.isfRecvHello('all');
    injectSpanAndDeclaredFactsModel.isfRecvCapabilitiesAccepted(true);
    // During start_session_pending: markInjectSpan blocked, authorized facts & additive controls allowed.
    injectSpanAndDeclaredFactsModel.isfMarkInjectSpan(true, 'valid1', false);
    injectSpanAndDeclaredFactsModel.isfRecvBrainUi('request', true);
    injectSpanAndDeclaredFactsModel.isfRecvDeclaredFact('direct_verbs', true);
    injectSpanAndDeclaredFactsModel.isfRecvDeclaredFact('orb_style', true);
    injectSpanAndDeclaredFactsModel.isfRecvDeclaredFact('brain_context', true);
    injectSpanAndDeclaredFactsModel.isfTryAdditiveControl('announce_taken', false);
    injectSpanAndDeclaredFactsModel.isfTryAdditiveControl('file_fetch', false);
    injectSpanAndDeclaredFactsModel.isfTryAdditiveControl('presence_observation', false);
    injectSpanAndDeclaredFactsModel.isfTryAdditiveControl('peer_message_ack', false);
    assertInjectSpanAndDeclaredFactsInvariants();
    expect(injectSpanAndDeclaredFactsModel.injectSpanAndDeclaredFactsSnapshot()).toMatchObject({
      isfStage: 'start_session_pending',
      isfHelloDeclaredOrbStyleLabs: true,
      isfSpanSentOnConn: false,
      isfGatewaySpanOpen: 0,
      isfBrainUiOpen: true,
      isfDeclaredFactEmitted: true,
      isfAnnounceFileSent: true,
      isfPresencePeerSent: true,
    });

    // Finish start_session -> inject_span opens, rejects invalid spanId, switches/closes cleanly.
    injectSpanAndDeclaredFactsModel.isfFinishStartSession(false);
    injectSpanAndDeclaredFactsModel.isfMarkInjectSpan(true, 'invalid', false);
    injectSpanAndDeclaredFactsModel.isfMarkInjectSpan(true, 'valid1', true);
    injectSpanAndDeclaredFactsModel.isfMarkInjectSpan(true, 'valid1', false);
    injectSpanAndDeclaredFactsModel.isfMarkInjectSpan(true, 'valid2', false);
    injectSpanAndDeclaredFactsModel.isfMarkInjectSpan(false, 'valid1', false);
    assertInjectSpanAndDeclaredFactsInvariants();
    expect(injectSpanAndDeclaredFactsModel.injectSpanAndDeclaredFactsSnapshot().isfGatewaySpanOpen).toBe(2);
    injectSpanAndDeclaredFactsModel.isfMarkInjectSpan(false, 'valid2', false);
    injectSpanAndDeclaredFactsModel.isfRecvBrainUi('answered', true);
    injectSpanAndDeclaredFactsModel.isfSetOrbStyleLabs(false);
    assertInjectSpanAndDeclaredFactsInvariants();
    expect(injectSpanAndDeclaredFactsModel.injectSpanAndDeclaredFactsSnapshot()).toMatchObject({
      isfGatewaySpanOpen: 0,
      isfBrainUiOpen: false,
      isfHelloDeclaredOrbStyleLabs: true,
    });
    injectSpanAndDeclaredFactsModel.isfDisconnect();
    assertInjectSpanAndDeclaredFactsInvariants();

    // Reconnect 2: partial offers ('presence_and_peer') and orbStyleLabs now false in hello.
    injectSpanAndDeclaredFactsModel.isfConnect();
    injectSpanAndDeclaredFactsModel.isfRecvHello('presence_and_peer');
    injectSpanAndDeclaredFactsModel.isfRecvCapabilitiesAccepted(false);
    injectSpanAndDeclaredFactsModel.isfTryAdditiveControl('announce_taken', false);
    injectSpanAndDeclaredFactsModel.isfTryAdditiveControl('file_fetch', false);
    injectSpanAndDeclaredFactsModel.isfTryAdditiveControl('presence_observation', false);
    injectSpanAndDeclaredFactsModel.isfTryAdditiveControl('peer_message_ack', false);
    assertInjectSpanAndDeclaredFactsInvariants();
    expect(injectSpanAndDeclaredFactsModel.injectSpanAndDeclaredFactsSnapshot()).toMatchObject({
      isfHelloDeclaredOrbStyleLabs: false,
      isfOfferProfile: 'presence_and_peer',
      isfAnnounceFileSent: false,
      isfUnofferedTraced: true,
      isfPresencePeerSent: true,
    });
    injectSpanAndDeclaredFactsModel.isfDisconnect();
    assertInjectSpanAndDeclaredFactsInvariants();

    // 2. Runtime parity & regressions on VoiceGatewayClient.
    expect(OFFERED_CONTROLS.announce_taken).toBe('announce_link');
    expect(OFFERED_CONTROLS.file_fetch).toBe('file_fetch');
    expect(OFFERED_CONTROLS.presence_observation).toBe('presence_observation');
    expect(OFFERED_CONTROLS.peer_message_ack).toBe('peer_messages');
    expect(controlOffered('inject_span', new Set())).toBe(true);

    let saved: ClientOwnerReceipt | null = null;
    const events: VoiceClientEvent[] = [];
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'isf-parity',
      agent: 'operator',
      directVerbs: true,
      orbStyle: true,
      orbStyleLabs: false,
      brainContext: true,
      resumeReplies: true,
      ownerStore: {
        load: () => saved,
        save: (_u, r) => { saved = { ...r }; },
      },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(client);
    client.onEvent((ev) => { events.push(ev); });

    // Before hello: additive offers are false.
    expect(client.offersControl('announce_taken')).toBe(false);
    expect(client.offersControl('file_fetch')).toBe(false);
    expect(client.offersControl('presence_observation')).toBe(false);
    expect(client.offersControl('peer_message_ack')).toBe(false);
    expect(client.offersControl('inject_span')).toBe(true);

    // Non-boolean setOrbStyleLabs coerces strictly to false; true takes effect on next hello.
    Reflect.apply(client.setOrbStyleLabs, client, ['yes']);
    client.connect();
    const ws1 = harnessSockets().at(-1)!;
    ws1.onopen?.();
    ws1.receive({
      ...HELLO_FRAME,
      features: ['announce_link', 'file_fetch', 'presence_observation', 'peer_messages', 'resume_playback'],
    });
    await flushMicrotasks();
    expect(helloFeaturesOf(ws1)).not.toContain('orb_style_labs');
    ws1.receive(ACCEPTED_FRAME(OWNER_O1));
    await flushMicrotasks();
    ws1.receive(SESSION_FRAME);
    await flushMicrotasks();

    expect(client.offersControl('announce_taken')).toBe(true);
    expect(client.offersControl('file_fetch')).toBe(true);
    expect(client.offersControl('presence_observation')).toBe(true);
    expect(client.offersControl('peer_message_ack')).toBe(true);

    // Regression 1: markInjectSpan enforces boolean open, 1..=64 Unicode chars, <=256 UTF-8 bytes, no lone surrogates, and no control/invisible/bidi/tag chars matching voice_gateway.
    ws1.sentRaw.length = 0;
    expect(Reflect.apply(client.markInjectSpan, client, ['true', 'span-1'])).toBe(false);
    expect(client.markInjectSpan(true, '')).toBe(false);
    expect(client.markInjectSpan(true, '   ')).toBe(false);
    expect(client.markInjectSpan(true, ' span-1')).toBe(false);
    expect(client.markInjectSpan(true, 'span-1 ')).toBe(false);
    expect(client.markInjectSpan(true, 'x'.repeat(65))).toBe(false);
    expect(client.markInjectSpan(true, 'span\n1')).toBe(false);
    expect(client.markInjectSpan(true, 'span\x1b[31m1')).toBe(false);
    expect(client.markInjectSpan(true, 'span\u034f1')).toBe(false);
    expect(client.markInjectSpan(true, 'span\u180e1')).toBe(false);
    expect(client.markInjectSpan(true, 'span\u200b1')).toBe(false);
    expect(client.markInjectSpan(true, 'span\u202e1')).toBe(false);
    expect(client.markInjectSpan(true, 'span\u20611')).toBe(false);
    expect(client.markInjectSpan(true, 'span\u{e0001}1')).toBe(false);
    expect(client.markInjectSpan(true, 'bad\uD800surrogate')).toBe(false);
    expect(client.markInjectSpan(true, 'bad\uDC00surrogate')).toBe(false);
    expect(ws1.sent).toEqual([]);

    // Valid exact-boundary 64-char ASCII and 64-char 4-byte emoji (256 UTF-8 bytes) pass and pair open/close cleanly.
    const maxAscii = 'a'.repeat(64);
    const maxUtf8 = '🦊'.repeat(64);
    expect(new TextEncoder().encode(maxUtf8).byteLength).toBe(256);
    expect(client.markInjectSpan(true, maxAscii)).toBe(true);
    expect(client.markInjectSpan(false, maxAscii)).toBe(true);
    expect(client.markInjectSpan(true, maxUtf8)).toBe(true);
    expect(client.markInjectSpan(false, maxUtf8)).toBe(true);
    expect(ws1.sent).toEqual([
      { type: 'inject_span', open: true, span_id: maxAscii },
      { type: 'inject_span', open: false, span_id: maxAscii },
      { type: 'inject_span', open: true, span_id: maxUtf8 },
      { type: 'inject_span', open: false, span_id: maxUtf8 },
    ]);

    // Regression 2: brain_ui_request / brain_ui_answered reject empty/control-char fields and prototype pollution.
    events.length = 0;
    ws1.receive({ type: 'brain_ui_request', method: '', title: 'Pick', options: ['a'], timeout_ms: 1000 });
    ws1.receive({ type: 'brain_ui_request', method: 'confirm\n', title: 'Pick', options: ['a'], timeout_ms: 1000 });
    ws1.receive({ type: 'brain_ui_request', method: 'confirm', title: '   ', options: ['a'], timeout_ms: 1000 });
    ws1.receive({ type: 'brain_ui_answered', method: 'confirm', outcome: '', answered_by: 'voice' });
    ws1.receive({ type: 'brain_ui_answered', method: 'confirm', outcome: 'ok', answered_by: 'voice\u200b' });
    ws1.receive({ type: 'brain_ui_request', method: 'confirm', title: 'Proceed?', options: ['yes', 'no'], timeout_ms: 5000 });
    ws1.receive({ type: 'brain_ui_answered', method: 'confirm', outcome: 'confirmed', answered_by: 'voice' });

    // Regression 3: brain_context enforces BRAIN_CONTEXT_MAX (100_000_000) and rejects invalid explicit context_limit.
    ws1.receive({ type: 'brain_context', context_used: 100_000_001, input: 1, output: 1, cached: 0 });
    ws1.receive({ type: 'brain_context', context_used: 100, context_limit: 0, input: 1, output: 1, cached: 0 });
    ws1.receive({ type: 'brain_context', context_used: 100, context_limit: -5, input: 1, output: 1, cached: 0 });
    ws1.receive({ type: 'brain_context', context_used: 100, context_limit: 100_000_001, input: 1, output: 1, cached: 0 });
    ws1.receive({ type: 'brain_context', context_used: 100, context_limit: 'bad', input: 1, output: 1, cached: 0 });
    ws1.receive({ type: 'brain_context', context_used: 41_312, context_limit: 256_000, input: 2_100, output: 312, cached: 38_900 });

    // Regression 4: direct_verbs rejects over-bound/unsafe ids and deduplicates duplicate verb ids.
    const verbBase = { what: 'Reads status.', phrases: ['sitrep'], enabled: 'on', when: 'always', uses_30d: 1 };
    ws1.receive({
      type: 'direct_verbs',
      verbs: [
        { ...verbBase, id: 'bad\u034fid' },
        { ...verbBase, id: 'x'.repeat(33) },
        { ...verbBase, id: 'sitrep', what: 'First sitrep.' },
        { ...verbBase, id: 'sitrep', what: 'Duplicate sitrep.' },
        { ...verbBase, id: 'say_again', what: 'Repeats last reply.' },
      ],
    });
    ws1.receive({ type: 'orb_style', style: 'phosphor' });
    await flushTick();

    expect(events).toEqual([
      { type: 'brain_ui_request', method: 'confirm', title: 'Proceed?', options: ['yes', 'no'], timeoutMs: 5000 },
      { type: 'brain_ui_answered', method: 'confirm', outcome: 'confirmed', answeredBy: 'voice' },
      { type: 'brain_context', contextUsed: 41_312, contextLimit: 256_000, input: 2_100, output: 312, cached: 38_900 },
      {
        type: 'direct_verbs',
        verbs: [
          { id: 'sitrep', what: 'First sitrep.', phrases: ['sitrep'], enabled: 'on', when: 'always', uses30d: 1 },
          { id: 'say_again', what: 'Repeats last reply.', phrases: ['sitrep'], enabled: 'on', when: 'always', uses30d: 1 },
        ],
      },
      { type: 'orb_style', style: 'phosphor' },
    ]);

    // Record incomplete reply chunk so reconnect enters startSessionPending (await askReplyBack).
    ws1.receive({ type: 'audio_chunk', turn_id: 'turn-isf', index: '0', byte_len: 4, sample_rate_hz: 24_000, channels: 1 });
    ws1.receiveBinary(new Uint8Array(4));
    await flushMicrotasks();

    // Disconnect immediately clears all additive offers so stale offers never leak across reconnects.
    client.setOrbStyleLabs(true);
    client.disconnect();
    expect(client.offersControl('announce_taken')).toBe(false);
    expect(client.offersControl('file_fetch')).toBe(false);
    expect(client.offersControl('presence_observation')).toBe(false);
    expect(client.offersControl('peer_message_ack')).toBe(false);

    // Reconnect 2: hold inside playback_resume started (startSessionPending=true) and verify markInjectSpan is gated.
    let releaseReplay: (() => void) | undefined;
    let spanDuringStartPending: boolean | undefined;
    client.onEvent(async (ev) => {
      if (ev.type === 'playback_resume' && ev.state === 'started') {
        spanDuringStartPending = client.markInjectSpan(true, 'span-during-replay');
        await new Promise<void>((resolve) => { releaseReplay = resolve; });
      }
    });
    client.connect();
    const ws2 = harnessSockets().at(-1)!;
    ws2.onopen?.();
    ws2.receive({ ...HELLO_FRAME, features: ['presence_observation', 'peer_messages', 'resume_playback'] });
    await flushMicrotasks();
    // orb_style_labs took effect on ws2's hello!
    expect(helloFeaturesOf(ws2)).toContain('orb_style_labs');
    ws2.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 2 }));
    await flushMicrotasks();

    expect(spanDuringStartPending).toBe(false);
    expect(client.offersControl('announce_taken')).toBe(false);
    expect(client.offersControl('file_fetch')).toBe(false);
    expect(client.offersControl('presence_observation')).toBe(true);
    expect(client.offersControl('peer_message_ack')).toBe(true);

    releaseReplay?.();
    await flushMicrotasks();
    ws2.sentRaw.length = 0;
    expect(client.markInjectSpan(true, 'span-after-start')).toBe(true);
    expect(ws2.sent).toEqual([{ type: 'inject_span', open: true, span_id: 'span-after-start' }]);
  });

  test('sessionControlBounds.tla.ts model parity and regressions: mood/utterance/speak/avatar/model/room/persona bounds across reconnects', async () => {
    // 1. Offline TLA-ts model coverage across reconnects, start_session_pending, and invalid inputs.
    sessionControlBoundsModel.scbSetRoom('invalid');
    sessionControlBoundsModel.scbSetRoom('office');
    sessionControlBoundsModel.scbSwitchPersona('p2', 'v1');
    sessionControlBoundsModel.scbConnect();
    sessionControlBoundsModel.scbRecvHello();
    sessionControlBoundsModel.scbRecvCapabilitiesAccepted(true);
    sessionControlBoundsModel.scbSendUtterance(true, true, false);
    sessionControlBoundsModel.scbSpeakText(true, 'valid', false);
    sessionControlBoundsModel.scbSendMoodFeedback(true, true, false);
    sessionControlBoundsModel.scbSendAvatarAction(true, 'valid_peer', false);
    sessionControlBoundsModel.scbSwitchModel('m2', false);
    assertSessionControlBoundsInvariants();
    expect(sessionControlBoundsModel.sessionControlBoundsSnapshot()).toMatchObject({
      scbStage: 'start_session_pending',
      scbRoom: 'office',
      scbHelloRoom: 'office',
      scbTurnControlSentOnConn: false,
      scbAvatarTargetSent: 'none',
      scbModelSwitchInFlight: 'none',
    });

    sessionControlBoundsModel.scbFinishStartSession(false);
    sessionControlBoundsModel.scbSendUtterance(false, true, false);
    sessionControlBoundsModel.scbSendUtterance(true, false, false);
    sessionControlBoundsModel.scbSpeakText(true, 'invalid', false);
    sessionControlBoundsModel.scbSendMoodFeedback(false, true, false);
    sessionControlBoundsModel.scbSendAvatarAction(true, 'invalid_peer', false);
    sessionControlBoundsModel.scbSwitchModel('invalid', false);
    sessionControlBoundsModel.scbSetRoom('invalid');
    sessionControlBoundsModel.scbSwitchPersona('invalid', 'none');
    sessionControlBoundsModel.scbSwitchPersona('p2', 'invalid');
    assertSessionControlBoundsInvariants();
    expect(sessionControlBoundsModel.sessionControlBoundsSnapshot()).toMatchObject({
      scbTurnControlSentOnConn: false,
      scbAvatarTargetSent: 'none',
      scbRoom: 'office',
      scbPersona: 'p1',
      scbProfilePending: false,
    });

    sessionControlBoundsModel.scbSendUtterance(true, true, false);
    sessionControlBoundsModel.scbSpeakText(true, 'valid', false);
    sessionControlBoundsModel.scbSendMoodFeedback(true, true, false);
    sessionControlBoundsModel.scbSendAvatarAction(true, 'valid_peer', false);
    sessionControlBoundsModel.scbSwitchModel('m2', false);
    sessionControlBoundsModel.scbRecvModelChanged('m2');
    sessionControlBoundsModel.scbSetRoom('living');
    assertSessionControlBoundsInvariants();
    expect(sessionControlBoundsModel.sessionControlBoundsSnapshot()).toMatchObject({
      scbConfirmedModel: 'm2',
      scbModelSwitchInFlight: 'none',
      scbRoom: 'living',
      scbHelloRoom: 'office',
      scbAvatarTargetSent: 'peer',
    });

    sessionControlBoundsModel.scbSwitchPersona('p2', 'v1');
    sessionControlBoundsModel.scbRecvHello();
    sessionControlBoundsModel.scbRecvCapabilitiesAccepted(false);
    assertSessionControlBoundsInvariants();
    expect(sessionControlBoundsModel.sessionControlBoundsSnapshot()).toMatchObject({
      scbHelloRoom: 'living',
      scbPersona: 'p2',
      scbVoice: 'v1',
      scbProfilePending: true,
    });
    sessionControlBoundsModel.scbConfirmProfile();
    assertSessionControlBoundsInvariants();
    expect(sessionControlBoundsModel.sessionControlBoundsSnapshot()).toMatchObject({
      scbConfirmedPersona: 'p2',
      scbConfirmedVoice: 'v1',
      scbProfilePending: false,
    });
    sessionControlBoundsModel.scbRejectProfile();
    sessionControlBoundsModel.scbDisconnect();
    assertSessionControlBoundsInvariants();
    expect(sessionControlBoundsModel.sessionControlBoundsSnapshot()).toMatchObject({
      scbStage: 'closed',
      scbPersona: 'p2',
      scbVoice: 'v1',
      scbProfilePending: false,
    });

    // 2. Runtime parity & regressions on VoiceGatewayClient.
    let saved: ClientOwnerReceipt | null = null;
    const events: VoiceClientEvent[] = [];
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'scb-parity',
      agent: 'operator',
      persona: 'alex-grant',
      voice: 'onyx-daniel',
      room: ' Office ',
      model: 'confirmed-model',
      characters: [{ id: '../evil', name: 'Evil' }, { id: 'mira-chen', name: 'Mira' }],
      agentWorkspaceIds: ['../evil'],
      ownerStore: {
        load: () => saved,
        save: (_u, r) => { saved = { ...r }; },
      },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(client);
    client.onEvent((ev) => { events.push(ev); });

    // setRoom rejects unsafe/overlong/non-string labels without poisoning this.room.
    expect(client.currentRoom()).toBe('office');
    expect(client.setRoom('a'.repeat(33))).toBe(false);
    expect(client.setRoom('office\x1b[31m')).toBe(false);
    expect(client.setRoom('office\n')).toBe(false);
    expect(client.setRoom('office\u202e')).toBe(false);
    expect(client.setRoom('office\uD800')).toBe(false);
    expect(Reflect.apply(client.setRoom, client, [42])).toBe(false);
    expect(client.currentRoom()).toBe('office');

    // Connect & bind ws1 (offering avatar_action so valid sendAvatarAction passes).
    client.connect();
    const ws1 = harnessSockets().at(-1)!;
    ws1.onopen?.();
    ws1.receive({ ...HELLO_FRAME, features: ['avatar_action'] });
    await flushMicrotasks();
    expect(ws1.sent.find((f) => f.type === 'hello')).toMatchObject({ capabilities: { room: 'office' } });
    ws1.receive(ACCEPTED_FRAME(OWNER_O1));
    await flushMicrotasks();
    ws1.receive(SESSION_FRAME);
    await flushMicrotasks();
    ws1.sentRaw.length = 0;

    // sendMoodFeedback bounds: rejects padded, overlong, control/invisible/bidi/surrogate, bad verdict.
    expect(client.sendMoodFeedback(' t-1 ', 'fits')).toBe(false);
    expect(client.sendMoodFeedback('x'.repeat(129), 'fits')).toBe(false);
    expect(client.sendMoodFeedback('t\n1', 'fits')).toBe(false);
    expect(client.sendMoodFeedback('t\u202e1', 'wrong')).toBe(false);
    expect(client.sendMoodFeedback('t\uD8001', 'fits')).toBe(false);
    expect(Reflect.apply(client.sendMoodFeedback, client, ['t-1', 'maybe'])).toBe(false);
    expect(client.sendMoodFeedback('t-1', 'fits')).toBe(true);

    // sendUtterance bounds: rejects over 16k chars, unsafe control/invisible/surrogate, non-string utteranceId; allows multiline \n/\t.
    expect(Reflect.apply(client.sendUtterance, client, [123])).toBe(false);
    expect(client.sendUtterance('a'.repeat(16_001))).toBe(false);
    expect(client.sendUtterance('hi\x00there')).toBe(false);
    expect(client.sendUtterance('hi\x1b[31m')).toBe(false);
    expect(client.sendUtterance('hi\u200bthere')).toBe(false);
    expect(client.sendUtterance('hi\uD800there')).toBe(false);
    expect(Reflect.apply(client.sendUtterance, client, ['hi', { utteranceId: 123 }])).toBe(false);
    expect(Reflect.apply(client.sendUtterance, client, ['hi', null])).toBe(false);
    expect(client.sendUtterance('line1\nline2\tok', { utteranceId: 'utt-1' })).toBe(true);

    // speakText bounds: rejects over 16k chars, unsafe text, invalid room (-flag, >64 chars, unsafe chars, non-string).
    expect(Reflect.apply(client.speakText, client, [null])).toBe(false);
    expect(client.speakText('a'.repeat(16_001))).toBe(false);
    expect(client.speakText('hi\u202e')).toBe(false);
    expect(client.speakText('hi', '-rf')).toBe(false);
    expect(client.speakText('hi', 'r'.repeat(65))).toBe(false);
    expect(client.speakText('hi', 'office\n')).toBe(false);
    expect(client.speakText('hi', 'office\u200b')).toBe(false);
    expect(Reflect.apply(client.speakText, client, ['hi', 99])).toBe(false);
    expect(client.speakText('hello room', ' Living Room ')).toBe(true);

    // sendAvatarAction bounds: invalid sessionId fails closed instead of misrouting to own session!
    expect(client.sendAvatarAction({ type: 'clear' }, '')).toBe(false);
    expect(client.sendAvatarAction({ type: 'clear' }, '   ')).toBe(false);
    expect(client.sendAvatarAction({ type: 'clear' }, 'x'.repeat(65))).toBe(false);
    expect(client.sendAvatarAction({ type: 'clear' }, '🦊'.repeat(17))).toBe(false);
    expect(client.sendAvatarAction({ type: 'clear' }, 'sess\n1')).toBe(false);
    expect(client.sendAvatarAction({ type: 'clear' }, 'sess\u202e1')).toBe(false);
    expect(client.sendAvatarAction({ type: 'clear' }, 'sess\uD8001')).toBe(false);
    expect(Reflect.apply(client.sendAvatarAction, client, [{ type: 'clear' }, 7])).toBe(false);
    expect(client.sendAvatarAction({ type: 'clear' }, 'vigil-1')).toBe(true);
    expect(client.sendAvatarAction({ type: 'clear' }, null)).toBe(true);

    // switchModel bounds: rejects >256 chars, unsafe inline chars, lone surrogates, non-strings.
    expect(Reflect.apply(client.switchModel, client, [null])).toBe(false);
    expect(client.switchModel('m'.repeat(257))).toBe(false);
    expect(client.switchModel('sonnet\n')).toBe(false);
    expect(client.switchModel('sonnet\u200b')).toBe(false);
    expect(client.switchModel('sonnet\uD800')).toBe(false);
    expect(client.switchModel(' openai-codex/gpt-6-luna ')).toBe(true);

    expect(ws1.sent).toEqual([
      { type: 'mood_feedback', turn_id: 't-1', verdict: 'fits' },
      { type: 'text_utterance', text: 'line1\nline2\tok', utterance_id: 'utt-1' },
      { type: 'speak', text: 'hello room', room: 'Living Room' },
      { type: 'avatar_action', action: { type: 'clear' }, session_id: 'vigil-1' },
      { type: 'avatar_action', action: { type: 'clear' } },
      { type: 'switch_model', model: 'openai-codex/gpt-6-luna' },
    ]);

    // switchPersona / switchPersonaVoice / switchCharacter reject invalid profile ids without mutating state or restarting.
    const socketsBeforeInvalid = harnessSockets().length;
    events.length = 0;
    for (const badId of ['', '   ', '.', '..', '.hidden', '../etc', 'a/b', 'a b', 'a\nb', 'x'.repeat(81), 'café']) {
      expect(client.switchPersona(badId)).toBe(false);
      expect(client.switchPersonaVoice(badId, 'onyx-daniel')).toBe(false);
      expect(client.switchPersonaVoice('mira-chen', badId)).toBe(false);
    }
    expect(client.switchCharacter('../evil')).toBe(false);
    expect(harnessSockets().length).toBe(socketsBeforeInvalid);
    expect(events).toEqual([]);

    // Valid setRoom + switchPersonaVoice carries both safely into reconnect ws2's hello & start_session.
    expect(client.setRoom(' Living Room ')).toBe(true);
    expect(client.switchPersonaVoice('mira-chen', 'sarah-isabella')).toBe(true);
    const ws2 = harnessSockets().at(-1)!;
    expect(ws2).not.toBe(ws1);
    ws2.onopen?.();
    ws2.receive(HELLO_FRAME);
    await flushMicrotasks();
    expect(ws2.sent.find((f) => f.type === 'hello')).toMatchObject({ capabilities: { room: 'living room' } });
    ws2.receive(ACCEPTED_FRAME({ ...OWNER_O1, lease_generation: 2 }));
    await flushMicrotasks();
    expect(ws2.sent.find((f) => f.type === 'start_session')).toMatchObject({
      type: 'start_session',
      agent: 'operator',
      persona: 'mira-chen',
      voice: 'sarah-isabella',
      model: 'confirmed-model',
    });
  });

  test('outboundControlBounds.tla.ts model parity and regressions: startRead, readingControl, invokeTool, observeSession, listSessions, sendQueueSteer, and sendCapture', async () => {
    // 1. Offline TLA-ts model coverage across start_session_pending, offers, answers, and reconnects.
    outboundControlBoundsModel.ocbConnect();
    outboundControlBoundsModel.ocbRecvHello(true, true, true, true, true);
    outboundControlBoundsModel.ocbRecvCapabilitiesAccepted(true);
    // Turn controls blocked during start_session_pending; observe/list authorized once accepted.
    outboundControlBoundsModel.ocbStartRead('valid_url', 'valid', true, false);
    outboundControlBoundsModel.ocbReadingControl(true, 'valid', false);
    outboundControlBoundsModel.ocbInvokeTool(true, true, true, 'valid', false);
    outboundControlBoundsModel.ocbSendQueueSteer(true, true, false);
    outboundControlBoundsModel.ocbSendCapture('valid', true, false);
    outboundControlBoundsModel.ocbObserveSession('invalid_named', false);
    outboundControlBoundsModel.ocbObserveSession('valid_named', false);
    outboundControlBoundsModel.ocbListSessions('invalid', false);
    outboundControlBoundsModel.ocbListSessions('valid', false);
    assertOutboundControlBoundsInvariants();
    expect(outboundControlBoundsModel.outboundControlBoundsSnapshot()).toMatchObject({
      ocbStage: 'start_session_pending',
      ocbTurnControlSentOnConn: false,
      ocbObserveSentTarget: 'named',
      ocbListPendingTotal: 1,
      ocbListPendingEchoed: 1,
      ocbCaptureSentOnConn: false,
      ocbQueueSteerSentOnConn: false,
    });

    outboundControlBoundsModel.ocbFinishStartSession(false);
    // Reject all invalid variants without mutating state.
    outboundControlBoundsModel.ocbStartRead('both', 'none', true, false);
    outboundControlBoundsModel.ocbStartRead('neither', 'none', true, false);
    outboundControlBoundsModel.ocbStartRead('invalid', 'none', true, false);
    outboundControlBoundsModel.ocbStartRead('valid_text', 'invalid', true, false);
    outboundControlBoundsModel.ocbStartRead('valid_text', 'none', false, false);
    outboundControlBoundsModel.ocbReadingControl(false, 'none', false);
    outboundControlBoundsModel.ocbReadingControl(true, 'invalid', false);
    outboundControlBoundsModel.ocbInvokeTool(false, true, true, 'none', false);
    outboundControlBoundsModel.ocbInvokeTool(true, false, true, 'none', false);
    outboundControlBoundsModel.ocbInvokeTool(true, true, false, 'none', false);
    outboundControlBoundsModel.ocbInvokeTool(true, true, true, 'invalid', false);
    outboundControlBoundsModel.ocbSendQueueSteer(false, true, false);
    outboundControlBoundsModel.ocbSendQueueSteer(true, false, false);
    outboundControlBoundsModel.ocbSendCapture('invalid', true, false);
    outboundControlBoundsModel.ocbSendCapture('valid', false, false);
    assertOutboundControlBoundsInvariants();
    expect(outboundControlBoundsModel.outboundControlBoundsSnapshot().ocbTurnControlSentOnConn).toBe(false);

    // Valid controls succeed; list answer pops pending queue.
    outboundControlBoundsModel.ocbStartRead('valid_url', 'valid', true, false);
    outboundControlBoundsModel.ocbReadingControl(true, 'none', false);
    outboundControlBoundsModel.ocbInvokeTool(true, true, true, 'valid', false);
    outboundControlBoundsModel.ocbSendQueueSteer(true, true, false);
    outboundControlBoundsModel.ocbSendCapture('blank', true, false);
    outboundControlBoundsModel.ocbRecvListSessionsAnswer(true);
    assertOutboundControlBoundsInvariants();
    expect(outboundControlBoundsModel.outboundControlBoundsSnapshot()).toMatchObject({
      ocbTurnControlSentOnConn: true,
      ocbCaptureSentOnConn: true,
      ocbQueueSteerSentOnConn: true,
      ocbListPendingTotal: 0,
      ocbListPendingEchoed: 0,
    });

    // Reconnect onto an older gateway offering none of the additive features.
    outboundControlBoundsModel.ocbDisconnect();
    assertOutboundControlBoundsInvariants();
    outboundControlBoundsModel.ocbConnect();
    outboundControlBoundsModel.ocbRecvHello(false, false, false, false, false);
    outboundControlBoundsModel.ocbRecvCapabilitiesAccepted(false);
    outboundControlBoundsModel.ocbObserveSession('any', false);
    outboundControlBoundsModel.ocbListSessions('valid', false);
    outboundControlBoundsModel.ocbSendQueueSteer(true, true, false);
    outboundControlBoundsModel.ocbSendCapture('valid', true, false);
    assertOutboundControlBoundsInvariants();
    expect(outboundControlBoundsModel.outboundControlBoundsSnapshot()).toMatchObject({
      ocbObserveSentTarget: 'none',
      ocbListPendingTotal: 0,
      ocbCaptureSentOnConn: false,
      ocbQueueSteerSentOnConn: false,
    });
    outboundControlBoundsModel.ocbDisconnect();
    assertOutboundControlBoundsInvariants();

    // 2. Runtime parity & regressions on VoiceGatewayClient.
    let saved: ClientOwnerReceipt | null = null;
    const events: VoiceClientEvent[] = [];
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'ocb-parity',
      agent: 'operator',
      ownerStore: {
        load: () => saved,
        save: (_u, r) => { saved = { ...r }; },
      },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(client);
    client.onEvent((ev) => { events.push(ev); });

    client.connect();
    const ws1 = harnessSockets().at(-1)!;
    ws1.onopen?.();
    ws1.receive({
      ...HELLO_FRAME,
      features: ['capture_attachment', 'observe_session', 'list_sessions', 'list_sessions_request_id', 'steer_queue'],
    });
    await flushMicrotasks();
    ws1.receive(ACCEPTED_FRAME(OWNER_O1));
    await flushMicrotasks();
    ws1.receive(SESSION_FRAME);
    await flushMicrotasks();
    ws1.sentRaw.length = 0;

    // startRead bounds: rejects non-object, bad restart, URL > 8192 UTF-8 bytes or unsafe inline chars,
    // text > 256 KiB or unsafe multiline control/invisible/surrogate, bad requestId; allows multiline text & blank requestId.
    expect(Reflect.apply(client.startRead, client, [null])).toBe(false);
    expect(Reflect.apply(client.startRead, client, [[]])).toBe(false);
    expect(Reflect.apply(client.startRead, client, [{ url: 42 }])).toBe(false);
    expect(Reflect.apply(client.startRead, client, [{ text: 42 }])).toBe(false);
    expect(Reflect.apply(client.startRead, client, [{ text: 'ok', restart: 'yes' }])).toBe(false);
    expect(Reflect.apply(client.startRead, client, [{ text: 'ok', requestId: 99 }])).toBe(false);
    expect(client.startRead({ url: `https://example.com/${'a'.repeat(8192)}` })).toBe(false);
    expect(client.startRead({ url: `https://example.com/${'🦊'.repeat(2048)}` })).toBe(false);
    expect(client.startRead({ url: 'https://example.com/\nfoo' })).toBe(false);
    expect(client.startRead({ url: 'https://example.com/\x1b[31m' })).toBe(false);
    expect(client.startRead({ url: 'https://example.com/\u202e' })).toBe(false);
    expect(client.startRead({ url: 'https://example.com/\uD800' })).toBe(false);
    expect(client.startRead({ text: 'a'.repeat(256 * 1024 + 1) })).toBe(false);
    expect(client.startRead({ text: '🦊'.repeat(65_537) })).toBe(false);
    expect(client.startRead({ text: 'hi\x00there' })).toBe(false);
    expect(client.startRead({ text: 'hi\x1b[31m' })).toBe(false);
    expect(client.startRead({ text: 'hi\u200bthere' })).toBe(false);
    expect(client.startRead({ text: 'hi\uD800there' })).toBe(false);
    expect(client.startRead({ text: 'ok', requestId: 'r'.repeat(65) })).toBe(false);
    expect(client.startRead({ text: 'ok', requestId: 'req\n1' })).toBe(false);
    expect(client.startRead({ text: 'ok', requestId: '   \n   ' })).toBe(false);
    expect(client.startRead({ text: 'ok', requestId: 'req\u202e1' })).toBe(false);
    expect(client.startRead({ text: 'ok', requestId: 'req\uD8001' })).toBe(false);
    expect(client.startRead({ url: '  https://example.com/post  ', restart: true, requestId: '  sr-1  ' })).toBe(true);
    expect(client.startRead({ text: 'line1\nline2\tok', requestId: '   ' })).toBe(true);

    // readingControl bounds: rejects bad action, overlong/unsafe/non-string requestId; allows blank whitespace requestId.
    expect(Reflect.apply(client.readingControl, client, ['jump'])).toBe(false);
    expect(client.readingControl('pause', 'r'.repeat(65))).toBe(false);
    expect(client.readingControl('pause', 'rc\n1')).toBe(false);
    expect(client.readingControl('pause', 'rc\u202e1')).toBe(false);
    expect(client.readingControl('pause', 'rc\uD8001')).toBe(false);
    expect(Reflect.apply(client.readingControl, client, ['pause', 42])).toBe(false);
    expect(client.readingControl('where', '  rc-1  ')).toBe(true);

    // invokeTool bounds: rejects unsafe/UTF-8>64 tool name, unsafe/overlong requestId, undefined input, invalid/over-u32 timeoutSecs.
    expect(client.invokeTool('pi_foo\n', {}, 'req-1')).toBe(false);
    expect(client.invokeTool('pi_foo\x1b[31m', {}, 'req-1')).toBe(false);
    expect(client.invokeTool('pi_foo\u202e', {}, 'req-1')).toBe(false);
    expect(client.invokeTool('pi_foo\uD800', {}, 'req-1')).toBe(false);
    expect(client.invokeTool('🦊'.repeat(17), {}, 'req-1')).toBe(false);
    expect(client.invokeTool('pi_foo', {}, 'req\n1')).toBe(false);
    expect(client.invokeTool('pi_foo', {}, 'req\u202e1')).toBe(false);
    expect(client.invokeTool('pi_foo', {}, 'req\uD8001')).toBe(false);
    expect(Reflect.apply(client.invokeTool, client, ['pi_foo', undefined, 'req-1'])).toBe(false);
    expect(client.invokeTool('pi_foo', {}, 'req-1', 0)).toBe(false);
    expect(client.invokeTool('pi_foo', {}, 'req-1', -5)).toBe(false);
    expect(client.invokeTool('pi_foo', {}, 'req-1', 1.5)).toBe(false);
    expect(client.invokeTool('pi_foo', {}, 'req-1', 0x1_0000_0000)).toBe(false);
    expect(Reflect.apply(client.invokeTool, client, ['pi_foo', {}, 'req-1', '15'])).toBe(false);
    expect(client.invokeTool('  pi_foo  ', { ok: true }, '  req-1  ', 30)).toBe(true);

    // observeSession bounds: rejects non-string, blank, padded, >64 UTF-8 bytes, unsafe inline chars, lone surrogates.
    expect(client.observeSession('')).toBe(false);
    expect(client.observeSession('   ')).toBe(false);
    expect(client.observeSession(' sess-1 ')).toBe(false);
    expect(client.observeSession('x'.repeat(65))).toBe(false);
    expect(client.observeSession('🦊'.repeat(17))).toBe(false);
    expect(client.observeSession('sess\n1')).toBe(false);
    expect(client.observeSession('sess\x1b[31m')).toBe(false);
    expect(client.observeSession('sess\u202e1')).toBe(false);
    expect(client.observeSession('sess\uD8001')).toBe(false);
    expect(Reflect.apply(client.observeSession, client, [42])).toBe(false);
    expect(Reflect.apply(client.observeSession, client, [null])).toBe(false);
    expect(client.observeSession('sess-peer')).toBe(true);
    expect(client.observeSession()).toBe(true);

    // listSessions bounds: rejects non-string coercion (42, null, true) without poisoning pending queue!
    expect(Reflect.apply(client.listSessions, client, [42])).toBe(false);
    expect(Reflect.apply(client.listSessions, client, [null])).toBe(false);
    expect(Reflect.apply(client.listSessions, client, [true])).toBe(false);
    expect(client.listSessions('ask\n1')).toBe(false);
    expect(client.listSessions('ask\u202e1')).toBe(false);
    expect(client.listSessions('ask-1')).toBe(true);

    // sendQueueSteer bounds: rejects unsafe control/invisible/bidi/surrogate, >2000 chars, non-boolean followUp; allows multiline.
    expect(client.sendQueueSteer('steer\x00')).toBe(false);
    expect(client.sendQueueSteer('steer\x1b[31m')).toBe(false);
    expect(client.sendQueueSteer('steer\u200b')).toBe(false);
    expect(client.sendQueueSteer('steer\u202e')).toBe(false);
    expect(client.sendQueueSteer('steer\uD800')).toBe(false);
    expect(client.sendQueueSteer('🦊'.repeat(2001))).toBe(false);
    expect(Reflect.apply(client.sendQueueSteer, client, ['ok', 'yes'])).toBe(false);
    expect(client.sendQueueSteer('line 1\nline 2', true)).toBe(true);

    // sendCapture bounds: rejects non-string/overlong/unsafe text and malformed capture shapes with 'refused'; allows blank & multiline.
    const validCapture = {
      manifest: {
        version: 1, id: 'cap-ocb', created_at_ms: 1, duration_ms: 0,
        target: {}, keyframes: [], marks: [], transcript: [],
      },
      images: [],
    };
    expect(Reflect.apply(client.sendCapture, client, [123, validCapture])).toBe('refused');
    expect(client.sendCapture('hi\x00', validCapture)).toBe('refused');
    expect(client.sendCapture('hi\x1b[31m', validCapture)).toBe('refused');
    expect(client.sendCapture('hi\u202e', validCapture)).toBe('refused');
    expect(client.sendCapture('hi\uD800', validCapture)).toBe('refused');
    expect(client.sendCapture('   \x00   ', validCapture)).toBe('refused');
    expect(client.sendCapture('a'.repeat(16_001), validCapture)).toBe('refused');
    expect(Reflect.apply(client.sendCapture, client, ['ok', null])).toBe('refused');
    expect(Reflect.apply(client.sendCapture, client, ['ok', []])).toBe('refused');
    expect(Reflect.apply(client.sendCapture, client, ['ok', { manifest: null, images: [] }])).toBe('refused');
    expect(Reflect.apply(client.sendCapture, client, ['ok', { manifest: {}, images: 'bad' }])).toBe('refused');
    expect(client.sendCapture('   ', validCapture)).toBe('sent');
    expect(client.sendCapture('line 1\nline 2', validCapture)).toBe('sent');

    expect(ws1.sent).toEqual([
      { type: 'start_read', url: 'https://example.com/post', restart: true, request_id: 'sr-1' },
      { type: 'start_read', text: 'line1\nline2\tok' },
      { type: 'reading_control', action: 'where', request_id: 'rc-1' },
      { type: 'invoke_tool', name: 'pi_foo', input: { ok: true }, request_id: 'req-1', timeout_secs: 30 },
      { type: 'observe_session', session_id: 'sess-peer' },
      { type: 'observe_session' },
      { type: 'list_sessions', request_id: 'ask-1' },
      { type: 'queue_steer', text: 'line 1\nline 2', follow_up: true },
      { type: 'text_utterance', text: 'Look at this.', capture: validCapture },
      { type: 'text_utterance', text: 'line 1\nline 2', capture: validCapture },
    ]);
  });

  test('dictationOutboundBounds.tla.ts model parity and regressions: sendDictationHold, sendDictationTidyRequest, sendDictationReview, sendDictationInserted, sendDictationInsertRefused, and sendDictationErased', async () => {
    // 1. Offline TLA-ts model coverage across start_session_pending, invalid bounds, offers, and reconnects.
    dictationOutboundBoundsModel.dobConnect();
    dictationOutboundBoundsModel.dobRecvHello(true);
    dictationOutboundBoundsModel.dobRecvCapabilitiesAccepted(true);
    dictationOutboundBoundsModel.dobSendDictationHold('pressed', true, true, true, false);
    dictationOutboundBoundsModel.dobSendDictationTidyRequest(true, true, 'valid', true, false);
    dictationOutboundBoundsModel.dobSendDictationReview(true, true, false);
    dictationOutboundBoundsModel.dobSendDictationInserted(true, true, false);
    dictationOutboundBoundsModel.dobSendDictationInsertRefused(true, true, false);
    dictationOutboundBoundsModel.dobSendDictationErased(true, 'valid', true, false);
    assertDictationOutboundBoundsInvariants();
    expect(dictationOutboundBoundsModel.dictationOutboundBoundsSnapshot()).toMatchObject({
      dobStage: 'start_session_pending',
      dobTurnControlSent: false,
      dobHoldEdge: 'idle',
      dobTidySent: false,
      dobReviewSent: false,
      dobInsertProofSent: false,
      dobInsertRefusedSent: false,
      dobErasedSent: 'none',
    });

    dictationOutboundBoundsModel.dobFinishStartSession(false);
    // Reject invalid shapes/bounds without mutating state.
    dictationOutboundBoundsModel.dobSendDictationHold('invalid', true, true, true, false);
    dictationOutboundBoundsModel.dobSendDictationHold('pressed', false, true, true, false);
    dictationOutboundBoundsModel.dobSendDictationHold('pressed', true, false, true, false);
    dictationOutboundBoundsModel.dobSendDictationHold('pressed', true, true, false, false);
    dictationOutboundBoundsModel.dobSendDictationTidyRequest(false, true, 'none', true, false);
    dictationOutboundBoundsModel.dobSendDictationTidyRequest(true, false, 'none', true, false);
    dictationOutboundBoundsModel.dobSendDictationTidyRequest(true, true, 'invalid', true, false);
    dictationOutboundBoundsModel.dobSendDictationTidyRequest(true, true, 'none', false, false);
    dictationOutboundBoundsModel.dobSendDictationReview(false, true, false);
    dictationOutboundBoundsModel.dobSendDictationReview(true, false, false);
    dictationOutboundBoundsModel.dobSendDictationInserted(false, true, false);
    dictationOutboundBoundsModel.dobSendDictationInserted(true, false, false);
    dictationOutboundBoundsModel.dobSendDictationInsertRefused(false, true, false);
    dictationOutboundBoundsModel.dobSendDictationInsertRefused(true, false, false);
    dictationOutboundBoundsModel.dobSendDictationErased(false, 'valid', true, false);
    assertDictationOutboundBoundsInvariants();
    expect(dictationOutboundBoundsModel.dictationOutboundBoundsSnapshot().dobTurnControlSent).toBe(false);

    // Valid controls succeed; erased strips unsafe optional fields and coerces garbage outcome to failed.
    dictationOutboundBoundsModel.dobSendDictationHold('pressed', true, true, true, false);
    dictationOutboundBoundsModel.dobSendDictationHold('released', true, true, true, false);
    dictationOutboundBoundsModel.dobSendDictationTidyRequest(true, true, 'valid', true, false);
    dictationOutboundBoundsModel.dobSendDictationReview(true, true, false);
    dictationOutboundBoundsModel.dobSendDictationInserted(true, true, false);
    dictationOutboundBoundsModel.dobSendDictationInsertRefused(true, true, false);
    dictationOutboundBoundsModel.dobSendDictationErased(true, 'garbage', false, false);
    assertDictationOutboundBoundsInvariants();
    expect(dictationOutboundBoundsModel.dictationOutboundBoundsSnapshot()).toMatchObject({
      dobTurnControlSent: true,
      dobHoldEdge: 'released',
      dobTidySent: true,
      dobReviewSent: true,
      dobInsertProofSent: true,
      dobInsertRefusedSent: true,
      dobErasedSent: 'failed',
    });

    // Reconnect onto an older gateway without dictation_insert_refused.
    dictationOutboundBoundsModel.dobDisconnect();
    assertDictationOutboundBoundsInvariants();
    dictationOutboundBoundsModel.dobConnect();
    dictationOutboundBoundsModel.dobRecvHello(false);
    dictationOutboundBoundsModel.dobRecvCapabilitiesAccepted(false);
    dictationOutboundBoundsModel.dobSendDictationInsertRefused(true, true, false);
    assertDictationOutboundBoundsInvariants();
    expect(dictationOutboundBoundsModel.dictationOutboundBoundsSnapshot().dobInsertRefusedSent).toBe(false);
    dictationOutboundBoundsModel.dobDisconnect();
    assertDictationOutboundBoundsInvariants();

    // 2. Runtime parity & regressions on VoiceGatewayClient.
    let saved: ClientOwnerReceipt | null = null;
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'dob-parity',
      agent: 'operator',
      ownerStore: {
        load: () => saved,
        save: (_u, r) => { saved = { ...r }; },
      },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(client);

    client.connect();
    const ws1 = harnessSockets().at(-1)!;
    ws1.onopen?.();
    ws1.receive({ ...HELLO_FRAME, features: [DICTATION_INSERT_REFUSED_FEATURE] });
    await flushMicrotasks();
    ws1.receive(ACCEPTED_FRAME(OWNER_O1));
    await flushMicrotasks();
    ws1.receive(SESSION_FRAME);
    await flushMicrotasks();
    ws1.sentRaw.length = 0;

    // sendDictationHold bounds: rejects invalid edge, non-object options, non-boolean literal/alwaysLlmTidy,
    // invalid source/delivery, malformed focus (bad pid, bad bundle_id, bad captured_at_ms).
    expect(Reflect.apply(client.sendDictationHold, client, ['held'])).toBe(false);
    expect(Reflect.apply(client.sendDictationHold, client, ['pressed', null])).toBe(false);
    expect(Reflect.apply(client.sendDictationHold, client, ['pressed', []])).toBe(false);
    expect(Reflect.apply(client.sendDictationHold, client, ['pressed', { literal: 'yes' }])).toBe(false);
    expect(Reflect.apply(client.sendDictationHold, client, ['pressed', { source: 'bluetooth' }])).toBe(false);
    expect(Reflect.apply(client.sendDictationHold, client, ['pressed', { delivery: 'instant' }])).toBe(false);
    expect(Reflect.apply(client.sendDictationHold, client, ['pressed', { alwaysLlmTidy: 1 }])).toBe(false);
    expect(Reflect.apply(client.sendDictationHold, client, ['pressed', { focus: 'bad' }])).toBe(false);
    expect(client.sendDictationHold('pressed', { focus: { pid: -1, bundle_id: 'com.apple.Notes', captured_at_ms: 1 } })).toBe(false);
    expect(client.sendDictationHold('pressed', { focus: { pid: 1.5, bundle_id: 'com.apple.Notes', captured_at_ms: 1 } })).toBe(false);
    expect(client.sendDictationHold('pressed', { focus: { pid: 42, bundle_id: 'bad/bundle\n', captured_at_ms: 1 } })).toBe(false);
    expect(client.sendDictationHold('pressed', { focus: { pid: 42, bundle_id: 'com.apple.Notes', captured_at_ms: Number.NaN } })).toBe(false);
    expect(client.sendDictationHold('pressed', {
      literal: false,
      focus: { pid: 42, bundle_id: 'com.apple.Notes', captured_at_ms: 1_000 },
      source: 'remote',
      delivery: 'review',
      alwaysLlmTidy: true,
    })).toBe(true);
    expect(client.sendDictationHold('released', {
      focus: { pid: 42, bundle_id: null, captured_at_ms: 2_000 },
      source: 'remote',
      delivery: 'review',
      alwaysLlmTidy: true,
    })).toBe(true);

    // sendDictationTidyRequest bounds: rejects bad requestId, blank/overlong/unsafe/surrogate text,
    // unsafe/non-string/overlong style, non-boolean alwaysLlmTidy; allows multiline text & blank style.
    for (const badId of ['', '   ', 'd 1', 'd\n1', 'd\x1b[31m', 'd\u202e1', 'd\uD8001', 'x'.repeat(129), '🦊'.repeat(65)]) {
      expect(client.sendDictationTidyRequest(badId, 'hello')).toBe(false);
      expect(client.sendDictationReview(badId, 'send')).toBe(false);
      expect(client.sendDictationInserted(badId, {
        receipt_id: 'r-1', location: 0, length: 2, chars: 2, text_provable: true, binding: 'range',
      })).toBe(false);
      expect(client.sendDictationInsertRefused(badId, { reason: 'target_changed_app' })).toBe(false);
      expect(client.sendDictationErased(badId, { outcome: 'erased' })).toBe(false);
    }
    expect(client.sendDictationTidyRequest('d1', '')).toBe(false);
    expect(client.sendDictationTidyRequest('d1', '   ')).toBe(false);
    expect(client.sendDictationTidyRequest('d1', 'hi\x00there')).toBe(false);
    expect(client.sendDictationTidyRequest('d1', 'hi\x1b[31m')).toBe(false);
    expect(client.sendDictationTidyRequest('d1', 'hi\u200bthere')).toBe(false);
    expect(client.sendDictationTidyRequest('d1', 'hi\uD800there')).toBe(false);
    expect(client.sendDictationTidyRequest('d1', 'a'.repeat(4_001))).toBe(false);
    expect(client.sendDictationTidyRequest('d1', '🦊'.repeat(4_001))).toBe(false);
    expect(Reflect.apply(client.sendDictationTidyRequest, client, ['d1', 'hello', 42])).toBe(false);
    expect(client.sendDictationTidyRequest('d1', 'hello', 'email\n')).toBe(false);
    expect(client.sendDictationTidyRequest('d1', 'hello', 'email\u202e')).toBe(false);
    expect(client.sendDictationTidyRequest('d1', 'hello', 'email\uD800')).toBe(false);
    expect(client.sendDictationTidyRequest('d1', 'hello', 'two words')).toBe(false);
    expect(client.sendDictationTidyRequest('d1', 'hello', 's'.repeat(33))).toBe(false);
    expect(Reflect.apply(client.sendDictationTidyRequest, client, ['d1', 'hello', 'email', 'yes'])).toBe(false);
    expect(client.sendDictationTidyRequest('d1', 'line1\nline2', '   ', null)).toBe(true);
    expect(client.sendDictationTidyRequest('d1', 'um hello', ' coding ', true)).toBe(true);

    // sendDictationReview bounds: rejects choices outside closed set ('send' | 'plain' | 'scratch' | 'timeout').
    expect(Reflect.apply(client.sendDictationReview, client, ['d1', 'insert'])).toBe(false);
    expect(Reflect.apply(client.sendDictationReview, client, ['d1', null])).toBe(false);
    expect(client.sendDictationReview('d1', 'plain')).toBe(true);

    // sendDictationInserted bounds: rejects null/malformed proof, unsafe receipt_id, negative/u32-overflow chars, bad binding.
    expect(Reflect.apply(client.sendDictationInserted, client, ['d1', null])).toBe(false);
    expect(Reflect.apply(client.sendDictationInserted, client, ['d1', {}])).toBe(false);
    expect(client.sendDictationInserted('d1', {
      receipt_id: '', location: 0, length: 2, chars: 2, text_provable: true, binding: 'range',
    })).toBe(false);
    expect(client.sendDictationInserted('d1', {
      receipt_id: 'r\x1b[31m', location: 0, length: 2, chars: 2, text_provable: true, binding: 'range',
    })).toBe(false);
    expect(client.sendDictationInserted('d1', {
      receipt_id: 'r-1', location: 0, length: 2, chars: 0x1_0000_0000, text_provable: true, binding: 'range',
    })).toBe(false);
    expect(Reflect.apply(client.sendDictationInserted, client, ['d1', {
      receipt_id: 'r-1', location: 0, length: 2, chars: 2, text_provable: true, binding: 'other',
    }])).toBe(false);
    expect(client.sendDictationInserted('d1', {
      receipt_id: 'r-1', location: 0, length: 4, chars: 4, text_provable: true, binding: 'range',
    })).toBe(true);

    // sendDictationInsertRefused bounds: rejects null/non-object refusal, bad reason, bad bundle ids (never throws).
    expect(Reflect.apply(client.sendDictationInsertRefused, client, ['d1', null])).toBe(false);
    expect(Reflect.apply(client.sendDictationInsertRefused, client, ['d1', []])).toBe(false);
    expect(client.sendDictationInsertRefused('d1', { reason: 'bad reason\n' })).toBe(false);
    expect(client.sendDictationInsertRefused('d1', { reason: 'target_changed_app', expected: 'bad/bundle' })).toBe(false);
    expect(client.sendDictationInsertRefused('d1', { reason: 'target_changed_app', actual: 'bad\u202e' })).toBe(false);
    expect(client.sendDictationInsertRefused('d1', {
      reason: 'target_changed_app', expected: 'com.apple.Notes', actual: 'com.apple.Safari',
    })).toBe(true);

    // sendDictationErased bounds: strips unsafe/overlong optional fields & u32-overflow chars while coercing bad outcome to failed.
    expect(client.sendDictationErased('d1', {
      outcome: 'erased',
      reason: 'ok\x1b[31m',
      method: 'delete_range',
      binding_reason: 'x'.repeat(129),
      chars: 0x1_0000_0000,
      binding_intact: true,
    })).toBe(true);
    expect(client.sendDictationErased('d1', null)).toBe(true);

    expect(ws1.sent).toEqual([
      {
        type: 'dictation_hold',
        state: 'pressed',
        literal: false,
        focus: { pid: 42, bundle_id: 'com.apple.Notes', captured_at_ms: 1_000 },
        source: 'remote',
        delivery: 'review',
        always_llm_tidy: true,
      },
      {
        type: 'dictation_hold',
        state: 'released',
        literal: true,
        focus: { pid: 42, bundle_id: null, captured_at_ms: 2_000 },
      },
      { type: 'dictation_tidy_request', request_id: 'd1', text: 'line1\nline2' },
      { type: 'dictation_tidy_request', request_id: 'd1', text: 'um hello', style: 'coding', always_llm_tidy: true },
      { type: 'dictation_review', request_id: 'd1', choice: 'plain' },
      {
        type: 'dictation_inserted',
        request_id: 'd1',
        proof: { receipt_id: 'r-1', location: 0, length: 4, chars: 4, text_provable: true, binding: 'range' },
      },
      {
        type: 'dictation_inserted',
        request_id: 'd1',
        refused: { reason: 'target_changed_app', expected: 'com.apple.Notes', actual: 'com.apple.Safari' },
      },
      { type: 'dictation_erased', request_id: 'd1', outcome: 'erased', method: 'delete_range', binding_intact: true },
      { type: 'dictation_erased', request_id: 'd1', outcome: 'failed' },
    ]);
  });

  test('playbackVadBrowserSttBounds.tla.ts model parity and regressions: finishAudioPlayback, reportAudioPlaybackObserved, sendMicrophoneAudioFrame, sendVadHint, and sendBrowserDictation', async () => {
    // 1. Offline TLA-ts model coverage across start_session_pending, invalid bounds, queue caps, and reconnects.
    playbackVadBrowserSttBoundsModel.pvbConnect();
    playbackVadBrowserSttBoundsModel.pvbRecvHello();
    playbackVadBrowserSttBoundsModel.pvbRecvCapabilitiesAccepted(true);
    playbackVadBrowserSttBoundsModel.pvbFinishAudioPlayback(true, true, false);
    playbackVadBrowserSttBoundsModel.pvbReportAudioPlaybackObserved(true, 'true', false);
    playbackVadBrowserSttBoundsModel.pvbSendVadHint(true, 'finite', true, false);
    playbackVadBrowserSttBoundsModel.pvbSendBrowserDictation(false, false, false);
    playbackVadBrowserSttBoundsModel.pvbSendBrowserDictation(true, false, false);
    playbackVadBrowserSttBoundsModel.pvbSendBrowserDictation(true, true, false);
    assertPlaybackVadBrowserSttBoundsInvariants();
    expect(playbackVadBrowserSttBoundsModel.playbackVadBrowserSttBoundsSnapshot()).toMatchObject({
      pvbStage: 'start_session_pending',
      pvbTurnControlSent: false,
      pvbQueueLen: 1,
      pvbQueueJoinedValid: true,
    });

    playbackVadBrowserSttBoundsModel.pvbFinishStartSession(false);
    playbackVadBrowserSttBoundsModel.pvbRecvSessionStarted(false);
    assertPlaybackVadBrowserSttBoundsInvariants();
    expect(playbackVadBrowserSttBoundsModel.playbackVadBrowserSttBoundsSnapshot()).toMatchObject({
      pvbStage: 'accepted',
      pvbSessionBound: true,
      pvbQueueLen: 0,
      pvbBrowserDictationSent: true,
    });

    playbackVadBrowserSttBoundsModel.pvbSendMicrophoneAudioFrame(true, true, 'echo_risk', true, false, false, true, false);
    assertPlaybackVadBrowserSttBoundsInvariants();
    expect(playbackVadBrowserSttBoundsModel.playbackVadBrowserSttBoundsSnapshot()).toMatchObject({
      pvbObservedEchoRisk: true,
      pvbObservedRefUncalibrated: true,
      pvbObservedPlayback: false,
    });

    playbackVadBrowserSttBoundsModel.pvbReportAudioPlaybackObserved(true, 'true', false);
    playbackVadBrowserSttBoundsModel.pvbFinishAudioPlayback(true, false, false);
    assertPlaybackVadBrowserSttBoundsInvariants();
    expect(playbackVadBrowserSttBoundsModel.playbackVadBrowserSttBoundsSnapshot()).toMatchObject({
      pvbObservedPlayback: true,
      pvbObservedEchoRisk: false,
      pvbFinishedPlayback: false,
    });

    playbackVadBrowserSttBoundsModel.pvbFinishAudioPlayback(true, true, false);
    playbackVadBrowserSttBoundsModel.pvbDisconnect();
    assertPlaybackVadBrowserSttBoundsInvariants();
    expect(playbackVadBrowserSttBoundsModel.playbackVadBrowserSttBoundsSnapshot()).toMatchObject({
      pvbStage: 'closed',
      pvbSessionBound: false,
      pvbObservedPlayback: false,
      pvbObservedEchoRisk: false,
      pvbObservedRefUncalibrated: false,
      pvbFinishedPlayback: false,
    });

    // 2. Runtime parity & regressions on VoiceGatewayClient, browserDictationControl, and BrowserDictationQueue.
    let saved: ClientOwnerReceipt | null = null;
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'pvb-parity',
      agent: 'operator',
      ownerStore: {
        load: () => saved,
        save: (_u, r) => { saved = { ...r }; },
      },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(client);

    // Offline browser dictation: rejects unsafe/overlong text (never queues), evicts oldest when joined size > 16k chars.
    for (const bad of ['', '   ', 'hi\x00', 'hi\x1b[31m', 'hi\u200b', 'hi\u202e', 'hi\uD800', 'a'.repeat(16_001)]) {
      expect(browserDictationControl(bad)).toBeNull();
      expect(client.sendBrowserDictation(bad)).toBe('refused');
    }
    expect(Reflect.apply(client.sendBrowserDictation, client, [42])).toBe('refused');
    const q = new BrowserDictationQueue();
    expect(q.push('bad\x1b[31m', 1_000)).toBe(false);
    expect(q.push('bad\uD800', 1_000)).toBe(false);
    expect(q.push('a'.repeat(16_001), 1_000)).toBe(false);
    expect(q.size).toBe(0);
    expect(q.push('a'.repeat(9_000), 1_000)).toBe(true);
    expect(q.push('b'.repeat(9_000), 1_001)).toBe(true);
    expect(q.size).toBe(1);
    expect(q.dropped).toBe(1);
    expect(q.take(1_002)).toBe('b'.repeat(9_000));

    // Queue two large offline lines on client; second evicts first so session_started flush never wedges.
    expect(client.sendBrowserDictation('x'.repeat(10_000))).toBe('queued');
    expect(client.sendBrowserDictation('y'.repeat(10_000))).toBe('queued');

    client.connect();
    const ws1 = harnessSockets().at(-1)!;
    ws1.onopen?.();
    ws1.receive(HELLO_FRAME);
    await flushMicrotasks();
    ws1.receive(ACCEPTED_FRAME(OWNER_O1));
    await flushMicrotasks();
    ws1.sentRaw.length = 0;
    ws1.receive(SESSION_FRAME);
    await flushMicrotasks();
    expect(ws1.sent).toEqual([{ type: 'text_utterance', text: 'y'.repeat(10_000), stt_source: 'browser' }]);
    ws1.sentRaw.length = 0;

    // Online browser dictation supports multiline clean text and rejects unsafe text.
    expect(client.sendBrowserDictation('line1\nline2')).toBe('sent');
    expect(client.sendBrowserDictation('bad\u202etext')).toBe('refused');
    expect(ws1.sent).toEqual([{ type: 'text_utterance', text: 'line1\nline2', stt_source: 'browser' }]);
    ws1.sentRaw.length = 0;

    const badIds = ['', '   ', 't 1', 't\n1', 't\x001', 't\x1b[31m', 't\u200b1', 't\u202e1', 't\uD8001', 'x'.repeat(129)];
    const validLease = { turnId: 'turn-1', playbackId: '0' };

    // reportAudioPlaybackObserved bounds: rejects null/primitive/array/prototype lease, non-boolean active, bad ids.
    expect(Reflect.apply(client.reportAudioPlaybackObserved, client, [null, true])).toBe(false);
    expect(Reflect.apply(client.reportAudioPlaybackObserved, client, [undefined, false])).toBe(false);
    expect(Reflect.apply(client.reportAudioPlaybackObserved, client, [[], true])).toBe(false);
    expect(Reflect.apply(client.reportAudioPlaybackObserved, client, [Object.create(validLease), true])).toBe(false);
    expect(Reflect.apply(client.reportAudioPlaybackObserved, client, [validLease, 1])).toBe(false);
    expect(Reflect.apply(client.reportAudioPlaybackObserved, client, [validLease, 'true'])).toBe(false);
    for (const badId of badIds) {
      expect(client.reportAudioPlaybackObserved({ turnId: badId, playbackId: '0' }, true)).toBe(false);
      expect(client.reportAudioPlaybackObserved({ turnId: 'turn-1', playbackId: badId }, true)).toBe(false);
    }
    expect(ws1.sent).toEqual([]);
    expect(client.reportAudioPlaybackObserved(validLease, true)).toBe(true);
    expect(ws1.sent).toEqual([{ type: 'audio_playback_observed', turn_id: 'turn-1', playback_id: '0', active: true }]);
    ws1.sentRaw.length = 0;

    // finishAudioPlayback bounds: rejects bad ids and malformed/prototype/overflow playout without clearing lease!
    const validPlayout = {
      chunks: 4,
      gaps: 1,
      gap_ms: 40,
      max_gap_ms: 40,
      min_buffer_ahead_ms: 120,
      drains: 0,
      output_stalled: { edge: 'mid_reply' as const, lag_ms: -12, context_state: 'running' as const },
    };
    for (const badId of badIds) {
      expect(client.finishAudioPlayback(badId, '0')).toBe(false);
      expect(client.finishAudioPlayback('turn-1', badId)).toBe(false);
    }
    for (const badPlayout of [
      null,
      [],
      'bad',
      Object.create(validPlayout),
      { ...validPlayout, chunks: -1 },
      { ...validPlayout, chunks: 1.5 },
      { ...validPlayout, chunks: Number.NaN },
      { ...validPlayout, chunks: Number.POSITIVE_INFINITY },
      { ...validPlayout, chunks: 0x1_0000_0000 },
      { ...validPlayout, gaps: -1 },
      { ...validPlayout, gap_ms: 0x1_0000_0000 },
      { ...validPlayout, max_gap_ms: Number.NaN },
      { ...validPlayout, min_buffer_ahead_ms: -5 },
      { ...validPlayout, drains: -1 },
      { ...validPlayout, drains: 0x1_0000_0000 },
      { ...validPlayout, output_stalled: [] },
      { ...validPlayout, output_stalled: Object.create(validPlayout.output_stalled) },
      { ...validPlayout, output_stalled: { edge: 'bogus', lag_ms: 10, context_state: 'running' } },
      { ...validPlayout, output_stalled: { edge: 'mid_reply', lag_ms: 0x8000_0000, context_state: 'running' } },
      { ...validPlayout, output_stalled: { edge: 'mid_reply', lag_ms: -0x8000_0001, context_state: 'running' } },
      { ...validPlayout, output_stalled: { edge: 'mid_reply', lag_ms: Number.NaN, context_state: 'running' } },
      { ...validPlayout, output_stalled: { edge: 'mid_reply', lag_ms: 10, context_state: 'bogus' } },
    ]) {
      expect(Reflect.apply(client.finishAudioPlayback, client, ['turn-1', '0', badPlayout])).toBe(false);
    }
    expect(ws1.sent).toEqual([]);
    // Valid finish with extra unknown property stripped cleanly retires the lease.
    expect(Reflect.apply(client.finishAudioPlayback, client, [
      'turn-1',
      '0',
      { ...validPlayout, extraProp: 'drop-me', output_stalled: { ...validPlayout.output_stalled, extra: 1 } },
    ])).toBe(true);
    expect(ws1.sent).toEqual([{
      type: 'audio_playback_finished',
      turn_id: 'turn-1',
      playback_id: '0',
      playout: validPlayout,
    }]);
    ws1.sentRaw.length = 0;

    // sendVadHint bounds: rejects non-boolean speaking, non-number confidence, malformed/prototype/overflow residual.
    const validResidual = {
      correlation: 0.4,
      residual_rms: 0.2,
      input_rms: 0.5,
      echo_delay_samples: 48,
      reference_valid: true,
      frame_samples: 480,
    };
    expect(Reflect.apply(client.sendVadHint, client, [1, 0.5])).toBe(false);
    expect(Reflect.apply(client.sendVadHint, client, ['true', 0.5])).toBe(false);
    expect(Reflect.apply(client.sendVadHint, client, [true, '0.5'])).toBe(false);
    for (const badResidual of [
      null,
      [],
      'bad',
      Object.create(validResidual),
      { ...validResidual, correlation: Number.NaN },
      { ...validResidual, correlation: -0.1 },
      { ...validResidual, correlation: 1.1 },
      { ...validResidual, residual_rms: Number.POSITIVE_INFINITY },
      { ...validResidual, input_rms: -1 },
      { ...validResidual, reference_valid: 'yes' },
      { ...validResidual, frame_samples: -1 },
      { ...validResidual, frame_samples: 1.5 },
      { ...validResidual, frame_samples: 0x1_0000_0000 },
      { ...validResidual, echo_delay_samples: -1 },
      { ...validResidual, echo_delay_samples: 0x1_0000_0000 },
    ]) {
      expect(Reflect.apply(client.sendVadHint, client, [true, 0.8, badResidual])).toBe(false);
    }
    expect(ws1.sent).toEqual([]);
    expect(client.sendVadHint(true, Number.NaN)).toBe(true);
    expect(client.sendVadHint(true, Number.POSITIVE_INFINITY)).toBe(true);
    expect(Reflect.apply(client.sendVadHint, client, [true, 1.5, { ...validResidual, extra: 'drop' }])).toBe(true);
    expect(ws1.sent).toEqual([
      { type: 'vad_hint', speaking: true, confidence: null },
      { type: 'vad_hint', speaking: true, confidence: null },
      { type: 'vad_hint', speaking: true, confidence: 1, residual: validResidual },
    ]);
    ws1.sentRaw.length = 0;

    // sendMicrophoneAudioFrame bounds: rejects invalid frame/playback/ids and omits invalid playedMs/mediaChunks.
    const micFrame: MicrophoneAudioFrame = { pcm16: new ArrayBuffer(16), float32: new Float32Array(8) };
    expect(Reflect.apply(client.sendMicrophoneAudioFrame, client, [null])).toBe(false);
    expect(Reflect.apply(client.sendMicrophoneAudioFrame, client, [{ pcm16: 'bad', float32: new Float32Array(8) }])).toBe(false);
    expect(Reflect.apply(client.sendMicrophoneAudioFrame, client, [micFrame, null])).toBe(false);
    expect(Reflect.apply(client.sendMicrophoneAudioFrame, client, [micFrame, { turnId: 't2', playbackId: '0', active: 'yes', samples: new Float32Array() }])).toBe(false);
    expect(Reflect.apply(client.sendMicrophoneAudioFrame, client, [micFrame, Object.create({ turnId: 't2', playbackId: '0', active: true, samples: new Float32Array() })])).toBe(false);
    for (const badId of badIds) {
      expect(client.sendMicrophoneAudioFrame(micFrame, { turnId: badId, playbackId: '0', active: true, samples: new Float32Array() }, 10)).toBe(false);
      expect(client.sendMicrophoneAudioFrame(micFrame, { turnId: 't2', playbackId: badId, active: false, echoRisk: true, calibrated: false, samples: new Float32Array() }, 10)).toBe(false);
    }
    expect(ws1.sent).toEqual([]);

    // Active frame with negative playedMs and u32-overflow mediaChunks omits both invalid stamps cleanly.
    expect(client.sendMicrophoneAudioFrame(micFrame, {
      turnId: 't2',
      playbackId: '0',
      active: true,
      playedMs: -5,
      mediaChunks: 0x1_0000_0000,
      samples: new Float32Array(),
    }, 10)).toBe(true);
    // Active frame with valid playedMs and negative/float mediaChunks keeps played_ms and omits invalid media_chunks.
    expect(client.sendMicrophoneAudioFrame(micFrame, {
      turnId: 't2',
      playbackId: '0',
      active: true,
      playedMs: 123.456,
      mediaChunks: -1,
      samples: new Float32Array(),
    }, 20)).toBe(true);
    // Active frame with valid playedMs and valid u32 mediaChunks sends both.
    expect(client.sendMicrophoneAudioFrame(micFrame, {
      turnId: 't2',
      playbackId: '0',
      active: true,
      playedMs: 250.5,
      mediaChunks: 3,
      samples: new Float32Array(),
    }, 30)).toBe(true);
    // Echo-risk + uncalibrated reference frame sends clean bounded audio_echo_risk_observed and audio_playback_reference_observed.
    expect(client.sendMicrophoneAudioFrame(micFrame, {
      turnId: 't2',
      playbackId: '0',
      active: false,
      echoRisk: true,
      calibrated: false,
      samples: new Float32Array(),
    }, 40)).toBe(true);

    const controlTypes = ws1.sent.filter((frame) =>
      frame.type === 'audio_playback_observed'
      || frame.type === 'audio_echo_risk_observed'
      || frame.type === 'audio_playback_reference_observed',
    );
    expect(controlTypes).toEqual([
      { type: 'audio_playback_observed', turn_id: 't2', playback_id: '0', active: true },
      { type: 'audio_playback_observed', turn_id: 't2', playback_id: '0', active: true, played_ms: 123.46 },
      { type: 'audio_playback_observed', turn_id: 't2', playback_id: '0', active: true, played_ms: 250.5, media_chunks: 3 },
      { type: 'audio_playback_observed', turn_id: 't2', playback_id: '0', active: false },
      { type: 'audio_echo_risk_observed', turn_id: 't2', playback_id: '0', active: true },
      { type: 'audio_playback_reference_observed', turn_id: 't2', playback_id: '0', calibrated: false },
    ]);
  });

  test('parity + regression: inboundServerEventBounds TLA-ts model and VoiceGatewayClient inbound ServerEvent wire hardening', async () => {
    // Drive the TLA-ts model through handshake, hostile/malformed frames, audio correlation, and reconnect.
    inboundServerEventBoundsModel.iseDisconnect();
    inboundServerEventBoundsModel.iseConnect(true);
    assertInboundServerEventBoundsInvariants();
    inboundServerEventBoundsModel.iseRecvPreAdmissionFrame(false, true);
    assertInboundServerEventBoundsInvariants();
    inboundServerEventBoundsModel.iseConnect(true);
    inboundServerEventBoundsModel.iseRecvHello();
    inboundServerEventBoundsModel.iseRecvCapabilitiesAccepted();
    inboundServerEventBoundsModel.iseRecvSessionStarted('hostile');
    assertInboundServerEventBoundsInvariants();
    inboundServerEventBoundsModel.iseRecvPlaybackPause(true, 'paused', false);
    expect(inboundServerEventBoundsModel.inboundServerEventBoundsSnapshot().isePlaybackPaused).toBe(false);
    inboundServerEventBoundsModel.iseRecvPlaybackPause(true, 'paused', true);
    expect(inboundServerEventBoundsModel.inboundServerEventBoundsSnapshot().isePlaybackPaused).toBe(true);
    inboundServerEventBoundsModel.iseRecvModelChanged(true, false, true);
    inboundServerEventBoundsModel.iseRecvModelsAvailable(true, 'hostile');
    inboundServerEventBoundsModel.iseRecvVoiceProfiles(true, false, false);
    inboundServerEventBoundsModel.iseRecvTranscriptOrDelta(true, false, false, true);
    inboundServerEventBoundsModel.iseRecvState(true, true, false);
    inboundServerEventBoundsModel.iseRecvReadingOrTool(true, false, false, false);
    inboundServerEventBoundsModel.iseRecvDictation(true, false, false, true);
    inboundServerEventBoundsModel.iseRequestProfileSwitch();
    inboundServerEventBoundsModel.iseRecvError(true, false, true, false);
    expect(inboundServerEventBoundsModel.inboundServerEventBoundsSnapshot().iseProfileSelectionPending).toBe(true);
    inboundServerEventBoundsModel.iseRecvAudioChunkMeta(true, true, true, true);
    expect(inboundServerEventBoundsModel.inboundServerEventBoundsSnapshot().isePendingAudioCount).toBe(1);
    inboundServerEventBoundsModel.iseRecvAudioReset(true);
    expect(inboundServerEventBoundsModel.inboundServerEventBoundsSnapshot().isePendingAudioCount).toBe(0);
    inboundServerEventBoundsModel.iseRecvAudioChunkMeta(true, true, true, true);
    inboundServerEventBoundsModel.iseRecvBinaryAudio(true);
    expect(inboundServerEventBoundsModel.inboundServerEventBoundsSnapshot().isePendingAudioCount).toBe(0);
    inboundServerEventBoundsModel.iseRecvAudioChunkMeta(true, true, false, true);
    expect(inboundServerEventBoundsModel.inboundServerEventBoundsSnapshot().iseStage).toBe('closed');
    assertInboundServerEventBoundsInvariants();

    const flush = () => new Promise<void>((resolve) => setImmediate(resolve));
    const events: VoiceClientEvent[] = [];
    const traces: Array<{ event: string; data?: VoiceDiagnosticRecord }> = [];
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'inbound-bounds-test',
      agent: 'operator',
      persona: 'fox',
      voice: 'calm',
      model: 'gpt-safe',
      playbackPause: true,
      ownerStore: { load: () => null, save: () => {} },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
      onTrace: (event, data) => traces.push({ event, data }),
    });
    registerHarnessClient(client);
    client.onEvent((ev) => {
      events.push(ev);
    });
    client.connect();
    const ws1 = harnessSockets()[0]!;
    ws1.onopen?.();
    ws1.receive(HELLO_FRAME);
    await flush();
    ws1.receive(ACCEPTED_FRAME());
    await flush();
    ws1.receive({ ...SESSION_FRAME, model: 'bad\x1b[31m\u202e' });
    await flush();
    expect(ws1.closed).toBe(false);
    events.length = 0;
    ws1.sentRaw.length = 0;

    // 1. playback_pause: negative, float, overflow, non-number paused_ms fail closed; hostile reason falls back to 'unknown'.
    ws1.receive({ type: 'playback_pause', state: 'resumed', reason: 'dictation_hold', paused_ms: -5 });
    ws1.receive({ type: 'playback_pause', state: 'resumed', reason: 'dictation_hold', paused_ms: 12.5 });
    ws1.receive({ type: 'playback_pause', state: 'resumed', reason: 'dictation_hold', paused_ms: 1e13 });
    ws1.receive({ type: 'playback_pause', state: 'paused', reason: 'dictation_hold', paused_ms: '50' });
    ws1.receive({ type: 'playback_pause', state: 'paused', reason: '\x1b[31m\u202e\uD800' });
    ws1.receive({ type: 'playback_pause', state: 'resumed', reason: 'dictation_hold', paused_ms: 250 });
    await flush();
    expect(events.filter((e) => e.type === 'playback_pause')).toEqual([
      { type: 'playback_pause', paused: true, reason: 'unknown' },
      { type: 'playback_pause', paused: false, reason: 'dictation_hold', pausedMs: 250 },
    ]);
    events.length = 0;

    // 2. model_changed & models_available: reject hostile/oversized models & non-boolean sticky without poisoning model state.
    ws1.receive({ type: 'model_changed', model: 'bad\x1b[31m' });
    ws1.receive({ type: 'model_changed', model: 'bad\u202e' });
    ws1.receive({ type: 'model_changed', model: 'bad\uD800' });
    ws1.receive({ type: 'model_changed', model: '   ' });
    ws1.receive({ type: 'model_changed', model: 'm'.repeat(257) });
    ws1.receive({ type: 'model_changed', model: 'sonnet', sticky: 'false' });
    ws1.receive({ type: 'models_available', models: ['good-a', 'bad\x1b[31m', '   ', 42], current: 12345 });
    ws1.receive({ type: 'models_available', models: ['good-b'], current: '\u202e\x00' });
    await flush();
    expect(events.filter((e) => e.type === 'model_changed')).toEqual([]);
    expect(events.filter((e) => e.type === 'models_available')).toEqual([
      { type: 'models_available', models: ['good-a'], current: null },
      { type: 'models_available', models: ['good-b'], current: null },
    ]);
    events.length = 0;

    // 3. voice_profiles_available: hostile current_persona/current_voice do not poison client state; personas are bounded & own-property only.
    const protoPersona = Object.create({ id: 'inherited', display_name: 'Inherited', voices: [{ id: 'v1', label: 'V1' }] });
    ws1.receive({
      type: 'voice_profiles_available',
      personas: [
        protoPersona,
        { id: 'bad\u202e', display_name: 'Bad', voices: [] },
        { id: 'good_p', display_name: 'Good\x1b[31m', voices: [{ id: 'bad\uD800', label: 'X' }, { id: 'good_v', label: 'Good Voice' }] },
      ],
      current_persona: 'evil\x1b[31m\u202e',
      current_voice: 'v'.repeat(129),
      current_voice_label: 'Label\x1b[31m\uD800',
      voice_source: 'src\u202e',
      voice_selection_locked: false,
    });
    await flush();
    const vpEvents = events.filter((e) => e.type === 'voice_profiles_available');
    expect(vpEvents).toHaveLength(1);
    expect(vpEvents[0]).toEqual({
      type: 'voice_profiles_available',
      personas: [{ id: 'good_p', displayName: 'Good', voices: [{ id: 'good_v', label: 'Good Voice' }] }],
      currentPersona: 'fox',
      currentVoice: 'calm',
      currentVoiceLabel: 'Label',
      voiceSource: 'src',
      selectionLocked: false,
    });
    events.length = 0;

    // 4. user_transcript & assistant_delta: sanitize hostile text, drop pure-hostile/oversized/bad-id, clamp/omit bad confidence/utterance_id/replaces.
    ws1.receive({
      type: 'user_transcript',
      session_id: 'sess-tla-1',
      text: 'hello \x1b[31mworld\u202e\uD800',
      final: true,
      confidence: 1.5,
      utterance_id: 'bad id\x1b[31m',
      replaces: { from_line: 0x1_0000_0000, to_line: 0x1_0000_0001 },
    });
    ws1.receive({
      type: 'user_transcript',
      session_id: 'sess-tla-1',
      text: '\x1b[31m\u202e',
      final: true,
      confidence: 0.5,
    });
    ws1.receive({
      type: 'user_transcript',
      session_id: 'bad\u202e',
      text: 'ok',
      final: true,
      confidence: 0.5,
    });
    ws1.receive({
      type: 'user_transcript',
      session_id: 'sess-tla-1',
      text: 'a'.repeat(70_000),
      final: true,
      confidence: 0.5,
    });
    ws1.receive({ type: 'assistant_delta', turn_id: '', delta: 'nope' });
    ws1.receive({ type: 'assistant_delta', turn_id: 't\u202e', delta: 'nope' });
    ws1.receive({ type: 'assistant_delta', turn_id: 't1', delta: '\x1b[31m\u202e\uD800' });
    ws1.receive({ type: 'assistant_delta', turn_id: 't1', delta: 'a'.repeat(70_000) });
    ws1.receive({ type: 'assistant_delta', turn_id: 't1', delta: 'hi\x1b[31m\u202e\uD800\n' });
    await flush();
    expect(events.filter((e) => e.type === 'user_transcript')).toEqual([
      { type: 'user_transcript', sessionId: 'sess-tla-1', text: 'hello world', final: true, confidence: undefined },
    ]);
    expect(events.filter((e) => e.type === 'assistant_delta')).toEqual([
      { type: 'assistant_delta', turnId: 't1', delta: 'hi\n' },
    ]);
    // observedCoreEvent parity: rejects inverted replaces and out-of-range confidence.
    expect(observedCoreEvent({
      type: 'user_transcript',
      session_id: 'obs-1',
      text: 'hi\u202e',
      final: true,
      confidence: -0.2,
      utterance_id: 'bad id',
      replaces: { from_line: 5, to_line: 2 },
    })).toEqual({
      type: 'user_transcript',
      sessionId: 'obs-1',
      text: 'hi',
      final: true,
      confidence: undefined,
    });
    events.length = 0;

    // 5. state: drop structurally invalid state snapshots; strip hostile signed_approval words and unknown keys.
    ws1.receive({ type: 'state', presence: null, chips: 'not-array', mood_current: null, features: [], seq: 1, at_ms: 1 });
    ws1.receive({ type: 'state', presence: null, chips: [], mood_current: null, features: 'not-array', seq: 1, at_ms: 1 });
    ws1.receive({ type: 'state', presence: null, chips: [], mood_current: null, features: [], seq: -1, at_ms: 1 });
    ws1.receive({ type: 'state', presence: [], chips: [], mood_current: null, features: [], seq: 1, at_ms: 1 });
    ws1.receive({ type: 'state', presence: null, chips: [], mood_current: 'calm\x1b[31m', features: [], seq: 1, at_ms: 1 });
    ws1.receive({
      type: 'state',
      presence: null,
      chips: [],
      mood_current: null,
      features: ['presence'],
      seq: 3,
      at_ms: 1000,
      signed_approval: { id: 'a1', words: 'bad\u202e\x1b[31m', deadline_ms: 2000 },
      extra_injected: 'drop-me',
    });
    await flush();
    expect(events.filter((e) => e.type === 'state')).toEqual([
      {
        type: 'state',
        state: { presence: null, chips: [], mood_current: null, features: ['presence'], seq: 3, at_ms: 1000 },
      },
    ]);
    events.length = 0;

    // 6. reading_progress & tool_receipt: drop malformed/non-string optional fields, overflow/inconsistent counts, hostile ids/codes.
    ws1.receive({
      type: 'reading_progress',
      entry_id: 'e1',
      state: 'reading',
      title: { evil: 1 },
      cursor: 0,
      segments: 2,
      words_total: 10,
      words_remaining: 10,
      position: 'start',
    });
    ws1.receive({
      type: 'reading_progress',
      entry_id: 'e1',
      state: 'reading',
      cursor: 5,
      segments: 2,
      words_total: 10,
      words_remaining: 10,
      position: 'start',
    });
    ws1.receive({
      type: 'reading_progress',
      entry_id: 'e1',
      state: 'reading',
      cursor: 0,
      segments: 2,
      words_total: 10,
      words_remaining: 20,
      position: 'start',
    });
    ws1.receive({
      type: 'reading_progress',
      entry_id: 'e1\u202e',
      state: 'reading',
      cursor: 0,
      segments: 2,
      words_total: 10,
      words_remaining: 5,
      position: 'start',
    });
    ws1.receive({
      type: 'tool_receipt',
      request_id: 'r\u202e',
      tool: 'pi_test',
      ok: true,
      ms: 5,
    });
    ws1.receive({
      type: 'tool_receipt',
      request_id: 'r0',
      tool: 'pi\u202e',
      ok: true,
      ms: 5,
    });
    ws1.receive({
      type: 'tool_receipt',
      request_id: 'r1',
      tool: 'pi_test',
      ok: false,
      ms: 5,
      code: 'BAD CODE\x1b[31m',
      message: 'x'.repeat(3000),
    });
    ws1.receive({
      type: 'tool_receipt',
      request_id: 'r2',
      tool: 'pi_test',
      ok: true,
      ms: 5,
      message: 'done\x1b[31m\uD800',
    });
    await flush();
    expect(events.filter((e) => e.type === 'reading_progress')).toEqual([]);
    expect(events.filter((e) => e.type === 'tool_receipt')).toEqual([
      { type: 'tool_receipt', requestId: 'r1', tool: 'pi_test', ok: false, ms: 5, code: null, message: null, details: null },
      { type: 'tool_receipt', requestId: 'r2', tool: 'pi_test', ok: true, ms: 5, code: null, message: 'done', details: null },
    ]);
    events.length = 0;

    // 7. dictation parsers: fail closed on empty/hostile request_id, hostile/oversized text, bad bundle ids, bad receipt_id.
    expect(parseDictationText({ type: 'dictation_text', request_id: '', text: 'hi', literal: true, source: 'hold' })).toBeNull();
    expect(parseDictationText({ type: 'dictation_text', request_id: 'd1\u202e', text: 'hi', literal: true, source: 'hold' })).toBeNull();
    expect(parseDictationText({ type: 'dictation_text', request_id: 'd1', text: 'hi\x1b[31m', literal: true, source: 'hold' })).toBeNull();
    expect(parseDictationText({ type: 'dictation_text', request_id: 'd1', text: 'hi\uD800', literal: true, source: 'hold' })).toBeNull();
    expect(parseDictationText({
      type: 'dictation_text',
      request_id: 'd1',
      text: 'hi',
      literal: true,
      source: 'hold',
      expected_bundle_id: 'bad bundle\x1b[31m',
      actual_bundle_id: 'com.apple.Terminal',
    })).toEqual({
      requestId: 'd1',
      text: 'hi',
      literal: true,
      source: 'hold',
      actualBundleId: 'com.apple.Terminal',
    });
    expect(parseDictationPartial({ type: 'dictation_partial', text: 'hi\u202e' })).toBeNull();
    expect(parseDictationPartial({ type: 'dictation_partial', text: 'hi', session_id: 'bad\u202e' })).toEqual({ text: 'hi', sessionId: null });
    expect(parseDictationTidy({ type: 'dictation_tidy', request_id: '', text: 'ok', guard: { kept_word_ratio: 1 } })).toBeNull();
    expect(parseDictationTidy({ type: 'dictation_tidy', request_id: 'r1', text: 'ok\x1b[31m', guard: { kept_word_ratio: 1 } })).toBeNull();
    expect(parseEraseLastInsert({ type: 'erase_last_insert', request_id: 'r1', receipt_id: '' })).toBeNull();
    expect(parseEraseLastInsert({ type: 'erase_last_insert', request_id: 'r1', receipt_id: 'rcpt\u202e' })).toBeNull();

    // 8. error, invocation_feedback, stt_*, liveSessionsEvent, and inherited-property guards.
    ws1.receive({ type: 'error' });
    ws1.receive({ type: 'error', code: 123, message: 'bad' });
    ws1.receive({ type: 'error', code: 'some_err', message: 'msg\uD800', request_id: 'bad req\x1b[31m' });
    ws1.receive({
      type: 'invocation_feedback',
      kind: 'armed',
      armed_request_id: 'bad\u202e',
      rearm_generation: -1,
      terminal: 'bogus_terminal',
    });
    ws1.receive({ type: 'stt_error', reason: 'bogus_reason', recoverable: true });
    await flush();
    expect(events.filter((e) => e.type === 'error')).toEqual([
      { type: 'error', message: 'some_err: msg', code: 'some_err' },
    ]);
    expect(events.filter((e) => e.type === 'invocation_feedback')).toEqual([
      { type: 'invocation_feedback', kind: 'armed' },
    ]);
    expect(events.filter((e) => e.type === 'stt_error')).toEqual([]);
    expect(parseSttRecovered(Object.create({ type: 'stt_recovered', session_id: 's1' }))).toBeNull();
    expect(parseSttRecovered({ type: 'stt_recovered', session_id: 's\x1b[31m' })).toEqual({});
    expect(parseSttLoadState(Object.create({ type: 'stt_loading', session_id: 's1' }), 'stt_loading')).toBeNull();
    expect(parseSttLoadState({ type: 'stt_ready', session_id: 's\u202e' }, 'stt_ready')).toEqual({});
    expect(liveSessionsEvent(Object.create({ sessions: [{ session_id: 's1', phase: 'idle' }] }))).toEqual({
      type: 'live_sessions',
      sessions: [],
      observable: 0,
      ownSession: null,
      requestId: null,
    });
    events.length = 0;

    // 9. audio_chunk: non-decimal index ('0x10', ' 1 ', '1e2') and hostile turn_id fail closed and retire connection.
    ws1.receive({ type: 'audio_chunk', turn_id: 'turn-1', index: '0x10', byte_len: 4, sample_rate_hz: 24_000, channels: 1 });
    await flush();
    expect(ws1.closed).toBe(true);
    expect(events.some((e) => e.type === 'error' && e.message.includes('audio_chunk_invalid'))).toBe(true);

    // 10. Reconnect and verify hostile turn_id on audio_chunk also fails closed.
    client.connect();
    const ws2 = harnessSockets().at(-1)!;
    ws2.onopen?.();
    ws2.receive(HELLO_FRAME);
    await flush();
    ws2.receive(ACCEPTED_FRAME());
    await flush();
    ws2.receive(SESSION_FRAME);
    await flush();
    events.length = 0;
    ws2.receive({ type: 'audio_chunk', turn_id: 'turn\u202e', index: '0', byte_len: 4, sample_rate_hz: 24_000, channels: 1 });
    await flush();
    expect(ws2.closed).toBe(true);
    expect(events.some((e) => e.type === 'error' && e.message.includes('audio_chunk_invalid'))).toBe(true);
    expect(traces.some((t) => t.event === 'state_signed_approval_invalid')).toBe(true);
  });

  test('passthroughStateEventBounds.tla.ts: fail-closed parsing for presence, readiness, session_lifecycle, procedure, mood, chip, chip_cleared, and state.chips', async () => {
    const assertPassthroughBoundsInvariants = () => {
      expect(passthroughStateEventBoundsModel.invPseNoPoisonedState()).toBe(true);
      expect(passthroughStateEventBoundsModel.invPseNoUnsafeOrPreAdmissionEmission()).toBe(true);
      expect(passthroughStateEventBoundsModel.invPseConnGenBounded()).toBe(true);
    };
    assertPassthroughBoundsInvariants();
    passthroughStateEventBoundsModel.pseConnect();
    passthroughStateEventBoundsModel.pseRecvPresence(true, true, true, true, true);
    expect(passthroughStateEventBoundsModel.passthroughStateEventBoundsSnapshot().psePresenceState).toBe('none');
    passthroughStateEventBoundsModel.pseAdmit();
    passthroughStateEventBoundsModel.pseRecvPresence(false, true, true, true, true);
    passthroughStateEventBoundsModel.pseRecvPresence(true, false, true, true, true);
    passthroughStateEventBoundsModel.pseRecvPresence(true, true, true, false, true);
    expect(passthroughStateEventBoundsModel.passthroughStateEventBoundsSnapshot().psePresenceState).toBe('none');
    passthroughStateEventBoundsModel.pseRecvPresence(true, true, true, true, true);
    expect(passthroughStateEventBoundsModel.passthroughStateEventBoundsSnapshot().psePresenceState).toBe('clean');
    passthroughStateEventBoundsModel.pseRecvReadiness(true, true, true, false);
    expect(passthroughStateEventBoundsModel.passthroughStateEventBoundsSnapshot().pseReadinessState).toBe('none');
    passthroughStateEventBoundsModel.pseRecvReadiness(true, true, true, true);
    passthroughStateEventBoundsModel.pseRecvSessionLifecycle(true, false, true, true);
    expect(passthroughStateEventBoundsModel.passthroughStateEventBoundsSnapshot().pseLifecycleState).toBe('none');
    passthroughStateEventBoundsModel.pseRecvSessionLifecycle(true, true, true, true);
    passthroughStateEventBoundsModel.pseRecvProcedure(true, true, false, true);
    expect(passthroughStateEventBoundsModel.passthroughStateEventBoundsSnapshot().pseProcedureState).toBe('none');
    passthroughStateEventBoundsModel.pseRecvProcedure(true, true, true, true);
    passthroughStateEventBoundsModel.pseRecvMood(true, true, false, true, true);
    expect(passthroughStateEventBoundsModel.passthroughStateEventBoundsSnapshot().pseMoodState).toBe('none');
    passthroughStateEventBoundsModel.pseRecvMood(true, true, true, true, true);
    passthroughStateEventBoundsModel.pseRecvChip(true, true, false, true, true);
    expect(passthroughStateEventBoundsModel.passthroughStateEventBoundsSnapshot().pseChipState).toBe('none');
    passthroughStateEventBoundsModel.pseRecvChip(true, true, true, true, true);
    expect(passthroughStateEventBoundsModel.passthroughStateEventBoundsSnapshot().pseChipState).toBe('live');
    passthroughStateEventBoundsModel.pseRecvChipCleared(true, false, true);
    expect(passthroughStateEventBoundsModel.passthroughStateEventBoundsSnapshot().pseChipState).toBe('live');
    passthroughStateEventBoundsModel.pseRecvChipCleared(true, true, true);
    expect(passthroughStateEventBoundsModel.passthroughStateEventBoundsSnapshot().pseChipState).toBe('cleared');
    assertPassthroughBoundsInvariants();
    passthroughStateEventBoundsModel.pseDisconnect();
    assertPassthroughBoundsInvariants();

    const flush = () => new Promise<void>((resolve) => setImmediate(resolve));
    const events: VoiceClientEvent[] = [];
    const client = new VoiceGatewayClient({
      url: 'ws://127.0.0.1:28780',
      clientId: 'passthrough-bounds-test',
      agent: 'operator',
      ownerStore: { load: () => null, save: () => {} },
      helloTimeoutMs: 0,
      livenessProbeIdleMs: 0,
    });
    registerHarnessClient(client);
    client.onEvent((ev) => {
      events.push(ev);
    });
    client.connect();
    const ws = harnessSockets()[0]!;
    ws.onopen?.();
    ws.receive(HELLO_FRAME);
    await flush();
    ws.receive(ACCEPTED_FRAME());
    await flush();
    ws.receive(SESSION_FRAME);
    await flush();
    events.length = 0;

    // 1. presence: reject bad enums, negative/non-integer numbers, hostile reason/brain_tool/turn_id, bad optional fields; strip extra keys.
    const validPresence = {
      bound: true,
      phase: 'thinking',
      radio_mode: 'cancel_assistant',
      idle_s: 0,
      anchor: 'operator',
      last_activity_at_ms: 1000,
      turn_id: 'turn-1',
      source: 'operator',
      reason: 'brain_tool_started',
      seq: 5,
      brain_tool: 'pi_code_search',
      brain_tool_outcome: 'ok',
      brain_tool_panel: 'card',
    };
    ws.receive({ type: 'presence', ...validPresence, bound: 'yes' });
    ws.receive({ type: 'presence', ...validPresence, phase: 'bogus' });
    ws.receive({ type: 'presence', ...validPresence, radio_mode: 'bogus' });
    ws.receive({ type: 'presence', ...validPresence, anchor: 'bogus' });
    ws.receive({ type: 'presence', ...validPresence, source: 'bogus' });
    ws.receive({ type: 'presence', ...validPresence, idle_s: -1 });
    ws.receive({ type: 'presence', ...validPresence, seq: 1.5 });
    ws.receive({ type: 'presence', ...validPresence, reason: 'bad\x1b[31m\u202e' });
    ws.receive({ type: 'presence', ...validPresence, reason: 'bad\uD800' });
    ws.receive({ type: 'presence', ...validPresence, reason: '' });
    ws.receive({ type: 'presence', ...validPresence, brain_tool: 'pi\u202e' });
    ws.receive({ type: 'presence', ...validPresence, brain_tool_outcome: 'bogus' });
    ws.receive({ type: 'presence', ...validPresence, brain_tool_panel: 'bogus' });
    ws.receive({ type: 'presence', ...validPresence, turn_id: 'bad turn' });
    ws.receive({ type: 'presence', ...validPresence, extra_injected: 'drop-me' });
    await flush();
    expect(events.filter((e) => e.type === 'presence')).toEqual([
      { type: 'presence', presence: validPresence },
    ]);
    // observedCoreEvent presence parity: own-property + brain_tool_panel + hostile reason fail closed.
    const inheritedPresence = Object.create(validPresence);
    Reflect.set(inheritedPresence, 'type', 'presence');
    expect(observedCoreEvent(inheritedPresence)).toBeNull();
    expect(observedCoreEvent({ type: 'presence', ...validPresence, reason: 'bad\u202e' })).toBeNull();
    expect(observedCoreEvent({ type: 'presence', ...validPresence, brain_tool_panel: 'bogus' })).toBeNull();
    expect(observedCoreEvent({ type: 'presence', ...validPresence })).toEqual({ type: 'presence', presence: validPresence });
    events.length = 0;

    // 2. readiness: closed owner/state/reason, exact u32 generation, strip extra keys.
    ws.receive({ type: 'readiness', owner: 'bogus', state: 'ready', generation: 1 });
    ws.receive({ type: 'readiness', owner: 'tts', state: 'bogus', generation: 1 });
    ws.receive({ type: 'readiness', owner: 'tts', state: 'degraded', reason: 'bogus', generation: 1 });
    ws.receive({ type: 'readiness', owner: 'tts', state: 'ready', generation: -1 });
    ws.receive({ type: 'readiness', owner: 'tts', state: 'ready', generation: 0x1_0000_0000 });
    ws.receive({ type: 'readiness', owner: 'tts', state: 'ready', generation: 1.5 });
    ws.receive({ type: 'readiness', owner: 'stt', state: 'degraded', reason: 'qualification_failed', generation: 7, injected: true });
    await flush();
    expect(events.filter((e) => e.type === 'readiness')).toEqual([
      { type: 'readiness', readiness: { owner: 'stt', state: 'degraded', reason: 'qualification_failed', generation: 7 } },
    ]);
    events.length = 0;

    // 3. session_lifecycle: closed stage/cause/outcome, bounded clean ids, strip extra keys.
    ws.receive({ type: 'session_lifecycle', stage: 'bogus' });
    ws.receive({ type: 'session_lifecycle', stage: 'started', session_id: 's\x1b[31m' });
    ws.receive({ type: 'session_lifecycle', stage: 'rotating', predecessor_session_id: 'p\u202e' });
    ws.receive({ type: 'session_lifecycle', stage: 'started', continuity_id: 'c\uD800' });
    ws.receive({ type: 'session_lifecycle', stage: 'closing', cause: 'bogus' });
    ws.receive({ type: 'session_lifecycle', stage: 'closed', outcome: 'bogus' });
    ws.receive({
      type: 'session_lifecycle',
      stage: 'closed',
      session_id: 's-9',
      predecessor_session_id: 's-8',
      continuity_id: 'cont-9',
      cause: 'end_session',
      outcome: 'succeeded',
      extra: 123,
    });
    await flush();
    expect(events.filter((e) => e.type === 'session_lifecycle')).toEqual([
      {
        type: 'session_lifecycle',
        lifecycle: {
          stage: 'closed',
          session_id: 's-9',
          predecessor_session_id: 's-8',
          continuity_id: 'cont-9',
          cause: 'end_session',
          outcome: 'succeeded',
        },
      },
    ]);
    events.length = 0;

    // 4. procedure: closed word/outcome, clean session_id & turn_id, nonnegative seq/at_ms.
    ws.receive({ type: 'procedure', word: 'bogus', outcome: 'heard', turn_id: null, session_id: 's-1', seq: 1, at_ms: 1 });
    ws.receive({ type: 'procedure', word: 'roger', outcome: 'bogus', turn_id: null, session_id: 's-1', seq: 1, at_ms: 1 });
    ws.receive({ type: 'procedure', word: 'roger', outcome: 'completed', turn_id: 't\u202e', session_id: 's-1', seq: 1, at_ms: 1 });
    ws.receive({ type: 'procedure', word: 'roger', outcome: 'completed', turn_id: null, session_id: '', seq: 1, at_ms: 1 });
    ws.receive({ type: 'procedure', word: 'roger', outcome: 'completed', turn_id: null, session_id: 's\x1b[31m', seq: 1, at_ms: 1 });
    ws.receive({ type: 'procedure', word: 'roger', outcome: 'completed', turn_id: null, session_id: 's-1', seq: -1, at_ms: 1 });
    ws.receive({ type: 'procedure', word: 'roger', outcome: 'completed', turn_id: null, session_id: 's-1', seq: 1, at_ms: 1.5 });
    ws.receive({ type: 'procedure', word: 'stand_by', outcome: 'completed', turn_id: 't-2', session_id: 's-1', seq: 4, at_ms: 200, extra: true });
    await flush();
    expect(events.filter((e) => e.type === 'procedure')).toEqual([
      { type: 'procedure', procedure: { word: 'stand_by', outcome: 'completed', turn_id: 't-2', session_id: 's-1', seq: 4, at_ms: 200 } },
    ]);
    events.length = 0;

    // 5. mood: clean mood/voice/turn_id, closed source, nonnegative seq/at_ms.
    ws.receive({ type: 'mood', mood: '', voice: null, source: 'brain', turn_id: null, seq: 1, at_ms: 1 });
    ws.receive({ type: 'mood', mood: 'calm\x1b[31m', voice: null, source: 'brain', turn_id: null, seq: 1, at_ms: 1 });
    ws.receive({ type: 'mood', mood: 'calm', voice: 'v\u202e', source: 'brain', turn_id: null, seq: 1, at_ms: 1 });
    ws.receive({ type: 'mood', mood: 'calm', voice: null, source: 'bogus', turn_id: null, seq: 1, at_ms: 1 });
    ws.receive({ type: 'mood', mood: 'calm', voice: null, source: 'brain', turn_id: 't\uD800', seq: 1, at_ms: 1 });
    ws.receive({ type: 'mood', mood: 'calm', voice: null, source: 'brain', turn_id: null, seq: -1, at_ms: 1 });
    ws.receive({ type: 'mood', mood: 'wry:high', voice: 'op-reflective', source: 'render', turn_id: 't-3', seq: 2, at_ms: 300, extra: 1 });
    await flush();
    expect(events.filter((e) => e.type === 'mood')).toEqual([
      { type: 'mood', mood: { mood: 'wry:high', voice: 'op-reflective', source: 'render', turn_id: 't-3', seq: 2, at_ms: 300 } },
    ]);
    events.length = 0;

    // 6. chip & chip_cleared: closed kind/tone/action/reason, bounded clean text_key (allowing signed:<pair> space), nonnegative ints.
    const validChip = {
      id: 7,
      kind: 'radio',
      text_key: 'signed:golden mountain',
      tone: 'armed',
      turn_id: 't-4',
      ttl_ms: 5000,
      seq: 3,
      at_ms: 400,
      action: 'run_as_turn',
    };
    ws.receive({ type: 'chip', ...validChip, id: -1 });
    ws.receive({ type: 'chip', ...validChip, kind: 'bogus' });
    ws.receive({ type: 'chip', ...validChip, tone: 'bogus' });
    ws.receive({ type: 'chip', ...validChip, action: 'bogus' });
    ws.receive({ type: 'chip', ...validChip, text_key: '' });
    ws.receive({ type: 'chip', ...validChip, text_key: 'bad\x1b[31m\u202e' });
    ws.receive({ type: 'chip', ...validChip, text_key: 'bad\uD800' });
    ws.receive({ type: 'chip', ...validChip, ttl_ms: -5 });
    ws.receive({ type: 'chip', ...validChip, extra: 'drop' });
    ws.receive({ type: 'chip_cleared', id: -1, kind: 'radio', reason: 'consumed', seq: 4, at_ms: 500 });
    ws.receive({ type: 'chip_cleared', id: 7, kind: 'bogus', reason: 'consumed', seq: 4, at_ms: 500 });
    ws.receive({ type: 'chip_cleared', id: 7, kind: 'radio', reason: 'bogus', seq: 4, at_ms: 500 });
    ws.receive({ type: 'chip_cleared', id: 7, kind: 'radio', reason: 'consumed', seq: 4, at_ms: 500, extra: 'drop' });
    await flush();
    expect(events.filter((e) => e.type === 'chip')).toEqual([{ type: 'chip', chip: validChip }]);
    expect(events.filter((e) => e.type === 'chip_cleared')).toEqual([
      { type: 'chip_cleared', cleared: { id: 7, kind: 'radio', reason: 'consumed', seq: 4, at_ms: 500 } },
    ]);
    events.length = 0;

    // 7. state.chips filters malformed/hostile chip entries while keeping valid FrontendChip items.
    ws.receive({
      type: 'state',
      presence: null,
      chips: [
        { id: 1, kind: 'bogus', text_key: 'go_ahead', tone: 'ok', turn_id: null, ttl_ms: 0, seq: 1 },
        { id: 2, kind: 'radio', text_key: 'bad\u202e', tone: 'ok', turn_id: null, ttl_ms: 0, seq: 1 },
        { id: 3, kind: 'alarm', text_key: 'alarm_ringing', tone: 'armed', turn_id: null, ttl_ms: 1000, seq: 2, action: 'snooze', extra: 'drop' },
      ],
      mood_current: null,
      features: ['chips'],
      seq: 9,
      at_ms: 900,
    });
    await flush();
    expect(events.filter((e) => e.type === 'state')).toEqual([
      {
        type: 'state',
        state: {
          presence: null,
          chips: [{ id: 3, kind: 'alarm', text_key: 'alarm_ringing', tone: 'armed', turn_id: null, ttl_ms: 1000, seq: 2, action: 'snooze' }],
          mood_current: null,
          features: ['chips'],
          seq: 9,
          at_ms: 900,
        },
      },
    ]);
  });
});
