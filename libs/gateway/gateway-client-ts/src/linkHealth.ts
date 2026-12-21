import { isPlainObject, ownProp } from './textBoundary';

export const PATH_TIERS = ['lan', 'private', 'overlay', 'public', 'relay'] as const;
export type PathTier = (typeof PATH_TIERS)[number];

export type LinkRouteKind = 'loopback' | 'lan' | 'remote' | 'invalid';

export const LINK_HEALTH_STATES = [
  'unknown',
  'waking',
  'healthy',
  'one_way',
  'degraded',
  'severed',
] as const;
export type LinkHealthState = (typeof LINK_HEALTH_STATES)[number];

export const DEFAULT_WAKE_DRIFT_MS = 20_000;
export const DEFAULT_WAKE_POLL_GAP_MS = 45_000;
export const DEFAULT_WAKE_POLL_INTERVAL_MS = 5_000;

export const DEFAULT_BETTER_TICKS = 6;
export const DEFAULT_MIN_STAY_MS = 180_000;
export const DEFAULT_RTT_MARGIN_MS = 20;
export const DEFAULT_FLAKY_HOLD_INITIAL_MS = 30_000;
export const DEFAULT_FLAKY_HOLD_MAX_MS = 1_800_000;
export const DEFAULT_FLAKY_WINDOW_MS = 60_000;

export const DEFAULT_ONE_WAY_SWEEPS = 3;
export const DEFAULT_RECOVER_SWEEPS = 2;

const MAX_HOLD_ENTRIES = 64;
const MAX_RTT_MS = 0xffff_ffff;
const MAX_COOLDOWN_MS = 3_600_000;
const MAX_SHIFT = 30;

const TIER_RANK: Readonly<Record<PathTier, number>> = {
  lan: 0,
  private: 1,
  overlay: 2,
  public: 3,
  relay: 4,
};

export interface LinkTierDeadlines {
  readonly handshakeMs: number;
  readonly rxStaleMs: number;
}

const LAN_DEADLINES: LinkTierDeadlines = Object.freeze({ handshakeMs: 12_000, rxStaleMs: 60_000 });
const OVERLAY_DEADLINES: LinkTierDeadlines = Object.freeze({ handshakeMs: 30_000, rxStaleMs: 60_000 });
const RELAY_DEADLINES: LinkTierDeadlines = Object.freeze({ handshakeMs: 45_000, rxStaleMs: 90_000 });

export type WakeCause = 'clock_drift' | 'poll_gap';

export interface WakePolicy {
  readonly driftThresholdMs: number;
  readonly pollGapMs: number;
  readonly pollIntervalMs: number;
  readonly cooldownMs: number;
}

export type WakePolicyInput = Partial<WakePolicy>;

export interface WakeEdge {
  readonly sleptMs: number;
  readonly cause: WakeCause;
  readonly probeNow: true;
}

export interface WakeClock {
  wallMs(): number;
  monoMs(): number;
}

export interface PathSample {
  readonly index: number;
  readonly tier: PathTier;
  readonly reachable: boolean;
  readonly rttMs: number | null;
  readonly health?: LinkHealthState;
}

export interface PathHysteresisPolicy {
  readonly betterTicksRequired: number;
  readonly minStayMs: number;
  readonly rttMarginMs: number;
  readonly flakyHoldInitialMs: number;
  readonly flakyHoldMaxMs: number;
  readonly flakyWindowMs: number;
}

export type PathHysteresisPolicyInput = Partial<PathHysteresisPolicy>;

export type PathDecision =
  | { readonly kind: 'selected'; readonly to: number }
  | { readonly kind: 'stay'; readonly active: number }
  | { readonly kind: 'promoted'; readonly from: number; readonly to: number }
  | { readonly kind: 'failover'; readonly from: number; readonly to: number; readonly flakyHoldMs: number | null }
  | { readonly kind: 'none_available' };

export interface LinkPolicy {
  readonly oneWaySweeps: number;
  readonly recoverSweeps: number;
  readonly rxStaleOverrideMs: number | null;
  readonly failDeadlineOverrideMs: number | null;
}

export type LinkPolicyInput = Partial<LinkPolicy>;

export interface LinkSample {
  readonly nowMs: number;
  readonly tier: PathTier;
  readonly reachable: boolean;
  readonly txCount: number;
  readonly rxCount: number;
  readonly woke: boolean;
}

export interface LinkHealthTrackerState {
  readonly state: LinkHealthState | null;
  readonly sinceMs: number;
  readonly firstFailMs: number | null;
  readonly lastRxMs: number | null;
  readonly lastTxCount: number | null;
  readonly lastRxCount: number | null;
  readonly oneWayStreak: number;
  readonly recoverStreak: number;
}

export interface LinkVerdict {
  readonly state: LinkHealthState;
  readonly probeNow: boolean;
  readonly incident: boolean;
  readonly oneWayStreak: number;
}

export interface LinkTrackerOptions {
  readonly initialWallMs?: number;
  readonly initialMonoMs?: number;
  readonly initialTier?: PathTier;
  readonly wakePolicy?: WakePolicyInput;
  readonly pathPolicy?: PathHysteresisPolicyInput;
  readonly linkPolicy?: LinkPolicyInput;
}

export interface LinkTrackerTickInput {
  readonly nowMs: number;
  readonly tier?: PathTier;
  readonly reachable: boolean;
  readonly txCount: number;
  readonly rxCount: number;
  readonly woke?: boolean;
  readonly wallMs?: number;
  readonly monoMs?: number;
  readonly probeRttMs?: number | null;
  readonly paths?: readonly PathSample[];
}

export interface LinkHealthSnapshot {
  readonly state: LinkHealthState;
  readonly tier: PathTier;
  readonly deadlines: LinkTierDeadlines;
  readonly activePathIndex: number | null;
  readonly probeNow: boolean;
  readonly incident: boolean;
  readonly waking: boolean;
  readonly oneWayStreak: number;
  readonly recoverStreak: number;
  readonly sinceMs: number;
  readonly lastRxMs: number | null;
  readonly lastProbeRttMs: number | null;
  readonly consecutiveProbeFailures: number;
  readonly tierSwitchCount: number;
}

export interface LinkTrackerTickResult {
  readonly snapshot: LinkHealthSnapshot;
  readonly verdict: LinkVerdict;
  readonly wakeEdge: WakeEdge | null;
  readonly pathDecision: PathDecision | null;
}

export const INITIAL_LINK_HEALTH_TRACKER: LinkHealthTrackerState = Object.freeze({
  state: null,
  sinceMs: 0,
  firstFailMs: null,
  lastRxMs: null,
  lastTxCount: null,
  lastRxCount: null,
  oneWayStreak: 0,
  recoverStreak: 0,
});

function ownField(obj: object | null, key: string): unknown {
  return obj === null ? undefined : ownProp(obj, key);
}

function isValidNonNegNumber(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0;
}

function sanitizeNonNegInt(value: unknown, fallback: number, max = Number.MAX_SAFE_INTEGER): number {
  if (!isValidNonNegNumber(value)) return fallback;
  const floored = Math.floor(value);
  return floored > max ? max : floored;
}

function sanitizeOptionalNonNegInt(value: unknown, max = Number.MAX_SAFE_INTEGER): number | null {
  if (!isValidNonNegNumber(value)) return null;
  const floored = Math.floor(value);
  return floored > max ? max : floored;
}

function saturatingSub(a: number, b: number): number {
  return a > b ? a - b : 0;
}

function saturatingAdd(a: number, b: number): number {
  const sum = a + b;
  return sum > Number.MAX_SAFE_INTEGER || !Number.isFinite(sum) ? Number.MAX_SAFE_INTEGER : sum;
}

function normalizePathTier(tier: unknown, fallback: PathTier = 'lan'): PathTier {
  return PATH_TIERS.find((candidate) => candidate === tier) ?? fallback;
}

function normalizeHealthState(health: unknown, reachable: boolean): LinkHealthState {
  const known = LINK_HEALTH_STATES.find((candidate) => candidate === health);
  return known ?? (reachable ? 'healthy' : 'severed');
}

export function pathTierRank(tier: PathTier): number {
  return TIER_RANK[normalizePathTier(tier, 'relay')];
}

export function isDirectPathTier(tier: PathTier): boolean {
  return normalizePathTier(tier, 'relay') !== 'relay';
}

export function pathTierFromRouteKind(kind: LinkRouteKind, relayed: boolean): PathTier {
  if (relayed) return 'relay';
  if (kind === 'loopback') return 'lan';
  return kind === 'lan' ? 'private' : 'public';
}

export function linkTierDeadlines(tier: PathTier): LinkTierDeadlines {
  const normalized = normalizePathTier(tier, 'public');
  if (normalized === 'lan' || normalized === 'private') return LAN_DEADLINES;
  return normalized === 'relay' ? RELAY_DEADLINES : OVERLAY_DEADLINES;
}

export function defaultWakePolicy(overrides?: WakePolicyInput): WakePolicy {
  const src = isPlainObject(overrides) ? overrides : null;
  return Object.freeze({
    driftThresholdMs: sanitizeNonNegInt(ownField(src, 'driftThresholdMs'), DEFAULT_WAKE_DRIFT_MS),
    pollGapMs: sanitizeNonNegInt(ownField(src, 'pollGapMs'), DEFAULT_WAKE_POLL_GAP_MS),
    pollIntervalMs: sanitizeNonNegInt(ownField(src, 'pollIntervalMs'), DEFAULT_WAKE_POLL_INTERVAL_MS),
    cooldownMs: sanitizeNonNegInt(ownField(src, 'cooldownMs'), 0, MAX_COOLDOWN_MS),
  });
}

export function createBrowserWakeClock(): WakeClock {
  return {
    wallMs(): number {
      return sanitizeNonNegInt(Date.now(), 0);
    },
    monoMs(): number {
      const perf = typeof globalThis.performance?.now === 'function' ? globalThis.performance.now() : Date.now();
      return sanitizeNonNegInt(perf, 0);
    },
  };
}

export class WakeDetector {
  private readonly _policy: WakePolicy;
  private _wallMs: number;
  private _monoMs: number;
  private _waking = false;
  private _lastWakeMonoMs: number | null = null;

  constructor(wallMs: number, monoMs: number, policy?: WakePolicyInput) {
    this._policy = defaultWakePolicy(policy);
    this._wallMs = sanitizeNonNegInt(wallMs, 0);
    this._monoMs = sanitizeNonNegInt(monoMs, 0);
  }

  static withClock(clock: WakeClock, policy?: WakePolicyInput): WakeDetector {
    return new WakeDetector(clock.wallMs(), clock.monoMs(), policy);
  }

  get policy(): WakePolicy {
    return this._policy;
  }

  get enabled(): boolean {
    return this._policy.driftThresholdMs > 0 || this._policy.pollGapMs > 0;
  }

  get waking(): boolean {
    return this._waking;
  }

  clearWaking(): void {
    this._waking = false;
  }

  private inCooldown(nextMono: number): boolean {
    if (this._lastWakeMonoMs === null || this._policy.cooldownMs === 0) return false;
    // Backwards monotonic jump resets cooldown anchor instead of suppressing wake detection indefinitely.
    if (nextMono < this._lastWakeMonoMs) {
      this._lastWakeMonoMs = null;
      return false;
    }
    return nextMono - this._lastWakeMonoMs < this._policy.cooldownMs;
  }

  private recordWake(nextMono: number, sleptMs: number, cause: WakeCause): WakeEdge {
    this._waking = true;
    this._lastWakeMonoMs = nextMono;
    return Object.freeze({ sleptMs, cause, probeNow: true });
  }

  private isDriftWake(drift: number): boolean {
    return this._policy.driftThresholdMs > 0 && drift > this._policy.driftThresholdMs;
  }

  private isPollGapWake(monoDelta: number, allowPollGap: boolean): boolean {
    return allowPollGap && this._policy.pollGapMs > 0 && monoDelta > this._policy.pollGapMs;
  }

  private classifyWake(nextMono: number, drift: number, monoDelta: number, allowPollGap: boolean): WakeEdge | null {
    if (this.isDriftWake(drift)) return this.recordWake(nextMono, drift, 'clock_drift');
    if (this.isPollGapWake(monoDelta, allowPollGap)) return this.recordWake(nextMono, monoDelta, 'poll_gap');
    return null;
  }

  private evaluateSample(wallMs: number, monoMs: number, allowPollGap: boolean): WakeEdge | null {
    if (!isValidNonNegNumber(wallMs) || !isValidNonNegNumber(monoMs)) return null;
    const nextWall = sanitizeNonNegInt(wallMs, this._wallMs);
    const nextMono = sanitizeNonNegInt(monoMs, this._monoMs);
    const wallDelta = saturatingSub(nextWall, this._wallMs);
    const monoDelta = saturatingSub(nextMono, this._monoMs);
    this._wallMs = nextWall;
    this._monoMs = nextMono;
    if (this.inCooldown(nextMono)) return null;
    return this.classifyWake(nextMono, saturatingSub(wallDelta, monoDelta), monoDelta, allowPollGap);
  }

  observe(wallMs: number, monoMs: number): WakeEdge | null {
    return this.evaluateSample(wallMs, monoMs, true);
  }

  resync(wallMs: number, monoMs: number): WakeEdge | null {
    return this.evaluateSample(wallMs, monoMs, false);
  }

  poll(clock: WakeClock): WakeEdge | null {
    return this.observe(clock.wallMs(), clock.monoMs());
  }

  resyncClock(clock: WakeClock): WakeEdge | null {
    return this.resync(clock.wallMs(), clock.monoMs());
  }

  observeAndReset(wallMs: number, monoMs: number, resetBackoff: () => void): WakeEdge | null {
    const edge = this.observe(wallMs, monoMs);
    if (edge !== null) resetBackoff();
    return edge;
  }
}

export function defaultPathHysteresisPolicy(overrides?: PathHysteresisPolicyInput): PathHysteresisPolicy {
  const src = isPlainObject(overrides) ? overrides : null;
  return Object.freeze({
    betterTicksRequired: sanitizeNonNegInt(ownField(src, 'betterTicksRequired'), DEFAULT_BETTER_TICKS),
    minStayMs: sanitizeNonNegInt(ownField(src, 'minStayMs'), DEFAULT_MIN_STAY_MS),
    rttMarginMs: sanitizeNonNegInt(ownField(src, 'rttMarginMs'), DEFAULT_RTT_MARGIN_MS, MAX_RTT_MS),
    flakyHoldInitialMs: sanitizeNonNegInt(ownField(src, 'flakyHoldInitialMs'), DEFAULT_FLAKY_HOLD_INITIAL_MS),
    flakyHoldMaxMs: sanitizeNonNegInt(ownField(src, 'flakyHoldMaxMs'), DEFAULT_FLAKY_HOLD_MAX_MS),
    flakyWindowMs: sanitizeNonNegInt(ownField(src, 'flakyWindowMs'), DEFAULT_FLAKY_WINDOW_MS),
  });
}

interface NormalizedPathSample {
  readonly index: number;
  readonly tier: PathTier;
  readonly usable: boolean;
  readonly degraded: boolean;
  readonly rttMs: number | null;
  readonly health: LinkHealthState;
}

interface FlakyHold {
  strikes: number;
  heldUntilMs: number;
}

function isUsableHealth(reachable: boolean, health: LinkHealthState): boolean {
  return reachable && health !== 'one_way' && health !== 'severed';
}

function isNonNegSafeIndex(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
}

function normalizePathSample(sample: unknown): NormalizedPathSample | null {
  if (!isPlainObject(sample)) return null;
  const index = ownProp(sample, 'index');
  if (!isNonNegSafeIndex(index)) return null;
  const reachable = Boolean(ownProp(sample, 'reachable'));
  const health = normalizeHealthState(ownProp(sample, 'health'), reachable);
  return {
    index,
    tier: normalizePathTier(ownProp(sample, 'tier'), 'relay'),
    usable: isUsableHealth(reachable, health),
    degraded: health === 'degraded',
    rttMs: sanitizeOptionalNonNegInt(ownProp(sample, 'rttMs'), MAX_RTT_MS),
    health,
  };
}

function pushSampleAt(samples: readonly PathSample[], index: number, out: NormalizedPathSample[]): void {
  if (!Object.hasOwn(samples, index)) return;
  const item = normalizePathSample(samples[index]);
  if (item !== null) out.push(item);
}

function normalizePathSamples(samples: readonly PathSample[]): NormalizedPathSample[] {
  if (!Array.isArray(samples)) return [];
  const normalized: NormalizedPathSample[] = [];
  for (let i = 0; i < samples.length; i += 1) pushSampleAt(samples, i, normalized);
  return normalized;
}

function compareRttAndIndex(a: NormalizedPathSample, b: NormalizedPathSample): number {
  const rttDiff = (a.rttMs ?? MAX_RTT_MS) - (b.rttMs ?? MAX_RTT_MS);
  return rttDiff !== 0 ? rttDiff : a.index - b.index;
}

function compareCandidates(a: NormalizedPathSample, b: NormalizedPathSample): number {
  const rankDiff = pathTierRank(a.tier) - pathTierRank(b.tier);
  if (rankDiff !== 0) return rankDiff;
  if (a.degraded !== b.degraded) return a.degraded ? 1 : -1;
  return compareRttAndIndex(a, b);
}

function pickBestSample(items: readonly NormalizedPathSample[]): NormalizedPathSample | null {
  let best: NormalizedPathSample | null = null;
  for (const item of items) {
    if (best === null || compareCandidates(item, best) < 0) best = item;
  }
  return best;
}

function compareRttPromotion(candidateRtt: number | null, currentRtt: number | null, marginMs: number): boolean {
  if (candidateRtt === null) return false;
  if (currentRtt === null) return true;
  return saturatingAdd(candidateRtt, marginMs) <= currentRtt;
}

function computeFlakyHoldMs(baseMs: number, capMs: number, strikes: number): number {
  const shift = Math.min(Math.max(0, strikes - 1), MAX_SHIFT);
  const doubled = baseMs * 2 ** shift;
  const bounded = Number.isFinite(doubled) ? Math.min(doubled, capMs) : capMs;
  return Math.max(bounded, Math.min(baseMs, capMs));
}

export class PathSelector {
  private readonly _policy: PathHysteresisPolicy;
  private _active: { index: number; tier: PathTier; health: LinkHealthState } | null = null;
  private _activeSinceMs = 0;
  private _pendingCandidate: number | null = null;
  private _betterTicks = 0;
  private readonly _holds = new Map<number, FlakyHold>();
  private _wakingGrace = false;

  constructor(policy?: PathHysteresisPolicyInput) {
    this._policy = defaultPathHysteresisPolicy(policy);
  }

  get active(): number | null {
    return this._active?.index ?? null;
  }

  get activeTier(): PathTier | null {
    return this._active?.tier ?? null;
  }

  get activeDeadlines(): LinkTierDeadlines | null {
    return this._active ? linkTierDeadlines(this._active.tier) : null;
  }

  get activeHealth(): LinkHealthState | null {
    return this._active?.health ?? null;
  }

  flakyStrikes(index: number): number {
    return this._holds.get(index)?.strikes ?? 0;
  }

  holdRemainingMs(index: number, nowMs: number): number | null {
    if (!isValidNonNegNumber(nowMs)) return null;
    const hold = this._holds.get(index);
    if (hold === undefined) return null;
    const rem = saturatingSub(hold.heldUntilMs, sanitizeNonNegInt(nowMs, 0));
    return rem > 0 ? Math.min(rem, this._policy.flakyHoldMaxMs) : null;
  }

  onWake(): void {
    this._pendingCandidate = null;
    this._betterTicks = 0;
    this._wakingGrace = true;
  }

  clearWakeGrace(): void {
    this._wakingGrace = false;
  }

  private clampHoldsForBackwardsJump(safeNow: number): void {
    const cap = this._policy.flakyHoldMaxMs;
    for (const [key, hold] of this._holds.entries()) {
      if (hold.heldUntilMs > saturatingAdd(safeNow, cap)) {
        hold.heldUntilMs = saturatingAdd(safeNow, cap);
      }
      if (safeNow >= hold.heldUntilMs) this._holds.delete(key);
    }
  }

  private isHeld(index: number, nowMs: number): boolean {
    const hold = this._holds.get(index);
    return hold !== undefined && nowMs < hold.heldUntilMs;
  }

  private pruneExpiredHolds(nowMs: number): boolean {
    for (const [key, hold] of this._holds.entries()) {
      if (nowMs >= hold.heldUntilMs) this._holds.delete(key);
    }
    return this._holds.size < MAX_HOLD_ENTRIES;
  }

  private hasHoldCapacity(index: number, nowMs: number): boolean {
    if (this._holds.has(index) || this._holds.size < MAX_HOLD_ENTRIES) return true;
    return this.pruneExpiredHolds(nowMs);
  }

  private canRecordFlaky(index: number, nowMs: number): boolean {
    return this._policy.flakyHoldInitialMs > 0 && this._policy.flakyHoldMaxMs > 0 && this.hasHoldCapacity(index, nowMs);
  }

  private recordFlaky(index: number, nowMs: number): number | null {
    if (!this.canRecordFlaky(index, nowMs)) return null;
    const entry = this._holds.get(index) ?? { strikes: 0, heldUntilMs: nowMs };
    entry.strikes = saturatingAdd(entry.strikes, 1);
    const holdMs = computeFlakyHoldMs(this._policy.flakyHoldInitialMs, this._policy.flakyHoldMaxMs, entry.strikes);
    entry.heldUntilMs = saturatingAdd(nowMs, holdMs);
    this._holds.set(index, entry);
    return holdMs;
  }

  private strictlyBetterSameTier(candidate: NormalizedPathSample, current: NormalizedPathSample): boolean {
    if (current.degraded !== candidate.degraded) return current.degraded;
    return compareRttPromotion(candidate.rttMs, current.rttMs, this._policy.rttMarginMs);
  }

  private strictlyBetter(candidate: NormalizedPathSample, current: NormalizedPathSample): boolean {
    if (candidate.index === current.index || !candidate.usable) return false;
    if (candidate.tier !== current.tier) return pathTierRank(candidate.tier) < pathTierRank(current.tier);
    return this.strictlyBetterSameTier(candidate, current);
  }

  private bestReachable(samples: readonly NormalizedPathSample[], nowMs: number): NormalizedPathSample | null {
    const unheld = samples.filter((s) => s.usable && !this.isHeld(s.index, nowMs));
    return pickBestSample(unheld) ?? pickBestSample(samples.filter((s) => s.usable));
  }

  private setActive(sample: NormalizedPathSample, nowMs: number): void {
    this._active = { index: sample.index, tier: sample.tier, health: sample.health };
    this._activeSinceMs = nowMs;
    this._pendingCandidate = null;
    this._betterTicks = 0;
  }

  private handleInitialSelect(samples: readonly NormalizedPathSample[], nowMs: number): PathDecision {
    const best = this.bestReachable(samples, nowMs);
    if (!best) return Object.freeze({ kind: 'none_available' });
    this.setActive(best, nowMs);
    return Object.freeze({ kind: 'selected', to: best.index });
  }

  private maybeFlakyHold(activeIndex: number, activeTier: PathTier, nowMs: number, waking: boolean): number | null {
    if (waking || !isDirectPathTier(activeTier)) return null;
    const stayMs = saturatingSub(nowMs, this._activeSinceMs);
    return stayMs < this._policy.flakyWindowMs ? this.recordFlaky(activeIndex, nowMs) : null;
  }

  private handleFailover(
    activeIndex: number,
    activeTier: PathTier,
    samples: readonly NormalizedPathSample[],
    nowMs: number,
    waking: boolean,
  ): PathDecision {
    const flakyHoldMs = this.maybeFlakyHold(activeIndex, activeTier, nowMs, waking);
    this._pendingCandidate = null;
    this._betterTicks = 0;
    const best = this.bestReachable(samples, nowMs);
    if (!best) {
      this._active = null;
      return Object.freeze({ kind: 'none_available' });
    }
    this.setActive(best, nowMs);
    return Object.freeze({ kind: 'failover', from: activeIndex, to: best.index, flakyHoldMs });
  }

  private maybeClearFlakyHold(current: NormalizedPathSample, stayMs: number): void {
    if (isDirectPathTier(current.tier) && stayMs >= this._policy.flakyWindowMs && !current.degraded) {
      this._holds.delete(current.index);
    }
  }

  private advancePendingCandidate(candidateIndex: number): number {
    if (this._pendingCandidate === candidateIndex) {
      this._betterTicks = saturatingAdd(this._betterTicks, 1);
    } else {
      this._pendingCandidate = candidateIndex;
      this._betterTicks = 1;
    }
    return this._betterTicks;
  }

  private evaluatePromotion(
    current: NormalizedPathSample,
    normalized: readonly NormalizedPathSample[],
    safeNow: number,
    stayMs: number,
  ): PathDecision {
    const candidate = pickBestSample(
      normalized.filter((s) => s.usable && !this.isHeld(s.index, safeNow) && this.strictlyBetter(s, current)),
    );
    if (!candidate) {
      this._pendingCandidate = null;
      this._betterTicks = 0;
      return Object.freeze({ kind: 'stay', active: current.index });
    }
    const ticks = this.advancePendingCandidate(candidate.index);
    if (stayMs >= this._policy.minStayMs && ticks >= Math.max(1, this._policy.betterTicksRequired)) {
      this.setActive(candidate, safeNow);
      return Object.freeze({ kind: 'promoted', from: current.index, to: candidate.index });
    }
    return Object.freeze({ kind: 'stay', active: current.index });
  }

  private stayOrNone(): PathDecision {
    return this._active
      ? Object.freeze({ kind: 'stay', active: this._active.index })
      : Object.freeze({ kind: 'none_available' });
  }

  private tickWithActive(
    active: { index: number; tier: PathTier },
    normalized: readonly NormalizedPathSample[],
    safeNow: number,
    waking: boolean,
  ): PathDecision {
    if (safeNow < this._activeSinceMs) {
      this._activeSinceMs = safeNow;
      this.clampHoldsForBackwardsJump(safeNow);
    }
    const current = normalized.find((s) => s.index === active.index && s.usable) ?? null;
    if (!current) return this.handleFailover(active.index, active.tier, normalized, safeNow, waking);
    this._active = { index: current.index, tier: current.tier, health: current.health };
    const stayMs = saturatingSub(safeNow, this._activeSinceMs);
    this.maybeClearFlakyHold(current, stayMs);
    return this.evaluatePromotion(current, normalized, safeNow, stayMs);
  }

  tick(samples: readonly PathSample[], nowMs: number): PathDecision {
    if (!isValidNonNegNumber(nowMs)) return this.stayOrNone();
    const safeNow = sanitizeNonNegInt(nowMs, 0);
    const normalized = normalizePathSamples(samples);
    const waking = this._wakingGrace;
    this._wakingGrace = false;
    if (!this._active) return this.handleInitialSelect(normalized, safeNow);
    return this.tickWithActive(this._active, normalized, safeNow, waking);
  }
}

function sanitizeNullableOverride(obj: object | null, key: string): number | null {
  const raw = ownField(obj, key);
  return raw === null || raw === undefined ? null : sanitizeOptionalNonNegInt(raw);
}

export function defaultLinkPolicy(overrides?: LinkPolicyInput): LinkPolicy {
  const src = isPlainObject(overrides) ? overrides : null;
  return Object.freeze({
    oneWaySweeps: sanitizeNonNegInt(ownField(src, 'oneWaySweeps'), DEFAULT_ONE_WAY_SWEEPS),
    recoverSweeps: sanitizeNonNegInt(ownField(src, 'recoverSweeps'), DEFAULT_RECOVER_SWEEPS),
    rxStaleOverrideMs: sanitizeNullableOverride(src, 'rxStaleOverrideMs'),
    failDeadlineOverrideMs: sanitizeNullableOverride(src, 'failDeadlineOverrideMs'),
  });
}

function finalizeTick(
  prevState: LinkHealthState | null,
  prevSinceMs: number,
  nowMs: number,
  to: LinkHealthState,
  fields: Omit<LinkHealthTrackerState, 'state' | 'sinceMs'>,
  probeNow: boolean,
  incident: boolean,
): { readonly tracker: LinkHealthTrackerState; readonly verdict: LinkVerdict } {
  const tracker: LinkHealthTrackerState = Object.freeze({
    ...fields,
    state: to,
    sinceMs: prevState !== to ? nowMs : prevSinceMs,
  });
  const verdict: LinkVerdict = Object.freeze({
    state: to,
    probeNow,
    incident,
    oneWayStreak: fields.oneWayStreak,
  });
  return Object.freeze({ tracker, verdict });
}

function isIncidentState(state: LinkHealthState | null): boolean {
  return state === 'severed' || state === 'one_way';
}

function isStickyIdleState(state: LinkHealthState | null): state is LinkHealthState {
  return state === 'one_way' || state === 'severed' || state === 'degraded' || state === 'healthy';
}

function tickWoke(
  tracker: LinkHealthTrackerState,
  nowMs: number,
  reachable: boolean,
  txCount: number,
  rxCount: number,
): { readonly tracker: LinkHealthTrackerState; readonly verdict: LinkVerdict } {
  const to: LinkHealthState = reachable ? 'unknown' : 'waking';
  return finalizeTick(
    tracker.state,
    tracker.sinceMs,
    nowMs,
    to,
    { firstFailMs: null, lastRxMs: nowMs, lastTxCount: txCount, lastRxCount: rxCount, oneWayStreak: 0, recoverStreak: 0 },
    true,
    false,
  );
}

function advanceDegradedFailure(
  tracker: LinkHealthTrackerState,
  nowMs: number,
  failDeadlineMs: number,
): { to: LinkHealthState; firstFailMs: number } {
  const firstFailMs = tracker.firstFailMs ?? nowMs;
  return { to: saturatingSub(nowMs, firstFailMs) >= failDeadlineMs ? 'severed' : 'degraded', firstFailMs };
}

function nextUnreachableState(
  tracker: LinkHealthTrackerState,
  nowMs: number,
  failDeadlineMs: number,
): { to: LinkHealthState; firstFailMs: number | null } {
  if (tracker.state === 'severed') return { to: 'severed', firstFailMs: tracker.firstFailMs };
  if (tracker.state === 'degraded') return advanceDegradedFailure(tracker, nowMs, failDeadlineMs);
  return { to: failDeadlineMs === 0 ? 'severed' : 'degraded', firstFailMs: nowMs };
}

function tickUnreachable(
  tracker: LinkHealthTrackerState,
  nowMs: number,
  txCount: number,
  rxCount: number,
  failDeadlineMs: number,
): { readonly tracker: LinkHealthTrackerState; readonly verdict: LinkVerdict } {
  const { to, firstFailMs } = nextUnreachableState(tracker, nowMs, failDeadlineMs);
  return finalizeTick(
    tracker.state,
    tracker.sinceMs,
    nowMs,
    to,
    { firstFailMs, lastRxMs: tracker.lastRxMs, lastTxCount: txCount, lastRxCount: rxCount, oneWayStreak: 0, recoverStreak: 0 },
    false,
    to === 'severed',
  );
}

function tickCounterReset(
  tracker: LinkHealthTrackerState,
  nowMs: number,
  txCount: number,
  rxCount: number,
): { readonly tracker: LinkHealthTrackerState; readonly verdict: LinkVerdict } {
  const lastRxMs = rxCount > 0 || tracker.lastRxMs === null ? nowMs : tracker.lastRxMs;
  const to: LinkHealthState = isIncidentState(tracker.state) ? tracker.state! : 'unknown';
  return finalizeTick(
    tracker.state,
    tracker.sinceMs,
    nowMs,
    to,
    { firstFailMs: null, lastRxMs, lastTxCount: txCount, lastRxCount: rxCount, oneWayStreak: 0, recoverStreak: tracker.recoverStreak },
    true,
    isIncidentState(to),
  );
}

interface MonotonicOutcome {
  readonly to: LinkHealthState;
  readonly lastRxMs: number;
  readonly oneWayStreak: number;
  readonly recoverStreak: number;
  readonly probeNow: boolean;
}

function evaluateRxAdvanced(
  tracker: LinkHealthTrackerState,
  nowMs: number,
  recoverReq: number,
): MonotonicOutcome {
  const recoverStreak = saturatingAdd(tracker.recoverStreak, 1);
  const stillIncident = isIncidentState(tracker.state) && recoverStreak < recoverReq;
  return {
    to: stillIncident ? tracker.state! : 'healthy',
    lastRxMs: nowMs,
    oneWayStreak: 0,
    recoverStreak,
    probeNow: false,
  };
}

function evaluateTxOnlyAdvanced(
  tracker: LinkHealthTrackerState,
  nowMs: number,
  lastRxMs: number,
  rxStaleMs: number,
  oneWayReq: number,
): MonotonicOutcome {
  const oneWayStreak = saturatingAdd(tracker.oneWayStreak, 1);
  const tripped = oneWayStreak >= oneWayReq || saturatingSub(nowMs, lastRxMs) >= rxStaleMs;
  return {
    to: tripped ? 'one_way' : (tracker.state ?? 'unknown'),
    lastRxMs,
    oneWayStreak,
    recoverStreak: 0,
    probeNow: tripped,
  };
}

function evaluateIdleMonotonic(
  tracker: LinkHealthTrackerState,
  nowMs: number,
  rxCount: number,
  lastRxMs: number,
  rxStaleMs: number,
): MonotonicOutcome {
  const probeNow = tracker.lastTxCount !== null && saturatingSub(nowMs, lastRxMs) >= rxStaleMs;
  const to: LinkHealthState = isStickyIdleState(tracker.state) ? tracker.state : (rxCount > 0 ? 'healthy' : 'unknown');
  return { to, lastRxMs, oneWayStreak: tracker.oneWayStreak, recoverStreak: tracker.recoverStreak, probeNow };
}

function counterAdvanced(current: number, previous: number | null): boolean {
  return current > (previous ?? current);
}

function selectMonotonicOutcome(
  tracker: LinkHealthTrackerState,
  nowMs: number,
  txCount: number,
  rxCount: number,
  rxStaleMs: number,
  oneWayReq: number,
  recoverReq: number,
): MonotonicOutcome {
  const lastRxMs = tracker.lastRxMs ?? nowMs;
  if (counterAdvanced(rxCount, tracker.lastRxCount)) return evaluateRxAdvanced(tracker, nowMs, recoverReq);
  if (counterAdvanced(txCount, tracker.lastTxCount)) return evaluateTxOnlyAdvanced(tracker, nowMs, lastRxMs, rxStaleMs, oneWayReq);
  return evaluateIdleMonotonic(tracker, nowMs, rxCount, lastRxMs, rxStaleMs);
}

function tickMonotonic(
  tracker: LinkHealthTrackerState,
  nowMs: number,
  txCount: number,
  rxCount: number,
  rxStaleMs: number,
  oneWayReq: number,
  recoverReq: number,
): { readonly tracker: LinkHealthTrackerState; readonly verdict: LinkVerdict } {
  const out = selectMonotonicOutcome(tracker, nowMs, txCount, rxCount, rxStaleMs, oneWayReq, recoverReq);
  return finalizeTick(
    tracker.state,
    tracker.sinceMs,
    nowMs,
    out.to,
    {
      firstFailMs: null,
      lastRxMs: out.lastRxMs,
      lastTxCount: txCount,
      lastRxCount: rxCount,
      oneWayStreak: out.oneWayStreak,
      recoverStreak: out.recoverStreak,
    },
    out.probeNow,
    isIncidentState(out.to),
  );
}

function isCounterReset(tracker: LinkHealthTrackerState, txCount: number, rxCount: number): boolean {
  const txReset = tracker.lastTxCount !== null && txCount < tracker.lastTxCount;
  const rxReset = tracker.lastRxCount !== null && rxCount < tracker.lastRxCount;
  return txReset || rxReset;
}

function extractLinkSample(
  tracker: LinkHealthTrackerState,
  sample: LinkSample,
): { nowMs: number; tier: PathTier; reachable: boolean; txCount: number; rxCount: number; woke: boolean } {
  const src = isPlainObject(sample) ? sample : null;
  return {
    nowMs: sanitizeNonNegInt(ownField(src, 'nowMs'), tracker.sinceMs),
    tier: normalizePathTier(ownField(src, 'tier'), 'public'),
    reachable: Boolean(ownField(src, 'reachable')),
    txCount: sanitizeNonNegInt(ownField(src, 'txCount'), tracker.lastTxCount ?? 0),
    rxCount: sanitizeNonNegInt(ownField(src, 'rxCount'), tracker.lastRxCount ?? 0),
    woke: Boolean(ownField(src, 'woke')),
  };
}

function tickReachableSample(
  tracker: LinkHealthTrackerState,
  s: { nowMs: number; txCount: number; rxCount: number },
  rxStaleMs: number,
  policy: LinkPolicy,
): { readonly tracker: LinkHealthTrackerState; readonly verdict: LinkVerdict } {
  if (isCounterReset(tracker, s.txCount, s.rxCount)) return tickCounterReset(tracker, s.nowMs, s.txCount, s.rxCount);
  return tickMonotonic(tracker, s.nowMs, s.txCount, s.rxCount, rxStaleMs, Math.max(1, policy.oneWaySweeps), Math.max(1, policy.recoverSweeps));
}

function tickNonWakeSample(
  tracker: LinkHealthTrackerState,
  s: { nowMs: number; reachable: boolean; txCount: number; rxCount: number },
  deadlines: LinkTierDeadlines,
  policy: LinkPolicy,
): { readonly tracker: LinkHealthTrackerState; readonly verdict: LinkVerdict } {
  if (!s.reachable) {
    return tickUnreachable(tracker, s.nowMs, s.txCount, s.rxCount, policy.failDeadlineOverrideMs ?? deadlines.handshakeMs);
  }
  return tickReachableSample(tracker, s, policy.rxStaleOverrideMs ?? deadlines.rxStaleMs, policy);
}

export function linkTick(
  tracker: LinkHealthTrackerState,
  sample: LinkSample,
  policyInput?: LinkPolicyInput,
): { readonly tracker: LinkHealthTrackerState; readonly verdict: LinkVerdict } {
  const policy = defaultLinkPolicy(policyInput);
  const s = extractLinkSample(tracker, sample);
  if (s.woke) return tickWoke(tracker, s.nowMs, s.reachable, s.txCount, s.rxCount);
  return tickNonWakeSample(tracker, s, linkTierDeadlines(s.tier), policy);
}

function optionalPlainObject(obj: object | null, key: string): object | undefined {
  const value = ownField(obj, key);
  return isPlainObject(value) ? value : undefined;
}

function extractTrackerOptions(options?: LinkTrackerOptions): {
  initialWallMs: number;
  initialMonoMs: number;
  initialTier: PathTier;
  wakePolicy: WakePolicyInput | undefined;
  pathPolicy: PathHysteresisPolicyInput | undefined;
  linkPolicy: LinkPolicyInput | undefined;
} {
  const src = isPlainObject(options) ? options : null;
  return {
    initialWallMs: sanitizeNonNegInt(ownField(src, 'initialWallMs'), 0),
    initialMonoMs: sanitizeNonNegInt(ownField(src, 'initialMonoMs'), 0),
    initialTier: normalizePathTier(ownField(src, 'initialTier'), 'lan'),
    wakePolicy: optionalPlainObject(src, 'wakePolicy'),
    pathPolicy: optionalPlainObject(src, 'pathPolicy'),
    linkPolicy: optionalPlainObject(src, 'linkPolicy'),
  };
}

export class LinkTracker {
  private readonly _wake: WakeDetector;
  private readonly _paths: PathSelector;
  private readonly _linkPolicy: LinkPolicy;
  private _health: LinkHealthTrackerState = INITIAL_LINK_HEALTH_TRACKER;
  private _lastVerdict: LinkVerdict = Object.freeze({
    state: 'unknown',
    probeNow: false,
    incident: false,
    oneWayStreak: 0,
  });
  private _tier: PathTier;
  private _pendingWake = false;
  private _hasTicked = false;
  private _lastProbeRttMs: number | null = null;
  private _consecutiveProbeFailures = 0;
  private _tierSwitchCount = 0;

  constructor(options?: LinkTrackerOptions) {
    const opts = extractTrackerOptions(options);
    this._wake = new WakeDetector(opts.initialWallMs, opts.initialMonoMs, opts.wakePolicy);
    this._paths = new PathSelector(opts.pathPolicy);
    this._linkPolicy = defaultLinkPolicy(opts.linkPolicy);
    this._tier = opts.initialTier;
  }

  get wakeDetector(): WakeDetector {
    return this._wake;
  }

  get pathSelector(): PathSelector {
    return this._paths;
  }

  private applyWakeEdge(edge: WakeEdge | null): WakeEdge | null {
    if (edge !== null) {
      this._paths.onWake();
      this._pendingWake = true;
    }
    return edge;
  }

  observeWake(wallMs: number, monoMs: number): WakeEdge | null {
    return this.applyWakeEdge(this._wake.observe(wallMs, monoMs));
  }

  resyncWake(wallMs: number, monoMs: number): WakeEdge | null {
    return this.applyWakeEdge(this._wake.resync(wallMs, monoMs));
  }

  clearWaking(): void {
    this._wake.clearWaking();
    this._paths.clearWakeGrace();
    this._pendingWake = false;
  }

  private observeInputClocks(input: LinkTrackerTickInput): WakeEdge | null {
    if (input.wallMs === undefined || input.monoMs === undefined) return null;
    return this.observeWake(input.wallMs, input.monoMs);
  }

  private consumePendingWake(inputWoke: boolean | undefined, wakeEdge: WakeEdge | null): boolean {
    const woke = Boolean(inputWoke) || wakeEdge !== null || this._pendingWake;
    this._pendingWake = false;
    return woke;
  }

  private detectInputWake(input: LinkTrackerTickInput): { wakeEdge: WakeEdge | null; woke: boolean } {
    const wakeEdge = this.observeInputClocks(input);
    if (input.woke && wakeEdge === null) this._paths.onWake();
    return { wakeEdge, woke: this.consumePendingWake(input.woke, wakeEdge) };
  }

  private stepPaths(paths: readonly PathSample[] | undefined, safeNowMs: number): PathDecision | null {
    if (paths !== undefined) return this._paths.tick(paths, safeNowMs);
    this._paths.clearWakeGrace();
    return null;
  }

  private chooseNextTier(inputTier: PathTier | undefined): PathTier {
    const fallbackTier = inputTier !== undefined ? normalizePathTier(inputTier, this._tier) : this._tier;
    return this._paths.activeTier ?? fallbackTier;
  }

  private resolveTierAndPaths(
    input: LinkTrackerTickInput,
    safeNowMs: number,
  ): { pathDecision: PathDecision | null; nextTier: PathTier } {
    const pathDecision = this.stepPaths(input.paths, safeNowMs);
    const nextTier = this.chooseNextTier(input.tier);
    if (this._hasTicked && nextTier !== this._tier) this._tierSwitchCount = saturatingAdd(this._tierSwitchCount, 1);
    this._tier = nextTier;
    this._hasTicked = true;
    return { pathDecision, nextTier };
  }

  private updateProbeAfterReachable(probeRttMs: number | null | undefined, verdict: LinkVerdict): void {
    this._consecutiveProbeFailures = 0;
    if (probeRttMs !== undefined) this._lastProbeRttMs = sanitizeOptionalNonNegInt(probeRttMs, MAX_RTT_MS);
    if (verdict.state === 'healthy' || verdict.incident) this._wake.clearWaking();
  }

  private updateProbeMetrics(
    woke: boolean,
    reachable: boolean,
    probeRttMs: number | null | undefined,
    verdict: LinkVerdict,
  ): void {
    if (woke) {
      this._consecutiveProbeFailures = 0;
      this._lastProbeRttMs = sanitizeOptionalNonNegInt(probeRttMs, MAX_RTT_MS);
      return;
    }
    if (!reachable) {
      this._consecutiveProbeFailures = saturatingAdd(this._consecutiveProbeFailures, 1);
      this._lastProbeRttMs = null;
      if (verdict.incident) this._wake.clearWaking();
      return;
    }
    this.updateProbeAfterReachable(probeRttMs, verdict);
  }

  tick(input: LinkTrackerTickInput): LinkTrackerTickResult {
    const { wakeEdge, woke } = this.detectInputWake(input);
    const safeNowMs = sanitizeNonNegInt(input.nowMs, this._health.sinceMs);
    const { pathDecision, nextTier } = this.resolveTierAndPaths(input, safeNowMs);
    const { tracker, verdict } = linkTick(
      this._health,
      { nowMs: safeNowMs, tier: nextTier, reachable: input.reachable, txCount: input.txCount, rxCount: input.rxCount, woke },
      this._linkPolicy,
    );
    this._health = tracker;
    this._lastVerdict = verdict;
    this.updateProbeMetrics(woke, input.reachable, input.probeRttMs, verdict);
    return Object.freeze({ snapshot: this.snapshot(), verdict, wakeEdge, pathDecision });
  }

  snapshot(): LinkHealthSnapshot {
    return Object.freeze({
      state: this._health.state ?? 'unknown',
      tier: this._tier,
      deadlines: linkTierDeadlines(this._tier),
      activePathIndex: this._paths.active,
      probeNow: this._lastVerdict.probeNow,
      incident: this._lastVerdict.incident,
      waking: this._wake.waking || this._health.state === 'waking',
      oneWayStreak: this._health.oneWayStreak,
      recoverStreak: this._health.recoverStreak,
      sinceMs: this._health.sinceMs,
      lastRxMs: this._health.lastRxMs,
      lastProbeRttMs: this._lastProbeRttMs,
      consecutiveProbeFailures: this._consecutiveProbeFailures,
      tierSwitchCount: this._tierSwitchCount,
    });
  }
}
