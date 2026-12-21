//! Deterministic integration tests for `WakeDetector`
//! with `Backoff::reset` in `GatewayClient`, plus seeded `SplitMix64` property
//! tests for `WakeDetector`, `PathSelector` hysteresis, and `link_tick` one-way
//! detection.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::io::DuplexStream;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;
use vulpine_client::protocol::PROTOCOL_VERSION;
use vulpine_client::{
    link_tick, Backoff, BackoffPolicy, BoxedIo, ClientConfig, ClientEvent, ConnectionState,
    DialFuture, Dialer, GatewayClient, LinkPolicy, LinkSample, LinkState, LinkTierDeadlines,
    LinkTracker, LivenessPolicy, PathDecision, PathHysteresisPolicy, PathSample, PathSelector,
    PathTier, UnreachedPolicy, WakeCause, WakeClock, WakeDetector, WakePolicy,
};

const URL: &str = "ws://gateway.test:8780";

struct FakeClock {
    wall_ms: AtomicU64,
    mono_ms: AtomicU64,
}

impl FakeClock {
    fn new(wall_ms: u64, mono_ms: u64) -> Arc<Self> {
        Arc::new(Self {
            wall_ms: AtomicU64::new(wall_ms),
            mono_ms: AtomicU64::new(mono_ms),
        })
    }

    fn advance(&self, wall_delta_ms: u64, mono_delta_ms: u64) {
        self.wall_ms.fetch_add(wall_delta_ms, Ordering::Relaxed);
        self.mono_ms.fetch_add(mono_delta_ms, Ordering::Relaxed);
    }
}

impl WakeClock for FakeClock {
    fn wall_ms(&self) -> u64 {
        self.wall_ms.load(Ordering::Relaxed)
    }

    fn mono_ms(&self) -> u64 {
        self.mono_ms.load(Ordering::Relaxed)
    }
}

struct Net {
    open: Arc<AtomicBool>,
    dials: Arc<AtomicUsize>,
    incoming: UnboundedReceiver<DuplexStream>,
}

fn net() -> (Dialer, Net) {
    let (open, dials) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicUsize::new(0)),
    );
    let (accepted, incoming) = unbounded_channel();
    let (is_open, count) = (Arc::clone(&open), Arc::clone(&dials));
    let dialer: Dialer = Arc::new(move |_url: String| {
        count.fetch_add(1, Ordering::Relaxed);
        let (is_open, accepted) = (Arc::clone(&is_open), accepted.clone());
        Box::pin(async move {
            if !is_open.load(Ordering::Relaxed) {
                return Err(std::io::Error::other("unreachable"));
            }
            let (client, gateway) = tokio::io::duplex(1 << 16);
            accepted
                .send(gateway)
                .map_err(|e| std::io::Error::other(format!("fake gateway gone ({e})")))?;
            Ok(Box::new(client) as BoxedIo)
        }) as DialFuture
    });
    (
        dialer,
        Net {
            open,
            dials,
            incoming,
        },
    )
}

impl Net {
    async fn bind(&mut self, generation: u64) -> tokio_tungstenite::WebSocketStream<BoxedIo> {
        let stream = self.incoming.recv().await.expect("a dial");
        let mut ws = accept_async(Box::new(stream) as BoxedIo).await.unwrap();
        let hello = json!({"type": "hello", "protocol_version": PROTOCOL_VERSION, "binary_audio": true, "features": ["get_state"]});
        ws.send(Message::Text(hello.to_string())).await.unwrap();
        loop {
            if let Message::Text(_) = ws.next().await.expect("open").expect("frame") {
                break;
            }
        }
        let accepted = json!({"type": "capabilities_accepted",
            "owner": {"owner_id": "o1", "resume_token": "tok1", "lease_generation": generation},
            "input_sample_rate_hz": 24_000, "input_channels": 1, "binary_audio": false,
            "features": ["get_state"]});
        ws.send(Message::Text(accepted.to_string())).await.unwrap();
        ws
    }
}

async fn next_reconnect_delay(events: &mut UnboundedReceiver<ClientEvent>) -> Duration {
    loop {
        if let ClientEvent::ReconnectScheduled { delay } =
            events.recv().await.expect("worker alive")
        {
            return delay;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn wake_edge_during_backoff_resets_backoff_and_redials_immediately() {
    let (dialer, mut net) = net();
    let clock = FakeClock::new(1_000_000, 10_000);
    let mut cfg = ClientConfig::ui(URL, "wake-test");
    cfg.backoff = BackoffPolicy::default().exact();
    cfg.wake = Some(WakePolicy::default());

    let (client, mut streams) =
        GatewayClient::spawn_with_dialer_and_wake_clock(cfg, dialer, clock.clone()).unwrap();

    // Advance through 10 failed dials until backoff hits the 30 s cap.
    let mut delay = Duration::ZERO;
    for _ in 0..10 {
        delay = next_reconnect_delay(&mut streams.events).await;
        if delay == Duration::from_secs(30) {
            break;
        }
        tokio::time::sleep(delay).await;
    }
    assert_eq!(delay, Duration::from_secs(30));

    // Simulate laptop sleep (wall +90 s, monotonic +5 s) while in 30 s backoff.
    let dials_before_wake = net.dials.load(Ordering::Relaxed);
    clock.advance(90_000, 5_000);
    // Only 5 s of virtual time elapses (far shorter than 30 s backoff): worker wakes and redials.
    tokio::time::sleep(Duration::from_secs(5)).await;
    // That first post-wake dial also fails (Wi-Fi still coming up): its NEXT backoff must be reset to 1 s!
    let post_wake_delay = tokio::time::timeout(
        Duration::from_secs(1),
        next_reconnect_delay(&mut streams.events),
    )
    .await
    .expect("wake must redial without waiting 30 s");
    assert_eq!(net.dials.load(Ordering::Relaxed), dials_before_wake + 1);
    assert_eq!(post_wake_delay, Duration::from_secs(1));

    // Now the gateway answers on the 1 s retry.
    net.open.store(true, Ordering::Relaxed);
    let _ws = tokio::time::timeout(Duration::from_secs(5), net.bind(1))
        .await
        .expect("binds on reset backoff");
    client.shutdown().unwrap();
}

#[tokio::test(start_paused = true)]
async fn wake_edge_resets_unreached_timer_without_false_outage_and_probes_bound_socket() {
    let (dialer, mut net) = net();
    let clock = FakeClock::new(2_000_000, 10_000);
    let mut cfg = ClientConfig::ui(URL, "wake-unreached");
    let mut unreached = UnreachedPolicy::quiet();
    unreached.backoff.jitter_percent = 0;
    unreached.give_up_after = Some(Duration::from_secs(60));
    cfg.unreached = Some(unreached);
    cfg.wake = Some(WakePolicy::default());
    cfg.liveness = LivenessPolicy {
        probe_idle: Duration::from_secs(300),
        timeout: Duration::from_secs(15),
    };

    let (client, mut streams) =
        GatewayClient::spawn_with_dialer_and_wake_clock(cfg, dialer, clock.clone()).unwrap();

    // First dial fails -> 5 s wait; second dial at t=5s fails -> 10 s wait; third at t=15s -> 20 s wait.
    assert_eq!(
        next_reconnect_delay(&mut streams.events).await,
        Duration::from_secs(5)
    );
    assert_eq!(
        next_reconnect_delay(&mut streams.events).await,
        Duration::from_secs(10)
    );
    assert_eq!(
        next_reconnect_delay(&mut streams.events).await,
        Duration::from_secs(20)
    );

    // Laptop sleeps 120 s (past 60 s give_up_after!) and wakes: unreached timer resets -> no Unreached event.
    clock.advance(120_000, 5_000);
    tokio::time::sleep(Duration::from_secs(5)).await;
    let next_delay = next_reconnect_delay(&mut streams.events).await;
    assert_eq!(
        next_delay,
        Duration::from_secs(5),
        "unreached schedule restarts from initial 5 s on wake"
    );
    assert_ne!(client.state(), ConnectionState::Held);

    // Connect and bind, then wake on a quiet bound socket -> immediate Probe well before 300 s probe_idle.
    net.open.store(true, Ordering::Relaxed);
    let _ws = tokio::time::timeout(Duration::from_secs(10), net.bind(1))
        .await
        .expect("binds");
    loop {
        if let ClientEvent::Bound { .. } = streams.events.recv().await.expect("alive") {
            break;
        }
    }
    clock.advance(90_000, 5_000);
    tokio::time::sleep(Duration::from_secs(5)).await;
    let probed = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let ClientEvent::Probe { .. } = streams.events.recv().await.expect("alive") {
                return true;
            }
        }
    })
    .await
    .expect("wake must immediately probe a bound socket");
    assert!(probed);

    // Explicitly disconnected client stays held across a wake edge.
    client.disconnect().unwrap();
    let mut state = client.watch_state();
    state
        .wait_for(|s| *s == ConnectionState::Held)
        .await
        .unwrap();
    let dials_at_hold = net.dials.load(Ordering::Relaxed);
    clock.advance(180_000, 5_000);
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert_eq!(net.dials.load(Ordering::Relaxed), dials_at_hold);
    client.shutdown().unwrap();
}

#[derive(Clone)]
struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn range(&mut self, upper: u64) -> u64 {
        self.next_u64() % upper
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[(self.next_u64() as usize) % items.len()]
    }
}

#[test]
fn formal_wake_detector_clock_jump_invariants_320() {
    let mut rng = SplitMix64(0x31FD_A601_0000_0001);
    for _ in 0..320 {
        let drift_ms = rng.pick(&[0u64, 1_000, 20_000, 60_000]);
        let gap_ms = rng.pick(&[0u64, 5_000, 45_000, 120_000]);
        let policy = WakePolicy {
            drift_threshold: Duration::from_millis(drift_ms),
            poll_gap: Duration::from_millis(gap_ms),
            poll_interval: Duration::from_secs(5),
        };
        let mut wall = rng.range(10_000_000);
        let mut mono = rng.range(10_000_000);
        let mut det = WakeDetector::new(policy, wall, mono);
        let mut backoff = Backoff::with_seed(BackoffPolicy::default().exact(), rng.next_u64());

        for _ in 0..24 {
            let _ = backoff.next_delay();
            let _ = backoff.next_delay();
            let prev_wall = wall;
            let prev_mono = mono;
            // Include backward NTP steps, exact-threshold samples, and u64::MAX saturation.
            let mode = rng.range(6);
            match mode {
                0 => {
                    wall = wall.saturating_sub(rng.range(120_000));
                    mono = mono.saturating_add(rng.range(10_000));
                }
                1 => {
                    let dm = rng.range(10_000);
                    mono = mono.saturating_add(dm);
                    wall = wall.saturating_add(dm.saturating_add(drift_ms));
                }
                2 => {
                    let dm = gap_ms.saturating_add(rng.range(5_000));
                    mono = mono.saturating_add(dm);
                    wall = wall.saturating_add(dm);
                }
                3 => {
                    wall = u64::MAX;
                    mono = mono.saturating_add(1_000);
                }
                _ => {
                    wall = wall.saturating_add(rng.range(150_000));
                    mono = mono.saturating_add(rng.range(100_000));
                }
            }
            let w_delta = wall.saturating_sub(prev_wall);
            let m_delta = mono.saturating_sub(prev_mono);
            let drift = w_delta.saturating_sub(m_delta);
            let use_resync = rng.next_u64().is_multiple_of(4);
            let edge = if use_resync {
                det.resync(wall, mono)
            } else {
                det.observe_and_reset_backoff(wall, mono, &mut backoff)
            };

            if drift_ms > 0 && drift > drift_ms {
                let e = edge.expect("drift above threshold must fire");
                assert_eq!(e.cause, WakeCause::ClockDrift);
                assert_eq!(e.slept, Duration::from_millis(drift));
                if !use_resync {
                    assert_eq!(backoff.next_delay(), Duration::from_secs(1));
                }
            } else if !use_resync && gap_ms > 0 && m_delta > gap_ms {
                let e = edge.expect("mono gap above threshold must fire");
                assert_eq!(e.cause, WakeCause::PollGap);
                assert_eq!(e.slept, Duration::from_millis(m_delta));
                assert_eq!(backoff.next_delay(), Duration::from_secs(1));
            } else {
                assert_eq!(edge, None);
            }
            // Immediate re-observation at identical timestamps never double-fires.
            assert_eq!(det.observe(wall, mono), None);
        }
    }
}

#[test]
fn formal_path_hysteresis_anti_flap_invariants_320() {
    let mut rng = SplitMix64(0x31FD_A602_0000_0002);
    let tiers = [
        PathTier::Lan,
        PathTier::Private,
        PathTier::Overlay,
        PathTier::Public,
        PathTier::Relay,
    ];
    for _ in 0..320 {
        let min_stay_s = rng.pick(&[10u64, 60, 180]);
        let better_ticks = rng.pick(&[1u32, 3, 6]);
        let policy = PathHysteresisPolicy {
            better_ticks_required: better_ticks,
            min_stay: Duration::from_secs(min_stay_s),
            rtt_margin_ms: rng.pick(&[0, 20, 50]),
            flaky_hold_initial: Duration::from_secs(30),
            flaky_hold_max: Duration::from_secs(300),
            flaky_window: Duration::from_secs(60),
        };
        let mut sel = PathSelector::new(policy);
        let mut now_ms = 0u64;
        let mut last_switch_ms = 0u64;
        let mut voluntary_promotions = 0u64;

        for _ in 0..80 {
            now_ms = now_ms.saturating_add(rng.range(40_000).max(1_000));
            let count = (rng.range(4) + 1) as usize;
            let mut samples = Vec::with_capacity(count);
            for idx in 0..count {
                let tier = tiers[idx.min(tiers.len() - 1)];
                let reachable = !rng.next_u64().is_multiple_of(3);
                let rtt_ms = reachable.then(|| rng.range(200) as u32);
                samples.push(PathSample {
                    index: idx,
                    tier,
                    reachable,
                    rtt_ms,
                });
            }
            let prev_active = sel.active();
            let prev_up =
                prev_active.is_some_and(|a| samples.iter().any(|s| s.index == a && s.reachable));
            let any_up = samples.iter().any(|s| s.reachable);

            let decision = sel.tick(&samples, now_ms);
            match decision {
                PathDecision::NoneAvailable => {
                    assert!(!any_up, "NoneAvailable only when all paths unreachable");
                    assert_eq!(sel.active(), None);
                }
                PathDecision::Selected { to } => {
                    assert!(prev_active.is_none());
                    assert!(samples.iter().any(|s| s.index == to && s.reachable));
                    last_switch_ms = now_ms;
                }
                PathDecision::Stay { active } => {
                    assert_eq!(Some(active), prev_active);
                    assert!(prev_up);
                }
                PathDecision::Promoted { from, to } => {
                    assert_eq!(Some(from), prev_active);
                    assert_ne!(from, to);
                    assert!(prev_up);
                    assert!(
                        now_ms.saturating_sub(last_switch_ms) >= min_stay_s * 1_000,
                        "promoted before min_stay"
                    );
                    assert!(samples.iter().any(|s| s.index == to && s.reachable));
                    voluntary_promotions += 1;
                    last_switch_ms = now_ms;
                }
                PathDecision::Failover {
                    from,
                    to,
                    flaky_hold,
                } => {
                    assert_eq!(Some(from), prev_active);
                    assert!(!prev_up, "failover only when active is unreachable");
                    assert!(samples.iter().any(|s| s.index == to && s.reachable));
                    if let Some(hold) = flaky_hold {
                        assert!(hold <= policy.flaky_hold_max);
                    }
                    last_switch_ms = now_ms;
                }
            }
        }
        // Anti-flap bound: voluntary promotions cannot exceed elapsed / min_stay + 1.
        let max_allowed = now_ms / (min_stay_s * 1_000) + 1;
        assert!(
            voluntary_promotions <= max_allowed,
            "promotions {voluntary_promotions} exceeded anti-flap bound {max_allowed}"
        );
    }
}

#[test]
fn formal_one_way_and_link_tick_invariants_320() {
    let mut rng = SplitMix64(0x31FD_A603_0000_0003);
    let tiers = [
        PathTier::Lan,
        PathTier::Private,
        PathTier::Overlay,
        PathTier::Public,
        PathTier::Relay,
    ];
    for _ in 0..320 {
        let policy = LinkPolicy {
            one_way_sweeps: rng.pick(&[1, 2, 3, 5]),
            recover_sweeps: rng.pick(&[1, 2, 3]),
            rx_stale_override: None,
            fail_deadline_override: None,
        };
        let mut tracker = LinkTracker::default();
        let mut now_ms = 0u64;
        let mut tx = 1u64;
        let mut rx = 1u64;

        for _ in 0..64 {
            now_ms = now_ms.saturating_add(rng.range(25_000).max(500));
            let tier = rng.pick(&tiers);
            let woke = rng.range(16) == 0;
            let reachable = rng.range(5) != 0;
            let reset_counters = rng.range(20) == 0;
            if reset_counters {
                tx = 0;
                rx = 0;
            } else {
                if rng.range(3) != 0 {
                    tx = tx.saturating_add(rng.range(5) + 1);
                }
                if rng.range(3) == 0 {
                    rx = rx.saturating_add(rng.range(5) + 1);
                }
            }
            let prev = tracker;
            let sample = LinkSample {
                now_ms,
                tier,
                reachable,
                tx_count: tx,
                rx_count: rx,
                woke,
            };
            let (next, verdict) = link_tick(&prev, sample, policy);
            assert_eq!(next.state, Some(verdict.state));
            assert_eq!(next.one_way_streak, verdict.one_way_streak);

            if woke {
                assert!(!verdict.incident, "wake must never file an outage incident");
                assert!(verdict.probe_now, "wake must trigger immediate probe");
                assert_ne!(verdict.state, LinkState::Severed);
                assert_eq!(
                    verdict.state,
                    if reachable {
                        LinkState::Unknown
                    } else {
                        LinkState::Waking
                    }
                );
            } else if !reachable {
                assert!(matches!(
                    verdict.state,
                    LinkState::Degraded | LinkState::Severed
                ));
                assert_eq!(verdict.incident, verdict.state == LinkState::Severed);
            } else if verdict.state == LinkState::OneWay {
                assert!(verdict.incident);
                // OneWay cannot be entered from Healthy/Unknown without tx advancing while rx stayed flat.
                if !matches!(prev.state, Some(LinkState::OneWay)) {
                    assert!(
                        verdict.one_way_streak > 0,
                        "entering OneWay requires tx advance with flat rx"
                    );
                }
            }

            // Tier deadline monotonicity invariant.
            let dl = LinkTierDeadlines::for_tier(tier);
            assert!(dl.handshake <= dl.rx_stale);

            tracker = next;
        }
    }
}
