//! SPI to resolve a background-completion query formatter without depending
//! on the react runtime config.
//!
//! Mirrors Java `BackgroundCompletionQueryFormatterSource` (1:1 file mirror,
//! interface). `ReactRuntimeConfig` implements it.

use super::background_completion_query_formatter::BackgroundCompletionQueryFormatter;

/// SPI to resolve a formatter without depending on the react runtime config -
/// mirrors Java `BackgroundCompletionQueryFormatterSource`.
pub trait BackgroundCompletionQueryFormatterSource: Send + Sync {
    fn background_completion_query_formatter(&self) -> &dyn BackgroundCompletionQueryFormatter;
}
