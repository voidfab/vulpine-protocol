import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import {
  OFFERED_CONTROLS,
  OFFERED_FIELDS,
  PROTOCOL_VERSION,
  type ClientOwnerReceipt,
} from '@voidfab/vulpine-protocol';
import {
  SpeechSlotError,
  VoiceGatewayClient,
  announceCueEvent,
  brainContextEvent,
  clientReach,
  controlOffered,
  directVerbsEvent,
  fieldOffered,
  gatewayErrorEvent,
  laughterCueEvent,
  liveSessionRow,
  observedCoreEvent,
  orbStyleEvent,
  parseDictationPartial,
  parseDictationReview,
  parseDictationText,
  parseDictationTidy,
  parseEraseLastInsert,
  parseSpeechCapabilityOffer,
  parseSttLoadState,
  parseSttRecovered,
  parseUpdateNeeded,
  validateOwnerReceipt,
  type VoiceClientEvent,
} from '../src/index';
import { malformedRenderReceipt, parseRenderFrame } from '../src/presentation/renderFrame';
import {
  createOpenedClient,
  flushHarnessTick,
  installHarnessGlobals,
  restoreHarnessGlobals,
  type HarnessSocket,
} from './clientHarness';
import {
  SchemaGenerator,
  SchemaValidator,
  WIRE_PROPERTIES_SEED,
  isJsonObject,
  loadContractSchema,
  makeSeededTape,
  taggedBranches,
  type JsonObject,
  type JsonValue,
  type SharedWireFramesFixture,
} from '../../gateway-protocol-ts/tests/support/schemaWireGen';

const frontendSchema = loadContractSchema('schema/frontend.v5.schema.json');
const frontendGen = new SchemaGenerator(frontendSchema);
const frontendValidator = new SchemaValidator(frontendSchema);

const VALID_OWNER: ClientOwnerReceipt = {
  owner_id: '11111111-1111-4111-8111-111111111111',
  resume_token: '0101010101010101010101010101010101010101010101010101010101010101',
  lease_generation: 2,
};

const ALL_GATEWAY_FEATURES: readonly string[] = [
  'presence',
  'procedure',
  'mood',
  'chips',
  'get_state',
  'session_lifecycle',
  'readiness',
  ...Object.values(OFFERED_CONTROLS),
  ...Object.values(OFFERED_FIELDS),
];

function isSharedFixture(value: unknown): value is SharedWireFramesFixture {
  if (!isJsonObject(value)) return false;
  return (
    value.schema === 1
    && Array.isArray(value.client_control_tags)
    && Array.isArray(value.server_event_tags)
    && Array.isArray(value.client_controls)
    && Array.isArray(value.server_events)
    && Array.isArray(value.malformed_frames)
  );
}

function loadSharedWireFixture(): SharedWireFramesFixture {
  const text = readFileSync(
    new URL('../../gateway-protocol-ts/tests/fixtures/wire-frames.v5.json', import.meta.url),
    'utf8',
  );
  const parsed: unknown = JSON.parse(text);
  if (!isSharedFixture(parsed)) {
    throw new Error('wire-frames.v5.json has unexpected shape');
  }
  return parsed;
}

function parseJsonValue(text: string): JsonValue {
  const parsed: unknown = JSON.parse(text);
  return toJsonValue(parsed);
}

function toJsonValue(value: unknown): JsonValue {
  if (value === null || typeof value === 'string' || typeof value === 'boolean' || typeof value === 'number') {
    return value;
  }
  if (Array.isArray(value)) return value.map(toJsonValue);
  if (isJsonObject(value)) {
    const out: JsonObject = {};
    for (const [k, v] of Object.entries(value)) out[k] = toJsonValue(v);
    return out;
  }
  throw new Error(`unexpected non-JSON value: ${typeof value}`);
}

async function createAdmittedClient(): Promise<{
  client: VoiceGatewayClient;
  socket: HarnessSocket;
  events: VoiceClientEvent[];
}> {
  let storedOwner: ClientOwnerReceipt | null = null;
  const { client, socket, events } = createOpenedClient({
    clientId: 'wire-properties-client',
    clientOptions: {
      url: 'ws://127.0.0.1:8780',
      agent: 'operator',
      livenessProbeIdleMs: 0,
      helloTimeoutMs: 0,
      ownerStore: {
        load: () => storedOwner,
        save: (_gateway, receipt) => {
          storedOwner = receipt;
        },
      },
    },
  });

  socket.receive({
    type: 'hello',
    protocol_version: PROTOCOL_VERSION,
    binary_audio: true,
    features: ALL_GATEWAY_FEATURES,
  });
  await flushHarnessTick();

  socket.receive({
    type: 'capabilities_accepted',
    owner: VALID_OWNER,
    input_sample_rate_hz: 24000,
    input_channels: 1,
    binary_audio: true,
    features: ALL_GATEWAY_FEATURES,
  });
  await flushHarnessTick();
  return { client, socket, events };
}

function feedStandaloneDecoders(frame: JsonValue): void {
  parseRenderFrame(frame);
  malformedRenderReceipt(frame);
  parseUpdateNeeded(frame);
  parseDictationPartial(frame);
  parseDictationText(frame);
  parseDictationTidy(frame);
  parseDictationReview(frame);
  parseEraseLastInsert(frame);
  parseSttRecovered(frame);
  parseSttLoadState(frame, 'stt_loading');
  parseSttLoadState(frame, 'stt_ready');
  announceCueEvent(frame);
  laughterCueEvent(frame);
  orbStyleEvent(frame);
  directVerbsEvent(frame);
  brainContextEvent(frame);
  gatewayErrorEvent(frame);
  observedCoreEvent(frame);
  liveSessionRow(frame);
  clientReach(frame);
}

describe('wire-properties: @voidfab/vulpine-voice-client decoders', () => {
  test('real VoiceGatewayClient handshake emits schema-valid hello and start_session controls', async () => {
    installHarnessGlobals();
    try {
      const { client, socket } = await createAdmittedClient();
      expect(socket.sentRaw.length).toBeGreaterThanOrEqual(2);
      const sentFrames = socket.sentRaw.map(parseJsonValue);
      for (const frame of sentFrames) {
        expect(frontendValidator.validateDirection('client_to_gateway', frame)).toEqual([]);
      }
      const types = sentFrames.map((f) => (isJsonObject(f) ? f.type : null));
      expect(types).toContain('hello');
      expect(types).toContain('start_session');
      client.dispose();
    } finally {
      restoreHarnessGlobals();
    }
  });

  test('shared wire-frames.v5.json covers every ServerEvent variant and decodes through VoiceGatewayClient safely', async () => {
    const fixture = loadSharedWireFixture();
    const expectedTags = [...taggedBranches(frontendSchema, 'gateway_to_client').keys()].sort();
    expect(fixture.server_event_tags).toEqual(expectedTags);

    installHarnessGlobals();
    const protoKeysBefore = Object.getOwnPropertyNames(Object.prototype);
    try {
      for (const entry of fixture.server_events) {
        expect(frontendValidator.validateDirection('gateway_to_client', entry.frame)).toEqual([]);
        const { client, socket } = await createAdmittedClient();
        socket.receive(entry.frame);
        await flushHarnessTick();
        feedStandaloneDecoders(entry.frame);
        client.dispose();
      }
    } finally {
      restoreHarnessGlobals();
    }
    expect(Object.getOwnPropertyNames(Object.prototype)).toEqual(protoKeysBefore);
    expect(Reflect.get(Object.prototype, 'polluted')).toBeUndefined();
  });

  test('128 seeded schema-generated ServerEvent frames and unknown-field frames survive VoiceGatewayClient', async () => {
    installHarnessGlobals();
    const protoKeysBefore = Object.getOwnPropertyNames(Object.prototype);
    try {
      const { client, socket } = await createAdmittedClient();
      for (let trial = 0; trial < 128; trial += 1) {
        const tape = makeSeededTape(WIRE_PROPERTIES_SEED + BigInt(trial + 70_000), 384);
        const frame = frontendGen.generateDirection('gateway_to_client', tape);
        expect(frontendValidator.validateDirection('gateway_to_client', frame)).toEqual([]);
        const withExtra: JsonValue = isJsonObject(frame)
          ? { ...frame, __unknown_future_wire_field: { trial, ok: true } }
          : frame;
        socket.receive(withExtra);
        feedStandaloneDecoders(withExtra);
      }
      await flushHarnessTick();
      client.dispose();
    } finally {
      restoreHarnessGlobals();
    }
    expect(Object.getOwnPropertyNames(Object.prototype)).toEqual(protoKeysBefore);
    expect(Reflect.get(Object.prototype, 'polluted')).toBeUndefined();
  });

  test('standalone client decoders accept schema-generated variant frames and reject malformed ones', () => {
    const tagsToExercise = [
      'render',
      'update_needed',
      'dictation_partial',
      'dictation_text',
      'dictation_tidy',
      'dictation_review',
      'erase_last_insert',
      'stt_recovered',
      'stt_loading',
      'stt_ready',
      'announce_cue',
      'laughter',
      'orb_style',
      'direct_verbs',
      'brain_context',
      'error',
      'observed',
      'live_sessions',
      'avatar_forwarded',
      'phase',
      'presence',
    ] as const;

    for (const tag of tagsToExercise) {
      for (let trial = 0; trial < 8; trial += 1) {
        const tape = trial === 0 ? [] : makeSeededTape(WIRE_PROPERTIES_SEED + BigInt(trial + 80_000), 256);
        const frame = frontendGen.generateVariant('gateway_to_client', tag, tape);
        expect(frontendValidator.validateDirection('gateway_to_client', frame)).toEqual([]);
        feedStandaloneDecoders(frame);
      }
    }

    expect(validateOwnerReceipt(VALID_OWNER)).toEqual(VALID_OWNER);
    const offer = parseSpeechCapabilityOffer({ client_kind: 'browser', stt_engine: 'web-speech' });
    expect(offer.client_kind).toBe('browser');
  });

  test('ClientControl offered-control and offered-field guards handle every schema tag cleanly', () => {
    const fixture = loadSharedWireFixture();
    const expectedTags = [...taggedBranches(frontendSchema, 'client_to_gateway').keys()].sort();
    expect(fixture.client_control_tags).toEqual(expectedTags);

    const emptyFeatures = new Set<string>();
    const fullFeatures = new Set<string>(ALL_GATEWAY_FEATURES);

    for (const entry of fixture.client_controls) {
      expect(frontendValidator.validateDirection('client_to_gateway', entry.frame)).toEqual([]);
      const offeredWhenEmpty = controlOffered(entry.tag, emptyFeatures);
      const offeredWhenFull = controlOffered(entry.tag, fullFeatures);
      expect(offeredWhenFull).toBe(true);
      expect(offeredWhenEmpty).toBe(!Object.hasOwn(OFFERED_CONTROLS, entry.tag));
    }

    for (const dotted of Object.keys(OFFERED_FIELDS)) {
      expect(fieldOffered(dotted, emptyFeatures)).toBe(false);
      expect(fieldOffered(dotted, fullFeatures)).toBe(true);
    }
  });

  test('malformed, invalid-JSON, boundary, and prototype-pollution payloads never crash or pollute', async () => {
    const fixture = loadSharedWireFixture();
    installHarnessGlobals();
    const protoKeysBefore = Object.getOwnPropertyNames(Object.prototype);
    const invalidJsonStrings: readonly string[] = [
      '',
      '{',
      'not json',
      '{"type":"phase","phase":',
      '{"__proto__":{"polluted":true},"type":"phase","phase":"idle"}',
      '{"type":"render","render_id":"r1","kind":"card.v1","status":"complete","data":{"__proto__":{"polluted":true}}}',
    ];

    try {
      for (const bad of fixture.malformed_frames) {
        expect(frontendValidator.validateDirection(bad.direction, bad.payload).length).toBeGreaterThan(0);
        feedStandaloneDecoders(bad.payload);
        let speechOfferThrew = false;
        try {
          parseSpeechCapabilityOffer(bad.payload);
        } catch (err) {
          speechOfferThrew = err instanceof SpeechSlotError;
        }
        expect(speechOfferThrew).toBe(true);

        const { client, socket } = await createAdmittedClient();
        socket.receive(bad.payload);
        await flushHarnessTick();
        client.dispose();
      }

      for (const raw of invalidJsonStrings) {
        const { client, socket } = await createAdmittedClient();
        socket.receiveRaw(raw);
        await flushHarnessTick();
        client.dispose();
      }
    } finally {
      restoreHarnessGlobals();
    }

    expect(Object.getOwnPropertyNames(Object.prototype)).toEqual(protoKeysBefore);
    expect(Reflect.get(Object.prototype, 'polluted')).toBeUndefined();
  });
});
