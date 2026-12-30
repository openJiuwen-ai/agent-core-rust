"""FFI 异步桥接的 Python 侧辅助（内部使用，不属于公开 API）。

Rust 侧 `crates/ffi/py/src/bridge.rs` 在把任意 awaitable 投递到 caller loop 之前，
用 `await_any` 把它包成协程，交给 `schedule_on_loop` 创建任务。
"""

from __future__ import annotations

import asyncio
import concurrent.futures
import contextvars
import sys

__all__ = [
    "aclose_coroutine",
    "await_any",
    "schedule_aclose",
    "schedule_on_loop",
]


async def await_any(awaitable):
    """等待任意 awaitable（协程 / future / 带 `__await__` 的对象）并返回结果。"""
    return await awaitable


def schedule_on_loop(loop, coro, context=None):
    """在指定事件循环上调度协程；传入 `contextvars.Context` 时在该上下文中创建 Task。"""
    cf_future = concurrent.futures.Future()
    holder = {"task": None}

    def _on_cf_done(fut):
        if fut.cancelled():
            task = holder.get("task")
            if task is not None and not task.done():
                try:
                    loop.call_soon_threadsafe(task.cancel)
                except RuntimeError:
                    pass

    cf_future.add_done_callback(_on_cf_done)

    def _start():
        if cf_future.cancelled():
            coro.close()
            return
        try:
            if context is None:
                task = loop.create_task(coro)
            elif sys.version_info >= (3, 11):
                task = loop.create_task(coro, context=context)
            else:
                # 3.10 创建 Task 时会复制当前上下文，把钩子的写入带回后续事件。
                async def run_with_context():
                    try:
                        return await coro
                    finally:
                        for var, value in contextvars.copy_context().items():
                            context.run(var.set, value)

                task = context.run(loop.create_task, run_with_context())
        except BaseException as exc:
            coro.close()
            if cf_future.set_running_or_notify_cancel():
                cf_future.set_exception(exc)
            return
        holder["task"] = task
        if cf_future.cancelled():
            task.cancel()

        def _on_task_done(done_task):
            # 主动取消要保留原 asyncio.CancelledError 及其消息。调用方从 Rust
            # 取消等待时则由 _on_cf_done 负责中止任务，不再回写已取消的 Future。
            try:
                result = done_task.result()
            except BaseException as exc:
                if cf_future.set_running_or_notify_cancel():
                    cf_future.set_exception(exc)
            else:
                if cf_future.set_running_or_notify_cancel():
                    cf_future.set_result(result)

        task.add_done_callback(_on_task_done)

    loop.call_soon_threadsafe(_start)
    return cf_future


async def run_on_runtime(start, cooperative=False):
    """从当前 loop 启动 Tokio 任务。支持协作式取消的任务会先完成调用级清理。"""
    loop = asyncio.get_running_loop()
    caller_context = contextvars.copy_context()
    result = loop.create_future()

    def finish(value, error):
        # 任务完成通知和 Python 取消都在同一事件循环上处理。
        if result.done():
            return
        if error is None:
            result.set_result(value)
        else:
            result.set_exception(error)

    abort = start(loop, finish, caller_context)
    try:
        return await asyncio.shield(result) if cooperative else await result
    except asyncio.CancelledError:
        abort()
        if cooperative:
            try:
                await asyncio.shield(result)
            except (asyncio.CancelledError, Exception):
                # 原始取消优先，清理错误不能替换调用方收到的异常。
                pass
        raise


def run_fallback_loop(loop):
    """同步入口使用的专用循环。停止后在所属线程收尾，再关闭循环。"""
    try:
        loop.run_forever()
    finally:
        try:
            # finally 可能依赖生成器先前启动的子任务，先关闭生成器再取消其余任务。
            closing = [
                task for task in asyncio.all_tasks(loop)
                if getattr(task.get_coro(), "cr_code", None) is aclose_coroutine.__code__
            ]
            if closing:
                loop.run_until_complete(asyncio.gather(*closing, return_exceptions=True))
            pending = asyncio.all_tasks(loop)
            for task in pending:
                if not getattr(task, "cancelling", lambda: False)():
                    task.cancel()
            if pending:
                loop.run_until_complete(asyncio.gather(*pending, return_exceptions=True))
            loop.run_until_complete(loop.shutdown_asyncgens())
        finally:
            loop.close()


async def aclose_coroutine(generator):
    """关闭生成器。专用循环也会在退出前执行 shutdown_asyncgens。"""
    aclose = getattr(generator, "aclose", None)
    if not callable(aclose):
        return
    try:
        await aclose()
    except BaseException:  # 清理失败不该影响调用方（生成器可能已损坏 / 正在运行）
        return


def schedule_aclose(generator, context=None):
    """把 `aclose()` 排到当前 loop 上（在 caller loop 线程里调用）。

    用于任务被 abort / 提前中断时：Rust 侧线程不能阻塞 caller loop，只能用
    `call_soon_threadsafe` 把清理投递进来。
    """
    loop = asyncio.get_running_loop()
    if context is None:
        loop.create_task(aclose_coroutine(generator))
    elif sys.version_info >= (3, 11):
        loop.create_task(aclose_coroutine(generator), context=context)
    else:
        context.run(loop.create_task, aclose_coroutine(generator))
