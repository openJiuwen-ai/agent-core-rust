# openjiuwen_core::models

[模块总览](../models.README.md)

源码门面：`crates/core/src/models.rs`。原 `foundation::llm` 已合并到此模块；外部路径统一为 `openjiuwen_core::models`。

## 公开类型

| 类别 | API |
| --- | --- |
| 消息 | `BaseMessage`、`UserMessage`、`AssistantMessage`、`ToolMessage`、`AssistantMessageChunk` |
| Tool 调用 | `ToolCall` |
| 模型 | `Model`、`ModelConfig`、`BaseModelInfo` |
| 请求配置 | `ModelClientConfig`、`ModelTransportOptions`、`ModelRequestConfig`、`ProviderType` |
| Provider SPI | `BaseModelClient`、`ModelClientFactory`、`get_factory`、`register_factory` |
| 解析器 | `BaseOutputParser`、`JsonOutputParser` |
| Prompt | `PromptTemplate` |
| 作用域 | `model_call_id_context` 的 set/get/clear 接口 |

Provider 实现按 feature 拆分：`OpenAIModelClient` 需要 `models-openai`，自定义回调式模型需要 `models-custom`，推理亲和模型需要 `models-inference-affinity`；DashScope 多模态能力需要 `models-dashscope`。

## ModelClientConfig 与 ModelTransportOptions

已有的 `ModelClientConfig` 结构体字面量和 JSON 可继续使用。默认使用独立 HTTP 连接池，无额外流式时限。通过 `ModelTransportOptions::default()` 创建策略，设置所需字段后调用 `with_transport_options` 写入完整策略。

```rust
use openjiuwen_core::models::{ModelClientConfig, ModelTransportOptions};

let mut options = ModelTransportOptions::default();
options.use_shared_llm_http_client = true;
options.stream_first_chunk_timeout = Some(300.0);
options.stream_idle_timeout = Some(180.0);
let mut client = ModelClientConfig::new("OpenAI", "key", "https://example.invalid/v1")
    .with_transport_options(options);

let mut updated = client.take_transport_options().unwrap_or_default();
updated.stream_idle_timeout = None;
client = client.with_transport_options(updated);
assert!(client.clone().take_transport_options().unwrap().use_shared_llm_http_client);
```

- `take_transport_options()` 成功时移除整个策略对象，包括其中的未知字段。缺省或解析失败时返回 `None` 并保留原配置。只读检查可在副本上取出。
- 共享连接池的作用域为当前进程。指定 `ssl_cert` 后始终使用独立客户端，更换证书后应重新创建客户端。
- OpenAI、InferenceAffinity 和 Custom 的流式调用使用秒为单位的有限正数限制等待首个有效输出和两次有效输出之间的时间。设为 `None` 可关闭对应时限。正文、推理文本、工具名称或参数片段算作有效输出。角色、心跳和用量帧不重置时限。计时排除调用方处理分片的时间。HTTP 首片时限包含建连、重试和等待响应头，请求总超时仍有效。自定义模型收到取消请求后的实际停止行为取决于处理器实现。

### 客户端配置的保留键

`ModelClientConfig.extra_fields` 展平到客户端 JSON 顶层。下列键名中的点是键名的一部分。**升级前请检查已有配置**，同名业务扩展应迁移到自有命名空间。即使没有调用 `with_transport_options`，从 JSON 加载的有效设置也会生效。

| 保留键 | Rust 默认行为 | 启用条件与效果 |
| --- | --- | --- |
| `openjiuwen.transport` | 独立连接池，无额外流式时限 | 使用 `with_transport_options` 写入或直接配置可解析的策略对象。按字段启用共享连接池、首片时限和空闲时限 |
| `openjiuwen.http.preserve_timeout_fraction` | HTTP 总超时按整秒处理 | 布尔值 `true` 保留可用的小数秒超时 |
| `openjiuwen.inference_affinity.omit_null_sampling` | InferenceAffinity 保留显式传入的空采样参数 | 布尔值 `true` 省略值为 `null` 的 `temperature` 和 `top_p`，保留数值 `0` |

原生 Rust 将单独出现在 JSON 顶层的 `stream_first_chunk_timeout` 等字段视为提供方扩展。[Python 绑定](../../py/model/configs.md)会将这些字段转换为传输策略，并按需独立设置两个布尔标记。字符串 `"true"` 不会开启这两个标记。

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
