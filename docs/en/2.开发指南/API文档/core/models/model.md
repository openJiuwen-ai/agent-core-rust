# openjiuwen_core::models

[Module overview](../models.README.md)

Facade: `crates/core/src/models.rs`. The former `foundation::llm` surface was merged here; external Rust paths use `openjiuwen_core::models`.

| Group | API |
| --- | --- |
| Messages | `BaseMessage`, `UserMessage`, `AssistantMessage`, `ToolMessage`, `AssistantMessageChunk` |
| Tool calls | `ToolCall` |
| Models | `Model`, `ModelConfig`, `BaseModelInfo` |
| Request configuration | `ModelClientConfig`, `ModelRequestConfig`, `ProviderType` |
| Provider SPI | `BaseModelClient`, `ModelClientFactory`, `get_factory`, `register_factory` |
| Parsers | `BaseOutputParser`, `JsonOutputParser` |
| Prompt | `PromptTemplate` |
| Scope | `model_call_id_context` set/get/clear functions |

Provider implementations are feature-gated: `OpenAIModelClient` requires `models-openai`; custom callback models require `models-custom`; inference-affinity models require `models-inference-affinity`; DashScope multimodal support requires `models-dashscope`.

## Model transport and callbacks

`models-openai` enables `models::model_http` and `OpenAIModelClient::engine_backed`. Implement `ModelHttpEngine` for host HTTP requests and streaming. `register` installs a process-wide provider, and `clear_if_current` removes it only if it is still active. Streams propagate cancellation via `ModelHttpCancellation` and preserve whitespace when decoding chunks.

`OpenAIModelClient::invoke_with_parser` and `stream_with_parser` take a model name, messages, optional tools, an optional request configuration and a `BaseOutputParser`. Unary calls borrow the parser. Streams hold an `Arc<dyn BaseOutputParser>`. Parsed values populate `parser_content` and leave `content` intact. Each stream accumulates nonblank fragments until the parser returns a value, then starts a fresh buffer. A resolved model name keeps metadata-bearing chunks even when the content is an empty string.

`models-custom` exposes `FrameworkModelClient` and callbacks including `ModelInvoke` and `ModelStream`. Use `model_call_id_context::bind_with_sink` to bind a call ID and observer for a request. A duplex host can also implement [session::Model](../duplexagent/duplexagent.md) to supply frames directly.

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

**Parameters**: `client_config` selects the provider, endpoint, and authentication. `request_config` sets request defaults; `None` uses `ModelRequestConfig::default()`. `model` is the model name for this call, `messages` is the ordered message sequence, and `tools` optionally declares tools.

**Returns and errors**: `new` constructs a client and returns `BaseError` on failure. `with_client` injects an existing client. `invoke` returns a complete assistant message or an invocation error. `stream` returns an async chunk stream; errors can occur during iteration. Use `invoke_with_config` / `stream_with_config` for per-call overrides. Network providers require a Tokio runtime, a reachable model service, and credentials supplied through environment variables.

## Model calls

`Model` combines `ModelClientConfig` and `ModelRequestConfig` into a callable client. A normal call returns a complete `AssistantMessage`; streaming returns an async stream of `AssistantMessageChunk`. Implement `BaseModelClient` to add a provider. `ModelClientFactory` declares provider names and creates clients; query a registered factory with `get_factory`.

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

Requests may include Tool schemas and provider-specific parameters. Prefer public constructors/builders on `ModelRequestConfig` instead of relying on provider implementation fields. Parsers process model text; handle parse failures explicitly, since a parser does not retry model calls.

Messages are serde data structures. Preserve role, content, Tool call ids, and metadata when switching providers. `PromptTemplate` fills variables and leaves missing placeholders unchanged; see [PromptTemplate](prompt/template.md). Model configuration and provider invocation failures use `BaseError`.

## Related references

- [BaseMessage / AssistantMessage](message.md): Messages and streaming chunks
- [prompt](prompt.README.md): Prompt templates
