import type {
  AvatarVocabulary,
  ClientReach,
  FrontendCapabilities,
  InteractionModeId,
  InteractionPhase,
  InvocationTerminalReason,
  JsonValue,
  ServerEvent,
} from '@voidfab/vulpine-protocol';
import type { AnnounceCueEvent } from './announceCue';
import type { SpeechCapabilityOffer, SpeechCapabilityOfferInput } from './clientSpeechSlots';
import type { LinkRefusedEvent } from './closePolicy';
import type { DictationReviewChoice, DictationSettled, DictationTidyVerdict } from './dictation';
import type { LaughterCueEvent } from './laughterCue';
import type { LinkFailureReason, ReconnectingEvent } from './linkState';
import type { AvatarForwardedEvent, LiveSessionsEvent } from './liveSessions';
import type { OrbStyleEvent } from './orbStyle';
import type { OwnerReceiptStore } from './ownerStore';
import type { PanelControlEvent } from './panelControl';
import type { AvatarReceipt } from './presentation/avatarReceipt';
import type { RenderFrame } from './presentation/renderFrame';
import type { BrainContextEvent, DirectVerbsEvent } from './sessionFacts';
import type { ClientVersion, UpdateNeededEvent } from './versionFloor';
import type { PlaybackResumeEvent, WebPushKeyEvent } from './webPush';

export type JsonRecord = Record<string, JsonValue | undefined>;

export type CaptureSend = 'sent' | 'not_offered' | 'not_connected' | 'refused';

export type VoicePhase = InteractionPhase | 'connecting' | 'error';

export type InvocationFeedbackKind =
  | 'armed'
  | 'acknowledged'
  | 'cancelled'
  | 'dropped_long_dump'
  | 'expired'
  | 'cleared'
  | 'refused_nearfield'
  | 'closed'
  | 'committed';

export type InvocationRequestReceipt = {
  armedRequestId?: string;
  rearmGeneration?: number;
  terminal?: InvocationTerminalReason;
  rearmedRequestId?: string;
};

export type VoiceDiagnosticValue =
  | string
  | number
  | boolean
  | null
  | undefined
  | readonly VoiceDiagnosticValue[]
  | { readonly [key: string]: VoiceDiagnosticValue };

export type VoiceDiagnosticRecord = { readonly [key: string]: VoiceDiagnosticValue };

export type VoiceDiagnosticEntry = {
  id: string;
  at: number;
  source: string;
  event: string;
  data?: VoiceDiagnosticRecord;
};

export interface ModelSelectionState {
  confirmed: string;
  pending: string;
}

export type VoiceCharacterInfo = {
  id: string;
  displayName: string;
  speakerName: string;
  frequency?: string;
  avatar?: string;
  enabled?: boolean;
};

export type VoiceProfileInfo = {
  id: string;
  label: string;
  description?: string | null;
};

export type PersonaProfileInfo = {
  id: string;
  displayName: string;
  voices: VoiceProfileInfo[];
  defaultVoice?: string | null;
};

export type HerdrPaneFocusChallenge = {
  action: 'herdr.pane.focus';
  capability: 'herdr.pane.focus';
  paneId: string;
  sessionId: string;
  nonce: string;
  expiresAtMs: number;
};

export type HerdrCommandChallenge = {
  action: 'herdr.pane.command';
  capability: 'herdr.pane.command';
  ownershipId: string;
  recipe: 'working_directory' | 'git_status_short';
  paneId: string;
  sessionId: string;
  nonce: string;
  expiresAtMs: number;
};

export type PresenceState = Omit<Extract<ServerEvent, { type: 'presence' }>, 'type'>;
export type ProcedureEvent = Omit<Extract<ServerEvent, { type: 'procedure' }>, 'type'>;
export type SessionLifecycleEvent = Omit<Extract<ServerEvent, { type: 'session_lifecycle' }>, 'type'>;
export type ReadinessEvent = Omit<Extract<ServerEvent, { type: 'readiness' }>, 'type'>;
export type SttErrorEvent = Omit<Extract<ServerEvent, { type: 'stt_error' }>, 'type'>;
export type SttRecoveredEvent = Omit<Extract<ServerEvent, { type: 'stt_recovered' }>, 'type'>;
export type SttLoadingEvent = Omit<Extract<ServerEvent, { type: 'stt_loading' }>, 'type'>;
export type SttReadyEvent = Omit<Extract<ServerEvent, { type: 'stt_ready' }>, 'type'>;
export type MoodEvent = Omit<Extract<ServerEvent, { type: 'mood' }>, 'type'>;
export type ChipEvent = Omit<Extract<ServerEvent, { type: 'chip' }>, 'type'>;
export type ChipClearedEvent = Omit<Extract<ServerEvent, { type: 'chip_cleared' }>, 'type'>;
export type SignedApprovalEvent = Omit<Extract<ServerEvent, { type: 'signed_approval' }>, 'type'>;
export type SignedRedemption = { id: string; nonce: string; exp: number; sig: string };
export type StateSnapshot = Omit<Extract<ServerEvent, { type: 'state' }>, 'type'>;
export type PendingProfileSelection = Readonly<{ persona: string; voice: string | null }>;

export type VoiceClientEvent =
  | { type: 'pending_profile_selection'; selection: PendingProfileSelection | null }
  | { type: 'ready'; character: string; characters?: VoiceCharacterInfo[]; model?: string | null }
  | { type: 'character_switched'; character: string; characters?: VoiceCharacterInfo[] }
  | { type: 'phase'; phase: VoicePhase }
  | { type: 'presence'; presence: PresenceState }
  | { type: 'procedure'; procedure: ProcedureEvent }
  | { type: 'session_lifecycle'; lifecycle: SessionLifecycleEvent }
  | { type: 'readiness'; readiness: ReadinessEvent }
  | { type: 'stt_error'; sttError: SttErrorEvent }
  | { type: 'stt_recovered'; sttRecovered: SttRecoveredEvent }
  | { type: 'stt_loading'; sttLoading: SttLoadingEvent }
  | { type: 'stt_ready'; sttReady: SttReadyEvent }
  | { type: 'mood'; mood: MoodEvent }
  | { type: 'chip'; chip: ChipEvent }
  | { type: 'chip_cleared'; cleared: ChipClearedEvent }
  | { type: 'signed_approval'; signed: SignedApprovalEvent }
  | { type: 'state'; state: StateSnapshot }
  | { type: 'render'; render: RenderFrame }
  | { type: 'avatar_action'; action: JsonRecord; receipt: AvatarReceipt }
  | {
      type: 'tool_receipt';
      requestId: string;
      tool: string;
      ok: boolean;
      ms: number;
      code?: string | null;
      message?: string | null;
      details?: unknown;
    }
  | {
      type: 'reading_progress';
      requestId?: string | null;
      active?: boolean;
      entryId: string;
      state: 'reading' | 'paused' | 'finished' | string;
      title?: string | null;
      site?: string | null;
      url?: string | null;
      cursor: number;
      segments: number;
      wordsTotal: number;
      wordsRemaining: number;
      position: string;
      segment?: string | null;
    }
  | ({ type: 'invocation_feedback'; kind: InvocationFeedbackKind } & InvocationRequestReceipt)
  | { type: 'assistant_delta'; delta: string; turnId: string }
  | {
      type: 'user_transcript';
      sessionId: string;
      text: string;
      final: boolean;
      confidence?: number | null;
      utteranceId?: string;
      replaces?: { fromLine: number; toLine: number };
    }
  | { type: 'brain_ui_request'; method: string; title: string; options: string[]; timeoutMs: number }
  | { type: 'brain_ui_answered'; method: string; outcome: string; answeredBy: string }
  | { type: 'observe_started'; sessionId: string }
  | { type: 'observed'; sessionId: string; event: ObservedCoreEvent }
  | { type: 'observe_ended'; sessionId: string; reason: string }
  | { type: 'observe_lagged'; sessionId: string; skipped: number }
  | LiveSessionsEvent
  | AvatarForwardedEvent
  | { type: 'dictation_partial'; text: string; sessionId: string | null; stableChars?: number }
  | ({ type: 'dictation_text' } & DictationSettled)
  | { type: 'dictation_tidy'; requestId: string; text: string; guard: DictationTidyVerdict; style?: string }
  | { type: 'dictation_review'; requestId: string; choice: DictationReviewChoice }
  | { type: 'erase_last_insert'; requestId: string; receiptId: string }
  | { type: 'sentence'; text: string; turnId: string }
  | { type: 'audio_chunk'; chunk: string; text: string; index: number; playbackId: string; sample_rate: number; turnId: string }
  | { type: 'audio_pcm'; chunk: string; text: string; index: number; playbackId: string; sample_rate: number; turnId: string }
  | { type: 'turn_started' | 'turn_completed'; turnId: string; character?: string | null }
  | { type: 'audio_reset'; reason?: string | null }
  | { type: 'playback_pause'; paused: boolean; reason: string; pausedMs?: number }
  | {
      type: 'session';
      interactionMode: Readonly<import('@voidfab/vulpine-protocol').InteractionModeReceipt> | null;
      sessionFile?: string;
      sessionId?: string;
      continuityId?: string;
      sessionName?: string;
      model?: string | null;
      toolsBound?: number | null;
    }
  | {
      type: 'herdr_agent_lifecycle';
      continuityId: string;
      target: string;
      paneId: string;
      status: 'idle' | 'working' | 'blocked' | 'done' | 'unknown';
      observerGeneration: number;
      observedAtMs: number;
      fresh: boolean;
      terminal: boolean;
    }
  | {
      type: 'herdr_semantic_wait_settled';
      waitId: string;
      continuityId: string;
      target: string;
      paneId: string;
      observerGeneration: number;
      outcome: 'matched' | 'timed_out' | 'cancelled' | 'unavailable' | 'stale_generation';
      agentStatus?: 'idle' | 'working' | 'blocked' | 'done' | 'unknown';
    }
  | {
      type: 'background_work_settled';
      eventId: string;
      workId: string;
      continuityId: string;
      state: 'completed' | 'cancelled' | 'failed';
      generation: number;
      settledAtMs: number;
      payloadRetained: boolean;
      result?: string;
      failure?: string;
    }
  | { type: 'models_available'; models: string[]; current?: string | null }
  | { type: 'model_changed'; model: string; sticky?: false }
  | {
      type: 'voice_profiles_available';
      personas: PersonaProfileInfo[];
      currentPersona: string;
      currentVoice: string;
      currentVoiceLabel: string;
      voiceSource: string;
      selectionLocked: boolean;
    }
  | { type: 'herdr_pane_focus_confirmation_requested'; challenge: HerdrPaneFocusChallenge }
  | { type: 'herdr_command_confirmation_requested'; challenge: HerdrCommandChallenge }
  | { type: 'disconnected' }
  | {
      type: 'error';
      message: string;
      code?: string;
      requestId?: string;
      reason?: LinkFailureReason;
    }
  | ReconnectingEvent
  | LinkRefusedEvent
  | DirectVerbsEvent
  | BrainContextEvent
  | OrbStyleEvent
  | UpdateNeededEvent
  | AnnounceCueEvent
  | LaughterCueEvent
  | PanelControlEvent
  | WebPushKeyEvent
  | PlaybackResumeEvent;

export type ObservedCoreEvent = Extract<
  VoiceClientEvent,
  {
    type:
      | 'user_transcript'
      | 'turn_started'
      | 'turn_completed'
      | 'assistant_delta'
      | 'brain_ui_request'
      | 'brain_ui_answered'
      | 'presence'
      | 'render'
      | 'background_work_settled';
  }
>;

export type HelloWords = {
  features: string[];
  render_kinds: string[];
  room: string | null;
  client_version: ClientVersion | null;
  confirmation_actions: string[];
  reach: { url: string; reach: ClientReach }[];
};

export type LivenessTimers = {
  set: (callback: () => void, delayMs: number) => unknown;
  clear: (handle: unknown) => void;
};

export type VoiceGatewayClientOptions = {
  ownerStore?: OwnerReceiptStore;
  interactionMode?: InteractionModeId;
  url?: string;
  routes?: string[];
  routeReach?: (url: string) => unknown;
  clientId: string;
  agent: string;
  workspaceOverride?: string;
  loadout?: string;
  persona?: string;
  kind?: FrontendCapabilities['kind'];
  role?: FrontendCapabilities['role'];
  audio?: null;
  room?: string;
  voice?: string;
  model?: string;
  characters?: VoiceCharacterInfo[];
  agentWorkspaceIds?: Set<string> | string[];
  debugTraces?: boolean;
  protocolVersion?: number;
  inputSampleRatesHz?: number[];
  tools?: string[];
  avatarActions?: string[];
  avatarVocabulary?: AvatarVocabulary;
  renderKinds?: string[];
  sidecarReport?: boolean;
  mediaRouteReport?: boolean;
  deviceAudioReport?: boolean;
  screenContextReport?: boolean;
  motionPlanSwitch?: boolean;
  playbackPause?: boolean;
  directVerbs?: boolean;
  brainContext?: boolean;
  chipTap?: boolean;
  orbStyle?: boolean;
  orbStyleLabs?: boolean;
  announceCue?: boolean;
  laughter?: boolean;
  panelControl?: boolean;
  webPush?: boolean;
  resumeReplies?: boolean;
  clientSpeechSlots?: boolean;
  speechOffer?: SpeechCapabilityOfferInput | SpeechCapabilityOffer | null;
  confirmationActions?: string[];
  reconnectInitialDelayMs?: number;
  reconnectMaxDelayMs?: number;
  reconnectJitter?: () => number;
  reconnectStableUptimeMs?: number;
  refusalStandDownThreshold?: number;
  livenessProbeIdleMs?: number;
  livenessTimeoutMs?: number;
  livenessTimers?: LivenessTimers;
  unimplementedToolMessage?: string;
  bargeInMinimumLevel?: number;
  onTrace?: (event: string, data?: VoiceDiagnosticRecord) => void | Promise<void>;
  helloTimeoutMs?: number;
  clientVersion?: ClientVersion;
};
