"""Model 门面、per-call override、自定义客户端（models-custom SPI）。"""

from __future__ import annotations

import asyncio

import pytest

import openjiuwen_py._rust as rust
from openjiuwen_py.common import get_client_registry
from openjiuwen_py.model import (
    AssistantMessage,
    AssistantMessageChunk,
    BaseModelClient,
    Model,
    ModelClientConfig,
    ModelRequestConfig,
    ToolCall,
    UserMessage,
    clear_model_clients,
    list_model_clients,
    register_model_client,
    resolve_model_client,
    unregister_model_client,
)


class RecordingClient(BaseModelClient):
    """记录每次调用的 kwargs，用于校验 override 与 caller loop。"""

    __client_name__ = "recording_client"
    __client_type__ = "llm"

    def __init__(self, model_config=None, model_client_config=None, **kwargs):
        super().__init__(model_config, model_client_config, **kwargs)
        self.calls: list[dict] = []

    async def invoke(self, messages, **kwargs) -> AssistantMessage:
        self.calls.append({"messages": messages, "loop": asyncio.get_running_loop(), **kwargs})
        return AssistantMessage(content="ok", tool_calls=[ToolCall(id="c1", name="t", arguments="{}")])

    async def stream(self, messages, **kwargs):
        self.calls.append({"messages": messages, "stream": True, **kwargs})
        for index in range(2):
            # 每片前让出 loop：用于验证分片拉取期间事件循环仍在推进。
            await asyncio.sleep(0.01)
            yield AssistantMessageChunk(content=f"chunk-{index}")


@pytest.fixture
def client() -> RecordingClient:
    """注册一个**实例**（handler 直接使用它，便于断言）。"""
    instance = RecordingClient()
    register_model_client("recording_client", instance, ["recording_client"])
    yield instance
    unregister_model_client("recording_client")


@pytest.fixture(autouse=True)
def _clean_registry():
    yield
    clear_model_clients()


def _model(**request_kwargs) -> Model:
    return Model(
        model_client_config=ModelClientConfig(client_provider="recording_client", api_key="k", api_base="b"),
        model_config=ModelRequestConfig(model_name="test-model", **request_kwargs),
    )


# ---------------------------------------------------------------- 注册与路由


def test_subclass_auto_registers_provider_alias_and_client_registry():
    # 子类定义即自动注册；在测试函数内定义，避免受其他模块 clear_model_clients() 影响。
    class AutoRegClient(BaseModelClient):
        __client_name__ = "auto_client"
        __client_type__ = "llm"

        async def invoke(self, messages, **kwargs) -> AssistantMessage:
            return AssistantMessage(content="auto")

    assert resolve_model_client("auto_client") is not None
    assert resolve_model_client("llm_auto_client") is not None
    assert "llm_auto_client" in get_client_registry().list_clients()
    assert "llm_auto_client" in list_model_clients()


def test_explicit_register_and_unregister():
    instance = RecordingClient()
    register_model_client("explicit_client", instance, ["explicit_client"])
    assert resolve_model_client("explicit_client") == "explicit_client"
    assert unregister_model_client("explicit_client") is True
    assert resolve_model_client("explicit_client") is None


def test_unknown_provider_still_reports_core_error():
    with pytest.raises(Exception) as info:
        Model(
            model_client_config=ModelClientConfig(client_provider="nope-not-registered"),
            model_config=ModelRequestConfig(model_name="m"),
        )
    assert "unavailable model provider" in str(info.value)


def test_duplicate_registration_replaces_instead_of_failing():
    register_model_client("duplicate_client", RecordingClient())
    register_model_client("duplicate_client", RecordingClient())
    assert resolve_model_client("duplicate_client") == "duplicate_client"


# ---------------------------------------------------------------- invoke / stream


@pytest.mark.asyncio
async def test_invoke_returns_assistant_message_with_tool_calls(client):
    message = await _model().invoke("hello")
    assert isinstance(message, AssistantMessage)
    assert message.content == "ok"
    assert message.tool_calls[0].name == "t"


@pytest.mark.asyncio
async def test_invoke_accepts_message_objects_and_dicts(client):
    await _model().invoke([UserMessage(content="a"), {"role": "user", "content": "b"}])
    messages = client.calls[-1]["messages"]
    # FFI 按 role 把 wire dict 还原成消息对象，普通 dict 也会被规范化。
    assert isinstance(messages[0], UserMessage)
    assert isinstance(messages[1], UserMessage)
    assert messages[1].content == "b"


@pytest.mark.asyncio
async def test_client_coroutine_runs_on_caller_loop(client):
    loop = asyncio.get_running_loop()
    await _model().invoke("hello")
    assert client.calls[-1]["loop"] is loop


@pytest.mark.asyncio
async def test_stream_yields_chunks(client):
    chunks = [chunk async for chunk in _model().stream("hello")]
    assert [chunk.content for chunk in chunks] == ["chunk-0", "chunk-1"]
    assert all(isinstance(chunk, AssistantMessageChunk) for chunk in chunks)


@pytest.mark.asyncio
async def test_stream_does_not_block_event_loop(client):
    """分片拉取走 `asyncio.to_thread`，期间 loop 仍能推进其他任务。"""
    ticks = 0

    async def ticker():
        nonlocal ticks
        while True:
            await asyncio.sleep(0.001)
            ticks += 1

    task = asyncio.create_task(ticker())
    try:
        async for _ in _model().stream("hello"):
            await asyncio.sleep(0)
    finally:
        task.cancel()
    # 客户端每片前 `await asyncio.sleep(0.01)`：若拉取阻塞了 loop，ticker 不会推进。
    assert ticks > 0


# ---------------------------------------------------------------- override 语义


@pytest.mark.asyncio
async def test_only_explicit_overrides_are_applied(client):
    """core `merge_request_config` 无条件采用 override 的 temperature / top_p，
    因此未显式传入时必须保留 build-time 值。"""
    model = _model(temperature=0.7, top_p=0.2, max_tokens=128)

    await model.invoke("hello")
    assert client.calls[-1]["temperature"] == 0.7
    assert client.calls[-1]["top_p"] == 0.2
    assert client.calls[-1]["max_tokens"] == 128

    await model.invoke("hello", temperature=0.0, max_tokens=16)
    assert client.calls[-1]["temperature"] == 0.0
    assert client.calls[-1]["top_p"] == 0.2  # 未显式传入 → 保留 build-time
    assert client.calls[-1]["max_tokens"] == 16


@pytest.mark.asyncio
async def test_model_override_reaches_client(client):
    await _model().invoke("hello", model="other-model")
    assert client.calls[-1]["model"] == "other-model"


@pytest.mark.asyncio
async def test_timeout_raises():
    class SlowClient(BaseModelClient):
        __client_name__ = "slow_client"

        async def invoke(self, messages, **kwargs) -> AssistantMessage:
            await asyncio.sleep(5)
            return AssistantMessage(content="never")

    model = Model(
        model_client_config=ModelClientConfig(client_provider="slow_client"),
        model_config=ModelRequestConfig(model_name="m"),
    )
    with pytest.raises(Exception) as info:
        await model.invoke("hello", timeout=0.05)
    assert "timed out" in str(info.value).lower()


@pytest.mark.asyncio
async def test_client_exception_propagates():
    class BoomClient(BaseModelClient):
        __client_name__ = "failing_client"

        async def invoke(self, messages, **kwargs) -> AssistantMessage:
            raise ValueError("client exploded")

    model = Model(
        model_client_config=ModelClientConfig(client_provider="failing_client"),
        model_config=ModelRequestConfig(model_name="m"),
    )
    with pytest.raises(Exception) as info:
        await model.invoke("hello")
    assert "client exploded" in str(info.value)


# ---------------------------------------------------------------- 兼容入口


def test_from_config_json_entry(client):
    model = Model.from_config(
        '{"client_id":"c","client_provider":"recording_client","api_key":"k","api_base":"b"}',
        '{"model_name":"m"}',
    )
    # `from_config` 会把 JSON 归一成配置对象（补 `client_id` 等）。
    assert model.model_config.model_name == "m"


def test_legacy_rust_model_still_available():
    assert rust.Model.from_config is not None


async def test_invoke_accepts_callable_output_parser(client):
    async def parse(text):
        return {"value": text}

    message = await _model().invoke("test", output_parser=parse)
    assert message.parser_content == {"value": "ok"}
    assert message.content == "ok"


async def test_invalid_parser_rejected_before_model_call(client):
    with pytest.raises(TypeError, match="output_parser"):
        await _model().invoke("test", output_parser=object())
    assert not client.calls
