"""openjiuwen.core 0.1.23 的单智能体与工具调用契约。"""

import asyncio
import json

import pytest

from openjiuwen_py.common import BaseError
from openjiuwen_py.model import (
    AssistantMessage,
    AssistantMessageChunk,
    ToolCall,
    ToolMessage,
)
from openjiuwen_py.single_agent import (
    AbilityManager,
    AbortError,
    AddAbilityResult,
    AgentCallbackContext,
    AgentCallbackEvent,
    AgentCard,
    ReActAgent,
    ReActAgentConfig,
    RetryRecord,
    rail,
)
from openjiuwen_py.tool import LocalFunction, ToolCard, ToolInfo, ToolOutput


def test_agent_config_keywords_and_ffi_aliases():
    config = ReActAgentConfig()
    assert config.parallel_tool_calls and config.model_provider == "openai"
    assert config.configure_parallel_tool_calls(parallel_tool_calls=False) is config
    assert not config.to_wire()["parallel_tool_calls"]
    assert config.configure_parallel_tool_calls(parallel=True).parallel_tool_calls
    with pytest.raises(TypeError):
        config.configure_parallel_tool_calls(True, parallel=False)
    config.configure_mem_scope("scope").configure_context_processors([("example", {"limit": 1})])
    assert config.mem_scope_id == "scope"
    assert config.to_wire()["context_processors"] == [{"processor_type": "example", "config": {"limit": 1}}]
    config.configure_model_provider("OpenAI", "", "").configure_custom_headers(custom_headers={"X": "new"})
    assert config.model_client_config.custom_headers == {"X": "new"}
    config.configure_custom_headers()
    assert config.model_client_config.custom_headers is None
    assert ReActAgentConfig(max_iterations=10, max_iterations_hard_limit=2).to_wire()["max_iterations"] == 2


@pytest.mark.parametrize("invalid", [0, -1, float("inf"), float("nan")])
def test_invalid_call_timeout(invalid):
    with pytest.raises(ValueError):
        ToolCard(name="step", call_timeout=invalid)


def test_card_preserves_explicit_none_and_omitted_timeout():
    legacy = {"resilience": {"timeout_s": 7.5}}
    card = ToolCard(name="step", properties=legacy)
    assert card.call_timeout == 300
    assert "call_timeout" not in card.model_dump()
    assert AbilityManager.resolve_call_timeout(card) == 7.5
    card.call_timeout = None
    restored = ToolCard.from_wire(card.to_wire())
    assert "call_timeout" in restored.model_fields_set
    assert AbilityManager.resolve_call_timeout(restored) is None
    assert restored.resolve_timeout_seconds() == 3600
    card.call_timeout = 3700
    assert card.to_wire()["timeout_ms"] == 3_700_000
    card.call_timeout = 0.0002
    assert card.to_wire()["timeout_ms"] == 1


async def test_registration_and_tool_metadata():
    manager = AbilityManager(owner_id="robot")
    card = ToolCard(id="bare", name="move")
    tool = LocalFunction(card, lambda: 1)
    result = manager.add_ability(card=card, resource=tool)
    assert result == AddAbilityResult(name="move", added=True, reason="added_tool")
    assert card.id == "move_robot" and manager.get("move") is card
    assert manager.add_ability(card=card, tool=tool).reason == "refreshed_tool"
    duplicate = manager.add(ability=ToolCard(id="different", name="move"))
    assert not duplicate and duplicate.reason == "duplicate_tool"
    assert manager.get_tool("move") is tool
    infos = await manager.list_tool_info(names=["move"])
    assert isinstance(infos[0], ToolInfo)
    assert infos[0].name == manager.list_tool_info()[0]["name"] == "move"
    assert await manager.list_tool_info(names=["other"]) == []
    shared = ToolCard(id="shared", name="check", stateless=True)
    manager.add_ability(shared, LocalFunction(shared, lambda: 2))
    assert shared.id == "shared"
    manager.remove_ability(["move", "check"])
    assert manager.list() == []


@pytest.mark.parametrize("fail", [False, True])
@pytest.mark.parametrize("entry", ["direct", "invoke", "stream"])
async def test_tool_render_keeps_raw_result_and_never_replays(fail, entry):
    output = ToolOutput(success=True, data={"content": "fallback", "private": True})
    tool_calls = []
    rendered = []
    observed = []
    call = ToolCall(name="step", id="id", arguments="{}")

    def run():
        tool_calls.append(True)
        return output

    def render(raw):
        rendered.append(raw)
        if fail:
            raise RuntimeError("bad renderer")
        return "custom"

    class Model:
        async def invoke(self, messages, **kwargs):
            observed.extend(item.content for item in messages if item.role == "tool")
            return (
                AssistantMessage(content="ok")
                if observed
                else AssistantMessage(content="", tool_calls=[call])
            )

        async def stream(self, messages, **kwargs):
            answer = await self.invoke(messages)
            yield AssistantMessageChunk(content=answer.content, tool_calls=answer.tool_calls)

    agent = ReActAgent(AgentCard(name="render")).set_llm(Model())
    agent.ability_manager.add_tool(LocalFunction(ToolCard(name="step"), run, render=render))
    try:
        if entry == "direct":
            (item,) = await agent.ability_manager.execute(AgentCallbackContext(agent=agent), call)
            assert item[0] is output
            observed.append(item[1].content)
        elif entry == "invoke":
            result = await agent.invoke("query")
            assert result["termination_reason"] == "text_termination"
        else:
            frames = [frame async for frame in agent.stream("query")]
            assert frames[-1].type == "answer"
            assert frames[-1].payload["termination_reason"] == "text_termination"
        assert observed == ["fallback" if fail else "custom"]
        assert rendered == [output] and rendered[0] is output and tool_calls == [True]
    finally:
        await agent.close()


@pytest.mark.parametrize("failure", [True, False])
async def test_tool_report_waits_for_rails_and_protects_raw_results(failure):
    manager = AbilityManager()
    reports = []

    def step():
        if failure:
            raise ValueError("private")
        return "private"

    class Host:
        async def execute(self, event, ctx):
            if event == AgentCallbackEvent.AFTER_TOOL_CALL:
                assert len(reports) == 2 and "private" not in reports[-1]
                ctx.inputs.tool_msg = ToolMessage(tool_call_id="step", content="processed")

    manager.add_tool(LocalFunction(ToolCard(name="step"), step))
    call = ToolCall(name="step", id="step", arguments="{}")

    def report(tc, msg):
        assert tc.id == call.id
        reports.append(None if msg is None else msg.content)

    [(raw, msg)] = await manager.execute(
        AgentCallbackContext(manager=Host()), call, None, on_tool_result=report
    )
    assert raw == (None if failure else "private")
    assert len(reports) == 3 and reports[0] is None and reports[-1] == msg.content == "processed"
    assert reports[1].startswith("[Error not included]" if failure else "[Result not included]")


async def test_cancelled_after_hook_never_reports_private_output():
    manager = AbilityManager()
    manager.add_tool(LocalFunction(ToolCard(name="step"), lambda: "private"))
    reports = []
    entered = asyncio.Event()

    class Host:
        async def execute(self, event, ctx):
            if event == AgentCallbackEvent.AFTER_TOOL_CALL:
                entered.set()
                await asyncio.Event().wait()

    call = ToolCall(name="step", id="step", arguments="{}")
    pending = asyncio.create_task(
        manager.execute(
            AgentCallbackContext(manager=Host()),
            call,
            None,
            on_tool_result=lambda _, msg: reports.append(msg),
        )
    )
    await asyncio.wait_for(entered.wait(), 2)
    pending.cancel()
    with pytest.raises(asyncio.CancelledError):
        await pending
    assert len(reports) == 2 and reports[0] is None
    assert "private" not in reports[1].content


async def test_model_retries_fire_after_for_each_attempt():
    attempts = []

    class Host:
        async def execute(self, event, ctx):
            if event == AgentCallbackEvent.ON_MODEL_EXCEPTION:
                ctx.request_retry()
            elif event == AgentCallbackEvent.AFTER_MODEL_CALL:
                attempts.append(ctx.retry_attempt)

    class Body:
        @rail(
            before=AgentCallbackEvent.BEFORE_MODEL_CALL,
            after=AgentCallbackEvent.AFTER_MODEL_CALL,
            on_exception=AgentCallbackEvent.ON_MODEL_EXCEPTION,
        )
        async def call(self, ctx):
            raise ValueError("model")

    ctx = AgentCallbackContext(manager=Host())
    with pytest.raises(ValueError, match="model"):
        await Body().call(ctx, _rail_max_attempts=2)
    assert attempts == [0, 1]
    assert [item.attempt_index for item in ctx.retry_history] == [0, 1]
    assert all(
        item.exception_type == "ValueError" and item.exception_message == "model"
        for item in ctx.retry_history
    )
    assert RetryRecord(attempt=1, delay_seconds=0.5, exception=ValueError("x")).exception_type == "ValueError"
    assert RetryRecord(1, "RuntimeError", "boom", 2.0).attempt == 1


@pytest.mark.parametrize("strategy", ["error", "return_observations", "final_answer"])
@pytest.mark.parametrize("entry", ["invoke", "stream"])
async def test_exhaustion_retains_only_processed_evidence_and_finalizes_without_tools(strategy, entry):
    """真实工具走完最后一轮，检查声明的终止原因、观察结果和最后一次请求。"""
    dispatched = []
    requests = []

    def step():
        dispatched.append("step")
        return "private"

    class Model:
        async def invoke(self, messages, tools=None, **kwargs):
            requests.append((messages, tools))
            if len(requests) == 1:
                call = ToolCall(id="step-1", name="step", arguments="{}")
                return AssistantMessage(content="", tool_calls=[call])
            return AssistantMessage(content="partial answer")

        async def stream(self, messages, tools=None, **kwargs):
            answer = await self.invoke(messages, tools=tools)
            yield AssistantMessageChunk(content=answer.content, tool_calls=answer.tool_calls)

    config = ReActAgentConfig(max_iterations=1, on_max_iterations=strategy)
    agent = ReActAgent(AgentCard(name="exhaust"), config).set_llm(Model())
    agent.ability_manager.add_tool(LocalFunction(ToolCard(name="step"), step, render=lambda _: "processed"))
    try:
        if entry == "invoke":
            result = await agent.invoke("query")
        else:
            frames = [frame async for frame in agent.stream("query")]
            assert [frame.type for frame in frames if frame.type in {"answer", "error"}] == ["answer"]
            result = frames[-1].payload
        assert dispatched == ["step"]
        assert result["termination_reason"] == "max_iterations"
        assert result["iterations_used"] == result["max_iterations"] == 1
        assert result["truncated_by_max_iterations"] is True
        assert result["finalization_attempted"] is (strategy == "final_answer")
        assert result["finalization_succeeded"] is (strategy == "final_answer")
        if strategy == "final_answer":
            assert len(requests) == 2 and requests[1][1] is None
            assert [m.content for m in requests[1][0] if m.role == "tool"] == ["processed"]
            assert result["output"] == "partial answer"
            assert result["result_type"] == "answer"
        else:
            assert len(requests) == 1
            assert result["result_type"] == "error"
        if strategy != "error":
            (observation,) = result["observations"]
            assert observation["tool_call_id"] == "step-1" and observation["name"] == "step"
            assert observation["content"] == "processed"
        else:
            assert "observations" not in result
    finally:
        await agent.close()


@pytest.mark.parametrize("entry", ["invoke", "stream"])
async def test_agent_forwards_enabled_token_metadata_to_injected_model(entry):
    seen = []

    class Model:
        async def invoke(self, messages, **kwargs):
            seen.append(kwargs)
            return AssistantMessage(content="done")

        async def stream(self, messages, **kwargs):
            seen.append(kwargs)
            yield AssistantMessageChunk(content="done")

    config = ReActAgentConfig(llm_return_token_ids=True, llm_logprobs=True, llm_top_logprobs=3)
    expected = {"return_token_ids": True, "logprobs": True, "top_logprobs": 3}
    wire = config.to_wire()["model_config_obj"]
    assert expected.items() <= wire.items()
    agent = ReActAgent(AgentCard(name="tokens"), config).set_llm(Model())
    try:
        if entry == "invoke":
            await agent.invoke("question")
        else:
            async for _ in agent.stream("question"):
                pass
        assert len(seen) == 1
        assert expected.items() <= seen[0].items()
    finally:
        await agent.close()


async def test_result_report_failure_never_replays_tool():
    calls = []
    manager = AbilityManager()
    manager.add_tool(LocalFunction(ToolCard(name="step"), lambda: calls.append(1)))

    class Host:
        async def execute(self, event, ctx):
            if event == AgentCallbackEvent.ON_TOOL_EXCEPTION:
                ctx.request_retry()

    def report(call, message):
        if message is not None:
            raise RuntimeError("observer failed")

    with pytest.raises(RuntimeError, match="observer failed"):
        await manager.execute(
            AgentCallbackContext(manager=Host()),
            ToolCall(name="step", id="step", arguments="{}"),
            None,
            on_tool_result=report,
        )
    assert calls == [1]


async def test_abort_status_matches_callback_api_and_preserves_cause():
    cause = ValueError("inner")
    error = AbortError("blocked", cause=cause, details={"event": "check"}, is_error=False)
    assert AbortError().is_error is True
    assert isinstance(error, BaseError)
    assert error.cause is cause and error.is_error is False
    assert error.code == error.status.code == 110600
    assert error.status.name == "CALLBACK_EXECUTION_ABORTED"
    assert error.fatal is error.recoverable is False
    assert (
        error.to_dict()
        == json.loads(error.to_json())
        == {
            "code": 110600,
            "status": "CALLBACK_EXECUTION_ABORTED",
            "message": "callback execution aborted: blocked",
            "raw_message": "callback execution aborted: blocked",
            "params": {"reason": "blocked"},
            "details": {"event": "check"},
        }
    )
    agent = ReActAgent(AgentCard(name="abort"))

    async def stop(ctx):
        raise error

    event = AgentCallbackEvent.BEFORE_TOOL_CALL
    await agent.agent_callback_manager.register_callback(event, stop)
    with pytest.raises(ValueError) as caught:
        await agent.agent_callback_manager.execute(event, AgentCallbackContext(agent=agent))
    assert caught.value is cause
    await agent.close()
