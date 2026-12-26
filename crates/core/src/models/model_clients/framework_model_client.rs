//! 将生成请求路由至宿主提供的五种回调。保留每次调用的可选参数。
use super::model_image_generation::ModelImageGeneration;
use super::model_invoke::ModelInvoke;
use super::model_speech_generation::ModelSpeechGeneration;
use super::model_stream::{ModelChunks, ModelStream};
use super::model_video_generation::ModelVideoGeneration;
use crate::{
    common::exception::{build_error, BaseError, StatusCode},
    models::{
        generation::{AudioGenerationResponse, ImageGenerationResponse, VideoGenerationResponse},
        AssistantMessage, BaseMessage, BaseModelClient, BaseOutputParser, ModelClientConfig,
        ModelRequestConfig, UserMessage,
    },
    tools::tool_info::ToolInfo,
};
use serde_json::{Map, Value};

/// 宿主通过五种生成回调接入现有模型客户端接口。
pub struct FrameworkModelClient {
    /// 未按请求覆盖时的模型参数。
    pub model_config: ModelRequestConfig,
    /// 宿主客户端配置及默认超时。
    pub client_config: ModelClientConfig,
    invoke_fn: ModelInvoke,
    stream_fn: ModelStream,
    image_fn: ModelImageGeneration,
    speech_fn: ModelSpeechGeneration,
    video_fn: ModelVideoGeneration,
}

fn wire_rows(rows: Vec<Value>) -> Result<Vec<Map<String, Value>>, BaseError> {
    rows.into_iter()
        .map(|row| match row {
            Value::Object(fields) => Ok(fields),
            _ => Err(build_error(
                StatusCode::ModelInvokeParamError,
                "Expected a list of objects.",
            )),
        })
        .collect()
}
impl FrameworkModelClient {
    // SDK 的字典已是最终格式，不能再次包装工具调用或丢失供应商扩展字段。
    /// 将文本或已编码的消息列表转换为请求字典。
    ///
    /// # Errors
    /// 输入结构不符合请求格式时返回参数错误。
    pub fn messages_to_dict(messages: Value) -> Result<Vec<Map<String, Value>>, BaseError> {
        match messages {
            Value::String(content) => Ok(vec![Map::from_iter([
                ("role".into(), "user".into()),
                ("content".into(), content.into()),
            ])]),
            Value::Array(rows) if !rows.is_empty() => wire_rows(rows),
            Value::Null | Value::Array(_) => Err(build_error(
                StatusCode::ModelInvokeParamError,
                "The message sent to the llm cannot be empty.",
            )),
            _ => Err(build_error(
                StatusCode::ModelInvokeParamError,
                "Unsupported message type.",
            )),
        }
    }
    /// 将工具列表转换为请求字典，空列表省略。
    ///
    /// # Errors
    /// 输入结构不符合请求格式时返回参数错误。
    pub fn tools_to_dict(tools: Value) -> Result<Option<Vec<Map<String, Value>>>, BaseError> {
        match tools {
            Value::Array(rows) if !rows.is_empty() => wire_rows(rows).map(Some),
            _ => Ok(None),
        }
    }

    /// 用请求默认值及线程安全的回调创建客户端。
    pub fn new(
        model_config: ModelRequestConfig,
        client_config: ModelClientConfig,
        invoke_fn: ModelInvoke,
        stream_fn: ModelStream,
        image_fn: ModelImageGeneration,
        speech_fn: ModelSpeechGeneration,
        video_fn: ModelVideoGeneration,
    ) -> Self {
        Self {
            model_config,
            client_config,
            invoke_fn,
            stream_fn,
            image_fn,
            speech_fn,
            video_fn,
        }
    }
    /// 把单次推理参数传给宿主，返回助手消息。
    ///
    /// # Errors
    /// 宿主回调失败时返回其错误。
    pub fn invoke_sdk(
        &self,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        temperature: Option<f32>,
        top_p: Option<f32>,
        model: &str,
        max_tokens: Option<i32>,
        stop: Option<&str>,
        output_parser: Option<&dyn BaseOutputParser>,
        timeout: Option<f32>,
        kwargs: &Map<String, Value>,
    ) -> Result<AssistantMessage, BaseError> {
        (self.invoke_fn)(
            messages,
            tools,
            temperature,
            top_p,
            model,
            max_tokens,
            stop,
            output_parser,
            timeout,
            kwargs,
        )
    }
    /// 申请模型输出流，流中可返回宿主错误。
    pub fn stream_sdk(
        &self,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        temperature: Option<f32>,
        top_p: Option<f32>,
        model: &str,
        max_tokens: Option<i32>,
        stop: Option<&str>,
        output_parser: Option<&dyn BaseOutputParser>,
        timeout: Option<f32>,
        kwargs: &Map<String, Value>,
    ) -> ModelChunks {
        (self.stream_fn)(
            messages,
            tools,
            temperature,
            top_p,
            model,
            max_tokens,
            stop,
            output_parser,
            timeout,
            kwargs,
        )
    }
    /// 传递图像尺寸、随机种子和生成参数。
    ///
    /// # Errors
    /// 宿主回调失败时返回其错误。
    pub fn generate_image_sdk(
        &self,
        messages: &[UserMessage],
        model: &str,
        size: &str,
        negative_prompt: &str,
        n: i32,
        prompt_extend: bool,
        watermark: bool,
        seed: i32,
        kwargs: &Map<String, Value>,
    ) -> Result<ImageGenerationResponse, BaseError> {
        (self.image_fn)(
            messages,
            model,
            size,
            negative_prompt,
            n,
            prompt_extend,
            watermark,
            seed,
            kwargs,
        )
    }
    /// 传递音色、语言和语音参数。
    ///
    /// # Errors
    /// 宿主回调失败时返回其错误。
    pub fn generate_speech_sdk(
        &self,
        messages: &[UserMessage],
        model: &str,
        voice: &str,
        language_type: &str,
        kwargs: &Map<String, Value>,
    ) -> Result<AudioGenerationResponse, BaseError> {
        (self.speech_fn)(messages, model, voice, language_type, kwargs)
    }
    /// 传递视频时长、素材和生成参数。
    ///
    /// # Errors
    /// 宿主回调失败时返回其错误。
    pub fn generate_video_sdk(
        &self,
        messages: &[UserMessage],
        img_url: &str,
        audio_url: &str,
        model: &str,
        size: &str,
        resolution: &str,
        duration: i32,
        prompt_extend: bool,
        watermark: bool,
        negative_prompt: &str,
        seed: Option<i32>,
        kwargs: &Map<String, Value>,
    ) -> Result<VideoGenerationResponse, BaseError> {
        (self.video_fn)(
            messages,
            img_url,
            audio_url,
            model,
            size,
            resolution,
            duration,
            prompt_extend,
            watermark,
            negative_prompt,
            seed,
            kwargs,
        )
    }
}
fn user_messages(messages: &[BaseMessage]) -> Result<Vec<UserMessage>, BaseError> {
    messages
        .iter()
        .map(|msg| {
            if msg.role != "user" {
                return Err(build_error(
                    StatusCode::ModelCallFailed,
                    "generation requires a user message",
                ));
            }
            Ok(UserMessage {
                role: msg.role.clone(),
                content: msg.content.clone(),
                name: msg.name.clone(),
                metadata: msg.metadata.clone(),
            })
        })
        .collect()
}
fn signed(n: u32) -> Result<i32, BaseError> {
    i32::try_from(n)
        .map_err(|_| build_error(StatusCode::ModelCallFailed, "value exceeds Java int range"))
}
#[async_trait::async_trait]
impl BaseModelClient for FrameworkModelClient {
    async fn invoke(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        self.invoke_with_config(model, messages, tools, None).await
    }
    async fn invoke_with_config(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        override_config: Option<&ModelRequestConfig>,
    ) -> Result<AssistantMessage, BaseError> {
        let cfg = super::client::merge_request_config(&self.model_config, override_config);
        let model = if model.is_empty() {
            cfg.model_name.as_str()
        } else {
            model
        };
        let max = cfg.max_tokens.map(signed).transpose()?;
        self.invoke_sdk(
            messages,
            tools,
            Some(cfg.temperature as f32),
            Some(cfg.top_p as f32),
            model,
            max,
            cfg.stop.as_deref(),
            None,
            Some(self.client_config.timeout as f32),
            cfg.extra_fields
                .as_ref()
                .and_then(Value::as_object)
                .unwrap_or(&Map::new()),
        )
    }
    fn stream(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> ModelChunks {
        self.stream_with_config(model, messages, tools, None)
    }
    fn stream_with_config(
        &self,
        model: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
        override_config: Option<&ModelRequestConfig>,
    ) -> ModelChunks {
        let cfg = super::client::merge_request_config(&self.model_config, override_config);
        let model = if model.is_empty() {
            cfg.model_name.as_str()
        } else {
            model
        };
        let max = match cfg.max_tokens.map(signed).transpose() {
            Ok(n) => n,
            Err(e) => return Box::pin(futures::stream::once(async move { Err(e) })),
        };
        self.stream_sdk(
            messages,
            tools,
            Some(cfg.temperature as f32),
            Some(cfg.top_p as f32),
            model,
            max,
            cfg.stop.as_deref(),
            None,
            Some(self.client_config.timeout as f32),
            cfg.extra_fields
                .as_ref()
                .and_then(Value::as_object)
                .unwrap_or(&Map::new()),
        )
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
        self.generate_image_sdk(
            &user_messages(messages)?,
            model,
            size,
            negative_prompt,
            signed(n)?,
            prompt_extend,
            watermark,
            signed(seed)?,
            &Map::new(),
        )
    }
    async fn generate_speech(
        &self,
        model: &str,
        messages: &[BaseMessage],
        voice: &str,
        language_type: &str,
    ) -> Result<AudioGenerationResponse, BaseError> {
        self.generate_speech_sdk(
            &user_messages(messages)?,
            model,
            voice,
            language_type,
            &Map::new(),
        )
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
        self.generate_video_sdk(
            &user_messages(messages)?,
            img_url,
            audio_url,
            model,
            size,
            resolution,
            signed(duration)?,
            prompt_extend,
            watermark,
            negative_prompt,
            seed.map(signed).transpose()?,
            &Map::new(),
        )
    }
}
