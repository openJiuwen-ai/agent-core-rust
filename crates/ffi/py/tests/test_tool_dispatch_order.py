"""回调改写工具目标后的并发安全与历史顺序。"""

import asyncio
import json
from types import SimpleNamespace

import pytest

from openjiuwen_py.model import AssistantMessage, AssistantMessageChunk, ToolCall
from openjiuwen_py.single_agent import AgentCallbackContext, AgentCard, AgentRail, ReActAgent, ReActAgentConfig
from openjiuwen_py.tool import LocalFunction, ToolCard


class _Model:
    def __init__(self, calls):
        self.calls = calls
        self.requests = []

    async def invoke(self, messages, **kwargs):
        self.requests.append(messages)
        if len(self.requests) == 1:
            return AssistantMessage(content="", tool_calls=self.calls)
        return AssistantMessage(content="done")

    async def stream(self, messages, **kwargs):
        msg = await self.invoke(messages)
        yield AssistantMessageChunk(content=msg.content, tool_calls=msg.tool_calls)


def _card(name, **options):
    return ToolCard(name=name, input_params={"properties": {"x": {"type": "integer"}}}, **options)


@pytest.mark.asyncio
@pytest.mark.parametrize(("properties", "fields", "parallel"), [
    ({"parallel_safe": False}, {}, False),
    ({"parallel_safe": False}, {"parallel_safe": None}, False),
    ({"parallel_safe": False}, {"parallel_safe": True}, True),
    ({"resource_key": "shared"}, {"parallel_safe": True}, False),
    (None, {"parallel_safe": False}, False),
])
async def test_raw_card_parallel_policy(properties, fields, parallel):
    # 直接传入原始卡片，避免 ToolCard 构造器先补齐缺省值或转换布尔值。
    agent = ReActAgent(AgentCard(name="raw-policy"))
    calls = [ToolCall(id=str(i), name=name, arguments=json.dumps({"x": i})) for i, name in enumerate(("a", "b"))]
    agent.set_llm(_Model(calls))
    events = []
    second_started = asyncio.Event()

    async def invoke(inputs):
        x = inputs["x"]
        events.append(("begin", x))
        if x == 1:
            second_started.set()
        elif parallel:
            await asyncio.wait_for(second_started.wait(), 2)
        else:
            await asyncio.sleep(0.01)
        events.append(("end", x))
        return x

    try:
        for call in calls:
            card = _card(call.name).to_wire()
            card.pop("parallel_safe")
            card.update(properties=properties, **fields)
            agent._rust.add_tool(SimpleNamespace(card=card, invoke=invoke))
        await agent.invoke("run")
        assert len(events) == 4
        assert (events.index(("begin", 1)) < events.index(("end", 0))) is parallel
    finally:
        await agent.close()


@pytest.mark.asyncio
async def test_raw_card_rejects_non_boolean_parallel_flag_before_registration():
    agent = ReActAgent(AgentCard(name="invalid-policy"))
    try:
        card = _card("bad").to_wire()
        card["parallel_safe"] = "false"
        with pytest.raises(ValueError, match="parallel_safe must be a boolean"):
            agent._rust.add_tool_card(card)
        assert not agent._rust.list_abilities()
    finally:
        await agent.close()


async def _run_calls(agent, calls, entry):
    if entry == "direct":
        result = await agent.ability_manager.execute(AgentCallbackContext(agent=agent), calls)
        assert [value for value, _ in result] == [1, 2]
    elif entry == "invoke":
        await agent.invoke("run")
    else:
        async for _ in agent.stream("run"):
            pass


@pytest.mark.asyncio
@pytest.mark.parametrize("entry", ["direct", "invoke", "stream"])
@pytest.mark.parametrize("policy", ["exclusive", "resource", "late_exclusive", "independent_to_shared"])
async def test_rewritten_targets_obey_final_dispatch_policy(entry, policy):
    events = []
    second_prepared = asyncio.Event()

    class Redirect(AgentRail):
        async def before_tool_call(self, ctx):
            if ctx.inputs.tool_name == "first":
                # 前置回调允许并发。后一个先就绪时，仍需按模型顺序使用同一资源。
                await asyncio.wait_for(second_prepared.wait(), 2)
                ctx.inputs.tool_name = "a"
            else:
                if policy != "late_exclusive":
                    ctx.inputs.tool_name = "b"
                second_prepared.set()

    async def execute(x):
        events.append(("begin", x))
        await asyncio.sleep(0)
        events.append(("end", x))
        return x

    calls = [
        ToolCall(id="one", name="first", arguments='{"x":1}'),
        ToolCall(id="two", name="second", arguments='{"x":2}'),
    ]
    agent = ReActAgent(AgentCard(name="dispatch"))
    agent.set_llm(_Model(calls))
    if policy in ("late_exclusive", "independent_to_shared"):
        for name, key in (("first", "camera"), ("second", "audio")):
            properties = {"resource_key": key} if policy == "independent_to_shared" else {}
            agent.ability_manager.add_tool(LocalFunction(_card(name, properties=properties), execute))
    for name in (("a",) if policy == "late_exclusive" else ("a", "b")):
        card = _card(name, parallel_safe=False) if policy in ("exclusive", "late_exclusive") else _card(
            name, properties={"resource_key": "shared"}
        )
        agent.ability_manager.add_tool(LocalFunction(card, execute))
    await agent.register_rail(Redirect())
    try:
        await _run_calls(agent, calls, entry)
        assert events == [("begin", 1), ("end", 1), ("begin", 2), ("end", 2)]
    finally:
        await agent.close()


@pytest.mark.asyncio
@pytest.mark.parametrize("entry", ["direct", "invoke", "stream"])
@pytest.mark.parametrize("policy", ["distinct_resources", "same_tool", "no_exclusive", "unrelated_exclusive"])
async def test_pending_before_can_wait_for_an_independent_after(entry, policy):
    second_finished = asyncio.Event()
    executed = []

    class WaitForPeer(AgentRail):
        async def before_tool_call(self, ctx):
            if ToolCall.from_wire(ctx.inputs.tool_call).id == "one":
                await asyncio.wait_for(second_finished.wait(), 2)

        async def after_tool_call(self, ctx):
            if ToolCall.from_wire(ctx.inputs.tool_call).id == "two":
                second_finished.set()

    async def execute(x):
        executed.append(x)
        return x

    calls = [
        ToolCall(id="one", name="first", arguments='{"x":1}'),
        ToolCall(id="two", name="first" if policy == "same_tool" else "second", arguments='{"x":2}'),
    ]
    agent = ReActAgent(AgentCard(name="independent"))
    model = _Model(calls)
    agent.set_llm(model)
    for name, key in (("first", "camera"), ("second", "audio")):
        properties = {"resource_key": key} if policy == "distinct_resources" else {}
        agent.ability_manager.add_tool(LocalFunction(_card(name, properties=properties), execute))
    if policy != "no_exclusive":
        agent.ability_manager.add_tool(LocalFunction(_card("exclusive", parallel_safe=False), execute))
    await agent.register_rail(WaitForPeer())
    try:
        await _run_calls(agent, calls, entry)
        assert executed == [2, 1]
        if entry != "direct":
            assert [m.tool_call_id for m in model.requests[-1] if m.role == "tool"] == ["one", "two"]
    finally:
        await agent.close()


@pytest.mark.asyncio
@pytest.mark.parametrize("entry", ["direct", "invoke", "stream"])
@pytest.mark.parametrize("stop", ["cancel", "force_finish"])
async def test_stopping_one_before_prevents_queued_exclusive_dispatch(entry, stop):
    prepared = asyncio.Event()
    executed = []
    finished = {"output": "stopped", "result_type": "answer"}

    class StopGroup(AgentRail):
        async def before_tool_call(self, ctx):
            if ctx.inputs.tool_name == "second":
                ctx.inputs.tool_name = "exclusive"
                prepared.set()
                return
            await asyncio.wait_for(prepared.wait(), 2)
            if stop == "cancel":
                raise asyncio.CancelledError()
            ctx.request_force_finish(finished)

    async def execute(x):
        executed.append(x)
        return x

    calls = [
        ToolCall(id="one", name="first", arguments='{"x":1}'),
        ToolCall(id="two", name="second", arguments='{"x":2}'),
    ]
    agent = ReActAgent(AgentCard(name="stop-group"))
    model = _Model(calls)
    agent.set_llm(model)
    for name in ("first", "second", "exclusive"):
        agent.ability_manager.add_tool(LocalFunction(_card(name, parallel_safe=name != "exclusive"), execute))
    await agent.register_rail(StopGroup())

    async def run():
        if entry == "direct":
            ctx = AgentCallbackContext(agent=agent)
            results = await agent.ability_manager.execute(ctx, calls)
            assert [(result, message.tool_call_id) for result, message in results] == [(finished, "one")]
            assert ctx.consume_force_finish().result == finished
        elif entry == "invoke":
            assert (await agent.invoke("run"))["output"] == "stopped"
        else:
            async for _ in agent.stream("run"):
                pass

    try:
        if stop == "cancel":
            with pytest.raises(asyncio.CancelledError):
                await run()
        else:
            await run()
        assert prepared.is_set()
        assert not executed
        assert len(model.requests) == (0 if entry == "direct" else 1)
    finally:
        await agent.close()


@pytest.mark.asyncio
@pytest.mark.parametrize("parallel", [False, True])
async def test_duplicate_ids_preserve_call_positions_across_groups(parallel):
    calls = [
        ToolCall(id="same", name=name, arguments=json.dumps({"x": x}))
        for x, name in enumerate(("barrier", "first", "second"))
    ]
    executed = []

    class Rewrite(AgentRail):
        async def before_tool_call(self, ctx):
            ctx.inputs.tool_args = {"x": ctx.inputs.tool_args["x"] + 10}

    async def record(x):
        executed.append(x)
        return x

    agent = ReActAgent(AgentCard(name="history"), ReActAgentConfig(parallel_tool_calls=parallel))
    model = _Model(calls)
    agent.set_llm(model)
    for call in calls:
        card = _card(call.name, parallel_safe=call.name != "barrier")
        agent.ability_manager.add_tool(LocalFunction(card, record))
    await agent.register_rail(Rewrite())
    try:
        await agent.invoke("run")
        history = next(m.tool_calls for m in model.requests[-1] if getattr(m, "tool_calls", None))
        assert sorted(executed) == [10, 11, 12]
        assert [c.name for c in history] == ["barrier", "first", "second"]
        assert [json.loads(c.arguments)["x"] for c in history] == [10, 11, 12]
    finally:
        await agent.close()
