# openjiuwen_py.tool.Tool

[模块总览](../tool.README.md)

源码：`crates/ffi/py/python/openjiuwen_py/tool/base.py`。

## 签名

```python
class Tool(abc.ABC):
    def __init__(self, card: ToolCard) -> None: ...
    @property
    def card(self) -> ToolCard: ...
    def is_parallel_safe(self) -> bool: ...
    def get_call_timeout(self, inputs, *, default_timeout: float) -> float: ...
    def render_for_llm(self, output: Any) -> str: ...

    @abc.abstractmethod
    async def invoke(self, inputs: dict, **kwargs) -> Any: ...
    @abc.abstractmethod
    def stream(self, inputs: dict, **kwargs) -> AsyncIterator[Any]: ...
```

`render_for_llm` 负责生成模型文本。`ToolOutput` 成功时优先使用 `data["content"]`，失败时优先使用 `error`。子类可覆写。

`AbilityManager.execute`、`ReActAgent.invoke` 和 `ReActAgent.stream` 每次尝试都用前置回调改写后的实参调用自定义 `get_call_timeout`。普通工具显式指定的 `call_timeout` 是上限，`task_tool` 和 `subagent_wait` 可以延长该预算。显式 `None` 时所有工具均受框架兜底时限约束。

**参数**：`card` 是 `ToolCard`（也接受 dict / wire 文档，内部用 `ToolCard.from_wire` 归一）。子类必须实现 `invoke` 与 `stream`；`stream` 必须是 async generator。

**返回**：`invoke` 通常返回 `ToolOutput`；经 core 调用时按 `to_wire()` 转成 JSON。

**默认行为与错误**：`is_parallel_safe()` 读取 `card.parallel_safe`（默认 `True`）。`invoke` 抛出的异常经桥接转成 core `BaseError`，并保留原始 Python 异常对象（可经 `openjiuwen_py._rust.take_python_exception(id)` 取回）。

经 `AbilityManager.execute`、`ReActAgent.invoke` 或 `ReActAgent.stream` 调用时，若 `Tool.invoke` 的签名接受 `session` 关键字，绑定层会传入当前会话。`LocalFunction` 只将经过校验的业务参数传给底层函数。

## 示例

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

**流式语义**：Python 直接调用 `tool.stream(...)` 是真流；经 core `Tool::invoke_as_stream` 时分片被收集成 `Vec<Result<Value, BaseError>>`。

通过 `ResourceMgr.get_tool(...).invoke(...)` 同步调用异步工具时，Core 超时会请求取消专用事件循环里的 Python 协程。取消在协程让出控制权时生效，不能强制终止阻塞操作或撤销已发生的副作用。
