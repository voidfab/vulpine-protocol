const INVISIBLE_NO_LINE_SEP_BASE = '\\u00ad\\u034f\\u061c\\u180e\\u200b\\u200c\\u200e\\u200f\\u202a-\\u202e\\u2060-\\u2069\\ufeff\\ufff9-\\ufffb\\u{e0000}-\\u{e007f}';
const INVISIBLE_NO_LINE_SEP = `${INVISIBLE_NO_LINE_SEP_BASE}\\u200d`;

const UNSAFE_INVISIBLE_NO_LINE_SEP = new RegExp(`[${INVISIBLE_NO_LINE_SEP}]`, 'gu');
const UNSAFE_INVISIBLE_NO_LINE_SEP_KEEP_EMOJI_ZWJ = new RegExp(
  `[${INVISIBLE_NO_LINE_SEP_BASE}]|(?<!\\p{Extended_Pictographic}|[\\u{1F3FB}-\\u{1F3FF}]|\\uFE0F)\\u200d|\\u200d(?!\\p{Extended_Pictographic})`,
  'gu',
);
const LINE_SEPARATORS = /[\u2028\u2029]/g;
const CONTROL_RANGE = `${String.fromCharCode(0x00)}-${String.fromCharCode(0x1f)}${String.fromCharCode(0x7f)}-${String.fromCharCode(0x9f)}`;
const CONTROL_CHARS = new RegExp(`[${CONTROL_RANGE}]`, 'g');
const CONTROL_OR_LINE_SEP = new RegExp(`[${CONTROL_RANGE}\\u2028\\u2029]`, 'g');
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

const NON_ESCAPE_NON_WS_CTRL = new RegExp(
  `[${String.fromCharCode(0x00)}-${String.fromCharCode(0x06)}${String.fromCharCode(0x08)}`
  + `${String.fromCharCode(0x0e)}-${String.fromCharCode(0x1a)}${String.fromCharCode(0x1c)}-${String.fromCharCode(0x1f)}`
  + `${String.fromCharCode(0x7f)}-${String.fromCharCode(0x8f)}${String.fromCharCode(0x91)}-${String.fromCharCode(0x97)}`
  + `${String.fromCharCode(0x99)}${String.fromCharCode(0x9a)}]`,
  'g',
);
const C1_INTRO_OR_ST = `${C1_DCS}${C1_SOS}${C1_ST}${C1_OSC}${C1_PM}${C1_APC}`;
const OSC_TERMINATED = new RegExp(
  `(?:${ESC}\\]|${C1_OSC})[^${BEL}${ESC}${C1_INTRO_OR_ST}]*(?:${BEL}|${ESC}\\\\|${C1_ST})`,
  'g',
);
const STR_SEQ_TERMINATED = new RegExp(
  `(?:${ESC}[PX^_k]|[${C1_DCS}${C1_SOS}${C1_PM}${C1_APC}])[^${ESC}${C1_INTRO_OR_ST}]*(?:${ESC}\\\\|${C1_ST})`,
  'g',
);
const CSI_TERMINATED = new RegExp(`(?:${ESC}\\[|${C1_CSI})[0-?]*[ -/]*[@-~]`, 'g');
const STRAY_ESC_NON_INTRO = new RegExp(`${ESC}(?:[ -/]+[0-~]|(?![[\\]\\\\PX^_k])[0-~])`, 'g');
const UNTERMINATED_SEQ = new RegExp(
  `(?:${ESC}\\]|${C1_OSC})[^${BEL}${ESC}${C1_INTRO_OR_ST}]*$`
  + `|(?:${ESC}[PX^_k]|[${C1_DCS}${C1_SOS}${C1_PM}${C1_APC}])[^${ESC}${C1_INTRO_OR_ST}]*$`
  + `|(?:${ESC}\\[|${C1_CSI})[0-?]*[ -/]*$`
  + `|${ESC}[ -/]*$`,
  'g',
);
const STRAY_ESC_SEQUENCE = new RegExp(`${ESC}(?:[ -/]*[0-~])?`, 'g');
const MAX_STRIP_PASSES = 32;

export type StripUnsafeOptions = {
  readonly preserveEmojiZwj?: boolean;
};

export function isPlainObject(value: unknown): value is object {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

export function ownProp(obj: object, key: string): unknown {
  return Object.hasOwn(obj, key) ? Reflect.get(obj, key) : undefined;
}

function isUnsafeInvisibleAt(value: string, index: number, code: number): boolean {
  if (code < 0x00ad) return false;
  if (code >= 0x200b) {
    if (code <= 0x2069) {
      return code <= 0x200f || (code >= 0x2028 && code <= 0x202e) || code >= 0x2060;
    }
    if (code === 0xfeff || (code >= 0xfff9 && code <= 0xfffb)) return true;
    if (code === 0xdb40 && index + 1 < value.length) {
      const next = value.charCodeAt(index + 1);
      return next >= 0xdc00 && next <= 0xdc7f;
    }
    return false;
  }
  return code === 0x00ad || code === 0x034f || code === 0x061c || code === 0x180e;
}

export function hasUnsafeControlOrInvisible(value: string): boolean {
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code < 0x20 || (code >= 0x7f && code <= 0x9f) || isUnsafeInvisibleAt(value, i, code)) return true;
  }
  return false;
}

export function hasUnsafeMultilineControlOrInvisible(value: string): boolean {
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code < 0x20) {
      if (code !== 0x09 && code !== 0x0a && code !== 0x0d) return true;
      continue;
    }
    if ((code >= 0x7f && code <= 0x9f) || isUnsafeInvisibleAt(value, i, code)) return true;
  }
  return false;
}

export function hasLoneSurrogate(value: string): boolean {
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff) {
      const next = value.charCodeAt(i + 1);
      if (next >= 0xdc00 && next <= 0xdfff) {
        i += 1;
      } else {
        return true;
      }
    } else if (code >= 0xdc00 && code <= 0xdfff) {
      return true;
    }
  }
  return false;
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
    && !hasLoneSurrogate(value);
}

export function isBoundedUtf8Word(value: unknown, maxChars: number, maxBytes: number): value is string {
  return isBoundedSingleLineWord(value, maxChars)
    && UTF8_ENCODER.encode(value).byteLength <= maxBytes;
}

function normalizeBoundedText(
  value: unknown,
  maxChars: number,
  maxBytes: number,
  hasUnsafe: (text: string) => boolean,
): string | null {
  if (typeof value !== 'string' || hasUnsafe(value) || hasLoneSurrogate(value)) return null;
  const trimmed = value.trim();
  if (trimmed.length === 0 || [...trimmed].length > maxChars || UTF8_ENCODER.encode(trimmed).byteLength > maxBytes) {
    return null;
  }
  return trimmed;
}

export function normalizeBoundedInlineText(value: unknown, maxChars: number, maxBytes: number): string | null {
  return normalizeBoundedText(value, maxChars, maxBytes, hasUnsafeControlOrInvisible);
}

export function normalizeBoundedMultilineText(value: unknown, maxChars: number, maxBytes: number): string | null {
  return normalizeBoundedText(value, maxChars, maxBytes, hasUnsafeMultilineControlOrInvisible);
}

function stripStructuredEscapes(input: string): string {
  let value = input;
  for (let pass = 0; pass < MAX_STRIP_PASSES; pass += 1) {
    let next = value.replace(OSC_TERMINATED, '').replace(STR_SEQ_TERMINATED, '').replace(CSI_TERMINATED, '');
    if (next === value) next = value.replace(STRAY_ESC_NON_INTRO, '');
    if (next === value) next = value.replace(UNTERMINATED_SEQ, '');
    if (next === value) next = value.replace(STRAY_ESC_SEQUENCE, '');
    if (next === value) break;
    value = next;
  }
  return value.replace(STRAY_ESC_SEQUENCE, '');
}

function stripLoneSurrogates(value: string): string {
  if (!hasLoneSurrogate(value)) return value;
  let out = '';
  for (let i = 0; i < value.length; ) {
    const cp = value.codePointAt(i);
    if (cp === undefined) break;
    const step = cp > 0xffff ? 2 : 1;
    if (cp < 0xd800 || cp > 0xdfff) {
      out += value.slice(i, i + step);
    }
    i += step;
  }
  return out;
}

export function stripUnsafeEscapesAndInvisibles(
  raw: string,
  controlHandling: 'strip' | 'space' | 'preserve-whitespace' = 'strip',
  options?: StripUnsafeOptions,
): string {
  const lone = hasLoneSurrogate(raw);
  if (!hasUnsafeControlOrInvisible(raw) && !lone) return raw;
  const invisibleRe = options?.preserveEmojiZwj
    ? UNSAFE_INVISIBLE_NO_LINE_SEP_KEEP_EMOJI_ZWJ
    : UNSAFE_INVISIBLE_NO_LINE_SEP;
  const preStripped = (lone ? stripLoneSurrogates(raw) : raw)
    .replace(invisibleRe, '')
    .replace(NON_ESCAPE_NON_WS_CTRL, '');
  let value = stripStructuredEscapes(preStripped);
  value = value.replace(invisibleRe, '');
  if (controlHandling === 'space') {
    return value.replace(CONTROL_OR_LINE_SEP, ' ');
  }
  if (controlHandling === 'preserve-whitespace') {
    return value
      .replace(LINE_SEPARATORS, '')
      .replace(CONTROL_CHARS, (ch) => (ch === '\t' || ch === '\n' || ch === '\r' ? ch : ''));
  }
  return value.replace(CONTROL_OR_LINE_SEP, '');
}
