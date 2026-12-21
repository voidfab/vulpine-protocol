import type { ClientControl, ClientOwnerReceipt } from '@voidfab/vulpine-protocol';
import { hasUnsafeControlOrInvisible } from '#textBoundary';

/** (NOT DONE): the gateway's bound on an observer's
 * answer (the gateway, MAX_OBSERVED_ANSWER_CHARS),
 * counted in characters as the gateway counts them. Exported for a skin's
 * own refusal (the TUI's `/answer`). */
export const MAX_OBSERVED_ANSWER_CHARS = 1000;

/** An answer's length as the gateway counts it (`text.chars().count()`:
 * Unicode scalar values, not UTF-16 units). */
export function observedAnswerChars(text: string): number {
  return [...text].length;
}

const OWNER_ID = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
const RESUME_TOKEN = /^[0-9a-f]{64}$/;

/** The `observed_answer` frame, or null when any part is outside the wire's
 * shape: a session id of 1 to 64 characters, 1 to 1000 characters of text,
 * and a resume owner (a v4 owner id and a 64-hex resume token). The gateway
 * checks the same bounds and the owner itself; this only keeps a frame it
 * would refuse off the socket. */
export function observedAnswerControl(
  sessionId: string,
  text: string,
  owner: Pick<ClientOwnerReceipt, 'owner_id' | 'resume_token'>,
): ClientControl | null {
  if (typeof sessionId !== 'string' || typeof text !== 'string' || !owner || typeof owner !== 'object') return null;
  const chars = observedAnswerChars(text);
  if (sessionId.length === 0 || sessionId.trim().length === 0 || sessionId.length > 64 || hasUnsafeControlOrInvisible(sessionId)) return null;
  if (chars === 0 || chars > MAX_OBSERVED_ANSWER_CHARS) return null;
  if (typeof owner.owner_id !== 'string' || typeof owner.resume_token !== 'string') return null;
  if (!OWNER_ID.test(owner.owner_id) || !RESUME_TOKEN.test(owner.resume_token)) return null;
  return {
    type: 'observed_answer',
    session_id: sessionId,
    text,
    owner: { mode: 'resume', owner_id: owner.owner_id, resume_token: owner.resume_token },
  };
}
