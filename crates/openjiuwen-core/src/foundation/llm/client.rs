use async_trait::async_trait;
use futures::Stream;
use std::pin::Pin;

use crate::common::exception::{BaseError, StatusCode, build_error, build_error_with_cause};
use crate::foundation::llm::chunk::AssistantMessageChunk;
use crate::foundation::llm::config::{ModelClientConfig, ModelRequestConfig};
use crate::foundation::llm::message::{AssistantMessage, BaseMessage};
use crate::foundation::llm::tool_call::ToolCall;
use crate::foundation::tool::schema::ToolInfo;

/// Trait for LLM model clients.
#[async_trait]
pub trait BaseModelClient: Send + Sync {
    async fn invoke(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError>;

    fn stream(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>>;
}

/// Create a ModelClient based on the provider configuration.
pub fn create_model_client(
    client_config: &ModelClientConfig,
    model_config: &ModelRequestConfig,
) -> Result<Box<dyn BaseModelClient>, BaseError> {
    // All providers are treated as OpenAI-compatible
    Ok(Box::new(OpenAIModelClient::new(
        model_config.clone(),
        client_config.clone(),
    )))
}

/// OpenAI-compatible API client.
///
/// Supports GPT models and any OpenAI-compatible service (DeepSeek, SiliconFlow, DashScope, etc.)
pub struct OpenAIModelClient {
    model_config: ModelRequestConfig,
    model_client_config: ModelClientConfig,
    http_client: reqwest::Client,
}

impl OpenAIModelClient {
    pub fn new(model_config: ModelRequestConfig, model_client_config: ModelClientConfig) -> Self {
        let http_client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(model_client_config.timeout as u64))
            .danger_accept_invalid_certs(!model_client_config.verify_ssl)
            .build()
            .expect("Failed to create HTTP client");

        Self {
            model_config,
            model_client_config,
            http_client,
        }
    }

    fn build_request_body(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        stream: bool,
    ) -> serde_json::Value {
        let msg_array: Vec<serde_json::Value> = messages.iter().map(|m| {
            let mut msg = serde_json::json!({
                "role": m.role,
                "content": m.content,
            });
            if let Some(tool_call_id) = &m.tool_call_id {
                msg["tool_call_id"] = serde_json::Value::String(tool_call_id.clone());
            }
            if let Some(name) = &m.name {
                msg["name"] = serde_json::Value::String(name.clone());
            }
            if let Some(tool_calls) = &m.tool_calls {
                let calls: Vec<serde_json::Value> = tool_calls.iter().map(|c| {
                    serde_json::json!({
                        "id": c.id,
                        "type": c.type_,
                        "function": {
                            "name": c.name,
                            "arguments": c.arguments
                        }
                    })
                }).collect();
                msg["tool_calls"] = serde_json::Value::Array(calls);
            }
            if let Some(rc) = &m.reasoning_content {
                msg["reasoning_content"] = serde_json::Value::String(rc.clone());
            }
            msg
        }).collect();

        let mut body = serde_json::json!({
            "model": model,
            "messages": msg_array,
            "temperature": self.model_config.temperature,
            "top_p": self.model_config.top_p,
            "stream": stream,
        });

        // When streaming, ask OpenAI-compatible endpoints to include a final
        // chunk with `usage`. Without this most providers never send usage in
        // stream mode, so token tracking (llm_usage → MODEL_CALL_END) stays 0.
        if stream {
            body["stream_options"] = serde_json::json!({"include_usage": true});
        }

        if let Some(max_tokens) = self.model_config.max_tokens {
            body["max_tokens"] = serde_json::Value::Number(max_tokens.into());
        }

        if let Some(stop) = &self.model_config.stop {
            body["stop"] = serde_json::Value::String(stop.clone());
        }

        if let Some(tool_infos) = tools {
            let tools_json: Vec<serde_json::Value> = tool_infos.iter().map(|t| {
                serde_json::json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters,
                    }
                })
            }).collect();
            body["tools"] = serde_json::Value::Array(tools_json);
        }

        body
    }

    fn build_request(&self, body: &serde_json::Value) -> reqwest::RequestBuilder {
        let url = format!("{}/chat/completions", self.model_client_config.api_base);
        let mut request = self.http_client
            .post(&url)
            .header("Authorization", format!("Bearer {}", self.model_client_config.api_key))
            .header("Content-Type", "application/json")
            .json(body);

        if let Some(headers) = &self.model_client_config.custom_headers {
            if let serde_json::Value::Object(map) = headers {
                for (key, value) in map {
                    if let serde_json::Value::String(v) = value {
                        request = request.header(key.as_str(), v.as_str());
                    }
                }
            }
        }

        request
    }

    fn parse_invoke_response(response_json: &serde_json::Value) -> Result<AssistantMessage, BaseError> {
        let choice = response_json.get("choices")
            .and_then(|c| c.get(0))
            .ok_or_else(|| build_error(StatusCode::ModelCallFailed, "No choices in LLM response"))?;

        let message_obj = choice.get("message")
            .ok_or_else(|| build_error(StatusCode::ModelCallFailed, "No message in LLM response choice"))?;

        let content = message_obj.get("content")
            .and_then(|c| c.as_str())
            .unwrap_or("")
            .to_string();

        let tool_calls: Option<Vec<ToolCall>> =
            message_obj.get("tool_calls").map(|tc_array| {
                tc_array.as_array().unwrap_or(&vec![]).iter().map(|tc| {
                    let function = tc.get("function").unwrap_or(&serde_json::Value::Null);
                    ToolCall {
                        id: tc.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()),
                        type_: tc.get("type").and_then(|v| v.as_str()).unwrap_or("function").to_string(),
                        name: function.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                        arguments: function.get("arguments").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                        index: tc.get("index").and_then(|v| v.as_u64()).map(|i| i as u32),
                    }
                }).collect()
            });

        let usage = response_json.get("usage").map(|u| {
            crate::foundation::llm::usage::UsageMetadata::new(
                u.get("prompt_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
                u.get("completion_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
            )
        });

        Ok(AssistantMessage {
            role: "assistant".to_string(),
            content: serde_json::Value::String(content),
            tool_calls,
            usage_metadata: usage,
            finish_reason: choice.get("finish_reason").and_then(|v| v.as_str()).map(|s| s.to_string()),
            reasoning_content: message_obj.get("reasoning_content").and_then(|v| v.as_str()).map(|s| s.to_string()),
            prompt_token_ids: None,
            completion_token_ids: None,
            logprobs: None,
            name: None,
            metadata: None,
        })
    }
}

#[async_trait]
impl BaseModelClient for OpenAIModelClient {
    async fn invoke(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        let body = self.build_request_body(model, messages, tools, false);
        let request = self.build_request(&body);

        let response = request.send().await
            .map_err(|e| {
                log::error!("LLM invoke request failed: {}", e);
                build_error_with_cause(StatusCode::ModelCallFailed,
                    format!("LLM invoke request failed: {}", e), e)
            })?;

        if !response.status().is_success() {
            let status = response.status();
            let error_text = response.text().await.unwrap_or_default();
            log::error!("LLM API error: status={}, body={}", status, error_text);
            return Err(build_error(StatusCode::ModelCallFailed,
                format!("LLM API error: status={}, body={}", status, error_text)));
        }

        let response_json: serde_json::Value = response.json().await
            .map_err(|e| {
                log::error!("Failed to parse LLM response: {}", e);
                build_error_with_cause(StatusCode::ModelCallFailed,
                    format!("Failed to parse LLM response: {}", e), e)
            })?;

        Self::parse_invoke_response(&response_json)
    }

    fn stream(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        let body = self.build_request_body(model, messages, tools, true);
        let request = self.build_request(&body);

        // Use reqwest's built-in SSE stream support via bytes_stream
        let stream = async_stream::stream! {
            let response = request.send().await;
            let response = match response {
                Ok(r) => r,
                Err(e) => {
                    log::error!("LLM stream request failed: {}", e);
                    yield Err(build_error_with_cause(StatusCode::ModelCallFailed,
                        format!("LLM stream request failed: {}", e), e));
                    return;
                }
            };

            if !response.status().is_success() {
                let status = response.status();
                let error_text = response.text().await.unwrap_or_default();
                log::error!("LLM API stream error: status={}, body={}", status, error_text);
                yield Err(build_error(StatusCode::ModelCallFailed,
                    format!("LLM API stream error: status={}, body={}", status, error_text)));
                return;
            }

            let mut buffer = String::new();

            let byte_stream = response.bytes_stream();
            use futures::StreamExt;

            let mut byte_stream = Box::pin(byte_stream);

            while let Some(chunk_result) = byte_stream.next().await {
                let bytes = match chunk_result {
                    Ok(b) => b,
                    Err(e) => {
                        log::error!("LLM stream read error: {}", e);
                        yield Err(build_error_with_cause(StatusCode::ModelCallFailed,
                            format!("LLM stream read error: {}", e), e));
                        return;
                    }
                };

                buffer.push_str(&String::from_utf8_lossy(&bytes));

                while let Some(pos) = buffer.find('\n') {
                    let line = buffer[..pos].trim().to_string();
                    buffer = buffer[pos + 1..].to_string();

                    if line.is_empty() || line == "data: [DONE]" {
                        continue;
                    }

                    if let Some(data) = line.strip_prefix("data: ") {
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(data) {
                            if let Some(delta) = json.get("choices")
                                .and_then(|c| c.get(0))
                                .and_then(|c| c.get("delta"))
                            {
                                let content = delta.get("content")
                                    .and_then(|c| c.as_str())
                                    .map(|s| s.to_string());

                                let reasoning_content = delta.get("reasoning_content")
                                    .and_then(|c| c.as_str())
                                    .map(|s| s.to_string());

                                // Parse tool_call deltas from this SSE chunk
                                let chunk_tool_calls: Option<Vec<ToolCall>> = delta.get("tool_calls")
                                    .and_then(|tc_delta| tc_delta.as_array())
                                    .map(|tc_array| {
                                        tc_array.iter().map(|tc_item| {
                                            let idx = tc_item.get("index")
                                                .and_then(|v| v.as_u64())
                                                .unwrap_or(0) as u32;
                                            let function = tc_item.get("function")
                                                .unwrap_or(&serde_json::Value::Null);
                                            ToolCall {
                                                id: tc_item.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()),
                                                type_: tc_item.get("type").and_then(|v| v.as_str()).unwrap_or("function").to_string(),
                                                name: function.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                                arguments: function.get("arguments").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                                index: Some(idx),
                                            }
                                        }).collect()
                                    });

                                yield Ok(AssistantMessageChunk {
                                    content,
                                    reasoning_content,
                                    tool_calls: chunk_tool_calls,
                                    usage_metadata: None,
                                    prompt_token_ids: None,
                                    completion_token_ids: None,
                                    logprobs: None,
                                });
                            }

                            if let Some(usage) = json.get("usage") {
                                let metadata = crate::foundation::llm::usage::UsageMetadata::new(
                                    usage.get("prompt_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
                                    usage.get("completion_tokens").and_then(|v| v.as_u64()).unwrap_or(0),
                                );
                                yield Ok(AssistantMessageChunk {
                                    content: None,
                                    reasoning_content: None,
                                    tool_calls: None,
                                    usage_metadata: Some(metadata),
                                    prompt_token_ids: None,
                                    completion_token_ids: None,
                                    logprobs: None,
                                });
                            }
                        }
                    }
                }
            }
        };

        Box::pin(stream)
    }
}
