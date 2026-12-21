import { describe, expect, test } from 'bun:test';
import { INITIAL_LINK_STATE, linkFailureLine, linkWord, nextDialInSeconds, reduceLinkState, type LinkState } from '../src/index';

// (ledgers 863, 884): the link's state and words a skin shows:
// the "Link" row ("linked", "reconnecting · attempt k, next in N s") and the
// status line for a connection failure, which never borrows the refusal words.

const T = 1_800_000_000_000;
const URL = 'ws://127.0.0.1:8780';

function after(...steps: Array<[Parameters<typeof reduceLinkState>[1], number]>): LinkState {
  return steps.reduce((state, [event, at]) => reduceLinkState(state, event, at), INITIAL_LINK_STATE);
}

describe('the link state', () => {
  test('before anything it is dialing; a bind is linked', () => {
    expect(linkWord(INITIAL_LINK_STATE, T)).toBe('dialing');
    expect(linkWord(after([{ type: 'ready' }, T]), T)).toBe('linked');
    expect(linkWord(after([{ type: 'session', sessionId: 's-1' }, T]), T)).toBe('linked');
    // A session event with no id is model metadata, not a bind.
    expect(linkWord(after([{ type: 'session' }, T]), T)).toBe('dialing');
  });

  test('a reconnect counts down on the clock, then says it is dialing', () => {
    const state = after([{ type: 'error', reason: 'unreachable' }, T], [{ type: 'reconnecting', attempt: 3, delayMs: 8_000 }, T]);
    expect(linkWord(state, T)).toBe('reconnecting · attempt 3, next in 8 s');
    expect(linkWord(state, T + 2_500)).toBe('reconnecting · attempt 3, next in 6 s');
    expect(linkWord(state, T + 7_001)).toBe('reconnecting · attempt 3, next in 1 s');
    expect(linkWord(state, T + 8_000)).toBe('reconnecting · attempt 3, dialing');
    expect(nextDialInSeconds(state, T + 60_000)).toBe(0);
  });

  test('the bind resets the attempt and the failure; a drop after it is not linked', () => {
    const bound = after(
      [{ type: 'error', reason: 'no_hello' }, T],
      [{ type: 'reconnecting', attempt: 2, delayMs: 2_000 }, T],
      [{ type: 'ready' }, T + 3_000],
    );
    expect(bound).toEqual({ linked: true, attempt: 0, delayMs: 0, scheduledAtMs: null, reason: null });
    const dropped = reduceLinkState(bound, { type: 'disconnected' }, T + 9_000);
    expect(dropped.linked).toBe(false);
    expect(linkWord(dropped, T + 9_000)).toBe('dialing');
    expect(linkWord(reduceLinkState(dropped, { type: 'reconnecting', attempt: 1, delayMs: 1_000 }, T + 9_000), T + 9_000))
      .toBe('reconnecting · attempt 1, next in 1 s');
  });

  test('the failure line names what failed and the next try, never a refusal', () => {
    const unreachable = after([{ type: 'error', reason: 'unreachable' }, T], [{ type: 'reconnecting', attempt: 1, delayMs: 4_000 }, T]);
    expect(linkFailureLine(unreachable, URL, T)).toBe('No gateway answered at ws://127.0.0.1:8780; trying again in 4 s.');
    expect(linkFailureLine(unreachable, URL, T + 4_000)).toBe('No gateway answered at ws://127.0.0.1:8780; trying again now.');
    const silent = after([{ type: 'error', reason: 'no_hello' }, T], [{ type: 'reconnecting', attempt: 1, delayMs: 2_000 }, T]);
    expect(linkFailureLine(silent, URL, T + 500)).toBe('The gateway took the socket but never said hello; trying again in 2 s.');
    for (const line of [linkFailureLine(unreachable, URL, T), linkFailureLine(silent, URL, T)]) {
      expect(line).not.toMatch(/refused/i);
    }
    // Before the backoff has said its wait, the line stands alone.
    expect(linkFailureLine(after([{ type: 'error', reason: 'unreachable' }, T]), URL, T))
      .toBe('No gateway answered at ws://127.0.0.1:8780.');
  });

  test('a gateway error with a code clears the failure (a gateway answered); an untyped client error leaves it', () => {
    const failed = after([{ type: 'error', reason: 'unreachable' }, T]);
    expect(reduceLinkState(failed, { type: 'error', code: 'loadout_resolution_failed' }, T).reason).toBeNull();
    expect(reduceLinkState(failed, { type: 'error' }, T).reason).toBe('unreachable');
    expect(linkFailureLine(after([{ type: 'ready' }, T]), URL, T)).toBeNull();
  });
});
