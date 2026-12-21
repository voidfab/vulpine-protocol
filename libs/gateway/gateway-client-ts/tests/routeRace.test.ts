import { afterEach, beforeEach, expect, test } from 'bun:test';
import { PROTOCOL_VERSION } from '@voidfab/vulpine-protocol';
import { VoiceGatewayClient, clientReach, gatewayRouteKind, type VoiceClientEvent } from '../src/index';
import {
  HARNESS_SOCKET_STATES,
  flushHarnessTick as flush,
  harnessSockets,
  installHarnessGlobals,
  registerHarnessClient,
  restoreHarnessGlobals,
  type HarnessJsonRecord as JsonRecord,
} from './clientHarness';

// the route race. A client given `routes` opens every route at
// once and keeps the first whose GATEWAY HELLO arrives — not the first socket
// to open (a relay hop accepts the WebSocket before it knows the far side is
// up). These fakes are a socket pair, not a gateway qualification.

const hello = { type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true };

let traces: Array<{ event: string; data?: JsonRecord }>;
let events: VoiceClientEvent[];

const RELAY = 'ws://127.0.0.1:8780';
const LAN = 'ws://10.20.0.64:8780';

function client(options: { url?: string; routes?: string[]; routeReach?: (url: string) => unknown }) {
  const result = registerHarnessClient(new VoiceGatewayClient({
    clientId: 'route-race', agent: 'operator', model: 'm', ...options,
    ownerStore: { load: () => null, save: () => {} },
    onTrace: (event, data) => { traces.push({ event, data }); },
  }));
  result.onEvent((event) => { events.push(event); });
  result.connect();
  return result;
}

beforeEach(() => {
  traces = [];
  events = [];
  installHarnessGlobals({ initialReadyState: HARNESS_SOCKET_STATES.CONNECTING });
});
afterEach(restoreHarnessGlobals);

test('route race keeps the route whose gateway hello lands first, not the first socket to open', async () => {
  client({ url: RELAY, routes: [RELAY, LAN] });
  expect(harnessSockets().map((socket) => socket.url)).toEqual([`${RELAY}/`, `${LAN}/`]);
  const [relay, lan] = harnessSockets();
  relay.open(); // the slow route answers first on the socket …
  lan.open();
  lan.receive(hello); // … but the fast one finishes the handshake first.
  await flush();
  expect(relay.closed).toBe(true);
  expect(lan.closed).toBe(false);
  expect(lan.sent.map((frame) => frame.type)).toContain('hello');
  expect(relay.sent).toEqual([]);
  const won = traces.filter((row) => row.event === 'route_won');
  expect(won).toHaveLength(1);
  expect(won[0].data).toMatchObject({ url_kind: 'lan', losers: 1, routes: 2 });
  expect(typeof won[0].data?.ms).toBe('number');
  // A late hello on the loser changes nothing.
  relay.receive(hello);
  await flush();
  expect(relay.sent).toEqual([]);
  expect(traces.filter((row) => row.event === 'route_won')).toHaveLength(1);
});

test('route race drops a route whose first frame is not the gateway hello', async () => {
  client({ url: RELAY, routes: [RELAY, LAN] });
  const [relay, lan] = harnessSockets();
  relay.open();
  relay.receive({ type: 'ready' });
  expect(relay.closed).toBe(true);
  lan.open();
  lan.receive(hello);
  await flush();
  expect(lan.sent.map((frame) => frame.type)).toContain('hello');
  expect(traces.find((row) => row.event === 'route_won')?.data).toMatchObject({ url_kind: 'lan', losers: 1 });
});

test('route race reports one disconnect when every route fails', async () => {
  client({ url: RELAY, routes: [RELAY, LAN] });
  const [relay, lan] = harnessSockets();
  relay.drop();
  expect(events.filter((event) => event.type === 'disconnected')).toHaveLength(0);
  lan.drop();
  expect(events.filter((event) => event.type === 'disconnected')).toHaveLength(1);
  expect(traces.find((row) => row.event === 'route_race_failed')?.data).toMatchObject({ routes: 2 });
  expect(traces.some((row) => row.event === 'route_won')).toBe(false);
});

test('disconnect during a route race closes every route', () => {
  const result = client({ url: RELAY, routes: [RELAY, LAN] });
  result.disconnect();
  expect(harnessSockets().every((socket) => socket.closed)).toBe(true);
  harnessSockets()[1].receive(hello);
  expect(traces.some((row) => row.event === 'route_won')).toBe(false);
});

test('a client without routes dials its one url and races nothing', async () => {
  client({ url: LAN });
  expect(harnessSockets().map((socket) => socket.url)).toEqual([`${LAN}/`]);
  harnessSockets()[0].open();
  harnessSockets()[0].receive(hello);
  await flush();
  expect(harnessSockets()[0].sent.map((frame) => frame.type)).toContain('hello');
  expect(traces.some((row) => row.event === 'route_won')).toBe(false);
});

test('route kinds name the hop, never the host', () => {
  expect(gatewayRouteKind('ws://127.0.0.1:8780')).toBe('loopback');
  expect(gatewayRouteKind('ws://localhost:8780')).toBe('loopback');
  expect(gatewayRouteKind('ws://[::1]:8780')).toBe('loopback');
  expect(gatewayRouteKind('ws://10.20.0.64:8780')).toBe('lan');
  expect(gatewayRouteKind('ws://192.168.1.4:8780')).toBe('lan');
  expect(gatewayRouteKind('ws://172.20.0.4:8780')).toBe('lan');
  expect(gatewayRouteKind('ws://box-b.local:8780')).toBe('lan');
  expect(gatewayRouteKind('wss://gateway.example.net/ws')).toBe('remote');
  expect(gatewayRouteKind('not a url')).toBe('invalid');
});

// Reach: the shell (the Glyph, reading its relay's status file) says which
// reach route a url rides; `route_won` and the client's hello carry it, so the Admin's row reads "a client Mac, iroh
// direct, 41 ms". Fleet labels and closed words only.
const IROH_DIRECT = { route: 'iroh', via: 'direct', rtt_ms: 41, from: 'the laptop' };

test('route_won and the hello carry the winning route\'s reach', async () => {
  client({ url: RELAY, routes: [RELAY, LAN], routeReach: (url) => (url.startsWith(RELAY) ? IROH_DIRECT : null) });
  const [relay, lan] = harnessSockets();
  relay.open();
  relay.receive(hello);
  await flush();
  expect(lan.closed).toBe(true);
  const won = traces.find((row) => row.event === 'route_won');
  expect(won?.data).toMatchObject({ url_kind: 'loopback', reach: IROH_DIRECT });
  const sent = /* SAFETY: test fixture narrows runtime value to asserted type */ relay.sent.find((frame) => frame.type === 'hello') as { capabilities: JsonRecord };
  expect(sent.capabilities.reach).toEqual(IROH_DIRECT);
});

test('a route the shell knows nothing about carries no reach, and the hello keeps its old shape', async () => {
  client({ url: RELAY, routes: [RELAY, LAN], routeReach: (url) => (url.startsWith(RELAY) ? IROH_DIRECT : undefined) });
  const [, lan] = harnessSockets();
  lan.open();
  lan.receive(hello);
  await flush();
  const won = traces.find((row) => row.event === 'route_won');
  expect(won?.data && 'reach' in won.data).toBe(false);
  const sent = /* SAFETY: test fixture narrows runtime value to asserted type */ lan.sent.find((frame) => frame.type === 'hello') as { capabilities: JsonRecord };
  expect('reach' in sent.capabilities).toBe(false);
});

test('a single dial carries the reach of its one url too', async () => {
  client({ url: RELAY, routeReach: () => ({ route: 'ssh', via: 'ssh' }) });
  harnessSockets()[0].open();
  harnessSockets()[0].receive(hello);
  await flush();
  const sent = /* SAFETY: test fixture narrows runtime value to asserted type */ harnessSockets()[0].sent.find((frame) => frame.type === 'hello') as { capabilities: JsonRecord };
  expect(sent.capabilities.reach).toEqual({ route: 'ssh', via: 'ssh' });
});

test('reach keeps closed words and a fleet label, never an address', () => {
  expect(clientReach(IROH_DIRECT)).toEqual(IROH_DIRECT);
  expect(clientReach({ route: 'iroh', via: 'relay', rtt_ms: 118.6 })).toEqual({ route: 'iroh', via: 'relay', rtt_ms: 119 });
  // an unknown via or a bad rtt is dropped, the route kept
  expect(clientReach({ route: 'lan', via: 'teleport', rtt_ms: -3 })).toEqual({ route: 'lan' });
  // a label that is an address, a key or a mail is dropped
  for (const from of ['10.20.0.64', 'someone@laptop', 'fe80::1', 'a'.repeat(33), 'ws://mini:8780']) {
    expect(clientReach({ route: 'iroh', from })).toEqual({ route: 'iroh' });
  }
  // the relay's tcp route and a row named by a known word pass
  expect(clientReach({ route: 'tcp', rtt_ms: 38 })).toEqual({ route: 'tcp', rtt_ms: 38 });
  expect(clientReach({ route: 'headscale', via: 'ssh' })).toEqual({ route: 'headscale', via: 'ssh' });
  // no known route kind: no reach at all (a row's own name never passes)
  for (const bad of [null, 'iroh', { route: '203.0.113.9' }, { route: 'IROH ' }, { via: 'direct' }, { route: 'office-wg' }]) {
    expect(clientReach(bad)).toBeNull();
  }
});
