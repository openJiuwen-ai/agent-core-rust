# openjiuwen_py.tool.LocalFunction

[Module overview](../tool.README.md)

Source: `crates/ffi/py/python/openjiuwen_py/tool/base.py`.

## Signature

```python
class LocalFunction(Tool):
    def __init__(self, card: ToolCard, func: Callable[..., Any], render: Callable | None = None) -> None: ...
    async def invoke(self, inputs: dict | None = None, **kwargs) -> Any: ...
    async def stream(self, inputs: dict | None = None, **kwargs) -> AsyncIterator[Any]: ...
```

**Calling convention** (matches openjiuwen): `invoke` calls `func(**inputs)`, unpacking by signature. `func` may be sync or async; awaitable results are awaited.

## Input validation

Direct calls, `AbilityManager.execute` and the agent's `invoke` and `stream` share validation. Validation failures prevent entry into the function body.

- The default `input_params={}` accepts no arguments. Declare parameters in `properties`. Set `additionalProperties=True` to allow extra keywords. The function signature must still accept them.
- A numeric field accepts `"200"` as integer `200` and rejects `"abc"`, booleans and non-finite numbers. String fields reject numbers. An optional argument can default to `None`. Explicit `null` must match the declared type. Setting `skip_none_value=True` removes top-level `None` inputs first.
- Supported JSON Schema constraints include types, required fields, defaults, extra properties, enums, constants, numeric ranges, string lengths and patterns, array lengths and item validation. For omitted optional fields without a schema default, the function signature determines the default.
- `enum` and `const` apply after type conversion and default insertion. Object and array comparisons recursively distinguish booleans from numbers. For example, `[true]` fails the constraint `"const": [1]`.
- Direct calls raise `openjiuwen_py.tool.ValidationError` with code `189001` for validation failures or `189002` for undeclared fields detected during formatting. Signature binding raises `TypeError`. Managed calls report these errors to tool exception hooks with `openjiuwen.tool_dispatched` set to `False`.

Managed calls run synchronous functions in a thread pool. A timeout ends the wait. A function already running in a worker thread may continue executing.

`render(output)` controls the text sent to the model. Callers and hooks retain the original output. If rendering fails, the default renderer runs without repeating the tool call.

**`stream`**: yields the `invoke` result as a single chunk.

## Example

```python
from openjiuwen_py.tool import LocalFunction, ToolCard

def run_code(code: str) -> dict:
    return {"code": code}

schema = {"type": "object", "properties": {"code": {"type": "string"}}, "required": ["code"]}
tool = LocalFunction(card=ToolCard(name="run_python", input_params=schema), func=run_code)
await tool.invoke({"code": "print(1)"})   # -> {"code": "print(1)"}
```

**Difference from the legacy class**: `openjiuwen_py.runner.LegacyTool(card, func)` still uses a single-argument handler (`func(inputs)`); use `LocalFunction` for `**inputs` semantics.
