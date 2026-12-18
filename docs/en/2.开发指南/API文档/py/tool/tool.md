# openjiuwen_py.tool.Tool

[Module overview](../tool.README.md)

Source: `crates/ffi/py/python/openjiuwen_py/tool/base.py`.

## Signature

```python
class Tool(abc.ABC):
    def __init__(self, card: ToolCard) -> None: ...
    @property
    def card(self) -> ToolCard: ...
    def is_parallel_safe(self) -> bool: ...

    @abc.abstractmethod
    async def invoke(self, inputs: dict, **kwargs) -> Any: ...
    @abc.abstractmethod
    def stream(self, inputs: dict, **kwargs) -> AsyncIterator[Any]: ...
```

**Parameters**: `card` is a `ToolCard` (dicts / wire documents are normalised through `ToolCard.from_wire`). Subclasses must implement both `invoke` and `stream`; `stream` must be an async generator.

**Returns**: `invoke` usually returns a `ToolOutput`; when invoked through core it is converted with `to_wire()`.

**Defaults and errors**: `is_parallel_safe()` reads `card.parallel_safe` (default `True`). Exceptions raised by `invoke` become core `BaseError` values that keep the original Python exception (retrievable via `openjiuwen_py._rust.take_python_exception(id)`).

When called through `AbilityManager.execute`, `ReActAgent.invoke` or `ReActAgent.stream`, a `Tool.invoke` method that accepts a `session` keyword receives the current session. `LocalFunction` passes only validated business arguments to the wrapped function.

## Example

```python
from openjiuwen_py.tool import Tool, ToolCard, ToolOutput

class EchoTool(Tool):
    def __init__(self) -> None:
        super().__init__(ToolCard(name="echo", description="echo inputs back"))

    async def invoke(self, inputs: dict, **kwargs) -> ToolOutput:
        return ToolOutput(success=True, data={"echo": inputs})

    async def stream(self, inputs: dict, **kwargs):
        yield await self.invoke(inputs, **kwargs)
```

**Streaming semantics**: calling `tool.stream(...)` directly from Python is a real stream; going through core `Tool::invoke_as_stream` collects the chunks into `Vec<Result<Value, BaseError>>`.

When `ResourceMgr.get_tool(...).invoke(...)` calls an asynchronous tool synchronously, a core timeout requests cancellation on the dedicated Python loop. Cancellation takes effect when the coroutine yields control. It cannot interrupt blocking operations or undo completed effects.
