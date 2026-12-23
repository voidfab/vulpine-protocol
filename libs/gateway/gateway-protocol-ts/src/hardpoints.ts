import type { AdminOpOutcome } from './generated/AdminOpOutcome';
import type { AdminOpRisk } from './generated/AdminOpRisk';
import { ADMIN_PROTOCOL_VERSION } from './wire';

export const HARDPOINT_SLOTS_MAX = 16 as const;
export const HARDPOINT_IMPLEMENTATIONS_MAX = 32 as const;
export const HARDPOINT_NAME_MAX = 64 as const;
/** The most voice names a voice check carries as the server's own list (`offered`). */
export const HARDPOINT_VOICES_OFFERED_MAX = 64 as const;
export const HARDPOINT_MODEL_ID_MAX = 128 as const;
export const HARDPOINT_DIGEST_MAX = 128 as const;
export const ADMIN_OP_PLAN_TTL_MS = 60_000 as const;
export const ADMIN_OP_MAX_LINES = 12 as const;
export const ADMIN_OP_MAX_LINE_CHARS = 200 as const;
export const ADMIN_OP_MAX_NAME = 64 as const;

export const HARDPOINT_SLOTS = Object.freeze(['stt', 'tts', 'brain', 'decision', 'wake', 'vision'] as const);
export type HardpointSlotKind = (typeof HARDPOINT_SLOTS)[number];

export const HARDPOINT_TRANSITION_PHASES = Object.freeze([
  'idle',
  'selecting_model',
  'previewing',
  'confirm_pending',
  'transitioning',
  'committed',
  'rolled_back',
  'failed',
] as const);
export type HardpointTransitionPhase = (typeof HARDPOINT_TRANSITION_PHASES)[number];

export const HARDPOINT_PIN_STATUSES = Object.freeze(['pinned', 'unpinned', 'digest_mismatch'] as const);
export type HardpointPinStatus = (typeof HARDPOINT_PIN_STATUSES)[number];

export const HARDPOINT_TRANSITION_OUTCOMES = Object.freeze(['committed', 'auto_rolled_back', 'failed'] as const);
export type HardpointTransitionOutcomeKind = (typeof HARDPOINT_TRANSITION_OUTCOMES)[number];

export const HARDPOINT_AUDIT_OUTCOMES = Object.freeze([
  'committed',
  'auto_rolled_back',
  'manual_rolled_back',
  'refused',
] as const);
export type HardpointAuditOutcome = (typeof HARDPOINT_AUDIT_OUTCOMES)[number];

export const HARDPOINT_PROVENANCES = Object.freeze(['built_in', 'first_party', 'user'] as const);
export const HARDPOINT_TRANSPORTS = Object.freeze([
  'in_process',
  'process_stdio',
  'unix_socket',
  'http_loopback',
  'websocket_loopback',
  'wyoming',
] as const);
export const HARDPOINT_BIND_STATES = Object.freeze(['live', 'degraded', 'unavailable'] as const);
export const HARDPOINT_ADMISSIONS = Object.freeze(['admitted', 'refused'] as const);
export const HARDPOINT_REASONS = Object.freeze([
  'unknown_slot',
  'slot_not_open',
  'unknown_implementation',
  'manifest_invalid',
  'contract_unsupported',
  'digest_mismatch',
  'capability_undeclared',
  'transport_not_allowed',
  'binding_conflict',
  'qualification_failed',
  'switched_off',
  'implementation_unavailable',
] as const);
export const HARDPOINT_QUALIFICATIONS = Object.freeze(['built_in', 'passed', 'failed', 'skipped'] as const);
export const HARDPOINT_SOURCES = Object.freeze(['default', 'adapters', 'hardpoints'] as const);
export const HARDPOINT_VOICE_VERDICTS = Object.freeze([
  'own_voice',
  'fell_back',
  'same_as_reference',
  'unchecked',
] as const);
export const HARDPOINT_VOICE_MATCHES = Object.freeze(['bytes', 'fingerprint'] as const);
export const HARDPOINT_VOICE_UNCHECKED = Object.freeze(['no_reference_voices', 'render_failed'] as const);

export const ADMIN_OP_COMMANDS = Object.freeze([
  'gateway_restart',
  'hardpoint_set',
  'brain_reconnect',
  'brain_retire_pi',
  'adapter_restart',
  'adapter_reset_backoff',
  'satellite_mute',
  'satellite_unmute',
  'satellite_off',
  'satellite_on',
  'satellite_volume',
] as const);

export const ADMIN_OP_REASONS = Object.freeze([
  'roll_in_progress',
  'controls_off',
  'unknown_plan',
  'plan_expired',
  'plan_mismatch',
  'unknown_slot',
  'unknown_adapter',
  'qualification_failed',
  'config_writes_off',
  'supervision_off',
  'no_brain',
  'not_available',
  'owner_local_only',
  'bad_request',
  'unknown_satellite',
] as const);

export const ADMIN_OP_OUTCOMES: readonly AdminOpOutcome[] = Object.freeze(['planned', 'applied', 'refused'] as const);
export const ADMIN_OP_RISKS: readonly AdminOpRisk[] = Object.freeze(['r0', 'r1', 'r2', 'r3'] as const);

const SLOT_SET = new Set<string>(HARDPOINT_SLOTS);
const PHASE_SET = new Set<string>(HARDPOINT_TRANSITION_PHASES);
const PIN_SET = new Set<string>(HARDPOINT_PIN_STATUSES);
const OUTCOME_SET = new Set<string>(HARDPOINT_TRANSITION_OUTCOMES);
const AUDIT_OUTCOME_SET = new Set<string>(HARDPOINT_AUDIT_OUTCOMES);
const PROVENANCE_SET = new Set<string>(HARDPOINT_PROVENANCES);
const TRANSPORT_SET = new Set<string>(HARDPOINT_TRANSPORTS);
const BIND_STATE_SET = new Set<string>(HARDPOINT_BIND_STATES);
const ADMISSION_SET = new Set<string>(HARDPOINT_ADMISSIONS);
const REASON_SET = new Set<string>(HARDPOINT_REASONS);
const QUAL_SET = new Set<string>(HARDPOINT_QUALIFICATIONS);
const SOURCE_SET = new Set<string>(HARDPOINT_SOURCES);
const VERDICT_SET = new Set<string>(HARDPOINT_VOICE_VERDICTS);
const MATCH_SET = new Set<string>(HARDPOINT_VOICE_MATCHES);
const UNCHECKED_SET = new Set<string>(HARDPOINT_VOICE_UNCHECKED);
const OP_COMMAND_SET = new Set<string>(ADMIN_OP_COMMANDS);
const OP_REASON_SET = new Set<string>(ADMIN_OP_REASONS);
const OP_OUTCOME_SET = new Set<string>(ADMIN_OP_OUTCOMES);
const OP_RISK_SET = new Set<string>(ADMIN_OP_RISKS);

const CONTROL_OR_BIDI_RE = /[\p{Cc}\u2028-\u202E\u2066-\u2069\uFEFF]/u;
const LONE_SURROGATE_RE = /(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]|[\uD800-\uDBFF](?![\uDC00-\uDFFF])/;
const CONTRACT_VERSION_RE = /^(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})$/;
const CONTRACT_MAX_LEN = HARDPOINT_NAME_MAX + 12;
const HARDPOINT_ID_RE = /^[a-z0-9_-][a-z0-9_.-]{0,63}$/;
const HARDPOINT_NAME_RE = /^[A-Za-z0-9_-][A-Za-z0-9_.-]{0,63}$/;
const PLAN_ID_RE = /^[A-Za-z0-9-]{1,64}$/;
const DECIMAL_U64_RE = /^(0|[1-9][0-9]{0,19})$/;
const PINNED_DIGEST_RE = /^sha256:[A-Za-z0-9_-][A-Za-z0-9_.-]{0,120}$/;
const SHA256_HEX_RE = /^sha256:[0-9a-f]{64}$/;
const U64_MAX = 18_446_744_073_709_551_615n;
const U32_MAX = 0xffff_ffff;
const UTF8_ENCODER = new TextEncoder();

function hasPollutingOwnKey(obj: object): boolean {
  return Object.hasOwn(obj, '__proto__') || Object.hasOwn(obj, 'constructor') || Object.hasOwn(obj, 'prototype');
}

function isPlainObject(value: unknown): value is object {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return false;
  if (ArrayBuffer.isView(value) || Object.prototype.toString.call(value) !== '[object Object]') return false;
  return !hasPollutingOwnKey(value);
}

function own(obj: object, key: string): unknown {
  return Object.hasOwn(obj, key) ? Reflect.get(obj, key) : undefined;
}

function isInSet(value: unknown, set: ReadonlySet<string>): value is string {
  return typeof value === 'string' && set.has(value);
}

function isU32(value: unknown): value is number {
  return typeof value === 'number' && !Object.is(value, -0) && Number.isInteger(value) && value >= 0 && value <= U32_MAX;
}

function isOptionalU32(value: unknown): boolean {
  return value === undefined || isU32(value);
}

function isOptionalIn(value: unknown, set: ReadonlySet<string>): boolean {
  return value === undefined || isInSet(value, set);
}

function isOptionalName(value: unknown): boolean {
  return value === undefined || isHardpointNameValid(value);
}

function isPositiveDecimalU64(value: unknown): boolean {
  return isAdminDecimalU64(value) && value !== '0';
}

function isBoundedArray(value: unknown, max: number): value is unknown[] {
  return Array.isArray(value) && value.length <= max;
}

function everyElement(items: readonly unknown[], check: (item: unknown) => boolean): boolean {
  for (let i = 0; i < items.length; i += 1) {
    if (!Object.hasOwn(items, i) || !check(items[i])) return false;
  }
  return true;
}

function isValidU32Pair(lo: unknown, hi: unknown): boolean {
  return isU32(lo) && isU32(hi) && lo <= hi;
}

function isContractVersionValid(ver: string): boolean {
  const m = CONTRACT_VERSION_RE.exec(ver);
  if (!m) return false;
  return Number(m[1]) <= 65_535 && Number(m[2]) <= 65_535;
}

function isContractValid(value: unknown): boolean {
  if (typeof value !== 'string' || value.length > CONTRACT_MAX_LEN) return false;
  const parts = value.split(' ');
  return parts.length === 2 && isHardpointNameValid(parts[0]) && isContractVersionValid(parts[1]!);
}

export function isHardpointSlot(value: unknown): value is HardpointSlotKind {
  return isInSet(value, SLOT_SET);
}

export function isHardpointTransitionPhase(value: unknown): value is HardpointTransitionPhase {
  return isInSet(value, PHASE_SET);
}

export function isHardpointPinStatus(value: unknown): value is HardpointPinStatus {
  return isInSet(value, PIN_SET);
}

export function isHardpointTransitionOutcome(value: unknown): value is HardpointTransitionOutcomeKind {
  return isInSet(value, OUTCOME_SET);
}

export function isHardpointAuditOutcome(value: unknown): value is HardpointAuditOutcome {
  return isInSet(value, AUDIT_OUTCOME_SET);
}

export function isHardpointIdValid(value: unknown): value is string {
  return typeof value === 'string' && HARDPOINT_ID_RE.test(value) && !value.includes('..');
}

export function isHardpointNameValid(value: unknown): value is string {
  return typeof value === 'string' && HARDPOINT_NAME_RE.test(value) && !value.includes('..');
}

function hasValidModelIdEdges(value: string): boolean {
  if (value.length === 0 || value.length > HARDPOINT_MODEL_ID_MAX || value.trim() !== value) return false;
  if (LONE_SURROGATE_RE.test(value)) return false;
  return UTF8_ENCODER.encode(value).byteLength <= HARDPOINT_MODEL_ID_MAX;
}

function hasSafeModelIdPath(value: string): boolean {
  return !value.startsWith('.') && !value.includes('..') && !value.includes('/') && !value.includes('\\');
}

function hasSafeModelIdChars(value: string): boolean {
  return !value.includes('://') && !CONTROL_OR_BIDI_RE.test(value) && !/[\s<>?#]/.test(value);
}

export function isHardpointModelIdValid(value: unknown): value is string {
  if (typeof value !== 'string') return false;
  return hasValidModelIdEdges(value) && hasSafeModelIdPath(value) && hasSafeModelIdChars(value);
}

export function isHardpointPinnedDigestValid(value: unknown): value is string {
  return (
    typeof value === 'string' &&
    value.length <= HARDPOINT_DIGEST_MAX &&
    PINNED_DIGEST_RE.test(value) &&
    !value.includes('..')
  );
}

export function isHardpointSha256DigestValid(value: unknown): value is string {
  return typeof value === 'string' && SHA256_HEX_RE.test(value);
}

export function isAdminOpNameValid(value: unknown): value is string {
  return isHardpointIdValid(value);
}

export function isAdminOpPlanIdValid(value: unknown): value is string {
  return typeof value === 'string' && PLAN_ID_RE.test(value);
}

export function isAdminDecimalU64(value: unknown): value is string {
  if (typeof value !== 'string' || value.length === 0 || value.length > 20 || !DECIMAL_U64_RE.test(value)) return false;
  try {
    return BigInt(value) <= U64_MAX;
  } catch {
    // REASON: non-integer string fails BigInt parse and returns false
    return false;
  }
}

/** The server's voice list is names only, bounded, without repeats (the Rust `offered_ok`). */
function isOfferedValid(offered: unknown): boolean {
  if (!isBoundedArray(offered, HARDPOINT_VOICES_OFFERED_MAX)) return false;
  return everyElement(offered, isHardpointNameValid) && new Set(offered).size === offered.length;
}

function isVoiceCheckFieldsValid(c: object): boolean {
  return (
    isInSet(own(c, 'verdict'), VERDICT_SET) &&
    isOptionalName(own(c, 'configured')) &&
    isOptionalName(own(c, 'matched'))
  );
}

function isVoiceCheckMetaValid(c: object): boolean {
  return (
    isOptionalIn(own(c, 'method'), MATCH_SET) &&
    isOptionalIn(own(c, 'unchecked'), UNCHECKED_SET) &&
    isU32(own(c, 'references')) &&
    isU32(own(c, 'ms'))
  );
}

function isVoiceCheckMatchConsistent(c: object, verdict: unknown): boolean {
  const matched = verdict === 'fell_back' || verdict === 'same_as_reference';
  return matched === (own(c, 'matched') !== undefined) && matched === (own(c, 'method') !== undefined);
}

function isVoiceCheckConfiguredConsistent(c: object, verdict: unknown): boolean {
  const hasConfigured = own(c, 'configured') !== undefined;
  if (verdict === 'fell_back') return hasConfigured;
  if (verdict === 'same_as_reference') return !hasConfigured;
  return true;
}

function isVoiceCheckOptionalFieldsValid(c: object, verdict: unknown): boolean {
  const offered = own(c, 'offered');
  const offeredOk = offered === undefined || isOfferedValid(offered);
  return offeredOk && (verdict === 'unchecked') === (own(c, 'unchecked') !== undefined);
}

function isVoiceCheckBodyValid(c: object): boolean {
  const verdict = own(c, 'verdict');
  return (
    isVoiceCheckMatchConsistent(c, verdict) &&
    isVoiceCheckConfiguredConsistent(c, verdict) &&
    isVoiceCheckOptionalFieldsValid(c, verdict)
  );
}

function validateVoiceCheck(raw: unknown): boolean {
  if (!isPlainObject(raw)) return false;
  return isVoiceCheckFieldsValid(raw) && isVoiceCheckMetaValid(raw) && isVoiceCheckBodyValid(raw);
}

function isImplementationEnumsValid(e: object): boolean {
  const admission = own(e, 'admission');
  return (
    isHardpointNameValid(own(e, 'id')) &&
    isInSet(admission, ADMISSION_SET) &&
    isOptionalIn(own(e, 'provenance'), PROVENANCE_SET) &&
    isOptionalIn(own(e, 'transport'), TRANSPORT_SET)
  );
}

function isImplementationReasonValid(e: object): boolean {
  const reason = own(e, 'reason');
  return isOptionalIn(reason, REASON_SET) && (own(e, 'admission') === 'refused') === (reason !== undefined);
}

function isImplementationMetricsValid(e: object): boolean {
  return (
    isOptionalName(own(e, 'fallback')) &&
    isOptionalU32(own(e, 'budget_p90_ms')) &&
    isOptionalU32(own(e, 'memory_peak_mb')) &&
    typeof own(e, 'enabled') === 'boolean'
  );
}

function validateImplementation(raw: unknown): boolean {
  if (!isPlainObject(raw)) return false;
  return isImplementationEnumsValid(raw) && isImplementationReasonValid(raw) && isImplementationMetricsValid(raw);
}

function isBindNamesValid(b: object): boolean {
  return (
    isHardpointNameValid(own(b, 'loadout')) &&
    isHardpointNameValid(own(b, 'desired')) &&
    isHardpointNameValid(own(b, 'effective'))
  );
}

function isBindEnumsValid(b: object): boolean {
  return (
    isInSet(own(b, 'source'), SOURCE_SET) &&
    isInSet(own(b, 'provenance'), PROVENANCE_SET) &&
    isInSet(own(b, 'state'), BIND_STATE_SET) &&
    isInSet(own(b, 'qualification'), QUAL_SET)
  );
}

function isBindReasonValid(b: object): boolean {
  const reason = own(b, 'reason');
  return isOptionalIn(reason, REASON_SET) && (own(b, 'state') === 'live' || reason !== undefined);
}

function isBindReasonAndMetaValid(b: object): boolean {
  return isBindReasonValid(b) && isOptionalU32(own(b, 'qualification_ms')) && typeof own(b, 'over_budget') === 'boolean';
}

function isBindTailValid(b: object): boolean {
  const voiceCheck = own(b, 'voice_check');
  return (
    isPositiveDecimalU64(own(b, 'bound_at_ms')) &&
    isOptionalName(own(b, 'voice')) &&
    (voiceCheck === undefined || validateVoiceCheck(voiceCheck))
  );
}

function isBindCoreValid(b: object): boolean {
  return isBindNamesValid(b) && isBindEnumsValid(b);
}

function validateBind(raw: unknown): boolean {
  if (!isPlainObject(raw)) return false;
  return isBindCoreValid(raw) && isBindReasonAndMetaValid(raw) && isBindTailValid(raw);
}

function validateSlotName(s: object, index: number, seenSlots: Set<string>): string | null {
  const slot = own(s, 'slot');
  if (!isHardpointNameValid(slot) || seenSlots.has(slot)) return `slots.${index}.slot`;
  seenSlots.add(slot);
  return null;
}

function validateSlotIdentity(s: object, index: number, seenSlots: Set<string>): string | null {
  const slotErr = validateSlotName(s, index, seenSlots);
  if (slotErr !== null) return slotErr;
  if (!isOptionalName(own(s, 'selected'))) return 'slot.selected';
  return isContractValid(own(s, 'contract')) ? null : `slots.${index}.contract`;
}

function isBuiltInsListValid(builtIns: unknown): builtIns is unknown[] {
  return isBoundedArray(builtIns, HARDPOINT_IMPLEMENTATIONS_MAX) && everyElement(builtIns, isHardpointNameValid);
}

function validateSlotBuiltIns(s: object, index: number): string | null {
  const builtIns = own(s, 'built_ins');
  if (!isBuiltInsListValid(builtIns)) return `slots.${index}.built_ins`;
  const builtIn = own(s, 'built_in');
  return isHardpointNameValid(builtIn) && builtIns.includes(builtIn) ? null : `slots.${index}.built_in`;
}

function validateSlotBudgets(s: object, index: number): string | null {
  if (!isHardpointNameValid(own(s, 'leg')) || !isValidU32Pair(own(s, 'budget_p50_ms'), own(s, 'budget_p90_ms'))) {
    return `slots.${index}.leg`;
  }
  return validateSlotLiveLatency(s, index);
}

function validateSlotLiveLatency(s: object, index: number): string | null {
  const p50 = own(s, 'live_p50_ms');
  const p90 = own(s, 'live_p90_ms');
  if (p50 === undefined && p90 === undefined) return null;
  return isValidU32Pair(p50, p90) ? null : `slots.${index}.live_latency`;
}

function validateSlotImplementationEntry(entry: unknown, seenImpls: Set<string>): boolean {
  if (!validateImplementation(entry) || !isPlainObject(entry)) return false;
  const id = own(entry, 'id');
  if (typeof id !== 'string' || seenImpls.has(id)) return false;
  seenImpls.add(id);
  return true;
}

function validateSlotImplementations(s: object, index: number): string | null {
  const impls = own(s, 'implementations');
  if (!isBoundedArray(impls, HARDPOINT_IMPLEMENTATIONS_MAX)) return `slots.${index}.implementations`;
  const seenImpls = new Set<string>();
  for (let i = 0; i < impls.length; i += 1) {
    if (!Object.hasOwn(impls, i) || !validateSlotImplementationEntry(impls[i], seenImpls)) {
      return `slots.${index}.implementations.${i}`;
    }
  }
  return null;
}

function validateSlotLastBind(s: object, index: number): string | null {
  const lastBind = own(s, 'last_bind');
  return lastBind === undefined || validateBind(lastBind) ? null : `slots.${index}.last_bind`;
}

function validateSlotTail(s: object, index: number): string | null {
  return validateSlotBudgets(s, index) ?? validateSlotImplementations(s, index) ?? validateSlotLastBind(s, index);
}

function validateSlot(raw: unknown, index: number, seenSlots: Set<string>): string | null {
  if (!isPlainObject(raw)) return `slots.${index}`;
  return validateSlotIdentity(raw, index, seenSlots) ?? validateSlotBuiltIns(raw, index) ?? validateSlotTail(raw, index);
}

function validateHardpointsHeader(card: object): string | null {
  if (own(card, 'protocol_version') !== ADMIN_PROTOCOL_VERSION) return 'protocol_version';
  if (!isPositiveDecimalU64(own(card, 'observed_at_ms'))) return 'observed_at_ms';
  return isContractValid(own(card, 'contract')) ? null : 'contract';
}

function validateHardpointsSlots(slots: unknown): string | null {
  if (!isBoundedArray(slots, HARDPOINT_SLOTS_MAX)) return 'slots';
  const seenSlots = new Set<string>();
  for (let i = 0; i < slots.length; i += 1) {
    if (!Object.hasOwn(slots, i)) return `slots.${i}`;
    const err = validateSlot(slots[i], i, seenSlots);
    if (err !== null) return err;
  }
  return null;
}

export function validateAdminHardpoints(value: unknown): string | null {
  if (!isPlainObject(value)) return 'root';
  return validateHardpointsHeader(value) ?? validateHardpointsSlots(own(value, 'slots'));
}

function countCodePointsUpTo(text: string, maxChars: number): number {
  let count = 0;
  for (let i = 0; i < text.length; i += 1) {
    const code = text.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff) i += 1;
    count += 1;
    if (count > maxChars) return count;
  }
  return count;
}

function isTextLengthValid(text: string, maxChars: number, allowEmpty: boolean): boolean {
  if (text.length === 0) return allowEmpty;
  if (text.length > maxChars * 2 || LONE_SURROGATE_RE.test(text)) return false;
  return countCodePointsUpTo(text, maxChars) <= maxChars;
}

function isSafeOpText(text: unknown, maxChars: number, allowEmpty: boolean): text is string {
  return typeof text === 'string' && isTextLengthValid(text, maxChars, allowEmpty) && !CONTROL_OR_BIDI_RE.test(text);
}

function hasPathSeparators(target: string): boolean {
  return target.includes('..') || target.includes('/') || target.includes('\\');
}

function findTargetSeparator(target: string): string | null {
  if (target.includes(' \u2192 ')) return ' \u2192 ';
  return target.includes(' -> ') ? ' -> ' : null;
}

function isHardpointTargetValid(target: string): boolean {
  if (hasPathSeparators(target)) return false;
  const sep = findTargetSeparator(target);
  if (sep === null) return true;
  const idx = target.indexOf(sep);
  return isHardpointNameValid(target.slice(0, idx)) && isHardpointNameValid(target.slice(idx + sep.length));
}

function isOpTargetForCommandValid(ans: object, target: string): boolean {
  return own(ans, 'command') !== 'hardpoint_set' || isHardpointTargetValid(target);
}

function validateOpTarget(ans: object): string | null {
  const target = own(ans, 'target');
  if (target === undefined) return null;
  return isSafeOpText(target, 160, false) && isOpTargetForCommandValid(ans, target) ? null : 'target';
}

function validatePlannedOutcome(ans: object): string | null {
  const ok =
    isAdminOpPlanIdValid(own(ans, 'plan_id')) &&
    isPositiveDecimalU64(own(ans, 'expires_at_ms')) &&
    own(ans, 'reason') === undefined;
  return ok ? null : 'planned';
}

function validateAppliedOutcome(ans: object): string | null {
  return own(ans, 'reason') === undefined && own(ans, 'receipt') !== undefined ? null : 'applied';
}

function validateOpOutcome(ans: object): string | null {
  const outcome = own(ans, 'outcome');
  if (outcome === 'planned') return validatePlannedOutcome(ans);
  if (outcome === 'applied') return validateAppliedOutcome(ans);
  return isInSet(own(ans, 'reason'), OP_REASON_SET) ? null : 'reason';
}

function isOptionalPlanId(value: unknown): boolean {
  return value === undefined || isAdminOpPlanIdValid(value);
}

function isOptionalDecimalU64(value: unknown): boolean {
  return value === undefined || isAdminDecimalU64(value);
}

function validateOpPlanTiming(ans: object): string | null {
  if (!isOptionalPlanId(own(ans, 'plan_id'))) return 'plan_id';
  if (!isOptionalDecimalU64(own(ans, 'expires_at_ms'))) return 'expires_at_ms';
  return isOptionalU32(own(ans, 'ms')) ? null : 'ms';
}

function isSafeOpLine(line: unknown): boolean {
  return isSafeOpText(line, ADMIN_OP_MAX_LINE_CHARS, true);
}

function isOpLinesValid(lines: unknown): boolean {
  return isBoundedArray(lines, ADMIN_OP_MAX_LINES) && everyElement(lines, isSafeOpLine);
}

function validateOpLinesAndReceipt(ans: object): string | null {
  if (!isOpLinesValid(own(ans, 'lines'))) return 'lines';
  const receipt = own(ans, 'receipt');
  return receipt === undefined || isSafeOpText(receipt, ADMIN_OP_MAX_LINE_CHARS, false) ? null : 'receipt';
}

function validateOpPayloadFields(ans: object): string | null {
  return validateOpTarget(ans) ?? validateOpPlanTiming(ans) ?? validateOpLinesAndReceipt(ans);
}

function validateOpRiskAndOutcome(ans: object): string | null {
  if (!isInSet(own(ans, 'risk'), OP_RISK_SET)) return 'risk';
  return isInSet(own(ans, 'outcome'), OP_OUTCOME_SET) ? null : 'outcome';
}

function validateOpHeader(ans: object): string | null {
  if (own(ans, 'protocol_version') !== ADMIN_PROTOCOL_VERSION) return 'protocol_version';
  if (!isInSet(own(ans, 'command'), OP_COMMAND_SET)) return 'command';
  return validateOpRiskAndOutcome(ans);
}

export function validateAdminOpAnswer(value: unknown): string | null {
  if (!isPlainObject(value)) return 'root';
  return validateOpHeader(value) ?? validateOpPayloadFields(value) ?? validateOpOutcome(value);
}
