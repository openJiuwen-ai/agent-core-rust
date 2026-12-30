# openjiuwen_py.single_agent.rail

[Module overview](../single_agent.README.md)

Source: `crates/ffi/py/python/openjiuwen_py/single_agent/callbacks.py`.

## Signature

```python
def rail(before=None, after=None, on_exception=None, *, max_retries=100): ...
```

`rail` is a **decorator function** under `openjiuwen_py.single_agent` (not a submodule) that attaches event hooks to an async method.

**Semantics**:

1. `before` hooks run first; an `AbortError` sets `ctx.exception = cause`, fires `on_exception` and `after` in order, and re-raises `cause` (the body does not run);
2. if `ctx.has_force_finish_request` after `before`, the body is skipped, `ff = ctx.consume_force_finish()` is consumed, `after` fires in `finally`, and `ff.result` is returned directly;
3. On an ordinary exception the decorator stores `ctx.exception`, runs `on_exception` and checks for a retry. A model retry still fires `after_model_call` on every attempt. A tool retry fires `after_tool_call` only on the final attempt. Pass a positive integer as `_rail_max_attempts` to bound all attempts, including the first.
4. when the body returns normally, `after` fires in the `finally` block;
5. `BaseException` such as `asyncio.CancelledError` / `KeyboardInterrupt` **never** reaches `on_exception` and **skips** `after`, propagating directly;
6. the decorated wrapper exposes `wrapper.rail_events` metadata for rail registration checks.

Hooks are dispatched through `ctx.fire(event)` (or `ctx.agent.agent_callback_manager`), so the manager's priority and error semantics apply.

Tool exception hooks can request a retry with `ctx.request_retry()`. A later hook may withdraw it with `ctx.consume_retry_request()`. The decorator skips retries after rejection, a stop request, a result conversion failure or a failed Runner completion event. If result conversion fails, the exception hook is skipped and the final hook still receives the raw result.

**Remaining differences from openjiuwen 0.1.23**:

| Behaviour | openjiuwen | this binding |
| --- | --- | --- |
| retry cap | unbounded unless set per call | default `max_retries=100` guard; hitting it re-raises the last exception |

## Example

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
