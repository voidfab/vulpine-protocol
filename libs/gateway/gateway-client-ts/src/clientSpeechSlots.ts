import type { ClientControl, SpeechCapabilityOffer as WireSpeechCapabilityOffer } from '@voidfab/vulpine-protocol';
import { isPlainObject, ownProp } from '#textBoundary';

export const CLIENT_SPEECH_SLOTS_FEATURE = 'client_speech_slots' as const;
export const MAX_CLIENT_STT_CHARS = 4096;
export const TURN_AUTHORITY = 'gateway' as const;
export const CLIENT_KINDS = ['mobile', 'browser', 'desktop'] as const;
export const SLOT_OWNERS = ['client', 'gateway'] as const;
export const SPEECH_SLOTS = ['stt', 'tts'] as const;
export const DEFAULT_STT_ENGINES = ['silero-vad', 'web-speech', 'whisper-tiny'] as const;
export const DEFAULT_TTS_ENGINES = ['kokoro-edge', 'browser-tts'] as const;
export const DEFAULT_SAMPLE_RATES = [16000, 24000] as const;
export const DEFAULT_CODECS = ['pcm16', 'opus'] as const;
export const DEFAULT_MIN_BATTERY_PCT = 20.0;
export const TURN_AUTHORITY_INVARIANT_MSG = 'gateway retains turn authority per ';

export type TurnAuthority = typeof TURN_AUTHORITY;
export type ClientKind = (typeof CLIENT_KINDS)[number];
export type SlotOwner = (typeof SLOT_OWNERS)[number];
export type SpeechSlot = (typeof SPEECH_SLOTS)[number];

export class SpeechSlotError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'SpeechSlotError';
  }
}

export interface SpeechCapabilityOfferInput {
  client_kind: string;
  stt_engine?: string | null;
  tts_engine?: string | null;
  codecs?: readonly string[];
  sample_rate?: number;
  sample_rates?: readonly number[];
  requested_turn_authority?: string;
  healthy?: boolean;
  battery_pct?: number | null;
  thermal_throttled?: boolean;
}

export interface SpeechCapabilityOffer {
  readonly client_kind: ClientKind;
  readonly stt_engine: string | null;
  readonly tts_engine: string | null;
  readonly codecs: readonly string[];
  readonly sample_rate: number;
  readonly sample_rates: readonly number[];
  readonly requested_turn_authority: string;
  readonly healthy: boolean;
  readonly battery_pct: number | null;
  readonly thermal_throttled: boolean;
}

export interface NegotiationPolicyInput {
  allow_client_stt?: boolean;
  allow_client_tts?: boolean;
  allowed_stt_engines?: readonly string[];
  allowed_tts_engines?: readonly string[];
  required_sample_rates?: readonly number[];
  allowed_codecs?: readonly string[];
  min_battery_pct?: number;
  require_healthy?: boolean;
  strict?: boolean;
}

export interface NegotiationPolicy {
  readonly allow_client_stt: boolean;
  readonly allow_client_tts: boolean;
  readonly allowed_stt_engines: readonly string[];
  readonly allowed_tts_engines: readonly string[];
  readonly required_sample_rates: readonly number[];
  readonly allowed_codecs: readonly string[];
  readonly min_battery_pct: number;
  readonly require_healthy: boolean;
  readonly strict: boolean;
}

export interface SlotAssignmentInput {
  stt_owner: string;
  tts_owner: string;
  turn_authority?: string;
  stt_engine?: string | null;
  tts_engine?: string | null;
  sample_rate?: number;
  codec?: string;
  fallback_reasons?: readonly string[];
}

export interface SlotAssignment {
  readonly stt_owner: SlotOwner;
  readonly tts_owner: SlotOwner;
  readonly turn_authority: TurnAuthority;
  readonly stt_engine: string | null;
  readonly tts_engine: string | null;
  readonly sample_rate: number;
  readonly codec: string;
  readonly fallback_reasons: readonly string[];
  readonly suppress_binary_pcm: boolean;
}

export interface NegotiationResult {
  readonly assignment: SlotAssignment;
  readonly turn_authority: TurnAuthority;
  readonly turn_authority_denied: boolean;
  readonly reasons: readonly string[];
}

export interface SerializedSlotAssignment {
  stt_owner: SlotOwner;
  tts_owner: SlotOwner;
  turn_authority: TurnAuthority;
  stt_engine: string | null;
  tts_engine: string | null;
  sample_rate: number;
  codec: string;
  fallback_reasons: string[];
  suppress_binary_pcm: boolean;
}

export interface SerializedNegotiationResult {
  assignment: SerializedSlotAssignment;
  turn_authority: TurnAuthority;
  turn_authority_denied: boolean;
  reasons: string[];
}

function isClientKind(value: string): value is ClientKind {
  return CLIENT_KINDS.some((kind) => kind === value);
}

function isSlotOwner(value: string): value is SlotOwner {
  return SLOT_OWNERS.some((owner) => owner === value);
}

function isSpeechSlot(value: string): value is SpeechSlot {
  return SPEECH_SLOTS.some((slot) => slot === value);
}

export function effectiveSampleRates(
  offer: Pick<SpeechCapabilityOffer, 'sample_rate' | 'sample_rates'>,
): readonly number[] {
  return offer.sample_rates.length > 0 ? offer.sample_rates : [offer.sample_rate];
}

function isSupportedSampleRate(rate: unknown): rate is number {
  return Number.isInteger(rate) && DEFAULT_SAMPLE_RATES.some((supported) => supported === rate);
}

function isValidEncoding(value: unknown): value is string {
  return typeof value === 'string' && value.trim().length > 0;
}

function isValidPercent(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0 && value <= 100;
}

function isNonNegInt(item: unknown): item is number {
  return typeof item === 'number' && Number.isInteger(item) && item >= 0;
}

function isPositiveSafeInt(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value > 0;
}

function isUnitInterval(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0 && value <= 1;
}

function copyArray(raw: unknown, errMsg: string): unknown[] {
  if (!Array.isArray(raw)) throw new SpeechSlotError(errMsg);
  return [...raw];
}

function parseClientKind(value: unknown): ClientKind {
  if (typeof value === 'string' && isClientKind(value)) return value;
  throw new SpeechSlotError(
    `invalid client_kind '${String(value)}'; expected one of ${JSON.stringify(CLIENT_KINDS)}`,
  );
}

function parseOfferEncodings(raw: unknown): readonly string[] {
  const codecs = raw === undefined ? ['pcm16'] : copyArray(raw, 'codecs must be non-empty');
  if (codecs.length === 0 || !codecs.every(isValidEncoding)) {
    throw new SpeechSlotError('codecs must be non-empty');
  }
  return Object.freeze(codecs);
}

function validateSampleRateList(rates: unknown[]): readonly number[] {
  if (!rates.every(isSupportedSampleRate)) {
    throw new SpeechSlotError(
      `unsupported sample_rate in ${JSON.stringify(rates)}; expected subset of ${JSON.stringify(DEFAULT_SAMPLE_RATES)}`,
    );
  }
  return Object.freeze(rates);
}

function parseSingleSampleRate(rawRate: unknown, fallback: unknown): number {
  const rate = rawRate === undefined ? fallback : rawRate;
  if (!isSupportedSampleRate(rate)) {
    throw new SpeechSlotError(
      `unsupported sample_rate ${String(rate)}; expected one of ${JSON.stringify(DEFAULT_SAMPLE_RATES)}`,
    );
  }
  return rate;
}

function parseOfferSampleRates(
  rawRate: unknown,
  rawRates: unknown,
): { sample_rate: number; sample_rates: readonly number[] } {
  const rawList = rawRates === undefined ? [] : copyArray(rawRates, 'sample_rates must be an array');
  const fallback = rawList.length > 0 ? rawList[0] : 16000;
  const sample_rate = parseSingleSampleRate(rawRate, fallback);
  const sample_rates = validateSampleRateList(rawList);
  return { sample_rate, sample_rates };
}

function parseBatteryPct(raw: unknown): number | null {
  if (raw === undefined || raw === null) return null;
  if (!isValidPercent(raw)) {
    throw new SpeechSlotError(`battery_pct must be between 0 and 100, got ${String(raw)}`);
  }
  return raw;
}

export function createSpeechCapabilityOffer(
  input: SpeechCapabilityOfferInput,
): SpeechCapabilityOffer {
  if (!isPlainObject(input)) {
    throw new SpeechSlotError('invalid speech capability offer');
  }
  const client_kind = parseClientKind(ownProp(input, 'client_kind'));
  const codecs = parseOfferEncodings(ownProp(input, 'codecs'));
  const { sample_rate, sample_rates } = parseOfferSampleRates(
    ownProp(input, 'sample_rate'),
    ownProp(input, 'sample_rates'),
  );
  const requested = optionalOfferString(
    ownProp(input, 'requested_turn_authority'),
    'requested_turn_authority must be a string',
  );
  return Object.freeze({
    client_kind,
    stt_engine: optionalOfferString(ownProp(input, 'stt_engine'), 'stt_engine must be a string or null'),
    tts_engine: optionalOfferString(ownProp(input, 'tts_engine'), 'tts_engine must be a string or null'),
    codecs,
    sample_rate,
    sample_rates,
    requested_turn_authority: requested ?? TURN_AUTHORITY,
    healthy: optionalOfferBool(ownProp(input, 'healthy'), true, 'healthy must be a boolean'),
    battery_pct: parseBatteryPct(ownProp(input, 'battery_pct')),
    thermal_throttled: optionalOfferBool(
      ownProp(input, 'thermal_throttled'),
      false,
      'thermal_throttled must be a boolean',
    ),
  });
}

function decodeOfferJson(raw: string): unknown {
  try {
    return JSON.parse(raw);
  } catch (err) {
    const detail = err instanceof Error ? err.message : String(err);
    throw new SpeechSlotError(`invalid speech capability offer JSON: ${detail}`);
  }
}

function parseOfferObject(raw: unknown): object {
  const value = typeof raw === 'string' ? decodeOfferJson(raw) : raw;
  if (!isPlainObject(value)) {
    throw new SpeechSlotError('invalid speech capability offer JSON: expected JSON object');
  }
  return value;
}

function optionalOfferString(val: unknown, errMsg: string): string | null {
  if (val === undefined || val === null) return null;
  if (typeof val !== 'string') throw new SpeechSlotError(errMsg);
  return val;
}

function optionalOfferBool(val: unknown, fallback: boolean, errMsg: string): boolean {
  if (val === undefined || val === null) return fallback;
  if (typeof val !== 'boolean') throw new SpeechSlotError(errMsg);
  return val;
}

function optionalOfferNumber(val: unknown, errMsg: string): number | null {
  if (val === undefined || val === null) return null;
  if (typeof val !== 'number') throw new SpeechSlotError(errMsg);
  return val;
}

function optionalOfferNonNegInt(val: unknown, errMsg: string): number | undefined {
  if (val === undefined || val === null) return undefined;
  if (!isNonNegInt(val)) throw new SpeechSlotError(errMsg);
  return val;
}

function optionalOfferArray<T>(
  val: unknown,
  check: (item: unknown) => item is T,
  errMsg: string,
): T[] | undefined {
  if (val === undefined || val === null) return undefined;
  const items = copyArray(val, errMsg);
  if (!items.every(check)) throw new SpeechSlotError(errMsg);
  return items;
}

function optionalOfferStringArray(val: unknown, errMsg: string): string[] | undefined {
  return optionalOfferArray(val, (item): item is string => typeof item === 'string', errMsg);
}

function optionalOfferIntArray(val: unknown, errMsg: string): number[] | undefined {
  return optionalOfferArray(val, isNonNegInt, errMsg);
}

export function parseSpeechCapabilityOffer(raw: unknown): SpeechCapabilityOffer {
  const obj = parseOfferObject(raw);
  const clientKind = ownProp(obj, 'client_kind');
  if (typeof clientKind !== 'string') {
    throw new SpeechSlotError("invalid speech capability offer JSON: missing string field 'client_kind'");
  }
  return createSpeechCapabilityOffer({
    client_kind: clientKind,
    stt_engine: optionalOfferString(
      ownProp(obj, 'stt_engine'),
      "invalid speech capability offer JSON: 'stt_engine' must be a string or null",
    ),
    tts_engine: optionalOfferString(
      ownProp(obj, 'tts_engine'),
      "invalid speech capability offer JSON: 'tts_engine' must be a string or null",
    ),
    codecs: optionalOfferStringArray(
      ownProp(obj, 'codecs'),
      'invalid speech capability offer JSON: codecs must be an array of strings',
    ),
    sample_rate: optionalOfferNonNegInt(
      ownProp(obj, 'sample_rate'),
      'invalid speech capability offer JSON: sample_rate must be a non-negative integer',
    ),
    sample_rates: optionalOfferIntArray(
      ownProp(obj, 'sample_rates'),
      'invalid speech capability offer JSON: sample_rates must be an array of integers',
    ),
    requested_turn_authority:
      optionalOfferString(
        ownProp(obj, 'requested_turn_authority'),
        'invalid speech capability offer JSON: requested_turn_authority must be a string',
      ) ?? TURN_AUTHORITY,
    healthy: optionalOfferBool(
      ownProp(obj, 'healthy'),
      true,
      'invalid speech capability offer JSON: healthy must be a boolean',
    ),
    battery_pct: optionalOfferNumber(
      ownProp(obj, 'battery_pct'),
      'invalid speech capability offer JSON: battery_pct must be a number',
    ),
    thermal_throttled: optionalOfferBool(
      ownProp(obj, 'thermal_throttled'),
      false,
      'invalid speech capability offer JSON: thermal_throttled must be a boolean',
    ),
  });
}

function policyBool(obj: object, key: string, fallback: boolean): boolean {
  return optionalOfferBool(ownProp(obj, key), fallback, `${key} must be a boolean`);
}

function policyStringList(obj: object, key: string, fallback: readonly string[]): readonly string[] {
  const raw = ownProp(obj, key);
  if (raw === undefined) return Object.freeze([...fallback]);
  const items = copyArray(raw, `${key} must be an array of strings`);
  if (!items.every((item): item is string => typeof item === 'string')) {
    throw new SpeechSlotError(`${key} must be an array of strings`);
  }
  return Object.freeze(items);
}

function policyRateList(obj: object, key: string, fallback: readonly number[]): readonly number[] {
  const raw = ownProp(obj, key);
  if (raw === undefined) return Object.freeze([...fallback]);
  const items = copyArray(raw, `${key} must be an array of integers`);
  if (!items.every(isNonNegInt)) {
    throw new SpeechSlotError(`${key} must be an array of integers`);
  }
  return Object.freeze(items);
}

function policyMinBattery(obj: object): number {
  const raw = ownProp(obj, 'min_battery_pct');
  const value = raw === undefined ? DEFAULT_MIN_BATTERY_PCT : raw;
  if (!isValidPercent(value)) {
    throw new SpeechSlotError(`min_battery_pct must be between 0 and 100, got ${String(value)}`);
  }
  return value;
}

export function createNegotiationPolicy(input?: NegotiationPolicyInput): NegotiationPolicy {
  if (input !== undefined && !isPlainObject(input)) {
    throw new SpeechSlotError('invalid negotiation policy');
  }
  const obj = input ?? {};
  return Object.freeze({
    allow_client_stt: policyBool(obj, 'allow_client_stt', true),
    allow_client_tts: policyBool(obj, 'allow_client_tts', true),
    allowed_stt_engines: policyStringList(obj, 'allowed_stt_engines', DEFAULT_STT_ENGINES),
    allowed_tts_engines: policyStringList(obj, 'allowed_tts_engines', DEFAULT_TTS_ENGINES),
    required_sample_rates: policyRateList(obj, 'required_sample_rates', DEFAULT_SAMPLE_RATES),
    allowed_codecs: policyStringList(obj, 'allowed_codecs', DEFAULT_CODECS),
    min_battery_pct: policyMinBattery(obj),
    require_healthy: policyBool(obj, 'require_healthy', true),
    strict: policyBool(obj, 'strict', true),
  });
}

function parseSlotOwnerField(obj: object, key: string): SlotOwner {
  const val = ownProp(obj, key);
  if (typeof val === 'string' && isSlotOwner(val)) return val;
  throw new SpeechSlotError(`invalid ${key} '${String(val)}'`);
}

function requireGatewayTurnAuthority(raw: unknown): TurnAuthority {
  const value = raw === undefined ? TURN_AUTHORITY : raw;
  if (value !== TURN_AUTHORITY) throw new SpeechSlotError(TURN_AUTHORITY_INVARIANT_MSG);
  return TURN_AUTHORITY;
}

function parseAssignmentSampleRate(raw: unknown): number {
  const value = raw === undefined ? 16000 : raw;
  if (!isPositiveSafeInt(value)) {
    throw new SpeechSlotError(`invalid sample_rate '${String(value)}'`);
  }
  return value;
}

function parseAssignmentEncoding(raw: unknown): string {
  const value = raw === undefined ? 'pcm16' : raw;
  if (!isValidEncoding(value)) throw new SpeechSlotError(`invalid audio encoding '${String(value)}'`);
  return value;
}

export function createSlotAssignment(input: SlotAssignmentInput): SlotAssignment {
  if (!isPlainObject(input)) throw new SpeechSlotError('invalid slot assignment');
  const own = { ...input };
  const stt_owner = parseSlotOwnerField(input, 'stt_owner');
  const tts_owner = parseSlotOwnerField(input, 'tts_owner');
  const turn_authority = requireGatewayTurnAuthority(ownProp(input, 'turn_authority'));
  const sample_rate = parseAssignmentSampleRate(ownProp(input, 'sample_rate'));
  const codec = parseAssignmentEncoding(own.codec);
  const fallback_reasons = policyStringList(input, 'fallback_reasons', []);
  return Object.freeze({
    stt_owner,
    tts_owner,
    turn_authority,
    stt_engine: optionalOfferString(ownProp(input, 'stt_engine'), 'stt_engine must be a string or null'),
    tts_engine: optionalOfferString(ownProp(input, 'tts_engine'), 'tts_engine must be a string or null'),
    sample_rate,
    codec,
    fallback_reasons,
    suppress_binary_pcm: tts_owner === 'client',
  });
}

function healthBlockers(offer: SpeechCapabilityOffer, policy: NegotiationPolicy): string[] {
  if (!policy.require_healthy) return [];
  const blockers: string[] = [];
  if (!offer.healthy) blockers.push('device:unhealthy');
  if (offer.thermal_throttled) blockers.push('device:thermal_throttled');
  return blockers;
}

function deviceBlockers(offer: SpeechCapabilityOffer, policy: NegotiationPolicy): string[] {
  const blockers = healthBlockers(offer, policy);
  if (offer.battery_pct !== null && offer.battery_pct < policy.min_battery_pct) {
    blockers.push(
      `device:low_battery(${offer.battery_pct.toFixed(1)}<${policy.min_battery_pct.toFixed(1)})`,
    );
  }
  return blockers;
}

function engineRejection(
  slot: SpeechSlot,
  allowClient: boolean,
  engine: string | null,
  allowedEngines: readonly string[],
): string | null {
  if (!allowClient) return `${slot}:gateway(policy_disabled)`;
  if (engine === null) return `${slot}:gateway(no_client_engine)`;
  return allowedEngines.includes(engine) ? null : `${slot}:gateway(engine_disallowed:${engine})`;
}

function slotFallbackDetail(transportOk: boolean, blockers: readonly string[]): string | null {
  if (blockers.length > 0) return blockers.join(',');
  return transportOk ? null : 'transport_incompatible';
}

function negotiateSlot(
  slot: SpeechSlot,
  allowClient: boolean,
  engine: string | null,
  allowedEngines: readonly string[],
  transportOk: boolean,
  blockers: readonly string[],
): [SlotOwner, string | null, string] {
  const rejected = engineRejection(slot, allowClient, engine, allowedEngines);
  if (rejected !== null) return ['gateway', null, rejected];
  const detail = slotFallbackDetail(transportOk, blockers);
  if (detail !== null) return ['gateway', null, `${slot}:gateway(${detail})`];
  return ['client', engine, `${slot}:client(${engine})`];
}

function resolveStrict(policy: NegotiationPolicy, options?: { strict?: boolean }): boolean {
  const override = isPlainObject(options) ? ownProp(options, 'strict') : undefined;
  return typeof override === 'boolean' ? override : policy.strict;
}

function checkTurnAuthority(requested: string, strict: boolean, reasons: string[]): boolean {
  if (requested === TURN_AUTHORITY) return false;
  if (strict) throw new SpeechSlotError(TURN_AUTHORITY_INVARIANT_MSG);
  reasons.push(`turn_authority:denied(${requested})->${TURN_AUTHORITY}`);
  return true;
}

function intersectAllowed<T>(offered: readonly T[], allowed: readonly T[]): T[] {
  return allowed.length > 0 ? offered.filter((item) => allowed.includes(item)) : [...offered];
}

function transportBlockers(
  offer: SpeechCapabilityOffer,
  policy: NegotiationPolicy,
  matchingRates: readonly number[],
  matchingCodecs: readonly string[],
): { blockers: string[]; transportOk: boolean } {
  const blockers = deviceBlockers(offer, policy);
  if (matchingRates.length === 0) blockers.push('sample_rate:unsupported');
  if (matchingCodecs.length === 0) blockers.push('codec:unsupported');
  return { blockers, transportOk: matchingRates.length > 0 && matchingCodecs.length > 0 };
}

function firstOr<T>(primary: readonly T[], secondary: readonly T[], fallback: T): T {
  if (primary.length > 0) return primary[0]!;
  return secondary.length > 0 ? secondary[0]! : fallback;
}

export function negotiateSpeechSlots(
  offerInput: SpeechCapabilityOffer | SpeechCapabilityOfferInput,
  policyInput?: NegotiationPolicyInput,
  options?: { strict?: boolean },
): NegotiationResult {
  const offer = createSpeechCapabilityOffer(offerInput);
  const policy = createNegotiationPolicy(policyInput);
  const reasons: string[] = [];
  const turn_authority_denied = checkTurnAuthority(
    offer.requested_turn_authority,
    resolveStrict(policy, options),
    reasons,
  );
  const offerRates = effectiveSampleRates(offer);
  const matchingRates = intersectAllowed(offerRates, policy.required_sample_rates);
  const matchingCodecs = intersectAllowed(offer.codecs, policy.allowed_codecs);
  const { blockers, transportOk } = transportBlockers(offer, policy, matchingRates, matchingCodecs);
  const [stt_owner, stt_engine, sttReason] = negotiateSlot(
    'stt',
    policy.allow_client_stt,
    offer.stt_engine,
    policy.allowed_stt_engines,
    transportOk,
    blockers,
  );
  const [tts_owner, tts_engine, ttsReason] = negotiateSlot(
    'tts',
    policy.allow_client_tts,
    offer.tts_engine,
    policy.allowed_tts_engines,
    transportOk,
    blockers,
  );
  reasons.push(sttReason, ttsReason);
  const assignment = createSlotAssignment({
    stt_owner,
    tts_owner,
    turn_authority: TURN_AUTHORITY,
    stt_engine,
    tts_engine,
    sample_rate: firstOr(matchingRates, offerRates, 16000),
    codec: firstOr(matchingCodecs, offer.codecs, 'pcm16'),
  });
  return Object.freeze({
    assignment,
    turn_authority: TURN_AUTHORITY,
    turn_authority_denied,
    reasons: Object.freeze(reasons),
  });
}

export function negotiateSpeechSlotsJson(
  offerJson: string,
  policyInput?: NegotiationPolicyInput,
  options?: { strict?: boolean },
): NegotiationResult {
  const offer = parseSpeechCapabilityOffer(offerJson);
  return negotiateSpeechSlots(offer, policyInput, options);
}

export interface ClientSttOptions {
  isFinal?: boolean;
  confidence?: number | null;
  cohortId?: number | null;
}

export function serializeSpeechCapabilityOffer(offer: SpeechCapabilityOffer): WireSpeechCapabilityOffer {
  return {
    client_kind: offer.client_kind,
    stt_engine: offer.stt_engine,
    tts_engine: offer.tts_engine,
    codecs: [...offer.codecs],
    sample_rate: offer.sample_rate,
    sample_rates: [...offer.sample_rates],
    requested_turn_authority: offer.requested_turn_authority,
    healthy: offer.healthy,
    battery_pct: offer.battery_pct,
    thermal_throttled: offer.thermal_throttled,
  };
}

function parseSttText(text: unknown): string | null {
  if (typeof text !== 'string') return null;
  const trimmed = text.trim();
  return trimmed.length > 0 && [...trimmed].length <= MAX_CLIENT_STT_CHARS ? trimmed : null;
}

function parseOptionalIsFinal(options: object): boolean | null {
  const raw = ownProp(options, 'isFinal');
  if (raw === undefined) return true;
  return typeof raw === 'boolean' ? raw : null;
}

function isValidSttConfidence(value: unknown): value is number | null | undefined {
  return value === undefined || value === null || isUnitInterval(value);
}

function isValidSttCohortId(value: unknown): value is number | null | undefined {
  return value === undefined || value === null || (isNonNegInt(value) && value <= 0xffffffff);
}

function buildSttControl(
  trimmed: string,
  isFinal: boolean,
  confidence: number | null | undefined,
  cohortId: number | null | undefined,
): Extract<ClientControl, { type: 'client_stt' }> {
  return {
    type: 'client_stt',
    is_final: isFinal,
    text: trimmed,
    ...(confidence !== undefined ? { confidence } : {}),
    ...(cohortId !== undefined ? { cohort_id: cohortId } : {}),
  };
}

function finishSttControl(
  trimmed: string,
  isFinal: boolean,
  confidence: unknown,
  cohortId: unknown,
): Extract<ClientControl, { type: 'client_stt' }> | null {
  if (!isValidSttConfidence(confidence) || !isValidSttCohortId(cohortId)) return null;
  return buildSttControl(trimmed, isFinal, confidence, cohortId);
}

export function clientSttControl(
  text: string,
  options: ClientSttOptions = {},
): Extract<ClientControl, { type: 'client_stt' }> | null {
  const trimmed = parseSttText(text);
  if (trimmed === null || !isPlainObject(options)) return null;
  const isFinal = parseOptionalIsFinal(options);
  if (isFinal === null) return null;
  return finishSttControl(trimmed, isFinal, ownProp(options, 'confidence'), ownProp(options, 'cohortId'));
}

export function serializeNegotiationResult(result: NegotiationResult): SerializedNegotiationResult {
  return {
    assignment: {
      stt_owner: result.assignment.stt_owner,
      tts_owner: result.assignment.tts_owner,
      turn_authority: result.assignment.turn_authority,
      stt_engine: result.assignment.stt_engine,
      tts_engine: result.assignment.tts_engine,
      sample_rate: result.assignment.sample_rate,
      codec: result.assignment.codec,
      fallback_reasons: [...result.assignment.fallback_reasons],
      suppress_binary_pcm: result.assignment.suppress_binary_pcm,
    },
    turn_authority: result.turn_authority,
    turn_authority_denied: result.turn_authority_denied,
    reasons: [...result.reasons],
  };
}

function parseSpeechSlot(slot: unknown): SpeechSlot {
  if (typeof slot === 'string' && isSpeechSlot(slot)) return slot;
  throw new SpeechSlotError(
    `invalid speech slot '${String(slot)}'; expected one of ${JSON.stringify(SPEECH_SLOTS)}`,
  );
}

function requireFallbackReason(reason: unknown): string {
  const clean = typeof reason === 'string' ? reason.trim() : '';
  if (!clean) throw new SpeechSlotError('fallback reason must be non-empty');
  return clean;
}

export function fallbackSlotToGateway(
  assignment: SlotAssignment,
  slot: string,
  reason: string,
): SlotAssignment {
  if (!isPlainObject(assignment)) throw new SpeechSlotError('invalid slot assignment');
  const validSlot = parseSpeechSlot(slot);
  const cleanReason = requireFallbackReason(reason);
  requireGatewayTurnAuthority(ownProp(assignment, 'turn_authority'));
  const entry = `${validSlot}:${cleanReason}`;
  const patch = validSlot === 'stt'
    ? { stt_owner: 'gateway', stt_engine: null }
    : { tts_owner: 'gateway', tts_engine: null };
  return createSlotAssignment({
    ...assignment,
    ...patch,
    turn_authority: TURN_AUTHORITY,
    fallback_reasons: [...assignment.fallback_reasons, entry],
  });
}

export class SpeechSlotSession {
  readonly initialResult: NegotiationResult;
  private current: SlotAssignment;

  private constructor(initialResult: NegotiationResult) {
    this.initialResult = initialResult;
    this.current = initialResult.assignment;
  }

  static start(
    offerInput: SpeechCapabilityOffer | SpeechCapabilityOfferInput,
    policyInput?: NegotiationPolicyInput,
    options?: { strict?: boolean },
  ): SpeechSlotSession {
    return new SpeechSlotSession(negotiateSpeechSlots(offerInput, policyInput, options));
  }

  get assignment(): SlotAssignment {
    return this.current;
  }

  get suppressBinaryPcm(): boolean {
    return this.current.suppress_binary_pcm;
  }

  get skipGatewayStt(): boolean {
    return this.current.stt_owner === 'client';
  }

  get skipGatewayTts(): boolean {
    return this.current.tts_owner === 'client';
  }

  get turnAuthority(): TurnAuthority {
    return this.current.turn_authority;
  }

  handoffSlotToGateway(slot: string, reason: string): SlotAssignment {
    this.current = fallbackSlotToGateway(this.current, slot, reason);
    return this.current;
  }

  failClosedAllToGateway(reason: string): SlotAssignment {
    const cleanReason = requireFallbackReason(reason);
    if (this.current.stt_owner === 'client') {
      this.current = fallbackSlotToGateway(this.current, 'stt', cleanReason);
    }
    if (this.current.tts_owner === 'client') {
      this.current = fallbackSlotToGateway(this.current, 'tts', cleanReason);
    }
    return this.current;
  }
}
