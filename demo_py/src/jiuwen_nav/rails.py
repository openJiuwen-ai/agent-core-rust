"""
Lightweight tracking rails for jiuwen_nav - python openjiuwen, no harness dep.

Local copy, deliberately decoupled from jiuwen_sa's backend-switched rails
(``src.jiuwen_sa.rails`` imports ``AgentRail``/``OutputSchema`` from
``jiuwen_sa._core``, which resolves to the **rust** kernel when
``agent_core_backend: rust``). jiuwen_nav always runs on the python openjiuwen
kernel, so it must NOT inherit that switch - importing the switched rails made
jiuwen_nav get the rust ``AgentRail`` (no ``get_callbacks``) and rust
``OutputSchema``, crashing ``register_rail``. This copy pins python openjiuwen
directly, so the sa rust switch can never leak into nav.

ToolTrackingRail: emits tool_call/tool_result chunks into session stream.
TokenTrackingRail: accumulates token usage from LLM responses.
"""

import json
from typing import Any, Dict

from openjiuwen.core.session.stream.base import OutputSchema
from openjiuwen.core.single_agent.rail.base import AgentRail


class ToolTrackingRail(AgentRail):
    """Emit tool call/result chunks for UI rendering."""

    priority = 5

    async def before_tool_call(self, ctx: Any) -> None:
        session = ctx.session
        if session is None:
            return

        inputs = ctx.inputs
        tool_name = getattr(inputs, "tool_name", "")
        tool_args = getattr(inputs, "tool_args", "")

        if isinstance(tool_args, str):
            try:
                tool_args = json.loads(tool_args)
            except (json.JSONDecodeError, TypeError):
                pass

        await session.write_stream(
            OutputSchema(
                type="tool_call",
                index=0,
                payload={
                    "tool_name": tool_name,
                    "tool_args": tool_args,
                },
            )
        )

    async def after_tool_call(self, ctx: Any) -> None:
        session = ctx.session
        if session is None:
            return

        inputs = ctx.inputs
        tool_name = getattr(inputs, "tool_name", "")
        tool_result = getattr(inputs, "tool_result", None)
        tool_args = getattr(inputs, "tool_args", "")

        if isinstance(tool_args, str):
            try:
                tool_args = json.loads(tool_args)
            except (json.JSONDecodeError, TypeError):
                pass

        result_str = str(tool_result) if tool_result is not None else ""

        # Special handling for read_file tool results with structured data
        if tool_name == "read_file" and tool_result is not None:
            data = getattr(tool_result, "data", None)
            if isinstance(data, dict):
                content = data.get("content")
                if content is not None:
                    if isinstance(content, bytes):
                        result_str = content.decode("utf-8", errors="replace")
                    else:
                        result_str = str(content)

        await session.write_stream(
            OutputSchema(
                type="tool_result",
                index=0,
                payload={
                    "tool_name": tool_name,
                    "tool_args": tool_args,
                    "tool_result": result_str,
                },
            )
        )


class TokenTrackingRail(AgentRail):
    """Accumulate token usage across model calls."""

    priority = 10

    def __init__(self) -> None:
        self.total_input_tokens: int = 0
        self.total_output_tokens: int = 0
        self.call_count: int = 0

    async def after_model_call(self, ctx: Any) -> None:
        self.call_count += 1
        response = getattr(ctx.inputs, "response", None)
        if response is None:
            return
        usage = getattr(response, "usage", None) or getattr(response, "usage_metadata", None)
        if usage is None:
            return
        self.total_input_tokens += getattr(usage, "prompt_tokens",
                                           getattr(usage, "input_tokens", 0)) or 0
        self.total_output_tokens += getattr(usage, "completion_tokens",
                                            getattr(usage, "output_tokens", 0)) or 0

    def get_summary(self) -> Dict[str, Any]:
        return {
            "input_tokens": self.total_input_tokens,
            "output_tokens": self.total_output_tokens,
            "total_tokens": self.total_input_tokens + self.total_output_tokens,
            "model_calls": self.call_count,
        }
