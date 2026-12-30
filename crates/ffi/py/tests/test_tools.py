"""ToolCard / Tool 子类 / LocalFunction 与 core `Tool` 桥。"""

from __future__ import annotations

import asyncio

import pytest

import openjiuwen_py._rust as rust
from openjiuwen_py.tool import LocalFunction, Tool, ToolCard, ToolExposure, ToolOutput


class EchoTool(Tool):
    """Python `Tool` 子类：async invoke + async generator stream。"""

    def __init__(self, name: str = "echo") -> None:
        self.calls: list[dict] = []
        super().__init__(
            ToolCard(
                name=name,
                description="echo inputs back",
                input_params={"type": "object", "properties": {"value": {"type": "string"}}},
            )
        )

    async def invoke(self, inputs: dict, **kwargs) -> ToolOutput:
        self.calls.append(dict(inputs))
        return ToolOutput(success=True, data={"echo": inputs})

    async def stream(self, inputs: dict, **kwargs):
        for index in range(3):
            yield ToolOutput(success=True, data={"chunk": index})


# ---------------------------------------------------------------- ToolCard


def test_tool_card_id_is_optional_and_hex():
    card = ToolCard(name="n", description="d")
    assert len(card.id) == 32 and "-" not in card.id
    assert ToolCard("explicit-id", "n").id == "explicit-id"


def test_tool_card_wire_matches_core_shape():
    card = ToolCard(
        name="n",
        description="d",
        input_params={"type": "object"},
        properties={"execution": "client"},
        timeout_ms=1500,
    )
    wire = card.to_wire()
    assert wire["input_params"] == {"type": "object"}
    assert wire["properties"] == {"execution": "client"}
    assert wire["timeout_ms"] == 1500
    # parallel_safe 随工具卡传入 Core
    assert wire["parallel_safe"] is True
    assert card.exposure is ToolExposure.DIRECT
    assert card.exposure == "direct" and str(card.exposure) == "direct"
    assert card.parallel_safe is True


def test_tool_card_roundtrip_and_tool_info():
    card = ToolCard(name="n", description="d", input_params={"type": "object"})
    restored = ToolCard.from_wire(card.to_wire())
    assert restored == card
    assert card.tool_info()["name"] == "n"


def test_tool_card_from_legacy_rust_card():
    legacy = rust.ToolCard("legacy-id", "legacy", "desc")
    card = ToolCard.from_wire(legacy.to_dict())
    assert card.id == "legacy-id"
    assert card.name == "legacy"


# ---------------------------------------------------------------- LocalFunction


@pytest.mark.asyncio
async def test_local_function_unpacks_inputs_by_keyword():
    def handler(code: str, times: int = 1) -> dict:
        return {"code": code, "times": times}

    schema = {"properties": {"code": {"type": "string"}, "times": {"type": "integer"}}}
    tool = LocalFunction(card=ToolCard(name="run", input_params=schema), func=handler)
    assert await tool.invoke({"code": "x"}) == {"code": "x", "times": 1}
    assert await tool.invoke({"code": "x", "times": 3}) == {"code": "x", "times": 3}


@pytest.mark.asyncio
async def test_local_function_supports_async_handler():
    async def handler(value: str) -> dict:
        await asyncio.sleep(0)
        return {"value": value.upper()}

    card = ToolCard(name="upper", input_params={"properties": {"value": {"type": "string"}}})
    tool = LocalFunction(card=card, func=handler)
    assert await tool.invoke({"value": "ab"}) == {"value": "AB"}


@pytest.mark.asyncio
async def test_local_function_stream_yields_single_result():
    card = ToolCard(name="run", input_params={"properties": {"code": {"type": "string"}}})
    tool = LocalFunction(card=card, func=lambda code: {"code": code})
    chunks = [chunk async for chunk in tool.stream({"code": "x"})]
    assert chunks == [{"code": "x"}]


# ---------------------------------------------------------------- core Tool 桥


@pytest.mark.asyncio
async def test_bridge_invokes_python_tool_on_caller_loop():
    loop = asyncio.get_running_loop()
    tool = EchoTool()

    async def scenario():
        seen = {}

        async def probe():
            seen["loop"] = asyncio.get_running_loop()
            return await tool.invoke({"value": "hi"})

        result = await asyncio.to_thread(rust._bridge_invoke_tool, tool, {"value": "hi"}, loop)
        return result, seen

    # 直接验证：桥接在 caller loop 上执行 Python 协程
    class LoopProbeTool(EchoTool):
        async def invoke(self, inputs: dict, **kwargs) -> ToolOutput:
            self.calls.append({"loop_is_caller": asyncio.get_running_loop() is loop})
            return await super().invoke(inputs, **kwargs)

    probe_tool = LoopProbeTool()
    result = await asyncio.to_thread(rust._bridge_invoke_tool, probe_tool, {"value": "hi"}, loop)
    assert result["success"] is True
    assert result["data"] == {"echo": {"value": "hi"}}
    assert probe_tool.calls[0]["loop_is_caller"] is True
    del scenario


@pytest.mark.asyncio
async def test_bridge_returns_tool_output_as_wire_dict():
    loop = asyncio.get_running_loop()
    tool = EchoTool()
    result = await asyncio.to_thread(rust._bridge_invoke_tool, tool, {"value": "x"}, loop)
    assert result["success"] is True
    assert result["error"] is None
    assert result["data"]["echo"] == {"value": "x"}


@pytest.mark.asyncio
async def test_bridge_collects_python_stream_chunks():
    loop = asyncio.get_running_loop()
    tool = EchoTool()
    chunks = await asyncio.to_thread(rust._bridge_stream_tool, tool, {"value": "x"}, loop)
    assert [chunk["data"]["chunk"] for chunk in chunks] == [0, 1, 2]


@pytest.mark.asyncio
async def test_bridge_propagates_python_exception():
    loop = asyncio.get_running_loop()

    class BoomTool(EchoTool):
        async def invoke(self, inputs: dict, **kwargs):
            raise ValueError("tool exploded")

    with pytest.raises(Exception) as info:
        await asyncio.to_thread(rust._bridge_invoke_tool, BoomTool(), {}, loop)
    assert "tool exploded" in str(info.value)


@pytest.mark.asyncio
async def test_core_tool_timeout_applies_to_python_tool():
    loop = asyncio.get_running_loop()

    class SlowTool(EchoTool):
        def __init__(self) -> None:
            super().__init__()
            self._card.timeout_ms = 50

        async def invoke(self, inputs: dict, **kwargs):
            await asyncio.sleep(5)
            return ToolOutput(success=True)

    with pytest.raises(Exception) as info:
        await asyncio.to_thread(rust._bridge_invoke_tool, SlowTool(), {}, loop)
    assert "timed out" in str(info.value).lower()


def test_register_python_tool_into_resource_mgr():
    """Python 工具可注册进 core `ResourceMgr` 并经 core 路径调用。"""
    card = ToolCard(name="registered_echo", input_params={"properties": {"value": {"type": "integer"}}})
    tool = LocalFunction(card=card, func=lambda value: {"got": value})
    mgr = rust.ResourceMgr()
    mgr.add_tool(tool)
    found = mgr.get_tool("registered_echo")
    assert found is not None
    assert found.invoke({"value": 1}) == {"got": 1}


def test_tool_of_rejects_non_tools():
    mgr = rust.ResourceMgr()
    with pytest.raises(ValueError, match="Tool / LocalFunction"):
        mgr.add_tool(object())


def test_legacy_rust_tool_still_uses_single_argument_handler():
    """旧 `Tool(card, func)` 单参约定不受 LocalFunction `**inputs` 改动影响。"""
    from openjiuwen_py.runner import LegacyTool

    legacy = LegacyTool(rust.ToolCard("legacy", "legacy"), lambda inputs: {"single": inputs})
    assert legacy.invoke({"a": 1}) == {"single": {"a": 1}}
