//! OpenAI HTTP 和自定义引擎共用的逐行 SSE 解码器。
use serde_json::Value;

/// 输出解析器只消费有意义的增量，原始空白片段仍交给调用方。
/// 一次解析成功后清空本次缓冲，失败或返回空值时等待后续片段。
pub(super) fn parse_content(
    content: &str,
    output_parser: &dyn crate::models::BaseOutputParser,
    buffer: &mut String,
) -> Option<Value> {
    if content.trim().is_empty() {
        return None;
    }
    buffer.push_str(content);
    let input = Value::String(std::mem::take(buffer));
    let parsed = output_parser
        .parse(&input)
        .ok()
        .filter(|value| !value.is_null());
    if parsed.is_none() {
        if let Value::String(text) = input {
            *buffer = text;
        }
    }
    parsed
}

fn has_no_payload(content: &Value) -> bool {
    match content {
        Value::Null => true,
        Value::String(s) => s.is_empty(),
        Value::Array(v) => v.is_empty(),
        _ => false,
    }
}

fn stringify_content(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(feature = "models-openai")]
pub(super) use wire::ChatCompletionsSseIterator;

#[cfg(feature = "models-openai")]
mod wire {
    use super::super::openai_client::OpenAIModelClient;
    use super::*;
    use crate::common::exception::{build_error, BaseError, StatusCode};
    use crate::models::{tool_call::ToolCall, usage::UsageMetadata, AssistantMessageChunk};
    use futures::{stream::BoxStream, StreamExt};
    use serde_json::Map;

    type Lines = BoxStream<'static, Result<Vec<String>, BaseError>>;

    pub(in crate::models::model_clients) struct ChatCompletionsSseIterator {
        source: Option<Lines>,
        lines: std::vec::IntoIter<String>,
        next_chunk: Option<AssistantMessageChunk>,
        resolved_model: String,
    }

    impl ChatCompletionsSseIterator {
        pub(in crate::models::model_clients) fn new(source: Lines, resolved_model: String) -> Self {
            Self {
                source: Some(source),
                lines: Vec::new().into_iter(),
                next_chunk: None,
                resolved_model,
            }
        }
        pub(in crate::models::model_clients) fn into_stream(
            mut self,
        ) -> BoxStream<'static, Result<AssistantMessageChunk, BaseError>> {
            Box::pin(async_stream::try_stream! {
                while let Some(chunk) = self.next().await? {
                    yield chunk;
                }
            })
        }

        async fn has_next(&mut self) -> Result<bool, BaseError> {
            if self.next_chunk.is_none() && self.source.is_some() {
                match self.read_next().await {
                    Ok(Some(chunk)) => self.next_chunk = Some(chunk),
                    Ok(None) => self.close(),
                    Err(e) => {
                        self.close();
                        return Err(e);
                    }
                }
            }
            Ok(self.next_chunk.is_some())
        }

        async fn next(&mut self) -> Result<Option<AssistantMessageChunk>, BaseError> {
            if self.has_next().await? {
                Ok(self.next_chunk.take())
            } else {
                Ok(None)
            }
        }

        fn close(&mut self) {
            self.source = None;
            self.next_chunk = None;
            self.lines = Vec::new().into_iter();
        }

        async fn read_next(&mut self) -> Result<Option<AssistantMessageChunk>, BaseError> {
            loop {
                while let Some(line) = self.lines.next() {
                    let Some(data) =
                        super::super::engine_streaming_chunk_iterator::parse_sse_line(&line)
                    else {
                        continue;
                    };
                    // 代理可能在终止帧后保持连接。此时直接释放响应体，不能等 HTTP EOF。
                    if data == "[DONE]" {
                        return Ok(None);
                    }

                    if let Some(chunk) = self.parse_line(data)? {
                        return Ok(Some(chunk));
                    }
                }
                let Some(source) = self.source.as_mut() else {
                    return Ok(None);
                };
                match source.next().await {
                    Some(lines) => self.lines = lines?.into_iter(),
                    None => return Ok(None),
                }
            }
        }

        fn parse_line(&self, data: &str) -> Result<Option<AssistantMessageChunk>, BaseError> {
            let event: Value = serde_json::from_str(data).map_err(|e| {
                build_error(
                    StatusCode::ModelCallFailed,
                    format!("invalid model SSE payload: {e}"),
                )
            })?;
            if !event.is_object() {
                return Err(build_error(
                    StatusCode::ModelCallFailed,
                    "expected a model SSE object",
                ));
            }
            Ok(Self::parse_chunk(&event, &self.resolved_model))
        }

        fn parse_chunk(event: &Value, resolved_model: &str) -> Option<AssistantMessageChunk> {
            let choice = as_list_of_maps(&event["choices"]).and_then(|v| v.first());
            let delta = choice.and_then(|v| as_map(&v["delta"]));
            let content = delta.and_then(|d| d.get("content")).unwrap_or(&Value::Null);
            let reasoning_content = delta
                .and_then(|v| v.get("reasoning_content"))
                .and_then(as_string);
            let finish_reason = choice
                .and_then(|v| as_string(&v["finish_reason"]))
                .filter(|s| !s.trim().is_empty() && s != "null");
            let usage_metadata = build_usage_metadata(&event["usage"], resolved_model);
            let tool_calls = delta
                .and_then(|v| v.get("tool_calls"))
                .and_then(as_list_of_maps)
                .map(|calls| {
                    calls
                        .iter()
                        .filter(|v| v.is_object())
                        .map(|call| {
                            let function = &call["function"];
                            ToolCall {
                                id: as_string(&call["id"]),
                                type_: as_string(&call["type"])
                                    .unwrap_or_else(|| "function".into()),
                                name: as_string(&function["name"]).unwrap_or_default(),
                                arguments: stringify_content(&function["arguments"]),
                                index: Some(to_int(&call["index"])),
                            }
                        })
                        .collect::<Vec<_>>()
                })
                .filter(|calls| !calls.is_empty());
            if has_no_payload(content)
                && tool_calls.is_none()
                && reasoning_content.is_none()
                && usage_metadata.is_none()
                && finish_reason.is_none()
            {
                return None;
            }
            Some(AssistantMessageChunk {
                content: Some(stringify_content(content)),
                reasoning_content,
                tool_calls,
                usage_metadata,
                finish_reason,
                ..AssistantMessageChunk::empty()
            })
        }
    }

    fn as_map(value: &Value) -> Option<&Map<String, Value>> {
        value.as_object()
    }
    fn as_list_of_maps(value: &Value) -> Option<&[Value]> {
        value.as_array().map(Vec::as_slice)
    }
    fn as_string(value: &Value) -> Option<String> {
        value.as_str().map(str::to_owned)
    }
    fn to_int(value: &Value) -> u32 {
        value
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(0)
    }
    fn build_usage_metadata(usage_object: &Value, model_name: &str) -> Option<UsageMetadata> {
        // 原生合并取最后一个非空 usage；普通 delta 不能把已经收到的 token 数清零。
        if !usage_object.is_object() && model_name.is_empty() {
            return None;
        }
        let mut usage = OpenAIModelClient::parse_usage_metadata(usage_object);
        usage.model_name = model_name.to_owned();
        Some(usage)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        fn decoder(lines: &[&str]) -> ChatCompletionsSseIterator {
            let batch = lines.iter().map(|s| s.to_string()).collect::<Vec<_>>();
            ChatCompletionsSseIterator::new(
                Box::pin(futures::stream::iter([Ok(batch)])),
                "test-model".into(),
            )
        }
        #[tokio::test]
        async fn lookahead_skips_control_lines_and_stops_before_invalid_tail() {
            let mut events = decoder(&[
                ":keepalive",
                "data: ",
                r#"data: {"choices":[{"delta":{"role":"assistant"}}]}"#,
                r#"data: {"choices":[{"delta":{"content":" "},"finish_reason":"stop"}],"usage":{"prompt_tokens":4}}"#,
                "data: [DONE]",
                "data: {",
            ]);
            assert!(events.has_next().await.unwrap());
            assert!(events.has_next().await.unwrap());
            let role = events.next().await.unwrap().unwrap();
            assert_eq!(role.content.as_deref(), Some(""));
            assert_eq!(role.usage_metadata.unwrap().model_name, "test-model");
            let c = events.next().await.unwrap().unwrap();
            assert_eq!(c.content.as_deref(), Some(" "));
            assert_eq!(c.finish_reason.as_deref(), Some("stop"));
            let usage = c.usage_metadata.unwrap();
            assert_eq!(usage.input_tokens, 4);
            assert_eq!(usage.model_name, "test-model");
            assert!(events.next().await.unwrap().is_none());
            assert!(events.source.is_none());
            assert!(!events.has_next().await.unwrap());
        }
        #[tokio::test]
        async fn malformed_data_fails_once_and_releases_body() {
            let mut events = decoder(&["data: {", "data: {}"]);
            assert!(events.next().await.is_err());
            assert!(events.source.is_none());
            assert!(events.next().await.unwrap().is_none());
        }
        #[tokio::test]
        async fn structured_content_empty_lists_partial_tools_and_finish_only() {
            let mut events = decoder(&[
                r#"data: {"choices":[{"delta":{"content":[],"tool_calls":[]}}]}"#,
                r#"data: {"choices":[{"delta":{"content":[{"text":"你"}],"tool_calls":[{"index":1,"function":{"arguments":"{"}}]}}]}"#,
                r#"data: {"choices":[{"finish_reason":"length"}]}"#,
                r#"data: {"usage":{"completion_tokens":2}}"#,
            ]);
            let list = events.next().await.unwrap().unwrap();
            assert_eq!(list.content.as_deref(), Some("[]"));
            assert_eq!(list.usage_metadata.unwrap().model_name, "test-model");
            let c = events.next().await.unwrap().unwrap();
            assert_eq!(c.content.as_deref(), Some(r#"[{"text":"你"}]"#));
            let tc = c.tool_calls.unwrap();
            assert_eq!(tc[0].index, Some(1));
            assert_eq!(tc[0].arguments, "{");
            assert_eq!(
                events
                    .next()
                    .await
                    .unwrap()
                    .unwrap()
                    .finish_reason
                    .as_deref(),
                Some("length")
            );
            assert_eq!(
                events
                    .next()
                    .await
                    .unwrap()
                    .unwrap()
                    .usage_metadata
                    .unwrap()
                    .output_tokens,
                2
            );
            assert!(events.next().await.unwrap().is_none());
        }
    }
}
