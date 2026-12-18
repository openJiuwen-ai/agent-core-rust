"""`openjiuwen.core.session` bindings plus a Python-side VCS facade."""

from __future__ import annotations

import asyncio
import json
import time
import warnings
from collections.abc import AsyncIterator
from contextlib import contextmanager
from dataclasses import dataclass, field
from enum import Enum
from typing import Any

from .._rust import (
    Checkpointer as RustCheckpointer,
    CheckpointerConfig,
    CheckpointerFactory as RustCheckpointerFactory,
    CheckpointerProvider,
    GraphStore,
    PersistenceCheckpointer,
    Session as RustSession,
    Storage,
    build_key,
    build_key_with_namespace,
    clear_current_session,
    create_agent_team_session,
    create_workflow_session,
    get_current_session,
    with_session as _bind_session,
)
from ..model import KV_CACHE_AFFINITY_PARENT_SESSION_ID_ENV

__all__ = [
    "BaseStreamMode",
    "Checkpointer",
    "CheckpointerConfig",
    "CheckpointerFactory",
    "CheckpointerProvider",
    "GraphStore",
    "KV_CACHE_AFFINITY_PARENT_SESSION_ID_ENV",
    "OutputSchema",
    "PersistenceCheckpointer",
    "RustCheckpointer",
    "RustCheckpointerFactory",
    "RustSession",
    "Session",
    "Storage",
    "StreamMode",
    "VersioningConfig",
    "VersioningManager",
    "build_backend",
    "build_key",
    "build_key_with_namespace",
    "clear_current_session",
    "create_agent_session",
    "create_agent_team_session",
    "create_workflow_session",
    "for_session",
    "get_current_session",
    "with_session",
    "with_session_for_class",
]


class StreamMode(str, Enum):
    """可订阅的标准输出、跟踪和自定义流。"""

    OUTPUT = "output"
    TRACE = "trace"
    CUSTOM = "custom"

    @property
    def mode(self) -> str:
        return self.value


BaseStreamMode = StreamMode


class OutputSchema(dict):
    """流事件。属性和字典键共享同一份数据，便于旧调用方继续按键访问。"""

    def __init__(self, type: str, index: int, payload: Any) -> None:
        super().__init__(type=type, index=index, payload=payload)

    @property
    def type(self) -> str:
        return self["type"]

    @type.setter
    def type(self, value: str) -> None:
        self["type"] = value

    @property
    def index(self) -> int:
        return self["index"]

    @index.setter
    def index(self, value: int) -> None:
        self["index"] = value

    @property
    def payload(self) -> Any:
        return self["payload"]

    @payload.setter
    def payload(self, value: Any) -> None:
        self["payload"] = value

    def model_dump(self) -> dict:
        return dict(self)


class Checkpointer:
    """异步检查点门面。同步调用方可通过 `RustCheckpointer` 使用原生接口。"""

    def __init__(self, _inner: RustCheckpointer | None = None) -> None:
        self._inner = _inner if _inner is not None else RustCheckpointer()

    get_thread_id = staticmethod(RustCheckpointer.get_thread_id)

    async def session_exists(self, session_id: str) -> bool:
        return await self._inner.session_exists_async(session_id)

    async def release(self, session_id: str) -> None:
        await self._inner.release_async(session_id)

    # Core 的生命周期钩子为同步存储操作，持久化后端可能执行阻塞 I/O。
    async def pre_agent_execute(self, session, inputs=None):
        return await asyncio.to_thread(self._inner.pre_agent_execute, session, inputs)

    async def interrupt_agent_execute(self, session) -> None:
        await asyncio.to_thread(self._inner.interrupt_agent_execute, session)

    async def post_agent_execute(self, session) -> None:
        await asyncio.to_thread(self._inner.post_agent_execute, session)

    async def pre_agent_team_execute(self, session, inputs=None):
        return await asyncio.to_thread(self._inner.pre_agent_team_execute, session, inputs)

    async def post_agent_team_execute(self, session) -> None:
        await asyncio.to_thread(self._inner.post_agent_team_execute, session)

    async def pre_workflow_execute(self, session, inputs=None):
        return await asyncio.to_thread(self._inner.pre_workflow_execute, session, inputs)

    async def post_workflow_execute(self, session, result=None, exception=None) -> None:
        await asyncio.to_thread(self._inner.post_workflow_execute, session, result, exception)

    def graph_store(self):
        return self._inner.graph_store()


class CheckpointerFactory:
    """复用 Core 的检查点注册表。默认检查点与新建会话共享同一个后端。"""

    register = staticmethod(RustCheckpointerFactory.register)

    @staticmethod
    def get_checkpointer(store_type: str | None = None) -> Checkpointer:
        return Checkpointer(RustCheckpointerFactory.get_checkpointer(store_type))

    @staticmethod
    async def create(config, conf=None) -> Checkpointer:
        return Checkpointer(await asyncio.to_thread(RustCheckpointerFactory.create, config, conf))

    @staticmethod
    def set_default_checkpointer(checkpointer: Checkpointer | RustCheckpointer) -> None:
        native = checkpointer._inner if isinstance(checkpointer, Checkpointer) else checkpointer
        RustCheckpointerFactory.set_default_checkpointer(native)

    @staticmethod
    def set_checkpointer(store_type: str, checkpointer: Checkpointer | RustCheckpointer) -> None:
        native = checkpointer._inner if isinstance(checkpointer, Checkpointer) else checkpointer
        RustCheckpointerFactory.set_checkpointer(store_type, native)


def _agent_id_from_card(card) -> str | None:
    if card is None:
        return None
    if isinstance(card, dict):
        val = card.get("id") or card.get("name")
        return str(val) if val else None
    val = getattr(card, "id", None) or getattr(card, "name", None)
    return str(val) if val else None


class _SessionConfig:
    """从当前会话配置读取环境，避免与可持久化状态混用。"""

    def __init__(self, session: RustSession):
        self._session = session

    def get_env(self, key: str, default=None):
        return self._session.get_env(key, default)

    def get_envs(self) -> dict:
        return self._session.get_envs()


class Session:
    """对齐 `openjiuwen.core.session.agent.Session` 的异步会话包装类。

    - 提供原生协程 `await session.pre_run(inputs=None)` 与 `await session.post_run()`
      （跨事件循环可重复调用）；
    - 保留 `pre_run_sync` / `post_run_sync` 供同步调用方使用；
    - 输出流支持异步读写，同步写入使用 `write_stream_sync` / `write_custom_stream_sync`。
    """

    def __init__(
        self,
        session_id: str | None = None,
        envs: dict | str | None = None,
        card=None,
        *,
        agent_id: str | None = None,
        parent_session_id: str | None = None,
    ) -> None:
        # 旧原生构造器也接受 JSON 文本。短期兼容包装类曾接受的第二位置 agent_id。
        if isinstance(envs, str):
            if envs.lstrip().startswith("{"):
                envs = json.loads(envs)
            elif agent_id is None:
                agent_id, envs = envs, None
            else:
                raise TypeError("agent_id was supplied twice")
        if isinstance(card, str):
            card = json.loads(card)
        resolved_agent_id = agent_id if agent_id is not None else _agent_id_from_card(card)
        envs = dict(envs or {})
        if isinstance(parent_session_id, str) and parent_session_id.strip():
            envs[KV_CACHE_AFFINITY_PARENT_SESSION_ID_ENV] = parent_session_id.strip()
        self._inner = RustSession(session_id=session_id, envs=envs, agent_id=resolved_agent_id)

    async def pre_run(self, inputs=None) -> Session:
        await self._inner.pre_run_async(inputs)
        return self

    async def post_run(self) -> Session:
        await self._inner.post_run_async()
        return self

    async def commit(self) -> None:
        """提交当前检查点，保持流可写。"""
        await self._inner.commit_async()

    async def close_stream(self) -> None:
        """写入流结束标记，不提交会话。"""
        await self._inner.close_stream_async()

    async def write_stream(self, data: dict | OutputSchema) -> None:
        await self._inner.write_stream_async(data)

    async def write_custom_stream(self, data: dict) -> None:
        await self._inner.write_custom_stream_async(data)

    def write_stream_sync(self, data: dict | OutputSchema) -> None:
        self._inner.write_stream(data)

    def write_custom_stream_sync(self, data: dict) -> None:
        self._inner.write_custom_stream(data)

    async def stream_iterator(self) -> AsyncIterator[OutputSchema]:
        """独占消费会话流，直到结束标记、取消或显式关闭迭代器。"""
        reader = self._inner._stream_reader()
        try:
            while (frame := await reader.read()) is not None:
                yield OutputSchema(**frame)
        finally:
            reader.close()

    def pre_run_sync(self, inputs=None) -> None:
        self._inner.pre_run(inputs)

    def post_run_sync(self) -> None:
        self._inner.post_run()

    def get_session_id(self) -> str:
        return self._inner.get_session_id()

    def get_agent_id(self) -> str | None:
        return self._inner.agent_id

    def config(self) -> _SessionConfig:
        return _SessionConfig(self._inner)

    def get_envs(self) -> dict:
        return self._inner.get_envs()

    def get_parent_session_id(self) -> str | None:
        return self.get_env(KV_CACHE_AFFINITY_PARENT_SESSION_ID_ENV)

    def __getattr__(self, name: str):
        return getattr(self._inner, name)

    def __repr__(self) -> str:
        return f"Session(id={self.get_session_id()!r})"


def create_agent_session(
    session_id: str | None = None,
    envs: dict | str | None = None,
    card=None,
    *,
    agent_id: str | None = None,
    parent_session_id: str | None = None,
) -> Session:
    """创建 Session。旧调用方可用 `get_session_id()` 获取原有的字符串结果。"""
    if isinstance(envs, str):
        if agent_id is not None:
            raise TypeError("agent_id was supplied twice")
        warnings.warn(
            "Pass agent_id= by keyword. create_agent_session returns Session, "
            "use .get_session_id() for the ID or _rust.create_agent_session for the legacy API.",
            DeprecationWarning,
            stacklevel=2,
        )
        agent_id, envs = envs, None
    return Session(session_id=session_id, agent_id=agent_id, envs=envs, card=card, parent_session_id=parent_session_id)


@contextmanager
def with_session(session_id: str):
    """Bind ``session_id`` to the current thread for the duration of the block."""
    _bind_session(session_id)
    try:
        yield session_id
    finally:
        clear_current_session()


def with_session_for_class(session_id: str):
    """Class decorator binding ``session_id`` while ``__init__`` runs."""

    def decorate(cls):
        original = cls.__init__

        def init(self, *args, **kwargs):
            _bind_session(session_id)
            try:
                original(self, *args, **kwargs)
            finally:
                clear_current_session()

        cls.__init__ = init
        return cls

    return decorate


# ---------------------------------------------------------------- VCS facade
@dataclass(frozen=True)
class VersioningConfig:
    """User-facing vcs configuration (simplified in-memory backend)."""

    backend: str = "jsonl"
    root: str | None = None
    fsync_policy: str = "each"
    snapshot_every: int = 0


@dataclass
class _MemoryBackend:
    """Process-local stand-in for the jsonl/kv backends."""

    session_id: str
    entries: list[dict] = field(default_factory=list)

    def append(self, entry: dict) -> int:
        self.entries.append(dict(entry))
        return len(self.entries)

    def read_all(self) -> list[dict]:
        return [dict(entry) for entry in self.entries]

    def clear(self) -> None:
        self.entries.clear()


class VersioningManager:
    """Minimal versioning manager bound to one session and backend."""

    def __init__(self, session, backend: _MemoryBackend):
        self.session = session
        self.backend = backend

    def _session_id(self) -> str:
        getter = getattr(self.session, "get_session_id", None)
        if callable(getter):
            return str(getter())
        return str(self.session)

    def snapshot(self, label: str = "") -> int:
        return self.backend.append(
            {
                "session_id": self._session_id(),
                "label": label,
                "timestamp": time.time(),
            }
        )

    def history(self) -> list[dict]:
        return self.backend.read_all()

    async def fork(self) -> str:
        """Create a fresh session seeded from the current history point."""
        return create_agent_session().get_session_id()


def build_backend(session_id: str, config: VersioningConfig | None = None, *, kv_store=None):
    """Construct a backend for ``session_id`` (in-memory in this version)."""
    del config, kv_store
    return _MemoryBackend(session_id=str(session_id))


def for_session(
    session,
    context_engine=None,
    *,
    backend_factory=None,
    config: VersioningConfig | None = None,
    kv_store=None,
) -> VersioningManager:
    """Build a VersioningManager bound to ``session``'s state + context."""
    session_id = session.get_session_id() if hasattr(session, "get_session_id") else str(session)
    backend = (
        backend_factory(session_id)
        if callable(backend_factory)
        else build_backend(session_id, config, kv_store=kv_store)
    )
    del context_engine
    return VersioningManager(session, backend)
