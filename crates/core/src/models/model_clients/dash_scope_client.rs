//! Alibaba Cloud DashScope multimodal model client.
//!
//! Mirrors java `com.openjiuwen.core.foundation.llm.model_clients.DashScopeModelClient`.
//! DashScope exposes an OpenAI-compatible chat endpoint (handled by delegating
//! `invoke`/`stream` to an internal `OpenAIModelClient`) plus a separate
//! multimodal generation endpoint at `/services/aigc/multimodal-generation/generation`
//! for image / speech / video. This client overrides only the multimodal
//! methods (`generate_image` / `generate_speech` / `generate_video`); chat is
//! inherited from the OpenAI-compatible implementation.
//!
//! The multimodal HTTP client uses a larger timeout (max(30, timeout)) since
//! generation jobs are long-running (java uses a fixed 120s request timeout).

use async_trait::async_trait;
use futures::Stream;
use std::pin::Pin;
use std::time::Duration;

use crate::common::exception::{build_error, build_error_with_cause, BaseError, StatusCode};
use crate::models::chunk::AssistantMessageChunk;
use crate::models::client::{BaseModelClient, ModelClientFactory};
// chat 半边委托 OpenAI 兼容客户端（组内单向边：`models-dashscope → models-openai`）
use crate::models::openai_client::OpenAIModelClient;
use crate::models::generation::{
    AudioGenerationResponse, ImageGenerationResponse, VideoGenerationResponse,
};
use crate::models::message::{AssistantMessage, BaseMessage};
use crate::models::model_clients::http_retry_observation::{record_4xx, HttpStatusPoint};
use crate::models::model_request_config::{ModelClientConfig, ModelRequestConfig};
use crate::tools::tool_info::ToolInfo;

/// Default voice when the caller does not specify one (java: "Cherry").
const DEFAULT_VOICE: &str = "Cherry";
/// Default language type when the caller does not specify one (java: "Auto").
const DEFAULT_LANGUAGE: &str = "Auto";
/// Default image size when the caller does not specify one (java: "1664*928").
const DEFAULT_IMAGE_SIZE: &str = "1664*928";
/// Multimodal request timeout (java uses a fixed 120s for generation jobs).
const MULTIMODAL_REQUEST_TIMEOUT_SECS: u64 = 120;
/// Min multimodal HTTP client timeout (java: max(30, timeout)).
const MIN_MULTIMODAL_TIMEOUT_SECS: u64 = 30;

/// The DashScope voices (java `DASHSCOPE_VOICES`, 49 entries). Used by
/// callers to pick a `voice`; the client only surfaces the default, but the
/// full list is carried for API parity + lookup validation.
pub const DASHSCOPE_VOICES: &[&str] = &[
    "Cherry",
    "Serena",
    "Ethan",
    "Chelsie",
    "Momo",
    "Vivian",
    "Moon",
    "Maia",
    "Kai",
    "Nofish",
    "Bella",
    "Jennifer",
    "Ryan",
    "Katerina",
    "Aiden",
    "Eldric Sage",
    "Mia",
    "Mochi",
    "Bellona",
    "Vincent",
    "Bunny",
    "Neil",
    "Elias",
    "Arthur",
    "Nini",
    "Ebona",
    "Seren",
    "Pip",
    "Stella",
    "Bodega",
    "Sonrisa",
    "Alek",
    "Dolce",
    "Sohee",
    "Ono Anna",
    "Lenn",
    "Emilien",
    "Andre",
    "Radio Gol",
    "Jada",
    "Dylan",
    "Li",
    "Marcus",
    "Roy",
    "Peter",
    "Sunny",
    "Eric",
    "Rocky",
    "Kiki",
];

/// DashScope multimodal model client.
#[derive(Debug)]
pub struct DashScopeModelClient {
    model_config: ModelRequestConfig,
    model_client_config: ModelClientConfig,
    /// OpenAI-compatible chat client — `invoke`/`stream` delegate to it so
    /// DashScope's chat endpoint is handled without duplication.
    chat_client: OpenAIModelClient,
    /// Separate HTTP client for multimodal generation (larger timeout).
    multi_modal_http_client: reqwest::Client,
}

impl DashScopeModelClient {
    pub const CLIENT_NAME: &'static str = "DashScope client";

    pub fn new(
        model_config: ModelRequestConfig,
        model_client_config: ModelClientConfig,
    ) -> Result<Self, BaseError> {
        // DashScope requires both api_key + api_base for the OpenAI-compatible
        // chat path (delegated to OpenAIModelClient, which validates both).
        OpenAIModelClient::validate_config(&model_client_config)?;

        // Build the chat client (reuses OpenAIModelClient's full chat impl).
        let chat_client =
            OpenAIModelClient::new(model_config.clone(), model_client_config.clone())?;

        // Build the multimodal client with a larger timeout
        // (max(30, timeout)) since generation jobs are long-running.
        let multimodal_timeout = model_client_config
            .timeout
            .max(MIN_MULTIMODAL_TIMEOUT_SECS as f64) as u64;
        let builder = reqwest::Client::builder().timeout(Duration::from_secs(multimodal_timeout));
        let builder = crate::common::security::configure_http_client_ssl(
            builder,
            &model_client_config.api_base,
            model_client_config.verify_ssl,
            model_client_config.ssl_cert.as_deref(),
        );
        let multi_modal_http_client = builder.build().map_err(|e| {
            build_error_with_cause(
                StatusCode::ModelServiceConfigError,
                format!(
                    "Failed to create multimodal HTTP client for {}: {}",
                    Self::CLIENT_NAME,
                    e
                ),
                e,
            )
        })?;

        Ok(Self {
            model_config,
            model_client_config,
            chat_client,
            multi_modal_http_client,
        })
    }

    pub fn get_client_name(&self) -> &'static str {
        Self::CLIENT_NAME
    }

    /// Strip trailing slashes from `api_base` so the multimodal suffix joins
    /// cleanly.
    fn normalized_api_base(&self) -> String {
        self.model_client_config
            .api_base
            .trim_end_matches('/')
            .to_string()
    }

    /// POST the multimodal-generation request. Checks both the response-body
    /// `status_code` field (DashScope error indicator) and the HTTP status.
    /// Mirrors java `callDashScopeApi`.
    async fn call_dash_scope_api(
        &self,
        api_params: &serde_json::Value,
    ) -> Result<serde_json::Value, BaseError> {
        let url = format!(
            "{}/services/aigc/multimodal-generation/generation",
            self.normalized_api_base()
        );

        let mut request = self
            .multi_modal_http_client
            .post(&url)
            .timeout(Duration::from_secs(MULTIMODAL_REQUEST_TIMEOUT_SECS))
            .header("Content-Type", "application/json");
        if !self.model_client_config.api_key.trim().is_empty() {
            request = request.header(
                "Authorization",
                format!("Bearer {}", self.model_client_config.api_key),
            );
        }
        if let Some(headers) = &self.model_client_config.headers {
            if let serde_json::Value::Object(map) = headers {
                for (key, value) in map {
                    if let serde_json::Value::String(v) = value {
                        request = request.header(key.as_str(), v.as_str());
                    }
                }
            }
        }
        let request = request.json(api_params);

        let response = request.send().await.map_err(|e| {
            log::error!("DashScope multimodal API request failed: {}", e);
            build_error_with_cause(
                StatusCode::ModelCallFailed,
                format!("DashScope multimodal API request failed: {}", e),
                e,
            )
        })?;

        let status = response.status();
        let body_text = response.text().await.unwrap_or_default();

        let response_map: serde_json::Value = serde_json::from_str(&body_text).map_err(|e| {
            log::error!("Failed to parse DashScope response: {}", e);
            build_error_with_cause(
                StatusCode::ModelCallFailed,
                format!("Failed to parse DashScope response: {}", e),
                e,
            )
        })?;

        // DashScope returns error status in the response body (status_code field).
        if let Some(status_code) = response_map.get("status_code").and_then(|v| v.as_u64()) {
            if status_code != 200 {
                // A0004 遗留#4: count 4xx for later retry-waste analysis; the
                // error construction/retriable decision is intentionally
                // unchanged (observation first).
                if let Ok(code) = u16::try_from(status_code) {
                    record_4xx(HttpStatusPoint::DashScopeBody, code);
                }
                let code = response_map
                    .get("code")
                    .map(|v| v.to_string())
                    .unwrap_or_default();
                let message = response_map
                    .get("message")
                    .map(|v| v.to_string())
                    .unwrap_or_default();
                let err_msg = format!(
                    "DashScope API failed. HTTP status: {}, Error code: {}, Error message: {}",
                    status_code, code, message
                );
                log::error!("{}", err_msg);
                return Err(build_error(StatusCode::ModelCallFailed, err_msg));
            }
        }

        if !status.is_success() {
            // A0004 遗留#4: 4xx observation only.
            if status.is_client_error() {
                record_4xx(HttpStatusPoint::DashScopeHttp, status.as_u16());
            }
            let err_msg = format!(
                "DashScope API HTTP error: {} - {}",
                status.as_u16(),
                body_text
            );
            log::error!("{}", err_msg);
            return Err(build_error(StatusCode::ModelCallFailed, err_msg));
        }

        Ok(response_map)
    }

    /// Resolve the model name: explicit override > config `model_name`.
    fn resolve_model_name(&self, explicit: Option<&str>) -> String {
        if let Some(m) = explicit {
            if !m.trim().is_empty() {
                return m.to_string();
            }
        }
        self.model_config.model_name.clone()
    }

    /// Generate an image via the DashScope multimodal endpoint.
    /// Mirrors java `generateImage`. Expects exactly one user message whose
    /// content is a text prompt (optionally with up to 3 input images).
    async fn generate_image_impl(
        &self,
        messages: &[BaseMessage],
        model: Option<&str>,
        size: Option<&str>,
        negative_prompt: Option<&str>,
        n: u32,
        prompt_extend: bool,
        watermark: bool,
        seed: u32,
        kwargs: Option<&serde_json::Value>,
    ) -> Result<ImageGenerationResponse, BaseError> {
        if messages.len() != 1 {
            return Err(build_error(
                StatusCode::ModelInvokeParamError,
                format!(
                    "Image generation requires exactly one message, but got {}.",
                    messages.len()
                ),
            ));
        }
        let msg = &messages[0];

        // Build the content list (text + image entries).
        let mut content_list: Vec<serde_json::Value> = Vec::new();
        let mut text_count = 0u32;
        let mut image_count = 0u32;

        match &msg.content {
            serde_json::Value::String(s) => {
                content_list.push(serde_json::json!({"text": s}));
                text_count = 1;
            }
            serde_json::Value::Array(arr) => {
                for item in arr {
                    match item {
                        serde_json::Value::String(s) => {
                            content_list.push(serde_json::json!({"text": s}));
                            text_count += 1;
                        }
                        serde_json::Value::Object(map) => {
                            if map.contains_key("text") {
                                content_list.push(serde_json::json!({"text": map.get("text")}));
                                text_count += 1;
                            } else if map.contains_key("image") {
                                content_list.push(serde_json::json!({"image": map.get("image")}));
                                image_count += 1;
                            } else {
                                return Err(build_error(
                                    StatusCode::ModelInvokeParamError,
                                    "Content dict must contain 'text' or 'image' key.",
                                ));
                            }
                        }
                        _ => {
                            return Err(build_error(
                                StatusCode::ModelInvokeParamError,
                                "Content item must be string or map.",
                            ));
                        }
                    }
                }
            }
            _ => {
                return Err(build_error(
                    StatusCode::ModelInvokeParamError,
                    "Message content must be string or list.",
                ));
            }
        }

        if text_count == 0 {
            return Err(build_error(
                StatusCode::ModelInvokeParamError,
                "Image generation requires at least one text prompt.",
            ));
        }
        if image_count > 3 {
            return Err(build_error(
                StatusCode::ModelInvokeParamError,
                format!(
                    "Image generation supports at most 3 input images, but got {}.",
                    image_count
                ),
            ));
        }

        let resolved_model = self.resolve_model_name(model);

        let mut api_params = serde_json::json!({
            "model": resolved_model,
            "messages": [{
                "role": "user",
                "content": content_list
            }],
            "result_format": "message",
            "stream": false,
            "watermark": watermark,
            "prompt_extend": prompt_extend,
            "size": size.unwrap_or(DEFAULT_IMAGE_SIZE),
            "n": n,
        });
        if let Some(np) = negative_prompt {
            api_params["negative_prompt"] = serde_json::Value::String(np.to_string());
        }
        if seed != 0 {
            api_params["seed"] = serde_json::Value::Number(seed.into());
        }
        if let Some(serde_json::Value::Object(kwargs_map)) = kwargs {
            for (k, v) in kwargs_map {
                api_params[k] = v.clone();
            }
        }

        log::info!(
            target: "openjiuwen.llm",
            "Calling DashScope image generation API with model: {}, size: {}",
            resolved_model,
            api_params.get("size").map(|v| v.to_string()).unwrap_or_default(),
        );

        let response_map = self.call_dash_scope_api(&api_params).await?;

        // Extract image URLs from output.choices[].message.content[].image.
        let mut image_urls: Vec<String> = Vec::new();
        if let Some(output) = response_map.get("output") {
            if let Some(choices) = output.get("choices").and_then(|c| c.as_array()) {
                for choice in choices {
                    if let Some(message) = choice.get("message") {
                        if let Some(content_items) =
                            message.get("content").and_then(|c| c.as_array())
                        {
                            for ci in content_items {
                                if let Some(url) = ci.get("image").and_then(|v| v.as_str()) {
                                    image_urls.push(url.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }

        if image_urls.is_empty() {
            return Err(build_error(
                StatusCode::ModelCallFailed,
                "No images returned from DashScope API.",
            ));
        }

        log::info!(
            "DashScope image generation succeeded. Generated {} image(s).",
            image_urls.len()
        );

        Ok(ImageGenerationResponse {
            model: resolved_model,
            images: image_urls,
            images_base64: vec![],
            created: None,
        })
    }

    /// Generate speech audio via the DashScope multimodal endpoint.
    /// Mirrors java `generateSpeech`. Expects exactly one user message whose
    /// content is a non-empty text string.
    async fn generate_speech_impl(
        &self,
        messages: &[BaseMessage],
        model: Option<&str>,
        voice: Option<&str>,
        language_type: Option<&str>,
        kwargs: Option<&serde_json::Value>,
    ) -> Result<AudioGenerationResponse, BaseError> {
        if messages.is_empty() || messages.len() > 1 {
            return Err(build_error(
                StatusCode::ModelInvokeParamError,
                "Speech generation requires exactly one message.",
            ));
        }
        let msg = &messages[0];
        let text = match &msg.content {
            serde_json::Value::String(s) if !s.trim().is_empty() => s.clone(),
            _ => {
                return Err(build_error(
                    StatusCode::ModelInvokeParamError,
                    "Speech generation requires non-empty text content.",
                ));
            }
        };

        let resolved_model = self.resolve_model_name(model);
        let resolved_voice = voice.unwrap_or(DEFAULT_VOICE).to_string();
        let resolved_language = language_type.unwrap_or(DEFAULT_LANGUAGE).to_string();

        let mut api_params = serde_json::json!({
            "model": resolved_model,
            "text": text,
            "voice": resolved_voice,
            "language_type": resolved_language,
        });
        if let Some(serde_json::Value::Object(kwargs_map)) = kwargs {
            for (k, v) in kwargs_map {
                api_params[k] = v.clone();
            }
        }

        log::info!(
            target: "openjiuwen.llm",
            "Calling DashScope speech generation API with model: {}, voice: {}, language: {}",
            resolved_model, resolved_voice, resolved_language,
        );

        let response_map = self.call_dash_scope_api(&api_params).await?;

        // Extract audio from output.audio.{url,data}.
        let mut audio_url: Option<String> = None;
        let mut audio_data: Vec<u8> = Vec::new();
        let mut audio_format: Option<String> = None;

        if let Some(output) = response_map.get("output") {
            if let Some(audio_info) = output.get("audio") {
                if let Some(url) = audio_info.get("url").and_then(|v| v.as_str()) {
                    audio_url = Some(url.to_string());
                    if url.ends_with(".wav") {
                        audio_format = Some("wav".to_string());
                    } else if url.ends_with(".mp3") {
                        audio_format = Some("mp3".to_string());
                    } else if url.ends_with(".pcm") {
                        audio_format = Some("pcm".to_string());
                    }
                }
                if let Some(data) = audio_info.get("data") {
                    match data {
                        serde_json::Value::String(s) => {
                            audio_data = s.as_bytes().to_vec();
                        }
                        serde_json::Value::Array(arr) => {
                            // Numeric byte array fallback.
                            audio_data = arr
                                .iter()
                                .filter_map(|b| b.as_u64().map(|v| v as u8))
                                .collect();
                        }
                        _ => {}
                    }
                }
            }
        }

        if audio_url.is_none() && audio_data.is_empty() {
            return Err(build_error(
                StatusCode::ModelCallFailed,
                "No audio URL or data returned from DashScope API.",
            ));
        }

        log::info!(
            "DashScope speech generation succeeded. Audio format: {}, URL present: {}, Data present: {}",
            audio_format.as_deref().unwrap_or("unknown"),
            audio_url.is_some(),
            !audio_data.is_empty(),
        );

        // audio_data is stored as base64 string on the serde boundary (see
        // generation.rs AudioGenerationResponse.audio_data docs — jackson
        // serializes byte[] as base64 string, so rust must match).
        let audio_data_b64 = if audio_data.is_empty() {
            String::new()
        } else {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.encode(&audio_data)
        };

        Ok(AudioGenerationResponse {
            model: resolved_model,
            audio_url: audio_url.unwrap_or_default(),
            audio_data: audio_data_b64,
            duration: None,
            format: audio_format.unwrap_or_else(|| "mp3".to_string()),
        })
    }

    /// Generate a video via the DashScope multimodal endpoint.
    /// Mirrors java `generateVideo`. Supports both text-to-video (no img_url)
    /// and image-to-video (with img_url + resolution/size).
    async fn generate_video_impl(
        &self,
        messages: &[BaseMessage],
        img_url: Option<&str>,
        audio_url: Option<&str>,
        model: Option<&str>,
        size: Option<&str>,
        resolution: Option<&str>,
        duration: u32,
        prompt_extend: bool,
        watermark: bool,
        negative_prompt: Option<&str>,
        seed: Option<u32>,
        kwargs: Option<&serde_json::Value>,
    ) -> Result<VideoGenerationResponse, BaseError> {
        if messages.len() != 1 {
            return Err(build_error(
                StatusCode::ModelInvokeParamError,
                format!(
                    "Video generation requires exactly one message, but got {}.",
                    messages.len()
                ),
            ));
        }
        let msg = &messages[0];
        let prompt = match &msg.content {
            serde_json::Value::String(s) if !s.trim().is_empty() => s.clone(),
            _ => {
                return Err(build_error(
                    StatusCode::ModelInvokeParamError,
                    "Video generation requires non-empty text content.",
                ));
            }
        };

        let resolved_model = self.resolve_model_name(model);

        let mut api_params = serde_json::json!({
            "model": resolved_model,
            "prompt": prompt,
            "prompt_extend": prompt_extend,
            "watermark": watermark,
            "duration": duration,
        });
        if let Some(np) = negative_prompt {
            api_params["negative_prompt"] = serde_json::Value::String(np.to_string());
        }
        if let Some(s) = seed {
            api_params["seed"] = serde_json::Value::Number(s.into());
        }
        if let Some(au) = audio_url {
            api_params["audio_url"] = serde_json::Value::String(au.to_string());
        }

        if let Some(iu) = img_url {
            api_params["img_url"] = serde_json::Value::String(iu.to_string());
            if let Some(res) = resolution {
                api_params["resolution"] = serde_json::Value::String(res.to_string());
            } else if let Some(sz) = size {
                api_params["size"] = serde_json::Value::String(sz.to_string());
            }
            log::info!(
                target: "openjiuwen.llm",
                "Calling DashScope image-to-video generation API with model: {}, resolution: {}, duration: {}",
                resolved_model,
                resolution.unwrap_or(size.unwrap_or("")),
                duration,
            );
        } else {
            if let Some(sz) = size {
                api_params["size"] = serde_json::Value::String(sz.to_string());
            } else if let Some(res) = resolution {
                api_params["resolution"] = serde_json::Value::String(res.to_string());
            }
            log::info!(
                target: "openjiuwen.llm",
                "Calling DashScope text-to-video generation API with model: {}, size: {}, duration: {}",
                resolved_model,
                size.unwrap_or(resolution.unwrap_or("")),
                duration,
            );
        }

        if let Some(serde_json::Value::Object(kwargs_map)) = kwargs {
            for (k, v) in kwargs_map {
                api_params[k] = v.clone();
            }
        }

        let response_map = self.call_dash_scope_api(&api_params).await?;

        // Extract video_url from output + usage.
        let mut video_url: Option<String> = None;
        let mut video_duration: Option<f64> = None;
        let mut video_resolution: Option<String> = None;

        if let Some(output) = response_map.get("output") {
            if let Some(url) = output.get("video_url").and_then(|v| v.as_str()) {
                video_url = Some(url.to_string());
            }
        }

        if let Some(usage) = response_map.get("usage") {
            let dur = usage
                .get("duration")
                .or_else(|| usage.get("output_video_duration"));
            if let Some(d) = dur.and_then(|v| v.as_f64()) {
                video_duration = Some(d);
            } else if let Some(d) = dur.and_then(|v| v.as_u64()) {
                video_duration = Some(d as f64);
            }
            if let Some(size_str) = usage.get("size").and_then(|v| v.as_str()) {
                video_resolution = Some(size_str.to_string());
            }
        }

        let video_url = video_url.ok_or_else(|| {
            build_error(
                StatusCode::ModelCallFailed,
                "No video URL returned from DashScope API.",
            )
        })?;

        log::info!("DashScope video generation succeeded.");

        Ok(VideoGenerationResponse {
            model: resolved_model,
            video_url,
            video_data: String::new(),
            duration: video_duration,
            resolution: video_resolution.unwrap_or_default(),
            format: "mp4".to_string(),
        })
    }
}

#[async_trait]
impl BaseModelClient for DashScopeModelClient {
    async fn invoke(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        // Delegate chat to the OpenAI-compatible client (DashScope's chat
        // endpoint is OpenAI-compatible).
        self.chat_client.invoke(model, messages, tools).await
    }

    fn stream(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        self.chat_client.stream(model, messages, tools)
    }

    async fn invoke_with_config(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        override_config: Option<&ModelRequestConfig>,
    ) -> Result<AssistantMessage, BaseError> {
        self.chat_client
            .invoke_with_config(model, messages, tools, override_config)
            .await
    }

    fn stream_with_config(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        override_config: Option<&ModelRequestConfig>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        self.chat_client
            .stream_with_config(model, messages, tools, override_config)
    }

    async fn generate_image(
        &self,
        model: &str,
        messages: &[BaseMessage],
        size: &str,
        negative_prompt: &str,
        n: u32,
        prompt_extend: bool,
        watermark: bool,
        seed: u32,
    ) -> Result<ImageGenerationResponse, BaseError> {
        let size_opt = if size.is_empty() { None } else { Some(size) };
        let np_opt = if negative_prompt.is_empty() {
            None
        } else {
            Some(negative_prompt)
        };
        let model_opt = if model.is_empty() { None } else { Some(model) };
        self.generate_image_impl(
            messages,
            model_opt,
            size_opt,
            np_opt,
            n,
            prompt_extend,
            watermark,
            seed,
            None,
        )
        .await
    }

    async fn generate_speech(
        &self,
        model: &str,
        messages: &[BaseMessage],
        voice: &str,
        language_type: &str,
    ) -> Result<AudioGenerationResponse, BaseError> {
        let voice_opt = if voice.is_empty() { None } else { Some(voice) };
        let lang_opt = if language_type.is_empty() {
            None
        } else {
            Some(language_type)
        };
        let model_opt = if model.is_empty() { None } else { Some(model) };
        self.generate_speech_impl(messages, model_opt, voice_opt, lang_opt, None)
            .await
    }

    async fn generate_video(
        &self,
        model: &str,
        messages: &[BaseMessage],
        img_url: &str,
        audio_url: &str,
        size: &str,
        resolution: &str,
        duration: u32,
        prompt_extend: bool,
        watermark: bool,
        negative_prompt: &str,
        seed: Option<u32>,
    ) -> Result<VideoGenerationResponse, BaseError> {
        let img_opt = if img_url.is_empty() {
            None
        } else {
            Some(img_url)
        };
        let audio_opt = if audio_url.is_empty() {
            None
        } else {
            Some(audio_url)
        };
        let size_opt = if size.is_empty() { None } else { Some(size) };
        let res_opt = if resolution.is_empty() {
            None
        } else {
            Some(resolution)
        };
        let np_opt = if negative_prompt.is_empty() {
            None
        } else {
            Some(negative_prompt)
        };
        let model_opt = if model.is_empty() { None } else { Some(model) };
        self.generate_video_impl(
            messages,
            img_opt,
            audio_opt,
            model_opt,
            size_opt,
            res_opt,
            duration,
            prompt_extend,
            watermark,
            np_opt,
            seed,
            None,
        )
        .await
    }

    fn supports_kv_cache_release(&self) -> bool {
        false
    }
}

/// Factory for DashScope multimodal clients. Registered under
/// `"DashScopeMultimodal"` (distinct from `"DashScope"`, which is the
/// OpenAI-compatible chat registration — both coexist so callers pick the
/// provider name matching the capability they need).
pub struct DashScopeMultimodalFactory;

impl ModelClientFactory for DashScopeMultimodalFactory {
    fn provider_name(&self) -> &str {
        "DashScopeMultimodal"
    }

    fn create(
        &self,
        model_config: ModelRequestConfig,
        client_config: ModelClientConfig,
    ) -> Result<Box<dyn BaseModelClient>, BaseError> {
        Ok(Box::new(DashScopeModelClient::new(
            model_config,
            client_config,
        )?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::model_request_config::ModelRequestConfig;

    fn client_config() -> ModelClientConfig {
        ModelClientConfig::new(
            "DashScope",
            "sk-test",
            "https://dashscope.aliyuncs.com/api/v1",
        )
    }

    #[test]
    fn new_requires_api_key_and_base() {
        let mut cc = client_config();
        cc.api_key = String::new();
        let err = DashScopeModelClient::new(ModelRequestConfig::default(), cc).unwrap_err();
        assert_eq!(err.status(), StatusCode::ModelServiceConfigError);
    }

    #[test]
    fn new_builds_client() {
        let client =
            DashScopeModelClient::new(ModelRequestConfig::default(), client_config()).unwrap();
        assert_eq!(client.get_client_name(), "DashScope client");
    }

    #[test]
    fn normalized_api_base_strips_trailing_slashes() {
        let mut cc = client_config();
        cc.api_base = "https://x.example.com///".to_string();
        let client = DashScopeModelClient::new(ModelRequestConfig::default(), cc).unwrap();
        assert_eq!(client.normalized_api_base(), "https://x.example.com");
    }

    #[test]
    fn resolve_model_name_explicit_wins() {
        let client =
            DashScopeModelClient::new(ModelRequestConfig::default(), client_config()).unwrap();
        assert_eq!(client.resolve_model_name(Some("wanx-v1")), "wanx-v1");
    }

    #[test]
    fn resolve_model_name_falls_back_to_config() {
        let mut mc = ModelRequestConfig::default();
        mc.model_name = "qwen-tts".to_string();
        let client = DashScopeModelClient::new(mc, client_config()).unwrap();
        assert_eq!(client.resolve_model_name(None), "qwen-tts");
    }

    #[test]
    fn dashscope_voices_has_49_entries() {
        assert_eq!(
            DASHSCOPE_VOICES.len(),
            49,
            "must mirror the java 49-voice list"
        );
    }

    #[test]
    fn dashscope_vices_includes_cherry() {
        assert!(DASHSCOPE_VOICES.contains(&"Cherry"));
    }

    #[test]
    fn generate_image_impl_rejects_zero_messages() {
        let client =
            DashScopeModelClient::new(ModelRequestConfig::default(), client_config()).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let err = rt
            .block_on(client.generate_image_impl(&[], None, None, None, 1, false, false, 0, None))
            .unwrap_err();
        assert_eq!(err.status(), StatusCode::ModelInvokeParamError);
    }

    #[test]
    fn generate_image_impl_rejects_two_messages() {
        let client =
            DashScopeModelClient::new(ModelRequestConfig::default(), client_config()).unwrap();
        let m1 = BaseMessage {
            role: "user".into(),
            content: serde_json::Value::String("a".into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        };
        let m2 = BaseMessage {
            role: "user".into(),
            content: serde_json::Value::String("b".into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        let err = rt
            .block_on(client.generate_image_impl(
                &[m1, m2],
                None,
                None,
                None,
                1,
                false,
                false,
                0,
                None,
            ))
            .unwrap_err();
        assert_eq!(err.status(), StatusCode::ModelInvokeParamError);
    }

    #[test]
    fn generate_image_impl_rejects_non_string_content() {
        let client =
            DashScopeModelClient::new(ModelRequestConfig::default(), client_config()).unwrap();
        let m = BaseMessage {
            role: "user".into(),
            content: serde_json::Value::Number(42.into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        let err = rt
            .block_on(client.generate_image_impl(&[m], None, None, None, 1, false, false, 0, None))
            .unwrap_err();
        assert_eq!(err.status(), StatusCode::ModelInvokeParamError);
    }

    #[test]
    fn generate_image_impl_rejects_too_many_images() {
        let client =
            DashScopeModelClient::new(ModelRequestConfig::default(), client_config()).unwrap();
        let content = serde_json::Value::Array(vec![
            serde_json::json!({"text": "prompt"}),
            serde_json::json!({"image": "u1"}),
            serde_json::json!({"image": "u2"}),
            serde_json::json!({"image": "u3"}),
            serde_json::json!({"image": "u4"}),
        ]);
        let m = BaseMessage {
            role: "user".into(),
            content,
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        let err = rt
            .block_on(client.generate_image_impl(&[m], None, None, None, 1, false, false, 0, None))
            .unwrap_err();
        assert_eq!(err.status(), StatusCode::ModelInvokeParamError);
    }

    #[test]
    fn generate_image_impl_rejects_no_text_prompt() {
        let client =
            DashScopeModelClient::new(ModelRequestConfig::default(), client_config()).unwrap();
        let content = serde_json::Value::Array(vec![serde_json::json!({"image": "u1"})]);
        let m = BaseMessage {
            role: "user".into(),
            content,
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        let err = rt
            .block_on(client.generate_image_impl(&[m], None, None, None, 1, false, false, 0, None))
            .unwrap_err();
        assert_eq!(err.status(), StatusCode::ModelInvokeParamError);
    }

    #[test]
    fn generate_speech_impl_rejects_empty_text() {
        let client =
            DashScopeModelClient::new(ModelRequestConfig::default(), client_config()).unwrap();
        let m = BaseMessage {
            role: "user".into(),
            content: serde_json::Value::String("   ".into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        let err = rt
            .block_on(client.generate_speech_impl(&[m], None, None, None, None))
            .unwrap_err();
        assert_eq!(err.status(), StatusCode::ModelInvokeParamError);
    }

    #[test]
    fn generate_video_impl_rejects_non_string_prompt() {
        let client =
            DashScopeModelClient::new(ModelRequestConfig::default(), client_config()).unwrap();
        let m = BaseMessage {
            role: "user".into(),
            content: serde_json::Value::Number(99.into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        let err = rt
            .block_on(client.generate_video_impl(
                &[m],
                None,
                None,
                None,
                None,
                None,
                5,
                false,
                false,
                None,
                None,
                None,
            ))
            .unwrap_err();
        assert_eq!(err.status(), StatusCode::ModelInvokeParamError);
    }

    #[test]
    fn factory_provider_name() {
        assert_eq!(
            DashScopeMultimodalFactory.provider_name(),
            "DashScopeMultimodal"
        );
    }

    #[test]
    fn factory_create_returns_client() {
        let f = DashScopeMultimodalFactory;
        let client = f
            .create(ModelRequestConfig::default(), client_config())
            .unwrap();
        assert!(!client.supports_kv_cache_release());
    }

    #[test]
    fn client_does_not_support_kv_cache_release() {
        let client =
            DashScopeModelClient::new(ModelRequestConfig::default(), client_config()).unwrap();
        assert!(!client.supports_kv_cache_release());
    }
}
