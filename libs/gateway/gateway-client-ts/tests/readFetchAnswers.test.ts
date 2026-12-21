import { afterEach, beforeEach, describe, expect, test } from 'bun:test';

import { voiceEventDiagnosticData } from '../src/index';
import { initialToolActivity, reduceToolActivity } from '../src/presentation';
import { createBoundClient, flushHarnessTick, installHarnessGlobals, restoreHarnessGlobals } from './clientHarness';

// (the eighth ten, row 2): the gateway answers a cancelled or
// superseded page fetch with a typed error naming the fetch's request id, and
// a `stop` that found no open read with an inactive progress echoing the
// stop's. These are the EXACT wire shapes the gateway lane sends; the
// fake gateway below feeds them through the Client Core's real handshake + frame handler.

async function fakeGateway() {
  const { socket, events } = await createBoundClient({ clientId: 'read-fetch-answers' });
  const send = async (frame: object) => {
    socket.receive(frame);
    await flushHarnessTick();
  };
  return { events, send };
}

describe('the error event carries the wire code and request id', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  test('read_fetch_cancelled names the fetch it cancelled; the message is unchanged', async () => {
    const gateway = await fakeGateway();
    await gateway.send({ type: 'error', code: 'read_fetch_cancelled', request_id: 'read-7-abc', message: 'the page fetch was cancelled' });
    expect(gateway.events).toEqual([{
      type: 'error',
      message: 'read_fetch_cancelled: the page fetch was cancelled',
      code: 'read_fetch_cancelled',
      requestId: 'read-7-abc',
    }]);
  });

  test('read_fetch_superseded names the superseded fetch', async () => {
    const gateway = await fakeGateway();
    await gateway.send({ type: 'error', code: 'read_fetch_superseded', request_id: 'read-8-def', message: 'a newer read replaced this one' });
    expect(gateway.events).toEqual([{
      type: 'error',
      message: 'read_fetch_superseded: a newer read replaced this one',
      code: 'read_fetch_superseded',
      requestId: 'read-8-def',
    }]);
  });

  test('an error without a request id carries the code alone; junk ids and codes are dropped', async () => {
    const gateway = await fakeGateway();
    await gateway.send({ type: 'error', code: 'reading_inactive', message: 'no read is open' });
    await gateway.send({ type: 'error', code: 'Not A Code', request_id: 'x'.repeat(65), message: 'odd' });
    expect(gateway.events).toEqual([
      { type: 'error', message: 'reading_inactive: no read is open', code: 'reading_inactive' },
      { type: 'error', message: 'Not A Code: odd' },
    ]);
  });

  test('the diagnostic row names the code and the request id, never more', () => {
    expect(voiceEventDiagnosticData({ type: 'error', message: 'read_fetch_cancelled: x', code: 'read_fetch_cancelled', requestId: 'read-1' }))
      .toEqual({ message: 'read_fetch_cancelled: x', code: 'read_fetch_cancelled', requestId: 'read-1' });
    expect(voiceEventDiagnosticData({ type: 'error', message: 'local' })).toEqual({ message: 'local' });
  });
});

describe('the inactive answer to a stop', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  const inactive = (entryId: string) => ({
    type: 'reading_progress',
    request_id: 'read-9-stop',
    active: false,
    entry_id: entryId,
    state: 'finished',
    cursor: 0,
    segments: 0,
    words_total: 0,
    words_remaining: 0,
    position: 'nothing is being read',
  });

  test('passes through with active: false, even when it names no entry', async () => {
    const gateway = await fakeGateway();
    await gateway.send(inactive(''));
    await gateway.send(inactive('e1'));
    expect(gateway.events.map((event) => event.type === 'reading_progress'
      ? { requestId: event.requestId, active: event.active, entryId: event.entryId }
      : event)).toEqual([
      { requestId: 'read-9-stop', active: false, entryId: '' },
      { requestId: 'read-9-stop', active: false, entryId: 'e1' },
    ]);
  });

  test('an empty entry is still refused on an ordinary progress', async () => {
    const gateway = await fakeGateway();
    const { active: _active, ...ordinary } = inactive('');
    await gateway.send(ordinary);
    await gateway.send({ ...ordinary, request_id: undefined, active: true });
    expect(gateway.events).toEqual([]);
  });
});

describe('ToolActivityState keeps the refused receipt code', () => {
  test('a busy door is code busy; a success carries no code', () => {
    const busy = reduceToolActivity(initialToolActivity, {
      type: 'tool_receipt', requestId: 'door-1', tool: 'meet_minutes', ok: false, ms: 3, code: 'busy',
    }, 1000);
    expect(busy).toMatchObject({ outcome: 'error', code: 'busy' });
    const ok = reduceToolActivity(initialToolActivity, {
      type: 'tool_receipt', requestId: 'door-2', tool: 'meet_minutes', ok: true, ms: 3,
    }, 1000);
    expect(ok.code ?? null).toBeNull();
    const bare = reduceToolActivity(initialToolActivity, {
      type: 'tool_receipt', requestId: 'door-3', tool: 'meet_minutes', ok: false, ms: 3,
    }, 1000);
    expect(bare.code).toBeNull();
  });
});
