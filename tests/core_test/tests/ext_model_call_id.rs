//! Migrated from Java
//! `extension-contract/.../integration/ModelCallIdScenarioTest.java`.
//!
//! Rust differences:
//! - `ModelCallIdContext` uses a tokio task-local scope instead of a Java
//!   `ThreadLocal`; `set`/`get` are meaningful inside
//!   `duplexagent::schema::react_round_context::bind_task_scope`.
//! - `bind` takes `&mut HashMap<String, Value>` and has no callback overload
//!   (`bind(null, callback)` is replaced by inspecting the mutated map).

use std::collections::HashMap;

use openjiuwen_core::duplexagent::schema::react_round_context::{
    bind_background_completion_round, bind_task_scope, clear_task_scope,
    is_background_completion_round,
};
use openjiuwen_core::models::model_call_id_context as ModelCallIdContext;
use serde_json::{json, Value};

#[tokio::test]
async fn call_id_should_bind_reuse_generate_and_clear() {
    bind_task_scope(Some("task-mcid".to_string()), async {
        ModelCallIdContext::clear();
        assert_eq!(ModelCallIdContext::get(), "");

        let mut extra: HashMap<String, Value> = HashMap::new();
        let first = ModelCallIdContext::bind(&mut extra);
        assert_eq!(first.len(), 12);
        assert_eq!(extra.get(ModelCallIdContext::EXTRA_KEY), Some(&json!(first)));
        assert_eq!(ModelCallIdContext::get(), first);
        assert_eq!(
            ModelCallIdContext::bind(&mut extra),
            first,
            "existing extra id must be reused"
        );
        assert_eq!(ModelCallIdContext::ensure_bound(), first);

        ModelCallIdContext::set("  custom-id  ");
        assert_eq!(ModelCallIdContext::get(), "custom-id");
        ModelCallIdContext::set("  ");
        assert_eq!(ModelCallIdContext::get(), "");

        // Java overload: bind(null, callback) surfaces the newly created map.
        let mut created: HashMap<String, Value> = HashMap::new();
        let bound = ModelCallIdContext::bind(&mut created);
        assert_eq!(
            created.get(ModelCallIdContext::EXTRA_KEY),
            Some(&json!(bound))
        );
        assert_eq!(ModelCallIdContext::get(), bound);

        ModelCallIdContext::clear();
        let generated = ModelCallIdContext::ensure_bound();
        assert_eq!(generated.len(), 12);
        assert_eq!(ModelCallIdContext::get(), generated);
        ModelCallIdContext::clear();
        assert_eq!(ModelCallIdContext::get(), "");

        bind_background_completion_round(true);
        assert!(is_background_completion_round());
        bind_background_completion_round(false);
        assert!(!is_background_completion_round());
        bind_background_completion_round(true);
        clear_task_scope();
        assert!(!is_background_completion_round());
    })
    .await;

    // Outside a scope, model_call_id setters are no-ops and getters are empty.
    ModelCallIdContext::set("outside");
    assert_eq!(ModelCallIdContext::get(), "");
}
