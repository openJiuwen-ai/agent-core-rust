"""openjiuwenrust.core.controller.schema.task — TaskStatus (pure-Python).

`TaskStatus` is a plain ``str, Enum`` DTO (uppercase members ``WORKING`` /
``COMPLETED`` / ``FAILED`` / ``INPUT_REQUIRED`` / ``CANCELED`` ... with lowercase
values like ``"working"``). It is a shared schema type — identical on both
backends — so the rust backend re-exports the *pure-Python* enum rather than a
PyO3-bridged pyclass.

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
from openjiuwen.core.controller.schema.task import TaskStatus

__all__ = ["TaskStatus"]
