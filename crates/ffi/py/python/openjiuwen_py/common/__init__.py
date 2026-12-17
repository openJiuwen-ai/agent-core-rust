"""`openjiuwen.core.common` bindings and Python-side helpers."""

from __future__ import annotations

import asyncio
import contextlib
import contextvars
import hashlib
import json
import time
import urllib.request
from dataclasses import dataclass, field
from dataclasses import fields as dataclass_fields
from typing import Any, Protocol, runtime_checkable

from .._rust import (
    LogManager,
    Logger,
    TaskManager,
    create_task,
    error_to_map,
    status_code_info,
    get_current_task_id,
    get_member_id,
    get_session_id,
    get_task,
    get_task_group,
    get_task_manager,
    list_tasks,
    print_task_tree,
    set_member_id,
    set_session_id,
    set_task_group,
)

__all__ = [
    "BackgroundTask",
    "BaseError",
    "ConnectorPool",
    "ConnectorPoolConfig",
    "ConnectorPoolManager",
    "HttpClient",
    "HttpSession",
    "HttpSessionManager",
    "LogManager",
    "Logger",
    "LoggerProtocol",
    "TaskManager",
    "create_background_task",
    "create_log_event",
    "create_task",
    "get_client_registry",
    "get_connector_pool_manager",
    "get_current_task_id",
    "get_http_session_manager",
    "get_member_id",
    "get_session_id",
    "get_task",
    "get_task_group",
    "get_task_manager",
    "invocation_log_scope",
    "list_tasks",
    "normalize_run_context",
    "print_task_tree",
    "sanitize_event_for_logging",
    "set_member_id",
    "set_session_id",
    "set_task_group",
    "start_background_task",
    "validate_event",
]


# ---------------------------------------------------------------- BaseError


class _SafeDict(dict):
    """模板渲染的缺键兜底：返回 ``<missing:key>`` 而不是抛 KeyError。

    错误路径上不能再抛出二次异常，与参考实现
    ``openjiuwen.core.common.exception.errors._SafeDict`` 保持一致。
    """

    def __missing__(self, key):
        return f"<missing:{key}>"


def _format_template(template, params):
    """安全渲染 errmsg 模板；缺参占位符原样保留为 ``<missing:key>``。

    与参考实现的 ``_format_template`` 同语义：非字符串参数先转 str，
    渲染失败时退回原模板，保证错误构造不抛异常。
    """
    if not template:
        return ""
    safe = _SafeDict()
    if params:
        safe.update({k: (v if isinstance(v, str) else str(v)) for k, v in params.items()})
    try:
        return template.format_map(safe)
    except Exception:
        return template


class BaseError(Exception):
    """`openjiuwen.core.common.exception.BaseError` counterpart.

    Core errors cross the FFI as a `to_map()` document (`code`, `status`,
    `message`, `params`, `raw_message`, `details`); this class rebuilds the
    same attributes so `except BaseError` and `to_dict()` behave like the
    Python package.

    字段口径与参考实现对齐：``message`` 是显式消息（缺省时回落到渲染后的
    模板），``to_dict()["message"]`` 是渲染后的模板，``to_dict()["raw_message"]``
    是 ``self.message``；core 文档里的 ``raw_message`` 只是未渲染的原始
    errmsg 模板，仅作为渲染输入保存在同名属性中。
    """

    fatal = False
    recoverable = False

    def __init__(self, status=None, *, msg=None, details=None, cause=None,
                 params=None, code=None, raw_message=None):
        self.status = status
        self.code = code if code is not None else _status_code(status)
        self.params = dict(params or {})
        self.details = details
        self.cause = cause
        # core to_map 的 raw_message 是未渲染的 errmsg 模板（Termination 时缺省）
        self.raw_message = raw_message or ""
        self._template_message = self._render_message()
        self.message = msg if msg else self._template_message
        if cause is not None:
            self.__cause__ = cause
        super().__init__(self.message)

    def _render_message(self):
        """渲染 errmsg 模板，口径同参考实现的 ``_render_message``。"""
        template = self.raw_message
        if not template and self.status is not None:
            try:
                template = status_code_info(str(self.status))["errmsg"] or ""
            except Exception:
                template = ""
        return _format_template(template, self.params)

    @classmethod
    def _from_map(cls, document, *, cause=None, fatal=None, recoverable=None):
        # 注意：core to_map 的字段口径与 Java/Python 对外 toMap/to_dict 不同：
        # - core "message" = 显式消息，"raw_message" = 未渲染模板
        # - 对外 "message" = 渲染后模板，"raw_message" = 显式消息
        # 输入侧按 core 语义解析，输出侧按参考实现语义输出。
        import json

        data = json.loads(document) if isinstance(document, str) else dict(document)
        params = data.get("params") or {}
        if not isinstance(params, dict):
            params = {"params": params}
        error = cls(
            data.get("status"),
            msg=data.get("message"),
            details=data.get("details"),
            params=params,
            code=data.get("code"),
            raw_message=data.get("raw_message"),
            cause=cause,
        )
        # 控制语义标志由调用方随文档传递（参考实现里它们挂在异常子类上）
        if fatal is not None:
            error.fatal = bool(fatal)
        if recoverable is not None:
            error.recoverable = bool(recoverable)
        return error

    def to_dict(self):
        return {
            "code": self.code,
            "status": self.status,
            "message": self._template_message,
            "params": self.params,
            "raw_message": self.message,
            "details": self.details,
            "fatal": self.fatal,
            "recoverable": self.recoverable,
        }

    def to_json(self):
        import json

        return json.dumps(self.to_dict(), ensure_ascii=False)

    def __str__(self):
        return f"[{self.code}] {self.message if self.message else self._template_message}"


def _status_code(status):
    if status is None:
        return -1
    try:
        return status_code_info(str(status))["code"]
    except Exception:
        return -1


def build_error(status, msg=None, details=None, cause=None, **params):
    """Build a `BaseError` from a StatusCode name (`"RUNNER_ERROR"`)."""
    doc = error_to_map(str(status), msg, params or None, details)
    return BaseError._from_map(
        doc["map"],
        cause=cause,
        fatal=doc.get("fatal"),
        recoverable=doc.get("recoverable"),
    )


def raise_error(status, msg=None, details=None, cause=None, **params):
    raise build_error(status, msg=msg, details=details, cause=cause, **params)


# ---------------------------------------------------------------- HTTP clients
class HttpSession:
    """Minimal HTTP session backed by ``urllib``."""

    def __init__(self, config=None):
        self.config = dict(config or {})
        self.closed = False

    def request(self, method, url, *, headers=None, data=None, timeout=None, **_kwargs):
        body = data
        if isinstance(body, (dict, list)):
            body = json.dumps(body).encode("utf-8")
        elif isinstance(body, str):
            body = body.encode("utf-8")
        request = urllib.request.Request(
            str(url),
            data=body,
            headers={str(key): str(value) for key, value in (headers or {}).items()},
            method=str(method).upper(),
        )
        with urllib.request.urlopen(
            request, timeout=timeout or self.config.get("timeout", 60)
        ) as response:
            return response.read()

    def close(self) -> None:
        self.closed = True

    async def __aenter__(self):
        return self

    async def __aexit__(self, *_exc):
        self.close()


class HttpClient:
    """Default HTTP client handle returned by the client registry."""

    def __init__(self, config=None):
        self.config = dict(config or {})
        self.session = HttpSession(self.config)

    def request(self, method, url, **kwargs):
        return self.session.request(method, url, **kwargs)

    def close(self) -> None:
        self.session.close()


class HttpSessionManager:
    """Reuse one ``HttpSession`` per config key."""

    def __init__(self):
        self._sessions: dict[str, HttpSession] = {}

    async def acquire(self, config=None):
        key = json.dumps(config or {}, sort_keys=True, default=str)
        created = key not in self._sessions
        if created:
            self._sessions[key] = HttpSession(config)
        return self._sessions[key], created

    def close(self) -> None:
        for session in self._sessions.values():
            session.close()
        self._sessions.clear()


class ConnectorPool:
    """Per-type connector pool (minimal)."""

    def __init__(self, config=None, connector_pool_type: str = "default"):
        self.config = dict(config or {})
        self.connector_pool_type = connector_pool_type
        self._sessions: dict[str, HttpSession] = {}

    def get(self, key: str = "default") -> HttpSession:
        if key not in self._sessions:
            self._sessions[key] = HttpSession(self.config)
        return self._sessions[key]

    def close(self) -> None:
        for session in self._sessions.values():
            session.close()
        self._sessions.clear()


class ConnectorPoolManager:
    """One connector pool per ``connector_pool_type``."""

    def __init__(self):
        self._pools: dict[str, ConnectorPool] = {}

    def get_connector_pool(self, connector_pool_type: str = "default", *, config=None) -> ConnectorPool:
        key = str(connector_pool_type or "default")
        if key not in self._pools:
            self._pools[key] = ConnectorPool(config, key)
        return self._pools[key]


class ClientRegistry:
    """Registry of named HTTP clients."""

    def __init__(self):
        self._clients: dict[str, HttpClient] = {"http": HttpClient()}

    def register(self, name: str, client) -> None:
        self._clients[str(name)] = client

    def get_client(self, name: str = "http"):
        return self._clients.get(str(name)) or HttpClient()

    def list_clients(self) -> list[str]:
        return sorted(self._clients)


_CLIENT_REGISTRY = ClientRegistry()
_CONNECTOR_POOL_MANAGER = ConnectorPoolManager()
_HTTP_SESSION_MANAGER = HttpSessionManager()

_INVOCATION_CONTEXT = contextvars.ContextVar("openjiuwen_invocation_context", default=None)
_REDACT_MARKERS = (
    "token",
    "key",
    "secret",
    "password",
    "authorization",
    "api_key",
    "access_key",
    "cookie",
)


def get_client_registry() -> ClientRegistry:
    return _CLIENT_REGISTRY


def get_connector_pool_manager() -> ConnectorPoolManager:
    return _CONNECTOR_POOL_MANAGER


def get_http_session_manager() -> HttpSessionManager:
    return _HTTP_SESSION_MANAGER


# ---------------------------------------------------------------- logging / run context
def _scrub(value):
    if isinstance(value, dict):
        return {
            key: "***" if any(marker in str(key).lower() for marker in _REDACT_MARKERS) else _scrub(item)
            for key, item in value.items()
        }
    if isinstance(value, (list, tuple)):
        return [_scrub(item) for item in value]
    return value


def create_log_event(event_type: str, **fields) -> dict:
    return {"type": event_type, "timestamp": time.time(), "fields": _scrub(fields)}


def sanitize_event_for_logging(event) -> dict:
    return _scrub(dict(event or {}))


def validate_event(event) -> bool:
    return isinstance(event, dict) and bool(event.get("type"))


@contextlib.contextmanager
def invocation_log_scope(**fields):
    token = _INVOCATION_CONTEXT.set(fields)
    try:
        yield fields
    finally:
        _INVOCATION_CONTEXT.reset(token)


def normalize_run_context(value):
    """Normalize a mapping input into the shared runtime model."""
    if value is None or not isinstance(value, dict):
        return value
    data = dict(value)
    raw_extra = data.pop("extra", {}) or {}
    extra = dict(raw_extra) if isinstance(raw_extra, dict) else {}
    reason = data.pop("reason", None)
    session_id = data.pop("session_id", None)
    context_mode = data.pop("context_mode", None)
    extra.update(data)
    return {
        "reason": reason,
        "session_id": session_id,
        "context_mode": context_mode,
        "extra": extra,
    }


# ---------------------------------------------------------------- background tasks
async def _wait_until(awaitable, timeout):
    """Await ``awaitable``, giving up after ``timeout`` seconds.

    The ``anyio.move_on_after`` counterpart: a timeout abandons the wait
    without raising, and the cancelled-inner ``CancelledError`` is swallowed
    the same way.
    """
    if timeout is None:
        return await awaitable
    try:
        return await asyncio.wait_for(awaitable, timeout)
    except asyncio.TimeoutError:
        return None
    except asyncio.CancelledError:
        return None


class BackgroundTask:
    """Handle for one background task (`common.background_tasks.BackgroundTask`).

    The handle is bound either to an existing ``asyncio.Task``
    (:meth:`from_asyncio_task`) or to a host-side task-manager ``Task``
    (:meth:`set_manager_task`); ``wait`` / ``cancel`` / ``done`` go through
    whichever one it holds. With no backend bound yet, ``done`` is ``False``,
    ``wait`` blocks until one is bound, and ``cancel`` only waits.
    """

    def __init__(self, *, group: str):
        self._group = group
        self._manager_task = None
        self._asyncio_task = None
        self._ready = asyncio.Event()

    @classmethod
    def from_asyncio_task(cls, task: asyncio.Task, *, group: str) -> "BackgroundTask":
        """Wrap an already-created ``asyncio.Task``."""
        handle = cls(group=group)
        handle._asyncio_task = task
        handle._ready.set()
        return handle

    def set_manager_task(self, task) -> None:
        """Bind the task-manager ``Task`` that owns this work."""
        self._manager_task = task
        self._ready.set()

    @property
    def group(self) -> str:
        return self._group

    def done(self) -> bool:
        """Whether the underlying task has finished."""
        if self._manager_task is not None:
            return bool(getattr(self._manager_task, "is_terminal", False))
        if self._asyncio_task is not None:
            return self._asyncio_task.done()
        return False

    async def wait(self):
        """Wait for the underlying task and return its result."""
        await self._ready.wait()
        if self._manager_task is not None:
            return await self._manager_task.wait()
        task = self._asyncio_task
        if task is None:
            return None
        # ``asyncio.wait`` keeps the task out of this waiter's ``_fut_waiter``,
        # so cancelling the waiter cannot forward a cancel into the work
        # (Python 3.13+ forwards ``cancel()`` to ``_fut_waiter``). Only an
        # explicit ``cancel()`` stops it.
        await asyncio.wait({task})
        return task.result()

    async def cancel(self, *, reason: str = "background_task_cancelled", timeout: float = 1.0) -> None:
        """Cancel the underlying task, giving up on the wait after ``timeout``."""
        await self._ready.wait()
        if self._manager_task is not None:
            await self._manager_task.cancel(reason=reason)
            await _wait_until(self._manager_task.wait(), timeout)
            return
        task = self._asyncio_task
        if task is None:
            return
        if not task.done():
            task.cancel()
        try:
            await _wait_until(task, timeout)
        except asyncio.CancelledError:
            pass

    def __repr__(self) -> str:
        return f"BackgroundTask(group={self._group!r}, done={self.done()})"


async def create_background_task(
    coro,
    *,
    name: str,
    group: str,
    fallback_to_asyncio: bool = True,
) -> BackgroundTask:
    """Create a background task from an async context.

    The FFI layer schedules with ``asyncio``; ``fallback_to_asyncio=False``
    reproduces the Python package's error when no task-manager task group is
    active. ``name`` is accepted for signature parity (the asyncio task keeps
    its own name).
    """
    del name
    if not fallback_to_asyncio:
        raise RuntimeError("task manager root task group is not available")
    return BackgroundTask.from_asyncio_task(asyncio.create_task(coro), group=group)


def start_background_task(
    coro,
    *,
    name: str,
    group: str,
    fallback_to_asyncio: bool = True,
) -> BackgroundTask:
    """Start a background task from a synchronous lifecycle method."""
    del name
    if not fallback_to_asyncio:
        raise RuntimeError("task manager root task group is not available")
    return BackgroundTask.from_asyncio_task(asyncio.create_task(coro), group=group)


# ---------------------------------------------------------------- connector pool config
@dataclass(frozen=True)
class ConnectorPoolConfig:
    """Connection-pool configuration (`common.clients.ConnectorPoolConfig`).

    Frozen, with positive-value validation on the numeric fields and no extra
    fields - the same contract as the Python pydantic model.
    """

    limit: int = 100
    limit_per_host: int = 30
    ssl_verify: bool = True
    ssl_cert: str | None = None
    force_close: bool = False
    keepalive_timeout: float | None = 60.0
    ttl: int | None = 3600
    max_idle_time: int | None = 300
    extend_params: dict[str, Any] = field(default_factory=dict)

    def __post_init__(self):
        for name in ("limit", "limit_per_host", "ttl", "max_idle_time", "keepalive_timeout"):
            value = getattr(self, name)
            if value is not None and value <= 0:
                raise ValueError(f"{name} must be positive")

    def generate_key(self) -> str:
        """Unique md5 key for this configuration.

        Fields are visited in sorted order, ``None`` fields are skipped,
        booleans are lowercased and ``extend_params`` is sorted, so two
        configs that differ only in dict insertion order collapse to one key.
        """
        parts = []
        for item in sorted(dataclass_fields(self), key=lambda item: item.name):
            value = getattr(self, item.name)
            if value is None:
                continue
            if item.name == "extend_params":
                value_str = str(sorted(value.items())) if value else "{}"
            elif isinstance(value, bool):
                value_str = str(value).lower()
            else:
                value_str = str(value)
            parts.append(f"{item.name}:{value_str}")
        return hashlib.md5("&".join(parts).encode()).hexdigest()


# ---------------------------------------------------------------- logger protocol
@runtime_checkable
class LoggerProtocol(Protocol):
    """Structural logger contract (`common.logging.protocol.LoggerProtocol`)."""

    def debug(self, msg: str, *args, **kwargs) -> None:
        """Log a debug-level message."""

    def info(self, msg: str, *args, **kwargs) -> None:
        """Log an info-level message."""

    def warning(self, msg: str, *args, **kwargs) -> None:
        """Log a warning-level message."""

    def error(self, msg: str, *args, **kwargs) -> None:
        """Log an error-level message."""

    def critical(self, msg: str, *args, **kwargs) -> None:
        """Log a critical-level message."""

    def exception(self, msg: str, *args, **kwargs) -> None:
        """Log an exception with its stack trace."""

    def log(self, level: int, msg: str, *args, **kwargs) -> None:
        """Log at an explicit level."""

    def set_level(self, level: int) -> None:
        """Set the logger level."""

    def add_handler(self, handler) -> None:
        """Attach a log handler."""

    def logger(self):
        """Return the inner logger."""

    def remove_handler(self, handler) -> None:
        """Detach a log handler."""

    def add_filter(self, filter) -> None:
        """Attach a log filter."""

    def remove_filter(self, filter) -> None:
        """Detach a log filter."""

    def get_config(self) -> dict[str, Any]:
        """Return the logger configuration."""

    def reconfigure(self, config: dict[str, Any]) -> None:
        """Apply a new logger configuration."""
