"""消息 / ToolCall / ToolOutput / 配置 / 事件与事件载荷。"""

from __future__ import annotations

import json

import pytest

import openjiuwen_py._rust as rust
from openjiuwen_py.model import (
    AssistantMessage,
    AssistantMessageChunk,
    LLMApiMode,
    LLMAuthMode,
    ModelClientConfig,
    ModelRequestConfig,
    ProviderType,
    SystemMessage,
    ToolCall,
    ToolMessage,
    UsageMetadata,
    UserMessage,
)
from openjiuwen_py.single_agent import (
    AgentCallbackEvent,
    AgentCard,
    InvokeInputs,
    ModelCallInputs,
    ToolCallInputs,
)
from openjiuwen_py.tool import ToolOutput


# ---------------------------------------------------------------- 消息


def test_user_message_wire_shape():
    wire = UserMessage(content="hi", name="bob", metadata={"k": 1}).to_wire()
    assert wire == {"role": "user", "content": "hi", "name": "bob", "metadata": {"k": 1}}


def test_tool_message_always_carries_tool_call_id():
    """core `ToolMessage.tool_call_id` 必填，wire 不能省略。"""
    wire = ToolMessage(content="result", tool_call_id="t1").to_wire()
    assert wire["tool_call_id"] == "t1"
    assert wire["role"] == "tool"


def test_assistant_message_keeps_reasoning_and_parser_content():
    message = AssistantMessage(
        content="text",
        tool_calls=[ToolCall(id="c1", name="search", arguments={"q": "x"})],
        reasoning_content="why",
        parser_content={"parsed": True},
        usage_metadata=UsageMetadata(input_tokens=3, output_tokens=4, total_tokens=7),
    )
    wire = message.to_wire()
    assert wire["reasoning_content"] == "why"
    assert wire["parser_content"] == {"parsed": True}
    assert wire["tool_calls"][0]["arguments"] == json.dumps({"q": "x"}, ensure_ascii=False)
    assert wire["usage_metadata"]["total_tokens"] == 7


def test_tool_call_arguments_are_normalized_to_json_text():
    assert ToolCall(name="t", arguments={"a": 1}).to_wire()["arguments"] == '{"a": 1}'
    assert ToolCall(name="t", arguments='{"a": 1}').to_wire()["arguments"] == '{"a": 1}'
    assert ToolCall(name="t", arguments=None).to_wire()["arguments"] == "{}"
    assert ToolCall(name="t", arguments={"a": 1}).to_wire()["type"] == "function"


def test_tool_call_roundtrip_keeps_python_only_field():
    call = ToolCall(id="c1", name="t", arguments="{}", response_item_id="resp-1")
    restored = ToolCall.from_wire(call.to_wire())
    assert restored.response_item_id == "resp-1"
    assert restored.id == "c1"


def test_chunk_rejects_non_string_content():
    """core `AssistantMessageChunk.content` 是 `Option<String>`。"""
    with pytest.raises(ValueError, match="must be a string"):
        AssistantMessageChunk(content=[{"type": "text", "text": "x"}]).to_wire()
    assert AssistantMessageChunk(content="delta").to_wire()["content"] == "delta"


def test_message_from_wire_roundtrip():
    original = AssistantMessage(content="x", tool_calls=[ToolCall(id="c", name="n")])
    restored = AssistantMessage.from_wire(original.to_wire())
    assert restored.content == "x"
    assert restored.tool_calls[0].name == "n"
    assert SystemMessage.from_wire(SystemMessage(content="s").to_wire()).role == "system"


# ---------------------------------------------------------------- 配置


def test_client_config_wire_fills_core_required_strings():
    config = ModelClientConfig(client_provider="OpenAI", api_key=None, api_base=None)
    wire = config.to_wire()
    assert wire["client_provider"] == "OpenAI"
    assert wire["api_key"] == ""
    assert wire["api_base"] == ""
    assert wire["client_id"]


def test_client_config_uses_python_defaults():
    wire = ModelClientConfig(client_provider="OpenAI").to_wire()
    assert wire["timeout"] == 360.0
    assert wire["max_retries"] == 0
    assert wire["stream_first_chunk_timeout"] == 300.0
    assert wire["stream_idle_timeout"] == 180.0
    assert wire["use_shared_llm_http_client"] is True
    assert wire["verify_ssl"] is True


@pytest.mark.parametrize("key", ["timeout", "stream_first_chunk_timeout", "stream_idle_timeout"])
@pytest.mark.parametrize("value", [0, -1, float("nan")])
def test_client_config_rejects_invalid_timeouts(key, value):
    with pytest.raises(ValueError, match=key):
        ModelClientConfig(client_provider="OpenAI", **{key: value})


def test_client_config_disabled_stream_deadlines_round_trip():
    config = ModelClientConfig(
        client_provider="OpenAI", stream_first_chunk_timeout=None, stream_idle_timeout=None
    )
    restored = ModelClientConfig.from_wire(config.to_wire())
    assert restored.stream_first_chunk_timeout is None
    assert restored.stream_idle_timeout is None


def test_request_config_default_sampling_is_optional():
    request = ModelRequestConfig(model="test")
    assert request.model_name == "test"
    assert request.temperature is None
    assert request.top_p is None
    assert request.to_wire() == {"model_name": "test"}


def test_model_client_options_and_nested_defaults_are_instance_local():
    client = ModelClientConfig(
        client_provider=ProviderType.OpenAI,
        endpoint_profile="ollama",
        api_mode="chat_completions",
        auth_mode="none",
        extensions={"kv_cache": {"mode": "affinity"}, "responses": None},
    )
    assert client.api_base == "http://localhost:11434/v1"
    assert client.api_mode is LLMApiMode.ChatCompletions
    assert client.auth_mode is LLMAuthMode.NoneAuth
    assert client.extensions.kv_cache.mode == "affinity"
    assert ModelClientConfig.from_wire(client.to_wire()).model_dump() == client.model_dump()
    client.extensions.request_extra_body["trace"] = True
    other = ModelClientConfig(client_provider="openai")
    assert other.client_provider == "OpenAI"
    assert other.extensions.request_extra_body == {}
    assert other.extensions.kv_cache.mode == "none"
    assert other.auth_mode is LLMAuthMode.ApiKey


def test_client_config_maps_custom_headers_and_shared_client_flag():
    config = ModelClientConfig(
        client_provider="OpenAI",
        custom_headers={"X-Trace": "1"},
        use_shared_llm_http_client=False,
    )
    wire = config.to_wire()
    assert wire["headers"] == {"X-Trace": "1"}
    assert wire["use_shared_llm_http_client"] is False
    assert config.use_shared_llm_http_client is False


def test_request_config_flattens_extra_kwargs():
    config = ModelRequestConfig(model_name="m", temperature=0.0, max_tokens=64, top_k=0.5)
    wire = config.to_wire()
    assert wire["model_name"] == "m"
    assert wire["temperature"] == 0.0
    assert wire["max_tokens"] == 64
    # core `extra_fields` 是 `#[serde(flatten)]`：未知键必须拍平到顶层。
    assert wire["top_k"] == 0.5
    assert "extra" not in wire


def test_request_config_rejects_list_stop():
    with pytest.raises(ValueError, match="stop must be a string"):
        ModelRequestConfig(model_name="m", stop=["a", "b"]).to_wire()


def test_configs_deserialize_into_core():
    """用 core 的真实反序列化路径校验 wire（`Model::new` 不发网络请求）。"""
    client = ModelClientConfig(
        client_provider="OpenAI",
        api_key="k",
        api_base="https://example.invalid/v1",
        timeout=12.0,
        max_retries=0,
        verify_ssl=False,
        custom_headers={"X-A": "1"},
        extra_connection_flag=True,
    )
    request = ModelRequestConfig(model_name="m", temperature=0.2, top_p=0.3, top_k=0.5)
    model = rust.Model.from_config(
        json.dumps(client.to_wire()),
        json.dumps(request.to_wire()),
    )
    assert model is not None


# ---------------------------------------------------------------- ToolOutput


def test_tool_output_wire_and_roundtrip():
    output = ToolOutput(success=False, error="bad params", data={"action": "x"})
    assert output.success is False
    wire = output.to_wire()
    assert wire["success"] is False
    assert wire["error"] == "bad params"
    assert wire["data"] == {"action": "x"}
    assert ToolOutput.from_wire(wire) == output


def test_tool_output_coerces_success_to_bool():
    assert ToolOutput(success=1).success is True


# ---------------------------------------------------------------- AgentCard / 事件 / 载荷


def test_agent_card_generates_hex_id_and_wire():
    card = AgentCard(name="robot", description="d")
    assert len(card.id) == 32 and "-" not in card.id
    wire = card.to_wire()
    assert wire["name"] == "robot"
    assert "interface_url" not in wire


def test_event_core_names_cover_core_variants():
    assert AgentCallbackEvent.BEFORE_TOOL_CALL.core_name == "BeforeToolCall"
    assert AgentCallbackEvent.INVOKE_COMPLETED.core_name == "InvokeCompleted"
    assert AgentCallbackEvent.BEFORE_TASK_ITERATION.core_name == "BeforeTaskIteration"
    # core 没有的三个 Python-only 事件
    assert AgentCallbackEvent.ON_USER_MESSAGE.core_name is None
    assert AgentCallbackEvent.BEFORE_STEERING_DRAIN.core_name is None
    assert AgentCallbackEvent.AFTER_REACT_ITERATION.core_name is None
    assert (
        AgentCallbackEvent.from_core_name("AfterModelCall") is AgentCallbackEvent.AFTER_MODEL_CALL
    )
    assert AgentCallbackEvent.from_core_name("Nope") is None
    assert AgentCallbackEvent.BEFORE_TOOL_CALL.hook_name == "before_tool_call"


def test_invoke_inputs_wire_always_has_core_keys():
    wire = InvokeInputs(query="q", conversation_id="c").to_wire()
    assert set(wire) >= {"query", "conversation_id", "result"}
    assert wire["query"] == "q"
    assert wire["result"] is None


def test_invoke_inputs_routes_non_string_query_to_payload():
    wire = InvokeInputs(query={"text": "hi"}).to_wire()
    assert wire["query"] is None
    assert wire["query_payload"] == {"text": "hi"}


def test_tool_call_inputs_wire_and_mutation():
    inputs = ToolCallInputs(tool_name="robot_control", tool_args=json.dumps({"action": "home"}))
    inputs.tool_result = ToolOutput(success=False, error="boom")
    wire = inputs.to_wire()
    assert set(wire) == {"tool_call", "tool_name", "tool_args", "tool_result", "tool_msg"}
    assert wire["tool_result"]["success"] is False
    assert wire["tool_msg"] is None


def test_model_call_inputs_wire():
    inputs = ModelCallInputs(messages=[UserMessage(content="hi")], tools=[{"name": "t"}])
    wire = inputs.to_wire()
    assert wire["messages"][0]["role"] == "user"
    assert wire["tools"] == [{"name": "t"}]
    assert wire["response"] is None


def test_inputs_roundtrip():
    original = ToolCallInputs(tool_name="t", tool_args={"a": 1}, tool_result=ToolOutput(True))
    restored = ToolCallInputs.from_wire(original.to_wire())
    assert restored.tool_name == "t"
    assert restored.tool_args == {"a": 1}
    assert restored.tool_result["success"] is True


def test_top_level_reexports_tool_output():
    import openjiuwen_py

    assert openjiuwen_py.ToolOutput is ToolOutput
