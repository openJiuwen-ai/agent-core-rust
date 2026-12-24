# openjiuwen_py.tool.ToolCard

[Module overview](../tool.README.md)

Source: `crates/ffi/py/python/openjiuwen_py/tool/base.py`.

## Signature

```python
class ToolCard:
    def __init__(
        self,
        id: str | None = None,
        name: str = "",
        description: str = "",
        input_params: Any = None,
        properties: dict | None = None,
        *,
        exposure: ToolExposure | str = ToolExposure.DIRECT,
        parallel_safe: bool | None = None,
        stateless: bool = False,
        idempotent: bool = False,
        call_timeout: float | None = ...,
        timeout_ms: int | None = None,
    ) -> None: ...

    def to_wire(self) -> dict: ...
    @classmethod
    def from_wire(cls, data) -> ToolCard: ...
    def model_dump(self) -> dict: ...
    def tool_info(self) -> ToolInfo: ...
```

**Defaults**: `id` defaults to a 32-char hyphen-free hex id; `input_params` and `properties` default to `{}`.

`call_timeout` accepts a positive finite number of seconds and defaults to 300. An explicit `None` uses the framework fallback of 3600 seconds. Omitting it preserves the older `timeout_ms` or `properties.resilience.timeout_s` settings. An explicit positive value may exceed the fallback. The bridge rounds up to milliseconds.

Omitting `parallel_safe` or passing `None` preserves `properties["parallel_safe"]`, which defaults to `True` when absent. An explicit top-level value takes precedence. Python tool cards interpret `"false"`, `"off"` and `"0"` as `False` and reject unknown values with `ValueError`. Use booleans in raw dictionaries passed directly to the Rust bridge.

`to_wire()` sends the input schema under both `input_params` for Rust tool cards and `parameters` for model tool descriptions. Python keeps `parallel_safe` at the top level. The bridge converts it into a Core scheduling option. `exposure`, `stateless` and `idempotent` stay on the Python object. `ToolInfo` supports both attribute and dictionary reads.

**`tool_info()`**: OpenAI `tools` entry shape (`type` / `name` / `description` / `parameters`); an empty `name` falls back to `id`.

The `exposure` field retains its `ToolExposure` enum identity and compares directly with `"direct"` or `"deferred"`. For [LocalFunction](local_function.md), the default empty schema permits only calls without arguments.

## Parallel execution and file paths

When `properties["resource_key"]` is a nonblank string, calls sharing that key in the same batch run in call order. Without an explicit key, `read_file`, `write_file` and `edit_file` use their string argument `file_path`. The scheduler trims whitespace, expands `~`, converts the path to a normalized absolute path and applies the platform's case normalization. For example, `dir/../a` and `a` share a resource. This comparison leaves symbolic links unresolved.

`AbilityManager.execute`, `ReActAgent.invoke` and `ReActAgent.stream` check resources when grouping calls. If a pre-call hook changes the name or arguments, the scheduler checks the final target again before dispatch. The tool receives the path as supplied.
