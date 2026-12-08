"""`openjiuwen.core.sys_operation` bindings and Python-side helpers."""

from __future__ import annotations

from .._rust import generate_isolation_key_template

__all__ = [
    "build_adx_shared_scope_key",
    "generate_isolation_key_template",
    "kill_shell_processes_for_session",
    "register_shell_process",
]

_SHELL_PROCESSES: dict[str, list] = {}


def register_shell_process(session_id: str, process) -> None:
    """Track a shell process so it can be killed with its session."""
    _SHELL_PROCESSES.setdefault(str(session_id), []).append(process)


def kill_shell_processes_for_session(session_id: str) -> int:
    """Kill all tracked shell processes for ``session_id``."""
    processes = _SHELL_PROCESSES.pop(str(session_id), [])
    killed = 0
    for process in processes:
        for method in ("terminate", "kill"):
            action = getattr(process, method, None)
            if callable(action):
                try:
                    action()
                except Exception:
                    continue
                killed += 1
                break
    return killed


def build_adx_shared_scope_key(base_url: str, isolation_key: str | None = None) -> str:
    """Build an unambiguous shared-cache key for a base_url + isolation key.

    The length prefix on ``base`` keeps a ``|`` inside either component from
    making two different scopes produce the same key.
    """
    base = str(base_url).rstrip("/")
    if not (isinstance(isolation_key, str) and isolation_key):
        return base
    return f"{len(base)}:{base}|{isolation_key}"
