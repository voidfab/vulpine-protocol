import { describe, expect, test } from 'bun:test';
import { ALONE_WAIT_MS, isDoorWay, rememberedFirst, usableWay, type DoorWay } from '../src/reach/doorRemember';

// a browser dials the way that won last alone, and the other ways only when it fails.

const home: DoorWay = { relayed: false, via: 'webtransport', host: '192.0.2.20' };
const relay: DoorWay = { relayed: true, via: 'webtransport', host: 'door.example' };
const places = { hosts: ['192.0.2.20', '192.0.2.21'], rtcPort: 28845, relayHost: 'door.example', relayRtcPort: null };

/** A dial's two halves that write down what they were asked. */
function rig(aloneEnds: 'answers' | 'fails' | 'hangs', raceEnds: 'answers' | 'fails' = 'answers') {
  const asked: string[] = [];
  const dropped: string[] = [];
  let heardDrop: (late: string) => void = () => undefined;
  const firstDrop = new Promise<string>((resolve) => {
    heardDrop = resolve;
  });
  let aborted = false;
  let answerLate: (word: string) => void = () => undefined;
  const alone = (way: DoorWay, signal: AbortSignal): Promise<string> => {
    asked.push(`alone ${way.host}`);
    signal.addEventListener('abort', () => {
      aborted = true;
    });
    if (aloneEnds === 'answers') return Promise.resolve('the remembered way');
    if (aloneEnds === 'fails') return Promise.reject(new Error('unreachable'));
    return new Promise((resolve) => {
      answerLate = resolve;
    });
  };
  const race = (skip: DoorWay | null): Promise<string> => {
    asked.push(`race without ${skip === null ? 'nothing' : skip.host}`);
    return raceEnds === 'answers' ? Promise.resolve('the race') : Promise.reject(new Error('every way down'));
  };
  const drop = (late: string) => {
    dropped.push(late);
    heardDrop(late);
  };
  return { asked, dropped, firstDrop, alone, race, drop, wasAborted: () => aborted, answerLate: (word: string) => answerLate(word) };
}

describe('the remembered way', () => {
  test('is dialed alone, and nothing else is dialed when it answers', async () => {
    const r = rig('answers');
    const ended = await rememberedFirst(home, r.alone, r.race, r.drop);
    expect(ended).toEqual({ won: 'the remembered way', alone: true });
    expect(r.asked).toEqual(['alone 192.0.2.20']);
    expect(r.wasAborted()).toBe(false);
  });

  test('that fails is dialed once, and the race is told to leave it out', async () => {
    const r = rig('fails');
    const ended = await rememberedFirst(home, r.alone, r.race, r.drop);
    expect(ended).toEqual({ won: 'the race', alone: false });
    expect(r.asked).toEqual(['alone 192.0.2.20', 'race without 192.0.2.20']);
    expect(r.wasAborted()).toBe(true);
  });

  test('that hears nothing is given up at the wait, and one that answers late is dropped', async () => {
    const r = rig('hangs');
    const began = Date.now();
    const ended = await rememberedFirst(home, r.alone, r.race, r.drop, 60);
    const took = Date.now() - began;
    expect(ended).toEqual({ won: 'the race', alone: false });
    expect(took).toBeGreaterThanOrEqual(55);
    expect(took).toBeLessThan(2_000);
    expect(r.asked).toEqual(['alone 192.0.2.20', 'race without 192.0.2.20']);
    expect(r.wasAborted()).toBe(true);
    expect(r.dropped).toEqual([]);
    r.answerLate('late');
    expect(await r.firstDrop).toBe('late');
    expect(r.dropped).toEqual(['late']);
  });

  test('with nothing remembered is the race over every way', async () => {
    const r = rig('answers');
    const ended = await rememberedFirst(null, r.alone, r.race, r.drop);
    expect(ended).toEqual({ won: 'the race', alone: false });
    expect(r.asked).toEqual(['race without nothing']);
  });

  test('with every way down is the race\'s failure, and the remembered way was dialed once', async () => {
    const r = rig('fails', 'fails');
    await expect(rememberedFirst(home, r.alone, r.race, r.drop)).rejects.toThrow('every way down');
    expect(r.asked).toEqual(['alone 192.0.2.20', 'race without 192.0.2.20']);
  });

  test('waits as long as a dial that hears nothing is given', () => {
    expect(ALONE_WAIT_MS).toBe(5_000);
  });
});

describe('a remembered way is used only while it still stands', () => {
  test('a host the record still names, by a door the caller did not rule out', () => {
    expect(usableWay(home, places, {})).toEqual(home);
    expect(usableWay(relay, places, {})).toEqual(relay);
    expect(usableWay(null, places, {})).toBeNull();
    // The gateway moved, or its relay did: the way is gone and the dial is the race.
    expect(usableWay({ ...home, host: '10.20.0.9' }, places, {})).toBeNull();
    expect(usableWay({ ...relay, host: 'other.example' }, places, {})).toBeNull();
    expect(usableWay(relay, { ...places, relayHost: null }, {})).toBeNull();
    // The caller asked for one door.
    expect(usableWay(home, places, { via: 'webrtc' })).toBeNull();
    expect(usableWay(home, places, { relay: true })).toBeNull();
    expect(usableWay(relay, places, { relay: false })).toBeNull();
    expect(usableWay(relay, places, { relay: true })).toEqual(relay);
    // A WebRTC way needs the door's port to still be served.
    expect(usableWay({ ...home, via: 'webrtc' }, places, {})).toEqual({ ...home, via: 'webrtc' });
    expect(usableWay({ ...home, via: 'webrtc' }, { ...places, rtcPort: null }, {})).toBeNull();
    expect(usableWay({ ...relay, via: 'webrtc' }, places, {})).toBeNull();
  });

  test('only a whole way is read back from storage', () => {
    expect(isDoorWay(home)).toBe(true);
    for (const not of [null, 'home', {}, { ...home, via: 'tcp' }, { ...home, host: '' }, { ...home, host: 'x'.repeat(256) }, { ...home, relayed: 'no' }]) {
      expect(isDoorWay(not)).toBe(false);
    }
  });
});
