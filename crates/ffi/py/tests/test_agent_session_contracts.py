"""外部宿主对 Agent 持久化、流和取消回调的使用契约。"""

import asyncio
from unittest.mock import AsyncMock, Mock
from uuid import uuid4

import pytest

from openjiuwen_py.model import AssistantMessage, AssistantMessageChunk, ToolCall, UserMessage
from openjiuwen_py.runner import Runner
from openjiuwen_py.session import CheckpointerFactory, create_agent_session
from openjiuwen_py.single_agent import AgentCard, AgentRail, ReActAgent
from openjiuwen_py.tool import LocalFunction, ToolCard


class Replies:
    def __init__(self, tool=False):
        self.requests = []
        self.tool = tool

    def reply(self, messages):
        self.requests.append([m.content for m in messages])
        if self.tool:
            self.tool = False
            return {"content": "", "tool_calls": [ToolCall(id="t", name="step", arguments="{}")]}
        return {"content": "reply"}

    async def invoke(self, messages, **kwargs):
        return AssistantMessage(**self.reply(messages))

    async def stream(self, messages, **kwargs):
        yield AssistantMessageChunk(**self.reply(messages), finish_reason="stop")


def new_agent(model):
    agent = ReActAgent(AgentCard(id=uuid4().hex, name="test"))
    agent.set_llm(model)
    return agent


@pytest.mark.parametrize("stream", [False, True])
async def test_automatic_sessions_preserve_nonblank_conversation_ids(stream):
    model = Replies()
    agent = new_agent(model)
    store = CheckpointerFactory.get_checkpointer()
    plain = uuid4().hex
    padded = f" {plain} "
    try:
        for sid, query in [(plain, "first"), (padded, "second"), (plain, "third")]:
            inputs = {"conversation_id": sid, "query": query}
            if stream:
                async for _ in agent.stream(inputs):
                    pass
            else:
                await agent.invoke(inputs)
        assert model.requests == [["first"], ["second"], ["first", "reply", "third"]]
        assert await store.session_exists(padded)
        await store.release(padded)
        assert await store.session_exists(plain)
    finally:
        await store.release(plain)
        await store.release(padded)
        await agent.close()


@pytest.mark.parametrize("stream", [False, True])
@pytest.mark.parametrize("outcome", ["success", "rejected", "cancelled"])
async def test_named_auto_session_runs_default_python_checkpoint_hooks(monkeypatch, stream, outcome):
    from openjiuwen_py.single_agent import AbortError

    monkeypatch.setattr(CheckpointerFactory, "_default_checkpointer", None)
    backend = AsyncMock()
    CheckpointerFactory.set_default_checkpointer(backend)
    sid = f" {uuid4().hex} "
    inputs = {"conversation_id": sid, "query": "run", "parent_session_id": "parent"}
    sessions = []

    async def restore(handle, payload):
        handle.update_state({"restored": payload["query"]})

    backend.pre_agent_execute.side_effect = restore

    class Observe(AgentRail):
        async def before_invoke(self, ctx):
            sessions.append(ctx.session)
            ctx.session.update_state({"observed": ctx.session.get_state("restored")})
            if outcome == "rejected":
                raise AbortError("abort", cause=ValueError("rejected"))
            if outcome == "cancelled":
                raise asyncio.CancelledError()

    agent = new_agent(Replies())
    await agent.register_rail(Observe())

    async def run():
        if stream:
            return [frame async for frame in agent.stream(inputs)]
        return await agent.invoke(inputs)

    try:
        if outcome == "success":
            await run()
        else:
            with pytest.raises(ValueError if outcome == "rejected" else asyncio.CancelledError):
                await run()
        session, = sessions
        assert session.get_session_id() == sid
        assert session.get_parent_session_id() == "parent"
        assert session.get_agent_id() == agent.agent_id
        assert session.checkpointer() is backend
        assert session.get_state("observed") == "run"
        backend.pre_agent_execute.assert_awaited_once_with(session._inner, inputs)
        if outcome == "success":
            backend.post_agent_execute.assert_awaited_once_with(session._inner)
        else:
            backend.post_agent_execute.assert_not_awaited()
    finally:
        await agent.close()


@pytest.mark.parametrize("stream", [False, True])
async def test_anonymous_turns_skip_default_python_checkpoint_hooks(monkeypatch, stream):
    monkeypatch.setattr(CheckpointerFactory, "_default_checkpointer", None)
    backend = AsyncMock()
    CheckpointerFactory.set_default_checkpointer(backend)
    model = Replies()
    agent = new_agent(model)
    try:
        for inputs in ["first", {"query": "second", "conversation_id": "  "}]:
            if stream:
                async for _ in agent.stream(inputs):
                    pass
            else:
                await agent.invoke(inputs)
        assert model.requests == [["first"], ["second"]]
        backend.pre_agent_execute.assert_not_awaited()
        backend.post_agent_execute.assert_not_awaited()
    finally:
        await agent.close()


@pytest.mark.parametrize("stream", [False, True])
async def test_anonymous_turns_release_history_on_success_and_cancellation(stream):
    ids, inputs_seen = [], []
    store = CheckpointerFactory.get_checkpointer()

    class Observe(AgentRail):
        async def before_invoke(self, ctx):
            ids.append(ctx.session.get_session_id())
            inputs_seen.append(ctx.session.get_state("__interactive_input__"))

        async def after_model_call(self, ctx):
            if len(ids) == 2:
                raise asyncio.CancelledError()

    agent = new_agent(Replies())
    await agent.register_rail(Observe())

    async def run(inputs):
        if stream:
            return [frame async for frame in agent.stream(inputs)]
        return await agent.invoke(inputs)

    try:
        await run("first")
        cancel = {"query": "cancel", "conversation_id": "  "}
        with pytest.raises(asyncio.CancelledError):
            await run(cancel)
        assert inputs_seen == [["first"], [cancel]]
        assert len(set(ids)) == 2
        for sid in ids:
            assert agent.context_engine.get_context(session_id=sid) is None
            assert not await store.session_exists(sid)
    finally:
        for sid in ids:
            await store.release(sid)
        await agent.close()


async def test_agent_context_is_live_and_release_clears_only_the_owned_session():
    model = Replies()
    agent = new_agent(model)
    engine = agent.context_engine
    store = CheckpointerFactory.get_checkpointer()
    private, other = uuid4().hex, uuid4().hex
    for sid in (private, other):
        session = create_agent_session(sid, card=agent.card)
        await session.pre_run()
        await agent.invoke({"query": "first", "conversation_id": "visible"}, session)
        await session.post_run()
        context = engine.get_context(session_id=sid)
        assert context.session_id == sid
        assert [m.content for m in await context.get_messages()] == ["first", "reply"]
        await context.add_messages(UserMessage(content="host correction"))
        await engine.save_contexts(session)
        assert await store.session_exists(sid)
    await store.release(private)
    await engine.clear_context(session_id=private)
    assert engine.get_context(session_id=private) is None
    assert engine.get_context(session_id=other) is not None
    assert not await store.session_exists(private)
    assert await store.session_exists(other)
    fresh = new_agent(model)
    for sid in (private, other):
        await fresh.invoke("next", create_agent_session(sid, card=fresh.card))
    assert model.requests[-2] == ["next"]
    assert model.requests[-1] == ["first", "reply", "host correction", "next"]
    await store.release(private)
    await store.release(other)


async def test_explicit_stream_attributes_history_and_filter():
    model = Replies()
    agent = new_agent(model)
    sid = uuid4().hex
    for question in ("first", "second"):
        session = create_agent_session(sid, card=agent.card)
        chunks = [c async for c in agent.stream(question, session, stream_modes=["output"])]
        assert [c.payload["content"] for c in chunks if c.type == "llm_output"] == ["reply"]
        assert chunks[-1].type == "answer" and chunks[-1]["index"] == chunks[-1].index
        assert all(c["payload"] == c.payload for c in chunks)
    assert model.requests[-1] == ["first", "reply", "second"]
    assert not [c async for c in agent.stream("filtered", stream_modes=["trace"])]
    assert agent.system_prompt_builder is agent.prompt_builder
    await CheckpointerFactory.get_checkpointer().release(sid)


@pytest.mark.parametrize("stream", [False, True])
async def test_tool_cancellation_closes_invocation_exactly_once(stream):
    seen = []

    class Interrupt(AgentRail):
        async def after_tool_call(self, ctx):
            seen.append(ctx.inputs.tool_result)
            raise asyncio.CancelledError()

        async def after_invoke(self, ctx):
            seen.append(("end", ctx.inputs.query, ctx.inputs.conversation_id))

        async def on_invoke_completed(self, ctx):
            seen.append("completed")

    agent = new_agent(Replies(tool=True))
    agent.ability_manager.add_tool(LocalFunction(ToolCard(name="step"), lambda: "done"))
    await agent.register_rail(Interrupt())
    inputs = {"query": "run", "conversation_id": uuid4().hex}
    with pytest.raises(asyncio.CancelledError):
        if stream:
            async for _ in agent.stream(inputs):
                pass
        else:
            await agent.invoke(inputs)
    assert seen == ["done", ("end", "run", inputs["conversation_id"])]


@pytest.mark.parametrize("entry", ["invoke", "auto_invoke", "stream"])
async def test_success_commits_only_agent_managed_sessions(entry):
    class Mark(AgentRail):
        async def before_invoke(self, ctx):
            ctx.session.update_state({"accepted": True})

    agent = new_agent(Replies())
    await agent.register_rail(Mark())
    sid = uuid4().hex
    inputs = {"query": "approved", "conversation_id": sid}

    async def recover():
        recovered = create_agent_session(sid, card=agent.card)
        await recovered.pre_run()
        return recovered.get_state("accepted")

    try:
        session = create_agent_session(sid, card=agent.card)
        if entry == "invoke":
            await session.pre_run(inputs)
            await agent.invoke(inputs, session)
            assert await recover() is None
            await session.post_run()
        elif entry == "auto_invoke":
            await agent.invoke(inputs)
        else:
            async for _ in agent.stream(inputs, session):
                pass
        assert await recover() is True
    finally:
        await CheckpointerFactory.get_checkpointer().release(sid)
        await agent.close()


@pytest.mark.parametrize("entry", ["invoke", "auto_invoke", "stream", "auto_stream"])
@pytest.mark.parametrize("cancel", [False, True])
async def test_before_invoke_failure_keeps_last_committed_state(entry, cancel):
    from openjiuwen_py import _rust
    from openjiuwen_py.single_agent import AbortError

    events = []

    class Reject(AgentRail):
        async def before_invoke(self, ctx):
            events.append("before")
            ctx.session.update_state({"pending": "from rail"})
            if cancel:
                raise asyncio.CancelledError()
            raise AbortError("abort", cause=ValueError("rejected"))

        async def after_invoke(self, ctx):
            events.append("after")

    model = Replies()
    agent = new_agent(model)
    await agent.register_rail(Reject())
    sid = uuid4().hex
    try:
        seed = create_agent_session(sid, card=agent.card)
        await seed.pre_run({"query": "approved"})
        seed.update_state({"persist": "original"})
        await seed.post_run()
        inputs = {"query": "private", "conversation_id": sid}
        session = None if entry.startswith("auto") else create_agent_session(sid, card=agent.card)
        if entry == "invoke":
            await session.pre_run(inputs)
            session.update_state({"persist": "uncommitted"})

        pending = _rust.pending_python_exceptions()
        with pytest.raises(asyncio.CancelledError if cancel else ValueError):
            if entry.endswith("stream"):
                async for _ in agent.stream(inputs, session):
                    pass
            else:
                await agent.invoke(inputs, session)
        assert events == ["before"]
        assert _rust.pending_python_exceptions() == pending
        assert not model.requests
        if entry == "invoke":
            assert session.get_state("persist") == "uncommitted"
        recovered = create_agent_session(sid, card=agent.card)
        await recovered.pre_run()
        assert recovered.get_state("__interactive_input__") == [{"query": "approved"}]
        assert recovered.get_state("persist") == "original"
        assert recovered.get_state("pending") is None
    finally:
        await CheckpointerFactory.get_checkpointer().release(sid)
        await agent.close()


@pytest.mark.parametrize("stream", [False, True])
@pytest.mark.parametrize("blocked", [False, True])
async def test_host_cancellation_during_after_invoke_never_signals_success(stream, blocked):
    entered, release, stopped = asyncio.Event(), asyncio.Event(), asyncio.Event()
    events = []

    class Observe(AgentRail):
        async def after_invoke(self, ctx):
            events.append("after")
            entered.set()
            try:
                await release.wait()
                events.append("cleaned")
            finally:
                stopped.set()

        async def on_invoke_completed(self, ctx):
            events.append("completed")

    agent = new_agent(Replies())
    await agent.register_rail(Observe())
    sid = uuid4().hex
    inputs = {"query": "hold", "conversation_id": sid}

    async def consume():
        async for _ in agent.stream(inputs):
            pass

    task = asyncio.create_task(consume() if stream else agent.invoke(inputs))
    try:
        await asyncio.wait_for(entered.wait(), 2)
        task.cancel()
        if not blocked:
            # 先让取消信号传到生产者，然后允许当前收尾完成。
            await asyncio.sleep(0.05)
            release.set()
        done, _ = await asyncio.wait({task}, timeout=3)
        assert task in done
        with pytest.raises(asyncio.CancelledError):
            await task
        await asyncio.wait_for(stopped.wait(), 2)
        assert events == (["after"] if blocked else ["after", "cleaned"])
    finally:
        release.set()
        await asyncio.gather(task, return_exceptions=True)
        await CheckpointerFactory.get_checkpointer().release(sid)
        await agent.close()


def test_runner_properties_keep_legacy_call_syntax():
    assert Runner.resource_mgr() is Runner.resource_mgr
    assert Runner.callback_framework() is Runner.callback_framework
    assert callable(Runner.resource_mgr.get_tool)
    assert callable(Runner.callback_framework.trigger_event)


@pytest.mark.parametrize("entry", ["invoke", "stream", "close"])
async def test_host_cancellation_waits_for_cleanup_and_recovers_safe_history(entry):
    started, stopped = asyncio.Event(), asyncio.Event()
    ended = []

    async def step():
        started.set()
        try:
            await asyncio.Event().wait()
        finally:
            stopped.set()

    class Observe(AgentRail):
        async def after_invoke(self, ctx):
            ended.append((ctx.inputs.query, ctx.extra["_streaming"], ctx.extra["run_kind"]))

        async def on_invoke_completed(self, ctx):
            ended.append("completed")

    model = Replies(tool=True)
    agent = new_agent(model)
    agent.ability_manager.add_tool(LocalFunction(ToolCard(name="step"), step))
    await agent.register_rail(Observe())
    session = create_agent_session(uuid4().hex, card=agent.card)
    sid = session.get_session_id()
    inputs = {"query": "hold", "run_kind": "agent"}
    try:
        if entry == "close":
            stream = agent.stream(inputs, session)
            await asyncio.wait_for(anext(stream), 2)
            await asyncio.wait_for(started.wait(), 2)
            await asyncio.wait_for(stream.aclose(), 2)
        else:
            async def consume():
                async for _ in agent.stream(inputs, session):
                    pass

            task = asyncio.create_task(consume() if entry == "stream" else agent.invoke(inputs, session))
            await asyncio.wait_for(started.wait(), 2)
            task.cancel()
            with pytest.raises(asyncio.CancelledError):
                await asyncio.wait_for(task, 2)
        assert ended == [("hold", entry != "invoke", "agent")]
        await asyncio.wait_for(stopped.wait(), 2)
        # 新建 Agent，确保恢复来自持久化检查点，且没有悬空的工具请求。
        fresh = new_agent(model)
        await fresh.invoke("next", create_agent_session(sid, card=fresh.card))
        assert model.requests[-1] == ["hold", "[Request cancelled by user]", "next"]
    finally:
        await CheckpointerFactory.get_checkpointer().release(sid)
        await agent.close()


async def test_session_reader_excludes_agent_consumer():
    agent = new_agent(Replies())
    session = create_agent_session()
    await session.write_stream({"part": "start"})
    reader = session.stream_iterator()
    await anext(reader)
    try:
        with pytest.raises(RuntimeError, match="consumer"):
            await agent.invoke("busy", session)
        with pytest.raises(RuntimeError, match="consumer"):
            await anext(agent.stream("busy", session))
    finally:
        await reader.aclose()
    assert (await agent.invoke("free", session))["output"] == "reply"
    await CheckpointerFactory.get_checkpointer().release(session.get_session_id())


@pytest.mark.parametrize("cancel", [False, True])
async def test_managed_stream_routes_to_explicit_writer_and_checkpoint_only_on_success(cancel):
    class Guard(AgentRail):
        async def before_invoke(self, ctx):
            if cancel:
                raise asyncio.CancelledError()

    agent = new_agent(Replies())
    await agent.register_rail(Guard())
    cp, writer = AsyncMock(), AsyncMock()
    manager = Mock(get_writer=Mock(return_value=writer), stream_emitter=Mock(return_value=AsyncMock()))
    if cancel:
        manager.stream_emitter().close.side_effect = RuntimeError("cleanup failed")
    session = create_agent_session(card=agent.card, checkpointer=cp, stream_writer_manager=manager)
    try:
        if cancel:
            with pytest.raises(asyncio.CancelledError):
                async for _ in agent.stream("turn", session):
                    pass
            cp.post_agent_execute.assert_not_awaited()
        else:
            frames = [frame async for frame in agent.stream("turn", session)]
            assert [call.args[0].type for call in writer.write.await_args_list] == [frame.type for frame in frames]
            cp.post_agent_execute.assert_awaited_once_with(session._inner)
        cp.pre_agent_execute.assert_awaited_once_with(session._inner, "turn")
        manager.stream_emitter().close.assert_awaited_once()
        assert not await CheckpointerFactory.get_checkpointer().session_exists(session.get_session_id())
    finally:
        await agent.close()


@pytest.mark.parametrize("entry", ["direct", "invoke", "stream"])
@pytest.mark.parametrize("outcome", ["success", "error", "cancel", "timeout"])
async def test_runner_reports_each_managed_tool_once(entry, outcome):
    from openjiuwen_py.single_agent import AgentCallbackContext

    framework = Runner.callback_framework
    events = []
    agent = new_agent(Replies(tool=True))
    card = ToolCard(name="step", timeout_ms=100 if outcome == "timeout" else None)
    started, terminal = asyncio.Event(), asyncio.Event()
    loop = asyncio.get_running_loop()

    async def step():
        started.set()
        if outcome in ("cancel", "timeout"):
            await asyncio.Event().wait()
        if outcome == "error":
            raise RuntimeError("sensitive failure")
        return "sensitive result"

    def record(stage, payload):
        events.append((stage, payload))
        if stage != "started":
            loop.call_soon_threadsafe(terminal.set)

    async def run():
        if entry == "direct":
            return await agent.ability_manager.execute(
                AgentCallbackContext(agent=agent), ToolCall(id="t", name="step", arguments="{}")
            )
        if entry == "invoke":
            return await agent.invoke("test")
        return [chunk async for chunk in agent.stream("test")]

    agent.ability_manager.add_tool(LocalFunction(card, step))
    stages = ["started", "finished", "error"]
    try:
        for stage in stages:
            framework.register(
                f"_framework:tool_call_{stage}",
                lambda payload, key=stage: record(key, payload),
            )
        if outcome == "cancel":
            task = asyncio.create_task(run())
            await asyncio.wait_for(started.wait(), 2)
            task.cancel()
            with pytest.raises(asyncio.CancelledError):
                await asyncio.wait_for(task, 2)
        else:
            result = await asyncio.wait_for(run(), 2)
            if outcome == "timeout" and entry == "direct":
                assert "timed out" in result[0][1].content
        await asyncio.wait_for(terminal.wait(), 2)
        public = {"tool_name": "step", "tool_id": card.id, "_args": []}
        end = "finished" if outcome == "success" else "error"
        metadata = {"cancelled": True} if outcome in ("cancel", "timeout") else {}
        assert events == [("started", public), (end, {**public, **metadata})]
    finally:
        for stage in stages:
            framework.unregister_event(f"_framework:tool_call_{stage}")
        await agent.close()


@pytest.mark.parametrize("failure", ["started", "finished", "tool", "cancel"])
async def test_runner_reporting_failure_keeps_primary_exception(monkeypatch, failure):
    from openjiuwen_py.single_agent import AgentCallbackContext

    primary = asyncio.CancelledError("original") if failure == "cancel" else ValueError("original")
    events, errors = [], []

    async def trigger(event, **metadata):
        stage = event.removeprefix("_framework:tool_call_")
        events.append(stage)
        if stage == failure:
            raise primary
        if stage == "error":
            if failure == "tool":
                raise asyncio.CancelledError("secondary")
            raise RuntimeError("secondary")

    async def step():
        events.append("body")
        if failure in ("tool", "cancel"):
            raise primary
        return "ok"

    class Observe(AgentRail):
        async def on_tool_exception(self, ctx):
            errors.append(ctx.exception)

    monkeypatch.setattr(Runner.callback_framework, "trigger", trigger)
    agent = new_agent(Replies())
    agent.ability_manager.add_tool(LocalFunction(ToolCard(name="step"), step))
    await agent.register_rail(Observe())
    try:
        call = agent.ability_manager.execute(
            AgentCallbackContext(agent=agent), ToolCall(id="t", name="step", arguments="{}")
        )
        if failure == "cancel":
            with pytest.raises(asyncio.CancelledError) as caught:
                await call
            assert caught.value is primary
        else:
            await call
            assert errors == [primary]
        expected = ["started"] if failure == "started" else ["started", "body"]
        expected.append("finished" if failure == "finished" else "error")
        assert events == expected
    finally:
        await agent.close()


@pytest.mark.parametrize("stream", [False, True])
async def test_cleanup_error_keeps_primary_exception_and_releases_both_handles(stream):
    from openjiuwen_py import _rust
    from openjiuwen_py.single_agent import AbortError

    primary = ValueError("model failed")
    events = []

    class FailedModel(Replies):
        def reply(self, messages):
            events.append("model")
            raise primary

    class FailedCleanup(AgentRail):
        async def after_invoke(self, ctx):
            events.append(("after", ctx.inputs.query))
            raise AbortError("cleanup", cause=RuntimeError("secondary"))

    agent = new_agent(FailedModel())
    await agent.register_rail(FailedCleanup())
    count = _rust.pending_python_exceptions()
    try:
        with pytest.raises(ValueError) as caught:
            if stream:
                async for _ in agent.stream("request"):
                    pass
            else:
                await agent.invoke("request")
        assert events == ["model", ("after", "request")]
        assert caught.value is primary
        assert _rust.pending_python_exceptions() == count
    finally:
        await agent.close()


@pytest.mark.parametrize("entry", ["invoke", "stream"])
@pytest.mark.parametrize("stage", ["before_model_call", "after_tool_call", "after_invoke"])
async def test_force_finish_writes_one_final_result_and_saves_completed_tools(entry, stage):
    final = {"output": "stopped by host", "result_type": "stopped"}
    calls = []

    class Stop(AgentRail):
        async def before_model_call(self, ctx):
            if stage == "before_model_call":
                ctx.request_force_finish(final)

        async def after_tool_call(self, ctx):
            if stage == "after_tool_call":
                ctx.request_force_finish(final)

        async def after_invoke(self, ctx):
            if stage == "after_invoke":
                ctx.request_force_finish(final)

    def step():
        calls.append("step")
        return "done"

    model = Replies(tool=stage == "after_tool_call")
    agent = new_agent(model)
    agent.ability_manager.add_tool(LocalFunction(ToolCard(name="step"), step))
    await agent.register_rail(Stop())
    sid = uuid4().hex
    session = create_agent_session(sid, card=agent.card)
    try:
        if entry == "stream":
            frames = [frame async for frame in agent.stream("run", session)]
            assert [frame.payload for frame in frames if frame.type == "answer"] == [final]
            assert frames[-1].payload == final
        else:
            assert await agent.invoke("run", session) == final
        if stage == "before_model_call":
            assert model.requests == []
        if stage != "after_invoke":
            expected = ["run", "next"]
            if stage == "after_tool_call":
                assert calls == ["step"]
                expected = ["run", "", "done", "next"]
            fresh = new_agent(model)
            try:
                await fresh.invoke("next", create_agent_session(sid, card=fresh.card))
                assert model.requests[-1] == expected
            finally:
                await fresh.close()
    finally:
        await agent.close()
        await CheckpointerFactory.get_checkpointer().release(sid)


@pytest.mark.parametrize("entry", ["invoke", "stream"])
@pytest.mark.parametrize("rewrite", ["duplicate", "replace"])
async def test_rewritten_turn_recovers_without_unpaired_tool_calls(entry, rewrite):
    class ChangeHistory(AgentRail):
        async def before_model_call(self, ctx):
            if rewrite == "replace":
                await ctx.context.set_messages([UserMessage(content="sanitized")])

        async def before_tool_call(self, ctx):
            if rewrite == "duplicate":
                await ctx.context.add_messages([UserMessage(content="same")])
                raise asyncio.CancelledError()

    class FailingModel(Replies):
        def reply(self, messages):
            if rewrite == "replace":
                raise ValueError("model failed")
            return super().reply(messages)

    agent = new_agent(FailingModel(tool=True))
    agent.ability_manager.add_tool(LocalFunction(ToolCard(name="step"), lambda: "done"))
    await agent.register_rail(ChangeHistory())
    sid = uuid4().hex
    session = create_agent_session(sid, card=agent.card)
    restored = Replies()
    fresh = new_agent(restored)
    try:
        with pytest.raises(asyncio.CancelledError if rewrite == "duplicate" else ValueError):
            if entry == "stream":
                async for _ in agent.stream("same", session):
                    pass
            else:
                await agent.invoke("same", session)
        await fresh.invoke("next", create_agent_session(sid, card=fresh.card))
        if rewrite == "duplicate":
            assert restored.requests[-1] == ["same", "same", "[Request cancelled by user]", "next"]
        else:
            assert restored.requests[-1] == ["sanitized", "[Request interrupted by an unexpected error]", "next"]
    finally:
        await fresh.close()
        await agent.close()
        await CheckpointerFactory.get_checkpointer().release(sid)


@pytest.mark.parametrize("entry", ["direct", "invoke", "stream"])
@pytest.mark.parametrize("stage", ["started", "finished"])
async def test_runner_event_failure_reports_actual_dispatch(monkeypatch, entry, stage):
    from openjiuwen_py.single_agent import AgentCallbackContext

    calls, errors = [], []
    primary = ValueError("monitor unavailable")

    async def trigger(event, **metadata):
        if event == f"_framework:tool_call_{stage}":
            raise primary

    async def step():
        calls.append("step")
        return "done"

    class Observe(AgentRail):
        async def on_tool_exception(self, ctx):
            errors.append((ctx.exception, ctx.extra["openjiuwen.tool_stage"], ctx.extra["openjiuwen.tool_dispatched"]))
            if stage == "finished":
                ctx.request_retry()

    monkeypatch.setattr(Runner.callback_framework, "trigger", trigger)
    model = Replies(tool=True)
    agent = new_agent(model)
    agent.ability_manager.add_tool(LocalFunction(ToolCard(name="step"), step))
    await agent.register_rail(Observe())
    try:
        if entry == "direct":
            result = await agent.ability_manager.execute(
                AgentCallbackContext(agent=agent), ToolCall(id="t", name="step", arguments="{}")
            )
            message = result[0][1].content
        else:
            if entry == "stream":
                async for _ in agent.stream("run"):
                    pass
            else:
                await agent.invoke("run")
            message = model.requests[-1][-1]
        assert errors == [(primary, f"runner_{stage}", stage == "finished")]
        assert calls == (["step"] if stage == "finished" else [])
        assert message.startswith(f"Runner {stage} event failed")
    finally:
        await agent.close()
