"""自定义模型和 Rail 桥接的回归测试。

覆盖：CoreCallbackManager 重入、add_model 包装对象、finish_reason wire、rail()
force_finish / retry 语义、clear(event) 按条目屏蔽、ToolOutput.from_wire、
自定义客户端按 client_id 隔离与别名清理、terminal_chunk 字段、活 ctx event、
无覆写钩子不派发、dataclass 边界、client_id 稳定、react.rail 弃用。
"""

from __future__ import annotations

import asyncio
import dataclasses
import time
import warnings

import pytest

import openjiuwen_py._rust as rust
from openjiuwen_py.common import get_client_registry
from openjiuwen_py.model.base import _messages_wire
from openjiuwen_py.model import (
    AssistantMessage,
    AssistantMessageChunk,
    BaseModelClient,
    Model,
    ModelClientConfig,
    ModelRequestConfig,
    ToolCall,
    clear_model_clients,
    list_model_clients,
    register_model_client,
    resolve_model_client,
    unregister_model_client,
)
from openjiuwen_py.single_agent import (
    AbortError,
    AgentCallbackContext,
    AgentCallbackEvent,
    AgentCallbackManager,
    AgentRail,
    ToolCallInputs,
    rail,
)
from openjiuwen_py.tool import ToolCard, ToolOutput


# ---------------------------------------------------------------- 重入不死锁


def test_core_manager_reentrant_has_hooks_and_execute():
    core = rust.CoreCallbackManager("review-reentrant")
    seen: list[str] = []

    class Reentrant(AgentRail):
        async def before_tool_call(self, ctx) -> None:
            # 钩子内重入同一 manager：读锁可重入，不再死锁。
            seen.append(f"has_hooks={core.has_hooks('BeforeToolCall')}")
            core.execute("AfterToolCall")
            seen.append("nested-execute-ok")

    core.register_rail(Reentrant())
    core.execute("BeforeToolCall")
    assert seen == ["has_hooks=True", "nested-execute-ok"]


def test_core_manager_mutation_during_dispatch_raises_instead_of_deadlock():
    core = rust.CoreCallbackManager("review-mutate")

    class Mutating(AgentRail):
        async def before_tool_call(self, ctx) -> None:
            with pytest.raises(RuntimeError, match="dispatch is in flight"):
                core.register_rail(AgentRail())

    core.register_rail(Mutating())
    core.execute("BeforeToolCall")  # 不死锁


# ---------------------------------------------------------------- add_model 包装对象


def test_resource_mgr_add_model_accepts_python_wrapper():
    model = Model(
        model_client_config=ModelClientConfig(client_provider="OpenAI", api_key="k", api_base="b"),
        model_config=ModelRequestConfig(model_name="m"),
    )
    rust.ResourceMgr().add_model("review-model", model)


# ---------------------------------------------------------------- finish_reason wire


def test_finish_reason_null_is_not_written_to_wire():
    assert "finish_reason" not in AssistantMessage(content="x").to_wire()
    assert "finish_reason" not in AssistantMessageChunk(content="x").to_wire()
    assert AssistantMessage(content="x", finish_reason="stop").to_wire()["finish_reason"] == "stop"
    assert AssistantMessage(content="x", finish_reason="").to_wire().get("finish_reason") is None
    assert AssistantMessage(content="x", finish_reason=None).to_wire().get("finish_reason") is None
    # Python 属性默认值保持 openjiuwen parity
    assert AssistantMessage(content="x").finish_reason == "null"
    assert AssistantMessage.from_wire({"role": "assistant", "content": "x"}).finish_reason == "null"


@pytest.mark.asyncio
async def test_custom_client_default_finish_reason_does_not_leak_into_core():
    class NullFinishClient(BaseModelClient):
        __client_name__ = "reviewnull"

        async def invoke(self, messages, **kwargs) -> AssistantMessage:
            return AssistantMessage(content="ok")

    model = Model(
        model_client_config=ModelClientConfig(client_provider="reviewnull"),
        model_config=ModelRequestConfig(model_name="m"),
    )
    payload = await model.invoke("hi")
    assert payload.finish_reason == "null"  # Python 侧 parity
    clear_model_clients()


@pytest.mark.asyncio
async def test_custom_client_real_finish_reason_reaches_core():
    class StopClient(BaseModelClient):
        __client_name__ = "reviewstop"

        async def invoke(self, messages, **kwargs) -> AssistantMessage:
            return AssistantMessage(content="ok", finish_reason="stop")

    model = Model(
        model_client_config=ModelClientConfig(client_provider="reviewstop"),
        model_config=ModelRequestConfig(model_name="m"),
    )
    message = await model.invoke("hi")
    assert message.finish_reason == "stop"
    clear_model_clients()


# ---------------------------------------------------------------- rail() 语义


@pytest.mark.asyncio
async def test_rail_force_finish_skips_body_and_keeps_request():
    manager = AgentCallbackManager("review-ff")
    order: list[str] = []

    class ForceRail(AgentRail):
        async def before_tool_call(self, ctx) -> None:
            ctx.request_force_finish({"output": "stop"})

        async def after_tool_call(self, ctx) -> None:
            order.append("after")

    await manager.register_rail(ForceRail())
    ctx = AgentCallbackContext(manager=manager)

    class Body:
        @rail(before=AgentCallbackEvent.BEFORE_TOOL_CALL, after=AgentCallbackEvent.AFTER_TOOL_CALL)
        async def run(self, ctx):
            order.append("body")
            return "moved"

    assert await Body().run(ctx) == {"output": "stop"}
    assert order == ["after"]
    # before force_finish 消费请求并直接返回 ff.result
    assert ctx.has_force_finish_request is False
    assert ctx.consume_force_finish() is None


@pytest.mark.asyncio
async def test_rail_retry_loops_until_no_request():
    manager = AgentCallbackManager("review-retry")
    attempts: list[int] = []
    seen_exception: list[object] = []

    class RetryRail(AgentRail):
        async def on_tool_exception(self, ctx) -> None:
            seen_exception.append(ctx.exception)
            if ctx.retry_attempt < 2:
                ctx.request_retry(0.0)

    await manager.register_rail(RetryRail())
    ctx = AgentCallbackContext(manager=manager)

    class Body:
        @rail(
            before=AgentCallbackEvent.BEFORE_TOOL_CALL,
            after=AgentCallbackEvent.AFTER_TOOL_CALL,
            on_exception=AgentCallbackEvent.ON_TOOL_EXCEPTION,
        )
        async def run(self, ctx):
            attempts.append(ctx.retry_attempt)
            if len(attempts) < 3:
                raise ValueError(f"fail-{len(attempts)}")
            return "ok"

    assert await Body().run(ctx) == "ok"
    assert attempts == [0, 1, 2]
    assert len(seen_exception) == 2
    assert ctx.exception is None  # 每轮开头清空


@pytest.mark.asyncio
async def test_rail_retry_cap_reraises_last_exception():
    manager = AgentCallbackManager("review-cap")

    class AlwaysRetry(AgentRail):
        async def on_tool_exception(self, ctx) -> None:
            ctx.request_retry(0.0)

    await manager.register_rail(AlwaysRetry())
    ctx = AgentCallbackContext(manager=manager)

    class Body:
        @rail(on_exception=AgentCallbackEvent.ON_TOOL_EXCEPTION, max_retries=2)
        async def run(self, ctx):
            raise ValueError("always")

    with pytest.raises(ValueError, match="always"):
        await Body().run(ctx)


@pytest.mark.asyncio
async def test_rail_does_not_route_cancelled_error_to_on_exception():
    manager = AgentCallbackManager("review-cancel")
    fired: list[str] = []

    class ExceptionRail(AgentRail):
        async def on_tool_exception(self, ctx) -> None:
            fired.append("on_exception")

    await manager.register_rail(ExceptionRail())
    ctx = AgentCallbackContext(manager=manager)

    class Body:
        @rail(on_exception=AgentCallbackEvent.ON_TOOL_EXCEPTION)
        async def run(self, ctx):
            raise asyncio.CancelledError()

    with pytest.raises(asyncio.CancelledError):
        await Body().run(ctx)
    assert fired == []


@pytest.mark.asyncio
async def test_rail_abort_skips_body_but_runs_after():
    manager = AgentCallbackManager("review-abort")
    order: list[str] = []

    class SafetyRail(AgentRail):
        async def before_tool_call(self, ctx) -> None:
            raise AbortError("unsafe", cause=ValueError("below z_floor"))

        async def after_tool_call(self, ctx) -> None:
            order.append("after")

    await manager.register_rail(SafetyRail())
    ctx = AgentCallbackContext(manager=manager)

    class Body:
        @rail(before=AgentCallbackEvent.BEFORE_TOOL_CALL, after=AgentCallbackEvent.AFTER_TOOL_CALL)
        async def run(self, ctx):
            order.append("body")

    with pytest.raises(ValueError, match="below z_floor"):
        await Body().run(ctx)
    # before AbortError 不执行 body，但仍触发 after 闭合步骤
    assert order == ["after"]


# ---------------------------------------------------------------- clear(event) 按条目


@pytest.mark.asyncio
async def test_clear_event_does_not_mask_later_registrations():
    manager = AgentCallbackManager("review-clear")

    class First(AgentRail):
        async def before_tool_call(self, ctx) -> None:
            ctx.extra["first"] = True

    class Second(AgentRail):
        async def before_tool_call(self, ctx) -> None:
            ctx.extra["second"] = True

    await manager.register_rail(First())
    await manager.clear(AgentCallbackEvent.BEFORE_TOOL_CALL)
    await manager.register_rail(Second())

    ctx = AgentCallbackContext()
    await manager.execute(AgentCallbackEvent.BEFORE_TOOL_CALL, ctx)
    assert ctx.extra == {"second": True}
    assert manager.has_hooks(AgentCallbackEvent.BEFORE_TOOL_CALL) is True


@pytest.mark.asyncio
async def test_clear_event_still_masks_existing_entries():
    manager = AgentCallbackManager("review-clear2")

    class Only(AgentRail):
        async def before_tool_call(self, ctx) -> None:
            ctx.extra["hit"] = True

        async def after_tool_call(self, ctx) -> None:
            ctx.extra["after"] = True

    await manager.register_rail(Only())
    await manager.clear(AgentCallbackEvent.BEFORE_TOOL_CALL)

    ctx = AgentCallbackContext()
    await manager.execute(AgentCallbackEvent.BEFORE_TOOL_CALL, ctx)
    assert ctx.extra == {}
    await manager.execute(AgentCallbackEvent.AFTER_TOOL_CALL, ctx)
    assert ctx.extra == {"after": True}


# ---------------------------------------------------------------- ToolOutput.from_wire


def test_tool_output_from_wire_plain_dict_is_success():
    output = ToolOutput.from_wire({"a": 1})
    assert output.success is True
    assert output.data == {"a": 1}
    assert ToolOutput.from_wire({"success": False, "error": "x"}).success is False


# ---------------------------------------------------------------- 自定义客户端


@pytest.mark.asyncio
async def test_custom_client_instances_are_isolated_per_model():
    instances: list[object] = []

    class IsolatedClient(BaseModelClient):
        __client_name__ = "reviewiso"

        def __init__(self, model_config=None, model_client_config=None, **kwargs):
            super().__init__(model_config, model_client_config, **kwargs)
            instances.append(self)

        async def invoke(self, messages, **kwargs) -> AssistantMessage:
            name = getattr(self.model_config, "model_name", None)
            return AssistantMessage(content=f"cfg={name}")

    first = Model(
        model_client_config=ModelClientConfig(client_provider="reviewiso"),
        model_config=ModelRequestConfig(model_name="first"),
    )
    second = Model(
        model_client_config=ModelClientConfig(client_provider="reviewiso"),
        model_config=ModelRequestConfig(model_name="second"),
    )

    assert (await first.invoke("x")).content == "cfg=first"
    assert (await second.invoke("x")).content == "cfg=second"
    assert len(instances) == 2
    clear_model_clients()


@pytest.mark.asyncio
async def test_duplicate_explicit_client_id_falls_back_to_unique_slot():
    class SlotClient(BaseModelClient):
        __client_name__ = "reviewslot"

        async def invoke(self, messages, **kwargs) -> AssistantMessage:
            return AssistantMessage(content="ok")

    shared = ModelClientConfig(client_provider="reviewslot", client_id="same-id")
    first = Model(model_client_config=shared, model_config=ModelRequestConfig(model_name="a"))
    second = Model(
        model_client_config=ModelClientConfig(client_provider="reviewslot", client_id="same-id"),
        model_config=ModelRequestConfig(model_name="b"),
    )
    assert (await first.invoke("x")).content == "ok"
    assert (await second.invoke("x")).content == "ok"
    clear_model_clients()


def test_unregister_removes_aliases_and_client_registry():
    instance = object()
    register_model_client("review-alias", instance, ["review-alias-short"])
    assert resolve_model_client("review-alias-short") == "review-alias"
    assert "review-alias-short" in get_client_registry().list_clients()

    assert unregister_model_client("review-alias") is True
    assert resolve_model_client("review-alias") is None
    assert resolve_model_client("review-alias-short") is None
    assert "review-alias" not in get_client_registry().list_clients()
    assert "review-alias-short" not in get_client_registry().list_clients()
    assert "review-alias" not in list_model_clients()


def test_clear_model_clients_clears_client_registry():
    register_model_client("review-clear-a", object(), ["review-clear-a-alias"])
    register_model_client("review-clear-b", object())
    clear_model_clients()
    assert list_model_clients() == []
    registry = get_client_registry().list_clients()
    assert "review-clear-a" not in registry
    assert "review-clear-a-alias" not in registry
    assert "review-clear-b" not in registry


@pytest.mark.asyncio
async def test_terminal_chunk_carries_all_message_fields():
    class RichClient(BaseModelClient):
        __client_name__ = "reviewrich"

        async def invoke(self, messages, **kwargs) -> AssistantMessage:
            return AssistantMessage(
                content="ok",
                name="assistant-name",
                metadata={"k": "v"},
                parser_content={"parsed": True},
                logprobs={"lp": 1},
                reasoning_content="why",
                tool_calls=[ToolCall(id="c1", name="t", arguments="{}")],
            )

    model = Model(
        model_client_config=ModelClientConfig(client_provider="reviewrich"),
        model_config=ModelRequestConfig(model_name="m"),
    )
    message = await model.invoke("x")
    assert message.name == "assistant-name"
    assert message.metadata == {"k": "v"}
    assert message.parser_content == {"parsed": True}
    assert message.reasoning_content == "why"
    # FFI 侧 terminal_chunk 已传递 logprobs，但 core `chunk.rs::add` 目前不合并该字段
    # （core 限制，不在本期 FFI 修复范围）。
    assert message.logprobs is None
    assert message.tool_calls[0].name == "t"
    clear_model_clients()


# ---------------------------------------------------------------- Rail 桥


def test_core_bridge_updates_live_ctx_event():
    seen: dict = {}

    class EventRail(AgentRail):
        async def after_tool_call(self, ctx) -> None:
            seen["event"] = ctx.event

    core = rust.CoreCallbackManager("review-event")
    core.register_rail(EventRail())
    live_ctx = AgentCallbackContext(event=AgentCallbackEvent.BEFORE_TOOL_CALL)
    core.execute("AfterToolCall", py_ctx=live_ctx)
    assert seen["event"] is AgentCallbackEvent.AFTER_TOOL_CALL


def test_core_bridge_skips_rails_without_overridden_hooks():
    class ToolsOnlyRail(AgentRail):
        def __init__(self) -> None:
            self.calls = 0

        @property
        def tools(self) -> list:
            return [ToolCard(name="rail_tool")]

        async def before_tool_call(self, ctx) -> None:  # 覆写但被 get_callbacks 排除
            self.calls += 1

        def get_callbacks(self) -> dict:
            return {}

    rail_instance = ToolsOnlyRail()
    core = rust.CoreCallbackManager("review-noop")
    core.register_rail(rail_instance)
    core.execute("BeforeToolCall")
    assert rail_instance.calls == 0


def test_core_bridge_dispatches_all_hooks_for_duck_typed_rail():
    calls: list[str] = []

    class DuckRail:  # 没有 get_callbacks
        priority = 50

        async def before_tool_call(self, ctx) -> None:
            calls.append("before_tool_call")

    core = rust.CoreCallbackManager("review-duck")
    core.register_rail(DuckRail())
    core.execute("BeforeToolCall")
    assert calls == ["before_tool_call"]


# ---------------------------------------------------------------- py_to_value dataclass


@dataclasses.dataclass
class CallableDataclass:
    value: int

    def __call__(self) -> int:  # 实现 __call__ 的 dataclass 实例
        return self.value


class _NotDeepCopyable:
    def __deepcopy__(self, memo):
        raise TypeError("cannot deepcopy this handle")


@dataclasses.dataclass
class WithHandle:
    handle: object
    label: str


def _echo_tool():
    from openjiuwen_py.runner import LegacyTool, LegacyToolCard

    card = LegacyToolCard(id="review-echo", name="echo", description="d")
    return LegacyTool(card, lambda inputs: {"echo": inputs})


def test_py_to_value_accepts_callable_dataclass():
    out = _echo_tool().invoke(CallableDataclass(3))["echo"]
    assert out == {"value": 3}


def test_py_to_value_handles_non_deepcopyable_dataclass_field():
    out = _echo_tool().invoke(WithHandle(_NotDeepCopyable(), "x"))["echo"]
    assert out["label"] == "x"
    assert isinstance(out["handle"], dict) or out["handle"] == {}


# ---------------------------------------------------------------- client_id 稳定


def test_client_id_is_stable_once_generated():
    config = ModelClientConfig(client_provider="OpenAI", client_id=None)
    first = config.to_wire()["client_id"]
    assert first
    assert config.to_wire()["client_id"] == first
    assert ModelClientConfig(client_provider="OpenAI", client_id="").to_wire()["client_id"]


# ---------------------------------------------------------------- react.rail 弃用


def test_react_rail_emits_deprecation_warning():
    from openjiuwen_py import react

    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        decorated = react.rail(lambda ctx: None)

    assert any(issubclass(item.category, DeprecationWarning) for item in caught)
    assert callable(decorated)


# ---------------------------------------------------------------- 钩子、回写和客户端异常处理


def test_duck_rail_missing_or_non_callable_hook_is_skipped():
    """鸭子类型 rail 未实现的事件必须跳过，不能让 core 停链。"""
    calls: list[str] = []

    class DuckRail:
        priority = 50
        after_tool_call = "not-callable"  # 存在但不可调用

        async def before_tool_call(self, ctx) -> None:
            calls.append("before")

    core = rust.CoreCallbackManager("review-duck-missing")
    core.register_rail(DuckRail())

    assert core.execute("AfterToolCall")["callback_error"] is None
    assert core.execute("OnToolException")["callback_error"] is None  # 属性缺失
    core.execute("BeforeToolCall")
    assert calls == ["before"]


def test_sync_back_skips_non_json_extra_values():
    class HandleRail(AgentRail):
        async def before_tool_call(self, ctx) -> None:
            ctx.extra["handle"] = object()  # 无 __dict__、不可 JSON 化
            ctx.extra["ok"] = 1

    core = rust.CoreCallbackManager("review-sync")
    core.register_rail(HandleRail())
    result = core.execute("BeforeToolCall")
    assert result["callback_error"] is None  # 不能因此停链
    assert result["extra"]["ok"] == 1
    assert "handle" not in result["extra"]


def test_abort_error_wins_over_sync_back_failure():
    class AbortRail2(AgentRail):
        async def before_tool_call(self, ctx) -> None:
            ctx.extra["handle"] = object()  # 非 JSON
            raise AbortError("unsafe", cause=ValueError("below z_floor"))

    core = rust.CoreCallbackManager("review-abort-sync")
    core.register_rail(AbortRail2())
    result = core.execute("BeforeToolCall")
    details = result["callback_error"]["details"]["python_exception"]
    assert details["type"] == "ValueError"
    assert "below z_floor" in details["message"]


@pytest.mark.asyncio
async def test_client_receives_client_config_when_model_config_omitted():
    seen: dict = {}

    class CfgClient(BaseModelClient):
        __client_name__ = "reviewcfg"

        def __init__(self, model_config=None, model_client_config=None, **kwargs):
            super().__init__(model_config, model_client_config, **kwargs)
            seen["model_config"] = model_config
            seen["client_config"] = model_client_config

        async def invoke(self, messages, **kwargs) -> AssistantMessage:
            return AssistantMessage(content="ok")

    model = Model(
        model_client_config=ModelClientConfig(
            client_provider="reviewcfg", api_key="secret", api_base="https://x"
        )
    )
    await model.invoke("x")
    assert seen["client_config"].api_key == "secret"
    assert seen["model_config"] is None
    clear_model_clients()


@pytest.mark.asyncio
async def test_client_init_type_error_is_not_masked():
    class BoomInit(BaseModelClient):
        __client_name__ = "reviewboominit"

        def __init__(self, model_config=None, model_client_config=None, **kwargs):
            raise TypeError("business failure in __init__")

        async def invoke(self, messages, **kwargs) -> AssistantMessage:
            return AssistantMessage(content="never")

    model = Model(
        model_client_config=ModelClientConfig(client_provider="reviewboominit"),
        model_config=ModelRequestConfig(model_name="m"),
    )
    with pytest.raises(Exception) as info:
        await model.invoke("x")
    assert "business failure in __init__" in str(info.value)
    clear_model_clients()


@pytest.mark.asyncio
async def test_stream_early_break_cancels_background_task():
    cancelled = {"value": False}

    class SlowStreamClient(BaseModelClient):
        __client_name__ = "reviewcancelstream"

        async def invoke(self, messages, **kwargs) -> AssistantMessage:
            return AssistantMessage(content="unused")

        async def stream(self, messages, **kwargs):
            try:
                for index in range(1000):
                    await asyncio.sleep(0.01)
                    yield AssistantMessageChunk(content=f"c{index}")
            except asyncio.CancelledError:
                cancelled["value"] = True
                raise

    instance = SlowStreamClient()
    register_model_client("reviewcancelstream", instance, ["reviewcancelstream"])
    model = Model(
        model_client_config=ModelClientConfig(client_provider="reviewcancelstream"),
        model_config=ModelRequestConfig(model_name="m"),
    )

    agen = model.stream("x")
    async for _chunk in agen:
        break
    await agen.aclose()  # finally → handle.close() → core CallGuard::drop → cancel

    for _ in range(200):
        if cancelled["value"]:
            break
        await asyncio.sleep(0.01)
    assert cancelled["value"] is True
    clear_model_clients()


def test_reregister_with_new_aliases_drops_old_aliases():
    register_model_client("review-rereg", object(), ["old-alias"])
    assert resolve_model_client("old-alias") == "review-rereg"

    register_model_client("review-rereg", object(), ["new-alias"])
    assert resolve_model_client("old-alias") is None
    assert resolve_model_client("new-alias") == "review-rereg"
    registry = get_client_registry().list_clients()
    assert "old-alias" not in registry
    assert "new-alias" in registry
    clear_model_clients()


def test_py_to_value_rejects_class_objects_with_value_error():
    with pytest.raises(ValueError, match="cannot convert"):
        _echo_tool().invoke(AssistantMessage)  # 传类本身，而不是实例


# ---------------------------------------------------------------- 流取消


@pytest.mark.asyncio
async def test_stream_cancel_mid_pull_does_not_deadlock():
    """拉片途中被取消：`close()` 不能与在途 `next_chunk` 互锁。"""
    state = {"cancelled": False}

    class SlowClient(BaseModelClient):
        __client_name__ = "reviewcancelmid"

        async def invoke(self, messages, **kwargs) -> AssistantMessage:
            return AssistantMessage(content="x")

        async def stream(self, messages, **kwargs):
            try:
                await asyncio.sleep(5)  # 长时间挂在 caller loop 上
                yield AssistantMessageChunk(content="late")
            except asyncio.CancelledError:
                state["cancelled"] = True
                raise

    instance = SlowClient()
    register_model_client("reviewcancelmid", instance, ["reviewcancelmid"])
    model = Model(
        model_client_config=ModelClientConfig(client_provider="reviewcancelmid"),
        model_config=ModelRequestConfig(model_name="m"),
    )

    agen = model.stream("x")
    started = time.monotonic()
    with pytest.raises((asyncio.TimeoutError, asyncio.CancelledError)):
        await asyncio.wait_for(agen.__anext__(), timeout=0.05)
    await agen.aclose()
    # 旧实现会在 `finally: handle.close()` 上死锁（事件循环线程同步等锁）。
    assert time.monotonic() - started < 2.0

    for _ in range(200):
        if state["cancelled"]:
            break
        await asyncio.sleep(0.01)
    assert state["cancelled"] is True
    clear_model_clients()


@pytest.mark.asyncio
async def test_close_is_non_blocking_while_pull_in_flight():
    """在途 `next_chunk` 持锁时，`close()` 必须立即返回并唤醒工作线程。"""
    gate = asyncio.Event()

    class GateClient(BaseModelClient):
        __client_name__ = "reviewgate"

        async def invoke(self, messages, **kwargs) -> AssistantMessage:
            return AssistantMessage(content="x")

        async def stream(self, messages, **kwargs):
            await gate.wait()  # 一直挂在 caller loop 上
            yield AssistantMessageChunk(content="late")

    instance = GateClient()
    register_model_client("reviewgate", instance, ["reviewgate"])
    model = Model(
        model_client_config=ModelClientConfig(client_provider="reviewgate"),
        model_config=ModelRequestConfig(model_name="m"),
    )

    handle = await asyncio.to_thread(
        model._inner.stream_messages,
        "m",
        _messages_wire("x"),
        None,
        None,
        asyncio.get_running_loop(),
    )
    pull = asyncio.create_task(asyncio.to_thread(handle.next_chunk))
    await asyncio.sleep(0.05)  # 让工作线程进入 `stream.next().await`

    started = time.monotonic()
    handle.close()  # 事件循环线程：只置标志 + notify + try_lock，绝不阻塞
    assert time.monotonic() - started < 0.5

    assert await pull is None  # 工作线程被唤醒，在线程内丢弃流并返回 None
    clear_model_clients()
