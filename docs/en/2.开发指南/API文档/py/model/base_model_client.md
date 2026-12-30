# openjiuwen_py.model.BaseModelClient

[Module overview](../model.README.md)

Source: `crates/ffi/py/python/openjiuwen_py/model/base.py` (Rust: `crates/ffi/py/src/model_bridge.rs`).

## Signature

```python
class BaseModelClient(abc.ABC):
    __client_name__: str = ""
    __client_type__: str = "llm"

    def __init__(self, model_config=None, model_client_config=None, **kwargs) -> None: ...
    def get_client_name(self) -> str: ...

    @abc.abstractmethod
    async def invoke(
        self,
        messages,
        *,
        tools=None,
        temperature=None,
        top_p=None,
        model=None,
        max_tokens=None,
        stop=None,
        output_parser=None,
        timeout=None,
        **kwargs,
    ) -> AssistantMessage: ...

    async def stream(self, messages, **kwargs) -> AsyncIterator[AssistantMessageChunk]: ...
```

**Auto registration**: once a subclass sets `__client_name__` / `__client_type__`, defining the class registers `llm_<name>` (handler key) and `<name>` (provider alias), and mirrors `llm_<name>` into `openjiuwen_py.common.get_client_registry()` (so `get_client_registry().list_clients()` assertions hold).

On the first call or access to `Model._client`, the factory uses `inspect.signature` to bind two positional arguments, two keyword arguments or no arguments, in that order. If the signature is unavailable, it uses two positional arguments. Each initialization attempt calls the constructor once and passes `None` for a missing `model_config`. Concurrent callers wait for the same initialization and share the resulting instance. Failed initialization can be retried. Recursive access to the same model's `_client` on the initializing thread raises `RuntimeError`.

**Cancellation**: `submit` registers the in-flight `call_id` in an abort-handle table; `cancel(call_id)` aborts the background task and returns `CancelOutcome::Accepted` (or `NotFound`), which cancels the in-flight Python future through `CancelOnDrop`. Registration and `spawn` happen **under the same lock** (lock first, then `spawn` + `insert`), so the in-task `InFlightGuard::drop` is guaranteed to run after `insert` and a very fast task can no longer leave its `call_id` stranded in the table. When a caller breaks out of `Model.stream(...)`, the wrapper's `finally` closes the underlying stream (`close()` never blocks the calling thread, see the cancellation semantics of `Model.stream`), triggering core `CallGuard::drop` → `cancel`, so the background task stops pulling.

**Handler isolation**: the handler is registered **transiently under the Model's own `client_id`** (`Model::new` synchronously builds the `FunctionModelClient`, which holds `Arc<dyn CustomModelHandler>` directly, and an RAII guard then unregisters it from the core global table). Several Models of the same provider therefore get independent instances without overwriting each other and without an unregister-then-register race window; a duplicated explicit `client_id` falls back to a temporary unique slot key. Class registrations are instantiated with `(model_config, model_client_config)` (falling back to a no-arg constructor on signature mismatch); instance registrations are reused as-is.

Custom `invoke` and `stream` methods run in an isolated copy of the caller's `contextvars.Context`. The generator reuses this context across chunks in a single call. Non-streaming results retain the JSON structure of `content`, `metadata` and `parser_content`. Streaming chunk content remains text. Core drops `logprobs` when merging chunks.

**Default `stream`**: yields the `invoke` result as a single chunk; override for real streaming.

## Registration helpers

```python
from openjiuwen_py.model import (
    register_model_client,   # (name, client, aliases=None) -> key
    unregister_model_client, # (name) -> bool
    clear_model_clients,     # () -> int (pytest isolation)
    list_model_clients,      # () -> list[str]
    resolve_model_client,    # (provider) -> key | None
)
```

Registering the same name replaces its entry. The latest registration owns a shared alias. An alias that conflicts with another primary name raises `ValueError`. Use `unregister_model_client(name)` with a primary name or current alias. The `clear_model_clients()` function returns the number of primary names removed. Both operations preserve existing models and HTTP clients.

Both `invoke` and `stream` forward the merged `seed`, `user` and provider options. Extra fields cannot replace `messages`, `model`, `tools`, `timeout` or `output_parser`.

## Example

```python
class MockModelClient(BaseModelClient):
    __client_name__ = "mock"
    __client_type__ = "llm"

    async def invoke(self, messages, **kwargs) -> AssistantMessage:
        return AssistantMessage(content="mock reply")

model = Model(
    model_client_config=ModelClientConfig(client_provider="mock", api_key="mock", api_base="mock"),
    model_config=ModelRequestConfig(model_name="mock"),
)
```
