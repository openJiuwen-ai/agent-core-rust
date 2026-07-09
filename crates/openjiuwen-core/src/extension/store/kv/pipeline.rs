//! `KVStorePipeline` — batch-operation queue over a KV store.
//!
//! Rust port of Java `com.openjiuwen.spi.store.KVStorePipeline`.
//!
//! The Java pipeline is a queue of `Object[]` operations (`["set", k, v,
//! expiry]`, `["get", k]`, `["isExists", k]`) drained by an executor
//! function at `execute()`. Rust replaces the stringly-typed `Object[]` with
//! a tagged [`KvOp`] enum, but keeps the executor-as-callback shape so the
//! concrete `RedisStore` (and `InMemoryKVStore`) can supply their own
//! executor that routes back through their own methods — exactly as Java's
//! `RedisStore.pipeline()` returns `new KVStorePipeline(operations -> { ...
//! })`.

use std::sync::Mutex;

use super::value::RedisValue;

/// A single queued pipeline operation.
///
/// Mirrors the action strings Java's pipeline executor switches on
/// (`"set"`, `"get"`, `"isExists"`). `exists` is folded into `Exists` (Java's
/// `KVStorePipeline.exists` just queues an `"isExists"` action).
#[derive(Debug, Clone)]
pub enum KvOp {
    /// `SET key value [expiry]`. Result slot is `Null` (Java returns `null`).
    Set {
        key: String,
        value: RedisValue,
        expiry_secs: Option<u64>,
    },
    /// `GET key`. Result slot is the value (or `Null`).
    Get { key: String },
    /// `EXISTS key`. Result slot is a `Bool`.
    Exists { key: String },
}

impl KvOp {
    /// The action tag, matching the Java string the executor switches on.
    pub fn action(&self) -> &'static str {
        match self {
            KvOp::Set { .. } => "set",
            KvOp::Get { .. } => "get",
            KvOp::Exists { .. } => "isExists",
        }
    }
}

/// A batch-operation executor: runs a list of ops and returns one result per op.
///
/// Implementations route each op back through the owning store's methods
/// (Java's `RedisStore.pipeline()` executor calls `this.setInternal`/
/// `this.get`/`this.isExists`).
pub trait KvPipelineExecutor: Send + Sync {
    fn execute(&self, ops: &[KvOp]) -> Vec<RedisValue>;
}

/// The pipeline handle callers drive. Queues ops, drains them on `execute`.
///
/// `Mutex`-guarded because Java's `KVStorePipeline` is mutable shared state
/// (`operations` list + `execute()` clears it); a Rust pipeline may be held
/// behind an `Arc` and driven from multiple worker threads.
pub struct KvStorePipeline {
    executor: Box<dyn KvPipelineExecutor>,
    ops: Mutex<Vec<KvOp>>,
}

impl KvStorePipeline {
    /// Build with a concrete executor (the store supplies its own).
    pub fn new(executor: Box<dyn KvPipelineExecutor>) -> Self {
        Self {
            executor,
            ops: Mutex::new(Vec::new()),
        }
    }

    /// Queue a `set` (no expiry).
    pub fn set(&self, key: impl Into<String>, value: RedisValue) {
        self.push(KvOp::Set {
            key: key.into(),
            value,
            expiry_secs: None,
        });
    }

    /// Queue a `set` with an expiry in seconds.
    pub fn set_with_expiry(
        &self,
        key: impl Into<String>,
        value: RedisValue,
        expiry_secs: u64,
    ) {
        self.push(KvOp::Set {
            key: key.into(),
            value,
            expiry_secs: Some(expiry_secs),
        });
    }

    /// Queue a `get`.
    pub fn get(&self, key: impl Into<String>) {
        self.push(KvOp::Get { key: key.into() });
    }

    /// Queue an `exists` (Java `exists`/`isExists` both queue the same op).
    pub fn exists(&self, key: impl Into<String>) {
        self.push(KvOp::Exists { key: key.into() });
    }

    fn push(&self, op: KvOp) {
        if let Ok(mut q) = self.ops.lock() {
            q.push(op);
        }
    }

    /// Drain all queued ops, returning one result per op (in queue order),
    /// then clear the queue (mirrors Java `execute()` → `operations.clear()`).
    pub fn execute(&self) -> Vec<RedisValue> {
        let ops = {
            let mut q = match self.ops.lock() {
                Ok(q) => q,
                Err(_) => return Vec::new(),
            };
            std::mem::take(&mut *q)
        };
        self.executor.execute(&ops)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An executor that records the ops it saw and returns action tags.
    struct RecordingExecutor {
        seen: Mutex<Vec<&'static str>>,
    }

    impl KvPipelineExecutor for RecordingExecutor {
        fn execute(&self, ops: &[KvOp]) -> Vec<RedisValue> {
            let mut out = Vec::with_capacity(ops.len());
            for op in ops {
                if let Ok(mut s) = self.seen.lock() {
                    s.push(op.action());
                }
                out.push(match op {
                    KvOp::Set { .. } => RedisValue::Null,
                    KvOp::Get { key, .. } => RedisValue::String(format!("val:{key}")),
                    KvOp::Exists { .. } => RedisValue::Bool(true),
                });
            }
            out
        }
    }

    #[test]
    fn queues_and_drains_in_order() {
        let exec = Box::new(RecordingExecutor {
            seen: Mutex::new(Vec::new()),
        });
        // Keep a handle to the recorded ops via a second arc-less path: just
        // re-implement as a local capturing executor. (The struct above holds
        // its own vec.)
        let seen_ref = exec.seen.lock().map(|v| v.clone()).unwrap_or_default();
        let _ = seen_ref; // taker to satisfy borrow; real assertion below
        let pipe = KvStorePipeline::new(exec);
        pipe.set("a", RedisValue::String("1".into()));
        pipe.set_with_expiry("b", RedisValue::String("2".into()), 5);
        pipe.get("a");
        pipe.exists("b");

        let results = pipe.execute();
        assert_eq!(results.len(), 4);
        assert!(matches!(results[0], RedisValue::Null));
        assert!(matches!(results[1], RedisValue::Null));
        assert_eq!(results[2].as_str(), Some("val:a"));
        assert!(matches!(results[3], RedisValue::Bool(true)));
    }

    #[test]
    fn execute_clears_the_queue() {
        let exec: Box<dyn KvPipelineExecutor> = Box::new(RecordingExecutor {
            seen: Mutex::new(Vec::new()),
        });
        let pipe = KvStorePipeline::new(exec);
        pipe.get("x");
        let first = pipe.execute();
        assert_eq!(first.len(), 1);
        // Second execute with no new ops → empty (queue was cleared).
        let second = pipe.execute();
        assert!(second.is_empty());
    }
}
