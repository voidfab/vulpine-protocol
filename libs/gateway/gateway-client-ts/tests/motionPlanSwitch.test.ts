import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { CONTROL_CLASSES, OFFERED_CONTROLS } from '../src/offeredControls';
import { MOTION_PLAN_SWITCH_FEATURE, motionPlanSwitchControl } from '../src/presentation';
import {
  completeHarnessHandshake,
  createOpenedClient,
  harnessSockets,
  harnessWindowTimers,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// the skin's motion-plan switch (the Glyph's Operations > Look > "Fox follows replies") reaches the
// gateway as the `motion_plan_switch` control, behind the hello feature of the same name: the Glyph declares it, and
// the Core sends the switch's position only to a gateway whose hello offered it, on each change and again after every
// bind. These fakes are a socket, not a gateway.

describe('motionPlanSwitchControl', () => {
  test('the frame carries the position', () => {
    expect(motionPlanSwitchControl(false)).toEqual({ type: 'motion_plan_switch', on: false });
    expect(motionPlanSwitchControl(true)).toEqual({ type: 'motion_plan_switch', on: true });
  });

  test('the control is additive behind its own feature', () => {
    expect(OFFERED_CONTROLS.motion_plan_switch).toBe(MOTION_PLAN_SWITCH_FEATURE);
    expect(CONTROL_CLASSES.motion_plan_switch).toBe('additive');
  });
});

const MOTION_PLAN_FEATURES = ['presence', 'motion_plan_switch'];
const OLDER_FEATURES = ['presence', 'screen_context_report'];

function openMotionPlanClient(motionPlanSwitch: boolean) {
  return createOpenedClient({
    clientId: 'motion-plan',
    clientOptions: { model: 'm', reconnectInitialDelayMs: 0, reconnectJitter: () => 0, motionPlanSwitch },
  });
}

async function bindMotionPlanClient(motionPlanSwitch: boolean, features: string[] = MOTION_PLAN_FEATURES) {
  const opened = openMotionPlanClient(motionPlanSwitch);
  await completeHarnessHandshake(opened.socket, { features });
  return opened;
}

const switches = (sent: unknown[]): object[] => sent.filter(
  (frame): frame is object => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'motion_plan_switch',
);
const declared = (sent: unknown[]): string[] => {
  const helloFrame = sent.find((frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'hello');
  const caps: unknown = typeof helloFrame === 'object' && helloFrame !== null ? Reflect.get(helloFrame, 'capabilities') : null;
  const features: unknown = typeof caps === 'object' && caps !== null ? Reflect.get(caps, 'features') : null;
  return Array.isArray(features) ? features.filter((item): item is string => typeof item === 'string') : [];
};

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('the Client Core sends the motion-plan switch', () => {
  test('the Glyph declares the feature; a position set before the bind goes once admitted, after start_session', async () => {
    const { client: voice, socket } = openMotionPlanClient(true);
    voice.setMotionPlan(false);
    await completeHarnessHandshake(socket, { features: MOTION_PLAN_FEATURES });
    const sent = socket.sentJson();
    expect(declared(sent)).toContain('motion_plan_switch');
    const types = sent.map((frame) => (typeof frame === 'object' && frame !== null ? Reflect.get(frame, 'type') : undefined));
    expect(types.indexOf('motion_plan_switch')).toBeGreaterThan(types.indexOf('start_session'));
    expect(switches(sent)).toEqual([{ type: 'motion_plan_switch', on: false }]);
  });

  test('nothing is sent until the skin sets a position; each change goes once', async () => {
    const { client: voice, socket } = await bindMotionPlanClient(true);
    expect(switches(socket.sentJson())).toEqual([]);
    voice.setMotionPlan(true);
    voice.setMotionPlan(true);
    voice.setMotionPlan(false);
    voice.setMotionPlan(true);
    expect(switches(socket.sentJson())).toEqual([
      { type: 'motion_plan_switch', on: true },
      { type: 'motion_plan_switch', on: false },
      { type: 'motion_plan_switch', on: true },
    ]);
  });

  test('every bind sends the position again', async () => {
    const { client: voice, socket: first } = await bindMotionPlanClient(true);
    voice.setMotionPlan(false);
    first.readyState = 3;
    first.onclose?.();
    for (const fire of [...harnessWindowTimers().values()]) fire();
    const second = harnessSockets().at(-1)!;
    expect(second).not.toBe(first);
    second.onopen?.();
    await completeHarnessHandshake(second, { features: MOTION_PLAN_FEATURES });
    expect(switches(second.sentJson())).toEqual([{ type: 'motion_plan_switch', on: false }]);
  });

  test('a gateway whose hello does not offer motion_plan_switch is never sent one', async () => {
    const { client: voice, socket } = await bindMotionPlanClient(true, OLDER_FEATURES);
    voice.setMotionPlan(false);
    expect(switches(socket.sentJson())).toEqual([]);
  });

  test('a client that did not declare the feature never sends it', async () => {
    const { client: voice, socket } = await bindMotionPlanClient(false);
    expect(declared(socket.sentJson())).not.toContain('motion_plan_switch');
    voice.setMotionPlan(false);
    expect(switches(socket.sentJson())).toEqual([]);
  });
});
