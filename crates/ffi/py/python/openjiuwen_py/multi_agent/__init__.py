"""`openjiuwen.core.multi_agent` bindings and team session scopes."""

from contextlib import asynccontextmanager

from .._rust import (
    clear_current_session as _clear_current_session,
    create_agent_team_session,
    extract_handoff_signal,
    make_team_session,
    with_session as _bind_session,
)

__all__ = [
    "extract_handoff_signal",
    "make_team_session",
    "standalone_invoke_context",
    "standalone_stream_context",
]


def _team_id(card):
    return card.get("id") if isinstance(card, dict) else None


@asynccontextmanager
async def standalone_invoke_context(card=None, message=None):
    """Session scope for a standalone team ``invoke``."""
    session_id = create_agent_team_session(None, None, _team_id(card), True)
    _bind_session(session_id)
    try:
        yield session_id
    finally:
        _clear_current_session()


@asynccontextmanager
async def standalone_stream_context(card=None, message=None):
    """Session scope for a standalone team ``stream``."""
    session_id = create_agent_team_session(None, None, _team_id(card), True)
    _bind_session(session_id)
    try:
        yield session_id
    finally:
        _clear_current_session()
