//! Response parser/decompressor registry for the foundation service_api tool.
//!
//! Mirrors Java `com.openjiuwen.core.foundation.tool.service_api.parser`
//! (6 classes translated to 5 rust modules). The registry is a process-wide
//! singleton (OnceLock) holding an ordered list of parsers plus a
//! content-encoding -> decompressor map; `parse()` decompresses (if needed)
//! then dispatches to the first parser whose `can_parse` matches.

mod decompressor;
mod json_text;
mod registry;
mod traits;

pub use decompressor::{DeflateDecompressor, GzipDecompressor};
pub use json_text::{JsonResponseParser, TextResponseParser};
pub use registry::ParserRegistry;
pub use traits::{BaseResponseDecompressor, BaseResponseParser};
