"""openjiuwenrust.core.common.exception.codes — StatusCode (Rust-bridged).

Bridged from the Rust ``PyStatusCode`` enum
(``openjiuwen-py/src/lib.rs``). The enum carries each status member as an int
discriminant exposed via the ``.code`` getter (``StatusCode.SUCCESS.code``
returns ``0``, etc.), mirroring ``openjiuwen.core.common.exception.codes.StatusCode``
where members carry ``(code, errmsg_template)``.

Caveat: the Rust ``PyStatusCode`` is a plain ``#[repr(i64)]`` enum with a
``#[getter] code``; it does NOT carry the ``errmsg`` template the python
openjiuwen members do, so ``StatusCode.X.errmsg`` is unavailable here.
``openjiuwenrust.core.common.exception.errors`` mirrors the templates the demo
uses in its own ``_ERRMSG`` map (only the members actually raised via
``build_error`` are registered), so ``build_error`` renders the same messages
on both backends.

Members exposed: SUCCESS / ERROR / AGENT_CONTROLLER_RUNTIME_ERROR /
AGENT_TOOL_NOT_FOUND / MODEL_* / TOOL_CARD_INVALID / TOOL_EXECUTION_ERROR /
TOOL_STREAM_NOT_SUPPORTED / TOOL_MCP_EXECUTION_ERROR / CONFIG_ERROR /
PARAM_ERROR / SESSION_* / SYS_OPERATION_ERROR. Add a member in the Rust
``PyStatusCode`` enum + here if a new status is raised.
"""
from openjiuwenrust._rust import StatusCode

__all__ = ["StatusCode"]
