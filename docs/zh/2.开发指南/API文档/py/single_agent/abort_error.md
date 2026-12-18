# openjiuwen_py.single_agent.AbortError

[模块总览](../single_agent.README.md)

源码：`crates/ffi/py/python/openjiuwen_py/single_agent/callbacks.py`。

## 签名

```python
class AbortError(Exception):
    def __init__(self, reason: str = "", *, cause: BaseException | None = None, details: Any = None) -> None: ...
    reason: str
    cause: BaseException | None
    details: Any
    def to_dict(self) -> dict: ...
```

两条派发路径都识别本包的 `AbortError` 和已加载的 `openjiuwen.core.runner.callback.errors.AbortError`。Python manager 中止链并重抛 `cause`，缺省时重抛原异常。Core manager 停链，返回的 `callback_error` 保留对应异常信息。

**core 驱动路径**：桥接层把 `cause`（或自身）转成 core `BaseError`，并在 `details.python_exception` 里保留类型、消息、traceback 与异常对象 id；Python 侧可用 `openjiuwen_py._rust.take_python_exception(id)` 取回原始异常对象。

字符串形式为 `[110600] callback execution aborted: <reason>`，`reason` 属性保留原文。
