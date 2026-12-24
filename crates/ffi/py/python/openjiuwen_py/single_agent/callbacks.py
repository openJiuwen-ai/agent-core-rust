"""Rail 回调层（对齐 openjiuwen `single_agent.rail.base` / `agent_callback_manager`）。

模块名用 `callbacks` 而不是 `rail`：`openjiuwen_py.single_agent.rail` 必须是
**装饰器函数**，不能与同名子模块冲突。

语义要点（与 openjiuwen 一致）：

- 钩子抛 `AbortError` → 中止回调链并**重抛 `cause`**（没有 cause 时重抛自身）；
- 钩子抛其他异常 → 记录日志后吞掉，后续钩子与 body 继续执行
  （jiuwensymbiosis 的 SafetyRail 依赖这一点：只有 `AbortError` 能拦住工具执行）；
- `before` 主动拒绝时跳过 body，依次触发异常和收尾回调。取消不触发收尾回调。
"""

from __future__ import annotations

import asyncio
import contextlib
import dataclasses
import functools
import inspect
import itertools
import logging
import sys
import time
from enum import Enum
from typing import Any

from ..common import BaseError
from .types import AgentCallbackEvent, InvokeInputs

__all__ = [
    "DEFAULT_MAX_RETRIES",
    "AbortError",
    "AgentCallbackContext",
    "AgentCallbackManager",
    "AgentRail",
    "ForceFinishRequest",
    "RetryRecord",
    "RetryRequest",
    "rail",
]

logger = logging.getLogger("openjiuwen_py.rail")


@dataclasses.dataclass
class ForceFinishRequest:
    """强制结束请求对象（同时支持属性 `.result` 与 dict 风格读取）。"""

    result: Any = None

    def __getitem__(self, key: str) -> Any:
        if key == "result":
            return self.result
        raise KeyError(key)

    def get(self, key: str, default: Any = None) -> Any:
        return self.result if key == "result" else default

    def __eq__(self, other: object) -> bool:
        if isinstance(other, ForceFinishRequest):
            return self.result == other.result
        if isinstance(other, dict):
            return other == {"result": self.result}
        return NotImplemented


@dataclasses.dataclass
class RetryRequest:
    """重试请求对象（同时支持 `.delay_seconds`/`.reason` 属性与 dict 风格读取）。"""

    delay_seconds: float = 0.0
    reason: str | None = None

    def __getitem__(self, key: str) -> Any:
        if key == "delay_seconds":
            return self.delay_seconds
        if key == "reason":
            return self.reason
        raise KeyError(key)

    def get(self, key: str, default: Any = None) -> Any:
        if key == "delay_seconds":
            return self.delay_seconds
        if key == "reason":
            return self.reason
        return default

    def __eq__(self, other: object) -> bool:
        if isinstance(other, RetryRequest):
            return self.delay_seconds == other.delay_seconds and self.reason == other.reason
        if isinstance(other, dict):
            expected: dict[str, Any] = {"delay_seconds": self.delay_seconds}
            if self.reason is not None or "reason" in other:
                expected["reason"] = self.reason
            return other == expected
        return NotImplemented


@dataclasses.dataclass(init=False)
class RetryRecord:
    """单次失败记录，兼容旧绑定的 attempt、delay_seconds 和异常对象。"""

    attempt_index: int
    exception_type: str
    exception_message: str
    timestamp: float
    delay_seconds: float = 0.0
    exception: BaseException | None = None
    reason: str | None = None

    def __init__(
        self,
        attempt_index: int | None = None,
        exception_type: str = "",
        exception_message: str = "",
        timestamp: float | None = None,
        *,
        attempt: int | None = None,
        delay_seconds: float = 0.0,
        exception: BaseException | None = None,
        reason: str | None = None,
    ):
        # 原绑定的第二个位置参数是延时秒数，0.1.23 对应位置为异常类名。
        if isinstance(exception_type, (int, float)):
            delay_seconds = exception_type
            if isinstance(exception_message, BaseException):
                exception = exception_message
            if isinstance(timestamp, str):
                reason = timestamp
            exception_type, exception_message, timestamp = "", "", None
        self.attempt_index = attempt_index if attempt_index is not None else (attempt or 0)
        self.exception_type = exception_type or (type(exception).__name__ if exception is not None else "")
        self.exception_message = exception_message or (str(exception) if exception is not None else "")
        self.timestamp = time.monotonic() if timestamp is None else timestamp
        self.exception = exception
        self.reason = reason
        self.delay_seconds = delay_seconds

    @property
    def attempt(self) -> int:
        return self.attempt_index


def _record_failure(ctx: Any, exc: BaseException) -> RetryRecord:
    record = RetryRecord(attempt_index=ctx.retry_attempt, exception=exc)
    if isinstance(getattr(ctx, "retry_history", None), list):
        ctx.retry_history.append(record)
    return record


class _CallbackStatus(Enum):
    """Python 回调专属状态，Rust 的 StatusCode 没有对应条目。"""

    CALLBACK_EXECUTION_ABORTED = (110600, "callback execution aborted: {reason}")

    def __init__(self, code: int, errmsg: str):
        self.code = code
        self.errmsg = errmsg


class AbortError(BaseError):
    """中止回调链的信号异常。

    `cause` 是调用方真正关心的错误：回调框架中止链后会重抛它。
    """

    def __init__(
        self,
        reason: str = "",
        *,
        cause: BaseException | None = None,
        details: Any = None,
        is_error: bool = True,
    ) -> None:
        self.reason = reason
        self.is_error = is_error
        status = _CallbackStatus.CALLBACK_EXECUTION_ABORTED
        super().__init__(
            status, code=status.code, raw_message=status.errmsg, params={"reason": reason},
            cause=cause, details=details,
        )

    def to_dict(self) -> dict:
        return {
            "code": self.code,
            "status": self.status.name,
            "message": self._template_message,
            "params": self.params,
            "raw_message": self.message,
            "details": self.details,
        }


def _is_abort(error: BaseException) -> bool:
    """混用两套绑定时识别上游已加载的异常类，无需安装或主动导入上游包。"""
    if isinstance(error, AbortError):
        return True
    module = sys.modules.get("openjiuwen.core.runner.callback.errors")
    upstream = getattr(module, "AbortError", None)
    return isinstance(upstream, type) and isinstance(error, upstream)


def _aborted(error: BaseException | None) -> bool:
    # 直接派发会抛出 AbortError 的 cause，保留原异常链以识别拒绝。
    return error is not None and (
        _is_abort(error) or (error.__cause__ is not None and _is_abort(error.__cause__))
    )


def _merge_extras(parent, snapshot, children):
    """按模型发射顺序合并各子调用相对同一快照的变更，保留活对象身份。"""
    for extra in children:
        for key in snapshot.keys() - extra.keys():
            parent.pop(key, None)
        for key, value in extra.items():
            if key not in snapshot or snapshot[key] is not value:
                parent[key] = value


class _InvocationExtras(dict):
    """Core 逐组执行工具。组内全部结束后才发布子调用的顶层写入与删除。"""

    def __init__(self):
        super().__init__()
        self._children = []
        self._running = 0

    def begin_tool(self):
        if not self._running:
            self.pop("openjiuwen.tool_dispatched", None)
            self.pop("openjiuwen.tool_stage", None)
        child = dict(self)
        self._children.append(child)
        self._running += 1
        return child

    def finish_tool(self):
        self._running -= 1
        if not self._running:
            self.finish_group()

    def finish_group(self):
        """组取消时可能跳过部分 AfterToolCall，收齐已经发生的子调用写入。"""
        self._running = 0
        if self._children:
            _merge_extras(self, dict(self), self._children)
            self._children.clear()


_CORE_HOOKS = {event.hook_name for event in AgentCallbackEvent if event.core_name}


class _ManagerRail:
    """Core 只注册这一个转发器，消息派发时读取 Agent 当前的回调注册表。"""

    def get_callbacks(self):
        return [event for event in AgentCallbackEvent if event.core_name]

    def __getattr__(self, name):
        if name not in _CORE_HOOKS:
            raise AttributeError(name)
        return self._dispatch

    @staticmethod
    async def _dispatch(ctx):
        manager = ctx.agent.agent_callback_manager
        before_tool = ctx.event == AgentCallbackEvent.BEFORE_TOOL_CALL
        if ctx.event in (AgentCallbackEvent.ON_TOOL_EXCEPTION, AgentCallbackEvent.ON_MODEL_EXCEPTION):
            if ctx.exception is not None:
                _record_failure(ctx, ctx.exception)
        original = getattr(ctx.inputs, "tool_name", None) if before_tool else None
        await manager._dispatch(ctx.event, ctx, preserve_abort=True)
        # 让钩子已唤醒的同组协程先提交重定向或结束请求，再把普通派发交回 Tokio。
        if before_tool and not ctx.has_force_finish_request and getattr(ctx.inputs, "tool_name", None) == original:
            await asyncio.sleep(0)


class AgentRail:
    """Rail 基类：子类按需覆写事件钩子。

    `priority` 是类属性（默认 50，数值大者先执行）；未覆写的钩子不会被派发。
    """

    priority: int = 50

    # ---- core 9 个钩子 ----
    async def before_invoke(self, ctx: Any) -> None:
        """调用前。"""

    async def after_invoke(self, ctx: Any) -> None:
        """调用后。"""

    async def before_model_call(self, ctx: Any) -> None:
        """模型调用前。"""

    async def after_model_call(self, ctx: Any) -> None:
        """模型调用后。"""

    async def on_model_exception(self, ctx: Any) -> None:
        """模型调用异常。"""

    async def before_tool_call(self, ctx: Any) -> None:
        """工具调用前。"""

    async def after_tool_call(self, ctx: Any) -> None:
        """工具调用后。"""

    async def on_tool_exception(self, ctx: Any) -> None:
        """工具调用异常。"""

    async def on_invoke_completed(self, ctx: Any) -> None:
        """结果已最终确定（core `InvokeCompleted`）。"""

    # ---- core 有事件但无 trait 钩子 / Python 独有 ----
    async def before_task_iteration(self, ctx: Any) -> None:
        """任务迭代前。"""

    async def after_task_iteration(self, ctx: Any) -> None:
        """任务迭代后。"""

    async def after_react_iteration(self, ctx: Any) -> None:
        """ReAct 迭代后（Python-only）。"""

    async def on_user_message(self, ctx: Any) -> None:
        """用户消息（Python-only）。"""

    async def before_steering_drain(self, ctx: Any) -> None:
        """steering 队列消费前（Python-only）。"""

    # ---- 生命周期 ----
    def init(self, agent: Any) -> None:
        """注册到 agent 时调用。"""

    def uninit(self, agent: Any) -> None:
        """从 agent 注销时调用。"""

    @property
    def tools(self) -> list:
        """随 rail 自动注册的工具。"""
        return []

    def get_callbacks(self) -> dict[AgentCallbackEvent, Any]:
        """子类实际覆写的钩子（对齐 openjiuwen 的反射式 `getCallbacks`）。"""
        callbacks: dict[AgentCallbackEvent, Any] = {}
        for event in AgentCallbackEvent:
            name = event.hook_name
            base = getattr(AgentRail, name, None)
            override = getattr(type(self), name, None)
            if override is None or (base is not None and override is base):
                continue
            callbacks[event] = getattr(self, name)
        return callbacks


class AgentCallbackContext:
    """回调上下文（对齐 openjiuwen `AgentCallbackContext`）。

    `extra` 是跨 rail 共享的 dict；`inputs` 是事件载荷对象（rail 可原地改
    `tool_result` / `messages` / `response`）；`fire(event)` 通过绑定的 manager
    （`ctx.manager` 或 `ctx.agent.agent_callback_manager`）派发。
    """

    def __init__(
        self,
        agent: Any = None,
        event: AgentCallbackEvent | None = None,
        inputs: Any = None,
        config: Any = None,
        session: Any = None,
        context: Any = None,
        extra: dict | None = None,
        exception: BaseException | None = None,
        retry_attempt: int = 0,
        retry_history: list | None = None,
        invoke_start_time: float = 0.0,
        manager: Any = None,
    ) -> None:
        self.agent = agent
        self.event = event
        self.inputs = inputs if inputs is not None else InvokeInputs()
        self.config = config
        self.session = session
        self.context = context
        self.extra = dict(extra) if extra else {}
        self.exception = exception
        self.retry_attempt = retry_attempt
        self.retry_history = list(retry_history) if retry_history else []
        self.invoke_start_time = invoke_start_time
        self._retry_request: RetryRequest | None = None
        self._force_finish_request: ForceFinishRequest | None = None
        self._steering_queue: Any = None
        self._manager = manager

    # ---------------------------------------------------------------- 派发

    def _resolve_manager(self) -> Any:
        if self._manager is not None:
            return self._manager
        return getattr(self.agent, "agent_callback_manager", None)

    async def fire(self, event: AgentCallbackEvent) -> None:
        """派发事件到绑定的 manager（没有 manager 时是 no-op）。"""
        manager = self._resolve_manager()
        if manager is None:
            return
        await manager.execute(event, self)

    @contextlib.asynccontextmanager
    async def lifecycle(self, before: AgentCallbackEvent, after: AgentCallbackEvent):
        """`before` → body → `after`（body 抛错时 `after` 仍触发）。"""
        await self.fire(before)
        try:
            yield self
        finally:
            await self.fire(after)

    # ---------------------------------------------------------------- retry / force finish

    def request_retry(self, delay_seconds: float = 0.0, reason: str | None = None) -> None:
        self._retry_request = RetryRequest(
            delay_seconds=max(0.0, float(delay_seconds)),
            reason=reason,
        )

    def consume_retry_request(self) -> RetryRequest | None:
        request, self._retry_request = self._retry_request, None
        return request

    def request_force_finish(self, result: Any) -> None:
        self._force_finish_request = ForceFinishRequest(result=result)

    def consume_force_finish(self) -> ForceFinishRequest | None:
        request, self._force_finish_request = self._force_finish_request, None
        return request

    @property
    def has_force_finish_request(self) -> bool:
        return self._force_finish_request is not None

    # ---------------------------------------------------------------- steering

    def bind_steering_queue(self, queue: Any) -> None:
        self._steering_queue = queue

    def push_steering(self, msg: str) -> None:
        if self._steering_queue is None:
            return
        put_nowait = getattr(self._steering_queue, "put_nowait", None)
        if callable(put_nowait):
            put_nowait(msg)

    def drain_steering(self, limit: int | None = None) -> list[str]:
        if self._steering_queue is None:
            return []
        drained: list[str] = []
        get_nowait = getattr(self._steering_queue, "get_nowait", None)
        if not callable(get_nowait):
            return drained
        while limit is None or len(drained) < limit:
            try:
                drained.append(get_nowait())
            except Exception:  # 队列为空（asyncio.QueueEmpty 等）
                break
        return drained

    def has_pending_steering(self) -> bool:
        return bool(self._steering_queue is not None and not getattr(self._steering_queue, "empty", lambda: True)())

    @property
    def steering_queue(self) -> Any:
        return self._steering_queue


class AgentCallbackManager:
    """回调 / rail 注册与派发（对齐 openjiuwen `AgentCallbackManager`）。

    - `execute` 按 priority 降序派发（同优先级按注册顺序）；
    - 钩子抛 `AbortError` → 停止并重抛 `cause`；其他异常记录后继续；
    - `clear(event)` 按事件屏蔽（对齐 Python 语义：清掉该事件的钩子，rail 仍保留
      给其他事件），`clear()` 清空全部。
    """

    def __init__(self, agent_id: str, event_namespace: str | None = None) -> None:
        self.agent_id = agent_id
        self.event_namespace = event_namespace
        # 两种注册方式共享顺序。按条目屏蔽事件，后续重新注册不继承屏蔽状态。
        self._order = itertools.count()
        self._rails: list[tuple[Any, set[AgentCallbackEvent], int]] = []
        self._callbacks: list[tuple[AgentCallbackEvent, Any, int, int]] = []

    # ---------------------------------------------------------------- 注册

    async def register_rail(
        self,
        rail: Any,
        agent: Any = None,
        *,
        init_agent: bool = True,
    ) -> AgentCallbackManager:
        """注册 rail；传入 agent 且 `init_agent=True` 时调用 `rail.init(agent)` 并注册 `rail.tools`。

        当 `ReActAgent.register_rail` 已经执行过 `rail.init` / 工具注册时，通过
        `init_agent=False` 避免重复副作用，同时保留独立使用 `AgentCallbackManager` 的兼容行为。
        """
        if agent is not None and init_agent:
            init = getattr(rail, "init", None)
            if callable(init):
                result = init(agent)
                if inspect.isawaitable(result):
                    await result
            self._register_tools(agent, getattr(rail, "tools", None))
        self._rails.append((rail, set(), next(self._order)))
        return self

    async def unregister_rail(self, rail: Any, agent: Any = None) -> None:
        self._rails = [entry for entry in self._rails if entry[0] is not rail]
        if agent is not None:
            uninit = getattr(rail, "uninit", None)
            if callable(uninit):
                result = uninit(agent)
                if inspect.isawaitable(result):
                    await result

    async def register_callback(
        self, event: AgentCallbackEvent, callback: Any, priority: int = 100
    ) -> AgentCallbackManager:
        """注册独立回调（`await` 后返回自身，对齐 openjiuwen 的 async 签名）。"""
        self._callbacks.append((event, callback, int(priority), next(self._order)))
        return self

    async def unregister(self, event: AgentCallbackEvent, callback: Any) -> None:
        """按身份注销独立回调（对齐 openjiuwen 的 async 签名）。"""
        self._callbacks = [
            entry for entry in self._callbacks if not (entry[0] == event and entry[1] is callback)
        ]

    async def clear(self, event: AgentCallbackEvent | None = None) -> None:
        """清空全部；指定事件时只屏蔽**当前已注册**条目上的该事件。

        屏蔽按条目记录：之后 `register_rail` / `register_callback` 新注册的钩子
        不受影响（对齐 openjiuwen「清掉该事件的钩子、rail 仍保留给其他事件」）。
        """
        if event is None:
            self._rails.clear()
            self._callbacks.clear()
            return
        for entry in self._rails:
            entry[1].add(event)
        self._callbacks = [entry for entry in self._callbacks if entry[0] != event]

    def has_hooks(self, event: AgentCallbackEvent) -> bool:
        event = AgentCallbackEvent(event)
        if any(entry[0] == event for entry in self._callbacks):
            return True
        return any(
            event not in entry[1] and self._hook_of(entry[0], event) is not None
            for entry in self._rails
        )

    # ---------------------------------------------------------------- 派发

    async def execute(self, event: AgentCallbackEvent, ctx: Any) -> Any:
        """按优先级派发事件钩子，返回 ctx。"""
        return await self._dispatch(event, ctx, preserve_abort=False)

    async def _dispatch(self, event, ctx, *, preserve_abort):
        ctx.event = event

        entries: list[tuple[int, int, Any]] = []
        for rail, masked, order in self._rails:
            if event in masked:
                continue
            hook = self._hook_of(rail, event)
            if hook is not None:
                entries.append((int(getattr(rail, "priority", 50)), order, hook))
        for callback_event, callback, priority, order in self._callbacks:
            if callback_event == event:
                entries.append((priority, order, callback))
        entries.sort(key=lambda item: (-item[0], item[1]))

        for _priority, _order, hook in entries:
            try:
                result = hook(ctx)
                if inspect.isawaitable(result):
                    await result
            except Exception as error:
                if _is_abort(error):
                    if preserve_abort:
                        raise
                    cause = error.cause
                    if cause is None:
                        raise
                    raise cause from error
                logger.exception("rail hook failed for %s (swallowed, chain continues)", event)
        return ctx

    # ---------------------------------------------------------------- 内部

    @staticmethod
    def _hook_of(rail: Any, event: AgentCallbackEvent) -> Any:
        name = event.hook_name
        base = getattr(AgentRail, name, None)
        override = getattr(type(rail), name, None)
        if override is None or (base is not None and override is base):
            return None
        return getattr(rail, name, None)

    @staticmethod
    def _register_tools(agent: Any, tools: Any) -> None:
        if not tools:
            return
        manager = getattr(agent, "ability_manager", None)
        add_tool = getattr(manager, "add_tool", None)
        if not callable(add_tool):
            return
        for tool in tools:
            try:
                add_tool(tool)
            except Exception:
                logger.exception("failed to register rail tool %r", tool)


#: `rail()` 重试循环的防御上限（防止忘记判断 `ctx.retry_attempt` 的 rail 死循环）。
DEFAULT_MAX_RETRIES = 100


def rail(
    before: AgentCallbackEvent | None = None,
    after: AgentCallbackEvent | None = None,
    on_exception: AgentCallbackEvent | None = None,
    *,
    max_retries: int = DEFAULT_MAX_RETRIES,
):
    """把 before / after / on_exception 事件挂到一个 async 方法上。

    - `before` 主动拒绝时触发异常与收尾回调，并重抛 cause。
    - `before` 请求提前结束时消费请求并返回结果，不执行 body。
    - 工具重试只对最终尝试触发收尾回调，模型每次尝试都触发。
    - 达到 `max_retries` 仍请求重试 → 直接重抛最后一次异常；
    - `after` 钩子本身抛错不会掩盖 body 的异常：body 失败时只记日志（对齐
      openjiuwen），body 成功时 `after` 的异常原样上抛。

    `asyncio.CancelledError` / `KeyboardInterrupt` 等 `BaseException` 不进入
    `on_exception`，直接透传。
    """

    def decorate(func):
        @functools.wraps(func)
        async def wrapper(self, ctx, *args, **kwargs):
            max_attempts = kwargs.pop("_rail_max_attempts", None)
            if max_attempts is not None and (type(max_attempts) is not int or max_attempts < 1):
                raise ValueError("_rail_max_attempts must be a positive integer")
            ctx.invoke_start_time = time.monotonic()
            attempt = 0
            tool_call = before == AgentCallbackEvent.BEFORE_TOOL_CALL and isinstance(ctx, AgentCallbackContext)
            while True:
                if tool_call:
                    ctx.extra.pop("openjiuwen.tool_stage", None)
                    ctx.extra.pop("openjiuwen.tool_dispatched", None)
                ctx.consume_retry_request()
                ctx.retry_attempt = attempt
                ctx.exception = None
                body_error: BaseException | None = None
                cancelled = False
                retrying = False

                try:
                    if before is not None:
                        try:
                            await _fire(ctx, before)
                        except asyncio.CancelledError:
                            cancelled = True
                            raise
                        except Exception as exc:
                            if not _aborted(exc):
                                # 基础设施/非 AbortError 错误不进入 on_exception/after，直接中止。
                                cancelled = True
                                raise
                            target = (
                                exc.cause
                                if _is_abort(exc) and getattr(exc, "cause", None) is not None
                                else exc
                            )
                            body_error = target
                            if tool_call:
                                ctx.extra["openjiuwen.tool_stage"] = "before_tool_abort"
                                ctx.extra["openjiuwen.tool_dispatched"] = False
                            ctx.exception = target
                            _record_failure(ctx, target)
                            if on_exception is not None:
                                await _fire(ctx, on_exception)
                            raise target

                    if getattr(ctx, "has_force_finish_request", False):
                        ff = ctx.consume_force_finish()
                        ctx._consumed_force_finish = ff
                        return ff.result if ff is not None else None

                    return await func(self, ctx, *args, **kwargs)
                except asyncio.CancelledError:
                    cancelled = True
                    raise
                except Exception as exc:
                    if body_error is not None or cancelled:
                        raise
                    body_error = exc
                    record = _record_failure(ctx, exc)
                    if tool_call:
                        stage = getattr(exc, "_ojw_tool_stage", "execution")
                        ctx.extra["openjiuwen.tool_stage"] = stage
                        ctx.extra["openjiuwen.tool_dispatched"] = getattr(exc, "_ojw_dispatched", True)
                        # 工具已成功执行，消息转换失败只做收尾，不能重放。
                        if stage == "result_conversion":
                            raise
                        # 只允许异常钩子针对此次失败明确请求重试。
                        ctx.consume_retry_request()
                    if on_exception is not None:
                        ctx.exception = exc
                        await _fire(ctx, on_exception)
                    request = ctx.consume_retry_request()
                    if tool_call and (
                        stage in {"runner_finished", "before_tool_abort", "dispatch_unknown", "infra"}
                        or _aborted(exc)
                        or ctx.has_force_finish_request
                    ):
                        raise
                    reached_limit = max_attempts is not None and attempt + 1 >= max_attempts
                    if request is None or attempt >= max_retries or reached_limit:
                        raise
                    delay = float(getattr(request, "delay_seconds", 0.0) or 0.0)
                    record.delay_seconds = delay
                    record.reason = getattr(request, "reason", None)
                    retrying = True
                    if delay > 0:
                        try:
                            await asyncio.sleep(delay)
                        except asyncio.CancelledError:
                            cancelled = True
                            raise
                    attempt += 1
                finally:
                    skip_after = retrying and after == AgentCallbackEvent.AFTER_TOOL_CALL
                    if after is not None and not cancelled and not skip_after:
                        try:
                            await _fire(ctx, after)
                        except asyncio.CancelledError:
                            raise
                        except Exception:
                            if body_error is None:
                                raise
                            logger.exception(
                                "%s callback error (masking original %s)",
                                after.value,
                                type(body_error).__name__,
                            )

        wrapper.rail_events = (before, after, on_exception)
        return wrapper

    return decorate


async def _fire(ctx: Any, event: AgentCallbackEvent) -> None:
    """触发 ctx 上的事件（优先 `ctx.fire`，否则走 `ctx.agent.agent_callback_manager`）。"""
    fire = getattr(ctx, "fire", None)
    if callable(fire):
        result = fire(event)
        if inspect.isawaitable(result):
            await result
        return
    manager = getattr(getattr(ctx, "agent", None), "agent_callback_manager", None)
    if manager is None:
        return
    await manager.execute(event, ctx)
