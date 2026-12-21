import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { PROTOCOL_VERSION } from '@voidfab/vulpine-protocol';
import {
  HARNESS_OWNER,
  createOpenedClient,
  flushHarnessTick,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

import {
  CLIENT_SPEECH_SLOTS_FEATURE,
  SpeechSlotError,
  SpeechSlotSession,
  TURN_AUTHORITY_INVARIANT_MSG,
  VoiceGatewayClient,
  clientSttControl,
  createNegotiationPolicy,
  createSlotAssignment,
  createSpeechCapabilityOffer,
  fallbackSlotToGateway,
  negotiateSpeechSlots,
  negotiateSpeechSlotsJson,
  parseSpeechCapabilityOffer,
  serializeNegotiationResult,
  serializeSpeechCapabilityOffer,
} from '../src/index';

describe(' client-owned STT/TTS speech slots', () => {
  test('turn authority invariant strict and non-strict', () => {
    const offer = createSpeechCapabilityOffer({
      client_kind: 'browser',
      stt_engine: 'silero-vad',
      tts_engine: 'kokoro-edge',
      requested_turn_authority: 'client',
    });

    expect(() => negotiateSpeechSlots(offer)).toThrow(TURN_AUTHORITY_INVARIANT_MSG);

    const res = negotiateSpeechSlots(offer, createNegotiationPolicy({ strict: false }));
    expect(res.turn_authority).toBe('gateway');
    expect(res.assignment.turn_authority).toBe('gateway');
    expect(res.turn_authority_denied).toBe(true);
    expect(res.reasons.some((r) => r.includes('turn_authority:denied'))).toBe(true);

    expect(() =>
      createSlotAssignment({
        stt_owner: 'client',
        tts_owner: 'gateway',
        turn_authority: 'client',
      }),
    ).toThrow(TURN_AUTHORITY_INVARIANT_MSG);
  });

  test('independent slot negotiation matrix', () => {
    const offerBoth = createSpeechCapabilityOffer({
      client_kind: 'desktop',
      stt_engine: 'whisper-tiny',
      tts_engine: 'kokoro-edge',
      codecs: ['opus', 'pcm16'],
      sample_rates: [16000, 24000],
    });

    const fullClient = negotiateSpeechSlots(offerBoth);
    expect(fullClient.assignment.stt_owner).toBe('client');
    expect(fullClient.assignment.stt_engine).toBe('whisper-tiny');
    expect(fullClient.assignment.tts_owner).toBe('client');
    expect(fullClient.assignment.tts_engine).toBe('kokoro-edge');
    expect(fullClient.assignment.suppress_binary_pcm).toBe(true);
    expect(fullClient.assignment.turn_authority).toBe('gateway');
    expect(fullClient.assignment.codec).toBe('opus');
    expect(fullClient.assignment.sample_rate).toBe(16000);

    const sttOnlyPolicy = createNegotiationPolicy({
      allow_client_stt: true,
      allow_client_tts: false,
      allowed_stt_engines: ['whisper-tiny'],
      allowed_tts_engines: ['kokoro-edge'],
      required_sample_rates: [16000, 24000],
    });
    const sttOnly = negotiateSpeechSlots(offerBoth, sttOnlyPolicy);
    expect(sttOnly.assignment.stt_owner).toBe('client');
    expect(sttOnly.assignment.tts_owner).toBe('gateway');
    expect(sttOnly.assignment.tts_engine).toBeNull();
    expect(sttOnly.assignment.suppress_binary_pcm).toBe(false);

    const ttsOnlyOffer = createSpeechCapabilityOffer({
      client_kind: 'browser',
      stt_engine: 'web-speech',
      tts_engine: 'browser-tts',
      sample_rate: 24000,
    });
    const ttsOnlyPolicy = createNegotiationPolicy({
      allow_client_stt: true,
      allow_client_tts: true,
      allowed_stt_engines: ['silero-vad'],
      allowed_tts_engines: ['browser-tts'],
      required_sample_rates: [24000],
    });
    const ttsOnly = negotiateSpeechSlots(ttsOnlyOffer, ttsOnlyPolicy);
    expect(ttsOnly.assignment.stt_owner).toBe('gateway');
    expect(ttsOnly.assignment.tts_owner).toBe('client');
    expect(ttsOnly.assignment.tts_engine).toBe('browser-tts');
    expect(ttsOnly.assignment.suppress_binary_pcm).toBe(true);
  });

  test('battery, health, thermal, codec, and sample rate gates', () => {
    const lowBattery = createSpeechCapabilityOffer({
      client_kind: 'mobile',
      stt_engine: 'silero-vad',
      tts_engine: 'kokoro-edge',
      sample_rate: 16000,
      battery_pct: 12.5,
    });
    const resLow = negotiateSpeechSlots(lowBattery);
    expect(resLow.assignment.stt_owner).toBe('gateway');
    expect(resLow.assignment.tts_owner).toBe('gateway');
    expect(resLow.reasons.some((r) => r.includes('device:low_battery(12.5<20.0)'))).toBe(true);

    const unhealthy = createSpeechCapabilityOffer({
      client_kind: 'mobile',
      stt_engine: 'silero-vad',
      tts_engine: 'kokoro-edge',
      healthy: false,
    });
    const resUnhealthy = negotiateSpeechSlots(unhealthy);
    expect(resUnhealthy.assignment.stt_owner).toBe('gateway');
    expect(resUnhealthy.assignment.tts_owner).toBe('gateway');
    expect(resUnhealthy.reasons.some((r) => r.includes('device:unhealthy'))).toBe(true);

    const throttled = createSpeechCapabilityOffer({
      client_kind: 'mobile',
      stt_engine: 'silero-vad',
      tts_engine: 'kokoro-edge',
      thermal_throttled: true,
    });
    const resThrottled = negotiateSpeechSlots(throttled);
    expect(resThrottled.assignment.stt_owner).toBe('gateway');
    expect(resThrottled.assignment.tts_owner).toBe('gateway');
    expect(resThrottled.reasons.some((r) => r.includes('device:thermal_throttled'))).toBe(true);

    const wrongRate = createSpeechCapabilityOffer({
      client_kind: 'browser',
      stt_engine: 'silero-vad',
      tts_engine: 'kokoro-edge',
      sample_rate: 16000,
    });
    const ratePolicy = createNegotiationPolicy({
      allow_client_stt: true,
      allow_client_tts: true,
      allowed_stt_engines: ['silero-vad'],
      allowed_tts_engines: ['kokoro-edge'],
      required_sample_rates: [24000],
    });
    const resRate = negotiateSpeechSlots(wrongRate, ratePolicy);
    expect(resRate.assignment.stt_owner).toBe('gateway');
    expect(resRate.assignment.tts_owner).toBe('gateway');
    expect(resRate.reasons.some((r) => r.includes('sample_rate:unsupported'))).toBe(true);

    const resEncoding = negotiateSpeechSlots(wrongRate, { allowed_codecs: ['opus'] });
    expect(resEncoding.assignment.stt_owner).toBe('gateway');
    expect(resEncoding.assignment.tts_owner).toBe('gateway');
    expect(resEncoding.reasons.some((r) => r.includes('codec:unsupported'))).toBe(true);
  });

  test('mid-session fallback slot to gateway', () => {
    const offer = createSpeechCapabilityOffer({
      client_kind: 'desktop',
      stt_engine: 'silero-vad',
      tts_engine: 'kokoro-edge',
      sample_rate: 24000,
    });
    const initial = negotiateSpeechSlots(offer).assignment;
    expect(initial.stt_owner).toBe('client');
    expect(initial.tts_owner).toBe('client');

    const afterSttDrop = fallbackSlotToGateway(initial, 'stt', 'vad_worker_crash');
    expect(afterSttDrop.stt_owner).toBe('gateway');
    expect(afterSttDrop.stt_engine).toBeNull();
    expect(afterSttDrop.tts_owner).toBe('client');
    expect(afterSttDrop.tts_engine).toBe('kokoro-edge');
    expect(afterSttDrop.turn_authority).toBe('gateway');
    expect(afterSttDrop.fallback_reasons).toEqual(['stt:vad_worker_crash']);

    const afterTtsDrop = fallbackSlotToGateway(afterSttDrop, 'tts', 'audio_underrun');
    expect(afterTtsDrop.tts_owner).toBe('gateway');
    expect(afterTtsDrop.tts_engine).toBeNull();
    expect(afterTtsDrop.suppress_binary_pcm).toBe(false);
    expect(afterTtsDrop.turn_authority).toBe('gateway');
    expect(afterTtsDrop.fallback_reasons).toEqual(['stt:vad_worker_crash', 'tts:audio_underrun']);

    expect(() => fallbackSlotToGateway(initial, 'turn', 'invalid')).toThrow('invalid speech slot');
    expect(() => fallbackSlotToGateway(initial, 'stt', '   ')).toThrow('fallback reason must be non-empty');
  });

  test('JSON offer negotiation, serialization, and errors', () => {
    const mobileJson = JSON.stringify({
      client_kind: 'mobile',
      stt_engine: 'silero-vad',
      tts_engine: 'kokoro-edge',
      sample_rate: 24000,
      battery_pct: 85.0,
    });
    const out = serializeNegotiationResult(negotiateSpeechSlotsJson(mobileJson));
    expect(out.turn_authority).toBe('gateway');
    expect(out.turn_authority_denied).toBe(false);
    expect(out.assignment.stt_owner).toBe('client');
    expect(out.assignment.tts_owner).toBe('client');
    expect(out.assignment.suppress_binary_pcm).toBe(true);

    const deniedJson = JSON.stringify({
      client_kind: 'browser',
      stt_engine: 'web-speech',
      requested_turn_authority: 'client',
    });
    expect(() => negotiateSpeechSlotsJson(deniedJson)).toThrow(TURN_AUTHORITY_INVARIANT_MSG);

    const outNs = serializeNegotiationResult(
      negotiateSpeechSlotsJson(deniedJson, undefined, { strict: false }),
    );
    expect(outNs.turn_authority).toBe('gateway');
    expect(outNs.turn_authority_denied).toBe(true);
    expect(outNs.assignment.stt_owner).toBe('client');
    expect(outNs.assignment.tts_owner).toBe('gateway');
    expect(outNs.assignment.suppress_binary_pcm).toBe(false);
  });

  test('offer validation and session handoff invariants', () => {
    expect(() => createSpeechCapabilityOffer({ client_kind: 'watch' })).toThrow(SpeechSlotError);
    expect(() => parseSpeechCapabilityOffer(JSON.stringify({ client_kind: 'desktop', codecs: [] }))).toThrow(
      'codecs must be non-empty',
    );
    expect(() =>
      parseSpeechCapabilityOffer(JSON.stringify({ client_kind: 'desktop', sample_rate: 48000 })),
    ).toThrow('unsupported sample_rate');
    expect(() =>
      parseSpeechCapabilityOffer(JSON.stringify({ client_kind: 'mobile', battery_pct: 105 })),
    ).toThrow('battery_pct must be between 0 and 100');

    const session = SpeechSlotSession.start({
      client_kind: 'mobile',
      stt_engine: 'silero-vad',
      tts_engine: 'kokoro-edge',
    });
    expect(session.skipGatewayStt).toBe(true);
    expect(session.skipGatewayTts).toBe(true);
    expect(session.suppressBinaryPcm).toBe(true);
    expect(session.turnAuthority).toBe('gateway');

    session.handoffSlotToGateway('stt', 'model_oom');
    expect(session.skipGatewayStt).toBe(false);
    expect(session.skipGatewayTts).toBe(true);
    expect(session.suppressBinaryPcm).toBe(true);

    session.failClosedAllToGateway('thermal_shutdown');
    expect(session.skipGatewayStt).toBe(false);
    expect(session.skipGatewayTts).toBe(false);
    expect(session.suppressBinaryPcm).toBe(false);
    expect(session.turnAuthority).toBe('gateway');
    expect(session.assignment.fallback_reasons).toEqual(['stt:model_oom', 'tts:thermal_shutdown']);
  });
});

describe('VoiceGatewayClient client_speech_slots hello & client_stt', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  test('declares client_speech_slots, sends speech_offer, and sends client_stt when offered', async () => {
    const offer = createSpeechCapabilityOffer({
      client_kind: 'browser',
      stt_engine: 'whisper-tiny',
      tts_engine: null,
      codecs: ['pcm16'],
      sample_rate: 16000,
      sample_rates: [16000, 24000],
    });
    const { client, socket } = createOpenedClient({
      clientId: 'test-slots',
      clientOptions: { speechOffer: offer },
    });
    expect(client.helloWords().features).toContain(CLIENT_SPEECH_SLOTS_FEATURE);
    socket.receive({
      type: 'hello',
      protocol_version: PROTOCOL_VERSION,
      binary_audio: true,
      features: [CLIENT_SPEECH_SLOTS_FEATURE],
    });
    await flushHarnessTick();

    const hello = socket.sent.find((frame) => frame.type === 'hello');
    const caps = hello && typeof hello.capabilities === 'object' && hello.capabilities !== null && !Array.isArray(hello.capabilities)
      ? hello.capabilities
      : null;
    expect(caps?.features).toContain(CLIENT_SPEECH_SLOTS_FEATURE);
    expect(caps?.speech_offer).toEqual(serializeSpeechCapabilityOffer(offer));

    socket.receive({
      type: 'capabilities_accepted',
      input_sample_rate_hz: 24000,
      input_channels: 1,
      binary_audio: true,
      features: [CLIENT_SPEECH_SLOTS_FEATURE],
      owner: HARNESS_OWNER,
    });
    await flushHarnessTick();
    expect(client.hasAcceptedFeature(CLIENT_SPEECH_SLOTS_FEATURE)).toBe(true);

    expect(client.sendClientStt('  what time is it  ', { isFinal: true, confidence: 0.92, cohortId: 3 })).toBe(true);
    expect(socket.sent.at(-1)).toEqual({
      type: 'client_stt',
      is_final: true,
      text: 'what time is it',
      confidence: 0.92,
      cohort_id: 3,
    });
    expect(client.sendClientStt('   ')).toBe(false);
    expect(client.sendClientStt('ok', { confidence: 1.5 })).toBe(false);
    expect(client.sendClientStt('ok', { cohortId: -1 })).toBe(false);
  });

  test('fails closed on client turn_authority, supports binary_audio=false when both slots client-owned, and guards unoffered client_stt', async () => {
    expect(() => new VoiceGatewayClient({
      clientId: 'bad-auth',
      agent: 'operator',
      speechOffer: { client_kind: 'browser', stt_engine: 'whisper-tiny', requested_turn_authority: 'client' },
    })).toThrow(TURN_AUTHORITY_INVARIANT_MSG);
    expect(clientSttControl('x'.repeat(4097))).toBeNull();

    const { client, socket } = createOpenedClient({
      clientId: 'both-slots',
      clientOptions: { speechOffer: { client_kind: 'browser', stt_engine: 'whisper-tiny', tts_engine: 'browser-tts' } },
    });
    socket.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true, features: [] });
    await flushHarnessTick();
    socket.receive({
      type: 'capabilities_accepted',
      input_sample_rate_hz: 24000,
      input_channels: 1,
      binary_audio: false,
      features: [],
      owner: HARNESS_OWNER,
    });
    await flushHarnessTick();
    expect(client.hasAcceptedFeature(CLIENT_SPEECH_SLOTS_FEATURE)).toBe(false);
    expect(client.sendClientStt('hello')).toBe(false);
    expect(socket.sent.some((frame) => frame.type === 'client_stt')).toBe(false);
  });
});
