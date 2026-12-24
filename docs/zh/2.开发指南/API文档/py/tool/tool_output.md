# openjiuwen_py.tool.ToolOutput

[模块总览](../tool.README.md)

源码：`crates/ffi/py/python/openjiuwen_py/tool/types.py`。

## 签名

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

**约束**：`success` 在 `__post_init__` 中强制转成 `bool`（调用方用 `output.success is False` 判定）。

**跨 FFI**：core 没有对应结构，跨边界时以 `to_wire()` 的 dict 形态传递；`data` 内的 dataclass / Enum / `model_dump` 对象会被递归规范化。

在 ReAct 中，`after_tool_call` 可读取原始 Python 对象。模型消息按业务结果提取错误提示或正文。流式调用对 `payload.tool_result` 执行 `json.loads` 可得到完整的 `to_wire()` 字典，包括 `success=False` 的业务返回。
