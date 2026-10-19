//! `workflow/components/tool/http/` — Rust port of
//! `openjiuwen/core/workflow/components/tool/http/` (v0.1.19).
//!
//! Upstream's `http/__init__.py` re-exports exactly twelve names (the first
//! twelve below, in its order); `workflow/__init__.py:56-67` lifts the same
//! twelve to the `workflow` package root. The remaining names are Rust-only:
//!
//! - the four enums Python spells as bare `Literal[…]` annotations
//!   ([`HttpAuthLocation`], [`HttpResponseMode`], [`HttpBackoffType`],
//!   [`HttpRateLimitUnit`]) — see the component's module docs;
//! - [`HttpHeaders`], the `Union[Dict[str, str], str]` of
//!   `HttpRequestParamConfig.headers`;
//! - the typed returns [`ProcessedParams`] / [`RawResponse`] /
//!   [`ResponseContent`] / [`RequestBody`] that replace `process_inputs`'s and
//!   `make_request`'s plain dicts;
//! - [`HTTPRequestExecutable`], `HTTPRequestComponent`'s separate
//!   `to_executable()` result (`http_request_component.py:507-512`);
//! - [`TEXT_CONTENT_TYPES`], the constant held as a class attribute of
//!   `HTTPRequestExecutable` (`http_request_component.py:137-138`) — Rust has
//!   no class namespace to hang it on, so it is a module constant here and the
//!   component's doc records the move.

pub mod http_request_component;

pub use http_request_component::{
    HTTPRequestComponent, HttpAdvancedOptionsConfig, HttpAuthConfig, HttpAuthType,
    HttpComponentConfig, HttpContentType, HttpRateLimitConfig, HttpRequestBodyConfig,
    HttpRequestParamConfig, HttpResponseFormat, HttpResponseHandlingConfig, HttpRetryConfig,
};

pub use http_request_component::{
    HTTPRequestExecutable, HttpAuthLocation, HttpBackoffType, HttpHeaders, HttpRateLimitUnit,
    HttpResponseMode, ProcessedParams, RawResponse, RequestBody, ResponseContent,
    TEXT_CONTENT_TYPES,
};
