import { describe, expect, test } from 'bun:test';
import {
  MEDIA_KIND_MIC,
  MEDIA_KIND_REPLY,
  ReplyFence,
  decodeChallenge,
  decodeMediaFrame,
  decodeRtcFrame,
  decodeVerdict,
  doorStatement,
  encodeAnswer,
  encodeAssertion,
  encodeMediaFrame,
  encodePasskeyBlock,
  encodeRtcFrame,
  epochAfter,
  frameLen32,
  hex,
  parseDoorLink,
  pinsStatement,
  pointOfSpki,
  rtcDoorAnswer,
  rtcStreamId,
  unhex,
  validPins,
  type RtcFrame,
} from '../src/reach/doorWire';

// the door's bytes as a browser writes and reads them. Every vector here is the one the
// Rust side asserts (the reach library and door_link.rs: the same nonce of 7s, fingerprint of 9s, key
// of 3s, proof of 5s, and the same link text), so a change to either side fails on the other.

const filled = (byte: number, length: number) => new Uint8Array(length).fill(byte);
const text = (value: string) => new TextEncoder().encode(value);
const join = (...parts: Uint8Array[]) => Uint8Array.from(parts.flatMap((part) => [...part]));

const challengeFrame = join(Uint8Array.of(1), filled(7, 32), filled(9, 32));
const peer = filled(3, 32);

describe('the door hello', () => {
  test('a challenge is 65 bytes: the version, the nonce, the fingerprint', () => {
    const challenge = decodeChallenge(challengeFrame);
    expect(challenge?.nonce).toEqual(filled(7, 32));
    expect(challenge?.fingerprint).toEqual(filled(9, 32));
    expect(decodeChallenge(challengeFrame.slice(0, 64))).toBeNull();
    expect(decodeChallenge(join(challengeFrame, Uint8Array.of(0)))).toBeNull();
    expect(decodeChallenge(join(Uint8Array.of(2), challengeFrame.slice(1)))).toBeNull();
  });

  test('the statement is the domain, the challenge, the key and the two words', () => {
    const statement = doorStatement(decodeChallenge(challengeFrame)!, peer, 'voice', '');
    const want = join(text('vulpine-reach-door-v1\0'), filled(7, 32), filled(9, 32), peer, text('\x05voice\x00'));
    expect(statement).toEqual(want);
    expect(statement.length).toBe(22 + 32 + 32 + 32 + 7);
    // A word moved across the boundary between the two words is another statement.
    expect(doorStatement(decodeChallenge(challengeFrame)!, peer, 'voic', 'e')).not.toEqual(statement);
  });

  test('an answer has the layout the door reads', () => {
    const frame = encodeAnswer({ peer, alpn: 'voice', service: '', proof: filled(5, 64) })!;
    expect(frame.length).toBe(1 + 32 + 1 + 1 + 5 + 1 + 2 + 64);
    expect(frame[0]).toBe(1);
    expect(frame[33]).toBe(1);
    expect(frame.slice(35, 40)).toEqual(text('voice'));
    expect(Array.from(frame.slice(41, 43))).toEqual([0, 64]);
    for (const alpn of ['', 'has space', 'é', 'a'.repeat(65)]) {
      expect(encodeAnswer({ peer, alpn, service: '', proof: filled(5, 64) })).toBeNull();
    }
    expect(encodeAnswer({ peer: filled(3, 31), alpn: 'voice', service: '', proof: filled(5, 64) })).toBeNull();
    expect(encodeAnswer({ peer, alpn: 'voice', service: 'new\nline', proof: filled(5, 64) })).toBeNull();
  });

  test('a verdict is admitted or a close code and a word', () => {
    const admitted = join(Uint8Array.of(1, 1, 0, 0, 0, 0, 2), text('ok'));
    expect(decodeVerdict(admitted)).toEqual({ admitted: true, code: 0, reason: 'ok' });
    const refused = join(Uint8Array.of(1, 0, 0, 0, 0, 4, 4), text('role'));
    expect(decodeVerdict(refused)).toEqual({ admitted: false, code: 4, reason: 'role' });
    expect(decodeVerdict(Uint8Array.of(1, 2, 0, 0, 0, 0, 0))).toBeNull();
    expect(decodeVerdict(refused.slice(0, 10))).toBeNull();
    expect(decodeVerdict(join(Uint8Array.of(2), refused.slice(1)))).toBeNull();
  });

  test('a len32 frame is a big-endian length and the bytes', () => {
    expect([...frameLen32(Uint8Array.of(9, 8, 7))]).toEqual([0, 0, 0, 3, 9, 8, 7]);
  });
});

describe('the pins list and the door link', () => {
  const pins = {
    gateway: filled(8, 32),
    port: 28844,
    pins: [
      { sha256: filled(1, 32), notAfter: 1_764_547_200 },
      { sha256: filled(2, 32), notAfter: 1_765_152_000 },
    ],
  };
  const fragment =
    `v=1&g=${'08'.repeat(32)}&p=28844&h=192.0.2.7,localhost&c=${'01'.repeat(32)}.1764547200,${'02'.repeat(32)}.1765152000` +
    `&s=${'05'.repeat(64)}&t=${'06'.repeat(32)}`;

  test('the pins statement is the domain, the key, the port and each pin', () => {
    const stamp = (seconds: number) => {
      const out = new Uint8Array(8);
      new DataView(out.buffer).setBigUint64(0, BigInt(seconds));
      return out;
    };
    const want = join(
      text('vulpine-reach-door-pins-v1\0'),
      filled(8, 32),
      Uint8Array.of(0x70, 0xac, 2),
      filled(1, 32),
      stamp(1_764_547_200),
      filled(2, 32),
      stamp(1_765_152_000),
    );
    expect(pinsStatement(pins)).toEqual(want);
    expect(pinsStatement({ ...pins, pins: [] })).toBeNull();
    expect(pinsStatement({ ...pins, pins: Array.from({ length: 5 }, () => pins.pins[0]!) })).toBeNull();
  });

  test('only a certificate still valid is pinned', () => {
    expect(validPins(pins, 1_764_547_199)).toEqual([filled(1, 32), filled(2, 32)]);
    expect(validPins(pins, 1_764_547_200)).toEqual([filled(2, 32)]);
    expect(validPins(pins, 1_765_152_000)).toEqual([]);
  });

  test('a link reads as the Rust side writes it, with and without a token', () => {
    const link = parseDoorLink(`#${fragment}`)!;
    expect(link.pins).toEqual(pins);
    expect(link.signature).toEqual(filled(5, 64));
    expect(link.hosts).toEqual(['192.0.2.7', 'localhost']);
    expect(link.token).toEqual(filled(6, 32));
    expect(parseDoorLink(fragment.replace(/&t=.*$/, ''))?.token).toBeNull();
  });

  test('a link names the WebRTC door\'s port when the gateway serves one', () => {
    expect(parseDoorLink(fragment)?.rtcPort).toBeNull();
    const both = fragment.replace('&t=', '&w=28845&t=');
    expect(parseDoorLink(both)?.rtcPort).toBe(28845);
    expect(parseDoorLink(both)?.pins).toEqual(pins);
    for (const bad of ['&w=0', '&w=70000', '&w=', '&w=28845&w=28846']) expect(parseDoorLink(both.replace('&w=28845', bad))).toBeNull();
  });

  test('a link says when its invitation is for a passkey, and only a link that pairs may', () => {
    // the same rules as reach_core::door_link's `k`.
    expect(parseDoorLink(fragment)?.passkey).toBeNull();
    expect(parseDoorLink(`${fragment}&k=1`)?.passkey).toBe(false);
    expect(parseDoorLink(`${fragment}&k=2`)?.passkey).toBe(true);
    for (const bad of ['&k=0', '&k=3', '&k=', '&k=1&k=1']) expect(parseDoorLink(`${fragment}${bad}`)).toBeNull();
    expect(parseDoorLink(`${fragment.replace(/&t=.*$/, '')}&k=1`)).toBeNull();
  });

  test('a link names a relay door and its ports', () => {
    // the same rules as reach_core::door_link's `r`.
    expect(parseDoorLink(fragment)?.relay).toBeNull();
    expect(parseDoorLink(`${fragment}&r=door.example.com@28844`)?.relay).toEqual({ host: 'door.example.com', port: 28844, rtcPort: null });
    expect(parseDoorLink(`${fragment}&r=203.0.113.9@28844@28845`)?.relay).toEqual({ host: '203.0.113.9', port: 28844, rtcPort: 28845 });
    const bad = ['&r=', '&r=door.example.com', '&r=door.example.com@0', '&r=door.example.com@28844@0', '&r=door.example.com@28844@28845@1', '&r=door.example.com/x@28844', '&r=@28844', '&r=a@1&r=b@2'];
    for (const text of bad) expect(parseDoorLink(`${fragment}${text}`)).toBeNull();
  });

  test('a link of another shape is refused whole', () => {
    const bad = [
      fragment.replace('v=1', 'v=2'),
      fragment.replace('&p=28844', ''),
      fragment.replace('&p=28844', '&p=0'),
      fragment.replace('&p=28844', '&p=70000'),
      `${fragment}&p=1`,
      `${fragment}&x=1`,
      fragment.replace('192.0.2.7', '192.0.2.7/admin'),
      fragment.replace('192.0.2.7,localhost', ''),
      fragment.replace('.1764547200', ''),
      fragment.replace('05'.repeat(64), '05'.repeat(63)),
      fragment.replace('06'.repeat(32), '06'.repeat(31)),
      '',
    ];
    for (const text of bad) expect(parseDoorLink(text)).toBeNull();
  });

  test('hex round trips and refuses what is not hex', () => {
    expect(hex(Uint8Array.of(0, 15, 165, 255))).toBe('000fa5ff');
    expect(unhex('000FA5ff')).toEqual(Uint8Array.of(0, 15, 165, 255));
    expect(unhex('abc')).toBeNull();
    expect(unhex('zz')).toBeNull();
  });
});

// the WebRTC door's frames, as the reach library asserts them.
describe('a passkey at the door', () => {
  // the vectors the reach library asserts, byte for byte.
  const point = (seed: number) => join(Uint8Array.of(4), filled(seed, 64));
  const spkiHead = '3059301306072a8648ce3d020106082a8648ce3d030107034200';

  test('a browser\'s public key is 91 bytes of one shape, and the point is its last 65', () => {
    const spki = unhex(`${spkiHead}04${'07'.repeat(64)}`)!;
    expect(spki.length).toBe(91);
    expect(pointOfSpki(spki)).toEqual(point(7));
    const otherCurve = spki.slice();
    otherCurve[22]! ^= 1;
    expect(pointOfSpki(otherCurve)).toBeNull();
    const compressed = spki.slice();
    compressed[26] = 2;
    expect(pointOfSpki(compressed)).toBeNull();
    expect(pointOfSpki(spki.slice(0, 90))).toBeNull();
    expect(pointOfSpki(join(spki, Uint8Array.of(0)))).toBeNull();
  });

  test('the pairing block is the bytes the gateway reads', () => {
    expect(hex(encodePasskeyBlock(point(9), Uint8Array.of(1, 2, 3))!)).toBe(`03${spkiHead}04${'09'.repeat(64)}0003010203`);
    expect(encodePasskeyBlock(point(9), new Uint8Array(0))).toBeNull();
    expect(encodePasskeyBlock(point(9), new Uint8Array(1024))).toBeNull();
    expect(encodePasskeyBlock(filled(9, 65), Uint8Array.of(1))).toBeNull();
  });

  test('an assertion is the key, then each part behind its length', () => {
    const assertion = { point: point(8), authData: filled(5, 37), clientData: text('{}'), signature: filled(6, 70) };
    expect(hex(encodeAssertion(assertion)!)).toBe(`04${'08'.repeat(64)}0025${'05'.repeat(37)}00027b7d46${'06'.repeat(70)}`);
    expect(encodeAssertion({ ...assertion, authData: filled(5, 36) })).toBeNull();
    expect(encodeAssertion({ ...assertion, clientData: new Uint8Array(1025) })).toBeNull();
    expect(encodeAssertion({ ...assertion, signature: filled(6, 73) })).toBeNull();
    expect(encodeAssertion({ ...assertion, point: filled(8, 65) })).toBeNull();
  });

  test('an answer says which kind of proof it carries', () => {
    const signed = encodeAnswer({ peer, alpn: 'voice', service: '', proof: filled(5, 64) })!;
    const asserted = encodeAnswer({ peer, alpn: 'voice', service: '', proof: filled(5, 64), webauthn: true })!;
    expect(signed[33]).toBe(1);
    expect(asserted[33]).toBe(2);
    expect(asserted.slice(34)).toEqual(signed.slice(34));
  });
});

describe('the WebRTC door wire', () => {
  test('every frame is the bytes the Rust side writes, and reads back', () => {
    const frames: Array<[RtcFrame, string]> = [
      [{ kind: 'data', stream: 5, bytes: Uint8Array.of(0x68, 0x69) }, '00000000056869'],
      [{ kind: 'fin', stream: 6 }, '0100000006'],
      [{ kind: 'reset', stream: 1, code: 7 }, '020000000100000007'],
      [{ kind: 'stop', stream: 2, code: 4 }, '030000000200000004'],
      [{ kind: 'close', code: 3, reason: 'revoked' }, '04000000037265766f6b6564'],
    ];
    for (const [frame, bytes] of frames) {
      expect(hex(encodeRtcFrame(frame)!)).toBe(bytes);
      expect(decodeRtcFrame(unhex(bytes)!)).toEqual(frame);
    }
  });

  test('a frame that is not its kind\'s shape is refused', () => {
    const bad = [[], [0, 0, 0, 0], [9, 0, 0, 0, 1], [1, 0, 0, 0, 1, 0], [2, 0, 0, 0, 1, 0, 0, 0], [3, 0, 0, 0, 1, 0, 0, 0, 0, 0], [4, 0, 0, 0, 1, 0xff]];
    for (const bytes of bad) expect(decodeRtcFrame(Uint8Array.from(bytes))).toBeNull();
    expect(encodeRtcFrame({ kind: 'data', stream: 0, bytes: new Uint8Array(16 * 1024 + 1) })).toBeNull();
    expect(encodeRtcFrame({ kind: 'close', code: 1, reason: 'x'.repeat(121) })).toBeNull();
  });

  test('a stream id says who opened it and whether it is one-way', () => {
    expect(rtcStreamId(0, false, false)).toBe(0);
    expect(rtcStreamId(0, false, true)).toBe(1);
    expect(rtcStreamId(0, true, false)).toBe(2);
    expect(rtcStreamId(3, true, true)).toBe(15);
  });

  test('the door\'s answer names one pinned certificate and the address it was handed', () => {
    const sctp = 5000;
    const sdp = rtcDoorAnswer('192.0.2.7', 28845, filled(0xab, 32), '0')!;
    const lines = sdp.split('\r\n');
    expect(lines.at(-1)).toBe('');
    expect(lines).toContain('a=ice-lite');
    expect(lines).toContain('a=ice-ufrag:reachdoor');
    expect(lines).toContain('a=ice-pwd:reachdoorreachdoorreachdoor');
    expect(lines).toContain(`a=fingerprint:sha-256 ${Array.from({ length: 32 }, () => 'AB').join(':')}`);
    expect(lines).toContain('a=setup:passive');
    expect(lines).toContain(`a=sctp-port:${sctp}`);
    expect(lines).toContain('a=candidate:1 1 udp 2130706431 192.0.2.7 28845 typ host');
    expect(lines.filter((line) => line.startsWith('a=fingerprint'))).toHaveLength(1);
    // Nothing that could add a line to the description is taken.
    expect(rtcDoorAnswer('192.0.2.7\r\na=ice-lite', 28845, filled(1, 32), '0')).toBeNull();
    expect(rtcDoorAnswer('192.0.2.7', 28845, filled(1, 32), '0\r\na=x')).toBeNull();
    expect(rtcDoorAnswer('192.0.2.7', 0, filled(1, 32), '0')).toBeNull();
    expect(rtcDoorAnswer('192.0.2.7', 28845, filled(1, 31), '0')).toBeNull();
  });
});

describe('voice media frames', () => {
  test('a frame is a 12-byte header and one packet', () => {
    const header = { kind: MEDIA_KIND_MIC, flags: 2, epoch: 0x0102, seq: 0x03040506, mediaTs: 0x0708090a };
    const frame = encodeMediaFrame(header, Uint8Array.of(0xaa, 0xbb))!;
    expect([...frame]).toEqual([1, 2, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 0xaa, 0xbb]);
    expect(decodeMediaFrame(frame)).toEqual({ header, packet: Uint8Array.of(0xaa, 0xbb) });
    expect(encodeMediaFrame(header, new Uint8Array(0))).toBeNull();
    expect(encodeMediaFrame(header, new Uint8Array(1276))).toBeNull();
  });

  test('a frame that breaks a rule is dropped', () => {
    const good = encodeMediaFrame({ kind: MEDIA_KIND_REPLY, flags: 0, epoch: 1, seq: 1, mediaTs: 0 }, Uint8Array.of(1))!;
    expect(decodeMediaFrame(good.slice(0, 12))).toBeNull();
    expect(decodeMediaFrame(join(Uint8Array.of(0), good.slice(1)))).toBeNull();
    expect(decodeMediaFrame(join(Uint8Array.of(4), good.slice(1)))).toBeNull();
    expect(decodeMediaFrame(join(Uint8Array.of(3, 8), good.slice(2)))).toBeNull();
  });

  test('the fence drops an older epoch, follows a newer one and survives the wrap', () => {
    expect(epochAfter(1, 0)).toBe(true);
    expect(epochAfter(0, 0xffff)).toBe(true);
    expect(epochAfter(0xffff, 0)).toBe(false);
    expect(epochAfter(5, 5)).toBe(false);
    const fence = new ReplyFence();
    expect(fence.epoch).toBeNull();
    expect(fence.admit(0xfffe)).toBe(true);
    // The control stream announces the next epoch before its first frame arrives.
    fence.advance(0xffff);
    expect(fence.admit(0xfffe)).toBe(false);
    expect(fence.admit(0xffff)).toBe(true);
    // A frame of a newer epoch may beat the control frame that announces it.
    expect(fence.admit(0)).toBe(true);
    expect(fence.admit(0xffff)).toBe(false);
    fence.advance(0xfffe);
    expect(fence.epoch).toBe(0);
    expect(fence.stale).toBe(2);
  });
});

describe('the door client', () => {
  test('says what a browser lacks, and the reply epoch moves on a new turn and a reset', async () => {
    const { doorSupport, replyEpochAfter, DoorError, gatewayTag } = await import('../src/reach/door');
    // SAFETY: a stand-in for a browser with nothing a door needs; the two functions read only the members they test for.
    const bare = { isSecureContext: false } as typeof globalThis;
    expect(doorSupport(bare)).toEqual(['secure-context', 'webtransport', 'webcrypto', 'storage']);
    // The same stand-in with WebRTC and no WebTransport; doorSupport only asks whether each is a function.
    const rtcOnly = Object.assign(bare, { RTCPeerConnection: function () {} });
    expect(doorSupport(rtcOnly)).toEqual(['secure-context', 'webcrypto', 'storage']);
    expect(replyEpochAfter('turn_started', 4)).toBe(5);
    expect(replyEpochAfter('audio_reset', 0xffff)).toBe(0);
    expect(replyEpochAfter('audio_chunk', 4)).toBe(4);
    expect(replyEpochAfter(undefined, 4)).toBe(4);
    expect(new DoorError('role', 4).message).toBe('door: role (code 4)');
    expect(new DoorError('unreachable').message).toBe('door: unreachable');
    expect(new DoorError('key-storage').word).toBe('key-storage');
    expect(gatewayTag({ gateway: filled(0xab, 32), port: 1, pins: [] })).toBe('abababab');
    const { opusSupport } = await import('../src/reach/doorOpus');
    expect(await opusSupport(bare)).toBe(false);
  });
});
