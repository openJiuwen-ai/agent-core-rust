//! Runner base package — `com.openjiuwen.core.runner.base` rust mirror.
//!
//! Sub-modules:
//! - [`result`] — `Result<T>` trait + `Ok<T>` / `Error<T>` structs (the java
//!   sealed interface `permits Ok, Error`); replaces the former `RunnerResult`
//!   enum so a `Vec<Arc<dyn Result<T>>>` can hold a mix of Ok/Err objects,
//!   matching how the java `ResourceMgr` batches results.
//! - [`tag`] — tag constants (`ALL`/`GLOBAL`/`ACTIVE`/`INACTIVE`),
//!   `TagMatchStrategy` (moved from the old flat `base.rs`) and the new
//!   `TagUpdateStrategy` (mirrors java `TagUpdateStrategy` with the
//!   `isReplace` value preserved).
//! - [`providers`] — the four `@FunctionalInterface` provider SPIs
//!   (`AgentProvider` / `AgentGroupProvider` / `ModelProvider` /
//!   `WorkflowProvider`); java-only result types (`BaseGroup`, `Workflow`)
//!   are returned type-erased as `Arc<dyn Any + Send + Sync>` so the sysop
//!   thin shell can thread native handles through unchanged.

pub mod providers;
pub mod result;
pub mod tag_match_strategy;

pub use providers::{
    downcast_provider_output, AgentGroupProvider, AgentProvider, Exhaustible, ModelProvider,
    WorkflowProvider,
};
pub use result::{Error, Ok, Result};
pub use tag_match_strategy::{tags_match, TagMatchStrategy, TagUpdateStrategy};
