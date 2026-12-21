import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import {
  ADMIN_PROTOCOL_VERSION,
  MIN_PROTOCOL_VERSION,
  OFFERED_CONTROLS,
  OFFERED_FIELDS,
  PANEL_BLOCK_KINDS,
  PROTOCOL_VERSION,
  RENDER_COMPONENT_KINDS,
  isAdminDecimalU64,
  isInteractionPhase,
  isPanelBlockKind,
  isRenderComponentKind,
  validateAdminHardpoints,
  validateAdminOpAnswer,
} from '../src/index';
import {
  SchemaGenerator,
  SchemaValidator,
  WIRE_PROPERTIES_SEED,
  buildSharedWireFramesFixture,
  canonicalJson,
  isJsonObject,
  loadContractSchema,
  makeSeededTape,
  taggedBranches,
  type JsonObject,
  type JsonValue,
} from './support/schemaWireGen';

const frontendSchema = loadContractSchema('schema/frontend.v5.schema.json');
const adminSchema = loadContractSchema('schema/admin.v6.schema.json');
const decisionSchema = loadContractSchema('schema/decision.v1.schema.json');

const frontendGen = new SchemaGenerator(frontendSchema);
const frontendValidator = new SchemaValidator(frontendSchema);
const adminGen = new SchemaGenerator(adminSchema);
const adminValidator = new SchemaValidator(adminSchema);
const decisionGen = new SchemaGenerator(decisionSchema);
const decisionValidator = new SchemaValidator(decisionSchema);

const PROTO_KEYS = ['__proto__', 'constructor', 'prototype', 'toString', 'valueOf', 'hasOwnProperty'] as const;

function parseJsonStrict(text: string): JsonValue {
  const parsed: unknown = JSON.parse(text);
  return normalizeJson(parsed);
}

function normalizeJson(value: unknown): JsonValue {
  if (value === null || typeof value === 'string' || typeof value === 'boolean') return value;
  if (typeof value === 'number') return value;
  if (Array.isArray(value)) return value.map(normalizeJson);
  if (isJsonObject(value)) {
    const out: JsonObject = {};
    for (const [k, v] of Object.entries(value)) {
      out[k] = normalizeJson(v);
    }
    return out;
  }
  throw new Error(`unexpected non-JSON value: ${typeof value}`);
}

function assertRoundTrip(
  validator: SchemaValidator,
  direction: string,
  frame: JsonValue,
): JsonValue {
  expect(validator.validateDirection(direction, frame)).toEqual([]);
  const serialized = JSON.stringify(frame);
  const decoded = parseJsonStrict(serialized);
  expect(canonicalJson(decoded)).toBe(canonicalJson(frame));
  expect(validator.validateDirection(direction, decoded)).toEqual([]);
  return decoded;
}

describe('wire-properties: @voidfab/vulpine-protocol schema-driven frames', () => {
  test('shared wire-frames.v5.json matches deterministic generator and covers every variant', () => {
    const rawText = readFileSync(
      new URL('./fixtures/wire-frames.v5.json', import.meta.url),
      'utf8',
    );
    const onDisk: unknown = JSON.parse(rawText);
    const expected = buildSharedWireFramesFixture(frontendSchema);

    expect(onDisk).toEqual(expected);
    expect(expected.protocol_version).toBe(PROTOCOL_VERSION);
    expect(expected.client_control_tags.length).toBeGreaterThanOrEqual(50);
    expect(expected.server_event_tags.length).toBeGreaterThanOrEqual(70);

    for (const entry of expected.client_controls) {
      assertRoundTrip(frontendValidator, 'client_to_gateway', entry.frame);
    }
    for (const entry of expected.server_events) {
      assertRoundTrip(frontendValidator, 'gateway_to_client', entry.frame);
    }
    for (const malformed of expected.malformed_frames) {
      expect(frontendValidator.validateDirection(malformed.direction, malformed.payload).length).toBeGreaterThan(0);
    }
  });

  test('all ClientControl variants and 256 seeded trials round-trip with unknown-field tolerance', () => {
    const branches = taggedBranches(frontendSchema, 'client_to_gateway');
    for (const tag of branches.keys()) {
      const minimal = frontendGen.generateVariant('client_to_gateway', tag, []);
      expect(minimal.type).toBe(tag);
      assertRoundTrip(frontendValidator, 'client_to_gateway', minimal);

      const withExtra: JsonObject = { ...minimal, __future_optional_field: 'ignored_by_lenient_reader' };
      expect(frontendValidator.validateDirection('client_to_gateway', withExtra)).toEqual([]);
    }

    for (let trial = 0; trial < 256; trial += 1) {
      const tape = makeSeededTape(WIRE_PROPERTIES_SEED + BigInt(trial + 10_000), 384);
      const frame = frontendGen.generateDirection('client_to_gateway', tape);
      assertRoundTrip(frontendValidator, 'client_to_gateway', frame);
    }
  });

  test('all ServerEvent variants and 256 seeded trials round-trip with unknown-field tolerance', () => {
    const branches = taggedBranches(frontendSchema, 'gateway_to_client');
    for (const tag of branches.keys()) {
      const minimal = frontendGen.generateVariant('gateway_to_client', tag, []);
      expect(minimal.type).toBe(tag);
      assertRoundTrip(frontendValidator, 'gateway_to_client', minimal);

      const withExtra: JsonObject = { ...minimal, __future_optional_field: [1, true, 'ok'] };
      expect(frontendValidator.validateDirection('gateway_to_client', withExtra)).toEqual([]);
    }

    for (let trial = 0; trial < 256; trial += 1) {
      const tape = makeSeededTape(WIRE_PROPERTIES_SEED + BigInt(trial + 20_000), 384);
      const frame = frontendGen.generateDirection('gateway_to_client', tape);
      assertRoundTrip(frontendValidator, 'gateway_to_client', frame);
    }
  });

  test('hello handshakes round-trip in both directions across 128 seeded trials', () => {
    expect(PROTOCOL_VERSION).toBeGreaterThanOrEqual(MIN_PROTOCOL_VERSION);
    for (let trial = 0; trial < 128; trial += 1) {
      const clientTape = makeSeededTape(WIRE_PROPERTIES_SEED + BigInt(trial + 30_000), 384);
      const serverTape = makeSeededTape(WIRE_PROPERTIES_SEED + BigInt(trial + 40_000), 384);
      const clientHello = frontendGen.generateVariant('client_to_gateway', 'hello', clientTape);
      const serverHello = frontendGen.generateVariant('gateway_to_client', 'hello', serverTape);
      assertRoundTrip(frontendValidator, 'client_to_gateway', clientHello);
      assertRoundTrip(frontendValidator, 'gateway_to_client', serverHello);
    }
  });

  test('OFFERED_CONTROLS and OFFERED_FIELDS align with frontend.v5 ClientControl schema', () => {
    const branches = taggedBranches(frontendSchema, 'client_to_gateway');
    for (const controlTag of Object.keys(OFFERED_CONTROLS)) {
      expect(branches.has(controlTag)).toBe(true);
    }
    for (const dotted of Object.keys(OFFERED_FIELDS)) {
      const [controlTag, fieldName] = dotted.split('.');
      expect(controlTag).toBeDefined();
      expect(fieldName).toBeDefined();
      const branch = branches.get(controlTag!);
      expect(branch).toBeDefined();
      expect(branch?.properties !== undefined && Object.hasOwn(branch.properties, fieldName!)).toBe(true);
    }
  });

  test('protocol type guards agree with schema-generated phase, render kind, and panel block kinds', () => {
    for (let trial = 0; trial < 64; trial += 1) {
      const tape = makeSeededTape(WIRE_PROPERTIES_SEED + BigInt(trial + 50_000), 256);
      const phaseFrame = frontendGen.generateVariant('gateway_to_client', 'phase', tape);
      expect(isInteractionPhase(phaseFrame.phase)).toBe(true);

      const renderFrame = frontendGen.generateVariant('gateway_to_client', 'render', tape);
      expect(isRenderComponentKind(renderFrame.kind)).toBe(true);
    }

    const panelBlockDef = frontendSchema.definitions?.PanelBlock;
    const panelBlockOneOf = typeof panelBlockDef === 'object' && panelBlockDef !== null && Array.isArray(panelBlockDef.oneOf)
      ? panelBlockDef.oneOf
      : [];
    const blockKinds: string[] = [];
    for (const branch of panelBlockOneOf) {
      if (typeof branch === 'object' && branch !== null && branch.properties?.type) {
        const typeProp = branch.properties.type;
        if (typeof typeProp === 'object' && typeProp !== null && Array.isArray(typeProp.enum) && typeof typeProp.enum[0] === 'string') {
          blockKinds.push(typeProp.enum[0]);
        }
      }
    }
    expect(blockKinds.length).toBe(PANEL_BLOCK_KINDS.length);
    for (const kind of blockKinds) {
      expect(isPanelBlockKind(kind)).toBe(true);
    }

    const renderKindDef = frontendSchema.definitions?.RenderComponentKind;
    const renderOneOf = typeof renderKindDef === 'object' && renderKindDef !== null && Array.isArray(renderKindDef.oneOf)
      ? renderKindDef.oneOf
      : [];
    const renderKinds: string[] = [];
    for (const branch of renderOneOf) {
      if (typeof branch === 'object' && branch !== null && Array.isArray(branch.enum) && typeof branch.enum[0] === 'string') {
        renderKinds.push(branch.enum[0]);
      }
    }
    expect(renderKinds.length).toBe(RENDER_COMPONENT_KINDS.length);
    for (const kind of renderKinds) {
      expect(isRenderComponentKind(kind)).toBe(true);
    }
  });

  test('admin.v6 and decision.v1 schemas round-trip and feed admin validators safely', () => {
    expect(adminSchema['x-vulpine']?.protocol_version).toBe(ADMIN_PROTOCOL_VERSION);

    for (let trial = 0; trial < 64; trial += 1) {
      const tape = makeSeededTape(WIRE_PROPERTIES_SEED + BigInt(trial + 60_000), 512);
      const adminReq = adminGen.generateDirection('request', tape);
      const adminRes = adminGen.generateDirection('response', tape);
      assertRoundTrip(adminValidator, 'request', adminReq);
      assertRoundTrip(adminValidator, 'response', adminRes);

      if (isJsonObject(adminRes) && adminRes.type === 'hardpoints') {
        const res = validateAdminHardpoints(adminRes.hardpoints);
        expect(res === null || typeof res === 'string').toBe(true);
      }
      if (isJsonObject(adminRes) && adminRes.type === 'op') {
        const res = validateAdminOpAnswer(adminRes.answer);
        expect(res === null || typeof res === 'string').toBe(true);
      }

      const decReq = decisionGen.generateDirection('request', tape);
      const decRes = decisionGen.generateDirection('response', tape);
      assertRoundTrip(decisionValidator, 'request', decReq);
      assertRoundTrip(decisionValidator, 'response', decRes);
    }

    const decimalCases: readonly [string, boolean][] = [
      ['0', true],
      ['1', true],
      ['18446744073709551615', true],
      ['18446744073709551616', false],
      ['01', false],
      ['-1', false],
      ['', false],
    ];
    for (const [candidate, valid] of decimalCases) {
      expect(isAdminDecimalU64(candidate)).toBe(valid);
    }
  });

  test('malformed, boundary, and prototype-pollution inputs fail safely without crashing', () => {
    const protoKeysBefore = Object.getOwnPropertyNames(Object.prototype);
    const badInputs: readonly unknown[] = [
      null,
      undefined,
      true,
      false,
      Number.NaN,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
      -1,
      '',
      ' ',
      '__proto__',
      [],
      {},
      ...PROTO_KEYS.map((k) => ({ [k]: { polluted: true }, type: k })),
    ];

    for (const bad of badInputs) {
      expect(isInteractionPhase(bad)).toBe(false);
      expect(isRenderComponentKind(bad)).toBe(false);
      expect(isPanelBlockKind(bad)).toBe(false);
      expect(isAdminDecimalU64(bad)).toBe(false);
      expect(typeof validateAdminHardpoints(bad)).toBe('string');
      expect(typeof validateAdminOpAnswer(bad)).toBe('string');
    }

    expect(Object.getOwnPropertyNames(Object.prototype)).toEqual(protoKeysBefore);
    expect(Reflect.get(Object.prototype, 'polluted')).toBeUndefined();
  });
});
