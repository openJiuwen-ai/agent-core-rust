# openjiuwen_py.single_agent.AgentCallbackManager

[Module overview](../single_agent.README.md)

Source: `crates/ffi/py/python/openjiuwen_py/single_agent/callbacks.py`.

## Signature

```python
class AgentCallbackManager:
    def __init__(self, agent_id: str, event_namespace: str | None = None) -> None: ...

    async def register_rail(self, rail, agent=None) -> AgentCallbackManager: ...
    async def unregister_rail(self, rail, agent=None) -> None: ...
    async def register_callback(self, event, callback, priority: int = 100) -> AgentCallbackManager: ...
    async def unregister(self, event, callback) -> None: ...
    async def clear(self, event: AgentCallbackEvent | None = None) -> None: ...
    def has_hooks(self, event) -> bool: ...
    async def execute(self, event, ctx): ...
```

**`register_rail(rail, agent=None)`**: with an agent it calls `rail.init(agent)` (awaitables are awaited) and registers `rail.tools` through `agent.ability_manager.add_tool` when available. openjiuwen's manager only stores hooks and leaves `init` to the agent; this crate has no Python-side agent registration entry, so it is done here — do not pass `agent` if the caller already ran `rail.init(agent)`.

**`register_callback` / `unregister`**: `async` like openjiuwen, so they must be awaited (`await manager.register_callback(...)` returns the manager itself for chaining).

**`execute(event, ctx)`**: dispatches by descending priority (registration order breaks ties) and returns ctx.
- A hook raising `AbortError` stops the chain with `raise (abort.cause or abort) from abort`;
- any other exception is logged to the `openjiuwen_py.rail` logger and the chain continues.

**`clear(event=None)`**: `None` clears rails and callbacks; a specific event is **masked per entry** — only the entries registered at that moment are masked for that event (rails stay registered for other events), and hooks registered afterwards by `register_rail` / `register_callback` are unaffected.

**`has_hooks(event)`**: evaluated per entry; masked entries do not count.

**Inside async hooks only use async entry points**: hook coroutines run on the caller event-loop thread, where no Tokio context exists, so any synchronous FFI entry (`ModelContext.*_sync`, `_rust.CoreCallbackManager.execute`, `RustModel.invoke`) blocks the whole loop with `block_on`; if the callee also dispatches coroutines back to the same loop (e.g. the synchronous `core.execute`), it deadlocks. Await the async entries instead: `await ctx.context.get_messages()`, `await manager.execute_async(...)`, `await model.invoke(...)`.
