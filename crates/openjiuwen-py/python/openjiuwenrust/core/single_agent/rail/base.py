"""openjiuwenrust.core.single_agent.rail.base — AgentRail ABC shell (block 3).

jiuwen_sa subclasses AgentRail:
  - ToolTrackingRail: before_tool_call/after_tool_call emit tool_call/tool_result
    chunks into the session stream.
  - TokenTrackingRail: after_model_call accumulates token usage.

Block-3 MVP: the Rust core already emits tool_call/tool_result via the chunk
path and llm_usage per LLM call, so the Rails' functions are already covered.
`agent.register_rail(rail)` accepts the registration (no-op) so jiuwen_sa's
`await agent.register_rail(...)` doesn't crash. The Python hooks are NOT
invoked from the Rust ReAct loop yet (future work).

The ABC shape mirrors `openjiuwen.core.single_agent.rail.base.AgentRail`
(8 async hooks + `priority` classattr) so jiuwen_sa's subclasses override
the same method signatures.
"""
from abc import ABC

__all__ = ["AgentRail"]


class AgentRail(ABC):
    """Base class for agent rails (lifecycle hooks).

    Override any of the 8 async hooks to activate. `priority` controls
    execution order (higher runs first) when multiple rails are registered.
    """

    priority: int = 50

    def init(self, agent):
        pass

    def uninit(self, agent):
        pass

    # -- 8 hook methods (all default to no-op; override to activate) --

    async def before_invoke(self, ctx) -> None:
        pass

    async def after_invoke(self, ctx) -> None:
        pass

    async def before_model_call(self, ctx) -> None:
        pass

    async def after_model_call(self, ctx) -> None:
        pass

    async def on_model_exception(self, ctx) -> None:
        pass

    async def before_tool_call(self, ctx) -> None:
        pass

    async def after_tool_call(self, ctx) -> None:
        pass

    async def on_tool_exception(self, ctx) -> None:
        pass

    async def before_task_iteration(self, ctx) -> None:
        pass

    async def after_task_iteration(self, ctx) -> None:
        pass
