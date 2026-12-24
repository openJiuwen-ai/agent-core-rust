# openjiuwen_py.single_agent.AgentCallbackContext

[Module overview](../single_agent.README.md)

Source: `crates/ffi/py/python/openjiuwen_py/single_agent/callbacks.py`.

## Signature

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

**Attributes**: `agent` / `event` / `inputs` / `config` / `session` / `context` / `extra` / `exception` / `retry_attempt` / `retry_history` / `invoke_start_time`.

The decorator appends a `RetryRecord` for each failed attempt. Read `attempt_index`, `exception_type`, `exception_message` and the monotonic `timestamp`. The prior `attempt`, `delay_seconds`, `exception` and `reason` fields remain available.

**`inputs`**: the event payload object (`InvokeInputs` / `ModelCallInputs` / `ToolCallInputs`); rails may mutate `tool_result` / `messages` / `response` in place.

**`fire(event)`**: dispatches through `manager` (constructor argument) or `agent.agent_callback_manager`; a no-op when neither exists.

**`lifecycle(before, after)`**: `before` → body → `after` (the body raising still triggers `after`; `before` raising skips both body and `after`).
