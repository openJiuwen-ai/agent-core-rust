//! Task-scoped id for one chat-model invocation (mirrors java
//! `com.openjiuwen.core.foundation.llm.ModelCallIdContext`).
//!
//! Lets framework `Before request chat model` logs share the same
//! `model_call_id` as `[LLM-INPUT]` / `[LLM-OUTPUT]`. The java original lives
//! in `openjiuwen_extension` so core stays clean.
//!
//! Java backs this with a `ThreadLocal`, which does not survive tokio's
//! work-stealing runtime: the LLM request is built after `.await` points that
//! can move the future to another worker thread. The state therefore lives in
//! the per-task `task_local!` in `common::llm_task_scope` (co-entered with the
//! round scope by `ReactRoundContext::bind_task_scope`; 2026-09-30 §5.1 moved
//! it out of `duplexagent` so this module carries no upward edge), and this
//! module keeps java's flat `set`/`get`/`clear` API over it.

use crate::common::llm_task_scope as scope;
use serde_json::Value;
use std::collections::HashMap;

/// Callback `extra` / log field key (mirrors java `ModelCallIdContext.EXTRA_KEY`).
pub const EXTRA_KEY: &str = "model_call_id";

/// Set the current task scope's `model_call_id`.
///
/// A blank id clears the slot (matches java `ModelCallIdContext.set` which
/// calls `CURRENT.remove()` on blank input). A non-blank id is trimmed before
/// storage.
pub fn set(model_call_id: &str) {
    scope::set_model_call_id(model_call_id);
}

/// Get the current task scope's `model_call_id`, or an empty string if unset
/// (matches java `ModelCallIdContext.get` which returns `""` for null).
pub fn get() -> String {
    scope::current_model_call_id().unwrap_or_default()
}

/// Clear the current task scope's `model_call_id` (matches java
/// `ModelCallIdContext.clear`).
pub fn clear() {
    scope::clear_model_call_id();
}

/// Generate a fresh id in java's shape: uuid without dashes, first 12 chars
/// (mirrors `ModelCallIdContext.newId`).
pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..12].to_string()
}

/// Reuse `extra["model_call_id"]` when non-blank, else allocate one and stamp
/// it back; binds the result to the task scope. Mirrors java
/// `ModelCallIdContext.bind(Map)`.
pub fn bind(extra: &mut HashMap<String, Value>) -> String {
    let existing = extra
        .get(EXTRA_KEY)
        .and_then(|v| match v {
            serde_json::Value::String(s) => Some(s.clone()),
            serde_json::Value::Null => None,
            other => Some(other.to_string()),
        })
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let id = match existing {
        Some(id) => id,
        None => {
            let id = new_id();
            extra.insert(EXTRA_KEY.to_string(), serde_json::Value::String(id.clone()));
            id
        }
    };
    set(&id);
    id
}

/// 给可选的回调附加数据绑定调用标识。仅当调用方未提供映射时，才把新映射交给回调保存。
pub fn bind_with_sink(
    extra: Option<&mut HashMap<String, Value>>,
    mut extra_sink: impl FnMut(HashMap<String, Value>),
) -> String {
    if let Some(existing) = extra {
        return bind(existing);
    }
    let mut created = HashMap::new();
    let id = bind(&mut created);
    extra_sink(created);
    id
}

/// Allocate and bind when the slot is empty (LLM client fallback) - mirrors
/// java `ModelCallIdContext.ensureBound`.
pub fn ensure_bound() -> String {
    let existing = get();
    if !existing.trim().is_empty() {
        return existing;
    }
    let id = new_id();
    set(&id);
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::HashMap;

    async fn in_scope<R, F: std::future::Future<Output = R>>(f: F) -> R {
        scope::bind_scope(Some("task-mcid".into()), f).await
    }

    #[tokio::test]
    async fn get_returns_empty_when_unset() {
        assert_eq!(in_scope(async { get() }).await, "");
    }

    #[tokio::test]
    async fn set_and_get_roundtrip() {
        let v = in_scope(async {
            set("call-abc-123");
            get()
        })
        .await;
        assert_eq!(v, "call-abc-123");
    }

    #[tokio::test]
    async fn set_trims_whitespace() {
        let v = in_scope(async {
            set("  call-xyz  ");
            get()
        })
        .await;
        assert_eq!(v, "call-xyz");
    }

    #[tokio::test]
    async fn set_blank_clears_slot() {
        let v = in_scope(async {
            set("call-1");
            set("   ");
            get()
        })
        .await;
        assert_eq!(v, "");
    }

    #[tokio::test]
    async fn clear_empties_slot() {
        let v = in_scope(async {
            set("call-2");
            clear();
            get()
        })
        .await;
        assert_eq!(v, "");
    }

    /// Outside a bound task scope `get` degrades to empty instead of panicking.
    #[tokio::test]
    async fn get_outside_scope_is_empty() {
        set("call-no-scope");
        assert_eq!(get(), "");
    }

    /// Sibling task scopes must not observe each other's id.
    #[tokio::test]
    async fn state_is_task_scoped() {
        in_scope(async { set("call-isolated") }).await;
        assert_eq!(in_scope(async { get() }).await, "");
    }

    #[test]
    fn new_id_matches_java_shape() {
        let id = new_id();
        assert_eq!(id.len(), 12);
        assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[tokio::test]
    async fn bind_allocates_and_stamps_extra() {
        let (id, extra) = in_scope(async {
            let mut extra: HashMap<String, serde_json::Value> = HashMap::new();
            let id = bind(&mut extra);
            (id, extra)
        })
        .await;
        assert_eq!(id.len(), 12);
        assert_eq!(
            extra.get(EXTRA_KEY).and_then(|v| v.as_str()),
            Some(id.as_str())
        );
    }

    #[tokio::test]
    async fn bind_reuses_existing_extra_value() {
        let (id, bound) = in_scope(async {
            let mut extra: HashMap<String, serde_json::Value> = HashMap::new();
            extra.insert(EXTRA_KEY.to_string(), serde_json::json!("preset-id-99"));
            let id = bind(&mut extra);
            (id, get())
        })
        .await;
        assert_eq!(id, "preset-id-99");
        assert_eq!(bound, "preset-id-99");
    }

    #[tokio::test]
    async fn bind_replaces_blank_extra_value() {
        let (id, extra) = in_scope(async {
            let mut extra: HashMap<String, serde_json::Value> = HashMap::new();
            extra.insert(EXTRA_KEY.to_string(), serde_json::json!("   "));
            let id = bind(&mut extra);
            (id, extra)
        })
        .await;
        assert_eq!(id.len(), 12);
        assert_eq!(
            extra.get(EXTRA_KEY).and_then(|v| v.as_str()),
            Some(id.as_str())
        );
    }

    #[tokio::test]
    async fn bind_sends_only_new_maps_after_installing_the_id() {
        in_scope(async {
            let mut saved = None;
            let id = bind_with_sink(None, |map| {
                assert_eq!(map[EXTRA_KEY], get());
                saved = Some(map);
            });
            let mut extra = saved.unwrap();
            assert_eq!(extra[EXTRA_KEY], id);
            extra.insert(EXTRA_KEY.into(), serde_json::json!(123));
            assert_eq!(
                bind_with_sink(Some(&mut extra), |_| panic!("must reuse extra")),
                "123"
            );
            assert_eq!(get(), "123");
            assert_eq!(extra[EXTRA_KEY], 123);
        })
        .await;
    }

    #[tokio::test]
    async fn ensure_bound_reuses_then_allocates() {
        let reused = in_scope(async {
            set("call-existing");
            ensure_bound()
        })
        .await;
        assert_eq!(reused, "call-existing");

        let allocated = in_scope(async { ensure_bound() }).await;
        assert_eq!(allocated.len(), 12);
    }
}
