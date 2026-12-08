"""`openjiuwen.core.common` bindings and Python-side helpers."""

from __future__ import annotations

import contextlib
import contextvars
import json
import time
import urllib.request

from .._rust import (
    build_error,
    create_task,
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
    "ConnectorPool",
    "ConnectorPoolManager",
    "HttpClient",
    "HttpSession",
    "HttpSessionManager",
    "build_error",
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
    "validate_event",
]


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
