"""`openjiuwen.core.session` bindings plus a Python-side VCS facade."""

from __future__ import annotations

import asyncio
import json
import logging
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
from ..model import KV_CACHE_AFFINITY_PARENT_SESSION_ID_ENV, KV_CACHE_AFFINITY_SESSION_ID_ENV

__all__ = [
    "BaseStreamMode",
    "Checkpointer",
    "CheckpointerConfig",
    "CheckpointerFactory",
    "CheckpointerProvider",
    "GraphStore",
    "KV_CACHE_AFFINITY_PARENT_SESSION_ID_ENV",
    "KV_CACHE_AFFINITY_SESSION_ID_ENV",
    "KVCacheIdentity",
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
    """管理 Python 会话的检查点，默认内存后端由会话和内存提供者共享。"""

    register = staticmethod(RustCheckpointerFactory.register)
    _default_checkpointer = None

    @staticmethod
    def get_checkpointer(store_type: str | None = None) -> Checkpointer:
        if store_type is None and CheckpointerFactory._default_checkpointer is not None:
            return CheckpointerFactory._default_checkpointer
        return Checkpointer(RustCheckpointerFactory.get_checkpointer(store_type))

    @staticmethod
    async def create(config, conf=None) -> Checkpointer:
        return Checkpointer(await asyncio.to_thread(RustCheckpointerFactory.create, config, conf))

    @staticmethod
    def set_default_checkpointer(checkpointer: Checkpointer | RustCheckpointer | None) -> None:
        """为新建会话设置默认后端。传入 None 恢复默认选择。"""
        native = _as_native_checkpointer(checkpointer)
        if checkpointer is None or native is not None:
            RustCheckpointerFactory.set_default_checkpointer(native)
            CheckpointerFactory._default_checkpointer = None
        else:
            CheckpointerFactory._default_checkpointer = checkpointer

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


def _as_native_checkpointer(checkpointer):
    if checkpointer is None or isinstance(checkpointer, RustCheckpointer):
        return checkpointer
    # 子类可能覆盖异步钩子，不能绕过 Python 直接取内层句柄。
    if type(checkpointer) is Checkpointer:
        return checkpointer._inner
    if all(callable(getattr(checkpointer, name, None)) for name in ("pre_agent_execute", "post_agent_execute")):
        return None
    raise TypeError("checkpointer must provide pre_agent_execute and post_agent_execute")


class _SessionConfig:
    """从当前会话配置读取环境，避免与可持久化状态混用。"""

    def __init__(self, session: RustSession):
        self._session = session

    def get_env(self, key: str, default=None):
        return self._session.get_env(key, default)

    def get_envs(self) -> dict:
        return self._session.get_envs()


@dataclass(frozen=True, slots=True)
class KVCacheIdentity:
    """模型服务使用的缓存标识及其父级。"""

    cache_id: str
    parent_cache_id: str


def _normalize_id(value) -> str | None:
    return (value.strip() or None) if isinstance(value, str) else None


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
        stream_writer_manager=None,
        close_stream_on_post_run: bool = True,
        source_metadata: dict | None = None,
        parent_session_id: str | None = None,
        kv_cache_runtime=None,
        checkpointer: Checkpointer | RustCheckpointer | None = None,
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
        self._card = card
        self._source_metadata = dict(source_metadata or {})
        self._stream_writer_manager = stream_writer_manager
        self._close_stream_on_post_run = close_stream_on_post_run
        self._stream_closed = False
        self._stream_active = False
        self._kv_cache_runtime = kv_cache_runtime
        self._team_cache_scope: tuple[str, str] | None = None
        self._parent_session_id = _normalize_id(parent_session_id)
        if self._parent_session_id:
            envs.setdefault(KV_CACHE_AFFINITY_PARENT_SESSION_ID_ENV, self._parent_session_id)
        self._checkpointer_injected = checkpointer is not None
        if checkpointer is None:
            checkpointer = CheckpointerFactory._default_checkpointer
        if isinstance(checkpointer, RustCheckpointer):
            checkpointer = Checkpointer(checkpointer)
        native = _as_native_checkpointer(checkpointer)
        self._custom_checkpoint = checkpointer is not None and native is None
        self._pre_run_done = self._post_run_done = False
        if self._custom_checkpoint:
            # Python 后端独占持久化。Core 的轮次内存不能读写进程默认检查点。
            native = RustCheckpointer()
        self._checkpointer = checkpointer
        self._inner = RustSession(
            session_id=session_id,
            envs=envs,
            agent_id=resolved_agent_id,
            checkpointer=native,
            close_stream_on_post_run=(
                close_stream_on_post_run and stream_writer_manager is None and not self._custom_checkpoint
            ),
            source_metadata=self._source_metadata,
        )

    @classmethod
    def _for_custom_checkpointer(cls, inputs, card) -> Session | None:
        """只有具名自动会话需要在绑定层执行默认 Python 后端的异步钩子。"""
        backend = CheckpointerFactory._default_checkpointer
        if backend is None or not isinstance(inputs, dict):
            return None
        session_id = inputs.get("conversation_id")
        if not isinstance(session_id, str) or not session_id.strip():
            return None
        # 显式绑定同一个后端，避免执行期间更换默认值把恢复和提交分到不同存储。
        parent = inputs.get("parent_session_id")
        return cls(
            session_id, card=card, agent_id=card.id, checkpointer=backend,
            parent_session_id=parent if isinstance(parent, str) else None,
        )

    def checkpointer(self) -> Checkpointer:
        """返回本会话实际持有的检查点后端，包括独立的匿名会话后端。"""
        if self._checkpointer is None:
            self._checkpointer = Checkpointer(self._inner.checkpointer())
        return self._checkpointer

    def checkpoint_agent_id(self) -> str:
        """返回与 Core 存储键一致的所有者标识。"""
        return self.get_agent_id() or self.get_session_id()

    async def pre_run(self, inputs=None, **kwargs) -> Session:
        if self._custom_checkpoint and self._pre_run_done:
            return self
        # 原生入口也接受已编码的 JSON 文本，Python 字符串应保留原始内容。
        await self._inner.pre_run_async(json.dumps(inputs) if isinstance(inputs, str) else inputs)
        if self._custom_checkpoint:
            cp = self.checkpointer() if self._checkpointer_injected else CheckpointerFactory.get_checkpointer()
            await cp.pre_agent_execute(self._inner, inputs)
            self._pre_run_done = True
        return self

    async def post_run(self) -> Session:
        if self._custom_checkpoint and self._post_run_done:
            return self
        close_in_python = self._stream_writer_manager is not None or self._custom_checkpoint
        if close_in_python and self._close_stream_on_post_run and not self._stream_closed:
            await self.close_stream()
        if self._custom_checkpoint:
            await self.commit()
            self._post_run_done = True
        await self._inner.post_run_async()
        return self

    async def commit(self) -> None:
        """提交当前检查点，保持流可写。"""
        if self._custom_checkpoint:
            await self.checkpointer().post_agent_execute(self._inner)
            return
        await self._inner.commit_async()

    async def commit_interrupt(self) -> None:
        """保存中断检查点，保留流供后续交互。"""
        await self.checkpointer().interrupt_agent_execute(self._inner)

    def _step_checkpointer(self):
        cp = self.checkpointer()
        seen = {id(cp)}
        while "delegate" in dir(cp):
            delegate = cp.delegate
            if delegate is None or id(delegate) in seen:
                break
            seen.add(id(delegate))
            cp = delegate
        return cp

    async def save_agent_step(self, iteration: int, query: str = "", final: bool = False) -> None:
        save = getattr(self._step_checkpointer(), "save_agent_step", None)
        if save is not None:
            await save(self._inner, iteration, query=query, final=final)

    def begin_agent_steps(self):
        begin = getattr(self._step_checkpointer(), "begin_agent_steps", None)
        return begin(self._inner) if begin is not None else None

    def peek_agent_step_resume(self):
        peek = getattr(self._step_checkpointer(), "peek_agent_step_resume", None)
        return peek(self._inner) if peek is not None else None

    async def end_agent_steps(self, interrupted: bool) -> None:
        end = getattr(self._step_checkpointer(), "end_agent_steps", None)
        if end is not None:
            await end(self._inner, interrupted)

    def settle_agent_steps(self) -> None:
        settle = getattr(self._step_checkpointer(), "settle_agent_steps", None)
        if settle is not None:
            settle(self._inner)

    async def close_stream(self) -> None:
        """写入流结束标记，不提交会话。"""
        if self._stream_writer_manager is not None:
            await self._stream_writer_manager.stream_emitter().close()
        else:
            await self._inner.close_stream_async()
        self._stream_closed = True

    async def write_stream(self, data: dict | OutputSchema) -> None:
        if self._stream_writer_manager is not None:
            if {"type", "index", "payload"} <= data.keys():
                payload = data["payload"]
                if self._source_metadata:
                    payload = dict(payload) if isinstance(payload, dict) else {"value": payload}
                    payload.update(self._source_metadata)
                frame = OutputSchema(data["type"], data["index"], payload)
            else:
                frame = OutputSchema("message", 0, {**data, **self._source_metadata})
            await self._stream_writer_manager.get_writer(StreamMode.OUTPUT).write(frame)
            return
        await self._inner.write_stream_async(data)

    async def write_custom_stream(self, data: dict) -> None:
        if self._stream_writer_manager is not None:
            await self._stream_writer_manager.get_writer(StreamMode.CUSTOM).write({**data, **self._source_metadata})
            return
        await self._inner.write_custom_stream_async(data)

    def write_stream_sync(self, data: dict | OutputSchema) -> None:
        self._inner.write_stream(data)

    def write_custom_stream_sync(self, data: dict) -> None:
        self._inner.write_custom_stream(data)

    def _managed_stream(self, inputs, stream):
        if self._stream_writer_manager is None and not self._custom_checkpoint:
            return stream
        return self._stream_with_hooks(inputs, stream)

    async def _stream_with_hooks(self, inputs, stream):
        """将进程内 Python 钩子接入托管流，未完成的轮次不提交。"""
        if self._stream_active:
            await stream.aclose()
            raise RuntimeError("session stream already has an active consumer")
        self._stream_active = True
        self._stream_closed = False
        completed = False
        try:
            if self._custom_checkpoint:
                await self.pre_run(inputs)
            async for chunk in stream:
                if self._stream_writer_manager is not None:
                    await self._stream_writer_manager.get_writer(StreamMode.OUTPUT).write(OutputSchema(**chunk))
                yield chunk
            if self._custom_checkpoint:
                await self.commit()
            completed = True
        finally:
            try:
                await self._close_managed_stream(stream)
            except BaseException:
                # 失败或取消时保留调用者要处理的原始异常。
                if completed:
                    raise
            finally:
                self._stream_active = False
                self._pre_run_done = self._post_run_done = False

    async def _close_managed_stream(self, stream):
        try:
            await stream.aclose()
        finally:
            if self._stream_writer_manager is not None and self._close_stream_on_post_run and not self._stream_closed:
                await self.close_stream()

    async def stream_iterator(self) -> AsyncIterator[OutputSchema]:
        """独占消费会话流，直到结束标记、取消或显式关闭迭代器。"""
        if self._stream_writer_manager is not None:
            async for frame in self._stream_writer_manager.stream_output():
                yield frame
            return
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

    def get_agent_name(self) -> str | None:
        return self._card.get("name") if isinstance(self._card, dict) else getattr(self._card, "name", None)

    def get_agent_description(self) -> str | None:
        if isinstance(self._card, dict):
            return self._card.get("description")
        return getattr(self._card, "description", None)

    def get_source_metadata(self) -> dict:
        return dict(self._source_metadata)

    def config(self) -> _SessionConfig:
        return _SessionConfig(self._inner)

    def get_envs(self) -> dict:
        return self._inner.get_envs()

    def get_parent_session_id(self) -> str | None:
        return self._parent_session_id

    def bind_parent_session_id(self, parent_session_id: str) -> None:
        """建立父会话归属。重复绑定同一父会话有效，重新归属会报错。"""
        parent = _normalize_id(parent_session_id)
        if not parent or self._parent_session_id == parent:
            return
        if self._parent_session_id:
            raise ValueError(f"Session parent is already bound to {self._parent_session_id!r}")
        self._parent_session_id = parent
        if not self.get_env(KV_CACHE_AFFINITY_PARENT_SESSION_ID_ENV):
            self._inner._bind_parent(parent)

    def set_team_cache_scope(self, *, team_id: str, agent_id: str) -> None:
        if team_id and agent_id:
            self._team_cache_scope = (team_id, agent_id)

    def get_cache_identity(self) -> KVCacheIdentity:
        """区分同一团队会话中的成员缓存，并允许显式绑定父会话。"""
        sid = self.get_session_id()
        team_id, agent_id = self._team_cache_scope or (
            self._source_metadata.get("source_team_id"),
            self._source_metadata.get("source_agent_id"),
        )
        if team_id and agent_id:
            parent = self._parent_session_id if self._team_cache_scope else None
            return KVCacheIdentity(f"team:{sid}:team:{team_id}:member:{agent_id}", parent or sid)
        cache = _normalize_id(self.get_env(KV_CACHE_AFFINITY_SESSION_ID_ENV)) or sid
        parent = _normalize_id(self.get_env(KV_CACHE_AFFINITY_PARENT_SESSION_ID_ENV))
        return KVCacheIdentity(cache, parent or self._parent_session_id or cache)

    def get_kv_cache_runtime(self):
        return self._kv_cache_runtime

    async def _run_kvc(self, operation: str) -> bool:
        runtime = self._kv_cache_runtime
        if runtime is None:
            return False
        if operation == "release":
            # 先交还所有权，避免取消、并发调用或异常触发二次释放。
            self._kv_cache_runtime = None
        try:
            return bool(await getattr(runtime, operation)(self.get_cache_identity()))
        except Exception as exc:
            logging.getLogger(__name__).warning("KVC %s failed: %s", operation, exc)
            return False

    async def prepare_kvc(self) -> bool:
        return await self._run_kvc("prepare")

    async def suspend_kvc(self) -> bool:
        return await self._run_kvc("suspend")

    async def release_kvc(self) -> bool:
        return await self._run_kvc("release")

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
    stream_writer_manager=None,
    close_stream_on_post_run: bool = True,
    source_metadata: dict | None = None,
    parent_session_id: str | None = None,
    kv_cache_runtime=None,
    checkpointer: Checkpointer | RustCheckpointer | None = None,
    **kwargs,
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
    return Session(
        session_id=session_id,
        agent_id=agent_id,
        envs=envs,
        card=card,
        stream_writer_manager=stream_writer_manager,
        close_stream_on_post_run=close_stream_on_post_run,
        source_metadata=source_metadata,
        parent_session_id=parent_session_id,
        kv_cache_runtime=kv_cache_runtime,
        checkpointer=checkpointer,
    )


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
