//! In-flight delegation placeholder content.
//!
//! Mirrors Java `SyntheticTaContent` (1:1 file mirror) — the synthetic T*A*
//! pair record used by the in-flight formatter SPI (see
//! [`crate::duplexagent::schema::in_flight_synthetic_ta_formatter`]).
//! The older rust name `InFlightPlaceholderContent` is kept as the struct
//! name with `SyntheticTaContent` aliasing it (Java-facing name).
//!
//! When a tool call is delegated to the background, a synthetic tool/assistant
//! message pair is injected so the foreground ReAct round can proceed without
//! the real result.

use serde::{Deserialize, Serialize};

/// Compatibility re-exports — the in-flight T*A* formatter SPI moved to its
/// Java-named mirror file [`super::in_flight_synthetic_ta_formatter`] so
/// existing `synthetic_ta_content::…` paths keep working.
pub use super::in_flight_synthetic_ta_formatter::{
    default_formatter, DefaultInFlightPlaceholderFormatter, InFlightPlaceholderFormatter,
    InFlightSyntheticTaFormatter,
};

/// Synthetic tool/assistant message texts injected while a delegation is
/// in flight.
///
/// Same shape as Java `record SyntheticTaContent(toolMessageContent,
/// assistantMessageContent)`. Both fields default to `""` (mirrors the Java
/// compact constructor null-coerce).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InFlightPlaceholderContent {
    #[serde(default)]
    pub tool_message_content: String,
    #[serde(default)]
    pub assistant_message_content: String,
}

/// Java-facing name for the synthetic T*A* pair — alias of
/// [`InFlightPlaceholderContent`].
///
/// Mirrors `com.openjiuwen.core.duplexagent.schema.SyntheticTaContent`.
pub type SyntheticTaContent = InFlightPlaceholderContent;

impl InFlightPlaceholderContent {
    pub fn new(
        tool_message_content: impl Into<String>,
        assistant_message_content: impl Into<String>,
    ) -> Self {
        Self {
            tool_message_content: tool_message_content.into(),
            assistant_message_content: assistant_message_content.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_ta_content_alias_matches_placeholder() {
        let ta: SyntheticTaContent = SyntheticTaContent::new("tool-line", "assistant-line");
        let placeholder: InFlightPlaceholderContent = ta.clone();
        assert_eq!(placeholder.tool_message_content, "tool-line");
        assert_eq!(placeholder.assistant_message_content, "assistant-line");
        assert_eq!(
            ta,
            InFlightPlaceholderContent::new("tool-line", "assistant-line")
        );
    }
}
