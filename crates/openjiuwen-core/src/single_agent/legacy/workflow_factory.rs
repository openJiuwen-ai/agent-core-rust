//! Legacy workflow factory. Mirrors Java
//! `com.openjiuwen.core.singleagent.legacy.WorkflowFactory`.
//!
//! **Divergence - opaque placeholders:** java `WorkflowFactory implements
//! Supplier<Workflow>` and builds a `WorkflowCard`. The `Workflow` runtime and
//! `WorkflowCard` types stay java (sysop/workflow thin shell per the sink
//! scope), so the factory closure returns an opaque [`serde_json::Value`]
//! (workflow-instance placeholder) and the card is an opaque `Value` too. This
//! matches Step 2's `Ability::Workflow(Value)` placeholder pattern in
//! [`crate::single_agent::ability`].

use serde_json::Value;
use std::sync::Arc;

/// Legacy workflow factory - a concurrency-safe supplier of fresh workflow
/// instances on each call.
///
/// Mirrors Java `com.openjiuwen.core.singleagent.legacy.WorkflowFactory`.
/// `get()` invokes the factory closure each call (a new opaque `Value`
/// placeholder per call); `card()` exposes the registration descriptor built
/// from the id/version/name/description/input-schema args.
#[derive(Clone)]
pub struct WorkflowFactory {
    factory: Arc<dyn Fn() -> Value + Send + Sync>,
    workflow_card: Value,
}

impl WorkflowFactory {
    /// Full constructor (java 6-arg). Builds the registration card from the
    /// id/version + optional name/description/input-schema.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        workflow_id: &str,
        workflow_version: &str,
        factory: Arc<dyn Fn() -> Value + Send + Sync>,
        workflow_name: Option<&str>,
        workflow_description: Option<&str>,
        input_schema: Option<Value>,
    ) -> Self {
        // Opaque placeholder for java `WorkflowCard`. Keys mirror the java
        // POJO fields (id/name/description/version/inputParams) so the shape
        // is recognizable if a future workflow sink consumes it.
        let workflow_card = serde_json::json!({
            "id": workflow_id,
            "name": workflow_name.unwrap_or(""),
            "description": workflow_description.unwrap_or(""),
            "version": workflow_version,
            "inputParams": input_schema.unwrap_or(Value::Null),
        });
        Self {
            factory,
            workflow_card,
        }
    }

    /// Shorthand constructor (java 3-arg) - empty name/description, no schema.
    pub fn with_id_version(
        workflow_id: &str,
        workflow_version: &str,
        factory: Arc<dyn Fn() -> Value + Send + Sync>,
    ) -> Self {
        Self::new(workflow_id, workflow_version, factory, None, None, None)
    }

    /// The workflow registration card (opaque `Value` placeholder for java
    /// `WorkflowCard`).
    pub fn card(&self) -> &Value {
        &self.workflow_card
    }

    /// Return a new workflow instance (opaque `Value` placeholder for java
    /// `Workflow`) on each call.
    pub fn get(&self) -> Value {
        (self.factory)()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_carries_id_version_and_optional_metadata() {
        let f = WorkflowFactory::new(
            "wf-1",
            "1.0",
            Arc::new(|| serde_json::json!({"kind": "workflow"})),
            Some("Weather"),
            Some("Fetches weather"),
            Some(serde_json::json!({"city": "string"})),
        );
        let card = f.card();
        assert_eq!(card["id"], "wf-1");
        assert_eq!(card["version"], "1.0");
        assert_eq!(card["name"], "Weather");
        assert_eq!(card["description"], "Fetches weather");
        assert_eq!(card["inputParams"]["city"], "string");
    }

    #[test]
    fn bare_ctor_uses_empty_metadata() {
        let f = WorkflowFactory::with_id_version(
            "wf-2",
            "2.0",
            Arc::new(|| serde_json::json!({})),
        );
        let card = f.card();
        assert_eq!(card["id"], "wf-2");
        assert_eq!(card["version"], "2.0");
        assert_eq!(card["name"], "");
        assert_eq!(card["inputParams"], serde_json::Value::Null);
    }

    #[test]
    fn get_invokes_factory_fresh_each_call() {
        let f = WorkflowFactory::with_id_version(
            "wf-3",
            "1.0",
            Arc::new(|| serde_json::json!({"ts": "now"})),
        );
        let a = f.get();
        let b = f.get();
        assert_eq!(a["ts"], "now");
        assert_eq!(b["ts"], "now");
    }
}
