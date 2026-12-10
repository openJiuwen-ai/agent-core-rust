"""`openjiuwen.core.multi_agent` bindings and team session scopes.

The Rust core keeps the team-session type named ``TeamSession`` (the bare
``Session`` name already belongs to the agent session); this module re-exports
it under both names, so ``multi_agent.Session`` and ``multi_agent.TeamSession``
are the same class.

The two hierarchical teams are named apart by the core facade
(``HierarchicalMsgbusTeam`` / ``HierarchicalToolsTeam``); both are re-exported
here, the msgbus one also under its Python class name ``HierarchicalTeam``.

Methods the Python core declares ``async`` are synchronous here: they run to
completion on the shared Rust runtime.
"""

from contextlib import asynccontextmanager

from .._rust import (
    BaseTeam,
    CommunicableAgent,
    ContainerAgent,
    HandoffOrchestrator,
    HandoffRequest,
    HandoffTeam,
    HierarchicalTeam,
    HierarchicalToolsTeam,
    MessageEnvelope,
    P2PAbilityManager,
    SupervisorAgent,
    TeamConfig,
    TeamRuntime,
    TeamSession,
    clear_current_session as _clear_current_session,
    create_agent_team_session,
    extract_handoff_signal,
    make_team_session,
    with_session as _bind_session,
)

__all__ = [
    "BaseTeam",
    "CommunicableAgent",
    "ContainerAgent",
    "HandoffOrchestrator",
    "HandoffRequest",
    "HandoffTeam",
    "HierarchicalMsgbusTeam",
    "HierarchicalTeam",
    "HierarchicalToolsTeam",
    "MessageEnvelope",
    "P2PAbilityManager",
    "Session",
    "SupervisorAgent",
    "TeamConfig",
    "TeamRuntime",
    "TeamSession",
    "create_agent_team_session",
    "extract_handoff_signal",
    "make_team_session",
    "standalone_invoke_context",
    "standalone_stream_context",
]

# Python's ``multi_agent.Session`` is the team session.
Session = TeamSession
# Python's ``teams.HierarchicalTeam`` is the msgbus variant (the tools variant
# only shows up under the facade alias).
HierarchicalMsgbusTeam = HierarchicalTeam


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
