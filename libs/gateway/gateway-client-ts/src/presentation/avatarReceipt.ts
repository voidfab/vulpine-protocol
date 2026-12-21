/**
 * (docs/contracts/avatar-action.v1.md "The receipt"): what the
 * Client Core makes of one `avatar_action` it received, against what this
 * client declared at bind — `applied` when the verb was declared and, for a
 * verb with a published vocabulary, the name is in it; `unsupported`
 * otherwise. The receipt rides the client's `avatar_action_received`
 * trace and(NOT DONE), goes back to the gateway as the
 * `avatar_receipt` control for the event's `action_id` (`drawn`, or
 * `refused` with its closed reason), so the Admin row counts what the
 * frontend painted.
 */
import type { ClientControl } from '@voidfab/vulpine-protocol';
import { isBoundedSingleLineWord, isPlainObject, ownProp } from '#textBoundary';

export type AvatarReceiptOutcome = 'applied' | 'unsupported';

export interface AvatarReceipt {
  outcome: AvatarReceiptOutcome;
  /** One of the five verbs, or `unknown`. */
  verb: string;
  /** The verb's name argument (expression, animation, state, focus target), or null. */
  argument: string | null;
}

/** What this client declared in its `hello`: the verbs and the rig's names. */
export interface AvatarDeclaration {
  actions: readonly string[];
  vocabulary?: {
    set_expression?: readonly string[] | null;
    play_animation?: readonly string[] | null;
  } | null;
}

export const AVATAR_VERBS = ['set_expression', 'play_animation', 'set_state', 'focus', 'clear'] as const;

type AvatarVerb = (typeof AVATAR_VERBS)[number];

const NAME_MAX_CHARS = 64;

const VERB_ARG_KEYS: Partial<Record<AvatarVerb, readonly string[]>> = {
  set_expression: ['expression'],
  play_animation: ['animation', 'name'],
  set_state: ['state'],
  focus: ['target'],
};

function name(value: unknown): string | null {
  return isBoundedSingleLineWord(value, NAME_MAX_CHARS) ? value : null;
}

function firstDefinedProp(record: object, keys: readonly string[]): unknown {
  for (const key of keys) {
    const value = ownProp(record, key);
    if (value !== undefined && value !== null) return value;
  }
  return undefined;
}

function extractVerbArgument(verb: AvatarVerb | 'unknown', record: object): string | null {
  if (verb === 'unknown') return null;
  const keys = VERB_ARG_KEYS[verb];
  return keys ? name(firstDefinedProp(record, keys)) : null;
}

function declaredActions(declared: AvatarDeclaration): readonly unknown[] {
  if (!isPlainObject(declared)) return [];
  const actions = ownProp(declared, 'actions');
  return Array.isArray(actions) ? actions : [];
}

function declaredVocabularyList(
  declared: AvatarDeclaration,
  verb: 'set_expression' | 'play_animation',
): readonly unknown[] | null {
  if (!isPlainObject(declared)) return null;
  const vocab = ownProp(declared, 'vocabulary');
  if (!isPlainObject(vocab)) return null;
  const names = ownProp(vocab, verb);
  return Array.isArray(names) ? names : null;
}

function isVocabularyPermitted(
  verb: AvatarVerb,
  argument: string | null,
  declared: AvatarDeclaration,
): boolean {
  if (verb !== 'set_expression' && verb !== 'play_animation') return true;
  const names = declaredVocabularyList(declared, verb);
  return names === null || names.includes(argument);
}

function hasRequiredArgument(verb: AvatarVerb, argument: string | null): boolean {
  return verb === 'clear' || argument !== null;
}

function isAppliedAction(
  verb: AvatarVerb | 'unknown',
  argument: string | null,
  declared: AvatarDeclaration,
): boolean {
  if (verb === 'unknown' || !declaredActions(declared).includes(verb)) return false;
  return hasRequiredArgument(verb, argument) && isVocabularyPermitted(verb, argument, declared);
}

/** The receipt for one received action. Never throws on a malformed one. */
export function avatarReceipt(action: unknown, declared: AvatarDeclaration): AvatarReceipt {
  const record = isPlainObject(action) ? action : {};
  const kind = ownProp(record, 'type');
  const verb = AVATAR_VERBS.find((known) => known === kind) ?? 'unknown';
  const argument = extractVerbArgument(verb, record);
  const outcome = isAppliedAction(verb, argument, declared) ? 'applied' : 'unsupported';
  return { outcome, verb, argument };
}

/**: the gateway feature that says it reads `avatar_receipt` (offered only). */
export const AVATAR_RECEIPT_FEATURE = 'avatar_receipt';

/** The gateway's bound on an action id (chars). */
const ACTION_ID_MAX_CHARS = 64;

function refusalReason(verb: string, declared: AvatarDeclaration): 'undeclared' | 'unknown_argument' {
  return verb === 'unknown' || !declaredActions(declared).includes(verb)
    ? 'undeclared'
    : 'unknown_argument';
}

/**
 * (NOT DONE): the `avatar_receipt` control for one received
 * action, or null when the event carried no usable `action_id` (an older
 * gateway mints none). `applied` is `drawn`; `unsupported` is `refused`,
 * `undeclared` when this client did not declare the verb (or it is not
 * one of the five), else `unknown_argument`.
 */
export function avatarReceiptControl(actionId: unknown, receipt: AvatarReceipt, declared: AvatarDeclaration): ClientControl | null {
  if (!isBoundedSingleLineWord(actionId, ACTION_ID_MAX_CHARS)) return null;
  if (receipt.outcome === 'applied') {
    return { type: 'avatar_receipt', action_id: actionId, verb: receipt.verb, outcome: 'drawn' };
  }
  return {
    type: 'avatar_receipt',
    action_id: actionId,
    verb: receipt.verb,
    outcome: 'refused',
    reason: refusalReason(receipt.verb, declared),
  };
}

/**: the gateway feature that says it reads `avatar_redeclare` (offered only). */
export const AVATAR_REDECLARE_FEATURE = 'avatar_redeclare';

/** Two published vocabularies name the same names per verb (order kept), and the same opt-out. */
type PublishedVocabulary = {
  set_expression?: readonly string[] | null;
  play_animation?: readonly string[] | null;
  presence_draws_tools?: boolean | null;
} | null | undefined;

function publishedList(
  vocab: PublishedVocabulary,
  key: 'set_expression' | 'play_animation',
): readonly unknown[] | null {
  if (!isPlainObject(vocab)) return null;
  const raw = ownProp(vocab, key);
  return Array.isArray(raw) ? raw : null;
}

function publishedFlag(vocab: PublishedVocabulary): boolean {
  return isPlainObject(vocab) ? Boolean(ownProp(vocab, 'presence_draws_tools')) : false;
}

function sameSlot(a: readonly unknown[], b: readonly unknown[], index: number): boolean {
  return Object.hasOwn(a, index) === Object.hasOwn(b, index) && a[index] === b[index];
}

function sameArrayItems(a: readonly unknown[], b: readonly unknown[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    if (!sameSlot(a, b, i)) return false;
  }
  return true;
}

function sameNameList(a: readonly unknown[] | null, b: readonly unknown[] | null): boolean {
  if (a === null || b === null) return a === b;
  return sameArrayItems(a, b);
}

export function sameAvatarVocabulary(a: PublishedVocabulary, b: PublishedVocabulary): boolean {
  return sameNameList(publishedList(a, 'set_expression'), publishedList(b, 'set_expression'))
    && sameNameList(publishedList(a, 'play_animation'), publishedList(b, 'play_animation'))
    && publishedFlag(a) === publishedFlag(b);
}
