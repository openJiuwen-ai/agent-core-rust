"""`openjiuwen.core.context_engine` bindings and Python-side helpers.

The cancellation registry and the reinjection builders mirror the Python core
semantics; they live in the FFI Python layer so no core changes are required.
"""

from __future__ import annotations

import json
import threading
import time
from pathlib import Path

from .._rust import (
    ContextEngine,
    ContextProcessor,
    ContextWindow,
    ModelContext,
    request_usage_from_metadata,
)

__all__ = [
    "build_file_reinjected_content",
    "build_plan_mode_reinjected_content",
    "build_plan_reinjected_content",
    "build_single_reinjected_state_message",
    "build_skill_reinjected_content",
    "build_task_status_reinjected_content",
    "build_todo_reinjected_content",
    "build_tool_result_hint_reinjected_content",
    "clear_cancellation_cause",
    "ContextEngine",
    "ContextProcessor",
    "ContextWindow",
    "mark_cancellation_cause",
    "ModelContext",
    "request_usage_from_metadata",
    "resolve_cancellation_cause",
]


# ---------------------------------------------------------------- cancellation
DEFAULT_TTL_SECONDS = 30.0
_CAUSES: dict[str, tuple[str, float]] = {}
_CAUSE_LOCK = threading.Lock()


def _normalize_session_id(session_id) -> str:
    return str(session_id or "").strip()


def _coerce_cause(cause) -> str | None:
    value = str(cause or "").strip().lower()
    return value if value in {"pause", "cancel"} else None


def mark_cancellation_cause(session_id, cause, *, ttl_seconds: float = DEFAULT_TTL_SECONDS) -> bool:
    sid = _normalize_session_id(session_id)
    normalized = _coerce_cause(cause)
    if not sid or normalized is None:
        return False
    expires_at = time.monotonic() + max(float(ttl_seconds), 0.0)
    with _CAUSE_LOCK:
        _CAUSES[sid] = (normalized, expires_at)
    return True


def clear_cancellation_cause(session_id) -> None:
    sid = _normalize_session_id(session_id)
    if not sid:
        return
    with _CAUSE_LOCK:
        _CAUSES.pop(sid, None)


def resolve_cancellation_cause(session_id) -> str | None:
    sid = _normalize_session_id(session_id)
    if not sid:
        return None
    now = time.monotonic()
    with _CAUSE_LOCK:
        for key, (_, expires_at) in list(_CAUSES.items()):
            if expires_at <= now:
                _CAUSES.pop(key, None)
        entry = _CAUSES.get(sid)
        if entry is not None:
            return entry[0]
        best_key: str | None = None
        best_value: str | None = None
        for key, (value, expires_at) in _CAUSES.items():
            if expires_at <= now:
                continue
            if not (sid.startswith(f"{key}:") or sid.startswith(f"{key}_sub_")):
                continue
            if best_key is None or len(key) > len(best_key):
                best_key, best_value = key, value
        return best_value


# ---------------------------------------------------------------- reinjection
def _get(ctx, name, default=None):
    if isinstance(ctx, dict):
        return ctx.get(name, default)
    return getattr(ctx, name, default)


def _truncate(ctx, text: str) -> str:
    truncate = _get(ctx, "truncate")
    return truncate(text) if callable(truncate) else text


def _state(ctx) -> dict:
    state = _get(ctx, "session_state", {}) or {}
    return state if isinstance(state, dict) else {}


def _messages(ctx) -> list:
    messages = _get(ctx, "source_messages", []) or []
    return list(messages)


def _message_field(message, name, default=None):
    if isinstance(message, dict):
        return message.get(name, default)
    return getattr(message, name, default)


def build_plan_reinjected_content(ctx) -> str:
    plan_mode = _state(ctx).get("plan_mode")
    slug = plan_mode.get("plan_slug") if isinstance(plan_mode, dict) else None
    if not slug:
        return ""
    workspace = _get(ctx, "workspace_root")
    slug_path = Path(str(slug))
    if (
        not workspace
        or slug_path.is_absolute()
        or len(slug_path.parts) != 1
        or slug_path.name in (".", "..")
    ):
        return ""
    candidates = [Path(workspace) / ".plans" / f"{slug_path.name}.md"]
    for path in candidates:
        if path.exists():
            return _truncate(ctx, f"Current plan file: {path}\n\n{path.read_text(encoding='utf-8')}")
    return ""


def build_plan_mode_reinjected_content(ctx) -> str:
    plan_mode = _state(ctx).get("plan_mode")
    if not plan_mode:
        return ""
    return _truncate(ctx, "[PLAN_MODE]\n" + json.dumps(plan_mode, ensure_ascii=False))


def build_todo_reinjected_content(ctx) -> str:
    todos = _state(ctx).get("todos") or []
    if not todos:
        return ""
    lines = ["[TODO]"]
    for todo in todos:
        if isinstance(todo, dict):
            lines.append(f"- [{todo.get('status', 'pending')}] {todo.get('content', '')}")
        else:
            lines.append(f"- {todo}")
    return _truncate(ctx, "\n".join(lines))


def build_task_status_reinjected_content(ctx) -> str:
    state = _state(ctx)
    lines: list[str] = []
    team_status = state.get("team_task_status")
    if isinstance(team_status, dict):
        for member, status in team_status.items():
            lines.append(f"- {member}: {status}")
    for task in state.get("background_tasks") or []:
        if not isinstance(task, dict):
            continue
        description = task.get("description") or "background task"
        task_id = task.get("task_id") or "unknown"
        status = task.get("status") or "unknown"
        lines.append(f'- Background agent "{description}" ({task_id}) is {status}.')
    return _truncate(ctx, "\n".join(lines))


def build_file_reinjected_content(ctx) -> str:
    """Render recent ``read_file`` results (simplified: tool messages by name)."""
    parts: list[str] = []
    for message in _messages(ctx):
        if str(_message_field(message, "role", "")).lower() != "tool":
            continue
        name = _message_field(message, "name", "") or _message_field(message, "tool_name", "")
        if name != "read_file":
            continue
        content = _message_field(message, "content", "")
        parts.append(str(content))
    return _truncate(ctx, "\n\n".join(parts))


def build_skill_reinjected_content(ctx) -> list[dict]:
    """Render recent skill snapshots (simplified: skill tool messages)."""
    marker = _get(ctx, "state_marker", "[STATE]")
    snapshots: list[str] = []
    for message in _messages(ctx):
        name = _message_field(message, "name", "") or _message_field(message, "tool_name", "")
        if name not in {"skill", "load_skill", "use_skill"}:
            continue
        snapshots.append(str(_message_field(message, "content", "")))
    if not snapshots:
        return []
    return [{"role": "user", "content": f"{marker}\n[SKILLS]\n{_truncate(ctx, chr(10).join(snapshots))}"}]


def build_tool_result_hint_reinjected_content(ctx) -> str:
    hint = _state(ctx).get("tool_result_hint") or ""
    return _truncate(ctx, str(hint))


_BUILDERS = {
    "plan": ("PLAN", build_plan_reinjected_content),
    "plan_mode": ("PLAN_MODE", build_plan_mode_reinjected_content),
    "read_file": ("READ_FILE", build_file_reinjected_content),
    "skills": ("SKILLS", None),
    "task_status": ("TASK_STATUS", build_task_status_reinjected_content),
    "todo": ("TODO", build_todo_reinjected_content),
    "tool_result_hint": ("TOOL_RESULT_HINT", build_tool_result_hint_reinjected_content),
}


def build_single_reinjected_state_message(ctx, builder_names: list[str] | None = None):
    """Combine the selected builders into one user message (simplified)."""
    names = builder_names or list(_BUILDERS)
    sections: list[str] = []
    for name in names:
        entry = _BUILDERS.get(name)
        if not entry:
            continue
        label, builder = entry
        if name == "skills":
            messages = build_skill_reinjected_content(ctx)
            sections.extend(item["content"] for item in messages)
        elif builder is not None:
            content = builder(ctx)
            if content:
                sections.append(f"[{label}]\n{content}" if not content.startswith(f"[{label}]") else content)
    if not sections:
        return None
    return {"role": "user", "content": "\n\n".join(sections)}
