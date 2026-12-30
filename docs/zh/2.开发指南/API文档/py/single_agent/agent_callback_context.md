# openjiuwen_py.single_agent.AgentCallbackContext

[模块总览](../single_agent.README.md)

源码：`crates/ffi/py/python/openjiuwen_py/single_agent/callbacks.py`。

## 签名

```python
class AgentCallbackContext:
    def __init__(
        self,
        agent=None,
        event=None,
        inputs=None,
        config=None,
        session=None,
        context=None,
        extra: dict | None = None,
        exception: BaseException | None = None,
        retry_attempt: int = 0,
        retry_history: list | None = None,
        invoke_start_time: float = 0.0,
        manager=None,
    ) -> None: ...

    async def fire(self, event) -> None: ...
    def request_retry(self, delay_seconds: float = 0.0) -> None: ...
    def consume_retry_request(self) -> dict | None: ...
    def request_force_finish(self, result: dict) -> None: ...
    def consume_force_finish(self) -> dict | None: ...
    @property
    def has_force_finish_request(self) -> bool: ...
    def bind_steering_queue(self, queue) -> None: ...
    def push_steering(self, msg: str) -> None: ...
    def drain_steering(self, limit: int | None = None) -> list[str]: ...
    def has_pending_steering(self) -> bool: ...
    @property
    def steering_queue(self): ...
    def lifecycle(self, before, after): ...   # async context manager
```

**属性**：`agent` / `event` / `inputs` / `config` / `session` / `context` / `extra` / `exception` / `retry_attempt` / `retry_history` / `invoke_start_time`。

装饰器为每次失败写入一条 `RetryRecord`。用 `attempt_index`、`exception_type`、`exception_message` 和 `timestamp` 查看尝试序号、异常及单调时钟时间。旧字段 `attempt`、`delay_seconds`、`exception` 和 `reason` 仍可读取。

**`inputs`**：事件载荷对象（`InvokeInputs` / `ModelCallInputs` / `ToolCallInputs`），rail 可原地改 `tool_result` / `messages` / `response`。

**`fire(event)`**：通过 `manager`（构造参数）或 `agent.agent_callback_manager` 派发；两者都没有时是 no-op。

**`lifecycle(before, after)`**：`before` → body → `after`（body 抛错时 `after` 仍触发；`before` 抛错时 body 与 `after` 都不执行）。
