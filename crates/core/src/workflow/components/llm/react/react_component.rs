//! `react/react_component.py` — `ReActAgentComp`.
//!
//! The graph-construction holder: it keeps the config and hands out the
//! memoized [`ReActAgentCompExecutable`] the graph node runs.
//!
//! # Python → Rust mapping (react_component.py)
//!
//! | Python | here |
//! |---|---|
//! | `ReActAgentComp` (10) | [`ReActAgentComp`] |
//! | `__init__` (11-14) | [`ReActAgentComp::new`] |
//! | `executable` property (16-20) | [`ReActAgentComp::executable`] |
//! | `to_executable` (22-23) | [`ComponentComposable::to_executable`] |
//! | `add_component` (25-27) | **not overridden** — byte-identical to the base default (`component.py:235-248`), which the Rust trait already provides |

use std::sync::{Arc, Mutex};

use crate::graph::executable::Executable;
use crate::workflow::components::component::ComponentComposable;

use super::react_config::ReActAgentCompConfig;
use super::react_executable::ReActAgentCompExecutable;

/// Python `ReActAgentComp` (react_component.py:10).
pub struct ReActAgentComp {
    /// Python `self._config` (react_component.py:13).
    config: ReActAgentCompConfig,
    /// Python's lazy `self._executable` (react_component.py:14-20) — memoized,
    /// so every `add_component` / `executable` read shares one node runtime
    /// (the injection seam a caller uses to reach the registered agent).
    executable: Mutex<Option<Arc<ReActAgentCompExecutable>>>,
}

impl ReActAgentComp {
    /// Python `__init__` (react_component.py:11-14).
    pub fn new(config: ReActAgentCompConfig) -> Self {
        Self {
            config,
            executable: Mutex::new(None),
        }
    }

    /// Python's `config` attribute (react_component.py:13).
    pub fn config(&self) -> &ReActAgentCompConfig {
        &self.config
    }

    /// Python's `executable` property (react_component.py:16-20): build the
    /// [`ReActAgentCompExecutable`] once and reuse it. Infallible (unlike
    /// `LLMComponent::executable`) — upstream's `to_executable` constructs
    /// without validating anything.
    pub fn executable(&self) -> Arc<ReActAgentCompExecutable> {
        if let Some(executable) = self
            .executable
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
        {
            return executable;
        }
        let executable = Arc::new(ReActAgentCompExecutable::new(self.config.clone()));
        *self
            .executable
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(executable.clone());
        executable
    }
}

impl ComponentComposable for ReActAgentComp {
    /// Python `to_executable` (react_component.py:22-23).
    fn to_executable(&self) -> Arc<dyn Executable> {
        self.executable()
    }

    // `add_component` is upstream's explicit override of the `ComponentComposable`
    // default with a byte-identical body (react_component.py:25-27 vs
    // component.py:235-248), so the trait default stands in for it.
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    /// `test_component_creation` (test_react_agent_workflow.py:21-34): the
    /// component builds and its `executable` property answers.
    #[test]
    fn component_creation_yields_an_executable() {
        let component = ReActAgentComp::new(ReActAgentCompConfig::default());
        assert_eq!(
            component.config().0.model_provider,
            ReActAgentCompConfig::default().0.model_provider
        );
        assert_eq!(
            component.executable().class_name(),
            "ReActAgentCompExecutable"
        );
    }

    /// The `executable` property (react_component.py:16-20) memoizes: every
    /// read hands back the same runtime, so the node the graph runs and the one
    /// a caller reaches through the property are one object.
    #[test]
    fn executable_is_memoized() {
        let component = ReActAgentComp::new(ReActAgentCompConfig::default());
        let first = component.executable();
        let second = component.executable();
        assert!(Arc::ptr_eq(&first, &second));
    }

    /// `to_executable` (react_component.py:22-23) is the same memoized
    /// executable, seen as the graph's `dyn Executable`.
    #[test]
    fn to_executable_is_the_memoized_executable() {
        let component = ReActAgentComp::new(ReActAgentCompConfig::default());
        let direct = component.executable();
        let as_executable = component.to_executable();
        assert_eq!(
            Arc::as_ptr(&direct) as *const (),
            Arc::as_ptr(&as_executable) as *const ()
        );
    }
}
