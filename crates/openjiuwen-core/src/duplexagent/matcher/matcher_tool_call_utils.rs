//! Helpers for building `ToolCall` instances from matcher output. Mirrors Java
//! `MatcherToolCallUtils`.

use serde_json::{Map, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::foundation::llm::tool_call::ToolCall;

pub struct MatcherToolCallUtils {
    _private: (),
}

impl MatcherToolCallUtils {
    /// Mirror Java `fromMap`: serialize args to a JSON string and build a
    /// `ToolCall`. `None` args serialize to `{}`.
    pub fn from_map(
        id: &str,
        tool_name: &str,
        args: Option<&Map<String, Value>>,
    ) -> Result<ToolCall, BaseError> {
        let empty = Map::new();
        let args_map = args.unwrap_or(&empty);
        let arguments_json = serde_json::to_string(args_map).map_err(|_| {
            build_error(StatusCode::Error, "Failed to serialize tool call arguments")
        })?;
        Ok(ToolCall::new(id, tool_name, &arguments_json))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_map_serializes_args() {
        let mut args = Map::new();
        args.insert("k".to_string(), Value::from("v"));
        let tc = MatcherToolCallUtils::from_map("call_1", "tool", Some(&args)).unwrap();
        assert_eq!(tc.id.as_deref(), Some("call_1"));
        assert_eq!(tc.name, "tool");
        assert!(tc.arguments.contains("\"k\""));
        assert!(tc.arguments.contains("v"));
    }

    #[test]
    fn from_map_none_args_empty_object() {
        let tc = MatcherToolCallUtils::from_map("id", "t", None).unwrap();
        assert_eq!(tc.arguments, "{}");
    }
}
