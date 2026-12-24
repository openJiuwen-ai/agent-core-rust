"""直调和 ReAct 驱动的工具执行、上下文及异常隔离。"""

import asyncio
import dataclasses
import json
from uuid import uuid4

import pytest

from openjiuwen_py import _rust
from openjiuwen_py.model import (
    AssistantMessage,
    AssistantMessageChunk,
    ToolCall,
    UserMessage,
)
from openjiuwen_py.runner import Runner
from openjiuwen_py.single_agent import (
    AbortError,
    AgentCallbackContext,
    AgentCard,
    AgentRail,
    ReActAgent,
    ReActAgentConfig,
)
from openjiuwen_py.tool import LocalFunction, ToolCard, ToolOutput


class _Model:
    def __init__(self, calls=()):
        self.calls = calls
        self.requests = []

    async def invoke(self, messages, **kwargs):
        self.requests.append(messages)
        if len(self.requests) == 1 and self.calls:
            return AssistantMessage(content="", tool_calls=self.calls)
        return AssistantMessage(content="done")

    async def stream(self, messages, **kwargs):
        message = await self.invoke(messages)
        yield AssistantMessageChunk(
            content=message.content, tool_calls=message.tool_calls
        )


def _agent(model, cap=100):
    config = ReActAgentConfig(
        context_engine_config={"max_context_message_num": cap}, parallel_tool_calls=True
    )
    return ReActAgent(AgentCard(id=uuid4().hex, name="test"), config).set_llm(model)


async def _run(entry, agent, model):
    try:
        if entry == "direct":
            results = await agent.ability_manager.execute(
                AgentCallbackContext(agent=agent),
                model.calls,
                parallel_tool_calls=True,
            )
            return [message for _, message in results]
        if entry == "invoke":
            await agent.invoke("old")
        else:
            async for _ in agent.stream("old"):
                pass
        return [message for message in model.requests[-1] if message.role == "tool"]
    finally:
        await agent.close()


@pytest.mark.parametrize("entry", ["direct", "invoke", "stream"])
@pytest.mark.parametrize("stage", ["started", "finished"])
async def test_runner_notification_timeout_preserves_dispatch_stage(monkeypatch, entry, stage):
    attempts, errors = [], []

    async def trigger(event, **kwargs):
        if event == f"_framework:tool_call_{stage}":
            await asyncio.Event().wait()

    async def step():
        attempts.append("step")
        return "ok"

    class Observe(AgentRail):
        async def on_tool_exception(self, ctx):
            errors.append((ctx.extra.get("openjiuwen.tool_stage"), ctx.extra["openjiuwen.tool_dispatched"]))
            if stage == "finished" and ctx.retry_attempt == 0:
                ctx.request_retry()

    monkeypatch.setattr(Runner.callback_framework, "trigger", trigger)
    model = _Model([ToolCall(id="call", name="step")])
    agent = _agent(model)
    agent.ability_manager.add_tool(LocalFunction(ToolCard(name="step", timeout_ms=100), step))
    await agent.register_rail(Observe())
    messages = await asyncio.wait_for(_run(entry, agent, model), 3)
    assert attempts == (["step"] if stage == "finished" else [])
    assert errors == [(f"runner_{stage}", stage == "finished")]
    assert f"Runner {stage} event failed" in messages[0].content
    assert "timed out" in messages[0].content


@pytest.mark.parametrize("success", [True, False])
async def test_tool_output_preserves_wire_result_separately_from_model_text(success):
    result = ToolOutput(success, data={"content": "ok", "ref": 7}, error=None if success else "denied")
    model = _Model([ToolCall(id="call", name="step")])
    agent = _agent(model)
    seen = []

    class Observe(AgentRail):
        async def after_tool_call(self, ctx):
            seen.append(ctx.inputs.tool_result)

    async def step():
        return result

    agent.ability_manager.add_tool(LocalFunction(ToolCard(name="step"), step))
    await agent.register_rail(Observe())
    try:
        frames = [f async for f in agent.stream("run") if f.type == "tool_result"]
    finally:
        await agent.close()
    assert len(seen) == 1 and seen[0] is result
    assert [json.loads(f.payload["tool_result"]) for f in frames] == [result.to_wire()]
    assert model.requests[-1][-1].content == ("ok" if success else "denied")


@pytest.mark.parametrize("entry", ["invoke", "stream_first_metadata", "stream_last_metadata"])
async def test_agent_preserves_tool_response_ids_and_message_metadata(entry):
    calls = [ToolCall(id=f"c{i}", index=i, name="step", response_item_id=f"item{i}") for i in range(2)]
    metadata = {"trace": "trace-id", "__openjiuwen_py_response_item_ids_v1": "user value"}
    observed = []

    class ModelWithIds(_Model):
        async def invoke(self, messages, **kwargs):
            message = await super().invoke(messages, **kwargs)
            if message.tool_calls:
                message.metadata = metadata
                message.name = "source"
            return message

        async def stream(self, messages, **kwargs):
            message = await self.invoke(messages, **kwargs)
            first = entry == "stream_first_metadata"
            for i, call in enumerate(message.tool_calls or []):
                yield AssistantMessageChunk(tool_calls=[call], metadata=message.metadata if first and i == 0 else {})
            yield AssistantMessageChunk(content=message.content, name=message.name, metadata={} if first else message.metadata)

    class Observe(AgentRail):
        async def after_model_call(self, ctx):
            if ctx.inputs.response.get("tool_calls"):
                observed.append(ctx.inputs.response)

        async def before_model_call(self, ctx):
            observed.extend(m for m in ctx.inputs.messages if m.get("tool_calls"))

    model = ModelWithIds(calls)
    agent = _agent(model)
    agent.ability_manager.add_tool(LocalFunction(ToolCard(name="step"), lambda: "ok"))
    await agent.register_rail(Observe())
    await _run(entry, agent, model)
    history = next(m for m in model.requests[-1] if m.role == "assistant")
    assert len(observed) == 2
    for message in [*observed, history.to_wire()]:
        assert message["name"] == "source"
        assert message["metadata"] == metadata
        assert [call["response_item_id"] for call in message["tool_calls"]] == ["item0", "item1"]


@pytest.mark.parametrize("entry", ["invoke", "stream"])
@pytest.mark.parametrize("count", [1, 2])
async def test_non_json_tool_fields_do_not_undo_redaction(entry, count):
    after, frames = [], []
    handles = {str(i): object() for i in range(count)}

    class Redact(AgentRail):
        async def on_tool_exception(self, ctx):
            msg = ctx.inputs.tool_msg
            ctx.inputs.tool_result = handles[msg.tool_call_id]
            ctx.inputs.tool_msg = dataclasses.replace(
                msg, content="redacted", metadata={"safe": True, "handle": object()}
            )

        async def after_tool_call(self, ctx):
            msg = ctx.inputs.tool_msg
            after.append((msg.tool_call_id, msg.content, msg.metadata, ctx.inputs.tool_result))
            ctx.inputs.tool_msg = dataclasses.replace(
                msg,
                content=f"safe-{msg.tool_call_id}",
                tool_call_id="replaced",
                metadata={"trace": 1, "bad": object()},
            )

    async def fail():
        raise ValueError("private-marker")

    model = _Model([ToolCall(id=key, name="fail", arguments="{}") for key in handles])
    agent = _agent(model)
    agent.ability_manager.add_tool(LocalFunction(ToolCard(name="fail"), fail))
    await agent.register_rail(Redact())
    try:
        if entry == "invoke":
            await agent.invoke("run")
        else:
            frames = [frame async for frame in agent.stream("run")]
    finally:
        await agent.close()
    assert sorted(after) == [(key, "redacted", {"safe": True}, obj) for key, obj in handles.items()]
    messages = [m for m in model.requests[-1] if m.role == "tool"]
    assert [(m.tool_call_id, m.content, m.metadata) for m in messages] == [
        (key, f"safe-{key}", {"trace": 1}) for key in handles
    ]
    if entry == "stream":
        assert "private-marker" not in str(frames)
        results = [frame["payload"] for frame in frames if frame["type"] == "tool_result"]
        assert [(r["tool_call_id"], json.loads(r["tool_result"])) for r in results] == [
            (key, {"error": f"safe-{key}"}) for key in handles
        ]


@pytest.mark.parametrize("event", ["on_tool_exception", "after_tool_call", "remove_message"])
async def test_invalid_tool_message_stops_before_model_and_error_frame(event):
    class Invalid(AgentRail):
        async def on_tool_exception(self, ctx):
            ctx.inputs.tool_msg.content = object() if event == "on_tool_exception" else "safe"

        async def after_tool_call(self, ctx):
            if event == "after_tool_call":
                ctx.inputs.tool_msg.content = object()
            elif event == "remove_message":
                ctx.inputs.tool_msg = None

    async def fail():
        raise ValueError("private-marker")

    model = _Model([ToolCall(id="call", name="fail", arguments="{}")])
    agent = _agent(model)
    agent.ability_manager.add_tool(LocalFunction(ToolCard(name="fail"), fail))
    await agent.register_rail(Invalid())
    frames = []
    try:
        with pytest.raises(ValueError, match=r"tool_msg\.content"):
            async for frame in agent.stream("run"):
                frames.append(frame)
    finally:
        await agent.close()
    assert len(model.requests) == 1
    assert "private-marker" not in str(frames)


async def test_retry_frames_hide_intermediate_error_and_preserve_business_result():
    attempts = []
    result = {"success": False, "error": "business", "data": [1, 2]}

    class Retry(AgentRail):
        async def on_tool_exception(self, ctx):
            ctx.request_retry()

        async def after_tool_call(self, ctx):
            ctx.inputs.tool_msg.content = "summary"

    async def flaky():
        attempts.append(True)
        if len(attempts) == 1:
            raise ValueError("private-marker")
        return result

    model = _Model([ToolCall(id="call", name="flaky", arguments="{}")])
    agent = _agent(model)
    agent.ability_manager.add_tool(LocalFunction(ToolCard(name="flaky"), flaky))
    await agent.register_rail(Retry())
    try:
        frames = [frame async for frame in agent.stream("run")]
    finally:
        await agent.close()
    assert len(attempts) == 2
    assert "private-marker" not in str(frames)
    events = [f for f in frames if f["type"] in ("tool_call", "tool_result")]
    assert [f["type"] for f in events] == ["tool_call", "tool_result"] * 2
    assert all(f["payload"]["tool_call_id"] == "call" for f in events)
    assert json.loads(events[1]["payload"]["tool_result"])["error"]
    assert json.loads(events[3]["payload"]["tool_result"]) == result
    assert model.requests[-1][-1].content == "summary"


@pytest.mark.parametrize("entry", ["direct", "invoke", "stream"])
@pytest.mark.parametrize("reject", [False, True])
@pytest.mark.parametrize("count", [1, 2])
async def test_exception_writeback_reaches_after_and_caller(entry, reject, count):
    executed, after = [], []

    class Redact(AgentRail):
        async def before_tool_call(self, ctx):
            if reject:
                raise AbortError("private")

        async def on_tool_exception(self, ctx):
            ctx.inputs.tool_msg = dataclasses.replace(
                ctx.inputs.tool_msg,
                content="redacted",
                metadata={"safe": True},
                tool_call_id="replaced",
            )
            if reject:
                ctx.request_retry()

        async def after_tool_call(self, ctx):
            msg = ctx.inputs.tool_msg
            after.append((msg.tool_call_id, msg.content, msg.metadata))

    async def fail():
        executed.append(True)
        raise ValueError("private")

    calls = [ToolCall(id=str(i), name="fail", arguments="{}") for i in range(count)]
    model = _Model(calls)
    agent = _agent(model)
    agent.ability_manager.add_tool(LocalFunction(ToolCard(name="fail"), fail))
    await agent.register_rail(Redact())
    messages = await _run(entry, agent, model)
    assert len(executed) == (0 if reject else count)
    expected = [(call.id, "redacted", {"safe": True}) for call in calls]
    assert sorted(after) == expected
    assert [(m.tool_call_id, m.content, m.metadata) for m in messages] == expected


@pytest.mark.parametrize("entry", ["direct", "invoke", "stream"])
@pytest.mark.parametrize(
    "policy", ["retry", "consume", "abort", "dispatch_unknown", "runner_finished"]
)
async def test_only_unconsumed_explicit_retry_reexecutes_failed_tool(entry, policy):
    attempts, after, actions = [], [], []

    class Retry(AgentRail):
        async def before_tool_call(self, ctx):
            if ctx.inputs.tool_name == "unstable":
                attempts.append(ctx.retry_attempt)

        async def on_tool_exception(self, ctx):
            if ctx.retry_attempt == 0:
                ctx.request_retry()
                if policy == "consume":
                    ctx.consume_retry_request()

        async def after_tool_call(self, ctx):
            after.append((ctx.inputs.tool_name, ctx.retry_attempt))

    async def unstable():
        actions.append("unstable")
        if actions.count("unstable") == 1:
            if policy == "abort":
                raise AbortError("failed")
            exc = ValueError("failed")
            if policy in {"dispatch_unknown", "runner_finished"}:
                exc._ojw_tool_stage = policy
            raise exc
        return "recovered"

    async def other():
        actions.append("other")
        return "done"

    calls = [
        ToolCall(id=name, name=name, arguments="{}") for name in ("unstable", "other")
    ]
    model = _Model(calls)
    agent = _agent(model)
    for fn in (unstable, other):
        agent.ability_manager.add_tool(LocalFunction(ToolCard(name=fn.__name__), fn))
    await agent.register_rail(Retry())
    messages = await _run(entry, agent, model)
    assert attempts == ([0, 1] if policy == "retry" else [0])
    assert actions.count("unstable") == len(attempts)
    assert actions.count("other") == 1
    assert sorted(after) == [("other", 0), ("unstable", attempts[-1])]
    assert ("recovered" if policy == "retry" else "failed") in messages[0].content


@pytest.mark.parametrize("entry", ["direct", "invoke", "stream"])
@pytest.mark.parametrize("rewrite", [False, True])
async def test_equivalent_file_paths_are_serialized(entry, rewrite):
    events = []
    ready = asyncio.Event()

    class Redirect(AgentRail):
        async def before_tool_call(self, ctx):
            args = ctx.inputs.tool_args
            index = int(
                (json.loads(args) if isinstance(args, str) else args)["file_path"]
            )
            if index == 0:
                await ready.wait()
            else:
                ready.set()
            ctx.inputs.tool_args = {"file_path": paths[index]}

    async def write_file(file_path):
        events.append(("begin", file_path))
        await asyncio.sleep(0.01)
        events.append(("end", file_path))
        return "done"

    paths = ["folder/../a", "a"]
    calls = [
        ToolCall(
            id=str(i), name="write_file", arguments=json.dumps({"file_path": path})
        )
        for i, path in enumerate(["0", "1"] if rewrite else paths)
    ]
    model = _Model(calls)
    agent = _agent(model)
    card = ToolCard(
        name="write_file",
        input_params={"properties": {"file_path": {"type": "string"}}},
    )
    agent.ability_manager.add_tool(LocalFunction(card, write_file))
    if rewrite:
        await agent.register_rail(Redirect())
    await asyncio.wait_for(_run(entry, agent, model), 3)
    assert events == [(kind, path) for path in paths for kind in ("begin", "end")]


@pytest.mark.parametrize("entry", ["invoke", "stream"])
@pytest.mark.parametrize(
    "cap, additions, expected",
    [
        (100, ["same", "same"], ["old", "same", "same"]),
        (2, ["new1", "new2"], ["new1", "new2"]),
        (2, ["new1", "new2", "new3"], ["new2", "new3"]),
    ],
)
async def test_before_model_merges_temporary_inputs_and_windowed_appends(
    entry, cap, additions, expected
):
    class Inject(AgentRail):
        async def before_model_call(self, ctx):
            ctx.inputs.messages.insert(0, {"role": "system", "content": "injected"})
            if additions[0] == "same":
                ctx.inputs.messages.append({"role": "user", "content": "same"})
            for value in additions:
                await ctx.context.add_messages([UserMessage(content=value)])

    model = _Model()
    agent = _agent(model, cap)
    await agent.register_rail(Inject())
    await _run(entry, agent, model)
    assert [m.content for m in model.requests[0]] == ["injected", *expected]


async def test_concurrent_invocations_keep_original_exceptions_until_finalization():
    count = 40
    gate = asyncio.Event()
    arrived = []
    at_barrier = []
    pending = _rust.pending_python_exceptions()

    async def run():
        cause = LookupError("original")

        class Stop(AgentRail):
            async def before_model_call(self, ctx):
                raise AbortError("stop", cause=cause)

            async def after_invoke(self, ctx):
                arrived.append(True)
                if len(arrived) == count:
                    at_barrier.append(_rust.pending_python_exceptions())
                    gate.set()
                await gate.wait()

        model = _Model()
        agent = _agent(model)
        await agent.register_rail(Stop())
        with pytest.raises(LookupError) as caught:
            await _run("invoke", agent, model)
        assert caught.value is cause

    await asyncio.wait_for(asyncio.gather(*(run() for _ in range(count))), timeout=15)
    assert at_barrier == [pending + count]
    assert _rust.pending_python_exceptions() == pending


@pytest.mark.parametrize("entry", ["invoke", "stream"])
async def test_stop_during_retry_delay_finishes_the_dispatched_attempt(entry):
    requested = asyncio.Event()
    actions, finished = [], []

    class Stop(AgentRail):
        async def before_tool_call(self, ctx):
            if ctx.inputs.tool_name == "stop":
                await requested.wait()
                ctx.request_force_finish({"output": "stop", "result_type": "answer"})

        async def on_tool_exception(self, ctx):
            ctx.request_retry(delay_seconds=60)
            requested.set()

        async def after_tool_call(self, ctx):
            finished.append(ctx.inputs.tool_name)

    async def fail():
        actions.append("attempt")
        raise ValueError("failed")

    calls = [ToolCall(id=name, name=name, arguments="{}") for name in ("fail", "stop")]
    model = _Model(calls)
    agent = _agent(model)
    agent.ability_manager.add_tool(LocalFunction(ToolCard(name="fail"), fail))
    agent.ability_manager.add_tool(
        LocalFunction(ToolCard(name="stop"), lambda: actions.append("stop"))
    )
    await agent.register_rail(Stop())
    await asyncio.wait_for(_run(entry, agent, model), 3)
    assert actions == ["attempt"]
    assert finished == ["fail"]
