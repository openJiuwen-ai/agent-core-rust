# openjiuwen_py.model.Model

[Module overview](../model.README.md)

Source: `crates/ffi/py/python/openjiuwen_py/model/base.py` (Rust: `crates/ffi/py/src/model.rs`).

## Signature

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

`supports_reference_streaming()` checks whether the client can report stream observations during `invoke`. A Python client that declares this capability receives the original `ReferenceStreamContract` with its synchronous `observer`. Unsupported clients raise `BaseError`.

`stream_events=True` is forwarded only to Python clients declaring `supports_stream_events()`. Inspect the chunk’s `stream_events` tuple, call `carries_only_stream_events()` for event-only frames, and use `carries_output_token()` to detect output. Built-in Rust clients ignore this option.

**Parameters**: `model_client_config` / `model_config` accept config objects, dicts or JSON text (dicts / JSON are normalised through `ModelClientConfig.from_wire` / `ModelRequestConfig.from_wire` first: `client_id` is filled, `custom_headers` maps to the core `headers`, and `use_shared_llm_http_client` / `stream_first_chunk_timeout` / `stream_idle_timeout` are passed into core); unknown keyword arguments raise `TypeError` (openjiuwen parity); `messages` accepts a `str`, a list of message objects or a list of dicts; `tools` accepts tool objects / `ToolCard` / dicts.

Client configuration objects can supply `to_wire()` to control serialization. For objects that only expose `model_dump()`, the binding normalizes the returned dictionary and generates an ID when `client_id` is `None`.

`Model`, `Model.from_config`, `init_model` and `create_model_client` treat an empty or whitespace-only request configuration as omitted. Nonblank text must be valid JSON.

**Override semantics**: `temperature` / `top_p` / `max_tokens` / `stop` / `model` override the build-time config only when **explicitly passed** (core `merge_request_config` always adopts the override's `temperature` / `top_p`, so the binding clones `Model::request_config()` and overwrites key by key); remaining `**kwargs` are flattened into the wire document.

`invoke` returns an `AssistantMessage`. The `stream` iterator yields `AssistantMessageChunk` values. `ReActAgent.set_llm` preserves subclass and instance overrides of `invoke` and `stream`.

**Errors**: an expired `timeout` (seconds) raises a core `BaseError` (`model invoke timed out ...`); client exceptions keep the original Python exception.

Each model stream retains its own Python exception until the error is read or the stream closes. Concurrent streams cannot evict each other’s errors.

**Stream interruption**: breaking out early / `aclose()` closes the underlying core stream, which triggers core `CallGuard::drop` → `CustomModelHandler::cancel(call_id)`; the binding aborts the background task and cancels the in-flight Python future (long / infinite streams no longer leak tasks).

Cancelling the task awaiting `invoke` or a stream chunk raises `CancelledError` and requests cancellation of both the Tokio task and the pending custom client coroutine. Cancellation is cooperative and cannot undo completed effects.

**`stream(timeout=...)`**: a total budget in seconds for the whole stream. Each pull is wrapped in `asyncio.wait_for` with the remaining budget; on expiry the core stream is closed and `asyncio.TimeoutError` is raised. `None` means no budget.

**Legacy entry points**: `init_model(json, json)` / `create_model_client(json, json)` still return the **synchronous** `RustModel` (`invoke(model_name, messages_json)`) with the same `from_wire` normalisation; use `Model(...)` explicitly for the openjiuwen-shaped async facade.

**`_client` property**: exposes the exact client handle used by core dispatch (the registered `BaseModelClient` instance for custom clients, or the underlying handle for built-in clients) so monkeypatching and inspection share the live instance.

`invoke` accepts a synchronous or asynchronous `output_parser` callable or an object with `parse(content)`. The parser receives text. Structured content is encoded as JSON text for the parser. The result goes to `AssistantMessage.parser_content`, leaving `content` unchanged. An invalid parser raises `TypeError` before sending the request. `stream` does not run the parser.

## Example

```python
from openjiuwen_py.model import Model, ModelClientConfig, ModelRequestConfig

model = Model(
    model_client_config=ModelClientConfig(client_provider="OpenAI", api_key="...", api_base="..."),
    model_config=ModelRequestConfig(model_name="gpt-4o", temperature=0.2),
)
message = await model.invoke("hello", max_tokens=256)
async for chunk in model.stream("hello"):
    print(chunk.content)
```
