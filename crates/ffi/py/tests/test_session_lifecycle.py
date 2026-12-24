"""从公开门面验证会话和检查点共享、关闭、恢复及流接收器所有权。"""

import asyncio
from unittest.mock import AsyncMock, Mock
from uuid import uuid4

import pytest

from openjiuwen_py.session import (
    KV_CACHE_AFFINITY_PARENT_SESSION_ID_ENV,
    Checkpointer,
    CheckpointerConfig,
    CheckpointerFactory,
    CheckpointerProvider,
    OutputSchema,
    RustCheckpointerFactory,
    RustSession,
    Session,
    StreamMode,
    create_agent_session,
)


def test_session_environment_is_a_snapshot_and_includes_parent():
    envs = {"mode": "test"}
    session = create_agent_session(envs=envs, parent_session_id=" parent ")
    assert session.get_parent_session_id() == "parent"
    assert session.config().get_env(KV_CACHE_AFFINITY_PARENT_SESSION_ID_ENV) == "parent"
    assert session.get_env(KV_CACHE_AFFINITY_PARENT_SESSION_ID_ENV) == "parent"
    assert envs == {"mode": "test"}
    session.get_envs().clear()
    assert session.get_env("mode") == "test"
    assert session.get_state("envs") is None


def test_session_accepts_native_constructor_and_legacy_factory_arguments():
    envs, card = {"mode": "old"}, {"id": "owner", "name": "test"}
    sid = uuid4().hex
    native = RustSession(sid, envs, card)
    for session in (Session(sid, envs, card), Session(sid, '{"mode":"old"}', '{"id":"owner","name":"test"}')):
        assert session.get_session_id() == sid
        assert session.get_envs() == native.get_envs()
        assert session.get_agent_id() == native.agent_id == "owner"
    assert Session(sid, envs, card, agent_id="override").get_agent_id() == "override"
    assert Session(sid, "agent").get_agent_id() == "agent"
    with pytest.warns(DeprecationWarning, match="agent_id="):
        session = create_agent_session(sid, "agent")
    assert session.get_session_id() == sid
    assert session.get_agent_id() == "agent"
    with pytest.raises(TypeError, match="twice"):
        create_agent_session(sid, "agent", agent_id="other")
    assert create_agent_session(sid, envs, card).get_agent_id() == "owner"


async def test_injected_backend_owns_interrupt_and_host_lifecycle_once():
    sid = uuid4().hex
    cp = Checkpointer()
    card = {"id": "agent", "name": "worker", "description": "summary"}
    session = create_agent_session(sid, card=card, checkpointer=cp, close_stream_on_post_run=False)
    assert session.checkpointer() is cp
    assert session.checkpoint_agent_id() == "agent"
    assert session.get_agent_name() == "worker"
    assert session.get_agent_description() == "summary"
    assert await session.pre_run(inputs="first", extra="ignored") is session
    session.update_state({"count": 1})
    await session.commit_interrupt()
    restored = Session(sid, card=card, checkpointer=cp)
    await restored.pre_run()
    assert restored.get_state("count") == 1
    session.update_state({"count": 2})
    assert await session.post_run() is session
    session.update_state({"count": 3})
    await session.pre_run(inputs="second")
    await session.post_run()
    assert session.get_state("__interactive_input__") == ["first"]
    assert session.get_state("count") == 3
    restored = Session(sid, card=card, checkpointer=cp)
    await restored.pre_run()
    assert restored.get_state("count") == 2
    assert not await CheckpointerFactory.get_checkpointer().session_exists(sid)
    await session.write_stream({"data": 4})
    await session.close_stream()
    assert [frame.payload async for frame in session.stream_iterator()] == [{"data": 4}]


async def test_custom_hooks_preserve_injection_timing_and_step_delegation(monkeypatch):
    monkeypatch.setattr(CheckpointerFactory, "_default_checkpointer", None)
    start, running = AsyncMock(), AsyncMock()
    CheckpointerFactory.set_default_checkpointer(start)
    session = Session()
    CheckpointerFactory.set_default_checkpointer(running)
    await session.pre_run(inputs="first")
    await session.pre_run(inputs="ignored")
    await session.commit()
    running.pre_agent_execute.assert_awaited_once_with(session._inner, "first")
    start.post_agent_execute.assert_awaited_once_with(session._inner)
    assert session.checkpointer() is start

    backend = Mock(delegate=None, save_agent_step=AsyncMock(), end_agent_steps=AsyncMock())
    wrapper = AsyncMock(delegate=Mock(delegate=backend))
    injected = create_agent_session(checkpointer=wrapper)
    await injected.pre_run(inputs="injected")
    await injected.commit_interrupt()
    await injected.post_run()
    await injected.post_run()
    wrapper.pre_agent_execute.assert_awaited_once_with(injected._inner, "injected")
    wrapper.interrupt_agent_execute.assert_awaited_once_with(injected._inner)
    wrapper.post_agent_execute.assert_awaited_once_with(injected._inner)
    await injected.save_agent_step(2, "q", final=True)
    assert injected.begin_agent_steps() is backend.begin_agent_steps.return_value
    assert injected.peek_agent_step_resume() is backend.peek_agent_step_resume.return_value
    await injected.end_agent_steps(interrupted=True)
    injected.settle_agent_steps()
    backend.save_agent_step.assert_awaited_once_with(injected._inner, 2, query="q", final=True)
    backend.end_agent_steps.assert_awaited_once_with(injected._inner, True)
    backend.settle_agent_steps.assert_called_once_with(injected._inner)


async def test_cache_lineage_and_runtime_lifecycle_are_per_session():
    runtime = AsyncMock()
    runtime.prepare.return_value = True
    runtime.suspend.side_effect = RuntimeError("offload unavailable")
    runtime.release.return_value = True
    session = Session("child", kv_cache_runtime=runtime)
    session.bind_parent_session_id(" owner ")
    session.bind_parent_session_id("owner")
    with pytest.raises(ValueError, match="already bound"):
        session.bind_parent_session_id("other")
    session.set_team_cache_scope(team_id="team", agent_id="agent")
    identity = session.get_cache_identity()
    assert identity.cache_id == "team:child:team:team:member:agent"
    assert identity.parent_cache_id == "owner"
    assert await session.prepare_kvc()
    assert not await session.suspend_kvc()
    assert await session.release_kvc()
    assert session.get_kv_cache_runtime() is None
    assert not await session.release_kvc()
    runtime.prepare.assert_awaited_once_with(identity)
    runtime.release.assert_awaited_once_with(identity)


@pytest.mark.parametrize("external", [True, False])
async def test_stream_source_metadata_and_writer_ownership(external):
    output, custom = AsyncMock(), AsyncMock()
    writer = Mock(stream_emitter=Mock(return_value=AsyncMock()))
    writer.get_writer.side_effect = {StreamMode.OUTPUT: output, StreamMode.CUSTOM: custom}.__getitem__
    metadata = {"source_agent_id": "owner"}
    session = create_agent_session(
        source_metadata=metadata, stream_writer_manager=writer if external else None, checkpointer=Checkpointer()
    )
    await session.pre_run()
    session.get_source_metadata().clear()
    assert session.get_source_metadata() == metadata
    frame = OutputSchema("message", 1, "plain")
    await session.write_stream(frame)
    await session.write_custom_stream({"source_agent_id": "spoof"})
    await session.post_run()
    await session.post_run()
    assert frame.payload == "plain"
    expected = OutputSchema("message", 1, {"value": "plain", **metadata})
    if external:
        output.write.assert_awaited_once_with(expected)
        custom.write.assert_awaited_once_with(metadata)
        writer.stream_emitter().close.assert_awaited_once()
    else:
        assert [item async for item in session.stream_iterator()] == [expected, OutputSchema("custom", 0, metadata)]


@pytest.mark.parametrize("cancel_first", [False, True])
@pytest.mark.parametrize("next_entry", ["stream", "invoke"])
async def test_stream_reuses_one_session_with_new_inputs_and_committed_state_each_turn(cancel_first, next_entry):
    from openjiuwen_py.model import AssistantMessage, AssistantMessageChunk
    from openjiuwen_py.single_agent import AgentCard, AgentRail, ReActAgent

    class Reply:
        async def invoke(self, messages, **kwargs):
            return AssistantMessage(content="reply")

        async def stream(self, messages, **kwargs):
            yield AssistantMessageChunk(content="reply", finish_reason="stop")

    class Observe(AgentRail):
        async def before_invoke(self, ctx):
            assert ctx.session is session
            if ctx.inputs.query == "cancel":
                ctx.session.update_state({"uncommitted": True})
                raise asyncio.CancelledError()
            ctx.session.update_state({"last": ctx.inputs.query})

    agent = ReActAgent(AgentCard(id=uuid4().hex, name="test"))
    agent.set_llm(Reply())
    await agent.register_rail(Observe())
    sid = uuid4().hex
    session = create_agent_session(sid, card=agent.card)
    try:
        await session.pre_run()
        if cancel_first:
            with pytest.raises(asyncio.CancelledError):
                async for _ in agent.stream({"query": "cancel"}, session):
                    pass
        elif next_entry == "invoke":
            async for _ in agent.stream("initial", session):
                pass
        for query, inputs in [("one", {"query": "one"}), ("two", {"query": "two"}), ("three", "three")]:
            if query == "one" and next_entry == "invoke":
                # 从托管流切换至宿主提交，pre_run 只在新一轮开始时恢复检查点。
                await session.pre_run(inputs)
                assert session.get_state("last") == (None if cancel_first else "initial")
                assert session.get_state("uncommitted") is None
                assert session.get_state("__interactive_input__") == [inputs]
                await agent.invoke(inputs, session)
                await session.post_run()
            else:
                frames = [item async for item in agent.stream(inputs, session)]
                assert [frame.type for frame in frames].count("answer") == 1
            restored = create_agent_session(sid, card=agent.card)
            await restored.pre_run()
            assert restored.get_state("last") == query
            assert restored.get_state("__interactive_input__") == [inputs]
            assert restored.get_state("uncommitted") is None
    finally:
        await CheckpointerFactory.get_checkpointer().release(sid)
        await agent.close()


async def test_default_checkpointer_releases_the_session_store_only_for_selected_id():
    store = CheckpointerFactory.get_checkpointer()
    builtin = await CheckpointerFactory.create(CheckpointerConfig())
    provider_key = uuid4().hex
    provider = CheckpointerProvider("in_memory")
    CheckpointerFactory.register(provider_key, provider)
    provider_store = await CheckpointerFactory.create(CheckpointerConfig(type=provider_key))
    first, second = uuid4().hex, uuid4().hex
    try:
        for sid in (first, second):
            session = create_agent_session(sid)
            await session.pre_run()
            session.update_state({"stored": sid})
            await session.commit()
            assert await store.session_exists(sid)
            assert await builtin.session_exists(sid)
            assert provider.create().session_exists(sid)
            assert await provider_store.session_exists(sid)
            assert RustCheckpointerFactory.get_checkpointer().session_exists(sid) is True

        await store.release(first)
        assert not await store.session_exists(first)
        assert not await provider_store.session_exists(first)
        assert await store.session_exists(second)
        for sid, expected in ((first, None), (second, second)):
            resumed = create_agent_session(sid)
            await resumed.pre_run()
            assert resumed.get_state("stored") == expected
    finally:
        await store.release(first)
        await store.release(second)


async def test_python_default_overrides_do_not_replace_the_memory_provider():
    sid = uuid4().hex
    memory = CheckpointerFactory.get_checkpointer("in_memory")
    first, second = Checkpointer(), Checkpointer()
    try:
        CheckpointerFactory.set_default_checkpointer(first)
        previous = Session(sid)
        await previous.pre_run()
        CheckpointerFactory.set_default_checkpointer(second)
        current = Session(sid)
        await current.pre_run()
        for session, value in ((previous, "previous"), (current, "current")):
            session.update_state({"owner": value})
            await session.commit()
        for backend, expected in ((first, "previous"), (second, "current")):
            restored = Session(sid, checkpointer=backend)
            await restored.pre_run()
            assert restored.get_state("owner") == expected
        assert RustSession(sid).checkpointer().session_exists(sid)
        assert await CheckpointerFactory.get_checkpointer("unknown").session_exists(sid)
        assert not await memory.session_exists(sid)
        assert not await CheckpointerFactory.get_checkpointer("in_memory").session_exists(sid)
        builtin = await CheckpointerFactory.create("in_memory")
        assert not await builtin.session_exists(sid)
    finally:
        CheckpointerFactory.set_default_checkpointer(None)
        await first.release(sid)
        await second.release(sid)
    restored = Session(sid)
    try:
        await restored.pre_run()
        assert await memory.session_exists(sid)
    finally:
        await memory.release(sid)


async def test_explicit_checkpointer_handles_live_sessions_and_value_views():
    sid, key = uuid4().hex, uuid4().hex
    CheckpointerFactory.set_checkpointer(key, Checkpointer())
    cp = CheckpointerFactory.get_checkpointer(key)
    try:
        session = Session(sid, agent_id="a")
        await cp.pre_agent_execute(session, {"query": "hello"})
        assert session.get_state("__interactive_input__") == [{"query": "hello"}]
        session.update_state({"saved": 1})
        await cp.interrupt_agent_execute(session)
        other = RustSession(sid, agent_id="a")
        await cp.pre_agent_execute(other)
        assert other.get_state("saved") == 1
        other.update_state({"saved": 2})
        await cp.post_agent_execute(other)
        resumed = Session(sid, agent_id="a")
        await cp.pre_agent_execute(resumed)
        assert resumed.get_state("saved") == 2
        assert await cp.session_exists(sid)
        assert not await CheckpointerFactory.get_checkpointer().session_exists(sid)
        await cp.pre_agent_execute({"session_id": sid, "agent_id": "b"})
        await cp.post_agent_execute({"session_id": sid, "agent_id": "b", "state": {"key": 3}})
        assert await cp.pre_agent_execute({"session_id": sid, "agent_id": "b"}) == {"key": 3}
    finally:
        await cp.release(sid)


async def test_team_hooks_keep_distinct_team_state_for_a_session():
    cp = Checkpointer()
    team = {"session_id": uuid4().hex, "team_id": "first"}
    await cp.pre_agent_team_execute(team)
    await cp.post_agent_team_execute({**team, "state": {"status": "ready"}})
    assert await cp.pre_agent_team_execute(team) == {"status": "ready"}
    assert await cp.pre_agent_team_execute({**team, "team_id": "other"}) == {}
    await cp.release(team["session_id"])
    assert not await cp.session_exists(team["session_id"])


async def test_stream_iterator_preserves_schema_and_close_does_not_commit():
    session = create_agent_session()
    await session.write_stream(OutputSchema(type="llm_output", index=2, payload={"content": "first"}))
    await session.write_custom_stream({"custom": "second"})
    await session.close_stream()
    frames = [frame async for frame in session.stream_iterator()]
    assert frames == [
        {"type": "llm_output", "index": 2, "payload": {"content": "first"}},
        {"type": StreamMode.CUSTOM.value, "index": 0, "payload": {"custom": "second"}},
    ]
    first = frames[0]
    assert first.type == "llm_output" and first.index == 2
    assert first.payload == {"content": "first"}
    first.payload = {"content": "updated"}
    assert first["payload"] == first.payload
    assert not await CheckpointerFactory.get_checkpointer().session_exists(session.get_session_id())


async def test_stream_consumer_is_exclusive_until_closed_or_cancelled():
    session = create_agent_session()
    await session.write_stream({"v": 1})
    consumer = session.stream_iterator()
    assert (await anext(consumer)).payload == {"v": 1}
    with pytest.raises(RuntimeError, match="consumer"):
        await anext(session.stream_iterator())
    await consumer.aclose()
    waiting = asyncio.create_task(anext(session.stream_iterator()))
    await asyncio.sleep(0)
    waiting.cancel()
    with pytest.raises(asyncio.CancelledError):
        await waiting
    session.write_stream_sync({"v": 2})
    resumed = session.stream_iterator()
    assert (await asyncio.wait_for(anext(resumed), timeout=2)).payload == {"v": 2}
    await session.close_stream()
    assert [chunk async for chunk in resumed] == []


async def test_async_post_run_closes_stream_and_commits_session():
    session = create_agent_session()
    sid = session.get_session_id()
    store = CheckpointerFactory.get_checkpointer()
    try:
        await session.pre_run()
        session.update_state({"key": 1})
        await session.write_stream({"a": 42})
        await session.post_run()
        await session.post_run()
        assert [item.payload async for item in session.stream_iterator()] == [{"a": 42}]
        recovered = create_agent_session(sid)
        await recovered.pre_run()
        assert recovered.get_state("key") == 1
    finally:
        await store.release(sid)
