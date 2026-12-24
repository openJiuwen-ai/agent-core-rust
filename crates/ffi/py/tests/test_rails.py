"""rail 回调层（Python 驱动 + core 驱动桥）。"""

from __future__ import annotations

import asyncio
import types

import pytest

import openjiuwen_py._rust as rust
from openjiuwen_py.single_agent import (
    AbortError,
    AgentCallbackContext,
    AgentCallbackEvent,
    AgentCallbackManager,
    AgentRail,
    InvokeInputs,
    ToolCallInputs,
    rail,
)
from openjiuwen_py.tool import ToolCard, ToolOutput


class SafetyRail(AgentRail):
    priority = 80

    def __init__(self) -> None:
        self.seen: list[str] = []

    async def before_tool_call(self, ctx) -> None:
        self.seen.append("before_tool_call")
        raise AbortError("unsafe", cause=ValueError("below z_floor"))


class TraceRail(AgentRail):
    priority = 100

    def __init__(self) -> None:
        self.seen: list[str] = []

    async def before_tool_call(self, ctx) -> None:
        self.seen.append("before_tool_call")
        ctx.extra["trace"] = True

    async def after_tool_call(self, ctx) -> None:
        self.seen.append("after_tool_call")


class BoomRail(AgentRail):
    """抛非 AbortError：应被记录后吞掉，链继续。"""

    async def before_tool_call(self, ctx) -> None:
        raise RuntimeError("rail blew up")


def _ctx(**kwargs) -> AgentCallbackContext:
    return AgentCallbackContext(**kwargs)


# ---------------------------------------------------------------- AgentRail 基类


def test_priority_is_class_attribute_and_defaults_to_50():
    assert AgentRail.priority == 50
    assert SafetyRail.priority == 80


def test_get_callbacks_scans_only_overrides():
    callbacks = TraceRail().get_callbacks()
    assert set(callbacks) == {
        AgentCallbackEvent.BEFORE_TOOL_CALL,
        AgentCallbackEvent.AFTER_TOOL_CALL,
    }
    assert set(SafetyRail().get_callbacks()) == {AgentCallbackEvent.BEFORE_TOOL_CALL}


@pytest.mark.asyncio
async def test_python_only_hooks_have_empty_defaults():
    rail_instance = TraceRail()
    for hook in ("on_user_message", "before_steering_drain", "before_task_iteration", "after_task_iteration"):
        assert await getattr(rail_instance, hook)(_ctx()) is None


# ---------------------------------------------------------------- manager 派发


@pytest.mark.asyncio
async def test_execute_orders_by_priority_and_stops_on_abort():
    manager = AgentCallbackManager("demo")
    trace, safety = TraceRail(), SafetyRail()
    await manager.register_rail(safety)
    await manager.register_rail(trace)
    ctx = _ctx(inputs=ToolCallInputs(tool_name="robot_control"))

    with pytest.raises(ValueError, match="below z_floor"):
        await manager.execute(AgentCallbackEvent.BEFORE_TOOL_CALL, ctx)

    assert trace.seen == ["before_tool_call"]
    assert safety.seen == ["before_tool_call"]
    assert ctx.extra["trace"] is True
    assert ctx.event is AgentCallbackEvent.BEFORE_TOOL_CALL


@pytest.mark.asyncio
async def test_non_abort_exception_is_swallowed_and_chain_continues():
    manager = AgentCallbackManager("demo")
    boom, trace = BoomRail(), TraceRail()
    await manager.register_rail(boom)
    await manager.register_rail(trace)
    ctx = _ctx(inputs=ToolCallInputs(tool_name="t"))

    await manager.execute(AgentCallbackEvent.BEFORE_TOOL_CALL, ctx)
    assert trace.seen == ["before_tool_call"]


@pytest.mark.asyncio
async def test_has_hooks_and_clear_event_masking():
    manager = AgentCallbackManager("demo")
    await manager.register_rail(TraceRail())
    assert manager.has_hooks(AgentCallbackEvent.BEFORE_TOOL_CALL) is True

    await manager.clear(AgentCallbackEvent.BEFORE_TOOL_CALL)
    assert manager.has_hooks(AgentCallbackEvent.BEFORE_TOOL_CALL) is False
    # rail 仍保留给其他事件
    assert manager.has_hooks(AgentCallbackEvent.AFTER_TOOL_CALL) is True

    await manager.clear()
    assert manager.has_hooks(AgentCallbackEvent.AFTER_TOOL_CALL) is False


@pytest.mark.asyncio
async def test_clear_event_stops_dispatch_for_that_event_only():
    manager = AgentCallbackManager("demo")
    trace = TraceRail()
    await manager.register_rail(trace)
    ctx = _ctx()

    await manager.clear(AgentCallbackEvent.BEFORE_TOOL_CALL)
    await manager.execute(AgentCallbackEvent.BEFORE_TOOL_CALL, ctx)
    assert trace.seen == []

    await manager.execute(AgentCallbackEvent.AFTER_TOOL_CALL, ctx)
    assert trace.seen == ["after_tool_call"]


@pytest.mark.asyncio
async def test_register_rail_calls_init_and_registers_tools():
    added: list[object] = []

    class ToolRail(AgentRail):
        def __init__(self) -> None:
            self.agent = None

        def init(self, agent) -> None:
            self.agent = agent

        @property
        def tools(self) -> list:
            return [ToolCard(name="rail_tool")]

    agent = types.SimpleNamespace(ability_manager=types.SimpleNamespace(add_tool=added.append))
    manager = AgentCallbackManager("demo")
    rail_instance = ToolRail()
    await manager.register_rail(rail_instance, agent)

    assert rail_instance.agent is agent
    assert len(added) == 1
    assert added[0].name == "rail_tool"


@pytest.mark.asyncio
async def test_unregister_rail_calls_uninit():
    class Rail(AgentRail):
        def __init__(self) -> None:
            self.uninit_agent = None

        def uninit(self, agent) -> None:
            self.uninit_agent = agent

    manager = AgentCallbackManager("demo")
    rail_instance = Rail()
    agent = object()
    await manager.register_rail(rail_instance)
    await manager.unregister_rail(rail_instance, agent)
    assert rail_instance.uninit_agent is agent
    assert manager.has_hooks(AgentCallbackEvent.BEFORE_TOOL_CALL) is False


@pytest.mark.asyncio
async def test_standalone_callbacks_participate_in_priority_order():
    order: list[str] = []
    manager = AgentCallbackManager("demo")
    await manager.register_callback(
        AgentCallbackEvent.BEFORE_TOOL_CALL, lambda ctx: order.append("callback"), priority=200
    )

    class LowRail(AgentRail):
        priority = 10

        async def before_tool_call(self, ctx) -> None:
            order.append("rail")

    await manager.register_rail(LowRail())
    await manager.execute(AgentCallbackEvent.BEFORE_TOOL_CALL, _ctx())
    assert order == ["callback", "rail"]

    await manager.unregister(AgentCallbackEvent.BEFORE_TOOL_CALL, manager._callbacks[0][1])
    order.clear()
    await manager.execute(AgentCallbackEvent.BEFORE_TOOL_CALL, _ctx())
    assert order == ["rail"]


# ---------------------------------------------------------------- ctx


@pytest.mark.asyncio
async def test_ctx_fire_uses_agent_callback_manager():
    manager = AgentCallbackManager("demo")
    trace = TraceRail()
    await manager.register_rail(trace)
    agent = types.SimpleNamespace(agent_callback_manager=manager)
    ctx = _ctx(agent=agent, inputs=ToolCallInputs(tool_name="t"))

    await ctx.fire(AgentCallbackEvent.BEFORE_TOOL_CALL)
    assert trace.seen == ["before_tool_call"]


def test_ctx_force_finish_and_retry():
    ctx = _ctx()
    assert ctx.has_force_finish_request is False
    ctx.request_force_finish({"output": "stop"})
    assert ctx.has_force_finish_request is True
    assert ctx.consume_force_finish() == {"result": {"output": "stop"}}
    assert ctx.consume_force_finish() is None

    ctx.request_retry(1.5)
    assert ctx.consume_retry_request() == {"delay_seconds": 1.5}
    assert ctx.consume_retry_request() is None


def test_ctx_steering_queue():
    ctx = _ctx()
    assert ctx.drain_steering() == []
    queue: asyncio.Queue = asyncio.Queue()
    ctx.bind_steering_queue(queue)
    ctx.push_steering("a")
    ctx.push_steering("b")
    assert ctx.has_pending_steering() is True
    assert ctx.drain_steering(limit=1) == ["a"]
    assert ctx.drain_steering() == ["b"]
    assert ctx.steering_queue is queue


@pytest.mark.asyncio
async def test_ctx_lifecycle_fires_after_on_error():
    manager = AgentCallbackManager("demo")
    trace = TraceRail()
    await manager.register_rail(trace)
    ctx = _ctx(manager=manager)

    with pytest.raises(RuntimeError):
        async with ctx.lifecycle(
            AgentCallbackEvent.BEFORE_TOOL_CALL, AgentCallbackEvent.AFTER_TOOL_CALL
        ):
            raise RuntimeError("body failed")
    assert trace.seen == ["before_tool_call", "after_tool_call"]


def test_ctx_extra_is_mutable_dict():
    ctx = _ctx(extra={"seed": 1})
    ctx.extra["added"] = 2
    ctx.extra.pop("seed")
    assert ctx.extra == {"added": 2}


# ---------------------------------------------------------------- rail() 装饰器


@pytest.mark.asyncio
async def test_rail_decorator_aborts_before_body():
    manager = AgentCallbackManager("demo")
    await manager.register_rail(SafetyRail())
    agent = types.SimpleNamespace(agent_callback_manager=manager)
    ctx = _ctx(agent=agent, inputs=ToolCallInputs(tool_name="robot_control"))
    executed: list[str] = []

    class Body:
        @rail(
            before=AgentCallbackEvent.BEFORE_TOOL_CALL,
            after=AgentCallbackEvent.AFTER_TOOL_CALL,
            on_exception=AgentCallbackEvent.ON_TOOL_EXCEPTION,
        )
        async def run(self, ctx):
            executed.append("ran")
            return "moved"

    with pytest.raises(ValueError, match="below z_floor"):
        await Body().run(ctx)
    assert executed == []


@pytest.mark.asyncio
async def test_rail_decorator_runs_body_and_after():
    manager = AgentCallbackManager("demo")
    trace = TraceRail()
    await manager.register_rail(trace)
    agent = types.SimpleNamespace(agent_callback_manager=manager)
    ctx = _ctx(agent=agent)

    class Body:
        @rail(before=AgentCallbackEvent.BEFORE_TOOL_CALL, after=AgentCallbackEvent.AFTER_TOOL_CALL)
        async def run(self, ctx):
            return "moved"

    assert await Body().run(ctx) == "moved"
    assert trace.seen == ["before_tool_call", "after_tool_call"]


@pytest.mark.asyncio
async def test_rail_decorator_fires_on_exception_with_ctx_exception():
    seen: dict = {}

    class ExceptionRail(AgentRail):
        async def on_tool_exception(self, ctx) -> None:
            seen["exception"] = ctx.exception

        async def after_tool_call(self, ctx) -> None:
            seen["after"] = True

    manager = AgentCallbackManager("demo")
    await manager.register_rail(ExceptionRail())
    agent = types.SimpleNamespace(agent_callback_manager=manager)
    ctx = _ctx(agent=agent)

    class Body:
        @rail(
            after=AgentCallbackEvent.AFTER_TOOL_CALL,
            on_exception=AgentCallbackEvent.ON_TOOL_EXCEPTION,
        )
        async def run(self, ctx):
            raise KeyError("boom")

    with pytest.raises(KeyError):
        await Body().run(ctx)
    assert isinstance(seen["exception"], KeyError)
    assert seen["after"] is True


# ---------------------------------------------------------------- core 驱动桥


def _core_manager(*rails) -> rust.CoreCallbackManager:
    manager = rust.CoreCallbackManager("rail-core")
    for rail_instance in rails:
        manager.register_rail(rail_instance)
    return manager


def test_core_bridge_dispatches_and_syncs_back():
    class MutatingRail(AgentRail):
        async def before_tool_call(self, ctx) -> None:
            ctx.extra["from_rail"] = "yes"
            ctx.inputs.tool_result = ToolOutput(success=False, error="bad params")
            ctx.request_force_finish({"output": "stop"})

    manager = _core_manager(MutatingRail())
    result = manager.execute(
        "BeforeToolCall",
        inputs=ToolCallInputs(tool_name="robot_control", tool_args={"a": 1}).to_wire(),
        extra={"seed": 1},
    )
    assert result["extra"]["from_rail"] == "yes"
    assert result["extra"]["seed"] == 1
    assert result["inputs"]["tool_result"]["success"] is False
    assert result["force_finish"] == {"output": "stop"}
    assert result["callback_error"] is None


def test_core_bridge_only_fires_overridden_hooks():
    calls: list[str] = []

    class OnlyAfter(AgentRail):
        async def after_tool_call(self, ctx) -> None:
            calls.append("after")

    manager = _core_manager(OnlyAfter())
    manager.execute("BeforeToolCall", inputs=ToolCallInputs(tool_name="t").to_wire())
    assert calls == []
    manager.execute("AfterToolCall", inputs=ToolCallInputs(tool_name="t").to_wire())
    assert calls == ["after"]


def test_core_bridge_abort_error_stops_chain_and_keeps_cause():
    class AbortRail(AgentRail):
        priority = 100

        async def before_tool_call(self, ctx) -> None:
            raise AbortError("unsafe", cause=ValueError("below z_floor"))

    class LaterRail(AgentRail):
        priority = 10

        async def before_tool_call(self, ctx) -> None:
            raise AssertionError("must not run after abort")

    manager = _core_manager(AbortRail(), LaterRail())
    result = manager.execute("BeforeToolCall", inputs=ToolCallInputs(tool_name="t").to_wire())
    assert result["callback_error"] is not None
    details = result["callback_error"]["details"]["python_exception"]
    assert details["type"] == "ValueError"
    assert "below z_floor" in details["message"]
    # 原始异常对象仍可取回（用于 Python 侧重抛）
    original = rust.take_python_exception(details["id"])
    assert isinstance(original, ValueError)


def test_core_bridge_swallows_non_abort_errors():
    class BoomRail2(AgentRail):
        async def before_tool_call(self, ctx) -> None:
            raise RuntimeError("rail blew up")

    class LaterRail(AgentRail):
        priority = 10

        async def before_tool_call(self, ctx) -> None:
            ctx.extra["later"] = True

    manager = _core_manager(BoomRail2(), LaterRail())
    result = manager.execute("BeforeToolCall", inputs=ToolCallInputs(tool_name="t").to_wire())
    assert result["callback_error"] is None
    assert result["extra"]["later"] is True


def test_core_bridge_uses_live_python_ctx_from_invocation_slot():
    seen: dict = {}

    class LiveRail(AgentRail):
        async def before_tool_call(self, ctx) -> None:
            seen["ctx"] = ctx
            ctx.extra["touched"] = True

    manager = _core_manager(LiveRail())
    live_ctx = _ctx(inputs=ToolCallInputs(tool_name="t"))
    manager.execute("BeforeToolCall", py_ctx=live_ctx)
    # 钩子拿到的是同一个活对象
    assert seen["ctx"] is live_ctx
    assert live_ctx.extra["touched"] is True


def test_core_bridge_priority_order():
    order: list[str] = []

    class High(AgentRail):
        priority = 100

        async def before_tool_call(self, ctx) -> None:
            order.append("high")

    class Low(AgentRail):
        priority = 10

        async def before_tool_call(self, ctx) -> None:
            order.append("low")

    manager = _core_manager(Low(), High())
    manager.execute("BeforeToolCall")
    assert order == ["high", "low"]


def test_core_manager_clear_and_has_hooks():
    manager = _core_manager(TraceRail())
    assert manager.has_hooks("BeforeToolCall") is True
    manager.clear()
    assert manager.has_hooks("BeforeToolCall") is False


def test_core_bridge_syncs_retry_and_exception():
    class RetryRail(AgentRail):
        async def on_tool_exception(self, ctx) -> None:
            ctx.request_retry(2.0)

    manager = _core_manager(RetryRail())
    result = manager.execute("OnToolException", exception="driver lost")
    assert result["retry"] == 2.0
    assert result["exception"] == "driver lost"
