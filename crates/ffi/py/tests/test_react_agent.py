"""ReActAgent 的会话、工具派发和回调契约。"""

from __future__ import annotations

import asyncio
import dataclasses
import time

import pytest

from openjiuwen_py.common import get_client_registry
from openjiuwen_py.model import (
    AssistantMessage,
    BaseModelClient,
    Model,
    ModelClientConfig,
    ModelRequestConfig,
    ToolCall,
    UserMessage,
    unregister_model_client,
)
from openjiuwen_py.session import Session, VersioningManager, build_backend, create_agent_session
from openjiuwen_py.single_agent import (
    AbortError,
    AbilityManager,
    AgentCallbackContext,
    AgentCallbackEvent,
    AgentCallbackManager,
    AgentCard,
    AgentRail,
    ForceFinishRequest,
    ReActAgent,
    ReActAgentConfig,
    RetryRequest,
    rail,
)
from openjiuwen_py.tool import LocalFunction, Tool, ToolCard, ValidationError


@dataclasses.dataclass
class _ToolOutput:
    success: bool
    data: dict | None = None
    error: str | None = None


@dataclasses.dataclass
class _LiveTraceEntry:
    step: int
    closed: bool = False
    error: str | None = None


class _ScriptedModel:
    """鸭子类型脚本化模型，用于确定性驱动 ReActAgent.invoke / stream。"""

    def __init__(self, replies: list[AssistantMessage]) -> None:
        self._replies = list(replies)
        self.seen_messages: list[list] = []

    async def invoke(self, messages, **_kwargs):
        self.seen_messages.append(list(messages))
        if self._replies:
            return self._replies.pop(0)
        return AssistantMessage(content="done")

    async def stream(self, messages, **_kwargs):
        from openjiuwen_py.model import AssistantMessageChunk

        msg = await self.invoke(messages)
        yield AssistantMessageChunk(
            content=msg.content or "",
            tool_calls=msg.tool_calls,
            finish_reason="stop",
        )


@pytest.mark.asyncio
async def test_prompt_builder_section_add_and_remove_none_semantics():
    """显式验证 skill_rail.py:110：`add_prompt_builder_section(name, None, priority=90)` 移除 section。"""
    agent = ReActAgent(AgentCard(id="pb-1", name="pb-1", description=""))
    agent.configure(ReActAgentConfig(prompt_template=[{"role": "system", "content": "base-system"}]))

    agent.add_prompt_builder_section("jiuwensymbiosis.skill_discovery", "use list_skill first", priority=90)
    assert agent.prompt_builder.has_section("jiuwensymbiosis.skill_discovery") is True
    assert "use list_skill first" in agent.prompt_builder.build()

    agent.add_prompt_builder_section("jiuwensymbiosis.skill_discovery", None, priority=90)
    assert agent.prompt_builder.has_section("jiuwensymbiosis.skill_discovery") is False
    assert "use list_skill first" not in agent.prompt_builder.build()
    assert "base-system" in agent.prompt_builder.build()


@pytest.mark.asyncio
async def test_session_async_lifecycle_and_versioning_fork_contract():
    """create_agent_session 返回 Session，pre_run/post_run 原生异步且 VersioningManager.fork 返回 str。"""
    session = create_agent_session(session_id="turn", envs={"mode": "test"}, card=AgentCard(id="robot"))
    assert isinstance(session, Session)
    assert session.get_session_id() == "turn"
    assert session.get_agent_id() == "robot"
    assert session.get_env("mode") == "test"
    await session.pre_run()
    await session.post_run()

    vm = VersioningManager(session, build_backend(session.get_session_id()))
    forked_id = await vm.fork()
    assert isinstance(forked_id, str)
    assert len(forked_id) > 0


@pytest.mark.asyncio
async def test_tool_isolation_strict_signature_and_no_host_call_id():
    """严格签名函数不收到 _ojw_host_tool_call_id，且两 Agent 同名工具严格隔离。"""
    seen_kwargs: list[dict] = []

    def strict_move(x: float) -> _ToolOutput:
        seen_kwargs.append({"x": x})
        return _ToolOutput(True, data={"moved": x})

    card = ToolCard(
        name="move",
        description="move robot",
        input_params={"type": "object", "properties": {"x": {"type": "number"}}, "required": ["x"]},
    )
    tool_a = LocalFunction(card=card, func=strict_move)

    agent_a = ReActAgent(AgentCard(id="a", name="a", description=""))
    agent_a.ability_manager.add_ability(tool_a.card, tool_a)
    # 卡片对象身份保留（skill_rail.py:108 `current.get(card.name) is card`）
    assert agent_a.ability_manager.list()[0] is tool_a.card

    agent_b = ReActAgent(AgentCard(id="b", name="b", description=""))
    # agent_b 未注册 move，不可调用 agent_a 的工具
    ctx_b = AgentCallbackContext(agent=agent_b)
    res_b = await agent_b.ability_manager.execute(
        ctx_b,
        [ToolCall(id="tc-b", name="move", arguments='{"x": 1.0}')],
    )
    assert res_b[0][0] is None
    assert "not found" in str(res_b[0][1].content).lower()

    # 通过 Rust ReActAgent.invoke 调用 strict_move：不会因 _ojw_host_tool_call_id 报 TypeError
    model = _ScriptedModel(
        [
            AssistantMessage(
                content="",
                tool_calls=[ToolCall(id="tc-1", name="move", arguments='{"x": 2.5}')],
            ),
            AssistantMessage(content="moved ok"),
        ]
    )
    agent_a.set_llm(model)
    out = await agent_a.invoke({"query": "move"})
    assert out["output"] == "moved ok"
    assert seen_kwargs == [{"x": 2.5}]

    await agent_a.close()
    assert agent_a.ability_manager.list() == []


@pytest.mark.asyncio
async def test_live_invoke_state_context_injection_and_error_separation():
    """活 Python 对象跨事件传递、pop 生效、BeforeModelCall 注入进入当轮请求、业务失败不触发 on_tool_exception。"""
    events: list[str] = []
    seen_identities: list[object] = []
    seen_tool_results: list[object] = []

    class LiveRail(AgentRail):
        priority = 90

        async def before_invoke(self, ctx) -> None:
            events.append("before_invoke")
            ctx.extra["trace_obj"] = _LiveTraceEntry(step=1)
            ctx.extra["one_shot"] = "consume-me"

        async def before_model_call(self, ctx) -> None:
            events.append("before_model_call")
            entry = ctx.extra.get("trace_obj")
            assert isinstance(entry, _LiveTraceEntry)
            seen_identities.append(entry)
            if len(seen_identities) == 1:
                assert ctx.extra.pop("one_shot") == "consume-me"
                await ctx.context.add_messages([UserMessage(content="[visual-feedback]")])
            else:
                assert "one_shot" not in ctx.extra

        async def on_tool_exception(self, ctx) -> None:
            events.append("on_tool_exception")

        async def after_tool_call(self, ctx) -> None:
            events.append("after_tool_call")
            seen_tool_results.append(ctx.inputs.tool_result)
            ctx.extra["trace_obj"].closed = True

        async def after_invoke(self, ctx) -> None:
            events.append("after_invoke")
            assert ctx.extra["trace_obj"].closed is True

    def robot_tool(action: str) -> _ToolOutput:
        return _ToolOutput(success=False, data={"dispatched": False}, error="bad action")

    card = ToolCard(name="robot_control", input_params={"properties": {"action": {"type": "string"}}})
    agent = ReActAgent(AgentCard(id="live-1", name="live-1", description=""))
    agent.ability_manager.add_ability(card, LocalFunction(card=card, func=robot_tool))

    model = _ScriptedModel(
        [
            AssistantMessage(
                content="",
                tool_calls=[ToolCall(id="tc-biz", name="robot_control", arguments='{"action": "bad"}')],
            ),
            AssistantMessage(content="handled"),
        ]
    )
    agent.set_llm(model)
    await agent.register_rail(LiveRail())

    res = await agent.invoke({"query": "go"})
    assert res["output"] == "handled"
    # BeforeModelCall 注入消息进入第一轮模型请求且仅出现一次
    first_round_contents = [m.content for m in model.seen_messages[0]]
    assert first_round_contents.count("[visual-feedback]") == 1
    # 同一个活 dataclass 实例贯穿跨事件
    assert seen_identities[0] is seen_identities[1]
    # ToolOutput 保真透传到 after_tool_call，且正常返回 ToolOutput(success=False) 绝不触发 on_tool_exception
    assert isinstance(seen_tool_results[0], _ToolOutput)
    assert seen_tool_results[0].success is False
    assert "on_tool_exception" not in events
    assert events == [
        "before_invoke",
        "before_model_call",
        "after_tool_call",
        "before_model_call",
        "after_invoke",
    ]


@pytest.mark.asyncio
async def test_abort_error_and_exception_sharing_across_multiple_rails():
    """SafetyRail 抛出 AbortError -> 0 次执行、1 次 on_tool_exception、1 次 after_tool_call，多 Rail 共享同一异常对象。"""
    tool_runs = 0
    seen_excs: list[object] = []

    class SafetyRail(AgentRail):
        priority = 80

        async def before_tool_call(self, ctx) -> None:
            raise AbortError("blocked", cause=ValueError("z_floor violated"))

    class ObserverA(AgentRail):
        priority = 70

        async def on_tool_exception(self, ctx) -> None:
            seen_excs.append(("A:exc", ctx.exception))

        async def after_tool_call(self, ctx) -> None:
            seen_excs.append(("A:after", ctx.exception))

    class ObserverB(AgentRail):
        priority = 60

        async def on_tool_exception(self, ctx) -> None:
            seen_excs.append(("B:exc", ctx.exception))

    def move_arm() -> _ToolOutput:
        nonlocal tool_runs
        tool_runs += 1
        return _ToolOutput(True)

    card = ToolCard(name="move_arm", description="move", input_params={"type": "object"})
    agent = ReActAgent(AgentCard(id="ab-1", name="ab-1", description=""))
    agent.ability_manager.add_ability(card, LocalFunction(card=card, func=move_arm))
    agent.set_llm(
        _ScriptedModel(
            [
                AssistantMessage(
                    content="",
                    tool_calls=[ToolCall(id="tc-safe", name="move_arm", arguments="{}")],
                ),
                AssistantMessage(content="safe fallback"),
            ]
        )
    )
    await agent.register_rail(SafetyRail())
    await agent.register_rail(ObserverA())
    await agent.register_rail(ObserverB())

    out = await agent.invoke({"query": "lower arm"})
    assert out["output"] == "safe fallback"
    assert tool_runs == 0
    assert [tag for tag, _ in seen_excs] == ["A:exc", "B:exc", "A:after"]
    assert isinstance(seen_excs[0][1], ValueError)
    assert seen_excs[0][1] is seen_excs[1][1] is seen_excs[2][1]


@pytest.mark.asyncio
async def test_local_function_pre_dispatch_vs_in_body_type_error_and_timeout():
    """缺参绑定失败 dispatched=False (0 次执行)，函数体内 TypeError dispatched=True (1 次执行)，阻塞同步工具按时超时。"""
    body_runs = 0

    def strict_fn(required_arg: int) -> int:
        nonlocal body_runs
        body_runs += 1
        if required_arg < 0:
            raise TypeError("in-body type error")
        return required_arg * 2

    card = ToolCard(name="strict_fn", input_params={"properties": {"required_arg": {"type": "integer"}}})
    tool = LocalFunction(card=card, func=strict_fn)

    with pytest.raises(TypeError) as missing_exc:
        await tool.invoke({})
    assert body_runs == 0
    assert getattr(missing_exc.value, "_ojw_dispatched", None) is False

    with pytest.raises(TypeError) as body_exc:
        await tool.invoke({"required_arg": -1})
    assert body_runs == 1
    assert getattr(body_exc.value, "_ojw_dispatched", None) is True

    # 阻塞同步工具受 timeout 约束按时返回超时
    def slow_sync() -> str:
        time.sleep(0.15)
        return "late"

    slow_card = ToolCard(
        name="slow_sync",
        description="",
        input_params={"type": "object"},
        properties={"resilience": {"timeout_s": 0.03}},
    )
    agent = ReActAgent(AgentCard(id="to-1", name="to-1", description=""))
    agent.ability_manager.add_ability(slow_card, LocalFunction(card=slow_card, func=slow_sync))
    start = time.monotonic()
    res = await agent.ability_manager.execute(
        AgentCallbackContext(agent=agent),
        [ToolCall(id="tc-to", name="slow_sync", arguments="{}")],
    )
    elapsed = time.monotonic() - start
    assert elapsed < 0.12
    assert res[0][0] is None
    assert "timed out" in str(res[0][1].content).lower()


@pytest.mark.asyncio
async def test_rail_retry_history_and_model_registry():
    """ForceFinishRequest/RetryRequest、@rail retry_history、Model._client、output_parser、register_client。"""
    ff = ForceFinishRequest(result={"ok": True})
    assert ff.result == {"ok": True}
    assert ff["result"] == {"ok": True}
    rr = RetryRequest(delay_seconds=0.5, reason="transient")
    assert rr.delay_seconds == 0.5 and rr.reason == "transient"
    assert rr.get("delay_seconds") == 0.5

    # @rail retry skips after on non-terminal attempts & populates retry_history + rail_events
    after_count = 0
    attempts = 0

    class RetryOnceRail(AgentRail):
        async def on_tool_exception(self, ctx) -> None:
            if ctx.retry_attempt == 0:
                ctx.request_retry(0.0, reason="once")

        async def after_tool_call(self, ctx) -> None:
            nonlocal after_count
            after_count += 1

    mgr = AgentCallbackManager("retry-history")
    await mgr.register_rail(RetryOnceRail())
    ctx = AgentCallbackContext(manager=mgr)

    class Runner:
        @rail(
            before=AgentCallbackEvent.BEFORE_TOOL_CALL,
            after=AgentCallbackEvent.AFTER_TOOL_CALL,
            on_exception=AgentCallbackEvent.ON_TOOL_EXCEPTION,
        )
        async def call(self, ctx):
            nonlocal attempts
            attempts += 1
            if attempts == 1:
                raise RuntimeError("boom")
            return "recovered"

    assert Runner.call.rail_events == (
        AgentCallbackEvent.BEFORE_TOOL_CALL,
        AgentCallbackEvent.AFTER_TOOL_CALL,
        AgentCallbackEvent.ON_TOOL_EXCEPTION,
    )
    assert await Runner().call(ctx) == "recovered"
    assert attempts == 2
    assert after_count == 1
    assert len(ctx.retry_history) == 1
    assert ctx.invoke_start_time is not None

    # 注册的客户端实例和输出解析器共同处理模型响应。
    registry = get_client_registry()
    provider_name = "mock_output_parser"
    try:
        @registry.register_client(provider_name, "llm")
        class _MockClient(BaseModelClient):
            def __init__(self, model_config=None, model_client_config=None):
                super().__init__(model_config, model_client_config)
                self.calls = 0

            async def invoke(self, messages, **kwargs):
                self.calls += 1
                return AssistantMessage(content='{"answer": 42}')

        m = Model(
            model_client_config=ModelClientConfig(
                client_provider=provider_name,
                api_key="k",
                api_base="http://localhost",
            ),
            model_config=ModelRequestConfig(model_name="mock-m"),
        )
        assert isinstance(m._client, _MockClient)

        class _DictParser:
            def parse(self, text: str):
                import json

                return json.loads(text)

        reply = await m.invoke("hi", output_parser=_DictParser())
        assert m._client.calls == 1  # 同一个 _client 实例被 core 派发
        assert reply.parser_content == {"answer": 42}
    finally:
        unregister_model_client(f"llm_{provider_name}")


def _probe_card(name="probe", **kwargs):
    return ToolCard(name=name, input_params={"properties": {"x": {"type": "integer"}}}, **kwargs)


def _call(n, name="probe"):
    return ToolCall(id=str(n), name=name, arguments='{"x": %d}' % n)


def _agent_with_calls(*calls):
    agent = ReActAgent(AgentCard(name="review"))
    replies = [AssistantMessage(content="", tool_calls=list(calls))] if calls else []
    agent.set_llm(_ScriptedModel(replies + [AssistantMessage(content="done")]))
    return agent


async def test_parallel_calls_preserve_identity_and_merge_in_model_order():
    import contextvars

    active = contextvars.ContextVar("active")
    release = asyncio.Event()
    seen = {}
    merged = []

    class Observer(AgentRail):
        async def before_tool_call(self, ctx):
            key = ctx.inputs.tool_call["id"]
            active.set(key)
            ctx.extra["key"] = key
            ctx.extra.pop("remove", None)
            if key == "1":
                await asyncio.wait_for(release.wait(), 1)

        async def before_invoke(self, ctx):
            ctx.extra["remove"] = object()

        async def after_tool_call(self, ctx):
            key = ctx.inputs.tool_call["id"]
            seen[key] = (ctx.inputs.tool_result, ctx.extra["key"], active.get())
            if key == "2":
                release.set()

        async def after_invoke(self, ctx):
            merged.append((ctx.extra["key"], "remove" in ctx.extra))

    async def probe(x):
        return [x, active.get()]

    agent = _agent_with_calls(_call(1), _call(2))
    agent.ability_manager.add_tool(LocalFunction(_probe_card(), probe))
    await agent.register_rail(Observer())
    await agent.invoke("test")
    assert seen == {"1": ([1, "1"], "1", "1"), "2": ([2, "2"], "2", "2")}
    assert merged == [("2", False)]


@pytest.mark.parametrize("bad_field", ["inputs", "force_finish"])
async def test_invalid_control_writeback_stops_tool(bad_field):
    calls = []

    class Invalid(AgentRail):
        async def before_tool_call(self, ctx):
            if bad_field == "inputs":
                ctx.inputs.tool_call["arguments"] = object()
            else:
                ctx.request_force_finish(object())

    agent = _agent_with_calls(_call(1))
    agent.ability_manager.add_tool(LocalFunction(_probe_card(), lambda x: calls.append(x)))
    await agent.register_rail(Invalid())
    with pytest.raises((ValueError, TypeError)):
        await agent.invoke("test")
    assert calls == []


async def test_manager_callback_controls_both_paths_and_stage_is_cleared():
    from openjiuwen_py import _rust

    seen, runs = [], []
    agent = _agent_with_calls(_call(1), _call(2))
    agent.configure(ReActAgentConfig(parallel_tool_calls=False))
    agent.ability_manager.add_tool(LocalFunction(_probe_card(), lambda x: runs.append(x)))

    async def reject(ctx):
        if len(seen) < 2:
            raise AbortError("rejected")

    async def observe(ctx):
        seen.append(ctx.extra.get("openjiuwen.tool_stage"))

    manager = agent.agent_callback_manager
    await manager.register_callback(AgentCallbackEvent.BEFORE_TOOL_CALL, reject)
    await manager.register_callback(AgentCallbackEvent.AFTER_TOOL_CALL, observe)
    pending = _rust.pending_python_exceptions()
    await agent.ability_manager.execute(AgentCallbackContext(agent=agent), _call(1))
    await agent.invoke("test")
    assert runs == [2]
    assert seen == ["before_tool_abort", "before_tool_abort", None]
    assert _rust.pending_python_exceptions() == pending
    await manager.clear(AgentCallbackEvent.BEFORE_TOOL_CALL)
    await manager.unregister(AgentCallbackEvent.AFTER_TOOL_CALL, observe)
    assert not manager.has_hooks(AgentCallbackEvent.BEFORE_TOOL_CALL)
    agent.set_llm(_ScriptedModel([AssistantMessage(content="", tool_calls=[_call(3)])]))
    await agent.invoke("again")
    assert runs == [2, 3]
    assert len(seen) == 3


async def test_explicit_session_stream_reuse_and_contextvars():
    import contextvars

    marker = contextvars.ContextVar("marker", default=None)
    seen = []

    class Observer(AgentRail):
        async def before_model_call(self, ctx):
            seen.append((marker.get(), ctx.session))

    session = create_agent_session()
    await session.pre_run()
    agent = _agent_with_calls()
    await agent.register_rail(Observer())
    for i in range(2):
        marker.set(i)
        chunks = [item async for item in agent.stream("test", session)]
        assert any(item["type"] == "answer" for item in chunks)
    await session.post_run()
    assert seen == [(0, session), (1, session)]


async def test_unregister_rail_removes_owned_tool_from_both_paths():
    runs = []

    class Owner(AgentRail):
        tools = [LocalFunction(_probe_card(), lambda x: runs.append(x))]

    agent = _agent_with_calls(_call(1))
    rail_obj = Owner()
    await agent.register_rail(rail_obj)
    assert await agent.unregister_rail(rail_obj) is agent
    assert await agent.unregister_rail(rail_obj) is agent
    assert not agent.ability_manager.list()
    assert not agent._rust.list_abilities()
    await agent.invoke("test")
    assert not runs


async def test_resource_serialization_and_force_finish_in_direct_batches():
    active = 0
    peak = 0
    calls = []

    async def probe(x):
        nonlocal active, peak
        calls.append(x)
        active += 1
        peak = max(peak, active)
        await asyncio.sleep(0.01)
        active -= 1
        return x

    agent = _agent_with_calls()
    for name in ["a", "b"]:
        card = _probe_card(name, properties={"resource_key": "shared"})
        agent.ability_manager.add_tool(LocalFunction(card, probe))
    ctx = AgentCallbackContext(agent=agent)
    batch = [_call(1, "a"), _call(2, "b")]
    await agent.ability_manager.execute(ctx, batch)
    assert peak == 1

    async def stop(tool_ctx):
        tool_ctx.request_force_finish({"output": "stop"})

    await agent.agent_callback_manager.register_callback(AgentCallbackEvent.BEFORE_TOOL_CALL, stop)
    result = await agent.ability_manager.execute(ctx, batch, parallel_tool_calls=False)
    assert calls == [1, 2]
    assert len(result) == 1 and result[0][0] == {"output": "stop"}
    assert result[0][1].content == str(result[0][0])
    assert result[0][1].tool_call_id == "1"
    assert ctx.consume_force_finish().result == {"output": "stop"}


async def test_managed_schema_validation_and_sync_timeout():
    import threading

    calls = []
    release = threading.Event()
    finished = threading.Event()

    def probe(x=10):
        calls.append(x)
        release.wait(2)
        finished.set()

    card = ToolCard(name="probe", timeout_ms=30, input_params={
        "type": "object", "required": ["x"], "properties": {"x": {"type": "integer", "minimum": 5}}
    })
    agent = _agent_with_calls(_call(1), _call(6))
    agent.ability_manager.add_tool(LocalFunction(card, probe))
    missing = ToolCall(id="missing", name="probe", arguments="{}")
    result = await agent.ability_manager.execute(AgentCallbackContext(agent=agent), missing)
    assert result[0][0] is None and calls == []
    try:
        await agent.invoke("test")
        assert calls == [6] and not finished.is_set()
    finally:
        release.set()
    assert await asyncio.to_thread(finished.wait, 1)


@pytest.mark.parametrize("stream", [False, True])
async def test_prompt_read_and_reentrant_mutation_in_callback(stream):
    observed = []
    agent = _agent_with_calls()
    agent.add_prompt_builder_section("marker", "visible in callback")

    async def check(ctx):
        observed.append(ctx.agent.prompt_builder.build())
        try:
            ctx.agent.add_prompt_builder_section("marker", "invalid")
        except RuntimeError as exc:
            observed.append(str(exc))
        try:
            await ctx.agent.invoke("recursive")
        except RuntimeError as exc:
            observed.append(str(exc))

    await agent.agent_callback_manager.register_callback(AgentCallbackEvent.BEFORE_MODEL_CALL, check)
    if stream:
        assert [chunk async for chunk in agent.stream("test")]
    else:
        await agent.invoke("test")
    assert "visible in callback" in observed[0]
    assert "running" in observed[1]
    assert "cannot invoke itself" in observed[2]
    assert agent.prompt_builder.get_section("marker")[0] == "visible in callback"


async def test_optional_none_default_is_distinct_from_bad_input():
    agent = _agent_with_calls()
    schema = {"type": "object", "properties": {"x": {"type": "number", "default": None}}}
    calls = []
    agent.ability_manager.add_tool(LocalFunction(
        ToolCard(name="probe", input_params=schema), lambda x: calls.append(x)
    ))
    ctx = AgentCallbackContext(agent=agent)
    for args in ("{}", '{"x":null}', '{"x":"invalid"}'):
        await agent.ability_manager.execute(ctx, ToolCall(name="probe", id="a", arguments=args))
    assert calls == [None]


async def test_reused_id_has_no_old_result_or_exception():
    from openjiuwen_py import _rust

    agent = _agent_with_calls()
    agent.configure(ReActAgentConfig(parallel_tool_calls=False))
    agent.set_llm(_ScriptedModel([
        AssistantMessage(content="", tool_calls=[_call(1)]),
        AssistantMessage(content="", tool_calls=[_call(1)]),
        AssistantMessage(content="done"),
    ]))
    attempts, seen = [], []
    error = TypeError("failed")

    async def probe(x):
        attempts.append(x)
        if len(attempts) == 1:
            raise error
        return "ok"

    async def observe(ctx):
        seen.append((ctx.exception, ctx.extra.get("openjiuwen.tool_stage"), ctx.inputs.tool_result))

    agent.ability_manager.add_tool(LocalFunction(_probe_card(), probe))
    await agent.agent_callback_manager.register_callback(AgentCallbackEvent.AFTER_TOOL_CALL, observe)
    pending = _rust.pending_python_exceptions()
    await agent.invoke("test")
    assert seen[0][:2] == (error, "execution")
    assert seen[1] == (None, None, "ok")
    assert _rust.pending_python_exceptions() == pending


async def test_cancelled_stream_releases_borrowed_session():
    started = asyncio.Event()
    cancelled = asyncio.Event()

    async def probe(x):
        started.set()
        try:
            await asyncio.Event().wait()
        finally:
            cancelled.set()

    agent = _agent_with_calls(_call(1))
    agent.ability_manager.add_tool(LocalFunction(_probe_card(), probe))
    session = create_agent_session()
    await session.pre_run()
    stream = agent.stream("test", session)
    await asyncio.wait_for(anext(stream), 2)
    await asyncio.wait_for(started.wait(), 2)
    await stream.aclose()
    await asyncio.wait_for(cancelled.wait(), 2)
    chunks = [chunk async for chunk in agent.stream("next", session)]
    assert any(chunk["type"] == "answer" for chunk in chunks)
    await session.post_run()


async def test_direct_tool_returns_after_hook_overrides():
    agent = _agent_with_calls()
    agent.ability_manager.add_tool(LocalFunction(_probe_card(), lambda x: {"x": x}))
    seen = []

    async def rewrite(ctx):
        seen.append(ctx.inputs.tool_msg.content)
        ctx.inputs.tool_result = False
        ctx.inputs.tool_msg = dataclasses.replace(ctx.inputs.tool_msg, content="updated")

    await agent.agent_callback_manager.register_callback(AgentCallbackEvent.AFTER_TOOL_CALL, rewrite)
    result, = await agent.ability_manager.execute(AgentCallbackContext(agent=agent), _call(1))
    assert seen == [str({"x": 1})]
    assert result[0] is False and result[1].content == "updated"


@pytest.mark.parametrize("entry", ["direct", "invoke", "stream"])
async def test_conversion_failure_retains_raw_result_without_retry(entry):
    from openjiuwen_py import _rust

    class Opaque:
        __slots__ = ()

        def __str__(self):
            raise ValueError("cannot render")

    raw = Opaque()
    calls, seen = [], []
    agent = _agent_with_calls(_call(1))

    async def probe(x):
        calls.append(x)
        return raw

    class Observer(AgentRail):
        async def on_tool_exception(self, ctx):
            seen.append("error")

        async def after_tool_call(self, ctx):
            seen.append((ctx.inputs.tool_result, ctx.extra.get("openjiuwen.tool_stage"),
                         ctx.extra.get("openjiuwen.tool_dispatched")))

    agent.ability_manager.add_tool(LocalFunction(_probe_card(), probe))
    await agent.register_rail(Observer())
    pending = _rust.pending_python_exceptions()
    with pytest.raises((TypeError, ValueError)):
        if entry == "direct":
            await agent.ability_manager.execute(AgentCallbackContext(agent=agent), _call(1))
        elif entry == "stream":
            async for _ in agent.stream("test"):
                pass
        else:
            await agent.invoke("test")
    assert calls == [1]
    assert seen == [(raw, "result_conversion", True)]
    assert _rust.pending_python_exceptions() == pending


async def _tool_messages(agent, entry, calls, session=None):
    if entry == "execute":
        ctx = AgentCallbackContext(agent=agent, session=session)
        results = await agent.ability_manager.execute(ctx, calls, session, parallel_tool_calls=False)
        return [msg.content for _, msg in results]
    model = _ScriptedModel([AssistantMessage(tool_calls=calls), AssistantMessage(content="done")])
    agent.set_llm(model)
    if entry == "invoke":
        await agent.invoke("test", session)
    else:
        async for _ in agent.stream("test", session):
            pass
    return [m.content for m in model.seen_messages[-1] if m.role == "tool"]


@pytest.mark.parametrize("entry", ["execute", "invoke", "stream"])
async def test_invalid_arguments_never_enter_tool_and_keep_validation_stage(entry):
    calls, failures = [], []
    schema = {
        "type": "object",
        "properties": {"x": {"type": "number"}, "name": {"type": "string", "default": ""}},
        "required": ["x"],
    }

    def move(x=0.0, name="", **extra):
        calls.append((x, type(x), name, extra))
        return {"ok": True}

    async def on_error(ctx):
        failures.append((ctx.exception, ctx.extra["openjiuwen.tool_dispatched"]))

    agent = _agent_with_calls()
    agent.configure(ReActAgentConfig(parallel_tool_calls=False))
    agent.ability_manager.add_tool(LocalFunction(ToolCard(name="move", input_params=schema), move))
    await agent.agent_callback_manager.register_callback(AgentCallbackEvent.ON_TOOL_EXCEPTION, on_error)
    arguments = ['{"x":"abc"}', '{"x":0,"name":123}', '{}', '{"x":0,"other":1}', '{"x":"200"}']
    batch = [ToolCall(name="move", id=str(i), arguments=args) for i, args in enumerate(arguments)]
    messages = await _tool_messages(agent, entry, batch)
    assert calls == [(200, int, "", {})]
    assert len(failures) == 4
    assert all(isinstance(exc, ValidationError) and not dispatched for exc, dispatched in failures)
    assert [exc.code for exc, _ in failures] == [189001, 189001, 189001, 189002]
    assert all(text.startswith("Tool execution error: [18900") for text in messages[:-1])
    assert messages[-1] == "{'ok': True}"


@pytest.mark.parametrize("entry", ["execute", "invoke", "stream"])
async def test_tool_session_and_model_visible_diagnostics(entry):
    seen = []
    output = _ToolOutput(True, {"answer": 42})

    class Probe(Tool):
        async def invoke(self, inputs, *, session):
            seen.append(session)
            if inputs["x"] == 1:
                raise RuntimeError("failed")
            return output

        async def stream(self, inputs, **kwargs):
            yield await self.invoke(inputs, **kwargs)

    agent = _agent_with_calls()
    agent.ability_manager.add_tool(Probe(_probe_card()))
    session = create_agent_session()
    await session.pre_run()
    try:
        batch = [
            _call(1), _call(2), _call(3, "nope"),
            ToolCall(name="probe", id="bad", arguments="{bad"),
            ToolCall(name="probe", id="empty", arguments=""),
        ]
        messages = await _tool_messages(agent, entry, batch, session)
    finally:
        await session.post_run()
    assert seen == [session, session]
    assert messages[:3] == ["Tool execution error: failed", str(output), "Ability not found in resource_mgr: nope"]
    assert "Raw arguments:" in messages[3] and "{bad" in messages[3]
    assert "Raw arguments:" in messages[4]


@pytest.mark.parametrize("event", [AgentCallbackEvent.AFTER_TOOL_CALL, AgentCallbackEvent.ON_TOOL_EXCEPTION])
async def test_late_force_finish_propagates_to_parent(event):
    async def probe(x):
        if event == AgentCallbackEvent.ON_TOOL_EXCEPTION:
            raise RuntimeError("failed")
        return x

    async def finish(ctx):
        ctx.request_force_finish({"result_type": "stopped", "output": "cancelled"})

    agent = _agent_with_calls()
    agent.ability_manager.add_tool(LocalFunction(_probe_card(), probe))
    await agent.agent_callback_manager.register_callback(event, finish)
    ctx = AgentCallbackContext(agent=agent)
    results = await agent.ability_manager.execute(ctx, [_call(1), _call(2)], parallel_tool_calls=False)
    assert len(results) == 1 and ctx.has_force_finish_request
    assert ctx.consume_force_finish().result == {"result_type": "stopped", "output": "cancelled"}


def test_assistant_normalizes_dict_calls_and_abort_preserves_reason():
    msg = AssistantMessage(tool_calls=[{"id": "1", "name": "probe", "arguments": {"x": 2}}])
    assert isinstance(msg.tool_calls[0], ToolCall)
    assert msg.tool_calls[0].arguments == {"x": 2}
    error = AbortError("rejected")
    assert str(error) == "[110600] callback execution aborted: rejected"
    assert error.reason == "rejected"


async def test_nested_tool_constraints_and_invalid_defaults_block_dispatch():
    calls = []
    card = ToolCard(name="probe", input_params={
        "properties": {
            "points": {"type": "array", "items": {"type": "number", "maximum": 2}},
            "mode": {"enum": [1, 2]},
            "label": {"type": "string", "pattern": "^[a-z]+$"},
        },
    })
    tool = LocalFunction(card, lambda **kw: calls.append(kw))
    for payload in ({"points": ["abc"]}, {"points": [3]}, {"points": ["nan"]},
                    {"mode": True}, {"label": "123"}):
        with pytest.raises(ValidationError):
            await tool.invoke(payload)
    card.input_params["properties"]["points"]["default"] = ["bad"]
    with pytest.raises(ValidationError):
        await tool.invoke({})
    assert not calls


@pytest.mark.parametrize("entry", ["execute", "invoke", "stream"])
async def test_before_tool_args_override_reaches_dispatch(entry):
    calls = []
    agent = _agent_with_calls()
    agent.ability_manager.add_tool(LocalFunction(_probe_card(), lambda x: calls.append(x)))

    async def rewrite(ctx):
        ctx.inputs.tool_args = {"x": 42}

    await agent.agent_callback_manager.register_callback(AgentCallbackEvent.BEFORE_TOOL_CALL, rewrite)
    await _tool_messages(agent, entry, [_call(1)])
    assert calls == [42]


def test_card_registration_stays_consistent_with_core():
    agent = _agent_with_calls()
    manager = agent.ability_manager
    card = _probe_card(parallel_safe=False)
    tool = LocalFunction(card, lambda x: x)
    assert manager.add_ability(card, tool)
    assert not manager.add(_probe_card())
    assert manager.list()[0] is card
    assert manager.get_tool("probe") is tool
    assert agent._rust.list_abilities() == ["probe"]


def test_agent_accepts_nested_model_configs_as_dicts():
    config = ReActAgentConfig(
        model_client_config={"client_provider": "OpenAI", "custom_headers": {"X-Test": "1"}},
        model_config_obj={"model": "demo"},
    )
    agent = ReActAgent(AgentCard(name="test"), config)
    stored = agent._rust.get_config()
    client_id = stored["model_client_config"]["client_id"]
    assert client_id and config.to_wire()["model_client_config"]["client_id"] == client_id
    assert stored["model_client_config"]["headers"] == {"X-Test": "1"}
    assert stored["model_config_obj"]["model_name"] == "demo"


def test_mismatched_tool_card_cannot_leave_a_hidden_registration():
    agent = _agent_with_calls()
    tool = LocalFunction(_probe_card(), lambda x: x)
    with pytest.raises(ValueError, match="card"):
        agent.ability_manager.add_ability(_probe_card("other"), tool)
    assert not agent.ability_manager.list()
    assert not agent._rust.list_abilities()


def test_qualify_tool_id_preserves_stateless_and_unowned_ids():
    card = ToolCard(id="original", name="move")
    assert AbilityManager.qualify_tool_id(card, "robot") == "move_robot"
    assert AbilityManager.qualify_tool_id(card, None) == "original"
    card.stateless = True
    assert AbilityManager.qualify_tool_id(card, "robot") == "original"
    card.id = ""
    assert AbilityManager.qualify_tool_id(card, "robot") == "move"


async def test_partial_rail_init_calls_uninit_and_preserves_other_tools():
    agent = _agent_with_calls()
    existing = LocalFunction(_probe_card("existing"), lambda x: x)
    agent.ability_manager.add_tool(existing)

    class Partial(AgentRail):
        async def init(self, agent):
            agent.ability_manager.add_tool(LocalFunction(_probe_card(), lambda x: x))
            raise RuntimeError("init failed")

        async def uninit(self, agent):
            agent.ability_manager.remove_ability("probe")

    with pytest.raises(RuntimeError, match="init failed"):
        await agent.register_rail(Partial())
    assert agent.ability_manager.list() == [existing.card]
    assert len(agent._rust.list_abilities()) == 1


async def test_close_retries_failed_rail_cleanup_only():
    attempts = []

    class Cleanup(AgentRail):
        def __init__(self, name):
            self.name = name

        def uninit(self, agent):
            attempts.append(self.name)
            if self.name == "retry" and attempts.count(self.name) == 1:
                raise RuntimeError("retry cleanup")

    agent = _agent_with_calls()
    await agent.register_rail(Cleanup("done"))
    await agent.register_rail(Cleanup("retry"))
    with pytest.raises(RuntimeError, match="retry cleanup"):
        await agent.close()
    await agent.close()
    await agent.close()
    assert attempts == ["retry", "done", "retry"]
