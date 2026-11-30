//! Real `redis::Client` backend + the minimal async Redis SPI it implements.
//!
//! Migrated 2026-09-30 from `a2a/server/tasks/redis_a2a_task_store.rs` (plan
//! §5.4): this type is a redis client wrapper — storage-domain infrastructure —
//! so it belongs in `store/kv`, not under the a2a protocol tree. Keeping the
//! `RedisBackend` SPI here (next to its only real impl) preserves the
//! dependency direction `a2a → store` (the a2a task store consumes this
//! module); the reverse edge `store → a2a` is gone.
//!
//! The SPI mirrors the `store/kv` `RedisClient`/`InProcessRedisClient` split
//! (core rule: Rust owns behavior, the host binding is a thin glue layer) but
//! is tailored to `async` + `String` values (a2a tasks are always JSON
//! strings). The test double (`InMemoryBackend`) stays with the a2a task
//! store's tests.

use async_trait::async_trait;

use crate::common::exception::{build_error, BaseError, StatusCode};

/// Minimal Redis SPI — the subset of `BaseKVStore` the a2a task store needs,
/// but tailored to `async` + `String` values (tasks are always JSON strings).
///
/// Real impl: [`RealRedisBackend`] (`redis::Client`). Test impl: in-process
/// `HashMap` (lives with the a2a task store's tests).
#[async_trait]
pub trait RedisBackend: Send + Sync {
    /// `SET key value` — overwrite unconditionally (used by `update`).
    async fn set(&self, key: &str, value: &str) -> Result<(), BackendError>;

    /// `SET key value NX` — set only if absent. Returns `true` if set, `false`
    /// if the key already existed (used by `create`).
    async fn set_nx(&self, key: &str, value: &str) -> Result<bool, BackendError>;

    /// 仅当键当前值与预期值相同时，原子地写入新值。
    ///
    /// 键不存在或当前值不匹配时返回 `false`。
    ///
    /// # Errors
    ///
    /// Redis 连接或命令执行失败时返回 `BackendError`。
    async fn compare_and_set(
        &self,
        key: &str,
        expected: &str,
        value: &str,
    ) -> Result<bool, BackendError>;

    /// `GET key` — `None` if absent.
    async fn get(&self, key: &str) -> Result<Option<String>, BackendError>;

    /// `DEL key`.
    async fn del(&self, key: &str) -> Result<(), BackendError>;

    /// `SCAN MATCH prefix*` → all `(key, value)` pairs whose key starts with
    /// `prefix`. Mirrors Java `RedisStore.getByPrefix`.
    async fn scan_prefix(&self, prefix: &str) -> Result<Vec<(String, String)>, BackendError>;
}

/// Backend errors → surfaced as `A2AError::internal` (create/update; the
/// `From` impl lives with the a2a task store, the consumer) or `BaseError`
/// (the JNI `set_task_store` wiring).
#[derive(Debug, thiserror::Error)]
pub enum BackendError {
    #[error("redis error: {0}")]
    Redis(String),
    #[error("serde error: {0}")]
    Serde(String),
}

impl BackendError {
    /// Lift a `serde_json::Error` into `BackendError::Serde` (the variant takes
    /// a `String`, so `.map_err(BackendError::from_serde)` works in one call).
    pub(crate) fn from_serde(e: serde_json::Error) -> Self {
        BackendError::Serde(e.to_string())
    }
}

impl From<BackendError> for BaseError {
    fn from(e: BackendError) -> Self {
        build_error(StatusCode::SysOperationError, e.to_string())
    }
}

// ---------------------------------------------------------------------------
// Real redis backend
// ---------------------------------------------------------------------------

/// Real `redis::Client`-backed [`RedisBackend`]. Each command opens a
/// connection from the pool (`get_async_connection`), matching Java's
/// per-call Jedis usage.
pub struct RealRedisBackend {
    client: redis::Client,
}

impl RealRedisBackend {
    pub fn new(client: redis::Client) -> Self {
        Self { client }
    }
}

#[async_trait]
impl RedisBackend for RealRedisBackend {
    async fn set(&self, key: &str, value: &str) -> Result<(), BackendError> {
        use redis::AsyncCommands;
        let mut conn = self
            .client
            .get_async_connection()
            .await
            .map_err(|e| BackendError::Redis(e.to_string()))?;
        conn.set::<_, _, ()>(key, value)
            .await
            .map_err(|e| BackendError::Redis(e.to_string()))?;
        Ok(())
    }

    async fn set_nx(&self, key: &str, value: &str) -> Result<bool, BackendError> {
        use redis::AsyncCommands;
        let mut conn = self
            .client
            .get_async_connection()
            .await
            .map_err(|e| BackendError::Redis(e.to_string()))?;
        // SETNX returns integer 1/0, unlike SET ... NX's OK/nil response.
        let res: bool = conn
            .set_nx(key, value)
            .await
            .map_err(|e| BackendError::Redis(e.to_string()))?;
        Ok(res)
    }

    async fn compare_and_set(
        &self,
        key: &str,
        expected: &str,
        value: &str,
    ) -> Result<bool, BackendError> {
        const COMPARE_AND_SET_SCRIPT: &str = r#"
            if redis.call('GET', KEYS[1]) == ARGV[1] then
                redis.call('SET', KEYS[1], ARGV[2])
                return 1
            end
            return 0
        "#;

        let mut conn = self
            .client
            .get_async_connection()
            .await
            .map_err(|e| BackendError::Redis(e.to_string()))?;
        let updated: bool = redis::cmd("EVAL")
            .arg(COMPARE_AND_SET_SCRIPT)
            .arg(1)
            .arg(key)
            .arg(expected)
            .arg(value)
            .query_async(&mut conn)
            .await
            .map_err(|e| BackendError::Redis(e.to_string()))?;
        Ok(updated)
    }

    async fn get(&self, key: &str) -> Result<Option<String>, BackendError> {
        use redis::AsyncCommands;
        let mut conn = self
            .client
            .get_async_connection()
            .await
            .map_err(|e| BackendError::Redis(e.to_string()))?;
        let res: Option<String> = conn
            .get(key)
            .await
            .map_err(|e| BackendError::Redis(e.to_string()))?;
        Ok(res)
    }

    async fn del(&self, key: &str) -> Result<(), BackendError> {
        use redis::AsyncCommands;
        let mut conn = self
            .client
            .get_async_connection()
            .await
            .map_err(|e| BackendError::Redis(e.to_string()))?;
        conn.del::<_, ()>(key)
            .await
            .map_err(|e| BackendError::Redis(e.to_string()))?;
        Ok(())
    }

    async fn scan_prefix(&self, prefix: &str) -> Result<Vec<(String, String)>, BackendError> {
        use redis::AsyncCommands;
        let mut conn = self
            .client
            .get_async_connection()
            .await
            .map_err(|e| BackendError::Redis(e.to_string()))?;
        // SCAN with MATCH pattern — iterate the cursor until done. redis-rs
        // exposes `scan` iterator but it borrows the connection; use the raw
        // SCAN command via `redis::cmd` to avoid the borrow.
        let pattern = format!("{prefix}*");
        let mut out: Vec<(String, String)> = Vec::new();
        let mut cursor: u64 = 0;
        loop {
            let (next_cursor, keys): (u64, Vec<String>) = redis::cmd("SCAN")
                .arg(cursor)
                .arg("MATCH")
                .arg(&pattern)
                .arg("COUNT")
                .arg(200)
                .query_async(&mut conn)
                .await
                .map_err(|e| BackendError::Redis(e.to_string()))?;
            if !keys.is_empty() {
                let vals: Vec<Option<String>> = conn
                    .mget(&keys)
                    .await
                    .map_err(|e| BackendError::Redis(e.to_string()))?;
                for (k, v) in keys.into_iter().zip(vals.into_iter()) {
                    if let Some(s) = v {
                        out.push((k, s));
                    }
                }
            }
            if next_cursor == 0 {
                break;
            }
            cursor = next_cursor;
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run against a disposable Redis instance, e.g.:
    /// REDIS_TEST_URL=redis://127.0.0.1:6379/ cargo test -p openjiuwen-core real_redis_round_trip -- --ignored
    #[tokio::test]
    #[ignore = "requires a Redis instance configured via REDIS_TEST_URL"]
    async fn real_redis_round_trip() {
        let url = std::env::var("REDIS_TEST_URL").expect("set REDIS_TEST_URL");
        let backend = RealRedisBackend::new(redis::Client::open(url).unwrap());
        let prefix = format!("openjiuwen-test:{}:", uuid::Uuid::new_v4());
        let first = format!("{prefix}a");
        let second = format!("{prefix}b");

        assert_eq!(backend.get(&first).await.unwrap(), None);
        backend.set(&first, "one").await.unwrap();
        assert_eq!(backend.get(&first).await.unwrap().as_deref(), Some("one"));
        assert!(backend.compare_and_set(&first, "one", "two").await.unwrap());
        assert!(!backend
            .compare_and_set(&first, "one", "stale")
            .await
            .unwrap());
        assert!(backend.set_nx(&second, "three").await.unwrap());
        let duplicate = backend.set_nx(&second, "overwrite").await.unwrap();
        assert!(backend
            .compare_and_set(&second, "three", "four")
            .await
            .unwrap());
        assert!(!backend
            .compare_and_set(&second, "three", "stale")
            .await
            .unwrap());
        let unchanged = backend.get(&second).await.unwrap();
        let mut values = backend.scan_prefix(&prefix).await.unwrap();
        values.sort();
        backend.del(&first).await.unwrap();
        backend.del(&second).await.unwrap();

        assert!(
            !duplicate,
            "an existing key must not be reported as created"
        );
        assert_eq!(unchanged.as_deref(), Some("four"));
        assert_eq!(
            values,
            vec![
                (first.clone(), "two".into()),
                (second.clone(), "four".into())
            ]
        );
        assert_eq!(backend.get(&first).await.unwrap(), None);
        assert_eq!(backend.get(&second).await.unwrap(), None);
    }
}
