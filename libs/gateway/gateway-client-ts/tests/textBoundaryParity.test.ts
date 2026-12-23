/// <reference types="bun" />
import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { sanitizeVoiceDiagnosticUrl } from '../src/diagnostics';
import {
  hasLoneSurrogate,
  hasUnsafeControlOrInvisible,
  hasUnsafeMultilineControlOrInvisible,
  stripUnsafeEscapesAndInvisibles,
} from '../src/textBoundary';

type DetectionCase = { id: string; input: string; category?: string };
type StripCase = {
  id: string;
  input: string;
  strip: string;
  space: string;
  preserve_whitespace: string;
};
type TextBoundaryParityFixture = {
  schema: string;
  unsafe_detection: {
    must_reject: DetectionCase[];
    must_allow: DetectionCase[];
  };
  multiline_detection: {
    must_allow: string[];
    must_reject: string[];
  };
  strip_cases: StripCase[];
};

const FIXTURE_PATH = join(import.meta.dir, 'fixtures', 'text-boundary-parity-v1.json');
const fixtureRaw = readFileSync(FIXTURE_PATH, 'utf8');
// SAFETY: committed text-boundary-parity-v1.json conforms to TextBoundaryParityFixture
const fixture = JSON.parse(fixtureRaw) as TextBoundaryParityFixture;

describe('text-boundary-parity-v1 fixture', () => {
  test('fixture file is strictly ASCII-only JSON with expected schema', () => {
    expect(fixture.schema).toBe('text-boundary-parity.v1');
    for (let i = 0; i < fixtureRaw.length; i += 1) {
      expect(fixtureRaw.charCodeAt(i)).toBeLessThan(0x80);
    }
  });

  test('hasUnsafeControlOrInvisible passes 100% of must_reject and must_allow cases', () => {
    for (const entry of fixture.unsafe_detection.must_reject) {
      expect(hasUnsafeControlOrInvisible(entry.input), entry.id).toBe(true);
    }
    for (const entry of fixture.unsafe_detection.must_allow) {
      expect(hasUnsafeControlOrInvisible(entry.input), entry.id).toBe(false);
    }
  });

  test('hasUnsafeMultilineControlOrInvisible passes 100% of multiline cases', () => {
    for (const allowed of fixture.multiline_detection.must_allow) {
      expect(hasUnsafeMultilineControlOrInvisible(allowed)).toBe(false);
    }
    for (const rejected of fixture.multiline_detection.must_reject) {
      expect(hasUnsafeMultilineControlOrInvisible(rejected)).toBe(true);
    }
  });

  test('stripUnsafeEscapesAndInvisibles passes 100% of multi-pass strip/space/preserve-whitespace cases', () => {
    for (const entry of fixture.strip_cases) {
      const stripped = stripUnsafeEscapesAndInvisibles(entry.input, 'strip');
      expect(stripped, `${entry.id} [strip]`).toBe(entry.strip);
      expect(hasUnsafeControlOrInvisible(stripped), `${entry.id} [strip clean]`).toBe(false);
      expect(hasLoneSurrogate(stripped), `${entry.id} [strip surrogate]`).toBe(false);

      const spaced = stripUnsafeEscapesAndInvisibles(entry.input, 'space');
      expect(spaced, `${entry.id} [space]`).toBe(entry.space);
      expect(hasUnsafeControlOrInvisible(spaced), `${entry.id} [space clean]`).toBe(false);

      const preserved = stripUnsafeEscapesAndInvisibles(entry.input, 'preserve-whitespace');
      expect(preserved, `${entry.id} [preserve-whitespace]`).toBe(entry.preserve_whitespace);
      expect(hasUnsafeMultilineControlOrInvisible(preserved), `${entry.id} [preserve clean]`).toBe(false);
    }
  });

  test('sanitizeVoiceDiagnosticUrl strips escapes and invisibles before URL parsing', () => {
    expect(sanitizeVoiceDiagnosticUrl('\u001b[31mhttps://user:pass@gw.example:8780/voice?token=abc\u001b[0m')).toBe(
      'https://gw.example:8780',
    );
    expect(sanitizeVoiceDiagnosticUrl('javascript\u200b:alert(1)')).toBe('[redacted-url]');
    expect(sanitizeVoiceDiagnosticUrl('data\u00ad:text/html,<h1>x</h1>')).toBe('[redacted-url]');
    expect(sanitizeVoiceDiagnosticUrl('ws://gw\u200b.example:8780/\u001b]0;spoof\u0007?secret=1')).toBe(
      'ws://gw.example:8780',
    );
    expect(sanitizeVoiceDiagnosticUrl('https://gw\u2060.example/path')).toBe('https://gw.example');
  });
});
