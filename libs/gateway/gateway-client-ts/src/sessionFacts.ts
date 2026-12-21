/**
 * Read-only facts the gateway sends a skin that asked for them in its hello.
 *
 * `direct_verbs`: the gateway's closed verbs (sentences it runs itself, with no brain turn), once at bind, the same
 * rows as the Admin's Direct verbs card. A skin declares it with `directVerbs: true`; Vigil's drawer lists them.
 */

import { isBoundedSingleLineWord, isPlainObject, ownProp } from '#textBoundary';

/** The hello feature a skin declares to get `direct_verbs` at bind. */
export const DIRECT_VERBS_FEATURE = 'direct_verbs';
/** The most rows the client keeps from one event (the gateway's own bound). */
export const MAX_DIRECT_VERBS = 64;
const MAX_DIRECT_VERB_PHRASES = 12;

/** One closed gateway verb, as a skin shows it. */
export type DirectVerbRow = {
  id: string;
  /** What it does. */
  what: string;
  /** Phrases that run it. */
  phrases: string[];
  /** `on`, `off` (a switch turned it off) or `when` (only while `when` holds). */
  enabled: 'on' | 'off' | 'when';
  /** `always`, or the condition it listens under. */
  when: string;
  /** Times it ran in the last 30 days. */
  uses30d: number;
};

export type DirectVerbsEvent = { type: 'direct_verbs'; verbs: DirectVerbRow[] };

function factText(value: unknown, max: number): string | null {
  return isBoundedSingleLineWord(value, max) ? value : null;
}

function safeNonNegInt(value: unknown): number | null {
  if (typeof value !== 'number') return null;
  return Number.isSafeInteger(value) && value >= 0 ? value : null;
}

function parseEnabled(value: unknown): DirectVerbRow['enabled'] | null {
  if (value === 'on' || value === 'off' || value === 'when') return value;
  return null;
}

function parsePhrases(raw: unknown): string[] {
  if (!Array.isArray(raw)) return [];
  const out: string[] = [];
  const limit = Math.min(raw.length, MAX_DIRECT_VERB_PHRASES);
  for (let i = 0; i < limit; i += 1) {
    if (!Object.hasOwn(raw, i)) continue;
    const kept = factText(raw[i], 64);
    if (kept) out.push(kept);
  }
  return out;
}

function parseRequiredVerbFields(value: object): Omit<DirectVerbRow, 'uses30d'> | null {
  const id = factText(ownProp(value, 'id'), 32);
  const what = factText(ownProp(value, 'what'), 160);
  const when = factText(ownProp(value, 'when'), 160);
  if (!id || !what || !when) return null;
  const enabled = parseEnabled(ownProp(value, 'enabled'));
  const phrases = parsePhrases(ownProp(value, 'phrases'));
  if (!enabled || phrases.length === 0) return null;
  return { id, what, phrases, enabled, when };
}

/** One wire row, or null when it is outside the row's shape. */
export function directVerbRow(value: unknown): DirectVerbRow | null {
  if (!isPlainObject(value)) return null;
  const required = parseRequiredVerbFields(value);
  if (!required) return null;
  const uses30d = safeNonNegInt(ownProp(value, 'uses_30d')) ?? 0;
  return { ...required, uses30d };
}

/** The wire event as the client emits it; null when it carries no row the client keeps. */
export function directVerbsEvent(event: unknown): DirectVerbsEvent | null {
  if (!isPlainObject(event)) return null;
  const verbs = ownProp(event, 'verbs');
  if (!Array.isArray(verbs)) return null;
  const seen = new Set<string>();
  const rows: DirectVerbRow[] = [];
  const limit = Math.min(verbs.length, MAX_DIRECT_VERBS);
  for (let i = 0; i < limit; i += 1) {
    if (!Object.hasOwn(verbs, i)) continue;
    const row = directVerbRow(verbs[i]);
    if (!row || seen.has(row.id)) continue;
    seen.add(row.id);
    rows.push(row);
  }
  return rows.length > 0 ? { type: 'direct_verbs', verbs: rows } : null;
}

/**
 * `brain_context`: the session's brain context after each turn (pi's own counts): the context in
 * use, the model's window when pi named it, and the turn's fresh input, output and cached input. A skin declares it
 * with `brainContext: true`; Vigil's Session tab shows one compact line.
 */
export const BRAIN_CONTEXT_FEATURE = 'brain_context';

export type BrainContextEvent = {
  type: 'brain_context';
  contextUsed: number;
  /** Null when pi has not named the model's window. */
  contextLimit: number | null;
  input: number;
  output: number;
  cached: number;
};

const BRAIN_CONTEXT_MAX = 100_000_000;

function brainCount(value: unknown): number | null {
  const n = safeNonNegInt(value);
  return n !== null && n <= BRAIN_CONTEXT_MAX ? n : null;
}

function readBrainCounts(event: object): Omit<BrainContextEvent, 'type' | 'contextLimit'> | null {
  const contextUsed = brainCount(ownProp(event, 'context_used'));
  const input = brainCount(ownProp(event, 'input'));
  const output = brainCount(ownProp(event, 'output'));
  const cached = brainCount(ownProp(event, 'cached'));
  if (contextUsed === null || input === null || output === null || cached === null) return null;
  return { contextUsed, input, output, cached };
}

function parseBrainLimit(value: unknown): { ok: true; value: number | null } | { ok: false } {
  if (value === undefined || value === null) return { ok: true, value: null };
  const limit = brainCount(value);
  return limit !== null && limit > 0 ? { ok: true, value: limit } : { ok: false };
}

/** The wire event as the client emits it; null when a count is outside its shape. */
export function brainContextEvent(event: unknown): BrainContextEvent | null {
  if (!isPlainObject(event)) return null;
  const counts = readBrainCounts(event);
  if (!counts) return null;
  const limit = parseBrainLimit(ownProp(event, 'context_limit'));
  if (!limit.ok) return null;
  return { type: 'brain_context', ...counts, contextLimit: limit.value };
}
