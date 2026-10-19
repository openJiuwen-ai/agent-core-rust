//! Workflow tool components — Rust port of
//! `openjiuwen/core/workflow/components/tool/` (v0.1.19).
//!
//! Upstream's `tool/__init__.py` is **empty**, but `workflow/__init__.py:55-67`
//! re-exports both halves at the package root: `tool_comp`'s
//! `ToolComponent`/`ToolComponentConfig` and the twelve names
//! `tool/http/__init__.py` re-exports. The layout here is:
//!
//! - [`tool_comp`] — `tool_comp.py`: [`ToolComponent`] and its
//!   [`ToolExecutable`], with the tool arriving by **explicit injection**
//!   (Python's `Runner.resource_mgr.get_tool(tool_id)` path — see the module
//!   docs for the divergence and why it is the recorded 2026-10-03 decision).
//! - [`http`] (C36.2) — `tool/http/`: [`HTTPRequestComponent`], whose `aiohttp`
//!   session becomes a `reqwest` client. The package's twelve names are
//!   re-exported below, so `workflow/__init__.py:56-67` can lift them in one
//!   hop.

pub mod http;
pub mod tool_comp;

// `workflow/__init__.py:56-67` — the twelve names `tool/http/__init__.py`
// re-exports (the package's own module docs split them into the upstream
// twelve and the Rust-only additions).
pub use http::{
    HTTPRequestComponent, HttpAdvancedOptionsConfig, HttpAuthConfig, HttpAuthType,
    HttpComponentConfig, HttpContentType, HttpRateLimitConfig, HttpRequestBodyConfig,
    HttpRequestParamConfig, HttpResponseFormat, HttpResponseHandlingConfig, HttpRetryConfig,
};
pub use http::{
    HTTPRequestExecutable, HttpAuthLocation, HttpBackoffType, HttpHeaders, HttpRateLimitUnit,
    HttpResponseMode, ProcessedParams, RawResponse, RequestBody, ResponseContent,
    TEXT_CONTENT_TYPES,
};

pub use tool_comp::{
    ToolComponent, ToolComponentConfig, ToolComponentInput, ToolComponentOutput, ToolExecutable,
};
