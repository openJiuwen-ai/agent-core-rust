"""跨 FFI 的对象所有权、异步重入和取消回归。"""

import asyncio
import gc
import sys
import threading
import weakref
from concurrent.futures import ThreadPoolExecutor
from types import SimpleNamespace

import pytest

from openjiuwen_py import _rust
from openjiuwen_py.common import get_client_registry
from openjiuwen_py.context import ContextEngine
from openjiuwen_py.model import (
    AssistantMessage,
    AssistantMessageChunk,
    Model,
    ToolCall,
    UserMessage,
    clear_model_clients,
    list_model_clients,
    register_model_client,
    resolve_model_client,
    unregister_model_client,
)
from openjiuwen_py.runner import ResourceMgr
from openjiuwen_py.single_agent import (
    AgentCallbackContext,
    AgentCallbackEvent,
    AgentCallbackManager,
    AgentRail,
    rail,
)
from openjiuwen_py.tool import LocalFunction, ToolCard


@pytest.fixture(autouse=True)
def clean_registrations():
    yield
    clear_model_clients()


def make_model(client, **config):
    register_model_client("probe", client)
    return Model({"client_provider": "probe"}, {"model_name": "offline", **config})


async def test_upstream_abort_stops_both_managers(monkeypatch):
    try:
        from openjiuwen.core.runner.callback.errors import AbortError
    except ModuleNotFoundError as error:
        if error.name != "openjiuwen":
            raise

        # 未安装上游包时，仍验证独立异常类型和运行时模块查找。
        class AbortError(Exception):
            def __init__(self, reason, *, cause):
                super().__init__(reason)
                self.cause = cause

        monkeypatch.setitem(
            sys.modules, "openjiuwen.core.runner.callback.errors",
            SimpleNamespace(AbortError=AbortError),
        )

    cause = ValueError("denied")
    seen = []

    class Gate(AgentRail):
        async def before_tool_call(self, ctx):
            raise AbortError("blocked", cause=cause)

    class Later(AgentRail):
        async def before_tool_call(self, ctx):
            seen.append("later")

    class Body:
        @rail(before=AgentCallbackEvent.BEFORE_TOOL_CALL)
        async def run(self, ctx):
            seen.append("body")

    manager = AgentCallbackManager("py")
    core = _rust.CoreCallbackManager("core")
    for hook in (Gate(), Later()):
        await manager.register_rail(hook)
        core.register_rail(hook)
    with pytest.raises(ValueError) as raised:
        await Body().run(AgentCallbackContext(manager=manager))
    assert raised.value is cause
    document = await core.execute_async("BeforeToolCall")
    details = document["callback_error"]["details"]["python_exception"]
    assert _rust.take_python_exception(details["id"]) is cause
    assert seen == []


async def test_model_results_can_be_collected():
    refs = []

    class Client:
        async def invoke(self, messages, **kwargs):
            result = AssistantMessage(content="ok")
            refs.append(weakref.ref(result))
            return result

        async def stream(self, messages, **kwargs):
            for i in range(12):
                chunk = AssistantMessageChunk(content=str(i))
                refs.append(weakref.ref(chunk))
                yield chunk

    model = make_model(Client())
    for _ in range(5):
        await model.invoke("hi")
    assert len([chunk async for chunk in model.stream("hi")]) == 12
    # 等待收尾任务和 PyO3 的延迟引用释放，避免依赖特定线程调度顺序。
    for _ in range(10):
        await asyncio.sleep(0.01)
        _rust.version()
        gc.collect()
        if all(ref() is None for ref in refs):
            break
    assert len(refs) == 17
    assert all(ref() is None for ref in refs)


@pytest.mark.parametrize("workers", [1, 32])
async def test_nested_async_ffi_with_saturated_executor(workers):
    loop = asyncio.get_running_loop()
    loop.set_default_executor(ThreadPoolExecutor(max_workers=workers))
    core = _rust.CoreCallbackManager("nested")
    context = ContextEngine().create_context("nested", "session")

    class Client:
        async def invoke(self, messages, **kwargs):
            # 嵌套的 Python 客户端也可以使用默认线程池。
            return AssistantMessage(content=await asyncio.to_thread(str, "ok"))

    model = make_model(Client())

    all_started = asyncio.Event()
    count = 0

    class Hook(AgentRail):
        async def before_tool_call(self, ctx):
            nonlocal count
            count += 1
            if count == workers:
                all_started.set()
            await all_started.wait()
            await context.add_messages(UserMessage(content="hi"))
            response = await model.invoke(await context.get_messages())
            await core.execute_async("AfterToolCall", py_ctx=ctx)
            ctx.extra["answer"] = response.content

        async def after_tool_call(self, ctx):
            ctx.extra["nested"] = True

    core.register_rail(Hook())
    runs = [core.execute_async("BeforeToolCall", py_ctx=AgentCallbackContext()) for _ in range(workers)]
    results = await asyncio.wait_for(asyncio.gather(*runs), 3)
    assert all(doc["extra"] == {"answer": "ok", "nested": True} for doc in results)


async def test_cancel_invoke_reaches_client():
    started = asyncio.Event()
    cancelled = asyncio.Event()
    release = asyncio.Event()
    effects = []

    class Client:
        async def invoke(self, messages, **kwargs):
            started.set()
            try:
                await release.wait()
                effects.append("late")
                return AssistantMessage(content="late")
            except asyncio.CancelledError:
                cancelled.set()
                raise

    task = asyncio.create_task(make_model(Client()).invoke("hi"))
    try:
        await asyncio.wait_for(started.wait(), 2)
        task.cancel()
        with pytest.raises(asyncio.CancelledError):
            await task
        await asyncio.wait_for(cancelled.wait(), 2)
    finally:
        release.set()
    assert not effects


def test_sync_resource_timeout_cancels_python_handler():
    started = threading.Event()
    cleaned = threading.Event()
    effects = []

    async def handler():
        started.set()
        try:
            await asyncio.sleep(0.5)
            effects.append("late")
        finally:
            cleaned.set()

    registry = ResourceMgr()
    name = "test_sync_resource_timeout"
    registry.add_tool(LocalFunction(ToolCard(name=name, timeout_ms=100), handler))
    try:
        with pytest.raises(Exception, match="timed out"):
            registry.get_tool(name).invoke({})
        assert started.is_set()
        assert cleaned.wait(2)
        assert not effects
    finally:
        registry.remove_tool(name)


async def test_provider_kwargs_and_response_items_cross_serde():
    calls = []
    metadata = {"source": "test", "__openjiuwen_py_response_item_ids_v1": "user value"}
    tools = [ToolCall(id=f"c{i}", name="f", response_item_id=f"r{i}") for i in range(2)]

    class Client:
        async def invoke(self, messages, **kwargs):
            calls.append((messages[0], kwargs))
            return AssistantMessage(content="ok", tool_calls=tools, metadata=metadata)

        async def stream(self, messages, **kwargs):
            calls.append((messages[0], kwargs))
            yield AssistantMessageChunk(content="ok", tool_calls=tools, metadata=metadata)

    model = make_model(Client(), seed=1, user="u", extra_param={"k": 2})
    context = ContextEngine().create_context("ids", "session")
    message = AssistantMessage(content="in", tool_calls=tools, metadata=metadata)
    added = await context.add_messages(message)
    stored = await context.get_messages()
    reply = await model.invoke(stored, seed=2, presence_penalty=0.1)
    chunks = [chunk async for chunk in model.stream([message.to_wire()], seed=3)]
    assert [options["seed"] for _, options in calls] == [2, 3]
    assert calls[0][1]["presence_penalty"] == 0.1
    for _, options in calls:
        assert options["user"] == "u"
        assert options["extra_param"] == {"k": 2}
    for item in [*added, *stored, reply, *chunks, *(item for item, _ in calls)]:
        assert [tool.response_item_id for tool in item.tool_calls] == ["r0", "r1"]
        assert [tool.index for tool in item.tool_calls] == [None, None]
        assert item.metadata == metadata


def test_shared_alias_has_one_owner_and_http_is_independent():
    registry = get_client_registry()
    http = registry.get_client("http")
    assert not unregister_model_client("http")
    assert registry.get_client("http") is http
    first, second = object(), object()
    register_model_client("first", first, ["shared"])
    register_model_client("second", second, ["shared", "http"])
    assert resolve_model_client("shared") == "second"
    assert registry.get_client("shared") is second
    assert registry.get_client("http") is http
    with pytest.raises(ValueError):
        register_model_client("second", first, ["first"])
    assert unregister_model_client("shared")
    assert list_model_clients() == ["first"]
    assert registry.get_client("first") is first
    assert {"second", "shared"}.isdisjoint(registry.list_clients())
    assert clear_model_clients() == 1
    assert registry.get_client("http") is http
