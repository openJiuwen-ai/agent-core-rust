//! The port of `openjiuwen/core/memory/external/mem0_provider.py` (303 lines) —
//! a [`MemoryProvider`] backed by the mem0 service.
//!
//! It exposes three tools to the model (`mem0_search` / `mem0_profile` /
//! `mem0_conclude`), a `prefetch`/`sync_turn` turn hook, and a
//! [`queue_prefetch`](Mem0MemoryProvider::queue_prefetch) warm-up path, all
//! guarded by a consecutive-failure circuit breaker. The backend calls go
//! through the injected [`Mem0Client`] seam (D8) rather than the `mem0ai` SDK.
//!
//! # Divergences (documented)
//!
//! 1. **No `mem0ai` SDK.** Upstream's `_get_client` imports
//!    `mem0.AsyncMemoryClient` and raises `RuntimeError` when the import fails.
//!    The port holds an injected [`Mem0Client`] and, when none was injected,
//!    lazily builds the [`HttpMem0Client`] from the API key — so upstream's
//!    "SDK missing" arm cannot happen and is dropped.
//! 2. **`_client_call` disappears.** Upstream reflects the method off the
//!    client object (`getattr`) and awaits the result only if it is awaitable
//!    (the SDK ships both a sync and an async client). [`Mem0Client`]'s three
//!    methods are `async`, so every call site is direct.
//! 3. **Config moves to the constructor.** Upstream's `initialize(**kwargs)`
//!    also accepts `api_key`, `agent_id` and `rerank`. The port's ABC
//!    `initialize` carries only [`ProviderCallContext`]'s three ids, so only
//!    `user_id` is read from the call — `api_key` / `agent_id` / `rerank` are
//!    constructor parameters (upstream's `__init__` takes the same three).
//! 4. **`initialize`'s `ValueError` becomes `Err`.** This is the provider that
//!    uses the port's error channel (`provider.rs` divergence 3) rather than
//!    encoding the failure in a JSON answer.
//! 5. **`prefetch`'s `top_k` / `rerank` kwargs are gone** — the ABC has no
//!    kwargs. The port uses upstream's defaults (`top_k = 5`, `rerank =
//!    self.rerank`). [`queue_prefetch`](Mem0MemoryProvider::queue_prefetch) is
//!    not on the ABC and stays a mem0-only method, so it keeps its `top_k`.
//! 6. **`args.get("top_k", 10)` reads through `as_i64`.** A JSON `null` would
//!    make upstream's `int(None)` raise; the port falls back to the default
//!    (and a negative value saturates at 0, since the trait takes a `usize`).
//! 7. **`json.dumps` separators.** serde_json emits `{"a":1}` where Python
//!    writes `{"a": 1}`; key order is preserved on both sides.
//! 8. **`time.monotonic()` → `std::time::Instant`, `asyncio.create_task` +
//!    `wait_for` → `tokio::spawn` + `JoinHandle::abort` + `timeout`.**

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde_json::{json, Map, Value};
use tokio::task::JoinHandle;

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};

use super::mem0_client::{HttpMem0Client, Mem0Client};
use super::provider::{MemoryProvider, ProviderCallContext, SystemPromptBlock};

/// `_BREAKER_THRESHOLD` (`:16`) — consecutive failures before the breaker opens.
pub const BREAKER_THRESHOLD: usize = 5;

/// `_BREAKER_COOLDOWN_SECS` (`:17`) — how long an open breaker stays open.
pub const BREAKER_COOLDOWN_SECONDS: f64 = 120.0;

/// `prefetch` / `queue_prefetch`'s default `top_k` (`:187`, `:201`).
pub const DEFAULT_PREFETCH_TOP_K: usize = 5;

/// `mem0_search`'s default `top_k` (`:257`).
pub const DEFAULT_SEARCH_TOP_K: usize = 10;

/// The `top_k` ceiling every path clamps to (`:187`, `:201`, `:257`).
pub const MAX_TOP_K: usize = 50;

/// `PROFILE_SCHEMA` (`:19`).
pub fn profile_schema() -> Value {
    json!({
        "name": "mem0_profile",
        "description": (
            "Retrieve all stored memories about the user — preferences, facts, \
             project context. Fast, no reranking. Use at conversation start."
        ),
        "parameters": {"type": "object", "properties": {}, "required": []},
    })
}

/// `SEARCH_SCHEMA` (`:28`).
pub fn search_schema() -> Value {
    json!({
        "name": "mem0_search",
        "description": (
            "Search memories by meaning. Returns relevant facts ranked by similarity. \
             Set rerank=true for higher accuracy on important queries."
        ),
        "parameters": {
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": "What to search for."},
                "rerank": {
                    "type": "boolean",
                    "description": "Enable reranking for precision (default: false)."
                },
                "top_k": {
                    "type": "integer",
                    "description": "Max results (default: 10, max: 50)."
                },
            },
            "required": ["query"],
        },
    })
}

/// `CONCLUDE_SCHEMA` (`:45`).
pub fn conclude_schema() -> Value {
    json!({
        "name": "mem0_conclude",
        "description": (
            "Store a durable fact about the user. Stored verbatim (no LLM extraction). \
             Use for explicit preferences, corrections, or decisions."
        ),
        "parameters": {
            "type": "object",
            "properties": {
                "conclusion": {"type": "string", "description": "The fact to store."},
            },
            "required": ["conclusion"],
        },
    })
}

/// Python `Mem0MemoryProvider` (`mem0_provider.py:59`).
pub struct Mem0MemoryProvider {
    /// `_api_key` — mutable: `initialize` may replace it (`:94`).
    api_key: Mutex<String>,
    /// `_user_id`.
    user_id: Mutex<String>,
    /// `_agent_id`.
    agent_id: Mutex<String>,
    /// `_rerank`.
    rerank: AtomicBool,
    /// `_client` — injected, or the lazily built [`HttpMem0Client`] (`:75`).
    client: Mutex<Option<Arc<dyn Mem0Client>>>,
    /// `_initialized`.
    initialized: AtomicBool,
    /// `_consecutive_failures` (`:77`).
    consecutive_failures: AtomicUsize,
    /// `_breaker_open_until`, in `time.monotonic()`'s role (`:78`).
    breaker_open_until: Mutex<Instant>,
    /// `_prefetch_task` (`:79`).
    prefetch_task: Mutex<Option<JoinHandle<()>>>,
}

impl Default for Mem0MemoryProvider {
    fn default() -> Self {
        Self::new("", "", "", false)
    }
}

impl Mem0MemoryProvider {
    /// `__init__` (`:62`) — upstream's four keyword parameters, plus nothing
    /// else (divergence 3).
    pub fn new(
        api_key: impl Into<String>,
        user_id: impl Into<String>,
        agent_id: impl Into<String>,
        rerank: bool,
    ) -> Self {
        Self {
            api_key: Mutex::new(api_key.into()),
            user_id: Mutex::new(user_id.into()),
            agent_id: Mutex::new(agent_id.into()),
            rerank: AtomicBool::new(rerank),
            client: Mutex::new(None),
            initialized: AtomicBool::new(false),
            consecutive_failures: AtomicUsize::new(0),
            breaker_open_until: Mutex::new(Instant::now()),
            prefetch_task: Mutex::new(None),
        }
    }

    /// Inject the backend (divergence 1) — the port's stand-in for upstream's
    /// tests patching `_get_client`.
    pub fn with_client(self, client: Arc<dyn Mem0Client>) -> Self {
        *self.client.lock().expect("lock") = Some(client);
        self
    }

    /// `_get_client` (`:105`) — the injected client, else the lazily built
    /// REST one (upstream's `ImportError` arm is gone, divergence 1).
    fn get_client(&self) -> Arc<dyn Mem0Client> {
        let mut slot = self.client.lock().expect("lock");
        if let Some(client) = slot.as_ref() {
            return Arc::clone(client);
        }
        let api_key = self.api_key.lock().expect("lock").clone();
        let client: Arc<dyn Mem0Client> = Arc::new(HttpMem0Client::new(api_key, None));
        *slot = Some(Arc::clone(&client));
        client
    }

    /// `_read_filters` (`:126`) — `user_id`, plus `agent_id` when it is set.
    fn read_filters(&self) -> Map<String, Value> {
        let mut filters = Map::new();
        filters.insert(
            "user_id".to_string(),
            Value::from(self.user_id.lock().expect("lock").as_str()),
        );
        let agent_id = self.agent_id.lock().expect("lock").clone();
        if !agent_id.is_empty() {
            filters.insert("agent_id".to_string(), Value::from(agent_id));
        }
        filters
    }

    /// `_write_filters` (`:132`) — `user_id` and `agent_id`, both always.
    fn write_filters(&self) -> Map<String, Value> {
        let mut filters = Map::new();
        filters.insert(
            "user_id".to_string(),
            Value::from(self.user_id.lock().expect("lock").as_str()),
        );
        filters.insert(
            "agent_id".to_string(),
            Value::from(self.agent_id.lock().expect("lock").as_str()),
        );
        filters
    }

    /// `_is_breaker_open` (`:143`) — an elapsed cooldown clears the count.
    fn is_breaker_open(&self) -> bool {
        if self.consecutive_failures.load(Ordering::SeqCst) < BREAKER_THRESHOLD {
            return false;
        }
        if Instant::now() >= *self.breaker_open_until.lock().expect("lock") {
            self.consecutive_failures.store(0, Ordering::SeqCst);
            return false;
        }
        true
    }

    /// `_record_success` (`:151`).
    fn record_success(&self) {
        self.consecutive_failures.store(0, Ordering::SeqCst);
    }

    /// `_record_failure` (`:154`) — the fifth failure opens the breaker.
    fn record_failure(&self) {
        let failures = self.consecutive_failures.fetch_add(1, Ordering::SeqCst) + 1;
        if failures >= BREAKER_THRESHOLD {
            *self.breaker_open_until.lock().expect("lock") =
                Instant::now() + Duration::from_secs_f64(BREAKER_COOLDOWN_SECONDS);
            log::warn!(
                "[Mem0MemoryProvider] Circuit breaker opened after {} failures. Cooldown: {}s",
                failures,
                BREAKER_COOLDOWN_SECONDS
            );
        }
    }

    /// `queue_prefetch` (`:175`) — fire-and-forget warm-up. `top_k` is
    /// upstream's `kwargs.get("top_k", 5)` (divergence 5).
    pub async fn queue_prefetch(self: &Arc<Self>, query: &str, top_k: Option<usize>) {
        if query.is_empty() || self.is_breaker_open() {
            return;
        }
        let top_k = top_k.unwrap_or(DEFAULT_PREFETCH_TOP_K).min(MAX_TOP_K);
        let this = Arc::clone(self);
        let query = query.to_string();
        let handle = tokio::spawn(async move {
            let rerank = this.rerank.load(Ordering::SeqCst);
            let client = this.get_client();
            match client
                .search(&query, &this.read_filters(), rerank, top_k)
                .await
            {
                Ok(_) => this.record_success(),
                Err(error) => {
                    this.record_failure();
                    log::debug!("Mem0 queue_prefetch failed: {error}");
                }
            }
        });
        // Upstream overwrites `_prefetch_task` too — a prior task keeps running.
        *self.prefetch_task.lock().expect("lock") = Some(handle);
    }

    /// `mem0_profile` (`:244`) — every stored memory, one per line.
    async fn handle_profile(&self) -> Result<String, BaseError> {
        let client = self.get_client();
        let response = client.get_all(&self.read_filters()).await?;
        let items = unwrap_results(&response);
        self.record_success();
        if items.is_empty() {
            return Ok(json!({"result": "No memories stored yet."}).to_string());
        }
        let lines: Vec<&str> = items
            .iter()
            .filter_map(|item| item.get("memory").and_then(Value::as_str))
            .filter(|line| !line.is_empty())
            .collect();
        Ok(json!({"result": lines.join("\n"), "count": lines.len()}).to_string())
    }

    /// `mem0_search` (`:253`).
    async fn handle_search(&self, args: &Map<String, Value>) -> Result<String, BaseError> {
        let query = args.get("query").and_then(Value::as_str).unwrap_or("");
        if query.is_empty() {
            return Ok(json!({"error": "Missing required parameter: query"}).to_string());
        }
        // Divergence 6 — `int(args.get("top_k", 10))` via `as_i64`, `min(…, 50)`.
        let top_k = read_top_k(args.get("top_k"), DEFAULT_SEARCH_TOP_K);
        let rerank = args.get("rerank").and_then(Value::as_bool).unwrap_or(false);
        let client = self.get_client();
        let response = client
            .search(query, &self.read_filters(), rerank, top_k)
            .await?;
        let items = unwrap_results(&response);
        self.record_success();
        if items.is_empty() {
            return Ok(json!({"result": "No relevant memories found."}).to_string());
        }
        let payload: Vec<Value> = items
            .iter()
            .map(|item| {
                json!({
                    "memory": item.get("memory").cloned().unwrap_or(Value::from("")),
                    "score": item.get("score").cloned().unwrap_or(Value::from(0)),
                })
            })
            .collect();
        Ok(json!({"results": payload, "count": payload.len()}).to_string())
    }

    /// `mem0_conclude` (`:273`) — stored verbatim, `infer=False`.
    async fn handle_conclude(&self, args: &Map<String, Value>) -> Result<String, BaseError> {
        let conclusion = args.get("conclusion").and_then(Value::as_str).unwrap_or("");
        if conclusion.is_empty() {
            return Ok(json!({"error": "Missing required parameter: conclusion"}).to_string());
        }
        let messages = vec![json!({"role": "user", "content": conclusion})];
        let client = self.get_client();
        client
            .add(&messages, &self.write_filters(), Some(false))
            .await?;
        self.record_success();
        Ok(json!({"result": "Fact stored."}).to_string())
    }
}

#[async_trait]
impl MemoryProvider for Mem0MemoryProvider {
    /// `name` (`:82`).
    fn name(&self) -> &str {
        "mem0"
    }

    /// `is_initialized` (`:86`).
    fn is_initialized(&self) -> bool {
        self.initialized.load(Ordering::SeqCst)
    }

    /// `is_available` (`:89`) — "an API key is configured".
    fn is_available(&self) -> bool {
        !self.api_key.lock().expect("lock").is_empty()
    }

    /// `initialize(**kwargs)` (`:92`) — only `user_id` comes from the call
    /// (divergence 3); a missing API key is the `Err` arm (divergence 4).
    async fn initialize(&self, ctx: &ProviderCallContext) -> Result<(), BaseError> {
        if let Some(user_id) = &ctx.user_id {
            *self.user_id.lock().expect("lock") = user_id.clone();
        }
        if self.api_key.lock().expect("lock").is_empty() {
            return Err(config_error(
                "Mem0 API key is required. Provide api_key in provider initialization.",
            ));
        }
        self.initialized.store(true, Ordering::SeqCst);
        Ok(())
    }

    /// `system_prompt_block` (`:167`) — a plain string upstream, so
    /// [`SystemPromptBlock::Text`].
    fn system_prompt_block(&self) -> SystemPromptBlock {
        SystemPromptBlock::Text(format!(
            "# Mem0 Memory\nActive. User: {}.\nUse mem0_search to find memories, \
             mem0_conclude to store facts, mem0_profile for a full overview.",
            self.user_id.lock().expect("lock")
        ))
    }

    /// `get_tool_schemas` (`:164`) — profile, search, conclude, in that order.
    fn get_tool_schemas(&self) -> Vec<Value> {
        vec![profile_schema(), search_schema(), conclude_schema()]
    }

    /// `handle_tool_call` (`:237`) — the breaker short-circuits first, then any
    /// failure is encoded as `{"error": …}` (`:287`).
    async fn handle_tool_call(
        &self,
        tool_name: &str,
        args: &Map<String, Value>,
    ) -> Result<String, BaseError> {
        if self.is_breaker_open() {
            return Ok(json!({
                "error": "Mem0 API temporarily unavailable (multiple consecutive failures). \
                          Will retry automatically."
            })
            .to_string());
        }

        let dispatch = match tool_name {
            "mem0_profile" => self.handle_profile().await,
            "mem0_search" => self.handle_search(args).await,
            "mem0_conclude" => self.handle_conclude(args).await,
            other => Ok(json!({"error": format!("Unknown tool: {other}")}).to_string()),
        };

        match dispatch {
            Ok(answer) => Ok(answer),
            Err(error) => {
                self.record_failure();
                Ok(json!({"error": error.to_string()}).to_string())
            }
        }
    }

    /// `prefetch` (`:196`) — the `## Mem0 Memory` block, or `""` on any miss.
    async fn prefetch(&self, query: &str, _ctx: &ProviderCallContext) -> Result<String, BaseError> {
        if query.is_empty() || self.is_breaker_open() {
            return Ok(String::new());
        }
        let rerank = self.rerank.load(Ordering::SeqCst);
        let client = self.get_client();
        let response = match client
            .search(query, &self.read_filters(), rerank, DEFAULT_PREFETCH_TOP_K)
            .await
        {
            Ok(response) => response,
            Err(error) => {
                self.record_failure();
                log::debug!("Mem0 prefetch failed: {error}");
                return Ok(String::new());
            }
        };
        let items = unwrap_results(&response);
        if items.is_empty() {
            self.record_success();
            return Ok(String::new());
        }
        let lines: Vec<&str> = items
            .iter()
            .filter_map(|item| item.get("memory").and_then(Value::as_str))
            .filter(|line| !line.is_empty())
            .collect();
        self.record_success();
        if lines.is_empty() {
            return Ok(String::new());
        }
        Ok(format!(
            "## Mem0 Memory\n{}",
            lines
                .iter()
                .map(|line| format!("- {line}"))
                .collect::<Vec<_>>()
                .join("\n")
        ))
    }

    /// `sync_turn` (`:223`) — the user/assistant pair, verbatim-ish.
    async fn sync_turn(
        &self,
        user_msg: &str,
        assistant_msg: &str,
        _ctx: &ProviderCallContext,
    ) -> Result<(), BaseError> {
        if self.is_breaker_open() || user_msg.is_empty() || assistant_msg.is_empty() {
            return Ok(());
        }
        let messages = vec![
            json!({"role": "user", "content": user_msg}),
            json!({"role": "assistant", "content": assistant_msg}),
        ];
        let client = self.get_client();
        match client.add(&messages, &self.write_filters(), None).await {
            Ok(_) => self.record_success(),
            Err(error) => {
                self.record_failure();
                log::warn!("Mem0 sync failed: {error}");
            }
        }
        Ok(())
    }

    /// `shutdown` (`:291`) — cancel the warm-up, drop the client, uninitialise.
    async fn shutdown(&self) -> Result<(), BaseError> {
        // The guard is dropped before the await below, so the future stays `Send`.
        let task = self.prefetch_task.lock().expect("lock").take();
        if let Some(handle) = task {
            if !handle.is_finished() {
                handle.abort();
                // Upstream waits 2s for the cancellation; an aborted task is
                // done immediately, but the wait is kept (divergence 8).
                let _ = tokio::time::timeout(Duration::from_secs(2), handle).await;
            }
        }
        *self.client.lock().expect("lock") = None;
        self.initialized.store(false, Ordering::SeqCst);
        Ok(())
    }
}

/// `_unwrap_results` (`:136`) — `{"results": […]}` or a bare list, else empty.
fn unwrap_results(response: &Value) -> Vec<&Value> {
    match response {
        Value::Object(map) => map
            .get("results")
            .and_then(Value::as_array)
            .map(|items| items.iter().collect())
            .unwrap_or_default(),
        Value::Array(items) => items.iter().collect(),
        _ => Vec::new(),
    }
}

/// `min(int(args.get("top_k", default)), 50)` — divergence 6.
fn read_top_k(value: Option<&Value>, default: usize) -> usize {
    let raw = value.and_then(Value::as_i64).unwrap_or(default as i64);
    raw.min(MAX_TOP_K as i64).max(0) as usize
}

/// The missing-API-key failure (divergence 4) —
/// `MEMORY_SET_CONFIG_EXECUTION_ERROR` with `config_type = "mem0_api_key"`.
fn config_error(message: impl Into<String>) -> BaseError {
    let message = message.into();
    StatusCodeTemplate::new(StatusCode::MemorySetConfigExecutionError)
        .with("config_type", Value::from("mem0_api_key"))
        .with("error_msg", Value::from(message.clone()))
        .build(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One recorded backend call. Filters are sorted key/value pairs so
    /// assertions do not depend on insertion order.
    #[derive(Clone, Debug, PartialEq)]
    enum Call {
        Add {
            messages: Vec<Value>,
            filters: Vec<(String, String)>,
            infer: Option<bool>,
        },
        GetAll {
            filters: Vec<(String, String)>,
        },
        Search {
            query: String,
            filters: Vec<(String, String)>,
            rerank: bool,
            top_k: usize,
        },
    }

    /// Upstream's `FakeMem0Client` (`test_mem0_provider.py:14`), plus a failure
    /// switch for the breaker cases.
    #[derive(Default)]
    struct FakeMem0Client {
        calls: Mutex<Vec<Call>>,
        search_answer: Mutex<Value>,
        get_all_answer: Mutex<Value>,
        failing: AtomicBool,
    }

    impl FakeMem0Client {
        fn new() -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                search_answer: Mutex::new(json!({
                    "results": [{"memory": "remember this", "score": 0.9}]
                })),
                get_all_answer: Mutex::new(json!({
                    "results": [{"memory": "hello"}, {"memory": "world"}]
                })),
                failing: AtomicBool::new(false),
            }
        }

        fn failing() -> Self {
            let client = Self::new();
            client.failing.store(true, Ordering::SeqCst);
            client
        }

        fn with_search_answer(self, answer: Value) -> Self {
            *self.search_answer.lock().expect("lock") = answer;
            self
        }

        fn with_get_all_answer(self, answer: Value) -> Self {
            *self.get_all_answer.lock().expect("lock") = answer;
            self
        }

        fn record(&self, call: Call) {
            self.calls.lock().expect("lock").push(call);
        }

        fn calls(&self) -> Vec<Call> {
            self.calls.lock().expect("lock").clone()
        }

        fn answer(&self, value: Value) -> Result<Value, BaseError> {
            if self.failing.load(Ordering::SeqCst) {
                return Err(config_error("mem0 is down"));
            }
            Ok(value)
        }
    }

    fn sorted(filters: &Map<String, Value>) -> Vec<(String, String)> {
        let mut pairs: Vec<(String, String)> = filters
            .iter()
            .map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_string()))
            .collect();
        pairs.sort();
        pairs
    }

    #[async_trait]
    impl Mem0Client for FakeMem0Client {
        async fn add(
            &self,
            messages: &[Value],
            filters: &Map<String, Value>,
            infer: Option<bool>,
        ) -> Result<Value, BaseError> {
            self.record(Call::Add {
                messages: messages.to_vec(),
                filters: sorted(filters),
                infer,
            });
            self.answer(json!({"ok": true}))
        }

        async fn get_all(&self, filters: &Map<String, Value>) -> Result<Value, BaseError> {
            self.record(Call::GetAll {
                filters: sorted(filters),
            });
            let answer = self.get_all_answer.lock().expect("lock").clone();
            self.answer(answer)
        }

        async fn search(
            &self,
            query: &str,
            filters: &Map<String, Value>,
            rerank: bool,
            top_k: usize,
        ) -> Result<Value, BaseError> {
            self.record(Call::Search {
                query: query.to_string(),
                filters: sorted(filters),
                rerank,
                top_k,
            });
            let answer = self.search_answer.lock().expect("lock").clone();
            self.answer(answer)
        }
    }

    fn provider() -> Mem0MemoryProvider {
        Mem0MemoryProvider::new("k", "u1", "", false)
    }

    fn with_fake(fake: &Arc<FakeMem0Client>) -> Mem0MemoryProvider {
        Mem0MemoryProvider::new("k", "u1", "", false)
            .with_client(Arc::clone(fake) as Arc<dyn Mem0Client>)
    }

    fn args(pairs: &[(&str, Value)]) -> Map<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.clone()))
            .collect()
    }

    fn answer(payload: &str) -> Value {
        serde_json::from_str(payload).expect("json")
    }

    // ---- name / availability / initialize ----

    #[test]
    fn the_name_is_mem0() {
        assert_eq!(provider().name(), "mem0");
    }

    #[test]
    fn availability_needs_an_api_key() {
        assert!(provider().is_available());
        assert!(!Mem0MemoryProvider::new("", "u1", "", false).is_available());
        assert!(!Mem0MemoryProvider::default().is_available());
    }

    #[test]
    fn the_provider_starts_uninitialized() {
        assert!(!provider().is_initialized());
    }

    #[tokio::test]
    async fn initialize_without_an_api_key_is_an_error() {
        // `test_initialize_requires_api_key` — upstream raises ValueError.
        let provider = Mem0MemoryProvider::new("", "u1", "", false);
        let error = provider
            .initialize(&ProviderCallContext::new())
            .await
            .expect_err("no api key");
        assert!(error.to_string().contains("Mem0 API key is required"));
        assert!(!provider.is_initialized());
    }

    #[tokio::test]
    async fn initialize_takes_the_user_id_from_the_call_context() {
        let provider = provider();
        provider
            .initialize(&ProviderCallContext::new().with_user_id("u2"))
            .await
            .expect("initialize");
        assert!(provider.is_initialized());
        assert_eq!(*provider.user_id.lock().expect("lock"), "u2");
    }

    #[tokio::test]
    async fn initialize_keeps_the_constructor_user_id_without_a_context_id() {
        let provider = provider();
        provider
            .initialize(&ProviderCallContext::new())
            .await
            .expect("initialize");
        assert_eq!(*provider.user_id.lock().expect("lock"), "u1");
    }

    #[tokio::test]
    async fn shutdown_clears_the_initialized_flag_and_the_client() {
        let fake = Arc::new(FakeMem0Client::new());
        let provider = with_fake(&fake);
        provider
            .initialize(&ProviderCallContext::new())
            .await
            .expect("initialize");
        // Force the client to be built, so the drop is observable.
        let _ = provider.get_client();

        provider.shutdown().await.expect("shutdown");

        assert!(!provider.is_initialized());
        assert!(provider.client.lock().expect("lock").is_none());
    }

    // ---- schemas & prompt ----

    #[test]
    fn the_system_prompt_block_names_the_user() {
        let block = provider().system_prompt_block();
        let text = block.as_text().expect("text");
        assert!(text.starts_with("# Mem0 Memory\nActive. User: u1."));
        assert!(text.contains("mem0_search"));
    }

    #[test]
    fn the_tool_schemas_are_profile_search_conclude_in_order() {
        let schemas = provider().get_tool_schemas();
        let names: Vec<&str> = schemas
            .iter()
            .map(|schema| schema["name"].as_str().expect("name"))
            .collect();
        assert_eq!(names, ["mem0_profile", "mem0_search", "mem0_conclude"]);
    }

    #[test]
    fn only_search_and_conclude_declare_required_parameters() {
        assert_eq!(profile_schema()["parameters"]["required"], json!([]));
        assert_eq!(search_schema()["parameters"]["required"], json!(["query"]));
        assert_eq!(
            conclude_schema()["parameters"]["required"],
            json!(["conclusion"])
        );
    }

    // ---- prefetch ----

    #[tokio::test]
    async fn prefetch_returns_the_mem0_block() {
        // `test_prefetch_direct_search_for_rail_usage`.
        let fake = Arc::new(FakeMem0Client::new());
        let provider = with_fake(&fake);
        provider
            .initialize(&ProviderCallContext::new())
            .await
            .expect("initialize");

        let text = provider
            .prefetch("who am I", &ProviderCallContext::new())
            .await
            .expect("prefetch");

        assert!(text.contains("## Mem0 Memory"), "{text}");
        assert!(text.contains("- remember this"), "{text}");
        assert_eq!(
            fake.calls(),
            vec![Call::Search {
                query: "who am I".to_string(),
                filters: vec![("user_id".to_string(), "u1".to_string())],
                rerank: false,
                top_k: DEFAULT_PREFETCH_TOP_K,
            }]
        );
    }

    #[tokio::test]
    async fn prefetch_reads_the_agent_id_when_it_is_set() {
        let fake = Arc::new(FakeMem0Client::new());
        let provider = Mem0MemoryProvider::new("k", "u1", "a1", false)
            .with_client(Arc::clone(&fake) as Arc<dyn Mem0Client>);
        provider
            .initialize(&ProviderCallContext::new())
            .await
            .expect("initialize");

        provider
            .prefetch("q", &ProviderCallContext::new())
            .await
            .expect("prefetch");

        match &fake.calls()[0] {
            Call::Search { filters, .. } => assert_eq!(
                filters,
                &vec![
                    ("agent_id".to_string(), "a1".to_string()),
                    ("user_id".to_string(), "u1".to_string()),
                ]
            ),
            other => panic!("expected a search, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn prefetch_without_a_query_never_calls_the_backend() {
        let fake = Arc::new(FakeMem0Client::new());
        let provider = with_fake(&fake);
        assert_eq!(
            provider
                .prefetch("", &ProviderCallContext::new())
                .await
                .expect("prefetch"),
            ""
        );
        assert!(fake.calls().is_empty());
    }

    #[tokio::test]
    async fn prefetch_with_no_hits_is_empty() {
        let fake = Arc::new(FakeMem0Client::new().with_search_answer(json!({"results": []})));
        let provider = with_fake(&fake);
        assert_eq!(
            provider
                .prefetch("q", &ProviderCallContext::new())
                .await
                .expect("prefetch"),
            ""
        );
    }

    #[tokio::test]
    async fn prefetch_swallows_a_backend_failure() {
        let fake = Arc::new(FakeMem0Client::failing());
        let provider = with_fake(&fake);
        assert_eq!(
            provider
                .prefetch("q", &ProviderCallContext::new())
                .await
                .expect("prefetch"),
            ""
        );
        assert_eq!(provider.consecutive_failures.load(Ordering::SeqCst), 1);
    }

    // ---- sync_turn ----

    #[tokio::test]
    async fn sync_turn_pushes_user_and_assistant_messages() {
        // `test_sync_turn_pushes_user_and_assistant_messages`.
        let fake = Arc::new(FakeMem0Client::new());
        let provider = Mem0MemoryProvider::new("k", "u1", "a1", false)
            .with_client(Arc::clone(&fake) as Arc<dyn Mem0Client>);
        provider
            .initialize(&ProviderCallContext::new())
            .await
            .expect("initialize");

        provider
            .sync_turn("u-msg", "a-msg", &ProviderCallContext::new())
            .await
            .expect("sync_turn");

        match &fake.calls()[0] {
            Call::Add {
                messages,
                filters,
                infer,
            } => {
                assert_eq!(messages[0]["role"], json!("user"));
                assert_eq!(messages[0]["content"], json!("u-msg"));
                assert_eq!(messages[1]["role"], json!("assistant"));
                assert_eq!(
                    filters,
                    &vec![
                        ("agent_id".to_string(), "a1".to_string()),
                        ("user_id".to_string(), "u1".to_string()),
                    ]
                );
                // Divergence 4 — `sync_turn` leaves `infer` to the backend.
                assert_eq!(*infer, None);
            }
            other => panic!("expected an add, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn sync_turn_skips_an_empty_message() {
        let fake = Arc::new(FakeMem0Client::new());
        let provider = with_fake(&fake);
        provider
            .sync_turn("u", "", &ProviderCallContext::new())
            .await
            .expect("sync_turn");
        assert!(fake.calls().is_empty());
    }

    #[tokio::test]
    async fn sync_turn_swallows_a_backend_failure() {
        let fake = Arc::new(FakeMem0Client::failing());
        let provider = with_fake(&fake);
        provider
            .sync_turn("u", "a", &ProviderCallContext::new())
            .await
            .expect("sync_turn");
        assert_eq!(provider.consecutive_failures.load(Ordering::SeqCst), 1);
    }

    // ---- tools ----

    #[tokio::test]
    async fn handle_tool_call_search_and_conclude() {
        // `test_handle_tool_call_search_and_conclude`.
        let fake = Arc::new(FakeMem0Client::new());
        let provider = Mem0MemoryProvider::new("k", "u1", "a1", false)
            .with_client(Arc::clone(&fake) as Arc<dyn Mem0Client>);
        provider
            .initialize(&ProviderCallContext::new())
            .await
            .expect("initialize");

        let search_out = provider
            .handle_tool_call(
                "mem0_search",
                &args(&[("query", json!("x")), ("top_k", json!(2))]),
            )
            .await
            .expect("search");
        let search_data = answer(&search_out);
        assert_eq!(search_data["count"], json!(1));
        assert_eq!(search_data["results"][0]["memory"], json!("remember this"));
        assert_eq!(search_data["results"][0]["score"], json!(0.9));

        let conclude_out = provider
            .handle_tool_call("mem0_conclude", &args(&[("conclusion", json!("new fact"))]))
            .await
            .expect("conclude");
        assert_eq!(answer(&conclude_out)["result"], json!("Fact stored."));

        assert_eq!(
            fake.calls(),
            vec![
                Call::Search {
                    query: "x".to_string(),
                    filters: vec![
                        ("agent_id".to_string(), "a1".to_string()),
                        ("user_id".to_string(), "u1".to_string()),
                    ],
                    rerank: false,
                    top_k: 2,
                },
                Call::Add {
                    messages: vec![json!({"role": "user", "content": "new fact"})],
                    filters: vec![
                        ("agent_id".to_string(), "a1".to_string()),
                        ("user_id".to_string(), "u1".to_string()),
                    ],
                    infer: Some(false),
                },
            ]
        );
    }

    #[tokio::test]
    async fn profile_lists_every_memory() {
        let fake = Arc::new(FakeMem0Client::new());
        let provider = with_fake(&fake);
        provider
            .initialize(&ProviderCallContext::new())
            .await
            .expect("initialize");

        let out = provider
            .handle_tool_call("mem0_profile", &args(&[]))
            .await
            .expect("profile");

        let data = answer(&out);
        assert_eq!(data["result"], json!("hello\nworld"));
        assert_eq!(data["count"], json!(2));
    }

    #[tokio::test]
    async fn profile_with_no_memories_says_so() {
        let fake = Arc::new(FakeMem0Client::new().with_get_all_answer(json!({"results": []})));
        let provider = with_fake(&fake);
        let out = provider
            .handle_tool_call("mem0_profile", &args(&[]))
            .await
            .expect("profile");
        assert_eq!(answer(&out)["result"], json!("No memories stored yet."));
    }

    #[tokio::test]
    async fn search_requires_a_query() {
        let fake = Arc::new(FakeMem0Client::new());
        let provider = with_fake(&fake);
        let out = provider
            .handle_tool_call("mem0_search", &args(&[]))
            .await
            .expect("search");
        assert_eq!(
            answer(&out)["error"],
            json!("Missing required parameter: query")
        );
        assert!(fake.calls().is_empty());
    }

    #[tokio::test]
    async fn search_with_no_hits_says_so() {
        let fake = Arc::new(FakeMem0Client::new().with_search_answer(json!({"results": []})));
        let provider = with_fake(&fake);
        let out = provider
            .handle_tool_call("mem0_search", &args(&[("query", json!("x"))]))
            .await
            .expect("search");
        assert_eq!(answer(&out)["result"], json!("No relevant memories found."));
    }

    #[tokio::test]
    async fn conclude_requires_a_conclusion() {
        let fake = Arc::new(FakeMem0Client::new());
        let provider = with_fake(&fake);
        let out = provider
            .handle_tool_call("mem0_conclude", &args(&[]))
            .await
            .expect("conclude");
        assert_eq!(
            answer(&out)["error"],
            json!("Missing required parameter: conclusion")
        );
        assert!(fake.calls().is_empty());
    }

    #[tokio::test]
    async fn an_unknown_tool_is_an_error_naming_it() {
        let fake = Arc::new(FakeMem0Client::new());
        let provider = with_fake(&fake);
        let out = provider
            .handle_tool_call("mem0_nope", &args(&[]))
            .await
            .expect("unknown");
        assert_eq!(answer(&out)["error"], json!("Unknown tool: mem0_nope"));
        assert!(fake.calls().is_empty());
    }

    #[tokio::test]
    async fn a_backend_failure_is_encoded_in_the_json() {
        let fake = Arc::new(FakeMem0Client::failing());
        let provider = with_fake(&fake);
        let out = provider
            .handle_tool_call("mem0_profile", &args(&[]))
            .await
            .expect("profile");
        assert!(answer(&out)["error"]
            .as_str()
            .expect("error")
            .contains("mem0 is down"));
        assert_eq!(provider.consecutive_failures.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn the_search_top_k_is_capped_at_fifty_and_defaults_to_ten() {
        let fake = Arc::new(FakeMem0Client::new());
        let provider = with_fake(&fake);

        let _ = provider
            .handle_tool_call(
                "mem0_search",
                &args(&[("query", json!("x")), ("top_k", json!(99))]),
            )
            .await
            .expect("search");
        let _ = provider
            .handle_tool_call("mem0_search", &args(&[("query", json!("x"))]))
            .await
            .expect("search");
        // A JSON `null` reads as "absent" here, not as `int(None)` (divergence 6).
        let _ = provider
            .handle_tool_call(
                "mem0_search",
                &args(&[("query", json!("x")), ("top_k", Value::Null)]),
            )
            .await
            .expect("search");

        let top_ks: Vec<usize> = fake
            .calls()
            .iter()
            .map(|call| match call {
                Call::Search { top_k, .. } => *top_k,
                other => panic!("expected searches, got {other:?}"),
            })
            .collect();
        assert_eq!(
            top_ks,
            [MAX_TOP_K, DEFAULT_SEARCH_TOP_K, DEFAULT_SEARCH_TOP_K]
        );
    }

    #[test]
    fn a_result_without_a_score_defaults_to_zero() {
        let response = json!({"results": [{"memory": "m"}]});
        assert_eq!(
            unwrap_results(&response)[0]
                .get("score")
                .cloned()
                .unwrap_or(Value::from(0)),
            json!(0)
        );
    }

    #[test]
    fn results_unwrap_from_a_dict_a_list_or_junk() {
        let item = json!({"memory": "m"});
        assert_eq!(unwrap_results(&json!({"results": [item.clone()]})).len(), 1);
        assert_eq!(unwrap_results(&json!([item])).len(), 1);
        assert!(unwrap_results(&json!("nope")).is_empty());
        assert!(unwrap_results(&json!({"results": "nope"})).is_empty());
    }

    // ---- circuit breaker ----

    #[tokio::test]
    async fn the_breaker_opens_after_five_consecutive_failures() {
        let fake = Arc::new(FakeMem0Client::failing());
        let provider = with_fake(&fake);

        for _ in 0..BREAKER_THRESHOLD {
            let out = provider
                .handle_tool_call("mem0_profile", &args(&[]))
                .await
                .expect("profile");
            assert!(answer(&out)["error"].is_string());
        }
        assert_eq!(fake.calls().len(), BREAKER_THRESHOLD);

        // The sixth call short-circuits — the backend is not touched.
        let out = provider
            .handle_tool_call("mem0_profile", &args(&[]))
            .await
            .expect("profile");
        assert!(answer(&out)["error"]
            .as_str()
            .expect("error")
            .contains("temporarily unavailable"));
        assert_eq!(fake.calls().len(), BREAKER_THRESHOLD);
    }

    #[tokio::test]
    async fn an_open_breaker_makes_prefetch_and_sync_turn_no_ops() {
        let fake = Arc::new(FakeMem0Client::failing());
        let provider = with_fake(&fake);
        for _ in 0..BREAKER_THRESHOLD {
            let _ = provider
                .handle_tool_call("mem0_profile", &args(&[]))
                .await
                .expect("profile");
        }
        let calls = fake.calls().len();

        assert_eq!(
            provider
                .prefetch("q", &ProviderCallContext::new())
                .await
                .expect("prefetch"),
            ""
        );
        provider
            .sync_turn("u", "a", &ProviderCallContext::new())
            .await
            .expect("sync_turn");
        assert_eq!(fake.calls().len(), calls);
    }

    #[tokio::test]
    async fn an_elapsed_cooldown_closes_the_breaker() {
        let fake = Arc::new(FakeMem0Client::failing());
        let provider = with_fake(&fake);
        for _ in 0..BREAKER_THRESHOLD {
            let _ = provider
                .handle_tool_call("mem0_profile", &args(&[]))
                .await
                .expect("profile");
        }
        assert!(provider.is_breaker_open());

        // Wind the deadline into the past — the way upstream's `time.monotonic()`
        // advances past it.
        *provider.breaker_open_until.lock().expect("lock") =
            Instant::now() - Duration::from_secs(1);

        assert!(!provider.is_breaker_open());
        assert_eq!(provider.consecutive_failures.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn a_success_resets_the_failure_count() {
        let fake = Arc::new(FakeMem0Client::new().with_search_answer(json!({"results": []})));
        let provider = with_fake(&fake);

        let _ = provider
            .prefetch("q", &ProviderCallContext::new())
            .await
            .expect("prefetch");
        assert_eq!(provider.consecutive_failures.load(Ordering::SeqCst), 0);

        let failing = Arc::new(FakeMem0Client::failing());
        let provider = with_fake(&failing);
        let _ = provider
            .prefetch("q", &ProviderCallContext::new())
            .await
            .expect("prefetch");
        assert_eq!(provider.consecutive_failures.load(Ordering::SeqCst), 1);
    }

    // ---- queue_prefetch / shutdown ----

    #[tokio::test]
    async fn queue_prefetch_warms_the_query_in_the_background() {
        let fake = Arc::new(FakeMem0Client::new());
        let provider = Arc::new(with_fake(&fake));

        provider.queue_prefetch("who am I", Some(3)).await;

        for _ in 0..50 {
            if !fake.calls().is_empty() {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert_eq!(
            fake.calls(),
            vec![Call::Search {
                query: "who am I".to_string(),
                filters: vec![("user_id".to_string(), "u1".to_string())],
                rerank: false,
                top_k: 3,
            }]
        );
    }

    #[tokio::test]
    async fn queue_prefetch_defaults_to_five_and_skips_an_empty_query() {
        let fake = Arc::new(FakeMem0Client::new());
        let provider = Arc::new(with_fake(&fake));

        provider.queue_prefetch("", None).await;
        assert!(fake.calls().is_empty());
        assert!(provider.prefetch_task.lock().expect("lock").is_none());

        provider.queue_prefetch("q", None).await;
        for _ in 0..50 {
            if !fake.calls().is_empty() {
                break;
            }
            tokio::task::yield_now().await;
        }
        match &fake.calls()[0] {
            Call::Search { top_k, .. } => assert_eq!(*top_k, DEFAULT_PREFETCH_TOP_K),
            other => panic!("expected a search, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn shutdown_cancels_the_prefetch_task() {
        // `test_shutdown_cancels_prefetch_task`.
        let provider = provider();
        provider
            .initialize(&ProviderCallContext::new())
            .await
            .expect("initialize");

        let completed = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&completed);
        let handle = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(30)).await;
            flag.store(true, Ordering::SeqCst);
        });
        *provider.prefetch_task.lock().expect("lock") = Some(handle);

        provider.shutdown().await.expect("shutdown");

        assert!(provider.prefetch_task.lock().expect("lock").is_none());
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!completed.load(Ordering::SeqCst));
    }
}
