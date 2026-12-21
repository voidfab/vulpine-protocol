const INVISIBLE_OR_BIDI_CLASS = '\\u00ad\\u034f\\u061c\\u180e\\u200b-\\u200f\\u2028-\\u202e\\u2060-\\u2069\\ufeff\\u{e0000}-\\u{e007f}';

const UNSAFE_CONTROL_OR_INVISIBLE = new RegExp(`[\\p{Cc}${INVISIBLE_OR_BIDI_CLASS}]`, 'u');
const UNSAFE_MULTILINE_CONTROL_OR_INVISIBLE = new RegExp(`(?:(?!\\t|\\n|\\r)\\p{Cc}|[${INVISIBLE_OR_BIDI_CLASS}])`, 'u');
const UNSAFE_INVISIBLE = new RegExp(`[${INVISIBLE_OR_BIDI_CLASS}]`, 'gu');
const CONTROL_CHARS = /\p{Cc}/gu;
const LONE_SURROGATE = /(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]|[\uD800-\uDBFF](?![\uDC00-\uDFFF])/;
const LONE_SURROGATE_GLOBAL = /(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]|[\uD800-\uDBFF](?![\uDC00-\uDFFF])/g;
const UTF8_ENCODER = new TextEncoder();

const ESC = String.fromCharCode(0x1b);
const BEL = String.fromCharCode(0x07);
const C1_DCS = String.fromCharCode(0x90);
const C1_SOS = String.fromCharCode(0x98);
const C1_CSI = String.fromCharCode(0x9b);
const C1_ST = String.fromCharCode(0x9c);
const C1_OSC = String.fromCharCode(0x9d);
const C1_PM = String.fromCharCode(0x9e);
const C1_APC = String.fromCharCode(0x9f);

const STRUCTURED_ESCAPE_OR_INVISIBLE = new RegExp(
  `(?:${ESC}\\]|${C1_OSC})[^${BEL}${ESC}${C1_ST}]*(?:${BEL}|${ESC}\\\\|${C1_ST}|$)`
  + `|(?:${ESC}[PX^_k]|[${C1_DCS}${C1_SOS}${C1_PM}${C1_APC}])[^${ESC}${C1_ST}]*(?:${ESC}\\\\|${C1_ST}|$)`
  + `|(?:${ESC}\\[|${C1_CSI})[0-?]*[ -/]*[@-~]`
  + `|[${INVISIBLE_OR_BIDI_CLASS}]`,
  'gu',
);
const STRAY_ESC_SEQUENCE = new RegExp(`${ESC}(?:[ -/]*[0-~])?`, 'g');
const MAX_STRIP_PASSES = 16;

export function isPlainObject(value: unknown): value is object {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

export function ownProp(obj: object, key: string): unknown {
  return Object.hasOwn(obj, key) ? Reflect.get(obj, key) : undefined;
}

export function hasUnsafeControlOrInvisible(value: string): boolean {
  return UNSAFE_CONTROL_OR_INVISIBLE.test(value);
}

export function hasUnsafeMultilineControlOrInvisible(value: string): boolean {
  return UNSAFE_MULTILINE_CONTROL_OR_INVISIBLE.test(value);
}

export function hasLoneSurrogate(value: string): boolean {
  return LONE_SURROGATE.test(value);
}

export function utf8ByteLength(value: string): number {
  return UTF8_ENCODER.encode(value).byteLength;
}

export function isBoundedSingleLineWord(value: unknown, maxChars: number): value is string {
  return typeof value === 'string'
    && value.length > 0
    && value.trim() === value
    && [...value].length <= maxChars
    && !hasUnsafeControlOrInvisible(value)
    && !LONE_SURROGATE.test(value);
}

export function isBoundedUtf8Word(value: unknown, maxChars: number, maxBytes: number): value is string {
  return isBoundedSingleLineWord(value, maxChars)
    && !LONE_SURROGATE.test(value)
    && UTF8_ENCODER.encode(value).byteLength <= maxBytes;
}

export function normalizeBoundedInlineText(value: unknown, maxChars: number, maxBytes: number): string | null {
  if (typeof value !== 'string') return null;
  if (UNSAFE_CONTROL_OR_INVISIBLE.test(value) || LONE_SURROGATE.test(value)) return null;
  const trimmed = value.trim();
  if (trimmed.length === 0 || [...trimmed].length > maxChars || UTF8_ENCODER.encode(trimmed).byteLength > maxBytes) {
    return null;
  }
  return trimmed;
}

export function normalizeBoundedMultilineText(value: unknown, maxChars: number, maxBytes: number): string | null {
  if (typeof value !== 'string') return null;
  if (UNSAFE_MULTILINE_CONTROL_OR_INVISIBLE.test(value) || LONE_SURROGATE.test(value)) return null;
  const trimmed = value.trim();
  if (trimmed.length === 0 || [...trimmed].length > maxChars || UTF8_ENCODER.encode(trimmed).byteLength > maxBytes) {
    return null;
  }
  return trimmed;
}

export function stripUnsafeEscapesAndInvisibles(
  raw: string,
  controlHandling: 'strip' | 'space' | 'preserve-whitespace' = 'strip',
): string {
  if (!hasUnsafeControlOrInvisible(raw) && !LONE_SURROGATE.test(raw)) return raw;
  let value = raw;
  for (let pass = 0; pass < MAX_STRIP_PASSES; pass += 1) {
    const afterStructured = value.replace(STRUCTURED_ESCAPE_OR_INVISIBLE, '');
    if (afterStructured !== value) {
      value = afterStructured;
      continue;
    }
    const afterEsc = value.replace(STRAY_ESC_SEQUENCE, '');
    if (afterEsc !== value) {
      value = afterEsc;
      continue;
    }
    break;
  }
  value = value.replace(UNSAFE_INVISIBLE, '').replace(LONE_SURROGATE_GLOBAL, '');
  if (controlHandling === 'space') {
    return value.replace(CONTROL_CHARS, ' ');
  }
  if (controlHandling === 'preserve-whitespace') {
    return value.replace(CONTROL_CHARS, (ch) => (ch === '\t' || ch === '\n' || ch === '\r' ? ch : ''));
  }
  return value.replace(CONTROL_CHARS, '');
}
