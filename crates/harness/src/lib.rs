//! Extensible agent harness assembly built on `openjiuwen-core` runtime contracts.
//!
//! The crate supplies reusable runtime composition, capabilities, rails and
//! services. Product policy and UI orchestration remain in upper layers.

pub mod factory;
pub mod interactions;
pub mod profiles;
pub mod rails;
pub mod runtime;
pub mod schema;
pub mod security;
pub mod services;
pub mod subagents;
pub mod tools;

#[cfg(any(test, feature = "test-support"))]
pub mod testing;

pub use factory::{CapabilityProvider, HarnessBuilder, ReactHarnessFactory, ToolCatalog};
pub use runtime::{HarnessRailFactory, HarnessRuntimeFactory};
pub use schema::HarnessBindOptions;
