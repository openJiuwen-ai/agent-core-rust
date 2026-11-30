"""openjiuwenrust.core.foundation.tool.function.function — LocalFunction (block 3).

`LocalFunction` wraps a (usually sync) Python callable as a Tool. jiuwen_sa uses
it for bash/browser tools: `LocalFunction(card=card, func=bash_execute)` where
`bash_execute(command, timeout=30) -> str` is a plain sync function.

Mirrors `openjiuwen.core.foundation.tool.function.function.LocalFunction`:
  - `invoke(inputs)` calls `self._func(**inputs)` (inputs dict → kwargs).
  - Sync func → result returned directly; async func → awaited (handled by the
    Tool._rust_invoke worker-thread bridge).
  - `stream` raises (LocalFunction funcs in jiuwen_sa are not generators).
"""
import inspect
from typing import Any, AsyncIterator, Callable, Dict

from openjiuwenrust.core.foundation.tool.base import Tool, ToolCard

__all__ = ["LocalFunction"]


class LocalFunction(Tool):
    """A function-based Tool. `func` is called as `func(**inputs)`."""

    def __init__(self, card: ToolCard, func: Callable):
        super().__init__(card)
        if func is None:
            raise ValueError("LocalFunction func is None")
        self._func = func

    async def invoke(self, inputs: Dict[str, Any], **kwargs) -> Any:
        # jiuwen_sa's bash/browser funcs are sync (def bash_execute(...));
        # a2a funcs may be async. Either way, call with inputs unpacked as kwargs
        # (matching the Python core's `self._func(**inputs)` contract).
        # NOTE: we intentionally do NOT replicate the Python core's
        # SchemaUtils.format_with_schema / trigger() callback machinery — the
        # Rust core handles its own tool-call event emission via the chunk path
        # (see rust_jar_chunk_path_tool_events memory), and the project rule is
        # "agent.py 层不要去重，按真实情况执行".
        result = self._func(**inputs)
        if inspect.iscoroutine(result):
            result = await result
        return result

    async def stream(self, inputs: Dict[str, Any], **kwargs) -> AsyncIterator[Any]:
        # 保持本方法为异步生成器：调用即返回生成器，首次迭代时抛出未实现。
        for _ in range(0):  # pragma: no cover
            yield
        raise NotImplementedError(
            "LocalFunction.stream not supported — func is not a generator"
        )
