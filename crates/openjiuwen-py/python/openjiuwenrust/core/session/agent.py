"""openjiuwenrust.core.session.agent — create_agent_session.

Block 2 will bridge Rust `session/session.rs::create_agent_session`. Until then
this is a stub.

Python signature (for parity target):
    create_agent_session(session_id=None, envs=None, card=None, *, stream_writer_manager=None,
                          source_metadata=None, **kwargs) -> Session
Rust signature:
    create_agent_session(session_id: Option<&str>, agent_id: Option<&str>) -> Session
The Rust side is narrower; block 2 will reconcile (likely wrap to accept `card=` kwarg).
"""
__all__ = ["create_agent_session"]


def create_agent_session(*args, **kwargs):
    raise NotImplementedError(
        "openjiuwenrust: create_agent_session not yet bridged from Rust (block 2). "
        "Use HUPII_AGENT_CORE_BACKEND=python for now."
    )
