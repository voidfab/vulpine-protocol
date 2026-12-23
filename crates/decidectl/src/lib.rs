//! decidectl: vulpine's client for a local typed-decision model on
//! the decision.v1 wire (`docs/contracts/decision.v1.md`).
//!
//! The shape is YunusPi's decision client, rule for rule:
//!
//! - **A cascade over models.** Entries are asked in order; the next one is
//!   asked only when this one is *rejected* — the model is refused (`404`, a
//!   `400` naming it), unreachable, timed out, faulty (`5xx`, `529`, auth),
//!   rate-limited past one retry, or its reply fails the decision.v1 guard
//!   (`DecisionAnswer::check_reply`). A request the server calls malformed
//!   (`422`, any other `4xx`) stops the cascade: the pack is wrong, and no
//!   other model will make it right.
//! - **A per-model breaker.** A fault opens the model's breaker for the
//!   cooldown (five minutes by default); calls in that window skip it without
//!   a request. After it, exactly ONE call probes the model; calls arriving
//!   while the probe is in flight skip it; the probe's result closes the
//!   breaker or opens it again. Backpressure (`429`) and a guard refusal are
//!   the model answering, not a fault.
//! - **One deadline over the whole cascade.** A voice turn has one budget (the
//!   follow-up window); an abstain is cheaper than a late answer, so running
//!   out of it abstains and the remaining entries are `NotTried`.
//! - **Identical in-flight calls share one request.** The shared call runs to
//!   its own deadline even if the caller that started it goes away.
//! - **Every skip carries a typed reason**, and an abstain names why.
//!
//! - **`/ready` once, at start.** `check_ready` reads each model's `/ready`
//!   gate when the adapter starts (never per turn); a model that is not ready
//!   starts with its breaker open, so the first turns skip it without a
//!   request and one probe reopens it after the cooldown. A `404` means the
//!   server has no readiness gate (kev.serve), not that it is cold: the model
//!   is ready and its identity is read from `/v1/models`.
//!   `read_ready` is the same read with the breakers left alone, for a caller
//!   that keeps the served identities current.
//!
//! - **A mirror beside the cascade**. `decide_mirrored` asks
//!   named entries on the same request at the same time as the cascade, each
//!   under its own timeout and through its own breaker, so two models answer
//!   one request and the answers can be paired. A mirror never changes the
//!   cascade's answer. An entry whose breaker is open is dropped, never queued,
//!   and an entry the cascade reaches is asked once: the cascade awaits the
//!   mirror's attempt instead of sending its own (`MirrorResult::Reused`).
//!
//! "Refines, never gates": every non-`Decided` outcome means the caller does
//! what it did before a model existed (the row goes to the brain).
//!
//! `Pack` builds the request from the question pack the way the scorer does, so
//! a live caller asks exactly what a measured run asked.
//! The cascade, breaker and guard rules are adapted, and changed, from <https://github.com/yunusemrejr/yunuspi>
//! (Copyright (c) 2026 YunusPi contributors, MIT).

mod breaker;
mod conformance;
mod http;
mod identity;
mod pack;
mod qualify;
mod state_fields;
mod wire;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use futures_util::future::{BoxFuture, FutureExt, Shared};
use serde::Serialize;
use vulpine_protocol::{DecisionAnswer, DecisionRequest};

pub use conformance::{
    check_reply, check_request, DescriptionRule, Divergence, ServerProfile, Severity,
};
pub use http::{dechunk, parse_response, Endpoint, HttpError, Response};
pub use identity::{
    check_answer_identity, check_answer_model, is_model_alias, trained_state_keys_from_ready,
    AnswerIdentity, ModelIdentity, ReadyReport, ServedEngine, STATE_KEY_ASSISTANT_LAST_SAID,
};
pub use pack::{
    last_said_tail, AssistantLastSaid, DecisionState, HomeDevice, Pack, HOME_DEVICE_NONE,
};
pub use qualify::{qualify_primary, QualificationError};
pub use state_fields::{
    round_to_fraction, round_to_step, trim_state_keep_tail, RawFields, StateChannel, StateFields,
    StateRecent, StateTiming, UNANSWERED_MAX,
};
pub use wire::{wire_body, WireOrder};

/// The largest reply read from a decision server (pastewhat's answer cap).
pub const MAX_REPLY_BYTES: usize = 4 * 1024 * 1024;

fn instant_after(base: Instant, dur: Duration) -> Instant {
    base.checked_add(dur)
        .or_else(|| base.checked_add(Duration::from_secs(86_400 * 365)))
        .unwrap_or(base)
}

/// One model in the cascade: a decision.v1 endpoint and the model name to ask
/// it for (it replaces the request's own `model`, which vulpine's pack leaves as
/// `local`).
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize)]
pub struct Entry {
    pub name: String,
    pub url: String,
    pub model: String,
}

#[derive(Debug, Clone)]
pub struct DecideConfig {
    pub entries: Vec<Entry>,
    /// The one budget over the whole cascade, from the call.
    pub deadline: Duration,
    /// An optional cap on one model's attempt, so a hung model leaves time
    /// for the next; `None` lets one attempt use whatever the deadline leaves.
    pub attempt_timeout: Option<Duration>,
    /// How long a faulted model is skipped before one probe may ask it again.
    pub breaker_cooldown: Duration,
    /// The probability-sum tolerance floor of the choice guard (decision.v1:
    /// 0.02: `check_choice` scales it up by the option count).
    pub guard_tolerance: f64,
    /// The key order requests go on the wire in. The default is
    /// the old alphabetical wire; a caller asking a pack's questions sets
    /// `Pack::wire_order`, the order the receipts asked in.
    pub wire_order: WireOrder,
}

impl DecideConfig {
    pub fn new(entries: Vec<Entry>) -> Self {
        DecideConfig {
            entries,
            deadline: Duration::from_secs(1),
            attempt_timeout: None,
            breaker_cooldown: Duration::from_secs(5 * 60),
            guard_tolerance: 0.02,
            wire_order: WireOrder::alpha(),
        }
    }
}

/// Why one model in the cascade did not decide.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SkipReason {
    /// Its breaker is open; not asked.
    BreakerOpen { retry_in_ms: u64 },
    /// Another call is probing it after its cooldown; not asked.
    ProbeInFlight,
    /// The server does not have this model (`404`, or a `400` naming it).
    ModelRejected { status: u16 },
    /// The server called the request malformed (`422`, other `4xx`). Stops the cascade.
    RequestRefused { status: u16 },
    /// `401` / `403`.
    Unauthorized { status: u16 },
    /// `429` again after one wait of `Retry-After` (or with none to wait).
    RateLimited { retry_after_ms: Option<u64> },
    /// `529` overloaded, or `503` not ready.
    Overloaded { status: u16 },
    /// Any other `5xx` (or an unexpected status).
    ServerError { status: u16 },
    /// Connect, write or read failed.
    Transport { error: String },
    /// Not HTTP, too large, or a `200` whose body is not a decision answer.
    InvalidResponse { error: String },
    /// A decision answer the decision.v1 guard refuses (`check_reply`).
    GuardRefused { question: String, reason: String },
    /// The reply named a different served model (or alias) than expected.
    IdentityMismatch { expected: String, actual: String },
    /// This model's attempt cap ran out; the cascade moved on.
    Timeout,
    /// The cascade's deadline ran out during (or before) this model.
    DeadlineExceeded,
    /// The cascade stopped before reaching this model.
    NotTried,
}

impl SkipReason {
    /// A fault opens the breaker; the model answering (even "busy" or a reply
    /// the guard refuses) does not.
    fn is_fault(&self) -> bool {
        matches!(
            self,
            SkipReason::ModelRejected { .. }
                | SkipReason::Unauthorized { .. }
                | SkipReason::Overloaded { .. }
                | SkipReason::ServerError { .. }
                | SkipReason::Transport { .. }
                | SkipReason::InvalidResponse { .. }
                | SkipReason::Timeout
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Skip {
    pub entry: String,
    #[serde(flatten)]
    pub reason: SkipReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AbstainReason {
    /// Every model was skipped.
    CascadeExhausted,
    /// A server refused the request itself; the pack is wrong for it.
    RequestRefused,
    /// The one deadline ran out.
    DeadlineExceeded,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Outcome {
    Decided {
        /// The cascade entry whose model answered.
        entry: String,
        /// The guarded reply.
        answer: DecisionAnswer,
        skips: Vec<Skip>,
        /// This call joined an identical one already in flight.
        shared: bool,
    },
    Abstained {
        reason: AbstainReason,
        skips: Vec<Skip>,
        shared: bool,
    },
}

impl Outcome {
    pub fn skips(&self) -> &[Skip] {
        match self {
            Outcome::Decided { skips, .. } | Outcome::Abstained { skips, .. } => skips,
        }
    }

    pub fn shared(&self) -> bool {
        match self {
            Outcome::Decided { shared, .. } | Outcome::Abstained { shared, .. } => *shared,
        }
    }

    fn mark_shared(mut self) -> Self {
        match &mut self {
            Outcome::Decided { shared, .. } | Outcome::Abstained { shared, .. } => *shared = true,
        }
        self
    }
}

/// What one mirror entry did beside the cascade.
#[derive(Debug, Clone, PartialEq)]
pub enum MirrorResult {
    /// The mirror's own attempt answered (the cascade did not reach it).
    Decided(DecisionAnswer),
    /// The mirror's own attempt failed; the reason is the cascade's skip
    /// vocabulary (running out of its own timeout is `Timeout`).
    Failed(SkipReason),
    /// Not asked: the entry's breaker is open or a probe holds it
    /// (`BreakerOpen`, `ProbeInFlight`), or no cascade entry has that name or
    /// it is named twice (`NotTried`). Dropped, never queued.
    Dropped(SkipReason),
    /// The cascade reached this entry and awaited the mirror's attempt
    /// instead of sending its own: one request, and the cascade's outcome
    /// carries its answer or its skip.
    Reused,
}

/// One mirror entry's report.
#[derive(Debug, Clone, PartialEq)]
pub struct MirrorReport {
    pub entry: String,
    pub result: MirrorResult,
    /// From the call's start to the mirror attempt's end (zero when dropped).
    pub elapsed: Duration,
}

type SharedAttempt = Shared<BoxFuture<'static, Result<DecisionAnswer, SkipReason>>>;

/// One mirror ask: the entry index and the attempt's end time, once it ends.
type AskedMirror = (usize, Arc<Mutex<Option<Duration>>>);

/// The mirror asks of one `decide_mirrored` call, still running
/// (each in its own task, to its own timeout) after the cascade's outcome.
pub struct PendingMirrors {
    started: Instant,
    reports: Vec<MirrorReport>,
    /// Per report: the entry index and the attempt's end time, when asked.
    asked: Vec<Option<AskedMirror>>,
    pre: HashMap<usize, SharedAttempt>,
    /// The asked entries the cascade reached (their answer is the cascade's).
    reached: Vec<usize>,
}

impl PendingMirrors {
    /// Wait for every mirror ask to end; one report per name, in order.
    pub async fn reports(self) -> Vec<MirrorReport> {
        let PendingMirrors {
            started,
            mut reports,
            asked,
            pre,
            reached,
        } = self;
        for (report, slot) in reports.iter_mut().zip(asked) {
            let Some((i, ended)) = slot else { continue };
            let result = pre[&i].clone().await;
            if !reached.contains(&i) {
                report.result = match result {
                    Ok(answer) => MirrorResult::Decided(answer),
                    Err(reason) => MirrorResult::Failed(reason),
                };
            }
            report.elapsed = ended.lock().unwrap().unwrap_or_else(|| started.elapsed());
        }
        reports
    }
}

#[derive(Debug)]
enum Breaker {
    Closed,
    Open { until: Instant },
    Probing(Arc<()>),
}

#[derive(Debug)]
enum Permit {
    Normal,
    Probe(Arc<()>),
}

type SharedOutcome = Shared<BoxFuture<'static, Outcome>>;

#[derive(Clone, Copy)]
struct Verification<'a> {
    catalog_primary: bool,
    verify_answer_identity: bool,
    served_revision: Option<&'a OnceLock<Option<String>>>,
}

struct Inner {
    config: DecideConfig,
    endpoints: Vec<Endpoint>,
    breakers: Vec<Mutex<Breaker>>,
    served_models: Vec<Mutex<Option<String>>>,
    in_flight: Mutex<HashMap<String, SharedOutcome>>,
}

/// Cheap to clone; clones share breakers and in-flight calls.
#[derive(Clone)]
pub struct DecideClient {
    inner: Arc<Inner>,
    catalog_primary: bool,
    verify_answer_identity: bool,
}

impl DecideClient {
    /// Refuses an empty cascade, a non-`http://` endpoint and a repeated name.
    pub fn new(config: DecideConfig) -> Result<Self, String> {
        if config.entries.is_empty() {
            return Err("the cascade has no entries".to_string());
        }
        if !config.guard_tolerance.is_finite() || !(0.0..=1.0).contains(&config.guard_tolerance) {
            return Err("guard_tolerance must be finite in 0..=1".to_string());
        }
        let mut endpoints = Vec::with_capacity(config.entries.len());
        for (i, entry) in config.entries.iter().enumerate() {
            if config.entries[..i].iter().any(|e| e.name == entry.name) {
                return Err(format!("entry name {:?} is used twice", entry.name));
            }
            endpoints.push(Endpoint::parse(&entry.url)?);
        }
        let breakers = config
            .entries
            .iter()
            .map(|_| Mutex::new(Breaker::Closed))
            .collect();
        let served_models = config.entries.iter().map(|_| Mutex::new(None)).collect();
        Ok(DecideClient {
            catalog_primary: false,
            verify_answer_identity: false,
            inner: Arc::new(Inner {
                config,
                endpoints,
                breakers,
                served_models,
                in_flight: Mutex::new(HashMap::new()),
            }),
        })
    }

    /// Require the configured primary's declared identity on every `/ready` read.
    /// Other entries retain legacy readiness and `/v1/models` discovery.
    #[must_use]
    pub fn with_catalog_primary(mut self) -> Self {
        self.catalog_primary = true;
        self
    }

    /// Verify every 200 answer's `model` against the entry's expected served identity.
    #[must_use]
    pub fn with_verify_answer_identity(mut self) -> Self {
        self.verify_answer_identity = true;
        self
    }

    /// Latest `/ready`-derived served model for `entry`, if known.
    pub fn served_model(&self, entry: &str) -> Option<String> {
        let i = self
            .inner
            .config
            .entries
            .iter()
            .position(|e| e.name == entry)?;
        self.inner.served_models[i].lock().unwrap().clone()
    }

    /// Check `answer.model` against the latest `/ready`-derived served model for `entry`.
    pub fn check_answer_identity(&self, entry: &str, answer: &DecisionAnswer) -> AnswerIdentity {
        let expected = self.served_model(entry);
        check_answer_model(&answer.model, expected.as_deref())
    }

    /// Read every model's `/ready` (same host and port as its decide path),
    /// concurrently, each under `timeout`. Anything but a `200` or a `404`
    /// (no readiness gate) opens that model's breaker for the
    /// cooldown. Call once, when the adapter starts.
    pub async fn check_ready(&self, timeout: Duration) -> Vec<ReadyReport> {
        let reports = self.read_ready(timeout).await;
        for (i, report) in reports.iter().enumerate() {
            if !report.ready {
                *self.inner.breakers[i].lock().unwrap() = Breaker::Open {
                    until: instant_after(Instant::now(), self.inner.config.breaker_cooldown),
                };
            }
        }
        reports
    }

    /// [`Self::check_ready`]'s read without touching a breaker, for a caller that re-reads the
    /// served identities while the cascade runs (a helper swapped under it). The live asks' faults stay the
    /// breakers' only input.
    pub async fn read_ready(&self, timeout: Duration) -> Vec<ReadyReport> {
        let reads = self
            .inner
            .config
            .entries
            .iter()
            .enumerate()
            .map(|(i, entry)| {
                let endpoint = self.inner.endpoints[i].at("/ready");
                let models = self.inner.endpoints[i].at("/v1/models");
                async move {
                    let (status, error, body) = match tokio::time::timeout(
                        timeout,
                        http::get(&endpoint, 64 * 1024),
                    )
                    .await
                    {
                        Ok(Ok(reply)) => (Some(reply.status), None, reply.body),
                        Ok(Err(http::HttpError::Transport(e) | http::HttpError::Malformed(e))) => {
                            (None, Some(e), Vec::new())
                        }
                        Err(_) => (
                            None,
                            Some(format!("no answer in {} ms", timeout.as_millis())),
                            Vec::new(),
                        ),
                    };
                    // A 404 is "no `/ready` here", not cold.
                    let ready = matches!(status, Some(200 | 404));
                    let ready_body: &[u8] = if status == Some(200) { &body } else { &[] };
                    let ready_json = serde_json::from_slice::<serde_json::Value>(ready_body).ok();
                    let served = ready_json.as_ref().and_then(ServedEngine::from_ready);
                    let pinned = i == 0 && self.catalog_primary;
                    let identity = if pinned {
                        qualify::catalog_identity(status, ready_body, &entry.model).ok()
                    } else if ready {
                        identity::ready_identity(ready_body, &models, &entry.model, timeout).await
                    } else {
                        None
                    };
                    let ready = ready && (!pinned || identity.is_some());
                    let trained_state_keys = if ready {
                        ready_json
                            .as_ref()
                            .map(identity::trained_state_keys_from_ready)
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    *self.inner.served_models[i].lock().unwrap() = if ready {
                        identity.as_ref().and_then(|id| id.model.clone())
                    } else {
                        None
                    };
                    ReadyReport {
                        entry: entry.name.clone(),
                        ready,
                        status,
                        error,
                        identity,
                        served,
                        trained_state_keys,
                    }
                }
            });
        futures_util::future::join_all(reads).await
    }

    /// Ask the cascade. `request_id` (the turn id) rides `X-Request-Id`; a
    /// call that joins an identical in-flight one shares that call's id.
    pub async fn decide(&self, request: DecisionRequest, request_id: Option<String>) -> Outcome {
        self.decide_within(request, request_id, self.inner.config.deadline)
            .await
    }

    /// `decide` under this call's own budget (the gateway's follow-up window,
    /// which a loadout sets per bind) in place of the config's `deadline`.
    pub async fn decide_within(
        &self,
        request: DecisionRequest,
        request_id: Option<String>,
        budget: Duration,
    ) -> Outcome {
        self.ask(request, None, request_id, budget).await
    }

    /// `decide` with the body in `order` in place of the config's
    /// `wire_order` — the adapter keeps each stdin line's own order.
    pub async fn decide_ordered(
        &self,
        request: DecisionRequest,
        order: WireOrder,
        request_id: Option<String>,
    ) -> Outcome {
        let budget = self.inner.config.deadline;
        self.ask(request, Some(order), request_id, budget).await
    }

    fn verification(&self) -> Verification<'static> {
        Verification {
            catalog_primary: self.catalog_primary,
            verify_answer_identity: self.verify_answer_identity,
            served_revision: None,
        }
    }

    /// Return the winning response's build identifier, never a cached
    /// readiness value. Callers requiring a pinned build must reject None.
    /// Do not coalesce with unverified calls: the caller owns this future
    /// and can drop the entire speculative request at the final transcript.
    pub async fn decide_with_revision(
        &self,
        request: &DecisionRequest,
        order: &WireOrder,
    ) -> (Outcome, Option<String>) {
        let revision = OnceLock::new();
        let mode = Verification {
            catalog_primary: self.catalog_primary,
            verify_answer_identity: true,
            served_revision: Some(&revision),
        };
        let deadline = instant_after(Instant::now(), self.inner.config.deadline);
        let outcome = self
            .inner
            .cascade(request, order, None, deadline, mode)
            .await;
        (outcome, revision.into_inner().flatten())
    }

    /// `decide_within`, with each entry named in `mirror` asked
    /// on the same request (and the same `request_id`) beside the cascade.
    /// Each mirror runs under `mirror_timeout`, not the cascade's budget, and
    /// through its entry's breaker (a fault opens it; an open breaker drops
    /// the mirror without a request). The cascade's outcome is what
    /// `decide_within` would give: when it reaches a mirrored entry it awaits
    /// the mirror's attempt in place of its own, so the entry is asked once.
    /// A mirrored call never joins (or is joined by) an identical in-flight
    /// call. The outcome comes back as soon as the cascade ends; the mirrors'
    /// reports (in `mirror`'s order) from [`PendingMirrors::reports`].
    pub async fn decide_mirrored(
        &self,
        request: DecisionRequest,
        request_id: Option<String>,
        budget: Duration,
        mirror: &[String],
        mirror_timeout: Duration,
    ) -> (Outcome, PendingMirrors) {
        let started = Instant::now();
        let deadline = instant_after(started, budget);
        let request = Arc::new(request);
        let entries = &self.inner.config.entries;
        let mut reports: Vec<MirrorReport> = Vec::with_capacity(mirror.len());
        // Per report: the entry index and the attempt's end time, when asked.
        let mut asked: Vec<Option<AskedMirror>> = Vec::new();
        let mut pre: HashMap<usize, SharedAttempt> = HashMap::new();
        for name in mirror {
            let dropped = |reason| MirrorReport {
                entry: name.clone(),
                result: MirrorResult::Dropped(reason),
                elapsed: Duration::ZERO,
            };
            let Some(i) = entries.iter().position(|e| &e.name == name) else {
                reports.push(dropped(SkipReason::NotTried));
                asked.push(None);
                continue;
            };
            if pre.contains_key(&i) {
                reports.push(dropped(SkipReason::NotTried));
                asked.push(None);
                continue;
            }
            let permit = match self.inner.acquire(i) {
                Ok(permit) => permit,
                Err(reason) => {
                    reports.push(dropped(reason));
                    asked.push(None);
                    continue;
                }
            };
            let inner = self.inner.clone();
            let body = Arc::clone(&request);
            let id = request_id.clone();
            let ended = Arc::new(Mutex::new(None));
            let ended_task = Arc::clone(&ended);
            let own_deadline = instant_after(Instant::now(), mirror_timeout);
            let mode = self.verification();
            let task = tokio::spawn(async move {
                let order = inner.config.wire_order.clone();
                let result = inner
                    .attempt(i, &body, &order, id.as_deref(), own_deadline, mode)
                    .await
                    // The mirror's deadline is its own timeout: a fault.
                    .map_err(|reason| match reason {
                        SkipReason::DeadlineExceeded => SkipReason::Timeout,
                        other => other,
                    });
                inner.settle(i, permit, result.as_ref().err());
                *ended_task.lock().unwrap() = Some(started.elapsed());
                result
            });
            let attempt = async move {
                task.await.unwrap_or_else(|e| {
                    Err(SkipReason::Transport {
                        error: format!("the mirror task ended: {e}"),
                    })
                })
            }
            .boxed()
            .shared();
            pre.insert(i, attempt);
            reports.push(MirrorReport {
                entry: name.clone(),
                result: MirrorResult::Reused,
                elapsed: Duration::ZERO,
            });
            asked.push(Some((i, ended)));
        }
        let order = self.inner.config.wire_order.clone();
        let mode = self.verification();
        let (outcome, reached) = self
            .inner
            .cascade_with(
                &request,
                &order,
                request_id.as_deref(),
                deadline,
                &pre,
                mode,
            )
            .await;
        let pending = PendingMirrors {
            started,
            reports,
            asked,
            pre,
            reached,
        };
        (outcome, pending)
    }

    async fn ask(
        &self,
        request: DecisionRequest,
        order: Option<WireOrder>,
        request_id: Option<String>,
        budget: Duration,
    ) -> Outcome {
        let deadline = instant_after(Instant::now(), budget);
        // The body as it goes out (the order is part of the question), so
        // two calls share one request only when they would send the same.
        let key = wire_body(
            &request,
            order.as_ref().unwrap_or(&self.inner.config.wire_order),
        )
        .map(|body| String::from_utf8_lossy(&body).into_owned())
        .unwrap_or_default();
        let (call, joined) = {
            let mut in_flight = self.inner.in_flight.lock().unwrap();
            if let Some(call) = in_flight.get(&key) {
                (call.clone(), true)
            } else {
                // Spawned while the map is locked, so the task's own removal
                // (below) always comes after this insert.
                let inner = self.inner.clone();
                let task_key = key.clone();
                let mode = self.verification();
                let task = tokio::spawn(async move {
                    let order = order.as_ref().unwrap_or(&inner.config.wire_order);
                    let outcome = inner
                        .cascade(&request, order, request_id.as_deref(), deadline, mode)
                        .await;
                    inner.in_flight.lock().unwrap().remove(&task_key);
                    outcome
                });
                let call = async move {
                    task.await.unwrap_or(Outcome::Abstained {
                        reason: AbstainReason::CascadeExhausted,
                        skips: Vec::new(),
                        shared: false,
                    })
                }
                .boxed()
                .shared();
                in_flight.insert(key, call.clone());
                (call, false)
            }
        };
        if !joined {
            return call.await;
        }
        match tokio::time::timeout_at(deadline.into(), call).await {
            Ok(outcome) => outcome.mark_shared(),
            Err(_) => Outcome::Abstained {
                reason: AbstainReason::DeadlineExceeded,
                skips: Vec::new(),
                shared: true,
            },
        }
    }
}

impl Inner {
    async fn cascade(
        &self,
        request: &DecisionRequest,
        order: &WireOrder,
        request_id: Option<&str>,
        deadline: Instant,
        mode: Verification<'_>,
    ) -> Outcome {
        self.cascade_with(request, order, request_id, deadline, &HashMap::new(), mode)
            .await
            .0
    }

    async fn cascade_with(
        &self,
        request: &DecisionRequest,
        order: &WireOrder,
        request_id: Option<&str>,
        deadline: Instant,
        pre: &HashMap<usize, SharedAttempt>,
        mode: Verification<'_>,
    ) -> (Outcome, Vec<usize>) {
        let mut skips: Vec<Skip> = Vec::new();
        let mut reached: Vec<usize> = Vec::new();
        for (i, entry) in self.config.entries.iter().enumerate() {
            let stop = if Instant::now() >= deadline {
                Some((
                    SkipReason::DeadlineExceeded,
                    AbstainReason::DeadlineExceeded,
                ))
            } else if let Some(attempt) = pre.get(&i) {
                reached.push(i);
                let result = tokio::time::timeout_at(deadline.into(), attempt.clone())
                    .await
                    .unwrap_or(Err(SkipReason::DeadlineExceeded));
                match result {
                    Ok(answer) => {
                        return (
                            Outcome::Decided {
                                entry: entry.name.clone(),
                                answer,
                                skips,
                                shared: false,
                            },
                            reached,
                        )
                    }
                    Err(SkipReason::DeadlineExceeded) => Some((
                        SkipReason::DeadlineExceeded,
                        AbstainReason::DeadlineExceeded,
                    )),
                    Err(reason @ SkipReason::RequestRefused { .. }) => {
                        Some((reason, AbstainReason::RequestRefused))
                    }
                    Err(reason) => {
                        skips.push(Skip {
                            entry: entry.name.clone(),
                            reason,
                        });
                        None
                    }
                }
            } else {
                match self.enter(i) {
                    Err(reason) => {
                        skips.push(Skip {
                            entry: entry.name.clone(),
                            reason,
                        });
                        continue;
                    }
                    Ok(permit) => {
                        let result = self
                            .attempt(i, request, order, request_id, deadline, mode)
                            .await;
                        permit.finish(result.as_ref().err());
                        match result {
                            Ok(answer) => {
                                return (
                                    Outcome::Decided {
                                        entry: entry.name.clone(),
                                        answer,
                                        skips,
                                        shared: false,
                                    },
                                    reached,
                                )
                            }
                            Err(SkipReason::DeadlineExceeded) => Some((
                                SkipReason::DeadlineExceeded,
                                AbstainReason::DeadlineExceeded,
                            )),
                            Err(reason @ SkipReason::RequestRefused { .. }) => {
                                Some((reason, AbstainReason::RequestRefused))
                            }
                            Err(reason) => {
                                skips.push(Skip {
                                    entry: entry.name.clone(),
                                    reason,
                                });
                                None
                            }
                        }
                    }
                }
            };
            if let Some((reason, why)) = stop {
                skips.push(Skip {
                    entry: entry.name.clone(),
                    reason,
                });
                skips.extend(self.config.entries[i + 1..].iter().map(|e| Skip {
                    entry: e.name.clone(),
                    reason: SkipReason::NotTried,
                }));
                return (
                    Outcome::Abstained {
                        reason: why,
                        skips,
                        shared: false,
                    },
                    reached,
                );
            }
        }
        (
            Outcome::Abstained {
                reason: AbstainReason::CascadeExhausted,
                skips,
                shared: false,
            },
            reached,
        )
    }

    async fn attempt(
        &self,
        i: usize,
        request: &DecisionRequest,
        order: &WireOrder,
        request_id: Option<&str>,
        deadline: Instant,
        mode: Verification<'_>,
    ) -> Result<DecisionAnswer, SkipReason> {
        let entry = &self.config.entries[i];
        let pinned = i == 0 && mode.catalog_primary;
        let ready_model = self.served_models[i].lock().unwrap().clone();
        let mut asked = request.clone();
        asked.model = identity::resolve_asked_model(
            pinned,
            &entry.model,
            ready_model.as_deref(),
            &request.model,
        );
        let body = wire_body(&asked, order).map_err(|e| SkipReason::InvalidResponse {
            error: format!("request did not serialise: {e}"),
        })?;
        let capped = self
            .config
            .attempt_timeout
            .map(|cap| instant_after(Instant::now(), cap))
            .filter(|cap| *cap < deadline);
        let attempt_deadline = capped.unwrap_or(deadline);
        let out_of_time = || {
            if capped.is_some() {
                SkipReason::Timeout
            } else {
                SkipReason::DeadlineExceeded
            }
        };
        let mut waited = false;
        loop {
            let reply = tokio::time::timeout_at(
                attempt_deadline.into(),
                http::post_json(&self.endpoints[i], &body, request_id, MAX_REPLY_BYTES),
            )
            .await
            .map_err(|_| out_of_time())?
            .map_err(|e| match e {
                http::HttpError::Transport(error) => SkipReason::Transport { error },
                http::HttpError::Malformed(error) => SkipReason::InvalidResponse { error },
            })?;
            match reply.status {
                200 => {
                    let answer: DecisionAnswer =
                        serde_json::from_slice(&reply.body).map_err(|e| {
                            SkipReason::InvalidResponse {
                                error: format!("not a decision answer: {e}"),
                            }
                        })?;
                    answer
                        .check_reply(&asked, self.config.guard_tolerance)
                        .map_err(|(question, reason)| SkipReason::GuardRefused {
                            question,
                            reason: reason.to_string(),
                        })?;
                    if mode.verify_answer_identity || pinned {
                        let expected = if pinned {
                            Some(entry.model.as_str())
                        } else {
                            ready_model.as_deref()
                        };
                        identity::verify_answer_model(&answer.model, expected).map_err(
                            |(expected, actual)| SkipReason::IdentityMismatch { expected, actual },
                        )?;
                    }
                    if let Some(sink) = mode.served_revision {
                        let _ = sink.set(reply.revision().map(str::to_owned));
                    }
                    return Ok(answer);
                }
                429 => {
                    let retry_after = reply
                        .header("retry-after")
                        .and_then(|v| v.trim().parse::<f64>().ok())
                        .filter(|s| s.is_finite() && (0.0..=86_400.0).contains(s))
                        .and_then(|s| Duration::try_from_secs_f64(s).ok());
                    let skip = SkipReason::RateLimited {
                        retry_after_ms: retry_after
                            .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX)),
                    };
                    match retry_after {
                        Some(wait)
                            if !waited
                                && Instant::now()
                                    .checked_add(wait)
                                    .is_some_and(|at| at < attempt_deadline) =>
                        {
                            waited = true;
                            tokio::time::sleep(wait).await;
                        }
                        _ => return Err(skip),
                    }
                }
                404 => return Err(SkipReason::ModelRejected { status: 404 }),
                400 if !asked.model.is_empty()
                    && String::from_utf8_lossy(&reply.body).contains(&asked.model) =>
                {
                    return Err(SkipReason::ModelRejected { status: 400 })
                }
                401 | 403 => {
                    return Err(SkipReason::Unauthorized {
                        status: reply.status,
                    })
                }
                503 | 529 => {
                    return Err(SkipReason::Overloaded {
                        status: reply.status,
                    })
                }
                status @ 400..=499 => return Err(SkipReason::RequestRefused { status }),
                status => return Err(SkipReason::ServerError { status }),
            }
        }
    }
}
