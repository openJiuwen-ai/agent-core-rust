"""openjiuwenrust.core.single_agent.schema.agent_result — AgentResult/Artifact/Part.

Self-contained pydantic models. This module previously forwarded
``from openjiuwen.core.single_agent.schema.agent_result import (...)``; that
forward kept the rust backend dependent on the ``openjiuwen`` package being
installed. The three models are plain pydantic ``BaseModel``s with no cross-
package dependencies beyond ``TaskStatus`` (which lives in this same package's
``controller.schema.task``), so they are re-implemented here verbatim from the
openjiuwen source — field names, types, defaults, and the
``status: TaskStatus = None`` typing must match exactly so JSON serialized by
the rust ``A2aServer`` executor (which calls ``model_dump_json()`` on these)
round-trips byte-for-byte against what the java/python openjiuwen backend
produces.

The Rust ``A2aServer`` executor reads these back via pydantic's
``model_dump_json()`` (see ``a2a_server.rs::map_agent_result``), so the same
class objects are shared across both backends — re-implementing (rather than
forwarding) keeps ``isinstance`` / identity stable for the rust backend while
severing the runtime dependency on ``openjiuwen``.
"""
from typing import Any, Dict, List, Optional

from pydantic import BaseModel, Field

from openjiuwenrust.core.controller.schema.task import TaskStatus

__all__ = ["AgentResult", "Artifact", "Part"]


class Part(BaseModel):
    """One piece of an Artifact's content (text / bytes / url / data / file)."""

    text: Optional[str] = None
    raw: Optional[bytes] = None
    url: Optional[str] = None
    data: Any = None
    filename: Optional[str] = None
    media_type: Optional[str] = None
    metadata: Dict[str, Any] = Field(default_factory=dict)


class Artifact(BaseModel):
    """A named, multi-part output artifact produced by an agent run."""

    artifactId: Optional[str] = None
    name: Optional[str] = None  # Semantic name, e.g. "summary", "chart"
    description: Optional[str] = None
    parts: List[Part] = Field(default_factory=list)
    metadata: Dict[str, Any] = Field(default_factory=dict)


class AgentResult(BaseModel):
    """The result envelope an A2A handler returns / yields.

    ``status`` defaults to ``None`` (not ``TaskStatus.UNKNOWN``) to match the
    openjiuwen source verbatim — callers that build a result without setting a
    status get ``null`` in the JSON, and the rust executor's ``map_agent_result``
    handles a missing status the same way on both backends.
    """

    task_id: Optional[str] = None
    sessionId: Optional[str] = None
    status: TaskStatus = None
    artifacts: List[Artifact] = Field(default_factory=list)
    metadata: Dict[str, Any] = Field(default_factory=dict)
