import { hasUnsafeControlOrInvisible, isPlainObject, ownProp } from '#textBoundary';

export const MAX_HARDPOINT_MODEL_ID_LEN = 128;

export const HARDPOINT_SLOTS = ['stt', 'tts', 'brain', 'decision', 'wake', 'vision'] as const;
export type HardpointSlotKind = (typeof HARDPOINT_SLOTS)[number];

export const HARDPOINT_PIN_STATUSES = ['pinned', 'unpinned', 'digest_mismatch'] as const;
export type HardpointPinStatus = (typeof HARDPOINT_PIN_STATUSES)[number];

export const HARDPOINT_TRANSITION_PHASES = [
  'idle',
  'selecting_model',
  'previewing',
  'confirm_pending',
  'transitioning',
  'committed',
  'rolled_back',
  'failed',
] as const;
export type HardpointTransitionPhase = (typeof HARDPOINT_TRANSITION_PHASES)[number];

export const HARDPOINT_TRANSITION_RISKS = ['standard', 'elevated'] as const;
export type HardpointTransitionRisk = (typeof HARDPOINT_TRANSITION_RISKS)[number];

export type HardpointBadgeTone = 'idle' | 'active' | 'pending' | 'ok' | 'warn' | 'bad' | 'failed';

export type HardpointParseErrorCode =
  | 'invalid_json'
  | 'invalid_type'
  | 'unknown_slot'
  | 'invalid_enum'
  | 'missing_id'
  | 'invalid_model_id'
  | 'non_finite_number'
  | 'duplicate_model_id'
  | 'multiple_attached_models';

export class HardpointTransitionParseError extends Error {
  readonly code: HardpointParseErrorCode;
  readonly field: string;

  constructor(code: HardpointParseErrorCode, field: string, message: string) {
    super(message);
    this.name = 'HardpointTransitionParseError';
    this.code = code;
    this.field = field;
  }
}

export interface HardpointModelOption {
  readonly model_id: string;
  readonly provider: string;
  readonly runtime: string;
  readonly pinned_digest: string | null;
  readonly pin_status: HardpointPinStatus;
  readonly compatible: boolean;
  readonly incompatibility_reason: string | null;
  readonly footprint_summary: string;
  readonly latency_p90_ms: number | null;
  readonly memory_peak_mb: number | null;
  readonly is_attached: boolean;
}

export interface HardpointSlotSnapshot {
  readonly slot: HardpointSlotKind;
  readonly attached_model_id: string | null;
  readonly prior_working_model_id: string | null;
  readonly options: readonly HardpointModelOption[];
}

export type HardpointTransitionReceipt =
  | {
      readonly outcome: 'committed';
      readonly slot: HardpointSlotKind | null;
      readonly applied_model_id: string;
      readonly probe_ms: number | null;
      readonly note: string | null;
    }
  | {
      readonly outcome: 'auto_rolled_back';
      readonly slot: HardpointSlotKind | null;
      readonly reason: string;
      readonly restored_model_id: string;
    }
  | {
      readonly outcome: 'failed';
      readonly slot: HardpointSlotKind | null;
      readonly reason: string;
    };

export interface HardpointTransitionPreview {
  readonly slot: HardpointSlotKind;
  readonly current_model_id: string;
  readonly target_model_id: string;
  readonly target_provider: string;
  readonly target_runtime: string;
  readonly pin_status: HardpointPinStatus;
  readonly pinned_digest: string | null;
  readonly pin_check_passed: boolean;
  readonly risk: HardpointTransitionRisk;
  readonly confirm_phrase: string;
  readonly rollback_target_model_id: string;
  readonly requires_restart: boolean;
  readonly takes_effect: string;
  readonly warnings: readonly string[];
  readonly diff_lines: readonly string[];
}

export type HardpointTransitionErrorCode =
  | 'transition_in_progress'
  | 'slot_not_open'
  | 'invalid_model_id'
  | 'unknown_model'
  | 'same_model_no_op'
  | 'digest_mismatch'
  | 'incompatible_model'
  | 'invalid_phase'
  | 'confirm_phrase_mismatch'
  | 'no_rollback_target'
  | 'auto_rolled_back'
  | 'transition_failed';

export interface HardpointTransitionError {
  readonly code: HardpointTransitionErrorCode;
  readonly message: string;
  readonly slot?: HardpointSlotKind;
  readonly model_id?: string;
  readonly expected?: string;
}

export interface HardpointTransitionState {
  readonly slot: HardpointSlotKind | null;
  readonly phase: HardpointTransitionPhase;
  readonly attachedModelId: string | null;
  readonly priorWorkingModelId: string | null;
  readonly options: readonly HardpointModelOption[];
  readonly selectedModelId: string | null;
  readonly preview: HardpointTransitionPreview | null;
  readonly lastError: HardpointTransitionError | null;
  readonly lastNote: string | null;
  readonly lastProbeMs: number | null;
  readonly transitionCount: number;
  readonly activeTransitionSlot: HardpointSlotKind | null;
}

export type HardpointTransitionAction =
  | { readonly type: 'OPEN_SLOT'; readonly snapshot: HardpointSlotSnapshot }
  | { readonly type: 'SELECT_CANDIDATE'; readonly modelId: string }
  | { readonly type: 'PREVIEW' }
  | { readonly type: 'REQUEST_CONFIRM' }
  | { readonly type: 'CONFIRM'; readonly confirmPhrase: string; readonly inFlightSlot?: HardpointSlotKind | null }
  | {
      readonly type: 'APPLY_COMMITTED';
      readonly appliedModelId: string;
      readonly probeMs?: number | null;
      readonly note?: string | null;
      readonly slot?: HardpointSlotKind | null;
    }
  | {
      readonly type: 'APPLY_AUTO_ROLLED_BACK';
      readonly reason: string;
      readonly restoredModelId: string;
      readonly slot?: HardpointSlotKind | null;
    }
  | { readonly type: 'APPLY_FAILED'; readonly reason: string; readonly slot?: HardpointSlotKind | null }
  | { readonly type: 'REQUEST_ROLLBACK' }
  | { readonly type: 'CANCEL' };

export interface HardpointBadgeView {
  readonly label: string;
  readonly tone: HardpointBadgeTone;
}

export interface HardpointPinBadgeView extends HardpointBadgeView {
  readonly status: HardpointPinStatus;
}

export interface HardpointRiskBadgeView extends HardpointBadgeView {
  readonly risk: HardpointTransitionRisk;
}

export interface HardpointModelOptionView {
  readonly modelId: string;
  readonly provider: string;
  readonly runtime: string;
  readonly footprintSummary: string;
  readonly pinStatus: HardpointPinStatus;
  readonly selectable: boolean;
  readonly selected: boolean;
  readonly attached: boolean;
  readonly badge: HardpointBadgeView;
  readonly blockedReason: string | null;
}

export interface HardpointButtonState {
  readonly enabled: boolean;
  readonly reason: string | null;
}

export interface HardpointRollbackButtonState extends HardpointButtonState {
  readonly label: string;
  readonly targetModelId: string | null;
}

export interface HardpointTransitionButtonsView {
  readonly selectCandidate: HardpointButtonState;
  readonly preview: HardpointButtonState;
  readonly confirm: HardpointButtonState;
  readonly rollback: HardpointRollbackButtonState;
  readonly cancel: HardpointButtonState;
}

export interface HardpointTransitionView {
  readonly slot: HardpointSlotKind | null;
  readonly slotLabel: string;
  readonly takesEffect: string | null;
  readonly phase: HardpointTransitionPhase;
  readonly phaseBadge: HardpointBadgeView;
  readonly summary: string;
  readonly attachedModelId: string | null;
  readonly selectedModelId: string | null;
  readonly rollbackTargetModelId: string | null;
  readonly pinBadge: HardpointPinBadgeView | null;
  readonly riskBadge: HardpointRiskBadgeView | null;
  readonly confirmationPrompt: string | null;
  readonly confirmPhrase: string | null;
  readonly confirmInputMatches: boolean;
  readonly diffLines: readonly string[];
  readonly warnings: readonly string[];
  readonly options: readonly HardpointModelOptionView[];
  readonly buttons: HardpointTransitionButtonsView;
  readonly errorCode: HardpointTransitionErrorCode | null;
  readonly errorMessage: string | null;
  readonly note: string | null;
  readonly isLocked: boolean;
}

const SLOT_LABELS: Readonly<Record<HardpointSlotKind, string>> = {
  stt: 'Speech-to-Text',
  tts: 'Text-to-Speech',
  brain: 'Brain',
  decision: 'Decision Router',
  wake: 'Wake Detector',
  vision: 'Vision',
};

const PIN_LABELS: Readonly<Record<HardpointPinStatus, string>> = {
  pinned: 'pinned',
  unpinned: 'unpinned',
  digest_mismatch: 'digest mismatch',
};

const PHASE_BADGES: Readonly<Record<HardpointTransitionPhase, HardpointBadgeView>> = {
  idle: { label: 'idle', tone: 'idle' },
  selecting_model: { label: 'selecting model', tone: 'active' },
  previewing: { label: 'previewing', tone: 'active' },
  confirm_pending: { label: 'confirm pending', tone: 'pending' },
  transitioning: { label: 'transitioning', tone: 'pending' },
  committed: { label: 'committed', tone: 'ok' },
  rolled_back: { label: 'rolled back', tone: 'warn' },
  failed: { label: 'failed', tone: 'failed' },
};

const TAKES_EFFECT_NEXT_SESSION = 'next session; live sessions keep theirs';
const TAKES_EFFECT_RESTART = 'after the gateway restarts';

export const INITIAL_HARDPOINT_TRANSITION_STATE: HardpointTransitionState = Object.freeze({
  slot: null,
  phase: 'idle',
  attachedModelId: null,
  priorWorkingModelId: null,
  options: Object.freeze([]),
  selectedModelId: null,
  preview: null,
  lastError: null,
  lastNote: null,
  lastProbeMs: null,
  transitionCount: 0,
  activeTransitionSlot: null,
});

export function hardpointSlotLabel(slot: HardpointSlotKind): string {
  return SLOT_LABELS[slot];
}

export function hardpointSlotRequiresRestart(slot: HardpointSlotKind): boolean {
  return slot === 'decision' || slot === 'wake';
}

export function hardpointSlotTakesEffect(slot: HardpointSlotKind): string {
  return hardpointSlotRequiresRestart(slot) ? TAKES_EFFECT_RESTART : TAKES_EFFECT_NEXT_SESSION;
}

export function hardpointPinStatusLabel(status: HardpointPinStatus): string {
  return PIN_LABELS[status];
}

export function isHardpointModelSelectable(option: HardpointModelOption): boolean {
  return option.compatible && option.pin_status !== 'digest_mismatch' && !option.is_attached;
}

function validNonNegNumber(value: number | null): number | null {
  if (typeof value !== 'number') return null;
  return Number.isFinite(value) && value >= 0 ? value : null;
}

export function formatHardpointFootprint(memoryPeakMb: number | null, latencyP90Ms: number | null): string {
  const mem = validNonNegNumber(memoryPeakMb);
  const lat = validNonNegNumber(latencyP90Ms);
  if (mem !== null && lat !== null) return `${mem} MB · ${lat} ms p90`;
  if (mem !== null) return `${mem} MB`;
  if (lat !== null) return `${lat} ms p90`;
  return 'footprint unknown';
}

function isValidModelId(value: unknown): value is string {
  return (
    typeof value === 'string' &&
    value.length > 0 &&
    value.length <= MAX_HARDPOINT_MODEL_ID_LEN &&
    value.trim() === value &&
    !hasUnsafeControlOrInvisible(value)
  );
}

function parseJsonRaw(raw: string, context: string): unknown {
  try {
    return JSON.parse(raw);
  } catch (err) {
    const detail = err instanceof Error ? err.message : String(err);
    throw new HardpointTransitionParseError('invalid_json', context, `${context}: invalid JSON (${detail})`);
  }
}

function toFieldMap(raw: unknown, context: string): Map<string, unknown> {
  const value: unknown = typeof raw === 'string' ? parseJsonRaw(raw, context) : raw;
  if (!isPlainObject(value)) {
    throw new HardpointTransitionParseError('invalid_type', context, `${context}: expected object`);
  }
  return new Map<string, unknown>(Object.entries(value));
}

function parseSlotValue(raw: unknown, field: string): HardpointSlotKind {
  if (typeof raw !== 'string') {
    throw new HardpointTransitionParseError('unknown_slot', field, `${field}: expected hardpoint slot string`);
  }
  const normalized = raw.trim().toLowerCase();
  const matched = HARDPOINT_SLOTS.find((slot) => slot === normalized);
  if (!matched) {
    throw new HardpointTransitionParseError('unknown_slot', field, `${field}: unknown hardpoint slot '${raw}'`);
  }
  return matched;
}

function parsePinStatusValue(raw: unknown, field: string): HardpointPinStatus {
  if (typeof raw !== 'string') {
    throw new HardpointTransitionParseError('invalid_enum', field, `${field}: expected pin_status string`);
  }
  const matched = HARDPOINT_PIN_STATUSES.find((status) => status === raw);
  if (!matched) {
    throw new HardpointTransitionParseError('invalid_enum', field, `${field}: unknown pin_status '${raw}'`);
  }
  return matched;
}

function requireModelIdField(fields: Map<string, unknown>, field: string): string {
  const raw = fields.get(field);
  if (typeof raw !== 'string' || raw.length === 0) {
    throw new HardpointTransitionParseError('missing_id', field, `${field}: required non-empty model id`);
  }
  if (!isValidModelId(raw)) {
    throw new HardpointTransitionParseError('invalid_model_id', field, `${field}: malformed model id`);
  }
  return raw;
}

function optionalModelIdField(fields: Map<string, unknown>, field: string): string | null {
  const raw = fields.get(field);
  if (raw === undefined || raw === null) return null;
  if (typeof raw !== 'string' || !isValidModelId(raw)) {
    throw new HardpointTransitionParseError('invalid_model_id', field, `${field}: malformed model id`);
  }
  return raw;
}

function requireNonEmptyStringField(fields: Map<string, unknown>, field: string): string {
  const raw = fields.get(field);
  if (typeof raw !== 'string' || raw.trim().length === 0) {
    throw new HardpointTransitionParseError('invalid_type', field, `${field}: expected non-empty string`);
  }
  return raw.trim();
}

function optionalStringField(fields: Map<string, unknown>, field: string): string | null {
  const raw = fields.get(field);
  if (raw === undefined || raw === null) return null;
  if (typeof raw !== 'string') {
    throw new HardpointTransitionParseError('invalid_type', field, `${field}: expected string or null`);
  }
  const trimmed = raw.trim();
  return trimmed.length > 0 ? trimmed : null;
}

function requireBooleanField(fields: Map<string, unknown>, field: string): boolean {
  const raw = fields.get(field);
  if (typeof raw !== 'boolean') {
    throw new HardpointTransitionParseError('invalid_type', field, `${field}: expected boolean`);
  }
  return raw;
}

function optionalNonNegativeFiniteField(fields: Map<string, unknown>, field: string): number | null {
  const raw = fields.get(field);
  if (raw === undefined || raw === null) return null;
  if (typeof raw !== 'number' || !Number.isFinite(raw) || raw < 0) {
    throw new HardpointTransitionParseError('non_finite_number', field, `${field}: expected finite non-negative number`);
  }
  return raw;
}

export function parseHardpointModelOption(raw: unknown): HardpointModelOption {
  const fields = toFieldMap(raw, 'model_option');
  const model_id = requireModelIdField(fields, 'model_id');
  const provider = requireNonEmptyStringField(fields, 'provider');
  const runtime = requireNonEmptyStringField(fields, 'runtime');
  const pin_status = parsePinStatusValue(fields.get('pin_status'), 'pin_status');
  const pinned_digest = optionalStringField(fields, 'pinned_digest');
  const compatible = requireBooleanField(fields, 'compatible');
  const incompatibility_reason = optionalStringField(fields, 'incompatibility_reason');
  const latency_p90_ms = optionalNonNegativeFiniteField(fields, 'latency_p90_ms');
  const memory_peak_mb = optionalNonNegativeFiniteField(fields, 'memory_peak_mb');
  const explicitSummary = optionalStringField(fields, 'footprint_summary');
  const is_attached = requireBooleanField(fields, 'is_attached');
  return Object.freeze({
    model_id,
    provider,
    runtime,
    pinned_digest,
    pin_status,
    compatible,
    incompatibility_reason,
    footprint_summary: explicitSummary ?? formatHardpointFootprint(memory_peak_mb, latency_p90_ms),
    latency_p90_ms,
    memory_peak_mb,
    is_attached,
  });
}

function parseSnapshotOptions(rawOptions: unknown): readonly HardpointModelOption[] {
  if (!Array.isArray(rawOptions)) {
    throw new HardpointTransitionParseError('invalid_type', 'options', 'options: expected array');
  }
  const seen = new Set<string>();
  const parsed: HardpointModelOption[] = [];
  let attachedCount = 0;
  for (const item of rawOptions) {
    const opt = parseHardpointModelOption(item);
    if (seen.has(opt.model_id)) {
      throw new HardpointTransitionParseError('duplicate_model_id', 'options', `duplicate model_id '${opt.model_id}'`);
    }
    seen.add(opt.model_id);
    if (opt.is_attached) attachedCount += 1;
    if (attachedCount > 1) {
      throw new HardpointTransitionParseError('multiple_attached_models', 'options', 'multiple attached models in slot snapshot');
    }
    parsed.push(opt);
  }
  return Object.freeze(parsed);
}

export function parseHardpointSlotSnapshot(raw: unknown): HardpointSlotSnapshot {
  const fields = toFieldMap(raw, 'slot_snapshot');
  const slot = parseSlotValue(fields.get('slot'), 'slot');
  const options = parseSnapshotOptions(fields.get('options'));
  const explicitAttached = optionalModelIdField(fields, 'attached_model_id');
  const optionAttached = options.find((opt) => opt.is_attached)?.model_id ?? null;
  if (explicitAttached !== null && optionAttached !== null && explicitAttached !== optionAttached) {
    throw new HardpointTransitionParseError('invalid_type', 'attached_model_id', 'attached_model_id does not match attached option');
  }
  const prior_working_model_id = optionalModelIdField(fields, 'prior_working_model_id');
  return Object.freeze({
    slot,
    attached_model_id: explicitAttached ?? optionAttached,
    prior_working_model_id,
    options,
  });
}

function parseOptionalReceiptSlot(fields: Map<string, unknown>): HardpointSlotKind | null {
  const raw = fields.get('slot');
  if (raw === undefined || raw === null) return null;
  return parseSlotValue(raw, 'slot');
}

function parseCommittedReceipt(fields: Map<string, unknown>, slot: HardpointSlotKind | null): HardpointTransitionReceipt {
  return Object.freeze({
    outcome: 'committed' as const,
    slot,
    applied_model_id: requireModelIdField(fields, 'applied_model_id'),
    probe_ms: optionalNonNegativeFiniteField(fields, 'probe_ms'),
    note: optionalStringField(fields, 'note'),
  });
}

function parseAutoRolledBackReceipt(fields: Map<string, unknown>, slot: HardpointSlotKind | null): HardpointTransitionReceipt {
  return Object.freeze({
    outcome: 'auto_rolled_back' as const,
    slot,
    reason: requireNonEmptyStringField(fields, 'reason'),
    restored_model_id: requireModelIdField(fields, 'restored_model_id'),
  });
}

function parseFailedReceipt(fields: Map<string, unknown>, slot: HardpointSlotKind | null): HardpointTransitionReceipt {
  return Object.freeze({
    outcome: 'failed' as const,
    slot,
    reason: requireNonEmptyStringField(fields, 'reason'),
  });
}

export function parseHardpointTransitionReceipt(raw: unknown): HardpointTransitionReceipt {
  const fields = toFieldMap(raw, 'transition_receipt');
  const slot = parseOptionalReceiptSlot(fields);
  const outcome = fields.get('outcome');
  if (outcome === 'committed') return parseCommittedReceipt(fields, slot);
  if (outcome === 'auto_rolled_back') return parseAutoRolledBackReceipt(fields, slot);
  if (outcome === 'failed') return parseFailedReceipt(fields, slot);
  throw new HardpointTransitionParseError('invalid_enum', 'outcome', 'outcome: expected committed, auto_rolled_back, or failed');
}

export function actionFromTransitionReceipt(receipt: HardpointTransitionReceipt): HardpointTransitionAction {
  if (receipt.outcome === 'committed') {
    return {
      type: 'APPLY_COMMITTED',
      appliedModelId: receipt.applied_model_id,
      probeMs: receipt.probe_ms,
      note: receipt.note,
      slot: receipt.slot,
    };
  }
  if (receipt.outcome === 'auto_rolled_back') {
    return {
      type: 'APPLY_AUTO_ROLLED_BACK',
      reason: receipt.reason,
      restoredModelId: receipt.restored_model_id,
      slot: receipt.slot,
    };
  }
  return {
    type: 'APPLY_FAILED',
    reason: receipt.reason,
    slot: receipt.slot,
  };
}

function withError(state: HardpointTransitionState, error: HardpointTransitionError): HardpointTransitionState {
  return Object.freeze({ ...state, lastError: Object.freeze(error) });
}

function guardNotTransitioning(state: HardpointTransitionState): HardpointTransitionError | null {
  if (state.phase !== 'transitioning') return null;
  const activeSlot = state.activeTransitionSlot ?? state.slot ?? 'stt';
  return {
    code: 'transition_in_progress',
    slot: activeSlot,
    message: `transition already in progress for hardpoint ${activeSlot}`,
  };
}

function findAndValidateCandidate(
  state: HardpointTransitionState,
  slot: HardpointSlotKind,
  modelId: string,
): { readonly ok: true; readonly option: HardpointModelOption } | { readonly ok: false; readonly error: HardpointTransitionError } {
  const option = state.options.find((opt) => opt.model_id === modelId);
  if (!option) {
    return {
      ok: false,
      error: { code: 'unknown_model', model_id: modelId, message: `model ${modelId} is not available for this slot` },
    };
  }
  if (option.is_attached || state.attachedModelId === modelId) {
    return {
      ok: false,
      error: {
        code: 'same_model_no_op',
        slot,
        model_id: modelId,
        message: `model ${modelId} is already attached to hardpoint ${slot}`,
      },
    };
  }
  if (option.pin_status === 'digest_mismatch') {
    return {
      ok: false,
      error: { code: 'digest_mismatch', model_id: modelId, message: `model ${modelId} failed digest pin verification` },
    };
  }
  if (!option.compatible) {
    const reason = option.incompatibility_reason ?? 'incompatible with hardpoint contract';
    return {
      ok: false,
      error: { code: 'incompatible_model', model_id: modelId, message: `model ${modelId} is incompatible: ${reason}` },
    };
  }
  return { ok: true, option };
}

function buildPreviewWarnings(pinStatus: HardpointPinStatus, requiresRestart: boolean): readonly string[] {
  const warnings: string[] = [];
  if (pinStatus === 'unpinned') {
    warnings.push('Target model digest is unpinned; verify provenance before applying.');
  }
  if (requiresRestart) {
    warnings.push('Applying this slot requires a gateway restart.');
  }
  return Object.freeze(warnings);
}

function buildPreviewDiffLines(
  slot: HardpointSlotKind,
  current: string,
  target: HardpointModelOption,
  rollbackTarget: string,
  takesEffect: string,
): readonly string[] {
  const diffLines: string[] = [
    `slot: ${slot}`,
    `model: ${current} -> ${target.model_id}`,
    `provider/runtime: ${target.provider} / ${target.runtime}`,
    `pin status: ${hardpointPinStatusLabel(target.pin_status)}`,
    `footprint: ${target.footprint_summary}`,
    `rollback target: ${rollbackTarget}`,
    `takes effect: ${takesEffect}`,
  ];
  if (target.pinned_digest !== null) {
    diffLines.push(`digest: ${target.pinned_digest}`);
  }
  return Object.freeze(diffLines);
}

function buildPreview(
  state: HardpointTransitionState,
  slot: HardpointSlotKind,
  target: HardpointModelOption,
  isRollback: boolean,
): HardpointTransitionPreview {
  const current = state.attachedModelId ?? 'none';
  const rollbackTarget = state.attachedModelId ?? state.priorWorkingModelId ?? 'none';
  const pinCheckPassed = target.pin_status === 'pinned';
  const requiresRestart = hardpointSlotRequiresRestart(slot);
  const risk: HardpointTransitionRisk = !pinCheckPassed || requiresRestart ? 'elevated' : 'standard';
  const verb = isRollback ? 'rollback' : 'switch';
  const confirmPhrase = `${verb} ${slot} to ${target.model_id}`;
  const takesEffect = hardpointSlotTakesEffect(slot);
  return Object.freeze({
    slot,
    current_model_id: current,
    target_model_id: target.model_id,
    target_provider: target.provider,
    target_runtime: target.runtime,
    pin_status: target.pin_status,
    pinned_digest: target.pinned_digest,
    pin_check_passed: pinCheckPassed,
    risk,
    confirm_phrase: confirmPhrase,
    rollback_target_model_id: rollbackTarget,
    requires_restart: requiresRestart,
    takes_effect: takesEffect,
    warnings: buildPreviewWarnings(target.pin_status, requiresRestart),
    diff_lines: buildPreviewDiffLines(slot, current, target, rollbackTarget, takesEffect),
  });
}

function resolvePreservedPrior(
  state: HardpointTransitionState,
  snapshot: HardpointSlotSnapshot,
  attached: string | null,
): string | null {
  if (state.slot === snapshot.slot && state.priorWorkingModelId !== null && state.priorWorkingModelId !== attached) {
    return state.priorWorkingModelId;
  }
  if (snapshot.prior_working_model_id !== null && snapshot.prior_working_model_id !== attached) {
    return snapshot.prior_working_model_id;
  }
  return attached;
}

function invalidModelIdError(raw: unknown): HardpointTransitionError {
  return { code: 'invalid_model_id', model_id: String(raw), message: `invalid model id: ${String(raw)}` };
}

function validateSnapshotOptionIds(options: unknown): HardpointTransitionError | null {
  if (!Array.isArray(options)) return invalidModelIdError(options);
  for (let i = 0; i < options.length; i += 1) {
    if (!Object.hasOwn(options, i) || !isPlainObject(options[i])) return invalidModelIdError(options[i]);
    const id = ownProp(options[i], 'model_id');
    if (!isValidModelId(id)) return invalidModelIdError(id);
  }
  return null;
}

function validateSnapshotIds(snapshot: HardpointSlotSnapshot): HardpointTransitionError | null {
  if (!isPlainObject(snapshot)) return invalidModelIdError(snapshot);
  const optErr = validateSnapshotOptionIds(ownProp(snapshot, 'options'));
  if (optErr) return optErr;
  for (const id of [ownProp(snapshot, 'attached_model_id'), ownProp(snapshot, 'prior_working_model_id')]) {
    if (id !== null && id !== undefined && !isValidModelId(id)) return invalidModelIdError(id);
  }
  return null;
}

function handleOpenSlot(
  state: HardpointTransitionState,
  action: Extract<HardpointTransitionAction, { type: 'OPEN_SLOT' }>,
): HardpointTransitionState {
  const locked = guardNotTransitioning(state);
  if (locked) return withError(state, locked);
  const badId = validateSnapshotIds(action.snapshot);
  if (badId) return withError(state, badId);
  const attached = action.snapshot.attached_model_id ?? action.snapshot.options.find((o) => o.is_attached)?.model_id ?? null;
  const prior = resolvePreservedPrior(state, action.snapshot, attached);
  return Object.freeze({
    ...state,
    slot: action.snapshot.slot,
    phase: 'selecting_model',
    attachedModelId: attached,
    priorWorkingModelId: prior,
    options: Object.freeze([...action.snapshot.options]),
    selectedModelId: null,
    preview: null,
    lastError: null,
    lastNote: null,
    lastProbeMs: null,
  });
}

function handleSelectCandidate(
  state: HardpointTransitionState,
  action: Extract<HardpointTransitionAction, { type: 'SELECT_CANDIDATE' }>,
): HardpointTransitionState {
  const locked = guardNotTransitioning(state);
  if (locked) return withError(state, locked);
  if (state.slot === null) {
    return withError(state, { code: 'slot_not_open', message: 'no hardpoint slot is open' });
  }
  if (!isValidModelId(action.modelId)) {
    return withError(state, {
      code: 'invalid_model_id',
      model_id: action.modelId,
      message: `invalid model id: ${action.modelId}`,
    });
  }
  const check = findAndValidateCandidate(state, state.slot, action.modelId);
  if (!check.ok) return withError(state, check.error);
  return Object.freeze({
    ...state,
    selectedModelId: action.modelId,
    preview: null,
    lastError: null,
    phase: 'selecting_model',
  });
}

function handlePreview(state: HardpointTransitionState): HardpointTransitionState {
  const locked = guardNotTransitioning(state);
  if (locked) return withError(state, locked);
  if (state.slot === null) {
    return withError(state, { code: 'slot_not_open', message: 'no hardpoint slot is open' });
  }
  if (state.phase === 'idle' || state.selectedModelId === null) {
    return withError(state, {
      code: 'invalid_phase',
      expected: 'selecting_model',
      message: `invalid transition phase: expected selecting_model, found ${PHASE_BADGES[state.phase].label}`,
    });
  }
  const check = findAndValidateCandidate(state, state.slot, state.selectedModelId);
  if (!check.ok) return withError(state, check.error);
  return Object.freeze({
    ...state,
    preview: buildPreview(state, state.slot, check.option, false),
    lastError: null,
    phase: 'previewing',
  });
}

function handleRequestConfirm(state: HardpointTransitionState): HardpointTransitionState {
  const locked = guardNotTransitioning(state);
  if (locked) return withError(state, locked);
  const canMove = (state.phase === 'previewing' || state.phase === 'confirm_pending') && state.preview !== null;
  if (!canMove) {
    return withError(state, {
      code: 'invalid_phase',
      expected: 'previewing',
      message: `invalid transition phase: expected previewing, found ${PHASE_BADGES[state.phase].label}`,
    });
  }
  return Object.freeze({ ...state, phase: 'confirm_pending', lastError: null });
}

type ConfirmPreconditionResult =
  | { readonly ok: true; readonly slot: HardpointSlotKind; readonly preview: HardpointTransitionPreview }
  | { readonly ok: false; readonly error: HardpointTransitionError };

function guardConfirmPreconditions(
  state: HardpointTransitionState,
  action: Extract<HardpointTransitionAction, { type: 'CONFIRM' }>,
): ConfirmPreconditionResult {
  const locked = guardNotTransitioning(state);
  if (locked) return { ok: false, error: locked };
  if (action.inFlightSlot) {
    return {
      ok: false,
      error: {
        code: 'transition_in_progress',
        slot: action.inFlightSlot,
        message: `transition already in progress for hardpoint ${action.inFlightSlot}`,
      },
    };
  }
  if (state.slot === null) return { ok: false, error: { code: 'slot_not_open', message: 'no hardpoint slot is open' } };
  const validPhase = state.phase === 'previewing' || state.phase === 'confirm_pending';
  if (!validPhase || state.preview === null) {
    return {
      ok: false,
      error: {
        code: 'invalid_phase',
        expected: 'previewing or confirm_pending',
        message: `invalid transition phase: expected previewing or confirm_pending, found ${PHASE_BADGES[state.phase].label}`,
      },
    };
  }
  return { ok: true, slot: state.slot, preview: state.preview };
}

function confirmPhraseMismatchState(state: HardpointTransitionState, expected: string): HardpointTransitionState {
  return Object.freeze({
    ...state,
    phase: 'confirm_pending',
    lastError: Object.freeze({
      code: 'confirm_phrase_mismatch',
      expected,
      message: `confirmation phrase must match '${expected}'`,
    }),
  });
}

function handleConfirm(
  state: HardpointTransitionState,
  action: Extract<HardpointTransitionAction, { type: 'CONFIRM' }>,
): HardpointTransitionState {
  const pre = guardConfirmPreconditions(state, action);
  if (!pre.ok) return withError(state, pre.error);
  const check = findAndValidateCandidate(state, pre.slot, pre.preview.target_model_id);
  if (!check.ok) return withError(state, check.error);
  const phrase = typeof action.confirmPhrase === 'string' ? action.confirmPhrase.trim() : '';
  if (phrase !== pre.preview.confirm_phrase) {
    return confirmPhraseMismatchState(state, pre.preview.confirm_phrase);
  }
  return Object.freeze({
    ...state,
    priorWorkingModelId: state.priorWorkingModelId ?? state.attachedModelId,
    lastError: null,
    phase: 'transitioning',
    activeTransitionSlot: pre.slot,
  });
}

function guardApplyingOutcome(
  state: HardpointTransitionState,
  slot: HardpointSlotKind | null | undefined,
): HardpointTransitionError | null {
  if (state.phase !== 'transitioning') {
    return {
      code: 'invalid_phase',
      expected: 'transitioning',
      message: `invalid transition phase: expected transitioning, found ${PHASE_BADGES[state.phase].label}`,
    };
  }
  if (slot !== undefined && slot !== null && slot !== state.slot) {
    return {
      code: 'invalid_phase',
      expected: state.slot ?? 'none',
      message: `outcome slot ${slot} does not match active slot ${state.slot ?? 'none'}`,
    };
  }
  return null;
}

function updateAttachedOptions(options: readonly HardpointModelOption[], attachedId: string): readonly HardpointModelOption[] {
  return Object.freeze(
    options.map((opt) => Object.freeze({ ...opt, is_attached: opt.model_id === attachedId })),
  );
}

function nextPriorWorkingModel(state: HardpointTransitionState, appliedModelId: string): string | null {
  if (state.attachedModelId !== null && state.attachedModelId !== appliedModelId) {
    return state.attachedModelId;
  }
  return state.priorWorkingModelId;
}

function nextTransitionCount(current: number): number {
  return Number.isSafeInteger(current) && current >= 0 ? current + 1 : 1;
}

function safeReason(reason: unknown, fallback: string): string {
  return typeof reason === 'string' && reason.trim().length > 0 ? reason : fallback;
}

function handleApplyCommitted(
  state: HardpointTransitionState,
  action: Extract<HardpointTransitionAction, { type: 'APPLY_COMMITTED' }>,
): HardpointTransitionState {
  const err = guardApplyingOutcome(state, action.slot);
  if (err) return withError(state, err);
  if (!isValidModelId(action.appliedModelId)) {
    return withError(state, invalidModelIdError(action.appliedModelId));
  }
  return Object.freeze({
    ...state,
    attachedModelId: action.appliedModelId,
    priorWorkingModelId: nextPriorWorkingModel(state, action.appliedModelId),
    options: updateAttachedOptions(state.options, action.appliedModelId),
    selectedModelId: null,
    preview: null,
    lastProbeMs: validNonNegNumber(action.probeMs ?? null),
    lastNote: typeof action.note === 'string' ? action.note : null,
    lastError: null,
    transitionCount: nextTransitionCount(state.transitionCount),
    phase: 'committed',
    activeTransitionSlot: null,
  });
}

function handleApplyAutoRolledBack(
  state: HardpointTransitionState,
  action: Extract<HardpointTransitionAction, { type: 'APPLY_AUTO_ROLLED_BACK' }>,
): HardpointTransitionState {
  const err = guardApplyingOutcome(state, action.slot);
  if (err) return withError(state, err);
  if (!isValidModelId(action.restoredModelId)) {
    return withError(state, invalidModelIdError(action.restoredModelId));
  }
  return Object.freeze({
    ...state,
    attachedModelId: action.restoredModelId,
    priorWorkingModelId: action.restoredModelId,
    options: updateAttachedOptions(state.options, action.restoredModelId),
    preview: null,
    lastError: Object.freeze({
      code: 'auto_rolled_back',
      model_id: action.restoredModelId,
      message: safeReason(action.reason, 'auto rolled back'),
    }),
    lastNote: 'Restored prior working model automatically.',
    phase: 'rolled_back',
    activeTransitionSlot: null,
  });
}

function handleApplyFailed(
  state: HardpointTransitionState,
  action: Extract<HardpointTransitionAction, { type: 'APPLY_FAILED' }>,
): HardpointTransitionState {
  const err = guardApplyingOutcome(state, action.slot);
  if (err) return withError(state, err);
  return Object.freeze({
    ...state,
    preview: null,
    lastError: Object.freeze({
      code: 'transition_failed',
      message: safeReason(action.reason, 'transition failed'),
    }),
    phase: 'failed',
    activeTransitionSlot: null,
  });
}

function handleRequestRollback(state: HardpointTransitionState): HardpointTransitionState {
  const locked = guardNotTransitioning(state);
  if (locked) return withError(state, locked);
  if (state.slot === null) {
    return withError(state, { code: 'slot_not_open', message: 'no hardpoint slot is open' });
  }
  const targetId =
    state.priorWorkingModelId !== null && state.priorWorkingModelId !== state.attachedModelId
      ? state.priorWorkingModelId
      : null;
  if (targetId === null) {
    return withError(state, {
      code: 'no_rollback_target',
      slot: state.slot,
      message: `no prior working model recorded to roll back ${state.slot}`,
    });
  }
  const check = findAndValidateCandidate(state, state.slot, targetId);
  if (!check.ok) return withError(state, check.error);
  return Object.freeze({
    ...state,
    selectedModelId: targetId,
    preview: buildPreview(state, state.slot, check.option, true),
    lastError: null,
    phase: 'confirm_pending',
  });
}

function handleCancel(state: HardpointTransitionState): HardpointTransitionState {
  const locked = guardNotTransitioning(state);
  if (locked) return withError(state, locked);
  return Object.freeze({
    ...state,
    selectedModelId: null,
    preview: null,
    lastError: null,
    lastNote: null,
    phase: 'idle',
  });
}

function reduceSetupAction(
  state: HardpointTransitionState,
  action: HardpointTransitionAction,
): HardpointTransitionState | null {
  switch (action.type) {
    case 'OPEN_SLOT': return handleOpenSlot(state, action);
    case 'SELECT_CANDIDATE': return handleSelectCandidate(state, action);
    case 'PREVIEW': return handlePreview(state);
    case 'REQUEST_CONFIRM': return handleRequestConfirm(state);
    case 'CONFIRM': return handleConfirm(state, action);
    default: return null;
  }
}

function reduceOutcomeAction(
  state: HardpointTransitionState,
  action: HardpointTransitionAction,
): HardpointTransitionState | null {
  switch (action.type) {
    case 'APPLY_COMMITTED': return handleApplyCommitted(state, action);
    case 'APPLY_AUTO_ROLLED_BACK': return handleApplyAutoRolledBack(state, action);
    case 'APPLY_FAILED': return handleApplyFailed(state, action);
    case 'REQUEST_ROLLBACK': return handleRequestRollback(state);
    case 'CANCEL': return handleCancel(state);
    default: return null;
  }
}

export function reduceHardpointTransition(
  state: HardpointTransitionState,
  action: HardpointTransitionAction,
): HardpointTransitionState {
  if (!isPlainObject(action) || !Object.hasOwn(action, 'type')) return state;
  return reduceSetupAction(state, action) ?? reduceOutcomeAction(state, action) ?? state;
}

export function canRollbackHardpoint(state: HardpointTransitionState): boolean {
  if (
    state.phase === 'transitioning'
    || state.slot === null
    || state.priorWorkingModelId === null
    || state.priorWorkingModelId === state.attachedModelId
  ) return false;
  return findAndValidateCandidate(state, state.slot, state.priorWorkingModelId).ok;
}

function pinBadgeFor(status: HardpointPinStatus): HardpointPinBadgeView {
  if (status === 'pinned') return Object.freeze({ status, label: 'pinned', tone: 'ok' });
  if (status === 'unpinned') return Object.freeze({ status, label: 'unpinned', tone: 'warn' });
  return Object.freeze({ status, label: 'digest mismatch', tone: 'bad' });
}

function riskBadgeFor(risk: HardpointTransitionRisk): HardpointRiskBadgeView {
  return Object.freeze({
    risk,
    label: risk,
    tone: risk === 'elevated' ? 'warn' : 'ok',
  });
}

function summaryForState(state: HardpointTransitionState): string {
  if (state.slot === null) {
    return 'Select a hardpoint slot to inspect and transition its attached model.';
  }
  const slotLabel = hardpointSlotLabel(state.slot);
  const attached = state.attachedModelId ?? 'none';
  const target = state.preview?.target_model_id ?? 'candidate';
  const map: Readonly<Record<HardpointTransitionPhase, string>> = {
    idle: `${slotLabel} is idle on ${attached}.`,
    selecting_model: `${slotLabel} is attached to ${attached}; choose an eligible model.`,
    previewing: `Previewing ${slotLabel} switch from ${attached} to ${target}.`,
    confirm_pending: `Confirmation required to move ${slotLabel} from ${attached} to ${target}.`,
    transitioning: `Transitioning ${slotLabel} to ${target}; slot locked.`,
    committed: `${slotLabel} now uses ${attached}; rollback target preserved.`,
    rolled_back: `${slotLabel} rolled back to ${attached}.`,
    failed: `${slotLabel} transition failed; ${attached} remains attached.`,
  };
  return map[state.phase];
}

function buildOptionView(
  opt: HardpointModelOption,
  selectedModelId: string | null,
): HardpointModelOptionView {
  const selected = selectedModelId === opt.model_id;
  if (opt.is_attached) {
    return Object.freeze({
      modelId: opt.model_id,
      provider: opt.provider,
      runtime: opt.runtime,
      footprintSummary: opt.footprint_summary,
      pinStatus: opt.pin_status,
      selectable: false,
      selected,
      attached: true,
      badge: Object.freeze({ label: 'attached', tone: 'ok' }),
      blockedReason: 'already attached',
    });
  }
  if (opt.pin_status === 'digest_mismatch') {
    return Object.freeze({
      modelId: opt.model_id,
      provider: opt.provider,
      runtime: opt.runtime,
      footprintSummary: opt.footprint_summary,
      pinStatus: opt.pin_status,
      selectable: false,
      selected,
      attached: false,
      badge: Object.freeze({ label: 'blocked: digest', tone: 'bad' }),
      blockedReason: 'failed digest pin verification',
    });
  }
  if (!opt.compatible) {
    return Object.freeze({
      modelId: opt.model_id,
      provider: opt.provider,
      runtime: opt.runtime,
      footprintSummary: opt.footprint_summary,
      pinStatus: opt.pin_status,
      selectable: false,
      selected,
      attached: false,
      badge: Object.freeze({ label: 'blocked: compat', tone: 'bad' }),
      blockedReason: opt.incompatibility_reason ?? 'incompatible with hardpoint contract',
    });
  }
  const tone: HardpointBadgeTone = selected ? 'active' : opt.pin_status === 'unpinned' ? 'warn' : 'idle';
  return Object.freeze({
    modelId: opt.model_id,
    provider: opt.provider,
    runtime: opt.runtime,
    footprintSummary: opt.footprint_summary,
    pinStatus: opt.pin_status,
    selectable: true,
    selected,
    attached: false,
    badge: Object.freeze({ label: hardpointPinStatusLabel(opt.pin_status), tone }),
    blockedReason: null,
  });
}

function buildConfirmButton(
  state: HardpointTransitionState,
  confirmInputMatches: boolean,
): HardpointButtonState {
  if (state.phase === 'transitioning') return Object.freeze({ enabled: false, reason: 'transition in progress' });
  const inConfirmablePhase = state.phase === 'previewing' || state.phase === 'confirm_pending';
  if (!inConfirmablePhase || state.preview === null) {
    return Object.freeze({ enabled: false, reason: 'preview required before confirming' });
  }
  if (!confirmInputMatches) {
    return Object.freeze({ enabled: false, reason: 'enter the exact confirmation phrase' });
  }
  return Object.freeze({ enabled: true, reason: null });
}

function buildPreviewButton(state: HardpointTransitionState): HardpointButtonState {
  if (state.phase === 'transitioning') return Object.freeze({ enabled: false, reason: 'transition in progress' });
  const canPreviewPhase = state.phase === 'selecting_model' || state.phase === 'failed';
  if (!canPreviewPhase || state.selectedModelId === null) {
    return Object.freeze({ enabled: false, reason: 'select an eligible candidate first' });
  }
  return Object.freeze({ enabled: true, reason: null });
}

function buildRollbackButton(state: HardpointTransitionState): HardpointRollbackButtonState {
  if (state.phase === 'transitioning') {
    return Object.freeze({ enabled: false, label: 'Rollback', targetModelId: null, reason: 'transition in progress' });
  }
  if (!canRollbackHardpoint(state)) {
    return Object.freeze({ enabled: false, label: 'Rollback', targetModelId: null, reason: 'no prior working model to restore' });
  }
  return Object.freeze({
    enabled: true,
    label: `Rollback to ${state.priorWorkingModelId}`,
    targetModelId: state.priorWorkingModelId,
    reason: null,
  });
}

function buildButtonsView(
  state: HardpointTransitionState,
  confirmInputMatches: boolean,
): HardpointTransitionButtonsView {
  const locked = state.phase === 'transitioning';
  const selectCandidate: HardpointButtonState = locked
    ? Object.freeze({ enabled: false, reason: 'transition in progress' })
    : state.slot === null
      ? Object.freeze({ enabled: false, reason: 'open a hardpoint slot first' })
      : Object.freeze({ enabled: true, reason: null });
  const cancel: HardpointButtonState = locked
    ? Object.freeze({ enabled: false, reason: 'transition in progress' })
    : state.phase === 'idle'
      ? Object.freeze({ enabled: false, reason: 'already idle' })
      : Object.freeze({ enabled: true, reason: null });
  return Object.freeze({
    selectCandidate,
    preview: buildPreviewButton(state),
    confirm: buildConfirmButton(state, confirmInputMatches),
    rollback: buildRollbackButton(state),
    cancel,
  });
}

function activePinBadge(state: HardpointTransitionState): HardpointPinBadgeView | null {
  if (state.preview !== null) return pinBadgeFor(state.preview.pin_status);
  const selected = state.options.find((opt) => opt.model_id === state.selectedModelId);
  return selected ? pinBadgeFor(selected.pin_status) : null;
}

interface PreviewProjection {
  readonly riskBadge: HardpointRiskBadgeView | null;
  readonly confirmationPrompt: string | null;
  readonly confirmPhrase: string | null;
  readonly confirmInputMatches: boolean;
  readonly diffLines: readonly string[];
  readonly warnings: readonly string[];
}

function projectPreviewFields(
  preview: HardpointTransitionPreview | null,
  confirmInput: string,
): PreviewProjection {
  if (preview === null) {
    return {
      riskBadge: null,
      confirmationPrompt: null,
      confirmPhrase: null,
      confirmInputMatches: false,
      diffLines: Object.freeze([]),
      warnings: Object.freeze([]),
    };
  }
  const confirmPhrase = preview.confirm_phrase;
  return {
    riskBadge: riskBadgeFor(preview.risk),
    confirmationPrompt: `Type "${confirmPhrase}" to confirm.`,
    confirmPhrase,
    confirmInputMatches: typeof confirmInput === 'string' && confirmInput.trim() === confirmPhrase,
    diffLines: preview.diff_lines,
    warnings: preview.warnings,
  };
}

function projectErrorFields(error: HardpointTransitionError | null): {
  readonly errorCode: HardpointTransitionErrorCode | null;
  readonly errorMessage: string | null;
} {
  if (error === null) return { errorCode: null, errorMessage: null };
  return { errorCode: error.code, errorMessage: error.message };
}

export function selectHardpointTransitionView(
  state: HardpointTransitionState,
  confirmInput = '',
): HardpointTransitionView {
  const previewFields = projectPreviewFields(state.preview, confirmInput);
  const errorFields = projectErrorFields(state.lastError);
  const slotLabel = state.slot !== null ? hardpointSlotLabel(state.slot) : 'Hardpoint';
  const takesEffect = state.slot !== null ? hardpointSlotTakesEffect(state.slot) : null;
  const rollbackTargetModelId = canRollbackHardpoint(state) ? state.priorWorkingModelId : null;
  return Object.freeze({
    slot: state.slot,
    slotLabel,
    takesEffect,
    phase: state.phase,
    phaseBadge: PHASE_BADGES[state.phase],
    summary: summaryForState(state),
    attachedModelId: state.attachedModelId,
    selectedModelId: state.selectedModelId,
    rollbackTargetModelId,
    pinBadge: activePinBadge(state),
    ...previewFields,
    options: Object.freeze(state.options.map((opt) => buildOptionView(opt, state.selectedModelId))),
    buttons: buildButtonsView(state, previewFields.confirmInputMatches),
    ...errorFields,
    note: state.lastNote,
    isLocked: state.phase === 'transitioning',
  });
}
