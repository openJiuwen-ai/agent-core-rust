//! Vendored minimal network executor for the toollery port.
//!
//! Source of truth upstream: TaiChu `libs/taichu-network-executor`
//! (`ExecutorHttpClient` + `http_retry` + `reliability` + `diagnostics`).
//! Toollery only exercises a narrow slice of that crate for its remote
//! embedding calls, so this port vendors exactly that slice on top of plain
//! `reqwest`:
//!
//! - [`ExecutorHttpClient`] — request-building client whose managed
//!   executions cross a bounded retry boundary;
//! - [`HttpExecutionOptions`] / [`HttpRetryPolicy`] / [`RetryBackoff`] /
//!   [`NetworkRetryBudget`] / [`RetryPolicySource`] /
//!   [`HttpReplayAuthorization`] — the managed-execution contract;
//! - [`HttpDiagnosticsHandle`] — cloneable, redacted diagnostics that only
//!   expose stable counters / categories (never URLs, bodies or auth).
//!
//! Behaviour preserved from TaiChu (see
//! `docs/capabilities/toollery_plugin.md` → "Embedding 网络执行边界"):
//!
//! - each embedding batch is one logical HTTP operation with an absolute
//!   total deadline covering attempts and backoff (30 s);
//! - at most 3 physical attempts, backoff 500 ms / 1 s capped at 8 s,
//!   no jitter;
//! - only HTTP 429 (via the explicit status allowlist) and retryable
//!   transport failures start another attempt; 5xx stays one-shot;
//! - the JSON POST body is rebuilt per attempt; callers opt in through
//!   [`HttpReplayAuthorization::ExplicitReplaySafe`] (bounded
//!   at-least-once replay);
//! - provider response bodies, auth values and raw network errors never
//!   reach logs — failures surface only as stable status / category.
//!
//! Trimmed relative to TaiChu: WebSocket support, redirect policies,
//! cancellation tokens, proxy / DNS / TLS connection-level diagnostics and
//! the pluggable `HttpExecutor` transport trait are not used by toollery
//! and are not vendored. `ExecutorHttpClient::unmanaged` here always owns
//! its reqwest client.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Maximum physical attempts for any bounded retry policy.
pub const MAX_NETWORK_ATTEMPTS: u8 = 3;

// ---------------------------------------------------------------------------
// Reliability primitives (upstream: reliability.rs)
// ---------------------------------------------------------------------------

/// Stable source of the effective retry policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RetryPolicySource(&'static str);

impl RetryPolicySource {
    /// Stable marker for the implicit one-shot policy.
    pub const DEFAULT_ONE_SHOT: Self = Self("default_one_shot");

    /// Name the explicit policy owner.
    pub const fn explicit(value: &'static str) -> Self {
        Self(value)
    }

    /// Return the stable log value.
    pub const fn as_str(self) -> &'static str {
        self.0
    }
}

/// Exponential backoff with optional bounded jitter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RetryBackoff {
    initial: Duration,
    maximum: Duration,
    jitter_percent: u8,
}

impl RetryBackoff {
    /// No delay between attempts. Intended for one-shot policy and tests.
    pub const NONE: Self = Self {
        initial: Duration::ZERO,
        maximum: Duration::ZERO,
        jitter_percent: 0,
    };

    /// Create a bounded exponential backoff.
    ///
    /// Returns `None` when `maximum < initial` or jitter exceeds 50 %.
    pub fn new(initial: Duration, maximum: Duration, jitter_percent: u8) -> Option<Self> {
        if maximum < initial || jitter_percent > 50 {
            return None;
        }
        Some(Self {
            initial,
            maximum,
            jitter_percent,
        })
    }

    /// Return the wait before the given retry, where the first retry is `1`.
    pub fn delay(self, retry: u8) -> Duration {
        if retry == 0 || self.initial.is_zero() {
            return Duration::ZERO;
        }
        // Deterministic (no jitter) schedule: the vendored port pins
        // jitter_percent to 0, so the bounded-jitter step is a no-op.
        let shift = u32::from(retry.saturating_sub(1)).min(31);
        let factor = 1_u32 << shift;
        self.initial
            .checked_mul(factor)
            .unwrap_or(self.maximum)
            .min(self.maximum)
    }
}

/// Error returned by [`HttpRetryPolicy::new`] for invalid policies.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RetryPolicyError;

impl std::fmt::Display for RetryPolicyError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("invalid retry policy")
    }
}

impl std::error::Error for RetryPolicyError {}

/// Shared deadline and replay credits for one logical HTTP operation.
///
/// The first execution does not consume a replay credit. Every additional
/// attempt must acquire one.
#[derive(Clone, Debug)]
pub struct NetworkRetryBudget {
    deadline: Instant,
    replay_credits: usize,
    remaining_replays: Arc<std::sync::atomic::AtomicUsize>,
}

impl NetworkRetryBudget {
    /// Create a budget whose deadline starts now.
    pub fn new(total_timeout: Duration, replay_credits: usize) -> Self {
        Self::from_deadline(
            Instant::now()
                .checked_add(total_timeout)
                .unwrap_or_else(Instant::now),
            replay_credits,
        )
    }

    /// Create a budget that shares an existing absolute deadline.
    pub fn from_deadline(deadline: Instant, replay_credits: usize) -> Self {
        let replay_credits = replay_credits.min(usize::from(MAX_NETWORK_ATTEMPTS - 1));
        Self {
            deadline,
            replay_credits,
            remaining_replays: Arc::new(std::sync::atomic::AtomicUsize::new(replay_credits)),
        }
    }

    /// Return the absolute logical deadline.
    pub fn deadline(&self) -> Instant {
        self.deadline
    }

    /// Return the remaining replay credits.
    pub fn remaining_replays(&self) -> usize {
        self.remaining_replays
            .load(std::sync::atomic::Ordering::Acquire)
    }

    /// Return replay credits consumed by transport or outer semantic owners.
    pub fn consumed_replays(&self) -> usize {
        self.replay_credits
            .saturating_sub(self.remaining_replays())
    }

    /// Try to consume one replay credit for another physical attempt.
    fn try_acquire_replay(&self) -> bool {
        self.remaining_replays
            .fetch_update(
                std::sync::atomic::Ordering::AcqRel,
                std::sync::atomic::Ordering::Acquire,
                |remaining| remaining.checked_sub(1),
            )
            .is_ok()
    }
}

// ---------------------------------------------------------------------------
// Managed execution contract (upstream: http_retry.rs)
// ---------------------------------------------------------------------------

/// Semantic authorization to replay a fully constructed HTTP request.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HttpReplayAuthorization {
    /// Never replay this request.
    Never,
    /// Replay only when the transport proves no request bytes were written.
    PreWriteOnly,
    /// Replay a safe GET or HEAD request under the configured policy.
    SafeMethod,
    /// The protocol owner guarantees server-side deduplication.
    ProtocolDeduplicated,
    /// The semantic owner explicitly accepts bounded at-least-once replay.
    ExplicitReplaySafe,
}

/// Bounded per-execution HTTP retry policy.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HttpRetryPolicy {
    max_attempts: u8,
    backoff: RetryBackoff,
    retryable_statuses: Vec<u16>,
}

impl HttpRetryPolicy {
    /// Behavior-preserving policy that never starts a second attempt.
    pub const fn one_shot() -> Self {
        Self {
            max_attempts: 1,
            backoff: RetryBackoff::NONE,
            retryable_statuses: Vec::new(),
        }
    }

    /// Create a validated bounded policy.
    pub fn new(max_attempts: u8, backoff: RetryBackoff) -> Result<Self, RetryPolicyError> {
        if !(1..=MAX_NETWORK_ATTEMPTS).contains(&max_attempts) {
            return Err(RetryPolicyError);
        }
        Ok(Self {
            max_attempts,
            backoff,
            retryable_statuses: Vec::new(),
        })
    }

    /// Add an explicit response-status allowlist.
    pub fn with_retryable_statuses(
        mut self,
        statuses: impl IntoIterator<Item = u16>,
    ) -> Self {
        self.retryable_statuses = statuses
            .into_iter()
            .filter(|status| matches!(*status, 408 | 429 | 500 | 502 | 503 | 504))
            .collect();
        self.retryable_statuses.sort_unstable();
        self.retryable_statuses.dedup();
        self
    }

    /// Maximum attempts including the first.
    pub const fn max_attempts(&self) -> u8 {
        self.max_attempts
    }

    fn retries_status(&self, status: u16) -> bool {
        self.retryable_statuses.binary_search(&status).is_ok()
    }
}

impl Default for HttpRetryPolicy {
    fn default() -> Self {
        Self::one_shot()
    }
}

/// Shared inputs for one managed logical HTTP execution.
#[derive(Clone, Debug)]
pub struct HttpExecutionOptions {
    policy: HttpRetryPolicy,
    replay_authorization: HttpReplayAuthorization,
    policy_source: RetryPolicySource,
    budget: NetworkRetryBudget,
}

impl HttpExecutionOptions {
    /// Create explicit execution options.
    pub fn new(
        policy: HttpRetryPolicy,
        replay_authorization: HttpReplayAuthorization,
        policy_source: RetryPolicySource,
        budget: NetworkRetryBudget,
    ) -> Self {
        Self {
            policy,
            replay_authorization,
            policy_source,
            budget,
        }
    }

    /// Create a behavior-preserving one-shot execution.
    pub fn one_shot(total_timeout: Duration) -> Self {
        Self::new(
            HttpRetryPolicy::one_shot(),
            HttpReplayAuthorization::Never,
            RetryPolicySource::DEFAULT_ONE_SHOT,
            NetworkRetryBudget::new(total_timeout, 0),
        )
    }

    /// Return the shared budget for a protocol fallback owner.
    pub fn budget(&self) -> &NetworkRetryBudget {
        &self.budget
    }
}

// ---------------------------------------------------------------------------
// Redacted diagnostics (upstream: diagnostics.rs, trimmed)
// ---------------------------------------------------------------------------

/// Stable phase used to classify an outbound HTTP failure.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HttpFailurePhase {
    /// Resolving the direct target or selected proxy host.
    Dns,
    /// Opening the TCP socket to the direct target or selected proxy.
    TcpConnect,
    /// Negotiating the TLS session on the actual request connection.
    TlsHandshake,
    /// Establishing an HTTP CONNECT tunnel through the selected proxy.
    ProxyConnect,
    /// Waiting for the upstream HTTP response headers.
    ResponseHeaders,
    /// Reading the upstream response body or stream.
    Stream,
}

impl HttpFailurePhase {
    /// Return the stable log value required by outbound diagnostics.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dns => "dns",
            Self::TcpConnect => "tcp_connect",
            Self::TlsHandshake => "tls_handshake",
            Self::ProxyConnect => "proxy_connect",
            Self::ResponseHeaders => "response_headers",
            Self::Stream => "stream",
        }
    }
}

/// Non-sensitive category for an observed network-stage failure.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HttpNetworkErrorCategory {
    /// The configured stage budget expired.
    Timeout,
    /// Name resolution returned no usable address.
    NameNotFound,
    /// The remote endpoint refused the TCP connection.
    ConnectionRefused,
    /// The target network or host was unreachable.
    NetworkUnreachable,
    /// The peer reset an established connection.
    ConnectionReset,
    /// TLS certificate verification failed.
    Certificate,
    /// TLS negotiation failed for a reason other than certificate verification.
    TlsProtocol,
    /// A proxy rejected or malformed the CONNECT exchange.
    ProxyProtocol,
    /// An I/O failure did not fit a more stable category.
    Io,
    /// A transport failure could not be classified more precisely.
    Other,
}

impl HttpNetworkErrorCategory {
    /// Return the stable log value required by outbound diagnostics.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Timeout => "timeout",
            Self::NameNotFound => "name_not_found",
            Self::ConnectionRefused => "connection_refused",
            Self::NetworkUnreachable => "network_unreachable",
            Self::ConnectionReset => "connection_reset",
            Self::Certificate => "certificate",
            Self::TlsProtocol => "tls_protocol",
            Self::ProxyProtocol => "proxy_protocol",
            Self::Io => "io",
            Self::Other => "other",
        }
    }
}

/// Final result of one logical HTTP execution.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HttpLogicalOutcome {
    /// A response was returned to the consumer.
    ResponseReturned,
    /// Execution failed without returning a response.
    Failed,
    /// The logical total deadline expired.
    DeadlineExhausted,
}

impl HttpLogicalOutcome {
    /// Return the stable log value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ResponseReturned => "response_returned",
            Self::Failed => "failed",
            Self::DeadlineExhausted => "deadline_exhausted",
        }
    }
}

/// Stable reason why another attempt was not started.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HttpRetrySuppressionReason {
    /// The effective policy permits only one attempt.
    PolicyDisabled,
    /// The request owner did not authorize replay for this outcome.
    ReplayNotAuthorized,
    /// The failure or response is deterministic under the active policy.
    FailureNotRetryable,
    /// The per-execution attempt limit was reached.
    AttemptLimitReached,
    /// The shared replay budget was exhausted.
    RetryBudgetExhausted,
    /// The logical total deadline expired.
    DeadlineExhausted,
}

impl HttpRetrySuppressionReason {
    /// Return the stable log value.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PolicyDisabled => "policy_disabled",
            Self::ReplayNotAuthorized => "replay_not_authorized",
            Self::FailureNotRetryable => "failure_not_retryable",
            Self::AttemptLimitReached => "attempt_limit_reached",
            Self::RetryBudgetExhausted => "retry_budget_exhausted",
            Self::DeadlineExhausted => "deadline_exhausted",
        }
    }
}

/// Redacted observations that belong to one HTTP request.
#[non_exhaustive]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HttpRequestDiagnostics {
    /// Upstream HTTP status.
    pub response_status: Option<u16>,
    /// Request-progress phase that failed.
    pub failure_phase: Option<HttpFailurePhase>,
    /// Stable response-header or stream failure category.
    pub error: Option<HttpNetworkErrorCategory>,
}

/// Reliability summary for one logical HTTP operation.
#[non_exhaustive]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HttpLogicalDiagnostics {
    /// Stable source of the effective policy.
    pub policy_source: Option<RetryPolicySource>,
    /// Maximum attempts including the first attempt.
    pub max_attempts: u8,
    /// Attempts actually started by the logical executor.
    pub attempts_started: u8,
    /// Shared replay credits remaining at the latest observation.
    pub retry_budget_remaining: Option<usize>,
    /// Stable reason another attempt was suppressed.
    pub retry_suppressed_reason: Option<HttpRetrySuppressionReason>,
    /// Final logical outcome.
    pub final_outcome: Option<HttpLogicalOutcome>,
    /// Total elapsed time across attempts and backoff in milliseconds.
    pub total_elapsed_ms: Option<u64>,
}

/// Immutable combined view of request and reliability diagnostics.
#[non_exhaustive]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HttpDiagnosticsSnapshot {
    /// Request-level observations.
    pub request: HttpRequestDiagnostics,
    /// Logical reliability summary.
    pub logical: HttpLogicalDiagnostics,
}

/// Cloneable diagnostics handle updated by managed HTTP executions.
///
/// Clones share one state. The handle only ever contains redacted, stable
/// counters and categories.
#[derive(Clone, Debug)]
pub struct HttpDiagnosticsHandle {
    inner: Arc<Mutex<HttpDiagnosticsSnapshot>>,
}

impl Default for HttpDiagnosticsHandle {
    fn default() -> Self {
        Self {
            inner: Arc::new(Mutex::new(HttpDiagnosticsSnapshot::default())),
        }
    }
}

impl HttpDiagnosticsHandle {
    /// Create an empty diagnostics handle.
    pub fn new() -> Self {
        Self::default()
    }

    /// Return an immutable copy of the current redacted observations.
    pub fn snapshot(&self) -> HttpDiagnosticsSnapshot {
        self.inner
            .lock()
            .map(|snapshot| snapshot.clone())
            .unwrap_or_default()
    }

    fn update_logical(
        &self,
        update: impl FnOnce(&mut HttpLogicalDiagnostics),
    ) {
        if let Ok(mut snapshot) = self.inner.lock() {
            update(&mut snapshot.logical);
        }
    }

    fn update_request(
        &self,
        update: impl FnOnce(&mut HttpRequestDiagnostics),
    ) {
        if let Ok(mut snapshot) = self.inner.lock() {
            update(&mut snapshot.request);
        }
    }
}

// ---------------------------------------------------------------------------
// Execution errors (upstream: lib.rs, trimmed)
// ---------------------------------------------------------------------------

/// Stable classification of a managed HTTP execution failure.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HttpExecutionErrorKind {
    /// The transport failed to complete the request.
    Transport,
    /// The logical deadline expired.
    Timeout,
    /// The executor rejected the request before any attempt.
    Rejected,
}

/// Error returned by [`ExecutorHttpClient`] executions.
#[derive(Debug)]
pub struct HttpExecutionError {
    kind: HttpExecutionErrorKind,
    #[allow(dead_code)]
    transport: Option<reqwest::Error>,
}

impl HttpExecutionError {
    /// Wrap a transport failure.
    pub fn transport(error: reqwest::Error) -> Self {
        Self {
            kind: HttpExecutionErrorKind::Transport,
            transport: Some(error),
        }
    }

    /// A transport failure whose details were deliberately dropped.
    pub fn opaque_transport() -> Self {
        Self {
            kind: HttpExecutionErrorKind::Transport,
            transport: None,
        }
    }

    /// The executor refused to start the request.
    pub fn rejected() -> Self {
        Self {
            kind: HttpExecutionErrorKind::Rejected,
            transport: None,
        }
    }

    /// The logical deadline expired.
    pub fn timeout() -> Self {
        Self {
            kind: HttpExecutionErrorKind::Timeout,
            transport: None,
        }
    }

    /// Return the stable error kind.
    pub fn kind(&self) -> HttpExecutionErrorKind {
        self.kind
    }
}

impl std::fmt::Display for HttpExecutionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self.kind {
            HttpExecutionErrorKind::Transport => "http transport failure",
            HttpExecutionErrorKind::Timeout => "http deadline exceeded",
            HttpExecutionErrorKind::Rejected => "http request rejected",
        })
    }
}

impl std::error::Error for HttpExecutionError {}

// ---------------------------------------------------------------------------
// ExecutorHttpClient (upstream: lib.rs, trimmed to the managed surface)
// ---------------------------------------------------------------------------

/// Request-building client whose managed executions cross a bounded retry
/// boundary.
///
/// The builder methods return ordinary [`reqwest::RequestBuilder`]s; network
/// I/O for managed executions always goes through
/// [`ExecutorHttpClient::execute_managed`] with its explicit deadline, retry
/// budget and replay contract.
#[derive(Clone)]
pub struct ExecutorHttpClient {
    client: reqwest::Client,
    retry_enabled: bool,
}

impl ExecutorHttpClient {
    /// Preserve existing reqwest behavior while moving a caller onto the
    /// managed execution boundary.
    pub fn unmanaged(client: reqwest::Client) -> Self {
        Self {
            client,
            retry_enabled: false,
        }
    }

    /// Add opt-in managed retry support.
    ///
    /// Upstream this wraps the injected executor in a `RetryingHttpExecutor`;
    /// the vendored port performs the equivalent bounded retry loop inside
    /// [`Self::execute_managed`].
    pub fn with_retry_support(self) -> Self {
        Self {
            client: self.client,
            retry_enabled: true,
        }
    }

    /// Start building a request without executing it.
    pub fn request(
        &self,
        method: reqwest::Method,
        url: &str,
    ) -> reqwest::RequestBuilder {
        self.client.request(method, url)
    }

    /// Start building a GET request.
    pub fn get(&self, url: &str) -> reqwest::RequestBuilder {
        self.client.get(url)
    }

    /// Start building a POST request.
    pub fn post(&self, url: &str) -> reqwest::RequestBuilder {
        self.client.post(url)
    }

    /// Start building a PUT request.
    pub fn put(&self, url: &str) -> reqwest::RequestBuilder {
        self.client.put(url)
    }

    /// Start building a PATCH request.
    pub fn patch(&self, url: &str) -> reqwest::RequestBuilder {
        self.client.patch(url)
    }

    /// Start building a DELETE request.
    pub fn delete(&self, url: &str) -> reqwest::RequestBuilder {
        self.client.delete(url)
    }

    /// Execute a fully configured request builder once, without retry.
    pub async fn execute(
        &self,
        request: reqwest::RequestBuilder,
    ) -> Result<reqwest::Response, HttpExecutionError> {
        let request = request.build().map_err(HttpExecutionError::transport)?;
        self.client.execute(request).await.map_err(HttpExecutionError::transport)
    }

    /// Execute a request with an opt-in diagnostics handle (single attempt).
    pub async fn execute_with_diagnostics(
        &self,
        request: reqwest::RequestBuilder,
        diagnostics: HttpDiagnosticsHandle,
    ) -> Result<reqwest::Response, HttpExecutionError> {
        let request = request.build().map_err(HttpExecutionError::transport)?;
        diagnostics.update_logical(|logical| {
            logical.policy_source = Some(RetryPolicySource::DEFAULT_ONE_SHOT);
            logical.max_attempts = 1;
            logical.attempts_started = 1;
        });
        match self.client.execute(request).await {
            Ok(response) => {
                diagnostics.update_request(|request| {
                    request.response_status = Some(response.status().as_u16());
                });
                diagnostics
                    .update_logical(|logical| logical.final_outcome = Some(HttpLogicalOutcome::ResponseReturned));
                Ok(response)
            }
            Err(error) => {
                let category = classify_transport_error_kind(&error);
                let phase = failure_phase_for(&error);
                diagnostics.update_request(|request| {
                    request.failure_phase = Some(phase);
                    request.error = Some(category);
                });
                diagnostics
                    .update_logical(|logical| logical.final_outcome = Some(HttpLogicalOutcome::Failed));
                Err(HttpExecutionError::transport(error))
            }
        }
    }

    /// Execute with an explicit deadline, retry budget, and replay contract.
    ///
    /// Only meaningful on a client constructed with
    /// [`Self::with_retry_support`]; otherwise the request executes once and
    /// the options only feed the diagnostics baseline.
    pub async fn execute_managed(
        &self,
        request: reqwest::RequestBuilder,
        options: HttpExecutionOptions,
        diagnostics: HttpDiagnosticsHandle,
    ) -> Result<reqwest::Response, HttpExecutionError> {
        let request = request.build().map_err(HttpExecutionError::transport)?;
        let started = Instant::now();
        diagnostics.update_logical(|logical| {
            logical.policy_source = Some(options.policy_source);
            logical.max_attempts = options.policy.max_attempts;
        });

        if !self.retry_enabled {
            diagnostics.update_logical(|logical| {
                logical.attempts_started = 1;
                logical.retry_suppressed_reason = Some(HttpRetrySuppressionReason::PolicyDisabled);
            });
            let response = self
                .client
                .execute(request)
                .await
                .map_err(|error| {
                    diagnostics.update_request(|request| {
                        request.failure_phase = Some(HttpFailurePhase::ResponseHeaders);
                        request.error = Some(classify_transport_error_kind(&error));
                    });
                    diagnostics.update_logical(|logical| {
                        logical.final_outcome = Some(HttpLogicalOutcome::Failed);
                    });
                    HttpExecutionError::transport(error)
                })?;
            diagnostics.update_request(|request| {
                request.response_status = Some(response.status().as_u16());
            });
            diagnostics.update_logical(|logical| {
                logical.final_outcome = Some(HttpLogicalOutcome::ResponseReturned);
                logical.total_elapsed_ms =
                    Some(started.elapsed().as_millis() as u64);
            });
            return Ok(response);
        }

        let max_attempts = options.policy.max_attempts;
        let mut attempts_started: u8 = 0;
        let mut next_retry: u8 = 0;
        // `reqwest::Request` is not `Clone`; replayable requests (e.g. JSON
        // bodies) clone per attempt, a non-cloneable request gets exactly
        // one attempt before the replay path reports it as not rebuildable.
        let mut original: Option<reqwest::Request> = Some(request);
        loop {
            if Instant::now() >= options.budget.deadline() {
                diagnostics.update_logical(|logical| {
                    logical.attempts_started = attempts_started;
                    logical.retry_budget_remaining = Some(options.budget.remaining_replays());
                    logical.retry_suppressed_reason =
                        Some(HttpRetrySuppressionReason::DeadlineExhausted);
                    logical.final_outcome = Some(HttpLogicalOutcome::DeadlineExhausted);
                    logical.total_elapsed_ms = Some(started.elapsed().as_millis() as u64);
                });
                return Err(HttpExecutionError::timeout());
            }

            let attempt_request = match original
                .as_ref()
                .and_then(|request| request.try_clone())
                .or_else(|| original.take())
            {
                Some(attempt_request) => attempt_request,
                None => {
                    diagnostics.update_logical(|logical| {
                        logical.retry_suppressed_reason =
                            Some(HttpRetrySuppressionReason::ReplayNotAuthorized);
                        logical.final_outcome = Some(HttpLogicalOutcome::Failed);
                    });
                    return Err(HttpExecutionError::rejected());
                }
            };
            attempts_started += 1;
            diagnostics.update_logical(|logical| {
                logical.attempts_started = attempts_started;
                logical.retry_budget_remaining = Some(options.budget.remaining_replays());
            });

            match self.client.execute(attempt_request).await {
                Ok(response) => {
                    let status = response.status().as_u16();
                    diagnostics.update_request(|request| {
                        request.response_status = Some(status);
                    });
                    let retry_scheduled = options.policy.retries_status(status)
                        && attempts_started < max_attempts
                        && options.budget.try_acquire_replay()
                        && replay_permits_status_retry(options.replay_authorization);
                    if retry_scheduled {
                        next_retry += 1;
                        let backoff = options.policy.backoff.delay(next_retry);
                        if !sleep_bounded(backoff, options.budget.deadline()).await {
                            diagnostics.update_logical(|logical| {
                                logical.retry_suppressed_reason =
                                    Some(HttpRetrySuppressionReason::DeadlineExhausted);
                                logical.final_outcome =
                                    Some(HttpLogicalOutcome::DeadlineExhausted);
                                logical.total_elapsed_ms =
                                    Some(started.elapsed().as_millis() as u64);
                            });
                            return Err(HttpExecutionError::timeout());
                        }
                        continue;
                    } else if options.policy.retries_status(status) && attempts_started >= max_attempts {
                        diagnostics.update_logical(|logical| {
                            logical.retry_suppressed_reason =
                                Some(HttpRetrySuppressionReason::AttemptLimitReached);
                        });
                    }
                    diagnostics.update_logical(|logical| {
                        logical.final_outcome = Some(HttpLogicalOutcome::ResponseReturned);
                        logical.total_elapsed_ms =
                            Some(started.elapsed().as_millis() as u64);
                    });
                    return Ok(response);
                }
                Err(error) => {
                    let category = classify_transport_error_kind(&error);
                    diagnostics.update_request(|request| {
                        request.failure_phase = Some(failure_phase_for(&error));
                        request.error = Some(category);
                    });
                    let retry_scheduled = transport_failure_is_retryable(&error)
                        && replay_permits_failure_retry(options.replay_authorization, &error)
                        && attempts_started < max_attempts
                        && options.budget.try_acquire_replay();
                    if retry_scheduled {
                        next_retry += 1;
                        let backoff = options.policy.backoff.delay(next_retry);
                        if !sleep_bounded(backoff, options.budget.deadline()).await {
                            diagnostics.update_logical(|logical| {
                                logical.retry_suppressed_reason =
                                    Some(HttpRetrySuppressionReason::DeadlineExhausted);
                                logical.final_outcome =
                                    Some(HttpLogicalOutcome::DeadlineExhausted);
                                logical.total_elapsed_ms =
                                    Some(started.elapsed().as_millis() as u64);
                            });
                            return Err(HttpExecutionError::timeout());
                        }
                        continue;
                    }
                    diagnostics.update_logical(|logical| {
                        if attempts_started >= max_attempts {
                            logical.retry_suppressed_reason =
                                Some(HttpRetrySuppressionReason::AttemptLimitReached);
                        }
                        logical.final_outcome = Some(HttpLogicalOutcome::Failed);
                        logical.total_elapsed_ms =
                            Some(started.elapsed().as_millis() as u64);
                    });
                    return Err(HttpExecutionError::transport(error));
                }
            }
        }
    }
}

fn classify_transport_error_kind(error: &reqwest::Error) -> HttpNetworkErrorCategory {
    use std::error::Error as _;
    if error.is_timeout() {
        HttpNetworkErrorCategory::Timeout
    } else if error.is_connect() {
        HttpNetworkErrorCategory::ConnectionRefused
    } else if let Some(source) = error.source() {
        // Best-effort classification of the underlying I/O failure without
        // logging its message.
        let text = source.to_string().to_ascii_lowercase();
        if text.contains("dns") || text.contains("resolve") {
            HttpNetworkErrorCategory::NameNotFound
        } else if text.contains("unreachable") {
            HttpNetworkErrorCategory::NetworkUnreachable
        } else if text.contains("reset") {
            HttpNetworkErrorCategory::ConnectionReset
        } else if text.contains("certificate") {
            HttpNetworkErrorCategory::Certificate
        } else if text.contains("tls") {
            HttpNetworkErrorCategory::TlsProtocol
        } else {
            HttpNetworkErrorCategory::Io
        }
    } else {
        HttpNetworkErrorCategory::Other
    }
}

fn failure_phase_for(error: &reqwest::Error) -> HttpFailurePhase {
    if error.is_connect() {
        HttpFailurePhase::TcpConnect
    } else if error.is_timeout() {
        HttpFailurePhase::ResponseHeaders
    } else {
        HttpFailurePhase::Stream
    }
}

/// Only pre-write / transport-stage failures may start another attempt.
fn transport_failure_is_retryable(error: &reqwest::Error) -> bool {
    error.is_connect() || error.is_timeout() || error.is_request()
}

fn replay_permits_status_retry(authorization: HttpReplayAuthorization) -> bool {
    matches!(
        authorization,
        HttpReplayAuthorization::ExplicitReplaySafe
            | HttpReplayAuthorization::ProtocolDeduplicated
    )
}

fn replay_permits_failure_retry(
    authorization: HttpReplayAuthorization,
    error: &reqwest::Error,
) -> bool {
    match authorization {
        HttpReplayAuthorization::Never => false,
        // Connect failures prove no request bytes were written.
        HttpReplayAuthorization::PreWriteOnly => error.is_connect(),
        HttpReplayAuthorization::SafeMethod => error.is_connect(),
        HttpReplayAuthorization::ProtocolDeduplicated
        | HttpReplayAuthorization::ExplicitReplaySafe => true,
    }
}

/// Sleep for `delay` unless the deadline hits first; returns false on expiry.
async fn sleep_bounded(delay: Duration, deadline: Instant) -> bool {
    let now = Instant::now();
    if now >= deadline {
        return false;
    }
    let remaining = deadline - now;
    tokio::time::sleep(delay.min(remaining)).await;
    Instant::now() < deadline
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_backoff_doubles_and_caps() {
        let backoff =
            RetryBackoff::new(Duration::from_millis(500), Duration::from_secs(8), 0).unwrap();
        assert_eq!(backoff.delay(1), Duration::from_millis(500));
        assert_eq!(backoff.delay(2), Duration::from_secs(1));
        assert_eq!(backoff.delay(3), Duration::from_secs(2));
        assert_eq!(backoff.delay(10), Duration::from_secs(8));
        assert_eq!(backoff.delay(0), Duration::ZERO);
    }

    #[test]
    fn retry_backoff_rejects_invalid_ranges() {
        assert!(RetryBackoff::new(Duration::from_secs(2), Duration::from_secs(1), 0).is_none());
        assert!(RetryBackoff::new(Duration::from_millis(1), Duration::from_secs(1), 51).is_none());
    }

    #[test]
    fn retry_policy_filters_status_allowlist() {
        let policy = HttpRetryPolicy::new(3, RetryBackoff::NONE).unwrap();
        // A fresh policy has an empty allowlist: nothing is retryable yet.
        assert!(!policy.retries_status(429));
        assert!(!policy.retries_status(500));

        let with_5xx = policy.with_retryable_statuses([429, 500, 403]);
        assert!(with_5xx.retries_status(429));
        assert!(with_5xx.retries_status(500));
        // 403 is not a retryable status family upstream; it must be dropped.
        assert!(!with_5xx.retries_status(403));
    }

    #[test]
    fn retry_policy_rejects_out_of_range_attempts() {
        assert!(HttpRetryPolicy::new(0, RetryBackoff::NONE).is_err());
        assert!(HttpRetryPolicy::new(4, RetryBackoff::NONE).is_err());
        assert!(HttpRetryPolicy::new(3, RetryBackoff::NONE).is_ok());
    }

    #[test]
    fn retry_budget_caps_replay_credits() {
        let budget = NetworkRetryBudget::new(Duration::from_secs(30), 99);
        assert_eq!(budget.remaining_replays(), usize::from(MAX_NETWORK_ATTEMPTS - 1));
    }

    #[test]
    fn diagnostics_handle_clones_share_state() {
        let handle = HttpDiagnosticsHandle::new();
        let clone = handle.clone();
        handle.update_logical(|logical| logical.attempts_started = 2);
        assert_eq!(clone.snapshot().logical.attempts_started, 2);
    }
}
