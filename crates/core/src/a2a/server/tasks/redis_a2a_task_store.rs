// Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
//
// Portions of this file (the task state-transition checks in `update` /
// `begin_cancel` and several unit tests) are derived from a2a-server-lf
// (https://github.com/a2aproject/a2a-rs), file `src/task_store/inmemory.rs`,
// which is licensed under the Apache License, Version 2.0:
//
//     Copyright AGNTCY Contributors (https://github.com/agntcy)
//     Copyright A2A Contributors (https://github.com/a2aproject)
//
// Modified by Huawei Technologies Co., Ltd.: storage is moved from an
// in-process map to a Redis-backed compare-and-set loop, and list filtering
// is aligned with the Java `RedisA2aTaskStore`.
//
// SPDX-License-Identifier: Apache-2.0

//! Redis-backed `TaskStore` for A2A — the cross-pod task-resume sink.
//!
//! Rust port of Java `com.openjiuwen.extensions.a2a.server.tasks.RedisA2aTaskStore`.
//! The SPI mirror (Java `A2aTaskStore`) lives in [`super::a2a_task_store`] —
//! split 2026-09-04 so each Java class has a 1:1 rust file.
//! Implements the LF SDK's [`a2a_server::TaskStore`] trait (`create` / `update` /
//! `begin_cancel` / `get` / `list`) over a minimal [`RedisBackend`] SPI so the behavior lives in
//! Rust and Java is a thin shell (the demo injects `RedisA2aTaskStore.fromRedisUrl`
//! into `OpenJiuwenA2aServer`, which forwards the url here via JNI).
//!
//! ## Why a `RedisBackend` trait (not `redis::Client` directly)
//! The LF `TaskStore` trait is `async`; a real `redis::Client` needs a network
//! round-trip per call. CI can't assume a live redis, so the *behavior* (version
//! bookkeeping, `list` filter/sort/paginate/history-truncation, `create` NX
//! semantics) is written against a tiny `RedisBackend` SPI — the real impl
//! (`RealRedisBackend`) wraps `redis::Client`, the test impl (`InMemoryBackend`)
//! is an in-process `HashMap`. The SPI + real impl live in
//! [`crate::store::kv::real_redis_backend`] (migrated from this
//! file 2026-09-30: the storage primitive belongs to store, keeping the
//! dependency `a2a → store` one-way). This mirrors the `store/kv` module's
//! `RedisClient`/`InProcessRedisClient` split (core rule: Rust owns behavior,
//! the host binding is a thin glue layer).
//!
//! ## Versioning
//! `TaskStore::create`/`update` return a `TaskVersion` (u64). We store each
//! task as a JSON envelope `{"task":..,"version":N}` under key
//! `openjiuwen:a2a:task:<id>`; `create` starts at 1, `update` increments.
//! `get`/`list` unwrap the `task` field (callers see the SDK `Task`, not the
//! version envelope). `create` rejects an existing id (matches `InMemoryTaskStore`
//! + Java's `save(task, true)` overwrite-else-create distinction — the LF
//! handler calls `create` on new tasks, `update` on existing).
//!
//! ## `list` semantics (mirrors Java `RedisA2aTaskStore.list`)
//! Load all entries under the prefix, filter by `context_id` / `status` /
//! `status_timestamp_after` (strictly after), sort by `status.timestamp` desc
//! then `id` desc, paginate by `page_token` = previous page's last `id`, and
//! for each returned task apply `history_length` truncation (defaults to 0 =
//! empty history, mirroring Java `getEffectiveHistoryLength`) plus
//! `include_artifacts` pruning (defaults to false = artifacts dropped,
//! mirroring Java `shouldIncludeArtifacts`).

use std::collections::BTreeMap;

use a2a::{A2AError, ListTasksRequest, ListTasksResponse, Task, TaskState};
use a2a_server::TaskStore;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::store::kv::real_redis_backend::{BackendError, RealRedisBackend, RedisBackend};

/// Key prefix — matches Java `RedisA2aTaskStore.KEY_PREFIX`.
pub const KEY_PREFIX: &str = "openjiuwen:a2a:task:";

/// The stored envelope: the SDK `Task` plus its optimistic-concurrency version.
/// Serializes as `{"task":{...},"version":N}`.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredTask {
    task: Task,
    version: u64,
}

// The `RedisBackend` SPI + its real impl (`RealRedisBackend`) live in
// `store::kv::real_redis_backend` (migrated 2026-09-30, plan §5.4 — the
// storage primitive belongs to store; keeping it here made store depend on
// a2a). Only the a2a-side error glue stays: backend errors surface as
// `A2AError::internal` in create/update.

impl From<BackendError> for A2AError {
    fn from(e: BackendError) -> Self {
        A2AError::internal(e.to_string())
    }
}

/// Redis-backed A2A task store. Holds a `RedisBackend` (real `redis::Client` or
/// in-memory test double). Construct via [`RedisA2aTaskStore::from_redis_url`]
/// (real) or [`RedisA2aTaskStore::new`] (test/custom backend).
pub struct RedisA2aTaskStore {
    backend: Box<dyn RedisBackend>,
}

impl RedisA2aTaskStore {
    /// Build with a custom backend (tests, or a host adapter).
    pub fn new(backend: Box<dyn RedisBackend>) -> Self {
        Self { backend }
    }

    /// Build a real redis-backed store from a `redis://` URL.
    ///
    /// Eagerly connects (cheap: `redis::Client` open is lazy; the connection
    /// is established on first command). Mirrors Java
    /// `RedisA2aTaskStore.fromRedisUrl`.
    pub fn from_redis_url(redis_url: &str) -> Result<Self, BaseError> {
        let client = redis::Client::open(redis_url).map_err(|e| {
            build_error(
                StatusCode::SysOperationError,
                format!("redis client open failed for {redis_url}: {e}"),
            )
        })?;
        Ok(Self::new(Box::new(RealRedisBackend::new(client))))
    }

    fn key(task_id: &str) -> String {
        format!("{KEY_PREFIX}{task_id}")
    }
}

#[async_trait]
impl TaskStore for RedisA2aTaskStore {
    async fn create(&self, task: Task) -> Result<u64, A2AError> {
        let id = task.id.clone();
        if id.trim().is_empty() {
            // Mirrors java save(): blank id is a caller error, not a store one.
            return Err(A2AError::invalid_request("task id is required"));
        }
        let key = Self::key(&id);
        let stored = StoredTask { task, version: 1 };
        let value = serde_json::to_string(&stored).map_err(BackendError::from_serde)?;
        let inserted = self.backend.set_nx(&key, &value).await?;
        if !inserted {
            return Err(A2AError::internal("task already exists"));
        }
        Ok(1)
    }

    async fn update(&self, task: Task) -> Result<u64, A2AError> {
        let id = task.id.clone();
        let key = Self::key(&id);
        loop {
            let current = self
                .backend
                .get(&key)
                .await?
                .ok_or_else(|| A2AError::task_not_found(&id))?;
            let previous: StoredTask =
                serde_json::from_str(&current).map_err(BackendError::from_serde)?;

            if previous.task.status.state.is_terminal()
                && previous.task.status.state != task.status.state
            {
                return Err(A2AError::invalid_request(format!(
                    "task {} is in terminal state {:?} and cannot transition to {:?}",
                    id, previous.task.status.state, task.status.state
                )));
            }

            let version = previous.version + 1;
            let updated = StoredTask {
                task: task.clone(),
                version,
            };
            let value = serde_json::to_string(&updated).map_err(BackendError::from_serde)?;
            if self.backend.compare_and_set(&key, &current, &value).await? {
                return Ok(version);
            }
        }
    }

    async fn begin_cancel(&self, task_id: &str) -> Result<Task, A2AError> {
        let key = Self::key(task_id);
        loop {
            let current = self
                .backend
                .get(&key)
                .await?
                .ok_or_else(|| A2AError::task_not_found(task_id))?;
            let mut stored: StoredTask =
                serde_json::from_str(&current).map_err(BackendError::from_serde)?;
            if stored.task.status.state.is_terminal() {
                return Err(A2AError::task_not_cancelable(task_id));
            }

            stored.version += 1;
            stored.task.status.state = TaskState::Canceled;
            stored.task.status.timestamp = Some(chrono::Utc::now());
            let value = serde_json::to_string(&stored).map_err(BackendError::from_serde)?;
            if self.backend.compare_and_set(&key, &current, &value).await? {
                return Ok(stored.task);
            }
        }
    }

    async fn get(&self, task_id: &str) -> Result<Option<Task>, A2AError> {
        if task_id.is_empty() {
            return Ok(None);
        }
        let raw = self.backend.get(&Self::key(task_id)).await?;
        match raw {
            None => Ok(None),
            Some(s) => {
                let stored: StoredTask =
                    serde_json::from_str(&s).map_err(BackendError::from_serde)?;
                Ok(Some(stored.task))
            }
        }
    }

    async fn list(&self, req: &ListTasksRequest) -> Result<ListTasksResponse, A2AError> {
        // Load all stored envelopes under the prefix.
        let entries = self.backend.scan_prefix(KEY_PREFIX).await?;
        let mut stored: Vec<StoredTask> = Vec::with_capacity(entries.len());
        for (_key, raw) in entries {
            match serde_json::from_str::<StoredTask>(&raw) {
                Ok(s) => stored.push(s),
                Err(e) => {
                    // Skip invalid payload — mirrors Java's warn-and-skip in loadAllTasks.
                    log::warn!("skipping invalid A2A task payload in redis: {e}");
                }
            }
        }

        // Filter by context_id / status / status_timestamp_after (mirrors Java
        // matchesContextId / matchesStatus / matchesTimestamp).
        let want_ctx = req.context_id.as_deref();
        let want_status = req.status.as_ref();
        let want_ts_after = req.status_timestamp_after;
        let mut tasks: Vec<Task> = stored
            .into_iter()
            .filter(|s| {
                if let Some(ctx) = want_ctx {
                    if s.task.context_id != *ctx {
                        return false;
                    }
                }
                if let Some(st) = want_status {
                    if s.task.status.state != *st {
                        return false;
                    }
                }
                // Mirror Java `matchesTimestamp`: only tasks whose status
                // timestamp is strictly *after* the requested instant qualify.
                // A null timestamp never qualifies when a bound is present
                // (Java would NPE on `toInstant()`; rust treats it as not-after).
                if let Some(bound) = want_ts_after {
                    match s.task.status.timestamp {
                        Some(ts) if ts > bound => {}
                        _ => return false,
                    }
                }
                true
            })
            .map(|s| s.task)
            .collect();

        // Sort by status.timestamp desc (nulls last), then id ASC — mirrors
        // Java taskComparator (reverseOrder on timestamp,
        // `thenComparing(Task::id)` natural ascending).
        tasks.sort_by(|a, b| {
            let ord = cmp_opt_desc_nulls_last(&a.status.timestamp, &b.status.timestamp);
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
            // Java `thenComparing(Task::id)` — natural ascending id order.
            a.id.cmp(&b.id)
        });

        let total_size = tasks.len();

        // Paginate by page_token = previous page's last task id (Java style),
        // falling back to offset-style if the token isn't a known id.
        let page_size = match req.page_size {
            Some(n) if n > 0 => n as usize,
            _ => 50, // mirrors InMemoryTaskStore + Java getEffectivePageSize default
        };
        let offset = match req.page_token.as_deref() {
            None => 0,
            Some(token) if token.is_empty() => 0,
            Some(token) => {
                // Find the id in the sorted list; offset = index+1. Java
                // `findPageStart` falls back to `tasks.size()` (an EMPTY page)
                // when the token task no longer exists — mirror that instead
                // of restarting from page 1 (a stale token must not re-loop a
                // paginated drain).
                let mut found = None;
                for (i, t) in tasks.iter().enumerate() {
                    if t.id == token {
                        found = Some(i + 1);
                        break;
                    }
                }
                found.unwrap_or(total_size)
            }
        };

        let end = (offset + page_size).min(total_size);
        let page: Vec<Task> = if offset >= total_size {
            Vec::new()
        } else {
            tasks[offset..end].to_vec()
        };

        // next_page_token = last id of this page if more remain (Java style).
        let next_page_token = if end < total_size {
            page.last().map(|t| t.id.clone()).unwrap_or_default()
        } else {
            String::new()
        };

        // Per-task transform on the page (mirrors Java `transformTask`):
        // history_length truncation (default 0 → empty, Java
        // `getEffectiveHistoryLength`) and include_artifacts pruning (default
        // false → artifacts dropped, Java `shouldIncludeArtifacts`).
        let want_artifacts = req.include_artifacts == Some(true);
        let page = page
            .into_iter()
            .map(|mut t| {
                if let Some(history) = t.history.as_mut() {
                    let hl = req.history_length.unwrap_or(0).max(0) as usize;
                    if hl == 0 {
                        history.clear();
                    } else if history.len() > hl {
                        let start = history.len() - hl;
                        *history = history[start..].to_vec();
                    }
                }
                if !want_artifacts {
                    t.artifacts = None;
                }
                t
            })
            .collect();

        Ok(ListTasksResponse {
            tasks: page,
            next_page_token,
            page_size: page_size as i32,
            total_size: total_size as i32,
        })
    }
}

/// Compare two `Option<T>` references for descending sort, nulls last.
/// `None` (null timestamp) sorts after `Some(_)` regardless of value —
/// mirrors Java's `Comparator.nullsLast(Comparator.reverseOrder())`.
///
/// Generic over `T: Ord` so we don't name `chrono::DateTime` directly (chrono
/// is a transitive dep of `a2a`; keeping the helper generic avoids pulling it
/// into our public surface).
fn cmp_opt_desc_nulls_last<T: Ord>(a: &Option<T>, b: &Option<T>) -> std::cmp::Ordering {
    match (a, b) {
        (None, None) => std::cmp::Ordering::Equal,
        (None, Some(_)) => std::cmp::Ordering::Greater, // nulls last under reverse = greater
        (Some(_), None) => std::cmp::Ordering::Less,
        (Some(x), Some(y)) => y.cmp(x), // reverse: descending
    }
}

// ---------------------------------------------------------------------------
// In-memory test backend (CI-safe; no live redis)
// ---------------------------------------------------------------------------
// ---------------------------------------------------------------------------

#[cfg(test)]
mod in_memory {
    use super::*;
    use std::collections::HashMap;
    use tokio::sync::Mutex;

    /// In-process `HashMap`-backed `RedisBackend` for unit tests.
    pub struct InMemoryBackend {
        map: Mutex<HashMap<String, String>>,
    }

    impl InMemoryBackend {
        pub fn new() -> Self {
            Self {
                map: Mutex::new(HashMap::new()),
            }
        }
    }

    impl Default for InMemoryBackend {
        fn default() -> Self {
            Self::new()
        }
    }

    #[async_trait]
    impl RedisBackend for InMemoryBackend {
        async fn set(&self, key: &str, value: &str) -> Result<(), BackendError> {
            self.map
                .lock()
                .await
                .insert(key.to_string(), value.to_string());
            Ok(())
        }

        async fn set_nx(&self, key: &str, value: &str) -> Result<bool, BackendError> {
            let mut map = self.map.lock().await;
            if map.contains_key(key) {
                return Ok(false);
            }
            map.insert(key.to_string(), value.to_string());
            Ok(true)
        }

        async fn compare_and_set(
            &self,
            key: &str,
            expected: &str,
            value: &str,
        ) -> Result<bool, BackendError> {
            let mut map = self.map.lock().await;
            if map.get(key).map(String::as_str) != Some(expected) {
                return Ok(false);
            }
            map.insert(key.to_string(), value.to_string());
            Ok(true)
        }

        async fn get(&self, key: &str) -> Result<Option<String>, BackendError> {
            Ok(self.map.lock().await.get(key).cloned())
        }

        async fn del(&self, key: &str) -> Result<(), BackendError> {
            self.map.lock().await.remove(key);
            Ok(())
        }

        async fn scan_prefix(&self, prefix: &str) -> Result<Vec<(String, String)>, BackendError> {
            let map = self.map.lock().await;
            let mut out: Vec<(String, String)> = map
                .iter()
                .filter(|(k, _)| k.starts_with(prefix))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            out.sort_by(|a, b| a.0.cmp(&b.0));
            Ok(out)
        }
    }

    impl RedisA2aTaskStore {
        /// Test-only constructor backed by an in-memory `HashMap` (no redis).
        pub fn in_memory() -> Self {
            Self::new(Box::new(InMemoryBackend::new()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use a2a::{Message, Part, Role, Task, TaskState, TaskStatus};
    use chrono::Utc;

    fn make_task(id: &str, ctx: &str, state: TaskState) -> Task {
        Task {
            id: id.to_string(),
            context_id: ctx.to_string(),
            status: TaskStatus {
                state,
                message: None,
                timestamp: None,
            },
            artifacts: None,
            history: None,
            metadata: None,
        }
    }

    fn make_task_with_ts(id: &str, ctx: &str, state: TaskState, ts: chrono::DateTime<Utc>) -> Task {
        let mut t = make_task(id, ctx, state);
        t.status.timestamp = Some(ts);
        t
    }

    #[tokio::test]
    async fn create_and_get() {
        let store = RedisA2aTaskStore::in_memory();
        let task = make_task("t1", "c1", TaskState::Submitted);
        let ver = store.create(task.clone()).await.unwrap();
        assert_eq!(ver, 1);
        let got = store.get("t1").await.unwrap().unwrap();
        assert_eq!(got.id, "t1");
        assert_eq!(got.context_id, "c1");
    }

    #[tokio::test]
    async fn create_duplicate_rejected() {
        let store = RedisA2aTaskStore::in_memory();
        let task = make_task("t1", "c1", TaskState::Submitted);
        store.create(task.clone()).await.unwrap();
        let result = store.create(task).await;
        assert!(result.is_err(), "duplicate create should error");
    }

    #[tokio::test]
    async fn update_increments_version() {
        let store = RedisA2aTaskStore::in_memory();
        store
            .create(make_task("t1", "c1", TaskState::Submitted))
            .await
            .unwrap();
        let ver = store
            .update(make_task("t1", "c1", TaskState::Working))
            .await
            .unwrap();
        assert_eq!(ver, 2);
        let got = store.get("t1").await.unwrap().unwrap();
        assert_eq!(got.status.state, TaskState::Working);
    }

    #[tokio::test]
    async fn update_not_found() {
        let store = RedisA2aTaskStore::in_memory();
        let result = store
            .update(make_task("t1", "c1", TaskState::Working))
            .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn begin_cancel_transitions_task_and_increments_version() {
        let store = RedisA2aTaskStore::in_memory();
        store
            .create(make_task("t1", "c1", TaskState::Working))
            .await
            .unwrap();

        let canceled = store.begin_cancel("t1").await.unwrap();

        assert_eq!(canceled.status.state, TaskState::Canceled);
        assert!(canceled.status.timestamp.is_some());
        let raw = store
            .backend
            .get(&RedisA2aTaskStore::key("t1"))
            .await
            .unwrap();
        let stored: StoredTask = serde_json::from_str(raw.as_deref().unwrap()).unwrap();
        assert_eq!(stored.version, 2);
    }

    #[tokio::test]
    async fn begin_cancel_allows_only_one_concurrent_transition() {
        let store = RedisA2aTaskStore::in_memory();
        store
            .create(make_task("t1", "c1", TaskState::Working))
            .await
            .unwrap();

        let (first, second) = tokio::join!(store.begin_cancel("t1"), store.begin_cancel("t1"));

        assert_ne!(first.is_ok(), second.is_ok());
        assert_eq!(
            store.get("t1").await.unwrap().unwrap().status.state,
            TaskState::Canceled
        );
    }

    #[tokio::test]
    async fn cancel_and_completion_updates_are_serialized() {
        let store = RedisA2aTaskStore::in_memory();
        store
            .create(make_task("t1", "c1", TaskState::Working))
            .await
            .unwrap();

        let (cancel, complete) = tokio::join!(
            store.begin_cancel("t1"),
            store.update(make_task("t1", "c1", TaskState::Completed))
        );

        assert_ne!(cancel.is_ok(), complete.is_ok());
        assert!(matches!(
            store.get("t1").await.unwrap().unwrap().status.state,
            TaskState::Canceled | TaskState::Completed
        ));
    }

    #[tokio::test]
    async fn update_cannot_change_a_terminal_task_state() {
        let store = RedisA2aTaskStore::in_memory();
        store
            .create(make_task("t1", "c1", TaskState::Working))
            .await
            .unwrap();
        let canceled = store.begin_cancel("t1").await.unwrap();

        let result = store
            .update(make_task("t1", "c1", TaskState::Completed))
            .await;

        assert!(result.is_err());
        assert_eq!(
            store.get("t1").await.unwrap().unwrap().status.state,
            TaskState::Canceled
        );
        assert_eq!(store.update(canceled).await.unwrap(), 3);
    }

    #[tokio::test]
    async fn get_missing_returns_none() {
        let store = RedisA2aTaskStore::in_memory();
        let got = store.get("nope").await.unwrap();
        assert!(got.is_none());
    }

    #[tokio::test]
    async fn list_filter_by_context() {
        let store = RedisA2aTaskStore::in_memory();
        store
            .create(make_task("t1", "c1", TaskState::Submitted))
            .await
            .unwrap();
        store
            .create(make_task("t2", "c2", TaskState::Working))
            .await
            .unwrap();
        store
            .create(make_task("t3", "c1", TaskState::Completed))
            .await
            .unwrap();
        let req = ListTasksRequest {
            context_id: Some("c1".to_string()),
            status: None,
            page_size: None,
            page_token: None,
            history_length: None,
            status_timestamp_after: None,
            include_artifacts: None,
            tenant: None,
        };
        let resp = store.list(&req).await.unwrap();
        assert_eq!(resp.tasks.len(), 2);
        assert_eq!(resp.total_size, 2);
    }

    #[tokio::test]
    async fn list_filter_by_status() {
        let store = RedisA2aTaskStore::in_memory();
        store
            .create(make_task("t1", "c1", TaskState::Submitted))
            .await
            .unwrap();
        store
            .create(make_task("t2", "c1", TaskState::Working))
            .await
            .unwrap();
        let req = ListTasksRequest {
            context_id: None,
            status: Some(TaskState::Working),
            page_size: None,
            page_token: None,
            history_length: None,
            status_timestamp_after: None,
            include_artifacts: None,
            tenant: None,
        };
        let resp = store.list(&req).await.unwrap();
        assert_eq!(resp.tasks.len(), 1);
        assert_eq!(resp.tasks[0].id, "t2");
    }

    #[tokio::test]
    async fn list_sorts_by_timestamp_desc_then_id_asc() {
        let store = RedisA2aTaskStore::in_memory();
        let now = Utc::now();
        store
            .create(make_task_with_ts("a", "c1", TaskState::Working, now))
            .await
            .unwrap();
        store
            .create(make_task_with_ts(
                "b",
                "c1",
                TaskState::Working,
                now - chrono::Duration::seconds(10),
            ))
            .await
            .unwrap();
        store
            .create(make_task_with_ts("c", "c1", TaskState::Working, now))
            .await
            .unwrap();
        let req = ListTasksRequest {
            context_id: Some("c1".to_string()),
            status: None,
            page_size: None,
            page_token: None,
            history_length: None,
            status_timestamp_after: None,
            include_artifacts: None,
            tenant: None,
        };
        let resp = store.list(&req).await.unwrap();
        // now-tied (a, c) sorted by id asc (java thenComparing(Task::id));
        // then b (older ts).
        assert_eq!(resp.tasks[0].id, "a");
        assert_eq!(resp.tasks[1].id, "c");
        assert_eq!(resp.tasks[2].id, "b");
    }

    #[tokio::test]
    async fn list_pagination_by_id_token() {
        let store = RedisA2aTaskStore::in_memory();
        for i in 0..5u8 {
            store
                .create(make_task(&format!("t{i}"), "c1", TaskState::Submitted))
                .await
                .unwrap();
        }
        // No timestamp → all sort by id asc (java natural order).
        let req = ListTasksRequest {
            context_id: Some("c1".to_string()),
            status: None,
            page_size: Some(2),
            page_token: None,
            history_length: None,
            status_timestamp_after: None,
            include_artifacts: None,
            tenant: None,
        };
        let resp = store.list(&req).await.unwrap();
        assert_eq!(resp.tasks.len(), 2);
        assert_eq!(resp.total_size, 5);
        assert!(!resp.next_page_token.is_empty());
        assert_eq!(resp.tasks[0].id, "t0");
        assert_eq!(resp.tasks[1].id, "t1");
        // next page token = "t1" → offset past t1 → t2, t3
        let req2 = ListTasksRequest {
            page_token: Some(resp.next_page_token),
            ..req
        };
        let resp2 = store.list(&req2).await.unwrap();
        assert_eq!(resp2.tasks.len(), 2);
        assert_eq!(resp2.tasks[0].id, "t2");
        assert_eq!(resp2.tasks[1].id, "t3");
    }

    #[tokio::test]
    async fn list_history_truncation() {
        let store = RedisA2aTaskStore::in_memory();
        let mut task = make_task("t1", "c1", TaskState::Working);
        task.history = Some(vec![
            Message::new(Role::User, vec![Part::text("1")]),
            Message::new(Role::Agent, vec![Part::text("2")]),
            Message::new(Role::User, vec![Part::text("3")]),
        ]);
        store.create(task).await.unwrap();
        let req = ListTasksRequest {
            context_id: None,
            status: None,
            page_size: None,
            page_token: None,
            history_length: Some(1),
            status_timestamp_after: None,
            include_artifacts: None,
            tenant: None,
        };
        let resp = store.list(&req).await.unwrap();
        assert_eq!(resp.tasks[0].history.as_ref().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn list_zero_page_size_uses_default_50() {
        let store = RedisA2aTaskStore::in_memory();
        for i in 0..3u8 {
            store
                .create(make_task(&format!("t{i}"), "c1", TaskState::Submitted))
                .await
                .unwrap();
        }
        let req = ListTasksRequest {
            context_id: None,
            status: None,
            page_size: Some(0),
            page_token: None,
            history_length: None,
            status_timestamp_after: None,
            include_artifacts: None,
            tenant: None,
        };
        let resp = store.list(&req).await.unwrap();
        assert_eq!(resp.tasks.len(), 3);
        assert_eq!(resp.page_size, 50);
    }

    #[tokio::test]
    async fn list_filters_by_status_timestamp_after() {
        let store = RedisA2aTaskStore::in_memory();
        let now = Utc::now();
        store
            .create(make_task_with_ts(
                "old",
                "c1",
                TaskState::Working,
                now - chrono::Duration::seconds(60),
            ))
            .await
            .unwrap();
        store
            .create(make_task_with_ts("new", "c1", TaskState::Working, now))
            .await
            .unwrap();
        // Tasks with no timestamp (or older than the bound) must be excluded —
        // mirrors Java `matchesTimestamp` (strictly after).
        store
            .create(make_task("untimed", "c1", TaskState::Working))
            .await
            .unwrap();
        let req = ListTasksRequest {
            context_id: Some("c1".to_string()),
            status: None,
            page_size: None,
            page_token: None,
            history_length: None,
            status_timestamp_after: Some(now - chrono::Duration::seconds(30)),
            include_artifacts: None,
            tenant: None,
        };
        let resp = store.list(&req).await.unwrap();
        assert_eq!(
            resp.tasks.len(),
            1,
            "only the strictly-after task qualifies"
        );
        assert_eq!(resp.tasks[0].id, "new");
    }

    #[tokio::test]
    async fn list_prunes_artifacts_unless_include_artifacts() {
        use a2a::Artifact;
        let store = RedisA2aTaskStore::in_memory();
        let mut task = make_task("t1", "c1", TaskState::Completed);
        task.artifacts = Some(vec![Artifact {
            artifact_id: "a1".to_string(),
            name: None,
            description: None,
            parts: vec![a2a::Part::text("x")],
            metadata: None,
            extensions: None,
        }]);
        store.create(task).await.unwrap();

        // Default (None) and Some(false) both drop artifacts (mirrors Java
        // `shouldIncludeArtifacts` = `includeArtifacts != null && includeArtifacts`).
        for include_artifacts in [None, Some(false)] {
            let req = ListTasksRequest {
                context_id: None,
                status: None,
                page_size: None,
                page_token: None,
                history_length: None,
                status_timestamp_after: None,
                include_artifacts,
                tenant: None,
            };
            let resp = store.list(&req).await.unwrap();
            assert!(
                resp.tasks[0].artifacts.is_none(),
                "artifacts must be pruned for include_artifacts={include_artifacts:?}"
            );
        }

        // Some(true) keeps them.
        let req = ListTasksRequest {
            context_id: None,
            status: None,
            page_size: None,
            page_token: None,
            history_length: None,
            status_timestamp_after: None,
            include_artifacts: Some(true),
            tenant: None,
        };
        let resp = store.list(&req).await.unwrap();
        assert_eq!(resp.tasks[0].artifacts.as_ref().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn list_default_history_length_clears_history() {
        // Java `getEffectiveHistoryLength` defaults to 0 → history emptied when
        // the request omits history_length. Rust must mirror that (not keep the
        // full history).
        let store = RedisA2aTaskStore::in_memory();
        let mut task = make_task("t1", "c1", TaskState::Working);
        task.history = Some(vec![
            Message::new(Role::User, vec![Part::text("1")]),
            Message::new(Role::Agent, vec![Part::text("2")]),
        ]);
        store.create(task).await.unwrap();
        let req = ListTasksRequest {
            context_id: None,
            status: None,
            page_size: None,
            page_token: None,
            history_length: None,
            status_timestamp_after: None,
            include_artifacts: None,
            tenant: None,
        };
        let resp = store.list(&req).await.unwrap();
        assert!(
            resp.tasks[0]
                .history
                .as_ref()
                .map(|h| h.is_empty())
                .unwrap_or(true),
            "omitted history_length defaults to 0 → history emptied"
        );
    }
}
