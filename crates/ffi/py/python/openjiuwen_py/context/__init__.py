"""`openjiuwen.core.context_engine` bindings and Python-side helpers.

The cancellation registry and the reinjection builders mirror the Python core
semantics; they live in the FFI Python layer so no core changes are required.
"""

from __future__ import annotations

import json
import threading
import time
from pathlib import Path

import asyncio

from .._rust import ContextEngine as RustContextEngine
from .._rust import (
    ContextProcessor,
    ContextWindow,
    request_usage_from_metadata,
)
from .._rust import ModelContext as RustModelContext
from ..model.types import AssistantMessage, SystemMessage, ToolMessage, UserMessage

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
    "RustContextEngine",
    "RustModelContext",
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


# ---------------------------------------------------------------- model context

_MESSAGE_CLASSES = {
    "user": UserMessage,
    "assistant": AssistantMessage,
    "tool": ToolMessage,
    "system": SystemMessage,
}


def _to_messages(raw):
    """core wire dict 列表 → 消息对象（未知 role 保留 dict）。"""
    messages = []
    for item in raw or []:
        if isinstance(item, dict):
            cls = _MESSAGE_CLASSES.get(str(item.get("role") or ""))
            messages.append(cls.from_wire(item) if cls is not None else item)
        else:
            messages.append(item)
    return messages


def _messages_arg(messages):
    """单条消息或列表 → 列表（Rust 侧同样兼容单条）。"""
    if messages is None:
        return []
    if isinstance(messages, (list, tuple)):
        return list(messages)
    return [messages]


class ModelContext:
    """core `ModelContext` 的 Python 门面。

    - 异步优先：`await context.add_messages(message)`（单条或列表），写入在
      Tokio 上执行，不阻塞事件循环；
    - 同步入口保留为 `*_sync`；
    - `get_messages()` 返回消息对象（而非 wire dict）。
    """

    def __init__(self, inner) -> None:
        self._inner = inner

    @property
    def session_id(self) -> str:
        return self._inner.session_id

    @property
    def context_id(self) -> str:
        return self._inner.context_id

    def __len__(self) -> int:
        return len(self._inner)

    # ---- messages

    async def add_messages(self, messages):
        added = await self._inner.add_messages_async(_messages_arg(messages))
        return _to_messages(added)

    def add_messages_sync(self, messages):
        return _to_messages(self._inner.add_messages(_messages_arg(messages)))

    async def get_messages(self, size=None, with_history: bool = True):
        raw = await asyncio.to_thread(self._inner.get_messages_with, size, with_history)
        return _to_messages(raw)

    def get_messages_sync(self, size=None, with_history: bool = True):
        return _to_messages(self._inner.get_messages_with(size, with_history))

    async def set_messages(self, messages) -> None:
        await asyncio.to_thread(self._inner.set_messages, _messages_arg(messages))

    def set_messages_sync(self, messages) -> None:
        self._inner.set_messages(_messages_arg(messages))

    async def clear_messages(self) -> None:
        await asyncio.to_thread(self._inner.clear_messages)

    def clear_messages_sync(self) -> None:
        self._inner.clear_messages()

    # ---- tools / window

    def get_tools(self):
        return self._inner.get_tools()

    def set_tools(self, tools) -> None:
        self._inner.set_tools(tools)

    async def get_context_window(
        self, system_messages=None, tools=None, window_size=None, dialogue_round=None
    ):
        return await asyncio.to_thread(
            self._inner.get_context_window,
            system_messages,
            tools,
            window_size,
            dialogue_round,
        )

    def get_context_window_sync(self, *args, **kwargs):
        return self._inner.get_context_window(*args, **kwargs)

    def __getattr__(self, name):
        # 其余能力直接透传底层 Rust 对象。
        # `__init__` 尚未跑（pickle / copy / `__new__` 后访问）时不能去碰 `_inner`，
        # 否则 `__getattr__("_inner")` 自身递归。
        if name.startswith("__") or name == "_inner":
            raise AttributeError(name)
        try:
            inner = object.__getattribute__(self, "_inner")
        except AttributeError:
            raise AttributeError(name) from None
        return getattr(inner, name)

    def __repr__(self) -> str:
        return f"ModelContext(session_id={self.session_id!r}, context_id={self.context_id!r})"


def _wrap_context(context):
    return ModelContext(context) if isinstance(context, RustModelContext) else context


class ContextEngine:
    """core `ContextEngine` 的 Python 门面：返回 `ModelContext` 包装对象。"""

    def __init__(self, config=None) -> None:
        self._inner = RustContextEngine(config)

    def create_context(self, *args, **kwargs) -> ModelContext:
        return _wrap_context(self._inner.create_context(*args, **kwargs))

    def get_context(self, *args, **kwargs):
        return _wrap_context(self._inner.get_context(*args, **kwargs))

    def __getattr__(self, name):
        # 与 `ModelContext.__getattr__` 同理：`_inner` 未就绪时不能递归。
        if name.startswith("__") or name == "_inner":
            raise AttributeError(name)
        try:
            inner = object.__getattribute__(self, "_inner")
        except AttributeError:
            raise AttributeError(name) from None
        return getattr(inner, name)
