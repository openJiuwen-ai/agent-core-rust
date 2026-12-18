"""自定义模型的构造、调用上下文、结果和流式超时。"""

import asyncio
import contextvars
import json
import subprocess
import sys
from uuid import uuid4

import pytest

from openjiuwen_py.common import BaseError
from openjiuwen_py.model import (
    AssistantMessage,
    AssistantMessageChunk,
    BaseModelClient,
    Model,
    ModelClientConfig,
    register_model_client,
    unregister_model_client,
)
from openjiuwen_py.session import CheckpointerFactory
from openjiuwen_py.single_agent import AgentCard, ReActAgent, ReActAgentConfig


@pytest.fixture
def provider():
    name = uuid4().hex
    try:
        yield name
    finally:
        unregister_model_client(name)


def test_concurrent_first_access_constructs_once():
    # 单独的进程能在锁顺序回归时超时退出，避免拖住整个测试套件。
    script = """
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from openjiuwen_py.model import Model, register_model_client

started = threading.Event()
created = []
class Client:
    def __init__(self):
        created.append(self)
        started.set()
        time.sleep(0.15)

register_model_client("concurrent", Client)
model = Model({"client_provider": "concurrent"})
with ThreadPoolExecutor(max_workers=2) as pool:
    first = pool.submit(lambda: model._client)
    assert started.wait(2)
    second = pool.submit(lambda: model._client)
    assert first.result() is second.result()
    assert created == [first.result()]
"""
    subprocess.run([sys.executable, "-c", script], check=True, timeout=10)


def test_reentrant_client_initialization_fails_and_can_be_retried(provider):
    class Client:
        calls = 0

        def __init__(self):
            Client.calls += 1
            if Client.calls == 1:
                model._client

    register_model_client(provider, Client)
    model = Model({"client_provider": provider})
    with pytest.raises(RuntimeError, match="recursive model client initialization"):
        model._client
    retried_client = model._client
    assert isinstance(retried_client, Client)
    assert model._client is retried_client
    assert Client.calls == 2


async def test_contextvars_are_isolated_per_model_call_and_retained_between_chunks(provider):
    trace = contextvars.ContextVar("trace", default="missing")

    class Client(BaseModelClient):
        async def invoke(self, messages, **kwargs):
            value = trace.get()
            trace.set("invoke")
            await asyncio.sleep(0)
            return AssistantMessage(content=value)

        async def stream(self, messages, **kwargs):
            yield AssistantMessageChunk(content=trace.get())
            trace.set("stream")
            yield AssistantMessageChunk(content=trace.get())

    register_model_client(provider, Client)
    model = Model({"client_provider": provider})

    async def run(label):
        trace.set(label)
        assert (await model.invoke("hi")).content == label
        assert [chunk.content async for chunk in model.stream("hi")] == [label, "stream"]
        assert trace.get() == label

    await asyncio.gather(run("one"), run("two"))


@pytest.mark.parametrize("content", [[{"type": "text", "text": "你好"}], {"code": 3}, None])
async def test_non_text_content_and_user_metadata_survive_invoke_and_parser(provider, content):
    metadata = {"content": "user data", "metadata": {"x": 1}}

    class Client(BaseModelClient):
        async def invoke(self, messages, **kwargs):
            return AssistantMessage(content=content, metadata=metadata, parser_content={"from": "client"})

    register_model_client(provider, Client)
    model = Model({"client_provider": provider})
    reply = await model.invoke("hi")
    assert reply.content == content
    assert reply.metadata == metadata
    assert reply.parser_content == {"from": "client"}
    parsed = await model.invoke("hi", output_parser=json.loads)
    assert parsed.content == content
    assert parsed.parser_content == content


@pytest.mark.parametrize("stream", [False, True])
async def test_agent_preserves_model_subclass_overrides_and_structured_history(provider, stream):
    content = [{"type": "text", "text": "wrapped"}]

    class Client(BaseModelClient):
        async def invoke(self, messages, **kwargs):
            return AssistantMessage(content="underlying")

    class WrappedModel(Model):
        async def invoke(self, messages, **kwargs):
            return AssistantMessage(content=content)

        async def stream(self, messages, **kwargs):
            yield AssistantMessageChunk(content="wrapped stream")

    register_model_client(provider, Client)
    agent = ReActAgent(AgentCard(id=provider, name="agent"), ReActAgentConfig())
    agent.set_llm(WrappedModel({"client_provider": provider}, {"model_name": "test"}))
    inputs = {"query": "hello", "conversation_id": provider}
    try:
        if stream:
            async for _ in agent.stream(inputs):
                pass
        else:
            await agent.invoke(inputs)
        context = agent.context_engine.get_context(session_id=provider)
        assert (await context.get_messages())[-1].content == ("wrapped stream" if stream else content)
    finally:
        await CheckpointerFactory.get_checkpointer().release(provider)
        await agent.close()


@pytest.mark.parametrize("first", [True, False])
async def test_custom_stream_timeout_cancels_generator(provider, first):
    closed = asyncio.Event()

    class Client(BaseModelClient):
        async def invoke(self, messages, **kwargs):
            raise AssertionError("unexpected invoke")

        async def stream(self, messages, **kwargs):
            try:
                if not first:
                    yield AssistantMessageChunk(content="first")
                await asyncio.Event().wait()
            finally:
                closed.set()

    register_model_client(provider, Client)
    config = ModelClientConfig(
        client_provider=provider,
        stream_first_chunk_timeout=0.1 if first else None,
        stream_idle_timeout=None if first else 0.1,
    )
    model = Model(config)
    assert model._client.model_client_config.stream_first_chunk_timeout == config.stream_first_chunk_timeout
    assert model._client.model_client_config.stream_idle_timeout == config.stream_idle_timeout
    assert model._client.model_client_config.use_shared_llm_http_client is True
    chunks = model.stream("hi", timeout=3)
    if not first:
        assert (await anext(chunks)).content == "first"
    with pytest.raises(BaseError, match=("first" if first else "idle") + " chunk timed out"):
        await anext(chunks)
    await asyncio.wait_for(closed.wait(), timeout=2)
