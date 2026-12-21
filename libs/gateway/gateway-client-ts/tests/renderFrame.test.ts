import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { PANEL_BLOCK_KINDS, RENDER_COMPONENT_KINDS, isPanelBlockKind, isRenderComponentKind } from '@voidfab/vulpine-protocol';
import { parseRenderFrame } from '../src/presentation';
import {
  completeHarnessHandshake,
  createOpenedClient,
  flushHarnessTick,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

type JsonValue = string | number | boolean | null | undefined | readonly JsonValue[] | { [key: string]: JsonValue };
type JsonRecord = Record<string, JsonValue>;

// (docs/contracts/answer-card.v1.md, addendum 2026-10-14): the
// Client Core declares the render kinds its skin draws (`render_kinds`) and
// relays a `render` frame to its subscribers; a malformed envelope is traced,
// never relayed. These fakes are a socket, not a gateway qualification.

const bar = {
  type: 'render',
  render_id: 'gateway-events',
  kind: 'bar.v1',
  data: { title: 'Gateway events, last 15 min', series: [{ label: 'gateway.stt', values: [3] }], unit: 'events' },
  status: 'complete',
};

describe('parseRenderFrame', () => {
  test('a well-formed frame becomes the relayed shape', () => {
    expect(parseRenderFrame(bar)).toEqual({
      renderId: 'gateway-events',
      kind: 'bar.v1',
      data: bar.data,
      status: 'complete',
      ttlMs: null,
      turnId: null,
    });
    expect(parseRenderFrame({ ...bar, status: 'partial', ttl_ms: 30_000 })).toMatchObject({ status: 'partial', ttlMs: 30_000 });
  });

  test('turnId comes from turn_id, and is null when absent or malformed', () => {
    const turn = '00000000-0000-4000-8000-0000000000a1';
    expect(parseRenderFrame({ ...bar, turn_id: turn })?.turnId).toBe(turn);
    expect(parseRenderFrame(bar)?.turnId).toBeNull();
    expect(parseRenderFrame({ ...bar, turn_id: null })?.turnId).toBeNull();
    expect(parseRenderFrame({ ...bar, turn_id: 7 })?.turnId).toBeNull();
    expect(parseRenderFrame({ ...bar, turn_id: '' })?.turnId).toBeNull();
    expect(parseRenderFrame({ ...bar, turn_id: '<b>' })?.turnId).toBeNull();
    // A card frame relays its body untouched, bound to its turn.
    const card = {
      type: 'render', render_id: 'render-7', kind: 'card.v1', status: 'complete', turn_id: turn,
      data: { title: 'Fleet right now', summary: 'Two hosts are up.', blocks: [{ type: 'text.v1', text: 'plain words' }] },
    };
    expect(parseRenderFrame(card)).toEqual({ renderId: 'render-7', kind: 'card.v1', data: card.data, status: 'complete', ttlMs: null, turnId: turn });
  });

  test('an unknown but well-formed kind is relayed for the skin fallback', () => {
    expect(parseRenderFrame({ ...bar, kind: 'pie.v1' })?.kind).toBe('pie.v1');
  });

  test('a malformed envelope is refused', () => {
    expect(parseRenderFrame(null)).toBeNull();
    expect(parseRenderFrame({ ...bar, type: 'chip' })).toBeNull();
    expect(parseRenderFrame({ ...bar, render_id: '' })).toBeNull();
    expect(parseRenderFrame({ ...bar, render_id: 'x'.repeat(65) })).toBeNull();
    expect(parseRenderFrame({ ...bar, kind: 'bar' })).toBeNull();
    expect(parseRenderFrame({ ...bar, kind: '<b>.v1' })).toBeNull();
    expect(parseRenderFrame({ ...bar, status: 'done' })).toBeNull();
    expect(parseRenderFrame({ ...bar, data: [] })).toBeNull();
    expect(parseRenderFrame({ ...bar, data: '<svg/>' })).toBeNull();
  });

  test('the protocol lists every kind the Rust registry has', () => {
    // and the script visual (docs/contracts/visual.v1.md): and the shown file:
    // and the named web page (docs/contracts/page.v1.md): operator-activated links (links.v1.md)
    expect(RENDER_COMPONENT_KINDS).toEqual([
      'bar.v1', 'sparkline.v1', 'table.v1', 'line.v1', 'heatmap.v1', 'card.v1', 'visual.v1', 'file.v1', 'page.v1', 'links.v1',
    ]);
    // the list above is read against the Rust registry itself (RenderComponentKind::as_str, in registry order),
    // so a kind added there fails here by name rather than as a stale list.
    const registry = readFileSync(path.join(import.meta.dir, '..', '..', 'gateway-protocol', 'src', 'render_kind.rs'), 'utf8');
    const rustKinds = [...registry.matchAll(/Self::[A-Za-z]+ => "([a-z]+\.v1)",/g)].map((m) => m[1]);
    expect(rustKinds.length).toBeGreaterThan(8);
    expect([...RENDER_COMPONENT_KINDS]).toEqual(rustKinds);
    expect(isRenderComponentKind('card.v1')).toBe(true);
    expect(isRenderComponentKind('visual.v1')).toBe(true);
    expect(isRenderComponentKind('links.v1')).toBe(true);
    expect(isRenderComponentKind('stats.v1')).toBe(false);
    expect(PANEL_BLOCK_KINDS).toEqual([
      'text.v1', 'stats.v1', 'list.v1', 'chart.v1', 'table.v1', 'heatmap.v1',
      'timeline.v1', 'progress.v1', 'status.v1', 'compare.v1', 'breakdown.v1', 'forecast.v1', 'template.v1',
    ]);
    expect(isPanelBlockKind('stats.v1')).toBe(true);
    expect(isPanelBlockKind('card.v1')).toBe(false);
    expect(isPanelBlockKind('hasOwnProperty')).toBe(false);
    expect(isRenderComponentKind('line.v1')).toBe(true);
    expect(isRenderComponentKind('heatmap.v1')).toBe(true);
    expect(isRenderComponentKind('pie.v1')).toBe(false);
    expect(isRenderComponentKind('toString')).toBe(false);
  });
});

let traces: Array<{ event: string; data?: JsonRecord }>;

async function bound(renderKinds?: string[]) {
  const { socket, events } = createOpenedClient({
    clientId: 'render',
    clientOptions: {
      model: 'm',
      url: 'ws://127.0.0.1:8780',
      onTrace: (event, data) => { traces.push({ event, data }); },
      ...(renderKinds ? { renderKinds } : {}),
    },
  });
  await completeHarnessHandshake(socket);
  return { socket, events };
}

function helloCapabilities(frames: unknown[]): object {
  const helloFrame = frames.find((frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'hello');
  const capabilities = typeof helloFrame === 'object' && helloFrame !== null ? Reflect.get(helloFrame, 'capabilities') : null;
  if (!capabilities || typeof capabilities !== 'object' || Array.isArray(capabilities)) {
    throw new Error('no hello capabilities sent');
  }
  return capabilities;
}

beforeEach(() => {
  installHarnessGlobals();
  traces = [];
});
afterEach(restoreHarnessGlobals);

describe('the Client Core and the render frame', () => {
  test('the hello declares render_kinds only when the skin draws some', async () => {
    const declared = await bound(['bar.v1']);
    expect(Reflect.get(helloCapabilities(declared.socket.sentJson()), 'render_kinds')).toEqual(['bar.v1']);
    const plain = await bound();
    expect('render_kinds' in helloCapabilities(plain.socket.sentJson())).toBe(false);
  });

  test('a render frame reaches the subscriber; a malformed one is traced and dropped', async () => {
    const { socket, events } = await bound(['bar.v1']);
    socket.receive(bar);
    await flushHarnessTick();
    const renders = events.filter((event) => event.type === 'render');
    expect(renders).toHaveLength(1);
    expect(renders[0]).toEqual({ type: 'render', render: { renderId: 'gateway-events', kind: 'bar.v1', data: bar.data, status: 'complete', ttlMs: null, turnId: null } });
    expect(traces.find((row) => row.event === 'render_received')?.data).toEqual({ kind: 'bar.v1', status: 'complete', renderId: 'gateway-events' });
    socket.receive({ ...bar, render_id: '' });
    await flushHarnessTick();
    expect(events.filter((event) => event.type === 'render')).toHaveLength(1);
    expect(traces.find((row) => row.event === 'render_invalid')?.data).toEqual({ kind: 'bar.v1' });
  });
});
