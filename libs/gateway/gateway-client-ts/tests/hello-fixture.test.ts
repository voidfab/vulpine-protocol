// the committed hello fixture, through this client's own hello
// builder. `benchmarks/fixtures/hello-capability.v1.json` is the one canonical
// handshake; the Rust gateway reproduces its digest in
// `libs/gateway/gateway-protocol/tests/hello_fixture.rs`, this file reproduces the
// `voice_client` sender entry — the frame Glyph and the Vigil UI really send.

import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import {
  PROTOCOL_VERSION,
  type AvatarVocabulary,
  type ClientOwnerReceipt,
  type FrontendCapabilities,
} from '@voidfab/vulpine-protocol';
import { validateOwnerReceipt } from '../src/ownerStore';

import {
  canonicalJson,
  contractDigest,
  digest,
  memberPaths,
  undeclaredMembers,
  type Json,
} from './fixtures/hello-canonical.ts';
import { CLIENT_FEATURES } from '../src/index';
import {
  createOpenedClient,
  flushHarnessTick,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

type HelloAudioCapabilities = {
  sample_rates_hz: number[];
  frame_ms?: number;
  reference_channel?: boolean;
  playback_ack?: boolean;
};

type HelloCapabilities = {
  protocol_version: number;
  audio: HelloAudioCapabilities | null;
  tools: Json[];
  avatar_actions: Json[];
  avatar_vocabulary?: Json;
  confirmation_actions: Json[];
  room?: string;
  role: string;
  kind?: string;
  speech?: Json;
  features: string[];
};

type HelloFrame = {
  type: string;
  client: string;
  debug_traces: boolean;
  capabilities: HelloCapabilities;
  owner: { mode: string; owner_id?: string; resume_token?: string };
};

type HelloSenderEntry = {
  hello: HelloFrame;
  digest: string;
  cannot_express?: string[];
};

type HelloFixture = {
  schema: number;
  digest: string;
  server_hello: { protocol_version: number; [key: string]: Json };
  expected_accepted: { owner: Json; [key: string]: Json };
  client_hello: HelloFrame;
  senders: {
    voice_client: HelloSenderEntry;
    tui: HelloSenderEntry;
  };
};

type HelloClientOverrides = {
  clientId?: string;
  debugTraces?: boolean;
  tools?: string[];
  avatarActions?: string[];
  avatarVocabulary?: AvatarVocabulary;
  confirmationActions?: string[];
  room?: string;
  kind?: FrontendCapabilities['kind'];
  role?: FrontendCapabilities['role'];
  textOnly?: boolean;
};

const fixture: HelloFixture = JSON.parse(
  readFileSync(new URL('./fixtures/hello-capability.v1.json', import.meta.url), 'utf8'),
);

const clientHello = fixture.client_hello;
const capabilities = clientHello.capabilities;
const sender = fixture.senders.voice_client;

function asJson(value: unknown): Json {
  // SAFETY: values passed to canonicaliser are JSON.parse outputs or JSON-serializable hello frames.
  return value as Json;
}

function asJsonObject(value: unknown): Record<string, Json> {
  // SAFETY: fixture is parsed directly from hello-capability.v1.json (top-level JSON object).
  return value as Record<string, Json>;
}

/** The real builder, driven through VoiceGatewayClient + clientHarness. */
async function helloFrameFromTheRealBuilder(
  receipt: ClientOwnerReceipt | null = null,
  /** Another skin's options over the Glyph's (the TUI's). */
  overrides: HelloClientOverrides = {},
): Promise<HelloFrame> {
  const { textOnly = false, ...restOverrides } = overrides;
  const { socket } = createOpenedClient({
    clientOptions: {
      url: 'ws://hello-fixture.invalid/voice',
      ownerStore: {
        load: (gateway: string) => {
          expect(gateway).toBe('ws://hello-fixture.invalid/voice');
          return receipt;
        },
        save: () => { throw new Error('hello construction must not save a receipt'); },
      },
      clientId: clientHello.client,
      debugTraces: clientHello.debug_traces,
      protocolVersion: PROTOCOL_VERSION,
      inputSampleRatesHz: capabilities.audio?.sample_rates_hz ?? [],
      tools: capabilities.tools.filter((v): v is string => typeof v === 'string'),
      avatarActions: capabilities.avatar_actions.filter((v): v is string => typeof v === 'string'),
      // SAFETY: fixture avatar_vocabulary conforms to AvatarVocabulary schema checked by hello_fixture.rs.
      avatarVocabulary: capabilities.avatar_vocabulary as AvatarVocabulary | undefined,
      confirmationActions: capabilities.confirmation_actions.filter((v): v is string => typeof v === 'string'),
      room: capabilities.room,
      kind: 'overlay',
      role: 'full',
      ...(textOnly ? { audio: null } : {}),
      ...restOverrides,
    },
  });
  socket.receive(fixture.server_hello);
  await flushHarnessTick();
  const sent = socket.sentJson();
  expect(sent).toHaveLength(1);
  // SAFETY: client hello frame sent on the wire matches HelloFrame shape asserted by the fixture tests below.
  return sent[0] as HelloFrame;
}

describe('hello-capability.v1 fixture', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);
  test('the TypeScript canonicaliser reproduces the contract digest', () => {
    expect(fixture.schema).toBe(1);
    expect(contractDigest(asJsonObject(fixture))).toBe(fixture.digest);
    // The canonical form is sorted and unspaced, not whatever the file holds.
    expect(canonicalJson(fixture.expected_accepted).startsWith('{"binary_audio":true,')).toBe(true);
  });

  test('the fixture requires protocol v5 and a typed owner receipt', () => {
    expect(PROTOCOL_VERSION).toBe(5);
    expect(capabilities.protocol_version).toBe(PROTOCOL_VERSION);
    expect(fixture.server_hello.protocol_version).toBe(PROTOCOL_VERSION);
    const receipt = validateOwnerReceipt(fixture.expected_accepted.owner);
    expect(clientHello.owner).toEqual({
      mode: 'resume', owner_id: receipt.owner_id, resume_token: receipt.resume_token,
    });
  });

  test('a loaded owner receipt builds the maximal resume owner without new members', async () => {
    const receipt = validateOwnerReceipt(fixture.expected_accepted.owner);
    const frame = await helloFrameFromTheRealBuilder(receipt);
    expect(frame.owner).toEqual(clientHello.owner);
    expect(frame).toEqual({ ...sender.hello, owner: clientHello.owner });
    expect(undeclaredMembers(asJson(frame), asJson(clientHello))).toEqual([]);
  });

  test('the client builds the recorded voice_client hello, digest and all', async () => {
    const frame = await helloFrameFromTheRealBuilder();
    expect(frame).toEqual(sender.hello);
    expect(digest(asJson(frame))).toBe(sender.digest);
  });

  test('the fields this sender cannot express are exactly the documented ones', async () => {
    const frame = await helloFrameFromTheRealBuilder();
    const built = frame.capabilities;

    // Carried through from the fixture unchanged.
    expect(frame.client).toBe(clientHello.client);
    expect(frame.debug_traces).toBe(clientHello.debug_traces);
    expect(built.protocol_version).toBe(capabilities.protocol_version);
    expect(built.audio?.sample_rates_hz).toEqual(capabilities.audio?.sample_rates_hz);
    expect(built.tools).toEqual(capabilities.tools);
    expect(built.avatar_actions).toEqual(capabilities.avatar_actions);
    expect(built.avatar_vocabulary).toEqual(capabilities.avatar_vocabulary);
    expect(built.confirmation_actions).toEqual(capabilities.confirmation_actions);
    expect(built.room).toBe(capabilities.room);
    expect(built.role).toBe(capabilities.role);

    // Cannot express — asserted, never skipped (see `cannot_express`).
    expect(built.audio !== null && 'frame_ms' in built.audio).toBe(false);
    expect(built.audio?.reference_channel).toBe(false);
    expect(built.audio?.playback_ack).toBe(false);
    // kind and role are options now (the Glyph's
    // defaults here); the `tui` sender records the text-only skin's.
    expect(built.kind).toBe('overlay');
    expect('speech' in built).toBe(false);
    expect(built.features).toEqual([...CLIENT_FEATURES]);
    for (const name of ['receipts', 'attention']) {
      expect(capabilities.features).toContain(name);
      expect(built.features).not.toContain(name);
    }

    // ADR-0024: every client explicitly requests an owner. With an empty
    // store this sender requests fresh admission; a saved receipt resumes.
    expect(frame.owner).toEqual({ mode: 'fresh' });
    expect(clientHello.owner.mode).toBe('resume');

    const documented = (sender.cannot_express ?? []).map((line) => line.split(' — ')[0]);
    expect(documented).toEqual([
      'capabilities.audio.frame_ms',
      'capabilities.audio.reference_channel',
      'capabilities.audio.playback_ack',
      'capabilities.speech',
      'capabilities.features',
      'owner',
    ]);
  });

  test('the TUI builds the recorded tui hello, text only, digest and all', async () => {
    const tui = fixture.senders.tui;
    const frame = await helloFrameFromTheRealBuilder(null, {
      clientId: 'vulpine-tui',
      debugTraces: false,
      tools: [],
      avatarActions: [],
      avatarVocabulary: undefined,
      confirmationActions: [],
      room: undefined,
      kind: 'vigil',
      role: 'ui',
      textOnly: true,
    });
    expect(frame).toEqual(tui.hello);
    expect(digest(asJson(frame))).toBe(tui.digest);
    expect(frame.capabilities.audio).toBeNull();
    expect(undeclaredMembers(asJson(frame), asJson(clientHello))).toEqual([]);
  });

  // --- strictness ----------------------------
  //
  // `ClientControl::Hello` has no `deny_unknown_fields` outside its strict
  // typed owner: serde silently DROPS undeclared optional capability members.
  // This never relaxes v5 owner admission. The member list comes from the
  // fixture file itself (never a hand copy here), and a sender carrying
  // something outside it is a finding to report, not a fixture to widen.

  test('every member this client sends is one the fixture declares', async () => {
    const declared = memberPaths(asJson(clientHello));
    // the list really is read from the fixture, and really is the maximal hello
    expect(declared).toContain('capabilities.audio.frame_ms');
    expect(declared).toContain('owner.resume_token');

    const frame = await helloFrameFromTheRealBuilder();
    expect(undeclaredMembers(asJson(frame), asJson(clientHello))).toEqual([]);
    // the recorded entry is held to the same rule
    expect(undeclaredMembers(asJson(sender.hello), asJson(clientHello))).toEqual([]);
  });

  test('a hello with an undeclared member fails the strictness check', async () => {
    const frame = await helloFrameFromTheRealBuilder();

    // top level
    expect(undeclaredMembers(asJson({ ...frame, foo: 'bar' }), asJson(clientHello))).toEqual(['foo']);
    // and nested, so the check is not a top-level key compare
    const nested: HelloFrame = JSON.parse(JSON.stringify(frame));
    if (nested.capabilities.audio) {
      Object.assign(nested.capabilities.audio, { foo: 1 });
    }
    expect(undeclaredMembers(asJson(nested), asJson(clientHello))).toEqual(['capabilities.audio.foo']);

    // the fixture on disk is untouched by any of this
    expect(undeclaredMembers(asJson(frame), asJson(clientHello))).toEqual([]);
    expect(contractDigest(asJsonObject(fixture))).toBe(fixture.digest);
  });
});
