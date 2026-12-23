import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { malformedRenderReceipt, renderReceiptControl } from '../src/presentation';
import {
  completeHarnessHandshake,
  createBoundClient,
  createOpenedClient,
  flushHarnessTick,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// See docs/contracts/answer-card.v1.md, addendum 2: the skin
// answers each render with a `render_receipt` (drawn, or refused / dropped
// with a closed reason) through the Client Core; a frame whose envelope the
// Core refused is answered with a drop receipt when it names a usable render
// id. These fakes are a socket, not a gateway qualification.

const bar = {
  type: 'render',
  render_id: 'gateway-events',
  kind: 'bar.v1',
  data: { series: [{ label: 'gateway.stt', values: [3] }] },
  status: 'complete',
};

describe('renderReceiptControl', () => {
  test('a drawn receipt carries no reason; a refusal and a drop carry theirs', () => {
    expect(renderReceiptControl('render-1', 'bar.v1', { outcome: 'drawn' })).toEqual({
      type: 'render_receipt', render_id: 'render-1', kind: 'bar.v1', outcome: 'drawn',
    });
    expect(renderReceiptControl('render-1', 'pie.v1', { outcome: 'refused', reason: 'unknown_kind' })).toEqual({
      type: 'render_receipt', render_id: 'render-1', kind: 'pie.v1', outcome: 'refused', reason: 'unknown_kind',
    });
    expect(renderReceiptControl('preview', 'heatmap.v1', { outcome: 'dropped', reason: 'no_panel' })).toMatchObject({ outcome: 'dropped', reason: 'no_panel' });
  });

  test('an id, kind or reason outside the wire shape is no receipt', () => {
    expect(renderReceiptControl('', 'bar.v1', { outcome: 'drawn' })).toBeNull();
    expect(renderReceiptControl('a b', 'bar.v1', { outcome: 'drawn' })).toBeNull();
    expect(renderReceiptControl('r', '<b>.v1', { outcome: 'drawn' })).toBeNull();
    expect(renderReceiptControl('r', 'bar.v1', { outcome: 'refused', reason: /* SAFETY: test fixture narrows runtime value to asserted type */ 'ugly' as never })).toBeNull();
    expect(renderReceiptControl('r', 'bar.v1', { outcome: /* SAFETY: test fixture narrows runtime value to asserted type */ 'shown' as never, reason: 'bad_body' })).toBeNull();
  });

  test('a malformed frame with a usable id is answered as dropped bad_envelope', () => {
    expect(malformedRenderReceipt({ ...bar, status: 'done' })).toEqual({
      type: 'render_receipt', render_id: 'gateway-events', kind: 'bar.v1', outcome: 'dropped', reason: 'bad_envelope',
    });
    expect(malformedRenderReceipt({ ...bar, kind: 'bar' })).toMatchObject({ kind: 'unknown.v0' });
    expect(malformedRenderReceipt({ ...bar, render_id: '' })).toBeNull();
    expect(malformedRenderReceipt(null)).toBeNull();
  });
});

// the gateway offers `render_receipt` in its hello (GATEWAY_FEATURES).
const FEATURES = ['render_receipt'];

const receipts = (frames: unknown[]) => frames.filter(
  (frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'render_receipt',
);

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('the Client Core sends render receipts', () => {
  test('sendRenderReceipt goes on the wire only once admitted, and only in shape', async () => {
    const { client: voice, socket } = createOpenedClient({
      clientId: 'render',
      clientOptions: { model: 'm', renderKinds: ['bar.v1'] },
    });
    expect(voice.sendRenderReceipt('gateway-events', 'bar.v1', { outcome: 'drawn' })).toBe(false);
    await completeHarnessHandshake(socket, { features: FEATURES });
    expect(voice.sendRenderReceipt('gateway-events', 'bar.v1', { outcome: 'drawn' })).toBe(true);
    expect(voice.sendRenderReceipt('gateway-events', 'bar.v1', { outcome: 'refused', reason: /* SAFETY: test fixture narrows runtime value to asserted type */ 'nope' as never })).toBe(false);
    expect(receipts(socket.sentJson())).toEqual([
      { type: 'render_receipt', render_id: 'gateway-events', kind: 'bar.v1', outcome: 'drawn' },
    ]);
  });

  test('a malformed render frame with a usable id is answered as dropped', async () => {
    const { socket } = await createBoundClient({
      clientId: 'render',
      clientOptions: { model: 'm', renderKinds: ['bar.v1'] },
      features: FEATURES,
    });
    socket.receive({ ...bar, status: 'done' }); await flushHarnessTick();
    socket.receive({ ...bar, render_id: '' }); await flushHarnessTick();
    expect(receipts(socket.sentJson())).toEqual([
      { type: 'render_receipt', render_id: 'gateway-events', kind: 'bar.v1', outcome: 'dropped', reason: 'bad_envelope' },
    ]);
  });
});
