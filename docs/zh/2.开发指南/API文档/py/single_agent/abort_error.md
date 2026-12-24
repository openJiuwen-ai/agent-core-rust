# openjiuwen_py.single_agent.AbortError

[模块总览](../single_agent.README.md)

源码：`crates/ffi/py/python/openjiuwen_py/single_agent/callbacks.py`。

## 签名

```python
class AbortError(BaseError):
    def __init__(self, reason: str = "", *, cause: BaseException | None = None, details: Any = None, is_error: bool = True) -> None: ...
    reason: str
    cause: BaseException | None
    details: Any
    is_error: bool
    code: int
    def to_dict(self) -> dict: ...
    def to_json(self) -> str: ...
```

两条派发路径都识别本包的 `AbortError` 和已加载的 `openjiuwen.core.runner.callback.errors.AbortError`。Python manager 中止链并重抛 `cause`，缺省时重抛原异常。Core manager 停链，返回的 `callback_error` 保留对应异常信息。

**core 驱动路径**：桥接层把 `cause`（或自身）转成 core `BaseError`，并在 `details.python_exception` 里保留类型、消息、traceback 与异常对象 id；Python 侧可用 `openjiuwen_py._rust.take_python_exception(id)` 取回原始异常对象。

字符串形式为 `[110600] callback execution aborted: <reason>`，`reason` 属性保留原文。

`is_error=False` 表示预期的流程中断，仍会停止回调派发。状态码为 `110600`，状态名为 `CALLBACK_EXECUTION_ABORTED`。`to_dict()` 和 `to_json()` 包含 `code`、`status`、`message`、`raw_message`、`params` 和 `details`。原始原因在 `params["reason"]`，异常对象保留在 `cause` 上。本包与原生 SDK 的同名异常是独立的 Python 类型。
