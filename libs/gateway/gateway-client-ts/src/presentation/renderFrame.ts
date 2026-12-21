/**
 * (docs/contracts/answer-card.v1.md, addendum 2026-10-14): the
 * render frame as the Client Core relays it. The gateway sends `render` only
 * for a kind this client declared in `render_kinds` and has already checked
 * the body against the kind's closed shape; the Core checks the envelope
 * (id, kind name, status, a body object) and forwards the body untouched.
 * The kind stays a string here: a skin's registry draws the kinds it knows
 * and a fallback card for any other, so a newer gateway never breaks it.
 */
import type { ClientControl, RenderData, RenderReceiptOutcome, RenderReceiptReason, RenderStatus } from '@voidfab/vulpine-protocol';
import { isPlainObject, ownProp } from '../textBoundary';

export interface RenderFrame {
  renderId: string;
  /** A versioned kind id (`bar.v1`, ...); not narrowed, see above. */
  kind: string;
  data: RenderData;
  status: RenderStatus;
  /** How long to keep it, in ms; null = until replaced or dismissed. */
  ttlMs: number | null;
  /** (card.v1): the turn the gateway stamped (the producer's open call's
   * turn); null when absent (an older gateway, the preview door, the
   * gateway-events bar): a log then binds the render to the turn in flight. */
  turnId: string | null;
}

const RENDER_ID = /^[A-Za-z0-9._-]{1,64}$/;
const KIND_ID = /^[a-z][a-z0-9_]{0,31}\.v[0-9]{1,3}$/;
/** A gateway-minted turn id (a UUID today); anything else reads as absent. */
const TURN_ID = /^[A-Za-z0-9._:-]{1,128}$/;

function matchPattern(value: unknown, pattern: RegExp): string | null {
  return typeof value === 'string' && pattern.test(value) ? value : null;
}

function parseRenderStatus(value: unknown): RenderStatus | null {
  return value === 'partial' || value === 'complete' ? value : null;
}

function parsePositiveTtl(value: unknown): number | null {
  if (typeof value !== 'number' || !Number.isSafeInteger(value)) return null;
  return value > 0 ? value : null;
}

function parseRenderData(value: unknown): RenderData | null {
  if (!isPlainObject(value)) return null;
  return /* SAFETY: runtime contract guarantees narrowed type at this boundary */ value as RenderData;
}

function isRenderEvent(event: unknown): event is object {
  return isPlainObject(event) && ownProp(event, 'type') === 'render';
}

function extractRenderIds(event: object): { renderId: string; kind: string } | null {
  const renderId = matchPattern(ownProp(event, 'render_id'), RENDER_ID);
  const kind = matchPattern(ownProp(event, 'kind'), KIND_ID);
  return renderId !== null && kind !== null ? { renderId, kind } : null;
}

function extractRenderBody(event: object): { status: RenderStatus; data: RenderData } | null {
  const status = parseRenderStatus(ownProp(event, 'status'));
  const data = parseRenderData(ownProp(event, 'data'));
  return status !== null && data !== null ? { status, data } : null;
}

/** `{type: 'render', ...}` → its frame, or null when the envelope is malformed. */
export function parseRenderFrame(event: unknown): RenderFrame | null {
  if (!isRenderEvent(event)) return null;
  const ids = extractRenderIds(event);
  if (ids === null) return null;
  const body = extractRenderBody(event);
  if (body === null) return null;
  return {
    renderId: ids.renderId,
    kind: ids.kind,
    data: body.data,
    status: body.status,
    ttlMs: parsePositiveTtl(ownProp(event, 'ttl_ms')),
    turnId: matchPattern(ownProp(event, 'turn_id'), TURN_ID),
  };
}

/**: what a skin did with a render (`drawn`, or a refusal
 * or a drop with its closed reason). */
export type RenderReceipt =
  | { outcome: 'drawn' }
  | { outcome: Exclude<RenderReceiptOutcome, 'drawn'>; reason: RenderReceiptReason };

const RECEIPT_REASONS: readonly RenderReceiptReason[] = [
  'unknown_kind',
  'bad_body',
  'render_failed',
  'bad_envelope',
  'no_panel',
];

function validReceiptIds(renderId: unknown, kind: unknown): boolean {
  return matchPattern(renderId, RENDER_ID) !== null && matchPattern(kind, KIND_ID) !== null;
}

function parseNonDrawnReceipt(
  receipt: object,
): { outcome: Exclude<RenderReceiptOutcome, 'drawn'>; reason: RenderReceiptReason } | null {
  const outcome = ownProp(receipt, 'outcome');
  if (outcome !== 'refused' && outcome !== 'dropped') return null;
  const reason = RECEIPT_REASONS.find((candidate) => candidate === ownProp(receipt, 'reason'));
  return reason === undefined ? null : { outcome, reason };
}

function buildReceiptControl(renderId: string, kind: string, receipt: object): ClientControl | null {
  if (ownProp(receipt, 'outcome') === 'drawn') {
    return { type: 'render_receipt', render_id: renderId, kind, outcome: 'drawn' };
  }
  const nonDrawn = parseNonDrawnReceipt(receipt);
  return nonDrawn === null
    ? null
    : { type: 'render_receipt', render_id: renderId, kind, outcome: nonDrawn.outcome, reason: nonDrawn.reason };
}

/** The `render_receipt` control for one render, or null when the id, the kind
 * or the receipt is outside the wire's closed shape (the gateway would refuse
 * it). The kind is the frame's own string, not narrowed: a skin may receipt a
 * kind its registry does not know. */
export function renderReceiptControl(renderId: string, kind: string, receipt: RenderReceipt): ClientControl | null {
  if (!validReceiptIds(renderId, kind) || !isPlainObject(receipt)) return null;
  return buildReceiptControl(renderId, kind, receipt);
}

/** The drop receipt for a frame whose envelope the Core refused, when the
 * frame still names a usable render id (else null: nothing to answer). */
export function malformedRenderReceipt(event: unknown): ClientControl | null {
  if (!isPlainObject(event)) return null;
  const renderId = ownProp(event, 'render_id');
  if (typeof renderId !== 'string') return null;
  const kind = matchPattern(ownProp(event, 'kind'), KIND_ID) ?? 'unknown.v0';
  return renderReceiptControl(renderId, kind, { outcome: 'dropped', reason: 'bad_envelope' });
}
