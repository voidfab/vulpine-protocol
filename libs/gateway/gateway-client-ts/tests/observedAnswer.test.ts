import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { observedAnswerControl } from '../src/observedAnswer';
import { createBoundClient, installHarnessGlobals, restoreHarnessGlobals } from './clientHarness';

// (NOT DONE): the Client Core answers the dialog open
// on the session it observes, as that session's owner (`observed_answer`).
// The frame goes only to a gateway whose hello offers `observed_answer`, and
// only in the wire's shape. The harness is observeSession.test.ts's (a fake
// socket, not a gateway qualification).

// The observed session's owner (the Glyph's), not this client's own.
const observedOwner = {
  owner_id: '7c1e3f0a-5b2d-4c8e-9f10-2a3b4c5d6e7f',
  resume_token: 'ab'.repeat(32),
};

async function openObserverClient(features: string[]) {
  const traces: Array<{ event: string; data?: object }> = [];
  const bound = await createBoundClient({
    clientId: 'tui',
    clientOptions: {
      model: 'm',
      kind: 'vigil',
      role: 'ui',
      audio: null,
      onTrace: (event, data) => { traces.push({ event, data }); },
    },
    features,
    binaryAudio: false,
  });
  return { ...bound, traces };
}

const answers = (sent: unknown[]): object[] => sent.filter(
  (frame): frame is object => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'observed_answer',
);

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('observedAnswerControl keeps the wire shape', () => {
  test('a resume owner, 1 to 64 characters of id and 1 to 1000 characters of text', () => {
    expect(observedAnswerControl('g1', 'yes', observedOwner)).toEqual({
      type: 'observed_answer',
      session_id: 'g1',
      text: 'yes',
      owner: { mode: 'resume', ...observedOwner },
    });
    // 1000 characters counted as the gateway counts them (not UTF-16 units).
    expect(observedAnswerControl('g1', '🦊'.repeat(1000), observedOwner)).not.toBeNull();
    expect(observedAnswerControl('g1', '🦊'.repeat(1001), observedOwner)).toBeNull();
    expect(observedAnswerControl('g1', '', observedOwner)).toBeNull();
    expect(observedAnswerControl('', 'yes', observedOwner)).toBeNull();
    expect(observedAnswerControl('x'.repeat(65), 'yes', observedOwner)).toBeNull();
    expect(observedAnswerControl('g1', 'yes', { ...observedOwner, resume_token: 'short' })).toBeNull();
    expect(observedAnswerControl('g1', 'yes', { ...observedOwner, owner_id: 'not-a-uuid' })).toBeNull();
  });
});

describe('the Client Core answers the observed dialog (observed_answer)', () => {
  test('a gateway that offers observed_answer is sent the answer with the observed owner', async () => {
    const { client, socket, traces } = await openObserverClient(['presence', 'observe_session', 'observed_answer']);
    expect(client.observeSession('g1')).toBe(true);
    expect(client.answerObserved('g1', 'yes', observedOwner)).toBe(true);
    expect(answers(socket.sentJson())).toEqual([{
      type: 'observed_answer', session_id: 'g1', text: 'yes',
      owner: { mode: 'resume', ...observedOwner },
    }]);
    // The token never reaches a trace.
    expect(JSON.stringify(traces)).not.toContain(observedOwner.resume_token);
  });

  test('an older gateway (no offer) is sent nothing, with one trace and no error', async () => {
    const { client, socket, traces } = await openObserverClient(['presence', 'observe_session']);
    expect(client.answerObserved('g1', 'yes', observedOwner)).toBe(false);
    expect(client.answerObserved('g1', 'no', observedOwner)).toBe(false);
    expect(answers(socket.sentJson())).toEqual([]);
    expect(
      traces
        .filter((trace) => trace.event === 'control_not_offered')
        .map((trace) => (trace.data ? Reflect.get(trace.data, 'type') : undefined)),
    ).toEqual(['observed_answer']);
  });

  test('a frame outside the wire shape never reaches the socket', async () => {
    const { client, socket } = await openObserverClient(['observed_answer']);
    expect(client.answerObserved('g1', '', observedOwner)).toBe(false);
    expect(client.answerObserved('g1', 'yes', { ...observedOwner, resume_token: 'zz'.repeat(32) })).toBe(false);
    expect(answers(socket.sentJson())).toEqual([]);
  });
});
