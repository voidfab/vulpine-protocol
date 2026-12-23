import {
  PROTOCOL_VERSION,
  isInteractionPhase,
  type CaptureAttachment,
  type ChipAction,
  type ClientControl,
  type ClientOwnerReceipt,
  type ClientReach,
  type DeviceAudioReport,
  type FrontendCapabilities,
  type InteractionModeId,
  type InteractionModeReceipt,
  type InvocationTerminalReason,
  type JsonValue,
  type PlaybackOutputStall,
  type PlaybackPlayoutReport,
  type PlaybackResidualMetrics,
  type ReadingAction,
  type ServerEvent,
} from '@voidfab/vulpine-protocol';
import type { AvatarVocabulary } from '@voidfab/vulpine-protocol';
import {
  hasLoneSurrogate,
  hasUnsafeControlOrInvisible,
  isBoundedUtf8Word,
  isPlainObject,
  normalizeBoundedInlineText,
  normalizeBoundedMultilineText,
  ownProp,
} from '#textBoundary';
import { ANNOUNCE_CUE_FEATURE, announceCueEvent } from './announceCue';
import {
  AUDIO_CONTEXT_RETIRE_BOUND_MS,
  RetiringContextSlot,
  clampFiniteOption,
  computeReferencePlayoutStamp,
  findReferenceOwner,
  flushWaitCancels,
  mixPlaybackReferenceWindow,
  positiveIntOption,
  readValidOutputTimestamp,
  registerWaitCancel,
  settledClose,
  type MicrophoneAudioFrame,
  type PlaybackHistoryEntry,
  type PlaybackHistoryRead,
  type PlaybackLease,
  type PlaybackSegmentRead,
} from './audioPipeline';
import { estimateBands } from './presentation/bands';
import { CLOSED_MOUTH, estimateMouth, initialMouthState, type MouthEstimatorState, type MouthReading } from './presentation/mouth';
import { estimatePitch } from './presentation/pitch';
import { BrowserDictationQueue, browserDictationControl, type BrowserDictationControl, type BrowserDictationSend } from './browserStt';
import {
  CLIENT_SPEECH_SLOTS_FEATURE,
  SpeechSlotError,
  TURN_AUTHORITY,
  TURN_AUTHORITY_INVARIANT_MSG,
  clientSttControl,
  createSpeechCapabilityOffer,
  serializeSpeechCapabilityOffer,
  type ClientSttOptions,
  type SpeechCapabilityOffer,
  type SpeechCapabilityOfferInput,
} from './clientSpeechSlots';
import type {
  CaptureSend,
  ChipClearedEvent,
  ChipEvent,
  HelloWords,
  HerdrCommandChallenge,
  HerdrPaneFocusChallenge,
  InvocationFeedbackKind,
  InvocationRequestReceipt,
  JsonRecord,
  LivenessTimers,
  ModelSelectionState,
  MoodEvent,
  ObservedCoreEvent,
  PendingProfileSelection,
  PersonaProfileInfo,
  PresenceState,
  ProcedureEvent,
  ReadinessEvent,
  SessionLifecycleEvent,
  SignedApprovalEvent,
  SignedRedemption,
  StateSnapshot,
  SttErrorEvent,
  SttLoadingEvent,
  SttReadyEvent,
  SttRecoveredEvent,
  VoiceCharacterInfo,
  VoiceClientEvent,
  VoiceDiagnosticEntry,
  VoiceDiagnosticRecord,
  VoiceDiagnosticValue,
  VoiceGatewayClientOptions,
  VoicePhase,
  VoiceProfileInfo,
} from './clientTypes';
import {
  DEFAULT_RECONNECT_STABLE_UPTIME_MS,
  INITIAL_CLOSE_POLICY_STATE,
  evaluateGatewayClose,
  hasStableBoundUptime,
  normalizeRefusalThreshold,
  type ClosePolicyState,
  type LinkRefusedState,
} from './closePolicy';
import {
  sanitizeDiagnosticObject,
  sanitizeDiagnosticString,
  sanitizeVoiceDiagnosticUrl,
} from './diagnostics';
import {
  DICTATION_INSERT_REFUSED_FEATURE,
  buildDictationErasedControl,
  buildDictationHoldControl,
  buildDictationInsertRefusedControl,
  buildDictationInsertedControl,
  buildDictationReviewControl,
  buildDictationTidyRequestControl,
  encodeDictationErased,
  encodeDictationHold,
  encodeDictationInsertRefused,
  parseDictationPartial,
  parseDictationReview,
  parseDictationText,
  parseDictationTidy,
  parseEraseLastInsert,
  type DictationHoldOptions,
  type DictationHoldState,
  type DictationInsertProof,
  type DictationInsertRefusal,
  type DictationReviewChoice,
} from './dictation';
import { MicrophoneVadHintDetector, clampUnit } from './echoResidual';
import { LAUGHTER_FEATURE, laughterCueEvent } from './laughterCue';
import type { LinkFailureReason } from './linkState';
import { avatarForwardedEvent, liveSessionsEvent } from './liveSessions';
import { observedAnswerControl } from './observedAnswer';
import {
  INVOCATION_FEEDBACK_KINDS,
  LIST_SESSIONS_REQUEST_ID,
  MAX_TIMER_DELAY_MS,
  OBSERVED_SESSION_ID,
  UTTERANCE_ID,
  WIRE_ERROR_CODE,
  backgroundWorkSettledEvent,
  brainUiEvent,
  gatewayRouteKind,
  isBoundedString,
  isValidHerdrLifecycle,
  isValidHerdrWaitSettlement,
  linkFailureError,
  nonnegativeInteger,
  normalizePersonas,
  normalizeReconnectBounds,
  normalizeTimerMs,
  observedCoreEvent,
  oneOf,
  parseHerdrCommandChallenge,
  parseHerdrPaneFocusChallenge,
  parseSttLoadState,
  parseSttRecovered,
  plainObjectEntries,
  reconnectWaitMs,
} from './observedEvents';
import { controlOffered, fieldOffered } from './offeredControls';
import { ORB_STYLE_FEATURE, ORB_STYLE_LABS_FEATURE, orbStyleEvent } from './orbStyle';
import { canonicalOwnerGatewayUrl, createSessionOwnerStore, validateOwnerReceipt, type OwnerReceiptStore } from './ownerStore';
import { PANEL_CONTROL_FEATURE, panelControlEvent } from './panelControl';
import { AVATAR_REDECLARE_FEATURE, avatarReceipt, avatarReceiptControl, sameAvatarVocabulary } from './presentation/avatarReceipt';
import { CHIP_TAP_FEATURE, chipTapControl } from './presentation/chipTap';
import { DEVICE_AUDIO_REPORT_FEATURE, deviceAudioReportControl } from './presentation/deviceAudioReport';
import { FOOTPRINT_REPORT_FEATURE, footprintReportControl, type FootprintRead } from './presentation/footprintReport';
import { MEDIA_ROUTE_REPORT_FEATURE, mediaRouteReportControl, type MediaRouteHealth } from './presentation/mediaRouteReport';
import { MOTION_PLAN_SWITCH_FEATURE, motionPlanSwitchControl } from './presentation/motionPlanSwitch';
import { malformedRenderReceipt, parseRenderFrame, renderReceiptControl, type RenderReceipt } from './presentation/renderFrame';
import { RIG_REPORT_FEATURE, rigReportControl, rigReportForGateway, rigReportKey, type RigReport } from './presentation/rigReport';
import { SCREEN_CONTEXT_REPORT_FEATURE, screenContextReportControl, type ScreenContextSample } from './presentation/screenContextReport';
import { SIDECAR_REPORT_FEATURE, sidecarReportControl, type SidecarHealth } from './presentation/sidecarReport';
import { clientReach } from './reach';
import { BRAIN_CONTEXT_FEATURE, brainContextEvent, DIRECT_VERBS_FEATURE, directVerbsEvent } from './sessionFacts';
import { helloClientVersion, parseUpdateNeeded, type ClientVersion, type UpdateNeeded } from './versionFloor';
import { isValidWebPushEndpoint, WEB_PUSH_FEATURE, WEB_PUSH_REPLY_FEATURES, webPushKeyEvent } from './webPush';
import {
  DECIMAL_NONNEG_INT,
  INVOCATION_TERMINAL_REASONS,
  MAX_APPROVAL_ID_BYTES,
  MAX_AVATAR_SESSION_ID_BYTES,
  MAX_INBOUND_MODELS,
  MAX_MODEL_BYTES,
  MAX_MODEL_CHARS,
  MAX_MOOD_TURN_ID_BYTES,
  MAX_MOOD_TURN_ID_CHARS,
  MAX_OBSERVE_SESSION_ID_BYTES,
  MAX_OBSERVE_SESSION_ID_CHARS,
  MAX_PLAYED_MS,
  MAX_REQUEST_ID_BYTES,
  MAX_REQUEST_ID_CHARS,
  MAX_SPEAK_TEXT_BYTES,
  MAX_SPEAK_TEXT_CHARS,
  MAX_TOOL_NAME_BYTES,
  MAX_TOOL_NAME_CHARS,
  MAX_TOOL_TIMEOUT_SECS,
  MAX_UTTERANCE_TEXT_BYTES,
  MAX_UTTERANCE_TEXT_CHARS,
  QUEUE_STEER_MAX_BYTES,
  QUEUE_STEER_MAX_CHARS,
  collectOwnBounded,
  isBoundedApprovalField,
  isU32,
  isUnitFinite,
  isValidCaptureAttachmentShape,
  isValidInjectSpanId,
  isValidPlaybackId,
  normalizeCaptureText,
  normalizeInboundReplaces,
  normalizeMicrophoneFrameInput,
  normalizeOptionalReadText,
  normalizeOptionalReadUrl,
  normalizeOptionalRequestId,
  normalizePlaybackPlayoutReport,
  normalizePlaybackResidualMetrics,
  normalizeProfileId,
  normalizeRoomLabel,
  normalizeSpeakRoom,
  parseChipClearedEvent,
  parseChipEvent,
  parseMoodEvent,
  parsePresenceEvent,
  parseProcedureEvent,
  parseReadinessEvent,
  parseReadingProgressEvent,
  parseSessionLifecycleEvent,
  parseSignedApprovalEvent,
  parseSignedRedemptionControl,
  parseStateSnapshotEvent,
  parseSttErrorEvent,
  parseToolReceiptEvent,
  sanitizeInboundReason,
  sanitizeInboundSingleLine,
  sanitizeInboundText,
} from './wireBounds';

export { REACH_ROUTES, REACH_VIAS, clientReach, reachLabel } from './reach';
export { helloClientVersion, parseUpdateNeeded } from './versionFloor';
export type { ClientVersion, UpdateNeeded, UpdateNeededEvent, UpdateRoute, UpdateSide } from './versionFloor';
export {
  DEFAULT_RECONNECT_STABLE_UPTIME_MS,
  DEFAULT_REFUSAL_STAND_DOWN_THRESHOLD,
  FATAL_GATEWAY_CLOSE_CODES,
  GATEWAY_CLOSE_CODES,
  INITIAL_CLOSE_POLICY_STATE,
  classifyGatewayClose,
  evaluateGatewayClose,
  hasStableBoundUptime,
  isFatalGatewayCloseCode,
  type ClosePolicyInput,
  type ClosePolicyOutcome,
  type ClosePolicyState,
  type GatewayCloseCode,
  type GatewayCloseKind,
  type LinkRefusedEvent,
  type LinkRefusedReason,
  type LinkRefusedState,
} from './closePolicy';
export { controlOffered, OFFERED_CONTROLS, fieldOffered, OFFERED_FIELDS } from './offeredControls';
export {
  INITIAL_LINK_STATE,
  linkFailureLine,
  linkWord,
  nextDialInSeconds,
  reduceLinkState,
  type LinkFailureReason,
  type LinkState,
  type ReconnectingEvent,
} from './linkState';
export {
  DEFAULT_BETTER_TICKS,
  DEFAULT_FLAKY_HOLD_INITIAL_MS,
  DEFAULT_FLAKY_HOLD_MAX_MS,
  DEFAULT_FLAKY_WINDOW_MS,
  DEFAULT_MIN_STAY_MS,
  DEFAULT_ONE_WAY_SWEEPS,
  DEFAULT_RECOVER_SWEEPS,
  DEFAULT_RTT_MARGIN_MS,
  DEFAULT_WAKE_DRIFT_MS,
  DEFAULT_WAKE_POLL_GAP_MS,
  DEFAULT_WAKE_POLL_INTERVAL_MS,
  INITIAL_LINK_HEALTH_TRACKER,
  LINK_HEALTH_STATES,
  LinkTracker,
  PATH_TIERS,
  PathSelector,
  WakeDetector,
  createBrowserWakeClock,
  defaultLinkPolicy,
  defaultPathHysteresisPolicy,
  defaultWakePolicy,
  isDirectPathTier,
  linkTick,
  linkTierDeadlines,
  pathTierFromRouteKind,
  pathTierRank,
  type LinkHealthSnapshot,
  type LinkHealthState,
  type LinkHealthTrackerState,
  type LinkPolicy,
  type LinkPolicyInput,
  type LinkRouteKind,
  type LinkSample,
  type LinkTierDeadlines,
  type LinkTrackerOptions,
  type LinkTrackerTickInput,
  type LinkTrackerTickResult,
  type LinkVerdict,
  type PathDecision,
  type PathHysteresisPolicy,
  type PathHysteresisPolicyInput,
  type PathSample,
  type PathTier,
  type WakeCause,
  type WakeClock,
  type WakeEdge,
  type WakePolicy,
  type WakePolicyInput,
} from './linkHealth';
export {
  avatarForwardedEvent,
  avatarForwardedLine,
  liveSessionRow,
  liveSessionsEvent,
  MAX_LIVE_SESSION_ROWS,
  type AvatarForwardedEvent,
  type LiveSessionRow,
  type LiveSessionsEvent,
} from './liveSessions';
export { MAX_OBSERVED_ANSWER_CHARS, observedAnswerChars } from './observedAnswer';
export {
  OWNER_FILE_MALFORMED,
  OWNER_FILE_MAX_BYTES,
  OWNER_FILE_VERSION,
  OwnerFileError,
  ownerFileReceiptFor,
  parseOwnerFile,
  type OwnerFile,
} from './ownerFile';
export {
  BRAIN_CONTEXT_FEATURE,
  brainContextEvent,
  DIRECT_VERBS_FEATURE,
  directVerbRow,
  directVerbsEvent,
  MAX_DIRECT_VERBS,
  type BrainContextEvent,
  type DirectVerbRow,
  type DirectVerbsEvent,
} from './sessionFacts';
export { ORB_STYLE_FEATURE, ORB_STYLE_LABS_FEATURE, orbStyleEvent, type OrbStyleEvent } from './orbStyle';
export { ANNOUNCE_CUE_FEATURE, announceCueEvent, type AnnounceCueEvent } from './announceCue';
export {
  PANEL_CONTROL_FEATURE,
  panelControlEvent,
  type PanelControlEvent,
  type PanelControlOp,
  type PanelControlPanel,
} from './panelControl';
export { LAUGHTER_FEATURE, laughterCueEvent, type LaughterCueEvent } from './laughterCue';
export {
  subscribeWebPush,
  unsubscribeWebPush,
  webPushMissing,
  type PlaybackResumeEvent,
  type PushRegistration,
  type WebPushKeyEvent,
  type WebPushMissing,
} from './webPush';
export type {
  DeviceAudioReport,
  InvocationTerminalReason,
  PlaybackOutputStall,
  PlaybackPlayoutReport,
} from '@voidfab/vulpine-protocol';
export {
  canonicalOwnerGatewayUrl,
  createSessionOwnerStore,
  createWebStorageOwnerStore,
  isClientOwnerReceipt,
  validateOwnerReceipt,
  type OwnerReceiptStore,
} from './ownerStore';
export {
  BROWSER_DICTATION_QUEUE,
  BROWSER_STT_MODEL,
  BrowserDictationQueue,
  browserDictationControl,
  browserSttPinUrl,
  createBrowserSttLoader,
  initialBrowserSttOffer,
  reduceBrowserSttOffer,
  type BrowserDictationControl,
  type BrowserDictationSend,
  type BrowserSttEngine,
  type BrowserSttLoader,
  type BrowserSttLoaderOptions,
  type BrowserSttLoaderState,
  type BrowserSttOffer,
} from './browserStt';
export {
  CLIENT_KINDS,
  CLIENT_SPEECH_SLOTS_FEATURE,
  DEFAULT_CODECS,
  DEFAULT_MIN_BATTERY_PCT,
  DEFAULT_SAMPLE_RATES,
  DEFAULT_STT_ENGINES,
  DEFAULT_TTS_ENGINES,
  MAX_CLIENT_STT_CHARS,
  SLOT_OWNERS,
  SPEECH_SLOTS,
  SpeechSlotError,
  SpeechSlotSession,
  TURN_AUTHORITY,
  TURN_AUTHORITY_INVARIANT_MSG,
  clientSttControl,
  createNegotiationPolicy,
  createSlotAssignment,
  createSpeechCapabilityOffer,
  effectiveSampleRates,
  fallbackSlotToGateway,
  negotiateSpeechSlots,
  negotiateSpeechSlotsJson,
  parseSpeechCapabilityOffer,
  serializeNegotiationResult,
  serializeSpeechCapabilityOffer,
  type ClientKind,
  type ClientSttOptions,
  type NegotiationPolicy,
  type NegotiationPolicyInput,
  type NegotiationResult,
  type SerializedNegotiationResult,
  type SerializedSlotAssignment,
  type SlotAssignment,
  type SlotAssignmentInput,
  type SlotOwner,
  type SpeechCapabilityOffer,
  type SpeechCapabilityOfferInput,
  type SpeechSlot,
  type TurnAuthority,
} from './clientSpeechSlots';
export {
  HARDPOINT_PIN_STATUSES,
  HARDPOINT_SLOTS,
  HARDPOINT_TRANSITION_PHASES,
  HARDPOINT_TRANSITION_RISKS,
  HardpointTransitionParseError,
  INITIAL_HARDPOINT_TRANSITION_STATE,
  MAX_HARDPOINT_MODEL_ID_LEN,
  actionFromTransitionReceipt,
  canRollbackHardpoint,
  formatHardpointFootprint,
  hardpointPinStatusLabel,
  hardpointSlotLabel,
  hardpointSlotRequiresRestart,
  hardpointSlotTakesEffect,
  isHardpointModelSelectable,
  parseHardpointModelOption,
  parseHardpointSlotSnapshot,
  parseHardpointTransitionReceipt,
  reduceHardpointTransition,
  selectHardpointTransitionView,
  type HardpointBadgeTone,
  type HardpointBadgeView,
  type HardpointButtonState,
  type HardpointModelOption,
  type HardpointModelOptionView,
  type HardpointParseErrorCode,
  type HardpointPinBadgeView,
  type HardpointPinStatus,
  type HardpointRiskBadgeView,
  type HardpointRollbackButtonState,
  type HardpointSlotKind,
  type HardpointSlotSnapshot,
  type HardpointTransitionAction,
  type HardpointTransitionButtonsView,
  type HardpointTransitionError,
  type HardpointTransitionErrorCode,
  type HardpointTransitionPhase,
  type HardpointTransitionPreview,
  type HardpointTransitionReceipt,
  type HardpointTransitionRisk,
  type HardpointTransitionState,
  type HardpointTransitionView,
} from './hardpointTransition';
export {
  DEFAULT_HARDPOINT_FLAP_THRESHOLD,
  DEFAULT_HARDPOINT_HEALTH_WINDOW,
  HARDPOINT_ADVISOR_ACTIONS,
  HARDPOINT_HEALTH_STATUSES,
  MAX_HARDPOINT_FLAP_THRESHOLD,
  MAX_HARDPOINT_HEALTH_RECEIPTS,
  summarizeHardpointSlotHealth,
  type HardpointAdvisorAction,
  type HardpointHealthStatus,
  type HardpointSlotHealthOptions,
  type HardpointSlotHealthSummary,
} from './hardpointHealth';
export {
  DICTATION_INSERT_REFUSED_FEATURE,
  encodeDictationErased,
  encodeDictationHold,
  encodeDictationInsertRefused,
  insertProofFrom,
  insertRefusalFrom,
  parseDictationPartial,
  parseDictationReview,
  parseDictationText,
  parseDictationTidy,
  parseEraseLastInsert,
  type DictationDeliveryMode,
  type DictationEraseOutcome,
  type DictationFocusIdentity,
  type DictationHoldControl,
  type DictationHoldOptions,
  type DictationHoldSource,
  type DictationHoldState,
  type DictationInsertProof,
  type DictationInsertRefusal,
  type DictationPartial,
  type DictationReviewChoice,
  type DictationSettled,
  type DictationTidy,
  type DictationTidyVerdict,
} from './dictation';
export {
  AUDIO_CONTEXT_RETIRE_BOUND_MS,
  DEAD_CAPTURE_ZERO_SECONDS,
  MicrophonePcmStreamer,
  type MicrophoneAudioFrame,
  type MicrophoneCaptureFault,
  type PlaybackHistoryRead,
  type PlaybackLease,
  type PlaybackSegmentRead,
} from './audioPipeline';
export {
  MicrophoneVadHintDetector,
  float32ToPcm16,
  type MicrophoneVadHint,
  type MicrophoneVadHintSample,
} from './echoResidual';
export {
  hasLoneSurrogate,
  hasUnsafeControlOrInvisible,
  hasUnsafeMultilineControlOrInvisible,
  isBoundedSingleLineWord,
  isBoundedUtf8Word,
  normalizeBoundedInlineText,
  normalizeBoundedMultilineText,
  stripUnsafeEscapesAndInvisibles,
  type StripUnsafeOptions,
} from '#textBoundary';
export {
  appendVoiceDiagnostic,
  confirmModelSelection,
  initialModelSelection,
  rejectModelSelection,
  requestModelSelection,
  sanitizeVoiceDiagnosticUrl,
  serializeVoiceDiagnostics,
  voiceEventDiagnosticData,
} from './diagnostics';
export {
  gatewayErrorEvent,
  gatewayRouteKind,
  observedCoreEvent,
  parseSttLoadState,
  parseSttRecovered,
  reconnectWaitMs,
} from './observedEvents';
export type {
  CaptureSend,
  ChipClearedEvent,
  ChipEvent,
  HelloWords,
  HerdrCommandChallenge,
  HerdrPaneFocusChallenge,
  InvocationFeedbackKind,
  InvocationRequestReceipt,
  JsonRecord,
  LivenessTimers,
  ModelSelectionState,
  MoodEvent,
  ObservedCoreEvent,
  PendingProfileSelection,
  PersonaProfileInfo,
  PresenceState,
  ProcedureEvent,
  ReadinessEvent,
  SessionLifecycleEvent,
  SignedApprovalEvent,
  SignedRedemption,
  StateSnapshot,
  SttErrorEvent,
  SttLoadingEvent,
  SttReadyEvent,
  SttRecoveredEvent,
  VoiceCharacterInfo,
  VoiceClientEvent,
  VoiceDiagnosticEntry,
  VoiceDiagnosticRecord,
  VoiceDiagnosticValue,
  VoiceGatewayClientOptions,
  VoicePhase,
  VoiceProfileInfo,
};

export const CLIENT_FEATURES: readonly string[] = ['presence', 'procedure', 'mood', 'chips', 'get_state', 'session_lifecycle', 'readiness'];
export const PLAYBACK_PAUSE_FEATURE = 'playback_pause';

const CLOSE_PROTOCOL_ERROR = 4002;
const CLOSE_MESSAGE_PROCESSING_FAILED = 4011;
const CLOSE_MESSAGE_QUEUE_FULL = 4013;
const CLOSE_GATEWAY_SILENT = 4014;
const CLOSE_HELLO_TIMEOUT = 4015;
const CLOSE_NORMAL = 1000;
const MAX_LIST_SESSIONS_PENDING = 16;
const DEFAULT_HELLO_TIMEOUT_MS = 5000;
const MAX_BACKGROUND_WORK_EVENT_IDS = 64;
const MAX_INBOUND_HELLO_FEATURES = 256;
const MAX_RESAMPLE_OUTPUT_SAMPLES = 4_000_000;

const PRE_ADMISSION_EVENT_TYPES = new Set(['hello', 'capabilities_accepted', 'error', 'audio_reset', 'update_needed']);

const PITCH_HOP_MS = 20;
const BANDS_HOP_MS = 40;

type AudibleArm = {
  lease: PlaybackLease;
  startAt: number;
  handle?: ReturnType<typeof globalThis.setTimeout>;
};

export class StreamingAudioPlayer {
  private ctx?: AudioContext;
  private readonly retiring = new RetiringContextSlot();
  private analyser?: AnalyserNode;
  private mouthAnalyser?: AnalyserNode;
  private mouthState: MouthEstimatorState = initialMouthState();
  private pitchReading: { at: number; hz: number | null } = { at: -Infinity, hz: null };
  private bandsReading: { at: number; bands: number[] | null } = { at: -Infinity, bands: null };
  private playing = false;
  private scheduled = new Map<AudioBufferSourceNode, PlaybackLease>();
  private completedPlaybackLeases: PlaybackLease[] = [];
  private playbackHistory: PlaybackHistoryEntry[] = [];
  private playbackMediaCursor = new Map<string, { seconds: number; chunks: number; lastIndex: number }>();
  private nextPlaybackStartAt = 0;
  private lastScheduledTurnId: string | null = null;
  private drainedTurn: { turnId: string; endAt: number } | null = null;
  private playout = new Map<string, PlaybackPlayoutReport>();
  private readonly pcmLookaheadSeconds: number;
  private readonly drainLookaheadSeconds: number;
  private readonly maxBufferedPlaybackSeconds: number;
  private readonly maxPendingEnqueues: number;
  private readonly maxPendingPcmEnqueues: number;
  private readonly echoTailSeconds = 0.5;
  private readonly playbackReferenceLookbackSeconds = 0.5;
  private readonly maxCaptureClockDisplacementSeconds = 15;
  private readonly maxPlaybackHistorySeconds = 20;
  private readonly maxPlaybackHistoryEntries = 256;
  private playbackHistoryUncalibratedFrom = Number.POSITIVE_INFINITY;
  private playbackHistoryUncalibratedUntil = Number.NEGATIVE_INFINITY;
  private playbackHistoryUncalibratedOwner: PlaybackLease | null | undefined;
  private stopping = false;
  private outputMutedForTest = false;
  private playbackGeneration = 0;
  private outputGeneration = 0;
  private liveOutputGeneration: number | null = null;
  private segments: Array<PlaybackSegmentRead & { pending: number }> = [];
  private segmentSeq = 0;
  private segmentForSource = new Map<AudioBufferSourceNode, PlaybackSegmentRead & { pending: number }>();
  private readonly wallNow: () => number;
  static readonly maxPlaybackSegments = 16;
  onPlaybackSegments?: () => void;
  private enqueueTail: Promise<void> = Promise.resolve();
  private pendingWavDecodes = new Set<object>();
  private pendingPcmEnqueues = new Set<object>();
  private playbackCapacityWaiters = new Set<() => void>();
  private retireWaitCancels = new Set<() => void>();
  private resumeWaiters = new Set<() => void>();
  onPlaying?: () => void;
  onPlaybackFinished?: (lease: PlaybackLease, playout?: PlaybackPlayoutReport) => void;
  onStopped?: () => void;
  onDebug?: (event: string, data?: JsonRecord) => void;
  onPlaybackObserved?: (lease: PlaybackLease, active: boolean) => void;
  onOutputStalled?: (lease: PlaybackLease, stall: PlaybackOutputStall) => void;
  static readonly outputStallToleranceSeconds = 0.25;
  static readonly outputClockCheckMs = 500;
  private clockWatch: {
    ctx: AudioContext;
    wallMs: number;
    clockSeconds: number;
    handle?: ReturnType<typeof globalThis.setTimeout>;
  } | null = null;
  private readonly now: () => number;
  private readonly resumeTimeoutMs: number;
  private audibleLease: PlaybackLease | null = null;
  private audibleArm: AudibleArm | null = null;
  private pausedFor: {
    reason: string;
    backstop?: ReturnType<typeof globalThis.setTimeout>;
  } | null = null;
  private pauseEpoch = 0;
  private ctxSync: { ctx: AudioContext; tail: Promise<void> } | null = null;
  static readonly pauseBackstopMs = 160_000;
  private readonly scheduleAudible: (
    callback: () => void,
    delayMs: number,
  ) => ReturnType<typeof globalThis.setTimeout>;
  private readonly cancelScheduledAudible: (handle: ReturnType<typeof globalThis.setTimeout>) => void;

  static readonly joinFloorSeconds = 0.02;
  static readonly drainLookaheadSeconds = 0.15;

  constructor(options: {
    pcmLookaheadSeconds?: number;
    drainLookaheadSeconds?: number;
    maxBufferedPlaybackSeconds?: number;
    maxPendingEnqueues?: number;
    maxPendingPcmEnqueues?: number;
    scheduleAudible?: (callback: () => void, delayMs: number) => ReturnType<typeof globalThis.setTimeout>;
    cancelScheduledAudible?: (handle: ReturnType<typeof globalThis.setTimeout>) => void;
    now?: () => number;
    resumeTimeoutMs?: number;
    wallNow?: () => number;
  } = {}) {
    this.wallNow = options.wallNow ?? (() => Date.now());
    this.resumeTimeoutMs = clampFiniteOption(options.resumeTimeoutMs, 0, MAX_TIMER_DELAY_MS, 1_000);
    this.now = options.now ?? (() => globalThis.performance.now());
    this.scheduleAudible = options.scheduleAudible
      ?? ((callback, delayMs) => globalThis.setTimeout(callback, delayMs));
    this.cancelScheduledAudible = options.cancelScheduledAudible
      ?? ((handle) => globalThis.clearTimeout(handle));
    this.pcmLookaheadSeconds = clampFiniteOption(options.pcmLookaheadSeconds, 0, 10, 0.75);
    this.drainLookaheadSeconds = clampFiniteOption(
      options.drainLookaheadSeconds,
      0,
      10,
      StreamingAudioPlayer.drainLookaheadSeconds,
    );
    this.maxBufferedPlaybackSeconds = typeof options.maxBufferedPlaybackSeconds === 'number' && Number.isFinite(options.maxBufferedPlaybackSeconds)
      ? Math.max(0.1, options.maxBufferedPlaybackSeconds)
      : 3;
    this.maxPendingEnqueues = positiveIntOption(options.maxPendingEnqueues, 8);
    this.maxPendingPcmEnqueues = positiveIntOption(options.maxPendingPcmEnqueues, 8);
  }

  private async resumeBounded(ctx: AudioContext) {
    let timer: ReturnType<typeof globalThis.setTimeout> | undefined;
    let cancelWait: (() => void) | undefined;
    const resuming = Promise.resolve().then(() => ctx.resume()).then(
      () => {
        if (this.pausedFor && this.ctx === ctx && String(ctx.state) === 'running') {
          void this.reconcileContextState(ctx);
        }
      },
      () => {
        // REASON: AudioContext.resume failure is non-fatal because playback checks context state after wait.
      },
    );
    try {
      await Promise.race([
        resuming,
        new Promise<void>((resolve) => {
          cancelWait = () => {
            if (timer !== undefined) {
              globalThis.clearTimeout(timer);
              timer = undefined;
            }
            resolve();
          };
          this.resumeWaiters.add(cancelWait);
          timer = globalThis.setTimeout(resolve, this.resumeTimeoutMs);
        }),
      ]);
    } finally {
      if (cancelWait) this.resumeWaiters.delete(cancelWait);
      if (timer !== undefined) globalThis.clearTimeout(timer);
    }
  }

  private async waitRetiring(generation: number): Promise<boolean> {
    const wait = await this.retiring.wait((cancel) => registerWaitCancel(this.retireWaitCancels, cancel));
    if (wait.cancelled || generation !== this.playbackGeneration) return false;
    if (!wait.settled) {
      this.onDebug?.('playback_output_retire_slow', {
        waited_ms: wait.waitedMs,
        bound_ms: AUDIO_CONTEXT_RETIRE_BOUND_MS,
      });
    }
    return generation === this.playbackGeneration;
  }

  private buildOutputContext(): AudioContext {
    const ctx = new AudioContext();
    const analyser = ctx.createAnalyser();
    analyser.fftSize = 256;
    analyser.smoothingTimeConstant = 0.45;
    const mouthAnalyser = ctx.createAnalyser();
    mouthAnalyser.fftSize = 2048;
    mouthAnalyser.smoothingTimeConstant = 0;
    analyser.connect(mouthAnalyser);
    this.connectToDestination(ctx, mouthAnalyser);
    this.ctx = ctx;
    this.analyser = analyser;
    this.mouthAnalyser = mouthAnalyser;
    this.outputGeneration += 1;
    this.liveOutputGeneration = this.outputGeneration;
    this.onPlaybackSegments?.();
    return ctx;
  }

  private async tryResumeInterrupted(generation: number, ctx: AudioContext): Promise<'ok' | 'retry' | 'aborted'> {
    await this.resumeInterrupted(ctx);
    if (generation !== this.playbackGeneration) return 'aborted';
    if (this.ctx === ctx && ctx.state !== 'running') {
      this.onDebug?.('playback_output_unresumable', { state: ctx.state });
      this.stopScheduled();
      this.retireContext('output_unresumable');
      return 'retry';
    }
    return this.ctx === ctx ? 'ok' : 'retry';
  }

  private retireClosedContextIfNeeded() {
    if (this.ctx && String(this.ctx.state) === 'closed') {
      this.stopScheduled();
      this.retireContext('output_closed');
    }
  }

  private hasBlockedContextSetup(): boolean {
    if (!this.ctx && this.retiring.hasPending) return true;
    return this.ctx !== undefined && String(this.ctx.state) === 'interrupted';
  }

  private tryFastContext(generation: number): { ctx: AudioContext; sync?: Promise<void> } | undefined {
    if (generation !== this.playbackGeneration) return undefined;
    this.retireClosedContextIfNeeded();
    if (this.hasBlockedContextSetup()) return undefined;
    const ctx = this.ctx ?? this.buildOutputContext();
    if (generation !== this.playbackGeneration || this.ctx !== ctx) return undefined;
    const sync = this.reconcileContextState(ctx);
    return sync ? { ctx, sync } : { ctx };
  }

  private async prepareSlowContext(generation: number): Promise<'ok' | 'retry' | 'aborted'> {
    if (generation !== this.playbackGeneration) return 'aborted';
    this.retireClosedContextIfNeeded();
    if (this.ctx && String(this.ctx.state) === 'interrupted') {
      return this.tryResumeInterrupted(generation, this.ctx);
    }
    if (!this.ctx && this.retiring.hasPending && !await this.waitRetiring(generation)) return 'aborted';
    return 'ok';
  }

  private async ensureContextAttempt(generation: number): Promise<AudioContext | 'retry' | undefined> {
    const prep = await this.prepareSlowContext(generation);
    if (prep !== 'ok') return prep === 'aborted' ? undefined : 'retry';
    const ctx = this.ctx ?? this.buildOutputContext();
    if (generation !== this.playbackGeneration) return undefined;
    if (this.ctx !== ctx) return 'retry';
    const pauseSync = this.reconcileContextState(ctx);
    if (pauseSync) await pauseSync;
    return generation === this.playbackGeneration && this.ctx === ctx ? ctx : 'retry';
  }

  private async ensureContext(generation = this.playbackGeneration): Promise<AudioContext | undefined> {
    const fast = this.tryFastContext(generation);
    if (fast) {
      if (!fast.sync) return fast.ctx;
      await fast.sync;
      if (generation !== this.playbackGeneration) return undefined;
      if (this.ctx === fast.ctx) return fast.ctx;
    }
    for (let attempt = 0; attempt < 3; attempt += 1) {
      const result = await this.ensureContextAttempt(generation);
      if (result !== 'retry') return result;
    }
    this.onDebug?.('playback_output_unavailable', { generation });
    return undefined;
  }

  private enqueueContextSync(ctx: AudioContext, task: () => Promise<void>): Promise<void> {
    const prior = this.ctxSync && this.ctxSync.ctx === ctx ? this.ctxSync.tail : Promise.resolve();
    const tail = prior.then(task);
    const entry = { ctx, tail };
    this.ctxSync = entry;
    void tail.finally(() => {
      if (this.ctxSync === entry) this.ctxSync = null;
    });
    return tail;
  }

  private resumeInterrupted(ctx: AudioContext): Promise<void> {
    return this.enqueueContextSync(ctx, async () => {
      if (this.ctx === ctx && String(ctx.state) === 'interrupted') {
        await this.resumeBounded(ctx);
      }
      if (this.ctx === ctx && this.pausedFor && String(ctx.state) === 'running') {
        await this.reconcileContextStateOnce(ctx);
      }
    });
  }

  private async suspendSafe(ctx: AudioContext) {
    try {
      await ctx.suspend();
    } catch {
      // REASON: AudioContext.suspend failure is non-fatal; playback keeps pause flag until resume.
    }
  }

  private async reconcileContextStateOnce(ctx: AudioContext) {
    for (let step = 0; step < 4; step += 1) {
      if (this.ctx !== ctx) return;
      const state = String(ctx.state);
      if (this.pausedFor) {
        if (state !== 'running') return;
        await this.suspendSafe(ctx);
        if (this.pausedFor) return;
      } else {
        if (state !== 'suspended') return;
        await this.resumeBounded(ctx);
        if (!this.pausedFor) return;
      }
    }
  }

  private reconcileContextState(ctx: AudioContext): Promise<void> | undefined {
    const hasActiveSync = this.ctxSync !== null && this.ctxSync.ctx === ctx;
    const state = String(ctx.state);
    const needsWork = this.pausedFor ? state === 'running' : state === 'suspended';
    if (!hasActiveSync && !needsWork) return undefined;
    return this.enqueueContextSync(ctx, () => this.reconcileContextStateOnce(ctx));
  }

  private connectToDestination(ctx: AudioContext, from: AudioNode) {
    if (!this.outputMutedForTest) {
      from.connect(ctx.destination);
      return;
    }
    const mute = ctx.createGain();
    mute.gain.value = 0;
    from.connect(mute);
    mute.connect(ctx.destination);
  }

  unlock() {
    void this.ensureContext().catch(() => {
      // REASON: best-effort user-gesture AudioContext unlock absorbs setup failure.
    });
  }

  setOutputMutedForTest(muted: boolean) {
    if (this.outputMutedForTest === muted) return;
    this.outputMutedForTest = muted;
    if (this.ctx) this.resetOutput('output_muted_for_test');
  }

  resetOutput(reason = 'reset') {
    this.stop();
    this.retireContext(reason);
  }

  close() {
    this.stop();
    this.retireContext('closed');
  }

  private closeContextDeferred(ctx: AudioContext, state: AudioContextState) {
    if (String(state) === 'closed') return;
    let closing: Promise<void> | null = null;
    try {
      closing = settledClose(() => ctx.close());
    } catch {
      // REASON: a retiring AudioContext whose close throws synchronously is already detached from playback.
    }
    if (closing) this.retiring.add(closing);
  }

  private retireContext(reason: string) {
    this.clearPause();
    this.stopClockWatch();
    flushWaitCancels(this.retireWaitCancels);
    flushWaitCancels(this.resumeWaiters);
    this.playbackHistory = [];
    this.clearUncalibratedHistoryWindow();
    const ctx = this.ctx;
    if (!ctx) return;
    const state = ctx.state;
    this.ctx = undefined;
    if (this.ctxSync?.ctx === ctx) this.ctxSync = null;
    this.analyser = undefined;
    this.mouthAnalyser = undefined;
    this.mouthState = initialMouthState();
    this.liveOutputGeneration = null;
    this.onPlaybackSegments?.();
    this.nextPlaybackStartAt = 0;
    this.lastScheduledTurnId = null;
    this.drainedTurn = null;
    this.notifyPlaybackCapacity();
    this.closeContextDeferred(ctx, state);
    this.onDebug?.('playback_output_rebuilt', { reason, state });
  }

  private enqueuePlayback<T>(
    pending: Set<object>,
    limit: number,
    dropReason: string,
    work: (generation: number, ctx: AudioContext) => Promise<T | undefined>,
  ): Promise<T | undefined> {
    if (pending.size >= limit) {
      this.onDebug?.('playback_enqueue_dropped', { reason: dropReason, pending: pending.size });
      return Promise.resolve(undefined);
    }
    const admission = {};
    pending.add(admission);
    const generation = this.playbackGeneration;
    const operation = this.enqueueTail.then(async () => {
      if (generation !== this.playbackGeneration) return undefined;
      const ctx = await this.ensureContext(generation);
      if (!ctx || generation !== this.playbackGeneration) return undefined;
      return work(generation, ctx);
    }).catch((error: unknown) => {
      this.onDebug?.('playback_enqueue_failed', {
        error: error instanceof Error ? error.name : typeof error,
      });
      return undefined;
    });
    this.enqueueTail = operation.then(
      () => undefined,
      () => {
        // REASON: serial playback queue tail recovers so later chunks continue after a fault.
        return undefined;
      },
    );
    return operation.finally(() => {
      pending.delete(admission);
    });
  }

  enqueueBase64Wav(base64: string, turnId: string, playbackId: string) {
    if (typeof base64 !== 'string') return Promise.resolve(undefined);
    return this.enqueuePlayback(this.pendingWavDecodes, this.maxPendingEnqueues, 'pending_decode_limit', async (generation, ctx) => {
      const bytes = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
      const decoded = await ctx.decodeAudioData(bytes.buffer.slice(0));
      if (generation !== this.playbackGeneration) return undefined;
      const buffer = this.resampleForOutput(decoded);
      this.onDebug?.('wav_enqueued', { duration: buffer.duration });
      return this.scheduleBufferWhenReady(buffer, turnId, playbackId, 0, generation, bytes.byteLength);
    });
  }

  enqueuePcm16(base64: string, sampleRate: number, turnId: string, playbackId: string) {
    if (typeof base64 !== 'string' || !Number.isFinite(sampleRate) || sampleRate <= 0 || sampleRate > 384_000) {
      return Promise.resolve(undefined);
    }
    return this.enqueuePlayback(this.pendingPcmEnqueues, this.maxPendingPcmEnqueues, 'pending_pcm_limit', async (generation, ctx) => {
      const bytes = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
      if (bytes.byteLength < 2 || bytes.byteLength % 2 !== 0) return undefined;
      const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
      const samples = bytes.byteLength / 2;
      const buffer = ctx.createBuffer(1, samples, sampleRate);
      const channel = buffer.getChannelData(0);
      for (let i = 0; i < samples; i += 1) channel[i] = view.getInt16(i * 2, true) / 32768;
      return this.scheduleBufferWhenReady(
        this.resampleForOutput(buffer),
        turnId,
        playbackId,
        this.pcmLookaheadSeconds,
        generation,
        bytes.byteLength,
      );
    });
  }

  private recordPlayoutGap(
    report: PlaybackPlayoutReport,
    priorEndAt: number,
    startAt: number,
    bufferAheadBefore: number,
    drained: boolean,
  ) {
    const gapMs = Math.round(Math.max(0, startAt - priorEndAt) * 1000);
    if (gapMs >= 1) {
      report.gaps += 1;
      report.gap_ms += gapMs;
      report.max_gap_ms = Math.max(report.max_gap_ms, gapMs);
      if (drained) report.drains = (report.drains ?? 0) + 1;
    }
    report.min_buffer_ahead_ms = Math.min(report.min_buffer_ahead_ms, Math.round(bufferAheadBefore * 1000));
  }

  private recordPlayout(
    turnId: string,
    priorEndAt: number,
    startAt: number,
    bufferAheadBefore: number,
    drained: boolean,
  ) {
    const report = this.playout.get(turnId) ?? {
      chunks: 0,
      gaps: 0,
      gap_ms: 0,
      max_gap_ms: 0,
      min_buffer_ahead_ms: Number.MAX_SAFE_INTEGER,
      drains: 0,
    };
    if ((this.playing || drained) && priorEndAt > 0) {
      this.recordPlayoutGap(report, priorEndAt, startAt, bufferAheadBefore, drained);
    }
    report.chunks += 1;
    this.playout.delete(turnId);
    this.playout.set(turnId, report);
    if (this.playout.size > 16) {
      const oldest = this.playout.keys().next().value;
      if (oldest !== undefined) this.playout.delete(oldest);
    }
  }

  private takePlayout(lease: PlaybackLease): PlaybackPlayoutReport | undefined {
    const report = this.playout.get(lease.turnId);
    if (!report) return undefined;
    return {
      ...report,
      min_buffer_ahead_ms: report.min_buffer_ahead_ms === Number.MAX_SAFE_INTEGER ? 0 : report.min_buffer_ahead_ms,
    };
  }

  private chunkStart(
    ctx: AudioContext,
    lookaheadSeconds: number,
    turnId: string,
  ): { startAt: number; drained: boolean; priorEndAt: number } {
    const bufferedEnd = this.nextPlaybackStartAt || 0;
    if (bufferedEnd > 0) {
      if (bufferedEnd - ctx.currentTime > StreamingAudioPlayer.joinFloorSeconds) {
        return { startAt: bufferedEnd, drained: false, priorEndAt: bufferedEnd };
      }
      const rebuffer = this.lastScheduledTurnId === turnId
        ? Math.min(lookaheadSeconds, this.drainLookaheadSeconds)
        : lookaheadSeconds;
      return { startAt: Math.max(ctx.currentTime + rebuffer, bufferedEnd), drained: true, priorEndAt: bufferedEnd };
    }
    if (this.drainedTurn && this.drainedTurn.turnId === turnId) {
      const rebuffer = Math.min(lookaheadSeconds, this.drainLookaheadSeconds);
      return { startAt: ctx.currentTime + rebuffer, drained: true, priorEndAt: this.drainedTurn.endAt };
    }
    return { startAt: ctx.currentTime + lookaheadSeconds, drained: false, priorEndAt: 0 };
  }

  private drainCompletedLeases(gen: number) {
    const completed = this.completedPlaybackLeases;
    this.completedPlaybackLeases = [];
    const lastEnded = completed.at(-1);
    const endedAt = this.nextPlaybackStartAt;
    for (const completedLease of completed) {
      this.onPlaybackFinished?.(completedLease, this.takePlayout(completedLease));
    }
    if (this.playbackGeneration !== gen || this.scheduled.size > 0) return;
    this.playing = false;
    this.nextPlaybackStartAt = 0;
    this.lastScheduledTurnId = null;
    this.drainedTurn = lastEnded && endedAt > 0 ? { turnId: lastEnded.turnId, endAt: endedAt } : null;
    this.settleAudibleReport();
    this.onDebug?.('playback_stopped');
    this.onStopped?.();
  }

  private handleSourceEnded(source: AudioBufferSourceNode, lease: PlaybackLease) {
    this.endSegmentSource(source);
    if (!this.scheduled.delete(source)) return;
    this.notifyPlaybackCapacity();
    this.prunePlaybackHistory();
    if (this.stopping) return;
    const gen = this.playbackGeneration;
    this.completedPlaybackLeases.push(lease);
    this.onDebug?.('pcm_ended', {
      scheduledSources: this.scheduled.size,
      bufferAhead: this.ctx ? Math.max(0, this.nextPlaybackStartAt - this.ctx.currentTime) : 0,
    });
    if (this.playbackGeneration !== gen || this.scheduled.size > 0) return;
    this.drainCompletedLeases(gen);
  }

  private exceedsBufferLimit(candidateBufferAhead: number): boolean {
    if (!this.pausedFor) return candidateBufferAhead > this.maxBufferedPlaybackSeconds;
    const maxPausedSeconds = Math.max(this.maxBufferedPlaybackSeconds * 10, 60);
    return candidateBufferAhead > maxPausedSeconds || this.scheduled.size >= 1024;
  }

  private startSourceOrRollback(
    source: AudioBufferSourceNode,
    lease: PlaybackLease,
    turnId: string,
    startAt: number,
    duration: number,
  ) {
    const prev = {
      nextStart: this.nextPlaybackStartAt,
      lastTurn: this.lastScheduledTurnId,
      drainedTurn: this.drainedTurn,
      playing: this.playing,
    };
    this.drainedTurn = null;
    this.lastScheduledTurnId = turnId;
    this.nextPlaybackStartAt = startAt + duration;
    this.scheduled.set(source, lease);
    this.playing = true;
    source.onended = () => {
      this.handleSourceEnded(source, lease);
    };
    try {
      source.start(startAt);
    } catch (error) {
      this.scheduled.delete(source);
      this.nextPlaybackStartAt = prev.nextStart;
      this.lastScheduledTurnId = prev.lastTurn;
      this.drainedTurn = prev.drainedTurn;
      this.playing = prev.playing;
      throw error;
    }
  }

  private finalizeScheduledSource(
    ctx: AudioContext,
    source: AudioBufferSourceNode,
    lease: PlaybackLease,
    startAt: number,
    bytes: number,
    gen: number,
  ) {
    if (this.playbackGeneration !== gen || !this.scheduled.has(source)) return;
    this.noteSegmentChunk(source, lease.turnId, bytes);
    if (this.playbackGeneration === gen && this.scheduled.has(source) && this.ctx === ctx) {
      this.armAudibleReport(lease, startAt);
    }
  }

  private scheduleBuffer(buffer: AudioBuffer, turnId: string, playbackId: string, lookaheadSeconds: number, bytes = 0) {
    const ctx = this.ctx;
    if (!ctx || !this.analyser) return;
    if (!Number.isFinite(ctx.currentTime) || !Number.isFinite(buffer.duration) || buffer.duration <= 0) return;
    const { startAt, drained, priorEndAt } = this.chunkStart(ctx, lookaheadSeconds, turnId);
    const bufferAheadBefore = Math.max(0, this.nextPlaybackStartAt - ctx.currentTime);
    const candidateBufferAhead = Math.max(0, startAt + buffer.duration - ctx.currentTime);
    if (this.exceedsBufferLimit(candidateBufferAhead)) {
      this.onDebug?.('pcm_dropped', {
        reason: this.pausedFor ? 'paused_playback_limit' : 'buffered_playback_limit',
        bufferAhead: bufferAheadBefore,
        candidateBufferAhead,
        duration: buffer.duration,
      });
      return;
    }
    const source = ctx.createBufferSource();
    source.buffer = buffer;
    source.connect(this.analyser);
    const gen = this.playbackGeneration;
    const lease = { turnId, playbackId };
    this.startSourceOrRollback(source, lease, turnId, startAt, buffer.duration);
    const bufferAhead = Math.max(0, this.nextPlaybackStartAt - ctx.currentTime);
    this.recordPlayout(turnId, priorEndAt, startAt, bufferAheadBefore, drained);
    this.recordPlayback(buffer, startAt, turnId, playbackId);
    this.onPlaying?.();
    this.onDebug?.('pcm_scheduled', {
      duration: buffer.duration,
      startIn: startAt - ctx.currentTime,
      bufferAhead,
      scheduledSources: this.scheduled.size,
    });
    this.finalizeScheduledSource(ctx, source, lease, startAt, bytes, gen);
    return {
      startInMs: Math.max(0, Math.round((startAt - ctx.currentTime) * 1000)),
      bufferAheadMs: Math.max(0, Math.round(bufferAhead * 1000)),
    };
  }

  playbackRead(limit = StreamingAudioPlayer.maxPlaybackSegments): PlaybackHistoryRead {
    const bounded = Math.max(1, Math.min(StreamingAudioPlayer.maxPlaybackSegments, Math.floor(limit) || 1));
    return {
      live_generation: this.liveOutputGeneration,
      segments: this.segments.slice(-bounded).map(({ pending: _pending, ...segment }) => ({ ...segment })),
    };
  }

  private liveSegment(turnId: string) {
    const generation = this.liveOutputGeneration;
    if (generation === null) return undefined;
    for (let index = this.segments.length - 1; index >= 0; index -= 1) {
      const segment = this.segments[index]!;
      if (segment.turn_id === turnId && segment.generation === generation) return segment;
    }
    return undefined;
  }

  private noteSegmentChunk(source: AudioBufferSourceNode, turnId: string, bytes: number) {
    const generation = this.liveOutputGeneration ?? this.outputGeneration;
    const last = this.segments.at(-1);
    let segment = last && last.turn_id === turnId && last.generation === generation && last.stalled === null
      ? last
      : undefined;
    if (!segment) {
      this.segmentSeq += 1;
      segment = {
        seq: this.segmentSeq,
        turn_id: turnId,
        generation,
        chunks: 0,
        bytes: 0,
        first_audio_ms: null,
        end_ms: null,
        play_observed: false,
        stalled: null,
        pending: 0,
      };
      this.segments.push(segment);
      while (this.segments.length > StreamingAudioPlayer.maxPlaybackSegments) this.segments.shift();
    }
    segment.chunks += 1;
    segment.bytes += Number.isFinite(bytes) && bytes > 0 ? Math.floor(bytes) : 0;
    segment.pending += 1;
    segment.end_ms = null;
    this.segmentForSource.set(source, segment);
    this.onPlaybackSegments?.();
  }

  private endSegmentSource(source: AudioBufferSourceNode) {
    const segment = this.segmentForSource.get(source);
    if (!segment) return;
    this.segmentForSource.delete(source);
    segment.pending = Math.max(0, segment.pending - 1);
    if (segment.pending === 0 && segment.end_ms === null) segment.end_ms = this.wallNow();
    this.onPlaybackSegments?.();
  }

  private endAllSegmentSources() {
    if (this.segmentForSource.size === 0) return;
    const at = this.wallNow();
    for (const segment of this.segmentForSource.values()) {
      segment.pending = 0;
      if (segment.end_ms === null) segment.end_ms = at;
    }
    this.segmentForSource.clear();
    this.onPlaybackSegments?.();
  }

  private markSegmentAudible(lease: PlaybackLease) {
    const segment = this.liveSegment(lease.turnId);
    if (!segment || segment.play_observed) return;
    segment.play_observed = true;
    segment.first_audio_ms = this.wallNow();
    this.onPlaybackSegments?.();
  }

  stop() {
    this.playbackGeneration += 1;
    flushWaitCancels(this.retireWaitCancels);
    flushWaitCancels(this.resumeWaiters);
    this.notifyPlaybackCapacity();
    this.enqueueTail = Promise.resolve();
    this.pendingWavDecodes.clear();
    this.pendingPcmEnqueues.clear();
    this.onDebug?.('playback_stop_requested', {
      scheduledSources: this.scheduled.size,
      bufferAhead: this.ctx ? Math.max(0, this.nextPlaybackStartAt - this.ctx.currentTime) : 0,
    });
    this.stopScheduled();
  }

  private stopScheduledSources() {
    this.stopping = true;
    for (const source of this.scheduled.keys()) {
      try {
        source.stop();
      } catch {
        // REASON: AudioBufferSourceNode.stop can throw if already stopped or unstarted during teardown.
      }
    }
    this.scheduled.clear();
    this.stopping = false;
  }

  private stopScheduled() {
    const stoppedLeases = [...this.completedPlaybackLeases, ...this.scheduled.values()];
    this.completedPlaybackLeases = [];
    const wasPlaying = this.playing;
    if (this.ctx) {
      const stoppedAt = this.ctx.currentTime;
      this.playbackHistory = this.playbackHistory
        .filter((entry) => entry.startAt < stoppedAt)
        .map((entry) => ({ ...entry, endAt: Math.min(entry.endAt, stoppedAt) }));
      this.clampUncalibratedHistoryAt(stoppedAt);
    }
    this.endAllSegmentSources();
    this.stopScheduledSources();
    this.nextPlaybackStartAt = 0;
    this.lastScheduledTurnId = null;
    this.drainedTurn = null;
    this.playing = false;
    this.notifyPlaybackCapacity();
    this.settleAudibleReport();
    for (const lease of stoppedLeases) this.onPlaybackFinished?.(lease, this.takePlayout(lease));
    if (wasPlaying || stoppedLeases.length > 0) this.onStopped?.();
  }

  private armAudibleReport(lease: PlaybackLease, startAt: number) {
    if (!this.ctx) return;
    const current = this.audibleArm?.lease ?? this.audibleLease;
    if (current && current.turnId === lease.turnId) return;
    this.cancelPendingAudibleTimer();
    const arm: AudibleArm = { lease, startAt };
    this.audibleArm = arm;
    if (!this.pausedFor) this.scheduleAudibleArm(arm);
  }

  private cancelPendingAudibleTimer() {
    if (this.audibleArm?.handle === undefined) return;
    this.cancelScheduledAudible(this.audibleArm.handle);
    this.audibleArm.handle = undefined;
  }

  private checkFirstEdgeStall(ctx: AudioContext | undefined, lease: PlaybackLease, startAt: number): boolean {
    if (!ctx) return false;
    const state = String(ctx.state);
    const lagSeconds = startAt - ctx.currentTime;
    if (!StreamingAudioPlayer.deadOutputState(state) && lagSeconds <= StreamingAudioPlayer.outputStallToleranceSeconds) {
      return false;
    }
    this.outputStalled(lease, 'first_edge', state, lagSeconds);
    return true;
  }

  private isAudibleLeaseLive(lease: PlaybackLease, ctx: AudioContext | undefined): boolean {
    return this.audibleLease === lease && this.playing && !this.pausedFor && (!ctx || this.ctx === ctx);
  }

  private emitAudibleEdge(lease: PlaybackLease, ctx: AudioContext | undefined) {
    this.markSegmentAudible(lease);
    this.onPlaybackObserved?.(lease, true);
    if (ctx && this.isAudibleLeaseLive(lease, ctx) && !this.clockWatch) {
      this.armClockWatch(ctx, this.now(), ctx.currentTime);
    }
  }

  private fireAudibleArm(arm: AudibleArm) {
    if (this.audibleArm !== arm || this.pausedFor) return;
    this.audibleArm = null;
    const { lease, startAt } = arm;
    const ctx = this.ctx;
    if (this.checkFirstEdgeStall(ctx, lease, startAt)) return;
    const previous = this.audibleLease;
    this.audibleLease = lease;
    if (previous) this.onPlaybackObserved?.(previous, false);
    if (this.isAudibleLeaseLive(lease, ctx)) this.emitAudibleEdge(lease, ctx);
  }

  private scheduleAudibleArm(arm: AudibleArm) {
    if (!this.ctx) return;
    const rawDelayMs = (arm.startAt - this.ctx.currentTime) * 1000;
    const delayMs = Number.isFinite(rawDelayMs)
      ? Math.min(MAX_TIMER_DELAY_MS, Math.max(0, Math.round(rawDelayMs)))
      : 0;
    const handle = this.scheduleAudible(() => this.fireAudibleArm(arm), delayMs);
    if (this.audibleArm === arm) arm.handle = handle;
  }

  async pause(reason = 'dictation_hold'): Promise<boolean> {
    if (this.pausedFor) return false;
    this.pauseEpoch += 1;
    const pause: NonNullable<StreamingAudioPlayer['pausedFor']> = { reason };
    this.pausedFor = pause;
    pause.backstop = this.scheduleAudible(() => {
      if (this.pausedFor !== pause) return;
      this.onDebug?.('playback_pause_backstop', { reason });
      void this.resume('backstop');
    }, StreamingAudioPlayer.pauseBackstopMs);
    this.stopClockWatch();
    this.notifyPlaybackCapacity();
    this.cancelPendingAudibleTimer();
    this.onDebug?.('playback_paused', {
      reason,
      state: this.ctx?.state ?? 'none',
      scheduledSources: this.scheduled.size,
    });
    if (this.pausedFor !== pause) return true;
    const ctx = this.ctx;
    if (ctx && String(ctx.state) === 'running') {
      const sync = this.reconcileContextState(ctx);
      if (sync) await sync;
    }
    return true;
  }

  private isResumeStillActive(epoch: number, ctx: AudioContext | undefined): ctx is AudioContext {
    return this.pauseEpoch === epoch && !this.pausedFor && ctx !== undefined && this.ctx === ctx;
  }

  private rearmAfterResume(ctx: AudioContext) {
    const arm = this.audibleArm;
    if (arm && arm.handle === undefined) this.scheduleAudibleArm(arm);
    if (this.audibleLease && this.playing && !this.clockWatch && !this.pausedFor && this.ctx === ctx) {
      this.armClockWatch(ctx, this.now(), ctx.currentTime);
    }
  }

  async resume(reason = 'dictation_hold'): Promise<boolean> {
    if (!this.pausedFor) return false;
    this.clearPause();
    const epoch = this.pauseEpoch;
    const ctx = this.ctx;
    if (ctx) {
      const sync = this.reconcileContextState(ctx);
      if (sync) await sync;
    }
    if (!this.isResumeStillActive(epoch, ctx)) return true;
    this.onDebug?.('playback_resumed', { reason, state: ctx.state, scheduledSources: this.scheduled.size });
    if (this.isResumeStillActive(epoch, ctx)) this.rearmAfterResume(ctx);
    return true;
  }

  get paused() {
    return this.pausedFor !== null;
  }

  private clearPause() {
    const pause = this.pausedFor;
    if (!pause) return;
    this.pausedFor = null;
    this.pauseEpoch += 1;
    if (pause.backstop !== undefined) this.cancelScheduledAudible(pause.backstop);
  }

  private static deadOutputState(state: string) {
    return state === 'suspended' || state === 'closed' || state === 'interrupted';
  }

  private static stallContextState(state: string): PlaybackOutputStall['context_state'] {
    if (state === 'running' || state === 'suspended' || state === 'closed' || state === 'interrupted') return state;
    return 'other';
  }

  private outputStalled(
    lease: PlaybackLease,
    edge: PlaybackOutputStall['edge'],
    state: string,
    lagSeconds: number,
  ) {
    const stall: PlaybackOutputStall = {
      edge,
      lag_ms: Math.round(lagSeconds * 1000),
      context_state: StreamingAudioPlayer.stallContextState(state),
    };
    this.onDebug?.('playback_output_stalled', { state, lagMs: stall.lag_ms, turnId: lease.turnId, edge });
    const report = this.playout.get(lease.turnId);
    if (report) report.output_stalled = stall;
    const stalledSegment = this.liveSegment(lease.turnId);
    if (stalledSegment) {
      stalledSegment.stalled = edge;
      this.onPlaybackSegments?.();
    }
    this.onOutputStalled?.(lease, stall);
    this.stopScheduled();
    this.retireContext('output_stalled');
  }

  private checkClockWatchTick(watch: NonNullable<StreamingAudioPlayer['clockWatch']>) {
    if (this.clockWatch !== watch) return;
    this.clockWatch = null;
    if (this.pausedFor) return;
    const lease = this.audibleLease;
    if (this.ctx !== watch.ctx || !this.playing || !lease) return;
    const nowMs = this.now();
    const state = String(watch.ctx.state);
    const lagSeconds = (nowMs - watch.wallMs) / 1000 - (watch.ctx.currentTime - watch.clockSeconds);
    if (StreamingAudioPlayer.deadOutputState(state) || lagSeconds > StreamingAudioPlayer.outputStallToleranceSeconds) {
      this.outputStalled(lease, 'mid_reply', state, lagSeconds);
      return;
    }
    this.armClockWatch(watch.ctx, nowMs, watch.ctx.currentTime);
  }

  private armClockWatch(ctx: AudioContext, wallMs: number, clockSeconds: number) {
    const watch: NonNullable<StreamingAudioPlayer['clockWatch']> = { ctx, wallMs, clockSeconds };
    this.clockWatch = watch;
    const handle = this.scheduleAudible(() => this.checkClockWatchTick(watch), StreamingAudioPlayer.outputClockCheckMs);
    if (this.clockWatch === watch) watch.handle = handle;
  }

  private stopClockWatch() {
    if (this.clockWatch?.handle !== undefined) this.cancelScheduledAudible(this.clockWatch.handle);
    this.clockWatch = null;
  }

  private settleAudibleReport() {
    this.stopClockWatch();
    if (this.audibleArm) {
      this.cancelPendingAudibleTimer();
      this.audibleArm = null;
    }
    const lease = this.audibleLease;
    if (!lease) return;
    this.audibleLease = null;
    this.onPlaybackObserved?.(lease, false);
  }

  private hasLiveOutput(generation: number): boolean {
    return generation === this.playbackGeneration
      && this.ctx !== undefined
      && this.analyser !== undefined
      && String(this.ctx.state) !== 'closed';
  }

  private candidateAheadSeconds(lookaheadSeconds: number, turnId: string, duration: number): number {
    const ctx = this.ctx!;
    const { startAt } = this.chunkStart(ctx, lookaheadSeconds, turnId);
    return Math.max(0, startAt + duration - ctx.currentTime);
  }

  private emitBackpressureDebug(candidateBufferAhead: number, duration: number) {
    this.onDebug?.('pcm_backpressure', {
      bufferAhead: Math.max(0, this.nextPlaybackStartAt - this.ctx!.currentTime),
      candidateBufferAhead,
      duration,
    });
  }

  private async scheduleBufferWhenReady(
    buffer: AudioBuffer,
    turnId: string,
    playbackId: string,
    lookaheadSeconds: number,
    generation: number,
    bytes = 0,
  ) {
    if (!this.hasLiveOutput(generation)) return undefined;
    if (!Number.isFinite(buffer.duration) || buffer.duration <= 0 || !Number.isFinite(this.ctx!.currentTime)) {
      return undefined;
    }
    if (lookaheadSeconds + buffer.duration > this.maxBufferedPlaybackSeconds) {
      return this.scheduleBuffer(buffer, turnId, playbackId, lookaheadSeconds, bytes);
    }
    let reportedBackpressure = false;
    while (this.hasLiveOutput(generation)) {
      if (this.pausedFor) return this.scheduleBuffer(buffer, turnId, playbackId, lookaheadSeconds, bytes);
      const candidateBufferAhead = this.candidateAheadSeconds(lookaheadSeconds, turnId, buffer.duration);
      if (candidateBufferAhead <= this.maxBufferedPlaybackSeconds) {
        return this.scheduleBuffer(buffer, turnId, playbackId, lookaheadSeconds, bytes);
      }
      if (!reportedBackpressure) {
        this.emitBackpressureDebug(candidateBufferAhead, buffer.duration);
        reportedBackpressure = true;
        continue;
      }
      await this.waitForPlaybackCapacity();
    }
    return undefined;
  }

  private waitForPlaybackCapacity() {
    return new Promise<void>((resolve) => {
      let timer: ReturnType<typeof globalThis.setTimeout>;
      const wake = () => {
        globalThis.clearTimeout(timer);
        this.playbackCapacityWaiters.delete(wake);
        resolve();
      };
      this.playbackCapacityWaiters.add(wake);
      timer = globalThis.setTimeout(wake, 20);
    });
  }

  private notifyPlaybackCapacity() {
    for (const wake of Array.from(this.playbackCapacityWaiters)) wake();
  }

  getLevel() {
    if (!this.analyser || !this.playing || this.pausedFor) return 0;
    const fftSize = this.analyser.fftSize;
    if (!Number.isSafeInteger(fftSize) || fftSize <= 0) return 0;
    const data = new Uint8Array(fftSize);
    this.analyser.getByteTimeDomainData(data);
    let sum = 0;
    for (const v of data) {
      const n = (v - 128) / 128;
      sum += n * n;
    }
    return clampUnit(Math.pow(Math.max(0, Math.sqrt(sum / data.length) - 0.01) * 12, 0.7));
  }

  getMouth(): MouthReading {
    const analyser = this.mouthAnalyser;
    if (!analyser || !this.ctx) return CLOSED_MOUTH;
    const fftSize = analyser.fftSize;
    const binCount = analyser.frequencyBinCount;
    if (!Number.isSafeInteger(fftSize) || fftSize <= 0 || !Number.isSafeInteger(binCount) || binCount <= 0) {
      return CLOSED_MOUTH;
    }
    const frame = new Float32Array(fftSize);
    const spectrum = new Float32Array(binCount);
    if (this.playing && !this.pausedFor) {
      analyser.getFloatTimeDomainData(frame);
      analyser.getFloatFrequencyData(spectrum);
      for (let i = 0; i < spectrum.length; i += 1) {
        const linear = Number.isFinite(spectrum[i]) ? Math.pow(10, spectrum[i] / 20) : 0;
        spectrum[i] = Number.isFinite(linear) ? linear : 0;
      }
    }
    const out = estimateMouth(frame, spectrum, this.ctx.sampleRate, this.mouthState);
    this.mouthState = out.state;
    return out.reading;
  }

  private readActiveMouthFrame(): Float32Array | null {
    const analyser = this.mouthAnalyser;
    if (!analyser || !this.ctx || !this.playing || this.pausedFor) return null;
    const fftSize = analyser.fftSize;
    if (!Number.isSafeInteger(fftSize) || fftSize <= 0) return null;
    const frame = new Float32Array(fftSize);
    analyser.getFloatTimeDomainData(frame);
    return frame;
  }

  getPitch(now = performance.now()): number | null {
    if (!this.mouthAnalyser || !this.ctx || !this.playing || this.pausedFor) {
      this.pitchReading = { at: -Infinity, hz: null };
      return null;
    }
    const safeNow = Number.isFinite(now) ? now : performance.now();
    if (safeNow - this.pitchReading.at < PITCH_HOP_MS) return this.pitchReading.hz;
    const frame = this.readActiveMouthFrame();
    if (!frame) return null;
    this.pitchReading = { at: safeNow, hz: estimatePitch(frame, this.ctx.sampleRate) };
    return this.pitchReading.hz;
  }

  getBands(now = performance.now()): number[] | null {
    if (!this.mouthAnalyser || !this.ctx || !this.playing || this.pausedFor) {
      this.bandsReading = { at: -Infinity, bands: null };
      return null;
    }
    const safeNow = Number.isFinite(now) ? now : performance.now();
    if (safeNow - this.bandsReading.at < BANDS_HOP_MS) return this.bandsReading.bands;
    const frame = this.readActiveMouthFrame();
    if (!frame) return null;
    const bands = estimateBands(frame, this.ctx.sampleRate);
    this.bandsReading = { at: safeNow, bands: bands ? Array.from(bands) : null };
    return this.bandsReading.bands;
  }

  private static isCaptureTimingValid(
    microphoneSamples: number,
    sampleRate: number,
    capturedAtPerformanceMs: number,
  ): boolean {
    return Number.isSafeInteger(microphoneSamples)
      && microphoneSamples > 0
      && microphoneSamples <= 1_000_000
      && Number.isFinite(sampleRate)
      && sampleRate > 0
      && sampleRate <= 384_000
      && Number.isFinite(capturedAtPerformanceMs);
  }

  private resolveCaptureAt(ctx: AudioContext, capturedAtPerformanceMs: number): number | null {
    const stamp = readValidOutputTimestamp(ctx);
    const referencePerformanceTime = stamp ? stamp.performanceTime : performance.now();
    if (Math.abs(capturedAtPerformanceMs - referencePerformanceTime) > this.maxCaptureClockDisplacementSeconds * 1000) {
      return null;
    }
    const captureAt = stamp
      ? stamp.contextTime + (capturedAtPerformanceMs - stamp.performanceTime) / 1000
      : ctx.currentTime - (referencePerformanceTime - capturedAtPerformanceMs) / 1000;
    if (!Number.isFinite(captureAt) || Math.abs(captureAt - ctx.currentTime) > this.maxCaptureClockDisplacementSeconds) {
      return null;
    }
    return captureAt;
  }

  private clearUncalibratedHistoryWindow() {
    this.playbackHistoryUncalibratedFrom = Number.POSITIVE_INFINITY;
    this.playbackHistoryUncalibratedUntil = Number.NEGATIVE_INFINITY;
    this.playbackHistoryUncalibratedOwner = undefined;
  }

  private clampUncalibratedHistoryAt(stoppedAt: number) {
    if (this.playbackHistoryUncalibratedFrom >= stoppedAt) {
      this.clearUncalibratedHistoryWindow();
    } else if (Number.isFinite(this.playbackHistoryUncalibratedUntil)) {
      this.playbackHistoryUncalibratedUntil = Math.min(
        this.playbackHistoryUncalibratedUntil,
        stoppedAt + this.echoTailSeconds,
      );
    }
  }

  private isCaptureUncalibrated(captureAt: number): boolean {
    return captureAt >= this.playbackHistoryUncalibratedFrom && captureAt <= this.playbackHistoryUncalibratedUntil;
  }

  private buildCalibratedPlaybackReference(microphoneSamples: number, sampleRate: number, captureAt: number) {
    const historySamples = Math.ceil(sampleRate * this.playbackReferenceLookbackSeconds) + microphoneSamples;
    const output = mixPlaybackReferenceWindow(
      this.playbackHistory,
      captureAt - historySamples / sampleRate,
      captureAt,
      sampleRate,
      historySamples,
    );
    const active = this.playbackHistory.some((entry) => captureAt >= entry.startAt && captureAt < entry.endAt);
    const owner = findReferenceOwner(this.playbackHistory, captureAt, active, this.echoTailSeconds);
    const echoRisk = !active && this.playbackHistory.some(
      (entry) => captureAt >= entry.endAt && captureAt < entry.endAt + this.echoTailSeconds,
    );
    return {
      active,
      echoRisk,
      turnId: owner?.turnId ?? null,
      playbackId: owner?.playbackId ?? null,
      samples: output,
      calibrated: true,
      ...computeReferencePlayoutStamp(this.playbackHistory, owner, captureAt),
    };
  }

  getPlaybackReference(
    microphoneSamples: number,
    sampleRate: number,
    capturedAtPerformanceMs = performance.now(),
  ) {
    if (!this.ctx || this.pausedFor) {
      return { active: false, echoRisk: false, turnId: null, playbackId: null, samples: new Float32Array(), calibrated: true };
    }
    this.prunePlaybackHistory();
    if (!StreamingAudioPlayer.isCaptureTimingValid(microphoneSamples, sampleRate, capturedAtPerformanceMs)) {
      return this.failClosedPlaybackReference();
    }
    const captureAt = this.resolveCaptureAt(this.ctx, capturedAtPerformanceMs);
    if (captureAt === null) return this.failClosedPlaybackReference();
    if (this.isCaptureUncalibrated(captureAt)) {
      const owner = this.playbackHistoryUncalibratedOwner === undefined
        ? this.currentPlaybackOwner()
        : this.playbackHistoryUncalibratedOwner;
      return this.failClosedPlaybackReference(owner);
    }
    return this.buildCalibratedPlaybackReference(microphoneSamples, sampleRate, captureAt);
  }

  isPlaybackActive() {
    if (!this.playing || !this.ctx) return false;
    const now = this.ctx.currentTime;
    return this.playbackHistory.some((entry) => now >= entry.startAt && now < entry.endAt);
  }

  private recordPlayback(buffer: AudioBuffer | null, startAt: number, turnId: string, playbackId: string) {
    if (!buffer || buffer.length <= 0 || !Number.isFinite(startAt)) return;
    if (!Number.isFinite(buffer.duration) || buffer.duration <= 0 || !Number.isFinite(buffer.sampleRate) || buffer.sampleRate <= 0) {
      return;
    }
    const chunkIndex = Number(playbackId);
    const previous = this.playbackMediaCursor.get(turnId);
    const continues = previous !== undefined && Number.isFinite(chunkIndex) && chunkIndex > previous.lastIndex;
    const cursor = continues ? previous : { seconds: 0, chunks: 0, lastIndex: Number.NEGATIVE_INFINITY };
    this.playbackHistory.push({
      startAt,
      endAt: startAt + buffer.duration,
      sampleRate: buffer.sampleRate,
      samples: new Float32Array(buffer.getChannelData(0)),
      turnId,
      playbackId,
      mediaStartSeconds: cursor.seconds,
      chunkIndex: cursor.chunks,
    });
    this.playbackMediaCursor.set(turnId, {
      seconds: cursor.seconds + buffer.duration,
      chunks: cursor.chunks + 1,
      lastIndex: Number.isFinite(chunkIndex) ? chunkIndex : cursor.lastIndex,
    });
    if (this.playbackMediaCursor.size > 16) {
      const oldest = this.playbackMediaCursor.keys().next().value;
      if (oldest !== undefined && oldest !== turnId) this.playbackMediaCursor.delete(oldest);
    }
    this.prunePlaybackHistory();
  }

  private noteDroppedUncalibratedEntry(dropped: PlaybackHistoryEntry) {
    this.playbackHistoryUncalibratedFrom = Math.min(this.playbackHistoryUncalibratedFrom, dropped.startAt);
    this.playbackHistoryUncalibratedUntil = Math.max(
      this.playbackHistoryUncalibratedUntil,
      dropped.endAt + this.echoTailSeconds,
    );
    const droppedOwner = { turnId: dropped.turnId, playbackId: dropped.playbackId };
    if (this.playbackHistoryUncalibratedOwner === undefined) {
      this.playbackHistoryUncalibratedOwner = droppedOwner;
    } else if (
      this.playbackHistoryUncalibratedOwner?.turnId !== droppedOwner.turnId
      || this.playbackHistoryUncalibratedOwner?.playbackId !== droppedOwner.playbackId
    ) {
      this.playbackHistoryUncalibratedOwner = null;
    }
  }

  private prunePlaybackHistory() {
    if (!this.ctx) return;
    const earliestValidCapture = this.ctx.currentTime - this.maxCaptureClockDisplacementSeconds;
    const retainAfter = earliestValidCapture - this.playbackReferenceLookbackSeconds - this.echoTailSeconds - 0.1;
    this.playbackHistory = this.playbackHistory.filter((entry) => entry.endAt >= retainAfter);
    const sampleRate = Number.isFinite(this.ctx.sampleRate) && this.ctx.sampleRate > 0 ? this.ctx.sampleRate : 48_000;
    const maxSamples = Math.max(1, Math.round(sampleRate * this.maxPlaybackHistorySeconds));
    let retainedSamples = this.playbackHistory.reduce((total, entry) => total + entry.samples.length, 0);
    while (this.playbackHistory.length > this.maxPlaybackHistoryEntries || retainedSamples > maxSamples) {
      const dropped = this.playbackHistory.shift();
      if (!dropped) break;
      retainedSamples -= dropped.samples.length;
      this.noteDroppedUncalibratedEntry(dropped);
    }
    if (earliestValidCapture > this.playbackHistoryUncalibratedUntil) {
      this.clearUncalibratedHistoryWindow();
    }
  }

  private failClosedPlaybackReference(owner = this.currentPlaybackOwner()) {
    const echoRisk = owner !== null
      || this.playbackHistory.length > 0
      || Number.isFinite(this.playbackHistoryUncalibratedUntil);
    return {
      active: false,
      echoRisk,
      turnId: owner?.turnId ?? null,
      playbackId: owner?.playbackId ?? null,
      samples: new Float32Array(),
      calibrated: false,
    };
  }

  private currentPlaybackOwner() {
    if (!this.ctx) {
      const latest = this.playbackHistory.at(-1);
      return latest ? { turnId: latest.turnId, playbackId: latest.playbackId } : null;
    }
    const now = this.ctx.currentTime;
    const owner = this.playbackHistory
      .filter((entry) => now >= entry.startAt && now < entry.endAt + this.echoTailSeconds)
      .sort((left, right) => right.endAt - left.endAt)[0] ?? this.playbackHistory.at(-1);
    return owner ? { turnId: owner.turnId, playbackId: owner.playbackId } : null;
  }

  private resampleForOutput(buffer: AudioBuffer) {
    if (!this.ctx || buffer.sampleRate === this.ctx.sampleRate) return buffer;
    if (
      buffer.length <= 0
      || !Number.isFinite(buffer.sampleRate)
      || buffer.sampleRate <= 0
      || !Number.isFinite(this.ctx.sampleRate)
      || this.ctx.sampleRate <= 0
    ) {
      return buffer;
    }
    const source = buffer.getChannelData(0);
    if (source.length === 0) return buffer;
    const rawOutputLength = Math.round((buffer.length * this.ctx.sampleRate) / buffer.sampleRate);
    if (!Number.isFinite(rawOutputLength) || rawOutputLength <= 0 || rawOutputLength > MAX_RESAMPLE_OUTPUT_SAMPLES) {
      return buffer;
    }
    const output = this.ctx.createBuffer(1, rawOutputLength, this.ctx.sampleRate);
    const destination = output.getChannelData(0);
    const sourcePerOutput = buffer.sampleRate / this.ctx.sampleRate;
    for (let index = 0; index < destination.length; index += 1) {
      const sourceAt = index * sourcePerOutput;
      const left = Math.min(source.length - 1, Math.floor(sourceAt));
      const right = Math.min(source.length - 1, left + 1);
      const fraction = sourceAt - left;
      const leftSample = Number.isFinite(source[left]) ? source[left] : 0;
      const rightSample = Number.isFinite(source[right]) ? source[right] : 0;
      destination[index] = leftSample * (1 - fraction) + rightSample * fraction;
    }
    return output;
  }
}

type FeatureFlagKey =
  | 'sidecarReport'
  | 'mediaRouteReport'
  | 'deviceAudioReport'
  | 'screenContextReport'
  | 'motionPlanSwitch'
  | 'playbackPause'
  | 'directVerbs'
  | 'brainContext'
  | 'chipTap'
  | 'orbStyle'
  | 'orbStyleLabs'
  | 'announceCue'
  | 'laughter'
  | 'panelControl'
  | 'webPush'
  | 'resumeReplies'
  | 'clientSpeechSlots';

type FeatureFlags = Record<FeatureFlagKey, boolean>;

type PlaybackFrameInput = {
  turnId: string | null;
  playbackId: string | null;
  active: boolean;
  echoRisk?: boolean;
  samples: Float32Array;
  calibrated?: boolean;
  playedMs?: number;
  mediaChunks?: number;
};

type AudioChunkMeta = {
  turnId: string;
  index: string;
  byteLen: number;
  sampleRateHz: number;
  channels: number;
};

const INTERACTION_MODE_VALIDATORS: { [K in keyof InteractionModeReceipt]-?: (value: unknown) => boolean } = {
  requested: (v) => v === null || v === 'radio',
  effective: (v) => v === 'radio',
  live: (v) => v === 'radio',
  schema_version: (v) => v === 1,
  policy_digest: (v) => typeof v === 'string' && /^[0-9a-f]{64}$/.test(v),
  source: (v) => v === 'builtin_default' || v === 'loadout_default' || v === 'requested',
  apply_class: (v) => v === 'session_rebind',
  generation: (v) => typeof v === 'number' && Number.isInteger(v) && v > 0 && v <= 0xffffffff,
};
const INTERACTION_MODE_KEYS = Object.keys(INTERACTION_MODE_VALIDATORS);

function frontendDeclaration(options: Pick<VoiceGatewayClientOptions, 'kind' | 'role' | 'audio'>) {
  return { kind: options.kind ?? 'overlay', role: options.role ?? 'full', textOnly: options.audio === null } as const;
}

function retainedGatewayMessageBytes(event: MessageEvent): number {
  if (typeof event.data === 'string') return event.data.length * 2;
  if (event.data instanceof ArrayBuffer) return event.data.byteLength;
  if (typeof Blob !== 'undefined' && event.data instanceof Blob) return event.data.size;
  return 0;
}

function detachGatewaySocket(ws: WebSocket | undefined) {
  if (!ws) return;
  ws.onopen = null;
  ws.onmessage = null;
  ws.onerror = null;
  ws.onclose = null;
}

function closeRaceSocket(ws: WebSocket, code: number, reason: string) {
  detachGatewaySocket(ws);
  try {
    ws.close(code, reason);
  } catch {
    // REASON: losing or cancelled route socket may already be closed during teardown.
  }
}

function closeRaceSockets(sockets: readonly WebSocket[], code: number, reason: string, skip?: ReadonlySet<WebSocket>) {
  for (const ws of sockets) {
    if (skip?.has(ws)) continue;
    closeRaceSocket(ws, code, reason);
  }
}

function createDefaultLivenessTimers(): LivenessTimers {
  return {
    set: (callback, delayMs) => globalThis.setTimeout(callback, delayMs),
    clear: (handle) => {
      // SAFETY: default livenessTimers only clears handles created by globalThis.setTimeout above.
      globalThis.clearTimeout(handle as ReturnType<typeof globalThis.setTimeout>);
    },
  };
}

function parseJsonObjectFrame(raw: unknown): object | null {
  if (typeof raw !== 'string') return null;
  try {
    const parsed: unknown = JSON.parse(raw);
    return isPlainObject(parsed) ? parsed : null;
  } catch {
    // REASON: malformed JSON frames are handled by the ordered parser or rejected as non-hello.
    return null;
  }
}

function peekGatewayEventType(raw: unknown): unknown {
  const parsed = parseJsonObjectFrame(raw);
  return parsed ? ownProp(parsed, 'type') : undefined;
}

function buildFeatureFlags(
  options: VoiceGatewayClientOptions,
  speechOffer: SpeechCapabilityOffer | null,
  textOnly: boolean,
): FeatureFlags {
  return {
    sidecarReport: options.sidecarReport === true,
    mediaRouteReport: options.mediaRouteReport === true,
    deviceAudioReport: options.deviceAudioReport === true,
    screenContextReport: options.screenContextReport === true,
    motionPlanSwitch: options.motionPlanSwitch === true,
    playbackPause: options.playbackPause === true,
    directVerbs: options.directVerbs === true,
    brainContext: options.brainContext === true,
    chipTap: options.chipTap === true,
    orbStyle: options.orbStyle === true,
    orbStyleLabs: options.orbStyleLabs === true,
    announceCue: options.announceCue === true,
    laughter: options.laughter === true,
    panelControl: options.panelControl === true,
    webPush: options.webPush === true,
    resumeReplies: options.resumeReplies === true,
    clientSpeechSlots: options.clientSpeechSlots === true || (!textOnly && speechOffer !== null),
  };
}

function collectDeclaredHelloFeatures(flags: FeatureFlags): string[] {
  const optional: Array<[boolean, readonly string[]]> = [
    [flags.sidecarReport, [SIDECAR_REPORT_FEATURE]],
    [flags.mediaRouteReport, [MEDIA_ROUTE_REPORT_FEATURE]],
    [flags.deviceAudioReport, [DEVICE_AUDIO_REPORT_FEATURE]],
    [flags.screenContextReport, [SCREEN_CONTEXT_REPORT_FEATURE]],
    [flags.motionPlanSwitch, [MOTION_PLAN_SWITCH_FEATURE]],
    [flags.playbackPause, [PLAYBACK_PAUSE_FEATURE]],
    [flags.directVerbs, [DIRECT_VERBS_FEATURE]],
    [flags.brainContext, [BRAIN_CONTEXT_FEATURE]],
    [flags.chipTap, [CHIP_TAP_FEATURE]],
    [flags.orbStyle, [ORB_STYLE_FEATURE]],
    [flags.orbStyle && flags.orbStyleLabs, [ORB_STYLE_LABS_FEATURE]],
    [flags.announceCue, [ANNOUNCE_CUE_FEATURE]],
    [flags.laughter, [LAUGHTER_FEATURE]],
    [flags.panelControl, [PANEL_CONTROL_FEATURE]],
    [flags.webPush, [WEB_PUSH_FEATURE]],
    [flags.resumeReplies, WEB_PUSH_REPLY_FEATURES],
    [flags.clientSpeechSlots, [CLIENT_SPEECH_SLOTS_FEATURE]],
  ];
  const features = [...CLIENT_FEATURES];
  for (const [enabled, names] of optional) {
    if (enabled) features.push(...names);
  }
  return features;
}

function parseAudioChunkIdentity(event: object): { turnId: string; index: string } | null {
  const turnId = ownProp(event, 'turn_id');
  const index = ownProp(event, 'index');
  const parsedIndex = typeof index === 'string' && DECIMAL_NONNEG_INT.test(index) ? Number(index) : Number.NaN;
  return isValidPlaybackId(turnId) && typeof index === 'string' && nonnegativeInteger(parsedIndex)
    ? { turnId, index }
    : null;
}

function parseAudioChunkMeta(event: Extract<ServerEvent, { type: 'audio_chunk' }>, maxBytes: number): AudioChunkMeta | null {
  const identity = parseAudioChunkIdentity(event);
  if (!identity) return null;
  const byteLen = ownProp(event, 'byte_len');
  const sampleRateHz = ownProp(event, 'sample_rate_hz');
  const channels = ownProp(event, 'channels');
  if (!isSafeIntInRange(byteLen, 1, maxBytes) || !isSafeIntInRange(sampleRateHz, 8000, 192000)) return null;
  if (!isSafeIntInRange(channels, 1, 8) || byteLen % (2 * channels) !== 0) return null;
  return { ...identity, byteLen, sampleRateHz, channels };
}

function isSafeIntInRange(value: unknown, min: number, max: number): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= min && value <= max;
}

function parseUserTranscriptConfidence(raw: unknown): number | null | undefined {
  if (raw === null) return null;
  return isUnitFinite(raw) ? raw : undefined;
}

function matchesInteractionModeShape(candidate: object): boolean {
  if (Object.keys(candidate).length !== INTERACTION_MODE_KEYS.length) return false;
  return Object.entries(INTERACTION_MODE_VALIDATORS).every(
    ([key, validate]) => Object.hasOwn(candidate, key) && validate(Reflect.get(candidate, key)),
  );
}

function matchesInteractionModePrevious(
  candidate: object,
  previous: Readonly<InteractionModeReceipt> | null,
  sameSession: boolean,
): boolean {
  const generation = ownProp(candidate, 'generation');
  if (!previous) return generation === 1;
  const expectedGeneration = previous.generation + (sameSession ? 0 : 1);
  if (generation !== expectedGeneration) return false;
  return INTERACTION_MODE_KEYS.every(
    (key) => key === 'generation' || ownProp(candidate, key) === ownProp(previous, key),
  );
}

function isPositiveSafeInt(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value > 0;
}

function mapValidatedEvent<T, E extends VoiceClientEvent>(
  parsed: T | null,
  wrap: (value: T) => E,
): E | null {
  return parsed ? wrap(parsed) : null;
}

const PASSTHROUGH_CORE_PARSERS: Readonly<Record<string, (event: ServerEvent) => VoiceClientEvent | null>> = {
  presence: (event) => mapValidatedEvent(parsePresenceEvent(event), (presence) => ({ type: 'presence', presence })),
  readiness: (event) => mapValidatedEvent(parseReadinessEvent(event), (readiness) => ({ type: 'readiness', readiness })),
  stt_error: (event) => mapValidatedEvent(parseSttErrorEvent(event), (sttError) => ({ type: 'stt_error', sttError })),
  session_lifecycle: (event) => mapValidatedEvent(parseSessionLifecycleEvent(event), (lifecycle) => ({ type: 'session_lifecycle', lifecycle })),
  procedure: (event) => mapValidatedEvent(parseProcedureEvent(event), (procedure) => ({ type: 'procedure', procedure })),
};

function passthroughCoreStateEvent(event: ServerEvent): VoiceClientEvent | null | undefined {
  const parser = ownProp(PASSTHROUGH_CORE_PARSERS, event.type);
  return typeof parser === 'function' ? parser(event) : undefined;
}

const PASSTHROUGH_CARD_PARSERS: Readonly<Record<string, (event: ServerEvent, trace: (name: string) => void) => VoiceClientEvent | null>> = {
  mood: (event) => mapValidatedEvent(parseMoodEvent(event), (mood) => ({ type: 'mood', mood })),
  chip: (event) => mapValidatedEvent(parseChipEvent(event), (chip) => ({ type: 'chip', chip })),
  chip_cleared: (event) => mapValidatedEvent(parseChipClearedEvent(event), (cleared) => ({ type: 'chip_cleared', cleared })),
  signed_approval: (event, trace) => {
    const signed = parseSignedApprovalEvent(event);
    if (!signed) { trace('signed_approval_invalid'); return null; }
    return { type: 'signed_approval', signed };
  },
  state: (event, trace) => mapValidatedEvent(parseStateSnapshotEvent(event, trace), (state) => ({ type: 'state', state })),
};

function passthroughCardStateEvent(
  event: ServerEvent,
  trace: (name: string) => void,
): VoiceClientEvent | null | undefined {
  const parser = ownProp(PASSTHROUGH_CARD_PARSERS, event.type);
  return typeof parser === 'function' ? parser(event, trace) : undefined;
}

function parseOptionalShapeEvent(event: ServerEvent): VoiceClientEvent | null {
  const dictationPartial = parseDictationPartial(event);
  if (dictationPartial) return { type: 'dictation_partial', ...dictationPartial };
  const dictationText = parseDictationText(event);
  if (dictationText) return { type: 'dictation_text', ...dictationText };
  const dictationTidy = parseDictationTidy(event);
  if (dictationTidy) return { type: 'dictation_tidy', ...dictationTidy };
  const dictationReview = parseDictationReview(event);
  if (dictationReview) return { type: 'dictation_review', ...dictationReview };
  const eraseLastInsert = parseEraseLastInsert(event);
  if (eraseLastInsert) return { type: 'erase_last_insert', ...eraseLastInsert };
  return parseOptionalSttEvent(event);
}

function parseOptionalSttEvent(event: ServerEvent): VoiceClientEvent | null {
  const sttRecovered = parseSttRecovered(event);
  if (sttRecovered) return { type: 'stt_recovered', sttRecovered };
  const sttLoading = parseSttLoadState(event, 'stt_loading');
  if (sttLoading) return { type: 'stt_loading', sttLoading };
  const sttReady = parseSttLoadState(event, 'stt_ready');
  if (sttReady) return { type: 'stt_ready', sttReady };
  return null;
}

function parseStartReadSource(source: object) {
  const restart = ownProp(source, 'restart');
  if (restart !== undefined && typeof restart !== 'boolean') return null;
  const url = normalizeOptionalReadUrl(ownProp(source, 'url'));
  const text = normalizeOptionalReadText(ownProp(source, 'text'));
  const requestId = normalizeOptionalRequestId(ownProp(source, 'requestId'));
  if (url === null || text === null || requestId === null || Boolean(url) === Boolean(text)) return null;
  return { url, text, restart: restart === true, requestId };
}

function buildStartReadControl(source: { url?: string; text?: string; restart?: boolean; requestId?: string }): ClientControl | null {
  if (!isPlainObject(source)) return null;
  const parsed = parseStartReadSource(source);
  if (!parsed) return null;
  return {
    type: 'start_read',
    ...(parsed.url ? { url: parsed.url } : {}),
    ...(parsed.text ? { text: parsed.text } : {}),
    ...(parsed.restart ? { restart: true } : {}),
    ...(parsed.requestId ? { request_id: parsed.requestId } : {}),
  };
}

function isValidToolInput(input: unknown): boolean {
  return input !== undefined && typeof input !== 'function' && typeof input !== 'symbol' && typeof input !== 'bigint';
}

function isValidToolTimeout(timeoutSecs: unknown): boolean {
  if (timeoutSecs === undefined) return true;
  return typeof timeoutSecs === 'number' && Number.isSafeInteger(timeoutSecs) && timeoutSecs > 0 && timeoutSecs <= MAX_TOOL_TIMEOUT_SECS;
}

function buildInvokeToolControl(name: string, input: JsonValue, requestId: string, timeoutSecs?: number): ClientControl | null {
  const tool = normalizeBoundedInlineText(name, MAX_TOOL_NAME_CHARS, MAX_TOOL_NAME_BYTES);
  const cleanRequestId = normalizeBoundedInlineText(requestId, MAX_REQUEST_ID_CHARS, MAX_REQUEST_ID_BYTES);
  if (!tool || !cleanRequestId || !isValidToolInput(input) || !isValidToolTimeout(timeoutSecs)) return null;
  return {
    type: 'invoke_tool',
    name: tool,
    input,
    request_id: cleanRequestId,
    ...(timeoutSecs === undefined ? {} : { timeout_secs: timeoutSecs }),
  };
}

function hasValidOutboundHerdrFields(
  challenge: HerdrPaneFocusChallenge | HerdrCommandChallenge,
  expectedAction: 'herdr.pane.focus' | 'herdr.pane.command',
  sessionId: string,
): boolean {
  return challenge.action === expectedAction
    && challenge.capability === expectedAction
    && challenge.sessionId === sessionId
    && isBoundedString(challenge.paneId, 1, 200)
    && isBoundedString(challenge.nonce, 1, 512)
    && nonnegativeInteger(challenge.expiresAtMs);
}

function clearWindowTimeoutSafe(timer: number | undefined) {
  if (timer !== undefined && typeof window !== 'undefined' && typeof window.clearTimeout === 'function') {
    window.clearTimeout(timer);
  }
}

export class VoiceGatewayClient {
  private ws?: WebSocket;
  private routeRace?: WebSocket[];
  private handlers = new Set<(event: VoiceClientEvent) => void | Promise<void>>();
  private sessionId = '';
  private observingSessionId: string | null = null;
  private interactionModeReceipt: Readonly<InteractionModeReceipt> | null = null;
  private readonly desiredInteractionMode: InteractionModeId | null;
  private microphoneHeldForSession = false;
  private continuityId = '';
  private toolsBound: number | null = null;
  private pendingAudioChunks: AudioChunkMeta[] = [];
  private reconnectTimer?: number;
  private reconnectDelayMs: number;
  private readonly browserDictationQueue = new BrowserDictationQueue();
  private flushingBrowserDictation = false;
  private agent: string;
  private readonly url: string;
  private readonly routes: string[];
  private readonly routeReach?: (url: string) => unknown;
  private dialedReach: ClientReach | null = null;
  private readonly clientId: string;
  private readonly workspaceOverride: string;
  private readonly loadout: string;
  private persona: string;
  private voice: string;
  private confirmedPersona: string;
  private confirmedVoice: string;
  private profileSelectionPending = false;
  private model: string;
  private pinBeforeSuccessor: { prior: string; model: string; successor: boolean } | null = null;
  private unpinnedModel: string | null = null;
  private readonly characters: VoiceCharacterInfo[];
  private readonly agentWorkspaceIds: Set<string>;
  private readonly debugTraces: boolean;
  private readonly protocolVersion: number;
  private readonly inputSampleRatesHz: number[];
  private readonly tools: string[];
  private room = '';
  private readonly avatarActions: string[];
  private avatarVocabulary: AvatarVocabulary | null;
  private avatarVocabularySent: AvatarVocabulary | null = null;
  private avatarRigPresent = true;
  private rigReport: ClientControl | null = null;
  private rigReportSent = '';
  private footprintReport: ClientControl | null = null;
  private readonly features: FeatureFlags;
  private sidecarReport: ClientControl | null = null;
  private sidecarReportSent = '';
  private readonly mediaRouteReports = new Map<string, ClientControl>();
  private readonly mediaRouteReportsSent = new Map<string, string>();
  private deviceAudioReport: ClientControl | null = null;
  private deviceAudioReportSent = '';
  private screenContextReport: ClientControl = { type: 'screen_context_report' };
  private screenContextReportSent = JSON.stringify({ type: 'screen_context_report' });
  private readonly speechOffer: SpeechCapabilityOffer | null;
  private replyCursor: { turnId: string; nextSeq: number; complete: boolean } | null = null;
  private resumingTurn: string | null = null;
  private resumingNextSeq = 0;
  private motionPlanOn: boolean | null = null;
  private motionPlanSent = '';
  private readonly renderKinds: string[];
  private readonly kind: FrontendCapabilities['kind'];
  private readonly role: FrontendCapabilities['role'];
  private readonly textOnly: boolean;
  private readonly confirmationActions: string[];
  private readonly reconnectInitialDelayMs: number;
  private readonly reconnectMaxDelayMs: number;
  private readonly reconnectJitter: (() => number) | undefined;
  private readonly reconnectStableUptimeMs: number;
  private readonly refusalStandDownThreshold: number;
  private readonly livenessProbeIdleMs: number;
  private readonly livenessTimeoutMs: number;
  private lastFrameAt = 0;
  private probeSentAt = 0;
  private livenessTimer?: unknown;
  private readonly livenessTimers: LivenessTimers;
  private readonly unimplementedToolMessage: string;
  private readonly onTrace?: (event: string, data?: VoiceDiagnosticRecord) => void | Promise<void>;
  private readonly microphoneVadHintDetector: MicrophoneVadHintDetector;
  private finishedPlaybackKey = '';
  private observedPlaybackLease: PlaybackLease | null = null;
  private observedEchoRiskLease: PlaybackLease | null = null;
  private observedPlaybackReference: { key: string; calibrated: boolean } | null = null;
  private handshakeStage: 'awaiting_gateway_hello' | 'awaiting_capabilities' | 'accepted' = 'awaiting_gateway_hello';
  private startSessionPending = false;
  private gatewayFeatures = new Set<string>();
  private acceptedFeatures = new Set<string>();
  private unofferedTraced = new Set<string>();
  private connectionGeneration = 0;
  private readonly ownerStore: OwnerReceiptStore;
  private loadedOwner: ClientOwnerReceipt | null = null;
  private receivedGatewayHello = false;
  private receivedOwnerReceipt = false;
  private ownerHold = false;
  private readonly clientVersion: ClientVersion | null;
  private updateHold: UpdateNeeded | null = null;
  private ownerStoreTail: Promise<unknown> = Promise.resolve();
  private pendingOwnerStoreOperations = 0;
  private readonly ownerStoreTimerCancels = new Set<() => void>();
  private messageQueues?: WeakMap<WebSocket, Promise<void>>;
  private gatewayMessageEpochs?: WeakMap<WebSocket, number>;
  private pendingGatewayMessageCounts?: WeakMap<WebSocket, number>;
  private pendingGatewayMessageBytes?: WeakMap<WebSocket, number>;
  private failedGatewayConnections?: WeakSet<WebSocket>;
  private backgroundWorkEvents?: Map<string, Readonly<{ core: string; payload: string | null }>>;
  private backgroundWorkEventOrder?: string[];
  private readonly maxPendingGatewayMessages = 4_096;
  private readonly maxPendingGatewayMessageBytes = 16 * 1024 * 1024;
  private disposed = false;
  private readonly helloTimeoutMs: number;
  private helloTimer?: unknown;
  private reconnectAttempt?: number;
  private heartbeatFastRetryUsed = false;
  private boundAtMs: number | null = null;
  private closePolicy: ClosePolicyState = INITIAL_CLOSE_POLICY_STATE;
  private listSessionsPending?: Array<{ requestId: string | null; echoed: boolean }>;

  private readonly onlineHandler = () => {
    const standDown = this.closePolicy?.standDown ?? null;
    if (standDown !== null) {
      if (!standDown.retryOnOnline) return;
      this.closePolicy = INITIAL_CLOSE_POLICY_STATE;
      this.reconnectDelayMs = this.reconnectInitialDelayMs;
      this.reconnectAttempt = 0;
      this.heartbeatFastRetryUsed = false;
      this.connect();
      return;
    }
    if (this.reconnectTimer === undefined) this.connect();
  };

  private readonly visibilityChangeHandler = () => {
    if (document.visibilityState === 'visible' && this.reconnectTimer === undefined) this.connect();
  };

  private static normalizeSpeechOffer(
    input: SpeechCapabilityOfferInput | SpeechCapabilityOffer | null | undefined,
  ): SpeechCapabilityOffer | null {
    if (input == null) return null;
    const offer = createSpeechCapabilityOffer(input);
    if (offer.requested_turn_authority !== TURN_AUTHORITY) {
      throw new SpeechSlotError(TURN_AUTHORITY_INVARIANT_MSG);
    }
    return offer;
  }

  private static normalizeInteractionMode(mode: InteractionModeId | undefined): InteractionModeId | null {
    if (mode !== undefined && mode !== 'radio') {
      throw new Error('unsupported interaction mode');
    }
    return mode ?? null;
  }

  private static normalizeRouteIdentity(options: VoiceGatewayClientOptions) {
    return {
      url: options.url || 'ws://127.0.0.1:28780',
      routes: (options.routes ?? []).filter((route) => typeof route === 'string' && route.trim() !== ''),
      ownerStore: options.ownerStore ?? createSessionOwnerStore('window-primary-voice'),
      workspaceOverride: options.workspaceOverride || '',
      loadout: options.loadout || 'default',
    };
  }

  private static normalizeIdentityConfig(options: VoiceGatewayClientOptions) {
    return {
      ...VoiceGatewayClient.normalizeRouteIdentity(options),
      persona: normalizeProfileId(options.persona) ?? '',
      room: normalizeRoomLabel(options.room) ?? '',
      voice: normalizeProfileId(options.voice) ?? '',
      model: normalizeBoundedInlineText(options.model, MAX_MODEL_CHARS, MAX_MODEL_BYTES) ?? '',
    };
  }

  private static normalizeVisualCapabilityConfig(options: VoiceGatewayClientOptions) {
    return {
      avatarActions: options.avatarActions || [],
      avatarVocabulary: options.avatarVocabulary ?? null,
      renderKinds: options.renderKinds ?? [],
      confirmationActions: options.confirmationActions || [],
    };
  }

  private static normalizeCapabilityConfig(options: VoiceGatewayClientOptions) {
    return {
      characters: options.characters || [],
      agentWorkspaceIds: new Set(options.agentWorkspaceIds || []),
      debugTraces: options.debugTraces ?? false,
      protocolVersion: options.protocolVersion ?? PROTOCOL_VERSION,
      inputSampleRatesHz: options.inputSampleRatesHz || [24000],
      tools: options.tools || [],
      ...VoiceGatewayClient.normalizeVisualCapabilityConfig(options),
    };
  }

  private static normalizeTimingConfig(options: VoiceGatewayClientOptions) {
    const reconnect = normalizeReconnectBounds(options.reconnectInitialDelayMs, options.reconnectMaxDelayMs);
    return {
      reconnectInitialDelayMs: reconnect.initial,
      reconnectMaxDelayMs: reconnect.max,
      reconnectStableUptimeMs: normalizeTimerMs(options.reconnectStableUptimeMs, DEFAULT_RECONNECT_STABLE_UPTIME_MS, true),
      refusalStandDownThreshold: normalizeRefusalThreshold(options.refusalStandDownThreshold),
      livenessProbeIdleMs: normalizeTimerMs(options.livenessProbeIdleMs, 5000, true),
      livenessTimeoutMs: normalizeTimerMs(options.livenessTimeoutMs, 15000, false),
      livenessTimers: options.livenessTimers ?? createDefaultLivenessTimers(),
      helloTimeoutMs: normalizeTimerMs(options.helloTimeoutMs ?? DEFAULT_HELLO_TIMEOUT_MS, DEFAULT_HELLO_TIMEOUT_MS, true),
    };
  }

  constructor(options: VoiceGatewayClientOptions) {
    const identity = VoiceGatewayClient.normalizeIdentityConfig(options);
    const caps = VoiceGatewayClient.normalizeCapabilityConfig(options);
    const timing = VoiceGatewayClient.normalizeTimingConfig(options);
    const declaration = frontendDeclaration(options);
    this.url = identity.url;
    this.routes = identity.routes;
    this.routeReach = options.routeReach;
    this.ownerStore = identity.ownerStore;
    this.clientId = options.clientId;
    this.clientVersion = helloClientVersion(options.clientVersion);
    this.desiredInteractionMode = VoiceGatewayClient.normalizeInteractionMode(options.interactionMode);
    this.agent = options.agent;
    this.workspaceOverride = identity.workspaceOverride;
    this.loadout = identity.loadout;
    this.persona = identity.persona;
    this.room = identity.room;
    this.voice = identity.voice;
    this.confirmedPersona = identity.persona;
    this.confirmedVoice = identity.voice;
    this.model = identity.model;
    this.characters = caps.characters;
    this.agentWorkspaceIds = caps.agentWorkspaceIds;
    this.debugTraces = caps.debugTraces;
    this.protocolVersion = caps.protocolVersion;
    this.inputSampleRatesHz = caps.inputSampleRatesHz;
    this.tools = caps.tools;
    this.avatarActions = caps.avatarActions;
    this.avatarVocabulary = caps.avatarVocabulary;
    this.renderKinds = caps.renderKinds;
    this.confirmationActions = caps.confirmationActions;
    this.kind = declaration.kind;
    this.role = declaration.role;
    this.textOnly = declaration.textOnly;
    this.speechOffer = VoiceGatewayClient.normalizeSpeechOffer(options.speechOffer);
    this.features = buildFeatureFlags(options, this.speechOffer, this.textOnly);
    this.reconnectInitialDelayMs = timing.reconnectInitialDelayMs;
    this.reconnectMaxDelayMs = timing.reconnectMaxDelayMs;
    this.reconnectDelayMs = timing.reconnectInitialDelayMs;
    this.reconnectJitter = options.reconnectJitter;
    this.reconnectStableUptimeMs = timing.reconnectStableUptimeMs;
    this.refusalStandDownThreshold = timing.refusalStandDownThreshold;
    this.livenessProbeIdleMs = timing.livenessProbeIdleMs;
    this.livenessTimeoutMs = timing.livenessTimeoutMs;
    this.livenessTimers = timing.livenessTimers;
    this.helloTimeoutMs = timing.helloTimeoutMs;
    this.unimplementedToolMessage = options.unimplementedToolMessage || 'Frontend tool execution is not implemented yet';
    this.onTrace = options.onTrace;
    this.microphoneVadHintDetector = new MicrophoneVadHintDetector({
      minimumLevel: options.bargeInMinimumLevel ?? 0.18,
    });
    this.attachEnvironmentListeners();
  }

  private attachEnvironmentListeners() {
    if (typeof window !== 'undefined' && typeof window.addEventListener === 'function') {
      window.addEventListener('online', this.onlineHandler);
    }
    if (typeof document !== 'undefined' && typeof document.addEventListener === 'function') {
      document.addEventListener('visibilitychange', this.visibilityChangeHandler);
    }
  }

  get updateNeeded(): UpdateNeeded | null {
    return this.updateHold;
  }

  get refused(): LinkRefusedState | null {
    return this.closePolicy?.standDown ?? null;
  }

  retryAfterUpdate() {
    if (!this.updateHold) return;
    this.updateHold = null;
    this.connect();
  }

  private isDialBlocked(): boolean {
    return this.disposed || this.ownerHold || this.updateHold !== null || (this.closePolicy?.standDown ?? null) !== null || this.routeRace !== undefined;
  }

  private resolveConnectTargets(): { endpoint: string; routes: string[] } | null {
    try {
      const endpoint = canonicalOwnerGatewayUrl(this.url);
      const routes = [...new Set(this.routes.map((route) => canonicalOwnerGatewayUrl(route)))];
      return { endpoint, routes };
    } catch {
      // REASON: invalid gateway URL holds owner admission closed without dialing.
      this.ownerHold = true;
      this.rejectPendingProfileSelection();
      this.emit({ type: 'error', message: 'owner_gateway_url_invalid: owner admission held' });
      return null;
    }
  }

  private openSingleRoute(target: string) {
    const ws = new WebSocket(target);
    this.dialedReach = this.reachOf(target);
    const generation = ++this.connectionGeneration;
    ws.binaryType = 'arraybuffer';
    this.ws = ws;
    this.attachGatewaySocket(ws, generation);
  }

  private handleExistingSocketOnConnect(): boolean {
    if (this.ws?.readyState === WebSocket.OPEN) {
      this.probeLiveness('resume');
      return true;
    }
    return this.ws?.readyState === WebSocket.CONNECTING;
  }

  connect() {
    if (this.isDialBlocked() || this.handleExistingSocketOnConnect()) return;
    clearWindowTimeoutSafe(this.reconnectTimer);
    this.reconnectTimer = undefined;
    const targets = this.resolveConnectTargets();
    if (!targets) return;
    this.settleBoundUptimeBeforeReconnect();
    if (this.ws) this.rejectPendingProfileSelection();
    this.resetSessionState();
    if (targets.routes.length > 1) {
      this.raceGatewayRoutes(targets.routes);
      return;
    }
    this.openSingleRoute(targets.routes[0] ?? targets.endpoint);
  }

  private resetHandshakeForNewSocket() {
    this.handshakeStage = 'awaiting_gateway_hello';
    this.startSessionPending = false;
    this.gatewayFeatures = new Set();
    this.unofferedTraced = new Set();
    this.acceptedFeatures = new Set();
    this.avatarVocabularySent = null;
    this.loadedOwner = null;
    this.receivedGatewayHello = false;
    this.receivedOwnerReceipt = false;
  }

  private openRaceSockets(routes: string[]): WebSocket[] {
    const sockets: WebSocket[] = [];
    try {
      for (const route of routes) {
        const ws = new WebSocket(route);
        ws.binaryType = 'arraybuffer';
        sockets.push(ws);
      }
      return sockets;
    } catch (error) {
      closeRaceSockets(sockets, CLOSE_NORMAL, 'route race failed');
      this.rejectPendingProfileSelection();
      throw error;
    }
  }

  private failRouteRace(reason: LinkFailureReason) {
    this.routeRace = undefined;
    const failedGeneration = ++this.connectionGeneration;
    this.disarmHelloTimeout();
    this.rejectPendingProfileSelection();
    this.resetSessionState();
    this.emit(linkFailureError(reason, this.url));
    if (this.disposed || this.connectionGeneration !== failedGeneration) return;
    this.scheduleReconnect();
    this.emit({ type: 'disconnected' });
  }

  private promoteWinningRaceSocket(
    ws: WebSocket,
    route: string,
    index: number,
    sockets: WebSocket[],
    out: Set<WebSocket>,
    startedMs: number,
    generation: number,
    event: MessageEvent,
  ) {
    this.routeRace = undefined;
    this.disarmHelloTimeout();
    const losers = sockets.filter((other) => other !== ws);
    closeRaceSockets(losers, CLOSE_NORMAL, 'route lost', out);
    this.dialedReach = this.reachOf(route);
    this.trace('route_won', {
      url_kind: gatewayRouteKind(route),
      route_index: index,
      routes: sockets.length,
      ms: Date.now() - startedMs,
      losers: losers.length,
      ...(this.dialedReach ? { reach: this.dialedReach } : {}),
    });
    if (this.disposed || this.ownerHold || this.connectionGeneration !== generation) {
      closeRaceSocket(ws, CLOSE_NORMAL, 'route race cancelled');
      return;
    }
    this.ws = ws;
    this.attachGatewaySocket(ws, generation);
    ws.onopen?.(new Event('open'));
    ws.onmessage?.(event);
  }

  private armRaceHelloTimer(
    sockets: WebSocket[],
    out: Set<WebSocket>,
    startedMs: number,
    generation: number,
    live: () => boolean,
  ) {
    if (this.helloTimer !== undefined || !(this.helloTimeoutMs > 0)) return;
    const timer = this.livenessTimers.set(() => {
      if (this.helloTimer !== timer) return;
      this.helloTimer = undefined;
      if (!live()) return;
      this.routeRace = undefined;
      closeRaceSockets(sockets, CLOSE_HELLO_TIMEOUT, 'gateway never said hello', out);
      for (const ws of sockets) out.add(ws);
      this.trace('gateway_hello_timeout', { routes: sockets.length, ms: Date.now() - startedMs, timeout_ms: this.helloTimeoutMs });
      if (this.disposed || this.connectionGeneration !== generation) return;
      this.failRouteRace('no_hello');
    }, this.helloTimeoutMs);
    this.helloTimer = timer;
  }

  private raceGatewayRoutes(routes: string[]) {
    const generation = ++this.connectionGeneration;
    this.ws = undefined;
    this.resetHandshakeForNewSocket();
    const startedMs = Date.now();
    const sockets = this.openRaceSockets(routes);
    this.routeRace = sockets;
    const out = new Set<WebSocket>();
    const live = () => !this.ownerHold && this.routeRace === sockets && this.connectionGeneration === generation;
    let anyOpened = false;
    const dropRoute = (ws: WebSocket) => {
      if (!live() || out.has(ws)) return;
      out.add(ws);
      closeRaceSocket(ws, CLOSE_NORMAL, 'route lost');
      if (out.size < sockets.length) return;
      this.trace('route_race_failed', { routes: sockets.length, ms: Date.now() - startedMs });
      if (live()) this.failRouteRace(anyOpened ? 'no_hello' : 'unreachable');
    };
    sockets.forEach((ws, index) => {
      ws.onopen = () => {
        if (!live() || out.has(ws)) return;
        anyOpened = true;
        this.armRaceHelloTimer(sockets, out, startedMs, generation, live);
      };
      ws.onmessage = (event) => {
        if (!live() || out.has(ws)) return;
        if (peekGatewayEventType(event.data) !== 'hello') {
          dropRoute(ws);
          return;
        }
        this.promoteWinningRaceSocket(ws, routes[index]!, index, sockets, out, startedMs, generation, event);
      };
      ws.onerror = () => dropRoute(ws);
      ws.onclose = () => dropRoute(ws);
    });
  }

  private reachOf(url: string): ClientReach | null {
    if (!this.routeReach) return null;
    try {
      return clientReach(this.routeReach(url));
    } catch {
      // REASON: a shell's reach hook that throws costs only the optional reach field, never the connection.
      return null;
    }
  }

  private evaluateClosedSocketPolicy(event: CloseEvent | undefined) {
    const outcome = evaluateGatewayClose(this.closePolicy ?? INITIAL_CLOSE_POLICY_STATE, {
      code: event?.code,
      reason: event?.reason,
      heartbeatFastRetryUsed: this.heartbeatFastRetryUsed,
      refusalThreshold: this.refusalStandDownThreshold,
    });
    this.closePolicy = outcome.state;
    return outcome;
  }

  private traceGatewaySocketClosed(event: CloseEvent | undefined) {
    this.trace('gateway_socket_closed', {
      code: event?.code,
      reason: event?.reason,
      wasClean: event?.wasClean,
    });
  }

  private handleGatewaySocketClose(
    ws: WebSocket,
    generation: number,
    event: CloseEvent | undefined,
    failureSaid: boolean,
    failureReason: () => LinkFailureReason,
  ) {
    if (!this.isCurrentConnection(ws, generation)) return;
    const closedGeneration = ++this.connectionGeneration;
    this.ws = undefined;
    this.traceGatewaySocketClosed(event);
    const unsaid = !this.receivedGatewayHello && !failureSaid;
    this.settleBoundUptimeBeforeReconnect();
    this.rejectPendingProfileSelection();
    this.resetSessionState();
    const outcome = this.evaluateClosedSocketPolicy(event);
    if (unsaid && outcome.kind === null) this.emit(linkFailureError(failureReason(), this.url));
    if (!this.disposed && this.connectionGeneration === closedGeneration) this.applyCloseOutcome(outcome);
  }

  private applyCloseOutcome(outcome: ReturnType<typeof evaluateGatewayClose>) {
    if (outcome.action === 'stand_down') {
      this.trace('gateway_connection_refused', {
        code: outcome.refused.code,
        reason: outcome.refused.reason,
        refusals: outcome.refused.refusals,
        retry_on_online: outcome.refused.retryOnOnline,
      });
      this.emit({ type: 'refused', ...outcome.refused });
      this.emit({ type: 'disconnected' });
      return;
    }
    if (outcome.immediate) this.heartbeatFastRetryUsed = true;
    this.scheduleReconnect(outcome.immediate);
    this.emit({ type: 'disconnected' });
  }

  private attachGatewaySocket(ws: WebSocket, generation: number) {
    this.resetHandshakeForNewSocket();
    let opened = false;
    let failureSaid = false;
    const failureReason = (): LinkFailureReason => (opened ? 'no_hello' : 'unreachable');
    ws.onopen = () => {
      if (!this.isCurrentConnection(ws, generation)) return;
      opened = true;
      this.pendingAudioChunks = [];
      this.resetPlaybackObservationState();
      this.handshakeStage = 'awaiting_gateway_hello';
      this.startSessionPending = false;
      this.gatewayFeatures = new Set();
      this.unofferedTraced = new Set();
      this.acceptedFeatures = new Set();
      this.avatarVocabularySent = null;
      this.armHelloTimeout(ws, generation);
    };
    ws.onmessage = (e) => {
      if (this.isCurrentConnection(ws, generation)) this.noteFrameReceived(ws, generation);
      void this.handleMessage(ws, generation, e).catch(() => {
        // REASON: any unhandled message processing rejection retires the gateway connection closed.
        this.failGatewayMessageProcessing(ws, generation);
      });
    };
    ws.onerror = () => {
      if (!this.isCurrentConnection(ws, generation)) return;
      this.rejectPendingProfileSelection();
      if (this.receivedGatewayHello) {
        this.emit({ type: 'error', message: `Could not connect to Rust Voice Gateway at ${sanitizeVoiceDiagnosticUrl(this.url)}` });
      } else {
        failureSaid = true;
        this.emit(linkFailureError(failureReason(), this.url));
      }
    };
    ws.onclose = (event?: CloseEvent) => {
      this.handleGatewaySocketClose(ws, generation, event, failureSaid, failureReason);
    };
  }

  private settleBoundUptimeBeforeReconnect() {
    if (hasStableBoundUptime(this.boundAtMs ?? null, Date.now(), this.reconnectStableUptimeMs)) {
      this.reconnectDelayMs = this.reconnectInitialDelayMs;
      this.reconnectAttempt = 0;
    }
    this.boundAtMs = null;
  }

  private clearTransportTimersAndPending() {
    clearWindowTimeoutSafe(this.reconnectTimer);
    this.reconnectTimer = undefined;
    this.stopLiveness();
    this.disarmHelloTimeout();
    this.listSessionsPending = undefined;
    this.clearResumingTurn();
  }

  private clearAdmittedSessionState() {
    this.microphoneHeldForSession = false;
    this.sessionId = '';
    this.observingSessionId = null;
    this.resetModelFailoverState();
    this.interactionModeReceipt = null;
    this.handshakeStage = 'awaiting_gateway_hello';
    this.startSessionPending = false;
    this.gatewayFeatures = new Set();
    this.unofferedTraced = new Set();
    this.acceptedFeatures = new Set();
    this.avatarVocabularySent = null;
    this.pendingAudioChunks = [];
    this.resetPlaybackObservationState();
  }

  private resetSessionState() {
    this.boundAtMs = null;
    this.clearTransportTimersAndPending();
    this.clearAdmittedSessionState();
  }

  private resetPlaybackObservationState() {
    this.microphoneVadHintDetector?.reset();
    this.finishedPlaybackKey = '';
    this.observedPlaybackLease = null;
    this.observedEchoRiskLease = null;
    this.observedPlaybackReference = null;
  }

  private resetReportDedupeCaches() {
    this.rigReportSent = '';
    this.sidecarReportSent = '';
    this.mediaRouteReportsSent?.clear();
    this.deviceAudioReportSent = '';
    this.screenContextReportSent = JSON.stringify({ type: 'screen_context_report' });
    this.motionPlanSent = '';
  }

  private flushPendingReports() {
    this.flushAvatarVocabulary();
    this.flushRigReport();
    this.flushFootprintReport();
    this.flushSidecarReport();
    this.flushMediaRouteReports();
    this.flushDeviceAudioReport();
    this.flushScreenContextReport();
    this.flushMotionPlan();
  }

  private maybeFlushBrowserDictation(ws: WebSocket, generation: number, receipt: InteractionModeReceipt) {
    if (this.isCurrentConnection(ws, generation) && this.interactionModeReceipt === receipt) {
      this.flushBrowserDictation();
    }
  }

  getInteractionMode(): Readonly<InteractionModeReceipt> | null {
    return this.interactionModeReceipt;
  }

  onEvent(handler: (event: VoiceClientEvent) => void | Promise<void>) {
    this.handlers.add(handler);
    return () => this.handlers.delete(handler);
  }

  disconnect() {
    clearWindowTimeoutSafe(this.reconnectTimer);
    this.reconnectTimer = undefined;
    const ws = this.ws;
    const race = this.routeRace ?? [];
    this.routeRace = undefined;
    closeRaceSockets(race, CLOSE_NORMAL, 'route race cancelled');
    this.settleBoundUptimeBeforeReconnect();
    this.connectionGeneration += 1;
    this.ws = undefined;
    this.rejectPendingProfileSelection();
    this.resetSessionState();
    this.disarmHelloTimeout();
    detachGatewaySocket(ws);
    try {
      ws?.close();
    } catch {
      /* REASON: local teardown authority was already retired above */
    }
  }

  reconnect() {
    this.disconnect();
    this.closePolicy = INITIAL_CLOSE_POLICY_STATE;
    this.reconnectDelayMs = this.reconnectInitialDelayMs;
    this.reconnectAttempt = 0;
    this.heartbeatFastRetryUsed = false;
    this.connect();
  }

  dispose() {
    if (this.disposed) return;
    this.disposed = true;
    if (typeof window !== 'undefined' && typeof window.removeEventListener === 'function') {
      window.removeEventListener('online', this.onlineHandler);
    }
    if (typeof document !== 'undefined' && typeof document.removeEventListener === 'function') {
      document.removeEventListener('visibilitychange', this.visibilityChangeHandler);
    }
    this.clearReplyResume();
    this.disconnect();
    flushWaitCancels(this.ownerStoreTimerCancels);
    this.backgroundWorkEvents?.clear();
    this.backgroundWorkEventOrder = undefined;
    this.handlers.clear();
  }

  private offerAllowsNoBinaryAudio(sampleRateHz: unknown): boolean {
    const offer = this.speechOffer ?? null;
    return offer !== null && offer.stt_engine !== null && offer.tts_engine !== null && isPositiveSafeInt(sampleRateHz);
  }

  private offerAllowsBinarySampleRate(sampleRateHz: number): boolean {
    if (this.inputSampleRatesHz.includes(sampleRateHz)) return true;
    const offer = this.speechOffer ?? null;
    return offer !== null && offer.stt_engine !== null && isPositiveSafeInt(sampleRateHz);
  }

  private receiptMatchesAudio(event: Extract<ServerEvent, { type: 'capabilities_accepted' }>): boolean {
    const inputChannels = ownProp(event, 'input_channels');
    const binaryAudio = ownProp(event, 'binary_audio');
    const sampleRateHz = ownProp(event, 'input_sample_rate_hz');
    if (inputChannels !== 1) return false;
    if (this.textOnly) return binaryAudio === false;
    if (binaryAudio === false) return this.offerAllowsNoBinaryAudio(sampleRateHz);
    return binaryAudio === true && typeof sampleRateHz === 'number' && this.offerAllowsBinarySampleRate(sampleRateHz);
  }

  hasAcceptedFeature(feature: string): boolean {
    return this.acceptedFeatures.has(feature);
  }

  private canSendTurnControl(): boolean {
    return this.canSendAuthorizedControl() && !this.startSessionPending;
  }

  private trySendControl(control: Parameters<VoiceGatewayClient['sendControl']>[0]): boolean {
    try {
      return this.sendControl(control) !== false;
    } catch {
      // REASON: a throwing socket send reports unsent so control callers can retain or retry safely.
      return false;
    }
  }

  sendClientStt(text: string, options: ClientSttOptions = {}): boolean {
    if (!this.canSendTurnControl()) return false;
    const control = clientSttControl(text, options);
    return control ? this.trySendControl(control) : false;
  }

  private parseOptionalUtteranceId(options: unknown): { ok: true; id?: string } | { ok: false } {
    if (options === undefined) return { ok: true };
    if (typeof options !== 'object' || options === null) return { ok: false };
    const id: unknown = Reflect.get(options, 'utteranceId');
    if (id === undefined) return { ok: true };
    return typeof id === 'string' && UTTERANCE_ID.test(id) ? { ok: true, id } : { ok: false };
  }

  sendUtterance(text: string, options: { utteranceId?: string } = {}) {
    if (!this.canSendTurnControl()) return false;
    const trimmed = normalizeBoundedMultilineText(text, MAX_UTTERANCE_TEXT_CHARS, MAX_UTTERANCE_TEXT_BYTES);
    const parsedId = this.parseOptionalUtteranceId(options);
    if (!trimmed || !parsedId.ok) return false;
    return this.trySendControl({ type: 'text_utterance', text: trimmed, ...(parsedId.id === undefined ? {} : { utterance_id: parsedId.id }) });
  }

  sendCapture(text: string, capture: CaptureAttachment): CaptureSend {
    if (!isValidCaptureAttachmentShape(capture)) return 'refused';
    const trimmed = normalizeCaptureText(text);
    if (trimmed === null) return 'refused';
    if (!fieldOffered('text_utterance.capture', this.gatewayFeatures)) return 'not_offered';
    if (!this.canSendTurnControl()) return 'not_connected';
    return this.trySendControl({ type: 'text_utterance', text: trimmed, capture }) ? 'sent' : 'not_connected';
  }

  sendBrowserDictation(text: string): BrowserDictationSend {
    const control = browserDictationControl(text);
    if (!control) return 'refused';
    if (this.canSendTurnControl()) {
      if (this.browserDictationQueue.size === 0) {
        if (this.trySendControl(control)) return 'sent';
      } else if (this.sessionId) {
        if (!this.browserDictationQueue.push(control.text, Date.now())) return 'refused';
        return this.flushBrowserDictation() ? 'sent' : 'queued';
      }
    }
    return this.browserDictationQueue.push(control.text, Date.now()) ? 'queued' : 'refused';
  }

  private flushBrowserDictation(): boolean {
    if (this.flushingBrowserDictation || !this.canSendTurnControl() || !this.sessionId || this.browserDictationQueue.size === 0) {
      return false;
    }
    const words = this.browserDictationQueue.peek(Date.now());
    const count = this.browserDictationQueue.size;
    const droppedBefore = this.browserDictationQueue.dropped;
    const control = words === null ? null : browserDictationControl(words);
    if (!control) return false;
    this.flushingBrowserDictation = true;
    try {
      if (!this.trySendControl(control)) return false;
      const shifted = this.browserDictationQueue.dropped - droppedBefore;
      this.browserDictationQueue.clear(Math.max(0, count - shifted));
      return true;
    } finally {
      this.flushingBrowserDictation = false;
    }
  }

  observeSession(sessionId?: string): boolean {
    if (sessionId !== undefined && !isBoundedUtf8Word(sessionId, MAX_OBSERVE_SESSION_ID_CHARS, MAX_OBSERVE_SESSION_ID_BYTES)) {
      return false;
    }
    if (!this.canSendAuthorizedControl()) return false;
    return this.trySendControl(sessionId === undefined ? { type: 'observe_session' } : { type: 'observe_session', session_id: sessionId });
  }

  private recordPendingListSessionsAsk(requestId: string | null, echoed: boolean) {
    const pending = this.listSessionsPending ??= [];
    pending.push({ requestId, echoed });
    if (pending.length > MAX_LIST_SESSIONS_PENDING) pending.shift();
  }

  private isValidOptionalListSessionsId(requestId: unknown): requestId is string | undefined {
    return requestId === undefined || (typeof requestId === 'string' && LIST_SESSIONS_REQUEST_ID.test(requestId));
  }

  listSessions(requestId?: string): boolean {
    if (!this.isValidOptionalListSessionsId(requestId)) return false;
    if (!this.canSendAuthorizedControl() || !controlOffered('list_sessions', this.gatewayFeatures)) return false;
    const echoed = requestId !== undefined && fieldOffered('list_sessions.request_id', this.gatewayFeatures);
    const sent = this.trySendControl(echoed ? { type: 'list_sessions', request_id: requestId } : { type: 'list_sessions' });
    if (!sent) return false;
    this.recordPendingListSessionsAsk(requestId ?? null, echoed);
    return true;
  }

  private takeListSessionsAsker(echoedId: string | null): string | null {
    const pending = this.listSessionsPending ?? [];
    const index = echoedId !== null
      ? pending.findIndex((ask) => ask.echoed && ask.requestId === echoedId)
      : pending.findIndex((ask) => !ask.echoed);
    if (index < 0) return echoedId;
    const [ask] = pending.splice(index, 1);
    return ask.requestId;
  }

  answerObserved(sessionId: string, text: string, owner: Pick<ClientOwnerReceipt, 'owner_id' | 'resume_token'>): boolean {
    const control = observedAnswerControl(sessionId, text, owner);
    if (!control || !this.canSendAuthorizedControl()) return false;
    return this.trySendControl(control);
  }

  offersControl(type: ClientControl['type'] | string): boolean {
    return controlOffered(type, this.gatewayFeatures);
  }

  registerWebPush(endpoint: string | null): boolean {
    if (!this.features.webPush || !this.gatewayFeatures.has(WEB_PUSH_FEATURE)) return false;
    if (endpoint !== null && !isValidWebPushEndpoint(endpoint)) return false;
    return this.trySendControl({ type: 'wake_token', kind: 'webpush', token: endpoint });
  }

  private clearResumingTurn() {
    this.resumingTurn = null;
    this.resumingNextSeq = 0;
  }

  private clearReplyResume() {
    this.replyCursor = null;
    this.clearResumingTurn();
  }

  private admitResumingReplyChunk(seq: number): boolean {
    if (seq < this.resumingNextSeq) return false;
    this.resumingNextSeq = seq + 1;
    return true;
  }

  private admitLiveReplyChunk(turnId: string, seq: number): boolean {
    const current = this.replyCursor;
    if (current?.turnId === turnId && (current.complete || seq < current.nextSeq)) return false;
    const held = current?.turnId === turnId ? current.nextSeq : 0;
    this.replyCursor = { turnId, nextSeq: Math.max(held, seq + 1), complete: false };
    return true;
  }

  private admitReplyChunk(turnId: string, index: string): boolean {
    if (!this.features.resumeReplies) return true;
    const seq = Number(index);
    if (!nonnegativeInteger(seq)) return true;
    if (this.resumingTurn !== null && turnId === this.resumingTurn) return this.admitResumingReplyChunk(seq);
    return this.admitLiveReplyChunk(turnId, seq);
  }

  private noteReplyComplete(turnId: string) {
    const cursor = this.replyCursor;
    if (!cursor || cursor.turnId !== turnId || cursor.complete) return;
    cursor.complete = true;
    this.trySendControl({ type: 'playback_received', turn_id: turnId, next_seq: cursor.nextSeq });
  }

  private async askReplyBack(resumed: boolean) {
    const cursor = this.replyCursor;
    this.clearReplyResume();
    if (!resumed || !cursor || cursor.complete) return;
    if (!this.trySendControl({ type: 'resume_playback', turn_id: cursor.turnId, next_seq: cursor.nextSeq })) return;
    this.resumingTurn = cursor.turnId;
    this.resumingNextSeq = cursor.nextSeq;
    await this.emitAndWait({ type: 'playback_resume', state: 'started', turnId: cursor.turnId });
  }

  private isMatchingResumeAnswer(turnId: string, wireTurnId: unknown): boolean {
    return typeof wireTurnId !== 'string' || wireTurnId.length === 0 || wireTurnId === turnId;
  }

  private async handlePlaybackResumeAnswer(
    event: Extract<ServerEvent, { type: 'playback_resumed' | 'playback_resume_refused' }>,
  ) {
    const turnId = this.resumingTurn;
    if (turnId === null || !this.isMatchingResumeAnswer(turnId, ownProp(event, 'turn_id'))) return;
    this.clearResumingTurn();
    if (this.replyCursor?.turnId === turnId) this.replyCursor = null;
    if (ownProp(event, 'type') === 'playback_resumed') {
      const rawReplayed = ownProp(event, 'replayed');
      await this.emitAndWait({ type: 'playback_resume', state: 'finished', turnId, replayed: isU32(rawReplayed) ? rawReplayed : 0 });
      return;
    }
    await this.emitAndWait({ type: 'playback_resume', state: 'refused', turnId, reason: sanitizeInboundReason(ownProp(event, 'reason')) });
  }

  sendRenderReceipt(renderId: string, kind: string, receipt: RenderReceipt): boolean {
    const control = renderReceiptControl(renderId, kind, receipt);
    if (!control || !this.canSendAuthorizedControl() || !this.trySendControl(control)) return false;
    this.trace('render_receipt_sent', { kind: kind.slice(0, 40), outcome: receipt.outcome });
    return true;
  }

  reportRig(report: RigReport): boolean {
    const control = rigReportControl(report);
    if (!control) return false;
    this.rigReport = control;
    this.flushRigReport();
    return true;
  }

  private flushRigReport() {
    const key = rigReportKey(this.rigReport);
    if (!this.rigReport || key === this.rigReportSent || !this.canSendAuthorizedControl()) return;
    if (!this.gatewayFeatures.has(RIG_REPORT_FEATURE)) return;
    const control = rigReportForGateway(this.rigReport, this.gatewayFeatures);
    if (control && this.trySendControl(control)) this.rigReportSent = key;
  }

  reportFootprint(read: FootprintRead): boolean {
    const control = footprintReportControl(read);
    if (!control) return false;
    this.footprintReport = control;
    this.flushFootprintReport();
    return true;
  }

  private flushFootprintReport() {
    if (!this.footprintReport || !this.canSendAuthorizedControl()) return;
    if (!controlOffered(FOOTPRINT_REPORT_FEATURE, this.gatewayFeatures)) return;
    if (this.trySendControl(this.footprintReport)) this.footprintReport = null;
  }

  reportSidecar(health: SidecarHealth): boolean {
    const control = sidecarReportControl(health);
    if (!control) return false;
    this.sidecarReport = control;
    this.flushSidecarReport();
    return true;
  }

  private flushSidecarReport() {
    const control = this.sidecarReport;
    if (!control || !this.features.sidecarReport || !this.canSendAuthorizedControl()) return;
    if (!controlOffered(SIDECAR_REPORT_FEATURE, this.gatewayFeatures)) return;
    const key = JSON.stringify(control);
    if (key !== this.sidecarReportSent && this.trySendControl(control)) this.sidecarReportSent = key;
  }

  reportMediaRoute(health: MediaRouteHealth): boolean {
    const control = mediaRouteReportControl(health);
    if (!control) return false;
    this.mediaRouteReports.set(health.route, control);
    this.flushMediaRouteReports();
    return true;
  }

  private flushMediaRouteReports() {
    if (!this.features.mediaRouteReport || !this.canSendAuthorizedControl()) return;
    if (!controlOffered(MEDIA_ROUTE_REPORT_FEATURE, this.gatewayFeatures)) return;
    for (const [route, control] of this.mediaRouteReports) {
      const key = JSON.stringify(control);
      if (key !== this.mediaRouteReportsSent.get(route) && this.trySendControl(control)) {
        this.mediaRouteReportsSent.set(route, key);
      }
    }
  }

  reportDeviceAudio(report: DeviceAudioReport): boolean {
    const control = deviceAudioReportControl(report);
    if (!control) return false;
    this.deviceAudioReport = control;
    this.flushDeviceAudioReport();
    return true;
  }

  private flushDeviceAudioReport() {
    const control = this.deviceAudioReport;
    if (!control || !this.features.deviceAudioReport || !this.canSendAuthorizedControl()) return;
    if (!controlOffered(DEVICE_AUDIO_REPORT_FEATURE, this.gatewayFeatures)) return;
    const key = JSON.stringify(control);
    if (key !== this.deviceAudioReportSent && this.trySendControl(control)) this.deviceAudioReportSent = key;
  }

  reportScreenContext(sample: ScreenContextSample | null): boolean {
    const control = screenContextReportControl(sample);
    if (!control) return false;
    this.screenContextReport = control;
    this.flushScreenContextReport();
    return true;
  }

  private flushScreenContextReport() {
    if (!this.features.screenContextReport || !this.canSendAuthorizedControl()) return;
    if (!controlOffered(SCREEN_CONTEXT_REPORT_FEATURE, this.gatewayFeatures)) return;
    const key = JSON.stringify(this.screenContextReport);
    if (key !== this.screenContextReportSent && this.trySendControl(this.screenContextReport)) this.screenContextReportSent = key;
  }

  setMotionPlan(on: boolean) {
    this.motionPlanOn = on;
    this.flushMotionPlan();
  }

  setOrbStyleLabs(on: boolean) {
    this.features.orbStyleLabs = on === true;
  }

  private flushMotionPlan() {
    if (this.motionPlanOn === null || !this.features.motionPlanSwitch || !this.canSendAuthorizedControl()) return;
    if (!controlOffered(MOTION_PLAN_SWITCH_FEATURE, this.gatewayFeatures)) return;
    const control = motionPlanSwitchControl(this.motionPlanOn);
    const key = JSON.stringify(control);
    if (key !== this.motionPlanSent && this.trySendControl(control)) this.motionPlanSent = key;
  }

  tapChip(id: number, action: ChipAction): boolean {
    if (!nonnegativeInteger(id) || (action !== 'run_as_turn' && action !== 'undo' && action !== 'snooze')) return false;
    if (!this.features.chipTap || !this.canSendTurnControl()) return false;
    if (!controlOffered(CHIP_TAP_FEATURE, this.gatewayFeatures)) return false;
    return this.trySendControl(chipTapControl(id, action));
  }

  speakText(text: string, room?: string) {
    if (!this.canSendTurnControl()) return false;
    const trimmed = normalizeBoundedMultilineText(text, MAX_SPEAK_TEXT_CHARS, MAX_SPEAK_TEXT_BYTES);
    const target = normalizeSpeakRoom(room);
    if (!trimmed || target === null) return false;
    return this.trySendControl(target ? { type: 'speak', text: trimmed, room: target } : { type: 'speak', text: trimmed });
  }

  startRead(source: { url?: string; text?: string; restart?: boolean; requestId?: string }) {
    const control = buildStartReadControl(source);
    if (!control || !this.canSendTurnControl()) return false;
    return this.trySendControl(control);
  }

  readingControl(action: ReadingAction, requestId?: string) {
    if (!oneOf(action, ['pause', 'resume', 'next', 'previous', 'restart', 'stop', 'where'] as const)) return false;
    const cleanRequestId = normalizeOptionalRequestId(requestId);
    if (cleanRequestId === null || !this.canSendTurnControl()) return false;
    return this.trySendControl({
      type: 'reading_control',
      action,
      ...(cleanRequestId ? { request_id: cleanRequestId } : {}),
    });
  }

  invokeTool(name: string, input: JsonValue, requestId: string, timeoutSecs?: number) {
    const control = buildInvokeToolControl(name, input, requestId, timeoutSecs);
    if (!control || !this.canSendTurnControl()) return false;
    return this.trySendControl(control);
  }

  private sessionAcceptsAudio() {
    if (this.sessionId) {
      this.microphoneHeldForSession = false;
      return true;
    }
    if (!this.microphoneHeldForSession) {
      this.microphoneHeldForSession = true;
      this.trace('microphone_audio_held_no_session');
    }
    return false;
  }

  sendAudioPcm16(pcm: ArrayBuffer) {
    if (!(pcm instanceof ArrayBuffer) || !this.canSendTurnControl() || !this.sessionAcceptsAudio()) return false;
    const ws = this.ws;
    if (!ws) return false;
    try {
      ws.send(pcm);
      return true;
    } catch {
      // REASON: a throwing binary socket send reports unsent so microphone callers keep running safely.
      return false;
    }
  }

  private syncPlaybackObservation(playback: PlaybackFrameInput) {
    if (playback.active && playback.turnId && playback.playbackId) {
      this.sendPlaybackActive(
        { turnId: playback.turnId, playbackId: playback.playbackId },
        { playedMs: playback.playedMs, mediaChunks: playback.mediaChunks },
      );
    } else if (this.observedPlaybackLease) {
      this.sendPlaybackStopped();
    }
    this.updateObservedEchoRisk(playback);
  }

  private uncalibratedReferenceLease(playback: PlaybackFrameInput): PlaybackLease | null {
    if (playback.calibrated !== false || (!playback.active && !playback.echoRisk)) return null;
    return playback.turnId && playback.playbackId ? { turnId: playback.turnId, playbackId: playback.playbackId } : null;
  }

  private syncPlaybackReferenceObservation(playback: PlaybackFrameInput) {
    const lease = this.uncalibratedReferenceLease(playback);
    if (!lease) {
      this.observedPlaybackReference = null;
      return;
    }
    const key = `${lease.turnId}\0${lease.playbackId}`;
    if (this.observedPlaybackReference?.key === key && !this.observedPlaybackReference.calibrated) return;
    if (this.trySendControl({
      type: 'audio_playback_reference_observed',
      turn_id: lease.turnId,
      playback_id: lease.playbackId,
      calibrated: false,
    })) {
      this.observedPlaybackReference = { key, calibrated: false };
    }
  }

  sendMicrophoneAudioFrame(
    frame: MicrophoneAudioFrame,
    playback: PlaybackFrameInput = { turnId: null, playbackId: null, active: false, samples: new Float32Array() },
    nowMs = performance.now(),
  ) {
    const input = normalizeMicrophoneFrameInput(frame, playback);
    if (!input || !this.canSendTurnControl() || !this.sessionAcceptsAudio()) return false;
    this.syncPlaybackObservation(input);
    this.syncPlaybackReferenceObservation(input);
    const hint = this.microphoneVadHintDetector.update({
      micSamples: input.float32,
      outputHistory: input.samples,
      playbackActive: input.active || Boolean(input.echoRisk),
      referenceValid: input.calibrated !== false,
      nowMs,
    });
    if (hint) this.sendVadHint(hint.speaking, hint.confidence, hint.residual);
    return this.sendAudioPcm16(input.pcm16);
  }

  private stopObservedPlaybackForTurn(rawTurnId: unknown): boolean {
    if (rawTurnId !== undefined && rawTurnId !== null && rawTurnId !== '') {
      if (!isValidPlaybackId(rawTurnId)) return false;
      if (this.observedPlaybackLease && this.observedPlaybackLease.turnId !== rawTurnId) return false;
    }
    return this.sendPlaybackStopped();
  }

  reportAudioPlaybackObserved(lease: PlaybackLease, active: boolean) {
    if (typeof active !== 'boolean' || !isPlainObject(lease) || !this.canSendTurnControl()) return false;
    const rawTurnId = ownProp(lease, 'turnId');
    if (!active) return this.stopObservedPlaybackForTurn(rawTurnId);
    const rawPlaybackId = ownProp(lease, 'playbackId');
    if (!isValidPlaybackId(rawTurnId) || !isValidPlaybackId(rawPlaybackId) || this.observedPlaybackLease?.turnId === rawTurnId) {
      return false;
    }
    return this.sendPlaybackActive({ turnId: rawTurnId, playbackId: rawPlaybackId });
  }

  private isValidPlayedMs(value: unknown): value is number {
    return typeof value === 'number' && Number.isFinite(value) && value >= 0 && value <= MAX_PLAYED_MS;
  }

  private sendPlaybackActive(
    lease: PlaybackLease,
    stamp: { playedMs?: number; mediaChunks?: number } = {},
  ): boolean {
    if (!isValidPlaybackId(lease.turnId) || !isValidPlaybackId(lease.playbackId)) return false;
    this.sendEchoRiskStopped();
    const stamped = this.isValidPlayedMs(stamp.playedMs);
    const chunksValid = stamped && isU32(stamp.mediaChunks);
    if (!this.trySendControl({
      type: 'audio_playback_observed',
      turn_id: lease.turnId,
      playback_id: lease.playbackId,
      active: true,
      ...(stamped ? { played_ms: Math.round(stamp.playedMs! * 100) / 100 } : {}),
      ...(chunksValid ? { media_chunks: stamp.mediaChunks } : {}),
    })) return false;
    this.finishedPlaybackKey = '';
    this.observedPlaybackLease = { turnId: lease.turnId, playbackId: lease.playbackId };
    return true;
  }

  private sendPlaybackStopped(): boolean {
    const lease = this.observedPlaybackLease;
    if (!lease) return false;
    if (!this.trySendControl({
      type: 'audio_playback_observed',
      turn_id: lease.turnId,
      playback_id: lease.playbackId,
      active: false,
    })) return false;
    this.observedPlaybackLease = null;
    return true;
  }

  private sendEchoRiskStopped(): boolean {
    const lease = this.observedEchoRiskLease;
    if (!lease) return false;
    this.observedEchoRiskLease = null;
    return this.trySendControl({
      type: 'audio_echo_risk_observed',
      turn_id: lease.turnId,
      playback_id: lease.playbackId,
      active: false,
    });
  }

  private updateObservedEchoRisk(playback: {
    turnId: string | null;
    playbackId: string | null;
    active: boolean;
    echoRisk?: boolean;
  }) {
    if (!playback.active && playback.echoRisk && playback.turnId && playback.playbackId) {
      if (
        this.observedEchoRiskLease
        && (this.observedEchoRiskLease.turnId !== playback.turnId || this.observedEchoRiskLease.playbackId !== playback.playbackId)
      ) {
        this.sendEchoRiskStopped();
      }
      if (this.trySendControl({
        type: 'audio_echo_risk_observed',
        turn_id: playback.turnId,
        playback_id: playback.playbackId,
        active: true,
      })) {
        this.observedEchoRiskLease = { turnId: playback.turnId, playbackId: playback.playbackId };
      }
      return;
    }
    this.sendEchoRiskStopped();
  }

  private clearTransientEchoAndVadState() {
    this.sendEchoRiskStopped();
    this.observedPlaybackReference = null;
    const clearHint = this.microphoneVadHintDetector?.reset();
    if (clearHint) this.sendVadHint(clearHint.speaking, clearHint.confidence);
  }

  private parseOptionalPausedMs(raw: unknown): { ok: true; value?: number } | { ok: false } {
    if (raw === undefined || raw === null) return { ok: true };
    return nonnegativeInteger(raw) && raw <= MAX_PLAYED_MS ? { ok: true, value: raw } : { ok: false };
  }

  private async handlePlaybackPause(event: Extract<ServerEvent, { type: 'playback_pause' }>) {
    const state = ownProp(event, 'state');
    const pausedMs = this.parseOptionalPausedMs(ownProp(event, 'paused_ms'));
    if (!this.features.playbackPause || (state !== 'paused' && state !== 'resumed') || !pausedMs.ok) return;
    if (state === 'paused') this.clearTransientEchoAndVadState();
    await this.emitAndWait({
      type: 'playback_pause',
      paused: state === 'paused',
      reason: sanitizeInboundReason(ownProp(event, 'reason')),
      ...(pausedMs.value !== undefined ? { pausedMs: pausedMs.value } : {}),
    });
  }

  private isValidOptionalConfidence(confidence: unknown): boolean {
    return confidence === undefined || confidence === null || typeof confidence === 'number';
  }

  sendVadHint(speaking: boolean, confidence?: number, residual?: PlaybackResidualMetrics) {
    if (typeof speaking !== 'boolean' || !this.isValidOptionalConfidence(confidence)) return false;
    const normalizedResidual = normalizePlaybackResidualMetrics(residual);
    if (normalizedResidual === null || !this.canSendTurnControl()) return false;
    const safeConfidence = typeof confidence === 'number' && Number.isFinite(confidence) ? clampUnit(confidence) : null;
    return this.trySendControl({
      type: 'vad_hint',
      speaking,
      confidence: safeConfidence,
      ...(normalizedResidual ? { residual: normalizedResidual } : {}),
    });
  }

  sendMoodFeedback(turnId: string, verdict: 'fits' | 'wrong'): boolean {
    if (!this.canSendTurnControl() || !isBoundedUtf8Word(turnId, MAX_MOOD_TURN_ID_CHARS, MAX_MOOD_TURN_ID_BYTES)) return false;
    if (verdict !== 'fits' && verdict !== 'wrong') return false;
    return this.trySendControl({ type: 'mood_feedback', turn_id: turnId, verdict });
  }

  redeemSignedApproval(redemption: SignedRedemption): boolean {
    const control = parseSignedRedemptionControl(redemption);
    if (!control || !this.canSendAuthorizedControl()) return false;
    return this.trySendControl(control);
  }

  denySignedApproval(id: string): boolean {
    if (!this.canSendAuthorizedControl() || !isBoundedApprovalField(id, MAX_APPROVAL_ID_BYTES)) return false;
    return this.trySendControl({ type: 'approval_deny', id });
  }

  markInjectSpan(open: boolean, spanId: string): boolean {
    if (typeof open !== 'boolean' || !isValidInjectSpanId(spanId) || !this.canSendTurnControl()) return false;
    return this.trySendControl({ type: 'inject_span', open, span_id: spanId });
  }

  sendAvatarAction(action: JsonValue, sessionId: string | null = null): boolean {
    if (!this.canSendTurnControl() || !isPlainObject(action)) return false;
    if (sessionId !== null && sessionId !== undefined) {
      if (!isBoundedUtf8Word(sessionId, MAX_AVATAR_SESSION_ID_BYTES, MAX_AVATAR_SESSION_ID_BYTES)) return false;
      return this.trySendControl({ type: 'avatar_action', action, session_id: sessionId });
    }
    return this.trySendControl({ type: 'avatar_action', action });
  }

  private sendRedeclaredAvatarVocabulary(vocabulary: AvatarVocabulary): boolean {
    if (!this.canSendAuthorizedControl() || sameAvatarVocabulary(this.avatarVocabularySent, vocabulary)) return false;
    if (!this.trySendControl({ type: 'avatar_redeclare', vocabulary })) return false;
    this.avatarVocabularySent = vocabulary;
    return true;
  }

  redeclareAvatarVocabulary(vocabulary: AvatarVocabulary): boolean {
    if (!isPlainObject(vocabulary)) return false;
    const changedLocal = !sameAvatarVocabulary(this.avatarVocabulary, vocabulary);
    if (!changedLocal && (!this.canSendAuthorizedControl() || sameAvatarVocabulary(this.avatarVocabularySent, vocabulary))) {
      return false;
    }
    this.avatarVocabulary = vocabulary;
    if (changedLocal) {
      this.trace('avatar_vocabulary_redeclared', { play_animation: vocabulary.play_animation?.length ?? null });
    }
    return this.sendRedeclaredAvatarVocabulary(vocabulary);
  }

  private flushAvatarVocabulary() {
    if (!this.avatarVocabulary || !this.canSendAuthorizedControl()) return;
    if (!controlOffered(AVATAR_REDECLARE_FEATURE, this.gatewayFeatures)) return;
    if (sameAvatarVocabulary(this.avatarVocabularySent, this.avatarVocabulary)) return;
    if (this.trySendControl({ type: 'avatar_redeclare', vocabulary: this.avatarVocabulary })) {
      this.avatarVocabularySent = this.avatarVocabulary;
    }
  }

  setAvatarRigPresent(present: boolean) {
    this.avatarRigPresent = present;
  }

  private helloFeatures(): string[] {
    return collectDeclaredHelloFeatures(this.features);
  }

  helloWords(): HelloWords {
    const routes = this.routes.length > 0 ? this.routes : [this.url];
    return {
      features: this.helloFeatures(),
      render_kinds: [...this.renderKinds],
      room: this.room || null,
      client_version: this.clientVersion,
      confirmation_actions: [...this.confirmationActions],
      reach: routes.flatMap((url) => {
        const reach = this.reachOf(url);
        return reach ? [{ url, reach }] : [];
      }),
    };
  }

  requestState(): boolean {
    return this.trySendControl({ type: 'get_state' });
  }

  interrupt(): boolean {
    if (!this.canSendTurnControl()) return false;
    this.clearTransientEchoAndVadState();
    const sent = this.trySendControl({ type: 'interrupt' });
    if (sent) this.clearReplyResume();
    return sent;
  }

  call(): boolean {
    if (!this.canSendTurnControl()) return false;
    return this.trySendControl({ type: 'call' });
  }

  sendDictationHold(state: DictationHoldState, options: DictationHoldOptions = {}) {
    const control = buildDictationHoldControl(state, options);
    if (!control || !this.canSendTurnControl()) return false;
    return this.trySendControl(control);
  }

  sendTalkHold(state: DictationHoldState): boolean {
    if (state !== 'pressed' && state !== 'released') return false;
    if (!this.canSendTurnControl() || !controlOffered('talk_hold', this.gatewayFeatures)) return false;
    const sent = this.trySendControl({ type: 'talk_hold', state });
    if (sent && state === 'pressed') this.clearReplyResume();
    return sent;
  }

  sendQueueSteer(text: string, followUp = false): boolean {
    if (typeof followUp !== 'boolean') return false;
    const trimmed = normalizeBoundedMultilineText(text, QUEUE_STEER_MAX_CHARS, QUEUE_STEER_MAX_BYTES);
    if (!trimmed || !this.canSendTurnControl() || !controlOffered('queue_steer', this.gatewayFeatures)) return false;
    return this.trySendControl(
      followUp ? { type: 'queue_steer', text: trimmed, follow_up: true } : { type: 'queue_steer', text: trimmed },
    );
  }

  sendQueueClear(): boolean {
    if (!this.canSendTurnControl() || !controlOffered('queue_clear', this.gatewayFeatures)) return false;
    return this.trySendControl({ type: 'queue_clear' });
  }

  sendDictationTidyRequest(
    requestId: string,
    text: string,
    style?: string | null,
    alwaysLlmTidy?: boolean | null,
  ) {
    const control = buildDictationTidyRequestControl(requestId, text, style, alwaysLlmTidy);
    if (!control || !this.canSendTurnControl()) return false;
    return this.trySendControl(control);
  }

  sendDictationReview(requestId: string, choice: DictationReviewChoice) {
    const control = buildDictationReviewControl(requestId, choice);
    if (!control || !this.canSendTurnControl()) return false;
    return this.trySendControl(control);
  }

  sendDictationInserted(requestId: string, proof: DictationInsertProof) {
    const control = buildDictationInsertedControl(requestId, proof);
    if (!control || !this.canSendTurnControl()) return false;
    return this.trySendControl(control);
  }

  sendDictationInsertRefused(requestId: string, refusal: DictationInsertRefusal) {
    const control = buildDictationInsertRefusedControl(requestId, refusal);
    if (!control || !this.canSendTurnControl() || !this.gatewayFeatures.has(DICTATION_INSERT_REFUSED_FEATURE)) return false;
    return this.trySendControl(control);
  }

  sendDictationErased(requestId: string, receipt: unknown) {
    const control = buildDictationErasedControl(requestId, receipt);
    if (!control || !this.canSendTurnControl()) return false;
    return this.trySendControl(control);
  }

  private clearMatchingObservedPlayback(turnId: string, playbackId: string) {
    if (this.observedPlaybackLease?.turnId === turnId && this.observedPlaybackLease.playbackId === playbackId) {
      this.observedPlaybackLease = null;
    }
  }

  finishAudioPlayback(turnId: string, playbackId: string, playout?: PlaybackPlayoutReport) {
    if (!isValidPlaybackId(turnId) || !isValidPlaybackId(playbackId)) return false;
    const normalizedPlayout = normalizePlaybackPlayoutReport(playout);
    if (normalizedPlayout === null) return false;
    const playbackKey = `${turnId}\0${playbackId}`;
    if (!this.canSendTurnControl() || this.finishedPlaybackKey === playbackKey) return false;
    const clearHint = this.microphoneVadHintDetector.reset();
    if (clearHint) this.sendVadHint(clearHint.speaking, clearHint.confidence);
    if (!this.trySendControl({
      type: 'audio_playback_finished',
      turn_id: turnId,
      playback_id: playbackId,
      ...(normalizedPlayout ? { playout: normalizedPlayout } : {}),
    })) return false;
    this.clearMatchingObservedPlayback(turnId, playbackId);
    this.finishedPlaybackKey = playbackKey;
    return true;
  }

  newSession() {
    this.restartSession();
  }

  setRoom(room: string | null | undefined) {
    const next = normalizeRoomLabel(room);
    if (next === null || next === this.room) return false;
    this.room = next;
    return true;
  }

  currentRoom() {
    return this.room;
  }

  switchPersona(persona: string) {
    const nextPersona = normalizeProfileId(persona);
    if (!nextPersona || !this.canSendAuthorizedControl()) return false;
    this.persona = nextPersona;
    this.voice = '';
    this.profileSelectionPending = true;
    this.emit({ type: 'pending_profile_selection', selection: Object.freeze({ persona: nextPersona, voice: null }) });
    this.restartSession();
    return true;
  }

  switchPersonaVoice(persona: string, voice: string) {
    const nextPersona = normalizeProfileId(persona);
    const nextVoice = normalizeProfileId(voice);
    if (!nextPersona || !nextVoice || !this.canSendAuthorizedControl()) return false;
    this.persona = nextPersona;
    this.voice = nextVoice;
    this.profileSelectionPending = true;
    this.emit({ type: 'pending_profile_selection', selection: Object.freeze({ persona: nextPersona, voice: nextVoice }) });
    this.restartSession();
    return true;
  }

  switchCharacter(character: string) {
    if (!this.canSendAuthorizedControl()) return false;
    if (!this.characters.some((entry) => entry.id === character)) return;
    const nextPersona = normalizeProfileId(character);
    if (!nextPersona) return false;
    if (!this.workspaceOverride && this.agentWorkspaceIds.has(character)) this.agent = character;
    const switched = this.switchPersona(nextPersona);
    if (switched) {
      this.emit({ type: 'character_switched', character, characters: this.characters });
    }
    return switched;
  }

  switchModel(model: string) {
    const trimmed = normalizeBoundedInlineText(model, MAX_MODEL_CHARS, MAX_MODEL_BYTES);
    if (!trimmed || !this.canSendTurnControl()) return false;
    return this.trySendControl({ type: 'switch_model', model: trimmed });
  }

  private isValidOutboundHerdrChallenge(
    challenge: HerdrPaneFocusChallenge | HerdrCommandChallenge,
    expectedAction: 'herdr.pane.focus' | 'herdr.pane.command',
    approved: boolean,
  ): boolean {
    if (!this.canSendTurnControl() || this.sessionId.length === 0 || !challenge || typeof approved !== 'boolean') {
      return false;
    }
    return hasValidOutboundHerdrFields(challenge, expectedAction, this.sessionId);
  }

  confirmHerdrPaneFocus(challenge: HerdrPaneFocusChallenge, approved: boolean) {
    if (!this.isValidOutboundHerdrChallenge(challenge, 'herdr.pane.focus', approved)) return false;
    return this.trySendControl({
      type: 'herdr_pane_focus_confirmation',
      action: challenge.action,
      capability: challenge.capability,
      pane_id: challenge.paneId,
      session_id: challenge.sessionId,
      nonce: challenge.nonce,
      expires_at_ms: challenge.expiresAtMs,
      approved,
    });
  }

  confirmHerdrCommand(challenge: HerdrCommandChallenge, approved: boolean) {
    if (
      !this.isValidOutboundHerdrChallenge(challenge, 'herdr.pane.command', approved)
      || !isBoundedString(challenge.ownershipId, 1, 200)
      || (challenge.recipe !== 'working_directory' && challenge.recipe !== 'git_status_short')
    ) return false;
    return this.trySendControl({
      type: 'herdr_command_confirmation',
      action: challenge.action,
      capability: challenge.capability,
      ownership_id: challenge.ownershipId,
      recipe: challenge.recipe,
      pane_id: challenge.paneId,
      session_id: challenge.sessionId,
      nonce: challenge.nonce,
      expires_at_ms: challenge.expiresAtMs,
      approved,
    });
  }

  trace(event: string, data?: VoiceDiagnosticRecord) {
    try {
      void Promise.resolve(this.onTrace?.(sanitizeDiagnosticString(event), data ? sanitizeDiagnosticObject(data) : undefined)).catch(() => {
        // REASON: diagnostic trace callback failures never escape lifecycle transitions.
      });
    } catch {
      // REASON: synchronous diagnostic trace failures never escape lifecycle transitions.
    }
  }

  private failGatewayMessageProcessing(ws: WebSocket, generation: number) {
    if (!this.retireGatewayConnection(ws, generation, CLOSE_MESSAGE_PROCESSING_FAILED, 'gateway message processing failed')) return;
    this.clearReplyResume();
    this.trace('gateway_message_processing_failed');
    this.emit({ type: 'audio_reset', reason: 'gateway_message_processing_failed' });
    this.emit({ type: 'error', message: 'gateway_message_processing_failed: playback admission rejected' });
  }

  private markConnectionRetired(ws: WebSocket, generation: number): boolean {
    if (!this.isCurrentConnection(ws, generation)) return false;
    const failed = this.failedGatewayConnections ??= new WeakSet<WebSocket>();
    if (failed.has(ws)) return false;
    failed.add(ws);
    const epochs = this.gatewayMessageEpochs ??= new WeakMap<WebSocket, number>();
    epochs.set(ws, (epochs.get(ws) ?? 0) + 1);
    return true;
  }

  private retireGatewayConnection(
    ws: WebSocket,
    generation: number,
    closeCode: number,
    reason: string,
    profileSelection: 'reject' | 'retain' = 'reject',
  ) {
    if (!this.markConnectionRetired(ws, generation)) return false;
    if (profileSelection === 'reject') this.rejectPendingProfileSelection();
    this.clearAdmittedSessionState();
    this.settleBoundUptimeBeforeReconnect();
    const retiredGeneration = ++this.connectionGeneration;
    this.ws = undefined;
    this.clearTransportTimersAndPending();
    this.trace('gateway_connection_retired', { code: closeCode, reason });
    detachGatewaySocket(ws);
    try {
      ws.close(closeCode, reason);
    } catch {
      // REASON: generation retirement remains authoritative if browser close throws.
    }
    if (!this.disposed && this.connectionGeneration === retiredGeneration) {
      this.scheduleReconnect();
      this.emit({ type: 'disconnected' });
    }
    return true;
  }

  private noteFrameReceived(ws: WebSocket, generation: number) {
    this.lastFrameAt = Date.now();
    if (this.probeSentAt === 0) return;
    this.probeSentAt = 0;
    if (this.handshakeStage === 'accepted') this.armLiveness(ws, generation);
  }

  private armLiveness(ws: WebSocket, generation: number) {
    this.stopLivenessTimer();
    if (this.disposed || !this.isCurrentConnection(ws, generation) || this.handshakeStage !== 'accepted' || this.livenessProbeIdleMs <= 0) return;
    const due = this.probeSentAt !== 0 ? this.probeSentAt + this.livenessTimeoutMs : this.lastFrameAt + this.livenessProbeIdleMs;
    const timer = this.livenessTimers.set(() => {
      if (this.livenessTimer !== timer) return;
      this.livenessTimer = undefined;
      this.livenessTick(ws, generation);
    }, Math.max(0, due - Date.now()));
    this.livenessTimer = timer;
  }

  private livenessTick(ws: WebSocket, generation: number) {
    if (!this.isCurrentConnection(ws, generation) || this.handshakeStage !== 'accepted') return;
    const now = Date.now();
    if (this.probeSentAt !== 0 && now - this.probeSentAt >= this.livenessTimeoutMs) {
      this.trace('gateway_silent', { silent_ms: now - this.lastFrameAt, probe_ms: now - this.probeSentAt });
      this.retireGatewayConnection(ws, generation, CLOSE_GATEWAY_SILENT, 'gateway silent');
      return;
    }
    if (this.probeSentAt === 0 && now - this.lastFrameAt >= this.livenessProbeIdleMs && !this.sendLivenessProbe(now)) {
      this.retireGatewayConnection(ws, generation, CLOSE_GATEWAY_SILENT, 'gateway silent');
      return;
    }
    this.armLiveness(ws, generation);
  }

  private probeLiveness(trigger: 'resume') {
    const ws = this.ws;
    if (!ws || this.handshakeStage !== 'accepted' || this.livenessProbeIdleMs <= 0 || this.probeSentAt !== 0) return;
    const now = Date.now();
    this.trace('gateway_probe', { trigger, silent_ms: now - this.lastFrameAt });
    if (!this.sendLivenessProbe(now)) {
      this.retireGatewayConnection(ws, this.connectionGeneration, CLOSE_GATEWAY_SILENT, 'gateway silent');
      return;
    }
    this.armLiveness(ws, this.connectionGeneration);
  }

  private sendLivenessProbe(now: number): boolean {
    try {
      if (this.sendControl({ type: 'get_state' })) {
        this.probeSentAt = now;
        return true;
      }
    } catch {
      // REASON: a socket that throws on send cannot answer a probe; caller retires it.
    }
    return false;
  }

  private stopLiveness() {
    this.stopLivenessTimer();
    this.probeSentAt = 0;
  }

  private stopLivenessTimer() {
    if (this.livenessTimer === undefined) return;
    this.livenessTimers.clear(this.livenessTimer);
    this.livenessTimer = undefined;
  }

  private armHelloTimeout(ws: WebSocket, generation: number) {
    this.disarmHelloTimeout();
    if (!(this.helloTimeoutMs > 0)) return;
    const openedAt = Date.now();
    const timer = this.livenessTimers.set(() => {
      if (this.helloTimer !== timer) return;
      this.helloTimer = undefined;
      if (!this.isCurrentConnection(ws, generation) || this.receivedGatewayHello || this.handshakeStage !== 'awaiting_gateway_hello') return;
      this.trace('gateway_hello_timeout', { ms: Date.now() - openedAt, timeout_ms: this.helloTimeoutMs });
      this.emit(linkFailureError('no_hello', this.url));
      this.retireGatewayConnection(ws, generation, CLOSE_HELLO_TIMEOUT, 'gateway never said hello');
    }, this.helloTimeoutMs);
    this.helloTimer = timer;
  }

  private disarmHelloTimeout() {
    if (this.helloTimer === undefined) return;
    this.livenessTimers.clear(this.helloTimer);
    this.helloTimer = undefined;
  }

  private canScheduleReconnect(): boolean {
    return !this.disposed
      && !this.ownerHold
      && this.updateHold === null
      && (this.closePolicy?.standDown ?? null) === null
      && typeof window !== 'undefined'
      && typeof window.setTimeout === 'function';
  }

  private scheduleReconnect(immediate = false) {
    if (!this.canScheduleReconnect()) return;
    clearWindowTimeoutSafe(this.reconnectTimer);
    const delayMs = immediate
      ? 0
      : Math.min(reconnectWaitMs(this.reconnectDelayMs, this.reconnectJitter), MAX_TIMER_DELAY_MS);
    const timer = window.setTimeout(() => {
      if (this.reconnectTimer !== timer) return;
      this.reconnectTimer = undefined;
      this.connect();
    }, delayMs);
    this.reconnectTimer = timer;
    if (!immediate) {
      this.reconnectDelayMs = Math.min(this.reconnectDelayMs * 2, this.reconnectMaxDelayMs);
    }
    const attempt = (this.reconnectAttempt ?? 0) + 1;
    this.reconnectAttempt = attempt;
    this.emit({ type: 'reconnecting', attempt, delayMs });
  }

  private checkHandshakeStepArrival(ws: WebSocket, generation: number, type: unknown): boolean {
    if (type === 'hello') {
      if (this.receivedGatewayHello || this.handshakeStage !== 'awaiting_gateway_hello') {
        this.retireGatewayConnection(ws, generation, CLOSE_PROTOCOL_ERROR, 'incompatible gateway hello');
        return false;
      }
      this.receivedGatewayHello = true;
      this.disarmHelloTimeout();
    } else if (type === 'capabilities_accepted') {
      if (this.receivedOwnerReceipt || this.handshakeStage !== 'awaiting_capabilities') {
        this.retireGatewayConnection(ws, generation, CLOSE_PROTOCOL_ERROR, 'incompatible capability receipt');
        return false;
      }
      this.receivedOwnerReceipt = true;
    }
    return true;
  }

  private checkHandshakeArrival(ws: WebSocket, generation: number, type: unknown): boolean {
    if (!this.checkHandshakeStepArrival(ws, generation, type)) return false;
    if (this.handshakeStage !== 'accepted' && (typeof type !== 'string' || !PRE_ADMISSION_EVENT_TYPES.has(type))) {
      this.retireGatewayConnection(ws, generation, CLOSE_PROTOCOL_ERROR, 'event before owner admission');
      this.emit({ type: 'error', message: 'protocol_handshake_failed: event before owner admission' });
      return false;
    }
    return true;
  }

  private tryHandleImmediateAudioReset(ws: WebSocket, generation: number, parsed: object | null): Promise<void> | null {
    if (!parsed || ownProp(parsed, 'type') !== 'audio_reset') return null;
    if (!this.isCurrentConnection(ws, generation)) return Promise.resolve();
    if (this.handshakeStage === 'accepted') {
      const epochs = this.gatewayMessageEpochs ??= new WeakMap<WebSocket, number>();
      epochs.set(ws, (epochs.get(ws) ?? 0) + 1);
    }
    this.pendingAudioChunks = [];
    this.clearReplyResume();
    this.clearTransientEchoAndVadState();
    const reason = ownProp(parsed, 'reason');
    return this.emitAndWait({ type: 'audio_reset', reason: typeof reason === 'string' ? sanitizeDiagnosticString(reason) : null });
  }

  private handleMessage(ws: WebSocket, generation: number, e: MessageEvent) {
    if (!this.isCurrentConnection(ws, generation) || this.failedGatewayConnections?.has(ws)) return Promise.resolve();
    if (retainedGatewayMessageBytes(e) > this.maxPendingGatewayMessageBytes) {
      this.retireGatewayConnection(ws, generation, CLOSE_MESSAGE_QUEUE_FULL, 'gateway message queue full');
      return Promise.resolve();
    }
    const parsed = parseJsonObjectFrame(e.data);
    const type = parsed ? ownProp(parsed, 'type') : undefined;
    if (!this.checkHandshakeArrival(ws, generation, type)) return Promise.resolve();
    const audioReset = this.tryHandleImmediateAudioReset(ws, generation, parsed);
    if (audioReset) return audioReset;
    return this.enqueueGatewayMessage(ws, generation, e);
  }

  private reserveGatewayQueueSlot(ws: WebSocket, retainedBytes: number): boolean {
    const pendingCounts = this.pendingGatewayMessageCounts ??= new WeakMap<WebSocket, number>();
    const pendingBytes = this.pendingGatewayMessageBytes ??= new WeakMap<WebSocket, number>();
    const pending = pendingCounts.get(ws) ?? 0;
    const retainedTotal = pendingBytes.get(ws) ?? 0;
    if (pending >= this.maxPendingGatewayMessages || retainedBytes > this.maxPendingGatewayMessageBytes - retainedTotal) {
      return false;
    }
    pendingCounts.set(ws, pending + 1);
    pendingBytes.set(ws, retainedTotal + retainedBytes);
    return true;
  }

  private releaseGatewayQueueSlot(ws: WebSocket, retainedBytes: number) {
    const pendingCounts = this.pendingGatewayMessageCounts;
    const pendingBytes = this.pendingGatewayMessageBytes;
    if (pendingCounts) {
      const remaining = (pendingCounts.get(ws) ?? 1) - 1;
      if (remaining > 0) pendingCounts.set(ws, remaining);
      else pendingCounts.delete(ws);
    }
    if (pendingBytes) {
      const remainingBytes = (pendingBytes.get(ws) ?? retainedBytes) - retainedBytes;
      if (remainingBytes > 0) pendingBytes.set(ws, remainingBytes);
      else pendingBytes.delete(ws);
    }
  }

  private enqueueGatewayMessage(ws: WebSocket, generation: number, e: MessageEvent): Promise<void> {
    const epochs = this.gatewayMessageEpochs ??= new WeakMap<WebSocket, number>();
    const messageEpoch = epochs.get(ws) ?? 0;
    const retainedBytes = retainedGatewayMessageBytes(e);
    if (!this.reserveGatewayQueueSlot(ws, retainedBytes)) {
      this.retireGatewayConnection(ws, generation, CLOSE_MESSAGE_QUEUE_FULL, 'gateway message queue full');
      return Promise.resolve();
    }
    const queues = this.messageQueues ??= new WeakMap<WebSocket, Promise<void>>();
    const processing = (queues.get(ws) ?? Promise.resolve()).then(() => {
      if ((epochs.get(ws) ?? 0) !== messageEpoch) return;
      return this.handleMessageInOrder(ws, generation, e, messageEpoch);
    });
    const settled = processing.finally(() => this.releaseGatewayQueueSlot(ws, retainedBytes));
    queues.set(ws, settled.catch(() => {
      // REASON: queue tail absorbs rejection while the returned settled promise reports failure to onmessage.
    }));
    return settled;
  }

  private isCurrentMessageEpoch(ws: WebSocket, generation: number, messageEpoch: number): boolean {
    return this.isCurrentConnection(ws, generation) && (this.gatewayMessageEpochs?.get(ws) ?? 0) === messageEpoch;
  }

  private async readBinaryPayloadBytes(
    ws: WebSocket,
    generation: number,
    data: unknown,
    messageEpoch: number,
  ): Promise<{ stale: boolean; bytes: Uint8Array | null }> {
    if (data instanceof ArrayBuffer) return { stale: false, bytes: new Uint8Array(data) };
    if (data === null || typeof data !== 'object' || typeof Reflect.get(data, 'arrayBuffer') !== 'function') {
      return { stale: false, bytes: null };
    }
    try {
      const buf: unknown = await Reflect.apply(Reflect.get(data, 'arrayBuffer'), data, []);
      if (!this.isCurrentMessageEpoch(ws, generation, messageEpoch)) return { stale: true, bytes: null };
      return { stale: false, bytes: buf instanceof ArrayBuffer ? new Uint8Array(buf) : null };
    } catch (error) {
      if (!this.isCurrentMessageEpoch(ws, generation, messageEpoch)) return { stale: true, bytes: null };
      throw error;
    }
  }

  private async handleBinaryGatewayMessage(ws: WebSocket, generation: number, data: unknown, messageEpoch: number) {
    const read = await this.readBinaryPayloadBytes(ws, generation, data, messageEpoch);
    if (read.stale || !this.isCurrentMessageEpoch(ws, generation, messageEpoch)) return;
    if (!read.bytes) {
      this.retireGatewayConnection(ws, generation, CLOSE_PROTOCOL_ERROR, 'unreadable binary payload');
      await this.emitAndWait({ type: 'error', message: 'protocol_error: unreadable binary gateway payload' });
      return;
    }
    const metadata = this.pendingAudioChunks.shift();
    if (!metadata || read.bytes.byteLength !== metadata.byteLen) {
      this.retireGatewayConnection(ws, generation, CLOSE_PROTOCOL_ERROR, 'uncorrelated audio payload');
      await this.emitAndWait({ type: 'error', message: 'audio_chunk_mismatch: uncorrelated gateway audio payload' });
      return;
    }
    if (!this.admitReplyChunk(metadata.turnId, metadata.index)) return;
    await this.emitAndWait({
      type: 'audio_pcm',
      turnId: metadata.turnId,
      index: Number(metadata.index),
      playbackId: metadata.index,
      text: '',
      sample_rate: metadata.sampleRateHz,
      chunk: uint8ToBase64(read.bytes),
    });
  }

  private dispatchGatewayEvent(ws: WebSocket, generation: number, event: ServerEvent): Promise<void> {
    const dispatched = this.dispatchOptionalShapeEvent(event)
      ?? this.dispatchHandshakeOrSessionEvent(ws, generation, event)
      ?? this.dispatchTurnOrAudioEvent(ws, generation, event)
      ?? this.dispatchDeclaredFeatureEvent(event)
      ?? this.dispatchObserveEvent(event)
      ?? this.dispatchPassthroughStateEvent(event)
      ?? this.dispatchAuxGatewayEvent(ws, generation, event);
    return dispatched ?? Promise.resolve();
  }

  private handleMessageInOrder(
    ws: WebSocket,
    generation: number,
    e: MessageEvent,
    messageEpoch = this.gatewayMessageEpochs?.get(ws) ?? 0,
  ): Promise<void> {
    if (!this.isCurrentMessageEpoch(ws, generation, messageEpoch)) return Promise.resolve();
    if (typeof e.data !== 'string') {
      return this.handleBinaryGatewayMessage(ws, generation, e.data, messageEpoch);
    }
    let parsed: unknown;
    try {
      parsed = JSON.parse(e.data);
    } catch (err) {
      return Promise.reject(err);
    }
    if (!isPlainObject(parsed)) {
      this.retireGatewayConnection(ws, generation, CLOSE_PROTOCOL_ERROR, 'non-object gateway event');
      return this.emitAndWait({ type: 'error', message: 'protocol_error: non-object gateway event' });
    }
    if (typeof ownProp(parsed, 'type') !== 'string') return Promise.resolve();
    // SAFETY: runtime guard above confirmed parsed is a plain object with own string type and every branch validates wire fields.
    return this.dispatchGatewayEvent(ws, generation, parsed as ServerEvent);
  }

  private dispatchOptionalShapeEvent(event: ServerEvent): Promise<void> | null {
    const parsed = parseOptionalShapeEvent(event);
    return parsed ? this.emitAndWait(parsed) : null;
  }

  private handleModelsAvailableEvent(event: Extract<ServerEvent, { type: 'models_available' }>): Promise<void> {
    const current = normalizeBoundedInlineText(ownProp(event, 'current'), MAX_MODEL_CHARS, MAX_MODEL_BYTES);
    this.noteAvailableModel(current);
    const models = collectOwnBounded(
      ownProp(event, 'models'),
      MAX_INBOUND_MODELS,
      (item) => normalizeBoundedInlineText(item, MAX_MODEL_CHARS, MAX_MODEL_BYTES),
    );
    return this.emitAndWait({ type: 'models_available', models, current });
  }

  private dispatchSessionControlEvent(ws: WebSocket, generation: number, event: ServerEvent): Promise<void> | null {
    switch (event.type) {
      case 'models_available': return this.handleModelsAvailableEvent(event);
      case 'model_changed': return this.handleModelChangedEvent(ws, generation, event);
      case 'voice_profiles_available': return this.handleVoiceProfilesAvailableEvent(event);
      case 'session_ended': return this.handleSessionEndedEvent();
      case 'error': return this.handleGatewayErrorEvent(ws, generation, event);
      default: return null;
    }
  }

  private dispatchHandshakeOrSessionEvent(ws: WebSocket, generation: number, event: ServerEvent): Promise<void> | null {
    switch (event.type) {
      case 'update_needed': return this.handleUpdateNeededEvent(ws, generation, event);
      case 'hello': return this.handleGatewayHelloEvent(ws, generation, event);
      case 'capabilities_accepted': return this.handleCapabilitiesAcceptedEvent(ws, generation, event);
      case 'audio_chunk': return this.handleAudioChunkMetaEvent(ws, generation, event);
      case 'session_started': return this.handleSessionStartedEvent(ws, generation, event);
      default: return this.dispatchSessionControlEvent(ws, generation, event);
    }
  }

  private async handleUpdateNeededEvent(
    ws: WebSocket,
    generation: number,
    event: Extract<ServerEvent, { type: 'update_needed' }>,
  ) {
    const update = parseUpdateNeeded(event);
    if (this.handshakeStage !== 'awaiting_capabilities' || !update) {
      this.retireGatewayConnection(ws, generation, CLOSE_PROTOCOL_ERROR, 'unexpected update_needed');
      return;
    }
    this.updateHold = update;
    this.trace('update_needed', { side: update.side, product: update.product, version: update.version, floor: update.floor });
    this.retireGatewayConnection(ws, generation, CLOSE_NORMAL, 'update needed');
    await this.emitAndWait({ type: 'update_needed', update });
  }

  private sendHelloAndRememberVocabulary(loaded: ClientOwnerReceipt | null) {
    const helloVocabulary = this.avatarVocabulary;
    if (this.trySendControl(this.buildClientHello(loaded))) {
      this.avatarVocabularySent = helloVocabulary;
    }
  }

  private async handleGatewayHelloEvent(
    ws: WebSocket,
    generation: number,
    event: Extract<ServerEvent, { type: 'hello' }>,
  ) {
    if (
      this.handshakeStage !== 'awaiting_gateway_hello'
      || this.protocolVersion !== PROTOCOL_VERSION
      || ownProp(event, 'protocol_version') !== this.protocolVersion
      || ownProp(event, 'binary_audio') !== true
    ) {
      this.retireGatewayConnection(ws, generation, CLOSE_PROTOCOL_ERROR, 'incompatible gateway hello');
      await this.emitAndWait({ type: 'error', message: 'protocol_handshake_failed: incompatible gateway hello' });
      return;
    }
    let loaded: ClientOwnerReceipt | null;
    try {
      const value = await this.ownerStoreOperation(ws, generation, () => this.ownerStore.load(canonicalOwnerGatewayUrl(this.url)));
      if (!this.isCurrentConnection(ws, generation)) return;
      loaded = value === null ? null : validateOwnerReceipt(value);
    } catch {
      // REASON: owner store load failure holds owner admission closed without leaking error text.
      this.holdOwnerAdmission(ws, generation, 'owner_store_load_failed');
      return;
    }
    this.loadedOwner = loaded;
    this.gatewayFeatures = new Set(
      collectOwnBounded(ownProp(event, 'features'), MAX_INBOUND_HELLO_FEATURES, (name) => (typeof name === 'string' ? name : null)),
    );
    this.unofferedTraced = new Set();
    this.handshakeStage = 'awaiting_capabilities';
    this.sendHelloAndRememberVocabulary(loaded);
  }

  private buildHelloCapabilities(): Extract<ClientControl, { type: 'hello' }>['capabilities'] {
    return {
      protocol_version: this.protocolVersion,
      audio: this.textOnly ? null : {
        input_pcm: true,
        output_pcm: true,
        sample_rates_hz: this.inputSampleRatesHz,
        reference_channel: false,
        playback_ack: false,
      },
      tools: this.tools,
      avatar_actions: this.avatarActions,
      ...(this.avatarVocabulary ? { avatar_vocabulary: this.avatarVocabulary } : {}),
      ...(this.renderKinds.length > 0 ? { render_kinds: this.renderKinds } : {}),
      confirmation_actions: this.confirmationActions,
      features: this.helloFeatures(),
      kind: this.kind,
      role: this.role,
      ...(this.room ? { room: this.room } : {}),
      ...(this.dialedReach ? { reach: this.dialedReach } : {}),
      ...(this.clientVersion ? { client_version: this.clientVersion } : {}),
      ...(!this.textOnly && this.speechOffer ? { speech_offer: serializeSpeechCapabilityOffer(this.speechOffer) } : {}),
    };
  }

  private buildClientHello(loaded: ClientOwnerReceipt | null): ClientControl {
    return {
      type: 'hello',
      client: this.clientId,
      owner: loaded ? { mode: 'resume', owner_id: loaded.owner_id, resume_token: loaded.resume_token } : { mode: 'fresh' },
      debug_traces: this.debugTraces,
      capabilities: this.buildHelloCapabilities(),
    };
  }

  private validateAcceptedOwner(rawOwner: unknown): ClientOwnerReceipt | null {
    try {
      const owner = validateOwnerReceipt(rawOwner);
      if (this.loadedOwner && (
        owner.owner_id !== this.loadedOwner.owner_id
        || owner.resume_token !== this.loadedOwner.resume_token
        || owner.lease_generation <= this.loadedOwner.lease_generation
      )) return null;
      return owner;
    } catch {
      // REASON: invalid owner receipt triggers closed owner admission hold in caller.
      return null;
    }
  }

  private markCapabilitiesAccepted(ws: WebSocket, generation: number, event: Extract<ServerEvent, { type: 'capabilities_accepted' }>) {
    this.boundAtMs = Date.now();
    this.closePolicy = INITIAL_CLOSE_POLICY_STATE;
    this.heartbeatFastRetryUsed = false;
    this.resetReportDedupeCaches();
    this.startSessionPending = true;
    this.handshakeStage = 'accepted';
    this.acceptedFeatures = new Set(
      collectOwnBounded(ownProp(event, 'features'), MAX_INBOUND_HELLO_FEATURES, (name) => (typeof name === 'string' ? name : null)),
    );
    this.armLiveness(ws, generation);
  }

  private sendStartSessionControl() {
    this.startSessionPending = !this.trySendControl({
      type: 'start_session',
      interaction_mode: this.desiredInteractionMode,
      agent: this.agent,
      persona: this.persona || null,
      voice: this.voice || null,
      workspace: this.workspace(),
      loadout: this.loadout,
      model: this.model || null,
    });
  }

  private async handleCapabilitiesAcceptedEvent(
    ws: WebSocket,
    generation: number,
    event: Extract<ServerEvent, { type: 'capabilities_accepted' }>,
  ) {
    if (this.handshakeStage !== 'awaiting_capabilities' || !this.receiptMatchesAudio(event)) {
      this.retireGatewayConnection(ws, generation, CLOSE_PROTOCOL_ERROR, 'incompatible capability receipt');
      await this.emitAndWait({ type: 'error', message: 'protocol_handshake_failed: incompatible capability receipt' });
      return;
    }
    const owner = this.validateAcceptedOwner(ownProp(event, 'owner'));
    if (!owner) {
      this.holdOwnerAdmission(ws, generation, 'owner_receipt_invalid');
      return;
    }
    try {
      await this.ownerStoreOperation(ws, generation, () => this.ownerStore.save(canonicalOwnerGatewayUrl(this.url), owner));
      if (!this.isCurrentConnection(ws, generation) || this.ownerHold) return;
    } catch {
      // REASON: owner store persistence failure holds owner admission closed before accepting.
      this.holdOwnerAdmission(ws, generation, 'owner_store_save_failed');
      return;
    }
    this.markCapabilitiesAccepted(ws, generation, event);
    await this.askReplyBack(this.loadedOwner !== null);
    if (!this.isCurrentConnection(ws, generation)) return;
    this.sendStartSessionControl();
    this.flushPendingReports();
  }

  private async handleAudioChunkMetaEvent(
    ws: WebSocket,
    generation: number,
    event: Extract<ServerEvent, { type: 'audio_chunk' }>,
  ) {
    if (this.pendingAudioChunks.length > 0) {
      this.retireGatewayConnection(ws, generation, CLOSE_PROTOCOL_ERROR, 'uncorrelated audio metadata');
      await this.emitAndWait({ type: 'error', message: 'audio_chunk_mismatch: metadata arrived before prior binary payload' });
      return;
    }
    const meta = parseAudioChunkMeta(event, this.maxPendingGatewayMessageBytes);
    if (!meta) {
      this.retireGatewayConnection(ws, generation, CLOSE_PROTOCOL_ERROR, 'invalid audio metadata');
      await this.emitAndWait({ type: 'error', message: 'audio_chunk_invalid: malformed audio metadata' });
      return;
    }
    this.pendingAudioChunks.push(meta);
  }

  private applySessionStartedState(
    receipt: Readonly<InteractionModeReceipt>,
    sessionId: string,
    event: Extract<ServerEvent, { type: 'session_started' }>,
  ): { successor: boolean; model: string | null; toolsBound: number | null } {
    this.interactionModeReceipt = receipt;
    const successor = this.sessionId.length > 0;
    this.pendingAudioChunks = [];
    this.sessionId = sessionId;
    if (this.observingSessionId === this.sessionId) this.observingSessionId = null;
    const rawContinuityId = ownProp(event, 'continuity_id');
    this.continuityId = typeof rawContinuityId === 'string'
      && rawContinuityId.length <= 200
      && !hasUnsafeControlOrInvisible(rawContinuityId)
      && !hasLoneSurrogate(rawContinuityId)
      ? rawContinuityId
      : '';
    const rawToolsBound = ownProp(event, 'tools_bound');
    const toolsBound = isU32(rawToolsBound) ? rawToolsBound : null;
    this.toolsBound = toolsBound;
    const model = normalizeBoundedInlineText(ownProp(event, 'model'), MAX_MODEL_CHARS, MAX_MODEL_BYTES);
    this.noteSessionModel(model, successor);
    return { successor, model, toolsBound };
  }

  private async handleSessionStartedEvent(
    ws: WebSocket,
    generation: number,
    event: Extract<ServerEvent, { type: 'session_started' }>,
  ) {
    const rawSessionId = ownProp(event, 'session_id');
    const sessionId = isBoundedUtf8Word(rawSessionId, 128, 256) && !/\s/.test(rawSessionId) ? rawSessionId : '';
    const receipt = this.validateInteractionMode(ownProp(event, 'interaction_mode'), sessionId);
    if (!receipt) {
      this.retireGatewayConnection(ws, generation, CLOSE_PROTOCOL_ERROR, 'invalid interaction mode receipt');
      await this.emitAndWait({ type: 'error', message: 'interaction_mode_receipt_invalid: session admission rejected' });
      return;
    }
    const { successor, model, toolsBound } = this.applySessionStartedState(receipt, sessionId, event);
    if (!successor) {
      await this.emitAndWait({ type: 'ready', character: this.persona, characters: this.characters, model });
    }
    if (!this.isCurrentConnection(ws, generation) || this.interactionModeReceipt !== receipt) return;
    await this.emitAndWait({
      type: 'session',
      interactionMode: this.interactionModeReceipt,
      sessionId,
      continuityId: this.continuityId,
      sessionName: `gateway:${this.agent}:${this.persona}`,
      model,
      ...(toolsBound === null ? {} : { toolsBound }),
    });
    this.maybeFlushBrowserDictation(ws, generation, receipt);
  }

  private isMatchingActiveSession(
    ws: WebSocket,
    generation: number,
    receipt: Readonly<InteractionModeReceipt>,
    sessionId: string,
  ): boolean {
    return this.isCurrentConnection(ws, generation)
      && this.handshakeStage === 'accepted'
      && this.interactionModeReceipt === receipt
      && this.sessionId === sessionId;
  }

  private parseModelChangedPayload(event: object): { model: string; sticky: boolean } | null {
    const model = normalizeBoundedInlineText(ownProp(event, 'model'), MAX_MODEL_CHARS, MAX_MODEL_BYTES);
    const rawSticky = ownProp(event, 'sticky');
    if (!model || (rawSticky !== undefined && typeof rawSticky !== 'boolean')) return null;
    return { model, sticky: rawSticky !== false };
  }

  private async handleModelChangedEvent(
    ws: WebSocket,
    generation: number,
    event: Extract<ServerEvent, { type: 'model_changed' }>,
  ) {
    const receipt = this.interactionModeReceipt;
    const sessionId = this.sessionId;
    const parsed = this.parseModelChangedPayload(event);
    if (this.handshakeStage !== 'accepted' || !sessionId || !receipt || !parsed) return;
    const continuityId = this.continuityId;
    const toolsBound = this.toolsBound;
    const sessionName = `gateway:${this.agent}:${this.persona}`;
    this.applyModelChanged(parsed.model, parsed.sticky);
    await this.emitAndWait(parsed.sticky ? { type: 'model_changed', model: parsed.model } : { type: 'model_changed', model: parsed.model, sticky: false });
    if (!this.isMatchingActiveSession(ws, generation, receipt, sessionId)) return;
    await this.emitAndWait({
      type: 'session',
      interactionMode: receipt,
      sessionId,
      continuityId,
      sessionName,
      model: parsed.model,
      ...(toolsBound === null ? {} : { toolsBound }),
    });
  }

  private async handleVoiceProfilesAvailableEvent(
    event: Extract<ServerEvent, { type: 'voice_profiles_available' }>,
  ) {
    const rawPersona = ownProp(event, 'current_persona');
    const rawVoice = ownProp(event, 'current_voice');
    const currentPersona = isBoundedUtf8Word(rawPersona, 80, 256) && !/\s/.test(rawPersona) ? rawPersona : this.persona;
    const currentVoice = isBoundedUtf8Word(rawVoice, 80, 256) && !/\s/.test(rawVoice) ? rawVoice : this.voice;
    this.persona = currentPersona;
    this.voice = currentVoice;
    this.confirmedPersona = currentPersona;
    this.confirmedVoice = currentVoice;
    const settledProfileSelection = this.profileSelectionPending;
    this.profileSelectionPending = false;
    if (settledProfileSelection) this.emit({ type: 'pending_profile_selection', selection: null });
    await this.emitAndWait({
      type: 'voice_profiles_available',
      personas: normalizePersonas(ownProp(event, 'personas')),
      currentPersona,
      currentVoice,
      currentVoiceLabel: sanitizeInboundSingleLine(ownProp(event, 'current_voice_label'), 128, 512),
      voiceSource: sanitizeInboundSingleLine(ownProp(event, 'voice_source'), 64, 256),
      selectionLocked: ownProp(event, 'voice_selection_locked') === true,
    });
  }

  private async handleSessionEndedEvent() {
    this.sessionId = '';
    this.resetModelFailoverState();
    this.interactionModeReceipt = null;
    this.continuityId = '';
    this.toolsBound = null;
    this.pendingAudioChunks = [];
    this.resetPlaybackObservationState();
    this.clearReplyResume();
    await this.emitAndWait({ type: 'phase', phase: 'idle' });
  }

  private async handleOwnerGatewayError(ws: WebSocket, generation: number, code: string) {
    if (code === 'owner_busy' || code === 'owner_attachment_capacity') {
      this.retireGatewayConnection(ws, generation, CLOSE_PROTOCOL_ERROR, 'owner busy', 'retain');
      await this.emitAndWait({ type: 'error', message: sanitizeDiagnosticString(`${code}: retrying existing ownership`) });
      return;
    }
    if ((code === 'owner_refused' || code === 'owner_expired') && this.handshakeStage === 'awaiting_capabilities' && this.loadedOwner) {
      await this.fallBackToFreshOwner(ws, generation, code);
      return;
    }
    this.holdOwnerAdmission(ws, generation, 'owner_resume_rejected');
  }

  private validListSessionsRequestId(raw: unknown): string | null {
    return typeof raw === 'string' && LIST_SESSIONS_REQUEST_ID.test(raw) ? raw : null;
  }

  private resolveGatewayErrorRequestId(rawCode: string, event: Extract<ServerEvent, { type: 'error' }>): string | undefined {
    const valid = this.validListSessionsRequestId(ownProp(event, 'request_id'));
    if (rawCode === 'observe_unavailable' && (this.listSessionsPending?.length ?? 0) > 0) {
      return this.takeListSessionsAsker(valid) ?? undefined;
    }
    return valid ?? undefined;
  }

  private async handleGatewayErrorEvent(
    ws: WebSocket,
    generation: number,
    event: Extract<ServerEvent, { type: 'error' }>,
  ) {
    const rawCode = ownProp(event, 'code');
    const rawMessage = ownProp(event, 'message');
    if (typeof rawCode !== 'string' || rawCode.trim().length === 0 || typeof rawMessage !== 'string') return;
    if (rawCode.startsWith('owner_')) {
      await this.handleOwnerGatewayError(ws, generation, rawCode);
      return;
    }
    const rejectedProfileSelection = this.rejectPendingProfileSelection();
    const requestId = this.resolveGatewayErrorRequestId(rawCode, event);
    await this.emitAndWait({
      type: 'error',
      message: sanitizeDiagnosticString(`${rawCode}: ${rawMessage}`),
      ...(WIRE_ERROR_CODE.test(rawCode) ? { code: rawCode } : {}),
      ...(requestId !== undefined ? { requestId } : {}),
    });
    if (rejectedProfileSelection && this.isCurrentConnection(ws, generation)) this.restartSession();
  }

  private dispatchAudioStateEvent(event: ServerEvent): Promise<void> | null {
    switch (event.type) {
      case 'audio_reset': {
        this.pendingAudioChunks = [];
        this.clearReplyResume();
        this.clearTransientEchoAndVadState();
        const reason = ownProp(event, 'reason');
        return this.emitAndWait({ type: 'audio_reset', reason: typeof reason === 'string' ? sanitizeDiagnosticString(reason) : null });
      }
      case 'playback_pause': return this.handlePlaybackPause(event);
      case 'turn_audio_completed': {
        const turnId = ownProp(event, 'turn_id');
        if (typeof turnId === 'string') this.noteReplyComplete(turnId);
        return Promise.resolve();
      }
      case 'playback_resumed':
      case 'playback_resume_refused':
        return this.handlePlaybackResumeAnswer(event);
      default: return null;
    }
  }

  private dispatchTurnTextEvent(event: ServerEvent): Promise<void> | null {
    if (event.type === 'assistant_delta') {
      const turnId = ownProp(event, 'turn_id');
      const delta = sanitizeInboundText(ownProp(event, 'delta'), MAX_UTTERANCE_TEXT_BYTES);
      return isValidPlaybackId(turnId) && delta !== null
        ? this.emitAndWait({ type: 'assistant_delta', turnId, delta })
        : Promise.resolve();
    }
    if (event.type === 'turn_completed') {
      const turnId = ownProp(event, 'turn_id');
      return isValidPlaybackId(turnId)
        ? this.emitAndWait({ type: 'turn_completed', turnId })
        : Promise.resolve();
    }
    return null;
  }

  private dispatchTurnOrAudioEvent(ws: WebSocket, generation: number, event: ServerEvent): Promise<void> | null {
    switch (event.type) {
      case 'phase': return this.handlePhaseEvent(ws, generation, event);
      case 'invocation_feedback': return this.handleInvocationFeedbackEvent(event);
      case 'turn_started': return this.handleTurnStartedEvent(event);
      case 'user_transcript': return this.handleUserTranscriptEvent(event);
      default: return this.dispatchTurnTextEvent(event) ?? this.dispatchAudioStateEvent(event);
    }
  }

  private async handlePhaseEvent(
    ws: WebSocket,
    generation: number,
    event: Extract<ServerEvent, { type: 'phase' }>,
  ) {
    const phase = ownProp(event, 'phase');
    if (!isInteractionPhase(phase)) {
      this.retireGatewayConnection(ws, generation, CLOSE_PROTOCOL_ERROR, 'invalid interaction phase');
      await this.emitAndWait({ type: 'error', message: 'interaction_phase_invalid: unsupported Gateway phase' });
      return;
    }
    await this.emitAndWait({ type: 'phase', phase });
  }

  private async handleTurnStartedEvent(event: Extract<ServerEvent, { type: 'turn_started' }>) {
    const turnId = ownProp(event, 'turn_id');
    if (!isValidPlaybackId(turnId)) return;
    const rawPersona = ownProp(event, 'persona');
    const rawChar = ownProp(event, 'character');
    const persona = normalizeBoundedInlineText(rawPersona, 128, 512) ?? undefined;
    const char = rawChar === null ? null : normalizeBoundedInlineText(rawChar, 128, 512) ?? undefined;
    await this.emitAndWait({ type: 'turn_started', turnId, character: persona ?? char });
  }

  private async handleInvocationFeedbackEvent(event: Extract<ServerEvent, { type: 'invocation_feedback' }>) {
    const kind = ownProp(event, 'kind');
    if (typeof kind !== 'string' || !INVOCATION_FEEDBACK_KINDS.has(kind)) return;
    const receipt: InvocationRequestReceipt = {};
    const armedRequestId = ownProp(event, 'armed_request_id');
    const rearmGeneration = ownProp(event, 'rearm_generation');
    const terminal = ownProp(event, 'terminal');
    const rearmedRequestId = ownProp(event, 'rearmed_request_id');
    if (isValidPlaybackId(armedRequestId)) receipt.armedRequestId = armedRequestId;
    if (isU32(rearmGeneration)) receipt.rearmGeneration = rearmGeneration;
    if (typeof terminal === 'string' && INVOCATION_TERMINAL_REASONS.has(terminal)) {
      // SAFETY: INVOCATION_TERMINAL_REASONS.has(terminal) verified closed InvocationTerminalReason membership.
      receipt.terminal = terminal as InvocationTerminalReason;
    }
    if (isValidPlaybackId(rearmedRequestId)) receipt.rearmedRequestId = rearmedRequestId;
    // SAFETY: INVOCATION_FEEDBACK_KINDS.has(kind) above verified closed InvocationFeedbackKind membership.
    await this.emitAndWait({ type: 'invocation_feedback', kind: kind as InvocationFeedbackKind, ...receipt });
  }

  private resolveTranscriptSessionId(rawSessionId: unknown): string | null {
    if (rawSessionId === undefined || rawSessionId === null || rawSessionId === '') return '';
    return typeof rawSessionId === 'string' && OBSERVED_SESSION_ID.test(rawSessionId) ? rawSessionId : null;
  }

  private async handleUserTranscriptEvent(event: Extract<ServerEvent, { type: 'user_transcript' }>) {
    const text = sanitizeInboundText(ownProp(event, 'text'), MAX_UTTERANCE_TEXT_BYTES);
    const final = ownProp(event, 'final');
    const sessionId = this.resolveTranscriptSessionId(ownProp(event, 'session_id'));
    if (text === null || typeof final !== 'boolean' || sessionId === null) return;
    const rawUtteranceId = ownProp(event, 'utterance_id');
    const replaces = normalizeInboundReplaces(ownProp(event, 'replaces'));
    await this.emitAndWait({
      type: 'user_transcript',
      sessionId,
      text,
      final,
      confidence: parseUserTranscriptConfidence(ownProp(event, 'confidence')),
      ...(typeof rawUtteranceId === 'string' && UTTERANCE_ID.test(rawUtteranceId) ? { utteranceId: rawUtteranceId } : {}),
      ...(replaces ? { replaces } : {}),
    });
  }

  private emitDeclaredEvent(declared: boolean, parsed: VoiceClientEvent | null): Promise<void> {
    return declared && parsed ? this.emitAndWait(parsed) : Promise.resolve();
  }

  private dispatchDeclaredFeatureEvent(event: ServerEvent): Promise<void> | null {
    const handlers: Partial<Record<ServerEvent['type'], () => Promise<void>>> = {
      brain_ui_request: () => this.emitDeclaredEvent(true, brainUiEvent(event)),
      brain_ui_answered: () => this.emitDeclaredEvent(true, brainUiEvent(event)),
      direct_verbs: () => this.emitDeclaredEvent(this.features.directVerbs, directVerbsEvent(event)),
      orb_style: () => this.emitDeclaredEvent(this.features.orbStyle, orbStyleEvent(event)),
      announce_cue: () => this.emitDeclaredEvent(this.features.announceCue, announceCueEvent(event)),
      web_push_key: () => this.emitDeclaredEvent(this.features.webPush, webPushKeyEvent(event)),
      laughter: () => this.emitDeclaredEvent(this.features.laughter, laughterCueEvent(event)),
      panel_control: () => this.emitDeclaredEvent(this.features.panelControl, panelControlEvent(event)),
      brain_context: () => this.emitDeclaredEvent(this.features.brainContext, brainContextEvent(event)),
    };
    const handler = ownProp(handlers, event.type);
    return typeof handler === 'function' ? handler() : null;
  }

  private dispatchObserveEvent(event: ServerEvent): Promise<void> | null {
    if (event.type === 'observe_started' || event.type === 'observe_ended') {
      return this.handleObserveLifecycleEvent(event);
    }
    if (event.type === 'observe_lagged') {
      const sessionId = ownProp(event, 'session_id');
      const skipped = ownProp(event, 'skipped');
      return this.isObservedSession(sessionId) && isU32(skipped)
        ? this.emitAndWait({ type: 'observe_lagged', sessionId, skipped })
        : Promise.resolve();
    }
    if (event.type === 'live_sessions') return this.handleLiveSessionsEvent(event);
    if (event.type === 'observed') return this.handleObservedWrapperEvent(event);
    return null;
  }

  private async handleLiveSessionsEvent(event: Extract<ServerEvent, { type: 'live_sessions' }>) {
    const rawRequestId = ownProp(event, 'request_id');
    const echoed = typeof rawRequestId === 'string' && LIST_SESSIONS_REQUEST_ID.test(rawRequestId)
      ? rawRequestId
      : null;
    await this.emitAndWait({ ...liveSessionsEvent(event), requestId: this.takeListSessionsAsker(echoed) });
  }

  private async handleObserveLifecycleEvent(
    event: Extract<ServerEvent, { type: 'observe_started' | 'observe_ended' }>,
  ) {
    const sessionId = ownProp(event, 'session_id');
    if (typeof sessionId !== 'string' || !OBSERVED_SESSION_ID.test(sessionId) || sessionId === this.sessionId) return;
    if (event.type === 'observe_started') {
      this.observingSessionId = sessionId;
      await this.emitAndWait({ type: 'observe_started', sessionId });
    } else if (this.observingSessionId === sessionId) {
      const reason = ownProp(event, 'reason');
      if (typeof reason !== 'string') return;
      this.observingSessionId = null;
      await this.emitAndWait({ type: 'observe_ended', sessionId, reason: sanitizeInboundReason(reason) });
    }
  }

  private async handleObservedWrapperEvent(event: Extract<ServerEvent, { type: 'observed' }>) {
    const sessionId = ownProp(event, 'session_id');
    if (!this.isObservedSession(sessionId)) return;
    const inner = observedCoreEvent(ownProp(event, 'event'));
    if (inner?.type === 'user_transcript' && inner.sessionId !== sessionId) return;
    if (inner) await this.emitAndWait({ type: 'observed', sessionId, event: inner });
  }

  private dispatchPassthroughStateEvent(event: ServerEvent): Promise<void> | null {
    const trace = (name: string) => this.trace(name);
    const core = passthroughCoreStateEvent(event);
    const mapped = core !== undefined ? core : passthroughCardStateEvent(event, trace);
    if (mapped === undefined) return null;
    return mapped ? this.emitAndWait(mapped) : Promise.resolve();
  }

  private dispatchToolOrRenderEvent(event: ServerEvent): Promise<void> | null {
    switch (event.type) {
      case 'render': return this.handleRenderEvent(event);
      case 'reading_progress': return this.handleReadingProgressEvent(event);
      case 'tool_receipt': return this.handleToolReceiptEvent(event);
      case 'frontend_tools_negotiated': {
        const tools = collectOwnBounded(ownProp(event, 'tools'), MAX_INBOUND_HELLO_FEATURES, (t) => (typeof t === 'string' ? t : null));
        this.trace('frontend_tools_negotiated', { tools });
        return Promise.resolve();
      }
      case 'frontend_tool_call': {
        const name = ownProp(event, 'name');
        if (!isBoundedUtf8Word(name, MAX_TOOL_NAME_CHARS, MAX_TOOL_NAME_BYTES) || /\s/.test(name)) return Promise.resolve();
        this.trySendControl({
          type: 'frontend_tool_result',
          call_id: `${name}-${Date.now()}`,
          result: { ok: false, error: this.unimplementedToolMessage },
        });
        return Promise.resolve();
      }
      default: return null;
    }
  }

  private dispatchAuxGatewayEvent(ws: WebSocket, generation: number, event: ServerEvent): Promise<void> | null {
    switch (event.type) {
      case 'background_work_settled': return this.handleBackgroundWorkSettledEvent(ws, generation, event);
      case 'herdr_agent_lifecycle':
      case 'herdr_semantic_wait_settled':
      case 'herdr_pane_focus_confirmation_requested':
      case 'herdr_command_confirmation_requested':
        return this.handleHerdrEvent(ws, generation, event);
      case 'avatar_action': return this.handleAvatarActionEvent(event);
      case 'avatar_forwarded': return this.handleAvatarForwardedEvent(event);
      default: return this.dispatchToolOrRenderEvent(event);
    }
  }

  private sendBackgroundWorkAck(ws: WebSocket, eventId: string) {
    if (typeof ws.readyState === 'number' && ws.readyState !== WebSocket.OPEN) return;
    ws.send(JSON.stringify({ type: 'background_work_settled_ack', event_id: eventId } satisfies ClientControl));
  }

  private async handleDuplicateBackgroundWork(
    ws: WebSocket,
    generation: number,
    eventId: string,
    previous: Readonly<{ core: string; payload: string | null }>,
    fingerprint: Readonly<{ core: string; payload: string | null }>,
  ) {
    const compatibleStrippedRetry = previous.payload !== null && fingerprint.payload === null;
    if (previous.core !== fingerprint.core || (previous.payload !== fingerprint.payload && !compatibleStrippedRetry)) {
      this.retireGatewayConnection(ws, generation, CLOSE_PROTOCOL_ERROR, 'conflicting background work event id');
      await this.emitAndWait({ type: 'error', message: 'background_work_invalid: conflicting event id' });
      return;
    }
    this.sendBackgroundWorkAck(ws, eventId);
  }

  private recordBackgroundWorkFingerprint(
    events: Map<string, Readonly<{ core: string; payload: string | null }>>,
    eventId: string,
    fingerprint: Readonly<{ core: string; payload: string | null }>,
  ) {
    events.set(eventId, fingerprint);
    const order = this.backgroundWorkEventOrder ??= [];
    order.push(eventId);
    if (order.length > MAX_BACKGROUND_WORK_EVENT_IDS) {
      const oldest = order.shift();
      if (oldest !== undefined) events.delete(oldest);
    }
  }

  private async handleBackgroundWorkSettledEvent(
    ws: WebSocket,
    generation: number,
    event: Extract<ServerEvent, { type: 'background_work_settled' }>,
  ) {
    const settlement = backgroundWorkSettledEvent(event);
    if (!settlement) {
      this.retireGatewayConnection(ws, generation, CLOSE_PROTOCOL_ERROR, 'invalid background work settlement');
      await this.emitAndWait({ type: 'error', message: 'background_work_invalid: invalid settlement' });
      return;
    }
    const fingerprint = Object.freeze({
      core: JSON.stringify([settlement.workId, settlement.continuityId, settlement.state, settlement.generation, settlement.settledAtMs]),
      payload: settlement.payloadRetained ? JSON.stringify([settlement.result ?? null, settlement.failure ?? null]) : null,
    });
    const events = this.backgroundWorkEvents ??= new Map<string, Readonly<{ core: string; payload: string | null }>>();
    const previous = events.get(settlement.eventId);
    if (previous !== undefined) {
      await this.handleDuplicateBackgroundWork(ws, generation, settlement.eventId, previous, fingerprint);
      return;
    }
    this.recordBackgroundWorkFingerprint(events, settlement.eventId, fingerprint);
    await this.emitAndWait(settlement);
    if (this.isCurrentConnection(ws, generation)) this.sendBackgroundWorkAck(ws, settlement.eventId);
  }

  private async handleHerdrEvent(
    ws: WebSocket,
    generation: number,
    event: Extract<
      ServerEvent,
      {
        type:
          | 'herdr_agent_lifecycle'
          | 'herdr_semantic_wait_settled'
          | 'herdr_pane_focus_confirmation_requested'
          | 'herdr_command_confirmation_requested';
      }
    >,
  ) {
    if (event.type === 'herdr_agent_lifecycle') {
      if (!isValidHerdrLifecycle(event)) {
        this.retireGatewayConnection(ws, generation, CLOSE_PROTOCOL_ERROR, 'invalid Herdr lifecycle status');
        await this.emitAndWait({ type: 'error', message: 'herdr_lifecycle_invalid: unknown status' });
        return;
      }
      // SAFETY: isValidHerdrLifecycle above verified event.status is a member of the closed status union.
      await this.emitAndWait({
        type: 'herdr_agent_lifecycle',
        continuityId: event.continuity_id,
        target: event.target,
        paneId: event.pane_id,
        status: event.status as 'idle' | 'working' | 'blocked' | 'done' | 'unknown',
        observerGeneration: event.observer_generation,
        observedAtMs: event.observed_at_ms,
        fresh: event.fresh,
        terminal: event.terminal,
      });
      return;
    }
    if (event.type === 'herdr_semantic_wait_settled') {
      if (!isValidHerdrWaitSettlement(event)) {
        this.retireGatewayConnection(ws, generation, CLOSE_PROTOCOL_ERROR, 'invalid Herdr wait settlement');
        await this.emitAndWait({ type: 'error', message: 'herdr_wait_invalid: invalid settlement' });
        return;
      }
      // SAFETY: isValidHerdrWaitSettlement above verified event.outcome and optional event.agent_status are valid union values.
      await this.emitAndWait({
        type: 'herdr_semantic_wait_settled',
        waitId: event.wait_id,
        continuityId: event.continuity_id,
        target: event.target,
        paneId: event.pane_id,
        observerGeneration: event.observer_generation,
        outcome: event.outcome as 'matched' | 'timed_out' | 'cancelled' | 'unavailable' | 'stale_generation',
        ...(event.agent_status ? { agentStatus: event.agent_status as 'idle' | 'working' | 'blocked' | 'done' | 'unknown' } : {}),
      });
      return;
    }
    if (event.type === 'herdr_pane_focus_confirmation_requested') {
      const challenge = parseHerdrPaneFocusChallenge(event, this.sessionId);
      if (challenge) await this.emitAndWait({ type: 'herdr_pane_focus_confirmation_requested', challenge });
      else this.trace('herdr_pane_focus_confirmation_rejected', { reason: 'invalid_or_stale_challenge' });
      return;
    }
    const challenge = parseHerdrCommandChallenge(event, this.sessionId);
    if (challenge) await this.emitAndWait({ type: 'herdr_command_confirmation_requested', challenge });
    else this.trace('herdr_command_confirmation_rejected', { reason: 'invalid_or_stale_challenge' });
  }

  private async handleAvatarForwardedEvent(event: Extract<ServerEvent, { type: 'avatar_forwarded' }>) {
    await this.emitAndWait(avatarForwardedEvent(event));
  }

  private async handleAvatarActionEvent(event: Extract<ServerEvent, { type: 'avatar_action' }>) {
    const declared = { actions: this.avatarActions, vocabulary: this.avatarVocabulary };
    const rawAction = ownProp(event, 'action');
    const rawActionId = ownProp(event, 'action_id');
    const receipt = avatarReceipt(rawAction, declared);
    this.trace('avatar_action_received', {
      action: isPlainObject(rawAction) ? plainObjectEntries(rawAction) : null,
      receipt: { ...receipt },
    });
    const wire = avatarReceiptControl(rawActionId, receipt, declared);
    if (wire && wire.type === 'avatar_receipt' && wire.outcome === 'drawn' && !this.avatarRigPresent) {
      this.trySendControl({ ...wire, outcome: 'refused', reason: 'no_rig' });
    } else if (wire) {
      this.trySendControl(wire);
    }
    const appliedAction = receipt.outcome === 'applied' ? plainObjectEntries(rawAction) : null;
    if (appliedAction) {
      await this.emitAndWait({ type: 'avatar_action', action: appliedAction, receipt });
    }
  }

  private async handleRenderEvent(event: Extract<ServerEvent, { type: 'render' }>) {
    const render = parseRenderFrame(event);
    if (!render) {
      const rawKind = ownProp(event, 'kind');
      this.trace('render_invalid', { kind: typeof rawKind === 'string' ? rawKind.slice(0, 40) : null });
      const dropped = malformedRenderReceipt(event);
      if (dropped) this.trySendControl(dropped);
      return;
    }
    this.trace('render_received', { kind: render.kind, status: render.status, renderId: render.renderId });
    await this.emitAndWait({ type: 'render', render });
  }

  private async handleReadingProgressEvent(event: Extract<ServerEvent, { type: 'reading_progress' }>) {
    const parsed = parseReadingProgressEvent(event);
    if (!parsed) {
      const rawState = ownProp(event, 'state');
      this.trace('reading_progress_invalid', { state: typeof rawState === 'string' ? sanitizeDiagnosticString(rawState) : null });
      return;
    }
    this.trace('reading_progress', {
      state: parsed.state,
      cursor: parsed.cursor,
      segments: parsed.segments,
      words_remaining: parsed.wordsRemaining,
    });
    await this.emitAndWait(parsed);
  }

  private async handleToolReceiptEvent(event: Extract<ServerEvent, { type: 'tool_receipt' }>) {
    const parsed = parseToolReceiptEvent(event);
    if (!parsed) {
      const tool = ownProp(event, 'tool');
      this.trace('tool_receipt_invalid', { tool: typeof tool === 'string' ? sanitizeDiagnosticString(tool.slice(0, 64)) : null });
      return;
    }
    this.trace('tool_receipt', { tool: parsed.tool, ok: parsed.ok, ms: parsed.ms, code: parsed.code });
    await this.emitAndWait(parsed);
  }

  private emit(event: VoiceClientEvent) {
    // A subscriber may rebind synchronously. Only the next event sees the change.
    const recipients = [...this.handlers];
    for (const handler of recipients) {
      try {
        void Promise.resolve(handler(event)).catch(() => {
          // REASON: async subscriber failures never escape local lifecycle notifications.
        });
      } catch {
        // REASON: synchronous subscriber failures never escape local lifecycle notifications.
      }
    }
  }

  private async emitAndWait(event: VoiceClientEvent) {
    const pending = [...this.handlers].map((handler) => {
      try {
        return Promise.resolve(handler(event));
      } catch (error) {
        return Promise.reject(error);
      }
    });
    await Promise.all(pending);
  }

  private sendControl(
    control:
      | ClientControl
      | BrowserDictationControl
      | ReturnType<typeof encodeDictationHold>
      | ReturnType<typeof encodeDictationInsertRefused>
      | ReturnType<typeof encodeDictationErased>,
  ) {
    if (this.ws?.readyState !== WebSocket.OPEN) return false;
    if (control.type !== 'hello' && this.handshakeStage !== 'accepted') return false;
    if (!controlOffered(control.type, this.gatewayFeatures)) {
      if (!this.unofferedTraced.has(control.type)) {
        this.unofferedTraced.add(control.type);
        this.trace('control_not_offered', { type: control.type });
      }
      return false;
    }
    try {
      this.ws.send(JSON.stringify(control));
      return true;
    } catch {
      // REASON: a throwing socket send reports unsent so control callers never propagate transport write errors.
      return false;
    }
  }

  private canSendAuthorizedControl() {
    return this.handshakeStage === 'accepted' && this.ws?.readyState === WebSocket.OPEN;
  }

  private async fallBackToFreshOwner(ws: WebSocket, generation: number, code: string) {
    const clear = this.ownerStore.clear?.bind(this.ownerStore);
    if (!clear) {
      this.holdOwnerAdmission(ws, generation, 'owner_store_clear_unsupported');
      return;
    }
    try {
      await this.ownerStoreOperation(ws, generation, () => clear(canonicalOwnerGatewayUrl(this.url)));
      if (!this.isCurrentConnection(ws, generation) || this.ownerHold) return;
    } catch {
      // REASON: owner store clear failure holds owner admission closed without admitting fresh.
      this.holdOwnerAdmission(ws, generation, 'owner_store_clear_failed');
      return;
    }
    this.trace('owner_resume_refused_fresh_fallback', { code });
    this.retireGatewayConnection(ws, generation, CLOSE_PROTOCOL_ERROR, 'owner resume refused', 'retain');
    this.emit({ type: 'error', message: `owner_resume_refused_fresh_fallback: ${code}; admitting fresh ownership` });
  }

  private holdOwnerAdmission(ws: WebSocket, generation: number, code: string) {
    if (!this.isCurrentConnection(ws, generation)) return;
    this.ownerHold = true;
    clearWindowTimeoutSafe(this.reconnectTimer);
    this.reconnectTimer = undefined;
    this.retireGatewayConnection(ws, generation, CLOSE_PROTOCOL_ERROR, 'owner admission held');
    this.emit({ type: 'error', message: `${code}: owner admission held; stored credentials retained` });
  }

  private holdCurrentOwnerAdmission(code: string) {
    const alreadyHeld = this.ownerHold;
    this.ownerHold = true;
    if (this.ws) {
      this.holdOwnerAdmission(this.ws, this.connectionGeneration, code);
      return;
    }
    const race = this.routeRace ?? [];
    this.routeRace = undefined;
    clearWindowTimeoutSafe(this.reconnectTimer);
    this.reconnectTimer = undefined;
    this.disarmHelloTimeout();
    if (race.length > 0) {
      this.connectionGeneration += 1;
      closeRaceSockets(race, CLOSE_PROTOCOL_ERROR, 'owner admission held');
      this.rejectPendingProfileSelection();
      this.resetSessionState();
      this.emit({ type: 'error', message: `${code}: owner admission held; stored credentials retained` });
      this.emit({ type: 'disconnected' });
      return;
    }
    this.rejectPendingProfileSelection();
    if (!alreadyHeld && !this.disposed) {
      this.emit({ type: 'error', message: `${code}: owner admission held; stored credentials retained` });
    }
  }

  private resetModelFailoverState() {
    if (this.pinBeforeSuccessor?.successor && this.model === this.pinBeforeSuccessor.model) {
      this.model = this.pinBeforeSuccessor.prior;
    }
    this.pinBeforeSuccessor = null;
    this.unpinnedModel = null;
  }

  private noteSessionModel(model: string | null, successor: boolean) {
    this.pinBeforeSuccessor = null;
    if (!model || model === this.unpinnedModel) return;
    if (model !== this.model) {
      this.pinBeforeSuccessor = { prior: this.model, model, successor };
      this.model = model;
    }
  }

  private noteAvailableModel(current: string | null | undefined) {
    const clean = normalizeBoundedInlineText(current, MAX_MODEL_CHARS, MAX_MODEL_BYTES);
    if (!clean || clean === this.unpinnedModel) return;
    if (this.pinBeforeSuccessor && clean !== this.pinBeforeSuccessor.model) {
      this.pinBeforeSuccessor = null;
    }
    this.model = clean;
  }

  private applyModelChanged(model: string, sticky: boolean) {
    if (sticky) {
      this.model = model;
      this.unpinnedModel = null;
    } else {
      if (this.pinBeforeSuccessor?.model === model) this.model = this.pinBeforeSuccessor.prior;
      this.unpinnedModel = model === this.model ? null : model;
    }
    this.pinBeforeSuccessor = null;
  }

  private isObservedSession(sessionId: unknown): sessionId is string {
    return typeof sessionId === 'string'
      && OBSERVED_SESSION_ID.test(sessionId)
      && sessionId === this.observingSessionId
      && sessionId !== this.sessionId;
  }

  private async ownerStoreOperation<T>(ws: WebSocket, generation: number, operation: () => T | Promise<T>): Promise<T | undefined> {
    if (this.disposed) return undefined;
    if (this.ownerHold) throw new Error('owner_admission_held');
    if (this.pendingOwnerStoreOperations >= 2) {
      this.ownerHold = true;
      throw new Error('owner_store_busy');
    }
    this.pendingOwnerStoreOperations += 1;
    const pending = this.ownerStoreTail.then(() => {
      if (!this.isCurrentConnection(ws, generation) || this.ownerHold) return undefined;
      return operation();
    }).catch(() => {
      this.holdCurrentOwnerAdmission('owner_store_operation_failed');
      throw new Error('owner_store_operation_failed');
    });
    this.ownerStoreTail = pending.then(
      () => undefined,
      () => {
        // REASON: serial owner store tail absorbs rejection after ownerHold fences subsequent calls.
        return undefined;
      },
    ).finally(() => {
      this.pendingOwnerStoreOperations -= 1;
    });
    let timer: ReturnType<typeof globalThis.setTimeout> | undefined;
    let cancelTimer: (() => void) | undefined;
    try {
      return await Promise.race([pending, new Promise<undefined>((resolve, reject) => {
        cancelTimer = () => {
          globalThis.clearTimeout(timer);
          timer = undefined;
          resolve(undefined);
        };
        this.ownerStoreTimerCancels.add(cancelTimer);
        timer = globalThis.setTimeout(() => {
          this.holdCurrentOwnerAdmission('owner_store_timeout');
          reject(new Error('owner_store_timeout'));
        }, 10000);
      })]);
    } finally {
      if (cancelTimer) this.ownerStoreTimerCancels.delete(cancelTimer);
      globalThis.clearTimeout(timer);
    }
  }

  private validateInteractionMode(value: unknown, sessionId: string): Readonly<InteractionModeReceipt> | null {
    if (!isPlainObject(value) || typeof sessionId !== 'string' || sessionId.length === 0) return null;
    if (!matchesInteractionModeShape(value)) return null;
    const requested = ownProp(value, 'requested');
    const source = ownProp(value, 'source');
    if (requested !== this.desiredInteractionMode || (source === 'requested') !== (requested !== null)) return null;
    if (!matchesInteractionModePrevious(value, this.interactionModeReceipt, this.sessionId === sessionId)) return null;
    // SAFETY: every InteractionModeReceipt field and exact key count were validated by matchesInteractionModeShape above.
    return Object.freeze({ ...value }) as Readonly<InteractionModeReceipt>;
  }

  workspace() {
    return this.workspaceOverride;
  }

  private rejectPendingProfileSelection() {
    if (!this.profileSelectionPending) return false;
    this.persona = this.confirmedPersona;
    this.voice = this.confirmedVoice;
    this.profileSelectionPending = false;
    this.emit({ type: 'pending_profile_selection', selection: null });
    return true;
  }

  private restartSession() {
    const ws = this.ws;
    const race = this.routeRace ?? [];
    this.routeRace = undefined;
    closeRaceSockets(race, CLOSE_NORMAL, 'session restart');
    this.clearReplyResume();
    const wasOpen = ws?.readyState === WebSocket.OPEN
      && this.handshakeStage === 'accepted'
      && !this.failedGatewayConnections?.has(ws);
    this.clearTransportTimersAndPending();
    this.observingSessionId = null;
    this.resetModelFailoverState();
    this.sessionId = '';
    this.interactionModeReceipt = null;
    this.settleBoundUptimeBeforeReconnect();
    this.connectionGeneration += 1;
    this.ws = undefined;
    if (wasOpen) {
      try {
        ws.send(JSON.stringify({ type: 'end_session' }));
      } catch {
        /* REASON: predecessor socket is already retired */
      }
    }
    detachGatewaySocket(ws);
    try {
      ws?.close(CLOSE_NORMAL, 'session restart');
    } catch {
      /* REASON: predecessor socket is already retired */
    }
    this.connect();
  }

  private isCurrentConnection(ws: WebSocket, generation: number) {
    return this.ws === ws && this.connectionGeneration === generation;
  }
}

function uint8ToBase64(bytes: Uint8Array) {
  let binary = '';
  const chunkSize = 0x8000;
  for (let i = 0; i < bytes.length; i += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunkSize));
  }
  return btoa(binary);
}
