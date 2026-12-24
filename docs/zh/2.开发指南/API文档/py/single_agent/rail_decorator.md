# openjiuwen_py.single_agent.rail

[模块总览](../single_agent.README.md)

源码：`crates/ffi/py/python/openjiuwen_py/single_agent/callbacks.py`。

## 签名

```python
def rail(before=None, after=None, on_exception=None, *, max_retries=100): ...
```

`rail` 是 `openjiuwen_py.single_agent` 下的**装饰器函数**（不是子模块），用于给 async 方法挂事件钩子。

**语义**：

1. `before` 钩子先执行；抛 `AbortError` → 挂 `ctx.exception = cause`，依次触发 `on_exception` 与 `after`，随后重抛 `cause`（body 不执行）；
2. `before` 之后若 `ctx.has_force_finish_request` → 跳过 body，**消费** `ff = ctx.consume_force_finish()`，在 `finally` 触发 `after` 后直接返回 `ff.result`；
3. 方法抛出普通异常时，装饰器记录 `ctx.exception`，触发 `on_exception`，然后根据重试请求决定是否再次调用。模型重试时每次都执行 `after_model_call`，工具重试只在最后一次执行 `after_tool_call`。调用方可用 `_rail_max_attempts` 指定正整数尝试上限，包含首次调用。
4. body 正常返回 → 在 `finally` 中触发 `after`；
5. `asyncio.CancelledError` / `KeyboardInterrupt` 等 `BaseException` **不进入** `on_exception` 且**跳过** `after`，直接透传；
6. 装饰后函数暴露 `wrapper.rail_events` 元数据（供 rail 注册检测）。

钩子通过 `ctx.fire(event)`（或 `ctx.agent.agent_callback_manager`）派发，因此遵循 manager 的优先级与错误语义。

工具异常钩子可使用 `ctx.request_retry()` 请求重试。后续钩子可用 `ctx.consume_retry_request()` 撤销该请求。工具被拒绝、请求提前结束、结果转换失败或 Runner 完成事件失败时，装饰器不会再次调用工具。结果转换失败会跳过异常钩子，收尾钩子仍可读取原始结果。

**与 openjiuwen 0.1.23 的剩余差异**：

| 行为 | openjiuwen | 本实现 |
| --- | --- | --- |
| 重试上限 | 默认无上限，可按调用设置 | 默认 `max_retries=100` 防御上限，触顶重抛最后一次异常 |

## 示例

```python
from openjiuwen_py.single_agent import AgentCallbackEvent, rail

class Body:
    @rail(
        before=AgentCallbackEvent.BEFORE_TOOL_CALL,
        after=AgentCallbackEvent.AFTER_TOOL_CALL,
        on_exception=AgentCallbackEvent.ON_TOOL_EXCEPTION,
    )
    async def run(self, ctx):
        return "moved"
```
