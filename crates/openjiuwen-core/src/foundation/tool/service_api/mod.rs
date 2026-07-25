//! service_api tool — RESTful HTTP API execution. Mirrors Java
//! `com.openjiuwen.core.foundation.tool.service_api`.
//!
//! - [`api_param`]: `ApiParamLocation` enum + `ApiParamMapper` (distributes
//!   inputs across query/path/body/header by schema).
//! - [`restful_api_card`]: `RestfulApiCard` (extends `ToolCard`) + builder.
//! - [`restful_api`]: `RestfulApi` (impl [`Tool`]) — reqwest HTTP pipeline
//!   (validate → map → build request → SSL + proxy → validate → parse).
//! - [`parser`]: response parser registry (gzip/deflate + JSON/text).
pub mod api_param;
pub mod parser;
pub mod restful_api;
pub mod restful_api_card;
