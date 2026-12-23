import { describe, expect, test } from 'bun:test';
import {
  ADMIN_PROTOCOL_VERSION,
  MIN_PROTOCOL_VERSION,
  MIN_VERSION,
  OFFERED_CONTROLS,
  OFFERED_FIELDS,
  PANEL_BLOCK_KINDS,
  PROTOCOL_VERSION,
  RENDER_COMPONENT_KINDS,
  VERSION,
  isInteractionPhase,
  isPanelBlockKind,
  isRenderComponentKind,
} from '../src/index';

const PROTO_KEYS = ['__proto__', 'constructor', 'prototype', 'toString', 'valueOf', 'hasOwnProperty'] as const;
const VALID_PHASES = ['idle', 'listening', 'armed', 'thinking', 'speaking', 'interrupted'] as const;

function makeSplitMix32(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x9e3779b9) >>> 0;
    let z = state;
    z = Math.imul(z ^ (z >>> 16), 0x85ebca6b) >>> 0;
    z = Math.imul(z ^ (z >>> 13), 0xc2b2ae35) >>> 0;
    return ((z ^ (z >>> 16)) >>> 0) / 0x1_0000_0000;
  };
}

function randomInt(rng: () => number, maxExclusive: number): number {
  return Math.floor(rng() * maxExclusive);
}

function randomAdversarialString(rng: () => number, validPool: readonly string[]): string {
  const mode = randomInt(rng, 8);
  if (mode === 0) return PROTO_KEYS[randomInt(rng, PROTO_KEYS.length)]!;
  if (mode === 1) return `${validPool[randomInt(rng, validPool.length)]!}\u0000`;
  if (mode === 2) return ` ${validPool[randomInt(rng, validPool.length)]!} `;
  if (mode === 3) return validPool[randomInt(rng, validPool.length)]!.toUpperCase();
  if (mode === 4) return 'x'.repeat(256 + randomInt(rng, 2048));
  if (mode === 5) return `\u001f${validPool[randomInt(rng, validPool.length)]!}\u007f`;
  if (mode === 6) return '';
  const len = 1 + randomInt(rng, 24);
  let out = '';
  for (let i = 0; i < len; i += 1) {
    out += String.fromCharCode(randomInt(rng, 160));
  }
  return out;
}

function randomAdversarialValue(rng: () => number, validPool: readonly string[]): unknown {
  const kind = randomInt(rng, 10);
  if (kind === 0) return null;
  if (kind === 1) return undefined;
  if (kind === 2) return rng() < 0.5;
  if (kind === 3) return [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, -1, 0, 5][randomInt(rng, 6)];
  if (kind === 4) return BigInt(randomInt(rng, 100));
  if (kind === 5) return Symbol('probe');
  if (kind === 6) return [validPool[0]];
  if (kind === 7) return { toString: () => validPool[0] };
  if (kind === 8) return Object.create(null);
  return randomAdversarialString(rng, validPool);
}

describe('gateway-protocol-ts adversarial formal verification', () => {
  test('version bounds and exported wire tables uphold strict invariants', () => {
    expect(Number.isSafeInteger(PROTOCOL_VERSION)).toBe(true);
    expect(Number.isSafeInteger(MIN_PROTOCOL_VERSION)).toBe(true);
    expect(Number.isSafeInteger(ADMIN_PROTOCOL_VERSION)).toBe(true);
    expect(PROTOCOL_VERSION).toBeGreaterThanOrEqual(MIN_PROTOCOL_VERSION);
    expect(ADMIN_PROTOCOL_VERSION).toBeGreaterThanOrEqual(PROTOCOL_VERSION);
    expect(VERSION).toBe(PROTOCOL_VERSION);
    expect(MIN_VERSION).toBe(MIN_PROTOCOL_VERSION);
    expect(Object.isFrozen(OFFERED_CONTROLS)).toBe(true);
    expect(Object.isFrozen(OFFERED_FIELDS)).toBe(true);
    expect(Object.isFrozen(RENDER_COMPONENT_KINDS)).toBe(true);
    expect(Object.isFrozen(PANEL_BLOCK_KINDS)).toBe(true);

    const snake = /^[a-z][a-z0-9_]{0,63}$/;
    const dotted = /^[a-z][a-z0-9_]{0,63}\.[a-z][a-z0-9_]{0,63}$/;
    for (const [k, v] of Object.entries(OFFERED_CONTROLS)) {
      expect(snake.test(k)).toBe(true);
      expect(snake.test(v)).toBe(true);
    }
    for (const [k, v] of Object.entries(OFFERED_FIELDS)) {
      expect(dotted.test(k)).toBe(true);
      expect(snake.test(v)).toBe(true);
    }
    for (const key of PROTO_KEYS) {
      expect(Object.hasOwn(OFFERED_CONTROLS, key)).toBe(false);
      expect(Object.hasOwn(OFFERED_FIELDS, key)).toBe(false);
    }
  });

  test('isRenderComponentKind is total, prototype-safe, and exact across 512 adversarial trials', () => {
    const rng = makeSplitMix32(0x1357_2468);
    const known = new Set<string>(RENDER_COMPONENT_KINDS);
    expect(known.size).toBe(RENDER_COMPONENT_KINDS.length);
    for (const kind of RENDER_COMPONENT_KINDS) {
      expect(isRenderComponentKind(kind)).toBe(true);
    }
    for (const key of PROTO_KEYS) {
      expect(isRenderComponentKind(key)).toBe(false);
    }
    for (let trial = 0; trial < 512; trial += 1) {
      const value = randomAdversarialValue(rng, RENDER_COMPONENT_KINDS);
      const expected = typeof value === 'string' && known.has(value);
      expect(isRenderComponentKind(value)).toBe(expected);
    }
  });

  test('isPanelBlockKind is total, prototype-safe, and exact across 512 adversarial trials', () => {
    const rng = makeSplitMix32(0x2468_1357);
    const known = new Set<string>(PANEL_BLOCK_KINDS);
    expect(known.size).toBe(PANEL_BLOCK_KINDS.length);
    for (const kind of PANEL_BLOCK_KINDS) {
      expect(isPanelBlockKind(kind)).toBe(true);
    }
    for (const key of PROTO_KEYS) {
      expect(isPanelBlockKind(key)).toBe(false);
    }
    for (let trial = 0; trial < 512; trial += 1) {
      const value = randomAdversarialValue(rng, PANEL_BLOCK_KINDS);
      const expected = typeof value === 'string' && known.has(value);
      expect(isPanelBlockKind(value)).toBe(expected);
    }
  });

  test('isInteractionPhase is total, prototype-safe, and excludes local phases across 512 trials', () => {
    const rng = makeSplitMix32(0x9876_5432);
    const known = new Set<string>(VALID_PHASES);
    for (const phase of VALID_PHASES) {
      expect(isInteractionPhase(phase)).toBe(true);
    }
    for (const local of ['connecting', 'error', ...PROTO_KEYS]) {
      expect(isInteractionPhase(local)).toBe(false);
    }
    for (let trial = 0; trial < 512; trial += 1) {
      const value = randomAdversarialValue(rng, VALID_PHASES);
      const expected = typeof value === 'string' && known.has(value);
      expect(isInteractionPhase(value)).toBe(expected);
    }
  });
});
