//! Process-global registries for the capability surfaces `openjiuwen-core`
//! deliberately does not sink.
//!
//! `ResourceMgr::add_workflow` / `get_workflow` / `remove_workflow` are
//! hard-coded `ConfigError` stubs in the Rust core:
//!
//! ```text
//! "workflow engine retained in java per R-2/R-3 (not sunk to rust core)"
//! ```
//!
//! and the core has no component abstraction at all. The C ABI therefore owns
//! the two registries those capabilities need:
//!
//! * `components` — callback-driven component handles (see [`crate::component`]).
//! * `workflows` — built workflow handles addressable by id, so a workflow node
//!   of type `workflow` can invoke a sub-workflow. This is what gives
//!   `WorkflowConfig::workflow_max_nesting_depth` an actual meaning.
//!
//! Both maps sit behind **one** lock so a workflow run never has to acquire two
//! locks (and cannot deadlock against itself). This deliberately mirrors
//! `Runner::global()`'s process-global `OnceLock` shape.
//!
//! Agents are *not* duplicated here — `ResourceMgr` already owns them and a
//! workflow node of type `agent` resolves through `ResourceMgr` instead.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock};

use crate::component::OpenJiuwenComponent;
use crate::workflow::OpenJiuwenWorkflow;

/// The two registries, under a single lock.
#[derive(Default)]
pub struct CapiRegistry {
    components: HashMap<String, Arc<OpenJiuwenComponent>>,
    workflows: HashMap<String, Arc<OpenJiuwenWorkflow>>,
}

/// The process-global registry (mirrors `Runner::global()`'s `OnceLock` shape).
pub fn registry() -> &'static RwLock<CapiRegistry> {
    static REGISTRY: OnceLock<RwLock<CapiRegistry>> = OnceLock::new();
    REGISTRY.get_or_init(|| RwLock::new(CapiRegistry::default()))
}

// ---------------------------------------------------------------------------
// Components
// ---------------------------------------------------------------------------

/// Register (or replace) a component under its id. Returns the replaced handle.
pub fn register_component(component: Arc<OpenJiuwenComponent>) -> Option<Arc<OpenJiuwenComponent>> {
    registry().write().ok().and_then(|mut registry| {
        registry
            .components
            .insert(component.id().to_string(), component)
    })
}

/// Remove a component by id. `true` when something was removed.
pub fn unregister_component(id: &str) -> bool {
    registry()
        .write()
        .map(|mut registry| registry.components.remove(id).is_some())
        .unwrap_or(false)
}

/// Look up a component by id.
pub fn get_component(id: &str) -> Option<Arc<OpenJiuwenComponent>> {
    registry()
        .read()
        .ok()
        .and_then(|registry| registry.components.get(id).cloned())
}

/// All registered component ids, sorted.
pub fn list_components() -> Vec<String> {
    registry()
        .read()
        .map(|registry| {
            let mut ids: Vec<String> = registry.components.keys().cloned().collect();
            ids.sort();
            ids
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Workflows
// ---------------------------------------------------------------------------

/// Register (or replace) a workflow under `id`. Returns the replaced handle.
pub fn register_workflow(
    id: &str,
    workflow: Arc<OpenJiuwenWorkflow>,
) -> Option<Arc<OpenJiuwenWorkflow>> {
    registry()
        .write()
        .ok()
        .and_then(|mut registry| registry.workflows.insert(id.to_string(), workflow))
}

/// Remove a workflow by id. `true` when something was removed.
pub fn unregister_workflow(id: &str) -> bool {
    registry()
        .write()
        .map(|mut registry| registry.workflows.remove(id).is_some())
        .unwrap_or(false)
}

/// Look up a workflow by id.
pub fn get_workflow(id: &str) -> Option<Arc<OpenJiuwenWorkflow>> {
    registry()
        .read()
        .ok()
        .and_then(|registry| registry.workflows.get(id).cloned())
}

/// All registered workflow ids, sorted.
pub fn list_workflows() -> Vec<String> {
    registry()
        .read()
        .map(|registry| {
            let mut ids: Vec<String> = registry.workflows.keys().cloned().collect();
            ids.sort();
            ids
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::OpenJiuwenComponentCallbacks;
    use crate::abi::{
        owned_json, OpenJiuwenError, OpenJiuwenJsonView, OpenJiuwenOwnedJson, STATUS_OK,
    };
    use std::ffi::c_void;

    unsafe extern "C" fn identity(
        _userdata: *mut c_void,
        input: OpenJiuwenJsonView,
        output: *mut OpenJiuwenOwnedJson,
        _error: *mut OpenJiuwenError,
    ) -> i32 {
        let bytes = std::slice::from_raw_parts(input.data, input.size);
        let value: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        *output = owned_json(&value).unwrap();
        STATUS_OK
    }

    fn component(id: &str) -> Arc<OpenJiuwenComponent> {
        let callbacks = OpenJiuwenComponentCallbacks {
            struct_size: std::mem::size_of::<OpenJiuwenComponentCallbacks>() as u32,
            userdata: std::ptr::null_mut::<c_void>(),
            run: Some(identity),
            process_stream_input: Some(identity),
            get_stream_filter: None,
            notify_cancel: None,
            notify_timeout: None,
            destroy: None,
        };
        Arc::new(OpenJiuwenComponent::new(id, id, "component", callbacks).unwrap())
    }

    #[test]
    fn component_register_lookup_unregister() {
        assert!(register_component(component("reg-a")).is_none());
        assert!(get_component("reg-a").is_some());
        assert!(list_components().contains(&"reg-a".to_string()));
        // re-register replaces and hands back the previous handle
        assert!(register_component(component("reg-a")).is_some());
        assert!(unregister_component("reg-a"));
        assert!(get_component("reg-a").is_none());
        assert!(!unregister_component("reg-a"));
    }

    #[test]
    fn workflow_register_lookup_unregister() {
        let workflow = Arc::new(
            OpenJiuwenWorkflow::from_json(serde_json::json!({"card": {"id": "wf-reg"}})).unwrap(),
        );
        assert!(register_workflow("wf-reg", workflow).is_none());
        assert!(get_workflow("wf-reg").is_some());
        assert!(list_workflows().contains(&"wf-reg".to_string()));
        assert!(unregister_workflow("wf-reg"));
        assert!(get_workflow("wf-reg").is_none());
    }
}
