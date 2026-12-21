import { describe, expect, test } from 'bun:test';
import {
  DEFAULT_BETTER_TICKS,
  DEFAULT_FLAKY_HOLD_INITIAL_MS,
  DEFAULT_FLAKY_HOLD_MAX_MS,
  DEFAULT_FLAKY_WINDOW_MS,
  DEFAULT_MIN_STAY_MS,
  DEFAULT_ONE_WAY_SWEEPS,
  DEFAULT_RECOVER_SWEEPS,
  DEFAULT_RTT_MARGIN_MS,
  DEFAULT_WAKE_DRIFT_MS,
  DEFAULT_WAKE_POLL_GAP_MS,
  DEFAULT_WAKE_POLL_INTERVAL_MS,
  INITIAL_LINK_HEALTH_TRACKER,
  LINK_HEALTH_STATES,
  LinkTracker,
  PATH_TIERS,
  PathSelector,
  WakeDetector,
  createBrowserWakeClock,
  defaultLinkPolicy,
  defaultPathHysteresisPolicy,
  defaultWakePolicy,
  isDirectPathTier,
  linkTick,
  linkTierDeadlines,
  pathTierFromRouteKind,
  pathTierRank,
  type LinkHealthSnapshot,
  type LinkHealthState,
  type LinkHealthTrackerState,
  type LinkPolicy,
  type LinkPolicyInput,
  type LinkRouteKind,
  type LinkSample,
  type LinkTierDeadlines,
  type LinkTrackerOptions,
  type LinkTrackerTickInput,
  type LinkTrackerTickResult,
  type LinkVerdict,
  type PathDecision,
  type PathHysteresisPolicy,
  type PathHysteresisPolicyInput,
  type PathSample,
  type PathTier,
  type WakeCause,
  type WakeClock,
  type WakeEdge,
  type WakePolicy,
  type WakePolicyInput,
} from '../src/index';

function makeMulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 0x1_0000_0000;
  };
}

function pick<T>(rng: () => number, items: readonly T[]): T {
  return items[Math.floor(rng() * items.length)]!;
}

function randInt(rng: () => number, upper: number): number {
  return Math.floor(rng() * upper);
}

describe('linkHealth constants, tiers, and deadlines', () => {
  test('tier ranking, directness, route-kind mapping, and per-tier deadlines match Rust twin', () => {
    expect(PATH_TIERS).toEqual(['lan', 'private', 'overlay', 'public', 'relay']);
    expect(LINK_HEALTH_STATES).toEqual(['unknown', 'waking', 'healthy', 'one_way', 'degraded', 'severed']);
    expect(PATH_TIERS.map(pathTierRank)).toEqual([0, 1, 2, 3, 4]);
    expect(isDirectPathTier('lan')).toBe(true);
    expect(isDirectPathTier('private')).toBe(true);
    expect(isDirectPathTier('overlay')).toBe(true);
    expect(isDirectPathTier('public')).toBe(true);
    expect(isDirectPathTier('relay')).toBe(false);

    const routeKinds: readonly LinkRouteKind[] = ['loopback', 'lan', 'remote', 'invalid'];
    expect(routeKinds.map((k) => pathTierFromRouteKind(k, false))).toEqual(['lan', 'private', 'public', 'public']);
    expect(routeKinds.map((k) => pathTierFromRouteKind(k, true))).toEqual(['relay', 'relay', 'relay', 'relay']);

    const lan: LinkTierDeadlines = linkTierDeadlines('lan');
    const priv: LinkTierDeadlines = linkTierDeadlines('private');
    const overlay: LinkTierDeadlines = linkTierDeadlines('overlay');
    const pub: LinkTierDeadlines = linkTierDeadlines('public');
    const relay: LinkTierDeadlines = linkTierDeadlines('relay');
    expect(lan).toEqual({ handshakeMs: 12_000, rxStaleMs: 60_000 });
    expect(priv).toEqual(lan);
    expect(overlay).toEqual({ handshakeMs: 30_000, rxStaleMs: 60_000 });
    expect(pub).toEqual(overlay);
    expect(relay).toEqual({ handshakeMs: 45_000, rxStaleMs: 90_000 });
  });

  test('default policies sanitize NaN, Infinity, and negative overrides', () => {
    const wakeIn: WakePolicyInput = {
      driftThresholdMs: Number.NaN,
      pollGapMs: -1,
      pollIntervalMs: Number.POSITIVE_INFINITY,
      cooldownMs: -50,
    };
    const wakePol: WakePolicy = defaultWakePolicy(wakeIn);
    expect(wakePol).toEqual({
      driftThresholdMs: DEFAULT_WAKE_DRIFT_MS,
      pollGapMs: DEFAULT_WAKE_POLL_GAP_MS,
      pollIntervalMs: DEFAULT_WAKE_POLL_INTERVAL_MS,
      cooldownMs: 0,
    });

    const pathIn: PathHysteresisPolicyInput = {
      betterTicksRequired: Number.NaN,
      minStayMs: -10,
      rttMarginMs: Number.NEGATIVE_INFINITY,
      flakyHoldInitialMs: Number.NaN,
      flakyHoldMaxMs: -1,
      flakyWindowMs: Number.POSITIVE_INFINITY,
    };
    const pathPol: PathHysteresisPolicy = defaultPathHysteresisPolicy(pathIn);
    expect(pathPol).toEqual({
      betterTicksRequired: DEFAULT_BETTER_TICKS,
      minStayMs: DEFAULT_MIN_STAY_MS,
      rttMarginMs: DEFAULT_RTT_MARGIN_MS,
      flakyHoldInitialMs: DEFAULT_FLAKY_HOLD_INITIAL_MS,
      flakyHoldMaxMs: DEFAULT_FLAKY_HOLD_MAX_MS,
      flakyWindowMs: DEFAULT_FLAKY_WINDOW_MS,
    });

    const linkIn: LinkPolicyInput = {
      oneWaySweeps: Number.NaN,
      recoverSweeps: -3,
      rxStaleOverrideMs: Number.NaN,
      failDeadlineOverrideMs: -5,
    };
    const linkPol: LinkPolicy = defaultLinkPolicy(linkIn);
    expect(linkPol).toEqual({
      oneWaySweeps: DEFAULT_ONE_WAY_SWEEPS,
      recoverSweeps: DEFAULT_RECOVER_SWEEPS,
      rxStaleOverrideMs: null,
      failDeadlineOverrideMs: null,
    });
  });
});

describe('WakeDetector', () => {
  test('wall jump ahead of monotonic yields single wake edge, triggers backoff reset, and clears waking', () => {
    const det = new WakeDetector(1_000_000, 10_000);
    expect(det.enabled).toBe(true);
    expect(det.policy.driftThresholdMs).toBe(DEFAULT_WAKE_DRIFT_MS);
    let resets = 0;

    const edge: WakeEdge | null = det.observeAndReset(1_090_000, 15_000, () => {
      resets += 1;
    });
    const expectedCause: WakeCause = 'clock_drift';
    expect(edge).toEqual({ sleptMs: 85_000, cause: expectedCause, probeNow: true });
    expect(det.waking).toBe(true);
    expect(resets).toBe(1);

    expect(det.observe(1_095_000, 20_000)).toBeNull();
    det.clearWaking();
    expect(det.waking).toBe(false);
  });

  test('NTP backward step and exact thresholds do not fire; PollGap fires at threshold + 1', () => {
    const det = new WakeDetector(500_000, 10_000);
    expect(det.observe(400_000, 15_000)).toBeNull();
    expect(det.observe(425_000, 20_000)).toBeNull();
    expect(det.observe(470_000, 65_000)).toBeNull();
    expect(det.observe(515_001, 110_001)).toEqual({
      sleptMs: 45_001,
      cause: 'poll_gap',
      probeNow: true,
    });
  });

  test('resync ignores long monotonic gap, catches sleep drift, and respects cooldown hysteresis + browser clock', () => {
    let wall = 100_000;
    let mono = 0;
    const fakeClock: WakeClock = {
      wallMs: () => wall,
      monoMs: () => mono,
    };
    const det = WakeDetector.withClock(fakeClock, { cooldownMs: 10_000 });
    wall = 200_000;
    mono = 100_000;
    expect(det.resyncClock(fakeClock)).toBeNull();

    wall = 260_000;
    mono = 105_000;
    expect(det.resyncClock(fakeClock)).toEqual({ sleptMs: 55_000, cause: 'clock_drift', probeNow: true });

    // Within 10 s cooldown hysteresis -> suppressed.
    wall = 360_000;
    mono = 110_000;
    expect(det.poll(fakeClock)).toBeNull();

    // After cooldown expires -> fires again.
    wall = 460_000;
    mono = 116_000;
    expect(det.poll(fakeClock)).toEqual({ sleptMs: 94_000, cause: 'clock_drift', probeNow: true });

    // Invalid NaN/negative/Infinity inputs never corrupt anchor or fire false wake.
    expect(det.observe(Number.NaN, 120_000)).toBeNull();
    expect(det.observe(465_000, -10)).toBeNull();
    expect(det.observe(Number.POSITIVE_INFINITY, 120_000)).toBeNull();
    expect(det.observe(465_000, 121_000)).toBeNull();

    const browserClock = createBrowserWakeClock();
    expect(browserClock.wallMs()).toBeGreaterThanOrEqual(0);
    expect(browserClock.monoMs()).toBeGreaterThanOrEqual(0);
  });
});

describe('PathSelector', () => {
  test('promotion requires both minStayMs and consecutive betterTicksRequired', () => {
    const sel = new PathSelector();
    const relay: PathSample = { index: 1, tier: 'relay', reachable: true, rttMs: 60 };
    const direct: PathSample = { index: 0, tier: 'lan', reachable: true, rttMs: 5 };

    expect(sel.tick([relay], 0)).toEqual({ kind: 'selected', to: 1 });
    expect(sel.activeTier).toBe('relay');
    expect(sel.activeDeadlines).toEqual({ handshakeMs: 45_000, rxStaleMs: 90_000 });
    expect(sel.activeHealth).toBe('healthy');

    for (let i = 1; i <= 10; i += 1) {
      expect(sel.tick([direct, relay], i * 10_000)).toEqual({ kind: 'stay', active: 1 });
    }
    expect(sel.tick([relay], 180_000)).toEqual({ kind: 'stay', active: 1 });
    for (let i = 1; i <= 5; i += 1) {
      expect(sel.tick([direct, relay], 180_000 + i * 1_000)).toEqual({ kind: 'stay', active: 1 });
    }
    expect(sel.tick([direct, relay], 186_000)).toEqual({ kind: 'promoted', from: 1, to: 0 });
    expect(sel.activeTier).toBe('lan');
    expect(sel.activeDeadlines).toEqual({ handshakeMs: 12_000, rxStaleMs: 60_000 });
  });

  test('flaky direct failover is immediate, doubles hold, respects wake grace, and reacts to one_way/degraded', () => {
    const sel = new PathSelector();
    const directUp: PathSample = { index: 0, tier: 'lan', reachable: true, rttMs: 5 };
    const directDown: PathSample = { index: 0, tier: 'lan', reachable: false, rttMs: null };
    const relay: PathSample = { index: 1, tier: 'relay', reachable: true, rttMs: 50 };

    expect(sel.tick([directUp, relay], 0)).toEqual({ kind: 'selected', to: 0 });
    expect(sel.tick([directDown, relay], 10_000)).toEqual({
      kind: 'failover',
      from: 0,
      to: 1,
      flakyHoldMs: 30_000,
    });
    expect(sel.flakyStrikes(0)).toBe(1);
    expect(sel.holdRemainingMs(0, 20_000)).toBe(20_000);
    expect(sel.holdRemainingMs(0, 40_000)).toBeNull();
    expect(sel.holdRemainingMs(0, Number.NaN)).toBeNull();

    for (let i = 0; i < 5; i += 1) {
      expect(sel.tick([directUp, relay], 190_000 + i * 1_000)).toEqual({ kind: 'stay', active: 1 });
    }
    expect(sel.tick([directUp, relay], 195_000)).toEqual({ kind: 'promoted', from: 1, to: 0 });
    expect(sel.tick([directDown, relay], 200_000)).toEqual({
      kind: 'failover',
      from: 0,
      to: 1,
      flakyHoldMs: 60_000,
    });
    expect(sel.flakyStrikes(0)).toBe(2);

    // One-way health on active path triggers immediate failover even if reachable=true.
    const sel2 = new PathSelector();
    expect(sel2.tick([directUp, relay], 0)).toEqual({ kind: 'selected', to: 0 });
    const directOneWay: PathSample = { index: 0, tier: 'lan', reachable: true, rttMs: 5, health: 'one_way' };
    expect(sel2.tick([directOneWay, relay], 5_000)).toEqual({
      kind: 'failover',
      from: 0,
      to: 1,
      flakyHoldMs: 30_000,
    });

    // Wake grace suppresses flaky penalty.
    const sel3 = new PathSelector();
    expect(sel3.tick([directUp, relay], 0)).toEqual({ kind: 'selected', to: 0 });
    sel3.onWake();
    expect(sel3.tick([directDown, relay], 5_000)).toEqual({
      kind: 'failover',
      from: 0,
      to: 1,
      flakyHoldMs: null,
    });
    expect(sel3.flakyStrikes(0)).toBe(0);
  });
});

describe('linkTick and LinkTracker', () => {
  test('one-way detection fires after 3 tx advances with flat rx and recovers after 2 rx advances', () => {
    const sample = (nowMs: number, tier: PathTier, reachable: boolean, txCount: number, rxCount: number): LinkSample => ({
      nowMs,
      tier,
      reachable,
      txCount,
      rxCount,
      woke: false,
    });

    let step = linkTick(INITIAL_LINK_HEALTH_TRACKER, sample(0, 'lan', true, 1, 1));
    expect(step.verdict.state).toBe('healthy');

    step = linkTick(step.tracker, sample(2_000, 'lan', true, 2, 1));
    expect([step.verdict.state, step.verdict.oneWayStreak]).toEqual(['healthy', 1]);
    step = linkTick(step.tracker, sample(4_000, 'lan', true, 3, 1));
    expect([step.verdict.state, step.verdict.oneWayStreak]).toEqual(['healthy', 2]);
    step = linkTick(step.tracker, sample(6_000, 'lan', true, 4, 1));
    expect(step.verdict).toEqual({ state: 'one_way', probeNow: true, incident: true, oneWayStreak: 3 });

    step = linkTick(step.tracker, sample(8_000, 'lan', true, 5, 2));
    expect(step.verdict.state).toBe('one_way');
    step = linkTick(step.tracker, sample(10_000, 'lan', true, 6, 3));
    expect([step.verdict.state, step.verdict.incident]).toEqual(['healthy', false]);
  });

  test('idle link never flags one_way and per-tier fail deadlines differ (12 s LAN vs 45 s Relay)', () => {
    let t: LinkHealthTrackerState = linkTick(INITIAL_LINK_HEALTH_TRACKER, {
      nowMs: 0,
      tier: 'lan',
      reachable: true,
      txCount: 5,
      rxCount: 5,
      woke: false,
    }).tracker;

    for (let i = 1; i <= 10; i += 1) {
      const res = linkTick(t, { nowMs: i * 10_000, tier: 'lan', reachable: true, txCount: 5, rxCount: 5, woke: false });
      expect(res.verdict.state).toBe('healthy');
      t = res.tracker;
    }

    const lanDeg = linkTick(t, { nowMs: 200_000, tier: 'lan', reachable: false, txCount: 5, rxCount: 5, woke: false });
    expect(lanDeg.verdict.state).toBe('degraded');
    const lanSev = linkTick(lanDeg.tracker, { nowMs: 212_000, tier: 'lan', reachable: false, txCount: 5, rxCount: 5, woke: false });
    expect([lanSev.verdict.state, lanSev.verdict.incident]).toEqual(['severed', true]);

    const relayDeg1 = linkTick(t, { nowMs: 200_000, tier: 'relay', reachable: false, txCount: 5, rxCount: 5, woke: false });
    expect(relayDeg1.verdict.state).toBe('degraded');
    const relayDeg2 = linkTick(relayDeg1.tracker, { nowMs: 230_000, tier: 'relay', reachable: false, txCount: 5, rxCount: 5, woke: false });
    expect(relayDeg2.verdict.state).toBe('degraded');
    const relaySev = linkTick(relayDeg2.tracker, { nowMs: 245_000, tier: 'relay', reachable: false, txCount: 5, rxCount: 5, woke: false });
    expect([relaySev.verdict.state, relaySev.verdict.incident]).toEqual(['severed', true]);
  });

  test('LinkTracker integrates wake detection, path selection, one-way detection, and snapshot projection', () => {
    const opts: LinkTrackerOptions = {
      initialWallMs: 1_000_000,
      initialMonoMs: 10_000,
      initialTier: 'lan',
    };
    const tracker = new LinkTracker(opts);
    expect(tracker.wakeDetector.enabled).toBe(true);
    expect(tracker.pathSelector.active).toBeNull();

    const lan: PathSample = { index: 0, tier: 'lan', reachable: true, rttMs: 4 };
    const relay: PathSample = { index: 1, tier: 'relay', reachable: true, rttMs: 55 };

    const tick1In: LinkTrackerTickInput = {
      nowMs: 1_000,
      wallMs: 1_001_000,
      monoMs: 11_000,
      reachable: true,
      txCount: 1,
      rxCount: 1,
      probeRttMs: 4,
      paths: [lan, relay],
    };
    const r1: LinkTrackerTickResult = tracker.tick(tick1In);
    const s1: LinkHealthSnapshot = r1.snapshot;
    expect(s1.state).toBe('healthy');
    expect(s1.tier).toBe('lan');
    expect(s1.activePathIndex).toBe(0);
    expect(s1.lastProbeRttMs).toBe(4);
    expect(s1.tierSwitchCount).toBe(0);

    // Sleep 90 s (wall +90 s, mono +5 s) -> wake edge, no outage incident, immediate probe.
    const r2 = tracker.tick({
      nowMs: 6_000,
      wallMs: 1_091_000,
      monoMs: 16_000,
      reachable: false,
      txCount: 1,
      rxCount: 1,
      paths: [{ index: 0, tier: 'lan', reachable: false, rttMs: null }, relay],
    });
    expect(r2.wakeEdge).toEqual({ sleptMs: 85_000, cause: 'clock_drift', probeNow: true });
    expect(r2.snapshot.state).toBe('waking');
    expect(r2.snapshot.probeNow).toBe(true);
    expect(r2.snapshot.incident).toBe(false);
    expect(r2.snapshot.waking).toBe(true);
    expect(r2.snapshot.tier).toBe('relay');
    expect(r2.snapshot.tierSwitchCount).toBe(1);
    expect(r2.pathDecision).toEqual({ kind: 'failover', from: 0, to: 1, flakyHoldMs: null });

    // Resync wake edge + explicit clearWaking.
    expect(tracker.resyncWake(1_151_000, 21_000)?.cause).toBe('clock_drift');
    tracker.clearWaking();
    expect(tracker.snapshot().waking).toBe(true); // still in 'waking' health state until reachable
    const r3 = tracker.tick({ nowMs: 11_000, reachable: true, txCount: 2, rxCount: 2, probeRttMs: 52 });
    expect(r3.snapshot.state).toBe('healthy');
    expect(r3.snapshot.waking).toBe(false);
  });
});

const ADVERSARIAL_NUMBERS = [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, -1, -99_999.5] as const;

function nextClockStep(
  rng: () => number,
  wall: number,
  mono: number,
  driftMs: number,
  gapMs: number,
): { wall: number; mono: number } {
  const mode = randInt(rng, 6);
  if (mode === 0) {
    return {
      wall: Math.max(0, wall - randInt(rng, 120_000)),
      mono: Math.min(Number.MAX_SAFE_INTEGER, mono + randInt(rng, 10_000)),
    };
  }
  if (mode === 1) {
    const dm = randInt(rng, 10_000);
    return {
      wall: Math.min(Number.MAX_SAFE_INTEGER, wall + dm + driftMs),
      mono: Math.min(Number.MAX_SAFE_INTEGER, mono + dm),
    };
  }
  if (mode === 2) {
    const dm = gapMs + randInt(rng, 5_000);
    return {
      wall: Math.min(Number.MAX_SAFE_INTEGER, wall + dm),
      mono: Math.min(Number.MAX_SAFE_INTEGER, mono + dm),
    };
  }
  if (mode === 3) {
    return { wall: Number.MAX_SAFE_INTEGER, mono: Math.min(Number.MAX_SAFE_INTEGER, mono + 1_000) };
  }
  return {
    wall: Math.min(Number.MAX_SAFE_INTEGER, wall + randInt(rng, 150_000)),
    mono: Math.min(Number.MAX_SAFE_INTEGER, mono + randInt(rng, 100_000)),
  };
}

function assertWakeObservation(
  det: WakeDetector,
  prevWall: number,
  prevMono: number,
  wall: number,
  mono: number,
  driftMs: number,
  gapMs: number,
  useResync: boolean,
): void {
  const wDelta = wall > prevWall ? wall - prevWall : 0;
  const mDelta = mono > prevMono ? mono - prevMono : 0;
  const drift = wDelta > mDelta ? wDelta - mDelta : 0;
  let resetFired = false;
  const edge = useResync
    ? det.resync(wall, mono)
    : det.observeAndReset(wall, mono, () => {
        resetFired = true;
      });

  if (driftMs > 0 && drift > driftMs) {
    expect(edge).toEqual({ sleptMs: drift, cause: 'clock_drift', probeNow: true });
    expect(resetFired).toBe(!useResync);
  } else if (!useResync && gapMs > 0 && mDelta > gapMs) {
    expect(edge).toEqual({ sleptMs: mDelta, cause: 'poll_gap', probeNow: true });
    expect(resetFired).toBe(true);
  } else {
    expect(edge).toBeNull();
    expect(resetFired).toBe(false);
  }
  expect(det.observe(wall, mono)).toBeNull();
}

function buildRandomPathSamples(rng: () => number): PathSample[] {
  const count = 1 + randInt(rng, 4);
  const samples: PathSample[] = [];
  for (let idx = 0; idx < count; idx += 1) {
    const tier = PATH_TIERS[Math.min(idx, PATH_TIERS.length - 1)]!;
    const reachable = randInt(rng, 3) !== 0;
    const rttMs = reachable ? (randInt(rng, 10) === 0 ? pick(rng, ADVERSARIAL_NUMBERS) : randInt(rng, 200)) : null;
    samples.push({ index: idx, tier, reachable, rttMs });
  }
  return samples;
}

function assertPathStep(
  decision: PathDecision,
  sel: PathSelector,
  samples: readonly PathSample[],
  prevActive: number | null,
  prevUp: boolean,
  anyUp: boolean,
  nowMs: number,
  lastSwitchMs: number,
  minStayMs: number,
  flakyHoldMaxMs: number,
): { lastSwitchMs: number; promoted: number } {
  if (decision.kind === 'none_available') {
    expect(anyUp).toBe(false);
    expect(sel.active).toBeNull();
    return { lastSwitchMs, promoted: 0 };
  }
  if (decision.kind === 'selected') {
    expect(prevActive).toBeNull();
    expect(samples.some((s) => s.index === decision.to && s.reachable)).toBe(true);
    return { lastSwitchMs: nowMs, promoted: 0 };
  }
  if (decision.kind === 'stay') {
    expect(decision.active).toBe(prevActive);
    expect(prevUp).toBe(true);
    return { lastSwitchMs, promoted: 0 };
  }
  if (decision.kind === 'promoted') {
    expect(decision.from).toBe(prevActive);
    expect(decision.from).not.toBe(decision.to);
    expect(prevUp).toBe(true);
    expect(nowMs - lastSwitchMs).toBeGreaterThanOrEqual(minStayMs);
    expect(samples.some((s) => s.index === decision.to && s.reachable)).toBe(true);
    return { lastSwitchMs: nowMs, promoted: 1 };
  }
  expect(decision.from).toBe(prevActive);
  expect(prevUp).toBe(false);
  expect(samples.some((s) => s.index === decision.to && s.reachable)).toBe(true);
  if (decision.flakyHoldMs !== null) {
    expect(decision.flakyHoldMs).toBeLessThanOrEqual(flakyHoldMaxMs);
    expect(decision.flakyHoldMs).toBeGreaterThan(0);
  }
  return { lastSwitchMs: nowMs, promoted: 0 };
}

function assertLinkHealthInvariants(
  prev: LinkHealthTrackerState,
  next: LinkHealthTrackerState,
  verdict: LinkVerdict,
  unifiedRes: LinkTrackerTickResult,
  tier: PathTier,
  reachable: boolean,
  woke: boolean,
): void {
  expect(next.state).toBe(verdict.state);
  expect(next.oneWayStreak).toBe(verdict.oneWayStreak);
  expect(unifiedRes.verdict).toEqual(verdict);
  expect(Number.isFinite(unifiedRes.snapshot.sinceMs)).toBe(true);
  expect(unifiedRes.snapshot.sinceMs).toBeGreaterThanOrEqual(0);
  if (unifiedRes.snapshot.lastProbeRttMs !== null) {
    expect(Number.isFinite(unifiedRes.snapshot.lastProbeRttMs)).toBe(true);
    expect(unifiedRes.snapshot.lastProbeRttMs).toBeGreaterThanOrEqual(0);
  }
  if (woke) {
    expect(verdict.incident).toBe(false);
    expect(verdict.probeNow).toBe(true);
    expect(verdict.state).toBe(reachable ? 'unknown' : 'waking');
  } else if (!reachable) {
    expect(verdict.state === 'degraded' || verdict.state === 'severed').toBe(true);
    expect(verdict.incident).toBe(verdict.state === 'severed');
  } else if (verdict.state === 'one_way') {
    expect(verdict.incident).toBe(true);
    const prevHealth: LinkHealthState | null = prev.state;
    if (prevHealth !== 'one_way') expect(verdict.oneWayStreak).toBeGreaterThan(0);
  }
  const dl = linkTierDeadlines(tier);
  expect(dl.handshakeMs).toBeLessThanOrEqual(dl.rxStaleMs);
}

describe('seeded mulberry32 adversarial property tests (256+ traces each)', () => {
  test('WakeDetector clock-jump and adversarial NaN/Infinity/negative invariants (256 trials)', () => {
    const rng = makeMulberry32(0x31fd_a601);

    for (let trial = 0; trial < 256; trial += 1) {
      const driftMs = pick(rng, [0, 1_000, 20_000, 60_000]);
      const gapMs = pick(rng, [0, 5_000, 45_000, 120_000]);
      let wall = randInt(rng, 10_000_000);
      let mono = randInt(rng, 10_000_000);
      const det = new WakeDetector(wall, mono, {
        driftThresholdMs: driftMs,
        pollGapMs: gapMs,
        pollIntervalMs: 5_000,
      });

      for (let step = 0; step < 24; step += 1) {
        if (randInt(rng, 8) === 0) {
          const bad = pick(rng, ADVERSARIAL_NUMBERS);
          expect(det.observe(bad, mono)).toBeNull();
          expect(det.observe(wall, bad)).toBeNull();
          expect(det.resync(bad, bad)).toBeNull();
          continue;
        }
        const next = nextClockStep(rng, wall, mono, driftMs, gapMs);
        assertWakeObservation(det, wall, mono, next.wall, next.mono, driftMs, gapMs, randInt(rng, 4) === 0);
        wall = next.wall;
        mono = next.mono;
      }
    }
  });

  test('PathSelector anti-flap, hold-cap, and adversarial sample invariants (256 trials)', () => {
    const rng = makeMulberry32(0x31fd_a602);

    for (let trial = 0; trial < 256; trial += 1) {
      const minStayMs = pick(rng, [10_000, 60_000, 180_000]);
      const flakyHoldMaxMs = 300_000;
      const sel = new PathSelector({
        betterTicksRequired: pick(rng, [1, 3, 6]),
        minStayMs,
        rttMarginMs: pick(rng, [0, 20, 50]),
        flakyHoldInitialMs: 30_000,
        flakyHoldMaxMs,
        flakyWindowMs: 60_000,
      });

      let nowMs = 0;
      let lastSwitchMs = 0;
      let voluntaryPromotions = 0;

      for (let step = 0; step < 64; step += 1) {
        nowMs += Math.max(1_000, randInt(rng, 40_000));
        const samples = buildRandomPathSamples(rng);
        if (randInt(rng, 16) === 0) {
          const invalidDecision = sel.tick(samples, Number.NaN);
          expect(invalidDecision.kind === 'stay' || invalidDecision.kind === 'none_available').toBe(true);
        }
        const prevActive = sel.active;
        const prevUp = prevActive !== null && samples.some((s) => s.index === prevActive && s.reachable);
        const anyUp = samples.some((s) => s.reachable);
        const decision = sel.tick(samples, nowMs);
        const out = assertPathStep(
          decision,
          sel,
          samples,
          prevActive,
          prevUp,
          anyUp,
          nowMs,
          lastSwitchMs,
          minStayMs,
          flakyHoldMaxMs,
        );
        lastSwitchMs = out.lastSwitchMs;
        voluntaryPromotions += out.promoted;
      }

      expect(voluntaryPromotions).toBeLessThanOrEqual(Math.floor(nowMs / minStayMs) + 1);
    }
  });

  test('linkTick and LinkTracker one-way, recovery, wake, and NaN/negative invariants (256 trials)', () => {
    const rng = makeMulberry32(0x31fd_a603);

    for (let trial = 0; trial < 256; trial += 1) {
      const policy: LinkPolicyInput = {
        oneWaySweeps: pick(rng, [1, 2, 3, 5]),
        recoverSweeps: pick(rng, [1, 2, 3]),
      };
      let state: LinkHealthTrackerState = INITIAL_LINK_HEALTH_TRACKER;
      const unified = new LinkTracker({ linkPolicy: policy });
      let nowMs = 0;
      let tx = 1;
      let rx = 1;

      for (let step = 0; step < 56; step += 1) {
        nowMs += Math.max(500, randInt(rng, 25_000));
        const tier = pick(rng, PATH_TIERS);
        const woke = randInt(rng, 16) === 0;
        const reachable = randInt(rng, 5) !== 0;
        const reset = randInt(rng, 20) === 0;
        tx = reset ? 0 : randInt(rng, 3) !== 0 ? tx + 1 + randInt(rng, 5) : tx;
        rx = reset ? 0 : randInt(rng, 3) === 0 ? rx + 1 + randInt(rng, 5) : rx;

        const adv = randInt(rng, 16) === 0;
        const sampleNow = adv ? pick(rng, ADVERSARIAL_NUMBERS) : nowMs;
        const sampleTx = adv ? pick(rng, ADVERSARIAL_NUMBERS) : tx;
        const sampleRx = adv ? pick(rng, ADVERSARIAL_NUMBERS) : rx;
        const probeRttMs = adv ? pick(rng, ADVERSARIAL_NUMBERS) : 12;

        const { tracker: next, verdict } = linkTick(
          state,
          { nowMs: sampleNow, tier, reachable, txCount: sampleTx, rxCount: sampleRx, woke },
          policy,
        );
        const unifiedRes = unified.tick({
          nowMs: sampleNow,
          tier,
          reachable,
          txCount: sampleTx,
          rxCount: sampleRx,
          woke,
          probeRttMs,
        });
        assertLinkHealthInvariants(state, next, verdict, unifiedRes, tier, reachable, woke);
        state = next;
      }
    }
  });
});
