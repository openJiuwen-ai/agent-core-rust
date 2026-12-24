use super::*;
use crate::models::http::model_http_request::ModelHttpRequest;

impl OpenAIModelClient {
    /// 执行单次请求并解析模型内容，将非空结果写入 `parser_content`。
    /// 解析失败时保留原始响应。解析器仅在本地使用，不会序列化到请求体。
    ///
    /// # Errors
    /// 请求、传输或响应协议错误由底层客户端返回。
    pub async fn invoke_with_parser(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        override_config: Option<&ModelRequestConfig>,
        parser: &dyn crate::models::BaseOutputParser,
    ) -> Result<AssistantMessage, BaseError> {
        let mut reply = self
            .invoke_with_config(model, messages, tools, override_config)
            .await?;
        if !reply.content.is_null() && !reply.content.as_array().is_some_and(Vec::is_empty) {
            let text = reply
                .content
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| reply.content.to_string());
            reply.parser_content = super::super::chat_completions_sse_iterator::parse_content(
                &text,
                parser,
                &mut String::new(),
            );
        }
        Ok(reply)
    }

    fn resolve_timeout(seconds: f64) -> Duration {
        Duration::from_millis(((seconds * 1000.0).round() as u64).clamp(1_000, i64::MAX as u64))
    }

    fn ensure_success(status: u16) -> Result<(), BaseError> {
        if (200..300).contains(&status) {
            return Ok(());
        }
        // 错误摘要不能包含请求或供应商返回的正文。
        Err(provider_http_error(
            reqwest::StatusCode::from_u16(status).unwrap_or(reqwest::StatusCode::BAD_GATEWAY),
        ))
    }

    pub(super) fn build_headers(
        &self,
        mut request: reqwest::RequestBuilder,
    ) -> reqwest::RequestBuilder {
        let custom = self
            .model_client_config
            .headers
            .as_ref()
            .and_then(serde_json::Value::as_object);
        let overridden = |name: &str| {
            custom.is_some_and(|headers| {
                headers
                    .iter()
                    .any(|(key, v)| key.eq_ignore_ascii_case(name) && v.is_string())
            })
        };
        if !overridden("authorization") && !self.model_client_config.api_key.trim().is_empty() {
            request = request.bearer_auth(&self.model_client_config.api_key);
        }
        if !overridden("content-type") {
            request = request.header("Content-Type", "application/json");
        }
        if let Some(headers) = custom {
            for (key, value) in headers {
                if let Some(value) = value.as_str().filter(|_| !key.trim().is_empty()) {
                    request = request.header(key, value);
                }
            }
        }
        request
    }

    fn resolve_model_name(&self, explicit: &str, response: &serde_json::Value) -> String {
        [
            explicit,
            self.model_config.model_name.as_str(),
            response["model"].as_str().unwrap_or_default(),
        ]
        .into_iter()
        .find(|s| !s.trim().is_empty())
        .unwrap_or_default()
        .to_owned()
    }
    fn resolve_finish_reason(reason: Option<String>, tools: Option<&[ToolCall]>) -> String {
        reason.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| {
            if tools.is_some_and(|calls| !calls.is_empty()) {
                "tool_calls"
            } else {
                "stop"
            }
            .into()
        })
    }
    fn build_usage_metadata(
        usage: &serde_json::Value,
        model: String,
    ) -> Option<crate::models::usage::UsageMetadata> {
        if !usage.is_object() && model.trim().is_empty() {
            return None;
        }
        let mut metadata = Self::parse_usage_metadata(usage);
        metadata.model_name = model;
        Some(metadata)
    }
    pub(super) fn parse_assistant_message(
        &self,
        response: &serde_json::Value,
        model: &str,
    ) -> Result<AssistantMessage, BaseError> {
        let mut message = Self::parse_invoke_response(response)?;
        if self.engine.is_some() {
            let raw = &response["choices"][0]["message"];
            if !raw.is_object() {
                return Err(build_error(
                    StatusCode::ModelCallFailed,
                    "Invalid model message",
                ));
            }
            if !raw["content"].is_null() {
                message.content = raw["content"].clone();
            }
            message.finish_reason = Some(Self::resolve_finish_reason(
                message.finish_reason,
                message.tool_calls.as_deref(),
            ));
            message.usage_metadata = Self::build_usage_metadata(
                &response["usage"],
                self.resolve_model_name(model, response),
            );
        }
        Ok(message)
    }

    fn build_engine_request(
        &self,
        builder: reqwest::RequestBuilder,
    ) -> Result<ModelHttpRequest, BaseError> {
        let request = builder
            .build()
            .map_err(|e| transport_error(e, self.runtime_diagnostics, "build model request"))?;
        ModelHttpRequest::from_request(
            request,
            !self.model_client_config.verify_ssl,
            super::super::client::precise_http_timeout(&self.model_client_config)
                .unwrap_or_else(|| Self::resolve_timeout(self.model_client_config.timeout)),
        )
        .map_err(|e| build_error(StatusCode::ModelCallFailed, e))
    }
    pub(super) async fn execute_engine(
        &self,
        engine: &dyn ModelHttpEngine,
        request: reqwest::RequestBuilder,
        model: &str,
    ) -> Result<AssistantMessage, BaseError> {
        let request = self.build_engine_request(request)?;
        let response = engine
            .execute(request)
            .await
            .map_err(|e| build_error(StatusCode::ModelCallFailed, e.to_string()))?;
        Self::ensure_success(response.status)?;
        let json: serde_json::Value =
            serde_json::from_str(response.body.as_deref().unwrap_or_default()).map_err(|e| {
                build_error(
                    StatusCode::ModelCallFailed,
                    format!("invalid model response: {e}"),
                )
            })?;
        self.parse_assistant_message(&json, model)
    }

    pub(super) fn stream_engine(
        &self,
        engine: &dyn ModelHttpEngine,
        request: reqwest::RequestBuilder,
        resolved_model: String,
    ) -> futures::stream::BoxStream<'static, Result<AssistantMessageChunk, BaseError>> {
        let request = match self.build_engine_request(request) {
            Ok(v) => v,
            Err(e) => return Box::pin(futures::stream::once(async move { Err(e) })),
        };
        let idle = self
            .stream_idle_timeout
            .or(request.timeout)
            .unwrap_or(Duration::from_secs(120));
        super::super::engine_streaming_chunk_iterator::stream(
            engine.execute_stream(request, idle),
            idle,
            resolved_model,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn engine_defaults_preserve_fractional_seconds_and_finish_reason() {
        assert_eq!(
            OpenAIModelClient::resolve_timeout(0.05),
            Duration::from_secs(1)
        );
        assert_eq!(
            OpenAIModelClient::resolve_timeout(1.2348),
            Duration::from_millis(1235)
        );
        assert_eq!(OpenAIModelClient::resolve_finish_reason(None, None), "stop");
        let msg = OpenAIModelClient::parse_invoke_response(
            &serde_json::json!({"choices":[{"message":{"tool_calls":[{"id":"c"}]}}]}),
        )
        .unwrap();
        assert_eq!(
            OpenAIModelClient::resolve_finish_reason(Some(" ".into()), msg.tool_calls.as_deref()),
            "tool_calls"
        );
        assert!(OpenAIModelClient::ensure_success(299).is_ok());
        assert!(OpenAIModelClient::ensure_success(300).is_err());
    }
    #[test]
    fn explicit_fractional_timeout_reaches_the_engine_request() {
        let mut cfg = ModelClientConfig::new("OpenAI", "key", "https://example.org/v1");
        cfg.timeout = 0.25;
        cfg.extra_fields =
            Some(serde_json::json!({"openjiuwen.http.preserve_timeout_fraction":true}));
        let client = OpenAIModelClient::new(ModelRequestConfig::new("m"), cfg).unwrap();
        let request = client.build_request(&serde_json::json!({}));
        let request = client.build_engine_request(request).unwrap();
        assert_eq!(request.timeout, Some(Duration::from_millis(250)));
    }

    #[test]
    fn custom_headers_replace_defaults_without_duplicate_credentials() {
        let mut cfg = ModelClientConfig::new("OpenAI", "default", "https://example.org/v1");
        cfg.headers = Some(
            serde_json::json!({"authorization":"Bearer custom","Content-Type":"application/vendor+json"," ":"skip","X-Skip":null}),
        );
        let client = OpenAIModelClient::new(ModelRequestConfig::new("m"), cfg).unwrap();
        let req = client
            .build_request(&serde_json::json!({}))
            .build()
            .unwrap();
        assert_eq!(req.headers().get_all("authorization").iter().count(), 1);
        assert_eq!(req.headers()["authorization"], "Bearer custom");
        assert_eq!(req.headers()["Content-Type"], "application/vendor+json");
        assert!(!req.headers().contains_key("x-skip"));
    }
}
impl OpenAIModelClient {
    /// 使用已注册或内建的模型引擎，独立限制流式事件的空闲时间。
    ///
    /// # Errors
    /// 空闲时间为零、模型配置不完整或传输初始化失败时返回错误。
    pub fn engine_backed(
        model_config: ModelRequestConfig,
        client_config: ModelClientConfig,
        stream_idle_timeout: Duration,
    ) -> Result<Self, BaseError> {
        if stream_idle_timeout.is_zero() {
            return Err(crate::common::exception::build_error(
                crate::common::exception::StatusCode::ModelClientConfigInvalid,
                "streamIdleTimeout must be positive".to_owned(),
            ));
        }
        let mut client = Self::new(model_config, client_config)?;
        if client.engine.is_none() {
            client.engine = Some(Arc::new(
                crate::models::http::jdk_model_http_engine::JdkModelHttpEngine(
                    client.http_client.clone(),
                ),
            ));
        }
        client.stream_idle_timeout = Some(stream_idle_timeout);
        Ok(client)
    }
}
