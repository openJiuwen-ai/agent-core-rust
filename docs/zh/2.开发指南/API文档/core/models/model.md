# openjiuwen_core::models

[模块总览](../models.README.md)

源码门面：`crates/core/src/models.rs`。原 `foundation::llm` 已合并到此模块；外部路径统一为 `openjiuwen_core::models`。

## 公开类型

| 类别 | API |
| --- | --- |
| 消息 | `BaseMessage`、`UserMessage`、`AssistantMessage`、`ToolMessage`、`AssistantMessageChunk` |
| Tool 调用 | `ToolCall` |
| 模型 | `Model`、`ModelConfig`、`BaseModelInfo` |
| 请求配置 | `ModelClientConfig`、`ModelRequestConfig`、`ProviderType` |
| Provider SPI | `BaseModelClient`、`ModelClientFactory`、`get_factory`、`register_factory` |
| 解析器 | `BaseOutputParser`、`JsonOutputParser` |
| Prompt | `PromptTemplate` |
| 作用域 | `model_call_id_context` 的 set/get/clear 接口 |

Provider 实现按 feature 拆分：`OpenAIModelClient` 需要 `models-openai`，自定义回调式模型需要 `models-custom`，推理亲和模型需要 `models-inference-affinity`；DashScope 多模态能力需要 `models-dashscope`。

## 模型传输与回调

`models-openai` 开启 `models::model_http` 和 `OpenAIModelClient::engine_backed`。实现 `ModelHttpEngine` 可接入宿主的普通和流式 HTTP 请求。`register` 注册进程内提供方，`clear_if_current` 仅在同一提供方仍生效时清理。流式调用通过 `ModelHttpCancellation` 传播取消，分块解码保留文本中的空格。

`OpenAIModelClient::invoke_with_parser` 和 `stream_with_parser` 接收模型名、消息、可选工具、可选请求配置和 `BaseOutputParser`。单次调用借用解析器，流式调用持有 `Arc<dyn BaseOutputParser>`。解析值写入 `parser_content`，原始 `content` 保持不变。流式解析未完成时继续累加非空白片段，成功解析一个值后重新开始。已解析出模型名时，即使内容为空字符串也保留携带模型信息的片段。

`models-custom` 提供 `FrameworkModelClient` 及 `ModelInvoke`、`ModelStream` 等回调接口。只需跟踪请求时，使用 `model_call_id_context::bind_with_sink` 在调用作用域绑定标识和监听器。双工会话还可实现 [session::Model](../duplexagent/duplexagent.md) 直接送入模型帧。

## struct Model

### new / with_client / invoke / stream

```rust
pub fn new(client_config: ModelClientConfig, request_config: Option<ModelRequestConfig>)
    -> Result<Self, BaseError>;
pub fn with_client(client: Box<dyn BaseModelClient>, client_config: ModelClientConfig,
    request_config: Option<ModelRequestConfig>) -> Self;
pub async fn invoke(&self, model: &str, messages: &[BaseMessage], tools: Option<&[ToolInfo]>)
    -> Result<AssistantMessage, BaseError>;
pub fn stream(&self, model: &str, messages: &[BaseMessage], tools: Option<&[ToolInfo]>)
    -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>>;
```

**参数**：`client_config` 指定 Provider、地址及认证配置；`request_config` 为请求默认配置，`None` 使用 `ModelRequestConfig::default()`。`model` 是本次调用的模型名，`messages` 为有序消息，`tools` 是可选工具声明。

**返回与错误**：`new` 按配置创建客户端，失败返回 `BaseError`；`with_client` 注入已有客户端。`invoke` 返回完整助手消息或调用错误；`stream` 返回异步分块流，创建后仍需处理迭代期间的错误。按调用覆盖参数使用 `invoke_with_config` / `stream_with_config`。网络 Provider 需要 Tokio runtime、可访问的模型服务和通过环境变量提供的凭据。

## 调用模型

`Model` 负责把 `ModelClientConfig` 和 `ModelRequestConfig` 组合为可调用客户端。普通调用返回完整 `AssistantMessage`；stream 返回 `AssistantMessageChunk` 的异步流。`BaseModelClient` 适合实现自定义 Provider，`ModelClientFactory` 负责声明 Provider 名称并创建客户端，注册后通过 `get_factory` 查询。

```rust
use openjiuwen_core::models::{BaseMessage, ModelClientConfig, ModelRequestConfig};

fn request_types(
    client: ModelClientConfig,
    request: ModelRequestConfig,
    messages: Vec<BaseMessage>,
) {
    let _ = (client, request, messages);
}
```

模型请求通常带 Tool schema 和 Provider-specific 参数，调用方应使用 `ModelRequestConfig` 的公开构造/Builder，而不是依赖 provider 内部字段。输出解析器只负责解析模型文本，解析失败必须作为错误处理；它不替模型调用重试。

## Prompt 与消息兼容性

消息是 serde 数据结构，跨模型 Provider 时应保留 role、content、tool call id 和 metadata。`PromptTemplate` 负责变量填充；缺失变量保留原占位符，具体规则见 [PromptTemplate](prompt/template.md)。模型配置和 Provider 调用失败使用 `BaseError`。

## 相关接口

- [BaseMessage / AssistantMessage](message.md)：消息与流式分块
- [prompt](prompt.README.md)：提示词模板
