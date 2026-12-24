"""`openjiuwen.core.single_agent` bindings.

`Session` is the async facade from ``openjiuwen_py.session``. `BaseAgent` comes
from ``openjiuwen_py._rust``. ``ToolCallInterruptRequest`` is the Python-side view of
``openjiuwen_core::agents::ToolCallInterruptRequest`` — its core fields
(`tool_call_id` / `tool_name` and the inherited request fields) are produced by
the core `from_tool_call`, and the Python-only extras (`tool_args` / `index` /
`metadata`) are layered on here, the same split the Python package has.
"""

from __future__ import annotations

import json

from .callbacks import (
    AbortError,
    AgentCallbackContext,
    AgentCallbackManager,
    AgentRail,
    ForceFinishRequest,
    RetryRecord,
    RetryRequest,
    rail,
)
from .react_agent import AbilityManager, AddAbilityResult, ReActAgent, ReActAgentConfig
from .types import (
    AgentCallbackEvent,
    AgentCard,
    InvokeInputs,
    ModelCallInputs,
    ToolCallInputs,
)
from .._rust import (
    BaseAgent,
    tool_call_interrupt_request_from_tool_call,
)
from ..session import Session, create_agent_session

__all__ = [
    "AbilityManager",
    "AddAbilityResult",
    "AbortError",
    "AgentCallbackContext",
    "AgentCallbackEvent",
    "AgentCallbackManager",
    "AgentRail",
    "AgentCard",
    "BaseAgent",
    "ForceFinishRequest",
    "InvokeInputs",
    "ModelCallInputs",
    "ReActAgent",
    "ReActAgentConfig",
    "RetryRecord",
    "RetryRequest",
    "Session",
    "ToolCallInputs",
    "ToolCallInterruptRequest",
    "create_agent_session",
    "rail",
]

#: Serialized value of ``AgentTerminationReason.TOOL_INTERRUPT``.
_TOOL_INTERRUPT = "tool_interrupt"

_FIELDS = (
    "message",
    "payload_schema",
    "auto_confirm_key",
    "ui_options",
    "metadata",
    "interrupt_id",
    "interrupt_kind",
    "interrupt_owner",
    "tool_name",
    "tool_call_id",
    "tool_args",
    "index",
)


def _request_document(request):
    """Read a request model / mapping / object into a field document."""
    if request is None:
        return {}
    dump = getattr(request, "model_dump", None)
    if callable(dump):
        return dict(dump())
    if isinstance(request, dict):
        return dict(request)
    return {name: getattr(request, name) for name in _FIELDS if hasattr(request, name)}


def _tool_call_document(tool_call):
    """Read a tool call (mapping, object or string) into its three core fields."""
    if tool_call is None:
        return {"name": str(tool_call or ""), "arguments": None, "index": None}
    if isinstance(tool_call, dict):
        source = dict(tool_call)
    else:
        source = {
            "id": getattr(tool_call, "id", None),
            "name": getattr(tool_call, "name", str(tool_call)),
            "arguments": getattr(tool_call, "arguments", None),
            "index": getattr(tool_call, "index", None),
        }
    document = {
        "id": source.get("id"),
        "name": source.get("name") or "",
        "arguments": _parse_arguments(source.get("arguments")),
        "index": source.get("index"),
    }
    return document


def _parse_arguments(arguments):
    """Keep already-decoded arguments; decode a JSON string when possible."""
    if not isinstance(arguments, str):
        return arguments
    try:
        return json.loads(arguments)
    except ValueError:
        return arguments


def _wire_tool_call(document):
    """Drop absent fields so the core `ToolCall` deserializes cleanly."""
    wire = {}
    if document.get("id") is not None:
        wire["id"] = document["id"]
    if document.get("name"):
        wire["name"] = document["name"]
    arguments = document.get("arguments")
    if arguments is not None:
        wire["arguments"] = arguments if isinstance(arguments, str) else json.dumps(arguments)
    if document.get("index") is not None:
        wire["index"] = document["index"]
    return wire


class ToolCallInterruptRequest:
    """`openjiuwen.core.single_agent.interrupt.ToolCallInterruptRequest`."""

    def __init__(
        self,
        *,
        message="",
        payload_schema=None,
        auto_confirm_key="",
        ui_options=None,
        metadata=None,
        interrupt_id="",
        interrupt_kind="",
        interrupt_owner="",
        tool_name="",
        tool_call_id="",
        tool_args=None,
        index=None,
    ):
        self.message = message
        self.payload_schema = dict(payload_schema or {})
        self.auto_confirm_key = auto_confirm_key
        self.ui_options = ui_options
        self.metadata = dict(metadata or {})
        self.interrupt_id = interrupt_id
        self.interrupt_kind = interrupt_kind
        self.interrupt_owner = interrupt_owner
        self.tool_name = tool_name
        self.tool_call_id = tool_call_id
        self.tool_args = tool_args
        self.index = index

    @classmethod
    def from_tool_call(cls, request, tool_call) -> "ToolCallInterruptRequest":
        """Enrich ``request`` with the tool-call context of ``tool_call``.

        The core owns the request fields and the tool id / name; the Python
        extras (``tool_args`` / ``index``) and the ``termination_reason``
        metadata entry are filled here, matching the Python package.
        """
        base = _request_document(request)
        document = _tool_call_document(tool_call)
        core = tool_call_interrupt_request_from_tool_call(base, _wire_tool_call(document))
        fields = dict(base)
        fields.update({key: value for key, value in core.items() if value is not None})
        metadata = dict(fields.get("metadata") or {})
        metadata.setdefault("termination_reason", _TOOL_INTERRUPT)
        fields["metadata"] = metadata
        fields["tool_args"] = document["arguments"]
        fields["index"] = document["index"]
        return cls(**{name: fields[name] for name in _FIELDS if fields.get(name) is not None})

    def model_dump(self) -> dict:
        return {name: getattr(self, name) for name in _FIELDS}

    def to_dict(self) -> dict:
        return self.model_dump()

    def __repr__(self) -> str:
        return (
            f"ToolCallInterruptRequest(tool_name={self.tool_name!r}, "
            f"tool_call_id={self.tool_call_id!r})"
        )
