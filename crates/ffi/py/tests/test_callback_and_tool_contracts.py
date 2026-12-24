"""回调派发、工具参数校验和 Python 接口兼容性。

1. rail 钩子发现兼容 openjiuwen 原生枚举（钩子名 == 值，没有 `hook_name`）；
2. rail `tools` 按每项的 `card` 解析，并暴露可执行实例（不再静默丢成空）；
3. core 驱动派发提供 async 入口（`execute_async`），协程跑在 caller loop 上；
4. `ToolCard.to_wire()` 携带 `parameters`，`Vec<ToolInfo>` 型入口不再丢 schema；
5. `LocalFunction` 按 `input_params` 校验输入、转换数值和填充缺省值；
6. `Model` 拒绝未知关键字参数，`Model.stream(timeout=...)` 真正生效；
7. `ModelContext` 在 `_inner` 缺失时给 AttributeError 而不是无限递归；
8. `Logger` 满足 `LoggerProtocol`；
9. `AgentCallbackEvent` 是 `str` 枚举（对齐 openjiuwen）；
10. `register_callback` / `unregister` 与上游一致为 async；
11. `ClientRegistry.register_class` 对齐上游注册方式。
"""

from __future__ import annotations

import asyncio
import enum
import inspect

import pytest

import openjiuwen_py as P
import openjiuwen_py._rust as rust
from openjiuwen_py.common import ClientRegistry, Logger, LoggerProtocol, get_client_registry
from openjiuwen_py.context import ModelContext
from openjiuwen_py.model import (
    AssistantMessage,
    AssistantMessageChunk,
    BaseModelClient,
    Model,
    ModelClientConfig,
    ModelRequestConfig,
    ToolCall,
    clear_model_clients,
    register_model_client,
)
from openjiuwen_py.single_agent import (
    AgentCallbackContext,
    AgentCallbackEvent,
    AgentCallbackManager,
    AgentCard,
    AgentRail,
    InvokeInputs,
    ReActAgent,
    ToolCallInputs,
)
from openjiuwen_py.tool import LocalFunction, ToolCard


@pytest.fixture(autouse=True)
def _clean_registry():
    yield
    clear_model_clients()


# ---------------------------------------------------------------- 钩子发现


class OpenJiuwenStyleEvent(enum.Enum):
    """模拟 openjiuwen 原生 `AgentCallbackEvent`：没有 `hook_name` 属性。"""

    BEFORE_TOOL_CALL = "before_tool_call"


def test_rail_hooks_discovered_from_plain_enum_keys():
    calls: list[str] = []

    class DuckRail:
        priority = 10

        def get_callbacks(self):
            return {OpenJiuwenStyleEvent.BEFORE_TOOL_CALL: self.before_tool_call}

        async def before_tool_call(self, ctx):
            calls.append("hit")

    manager = rust.CoreCallbackManager("callback-duck")
    manager.register_rail(DuckRail())
    manager.execute("BeforeToolCall", inputs={"tool_name": "t"})
    assert calls == ["hit"]


def test_get_callbacks_with_unknown_keys_dispatch_nothing():
    """真的没有可识别钩子时仍然是"无覆写"，不误派发。"""

    class BrokenRail:
        def get_callbacks(self):
            return {"not-an-event": lambda ctx: None}

    manager = rust.CoreCallbackManager("callback-broken")
    manager.register_rail(BrokenRail())
    assert manager.execute("BeforeToolCall", inputs={"tool_name": "t"})["extra"] == {}


# ---------------------------------------------------------------- rail tools


def test_rail_tools_use_card_attribute_and_expose_instances():
    card = ToolCard(name="lift", description="d", input_params={"type": "object", "properties": {}})
    tool = LocalFunction(card, lambda amount: {"amount": amount})

    class ToolRail(AgentRail):
        @property
        def tools(self):
            return [tool]

        async def before_invoke(self, ctx):
            pass

    cards, instances = rust._bridge_rail_tools(ToolRail())
    assert [entry["name"] for entry in cards] == ["lift"]
    assert instances == 1


def test_rail_tools_accept_plain_cards():
    card = ToolCard(name="plain", description="d")

    class CardRail(AgentRail):
        @property
        def tools(self):
            return [card]

    cards, instances = rust._bridge_rail_tools(CardRail())
    assert [entry["name"] for entry in cards] == ["plain"]
    # 只有卡片、没有 invoke 的对象不产生可执行实例。
    assert instances == 0


def test_rail_tools_conversion_error_is_reported_not_swallowed():
    class BadRail(AgentRail):
        @property
        def tools(self):
            return [object()]

    with pytest.raises(ValueError):
        rust._bridge_rail_tools(BadRail())


# ---------------------------------------------------------------- execute_async


def test_core_manager_exposes_execute_async():
    manager = rust.CoreCallbackManager("callback-has-async")
    coroutine = manager.execute_async("BeforeToolCall", inputs={"tool_name": "t"})
    try:
        assert inspect.isawaitable(coroutine)
    finally:
        coroutine.close()


async def test_core_execute_async_hooks_run_on_caller_loop():
    seen: dict[str, object] = {}

    class LoopRail(AgentRail):
        async def before_tool_call(self, ctx):
            seen["loop"] = asyncio.get_running_loop()
            ctx.extra["from_rail"] = "yes"

    manager = rust.CoreCallbackManager("callback-async")
    manager.register_rail(LoopRail())
    loop = asyncio.get_running_loop()
    document = await manager.execute_async(
        "BeforeToolCall", inputs=ToolCallInputs(tool_name="t").to_wire(), extra={"seed": 1}
    )
    assert seen["loop"] is loop
    assert document["extra"] == {"seed": 1, "from_rail": "yes"}


async def test_core_execute_async_does_not_block_the_loop():
    ticks = 0

    class SlowRail(AgentRail):
        async def before_tool_call(self, ctx):
            await asyncio.sleep(0.05)

    async def ticker():
        nonlocal ticks
        while True:
            await asyncio.sleep(0.001)
            ticks += 1

    manager = rust.CoreCallbackManager("callback-nonblocking")
    manager.register_rail(SlowRail())
    task = asyncio.create_task(ticker())
    try:
        await manager.execute_async("BeforeToolCall", inputs=ToolCallInputs(tool_name="t").to_wire())
    finally:
        task.cancel()
    assert ticks > 0


async def test_core_execute_async_reuses_live_python_ctx():
    ctx = AgentCallbackContext(event=None, inputs=ToolCallInputs(tool_name="t"))

    class CtxRail(AgentRail):
        async def before_tool_call(self, inner_ctx):
            assert inner_ctx is ctx
            assert inner_ctx.event is AgentCallbackEvent.BEFORE_TOOL_CALL

    manager = rust.CoreCallbackManager("callback-live-ctx")
    manager.register_rail(CtxRail())
    await manager.execute_async("BeforeToolCall", py_ctx=ctx)


# ---------------------------------------------------------------- ToolCard wire


def test_tool_card_wire_exposes_parameters():
    card = ToolCard(
        name="move",
        description="d",
        input_params={"type": "object", "properties": {"x": {"type": "integer"}}},
    )
    wire = card.to_wire()
    assert wire["input_params"]["properties"]["x"]["type"] == "integer"
    assert wire["parameters"] == wire["input_params"]


async def test_context_set_tools_keeps_schema():
    card = ToolCard(
        name="move",
        description="d",
        input_params={"type": "object", "properties": {"x": {"type": "integer"}}},
    )
    ctx = P.context.ContextEngine({}).create_context("s", "c")
    ctx.set_tools([card])
    stored = ctx.get_tools()[0]
    assert stored["name"] == "move"
    assert stored["parameters"]["properties"]["x"]["type"] == "integer"


async def test_model_tools_keep_schema_for_legacy_cards():
    seen: list[dict] = []

    class ToolRecordingClient(BaseModelClient):
        __client_name__ = "tool_recorder"

        async def invoke(self, messages, **kwargs) -> AssistantMessage:
            seen.append(kwargs)
            return AssistantMessage(content="ok")

    register_model_client("tool_recorder", ToolRecordingClient)
    model = Model(
        model_client_config=ModelClientConfig(client_provider="tool_recorder"),
        model_config=ModelRequestConfig(model_name="m"),
    )
    legacy_card = rust.ToolCard(
        "tc-legacy", "move", "d", {"type": "object", "properties": {"x": {"type": "integer"}}}
    )
    await model.invoke("hello", tools=[legacy_card])
    assert seen[-1]["tools"][0]["parameters"]["properties"]["x"]["type"] == "integer"


# ---------------------------------------------------------------- schema 强制


_SCHEMA = {
    "type": "object",
    "properties": {
        "count": {"type": "integer"},
        "ratio": {"type": "number"},
        "enabled": {"type": "boolean"},
        "label": {"type": "string"},
        "note": {"type": "string", "default": "none"},
    },
}


async def test_local_function_coerces_types_per_schema():
    seen: dict = {}

    def handler(count, ratio, enabled, label, note):
        seen.update(count=count, ratio=ratio, enabled=enabled, label=label, note=note)
        return {"ok": True}

    tool = LocalFunction(ToolCard(name="t", input_params=_SCHEMA), handler)
    await tool.invoke({"count": "3", "ratio": "0.5", "enabled": "true", "label": "5"})
    assert seen == {"count": 3, "ratio": 0.5, "enabled": True, "label": "5", "note": "none"}
    assert type(seen["count"]) is int
    assert type(seen["enabled"]) is bool


@pytest.mark.parametrize("invalid", [{"count": "not-a-number"}, {"label": 5}, {"enabled": 2}])
async def test_local_function_rejects_invalid_values_before_dispatch(invalid):
    from openjiuwen_py.tool import ValidationError

    calls = []
    tool = LocalFunction(ToolCard(name="t", input_params=_SCHEMA), lambda **kw: calls.append(kw))
    with pytest.raises(ValidationError) as exc:
        await tool.invoke(invalid)
    assert exc.value.code == 189001 and exc.value._ojw_dispatched is False
    assert calls == []


async def test_local_function_skip_none_value():
    def handler(**kwargs):
        return sorted(kwargs)

    tool = LocalFunction(ToolCard(name="t", input_params=_SCHEMA), handler)
    result = await tool.invoke({"count": None, "ratio": "2.5"}, skip_none_value=True)
    assert result == ["note", "ratio"]


async def test_local_function_extra_inputs_require_explicit_permission():
    def handler(**kwargs):
        return kwargs

    tool = LocalFunction(ToolCard(name="t"), handler)
    assert await tool.invoke({}) == {}
    with pytest.raises(ValueError, match="189002.*extra_forbidden"):
        await tool.invoke({"a": "1"})
    tool = LocalFunction(ToolCard(name="t", input_params={"additionalProperties": True}), handler)
    assert await tool.invoke({"a": "1"}) == {"a": "1"}


@pytest.mark.parametrize("entry", ["direct", "invoke", "stream"])
@pytest.mark.parametrize(
    "card_options,requested,budget,expires",
    [
        ({"call_timeout": 2}, 0.05, 2, True),
        ({"timeout_ms": 50}, 2, 0.05, False),
        ({"call_timeout": 0.05}, 2, 0.05, True),
        ({"call_timeout": None}, 2, 0.05, True),
    ],
)
async def test_input_aware_tool_timeout_uses_final_arguments_once(
    monkeypatch, entry, card_options, requested, budget, expires
):
    from openjiuwen_py.tool import base as tool_base

    # 缩短兜底上限，确认显式 None 仍按上限执行。
    monkeypatch.setattr(tool_base, "HARD_CAP_TOOL_TIMEOUT_S", 0.05)
    call = ToolCall(id="call", name="step", arguments='{"value":1}')
    observed, executed, messages = [], [], []
    loop = asyncio.get_running_loop()

    class BudgetTool(LocalFunction):
        def get_call_timeout(self, inputs, *, default_timeout):
            observed.append((inputs["value"], default_timeout, asyncio.get_running_loop()))
            return requested

    class Rewrite(AgentRail):
        async def before_tool_call(self, ctx):
            ctx.inputs.tool_args = {"value": 2}

    class ModelWithTool:
        async def invoke(self, history, **kwargs):
            messages.extend(item.content for item in history if item.role == "tool")
            if not messages:
                return AssistantMessage(content="", tool_calls=[call])
            return AssistantMessage(content="done")

        async def stream(self, history, **kwargs):
            reply = await self.invoke(history)
            yield AssistantMessageChunk(content=reply.content, tool_calls=reply.tool_calls)

    async def step(value):
        executed.append(value)
        await asyncio.sleep(0.15)
        return "ok"

    agent = ReActAgent(AgentCard(name="budget")).set_llm(ModelWithTool())
    card = ToolCard(name="step", input_params={"properties": {"value": {"type": "integer"}}}, **card_options)
    agent.ability_manager.add_tool(BudgetTool(card, step))
    await agent.register_rail(Rewrite())
    try:
        if entry == "direct":
            result = await agent.ability_manager.execute(AgentCallbackContext(agent=agent), [call])
            messages.append(result[0][1].content)
        elif entry == "invoke":
            await agent.invoke("go")
        else:
            async for _ in agent.stream("go"):
                pass
    finally:
        await agent.close()
    assert observed == [(2, budget, loop)]
    assert executed == [2]
    assert len(messages) == 1
    if expires:
        assert "timed out" in messages[0]
    else:
        assert messages == ["ok"]


# ---------------------------------------------------------------- Model 行为


def test_model_rejects_unknown_kwargs():
    with pytest.raises(TypeError) as info:
        Model(
            model_client_config=ModelClientConfig(client_provider="openai"),
            model_config=ModelRequestConfig(model_name="m"),
            unexpected=1,
        )
    assert "unexpected" in str(info.value)


class _SlowStreamClient(BaseModelClient):
    __client_name__ = "timeout_client"

    def __init__(self):
        super().__init__()
        self.closed = asyncio.Event()

    async def invoke(self, messages, **kwargs) -> AssistantMessage:
        return AssistantMessage(content="ok")

    async def stream(self, messages, **kwargs):
        try:
            for index in range(3):
                await asyncio.sleep(0.05)
                yield AssistantMessageChunk(content=f"chunk-{index}")
        finally:
            self.closed.set()


def _slow_model(client) -> Model:
    # `clear_model_clients()` 会清空注册表，必须在用例内重新注册。
    register_model_client("timeout_client", client)
    return Model(
        model_client_config=ModelClientConfig(client_provider="timeout_client"),
        model_config=ModelRequestConfig(model_name="m"),
    )


async def test_stream_timeout_raises_and_cancels():
    client = _SlowStreamClient()
    model = _slow_model(client)
    with pytest.raises(asyncio.TimeoutError):
        async for _ in model.stream("hello", timeout=0.08):
            pass
    # 超时返回先于后台取消，等到生成器退出才能安全关闭调用方循环。
    await asyncio.wait_for(client.closed.wait(), 1)


async def test_stream_without_timeout_still_works():
    model = _slow_model(_SlowStreamClient())
    chunks = [chunk.content async for chunk in model.stream("hello")]
    assert chunks == ["chunk-0", "chunk-1", "chunk-2"]


# ---------------------------------------------------------------- ModelContext


def test_model_context_getattr_without_inner_raises_attribute_error():
    partial = ModelContext.__new__(ModelContext)
    with pytest.raises(AttributeError):
        partial.session_id
    with pytest.raises(AttributeError):
        partial.whatever


# ---------------------------------------------------------------- Logger


def test_logger_satisfies_protocol():
    logger = P.common.LogManager.get_logger("protocol")
    assert isinstance(logger, Logger)
    assert isinstance(logger, LoggerProtocol)
    assert logger.logger() is logger


# ---------------------------------------------------------------- str 枚举


def test_agent_callback_event_is_str_enum():
    assert isinstance(AgentCallbackEvent.BEFORE_TOOL_CALL, str)
    assert AgentCallbackEvent.BEFORE_TOOL_CALL == "before_tool_call"
    assert AgentCallbackEvent.BEFORE_TOOL_CALL.value == "before_tool_call"
    assert AgentCallbackEvent("before_tool_call") is AgentCallbackEvent.BEFORE_TOOL_CALL


# ---------------------------------------------------------------- async 注册


async def test_register_callback_and_unregister_are_awaitable():
    calls: list[str] = []
    manager = AgentCallbackManager("callback-callbacks")

    async def hook(ctx):
        calls.append(ctx.event.value)

    returned = await manager.register_callback(AgentCallbackEvent.BEFORE_TOOL_CALL, hook)
    assert returned is manager
    assert manager.has_hooks(AgentCallbackEvent.BEFORE_TOOL_CALL)

    ctx = AgentCallbackContext(event=None, inputs=ToolCallInputs(tool_name="t"))
    await manager.execute(AgentCallbackEvent.BEFORE_TOOL_CALL, ctx)
    assert calls == ["before_tool_call"]

    await manager.unregister(AgentCallbackEvent.BEFORE_TOOL_CALL, hook)
    assert not manager.has_hooks(AgentCallbackEvent.BEFORE_TOOL_CALL)


async def test_register_rail_keeps_working_alongside_callbacks():
    order: list[str] = []

    class OrderRail(AgentRail):
        priority = 50

        async def before_invoke(self, ctx):
            order.append("rail")

    manager = AgentCallbackManager("callback-mixed")
    await manager.register_rail(OrderRail())

    async def hook(ctx):
        order.append("callback")

    await manager.register_callback(AgentCallbackEvent.BEFORE_INVOKE, hook, priority=10)
    await manager.execute(AgentCallbackEvent.BEFORE_INVOKE, AgentCallbackContext(inputs=InvokeInputs()))
    assert order == ["rail", "callback"]


# ---------------------------------------------------------------- registry


def test_client_registry_register_class():
    class FakeClient:
        __client_name__ = "registry_client"
        __client_type__ = "llm"

    registry = ClientRegistry()
    registry.register_class(FakeClient)
    assert "llm_registry_client" in registry.list_clients()
    # 上游 registry 的重复注册是幂等覆盖，不抛错。
    registry.register_class(FakeClient)
    assert registry.list_clients().count("llm_registry_client") == 1
    assert get_client_registry() is not registry
