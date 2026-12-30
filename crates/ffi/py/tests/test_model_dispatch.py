"""自定义模型的构造、调用上下文、结果和流式超时。"""

import asyncio
import contextvars
import json
import subprocess
import sys
from email.parser import BytesHeaderParser
from uuid import uuid4

import pytest

from openjiuwen_py import _rust
from openjiuwen_py.common import BaseError
from openjiuwen_py.model import (
    AssistantMessage,
    AssistantMessageChunk,
    BaseModelClient,
    Model,
    ModelClientConfig,
    ModelStreamEvent,
    ModelStreamEventKind,
    ReferenceStreamContract,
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


@pytest.mark.parametrize("stream", [False, True])
async def test_agent_uses_injected_model_name_until_explicit_override(provider, stream):
    names = []

    class Client(BaseModelClient):
        async def invoke(self, messages, **kwargs):
            names.append(kwargs["model"])
            return AssistantMessage(content="ok", name="client", metadata={"trace": "t"})

    register_model_client(provider, Client)
    model = Model({"client_provider": provider}, {"model_name": "built-name"})
    (chunk,) = [part async for part in model.stream("direct")]
    assert (chunk.name, chunk.metadata) == ("client", {"trace": "t"})
    agent = ReActAgent(AgentCard(name="agent")).set_llm(model)
    try:
        for name in ("", "overridden"):
            agent.configure(ReActAgentConfig(model_name=name))
            if stream:
                async for _ in agent.stream("question"):
                    pass
            else:
                await agent.invoke("question")
        assert names == ["built-name", "built-name", "overridden"]
    finally:
        await agent.close()


async def test_configured_client_uses_python_registry_and_tracks_model_config(provider):
    requests = []

    class Client(BaseModelClient):
        async def invoke(self, messages, **kwargs):
            requests.append((self, kwargs["temperature"], self.model_client_config.api_key))
            return AssistantMessage(content="ok")

    register_model_client(provider, Client)
    config = ReActAgentConfig(
        model_client_config={"client_provider": provider, "api_key": "first"},
        model_config_obj={"model_name": "test", "temperature": 0.3},
    )
    agent = ReActAgent(AgentCard(name="agent"), config)
    try:
        await agent.invoke("initial")
        original = requests[-1][0]
        agent.configure(config.configure_max_iterations(3))
        async for _ in agent.stream("same client"):
            pass
        assert requests == [(original, 0.3, "first")] * 2

        config.model_config_obj.temperature = 0.6
        await agent.configure(config).invoke("rebuilt")
        assert requests[-1][0] is not original and requests[-1][1:] == (0.6, "first")

        injected = Model({"client_provider": provider, "api_key": "injected"}, {"temperature": 0.4})
        agent.set_llm(injected)
        config.model_config_obj.temperature = 0.7
        await agent.configure(config).invoke("injected")
        assert requests[-1] == (injected._client, 0.4, "injected")
        await agent.set_llm(None).invoke("restored")
        assert requests[-1][1:] == (0.7, "first")
        agent.set_llm(injected)
        agent.configure(config.configure_model_provider(provider, "second", ""))
        await agent.invoke("switched")
        assert requests[-1][1:] == (0.7, "second")
        assert agent._rust.get_config()["model_client_config"]["client_provider"] == provider
    finally:
        await agent.close()


async def test_independent_model_stream_errors_survive_until_read_or_closed(provider):
    pending = _rust.pending_python_exceptions()
    failures = [LookupError(str(i)) for i in range(40)]

    class Client(BaseModelClient):
        async def invoke(self, messages, **kwargs):
            raise AssertionError("unexpected invoke")

        async def stream(self, messages, **kwargs):
            yield AssistantMessageChunk(content="first")
            raise failures[int(messages[0].content)]

    register_model_client(provider, Client)
    model = Model({"client_provider": provider})
    streams = [model.stream(str(i)) for i in range(len(failures))]
    try:
        await asyncio.gather(*(anext(stream) for stream in streams))
        # 所有生产任务先失败，消费端留到下一次拉取再处理异常。
        async def wait_for_failures():
            while _rust.pending_python_exceptions() < pending + len(failures):
                await asyncio.sleep(0.01)

        await asyncio.wait_for(wait_for_failures(), 3)
        await streams[-1].aclose()
        for stream, failure in zip(streams[:-1], failures[:-1]):
            with pytest.raises(LookupError) as caught:
                await anext(stream)
            assert caught.value is failure
    finally:
        await asyncio.gather(*(stream.aclose() for stream in streams))
    assert _rust.pending_python_exceptions() == pending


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

@pytest.mark.parametrize("first", [True, False])
async def test_framing_deltas_do_not_restart_output_deadlines(provider, first):
    closed = asyncio.Event()

    class Client(BaseModelClient):
        async def invoke(self, messages, **kwargs):
            raise AssertionError("unexpected invoke")

        async def stream(self, messages, **kwargs):
            try:
                if not first:
                    yield AssistantMessageChunk(reasoning_content="thinking")
                while True:
                    yield AssistantMessageChunk(content="")
                    await asyncio.sleep(0.02)
            finally:
                closed.set()

    register_model_client(provider, Client)
    model = Model(ModelClientConfig(
        client_provider=provider,
        stream_first_chunk_timeout=0.20 if first else None,
        stream_idle_timeout=None if first else 0.20,
    ))
    frames = []
    with pytest.raises(BaseError, match=("first" if first else "idle") + " chunk timed out"):
        async for frame in model.stream("hi", timeout=3):
            frames.append(frame)
    assert frames
    assert all(not chunk.carries_output_token() for chunk in frames[int(not first):])
    await asyncio.wait_for(closed.wait(), timeout=2)


async def test_optional_sampling_and_transport_options_round_trip(provider):
    calls = []

    class Client(BaseModelClient):
        async def invoke(self, messages, **kwargs):
            calls.append((kwargs["temperature"], kwargs["top_p"]))
            return AssistantMessage(content="ok")

    register_model_client(provider, Client)
    config = ModelClientConfig(
        client_provider=provider, timeout=1.25, stream_first_chunk_timeout=None, custom_option=42
    )
    model = Model(config, {"model": "name"})
    await model.invoke("defaults")
    await model.invoke("zero", temperature=0.0)
    await model.invoke("top-p", top_p=0.3)
    assert calls == [(None, None), (0.0, None), (None, 0.3)]
    client = model._client.model_client_config
    assert client.timeout == 1.25
    assert client.stream_first_chunk_timeout is None
    assert client.stream_idle_timeout == 180.0
    assert client.extra == {"custom_option": 42}
    agent = ReActAgent(
        AgentCard(name="agent"),
        ReActAgentConfig(model_client_config=config, model_config_obj={"model": "name"}),
    )
    try:
        wire = agent._rust.get_config()
        assert wire["model_client_config"]["stream_first_chunk_timeout"] is None
        assert wire["model_client_config"]["stream_idle_timeout"] == 180.0
        assert "openjiuwen.transport" not in wire["model_client_config"]
        await agent.invoke("default")
        assert calls[-1] == (None, None)
    finally:
        await agent.close()


@pytest.mark.parametrize(
    "name,shared", [("OpenAI", False), ("InferenceAffinity", False), ("inference_affinity", True)]
)
async def test_http_preserves_subsecond_timeout_and_omits_missing_sampling(name, shared):
    requests = []

    async def respond(reader, writer):
        try:
            await reader.readline()
            headers = BytesHeaderParser().parsebytes(await reader.readuntil(b"\r\n\r\n"))
            requests.append(json.loads(await reader.readexactly(int(headers["Content-Length"]))))
            body = b'{"choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}]}'
            writer.write(
                b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n"
                + f"Content-Length: {len(body)}\r\n\r\n".encode()
                + body
            )
            await writer.drain()
        finally:
            writer.close()
            await writer.wait_closed()

    async with await asyncio.start_server(respond, "127.0.0.1", 0) as server:
        config = ModelClientConfig(
            client_provider=name,
            api_key="test",
            api_base=f"http://127.0.0.1:{server.sockets[0].getsockname()[1]}",
            use_shared_llm_http_client=shared,
            timeout=0.75,
            stream_first_chunk_timeout=None,
            stream_idle_timeout=None,
        )
        model = Model(config, {"model": "test"})
        await model.invoke("defaults")
        await model.invoke("zero", temperature=0.0)
        agent = ReActAgent(AgentCard(name="agent"), ReActAgentConfig(model_client_config=config))
        try:
            client = agent._rust.get_config()["model_client_config"]
            assert client["timeout"] == 0.75
            assert client["use_shared_llm_http_client"] is shared
        finally:
            await agent.close()
    assert "temperature" not in requests[0] and "top_p" not in requests[0]
    assert requests[1]["temperature"] == 0.0 and "top_p" not in requests[1]
    for payload in [client, *requests]:
        assert not any(key.startswith("openjiuwen.") for key in payload)


async def test_stream_capabilities_are_opt_in_and_preserve_typed_events(provider):
    seen = []
    event = ModelStreamEvent(kind=ModelStreamEventKind.RESPONSE_STARTED, response_id="r1")

    class Client(BaseModelClient):
        def supports_stream_events(self):
            return True

        def supports_reference_streaming(self):
            return True

        async def invoke(self, messages, **kwargs):
            assert "stream_events" not in kwargs
            contract = kwargs.get("reference_stream_contract")
            if contract is not None:
                contract.observer("started")
            return AssistantMessage(content="answer")

        async def stream(self, messages, **kwargs):
            if kwargs.get("stream_events"):
                yield AssistantMessageChunk(stream_events=(event,))
            yield AssistantMessageChunk(content="answer", metadata={"_openjiuwen_stream_events": "user"})

    register_model_client(provider, Client)
    model = Model({"client_provider": provider})
    assert model.supports_reference_streaming()
    await model.invoke("hi", stream_events=True)
    await model.invoke("hi", reference_stream_contract=ReferenceStreamContract(observer=seen.append))
    assert seen == ["started"]
    assert len([chunk async for chunk in model.stream("hi")]) == 1
    update, response = [chunk async for chunk in model.stream("hi", stream_events=True)]
    assert update.stream_events == (event,)
    assert update.carries_only_stream_events()
    assert not update.carries_output_token()
    assert "stream_events" not in update.model_dump()
    assert response.carries_output_token()
    assert response.metadata == {"_openjiuwen_stream_events": "user"}


async def test_unsupported_model_capabilities_do_not_leak_to_request(provider):
    class Client(BaseModelClient):
        async def invoke(self, messages, **kwargs):
            assert "stream_events" not in kwargs
            return AssistantMessage(content="answer")

    register_model_client(provider, Client)
    model = Model({"client_provider": provider})
    assert not model.supports_reference_streaming()
    with pytest.raises(BaseError, match="Reference streaming is unsupported"):
        await model.invoke("hi", reference_stream_contract=ReferenceStreamContract())
    assert [chunk.content async for chunk in model.stream("hi", stream_events=True)] == ["answer"]
