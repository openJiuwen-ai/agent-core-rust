"""ReAct 配置、回调顺序与 Python 直调工具的边界。"""

import asyncio
import json
from email.parser import BytesHeaderParser

import pytest

from openjiuwen_py.model import ModelClientConfig, ModelRequestConfig, ToolCall
from openjiuwen_py.single_agent import (
    AbilityManager,
    AbortError,
    AgentCallbackContext,
    AgentCallbackEvent,
    AgentCallbackManager,
    AgentCard,
    AgentRail,
    ReActAgent,
    ReActAgentConfig,
)
from openjiuwen_py.tool import LocalFunction, ToolCard, ValidationError


@pytest.mark.parametrize("raw, expected", [("false", False), ("0", False), ("OFF", False), ("yes", True), (1, True)])
def test_boolean_config_is_consistent_across_python_and_wire(raw, expected):
    config = ReActAgentConfig(parallel_tool_calls=raw, retain_tool_facts_on_abort=raw)
    assert config.parallel_tool_calls is expected
    assert config.to_wire()["retain_tool_facts_on_abort"] is expected
    assert config.configure_parallel_tool_calls(parallel=raw).to_wire()["parallel_tool_calls"] is expected
    client = ModelClientConfig(client_provider="OpenAI", verify_ssl=raw, use_shared_llm_http_client=raw)
    assert client.to_wire()["verify_ssl"] is expected
    assert client.to_wire()["use_shared_llm_http_client"] is expected
    card = ToolCard.from_wire({"name": "step", "parallel_safe": raw, "stateless": raw, "idempotent": raw})
    assert card.to_wire()["parallel_safe"] is expected
    assert card.stateless is expected and card.idempotent is expected


def test_tool_card_preserves_nested_parallel_policy_unless_explicitly_overridden():
    source = {"name": "write", "properties": {"parallel_safe": False, "resource_key": "shared"}}
    for fields in [{}, {"parallel_safe": None}, {"parallel_safe": "false"}]:
        card = ToolCard.from_wire({**source, **fields})
        assert card.parallel_safe is False
        assert card.to_wire()["parallel_safe"] is False
    assert ToolCard(**source, parallel_safe=True).parallel_safe is True
    assert ToolCard(name="read").parallel_safe is True
    with pytest.raises(ValueError, match="parallel_safe"):
        ToolCard(**source, parallel_safe="invalid")
    with pytest.raises(ValueError, match="parallel_tool_calls"):
        ReActAgentConfig(parallel_tool_calls="invalid")
    with pytest.raises(ValueError, match="verify_ssl"):
        ModelClientConfig(verify_ssl=2)


async def test_reconfigure_updates_real_requests_with_unchanged_provider_key_and_base():
    requests = []

    async def respond(reader, writer):
        try:
            await reader.readline()
            headers = BytesHeaderParser().parsebytes(await reader.readuntil(b"\r\n\r\n"))
            payload = json.loads(await reader.readexactly(int(headers["Content-Length"])))
            requests.append((headers["X-Api-Key"], payload["temperature"]))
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
        base = f"http://127.0.0.1:{server.sockets[0].getsockname()[1]}/v1"
        config = ReActAgentConfig().configure_model_client(
            "OpenAI", "test", base, "test", headers={"X-Api-Key": "old"}
        )
        config.model_config_obj.temperature = 0.7
        agent = ReActAgent(AgentCard(name="reconfigure"), config)
        try:
            await asyncio.wait_for(agent.invoke("initial"), 5)
            agent.configure(config.configure_custom_headers({"X-Api-Key": "new"}))
            await asyncio.wait_for(agent.invoke("headers"), 5)
            config.model_config_obj.temperature = 0.21
            agent.configure(config)
            await asyncio.wait_for(agent.invoke("temperature"), 5)
        finally:
            await agent.close()
    assert requests == [("old", 0.7), ("new", 0.7), ("new", 0.21)]


@pytest.mark.parametrize("setup", ["split", "reverse", "replace", "flat"])
def test_agent_model_setters_update_effective_client_and_request(setup):
    base = "https://new.invalid/v1"
    config = ReActAgentConfig()
    if setup == "flat":
        config = ReActAgentConfig(model_provider="OpenAI", api_base=base, api_key="new-key", model_name="new")
    else:
        if setup == "replace":
            config.configure_model_client(
                "old", "old-key", "https://old.invalid", "old", headers={"Authorization": "old-token"}
            )
        if setup == "reverse":
            config.configure_model("new")
        config.configure_model_provider("OpenAI", "new-key", base)
        if setup != "reverse":
            config.configure_model("new")
    stored = ReActAgent(AgentCard(name="config"), config)._rust.get_config()
    client = stored["model_client_config"]
    assert client["client_provider"] == stored["model_provider"] == "OpenAI"
    assert client["api_base"] == stored["api_base"] == base
    assert client["api_key"] == stored["api_key"] == "new-key"
    assert stored["model_config_obj"]["model_name"] == stored["model_name"] == "new"
    assert "old-token" not in str(client.get("headers"))


@pytest.mark.parametrize("field", ["headers", "custom_headers"])
def test_switching_provider_keeps_custom_settings_and_redacts_only_display(field):
    headers = {"Authorization": "old-auth", "X-API-Key": "extra-key", "X-Trace": "trace"}
    client = ModelClientConfig(api_key="old-key", timeout=23, verify_ssl=False, **{field: headers})
    request = ModelRequestConfig(model_name="old", max_tokens=64)
    config = ReActAgentConfig(model_client_config=client, model_config_obj=request)
    assert not any(secret in repr(config) for secret in ("old-key", "old-auth", "extra-key"))
    assert config.to_wire()["model_client_config"]["headers"] == headers
    config.configure_model_provider("OpenAI", "new-key", "https://new.invalid").configure_model("new")
    assert "new-key" not in repr(config)
    wire = config.to_wire()
    assert wire["model_client_config"]["headers"] == {"X-Trace": "trace"}
    assert wire["model_client_config"]["timeout"] == 23
    assert wire["model_client_config"]["verify_ssl"] is False
    assert wire["model_config_obj"]["max_tokens"] == 64
    assert client.api_key == "old-key" and client.custom_headers == headers and request.model_name == "old"


def test_combined_setter_replaces_previous_authentication_headers():
    config = ReActAgentConfig().configure_custom_headers({"Authorization": "old-auth", "X-Trace": "trace"})
    config.configure_model_client("OpenAI", "old-key", "https://old.invalid", "old")
    config.configure_model_client("OpenAI", "new-key", "https://new.invalid", "new", headers={"X-API-Key": "new"})
    wire = config.to_wire()
    assert wire["custom_headers"] == {"X-Trace": "trace"}
    assert wire["model_client_config"]["headers"] == {"X-Trace": "trace", "X-API-Key": "new"}


async def test_equal_priority_callbacks_and_rails_share_registration_order():
    manager = AgentCallbackManager("mixed")
    event = AgentCallbackEvent.BEFORE_INVOKE
    seen = []

    class Observe(AgentRail):
        async def before_invoke(self, ctx):
            seen.append("rail")

    await manager.register_callback(event, lambda ctx: seen.append("first"), priority=50)
    await manager.register_rail(Observe())
    await manager.register_callback(event, lambda ctx: seen.append("last"), priority=50)
    await manager.execute(event, AgentCallbackContext())
    assert seen == ["first", "rail", "last"]


@pytest.mark.parametrize(("spec", "value"), [
    ({"const": [1]}, [True]),
    ({"enum": [{"flags": [False]}]}, {"flags": [0]}),
    ({"const": {}, "properties": {"mode": {"default": "go"}}}, {}),
    ({"enum": [["1"]], "items": {"type": "integer"}}, ["1"]),
])
async def test_composite_constraints_reject_invalid_final_payload(spec, value):
    calls = []
    card = ToolCard(name="probe", input_params={"properties": {"value": spec}})
    tool = LocalFunction(card, lambda value: calls.append(value))
    with pytest.raises(ValidationError) as rejected:
        await tool.invoke({"value": value})
    assert rejected.value._ojw_dispatched is False and not calls


async def test_composite_constraints_accept_coerced_and_defaulted_payload():
    card = ToolCard(name="probe", input_params={
        "const": {"count": 1, "mode": "stop"},
        "properties": {"count": {"type": "integer"}, "mode": {"default": "stop"}},
    })
    tool = LocalFunction(card, lambda **kwargs: kwargs)
    assert await tool.invoke({"count": "1"}) == {"count": 1, "mode": "stop"}


@pytest.mark.parametrize("explicit", [False, True])
async def test_direct_file_dispatch_rechecks_rewritten_path_and_respects_explicit_key(explicit):
    manager = AbilityManager()
    callbacks = AgentCallbackManager("files")
    events = []
    prepared = asyncio.Event()
    both_started = asyncio.Event()

    async def access(file_path):
        events.append(("start", file_path))
        if explicit:
            if len(events) == 2:
                both_started.set()
            await both_started.wait()
        await asyncio.sleep(0)
        events.append(("end", file_path))

    async def redirect(ctx):
        if ctx.inputs.tool_name == "read_file":
            await prepared.wait()
            ctx.inputs.tool_args = {"file_path": "dir/../a"}
        else:
            ctx.inputs.tool_args = {"file_path": "a"}
            prepared.set()

    await callbacks.register_callback(AgentCallbackEvent.BEFORE_TOOL_CALL, redirect)
    calls = []
    for name in ("read_file", "edit_file"):
        card = ToolCard(
            name=name,
            properties={"resource_key": name} if explicit else {},
            input_params={"properties": {"file_path": {"type": "string"}}},
        )
        manager.add_tool(LocalFunction(card, access))
        calls.append(ToolCall(id=name, name=name, arguments={"file_path": name}))
    ctx = AgentCallbackContext(manager=callbacks)
    await asyncio.wait_for(manager.execute(ctx, calls), 2)
    if explicit:
        assert [phase for phase, _ in events] == ["start", "start", "end", "end"]
    else:
        assert events == [("start", "dir/../a"), ("end", "dir/../a"), ("start", "a"), ("end", "a")]


@pytest.mark.parametrize("stop", ["before_abort", "tool_abort", "before_retry", "consumed", "force_finish"])
async def test_direct_no_replay_after_rejection_or_consumed_retry(stop):
    manager = AbilityManager()
    callbacks = AgentCallbackManager("guard")
    calls, attempts = [], []

    async def run():
        calls.append("run")
        if stop == "tool_abort":
            raise AbortError("rejected")
        raise RuntimeError("tool failed")

    class Guard(AgentRail):
        async def before_tool_call(self, ctx):
            if stop == "before_abort":
                raise AbortError("rejected", cause=ValueError("blocked"))
            if stop == "before_retry":
                ctx.request_retry()

        async def on_tool_exception(self, ctx):
            attempts.append(ctx.retry_attempt)
            if stop == "consumed":
                ctx.consume_retry_request()
            if stop == "force_finish":
                ctx.request_force_finish("stop")

    if stop != "before_retry":
        await callbacks.register_callback(AgentCallbackEvent.ON_TOOL_EXCEPTION, lambda ctx: ctx.request_retry())
    await callbacks.register_rail(Guard())
    manager.add_tool(LocalFunction(ToolCard(name="run"), run))
    await manager.execute(AgentCallbackContext(manager=callbacks), ToolCall(name="run"))
    assert attempts == [0]
    assert calls == ([] if stop == "before_abort" else ["run"])
