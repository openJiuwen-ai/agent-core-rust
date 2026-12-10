"""`openjiuwen.core.session` bindings plus a Python-side VCS facade."""

from __future__ import annotations

import time
from contextlib import contextmanager
from dataclasses import dataclass, field

from .._rust import (
    Checkpointer,
    CheckpointerConfig,
    CheckpointerFactory,
    CheckpointerProvider,
    GraphStore,
    PersistenceCheckpointer,
    Session,
    Storage,
    build_key,
    build_key_with_namespace,
    clear_current_session,
    create_agent_session,
    create_agent_team_session,
    create_workflow_session,
    get_current_session,
    with_session as _bind_session,
)

__all__ = [
    "Checkpointer",
    "CheckpointerConfig",
    "CheckpointerFactory",
    "CheckpointerProvider",
    "GraphStore",
    "PersistenceCheckpointer",
    "Session",
    "Storage",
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
        return create_agent_session(None, None)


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
