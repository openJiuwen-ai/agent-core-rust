"""异步桥接、递归序列化、重入安全的阻塞入口。"""

from __future__ import annotations

import asyncio
import dataclasses
import enum

import pytest

import openjiuwen_py._rust as rust
from openjiuwen_py.runner import LegacyTool, LegacyToolCard


def _echo_tool():
    """旧版 Rust `Tool(card, func)`：单参 handler，原样回显 inputs。"""
    card = LegacyToolCard(id="bridge-echo", name="echo", description="echo inputs back")
    return LegacyTool(card, lambda inputs: {"echo": inputs})


# ---------------------------------------------------------------- 异步桥接


@pytest.mark.asyncio
async def test_await_coroutine_runs_on_caller_loop():
    loop = asyncio.get_running_loop()

    async def coro():
        await asyncio.sleep(0.01)
        return {"ok": True, "same_loop": asyncio.get_running_loop() is loop}

    result = await asyncio.to_thread(rust._bridge_await, coro(), loop)
    assert result == {"ok": True, "same_loop": True}


@pytest.mark.asyncio
async def test_await_preserves_original_python_exception():
    loop = asyncio.get_running_loop()

    class Boom(RuntimeError):
        pass

    async def coro():
        raise Boom("kaboom")

    with pytest.raises(Boom, match="kaboom"):
        await asyncio.to_thread(rust._bridge_await, coro(), loop)


@pytest.mark.asyncio
async def test_await_accepts_non_coroutine_awaitable():
    loop = asyncio.get_running_loop()
    future = loop.create_future()
    loop.call_later(0.01, future.set_result, 42)

    assert await asyncio.to_thread(rust._bridge_await, future, loop) == 42


@pytest.mark.asyncio
async def test_timeout_cancels_the_python_coroutine():
    loop = asyncio.get_running_loop()
    cancelled = asyncio.Event()

    async def slow():
        try:
            await asyncio.sleep(5)
        except asyncio.CancelledError:
            cancelled.set()
            raise

    with pytest.raises(TimeoutError):
        await asyncio.to_thread(rust._bridge_await, slow(), loop, 0.05)

    # 外层 future 被丢弃时必须取消 Python 侧 future，而不是让它继续跑。
    await asyncio.wait_for(cancelled.wait(), 1.0)


def test_without_loop_fallback_uses_a_dedicated_loop():
    async def coro():
        await asyncio.sleep(0)
        return "fallback"

    assert rust._bridge_await_without_loop(coro()) == "fallback"


def test_caller_loop_is_per_call_not_a_global_singleton():
    """pytest-asyncio 每个用例新建 loop：全局单例会撞 `Event loop is closed`。"""

    async def scenario():
        loop = asyncio.get_running_loop()

        async def coro():
            return asyncio.get_running_loop()

        observed = await asyncio.to_thread(rust._bridge_await, coro(), loop)
        # 绑定的是**本次调用**传入的 loop，而不是某个全局单例。
        assert observed is loop
        assert not loop.is_closed()
        return loop

    # 必须保留强引用：第一个 loop 释放后，第二次 `asyncio.run` 分配的新 loop 可能
    # 复用同一内存地址（CPython 地址复用），用 `id()` / `is` 比较会偶发失败。
    kept: list[asyncio.AbstractEventLoop] = []

    first = asyncio.run(scenario())
    kept.append(first)
    assert first.is_closed()  # `asyncio.run` 结束即关闭

    # 第二次仍能正常完成：若绑定被存成全局单例，这里会撞 `Event loop is closed`。
    second = asyncio.run(scenario())
    kept.append(second)
    assert second is not first
    assert second.is_closed()


@pytest.mark.asyncio
async def test_concurrent_calls_do_not_share_caller_loop():
    loops = []

    async def scenario():
        loop = asyncio.get_running_loop()
        loops.append(id(loop))

        async def coro():
            await asyncio.sleep(0.01)
            return id(asyncio.get_running_loop())

        return await asyncio.to_thread(rust._bridge_await, coro(), loop)

    first, second = await asyncio.gather(scenario(), scenario())
    assert first == loops[0]
    assert second == loops[1]


# ---------------------------------------------------------------- 递归序列化


@dataclasses.dataclass
class Inner:
    a: int


@dataclasses.dataclass
class Outer:
    inner: Inner
    items: list


class Color(enum.Enum):
    RED = "red"


class Dumpable:
    def model_dump(self):
        return {"kind": "dumpable", "nested": Inner(3)}


def test_py_to_value_recurses_into_nested_dataclasses():
    out = _echo_tool().invoke(Outer(Inner(1), [Inner(2)]))
    assert out == {"echo": {"inner": {"a": 1}, "items": [{"a": 2}]}}


def test_py_to_value_handles_enum_and_model_dump():
    out = _echo_tool().invoke({"color": Color.RED, "obj": Dumpable()})
    assert out == {"echo": {"color": "red", "obj": {"kind": "dumpable", "nested": {"a": 3}}}}


def test_py_to_value_keeps_plain_json_shapes():
    payload = {
        "none": None,
        "bool": True,
        "int": 7,
        "float": 1.5,
        "str": "text",
        "list": [1, "two", {"three": 3}],
        "tuple": (1, 2),
        "set": {1},
    }
    out = _echo_tool().invoke(payload)["echo"]
    assert out["none"] is None
    assert out["bool"] is True
    assert out["int"] == 7
    assert out["float"] == 1.5
    assert out["str"] == "text"
    assert out["list"] == [1, "two", {"three": 3}]
    assert out["tuple"] == [1, 2]
    assert out["set"] == [1]


def test_py_to_value_rejects_callables_instead_of_silently_emptying_them():
    with pytest.raises(ValueError):
        _echo_tool().invoke({"fn": len})


def test_py_to_value_rejects_non_finite_floats():
    with pytest.raises(ValueError):
        _echo_tool().invoke({"nan": float("nan")})
