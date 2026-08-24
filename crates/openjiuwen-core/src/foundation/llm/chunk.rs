use serde::{Deserialize, Serialize};

use crate::foundation::llm::tool_call::ToolCall;
use crate::foundation::llm::usage::UsageMetadata;

/// Streaming chunk from LLM response.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AssistantMessageChunk {
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub reasoning_content: Option<String>,
    #[serde(default)]
    pub tool_calls: Option<Vec<ToolCall>>,
    #[serde(default)]
    pub usage_metadata: Option<UsageMetadata>,
    /// Finish reason from the final streaming chunk (`"stop"` / `"tool_calls"`
    /// / `"length"` / `"content_filter"`) - mirrors java
    /// `AssistantMessageChunk.finishReason` (inherited from
    /// `AssistantMessage`, `@JsonProperty("finish_reason")`).
    /// OpenAI-compatible providers send this on the last SSE chunk; without
    /// it the Java host cannot tell how the stream terminated. `add()` takes
    /// the latter (the final chunk carrying the reason wins).
    #[serde(default)]
    pub finish_reason: Option<String>,
    #[serde(default)]
    pub prompt_token_ids: Option<Vec<u32>>,
    #[serde(default)]
    pub completion_token_ids: Option<Vec<u32>>,
    #[serde(default)]
    pub logprobs: Option<serde_json::Value>,
    /// Role inherited from java `AssistantMessage` (`getRole` defaults to
    /// `"assistant"`). Streaming chunks usually omit it; carried for JSON
    /// transit so a present role is not dropped at the serde boundary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Value>,
    /// Output-parser backfill slot inherited from java `AssistantMessage`
    /// (`@JsonProperty("parser_content")`). `add()` lets the latter chunk's
    /// value win, mirroring the java merge contract (parser_content is
    /// merged alongside finish_reason / reasoning_content per the java merge
    /// doc). Rust carries it for JSON transit; the java output-parser layer
    /// populates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parser_content: Option<serde_json::Value>,
}

impl AssistantMessageChunk {
    pub fn empty() -> Self {
        Self {
            content: None,
            reasoning_content: None,
            tool_calls: None,
            usage_metadata: None,
            finish_reason: None,
            prompt_token_ids: None,
            completion_token_ids: None,
            logprobs: None,
            role: None,
            name: None,
            metadata: None,
            parser_content: None,
        }
    }

    /// Accumulate another chunk into this one (for streaming aggregation).
    pub fn add(&mut self, other: &AssistantMessageChunk) {
        // Concatenate text content
        if let Some(other_content) = &other.content {
            match &self.content {
                Some(existing) => self.content = Some(existing.clone() + other_content),
                None => self.content = Some(other_content.clone()),
            }
        }

        // Concatenate reasoning content
        if let Some(other_rc) = &other.reasoning_content {
            match &self.reasoning_content {
                Some(existing) => self.reasoning_content = Some(existing.clone() + other_rc),
                None => self.reasoning_content = Some(other_rc.clone()),
            }
        }

        // Accumulate tool calls - merge deltas by index rather than extend.
        // LLM stream sends partial tool_call deltas with an `index` field;
        // each delta updates one tool_call slot (name, id, or arguments fragment).
        // We must merge into existing entries by index, not append new ones.
        if let Some(other_tc) = &other.tool_calls {
            match &mut self.tool_calls {
                Some(existing) => {
                    for tc in other_tc {
                        let idx = tc.index.unwrap_or(0) as usize;
                        // Ensure the list has enough slots
                        while existing.len() <= idx {
                            existing.push(ToolCall {
                                id: None,
                                type_: "function".to_string(),
                                name: String::new(),
                                arguments: String::new(),
                                index: Some(idx as u32),
                            });
                        }
                        // Merge delta fields into the existing entry
                        if tc.id.is_some() {
                            existing[idx].id = tc.id.clone();
                        }
                        if !tc.name.is_empty() {
                            existing[idx].name = tc.name.clone();
                        }
                        existing[idx].arguments.push_str(&tc.arguments);
                        existing[idx].index = tc.index;
                    }
                }
                None => {
                    // First tool_call chunk - create slots
                    let mut vec: Vec<ToolCall> = Vec::new();
                    for tc in other_tc {
                        let idx = tc.index.unwrap_or(0) as usize;
                        while vec.len() <= idx {
                            vec.push(ToolCall {
                                id: None,
                                type_: "function".to_string(),
                                name: String::new(),
                                arguments: String::new(),
                                index: Some(vec.len() as u32),
                            });
                        }
                        if tc.id.is_some() {
                            vec[idx].id = tc.id.clone();
                        }
                        if !tc.name.is_empty() {
                            vec[idx].name = tc.name.clone();
                        }
                        vec[idx].arguments.push_str(&tc.arguments);
                        vec[idx].index = tc.index;
                    }
                    self.tool_calls = Some(vec);
                }
            }
        }

        // Take the last usage_metadata (it's usually sent in the final chunk)
        if other.usage_metadata.is_some() {
            self.usage_metadata = other.usage_metadata.clone();
        }

        // Take the last finish_reason (sent on the final chunk).
        if other.finish_reason.is_some() {
            self.finish_reason = other.finish_reason.clone();
        }

        // parser_content / role / name / metadata: latter wins. These are
        // inherited AssistantMessage fields usually absent on streaming
        // chunks; when present the java merge contract carries the last
        // value (parser_content is merged alongside finish_reason /
        // reasoning_content per the java merge doc).
        if other.parser_content.is_some() {
            self.parser_content = other.parser_content.clone();
        }
        if other.role.is_some() {
            self.role = other.role.clone();
        }
        if other.name.is_some() {
            self.name = other.name.clone();
        }
        if other.metadata.is_some() {
            self.metadata = other.metadata.clone();
        }
    }
}

/// Support `chunk + chunk` syntax.
pub fn merge_chunks(
    left: AssistantMessageChunk,
    right: &AssistantMessageChunk,
) -> AssistantMessageChunk {
    let mut result = left;
    result.add(right);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foundation::llm::tool_call::ToolCall;
    use crate::foundation::llm::usage::UsageMetadata;

    #[test]
    fn chunk_empty() {
        let chunk = AssistantMessageChunk::empty();
        assert!(chunk.content.is_none());
        assert!(chunk.tool_calls.is_none());
        assert!(chunk.usage_metadata.is_none());
    }

    #[test]
    fn chunk_add_content() {
        let mut left = AssistantMessageChunk::empty();
        let right = AssistantMessageChunk {
            content: Some("hello".into()),
            ..AssistantMessageChunk::empty()
        };
        left.add(&right);
        assert_eq!(left.content, Some("hello".into()));
    }

    #[test]
    fn chunk_concat_content() {
        let mut left = AssistantMessageChunk {
            content: Some("hello".into()),
            ..AssistantMessageChunk::empty()
        };
        let right = AssistantMessageChunk {
            content: Some(" world".into()),
            ..AssistantMessageChunk::empty()
        };
        left.add(&right);
        assert_eq!(left.content, Some("hello world".into()));
    }

    #[test]
    fn chunk_add_tool_calls() {
        let tc = ToolCall::new("tc1", "search", "{}");
        let mut left = AssistantMessageChunk::empty();
        let right = AssistantMessageChunk {
            tool_calls: Some(vec![tc]),
            ..AssistantMessageChunk::empty()
        };
        left.add(&right);
        assert_eq!(left.tool_calls.unwrap().len(), 1);
    }

    #[test]
    fn chunk_usage_metadata_replaced() {
        let usage1 = UsageMetadata::new(10, 20);
        let usage2 = UsageMetadata::new(100, 200);
        let mut left = AssistantMessageChunk {
            usage_metadata: Some(usage1),
            ..AssistantMessageChunk::empty()
        };
        let right = AssistantMessageChunk {
            usage_metadata: Some(usage2),
            ..AssistantMessageChunk::empty()
        };
        left.add(&right);
        assert_eq!(left.usage_metadata.unwrap().input_tokens, 100);
    }

    #[test]
    fn merge_chunks_fn() {
        let left = AssistantMessageChunk {
            content: Some("a".into()),
            ..AssistantMessageChunk::empty()
        };
        let right = AssistantMessageChunk {
            content: Some("b".into()),
            ..AssistantMessageChunk::empty()
        };
        let result = merge_chunks(left, &right);
        assert_eq!(result.content, Some("ab".into()));
    }

    #[test]
    fn chunk_finish_reason_latter_wins() {
        // OpenAI sends finish_reason on the final chunk; add() must let the
        // later (final) value win so the merged chunk reports how the stream
        // terminated.
        let mut left = AssistantMessageChunk {
            finish_reason: Some("stop".into()),
            ..AssistantMessageChunk::empty()
        };
        let right = AssistantMessageChunk {
            finish_reason: Some("tool_calls".into()),
            ..AssistantMessageChunk::empty()
        };
        left.add(&right);
        assert_eq!(left.finish_reason, Some("tool_calls".into()));
    }

    #[test]
    fn chunk_finish_reason_kept_when_other_none() {
        let mut left = AssistantMessageChunk {
            finish_reason: Some("length".into()),
            ..AssistantMessageChunk::empty()
        };
        let right = AssistantMessageChunk::empty();
        left.add(&right);
        assert_eq!(left.finish_reason, Some("length".into()));
    }

    #[test]
    fn chunk_finish_reason_roundtrip() {
        let chunk = AssistantMessageChunk {
            content: Some("hi".into()),
            finish_reason: Some("stop".into()),
            ..AssistantMessageChunk::empty()
        };
        let json = serde_json::to_string(&chunk).unwrap();
        assert!(
            json.contains("\"finish_reason\":\"stop\""),
            "finish_reason must serialize: {}",
            json
        );
        let back: AssistantMessageChunk = serde_json::from_str(&json).unwrap();
        assert_eq!(back.finish_reason, Some("stop".into()));
    }

    #[test]
    fn chunk_parser_content_latter_wins() {
        // parser_content is an inherited AssistantMessage field; add() must
        // let the latter chunk's value win (mirrors the java merge contract).
        let mut left = AssistantMessageChunk {
            parser_content: Some(serde_json::json!({"step": 1})),
            ..AssistantMessageChunk::empty()
        };
        let right = AssistantMessageChunk {
            parser_content: Some(serde_json::json!({"step": 2})),
            ..AssistantMessageChunk::empty()
        };
        left.add(&right);
        assert_eq!(left.parser_content, Some(serde_json::json!({"step": 2})));
    }

    #[test]
    fn chunk_inherited_fields_transit() {
        // role / name / metadata / parser_content are inherited from
        // AssistantMessage in java; rust must carry them through the serde
        // boundary without loss.
        let json = r#"{
            "content": "hi",
            "role": "assistant",
            "name": "n1",
            "metadata": {"k": "v"},
            "parser_content": {"parsed": true}
        }"#;
        let chunk: AssistantMessageChunk = serde_json::from_str(json).unwrap();
        assert_eq!(chunk.role.as_deref(), Some("assistant"));
        assert_eq!(chunk.name.as_deref(), Some("n1"));
        assert_eq!(
            chunk
                .metadata
                .as_ref()
                .and_then(|v| v.get("k"))
                .and_then(|v| v.as_str()),
            Some("v")
        );
        assert_eq!(
            chunk
                .parser_content
                .as_ref()
                .and_then(|v| v.get("parsed"))
                .and_then(|v| v.as_bool()),
            Some(true)
        );
        // Re-serialize: populated fields survive, absent ones stay absent
        // (skip_serializing_if drops None, mirroring java @JsonInclude(NON_NULL)).
        let back = serde_json::to_string(&chunk).unwrap();
        assert!(
            back.contains("\"role\":\"assistant\""),
            "role lost: {}",
            back
        );
        assert!(
            back.contains("\"parser_content\""),
            "parser_content lost: {}",
            back
        );
    }

    #[test]
    fn chunk_empty_serializes_minimal() {
        // empty() has all inherited fields None; serialized JSON must not
        // emit nulls for them (mirrors java @JsonInclude(NON_NULL)).
        let chunk = AssistantMessageChunk::empty();
        let json = serde_json::to_string(&chunk).unwrap();
        assert!(
            !json.contains("\"role\""),
            "None role must be absent: {}",
            json
        );
        assert!(
            !json.contains("\"parser_content\""),
            "None parser_content must be absent: {}",
            json
        );
    }
}
