"""从公开门面验证会话和检查点共享、关闭、恢复及流接收器所有权。"""

import asyncio
import sqlite3
from contextlib import closing
from uuid import uuid4

import pytest

from openjiuwen_py.session import (
    KV_CACHE_AFFINITY_PARENT_SESSION_ID_ENV,
    Checkpointer,
    CheckpointerConfig,
    CheckpointerFactory,
    CheckpointerProvider,
    OutputSchema,
    PersistenceCheckpointer,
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


@pytest.mark.parametrize("cancel_first", [False, True])
async def test_stream_reuses_one_session_with_new_inputs_and_committed_state_each_turn(cancel_first):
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
        for query, inputs in [("one", {"query": "one"}), ("two", {"query": "two"}), ("three", "three")]:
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
    provider_key = uuid4().hex
    CheckpointerFactory.register(provider_key, CheckpointerProvider("in_memory"))
    provider_store = await CheckpointerFactory.create(CheckpointerConfig(type=provider_key))
    first, second = uuid4().hex, uuid4().hex
    try:
        for sid in (first, second):
            session = create_agent_session(sid)
            await session.pre_run()
            session.update_state({"stored": sid})
            await session.commit()
            assert await store.session_exists(sid)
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


@pytest.mark.parametrize("backend", ["memory", "sqlite"])
async def test_persistence_release_matches_the_entire_session_id(backend, tmp_path):
    spec = "memory" if backend == "memory" else f"sqlite:{tmp_path / 'checkpoints.db'}"
    persistence = PersistenceCheckpointer(spec)
    cp = Checkpointer(persistence.as_checkpointer())
    parent = f"会话-{uuid4().hex}"
    child = f"{parent}:child"
    try:
        await cp.post_agent_execute({"session_id": child, "state": {"owner": "child"}})
        assert not persistence.session_exists_sync(parent)
        assert not await cp.session_exists(parent)
        await cp.release(parent)
        assert await cp.pre_agent_execute(child) == {"owner": "child"}

        await cp.post_agent_execute({"session_id": parent, "state": {"owner": "parent"}})
        assert await cp.session_exists(parent) and await cp.session_exists(child)
        await cp.release(parent)
        assert not await cp.session_exists(parent)
        assert await cp.pre_agent_execute(child) == {"owner": "child"}

        await cp.post_agent_execute({"session_id": parent, "state": {"owner": "parent"}})
        await cp.release(child)
        assert not persistence.session_exists_sync(child)
        assert await cp.pre_agent_execute(parent) == {"owner": "parent"}
    finally:
        await cp.release(parent)
        await cp.release(child)


async def test_sqlite_legacy_ambiguity_is_quarantined_across_reopen_and_release(tmp_path):
    path = tmp_path / "old.db"

    def reopen():
        return Checkpointer(PersistenceCheckpointer(f"sqlite:{path}").as_checkpointer())

    key = "foo:agent:child:agent:worker:agent_state_blobs"
    old = [(key, b'{"global_state":{"owner":"old"}}'), (key + "_dump_type", b"rust_serialized")]
    with closing(sqlite3.connect(path)) as db:
        db.execute("CREATE TABLE kv (key TEXT PRIMARY KEY, value BLOB)")
        db.executemany("INSERT INTO kv VALUES (?, ?)", old)
        # 外部程序写入的 TEXT 行与会话同前缀。查询或释放检查点只需枚举键名。
        db.execute("INSERT INTO kv VALUES ('foo:unrelated', 'text')")
        db.commit()
    sessions = [
        {"session_id": "foo", "agent_id": "child:agent:worker"},
        {"session_id": "foo:agent:child", "agent_id": "worker"},
    ]
    cp = reopen()
    for session in sessions:
        assert not await cp.session_exists(session["session_id"])
        assert await cp.pre_agent_execute(session) == {}
        await cp.post_agent_execute({**session, "state": {"owner": session["session_id"]}})
    del cp
    cp = reopen()
    for session in sessions:
        sid = session["session_id"]
        assert await cp.session_exists(sid)
        assert await cp.pre_agent_execute(session) == {"owner": sid}
        await cp.release(sid)
        assert not await cp.session_exists(sid)
    del cp
    with closing(sqlite3.connect(path)) as db:
        assert db.execute("SELECT key, value FROM kv ORDER BY key").fetchall() == old + [("foo:unrelated", "text")]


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
