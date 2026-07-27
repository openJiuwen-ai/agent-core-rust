//! Provider functional interfaces.
//!
//! Mirrors the Java `com.openjiuwen.core.runner.base` provider SPI:
//! - [`AgentProvider`] — `Callable[..., BaseAgent]`
//! - [`AgentGroupProvider`] — `Callable[..., BaseGroup]`
//! - [`ModelProvider`] — `Callable[..., Model]`
//! - [`WorkflowProvider`] — `Callable[..., Workflow]`
//!
//! The Java SPIs are `@FunctionalInterface extends Supplier<T>` — plain sync
//! `T get()` factories with no failure channel. We mirror them as sync trait
//! `fn provide(&self) -> T`; the runtime returns concrete `Arc<dyn ...>` for
//! rust-known types (`BaseAgent`, `Model`) and an erased
//! `Arc<dyn Any + Send + Sync>` for types that still live only in java
//! (`BaseGroup`, `Workflow`), so the sysop thin-shell providers can wire java
//! handles through unchanged.

use std::any::Any;
use std::sync::Arc;

use crate::common::exception::{build_error, StatusCode};
use crate::foundation::llm::Model;
use crate::runner::base::Result;
use crate::single_agent::base::BaseAgent;

/// Provider functional interface for creating Agent instances.
///
/// Java: `@FunctionalInterface public interface AgentProvider<T> extends Supplier<T>`.
/// Rust mirrors `Supplier<T>#get()` as `provide(&self) -> Arc<dyn BaseAgent>`.
pub trait AgentProvider: Send + Sync {
    /// Create (or fetch a cached) agent instance.
    fn provide(&self) -> Arc<dyn BaseAgent>;
}

/// Provider functional interface for creating AgentGroup instances.
///
/// Java: `@FunctionalInterface public interface AgentGroupProvider<T> extends Supplier<T>`.
/// `BaseGroup` is not yet a rust type — the provider returns an erased
/// `Arc<dyn Any + Send + Sync>` that the java shell can populate with a
/// native handle.
pub trait AgentGroupProvider: Send + Sync {
    /// Create (or fetch a cached) agent group instance (type-erased).
    fn provide(&self) -> Arc<dyn Any + Send + Sync>;
}

/// Provider functional interface for creating Model instances.
///
/// Java: `@FunctionalInterface public interface ModelProvider extends Supplier<Model>`.
pub trait ModelProvider: Send + Sync {
    /// Create (or fetch a cached) model instance.
    fn provide(&self) -> Arc<Model>;
}

/// Provider functional interface for creating Workflow instances.
///
/// Java: `@FunctionalInterface public interface WorkflowProvider extends Supplier<Workflow>`.
/// `Workflow` is a java-only engine (per `core-rust-sink` proposal); the
/// provider returns an erased `Arc<dyn Any + Send + Sync>` carrying the
/// java workflow handle.
pub trait WorkflowProvider: Send + Sync {
    /// Create (or fetch a cached) workflow instance (type-erased).
    fn provide(&self) -> Arc<dyn Any + Send + Sync>;
}

/// Convenience: a provider that also reports whether it is exhausted (e.g. a
/// generator or pooled factory). Not all SPI providers implement this; the
/// default returns `false` to match the java `Supplier`-only contract.
#[allow(dead_code)]
pub trait Exhaustible: Send + Sync {
    /// Whether the provider has no more instances to yield.
    fn is_exhausted(&self) -> bool {
        false
    }
}

/// Generic helper used by runner internals to coerce an erased provider output
/// back into a concrete `Result<Arc<T>, _>` when the rust side knows the real
/// type. Returns [`crate::runner::base::Error`] when the downcast fails,
/// mirroring how the java runtime surfaces `ClassCastException` for mismatched
/// provider outputs.
pub fn downcast_provider_output<T: Any + Send + Sync>(
    erased: Arc<dyn Any + Send + Sync>,
) -> Arc<dyn Result<Arc<T>>>
where
    Arc<T>: Send + Sync,
{
    match erased.downcast::<T>() {
        Ok(concrete) => Arc::new(crate::runner::base::Ok::new(concrete)),
        Err(_erased) => {
            let err = build_error(
                StatusCode::Error,
                "agent group / workflow provider output downcast failed",
            );
            Arc::new(crate::runner::base::Error::new(err))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StaticGroupProvider;
    impl AgentGroupProvider for StaticGroupProvider {
        fn provide(&self) -> Arc<dyn Any + Send + Sync> {
            Arc::new("group-handle".to_string())
        }
    }

    struct StaticWorkflowProvider;
    impl WorkflowProvider for StaticWorkflowProvider {
        fn provide(&self) -> Arc<dyn Any + Send + Sync> {
            Arc::new(123_i64) // stand-in for a java workflow handle
        }
    }

    #[test]
    fn agent_group_provider_returns_erased() {
        let p = StaticGroupProvider;
        let g = p.provide();
        let s = g.downcast_ref::<String>().unwrap();
        assert_eq!(s, "group-handle");
    }

    #[test]
    fn workflow_provider_returns_erased() {
        let p = StaticWorkflowProvider;
        let w = p.provide();
        let n = w.downcast_ref::<i64>().unwrap();
        assert_eq!(*n, 123);
    }

    #[test]
    fn downcast_helper_success_and_failure() {
        let g: Arc<dyn Any + Send + Sync> = Arc::new("group-handle".to_string());
        let ok: Arc<dyn Result<Arc<String>>> = downcast_provider_output::<String>(g);
        assert!(ok.is_ok());
        let v = ok.get_value().expect("downcast should yield value");
        assert_eq!(**v, "group-handle");

        let bad: Arc<dyn Any + Send + Sync> = Arc::new(42_i64);
        let err: Arc<dyn Result<Arc<String>>> = downcast_provider_output::<String>(bad);
        assert!(err.is_error());
    }

    // Confirm `AgentProvider` / `ModelProvider` are object-safe and usable as
    // `Arc<dyn AgentProvider>` / `Arc<dyn ModelProvider>` (the shape the
    // runner stores). The provide() impls are unreachable in this test — we
    // only assert the trait objects can be held, mirroring how the sysop shell
    // holds providers without invoking them at construction time.
    #[test]
    fn agent_and_model_providers_are_object_safe() {
        struct UnreachableAgentProvider;
        impl AgentProvider for UnreachableAgentProvider {
            fn provide(&self) -> Arc<dyn BaseAgent> {
                unreachable!("test never calls provide")
            }
        }
        struct UnreachableModelProvider;
        impl ModelProvider for UnreachableModelProvider {
            fn provide(&self) -> Arc<Model> {
                unreachable!("test never calls provide")
            }
        }
        let _: Arc<dyn AgentProvider> = Arc::new(UnreachableAgentProvider);
        let _: Arc<dyn ModelProvider> = Arc::new(UnreachableModelProvider);
    }

    #[test]
    fn exhaustible_default_is_false() {
        struct P;
        impl Exhaustible for P {}
        assert!(!P.is_exhausted());
    }
}
