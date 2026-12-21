import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';

export type JsonPrimitive = string | number | boolean | null;
export type JsonValue = JsonPrimitive | JsonValue[] | JsonObject;
export interface JsonObject {
  [key: string]: JsonValue;
}

export interface SchemaMap {
  [key: string]: SchemaEntry;
}

export interface VulpineFrameRefs {
  [direction: string]: string;
}

export interface VulpineExtension {
  wire?: string;
  protocol_version?: number;
  min_protocol_version?: number;
  frames?: VulpineFrameRefs;
}

export interface SchemaObject {
  $ref?: string;
  type?: string | string[];
  enum?: JsonValue[];
  const?: JsonValue;
  minimum?: number;
  maximum?: number;
  pattern?: string;
  format?: string;
  items?: SchemaEntry | SchemaEntry[];
  minItems?: number;
  maxItems?: number;
  uniqueItems?: boolean;
  properties?: SchemaMap;
  required?: string[];
  additionalProperties?: SchemaEntry;
  allOf?: SchemaEntry[];
  anyOf?: SchemaEntry[];
  oneOf?: SchemaEntry[];
  definitions?: SchemaMap;
  'x-vulpine'?: VulpineExtension;
}

export type SchemaEntry = boolean | SchemaObject;

export interface SharedWireFrameEntry {
  tag: string;
  variant: 'minimal' | 'seeded';
  frame: JsonObject;
}

export interface MalformedWireCase {
  label: string;
  direction: 'client_to_gateway' | 'gateway_to_client';
  payload: JsonValue;
}

export interface SharedWireFramesFixture {
  schema: number;
  source_schema: string;
  protocol_version: number;
  seed: string;
  client_control_tags: string[];
  server_event_tags: string[];
  client_controls: SharedWireFrameEntry[];
  server_events: SharedWireFrameEntry[];
  malformed_frames: MalformedWireCase[];
  digest: string;
}

export const WIRE_PROPERTIES_SEED = 0x50425431n;
const U64_MASK = 0xffff_ffff_ffff_ffffn;
const ADMIN_DECIMAL_U64_PATTERN = '^(0|[1-9][0-9]{0,19})$';
const ADMIN_DECIMAL_U64_RE = /^(0|[1-9][0-9]{0,19})$/;
const MAX_SAFE_INT = Number.MAX_SAFE_INTEGER;
const MIN_SAFE_INT = Number.MIN_SAFE_INTEGER;

const STRINGS: readonly string[] = [
  '',
  'a',
  'Mixed_Case',
  'with space',
  'quote " and back\\slash',
  '\u00e9t\u00e9 \u00fcber \u{1f98a}',
  'line\nbreak\ttab',
  'UPPER',
  'dot.and-dash',
  '\u0007bell',
];

const KEYS: readonly string[] = [
  'key',
  'HomeTown',
  'UPPER',
  'camelCase',
  'with space',
  'dot.key',
  '\u00fcmlaut',
  'a',
  'B',
  'x-1',
];

class ChoiceTape {
  private readonly choices: readonly bigint[];
  private at = 0;

  constructor(choices: readonly bigint[]) {
    this.choices = choices;
  }

  draw(): bigint {
    const choice = this.at < this.choices.length ? this.choices[this.at]! : 0n;
    this.at += 1;
    return choice;
  }

  below(n: number): number {
    if (n <= 1) return 0;
    return Number(this.draw() % BigInt(n));
  }

  coin(): boolean {
    return this.below(2) === 1;
  }
}

export function makeSeededTape(seed: bigint, length = 512): bigint[] {
  let state = seed & U64_MASK;
  const out: bigint[] = [];
  for (let i = 0; i < length; i += 1) {
    state = (state + 0x9e3779b97f4a7c15n) & U64_MASK;
    let z = state;
    z = ((z ^ (z >> 30n)) * 0xbf58476d1ce4e5b9n) & U64_MASK;
    z = ((z ^ (z >> 27n)) * 0x94d049bb133111ebn) & U64_MASK;
    out.push((z ^ (z >> 31n)) & U64_MASK);
  }
  return out;
}

export function isJsonObject(value: unknown): value is JsonObject {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function isSchemaObject(entry: SchemaEntry | undefined): entry is SchemaObject {
  return typeof entry === 'object' && entry !== null && !Array.isArray(entry);
}

function toJsonValue(value: unknown): JsonValue {
  if (value === null || typeof value === 'string' || typeof value === 'boolean') return value;
  if (typeof value === 'number') return Number.isFinite(value) ? value : 0;
  if (Array.isArray(value)) return value.map(toJsonValue);
  if (typeof value === 'object') {
    const out: JsonObject = {};
    for (const [k, v] of Object.entries(value)) {
      if (v !== undefined) out[k] = toJsonValue(v);
    }
    return out;
  }
  return null;
}

export function loadContractSchema(relativePath: string): SchemaObject {
  const url = new URL(`../../../../../docs/contracts/${relativePath}`, import.meta.url);
  const parsed: unknown = JSON.parse(readFileSync(url, 'utf8'));
  if (!isJsonObject(parsed)) {
    throw new Error(`schema is not an object: ${relativePath}`);
  }
  return parsed;
}

function frameRef(schema: SchemaObject, direction: string): string {
  const ref = schema['x-vulpine']?.frames?.[direction];
  if (typeof ref !== 'string' || !ref.startsWith('#/definitions/')) {
    throw new Error(`missing x-vulpine.frames.${direction}`);
  }
  return ref;
}

function resolveRef(root: SchemaObject, ref: string): SchemaObject {
  const prefix = '#/definitions/';
  if (!ref.startsWith(prefix)) {
    throw new Error(`unsupported $ref: ${ref}`);
  }
  const name = ref.slice(prefix.length);
  const found = root.definitions?.[name];
  if (!isSchemaObject(found)) {
    throw new Error(`undefined schema ref: ${ref}`);
  }
  return found;
}

function branchTag(branch: SchemaEntry): string | null {
  if (!isSchemaObject(branch)) return null;
  const typeProp = branch.properties?.type;
  if (!isSchemaObject(typeProp)) return null;
  if (typeof typeProp.const === 'string') return typeProp.const;
  if (Array.isArray(typeProp.enum) && typeof typeProp.enum[0] === 'string') {
    return typeProp.enum[0];
  }
  return null;
}

export function taggedBranches(root: SchemaObject, direction: string): Map<string, SchemaObject> {
  const def = resolveRef(root, frameRef(root, direction));
  const list = def.oneOf ?? def.anyOf;
  if (!Array.isArray(list)) {
    throw new Error(`direction ${direction} is not a tagged enum`);
  }
  const map = new Map<string, SchemaObject>();
  for (const branch of list) {
    const tag = branchTag(branch);
    if (tag !== null && isSchemaObject(branch)) {
      map.set(tag, branch);
    }
  }
  return map;
}

function formatRange(format: string | undefined): [number, number] {
  switch (format) {
    case 'uint8':
      return [0, 255];
    case 'uint16':
      return [0, 65535];
    case 'uint32':
      return [0, 0xffff_ffff];
    case 'uint64':
    case 'uint':
      return [0, MAX_SAFE_INT];
    case 'int8':
      return [-128, 127];
    case 'int16':
      return [-32768, 32767];
    case 'int32':
      return [-2147483648, 2147483647];
    default:
      return [MIN_SAFE_INT, MAX_SAFE_INT];
  }
}

function mergeGenerated(base: JsonValue | undefined, next: JsonValue): JsonValue {
  if (base === undefined) return next;
  if (isJsonObject(base) && isJsonObject(next)) {
    const merged: JsonObject = { ...base };
    for (const [key, val] of Object.entries(next)) {
      if (!Object.hasOwn(merged, key)) {
        merged[key] = val;
      }
    }
    return merged;
  }
  return next;
}

function jsonDeepEqual(a: JsonValue, b: JsonValue): boolean {
  return canonicalJson(a) === canonicalJson(b);
}

export function canonicalJson(value: JsonValue): string {
  if (value === null || typeof value !== 'object') {
    return JSON.stringify(value);
  }
  if (Array.isArray(value)) {
    return `[${value.map(canonicalJson).join(',')}]`;
  }
  const keys = Object.keys(value).sort();
  return `{${keys.map((k) => `${JSON.stringify(k)}:${canonicalJson(value[k]!)}`).join(',')}}`;
}

function sha256Hex(value: JsonValue): string {
  return createHash('sha256').update(canonicalJson(value), 'utf8').digest('hex');
}

export class SchemaGenerator {
  private readonly root: SchemaObject;
  private readonly maxDepth: number;

  constructor(root: SchemaObject, maxDepth = 6) {
    this.root = root;
    this.maxDepth = maxDepth;
  }

  generateDirection(direction: string, choices: readonly bigint[]): JsonValue {
    const def = resolveRef(this.root, frameRef(this.root, direction));
    return this.value(def, new ChoiceTape(choices), 0);
  }

  generateVariant(direction: string, tag: string, choices: readonly bigint[]): JsonObject {
    const branch = taggedBranches(this.root, direction).get(tag);
    if (!branch) {
      throw new Error(`unknown ${direction} variant: ${tag}`);
    }
    const generated = this.value(branch, new ChoiceTape(choices), 1);
    if (!isJsonObject(generated)) {
      throw new Error(`variant ${tag} did not generate an object`);
    }
    return generated;
  }

  value(entry: SchemaEntry, tape: ChoiceTape, depth: number): JsonValue {
    if (entry === true) return this.anything(tape, depth);
    if (entry === false) return null;
    if (typeof entry.$ref === 'string') {
      return this.value(resolveRef(this.root, entry.$ref), tape, depth + 1);
    }
    if (entry.const !== undefined) return toJsonValue(entry.const);
    if (Array.isArray(entry.enum) && entry.enum.length > 0) {
      return toJsonValue(entry.enum[tape.below(entry.enum.length)]);
    }
    let out = this.typed(entry, tape, depth);
    if (Array.isArray(entry.allOf)) {
      for (const sub of entry.allOf) {
        out = mergeGenerated(out, this.value(sub, tape, depth + 1));
      }
    }
    for (const branches of [entry.anyOf, entry.oneOf]) {
      if (Array.isArray(branches) && branches.length > 0) {
        const pick = this.pickBranch(branches, tape, depth);
        out = mergeGenerated(out, this.value(branches[pick]!, tape, depth + 1));
      }
    }
    return out === undefined ? this.anything(tape, depth) : out;
  }

  private pickBranch(branches: readonly SchemaEntry[], tape: ChoiceTape, depth: number): number {
    if (depth >= this.maxDepth) {
      const nullIdx = branches.findIndex((b) => isSchemaObject(b) && b.type === 'null');
      return nullIdx >= 0 ? nullIdx : 0;
    }
    return tape.below(branches.length);
  }

  private typed(schema: SchemaObject, tape: ChoiceTape, depth: number): JsonValue | undefined {
    const kinds = this.extractTypes(schema);
    if (kinds.length === 0) return undefined;
    const kind = depth >= this.maxDepth && kinds.includes('null')
      ? 'null'
      : kinds[tape.below(kinds.length)]!;
    switch (kind) {
      case 'null':
        return null;
      case 'boolean':
        return tape.coin();
      case 'integer':
        return this.integer(schema, tape);
      case 'number':
        return this.number(schema, tape);
      case 'string':
        return this.string(schema, tape);
      case 'array':
        return this.array(schema, tape, depth);
      case 'object':
        return this.object(schema, tape, depth);
      default:
        throw new Error(`unknown JSON Schema type: ${kind}`);
    }
  }

  private extractTypes(schema: SchemaObject): string[] {
    if (typeof schema.type === 'string') return [schema.type];
    if (Array.isArray(schema.type)) return schema.type;
    if (schema.properties !== undefined) return ['object'];
    return [];
  }

  private integer(schema: SchemaObject, tape: ChoiceTape): number {
    let [low, high] = formatRange(schema.format);
    if (typeof schema.minimum === 'number') low = Math.max(low, Math.ceil(schema.minimum));
    if (typeof schema.maximum === 'number') high = Math.min(high, Math.floor(schema.maximum));
    if (high < low) high = low;
    const nearZero = Math.min(Math.max(0, low), high);
    const pick = tape.below(6);
    if (pick === 0) return nearZero;
    if (pick === 1) return Math.min(nearZero + 1, high);
    if (pick === 2) return low;
    if (pick === 3) return high;
    const span = BigInt(high - low) + 1n;
    const raw = (tape.draw() * 0x9e3779b97f4a7c15n + tape.draw()) % span;
    return low + Number(raw);
  }

  private number(schema: SchemaObject, tape: ChoiceTape): number {
    const pick = tape.below(6);
    let n = 0;
    if (pick === 1) n = 0.5;
    else if (pick === 2) n = -1.25;
    else if (pick === 3) n = Number(tape.draw() % 10001n) / 100;
    else if (pick === 4) n = Number(tape.draw() % 1000001n) / 1000000;
    else if (pick === 5) n = (Number(tape.draw() % 2000001n) - 1000000) / 1000;
    if (schema.format === 'float') n = Math.fround(n);
    const low = schema.minimum;
    const high = schema.maximum;
    if (typeof low === 'number' && typeof high === 'number') {
      if (n < low || n > high) {
        const unit = Math.abs(n) % 1;
        n = low + unit * (high - low);
      }
    } else if (typeof low === 'number' && n < low) {
      n = low + Math.min(Math.abs(low - n), 1e9);
    } else if (typeof high === 'number' && n > high) {
      n = high - Math.min(Math.abs(n - high), 1e9);
    }
    return Number.isFinite(n) ? n : 0;
  }

  private string(schema: SchemaObject, tape: ChoiceTape): string {
    if (typeof schema.pattern === 'string') {
      if (schema.pattern !== ADMIN_DECIMAL_U64_PATTERN) {
        throw new Error(`unsupported schema pattern: ${schema.pattern}`);
      }
      return tape.draw().toString(10);
    }
    const idx = tape.below(STRINGS.length + 2);
    if (idx < STRINGS.length) return STRINGS[idx]!;
    const len = tape.below(13);
    let out = '';
    for (let i = 0; i < len; i += 1) {
      const c = tape.below(64);
      if (c < 26) out += String.fromCharCode(97 + c);
      else if (c < 52) out += String.fromCharCode(65 + c - 26);
      else if (c < 62) out += String.fromCharCode(48 + c - 52);
      else out += c === 62 ? '_' : '\u03bb';
    }
    return out;
  }

  private array(schema: SchemaObject, tape: ChoiceTape, depth: number): JsonValue[] {
    if (Array.isArray(schema.items)) {
      return schema.items.map((sub) => this.value(sub, tape, depth + 1));
    }
    const min = typeof schema.minItems === 'number' ? schema.minItems : 0;
    const rawMax = typeof schema.maxItems === 'number' ? schema.maxItems : min + 3;
    const max = Math.min(rawMax, min + 3);
    const len = depth >= this.maxDepth ? min : min + tape.below(Math.max(1, max - min + 1));
    const itemSchema: SchemaEntry = schema.items ?? true;
    const unique = schema.uniqueItems === true;
    const items: JsonValue[] = [];
    for (let i = 0; i < len; i += 1) {
      const next = this.value(itemSchema, tape, depth + 1);
      if (!(unique && items.some((existing) => jsonDeepEqual(existing, next)))) {
        items.push(next);
      }
    }
    return items;
  }

  private object(schema: SchemaObject, tape: ChoiceTape, depth: number): JsonObject {
    const required = new Set(schema.required ?? []);
    const out: JsonObject = {};
    const props = schema.properties;
    if (props !== undefined) {
      for (const [key, sub] of Object.entries(props)) {
        if (required.has(key) || (depth < this.maxDepth && tape.coin())) {
          out[key] = this.value(sub, tape, depth + 1);
        }
      }
    }
    const isMap = props === undefined || Object.keys(props).length === 0;
    if (isMap && schema.additionalProperties !== undefined && schema.additionalProperties !== false && depth < this.maxDepth) {
      const count = tape.below(4);
      for (let i = 0; i < count; i += 1) {
        const key = KEYS[tape.below(KEYS.length)]!;
        out[key] = this.value(schema.additionalProperties, tape, depth + 1);
      }
    }
    return out;
  }

  private anything(tape: ChoiceTape, depth: number): JsonValue {
    const pick = tape.below(depth >= this.maxDepth ? 5 : 7);
    if (pick === 0) return null;
    if (pick === 1) return tape.coin();
    if (pick === 2) return tape.below(1000) - 500;
    if (pick === 3) return Number(tape.draw() % 10001n) / 100;
    if (pick === 4) return STRINGS[tape.below(STRINGS.length)]!;
    if (pick === 5) {
      const len = tape.below(3);
      const out: JsonValue[] = [];
      for (let i = 0; i < len; i += 1) out.push(this.anything(tape, depth + 1));
      return out;
    }
    const out: JsonObject = {};
    const len = tape.below(3);
    for (let i = 0; i < len; i += 1) {
      out[KEYS[tape.below(KEYS.length)]!] = this.anything(tape, depth + 1);
    }
    return out;
  }
}

function typeMatches(kind: string, value: JsonValue): boolean {
  switch (kind) {
    case 'null':
      return value === null;
    case 'boolean':
      return typeof value === 'boolean';
    case 'string':
      return typeof value === 'string';
    case 'array':
      return Array.isArray(value);
    case 'object':
      return isJsonObject(value);
    case 'number':
      return typeof value === 'number' && Number.isFinite(value);
    case 'integer':
      return typeof value === 'number' && Number.isFinite(value) && Number.isInteger(value);
    default:
      return false;
  }
}

export class SchemaValidator {
  private readonly root: SchemaObject;

  constructor(root: SchemaObject) {
    this.root = root;
  }

  validateDirection(direction: string, value: JsonValue): string[] {
    const ref = frameRef(this.root, direction);
    return this.errors({ $ref: ref }, value, direction);
  }

  errors(entry: SchemaEntry, value: JsonValue, at: string): string[] {
    const out: string[] = [];
    this.check(entry, value, at, out);
    return out;
  }

  private check(entry: SchemaEntry, value: JsonValue, at: string, out: string[]): void {
    if (entry === true) return;
    if (entry === false) {
      out.push(`${at}: nothing is allowed here`);
      return;
    }
    if (typeof entry.$ref === 'string') {
      this.check(resolveRef(this.root, entry.$ref), value, at, out);
    }
    if (!this.checkPrimitives(entry, value, at, out)) return;
    if (Array.isArray(value)) this.checkArray(entry, value, at, out);
    if (isJsonObject(value)) this.checkObject(entry, value, at, out);
    this.checkCombinators(entry, value, at, out);
  }

  private checkPrimitives(entry: SchemaObject, value: JsonValue, at: string, out: string[]): boolean {
    if (entry.type !== undefined) {
      const kinds = Array.isArray(entry.type) ? entry.type : [entry.type];
      if (!kinds.some((k) => typeMatches(k, value))) {
        out.push(`${at}: expected ${kinds.join('|')}`);
        return false;
      }
    }
    if (Array.isArray(entry.enum) && !entry.enum.some((opt) => jsonDeepEqual(opt, value))) {
      out.push(`${at}: not in enum`);
    }
    if (entry.const !== undefined && !jsonDeepEqual(entry.const, value)) {
      out.push(`${at}: not equal to const`);
    }
    if (typeof value === 'number') {
      if (typeof entry.minimum === 'number' && value < entry.minimum) out.push(`${at}: below minimum`);
      if (typeof entry.maximum === 'number' && value > entry.maximum) out.push(`${at}: above maximum`);
    }
    if (typeof entry.pattern === 'string' && typeof value === 'string') {
      if (entry.pattern === ADMIN_DECIMAL_U64_PATTERN && !ADMIN_DECIMAL_U64_RE.test(value)) {
        out.push(`${at}: invalid decimal u64`);
      }
    }
    return true;
  }

  private checkArray(entry: SchemaObject, items: readonly JsonValue[], at: string, out: string[]): void {
    if (typeof entry.minItems === 'number' && items.length < entry.minItems) {
      out.push(`${at}: fewer than ${entry.minItems} items`);
    }
    if (typeof entry.maxItems === 'number' && items.length > entry.maxItems) {
      out.push(`${at}: more than ${entry.maxItems} items`);
    }
    if (Array.isArray(entry.items)) {
      const limit = Math.min(entry.items.length, items.length);
      for (let i = 0; i < limit; i += 1) {
        this.check(entry.items[i]!, items[i]!, `${at}[${i}]`, out);
      }
    } else if (entry.items !== undefined) {
      for (let i = 0; i < items.length; i += 1) {
        this.check(entry.items, items[i]!, `${at}[${i}]`, out);
      }
    }
  }

  private checkObject(entry: SchemaObject, obj: JsonObject, at: string, out: string[]): void {
    if (Array.isArray(entry.required)) {
      for (const req of entry.required) {
        if (!Object.hasOwn(obj, req)) out.push(`${at}: missing required ${req}`);
      }
    }
    const props = entry.properties;
    for (const [key, val] of Object.entries(obj)) {
      if (props !== undefined && Object.hasOwn(props, key)) {
        this.check(props[key]!, val, `${at}.${key}`, out);
      } else if (entry.additionalProperties !== undefined) {
        this.check(entry.additionalProperties, val, `${at}.${key}`, out);
      }
    }
  }

  private checkCombinators(entry: SchemaObject, value: JsonValue, at: string, out: string[]): void {
    if (Array.isArray(entry.allOf)) {
      for (const sub of entry.allOf) this.check(sub, value, at, out);
    }
    if (Array.isArray(entry.anyOf)) {
      if (!entry.anyOf.some((sub) => this.errors(sub, value, at).length === 0)) {
        out.push(`${at}: matches no anyOf branch`);
      }
    }
    if (Array.isArray(entry.oneOf)) {
      const matched = entry.oneOf.filter((sub) => this.errors(sub, value, at).length === 0).length;
      if (matched !== 1) out.push(`${at}: matches ${matched} oneOf branches`);
    }
  }
}

function buildMalformedCases(): MalformedWireCase[] {
  return [
    { label: 'null_payload', direction: 'gateway_to_client', payload: null },
    { label: 'array_payload', direction: 'gateway_to_client', payload: ['hello'] },
    { label: 'number_payload', direction: 'client_to_gateway', payload: 42 },
    { label: 'missing_type_server', direction: 'gateway_to_client', payload: { protocol_version: 5 } },
    { label: 'missing_type_client', direction: 'client_to_gateway', payload: { client: 'vigil' } },
    { label: 'unknown_server_tag', direction: 'gateway_to_client', payload: { type: 'future_unregistered_event_v99' } },
    { label: 'unknown_client_tag', direction: 'client_to_gateway', payload: { type: 'future_unregistered_control_v99' } },
    { label: 'phase_out_of_enum', direction: 'gateway_to_client', payload: { type: 'phase', phase: 'connecting' } },
    { label: 'hello_negative_version', direction: 'gateway_to_client', payload: { type: 'hello', protocol_version: -1, binary_audio: true } },
    { label: 'render_bad_kind', direction: 'gateway_to_client', payload: { type: 'render', render_id: 'r1', kind: 'unknown.v9', status: 'complete', data: {} } },
    { label: 'update_needed_missing_floor', direction: 'gateway_to_client', payload: { type: 'update_needed', side: 'client', product: 'vigil', version: '1.0.0' } },
    { label: 'audio_chunk_negative_len', direction: 'gateway_to_client', payload: { type: 'audio_chunk', turn_id: 't1', index: '0', byte_len: -16, sample_rate_hz: 16000, channels: 1 } },
    { label: 'proto_pollution_phase', direction: 'gateway_to_client', payload: { type: 'phase', phase: '__proto__' } },
    { label: 'client_hello_missing_owner', direction: 'client_to_gateway', payload: { type: 'hello', client: 'vigil' } },
  ];
}

export function buildSharedWireFramesFixture(schema: SchemaObject): SharedWireFramesFixture {
  const gen = new SchemaGenerator(schema);
  const clientTags = [...taggedBranches(schema, 'client_to_gateway').keys()].sort();
  const serverTags = [...taggedBranches(schema, 'gateway_to_client').keys()].sort();

  const clientControls: SharedWireFrameEntry[] = [];
  for (let i = 0; i < clientTags.length; i += 1) {
    const tag = clientTags[i]!;
    clientControls.push({ tag, variant: 'minimal', frame: gen.generateVariant('client_to_gateway', tag, []) });
    clientControls.push({
      tag,
      variant: 'seeded',
      frame: gen.generateVariant('client_to_gateway', tag, makeSeededTape(WIRE_PROPERTIES_SEED + BigInt(i + 1), 384)),
    });
  }

  const serverEvents: SharedWireFrameEntry[] = [];
  for (let i = 0; i < serverTags.length; i += 1) {
    const tag = serverTags[i]!;
    serverEvents.push({ tag, variant: 'minimal', frame: gen.generateVariant('gateway_to_client', tag, []) });
    serverEvents.push({
      tag,
      variant: 'seeded',
      frame: gen.generateVariant('gateway_to_client', tag, makeSeededTape(WIRE_PROPERTIES_SEED + 1000n + BigInt(i + 1), 384)),
    });
  }

  const malformed = buildMalformedCases();
  const payloadForDigest: JsonObject = {
    schema: 1,
    source_schema: 'docs/contracts/schema/frontend.v5.schema.json',
    protocol_version: schema['x-vulpine']?.protocol_version ?? 5,
    seed: `0x${WIRE_PROPERTIES_SEED.toString(16)}`,
    client_control_tags: clientTags,
    server_event_tags: serverTags,
    client_controls: clientControls.map((e) => ({ tag: e.tag, variant: e.variant, frame: e.frame })),
    server_events: serverEvents.map((e) => ({ tag: e.tag, variant: e.variant, frame: e.frame })),
    malformed_frames: malformed.map((m) => ({ label: m.label, direction: m.direction, payload: m.payload })),
  };

  return {
    schema: 1,
    source_schema: 'docs/contracts/schema/frontend.v5.schema.json',
    protocol_version: schema['x-vulpine']?.protocol_version ?? 5,
    seed: `0x${WIRE_PROPERTIES_SEED.toString(16)}`,
    client_control_tags: clientTags,
    server_event_tags: serverTags,
    client_controls: clientControls,
    server_events: serverEvents,
    malformed_frames: malformed,
    digest: sha256Hex(payloadForDigest),
  };
}
