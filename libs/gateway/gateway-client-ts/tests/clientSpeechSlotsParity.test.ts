import { readFileSync } from 'node:fs';
import { describe, expect, test } from 'bun:test';

import {
  CLIENT_KINDS,
  DEFAULT_CODECS,
  DEFAULT_MIN_BATTERY_PCT,
  DEFAULT_SAMPLE_RATES,
  DEFAULT_STT_ENGINES,
  DEFAULT_TTS_ENGINES,
  SLOT_OWNERS,
  SPEECH_SLOTS,
  SpeechSlotError,
  SpeechSlotSession,
  TURN_AUTHORITY,
  TURN_AUTHORITY_INVARIANT_MSG,
  negotiateSpeechSlotsJson,
  parseSpeechCapabilityOffer,
  serializeNegotiationResult,
  type NegotiationPolicyInput,
  type SerializedNegotiationResult,
  type SerializedSlotAssignment,
  type SpeechCapabilityOfferInput,
} from '../src/index';

interface SpeechSlotsFixture {
  readonly schema: string;
  readonly defaults: {
    readonly turn_authority: string;
    readonly client_kinds: readonly string[];
    readonly slot_owners: readonly string[];
    readonly speech_slots: readonly string[];
    readonly default_stt_engines: readonly string[];
    readonly default_tts_engines: readonly string[];
    readonly default_sample_rates: readonly number[];
    readonly default_codecs: readonly string[];
    readonly default_min_battery_pct: number;
    readonly turn_authority_invariant_msg: string;
  };
  readonly negotiation_cases: readonly {
    readonly name: string;
    readonly offer: SpeechCapabilityOfferInput;
    readonly policy: NegotiationPolicyInput | null;
    readonly strict_override: boolean | null;
    readonly expected: SerializedNegotiationResult;
  }[];
  readonly strict_error_cases: readonly {
    readonly name: string;
    readonly offer: SpeechCapabilityOfferInput;
    readonly strict_override: boolean | null;
    readonly expected_error_contains: string;
  }[];
  readonly fallback_cases: readonly {
    readonly name: string;
    readonly offer: SpeechCapabilityOfferInput;
    readonly steps: readonly {
      readonly op: 'handoff' | 'fail_closed_all';
      readonly slot?: string;
      readonly reason: string;
    }[];
    readonly expected_assignment: SerializedSlotAssignment;
  }[];
}

const fixturePath = new URL('./fixtures/parity/speech_slots.v1.json', import.meta.url);
const fixture: SpeechSlotsFixture = JSON.parse(readFileSync(fixturePath, 'utf8'));

describe('speech_slots parity fixture (Rust voice_gateway <-> TS gateway-client-ts)', () => {
  test('policy defaults and constants match shared golden fixture', () => {
    expect(fixture.schema).toBe('vulpine.parity.speech-slots.v1');
    expect(TURN_AUTHORITY).toBe(fixture.defaults.turn_authority);
    expect([...CLIENT_KINDS]).toEqual([...fixture.defaults.client_kinds]);
    expect([...SLOT_OWNERS]).toEqual([...fixture.defaults.slot_owners]);
    expect([...SPEECH_SLOTS]).toEqual([...fixture.defaults.speech_slots]);
    expect([...DEFAULT_STT_ENGINES]).toEqual([...fixture.defaults.default_stt_engines]);
    expect([...DEFAULT_TTS_ENGINES]).toEqual([...fixture.defaults.default_tts_engines]);
    expect([...DEFAULT_SAMPLE_RATES]).toEqual([...fixture.defaults.default_sample_rates]);
    expect([...DEFAULT_CODECS]).toEqual([...fixture.defaults.default_codecs]);
    expect(DEFAULT_MIN_BATTERY_PCT).toBe(fixture.defaults.default_min_battery_pct);
    expect(TURN_AUTHORITY_INVARIANT_MSG).toBe(fixture.defaults.turn_authority_invariant_msg);
  });

  test('negotiation blocker strings, reasons, and assignments match every golden case', () => {
    for (const c of fixture.negotiation_cases) {
      const result = negotiateSpeechSlotsJson(
        JSON.stringify(c.offer),
        c.policy ?? undefined,
        c.strict_override === null ? undefined : { strict: c.strict_override },
      );
      expect(serializeNegotiationResult(result), c.name).toEqual(c.expected);
    }
  });

  test('strict validation errors match shared golden fixture', () => {
    for (const c of fixture.strict_error_cases) {
      let caught: unknown = null;
      try {
        negotiateSpeechSlotsJson(
          JSON.stringify(c.offer),
          undefined,
          c.strict_override === null ? undefined : { strict: c.strict_override },
        );
      } catch (err) {
        caught = err;
      }
      expect(caught, c.name).toBeInstanceOf(SpeechSlotError);
      const message = caught instanceof Error ? caught.message : String(caught);
      expect(message, c.name).toContain(c.expected_error_contains);
    }
  });

  test('fallback and fail-closed ordering match shared golden fixture', () => {
    for (const c of fixture.fallback_cases) {
      const offer = parseSpeechCapabilityOffer(c.offer);
      const session = SpeechSlotSession.start(offer);
      for (const step of c.steps) {
        if (step.op === 'handoff') {
          session.handoffSlotToGateway(step.slot!, step.reason);
        } else {
          session.failClosedAllToGateway(step.reason);
        }
      }
      expect(
        {
          stt_owner: session.assignment.stt_owner,
          tts_owner: session.assignment.tts_owner,
          turn_authority: session.assignment.turn_authority,
          stt_engine: session.assignment.stt_engine,
          tts_engine: session.assignment.tts_engine,
          sample_rate: session.assignment.sample_rate,
          codec: session.assignment.codec,
          fallback_reasons: [...session.assignment.fallback_reasons],
          suppress_binary_pcm: session.assignment.suppress_binary_pcm,
        },
        c.name,
      ).toEqual(c.expected_assignment);
    }
  });
});
