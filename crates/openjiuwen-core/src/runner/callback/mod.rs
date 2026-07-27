//! Callback framework package — `com.openjiuwen.core.runner.callback` rust mirror.
//!
//! Sub-modules:
//! - [`types`] — enums (`HookType`/`ChainAction`/`FilterAction`) + structs
//!   (`CallbackInfo`/`CallbackMetrics`/`FilterResult`/`ChainResult`/
//!   `ChainContext`/`ExceptionContext`) and the `Callback` type alias.
//! - [`filter`] — `EventFilter` trait + 8 filter impls (`Auth`/`Logging`/
//!   `Validation`/`Conditional`/`ParamModify`/`RateLimit`/`CircuitBreaker`).
//! - [`chain`] — `CallbackChain` (sequential execution + rollback).
//! - [`framework`] — `CallbackFramework` (registration, triggering,
//!   metrics, history, state persistence, decorator-style DSL).
//!
//! The Java `Function<Map<String,Object>, Object>` callback becomes
//! `types::Callback = Arc<dyn Fn(HashMap<String, Value>) -> Value + Send + Sync>`;
//! positional `Object[] args` ride under key `"_args"` as `Value::Array`.

pub mod chain;
pub mod filter;
pub mod framework;
pub mod types;

pub use chain::CallbackChain;
pub use filter::{
    AuthFilter, CircuitBreakerFilter, ConditionalFilter, EventFilter, LoggingFilter,
    ParamModifyFilter, RateLimitFilter, ValidationFilter,
};
pub use framework::CallbackFramework;
pub use types::{
    epoch_seconds, Callback, CallbackInfo, CallbackInfoBuilder, CallbackMetrics,
    ChainAction, ChainContext, ChainError, ChainResult, ChainResultBuilder,
    ErrorHandler, FilterAction, FilterResult, FilterResultBuilder, Hook, HookType,
    RollbackHandler,
};

// Re-export the no-op stub consumers expected by `runner.rs` until the full
// framework is wired. The `CallbackFramework` in `framework` supersedes the
// former flat `callback.rs` stub.
