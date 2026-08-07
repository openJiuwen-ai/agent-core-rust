"""openjiuwenrust.extensions.a2a.a2a_transformer - A2ATransformer (Rust-core).

Self-contained A2A transformer bridging jiuwen_sa's request/response contract
to the Rust core's built-in A2A client (``openjiuwenrust._rust.A2aClient``,
exposed via PyO3). This replaces the previous forward to the pure-Python
``openjiuwen.extensions.a2a.a2a_transformer`` so that
``openjiuwenrust.extensions.a2a`` no longer depends on the Python openjiuwen A2A
stack (``a2a-sdk`` / protobuf / ``openjiuwen.core``) at all.

Rust core A2A client contract (see ``src/a2a.rs``):

  * request JSON consumed by ``A2aClient.send_message`` / ``send_streaming``::

      {"query": str, "conversation_id": str, "metadata": {...}}

  * ``send_message`` returns a merged plain ``str`` (final artifact text, with
    intermediate ``*_chunk`` artifacts already filtered out in Rust).
  * ``send_streaming`` yields A2aEvent dicts tagged by ``kind`` (see
    ``openjiuwen-core/src/extension/a2a/mod.rs`` ``#[serde(tag = "kind")]``)::

      {"kind": "ArtifactUpdate", "event": {"task_id", "context_id",
                                          "artifact": {"artifact_id",
                                                       "parts": [{"text": ...}],
                                                       "append", "last_chunk"},
                                          "metadata"}}
      {"kind": "Message",        "message": {"task_id", "context_id",
                                             "parts": [{"text": ...}], "role",
                                             "metadata"}}
      {"kind": "Task",           "task": {"id", "context_id",
                                          "status": {"state", "timestamp"},
                                          "artifacts?": [...]}}
      {"kind": "StatusUpdate",   "event": {"task_id", "context_id",
                                           "status": {"state", "timestamp"},
                                           "metadata"}}

This module only touches stdlib + (lazily) ``openjiuwenrust._rust`` for
``TaskStatus`` member parity, so importing it never pulls the Python openjiuwen
A2A stack. Result objects are ``types.SimpleNamespace`` mirroring the relevant
``openjiuwen`` ``AgentResult`` attributes (``status`` / ``artifacts`` /
``task_id`` / ``sessionId`` / ``metadata``) plus a convenience ``text``.

Note: on the Rust backend this transformer is NOT in the hot path - the rust
A2A tool (``src/hupii_agent/tools/rust_a2a_tool.py``) builds the request JSON
directly and consumes stream events via its own helper. It is kept here as a
dependency-free symbol so ``openjiuwenrust.extensions.a2a`` resolves standalone
and can be wired to the Rust client if needed.
"""
from __future__ import annotations

import json
from types import SimpleNamespace
from typing import Any, Dict, List, Optional

__all__ = ["A2ATransformer"]


# ---------------------------------------------------------------------------
# TaskStatus bridge (lazy + defensive)
# ---------------------------------------------------------------------------
# ``openjiuwenrust.core.controller.schema.task.TaskStatus`` is the pure-Python
# ``str, Enum`` (uppercase members WORKING / INPUT_REQUIRED / COMPLETED / ...,
# lowercase values "working"/"input-required"/...). It is a shared schema DTO
# identical on both backends (see that module's docstring for why the rust
# backend re-exports the pure-Python enum rather than the PyO3 ``PyTaskStatus``
# pyclass). LF/A2A TaskState wire strings are lowercase-hyphenated and match
# those values exactly, so we build a normalized lookup map lazily (only on
# first from_a2a_response call) and fall back to the raw state string if the
# Rust class is unavailable. This keeps the module import-light: zero openjiuwen
# deps at import time, real member-equality at call time.
_STATUS_MAP = None


def _build_status_map():
    global _STATUS_MAP
    if _STATUS_MAP is not None:
        return _STATUS_MAP
    mapping = {}
    try:
        from openjiuwenrust.core.controller.schema.task import TaskStatus  # type: ignore
        # Accept both naming conventions: the pure-Python ``str, Enum`` exposes
        # uppercase SNAKE_CASE members (WORKING / INPUT_REQUIRED / ...); the
        # legacy rust ``PyTaskStatus`` exposed CamelCase (Working / ...). Scan
        # both so this map is populated regardless of which backend re-exports
        # TaskStatus today.
        for name in (
            "Submitted", "Working", "InputRequired",
            "Completed", "Canceled", "Failed",
            "SUBMITTED", "WORKING", "INPUT_REQUIRED",
            "COMPLETED", "CANCELED", "CANCELLED", "FAILED",
        ):
            member = getattr(TaskStatus, name, None)
            if member is None:
                continue
            val = getattr(member, "value", None)
            if val is not None:
                mapping[str(val).strip().lower()] = member
            # member-name normalization: InputRequired -> input-required
            mapping[name.lower().replace("_", "-")] = member
        # common alias: British spelling
        if "canceled" in mapping:
            mapping["cancelled"] = mapping["canceled"]
    except Exception:
        pass
    _STATUS_MAP = mapping
    return mapping


def _task_status_for(state_str: Optional[str]):
    """Map an A2A/LF TaskState string ("completed", "input-required", ...) to a
    Rust TaskStatus member when available, else the normalized lowercase string.
    Returns ``None`` for empty input."""
    if not state_str:
        return None
    s = str(state_str).strip().lower()
    return _build_status_map().get(s, s)


# ---------------------------------------------------------------------------
# Dict / part helpers
# ---------------------------------------------------------------------------
def _to_dict(obj: Any) -> Dict[str, Any]:
    """Best-effort coercion of an arbitrary A2A value to a plain dict."""
    if obj is None:
        return {}
    if isinstance(obj, dict):
        return obj
    if isinstance(obj, SimpleNamespace):
        return vars(obj)
    if hasattr(obj, "__dict__"):
        return {k: v for k, v in vars(obj).items() if not k.startswith("_")}
    if isinstance(obj, str):
        try:
            parsed = json.loads(obj)
            return parsed if isinstance(parsed, dict) else {"text": obj}
        except Exception:
            return {"text": obj}
    return {}


def _part_text(part: Any) -> str:
    """Extract text from an A2A Part (``{"text": ...}`` or
    ``{"type": "text", "text": ...}``). Non-text parts yield ""."""
    p = part if isinstance(part, dict) else _to_dict(part)
    if "text" in p:
        t = p["text"]
        if t is None:
            return ""
        if isinstance(t, str):
            return t
        return json.dumps(t, ensure_ascii=False)
    return ""


def _parts_texts(parts: Any) -> str:
    if not parts:
        return ""
    if isinstance(parts, str):
        return parts
    if isinstance(parts, dict):
        return _part_text(parts)
    try:
        return "".join(_part_text(p) for p in parts)
    except TypeError:
        return str(parts)


def _artifact(
    artifact_id: Optional[str],
    parts: Any,
    name: Optional[str] = None,
) -> SimpleNamespace:
    parts_list: List[Any] = parts if isinstance(parts, list) else ([parts] if parts else [])
    return SimpleNamespace(
        artifact_id=artifact_id,
        name=name or artifact_id or "response",
        parts=parts_list,
        text=_parts_texts(parts_list),
    )


# ---------------------------------------------------------------------------
# Transformer
# ---------------------------------------------------------------------------
class A2ATransformer:
    """Bridge between jiuwen_sa's A2A request/response dicts and the Rust core
    A2A client's JSON/event shapes.

    All methods are static; the class exists for API parity with
    ``openjiuwen.extensions.a2a.a2a_transformer.A2ATransformer`` but carries no
    Python openjiuwen / a2a-sdk / protobuf dependency.
    """

    # ---- request side -----------------------------------------------------
    @staticmethod
    def to_a2a_request(payload: Any) -> str:
        """Build the JSON string the Rust ``A2aClient.send_message`` /
        ``send_streaming`` expects.

        Accepts either the jiuwen_sa tool invocation shape
        ``{"inputs": {...}, "sessionId": "...", "metadata": {...}}`` or a flat
        ``{"query": ..., "conversation_id": ...}`` dict. Returns a JSON string
        shaped ``{"query": str, "conversation_id": str, "metadata": {}}``.
        """
        d = _to_dict(payload)
        # Normalize the query text from a few common keys.
        query = (
            d.get("query")
            or d.get("message")
            or d.get("text")
            or d.get("input")
            or ""
        )
        if not query:
            inputs = d.get("inputs")
            if isinstance(inputs, dict):
                query = inputs.get("query") or inputs.get("message") or inputs.get("text") or ""
            elif isinstance(inputs, str):
                query = inputs
        if not isinstance(query, str):
            query = json.dumps(query, ensure_ascii=False)
        # Conversation/session/context id resolution.
        conv = (
            d.get("conversation_id")
            or d.get("conversationId")
            or d.get("session_id")
            or d.get("sessionId")
            or d.get("context_id")
            or d.get("contextId")
            or ""
        )
        meta = d.get("metadata") or {}
        if not isinstance(meta, dict):
            meta = _to_dict(meta)
        return json.dumps(
            {"query": query, "conversation_id": conv, "metadata": meta},
            ensure_ascii=False,
        )

    @staticmethod
    def from_a2a_request(request: Any) -> Dict[str, Any]:
        """Inverse of :meth:`to_a2a_request`: parse the Rust client request JSON
        back into a dict. Tolerant of already-decoded dicts / bytes."""
        if isinstance(request, dict):
            return request
        if isinstance(request, (bytes, bytearray)):
            request = request.decode("utf-8", "replace")
        if isinstance(request, str):
            try:
                parsed = json.loads(request)
                return parsed if isinstance(parsed, dict) else {"query": str(parsed)}
            except Exception:
                return {"query": request}
        return {}

    @staticmethod
    def to_a2a_part(part: Any) -> Dict[str, Any]:
        """Normalize an arbitrary part into an A2A part dict (text part by
        default)."""
        if isinstance(part, str):
            return {"text": part}
        if isinstance(part, dict):
            if "text" in part or "type" in part or "data" in part or "file" in part:
                return part
            return {"text": json.dumps(part, ensure_ascii=False)}
        d = _to_dict(part)
        if "text" in d:
            return {"text": d["text"]}
        return {"text": json.dumps(part, ensure_ascii=False, default=str)}

    # ---- response side ----------------------------------------------------
    @staticmethod
    def from_a2a_response(response: Any) -> SimpleNamespace:
        """Convert a Rust A2A client response into a jiuwen_sa-style result
        object (``SimpleNamespace`` with ``status`` / ``artifacts`` / ``task_id``
        / ``sessionId`` / ``metadata`` / ``text``), mirroring ``openjiuwen``'s
        ``AgentResult`` shape.

        Handles three response shapes produced by the Rust core:

        * ``str`` -- merged final text from ``A2aClient.send_message``.
        * A2aEvent ``dict`` (tagged by ``kind``) from ``send_streaming``.
        * A raw Task dict (``{"id", "context_id", "status", "artifacts", ...}``).
        """
        # 1) Plain merged text (non-streaming send_message).
        if isinstance(response, str):
            return SimpleNamespace(
                status=_task_status_for("completed"),
                artifacts=[_artifact("response_result", [{"text": response}])],
                task_id=None,
                sessionId=None,
                metadata={},
                text=response,
            )

        # 2) A2aEvent dict tagged by "kind".
        if isinstance(response, dict):
            kind = response.get("kind")
            if kind == "ArtifactUpdate":
                return A2ATransformer._from_artifact_update(response.get("event") or {})
            if kind == "Message":
                return A2ATransformer._from_message(response.get("message") or {})
            if kind == "Task":
                return A2ATransformer._from_task(response.get("task") or {})
            if kind == "StatusUpdate":
                return A2ATransformer._from_status_update(response.get("event") or {})
            # Untagged dict: treat as a Task if it looks like one, else a message.
            if "status" in response or "id" in response or "artifacts" in response:
                return A2ATransformer._from_task(response)
            if "parts" in response:
                return A2ATransformer._from_message(response)

        # 3) SimpleNamespace / object passthrough.
        d = _to_dict(response)
        if d:
            if d.get("kind"):
                return A2ATransformer.from_a2a_response(d)
            if "status" in d or "id" in d or "artifacts" in d:
                return A2ATransformer._from_task(d)
            if "parts" in d:
                return A2ATransformer._from_message(d)

        # Fallback: empty / unknown.
        return SimpleNamespace(
            status=_task_status_for("unknown"),
            artifacts=[],
            task_id=None,
            sessionId=None,
            metadata={},
            text="",
        )

    # ---- per-kind builders ------------------------------------------------
    @staticmethod
    def _from_artifact_update(event: Dict[str, Any]) -> SimpleNamespace:
        artifact = event.get("artifact") or {}
        if not isinstance(artifact, dict):
            artifact = _to_dict(artifact)
        parts = artifact.get("parts") or []
        return SimpleNamespace(
            status=_task_status_for("working"),
            artifacts=[_artifact(artifact.get("artifact_id"), parts)],
            task_id=event.get("task_id"),
            sessionId=event.get("context_id"),
            metadata=event.get("metadata") or {},
            text=_parts_texts(parts),
        )

    @staticmethod
    def _from_message(message: Dict[str, Any]) -> SimpleNamespace:
        parts = message.get("parts") or []
        return SimpleNamespace(
            status=_task_status_for("completed"),
            artifacts=[_artifact("message", parts)],
            task_id=message.get("task_id"),
            sessionId=message.get("context_id"),
            metadata=message.get("metadata") or {},
            text=_parts_texts(parts),
        )

    @staticmethod
    def _from_task(task: Dict[str, Any]) -> SimpleNamespace:
        status_obj = task.get("status") or {}
        if not isinstance(status_obj, dict):
            status_obj = _to_dict(status_obj)
        state = status_obj.get("state")
        artifacts_raw = task.get("artifacts") or []
        artifacts = []
        for a in artifacts_raw:
            ad = a if isinstance(a, dict) else _to_dict(a)
            artifacts.append(
                _artifact(ad.get("artifact_id"), ad.get("parts") or [], ad.get("name"))
            )
        return SimpleNamespace(
            status=_task_status_for(state),
            artifacts=artifacts,
            task_id=task.get("id"),
            sessionId=task.get("context_id"),
            metadata=task.get("metadata") or {},
            text="".join(getattr(a, "text", "") for a in artifacts),
        )

    @staticmethod
    def _from_status_update(event: Dict[str, Any]) -> SimpleNamespace:
        status_obj = event.get("status") or {}
        if not isinstance(status_obj, dict):
            status_obj = _to_dict(status_obj)
        return SimpleNamespace(
            status=_task_status_for(status_obj.get("state")),
            artifacts=[],
            task_id=event.get("task_id"),
            sessionId=event.get("context_id"),
            metadata=event.get("metadata") or {},
            text="",
        )
