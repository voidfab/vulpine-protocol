import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { CONTROL_CLASSES, OFFERED_CONTROLS } from '../src/offeredControls';
import { CHIP_TAP_FEATURE, chipActionLabel, chipTapControl } from '../src/presentation';
import {
  completeHarnessHandshake,
  createOpenedClient,
  flushHarnessTick,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// a gateway chip that declares an `action` (the missed-address offer's `run_as_turn`) is a button;
// the tap reaches the gateway as the `chip_tap` control behind the hello feature of the same name: Glyph and Vigil
// declare it, the Core sends a tap only to a gateway whose hello offered it, and the chip event keeps its action for
// the skin. These fakes are a socket, not a gateway.

describe('chipTapControl', () => {
  test('the frame names the chip and its action, nothing else', () => {
    expect(chipTapControl(7, 'run_as_turn')).toEqual({ type: 'chip_tap', id: 7, action: 'run_as_turn' });
    expect(chipActionLabel('run_as_turn')).toBe('Run it');
  });

  test('the control is additive behind its own feature', () => {
    expect(OFFERED_CONTROLS.chip_tap).toBe(CHIP_TAP_FEATURE);
    expect(CONTROL_CLASSES.chip_tap).toBe('additive');
  });
});

const OFFERED = ['presence', 'chips', 'chip_tap'];
const OLDER_OFFERED = ['presence', 'chips'];

const taps = (frames: unknown[]) => frames.filter(
  (frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'chip_tap',
);

const declared = (frames: unknown[]): string[] => {
  const helloFrame = frames.find(
    (frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'hello',
  );
  if (typeof helloFrame !== 'object' || helloFrame === null) return [];
  const caps: unknown = Reflect.get(helloFrame, 'capabilities');
  if (typeof caps !== 'object' || caps === null) return [];
  const features: unknown = Reflect.get(caps, 'features');
  return Array.isArray(features) ? features.filter((f): f is string => typeof f === 'string') : [];
};

async function bindChipClient(chipTap: boolean, features: string[] = OFFERED) {
  const opened = createOpenedClient({
    clientId: 'chip-tap',
    clientOptions: { model: 'm', reconnectInitialDelayMs: 0, reconnectJitter: () => 0, chipTap },
  });
  await completeHarnessHandshake(opened.socket, { features });
  return opened;
}

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('the Client Core carries a chip tap', () => {
  test('a declaring skin sees the chip with its action and its tap goes out once per call', async () => {
    const { client: voice, socket, events: seen } = await bindChipClient(true);
    expect(declared(socket.sentJson())).toContain('chip_tap');
    socket.receive({
      type: 'chip', id: 4, kind: 'radio', text_key: 'missed_address_offer', tone: 'ok',
      turn_id: null, ttl_ms: 30000, seq: 2, at_ms: 1, action: 'run_as_turn',
    });
    await flushHarnessTick();
    const chip = seen.find((event) => event.type === 'chip');
    expect(chip && chip.type === 'chip' ? chip.chip.action : null).toBe('run_as_turn');
    expect(voice.tapChip(4, 'run_as_turn')).toBe(true);
    expect(taps(socket.sentJson())).toEqual([{ type: 'chip_tap', id: 4, action: 'run_as_turn' }]);
  });

  test('a gateway whose hello does not offer chip_tap is never sent one', async () => {
    const { client: voice, socket } = await bindChipClient(true, OLDER_OFFERED);
    expect(voice.tapChip(4, 'run_as_turn')).toBe(false);
    expect(taps(socket.sentJson())).toEqual([]);
  });

  test('a client that did not declare the feature never sends it', async () => {
    const { client: voice, socket } = await bindChipClient(false);
    expect(declared(socket.sentJson())).not.toContain('chip_tap');
    expect(voice.tapChip(4, 'run_as_turn')).toBe(false);
    expect(taps(socket.sentJson())).toEqual([]);
  });
});
