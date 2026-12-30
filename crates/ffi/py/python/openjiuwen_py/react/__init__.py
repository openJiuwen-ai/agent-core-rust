"""`openjiuwen.core.single_agent` interrupt and termination bindings."""

from __future__ import annotations

import contextvars
import warnings

from .._rust import (
    interrupt_answer,
    interrupt_kind_of,
    is_approval_kind,
    match_answers,
    pending_interrupts,
)

__all__ = [
    "current_termination_reason",
    "interrupt_answer",
    "interrupt_kind_of",
    "is_approval_kind",
    "match_answers",
    "pending_interrupts",
    "rail",
    "record_termination_reason",
    "reset_termination_reason",
    "termination_reason_of",
]

_TERMINATION_REASON = contextvars.ContextVar("agent_termination_reason", default=None)
_EXC_REASON_ATTR = "_openjiuwen_termination_reason"


def record_termination_reason(reason: str) -> bool:
    """Record the reason once per run; later calls are ignored."""
    if _TERMINATION_REASON.get(None) is not None:
        return False
    _TERMINATION_REASON.set(reason)
    return True


def reset_termination_reason() -> None:
    """Clear the reason so the next run in the same context starts clean."""
    _TERMINATION_REASON.set(None)


def current_termination_reason() -> str | None:
    """The reason recorded for the current run, or None before it is known."""
    return _TERMINATION_REASON.get(None)


def termination_reason_of(exc: BaseException | None) -> str | None:
    """The reason published on an exception, if any."""
    return getattr(exc, _EXC_REASON_ATTR, None) if exc is not None else None


def rail(func=None, **metadata):
    """Mark a method as a rail hook (Python-side decorator parity).

    .. deprecated::
        请改用 ``openjiuwen_py.single_agent.rail(before=, after=, on_exception=)``；
        本函数只给函数打 ``fn.__rail__`` 元数据，不参与任何派发。
    """
    warnings.warn(
        "openjiuwen_py.react.rail is deprecated; use openjiuwen_py.single_agent.rail "
        "(before=/after=/on_exception=) instead",
        DeprecationWarning,
        stacklevel=2,
    )

    def decorate(fn):
        fn.__rail__ = {"name": metadata.get("name", fn.__name__), **metadata}
        return fn

    return decorate(func) if callable(func) else decorate
