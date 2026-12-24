# openjiuwen_py.single_agent.AgentCallbackManager

[模块总览](../single_agent.README.md)

源码：`crates/ffi/py/python/openjiuwen_py/single_agent/callbacks.py`。

## 签名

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

**`register_rail(rail, agent=None)`**：传入 agent 时调用 `rail.init(agent)`（awaitable 会被 await），并把 `rail.tools` 注册到 `agent.ability_manager.add_tool`（存在时）。openjiuwen 的 manager 只登记钩子、`init` 由 agent 侧负责；本 crate 没有 Python 侧 agent 注册入口，因此在这里一并完成——调用方已自行 `rail.init(agent)` 时不要再传 `agent`。

**`register_callback` / `unregister`**：与 openjiuwen 一致是 `async`，需要 `await`（`await manager.register_callback(...)` 返回 manager 本身，可链式）。

**`execute(event, ctx)`**：按 priority 降序派发（同优先级按注册顺序），返回 ctx。
- 钩子抛 `AbortError` → 停止并 `raise (abort.cause or abort) from abort`；
- 其他异常 → 记录 `openjiuwen_py.rail` logger 后继续。

**`clear(event=None)`**：`None` 清空 rails 与 callbacks；指定事件时**按条目屏蔽**——只屏蔽**当时已注册**条目上的该事件（rail 仍保留给其他事件），之后 `register_rail` / `register_callback` 新注册的钩子不受影响。

**`has_hooks(event)`**：按条目判断，被屏蔽的条目不计入。

**异步钩子内只能调 async 入口**：钩子协程运行在 caller event loop 线程上，那里没有 Tokio 上下文，任何同步 FFI 入口（`ModelContext.*_sync`、`_rust.CoreCallbackManager.execute`、`RustModel.invoke`）都会 `block_on` 卡住整个 loop；若被调入口还要把协程投回同一个 loop（例如同步的 `core.execute`），就是死锁。需要在钩子里等待 Rust 能力时一律用异步入口：`await ctx.context.get_messages()`、`await manager.execute_async(...)`、`await model.invoke(...)`。
