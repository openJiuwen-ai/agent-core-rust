"""openjiuwenrust.core.controller.schema.task — TaskStatus (pure-Python, self-contained).

Self-contained ``TaskStatus`` enum. This module previously forwarded
``from openjiuwen.core.controller.schema.task import TaskStatus``; the forward
broke the goal of removing the ``openjiuwen`` package from the conda env
(removing ``openjiuwen`` made this import fail under the rust backend). The
enum is a plain ``str, Enum`` DTO with no cross-package dependencies, so it is
re-implemented here verbatim from the openjiuwen source — the members and their
lowercase wire values are the A2A protocol's status vocabulary and must not
drift.

Why pure-Python here (not the rust ``PyTaskStatus``):

nav/pc/sa handlers build ``AgentResult`` (a pure-Python pydantic model shared
across backends) with ``AgentResult(status=TaskStatus.WORKING, ...)``.
``AgentResult.status`` is typed as ``str, Enum`` (this ``TaskStatus``), and
pydantic ``str, Enum`` validation accepts an enum member or a matching ``str`` —
it does NOT coerce an arbitrary pyclass via ``__str__``. If the rust
``PyTaskStatus`` pyclass were re-exported here, ``AgentResult(status=...)``
would raise ``ValidationError: ... input_type=TaskStatus`` under the rust
backend (observed in the rust A2AServer e2e). The pure-Python enum validates
cleanly on both backends.

The rust ``PyA2aExecutor::map_agent_result`` (in ``a2a_server.rs``) only reads
the *serialized* status — it calls ``model_dump_json()`` on the handler's
``AgentResult`` and walks the resulting ``{status, artifacts}`` JSON, mapping
the lowercase wire string to the rust ``TaskState`` via ``parse_task_state``. It
never touches the live ``TaskStatus`` member object, so a pure-Python member is
transparent to it.

sa's ``a2a_tool.py`` does ``agent_result.status in (TaskStatus.COMPLETED,
TaskStatus.FAILED, TaskStatus.CANCELED)`` — with a ``str, Enum`` these are plain
string equality checks, which hold against the str values returned by
``A2ATransformer.from_a2a_response`` (a member or the raw lowercase string).
"""
from enum import Enum

__all__ = ["TaskStatus"]


class TaskStatus(str, Enum):
    """Task status enumeration — the A2A protocol's status vocabulary.

    Values are lowercase wire strings (``"submitted"`` / ``"working"`` / ...)
    so a member compares equal to the raw string a peer sends on the wire.
    Mirrors ``openjiuwen.core.controller.schema.task.TaskStatus`` member-for-
    member; the ``Task`` model itself is NOT re-implemented here because the
    rust backend reads task payloads as JSON and never instantiates the
    pydantic ``Task`` class on the python side.
    """

    SUBMITTED = "submitted"
    WORKING = "working"
    PAUSED = "paused"
    INPUT_REQUIRED = "input-required"
    COMPLETED = "completed"
    CANCELED = "canceled"
    FAILED = "failed"
    WAITING = "waiting"
    UNKNOWN = "unknown"
