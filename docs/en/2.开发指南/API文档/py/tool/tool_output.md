# openjiuwen_py.tool.ToolOutput

[Module overview](../tool.README.md)

Source: `crates/ffi/py/python/openjiuwen_py/tool/types.py`.

## Signature

```python
@dataclasses.dataclass
class ToolOutput:
    success: bool
    data: Any = None
    error: str | None = None
    extracted_content: str | None = None
    include_extracted_content_only_once: bool = False
    long_term_memory: str | None = None

    def to_wire(self) -> dict: ...
    @classmethod
    def from_wire(cls, data) -> ToolOutput: ...
    def model_dump(self) -> dict: ...
```

**Constraint**: `success` is coerced to `bool` in `__post_init__` (callers test `output.success is False`).

**Across the FFI**: core has no counterpart, so values cross as the `to_wire()` dict; dataclasses / Enums / `model_dump` objects inside `data` are normalised recursively.

In ReAct, `after_tool_call` receives the original Python object. The model message uses the error text or content from the result. Decoding `payload.tool_result` with `json.loads` yields the entire `to_wire()` dictionary, including business results with `success=False`.
