# openjiuwen_py.model.Model

[模块总览](../model.README.md)

源码：`crates/ffi/py/python/openjiuwen_py/model/base.py`（Rust：`crates/ffi/py/src/model.rs`）。

## 签名

```python
class Model:
    def __init__(self, model_client_config=None, model_config=None, *, client_config=None, **kwargs) -> None: ...
    @classmethod
    def from_config(cls, client_config_json: str, model_config_json: str | None = None) -> Model: ...

    async def invoke(
        self,
        messages,
        *,
        tools=None,
        temperature=None,
        top_p=None,
        max_tokens=None,
        stop=None,
        model=None,
        output_parser=None,
        timeout=None,
        reference_stream_contract=None,
        **kwargs,
    ) -> AssistantMessage: ...

    async def stream(self, messages, *, stream_events=False, **kwargs) -> AsyncIterator[AssistantMessageChunk]: ...
```

`supports_reference_streaming()` 查询客户端是否支持在 `invoke` 期间观察流式传输。只有显式声明支持的 Python 客户端会收到 `ReferenceStreamContract` 原始对象。其 `observer` 为同步回调。客户端不支持此能力时抛出 `BaseError`。

`stream_events=True` 仅传递给声明 `supports_stream_events()` 的 Python 客户端。调用方可读取分片的 `stream_events` 元组，用 `carries_only_stream_events()` 判断是否仅含结构化事件，用 `carries_output_token()` 判断是否包含有效输出。内置 Rust 客户端忽略该选项。

**参数**：`model_client_config` / `model_config` 接受配置对象、dict 或 JSON 文本（dict / JSON 先过 `ModelClientConfig.from_wire` / `ModelRequestConfig.from_wire` 归一：补 `client_id`、`custom_headers` → core 的 `headers`，`use_shared_llm_http_client` / `stream_first_chunk_timeout` / `stream_idle_timeout` 同步透传进 core）；未知关键字参数抛 `TypeError`；`messages` 接受 `str`、消息对象列表或 dict 列表；`tools` 接受工具对象 / `ToolCard` / dict。

客户端配置对象若提供可调用的 `to_wire()`，优先使用该方法。只有 `model_dump()` 的对象按其返回的字典归一，`client_id=None` 时自动补齐 ID。

`Model`、`Model.from_config`、`init_model` 和 `create_model_client` 都将空串或纯空白的请求配置视为省略。非空文本必须是合法 JSON。

**override 语义**：`temperature` / `top_p` / `max_tokens` / `stop` / `model` 只有**显式传入**时才会覆盖 build-time 配置（core `merge_request_config` 会无条件采用 override 的 `temperature` / `top_p`，因此绑定层从 `Model::request_config()` 克隆后逐键覆写）；其余 `**kwargs` 拍平进 wire 顶层。

`invoke` 返回 `AssistantMessage`，`stream` 逐片返回 `AssistantMessageChunk`。将模型交给 `ReActAgent.set_llm` 时，子类或实例覆写的 `invoke` 和 `stream` 仍会被调用。

**错误**：`timeout`（秒）到期抛 core `BaseError`（`model invoke timed out ...`）；客户端异常保留原始 Python 异常。

每条独立的模型流保留自己的 Python 异常。并发流互不淘汰异常，读取错误或关闭流后释放对应引用。

**流中断**：提前 `break` / `aclose()` 会关闭底层 core 流，触发 core `CallGuard::drop` → `CustomModelHandler::cancel(call_id)`，绑定层据此 abort 后台任务并取消在途 Python future（长流 / 无限流不会泄漏任务）。

取消等待 `invoke` 或下一分片的任务时，Python 抛出 `CancelledError` 并通知 Tokio 取消请求。自定义客户端的在途协程收到取消请求。取消依赖协程配合，无法撤销已经发生的副作用。

**`stream(timeout=...)`**：整条流的**总预算**（秒）；每片取用按剩余预算 `asyncio.wait_for`，超出即关闭 core 流并抛 `asyncio.TimeoutError`，`None` 表示不设预算。

**旧入口**：`init_model(json, json)` / `create_model_client(json, json)` 仍返回**同步**的 `RustModel`（`invoke(model_name, messages_json)`），配置同样过 `from_wire` 归一；要 openjiuwen 语义的异步门面请显式用 `Model(...)`。

**`_client` 属性**：暴露与底层 core 实际派发同实例的客户端句柄（对自定义客户端返回注册的 `BaseModelClient` 实例，对内置客户端返回底层句柄），保证 `monkeypatch` / 调试与真实调用共享实例。

`invoke` 的 `output_parser` 支持同步或异步可调用对象，也可提供 `parse(content)` 方法。解析器接收文本，结构化内容会先编码为 JSON 文本。解析结果写入 `AssistantMessage.parser_content`，原始 `content` 保持不变。无效解析器会在请求发送前抛出 `TypeError`。`stream` 不执行此解析。

## 示例

```python
from openjiuwen_py.model import Model, ModelClientConfig, ModelRequestConfig

model = Model(
    model_client_config=ModelClientConfig(client_provider="OpenAI", api_key="...", api_base="..."),
    model_config=ModelRequestConfig(model_name="gpt-4o", temperature=0.2),
)
message = await model.invoke("你好", max_tokens=256)
async for chunk in model.stream("你好"):
    print(chunk.content)
```
