/**
 * The Glyph's own memory footprint, read on
 * its host (native read: the main process, WebKit's helpers, the app's
 * helpers, the sum and the main process's lifetime max), carried to the
 * gateway as the `footprint_report` client control so the Admin's
 * Performance section on another host (the gateway host's) shows a client Mac Glyph.
 * Sizes travel as tenths of a MiB (the read rounds to 0.1 MB).
 */
import type { ClientControl } from '@voidfab/vulpine-protocol';
import { isPlainObject, ownProp } from '#textBoundary';

/** One read as the Glyph's native read gives it (MB, rounded to 0.1). */
export type FootprintRead = {
  mainMb: number;
  webkitMb?: number | null;
  helpersMb?: number | null;
  totalMb: number;
  lifetimeMaxMb?: number | null;
  processes?: number | null;
  /**: the gpu orb's probe result, when the gpu look was drawn: `webgpu` (the pass runs) or
   * `fallback` (the canvas orb draws instead). Absent when the look was never shown. */
  gpu?: 'webgpu' | 'fallback' | null;
  /** The fallback's reason as the orb names it (`data-gpu-reason`, kebab case: `no-adapter`, …). */
  gpuReason?: string | null;
};

/**: the gpu orb's closed words on the wire. */
export const FOOTPRINT_GPU_WORDS = ['webgpu', 'fallback'] as const;
/** The gpu orb's fallback reasons on the wire (snake case of GpuOrb's `data-gpu-reason`). */
export const FOOTPRINT_GPU_REASONS = [
  'no_navigator_gpu',
  'no_adapter',
  'adapter_error',
  'no_context',
  'shader_error',
  'setup_error',
  'device_lost',
] as const;

const GPU_WORD_SET: ReadonlySet<string> = new Set(FOOTPRINT_GPU_WORDS);
const GPU_REASON_SET: ReadonlySet<string> = new Set(FOOTPRINT_GPU_REASONS);

function parseGpuWord(raw: unknown): string | null {
  return typeof raw === 'string' && GPU_WORD_SET.has(raw) ? raw : null;
}

function parseGpuReason(raw: unknown): string | undefined {
  if (typeof raw !== 'string') return undefined;
  const reason = raw.replace(/-/g, '_');
  return GPU_REASON_SET.has(reason) ? reason : undefined;
}

/** The gpu fields a report carries: a known word only; a reason only with `fallback` and only a known one. */
function gpuFields(read: object): { gpu?: string; gpu_reason?: string } {
  const gpu = parseGpuWord(ownProp(read, 'gpu'));
  if (gpu === null) return {};
  const reason = gpu === 'fallback' ? parseGpuReason(ownProp(read, 'gpuReason')) : undefined;
  return reason !== undefined ? { gpu, gpu_reason: reason } : { gpu };
}

/** The gateway feature that says it reads `footprint_report` (offered only;
 * an older gateway would refuse the frame as `invalid_json`). */
export const FOOTPRINT_REPORT_FEATURE = 'footprint_report';
/** The gateway's bound on any size: 64 GiB, in tenths of a MiB. */
export const FOOTPRINT_MAX_TENTHS = 64 * 1024 * 10;
/** The gateway's bound on the processes summed. */
export const FOOTPRINT_MAX_PROCESSES = 64;

function isNonNegFinite(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0;
}

function boundedTenths(mb: number): number | false {
  const value = Math.round(mb * 10);
  return value > FOOTPRINT_MAX_TENTHS ? false : value;
}

/** MB to tenths of a MiB; null when it is not a size the gateway keeps. */
function tenths(mb: unknown): number | null | false {
  if (mb === null || mb === undefined) return null;
  return isNonNegFinite(mb) ? boundedTenths(mb) : false;
}

function isValidProcessCount(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 1 && value <= FOOTPRINT_MAX_PROCESSES;
}

function parseProcesses(raw: unknown): number | null | false {
  if (raw === null || raw === undefined) return null;
  return isValidProcessCount(raw) ? raw : false;
}

type FootprintSizes = {
  main: number;
  total: number;
  webkit: number | null;
  helpers: number | null;
  max: number | null;
};

function partsFitTotal(total: number, ...parts: Array<number | null>): boolean {
  return !parts.some((part) => part !== null && part > total);
}

function checkParts(total: number, sizes: FootprintSizes): FootprintSizes | null {
  return partsFitTotal(total, sizes.main, sizes.webkit, sizes.helpers) ? sizes : null;
}

function parseOptionalSizes(read: object, main: number, total: number): FootprintSizes | null {
  const webkit = tenths(ownProp(read, 'webkitMb'));
  const helpers = tenths(ownProp(read, 'helpersMb'));
  const max = tenths(ownProp(read, 'lifetimeMaxMb'));
  if (webkit === false || helpers === false || max === false) return null;
  return checkParts(total, { main, total, webkit, helpers, max });
}

function parseSizes(read: object): FootprintSizes | null {
  const main = tenths(ownProp(read, 'mainMb'));
  const total = tenths(ownProp(read, 'totalMb'));
  if (typeof main !== 'number' || typeof total !== 'number' || total === 0) return null;
  return parseOptionalSizes(read, main, total);
}

function applyOptionalSizes(
  control: Extract<ClientControl, { type: 'footprint_report' }>,
  sizes: FootprintSizes,
): void {
  if (sizes.webkit !== null) control.webkit_mb_tenths = sizes.webkit;
  if (sizes.helpers !== null) control.helpers_mb_tenths = sizes.helpers;
  if (sizes.max !== null) control.max_mb_tenths = sizes.max;
}

function buildFootprintControl(
  sizes: FootprintSizes,
  processes: number | null,
  read: object,
): ClientControl {
  const control: Extract<ClientControl, { type: 'footprint_report' }> = {
    type: 'footprint_report',
    main_mb_tenths: sizes.main,
    total_mb_tenths: sizes.total,
    ...gpuFields(read),
  };
  applyOptionalSizes(control, sizes);
  if (processes !== null) control.processes = processes;
  return control;
}

/** The `footprint_report` control for `read`, or null when it is outside the
 * gateway's bounds (a zero or missing total, a part larger than the sum, a
 * size over 64 GiB, no processes or more than 64). */
export function footprintReportControl(read: FootprintRead): ClientControl | null {
  if (!isPlainObject(read)) return null;
  const sizes = parseSizes(read);
  const processes = parseProcesses(ownProp(read, 'processes'));
  if (sizes === null || processes === false) return null;
  return buildFootprintControl(sizes, processes, read);
}
