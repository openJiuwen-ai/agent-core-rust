"""openjiuwenrust.core.common.exception.errors — BaseError + build_error (pure-Python).

Self-contained re-implementation of ``openjiuwen.core.common.exception.errors``,
which the demo's ``ephemeral_stdio_mcp_tool`` imports as
``from openjiuwen.core.common.exception.errors import build_error``. Previously
this module did not exist in ``openjiuwenrust`` at all (only ``codes.py`` was
forwarded), so the ``build_error`` import failed under the rust backend once
``openjiuwen`` was removed — blocking the goal of uninstalling ``openjiuwen``.

The classes are re-implemented here verbatim in pure Python (no Rust bridge)
because:
  1. The Rust core never instantiates these Python exception objects —
     ``CallbackTool::invoke`` (``callback_tool.rs``) catches any ``PyErr`` the
     Python callback raises and re-wraps it as
     ``build_error(StatusCode::ToolExecutionError, e.to_string())`` on the Rust
     side. So the Python ``BaseError`` only needs to be a well-behaved
     ``Exception`` subclass with a useful ``str()`` / ``to_dict()`` — the
     canonical message rendering, not a Rust-pyclass.
  2. The API surface (``.code``, ``.status``, ``.message``, ``.params``,
     ``.details``, ``.cause``, ``.to_dict()``, ``__str__``, ``__repr__``) is
     small and stable; mirroring it in pure Python keeps it readable and avoids
     a second Rust pyclass that callers would have to coerce.

The ``StatusCode`` comes from
``openjiuwenrust.core.common.exception.codes.StatusCode`` (the Rust-bridged
``PyStatusCode`` enum, which now carries ``.code`` via a getter and includes
the ``TOOL_STREAM_NOT_SUPPORTED`` / ``TOOL_MCP_EXECUTION_ERROR`` members the
demo uses).

## Message templates
``openjiuwen``'s ``StatusCode`` members each carry an ``errmsg`` template
(e.g. ``"execute {method} failed, error='{reason}', card={card}"``); the Rust
``PyStatusCode`` is a plain int enum with no template, so the templates the
demo's two used members need are mirrored here in ``_ERRMSG``. A general
fallback renders the member name when no template is registered.
"""
from __future__ import annotations

from typing import Any, Dict, Mapping, Optional

from openjiuwenrust.core.common.exception.codes import StatusCode

__all__ = ["BaseError", "FrameworkError", "ValidationError", "ExecutionError", "build_error"]


class _SafeDict(dict):
    """A dict that returns ``<missing:KEY>`` for unknown format keys, so
    ``template.format_map(safe)`` never raises ``KeyError`` (mirrors
    ``openjiuwen``'s ``_SafeDict``)."""

    def __missing__(self, key: str) -> str:  # type: ignore[override]
        return f"<missing:{key}>"


def _format_template(template: Optional[str], params: Optional[Mapping[str, Any]]) -> str:
    """Safely format a template; missing keys show as ``<missing:KEY>``.

    Mirrors ``openjiuwen.core.common.exception.errors._format_template`` so
    error messages render the same way on both backends.
    """
    if not template:
        return ""
    safe = _SafeDict()
    if params:
        safe.update(
            {k: (v if isinstance(v, str) else str(v)) for k, v in params.items()}
        )
    try:
        return template.format_map(safe)
    except Exception:
        try:
            return f"{template} (format error, params={dict(params) if params else {}})"
        except Exception:
            return template or ""


# Message templates for the StatusCode members the demo actually raises via
# build_error. The full openjiuwen StatusCode carries a template per member;
# only the two used here are mirrored (plus the framework default for any
# other member, which falls back to the member name). Add entries here as
# more members are raised.
_ERRMSG: Dict[int, str] = {
    int(StatusCode.TOOL_STREAM_NOT_SUPPORTED): "stream is not support, card={card}",
    int(StatusCode.TOOL_MCP_EXECUTION_ERROR): "execute {method} failed, error='{reason}', card={card}",
}


def _status_errmsg(status: StatusCode) -> str:
    """Look up the message template for a StatusCode member (mirrors the
    python openjiuwen ``status.errmsg`` attribute the Rust PyStatusCode lacks)."""
    return _ERRMSG.get(int(status.code), status.name if hasattr(status, "name") else str(status))


class BaseError(Exception):
    """Framework unified exception base class — mirrors ``openjiuwen.BaseError``.

    The primary semantic identifier is ``status`` (a ``StatusCode`` member);
    the message is rendered from the status template + ``**kwargs`` params
    (``card``, ``reason``, ``method``, ...), with an explicit ``msg=`` override
    winning over the template.
    """

    status: StatusCode = StatusCode.ERROR
    recoverable: bool = False
    fatal: bool = False

    def __init__(
        self,
        status: StatusCode,
        *,
        msg: Optional[str] = None,
        details: Optional[Any] = None,
        cause: Optional[BaseException] = None,
        **kwargs: Any,
    ) -> None:
        self.status = status
        self.code = status.code
        self.params: Dict[str, Any] = kwargs
        self.details = details
        self.cause = cause
        self.__cause__ = cause

        self._template_message = _format_template(_status_errmsg(status), self.params)
        self.message = msg if msg else self._template_message
        super().__init__(self._template_message)

    def to_dict(self) -> Dict[str, Any]:
        """Standard structured output for API / RPC / logging — mirrors openjiuwen."""
        return {
            "code": self.code,
            "status": getattr(self.status, "name", str(self.status)),
            "message": self._template_message,
            "params": self.params,
            "raw_message": self.message,
            "details": self.details,
        }

    def __str__(self) -> str:
        return self._template_message

    def __repr__(self) -> str:
        return f"{type(self).__name__}(status={self.status!r}, message={self.message!r})"


class FrameworkError(BaseError):
    """Default exception class when no specific mapping exists for a status."""

    recoverable = True


class ValidationError(BaseError):
    """Input/schema validation failure."""

    recoverable = True


class ExecutionError(BaseError):
    """Execution-time failure (tool/agent/op)."""

    recoverable = True


def build_error(
    status: StatusCode,
    *,
    msg: Optional[str] = None,
    details: Optional[Any] = None,
    cause: Optional[BaseException] = None,
    **kwargs: Any,
) -> BaseError:
    """Build an exception instance without raising — mirrors openjiuwen.

    Useful for deferred raise or wrapping; the caller does ``raise build_error(...)``
    (see ``ephemeral_stdio_mcp_tool.py``). ``**kwargs`` (``card``, ``reason``,
    ``method``, ...) feed the status template.
    """
    # openjiuwen maps status -> specific exception class via STATUS_TO_EXCEPTION;
    # the demo only raises TOOL_STREAM_NOT_SUPPORTED / TOOL_MCP_EXECUTION_ERROR,
    # both of which map to ExecutionError in openjiuwen's status_mapping. Use
    # ExecutionError for the tool members, FrameworkError for anything else —
    # matching openjiuwen's STATUS_TO_EXCEPTION.get(status, FrameworkError).
    tool_members = {
        int(StatusCode.TOOL_STREAM_NOT_SUPPORTED),
        int(StatusCode.TOOL_MCP_EXECUTION_ERROR),
        int(StatusCode.TOOL_EXECUTION_ERROR),
    }
    exc_cls = ExecutionError if int(status.code) in tool_members else FrameworkError
    return exc_cls(status, msg=msg, details=details, cause=cause, **kwargs)
