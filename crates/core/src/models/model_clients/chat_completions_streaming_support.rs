//! OpenAI 兼容客户端共享的请求地址与流式响应模型名解析。
use crate::models::model_request_config::ModelClientConfig;

use crate::common::exception::BaseError;
use crate::models::{
    AssistantMessageChunk, BaseMessage, BaseModelClient, BaseOutputParser, ModelRequestConfig,
    OpenAIModelClient,
};
use crate::tools::tool_info::ToolInfo;
use futures::{stream::BoxStream, TryStreamExt};
use std::sync::Arc;

impl OpenAIModelClient {
    /// 按当前请求配置启动流式调用，并将分段解析结果写入 `parser_content`。
    /// 每条流独立缓冲，解析未完成时保留增量，成功后从下一段重新开始。
    /// 原始内容和空白不受解析器影响。释放流会停止读取。
    ///
    /// # Errors
    /// 传输和协议错误作为流元素返回，解析器返回错误或空值时继续收集下一段。
    pub fn stream_with_parser(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        override_config: Option<&ModelRequestConfig>,
        parser: Arc<dyn BaseOutputParser>,
    ) -> BoxStream<'static, Result<AssistantMessageChunk, BaseError>> {
        let stream = self.stream_with_config(model, messages, tools, override_config);
        let mut buffer = String::new();
        Box::pin(stream.map_ok(move |mut chunk| {
            if let Some(content) = chunk.content.as_deref() {
                chunk.parser_content = super::chat_completions_sse_iterator::parse_content(
                    content,
                    parser.as_ref(),
                    &mut buffer,
                );
            }
            chunk
        }))
    }
}

pub(super) struct ChatCompletionsStreamingSupport;
impl ChatCompletionsStreamingSupport {
    pub(super) fn normalized_api_base(config: &ModelClientConfig) -> &str {
        config.api_base.trim().trim_end_matches('/')
    }

    pub(super) fn resolve_model_name(config: &ModelRequestConfig, explicit_model: &str) -> String {
        let non_blank = |value: &str| {
            !value.chars().all(|c| {
                matches!(c, '\u{1c}'..='\u{1f}')
                    || (c.is_whitespace()
                        && !matches!(c, '\u{85}' | '\u{a0}' | '\u{2007}' | '\u{202f}'))
            })
        };
        if non_blank(explicit_model) {
            return explicit_model.to_owned();
        }
        Some(config.model_name.as_str())
            .filter(|name| non_blank(name))
            .unwrap_or_default()
            .to_owned()
    }

    pub(super) fn endpoint(config: &ModelClientConfig) -> String {
        format!("{}/chat/completions", Self::normalized_api_base(config))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streaming_model_prefers_explicit_name_then_non_blank_config() {
        use crate::models::model_request_config::ModelRequestConfig;
        let cfg = ModelClientConfig::new("OpenAI", "key", "https://example.org/v1///");
        let make = |name: &str| ModelRequestConfig::new(name);
        let resolve = ChatCompletionsStreamingSupport::resolve_model_name;
        assert_eq!(
            ChatCompletionsStreamingSupport::endpoint(&cfg),
            "https://example.org/v1/chat/completions"
        );
        let client = make("configured");
        assert_eq!(resolve(&client, "explicit"), "explicit");
        assert_eq!(resolve(&client, "\t"), "configured");
        assert_eq!(resolve(&client, "\u{a0}"), "\u{a0}");
        assert_eq!(resolve(&make("   "), ""), "");
    }
    #[test]
    fn trims_slashes() {
        assert_eq!(
            ChatCompletionsStreamingSupport::endpoint(&ModelClientConfig::new(
                "OpenAI",
                "key",
                "   https://example.org/v1/// "
            )),
            "https://example.org/v1/chat/completions"
        );
    }
}
