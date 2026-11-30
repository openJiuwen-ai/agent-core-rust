//! `DistributedLock` — the port of `openjiuwen/core/memory/common/distributed_lock.py`.
//!
//! A cross-process lock built on the KV store's compare-and-set
//! (`BaseKVStore::exclusive_set`, upstream `store.exclusive_set`): the first
//! caller to write `_lock/<name>` wins, and the key's TTL is what releases it
//! if the holder dies. Consumers so far are the index managers, which take it
//! around the read-modify-write of a user's memory table.
//!
//! # Divergences (documented)
//!
//! 1. **`async with` becomes `with_lock`, plus an explicit pair.** Upstream is
//!    an async context manager (`__aenter__` / `__aexit__`); the port offers
//!    [`DistributedLock::acquire`] / [`DistributedLock::release`] and the
//!    scope helper [`DistributedLock::with_lock`] that mirrors `async with`.
//!    `Drop` also releases (plan §5.3), which is safe here only because
//!    [`DistributedLock::release`] is synchronous — the ported `BaseKVStore`
//!    is sync, unlike upstream's awaited store.
//! 2. **`acquire` returns `Result<(), _>`, not `Result<bool, _>`.** Upstream
//!    returns `True`, but its `while True` loop can only exit through the
//!    success branch, so the boolean is vacuous.
//! 3. **`exclusive_set`'s `expiry` is `Option<u64>`** — the ported KV surface's
//!    spelling of the Java `Integer` TTL; the lock always passes `Some(10)`.
//! 4. **The value is compared as a string.** Upstream compares the fetched
//!    `Any` against the string it wrote; the ported store speaks
//!    [`RedisValue`], so anything that is not the exact
//!    [`RedisValue::String`] is "not ours" and the lock is left alone.
//! 5. **KV failures come back as [`BaseError`].** Upstream would propagate an
//!    untyped exception; see [`crate::memory::errors::kv_store_error`].

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use crate::common::exception::BaseError;
use crate::memory::errors::kv_store_error;
use crate::store::kv::{BaseKVStore, RedisValue};

/// The lock's TTL in seconds (`distributed_lock.py:16`).
const LOCK_TTL_SECS: u64 = 10;
/// The delay between acquire attempts (`distributed_lock.py:17`, `0.01`).
const RETRY_DELAY: Duration = Duration::from_millis(10);
/// The key prefix upstream puts on every lock (`distributed_lock.py:15`).
const LOCK_KEY_PREFIX: &str = "_lock/";
/// The store name for error reporting. `BaseKVStore` (unlike its
/// `KVStoreProvider` factory) carries no `type_name`, and upstream's lock is
/// bound to one store for its lifetime anyway.
const STORE_TYPE: &str = "kv";

/// Python `DistributedLock` (`common/distributed_lock.py:9`).
pub struct DistributedLock {
    store: Arc<dyn BaseKVStore>,
    lock_key: String,
    lock_value: Option<String>,
}

impl DistributedLock {
    /// `DistributedLock(store, lock_name)` (`distributed_lock.py:13`).
    pub fn new(store: Arc<dyn BaseKVStore>, lock_name: &str) -> Self {
        Self {
            store,
            lock_key: format!("{LOCK_KEY_PREFIX}{lock_name}"),
            lock_value: None,
        }
    }

    /// The KV key this lock contends on.
    pub fn lock_key(&self) -> &str {
        &self.lock_key
    }

    /// `acquire` (`distributed_lock.py:20`) — take the lock, retrying until the
    /// store accepts the write. The key's TTL is the backstop when a holder
    /// dies without releasing.
    pub async fn acquire(&mut self) -> Result<(), BaseError> {
        let value = uuid::Uuid::new_v4().to_string();
        loop {
            let acquired = self
                .store
                .exclusive_set(
                    &self.lock_key,
                    &RedisValue::String(value.clone()),
                    Some(LOCK_TTL_SECS),
                )
                .map_err(|err| kv_store_error(STORE_TYPE, err))?;

            if acquired {
                self.lock_value = Some(value);
                return Ok(());
            }

            tokio::time::sleep(RETRY_DELAY).await;
        }
    }

    /// `release` (`distributed_lock.py:28`) — delete the key only if it still
    /// holds *our* value. An expired-and-reacquired lock belongs to someone
    /// else now, and deleting it would let two holders in.
    ///
    /// Failures are logged, not raised: upstream wraps the body in
    /// `try/except` so that a release problem never masks the caller's own
    /// error.
    pub fn release(&mut self) {
        let Some(value) = self.lock_value.as_deref() else {
            return;
        };

        match self.store.get(&self.lock_key) {
            Ok(RedisValue::String(current)) if current == value => {
                if let Err(err) = self.store.delete(&self.lock_key) {
                    log::error!("[memory] Error releasing lock: {err}");
                }
            }
            Ok(_) => {}
            Err(err) => log::error!("[memory] Error releasing lock: {err}"),
        }
    }

    /// The `async with lock:` shape (`distributed_lock.py:40-45`).
    pub async fn with_lock<F, T>(&mut self, body: F) -> Result<T, BaseError>
    where
        F: Future<Output = Result<T, BaseError>>,
    {
        self.acquire().await?;
        let outcome = body.await;
        self.release();
        outcome
    }
}

impl Drop for DistributedLock {
    /// The `__aexit__` half of `async with` (divergence 1): a lock that goes
    /// out of scope while held is released rather than left to its TTL.
    fn drop(&mut self) {
        self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::kv::in_process::InProcessRedisClient;
    use crate::store::kv::redis_store::RedisStore;

    fn store() -> Arc<dyn BaseKVStore> {
        Arc::new(RedisStore::new(Box::new(InProcessRedisClient::new())))
    }

    #[tokio::test]
    async fn the_key_is_prefixed_and_namespaced_by_the_lock_name() {
        // distributed_lock.py:15 — `"_lock/" + lock_name`.
        let lock = DistributedLock::new(store(), "my_lock");
        assert_eq!(lock.lock_key(), "_lock/my_lock");
    }

    #[tokio::test]
    async fn a_held_lock_blocks_the_next_cas_on_the_same_key() {
        let store = store();
        let mut holder = DistributedLock::new(store.clone(), "contested");
        holder.acquire().await.expect("acquire");

        // `acquire` retries until the key frees, so probe the primitive the
        // loop uses instead of hanging on the 10s TTL.
        let stolen = store
            .exclusive_set(
                holder.lock_key(),
                &RedisValue::String("rival".into()),
                Some(LOCK_TTL_SECS),
            )
            .expect("exclusive_set");
        assert!(!stolen, "the key is held, so the CAS must fail");
    }

    #[tokio::test]
    async fn release_frees_the_key_for_the_next_holder() {
        let store = store();
        let mut first = DistributedLock::new(store.clone(), "handoff");
        first.acquire().await.expect("acquire");
        first.release();

        let mut second = DistributedLock::new(store, "handoff");
        second.acquire().await.expect("second acquire");
        second.release();
    }

    #[tokio::test]
    async fn with_lock_runs_the_body_and_leaves_the_key_free() {
        let store = store();
        let mut lock = DistributedLock::new(store.clone(), "scoped");

        let result = lock
            .with_lock(async { Ok::<i32, BaseError>(7) })
            .await
            .expect("with_lock");
        assert_eq!(result, 7);

        // The key is gone, so a fresh lock can take it.
        let mut next = DistributedLock::new(store, "scoped");
        next.with_lock(async { Ok::<(), BaseError>(()) })
            .await
            .expect("second with_lock");
    }

    #[tokio::test]
    async fn dropping_a_held_lock_releases_it() {
        let store = store();
        {
            let mut lock = DistributedLock::new(store.clone(), "dropped");
            lock.acquire().await.expect("acquire");
        }

        let mut next = DistributedLock::new(store, "dropped");
        next.with_lock(async { Ok::<(), BaseError>(()) })
            .await
            .expect("a dropped lock must not wedge the key");
    }

    #[tokio::test]
    async fn a_lock_expired_to_someone_else_is_not_deleted_on_release() {
        // distributed_lock.py:30-32 — the value check.
        let store = store();
        let mut lock = DistributedLock::new(store.clone(), "stolen");
        lock.acquire().await.expect("acquire");

        // Simulate the TTL expiring and another process taking the key.
        store
            .set(&lock.lock_key, &RedisValue::String("someone-else".into()))
            .expect("steal");
        lock.release();

        assert_eq!(
            store.get(&lock.lock_key).expect("get"),
            RedisValue::String("someone-else".into()),
            "a lock we no longer own must survive our release"
        );
    }

    #[tokio::test]
    async fn release_without_acquire_is_a_noop() {
        // `lock_value is None` short-circuits.
        let store = store();
        let mut lock = DistributedLock::new(store.clone(), "untouched");
        lock.release();
        assert_eq!(store.get(lock.lock_key()).expect("get"), RedisValue::Null);
    }
}
