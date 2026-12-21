// a browser remembers the way into its gateway that won last, and dials it alone first.
//
// A page cannot read which network it is on, so this memory is not kept for each network as a phone's or a
// laptop's is: it is one way for the pairing. The way is the door (the gateway's own or the relay's), how it was
// dialed (WebTransport or WebRTC) and the one host that answered. It is dialed alone, for at most
// `ALONE_WAIT_MS`; only when it fails are the other ways dialed, and it is left out of that. A wrong memory, such
// as a browser that has moved, costs that one dial in time and nothing in attempts.
//
// Off unless a caller sets `DoorOptions.remember`. This file holds the rule, with nothing of a browser in it.

import { isPlainObject, ownProp } from '#textBoundary';

/** One way into a gateway: which door, how it was dialed, and the host that answered. */
export interface DoorWay {
  /** The relay's door; false is one of the gateway's own addresses. */
  relayed: boolean;
  via: 'webtransport' | 'webrtc';
  host: string;
}

/** How long the remembered way is dialed alone: the wait for a dial that hears nothing. */
export const ALONE_WAIT_MS = 5_000;

const DOOR_HOST = /^[A-Za-z0-9.:-]{1,253}$/;

function isDoorVia(value: unknown): value is DoorWay['via'] {
  return value === 'webtransport' || value === 'webrtc';
}

function isDoorHost(value: unknown): value is string {
  return typeof value === 'string' && DOOR_HOST.test(value);
}

function isValidPort(value: unknown): boolean {
  return typeof value === 'number' && Number.isInteger(value) && value >= 1 && value <= 0xffff;
}

function hasHost(hosts: unknown, host: string): boolean {
  return Array.isArray(hosts) && hosts.includes(host);
}

function viaPortOk(via: DoorWay['via'], port: unknown): boolean {
  return via !== 'webrtc' || isValidPort(port);
}

export function isDoorWay(value: unknown): value is DoorWay {
  if (!isPlainObject(value)) return false;
  const relayed = ownProp(value, 'relayed');
  const via = ownProp(value, 'via');
  const host = ownProp(value, 'host');
  return typeof relayed === 'boolean' && isDoorVia(via) && isDoorHost(host);
}

/** Where a gateway's doors are today. */
export interface DoorPlaces {
  hosts: readonly string[];
  rtcPort: number | null;
  relayHost: string | null;
  relayRtcPort: number | null;
}

/** What the caller asked of this dial. */
export interface DoorAsk {
  via?: 'webtransport' | 'webrtc';
  relay?: boolean;
}

function usableInputsOk(way: unknown, places: unknown, ask: unknown): way is DoorWay {
  return isDoorWay(way) && isPlainObject(places) && isPlainObject(ask);
}

function viaMatchesAsk(wayVia: DoorWay['via'], askVia: unknown): boolean {
  return askVia === undefined || askVia === wayVia;
}

function usableRelayed(way: DoorWay, places: DoorPlaces, relay: unknown): DoorWay | null {
  if (relay === false || ownProp(places, 'relayHost') !== way.host) return null;
  return viaPortOk(way.via, ownProp(places, 'relayRtcPort')) ? way : null;
}

function usableDirect(way: DoorWay, places: DoorPlaces, relay: unknown): DoorWay | null {
  if (relay === true || !hasHost(ownProp(places, 'hosts'), way.host)) return null;
  return viaPortOk(way.via, ownProp(places, 'rtcPort')) ? way : null;
}

/**
 * The remembered way, when it may still be dialed: its host is one the gateway's record still names, its door is
 * one the caller did not rule out, and a WebRTC way still has a port. Otherwise null, and the dial is the race.
 */
export function usableWay(way: DoorWay | null, places: DoorPlaces, ask: DoorAsk): DoorWay | null {
  if (!usableInputsOk(way, places, ask)) return null;
  if (!viaMatchesAsk(way.via, ownProp(ask, 'via'))) return null;
  const askRelay = ownProp(ask, 'relay');
  return way.relayed ? usableRelayed(way, places, askRelay) : usableDirect(way, places, askRelay);
}

/** How a dial that may remember ended. */
export interface Remembered<T> {
  won: T;
  /** The remembered way was dialed alone and answered: nothing else was dialed. */
  alone: boolean;
}

type Tried<T> = { won: T } | { failed: unknown };

function clampWaitMs(waitMs: number): number {
  return Number.isFinite(waitMs) && waitMs >= 0 ? Math.min(waitMs, 0x7fff_ffff) : ALONE_WAIT_MS;
}

function isWon<T>(tried: Tried<T> | null): tried is { won: T } {
  return tried !== null && 'won' in tried;
}

function safeDrop<T>(drop: (late: T) => void, value: T): void {
  try {
    drop(value);
  } catch {
    // REASON: Late-dial cleanup must not surface an unhandled rejection after fallback already won.
  }
}

function startAloneDial<T>(
  way: DoorWay,
  alone: (way: DoorWay, signal: AbortSignal) => Promise<T>,
  signal: AbortSignal,
): Promise<Tried<T>> {
  return Promise.resolve()
    .then(() => alone(way, signal))
    .then(
      (won): Tried<T> => ({ won }),
      (failed: unknown): Tried<T> => ({ failed }),
    );
}

async function raceAloneWithTimeout<T>(dialing: Promise<Tried<T>>, waitMs: number): Promise<Tried<T> | null> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<null>((resolve) => {
    timer = setTimeout(() => resolve(null), clampWaitMs(waitMs));
  });
  try {
    return await Promise.race([dialing, late]);
  } finally {
    clearTimeout(timer);
  }
}

function scheduleLateDrop<T>(dialing: Promise<Tried<T>>, drop: (late: T) => void): void {
  void dialing.then((tried) => {
    if ('won' in tried) safeDrop(drop, tried.won);
  });
}

/**
 * Dial `last` alone for at most `waitMs`. When it answers, that is the dial. When it fails or the wait passes, it
 * is given up (`signal` aborts, and one that still answers later is handed to `drop`), and `race` runs over the
 * other ways, told which one to leave out. With nothing remembered, `race` runs over every way.
 */
export async function rememberedFirst<T>(
  last: DoorWay | null,
  alone: (way: DoorWay, signal: AbortSignal) => Promise<T>,
  race: (skip: DoorWay | null) => Promise<T>,
  drop: (late: T) => void,
  waitMs: number = ALONE_WAIT_MS,
): Promise<Remembered<T>> {
  if (last === null) return { won: await race(null), alone: false };
  const abort = new AbortController();
  const dialing = startAloneDial(last, alone, abort.signal);
  const first = await raceAloneWithTimeout(dialing, waitMs);
  if (isWon(first)) return { won: first.won, alone: true };
  abort.abort();
  if (first === null) scheduleLateDrop(dialing, drop);
  return { won: await race(last), alone: false };
}
