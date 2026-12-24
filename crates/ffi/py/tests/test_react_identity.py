"""业务会话、持久化键、系统提示词与可选 KV Cache 亲和协议。"""

import asyncio
from uuid import uuid4

import pytest

from openjiuwen_py.model import (
    KV_CACHE_AFFINITY_SESSION_ID_ENV,
    AssistantMessage,
    AssistantMessageChunk,
    Model,
    ModelClientConfig,
    ModelRequestConfig,
    UserMessage,
    register_model_client,
    unregister_model_client,
)
from openjiuwen_py.session import CheckpointerFactory, create_agent_session
from openjiuwen_py.single_agent import AgentCard, AgentRail, ReActAgent, ReActAgentConfig


class CaptureModel:
    def __init__(self, *, supports=True):
        self.supports = supports
        self.lineages = []
        self.requests = []

    def supports_kv_cache_affinity(self):
        return self.supports

    def build_kv_cache_affinity_invoke_kwargs(
        self, *, session, session_id, parent_session_id, enable_kv_cache_affinity
    ):
        assert enable_kv_cache_affinity is True
        self.lineages.append((session, session_id, parent_session_id))
        return {"affinity_hint": [session_id, parent_session_id], "messages": [], "model": "override"}

    async def invoke(self, messages, **kwargs):
        self.requests.append(([msg.content for msg in messages], kwargs))
        return AssistantMessage(content="reply")

    async def stream(self, messages, **kwargs):
        response = await self.invoke(messages, **kwargs)
        yield AssistantMessageChunk(content=response.content, finish_reason="stop")


def _agent(model, config=None):
    return ReActAgent(AgentCard(id=uuid4().hex), config).set_llm(model)


@pytest.mark.parametrize("reset", ["clear_session", "replace_engine"])
async def test_agent_context_handle_survives_turns_but_not_session_reuse(reset):
    agent = _agent(CaptureModel())
    engine = agent.context_engine
    store = CheckpointerFactory.get_checkpointer()
    sid, other = uuid4().hex, uuid4().hex
    try:
        await agent.invoke({"query": "first", "conversation_id": sid})
        old = engine.get_context(session_id=sid)
        await agent.invoke({"query": "other", "conversation_id": other})
        unrelated = engine.get_context(session_id=other)
        agent.configure(ReActAgentConfig(max_iterations=2))
        await agent.invoke({"query": "second", "conversation_id": sid})
        alias = engine.get_context(session_id=sid)
        await old.add_messages(UserMessage(content="edit"))
        assert [m.content for m in await alias.get_messages()] == ["first", "reply", "second", "reply", "edit"]

        await store.release(sid)
        if reset == "clear_session":
            await engine.clear_context(session_id=sid)
            assert [m.content for m in unrelated.get_messages_sync()] == ["other", "reply"]
        else:
            agent.configure(ReActAgentConfig(context_engine_config={"max_context_message_num": 50}))
            with pytest.raises(RuntimeError, match="cleared"):
                unrelated.get_messages_sync()
        assert engine.get_context(session_id=sid) is None

        await agent.invoke({"query": "new", "conversation_id": sid})
        fresh = engine.get_context(session_id=sid)
        with pytest.raises(RuntimeError, match="cleared"):
            await old.get_messages()
        with pytest.raises(RuntimeError, match="cleared"):
            await alias.add_messages(UserMessage(content="stale"))
        with pytest.raises(RuntimeError, match="cleared"):
            old.clear_messages_sync()
        assert [m.content for m in await fresh.get_messages()] == ["new", "reply"]
    finally:
        await store.release(sid)
        await store.release(other)


async def test_render_turn_inputs_and_keep_session_key_private_after_rail_mutation():
    seen = []

    class Observe(AgentRail):
        async def before_invoke(self, ctx):
            seen.append(("before", ctx.inputs.conversation_id, ctx.session.get_session_id()))
            ctx.extra["memory_variables"] = {"speaker": "agent", "count": 42}

        async def before_model_call(self, ctx):
            await ctx.context.add_messages(UserMessage(content="extra"))

        async def after_invoke(self, ctx):
            seen.append(("after", ctx.inputs.conversation_id, ctx.session.get_session_id()))

    template = "{{conversation_id}}|{{query}}|{{topic}}|{{speaker}}|{{count}}"
    config = ReActAgentConfig(prompt_template=[{"role": "system", "content": template}])
    model = CaptureModel()
    agent = _agent(model, config)
    agent.add_prompt_builder_section("tools", "keep {{query}}")
    await agent.register_rail(Observe())
    sid = uuid4().hex
    session = create_agent_session(sid, card=agent.card)
    await session.pre_run()
    try:
        await agent.invoke(
            {"query": "first", "conversation_id": "visible", "topic": "book", "speaker": "input", "count": 1},
            session,
        )
        async for _ in agent.stream("second", session):
            pass
    finally:
        await session.post_run()
        await CheckpointerFactory.get_checkpointer().release(sid)

    assert seen == [
        ("before", "visible", sid), ("after", "visible", sid),
        ("before", None, sid), ("after", None, sid),
    ]
    first, second = (messages for messages, _ in model.requests)
    assert first[0] == "visible|first|book|agent|{{count}}\n\nkeep {{query}}"
    assert second[0] == "{{conversation_id}}|second|{{topic}}|agent|{{count}}\n\nkeep {{query}}"
    assert first[-1] == second[-1] == "extra"
    assert template in agent.prompt_builder.build()


def test_affinity_config_rejects_unsupported_cache_release():
    with pytest.raises(NotImplementedError, match="release"):
        ReActAgentConfig(kv_cache_affinity_config={"enable_kv_cache_release": True})
    with pytest.raises(ValueError, match="release"):
        ReActAgentConfig().configure_kv_cache_affinity(
            enable_kv_cache_affinity=True, enable_kv_cache_release=True
        )


@pytest.mark.parametrize("enabled,supported", [(False, True), (True, False), (True, True)])
async def test_affinity_requires_opt_in_and_provider_support(enabled, supported):
    model = CaptureModel(supports=supported)
    config = ReActAgentConfig()
    if enabled:
        config.configure_kv_cache_affinity(enable_kv_cache_affinity=True)
    agent = _agent(model, config)
    sid = uuid4().hex
    session = create_agent_session(
        sid, envs={KV_CACHE_AFFINITY_SESSION_ID_ENV: " child "}, parent_session_id="parent", card=agent.card
    )
    try:
        await agent.invoke({"query": "ask", "conversation_id": "public"}, session)
    finally:
        await CheckpointerFactory.get_checkpointer().release(sid)
    messages, kwargs = model.requests[0]
    assert messages == ["ask"] and kwargs["model"] != "override"
    assert "session_id" not in kwargs and "parent_session_id" not in kwargs
    if enabled and supported:
        assert model.lineages == [(session, "child", "parent")]
        assert kwargs["affinity_hint"] == ["child", "parent"]
    else:
        assert not model.lineages and "affinity_hint" not in kwargs


async def test_registered_model_keeps_concurrent_session_lineages_separate():
    client = CaptureModel()
    provider = f"affinity_{uuid4().hex}"
    register_model_client(provider, client)
    first, second = uuid4().hex, uuid4().hex
    try:
        model = Model(
            ModelClientConfig(client_provider=provider, api_key="k", api_base="http://localhost"),
            ModelRequestConfig(model_name="model"),
        )
        config = ReActAgentConfig(kv_cache_affinity_config={"enable_kv_cache_affinity": True})
        a, b = _agent(model, config), _agent(model, config)

        async def consume_stream():
            async for _ in b.stream({"query": "b", "conversation_id": second}):
                pass

        await asyncio.gather(
            a.invoke({"query": "a", "conversation_id": first, "parent_session_id": "parent"}),
            consume_stream(),
        )
        assert {messages[-1]: kwargs["affinity_hint"] for messages, kwargs in client.requests} == {
            "a": [first, "parent"],
            "b": [second, second],
        }
        await model.invoke("outside")
        assert "affinity_hint" not in client.requests[-1][1]
    finally:
        unregister_model_client(provider)
        for sid in (first, second):
            await CheckpointerFactory.get_checkpointer().release(sid)
