"""openjiuwenrust.core.single_agent.schema.agent_result — AgentResult/Artifact/Part.

Forwarded from the pure-Python ``openjiuwen`` models (they are plain pydantic
``BaseModel``s with no Rust counterpart). nav/pc A2A server handlers build and
yield these, and the Rust ``A2aServer`` executor reads them back via pydantic's
``model_dump_json()`` (see ``a2a_server.rs::map_agent_result``), so the same
class objects are shared across both backends — forwarding (not re-implementing)
keeps ``isinstance`` / identity stable.
"""
from openjiuwen.core.single_agent.schema.agent_result import (
    AgentResult,
    Artifact,
    Part,
)

__all__ = ["AgentResult", "Artifact", "Part"]
