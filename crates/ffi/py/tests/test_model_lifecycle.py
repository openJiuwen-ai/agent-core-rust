"""模型主动取消、重试、回调载荷和并发工具提前收尾。"""

import asyncio
from uuid import uuid4

import pytest

from openjiuwen_py import _rust
from openjiuwen_py.model import AssistantMessage, AssistantMessageChunk, ToolCall
from openjiuwen_py.session import CheckpointerFactory
from openjiuwen_py.single_agent import AgentCard, AgentRail, InvokeInputs, ReActAgent, ReActAgentConfig
from openjiuwen_py.tool import LocalFunction, ToolCard


class ScriptedModel:
    def __init__(self, *steps):
        self.steps = iter(steps)
        self.calls = 0

    async def invoke(self, messages, **kwargs):
        self.calls += 1
        step = next(self.steps)
        if isinstance(step, BaseException):
            raise step
        return step

    async def stream(self, messages, **kwargs):
        message = await self.invoke(messages)
        yield AssistantMessageChunk(content=message.content, tool_calls=message.tool_calls)


@pytest.fixture
async def agent():
    sid = uuid4().hex
    instance = ReActAgent(AgentCard(id=sid, name="model"), ReActAgentConfig(parallel_tool_calls=True))
    try:
        yield instance
    finally:
        await CheckpointerFactory.get_checkpointer().release(sid)
        await instance.close()


async def _run(agent, stream):
    inputs = {"query": "hello", "conversation_id": agent.card.id}
    if stream:
        return [frame async for frame in agent.stream(inputs)]
    return await agent.invoke(inputs)


@pytest.mark.parametrize("stream", [False, True])
async def test_model_cancellation_cannot_be_retried_or_replaced(agent, stream):
    cancellation = asyncio.CancelledError("provider stopped")
    model = ScriptedModel(cancellation, AssistantMessage(content="unexpected success"))
    events = []

    class Observe(AgentRail):
        async def on_model_exception(self, ctx):
            events.append("retry")
            ctx.request_retry()

        async def after_invoke(self, ctx):
            events.append("after")

        async def on_invoke_completed(self, ctx):
            events.append("completed")

    agent.set_llm(model)
    await agent.register_rail(Observe())
    pending = _rust.pending_python_exceptions()
    frames = []
    with pytest.raises(asyncio.CancelledError) as caught:
        if stream:
            async for frame in agent.stream({"query": "hello", "conversation_id": agent.card.id}):
                frames.append(frame)
        else:
            await _run(agent, stream)
    assert not frames
    assert caught.value is cancellation
    assert events == ["after"]
    assert model.calls == 1
    assert _rust.pending_python_exceptions() == pending
    context = agent.context_engine.get_context(session_id=agent.card.id)
    assert [m.content for m in await context.get_messages()] == ["hello", "[Request cancelled by user]"]


@pytest.mark.parametrize("stream", [False, True])
@pytest.mark.parametrize("outcome", ["retry", "fallback", "failure"])
async def test_model_recovery_releases_consumed_errors_and_keeps_final_error(agent, stream, outcome):
    terminal = LookupError("last failure")
    reply = terminal if outcome == "failure" else AssistantMessage(content="second attempt")
    model = ScriptedModel(ValueError("first failure"), reply)
    attempts, completed = [], []

    class Recover(AgentRail):
        async def on_model_exception(self, ctx):
            attempts.append(ctx.retry_attempt)
            if outcome == "fallback":
                ctx.inputs.response = AssistantMessage(content="recovered")
            elif len(attempts) == 1:
                ctx.request_retry()

        async def on_invoke_completed(self, ctx):
            completed.append(ctx.inputs)

    agent.set_llm(model)
    await agent.register_rail(Recover())
    pending = _rust.pending_python_exceptions()
    if outcome == "failure":
        with pytest.raises(LookupError) as caught:
            await _run(agent, stream)
        assert caught.value is terminal
        assert attempts == [0, 1] and not completed
    else:
        await _run(agent, stream)
        assert attempts == [0]
        assert model.calls == (1 if outcome == "fallback" else 2)
        (inputs,) = completed
        assert isinstance(inputs, InvokeInputs)
        assert inputs.query == "hello"
        assert inputs.result["output"] == ("recovered" if outcome == "fallback" else "second attempt")
    assert _rust.pending_python_exceptions() == pending


@pytest.mark.parametrize("stream", [False, True])
async def test_concurrent_retries_release_failures_before_returning_to_python(stream):
    """返回后无需等待模型后台任务退出，每个调用已释放自己消费的重试异常。"""
    baseline = _rust.pending_python_exceptions()

    class RetryOnce(AgentRail):
        async def on_model_exception(self, ctx):
            if ctx.retry_attempt == 0:
                ctx.request_retry()

    async def run_one():
        instance = ReActAgent(AgentCard(name="retry"))
        terminal = LookupError("terminal")
        instance.set_llm(ScriptedModel(ValueError("retry"), terminal))
        try:
            await instance.register_rail(RetryOnce())
            with pytest.raises(LookupError) as caught:
                if stream:
                    async for _ in instance.stream("query"):
                        pass
                else:
                    await instance.invoke("query")
            assert caught.value is terminal
        finally:
            await instance.close()

    await asyncio.gather(*(run_one() for _ in range(8)))
    assert _rust.pending_python_exceptions() == baseline


@pytest.mark.parametrize("stream", [False, True])
async def test_interrupted_tool_group_publishes_extras_without_spurious_after_tool(agent, stream):
    ready, stopped = asyncio.Event(), asyncio.Event()
    token = object()
    observed = []

    class StopGroup(AgentRail):
        async def before_tool_call(self, ctx):
            if ctx.inputs.tool_name == "waiting":
                ctx.extra["pending"] = token
                ready.set()
                try:
                    await asyncio.Event().wait()
                finally:
                    stopped.set()
            else:
                await ready.wait()
                ctx.extra["reason"] = "stop"
                ctx.request_force_finish({"output": "stop", "result_type": "answer"})

        async def after_tool_call(self, ctx):
            observed.append("after_tool")

        async def after_invoke(self, ctx):
            observed.append((ctx.extra.get("pending"), ctx.extra.get("reason")))

    calls = [ToolCall(id=name, name=name, arguments="{}") for name in ("waiting", "stop")]
    agent.set_llm(ScriptedModel(AssistantMessage(content="", tool_calls=calls)))
    for call in calls:
        agent.ability_manager.add_tool(LocalFunction(ToolCard(name=call.name), lambda: observed.append("body")))
    await agent.register_rail(StopGroup())
    await asyncio.wait_for(_run(agent, stream), 3)
    await asyncio.wait_for(stopped.wait(), 2)
    assert observed == [(token, "stop")]
