import type { InteractionPhase } from './generated/InteractionPhase';
import type { RenderComponentKind } from './generated/RenderComponentKind';
import type { PanelBlockKind } from './generated/PanelBlockKind';

export type { AdminAnnouncementCardKind } from './generated/AdminAnnouncementCardKind';
export type { AdminAnnouncementHeld } from './generated/AdminAnnouncementHeld';
export type { InteractionPhase } from './generated/InteractionPhase';
export type { AdminApplyMode } from './generated/AdminApplyMode';
export type { AdminBrainUsage } from './generated/AdminBrainUsage';
export type { ProactiveCard } from './generated/ProactiveCard';
export type { ProactiveCardAction } from './generated/ProactiveCardAction';
export type { ProactiveCardKind } from './generated/ProactiveCardKind';
export type { ProactiveCardVerb } from './generated/ProactiveCardVerb';
export type { ProactiveCardReply } from './generated/ProactiveCardReply';
export type { CardReplyRefusal } from './generated/CardReplyRefusal';
export type { AdminComponentHealth } from './generated/AdminComponentHealth';
export type { AdminComponentKind } from './generated/AdminComponentKind';
export type { AdminComponentRequirement } from './generated/AdminComponentRequirement';
export type { AdminConfigChange } from './generated/AdminConfigChange';
export type { AdminConfigField } from './generated/AdminConfigField';
export type { AdminDecimalU64 } from './generated/AdminDecimalU64';
export type { AdminEventChannel } from './generated/AdminEventChannel';
export type { AdminEventOutcome } from './generated/AdminEventOutcome';
export type { AdminEventRecord } from './generated/AdminEventRecord';
export type { AdminEventSeverity } from './generated/AdminEventSeverity';
export type { AdminEventSnapshot } from './generated/AdminEventSnapshot';
export type { AdminFieldEditability } from './generated/AdminFieldEditability';
export type { AdminHealthSeverity } from './generated/AdminHealthSeverity';
export type { AdminHealthSnapshot } from './generated/AdminHealthSnapshot';
export type { AdminLatencyClass } from './generated/AdminLatencyClass';
export type { AdminLatencyMetric } from './generated/AdminLatencyMetric';
export type { AdminLatencyStage } from './generated/AdminLatencyStage';
export type { AdminListenerState } from './generated/AdminListenerState';
export type { AdminMutationPlan } from './generated/AdminMutationPlan';
export type { AdminObservedState } from './generated/AdminObservedState';
export type { AdminPerformanceSnapshot } from './generated/AdminPerformanceSnapshot';
export type { AdminPresenceAnchor } from './generated/AdminPresenceAnchor';
export type { ChipClearReason } from './generated/ChipClearReason';
export type { ChipKind } from './generated/ChipKind';
export type { ChipTone } from './generated/ChipTone';
export type { FrontendChip } from './generated/FrontendChip';
// a chip's tap action (`chip.action`, the `chip_tap` control).
export type { ChipAction } from './generated/ChipAction';
export type { MoodSource } from './generated/MoodSource';
export type { MoodVerdict } from './generated/MoodVerdict';
export type { ReadingAction } from './generated/ReadingAction';
export type { SatelliteInput } from './generated/SatelliteInput';
export type { SatellitePress } from './generated/SatellitePress';
export type { DictationDeliveryMode } from './generated/DictationDeliveryMode';
export type { DictationFocus } from './generated/DictationFocus';
export type { DictationHoldSource } from './generated/DictationHoldSource';
export type { DictationHoldState } from './generated/DictationHoldState';
export type { DictationReconcileKind } from './generated/DictationReconcileKind';
export type { DictationSource } from './generated/DictationSource';
export type { DictationStreamReconcile } from './generated/DictationStreamReconcile';
export type { DictationReviewChoice } from './generated/DictationReviewChoice';
export type { DictationTidyGuard } from './generated/DictationTidyGuard';
export type { InsertProof } from './generated/InsertProof';
export type { InsertRefusal } from './generated/InsertRefusal';
export type { InsertBinding } from './generated/InsertBinding';
export type { EraseOutcome } from './generated/EraseOutcome';
export type { ProcedureOutcome } from './generated/ProcedureOutcome';
export type { ProcedureWord } from './generated/ProcedureWord';
export type { AdminPresencePhase } from './generated/AdminPresencePhase';
export type { AdminPresenceRadioMode } from './generated/AdminPresenceRadioMode';
export type { AdminPresenceSnapshot } from './generated/AdminPresenceSnapshot';
export type { AdminPresenceSource } from './generated/AdminPresenceSource';
export type { AdminPresenceState } from './generated/AdminPresenceState';
export type { BrainToolOutcome } from './generated/BrainToolOutcome';
export type { PanelShape } from './generated/PanelShape';
export type { AdminRoomPresenceSource } from './generated/AdminRoomPresenceSource';
export type { AdminRoomBleFlip } from './generated/AdminRoomBleFlip';
export type { PresenceObservationSource } from './generated/PresenceObservationSource';
export type { PlaybackPauseState } from './generated/PlaybackPauseState';
export type { FollowUpEvent } from './generated/FollowUpEvent';
export type { LaughterEvent } from './generated/LaughterEvent';
export type { SttFetchingEvent } from './generated/SttFetchingEvent';
export type { FollowUpVerdict } from './generated/FollowUpVerdict';
export type { AdminPresenceTransition } from './generated/AdminPresenceTransition';
export type { AdminAnnouncement } from './generated/AdminAnnouncement';
export type { AdminAnnouncementSource } from './generated/AdminAnnouncementSource';
export type { AdminAnnouncementsSnapshot } from './generated/AdminAnnouncementsSnapshot';
export type { AdminHomeChange } from './generated/AdminHomeChange';
export type { AdminHomeSubject } from './generated/AdminHomeSubject';
export type { AdminHomeSnapshot } from './generated/AdminHomeSnapshot';
export type { AdminHomeSource } from './generated/AdminHomeSource';
export type { AdminHomeSourceHealth } from './generated/AdminHomeSourceHealth';
export type { AdminHomeCameraHealth } from './generated/AdminHomeCameraHealth';
export type { AdminCameraFrame } from './generated/AdminCameraFrame';
export type { AdminCameraChange } from './generated/AdminCameraChange';
export type { AdminCameraFramesSnapshot } from './generated/AdminCameraFramesSnapshot';
export type { AdminCameraEvent } from './generated/AdminCameraEvent';
export type { AdminCameraRefresh } from './generated/AdminCameraRefresh';
export type { AdminCameraFrameBytes } from './generated/AdminCameraFrameBytes';
export type { AdminAmbiencePlay } from './generated/AdminAmbiencePlay';
export type { AdminRoomSpeak } from './generated/AdminRoomSpeak';
export type { AdminRoomSpeaker } from './generated/AdminRoomSpeaker';
export type { AdminCameraAnnounce } from './generated/AdminCameraAnnounce';
export type { AdminCameraPtz } from './generated/AdminCameraPtz';
export type { AdminCameraPtzResult } from './generated/AdminCameraPtzResult';
export type { AdminCameraEvents } from './generated/AdminCameraEvents';
export type { AdminRoomSpeakersSnapshot } from './generated/AdminRoomSpeakersSnapshot';
export type { AdminRoomRegistry } from './generated/AdminRoomRegistry';
export type { AdminRoomRegistryChange } from './generated/AdminRoomRegistryChange';
export type { AdminSpeechRewrite } from './generated/AdminSpeechRewrite';
export type { AdminSpeechRender } from './generated/AdminSpeechRender';
export type { AdminSpeechRefusal } from './generated/AdminSpeechRefusal';
export type { AdminSpeechCounter } from './generated/AdminSpeechCounter';
export type { AdminSpeechTextSnapshot } from './generated/AdminSpeechTextSnapshot';
export type { AdminToolReceiptField } from './generated/AdminToolReceiptField';
export type { AdminToolReceipt } from './generated/AdminToolReceipt';
export type { AdminToolStats } from './generated/AdminToolStats';
export type { AdminToolReceiptsSnapshot } from './generated/AdminToolReceiptsSnapshot';
export type { AdminToolCatalogTool } from './generated/AdminToolCatalogTool';
export type { AdminToolCatalogLint } from './generated/AdminToolCatalogLint';
export type { AdminToolCatalogSnapshot } from './generated/AdminToolCatalogSnapshot';
// the usage ledger's Admin projection (AdminToolCatalogSnapshot.usage).
export type { AdminUsageSnapshot } from './generated/AdminUsageSnapshot';
export type { AdminUsageRow } from './generated/AdminUsageRow';
export type { AdminUsagePrefill } from './generated/AdminUsagePrefill';
// the Watches card (GetWatches / CancelWatch).
export type { AdminWatchesSnapshot } from './generated/AdminWatchesSnapshot';
export type { AdminWatchRow } from './generated/AdminWatchRow';
// the Sounds card (GetSounds / SaveSoundRule / DeleteSoundRule / UndoSoundAction).
export type { AdminSoundsSnapshot } from './generated/AdminSoundsSnapshot';
export type { AdminSoundRule } from './generated/AdminSoundRule';
export type { AdminSoundRuleInput } from './generated/AdminSoundRuleInput';
export type { AdminSoundAction } from './generated/AdminSoundAction';
export type { AdminSoundClass } from './generated/AdminSoundClass';
export type { AdminSoundEngine } from './generated/AdminSoundEngine';
export type { AdminSoundRoom } from './generated/AdminSoundRoom';
export type { AdminSoundScore } from './generated/AdminSoundScore';
// the Sound inbox card (SoundInbox { op } / SoundClipAudio).
export type { AdminSoundInbox } from './generated/AdminSoundInbox';
export type { AdminSoundInboxOp } from './generated/AdminSoundInboxOp';
export type { AdminSoundClip } from './generated/AdminSoundClip';
export type { AdminSoundClipAudio } from './generated/AdminSoundClipAudio';
export type { AdminSoundHead } from './generated/AdminSoundHead';
export type { AdminSoundHeadVersion } from './generated/AdminSoundHeadVersion';
export type { AdminSoundLabelCount } from './generated/AdminSoundLabelCount';
// the Recent turns card (TurnOutcomes { op }).
export type { AdminTurnOutcomes } from './generated/AdminTurnOutcomes';
export type { AdminTurnOutcome } from './generated/AdminTurnOutcome';
export type { AdminTurnOutcomesOp } from './generated/AdminTurnOutcomesOp';
// the Decision lab's probe (ProbeDecision { text }).
export type { AdminDecisionProbe } from './generated/AdminDecisionProbe';
export type { AdminDecisionProbeAnswer } from './generated/AdminDecisionProbeAnswer';
export type { AdminDecisionProbeGate } from './generated/AdminDecisionProbeGate';
export type { AdminDecisionProbeOption } from './generated/AdminDecisionProbeOption';
// gateway ops, plan then apply (GatewayOp, HardpointOp, BrainOp, SupervisionOp; Op answers).
export type { AdminOpAnswer } from './generated/AdminOpAnswer';
export type { AdminOpOutcome } from './generated/AdminOpOutcome';
export type { AdminOpRisk } from './generated/AdminOpRisk';
export type { AdminOpStage } from './generated/AdminOpStage';
export type { AdminGatewayOp } from './generated/AdminGatewayOp';
export type { AdminBrainOp } from './generated/AdminBrainOp';
export type { AdminSupervisionOp } from './generated/AdminSupervisionOp';
export type { AdminServiceOp } from './generated/AdminServiceOp';
// a satellite's Mute and Off (SatelliteOp; Op answers) and the presentation's satellites.
export type { AdminSatelliteOp } from './generated/AdminSatelliteOp';
export type { AdminSatelliteSwitch } from './generated/AdminSatelliteSwitch';
// Packs: the extension-pack messages (GetPacks / PacksOp / GetPackReceipts; Packs answers).
export type { AdminPacks } from './generated/AdminPacks';
export type { AdminPacksAnswer } from './generated/AdminPacksAnswer';
export type { AdminPacksOp } from './generated/AdminPacksOp';
export type { AdminPackAction } from './generated/AdminPackAction';
export type { AdminPackComponent } from './generated/AdminPackComponent';
export type { AdminPackHeld } from './generated/AdminPackHeld';
export type { AdminPackIndex } from './generated/AdminPackIndex';
export type { AdminPackJob } from './generated/AdminPackJob';
export type { AdminPackPlan } from './generated/AdminPackPlan';
export type { AdminPackPublisher } from './generated/AdminPackPublisher';
export type { AdminPackReceipt } from './generated/AdminPackReceipt';
export type { AdminPackReceiptStep } from './generated/AdminPackReceiptStep';
export type { AdminPackRef } from './generated/AdminPackRef';
export type { AdminPackRow } from './generated/AdminPackRow';
// the Turn budget row (AdminPerformanceSnapshot.turn_budget).
export type { AdminTurnBudget } from './generated/AdminTurnBudget';
export type { AdminTurnBudgetLeg } from './generated/AdminTurnBudgetLeg';
// the per-turn stage record and the hourly turn counts (AdminPerformanceSnapshot).
export type { AdminTurnStages } from './generated/AdminTurnStages';
export type { AdminTurnStageSpan } from './generated/AdminTurnStageSpan';
export type { AdminTurnHours } from './generated/AdminTurnHours';
// utterance.v1 (docs/contracts/utterance.v1.md) and the Admin's Utterances row.
export type { AdminUtterances } from './generated/AdminUtterances';
export type { AdminUtteranceDevice } from './generated/AdminUtteranceDevice';
export type { UtteranceRecord } from './generated/UtteranceRecord';
export type { UtteranceDevice } from './generated/UtteranceDevice';
export type { UtteranceTiming } from './generated/UtteranceTiming';
export type { UtteranceTextCounts } from './generated/UtteranceTextCounts';
export type { UtteranceLevel } from './generated/UtteranceLevel';
export type { UtteranceProsody } from './generated/UtteranceProsody';
// probe.v1 (docs/contracts/probe.v1.md), the probe record beside utterance.v1.
export type { ProbeRecord } from './generated/ProbeRecord';
export type { ProbeQuality } from './generated/ProbeQuality';
export type { ProbeFluency } from './generated/ProbeFluency';
export type { ProbeFluencySource } from './generated/ProbeFluencySource';
export type { ProbeFluencyUnit } from './generated/ProbeFluencyUnit';
export type { ProbeVoiceQuality } from './generated/ProbeVoiceQuality';
export type { ProbeVoiceClass } from './generated/ProbeVoiceClass';
export type { ProbeVoiceShares } from './generated/ProbeVoiceShares';
export type { ProbeContour } from './generated/ProbeContour';
export type { ProbeDial } from './generated/ProbeDial';
export type { ProbeDialRange } from './generated/ProbeDialRange';
export type { ProbeProjection } from './generated/ProbeProjection';
export type { ProbeProjectionStatus } from './generated/ProbeProjectionStatus';
// the Wake inbox card (WakeInbox { op } / WakeClipAudio).
export type { AdminWakeInbox } from './generated/AdminWakeInbox';
export type { AdminWakeInboxOp } from './generated/AdminWakeInboxOp';
export type { AdminWake } from './generated/AdminWake';
export type { AdminWakeHour } from './generated/AdminWakeHour';
export type { AdminWakeScoreBin } from './generated/AdminWakeScoreBin';
export type { AdminWakeClipAudio } from './generated/AdminWakeClipAudio';
// the Label queue (LabelQueue { op } / LabelClipAudio).
export type { AdminLabelContext } from './generated/AdminLabelContext';
export type { AdminArchivePullReceipt } from './generated/AdminArchivePullReceipt';
export type { AdminLabelQueue } from './generated/AdminLabelQueue';
export type { AdminLabelQueueHealth } from './generated/AdminLabelQueueHealth';
export type { AdminLabelQueueItem } from './generated/AdminLabelQueueItem';
export type { AdminLabelQueueOp } from './generated/AdminLabelQueueOp';
export type { AdminLabelSittingAge } from './generated/AdminLabelSittingAge';
export type { AdminLabelClipAudio } from './generated/AdminLabelClipAudio';
export type { AdminLabelWakeless } from './generated/AdminLabelWakeless';
// the Direct verbs card (GetDirectVerbs / DirectVerbs) and Vigil's `direct_verbs` event.
export type { AdminDirectVerbs } from './generated/AdminDirectVerbs';
export type { AdminDirectVerb } from './generated/AdminDirectVerb';
// the MCP servers card (GetMcpCatalog / McpCatalog) and `brain_vulpine_report {topic: tools}`.
export type { AdminMcpCatalog } from './generated/AdminMcpCatalog';
export type { AdminMcpServer } from './generated/AdminMcpServer';
export type { AdminMcpTool } from './generated/AdminMcpTool';
// the Hardpoints card (GetHardpoints / Hardpoints).
export type { AdminHardpoints } from './generated/AdminHardpoints';
export type { AdminHardpointSlot } from './generated/AdminHardpointSlot';
export type { AdminHardpointImplementation } from './generated/AdminHardpointImplementation';
export type { AdminHardpointBind } from './generated/AdminHardpointBind';
export type { AdminHardpointVoiceCheck } from './generated/AdminHardpointVoiceCheck';
// the Frontier agents card (GetFrontierAgents / FrontierAgentsOp / FrontierAgents).
export type { AdminFrontierAgents } from './generated/AdminFrontierAgents';
export type { AdminFrontierAgent } from './generated/AdminFrontierAgent';
export type { AdminFrontierAgentsOp } from './generated/AdminFrontierAgentsOp';
export type { AdminAttentionReason } from './generated/AdminAttentionReason';
export type { NeedsYouKind } from './generated/NeedsYouKind';
export type { NeedsYouRow } from './generated/NeedsYouRow';
// client-to-client messages.
export type { PeerAckState } from './generated/PeerAckState';
export type { PeerMessage } from './generated/PeerMessage';
export type { PeerMessageAck } from './generated/PeerMessageAck';
export type { PeerMessageBody } from './generated/PeerMessageBody';
export type { PeerMessageReceipt } from './generated/PeerMessageReceipt';
export type { PeerMessageSend } from './generated/PeerMessageSend';
export type { PeerReceiptState } from './generated/PeerReceiptState';
// the operator's message book (PeerMessages).
export type { AdminPeerBinding } from './generated/AdminPeerBinding';
export type { AdminPeerBook } from './generated/AdminPeerBook';
export type { AdminPeerGrant } from './generated/AdminPeerGrant';
export type { AdminPeerInboxMessage } from './generated/AdminPeerInboxMessage';
export type { AdminPeerMessagesOp } from './generated/AdminPeerMessagesOp';
export type { AdminPeerSeat } from './generated/AdminPeerSeat';
export type { AdminPeerVoice } from './generated/AdminPeerVoice';
export type { PeerRefusal } from './generated/PeerRefusal';
export type { AdminFrontierAsk } from './generated/AdminFrontierAsk';
export type { AdminFrontierToolCalls } from './generated/AdminFrontierToolCalls';
// the Hook consumers card (GetHookConsumers / SetHookConsumer / HookConsumers).
export type { AdminHookConsumers } from './generated/AdminHookConsumers';
export type { AdminHookConsumer } from './generated/AdminHookConsumer';
export type { AdminHookCount } from './generated/AdminHookCount';
export type { AdminHookReceipt } from './generated/AdminHookReceipt';
// the Paired devices card (Reach {op} / Reach).
export type { AdminReach } from './generated/AdminReach';
export type { AdminPairedDevice } from './generated/AdminPairedDevice';
// a nearby device's pairing request on the Reach card (Approve / Decline it).
export type { AdminPairRequest } from './generated/AdminPairRequest';
export type { AdminReachInvitation } from './generated/AdminReachInvitation';
export type { AdminReachOp } from './generated/AdminReachOp';
export type { AdminReachPresence } from './generated/AdminReachPresence';
// the Setup section (GetSetupCensus / SetupCensus) and `brain_vulpine_report
// {topic: setup | features}`.
export type { AdminSetupCensus } from './generated/AdminSetupCensus';
export type { AdminSetupConnection } from './generated/AdminSetupConnection';
export type { AdminSetupConnectionFact } from './generated/AdminSetupConnectionFact';
export type { AdminSetupRow } from './generated/AdminSetupRow';
export type { AdminDisabledSwitch } from './generated/AdminDisabledSwitch';
// a pooled pi's context and its last turn (AdminBrainPi.context).
export type { AdminBrainContext } from './generated/AdminBrainContext';
// a pooled pi's busy state and the lines heard while busy (AdminBrainPi.during_work).
export type { AdminBrainDuringWork } from './generated/AdminBrainDuringWork';
export type { AdminCatalogPackage } from './generated/AdminCatalogPackage';
export type { AdminCatalogFailure } from './generated/AdminCatalogFailure';
export type { AdminCatalogSnapshot } from './generated/AdminCatalogSnapshot';
export type { AdminCatalogBindCheck } from './generated/AdminCatalogBindCheck';
export type { AdminFetchCounters } from './generated/AdminFetchCounters';
export type { AdminReading } from './generated/AdminReading';
export type { AdminDispatchStage } from './generated/AdminDispatchStage';
export type { AdminDispatchPipeline } from './generated/AdminDispatchPipeline';
export type { AdminDispatchReport } from './generated/AdminDispatchReport';
export type { AdminDispatchSnapshot } from './generated/AdminDispatchSnapshot';
export type { AdminPipelineRow } from './generated/AdminPipelineRow';
export type { AdminPipelinesSnapshot } from './generated/AdminPipelinesSnapshot';
export type { AdminPipelineStage } from './generated/AdminPipelineStage';
export type { AdminPipelineAcceptance } from './generated/AdminPipelineAcceptance';
export type { AdminPipelineRoute } from './generated/AdminPipelineRoute';
export type { AdminStageEvent } from './generated/AdminStageEvent';
export type { AdminContractCounts } from './generated/AdminContractCounts';
export type { AdminKindSkipped } from './generated/AdminKindSkipped';
// the per-loadout tool toggles.
export type { AdminToolState } from './generated/AdminToolState';
export type { AdminToolToggle } from './generated/AdminToolToggle';
export type { AdminToolToggleLoadout } from './generated/AdminToolToggleLoadout';
export type { AdminToolTogglesSnapshot } from './generated/AdminToolTogglesSnapshot';
// vulpine's report on itself.
export type { AdminReportFact } from './generated/AdminReportFact';
export type { AdminReportTopic } from './generated/AdminReportTopic';
export type { AdminVulpineReport } from './generated/AdminVulpineReport';
export type { AdminReportNow } from './generated/AdminReportNow';
export type { AdminHomeAction } from './generated/AdminHomeAction';
export type { AdminSelectionWrite } from './generated/AdminSelectionWrite';
export type { AdminCalendar } from './generated/AdminCalendar';
export type { AdminCalendarEvent } from './generated/AdminCalendarEvent';
export type { AdminPiSpendSnapshot } from './generated/AdminPiSpendSnapshot';
export type { AdminPiSpendDay } from './generated/AdminPiSpendDay';
export type { AdminPiSpendModel } from './generated/AdminPiSpendModel';
export type { AdminPiSpendTool } from './generated/AdminPiSpendTool';
export type { AdminPiSpendSession } from './generated/AdminPiSpendSession';
export type { AdminDecisionShadowSnapshot } from './generated/AdminDecisionShadowSnapshot';
// decision.v1's question and answer (docs/contracts/decision.v1.md), for a client's typed picks.
export type { DecisionQuestion } from './generated/DecisionQuestion';
export type { DecisionQuestionType } from './generated/DecisionQuestionType';
export type { DecisionAnswerValue } from './generated/DecisionAnswerValue';
export type { AdminDecisionShadowWindow } from './generated/AdminDecisionShadowWindow';
export type { AdminDecisionShadowEntry } from './generated/AdminDecisionShadowEntry';
export type { AdminDecisionShadowAsk } from './generated/AdminDecisionShadowAsk';
export type { AdminDecisionShadowShape } from './generated/AdminDecisionShadowShape';
export type { AdminDecisionShadowPair } from './generated/AdminDecisionShadowPair';
export type { AdminDecisionShadowPick } from './generated/AdminDecisionShadowPick';
export type { AdminDecisionShadowPairEntry } from './generated/AdminDecisionShadowPairEntry';
export type { AdminDecisionShadowAgreement } from './generated/AdminDecisionShadowAgreement';
export type { AdminDictationWindow } from './generated/AdminDictationWindow';
export type { AdminAmbientNote } from './generated/AdminAmbientNote';
export type { AdminAmbientNoteCounts } from './generated/AdminAmbientNoteCounts';
export type { AdminAmbientNoteLast } from './generated/AdminAmbientNoteLast';
export type { AdminAmbientNoteSkip } from './generated/AdminAmbientNoteSkip';
export type { AdminSpeakerEnrollment } from './generated/AdminSpeakerEnrollment';
export type { AdminBrainSnapshot } from './generated/AdminBrainSnapshot';
export type { AdminBrainPi } from './generated/AdminBrainPi';
export type { AdminBrainClose } from './generated/AdminBrainClose';
export type { AdminBrainLane } from './generated/AdminBrainLane';
export type { AdminLastMinutes } from './generated/AdminLastMinutes';
export type { AdminOperatorAffect } from './generated/AdminOperatorAffect';
export type { AdminOperatorAffectReceipt } from './generated/AdminOperatorAffectReceipt';
export type { AdminOperatorFriction } from './generated/AdminOperatorFriction';
export type { AdminOperatorFrictionCue } from './generated/AdminOperatorFrictionCue';
export type { AdminEffortCounts } from './generated/AdminEffortCounts';
export type { AdminEffortHistogram } from './generated/AdminEffortHistogram';
export type { AdminDictationCount } from './generated/AdminDictationCount';
export type { AdminDictationHold } from './generated/AdminDictationHold';
export type { AdminHomeActionsSnapshot } from './generated/AdminHomeActionsSnapshot';
export type { AdminHomeRestorable } from './generated/AdminHomeRestorable';
export type { AdminFleetSnapshot } from './generated/AdminFleetSnapshot';
// the gateway host's vulpine launchd jobs (AdminFleetSnapshot.gateway_jobs).
export type { AdminFleetJob } from './generated/AdminFleetJob';
// the shadow link matrix (AdminFleetSnapshot.link_matrix).
export type { AdminLinkMatrix } from './generated/AdminLinkMatrix';
export type { AdminLinkPeer } from './generated/AdminLinkPeer';
export type { AdminLinkPath } from './generated/AdminLinkPath';
// the helper probe's answer for a severed peer (AdminLinkPeer.helper).
export type { AdminLinkHelper } from './generated/AdminLinkHelper';
// the herdr hosts census (AdminFleetSnapshot.herdr_hosts).
export type { AdminHerdrHosts } from './generated/AdminHerdrHosts';
export type { AdminHerdrHost } from './generated/AdminHerdrHost';
export type { AdminHerdrHop } from './generated/AdminHerdrHop';
// herdr-core per host and the Install herdr-core answer.
export type { AdminHerdrCoreState } from './generated/AdminHerdrCoreState';
export type { AdminHerdrCoreInstall } from './generated/AdminHerdrCoreInstall';
export type { AdminHerdrCoreInstallResult } from './generated/AdminHerdrCoreInstallResult';
export type { AdminLinkWarp } from './generated/AdminLinkWarp';
export type { AdminFleetHost } from './generated/AdminFleetHost';
export type { AdminFleetLogin } from './generated/AdminFleetLogin';
export type { AdminFleetSshSession } from './generated/AdminFleetSshSession';
export type { AdminFleetService } from './generated/AdminFleetService';
export type { AdminFleetQuota } from './generated/AdminFleetQuota';
export type { AdminDiskArchive } from './generated/AdminDiskArchive';
export type { AdminDiskGrownDir } from './generated/AdminDiskGrownDir';
export type { AdminDiskRetired } from './generated/AdminDiskRetired';
export type { AdminFleetPaneExtensions } from './generated/AdminFleetPaneExtensions';
export type { AdminFleetAgent } from './generated/AdminFleetAgent';
export type { AdminFleetCi } from './generated/AdminFleetCi';
export type { AdminFleetChange } from './generated/AdminFleetChange';
export type { AdminRollReceipts } from './generated/AdminRollReceipts';
export type { AdminRollReceipt } from './generated/AdminRollReceipt';
export type { AdminRollStep } from './generated/AdminRollStep';
export type { AdminHostRoutes } from './generated/AdminHostRoutes';
export type { AdminHostRoute } from './generated/AdminHostRoute';
export type { AdminBakeWatch } from './generated/AdminBakeWatch';
export type { AdminAwayDoctor } from './generated/AdminAwayDoctor';
export type { AgentHarness } from './generated/AgentHarness';
export type { AgentPresence } from './generated/AgentPresence';
export type { AttentionEvent } from './generated/AttentionEvent';
export type { AgentPresenceState } from './generated/AgentPresenceState';
export type { AdminFleetSessions } from './generated/AdminFleetSessions';
export type { AdminApprovalsSnapshot } from './generated/AdminApprovalsSnapshot';
export type { AdminApprovalPending } from './generated/AdminApprovalPending';
export type { AdminApprovalRecord } from './generated/AdminApprovalRecord';
export type { AdminApprovalGrant } from './generated/AdminApprovalGrant';
export type { AdminLearnedTrustRow } from './generated/AdminLearnedTrustRow';
export type { AdminStandingEntry } from './generated/AdminStandingEntry';
export type { AdminRepoPolicyRefused } from './generated/AdminRepoPolicyRefused';
export type { AdminPresentationPhase } from './generated/AdminPresentationPhase';
export type { AdminPresentationSession } from './generated/AdminPresentationSession';
export type { AdminPlainFault } from './generated/AdminPlainFault';
export type { AdminPlainFaultSeverity } from './generated/AdminPlainFaultSeverity';
export type { AdminPresentationSnapshot } from './generated/AdminPresentationSnapshot';
export type { AdminQueueEvidence } from './generated/AdminQueueEvidence';
export type { AdminReconnectEvidence } from './generated/AdminReconnectEvidence';
export type { AdminReconnectState } from './generated/AdminReconnectState';
export type { AdminRecoverability } from './generated/AdminRecoverability';
export type { AdminRequest } from './generated/AdminRequest';
export type { AdminResponse } from './generated/AdminResponse';
export type { AdminSnapshot } from './generated/AdminSnapshot';
export type { AdminSpeechOwner } from './generated/AdminSpeechOwner';
export type { AdminSttFault } from './generated/AdminSttFault';
export type { AdminSttOnFault } from './generated/AdminSttOnFault';
export type { AdminDoorRuns } from './generated/AdminDoorRuns';
export type { AdminAvatarLast } from './generated/AdminAvatarLast';
export type { AdminAvatarOutcome } from './generated/AdminAvatarOutcome';
export type { AdminAvatarRouting } from './generated/AdminAvatarRouting';
export type { AvatarRefusalReason } from './generated/AvatarRefusalReason';
export type { AvatarVocabulary } from './generated/AvatarVocabulary';
export type { AdminAvatarRig } from './generated/AdminAvatarRig';
export type { AdminGlyphFootprintReport } from './generated/AdminGlyphFootprintReport';
export type { AvatarRigDecode } from './generated/AvatarRigDecode';
export type { AdminAvatarMotionPlan } from './generated/AdminAvatarMotionPlan';
export type { AdminAvatarReceipts } from './generated/AdminAvatarReceipts';
export type { AvatarReceiptOutcome } from './generated/AvatarReceiptOutcome';
export type { AvatarReceiptReason } from './generated/AvatarReceiptReason';
export type { AvatarRigKind } from './generated/AvatarRigKind';
export type { AvatarRigMood } from './generated/AvatarRigMood';
export type { AdminRenderRouting } from './generated/AdminRenderRouting';
export type { AdminRenderReceipts } from './generated/AdminRenderReceipts';
export type { AdminRenderCallsClosed } from './generated/AdminRenderCallsClosed';
export type { AdminObserveRefusals } from './generated/AdminObserveRefusals';
export type { AdminLinkHealth } from './generated/AdminLinkHealth';
export type { ClientReach } from './generated/ClientReach';
export type { SpeechCapabilityOffer } from './generated/SpeechCapabilityOffer';
// the hello's two-sided version floors and the `update_needed` answer.
export type { ClientVersion } from './generated/ClientVersion';
export type { UpdateNeeded } from './generated/UpdateNeeded';
export type { UpdateRoute } from './generated/UpdateRoute';
export type { UpdateSide } from './generated/UpdateSide';
// a frontend's word on its audio device (the `device_audio_report` body).
export type { AdminDeviceAudio } from './generated/AdminDeviceAudio';
export type { DeviceAudioPath } from './generated/DeviceAudioPath';
export type { DeviceAudioReport } from './generated/DeviceAudioReport';
export type { DeviceClass } from './generated/DeviceClass';
export type { AdminSessionModel } from './generated/AdminSessionModel';
export type { AdminSidecarHealth } from './generated/AdminSidecarHealth';
export type { AdminSidecarState } from './generated/AdminSidecarState';
export type { AdminMediaRoute } from './generated/AdminMediaRoute';
export type { AdminMediaRouteKind } from './generated/AdminMediaRouteKind';
export type { AdminMediaRouteSelection } from './generated/AdminMediaRouteSelection';
export type { AdminMediaRouteState } from './generated/AdminMediaRouteState';
export type { AdminScreenCategory } from './generated/AdminScreenCategory';
export type { AdminMotionPlanState } from './generated/AdminMotionPlanState';
export type { AdminScreenContext } from './generated/AdminScreenContext';
// (docs/contracts/capture.v1.md): a capture on a typed turn, its echo and its Admin row.
export type { AdminCaptureLast } from './generated/AdminCaptureLast';
export type { CaptureAttachment } from './generated/CaptureAttachment';
export type { CaptureFrame } from './generated/CaptureFrame';
export type { CaptureImage } from './generated/CaptureImage';
export type { CaptureKeyframe } from './generated/CaptureKeyframe';
export type { CaptureManifest } from './generated/CaptureManifest';
export type { CaptureMark } from './generated/CaptureMark';
export type { CaptureMarkKind } from './generated/CaptureMarkKind';
export type { CaptureMode } from './generated/CaptureMode';
export type { CaptureSummary } from './generated/CaptureSummary';
export type { CaptureTarget } from './generated/CaptureTarget';
export type { CaptureTranscriber } from './generated/CaptureTranscriber';
export type { CaptureTranscriptLine } from './generated/CaptureTranscriptLine';
export type { ScreenContextFeed } from './generated/ScreenContextFeed';
export type { AdminSatellitePlayback } from './generated/AdminSatellitePlayback';
export type { ObserveCandidate } from './generated/ObserveCandidate';
export type { ChartPoint } from './generated/ChartPoint';
export type { ChartSeries } from './generated/ChartSeries';
export type { ChartSpec } from './generated/ChartSpec';
export type { RenderComponentKind } from './generated/RenderComponentKind';
export type { RenderData } from './generated/RenderData';
export type { HeatmapSpec } from './generated/HeatmapSpec';
export type { RenderReceiptOutcome } from './generated/RenderReceiptOutcome';
export type { RenderReceiptReason } from './generated/RenderReceiptReason';
export type { RenderRefusal } from './generated/RenderRefusal';
export type { RenderStatus } from './generated/RenderStatus';
export type { TableSpec } from './generated/TableSpec';
// (card.v1, docs/contracts/panel-card.v1.md): the panel card and its blocks.
export type { CardSpec } from './generated/CardSpec';
// (docs/contracts/visual.v1.md): the body of `visual.v1`.
export type { VisualSpec } from './generated/VisualSpec';
export type { FileSpec } from './generated/FileSpec';
// one file a find's chooser offers (`FileSpec.choices`).
export type { FileChoice } from './generated/FileChoice';
// (docs/contracts/page.v1.md): the body of `page.v1`, a named web page from the gateway's registry.
export type { PageSpec } from './generated/PageSpec';
export type { PanelBlock } from './generated/PanelBlock';
export type { PanelBlockKind } from './generated/PanelBlockKind';
export type { PanelValue } from './generated/PanelValue';
export type { PanelState } from './generated/PanelState';
export type { Sky } from './generated/Sky';
export type { ChartMark } from './generated/ChartMark';
export type { Better } from './generated/Better';
export type { PanelFlag } from './generated/PanelFlag';
export type { PanelHeadline } from './generated/PanelHeadline';
export type { TextBlock } from './generated/TextBlock';
export type { StatsBlock } from './generated/StatsBlock';
export type { StatTile } from './generated/StatTile';
export type { ListBlock } from './generated/ListBlock';
export type { LinkItem } from './generated/LinkItem';
export type { LinksSpec } from './generated/LinksSpec';
export type { ListRow } from './generated/ListRow';
export type { ChartBlock } from './generated/ChartBlock';
export type { PanelSeries } from './generated/PanelSeries';
export type { PanelThreshold } from './generated/PanelThreshold';
export type { PanelBand } from './generated/PanelBand';
export type { TimelineBlock } from './generated/TimelineBlock';
export type { TimelineItem } from './generated/TimelineItem';
export type { ProgressBlock } from './generated/ProgressBlock';
export type { ProgressStep } from './generated/ProgressStep';
export type { StatusBlock } from './generated/StatusBlock';
export type { StatusItem } from './generated/StatusItem';
export type { CompareBlock } from './generated/CompareBlock';
export type { CompareRow } from './generated/CompareRow';
export type { BreakdownBlock } from './generated/BreakdownBlock';
export type { BreakdownPart } from './generated/BreakdownPart';
export type { ForecastBlock } from './generated/ForecastBlock';
export type { ForecastDay } from './generated/ForecastDay';
// a curated panel template's block and its compiled drawing.
export type { TemplateBlock } from './generated/TemplateBlock';
export type { TemplateSvg } from './generated/TemplateSvg';
export type { AdminNoiseFloor } from './generated/AdminNoiseFloor';
export type { AdminOwnerReadiness } from './generated/AdminOwnerReadiness';
export type { AdminSessionReadiness } from './generated/AdminSessionReadiness';
export type { AdminTopologyEdge } from './generated/AdminTopologyEdge';
export type { AdminTransportKind } from './generated/AdminTransportKind';
export type { AdminVoiceLiveSession } from './generated/AdminVoiceLiveSession';
export type { AdminVoiceRoomEndpoint } from './generated/AdminVoiceRoomEndpoint';
export type { AdminVoiceSnapshot } from './generated/AdminVoiceSnapshot';
export type { AudioCapabilities } from './generated/AudioCapabilities';
export type { ClientControl } from './generated/ClientControl';
export type { ClientOwnerHello } from './generated/ClientOwnerHello';
export type { ClientOwnerReceipt } from './generated/ClientOwnerReceipt';
export type { FrontendCapabilities } from './generated/FrontendCapabilities';
export type { InvocationFeedbackKind } from './generated/InvocationFeedbackKind';
export type { InvocationTerminalReason } from './generated/InvocationTerminalReason';
export type { ReadinessOwner } from './generated/ReadinessOwner';
export type { ReadinessReason } from './generated/ReadinessReason';
export type { ReadinessState } from './generated/ReadinessState';
export type { SessionCloseCause } from './generated/SessionCloseCause';
export type { SessionCloseOutcome } from './generated/SessionCloseOutcome';
export type { SessionLifecycleStage } from './generated/SessionLifecycleStage';
export type { SignedApprovalState } from './generated/SignedApprovalState';
export type { PendingSignedApproval } from './generated/PendingSignedApproval';
export type { OperatorDenial } from './generated/OperatorDenial';
export type { SttErrorReason } from './generated/SttErrorReason';
export type { PersonaProfile } from './generated/PersonaProfile';
export type { PlaybackPlayoutReport } from './generated/PlaybackPlayoutReport';
export type { PlaybackOutputStall } from './generated/PlaybackOutputStall';
export type { PlaybackOutputState } from './generated/PlaybackOutputState';
export type { PlaybackStallEdge } from './generated/PlaybackStallEdge';
export type { PlaybackResidualMetrics } from './generated/PlaybackResidualMetrics';
export type { ServerEvent } from './generated/ServerEvent';
export type { VoiceProfile } from './generated/VoiceProfile';
export type { JsonValue } from './generated/serde_json/JsonValue';

export type { InteractionModeId } from './generated/InteractionModeId';
export type { InteractionModeSource } from './generated/InteractionModeSource';
export type { InteractionModeApplyClass } from './generated/InteractionModeApplyClass';
export type { InteractionModeReceipt } from './generated/InteractionModeReceipt';

// the protocol versions and the offered-controls tables, generated from libs/gateway/gateway-protocol
// (src/offered.rs) into wire.ts; never written down here.
import { ADMIN_PROTOCOL_VERSION, MIN_PROTOCOL_VERSION, OFFERED_CONTROLS, OFFERED_FIELDS, PROTOCOL_VERSION } from './wire';
export { ADMIN_PROTOCOL_VERSION, MIN_PROTOCOL_VERSION, OFFERED_CONTROLS, OFFERED_FIELDS, PROTOCOL_VERSION };

/** (render frame): one row per render component kind, in the
 * Rust registry's order (`RenderComponentKind::ALL`). The Record makes a
 * kind added to the generated union without a row here a type error. */
const RENDER_KIND_ROWS: Record<RenderComponentKind, true> = {
  'bar.v1': true,
  'sparkline.v1': true,
  'table.v1': true,
  'line.v1': true,
  'heatmap.v1': true,
  'card.v1': true,
  // (docs/contracts/visual.v1.md): a script visual.
  'visual.v1': true,
  // (docs/contracts/file.v1.md): a file the gateway shows from its own disk.
  'file.v1': true,
  // (docs/contracts/page.v1.md): a web page the gateway names from its own registry.
  'page.v1': true,
  'links.v1': true,
};
/** Every render component kind the protocol knows. */
export const RENDER_COMPONENT_KINDS = /* SAFETY: object keys come from typed record definition */ Object.keys(RENDER_KIND_ROWS) as readonly RenderComponentKind[];
export function isRenderComponentKind(value: unknown): value is RenderComponentKind {
  return typeof value === 'string' && Object.prototype.hasOwnProperty.call(RENDER_KIND_ROWS, value);
}

/** (card.v1): one row per panel block kind, in the Rust registry's order
 * (`PanelBlockKind::ALL`). A frontend lists the block kinds it draws in
 * `render_kinds` beside the frame kinds; a card's undeclared block reaches it
 * as `text.v1`. The Record makes a block kind added to the generated union
 * without a row here a type error. */
const PANEL_BLOCK_KIND_ROWS: Record<PanelBlockKind, true> = {
  'text.v1': true,
  'stats.v1': true,
  'list.v1': true,
  'chart.v1': true,
  'table.v1': true,
  'heatmap.v1': true,
  'timeline.v1': true,
  'progress.v1': true,
  'status.v1': true,
  'compare.v1': true,
  'breakdown.v1': true,
  'forecast.v1': true,
  'template.v1': true,
};
/** Every panel block kind the protocol knows. */
export const PANEL_BLOCK_KINDS = /* SAFETY: object keys come from typed record definition */ Object.keys(PANEL_BLOCK_KIND_ROWS) as readonly PanelBlockKind[];
export function isPanelBlockKind(value: unknown): value is PanelBlockKind {
  return typeof value === 'string' && Object.prototype.hasOwnProperty.call(PANEL_BLOCK_KIND_ROWS, value);
}

const INTERACTION_PHASES: Record<InteractionPhase, true> = {
  idle: true,
  listening: true,
  armed: true,
  thinking: true,
  speaking: true,
  interrupted: true,
};

/** Exact wire membership; local connection/error phases are not Gateway values. */
export function isInteractionPhase(value: unknown): value is InteractionPhase {
  return typeof value === 'string' && Object.hasOwn(INTERACTION_PHASES, value);
}

// The short names the old @voidfab/vulpine-protocol re-export carried before the fold.
export { PROTOCOL_VERSION as VERSION, MIN_PROTOCOL_VERSION as MIN_VERSION };
export {
  ADMIN_OP_COMMANDS,
  ADMIN_OP_MAX_LINES,
  ADMIN_OP_MAX_LINE_CHARS,
  ADMIN_OP_MAX_NAME,
  ADMIN_OP_OUTCOMES,
  ADMIN_OP_PLAN_TTL_MS,
  ADMIN_OP_REASONS,
  ADMIN_OP_RISKS,
  HARDPOINT_ADMISSIONS,
  HARDPOINT_AUDIT_OUTCOMES,
  HARDPOINT_BIND_STATES,
  HARDPOINT_DIGEST_MAX,
  HARDPOINT_IMPLEMENTATIONS_MAX,
  HARDPOINT_MODEL_ID_MAX,
  HARDPOINT_NAME_MAX,
  HARDPOINT_VOICES_OFFERED_MAX,
  HARDPOINT_PIN_STATUSES,
  HARDPOINT_PROVENANCES,
  HARDPOINT_QUALIFICATIONS,
  HARDPOINT_REASONS,
  HARDPOINT_SLOTS,
  HARDPOINT_SLOTS_MAX,
  HARDPOINT_SOURCES,
  HARDPOINT_TRANSITION_OUTCOMES,
  HARDPOINT_TRANSITION_PHASES,
  HARDPOINT_TRANSPORTS,
  HARDPOINT_VOICE_MATCHES,
  HARDPOINT_VOICE_UNCHECKED,
  HARDPOINT_VOICE_VERDICTS,
  isAdminDecimalU64,
  isAdminOpNameValid,
  isAdminOpPlanIdValid,
  isHardpointAuditOutcome,
  isHardpointIdValid,
  isHardpointModelIdValid,
  isHardpointNameValid,
  isHardpointPinStatus,
  isHardpointPinnedDigestValid,
  isHardpointSha256DigestValid,
  isHardpointSlot,
  isHardpointTransitionOutcome,
  isHardpointTransitionPhase,
  validateAdminHardpoints,
  validateAdminOpAnswer,
} from './hardpoints';
export type {
  HardpointAuditOutcome,
  HardpointPinStatus,
  HardpointSlotKind,
  HardpointTransitionOutcomeKind,
  HardpointTransitionPhase,
} from './hardpoints';
