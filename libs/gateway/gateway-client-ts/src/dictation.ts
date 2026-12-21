/**
 * /: the hold-to-talk dictation frames.
 *
 * Both are OPTIONAL protocol-5 additions (master is protocol 5, no bump): a
 * gateway without the mode refuses the control and never streams the partial;
 * a client without the key never sends it. The typed `ClientControl` /
 * `ServerEvent` unions are generated from the Rust protocol crate and gain
 * these variants when the gateway slice lands; until then this module is the
 * shape, kept apart so the generated files stay untouched.
 */

import {
  hasLoneSurrogate,
  hasUnsafeControlOrInvisible,
  hasUnsafeMultilineControlOrInvisible,
  isBoundedUtf8Word,
  isPlainObject,
  normalizeBoundedInlineText,
  normalizeBoundedMultilineText,
  ownProp,
  utf8ByteLength,
} from '#textBoundary';

export type DictationHoldState = 'pressed' | 'released';

/** t2t's shape: the element that had focus when the key went down, so the
 * insert can refuse a target that moved. pid + bundle id only (no AX grant
 * needed); the AX element identity is the screen agent's to add. */
export type DictationFocusIdentity = {
  pid: number;
  bundle_id: string | null;
  captured_at_ms: number;
};

export type DictationDeliveryMode = 'literal' | 'clean_paste' | 'review';

export type DictationHoldControl = {
  type: 'dictation_hold';
  state: DictationHoldState;
  /** Raw means literal: the word-preserving cleanup is off unless the
   * shortcut's config says otherwise. */
  literal: boolean;
  focus?: DictationFocusIdentity;
  /**: `remote` when the hold's capture is fed from outside the
   * client (`vulpine-glyphctl dictation feed`); absent = the client's microphone. */
  source?: DictationHoldSource;
  /**: 3-mode delivery (`literal` | `clean_paste` | `review`). */
  delivery?: DictationDeliveryMode;
  /**: opt-in to bypass the 12-cue restart gate and run LLM tidy. */
  always_llm_tidy?: boolean;
};

/**: where a hold's capture comes from (protocol `DictationHoldSource`). */
export type DictationHoldSource = 'mic' | 'remote';

export type DictationHoldOptions = {
  literal?: boolean;
  focus?: DictationFocusIdentity | null;
  source?: DictationHoldSource | null;
  delivery?: DictationDeliveryMode | null;
  alwaysLlmTidy?: boolean | null;
};

const DELIVERY_MODES: readonly DictationDeliveryMode[] = ['literal', 'clean_paste', 'review'];
const REVIEW_CHOICES: readonly DictationReviewChoice[] = ['send', 'plain', 'scratch', 'timeout'];
const ERASE_OUTCOMES = ['erased', 'refused', 'unverified', 'interrupted', 'failed'] as const;
const REFUSAL_WORD = /^[a-z][a-z0-9_]{0,63}$/;
const BUNDLE_ID = /^[A-Za-z0-9][A-Za-z0-9._-]{0,254}$/;
const MAX_DICTATION_REQUEST_ID_CHARS = 128;
const MAX_DICTATION_REQUEST_ID_BYTES = 256;
const MAX_DICTATION_INBOUND_TEXT_BYTES = 64_000;
const MAX_DICTATION_TIDY_TEXT_CHARS = 4_000;
const MAX_DICTATION_TIDY_TEXT_BYTES = 16_000;
const MAX_DICTATION_STYLE_CHARS = 32;
const MAX_DICTATION_STYLE_BYTES = 64;
const MAX_DICTATION_LABEL_CHARS = 128;
const MAX_DICTATION_LABEL_BYTES = 256;
const MAX_U32 = 0xffff_ffff;

function isNonNegSafeInt(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
}

function isU32(value: unknown): value is number {
  return isNonNegSafeInt(value) && value <= MAX_U32;
}

function parseDeliveryMode(value: unknown): DictationDeliveryMode | undefined {
  return DELIVERY_MODES.find((candidate) => candidate === value);
}

function isValidDictationRequestId(value: unknown): value is string {
  return isBoundedUtf8Word(value, MAX_DICTATION_REQUEST_ID_CHARS, MAX_DICTATION_REQUEST_ID_BYTES)
    && !/\s/.test(value);
}

function isValidDictationLabelId(value: unknown): value is string {
  return isBoundedUtf8Word(value, MAX_DICTATION_LABEL_CHARS, MAX_DICTATION_LABEL_BYTES)
    && !/\s/.test(value);
}

function isSafeInboundDictationText(value: unknown): value is string {
  return typeof value === 'string'
    && utf8ByteLength(value) <= MAX_DICTATION_INBOUND_TEXT_BYTES
    && !hasUnsafeMultilineControlOrInvisible(value)
    && !hasLoneSurrogate(value);
}

function isValidFocusBundle(value: unknown): value is string | null {
  return value === null || (typeof value === 'string' && BUNDLE_ID.test(value));
}

function hasValidFocusTiming(value: object): { pid: number; capturedAt: number } | null {
  const pid = ownProp(value, 'pid');
  const capturedAt = ownProp(value, 'captured_at_ms');
  return isNonNegSafeInt(pid) && isNonNegSafeInt(capturedAt) ? { pid, capturedAt } : null;
}

function normalizeDictationFocus(value: unknown): DictationFocusIdentity | null {
  if (!isPlainObject(value)) return null;
  const timing = hasValidFocusTiming(value);
  const bundleId = ownProp(value, 'bundle_id');
  if (timing === null || !isValidFocusBundle(bundleId)) return null;
  return { pid: timing.pid, bundle_id: bundleId, captured_at_ms: timing.capturedAt };
}

function isValidDictationStyleWord(trimmed: string): boolean {
  return [...trimmed].length <= MAX_DICTATION_STYLE_CHARS
    && utf8ByteLength(trimmed) <= MAX_DICTATION_STYLE_BYTES
    && !/\s/.test(trimmed);
}

function normalizeOptionalDictationStyle(value: unknown): string | undefined | null {
  if (value === undefined || value === null) return undefined;
  if (typeof value !== 'string' || hasUnsafeControlOrInvisible(value) || hasLoneSurrogate(value)) return null;
  const trimmed = value.trim();
  if (trimmed.length === 0) return undefined;
  return isValidDictationStyleWord(trimmed) ? trimmed : null;
}

function applyPressedOptions(control: DictationHoldControl, opts: object): void {
  // Only the press names source/delivery/always_llm_tidy; the gateway reads them there.
  if (ownProp(opts, 'source') === 'remote') control.source = 'remote';
  const delivery = parseDeliveryMode(ownProp(opts, 'delivery'));
  if (delivery !== undefined) control.delivery = delivery;
  const alwaysLlmTidy = ownProp(opts, 'alwaysLlmTidy');
  if (typeof alwaysLlmTidy === 'boolean') control.always_llm_tidy = alwaysLlmTidy;
}

function resolveLiteralFlag(opts: object | null): boolean {
  if (opts === null) return true;
  const raw = ownProp(opts, 'literal');
  return typeof raw === 'boolean' ? raw : true;
}

function applyHoldOptions(control: DictationHoldControl, state: DictationHoldState, opts: object): void {
  const focus = normalizeDictationFocus(ownProp(opts, 'focus'));
  if (focus !== null) control.focus = focus;
  if (state === 'pressed') applyPressedOptions(control, opts);
}

export function encodeDictationHold(state: DictationHoldState, options: DictationHoldOptions = {}): DictationHoldControl {
  const opts = isPlainObject(options) ? options : null;
  const control: DictationHoldControl = { type: 'dictation_hold', state, literal: resolveLiteralFlag(opts) };
  if (opts !== null) applyHoldOptions(control, state, opts);
  return control;
}

function parseStrictHoldFocus(raw: unknown): { ok: true; focus?: DictationFocusIdentity } | { ok: false } {
  if (raw === undefined || raw === null) return { ok: true };
  const clean = normalizeDictationFocus(raw);
  return clean ? { ok: true, focus: clean } : { ok: false };
}

function isValidOptionalHoldSource(raw: unknown): boolean {
  return raw === undefined || raw === null || raw === 'mic' || raw === 'remote';
}

function isValidOptionalHoldDelivery(raw: unknown): boolean {
  return raw === undefined || raw === null || parseDeliveryMode(raw) !== undefined;
}

function isValidOptionalHoldBool(raw: unknown): boolean {
  return raw === undefined || raw === null || typeof raw === 'boolean';
}

function isValidStrictHoldPressedFields(opts: object): boolean {
  return isValidOptionalHoldSource(ownProp(opts, 'source'))
    && isValidOptionalHoldDelivery(ownProp(opts, 'delivery'))
    && isValidOptionalHoldBool(ownProp(opts, 'alwaysLlmTidy'));
}

function parseStrictHoldOptions(options: unknown): { opts: object; literal: boolean; focus?: DictationFocusIdentity } | null {
  if (options !== undefined && !isPlainObject(options)) return null;
  const opts: object = options ?? {};
  const rawLiteral = ownProp(opts, 'literal');
  if (rawLiteral !== undefined && typeof rawLiteral !== 'boolean') return null;
  const focus = parseStrictHoldFocus(ownProp(opts, 'focus'));
  if (!focus.ok || !isValidStrictHoldPressedFields(opts)) return null;
  return { opts, literal: rawLiteral ?? true, focus: focus.focus };
}

export function buildDictationHoldControl(state: unknown, options: unknown = {}): DictationHoldControl | null {
  if (state !== 'pressed' && state !== 'released') return null;
  const parsed = parseStrictHoldOptions(options);
  if (!parsed) return null;
  const control: DictationHoldControl = { type: 'dictation_hold', state, literal: parsed.literal };
  if (parsed.focus) control.focus = parsed.focus;
  if (state === 'pressed') applyPressedOptions(control, parsed.opts);
  return control;
}

export type DictationPartial = {
  text: string;
  sessionId: string | null;
  /**: present only while the loadout streams the hold
   * (`[dictation] stream`): how much of `text` is settled. */
  stableChars?: number;
};

function isEventType(event: unknown, type: string): event is object {
  return isPlainObject(event) && ownProp(event, 'type') === type;
}

function parseStableChars(value: unknown, text: string): number | undefined {
  return isNonNegSafeInt(value) && value <= [...text].length ? value : undefined;
}

function applyOptionalStableChars(partial: DictationPartial, event: object): DictationPartial {
  const stableChars = parseStableChars(ownProp(event, 'stable_chars'), partial.text);
  if (stableChars !== undefined) partial.stableChars = stableChars;
  return partial;
}

function parseProofBinding(value: unknown): 'range' | 'epoch' | null {
  return value === 'range' || value === 'epoch' ? value : null;
}

function parseProofMetrics(proof: object): { location: number; length: number; chars: number } | null {
  const location = ownProp(proof, 'location');
  const length = ownProp(proof, 'length');
  const chars = ownProp(proof, 'chars');
  if (!isNonNegSafeInt(location) || !isNonNegSafeInt(length)) return null;
  return isU32(chars) ? { location, length, chars } : null;
}

function normalizeInsertProof(proof: unknown): DictationInsertProof | null {
  if (!isPlainObject(proof)) return null;
  const receiptId = ownProp(proof, 'receipt_id');
  const textProvable = ownProp(proof, 'text_provable');
  if (!isValidDictationLabelId(receiptId) || typeof textProvable !== 'boolean') return null;
  const binding = parseProofBinding(ownProp(proof, 'binding'));
  const metrics = parseProofMetrics(proof);
  if (binding === null || metrics === null) return null;
  return { receipt_id: receiptId, ...metrics, text_provable: textProvable, binding };
}

/** The gateway's `dictation_partial` while the key is held; `null` for every
 * other frame, so the caller can try it before the typed dispatch chain. */
export function parseDictationPartial(event: unknown): DictationPartial | null {
  if (!isEventType(event, 'dictation_partial')) return null;
  const text = ownProp(event, 'text');
  if (!isSafeInboundDictationText(text)) return null;
  const sessionId = ownProp(event, 'session_id');
  const cleanSessionId = isBoundedUtf8Word(sessionId, 64, 256) && !/\s/.test(sessionId) ? sessionId : null;
  return applyOptionalStableChars({ text, sessionId: cleanSessionId }, event);
}

// --- /: the settle, the review, the insert proof ---------------------

/** A settled dictation (`dictation_text`). `source: hold` = this client types it. */
export type DictationSettled = {
  requestId: string;
  text: string;
  literal: boolean;
  source: 'hold' | 'verb';
  /**: present (true) only when the hold streamed (`stream`). */
  streamed?: true;
  /**: present (true) only when the dictation ended on "send it" / "enter" / "niner over":
   * the words came without it, and Enter is pressed after the insert. */
  submit?: true;
  /**: resolved delivery mode (`literal` | `clean_paste` | `review`). */
  delivery?: DictationDeliveryMode;
  /**: true when focus changed during the hold; do not auto-paste, show Copy fallback. */
  focusLost?: true;
  expectedBundleId?: string;
  actualBundleId?: string;
};

export type DictationReviewChoice = 'send' | 'plain' | 'scratch' | 'timeout';

/** The gateway's deletion-only guard over one tidy. */
export type DictationTidyVerdict = {
  keptWordRatio: number;
  deletionsOnly: boolean;
  passed: boolean;
  reason: string | null;
  source: string | null;
};

/** `style`: — the style the gateway applied, when its reply
 * says (optional; an older gateway omits it and the client shows `auto`). */
export type DictationTidy = { requestId: string; text: string; guard: DictationTidyVerdict; style?: string };

/** The screen agent's insert receipt, relayed as `dictation_inserted.proof`. */
export type DictationInsertProof = {
  receipt_id: string;
  location: number;
  length: number;
  chars: number;
  text_provable: boolean;
  binding: 'range' | 'epoch';
};

function frameOf(event: unknown, type: string): { frame: object; requestId: string } | null {
  if (!isEventType(event, type)) return null;
  const requestId = ownProp(event, 'request_id');
  return isValidDictationRequestId(requestId) ? { frame: event, requestId } : null;
}

function parseSettledSource(value: unknown): 'hold' | 'verb' | null {
  return value === 'verb' || value === 'hold' ? value : null;
}

function applySettledFlags(settled: DictationSettled, frame: object): void {
  if (isPlainObject(ownProp(frame, 'stream'))) settled.streamed = true;
  if (ownProp(frame, 'submit') === true) settled.submit = true;
  if (ownProp(frame, 'focus_lost') === true) settled.focusLost = true;
}

function applySettledMetadata(settled: DictationSettled, frame: object): void {
  const delivery = parseDeliveryMode(ownProp(frame, 'delivery'));
  if (delivery !== undefined) settled.delivery = delivery;
  const expected = validBundleId(ownProp(frame, 'expected_bundle_id'));
  if (expected !== undefined) settled.expectedBundleId = expected;
  const actual = validBundleId(ownProp(frame, 'actual_bundle_id'));
  if (actual !== undefined) settled.actualBundleId = actual;
}

export function parseDictationText(event: unknown): DictationSettled | null {
  const matched = frameOf(event, 'dictation_text');
  if (matched === null) return null;
  const text = ownProp(matched.frame, 'text');
  const source = parseSettledSource(ownProp(matched.frame, 'source'));
  const rawLiteral = ownProp(matched.frame, 'literal');
  if (!isSafeInboundDictationText(text) || source === null) return null;
  if (rawLiteral !== undefined && typeof rawLiteral !== 'boolean') return null;
  const settled: DictationSettled = {
    requestId: matched.requestId,
    text,
    literal: rawLiteral !== false,
    source,
  };
  applySettledFlags(settled, matched.frame);
  applySettledMetadata(settled, matched.frame);
  return settled;
}

function parseRatio(value: unknown): number {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0 ? value : 0;
}

function parseTidyGuard(guard: object): DictationTidyVerdict {
  return {
    keptWordRatio: parseRatio(ownProp(guard, 'kept_word_ratio')),
    deletionsOnly: ownProp(guard, 'deletions_only') === true,
    passed: ownProp(guard, 'passed') === true,
    reason: normalizeBoundedInlineText(ownProp(guard, 'reason'), MAX_DICTATION_LABEL_CHARS, MAX_DICTATION_LABEL_BYTES),
    source: normalizeBoundedInlineText(ownProp(guard, 'source'), MAX_DICTATION_LABEL_CHARS, MAX_DICTATION_LABEL_BYTES),
  };
}

function buildDictationTidy(requestId: string, text: string, guard: object, frame: object): DictationTidy {
  const tidy: DictationTidy = { requestId, text, guard: parseTidyGuard(guard) };
  const style = normalizeOptionalDictationStyle(ownProp(frame, 'style'));
  if (typeof style === 'string') tidy.style = style;
  return tidy;
}

export function parseDictationTidy(event: unknown): DictationTidy | null {
  const matched = frameOf(event, 'dictation_tidy');
  if (matched === null) return null;
  const text = ownProp(matched.frame, 'text');
  const guard = ownProp(matched.frame, 'guard');
  if (!isSafeInboundDictationText(text) || !isPlainObject(guard)) return null;
  return buildDictationTidy(matched.requestId, text, guard, matched.frame);
}

export function parseDictationReview(event: unknown): { requestId: string; choice: DictationReviewChoice } | null {
  const matched = frameOf(event, 'dictation_review');
  if (matched === null) return null;
  const rawChoice = ownProp(matched.frame, 'choice');
  const choice = REVIEW_CHOICES.find((candidate) => candidate === rawChoice);
  return choice === undefined ? null : { requestId: matched.requestId, choice };
}

export function parseEraseLastInsert(event: unknown): { requestId: string; receiptId: string } | null {
  const matched = frameOf(event, 'erase_last_insert');
  if (matched === null) return null;
  const receiptId = ownProp(matched.frame, 'receipt_id');
  return isValidDictationLabelId(receiptId) ? { requestId: matched.requestId, receiptId } : null;
}

/** The agent's write receipt's `proof`, when it is whole; anything else is null. */
export function insertProofFrom(receipt: unknown): DictationInsertProof | null {
  if (!isPlainObject(receipt)) return null;
  return normalizeInsertProof(ownProp(receipt, 'proof'));
}

export function buildDictationTidyRequestControl(
  requestId: unknown,
  text: unknown,
  style?: unknown,
  alwaysLlmTidy?: unknown,
): {
  type: 'dictation_tidy_request';
  request_id: string;
  text: string;
  style?: string;
  always_llm_tidy?: boolean;
} | null {
  if (!isValidDictationRequestId(requestId)) return null;
  const cleanText = normalizeBoundedMultilineText(text, MAX_DICTATION_TIDY_TEXT_CHARS, MAX_DICTATION_TIDY_TEXT_BYTES);
  if (!cleanText) return null;
  const cleanStyle = normalizeOptionalDictationStyle(style);
  if (cleanStyle === null) return null;
  if (alwaysLlmTidy !== undefined && alwaysLlmTidy !== null && typeof alwaysLlmTidy !== 'boolean') return null;
  return {
    type: 'dictation_tidy_request',
    request_id: requestId,
    text: cleanText,
    ...(cleanStyle !== undefined ? { style: cleanStyle } : {}),
    ...(typeof alwaysLlmTidy === 'boolean' ? { always_llm_tidy: alwaysLlmTidy } : {}),
  };
}

export function buildDictationReviewControl(
  requestId: unknown,
  choice: unknown,
): { type: 'dictation_review'; request_id: string; choice: DictationReviewChoice } | null {
  if (!isValidDictationRequestId(requestId)) return null;
  const validChoice = REVIEW_CHOICES.find((candidate) => candidate === choice);
  return validChoice === undefined ? null : { type: 'dictation_review', request_id: requestId, choice: validChoice };
}

export function buildDictationInsertedControl(
  requestId: unknown,
  proof: unknown,
): { type: 'dictation_inserted'; request_id: string; proof: DictationInsertProof } | null {
  if (!isValidDictationRequestId(requestId)) return null;
  const cleanProof = normalizeInsertProof(proof);
  if (!cleanProof) return null;
  return { type: 'dictation_inserted', request_id: requestId, proof: cleanProof };
}

function parseOptionalRefusalBundle(raw: unknown): { ok: true; value?: string } | { ok: false } {
  if (raw === undefined) return { ok: true };
  return typeof raw === 'string' && BUNDLE_ID.test(raw) ? { ok: true, value: raw } : { ok: false };
}

export function buildDictationInsertRefusedControl(
  requestId: unknown,
  refusal: unknown,
): {
  type: 'dictation_inserted';
  request_id: string;
  refused: { reason: string; expected?: string; actual?: string };
} | null {
  if (!isValidDictationRequestId(requestId) || !isPlainObject(refusal)) return null;
  const rawReason = ownProp(refusal, 'reason');
  if (typeof rawReason !== 'string' || !REFUSAL_WORD.test(rawReason)) return null;
  const expected = parseOptionalRefusalBundle(ownProp(refusal, 'expected'));
  const actual = parseOptionalRefusalBundle(ownProp(refusal, 'actual'));
  if (!expected.ok || !actual.ok) return null;
  return {
    type: 'dictation_inserted',
    request_id: requestId,
    refused: {
      reason: rawReason,
      ...(expected.value !== undefined ? { expected: expected.value } : {}),
      ...(actual.value !== undefined ? { actual: actual.value } : {}),
    },
  };
}

export function buildDictationErasedControl(
  requestId: unknown,
  receipt: unknown,
): ReturnType<typeof encodeDictationErased> | null {
  if (!isValidDictationRequestId(requestId)) return null;
  return encodeDictationErased(requestId, receipt);
}

/**
 * (the delivery race, 2026-10-04): the screen agent refused the
 * hold's insert at the moment of typing — `target_changed_app` when the
 * frontmost app is no longer the one the key went down on, or any other of
 * its refusal words. Reason words and bundle ids only, never the words.
 */
export type DictationInsertRefusal = {
  reason: string;
  /** The key-down app's bundle id. */
  expected?: string;
  /** The app in front when the agent refused. */
  actual?: string;
};

/** The gateway feature that says it reads `dictation_inserted { refused }`
 * (in `GATEWAY_FEATURES` since 2026-10-04, the hello fixture's
 * `server_hello.features`). A gateway whose hello lacks it would refuse a
 * proof-less `dictation_inserted` as an invalid control frame, so to it the
 * refusal stays on the chip and in the client's diagnostics. */
export const DICTATION_INSERT_REFUSED_FEATURE = 'dictation_insert_refused';

function validBundleId(value: unknown): string | undefined {
  return typeof value === 'string' && BUNDLE_ID.test(value) ? value : undefined;
}

function bundleOf(value: unknown): string | undefined {
  const bundle = isPlainObject(value) ? ownProp(value, 'bundle_id') : value;
  return validBundleId(bundle);
}

function validRefusalWord(value: unknown): string {
  return typeof value === 'string' && REFUSAL_WORD.test(value) ? value : 'insert_failed';
}

function resolveActualBundle(receipt: object, reason: string): string | undefined {
  const explicit = bundleOf(ownProp(receipt, 'actual'));
  if (explicit !== undefined) return explicit;
  return reason === 'target_changed_app' ? bundleOf(ownProp(receipt, 'bundle_id')) : undefined;
}

function isTypedReceipt(receipt: object): boolean {
  return ownProp(receipt, 'ok') === true || insertProofFrom(receipt) !== null;
}

function attachRefusalBundles(
  refusal: DictationInsertRefusal,
  receipt: object,
  expectedBundle?: string | null,
): DictationInsertRefusal {
  const expected = bundleOf(ownProp(receipt, 'expected')) ?? bundleOf(expectedBundle);
  const actual = resolveActualBundle(receipt, refusal.reason);
  if (expected !== undefined) refusal.expected = expected;
  if (actual !== undefined) refusal.actual = actual;
  return refusal;
}

/** The agent's write receipt as a refusal, or `null` when it typed (`ok`, or
 * a proof). `expectedBundle` is the key-down focus the request pinned, used
 * when the agent's answer does not echo it. An unreadable reason is
 * `insert_failed`. */
export function insertRefusalFrom(receipt: unknown, expectedBundle?: string | null): DictationInsertRefusal | null {
  const r: object = isPlainObject(receipt) ? receipt : {};
  if (isTypedReceipt(r)) return null;
  const refusal: DictationInsertRefusal = { reason: validRefusalWord(ownProp(r, 'reason')) };
  return attachRefusalBundles(refusal, r, expectedBundle);
}

/** `dictation_inserted` carrying the refusal instead of a proof. */
export function encodeDictationInsertRefused(requestId: string, refusal: DictationInsertRefusal): {
  type: 'dictation_inserted';
  request_id: string;
  refused: { reason: string; expected?: string; actual?: string };
} {
  const src: object = isPlainObject(refusal) ? refusal : {};
  const refused: { reason: string; expected?: string; actual?: string } = {
    reason: validRefusalWord(ownProp(src, 'reason')),
  };
  const expected = validBundleId(ownProp(src, 'expected'));
  const actual = validBundleId(ownProp(src, 'actual'));
  if (expected !== undefined) refused.expected = expected;
  if (actual !== undefined) refused.actual = actual;
  return { type: 'dictation_inserted', request_id: requestId, refused };
}

export type DictationEraseOutcome = (typeof ERASE_OUTCOMES)[number];

type DictationErasedControl = {
  type: 'dictation_erased';
  request_id: string;
  outcome: DictationEraseOutcome;
  reason?: string;
  method?: string;
  binding_reason?: string;
  chars?: number;
  binding_intact?: boolean;
};

function applyErasedTextFields(control: DictationErasedControl, receipt: object): void {
  for (const key of ['reason', 'method', 'binding_reason'] as const) {
    const clean = normalizeBoundedInlineText(ownProp(receipt, key), MAX_DICTATION_LABEL_CHARS, MAX_DICTATION_LABEL_BYTES);
    if (clean !== null) control[key] = clean;
  }
}

function applyErasedOptionalMetrics(control: DictationErasedControl, receipt: object): void {
  const chars = ownProp(receipt, 'chars');
  if (isU32(chars)) control.chars = chars;
  const bindingIntact = ownProp(receipt, 'binding_intact');
  if (typeof bindingIntact === 'boolean') control.binding_intact = bindingIntact;
}

/** The agent's erase receipt as the `dictation_erased` control; an
 * unreadable receipt is `failed` (the gateway then says it could not). */
export function encodeDictationErased(requestId: string, receipt: unknown): DictationErasedControl {
  const r: object = isPlainObject(receipt) ? receipt : {};
  const rawOutcome = ownProp(r, 'outcome');
  const outcome: DictationEraseOutcome = ERASE_OUTCOMES.find((candidate) => candidate === rawOutcome) ?? 'failed';
  const control: DictationErasedControl = { type: 'dictation_erased', request_id: requestId, outcome };
  applyErasedTextFields(control, r);
  applyErasedOptionalMetrics(control, r);
  return control;
}
