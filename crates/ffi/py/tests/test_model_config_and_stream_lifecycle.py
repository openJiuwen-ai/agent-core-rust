"""模型配置、兼容入口与异步生成器生命周期。

覆盖：

1. `Model` 用 dict / JSON 传配置时先过 `from_wire` 归一（缺省 `client_id`、`custom_headers`
   → `headers`、流式超时字段不落进 core `extra_fields`）；
2. `init_model` / `create_model_client` 仍返回同步的 `RustModel`；
3. core 驱动 manager 接受 `AgentCallbackEvent` 枚举（不只 core 变体名）；
4. `resolve_model_client` 的后缀匹配是确定性的；
5. `ContextEngine.__getattr__` 在 `_inner` 缺失时不递归；
6. 导入 `openjiuwen_py` 不再往 stderr 打日志横幅（`RUST_LOG` 显式开启时才打）；
7. async generator 的中途清理：同一个生成器复用同一个（专用）loop，且被提前丢弃时
   的 `aclose()` 确定性执行；
8. `@rail` 的 `after` 钩子抛错不再掩盖 body 的原始异常。
"""

from __future__ import annotations

import asyncio
import json
import os
import subprocess
import sys

import pytest

import openjiuwen_py as P
import openjiuwen_py._rust as rust
from openjiuwen_py.model import (
    AssistantMessage,
    AssistantMessageChunk,
    BaseModelClient,
    Model,
    ModelClientConfig,
    ModelRequestConfig,
    clear_model_clients,
    create_model_client,
    init_model,
    register_model_client,
    resolve_model_client,
)
from openjiuwen_py.single_agent import (
    AbortError,
    AgentCallbackContext,
    AgentCallbackEvent,
    AgentRail,
    rail,
)
from openjiuwen_py.tool import LocalFunction, ToolCard


@pytest.fixture(autouse=True)
def _clean_registry():
    yield
    clear_model_clients()


# ---------------------------------------------------------------- dict 配置


class _ConfigCapturingClient(BaseModelClient):
    """把收到的 (model_config, model_client_config) 存下来供断言。"""

    __client_name__ = "config_client"
    received: list[tuple] = []

    def __init__(self, model_config=None, model_client_config=None, **kwargs):
        super().__init__(model_config, model_client_config, **kwargs)
        type(self).received.append((model_config, model_client_config))

    async def invoke(self, messages, **kwargs) -> AssistantMessage:
        return AssistantMessage(content="ok")


def test_model_accepts_dict_client_config():
    register_model_client("config_client", _ConfigCapturingClient)
    model = Model(model_client_config={"client_provider": "config_client"}, model_config={"model_name": "m"})
    # 归一后是 `ModelClientConfig` 对象（补了 client_id），不再是原始 dict。
    assert model.model_client_config.client_provider == "config_client"
    assert model.model_client_config.client_id


async def test_dict_config_is_normalized_before_reaching_core():
    _ConfigCapturingClient.received.clear()
    register_model_client("config_client", _ConfigCapturingClient)
    model = Model(
        model_client_config={
            "client_provider": "config_client",
            "api_key": "k",
            "api_base": "b",
            "custom_headers": {"X-Trace": "1"},
            "stream_idle_timeout": 1.0,
            "stream_first_chunk_timeout": 2.0,
            "use_shared_llm_http_client": True,
        },
        model_config={"model_name": "m"},
    )
    await model.invoke("hi")
    _, client_config = _ConfigCapturingClient.received[-1]
    # `custom_headers` 归一成 core 的 `headers`。
    assert client_config.custom_headers == {"X-Trace": "1"}
    # 流式超时和连接池选项是独立字段，不能混入 provider 的 extra_fields。
    assert "stream_idle_timeout" not in client_config.extra
    assert "stream_first_chunk_timeout" not in client_config.extra
    assert "use_shared_llm_http_client" not in client_config.extra
    # `client_id` 由归一补上，且稳定。
    assert client_config.client_id


async def test_json_text_config_is_normalized():
    register_model_client("config_client", _ConfigCapturingClient)
    _ConfigCapturingClient.received.clear()
    model = Model.from_config(
        '{"client_provider": "config_client", "custom_headers": {"X": "2"}}',
        '{"model_name": "m"}',
    )
    await model.invoke("hi")
    _, client_config = _ConfigCapturingClient.received[-1]
    assert client_config.custom_headers == {"X": "2"}


async def test_client_config_with_only_model_dump_is_normalized():
    class UpstreamConfig:
        def model_dump(self):
            return {
                "client_provider": "config_client",
                "client_id": None,
                "custom_headers": {"X-Trace": "upstream"},
                "stream_idle_timeout": 2.0,
            }

    register_model_client("config_client", _ConfigCapturingClient)
    _ConfigCapturingClient.received.clear()
    model = Model(UpstreamConfig(), {"model_name": "m"})
    await model.invoke("hi")
    _, client = _ConfigCapturingClient.received[-1]
    assert client.client_id and client.client_id == model.model_client_config.client_id
    assert client.custom_headers == {"X-Trace": "upstream"}
    assert model.model_client_config.to_wire()["stream_idle_timeout"] == 2.0


def test_client_config_prefers_explicit_wire_format():
    class WireConfig:
        def to_wire(self):
            return ModelClientConfig(client_provider="config_client").to_wire()

        def model_dump(self):
            raise AssertionError("to_wire takes precedence")

    register_model_client("config_client", _ConfigCapturingClient)
    config = WireConfig()
    assert Model(config).model_client_config is config


# ---------------------------------------------------------------- 兼容入口


def test_init_model_and_create_model_client_return_sync_handle():
    config = '{"client_id": "c", "client_provider": "openai", "api_key": "k", "api_base": "b"}'
    for factory in (init_model, create_model_client):
        built = factory(config, '{"model_name": "m"}')
        assert isinstance(built, rust.Model)
        # 同步入口保持同步（不再返回「拿到 coroutine」的门面）。
        assert not asyncio.iscoroutinefunction(built.invoke)


@pytest.mark.parametrize("text", ["", "   ", "\t\n"])
def test_blank_request_config_matches_omitted_config(text):
    register_model_client("config_client", _ConfigCapturingClient)
    config = '{"client_provider":"config_client"}'
    for factory in (init_model, create_model_client):
        assert factory(config, text).request_config() == factory(config).request_config()
    assert Model.from_config(config, text).model_config is None
    assert Model(config, text).model_config is None


def test_invalid_nonblank_request_config_is_rejected():
    for factory in (init_model, create_model_client, Model.from_config, Model):
        with pytest.raises(json.JSONDecodeError):
            factory('{"client_provider":"openai"}', " {")


# ---------------------------------------------------------------- 枚举事件


def test_core_manager_accepts_python_enum_events():
    class R(AgentRail):
        async def before_tool_call(self, ctx):
            ctx.extra["hit"] = True

    manager = rust.CoreCallbackManager("bridge-enum")
    manager.register_rail(R())
    event = AgentCallbackEvent.BEFORE_TOOL_CALL
    assert manager.has_hooks(event) is True
    assert manager.execute(event, inputs={"tool_name": "t"})["extra"]["hit"] is True
    # core `clear(event)` 只清独立 callback，rail 仍保留（core 语义）。
    manager.clear(event)
    assert manager.has_hooks(event) is True
    assert manager.has_hooks("BeforeToolCall") is True  # core 变体名（旧写法）同样可用
    manager.clear(None)
    assert manager.has_hooks(event) is False


def test_core_manager_rejects_python_only_events():
    manager = rust.CoreCallbackManager("bridge-python-only")
    with pytest.raises(ValueError):
        manager.has_hooks(AgentCallbackEvent.ON_USER_MESSAGE)


# ---------------------------------------------------------------- 路由确定性


def test_suffix_resolution_is_deterministic():
    register_model_client("zeta_mock", object())
    register_model_client("alpha_mock", object())
    # 两个注册名都以 `_mock` 结尾：必须稳定选同一个（字典序最小），不能随 HashMap 漂移。
    picks = {resolve_model_client("mock") for _ in range(20)}
    assert picks == {"alpha_mock"}


# ---------------------------------------------------------------- ContextEngine


def test_context_engine_getattr_without_inner():
    partial = P.context.ContextEngine.__new__(P.context.ContextEngine)
    with pytest.raises(AttributeError):
        partial.whatever
    with pytest.raises(AttributeError):
        partial._inner


# ---------------------------------------------------------------- 导入噪音


def test_import_has_no_logging_banner_by_default():
    completed = subprocess.run(
        [sys.executable, "-c", "import openjiuwen_py"],
        capture_output=True,
        text=True,
        timeout=120,
        env={k: v for k, v in os.environ.items() if k != "RUST_LOG"},
    )
    assert completed.returncode == 0, completed.stderr
    assert "logging initialized" not in completed.stderr


def test_import_honours_explicit_rust_log():
    completed = subprocess.run(
        [sys.executable, "-c", "import openjiuwen_py"],
        capture_output=True,
        text=True,
        timeout=120,
        env={**os.environ, "RUST_LOG": "info"},
    )
    assert completed.returncode == 0, completed.stderr
    assert "logging initialized" in completed.stderr


# ---------------------------------------------------------------- 生成器清理


def test_tool_stream_reuses_one_loop_and_preserves_generator_error():
    """生成器自身抛错时保留原始错误和已收集的分片。"""
    loops: list[int] = []
    closed = {"value": False}

    class Tool:
        card = ToolCard(name="gen", description="d")

        async def invoke(self, inputs):
            return {"chunk": 1}

        async def stream(self, inputs):
            try:
                loops.append(id(asyncio.get_running_loop()))
                yield {"chunk": 1}
                loops.append(id(asyncio.get_running_loop()))
                raise ValueError("stream blew up")
            finally:
                closed["value"] = True

    result = rust._bridge_stream_tool_without_loop(Tool(), {})
    assert len(result["chunks"]) == 1
    assert result["errors"] and "stream blew up" in result["errors"][0]
    assert len(set(loops)) == 1, loops
    assert closed["value"] is True


def test_tool_stream_reuses_one_loop_and_closes_generator():
    """转换分片失败时，生成器仍停在 yield，返回前必须显式等待清理。"""
    events = []
    loops = []

    async def chunks():
        cleanup = asyncio.create_task(asyncio.sleep(0.02))
        try:
            loops.append(asyncio.get_running_loop())
            yield {"chunk": 1}
            loops.append(asyncio.get_running_loop())
            yield float("nan")
            events.append("unexpected resume")
        finally:
            await cleanup
            loops.append(asyncio.get_running_loop())
            events.append("finally")

    class Stream:
        def __init__(self):
            self.generator = chunks()

        def __anext__(self):
            return self.generator.__anext__()

        async def aclose(self):
            # shutdown_asyncgens 只能关闭底层生成器，无法触发包装器的清理。
            events.append("aclose")
            await self.generator.aclose()

    class Tool:
        card = ToolCard(name="gen", description="d")

        async def invoke(self, inputs):
            return {}

        def stream(self, inputs):
            return Stream()

    result = rust._bridge_stream_tool_without_loop(Tool(), {})
    assert result["chunks"] == [{"chunk": 1}]
    assert len(result["errors"]) == 1 and "non-finite float" in result["errors"][0]
    assert events == ["aclose", "finally"]
    assert len(loops) == 3 and loops[0] is loops[1] is loops[2]
    assert loops[0].is_closed()


def test_sync_model_stream_waits_for_cleanup_before_reporting_bad_chunk():
    loops = []

    class Client(_ConfigCapturingClient):
        async def stream(self, messages, **kwargs):
            try:
                yield float("nan")
            finally:
                await asyncio.sleep(0.01)
                loops.append(asyncio.get_running_loop())

    register_model_client("config_client", Client)
    model = init_model('{"client_provider":"config_client"}')
    stream = model.stream_messages("m", [{"role": "user", "content": "hi"}])
    try:
        with pytest.raises(ValueError, match="non-finite float"):
            stream.next_chunk()
        assert len(loops) == 1 and loops[0].is_closed()
    finally:
        stream.close()


def test_interpreter_shutdown_waits_for_timed_out_stream_cleanup():
    # 子进程在超时返回后立即退出，覆盖后台线程与解释器终结之间的竞态。
    code = """
import asyncio
import threading
from openjiuwen_py import _rust
from openjiuwen_py.tool import ToolCard

returned = threading.Event()

class Tool:
    card = ToolCard(name="cleanup", timeout_ms=100)

    async def invoke(self, inputs):
        return {}

    async def stream(self, inputs):
        try:
            yield float("nan")
        finally:
            while not returned.is_set():
                await asyncio.sleep(0.01)
            print("cleanup complete", flush=True)

result = _rust._bridge_stream_tool_without_loop(Tool(), {})
returned.set()
assert "timed out" in result["errors"][0], result
"""
    completed = subprocess.run(
        [sys.executable, "-c", code], capture_output=True, text=True, timeout=30,
    )
    assert completed.returncode == 0, completed.stderr
    assert "cleanup complete" in completed.stdout


def test_model_stream_abort_runs_generator_finally_on_caller_loop():
    seen: dict[str, object] = {}

    class Client(BaseModelClient):
        __client_name__ = "generator_client"

        async def invoke(self, messages, **kwargs) -> AssistantMessage:
            return AssistantMessage(content="ok")

        async def stream(self, messages, **kwargs):
            try:
                yield AssistantMessageChunk(content="first")
                await asyncio.sleep(5)
                yield AssistantMessageChunk(content="never")
            finally:
                seen["loop"] = asyncio.get_running_loop()

    register_model_client("generator_client", Client)
    model = Model(
        model_client_config=ModelClientConfig(client_provider="generator_client"),
        model_config=ModelRequestConfig(model_name="m"),
    )

    async def consume():
        generator = model.stream("hi")
        async for _chunk in generator:
            break
        await generator.aclose()
        loop = asyncio.get_running_loop()
        for _ in range(100):
            if "loop" in seen:
                break
            await asyncio.sleep(0.01)
        assert seen.get("loop") is loop

    asyncio.run(consume())


# ---------------------------------------------------------------- rail after


async def test_after_hook_failure_keeps_body_exception():
    class Body:
        @rail(before=AgentCallbackEvent.BEFORE_INVOKE, after=AgentCallbackEvent.AFTER_INVOKE)
        async def run(self, ctx):
            raise ValueError("original body error")

    class Manager:
        async def execute(self, event, ctx):
            if event is AgentCallbackEvent.AFTER_INVOKE:
                raise AbortError("after abort", cause=KeyError("after cause"))

    ctx = AgentCallbackContext(inputs=None)
    ctx._manager = Manager()
    with pytest.raises(ValueError) as info:
        await Body().run(ctx)
    assert "original body error" in str(info.value)
    # after 的错误不能被静默忽略：挂到 ctx.exception 之外的日志由 logger 负责，
    # 这里只断言原始异常没有被替换。


# ---------------------------------------------------------------- sync-back 容错


def test_force_finish_with_non_json_result_does_not_stop_chain():
    from openjiuwen_py.single_agent import AgentRail

    order: list[str] = []

    class BadRail(AgentRail):
        priority = 100

        async def before_tool_call(self, ctx):
            order.append("bad")
            ctx.request_force_finish({"fn": len})  # 不可 JSON 化

    class GoodRail(AgentRail):
        priority = 1

        async def before_tool_call(self, ctx):
            order.append("good")
            ctx.extra["after_bad"] = True

    manager = rust.CoreCallbackManager("bridge-force-finish")
    manager.register_rail(BadRail())
    manager.register_rail(GoodRail())
    document = manager.execute("BeforeToolCall", inputs={"tool_name": "t"})
    # 与 ctx.extra 一致地容错：跳过坏值、不停链、不算 callback_error。
    assert order == ["bad", "good"]
    assert document["callback_error"] is None
    assert document["force_finish"] is None
    assert document["extra"]["after_bad"] is True
