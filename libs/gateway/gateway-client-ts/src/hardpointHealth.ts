import {
  canRollbackHardpoint,
  hardpointSlotLabel,
  type HardpointBadgeView,
  type HardpointModelOption,
  type HardpointSlotKind,
  type HardpointTransitionReceipt,
  type HardpointTransitionState,
} from './hardpointTransition';
import { isPlainObject, ownProp } from './textBoundary';

export const DEFAULT_HARDPOINT_HEALTH_WINDOW = 6;
export const MAX_HARDPOINT_HEALTH_RECEIPTS = 64;
export const DEFAULT_HARDPOINT_FLAP_THRESHOLD = 2;
export const MAX_HARDPOINT_FLAP_THRESHOLD = 16;

export const HARDPOINT_HEALTH_STATUSES = [
  'healthy',
  'transitioning',
  'rollback_in_progress',
  'degraded',
  'unhealthy',
] as const;
export type HardpointHealthStatus = (typeof HARDPOINT_HEALTH_STATUSES)[number];

export const HARDPOINT_ADVISOR_ACTIONS = ['stay', 'retry', 'rollback', 'inspect'] as const;
export type HardpointAdvisorAction = (typeof HARDPOINT_ADVISOR_ACTIONS)[number];

export interface HardpointSlotHealthOptions {
  readonly recentWindow?: number;
  readonly flapThreshold?: number;
  readonly rollbackInProgress?: boolean;
  readonly slotDegraded?: boolean;
  readonly slotUnhealthy?: boolean;
}

export interface HardpointSlotHealthSummary {
  readonly slot: HardpointSlotKind | null;
  readonly slotLabel: string;
  readonly status: HardpointHealthStatus;
  readonly statusBadge: HardpointBadgeView;
  readonly recommendedAction: HardpointAdvisorAction;
  readonly rollbackInProgress: boolean;
  readonly flapping: boolean;
  readonly recentReceiptCount: number;
  readonly recentFailureCount: number;
  readonly recentRollbackCount: number;
  readonly consecutiveFailureCount: number;
  readonly rollbackAvailable: boolean;
  readonly rollbackTargetModelId: string | null;
  readonly attachedModelId: string | null;
  readonly reasons: readonly string[];
  readonly advice: string;
}

const HEALTH_BADGES: Readonly<Record<HardpointHealthStatus, HardpointBadgeView>> = {
  healthy: Object.freeze({ label: 'healthy', tone: 'ok' }),
  transitioning: Object.freeze({ label: 'transitioning', tone: 'pending' }),
  rollback_in_progress: Object.freeze({ label: 'rollback in progress', tone: 'warn' }),
  degraded: Object.freeze({ label: 'degraded', tone: 'warn' }),
  unhealthy: Object.freeze({ label: 'unhealthy', tone: 'bad' }),
};

interface NormalizedHealthOptions {
  readonly recentWindow: number;
  readonly flapThreshold: number;
  readonly rollbackInProgress: boolean;
  readonly slotDegraded: boolean;
  readonly slotUnhealthy: boolean;
}

interface ReceiptMetrics {
  readonly recentReceiptCount: number;
  readonly recentFailureCount: number;
  readonly recentRollbackCount: number;
  readonly consecutiveFailureCount: number;
  readonly lastReceiptFailed: boolean;
  readonly lastReceiptAutoRolledBack: boolean;
  readonly flapping: boolean;
}

interface AttachedFlags {
  readonly missingAttached: boolean;
  readonly digestMismatch: boolean;
  readonly incompatible: boolean;
  readonly unpinned: boolean;
}

interface HealthContext {
  readonly state: HardpointTransitionState;
  readonly metrics: ReceiptMetrics;
  readonly attached: AttachedFlags;
  readonly options: NormalizedHealthOptions;
  readonly rollbackInProgress: boolean;
  readonly transitioning: boolean;
}

function ownNumber(obj: object | null, key: string): number | undefined {
  if (obj === null) return undefined;
  const value = ownProp(obj, key);
  return typeof value === 'number' ? value : undefined;
}

function ownBool(obj: object | null, key: string): boolean {
  return obj !== null && ownProp(obj, key) === true;
}

function clampInt(value: number | undefined, fallback: number, min: number, max: number): number {
  if (typeof value !== 'number' || !Number.isFinite(value)) return fallback;
  return Math.min(max, Math.max(min, Math.trunc(value)));
}

function normalizeOptions(options?: HardpointSlotHealthOptions): NormalizedHealthOptions {
  const src = isPlainObject(options) ? options : null;
  return {
    recentWindow: clampInt(ownNumber(src, 'recentWindow'), DEFAULT_HARDPOINT_HEALTH_WINDOW, 1, MAX_HARDPOINT_HEALTH_RECEIPTS),
    flapThreshold: clampInt(ownNumber(src, 'flapThreshold'), DEFAULT_HARDPOINT_FLAP_THRESHOLD, 2, MAX_HARDPOINT_FLAP_THRESHOLD),
    rollbackInProgress: ownBool(src, 'rollbackInProgress'),
    slotDegraded: ownBool(src, 'slotDegraded'),
    slotUnhealthy: ownBool(src, 'slotUnhealthy'),
  };
}

function isFailureReceipt(receipt: HardpointTransitionReceipt): boolean {
  return receipt.outcome === 'failed' || receipt.outcome === 'auto_rolled_back';
}

function matchesSlot(receipt: HardpointTransitionReceipt | undefined, slot: HardpointSlotKind | null): boolean {
  if (!isPlainObject(receipt)) return false;
  const receiptSlot = ownProp(receipt, 'slot');
  return slot === null || receiptSlot === null || receiptSlot === slot;
}

function isMatchingReceiptAt(
  receipts: readonly HardpointTransitionReceipt[],
  index: number,
  slot: HardpointSlotKind | null,
): boolean {
  return Object.hasOwn(receipts, index) && matchesSlot(receipts[index], slot);
}

function collectMatchingReceipts(
  slot: HardpointSlotKind | null,
  receipts: readonly HardpointTransitionReceipt[],
): HardpointTransitionReceipt[] {
  if (!Array.isArray(receipts)) return [];
  const matching: HardpointTransitionReceipt[] = [];
  for (let i = 0; i < receipts.length; i += 1) {
    if (isMatchingReceiptAt(receipts, i, slot)) matching.push(receipts[i]!);
  }
  return matching;
}

function tallyRecentFailures(recent: readonly HardpointTransitionReceipt[]): {
  recentRollbackCount: number;
  recentFailureCount: number;
} {
  let recentRollbackCount = 0;
  let recentFailureCount = 0;
  for (const r of recent) {
    if (r.outcome === 'auto_rolled_back') recentRollbackCount += 1;
    if (isFailureReceipt(r)) recentFailureCount += 1;
  }
  return { recentRollbackCount, recentFailureCount };
}

function countTrailingFailures(recent: readonly HardpointTransitionReceipt[]): number {
  let count = 0;
  for (let i = recent.length - 1; i >= 0; i -= 1) {
    const item = recent[i];
    if (!item || !isFailureReceipt(item)) break;
    count += 1;
  }
  return count;
}

function hasRollbackFlapping(rollbackCount: number, failureCount: number, flapThreshold: number): boolean {
  if (rollbackCount >= flapThreshold) return true;
  return rollbackCount >= 1 && failureCount >= flapThreshold;
}

function isFlapping(
  rollbackCount: number,
  failureCount: number,
  consecutiveCount: number,
  flapThreshold: number,
): boolean {
  if (hasRollbackFlapping(rollbackCount, failureCount, flapThreshold)) return true;
  return consecutiveCount >= flapThreshold || failureCount >= flapThreshold + 1;
}

function computeReceiptMetrics(
  slot: HardpointSlotKind | null,
  receipts: readonly HardpointTransitionReceipt[],
  window: number,
  flapThreshold: number,
): ReceiptMetrics {
  const matching = collectMatchingReceipts(slot, receipts);
  const recent = matching.slice(Math.max(0, matching.length - window));
  const { recentRollbackCount, recentFailureCount } = tallyRecentFailures(recent);
  const consecutiveFailureCount = countTrailingFailures(recent);
  const last = recent.at(-1);
  return {
    recentReceiptCount: recent.length,
    recentFailureCount,
    recentRollbackCount,
    consecutiveFailureCount,
    lastReceiptFailed: last?.outcome === 'failed',
    lastReceiptAutoRolledBack: last?.outcome === 'auto_rolled_back',
    flapping: isFlapping(recentRollbackCount, recentFailureCount, consecutiveFailureCount, flapThreshold),
  };
}

function isAttachedOption(opt: HardpointModelOption | undefined, attachedModelId: string | null): boolean {
  if (!isPlainObject(opt)) return false;
  return opt.is_attached || (attachedModelId !== null && opt.model_id === attachedModelId);
}

function isOwnAttachedOption(state: HardpointTransitionState, index: number): boolean {
  return Object.hasOwn(state.options, index) && isAttachedOption(state.options[index], state.attachedModelId);
}

function findAttachedOption(state: HardpointTransitionState): HardpointModelOption | undefined {
  if (!Array.isArray(state.options)) return undefined;
  for (let i = 0; i < state.options.length; i += 1) {
    if (isOwnAttachedOption(state, i)) return state.options[i];
  }
  return undefined;
}

function pinStatusOf(opt: HardpointModelOption | undefined): string | null {
  return opt === undefined ? null : opt.pin_status;
}

function inspectAttached(state: HardpointTransitionState): AttachedFlags {
  const attachedOpt = findAttachedOption(state);
  const pinStatus = pinStatusOf(attachedOpt);
  return {
    missingAttached: state.slot !== null && state.attachedModelId === null,
    digestMismatch: pinStatus === 'digest_mismatch',
    incompatible: attachedOpt !== undefined && !attachedOpt.compatible,
    unpinned: pinStatus === 'unpinned',
  };
}

function hasRollbackPreview(state: HardpointTransitionState): boolean {
  return state.preview !== null && typeof state.preview.confirm_phrase === 'string' && state.preview.confirm_phrase.startsWith('rollback ');
}

function detectRollbackInProgress(state: HardpointTransitionState, explicit: boolean): boolean {
  return explicit || (state.phase === 'transitioning' && hasRollbackPreview(state));
}

function hasRecentFailure(state: HardpointTransitionState, metrics: ReceiptMetrics): boolean {
  return state.phase === 'failed' || metrics.lastReceiptFailed;
}

function hasRecentRollback(state: HardpointTransitionState, metrics: ReceiptMetrics): boolean {
  return state.phase === 'rolled_back' || metrics.lastReceiptAutoRolledBack;
}

function hasBrokenAttachedCore(attached: AttachedFlags): boolean {
  return attached.missingAttached || attached.digestMismatch || attached.incompatible;
}

function isUnhealthyContext(ctx: HealthContext): boolean {
  return ctx.options.slotUnhealthy || hasBrokenAttachedCore(ctx.attached) || ctx.metrics.flapping;
}

function hasDegradedFlag(ctx: HealthContext): boolean {
  return ctx.options.slotDegraded || ctx.attached.unpinned || ctx.state.lastError !== null;
}

function isDegradedContext(ctx: HealthContext): boolean {
  return hasDegradedFlag(ctx) || hasRecentFailure(ctx.state, ctx.metrics) || hasRecentRollback(ctx.state, ctx.metrics);
}

function hasCustomTransitionError(state: HardpointTransitionState): boolean {
  if (state.lastError === null) return false;
  return state.lastError.code !== 'transition_failed' && state.lastError.code !== 'auto_rolled_back';
}

function pushTransitionReasons(ctx: HealthContext, reasons: string[]): void {
  if (ctx.rollbackInProgress) reasons.push('rollback transition is currently in progress');
  else if (ctx.transitioning) reasons.push('model transition is currently in progress');
  if (ctx.metrics.flapping) {
    reasons.push(
      `repeated recent failures or rollback flapping (${ctx.metrics.recentFailureCount} failure(s), ${ctx.metrics.recentRollbackCount} auto-rollback(s) in last ${ctx.metrics.recentReceiptCount} receipt(s))`,
    );
  }
}

function pushAttachedReasons(ctx: HealthContext, reasons: string[]): void {
  if (ctx.options.slotUnhealthy) reasons.push('slot reported unhealthy by runtime health probe');
  if (ctx.attached.missingAttached) reasons.push('no model is currently attached to this slot');
  if (ctx.attached.digestMismatch) reasons.push('attached model failed digest pin verification');
}

function pushDegradedReasons(ctx: HealthContext, reasons: string[]): void {
  if (ctx.attached.incompatible) reasons.push('attached model is incompatible with the slot contract');
  if (ctx.options.slotDegraded) reasons.push('slot reported degraded health');
  if (hasRecentFailure(ctx.state, ctx.metrics)) reasons.push('most recent transition attempt failed');
}

function pushTrailingReasons(ctx: HealthContext, reasons: string[]): void {
  if (hasRecentRollback(ctx.state, ctx.metrics)) reasons.push('most recent transition rolled back to the prior model');
  if (ctx.attached.unpinned) reasons.push('attached model digest is unpinned');
  if (hasCustomTransitionError(ctx.state)) reasons.push(`last transition error: ${ctx.state.lastError!.message}`);
}

function collectReasons(ctx: HealthContext): readonly string[] {
  const reasons: string[] = [];
  pushTransitionReasons(ctx, reasons);
  pushAttachedReasons(ctx, reasons);
  pushDegradedReasons(ctx, reasons);
  pushTrailingReasons(ctx, reasons);
  return Object.freeze(reasons);
}

function classifySettledStatus(ctx: HealthContext): HardpointHealthStatus {
  if (isUnhealthyContext(ctx)) return 'unhealthy';
  return isDegradedContext(ctx) ? 'degraded' : 'healthy';
}

function classifyStatus(ctx: HealthContext): HardpointHealthStatus {
  if (ctx.rollbackInProgress) return 'rollback_in_progress';
  if (ctx.transitioning) return 'transitioning';
  return classifySettledStatus(ctx);
}

function isBrokenSlotForRollback(ctx: HealthContext): boolean {
  return ctx.options.slotUnhealthy || ctx.options.slotDegraded || hasBrokenAttachedCore(ctx.attached);
}

function isNonRetryableError(state: HardpointTransitionState): boolean {
  if (state.lastError === null) return false;
  return state.lastError.code === 'digest_mismatch' || state.lastError.code === 'incompatible_model';
}

function needsPostTransitionInspect(ctx: HealthContext): boolean {
  return hasRecentRollback(ctx.state, ctx.metrics) || ctx.attached.unpinned || ctx.state.lastError !== null;
}

function recommendFailedAction(ctx: HealthContext): HardpointAdvisorAction {
  if (hasRecentFailure(ctx.state, ctx.metrics)) return isNonRetryableError(ctx.state) ? 'inspect' : 'retry';
  return needsPostTransitionInspect(ctx) ? 'inspect' : 'stay';
}

function recommendIdleAction(ctx: HealthContext, rollbackAvailable: boolean): HardpointAdvisorAction {
  if (isBrokenSlotForRollback(ctx)) return rollbackAvailable ? 'rollback' : 'inspect';
  return recommendFailedAction(ctx);
}

function recommendAction(ctx: HealthContext, rollbackAvailable: boolean): HardpointAdvisorAction {
  if (ctx.rollbackInProgress || ctx.metrics.flapping) return 'inspect';
  if (ctx.transitioning) return 'stay';
  return recommendIdleAction(ctx, rollbackAvailable);
}

function buildInspectAdvice(slotLabel: string, rollbackInProgress: boolean, flapping: boolean): string {
  if (rollbackInProgress) return `Wait for ${slotLabel} rollback to finish and inspect logs before retrying.`;
  if (flapping) return `Stop switching ${slotLabel}; inspect flapping transition receipts and model logs.`;
  return `Inspect ${slotLabel} health, pin status, and recent receipts before switching.`;
}

function buildRollbackAdvice(slotLabel: string, rollbackTarget: string | null): string {
  return rollbackTarget !== null
    ? `Roll back ${slotLabel} to prior working model ${rollbackTarget}.`
    : `Roll back ${slotLabel} to its prior working model.`;
}

function buildStayAdvice(slotLabel: string, transitioning: boolean): string {
  return transitioning
    ? `Wait for the in-flight ${slotLabel} transition to finish.`
    : `${slotLabel} is healthy; stay on the current model.`;
}

function buildAdvice(
  slotLabel: string,
  action: HardpointAdvisorAction,
  ctx: HealthContext,
  rollbackTarget: string | null,
): string {
  if (action === 'stay') return buildStayAdvice(slotLabel, ctx.transitioning);
  if (action === 'retry') return `Single ${slotLabel} transition failed; retry after verifying candidate availability.`;
  if (action === 'rollback') return buildRollbackAdvice(slotLabel, rollbackTarget);
  return buildInspectAdvice(slotLabel, ctx.rollbackInProgress, ctx.metrics.flapping);
}

function resolveSlotLabel(slot: HardpointSlotKind | null): string {
  return slot !== null ? hardpointSlotLabel(slot) : 'Hardpoint';
}

function resolveRollbackTarget(state: HardpointTransitionState, rollbackInProgress: boolean): {
  rollbackAvailable: boolean;
  rollbackTargetModelId: string | null;
} {
  const rollbackAvailable = !rollbackInProgress && canRollbackHardpoint(state);
  return { rollbackAvailable, rollbackTargetModelId: rollbackAvailable ? state.priorWorkingModelId : null };
}

export function summarizeHardpointSlotHealth(
  state: HardpointTransitionState,
  receipts: readonly HardpointTransitionReceipt[] = [],
  options?: HardpointSlotHealthOptions,
): HardpointSlotHealthSummary {
  const normalized = normalizeOptions(options);
  const slotLabel = resolveSlotLabel(state.slot);
  const metrics = computeReceiptMetrics(state.slot, receipts, normalized.recentWindow, normalized.flapThreshold);
  const rollbackInProgress = detectRollbackInProgress(state, normalized.rollbackInProgress);
  const ctx: HealthContext = {
    state,
    metrics,
    attached: inspectAttached(state),
    options: normalized,
    rollbackInProgress,
    transitioning: !rollbackInProgress && state.phase === 'transitioning',
  };
  const { rollbackAvailable, rollbackTargetModelId } = resolveRollbackTarget(state, rollbackInProgress);
  const status = classifyStatus(ctx);
  const recommendedAction = recommendAction(ctx, rollbackAvailable);

  return Object.freeze({
    slot: state.slot,
    slotLabel,
    status,
    statusBadge: HEALTH_BADGES[status],
    recommendedAction,
    rollbackInProgress,
    flapping: metrics.flapping,
    recentReceiptCount: metrics.recentReceiptCount,
    recentFailureCount: metrics.recentFailureCount,
    recentRollbackCount: metrics.recentRollbackCount,
    consecutiveFailureCount: metrics.consecutiveFailureCount,
    rollbackAvailable,
    rollbackTargetModelId,
    attachedModelId: state.attachedModelId,
    reasons: collectReasons(ctx),
    advice: buildAdvice(slotLabel, recommendedAction, ctx, rollbackTargetModelId),
  });
}
