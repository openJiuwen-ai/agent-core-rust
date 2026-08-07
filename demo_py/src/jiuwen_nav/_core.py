"""Unified core import facade for jiuwen_nav — picks `openjiuwen` or `openjiuwenrust`.

This is the single switch-point for the jiuwen_nav kernel backend, mirroring
jiuwen_sa/_core.py:

    JIUWEN_AGENT_CORE_BACKEND=python  (default) → import openjiuwen.*       (pure-Python core)
    JIUWEN_AGENT_CORE_BACKEND=rust                → import openjiuwenrust.*  (Rust core via PyO3)

(HUPII_AGENT_CORE_BACKEND is accepted as a backward-compat alias.)

Every jiuwen_nav module that previously did `from openjiuwen.X.Y import Z`
instead does `from .._core import Z`. The symbol names are identical in both
namespaces — that parity is enforced by the openjiuwenrust pure-Python shell
tree (the mirrored `.py` forwarders) + the PyO3 `A2aServer` bridge
(`crates/openjiuwen-py/src/a2a_server.rs`). So jiuwen_nav's business logic is
untouched; only the import source switches.

Backend resolution order (identical to jiuwen_sa):
  1. ModelConfig.agent_core_backend (set from env/config.yaml by src.config)
  2. env var JIUWEN_AGENT_CORE_BACKEND directly (HUPII_ alias as fallback)
  3. "python" (zero-regression default)

The symbols re-exported below are exactly those jiuwen_nav imports
(top-level + in-function lazy imports). Adding a new openjiuwen import in
jiuwen_nav means adding it here too.
"""
import importlib
import os
import sys

__all__ = [
    # core.runner
    "Runner",
    # core.single_agent.schema.agent_card
    "AgentCard",
    # core.single_agent.agents.react_agent
    "ReActAgent", "ReActAgentConfig",
    # core.session.stream (and core.session.stream.base)
    "OutputSchema",
    # core.foundation.llm
    "ModelRequestConfig", "ModelClientConfig", "UserMessage", "AssistantMessage",
    # core.session.agent
    "create_agent_session",
    # core.single_agent.rail.base
    "AgentRail",
    # core.controller.schema.task
    "TaskStatus",
    # core.single_agent.schema.agent_result
    "AgentResult", "Artifact", "Part",
    # core.foundation.tool (Tool/ToolCard/LocalFunction) — tool builders MUST
    # import these from here, not `openjiuwen.core.foundation.tool.base`, so the
    # card/local-function resolve to the rust pyclasses under the rust backend
    # (else `ability_manager.add(tool.card)` rejects the pure-python card with
    # `TypeError: 'ToolCard' object cannot be converted to 'ToolCard'`).
    "Tool", "ToolCard", "LocalFunction",
    # core.foundation.tool.mcp.client.sse_client
    "McpServerConfig",
    # core.common.exception.codes / core.common.exception.errors
    "StatusCode", "build_error",
    # extensions.a2a.a2a_server
    "A2AServer",
    # the resolved backend itself (handy for diagnostics + backend dispatch in
    # tools/mcp_tools.py and agent.initialize() amap registration).
    "AGENT_CORE_BACKEND",
]


def _resolve_backend() -> str:
    """Determine the kernel backend: 'python' or 'rust'.

    Prefer ModelConfig's resolved value (honors config.yaml + env + validation);
    fall back to the raw env var; finally 'python'.
    """
    try:
        cfg = None
        for _mod in ("src.config", "config"):
            try:
                ModelConfig = importlib.import_module(_mod).ModelConfig  # type: ignore
                cfg = ModelConfig()
                break
            except Exception:
                continue
        if cfg is not None and cfg.agent_core_backend in ("python", "rust"):
            return cfg.agent_core_backend
    except Exception:
        pass
    raw = (os.getenv("JIUWEN_AGENT_CORE_BACKEND")
           or os.getenv("HUPII_AGENT_CORE_BACKEND", "python")).strip().lower()
    if raw in ("python", "rust"):
        return raw
    return "python"


AGENT_CORE_BACKEND = _resolve_backend()
_NS = "openjiuwenrust" if AGENT_CORE_BACKEND == "rust" else "openjiuwen"


def _import(subpath: str):
    """Import `<_NS>.<subpath>` and return the module object."""
    return importlib.import_module(f"{_NS}.{subpath}")


# ── Re-export every symbol jiuwen_nav uses ──
_runner = _import("core.runner")
Runner = _runner.Runner

_agent_card_mod = _import("core.single_agent.schema.agent_card")
AgentCard = _agent_card_mod.AgentCard

_react_mod = _import("core.single_agent.agents.react_agent")
ReActAgent = _react_mod.ReActAgent
ReActAgentConfig = _react_mod.ReActAgentConfig

_stream_base = _import("core.session.stream.base")
OutputSchema = _stream_base.OutputSchema

_llm_mod = _import("core.foundation.llm")
ModelRequestConfig = _llm_mod.ModelRequestConfig
ModelClientConfig = _llm_mod.ModelClientConfig
UserMessage = _llm_mod.UserMessage
AssistantMessage = _llm_mod.AssistantMessage

_session_agent = _import("core.session.agent")
create_agent_session = _session_agent.create_agent_session

_rail_base = _import("core.single_agent.rail.base")
AgentRail = _rail_base.AgentRail

_task_mod = _import("core.controller.schema.task")
TaskStatus = _task_mod.TaskStatus

_agent_result_mod = _import("core.single_agent.schema.agent_result")
AgentResult = _agent_result_mod.AgentResult
Artifact = _agent_result_mod.Artifact
Part = _agent_result_mod.Part

# Tool / ToolCard / LocalFunction. Under rust these resolve to the openjiuwenrust
# bridge (ToolCard = rust pyclass; Tool/LocalFunction = python ABC shell whose
# `invoke` is called back via the _rust_invoke sync entrypoint). Both
# `foundation.tool` (package __init__) and `foundation.tool.base` expose the
# same names; bind from .base for identity stability, matching jiuwen_sa.
_tool_base = _import("core.foundation.tool.base")
Tool = _tool_base.Tool
ToolCard = _tool_base.ToolCard
_func_mod = _import("core.foundation.tool.function.function")
LocalFunction = _func_mod.LocalFunction

_mcp_sse_mod = _import("core.foundation.tool.mcp.client.sse_client")
McpServerConfig = _mcp_sse_mod.McpServerConfig

# StatusCode + build_error (core.common.exception.{codes,errors}). Under the
# rust backend these resolve to openjiuwenrust's self-contained mirror (no
# openjiuwen import); exposed so ephemeral_stdio_mcp_tool can import them from
# here instead of from openjiuwen directly (keeps the openjiuwen package
# removable).
_codes_mod = _import("core.common.exception.codes")
StatusCode = _codes_mod.StatusCode
_errors_mod = _import("core.common.exception.errors")
build_error = _errors_mod.build_error

# A2A server: under the rust backend this resolves to the Rust-backed
# PyO3 A2aServer shim (openjiuwenrust/extensions/a2a/a2a_server.py) that
# drives the axum server + calls back into the python invoke/stream handlers;
# under python it is the pure-python uvicorn A2AServer. Same ctor signature.
_a2a_server_mod = _import("extensions.a2a.a2a_server")
A2AServer = _a2a_server_mod.A2AServer


# Diagnostics: print once on import which backend is active (debug logs stay in
# code; toggled by log level, never deleted — see dev-debug-logging-principle).
if os.getenv("JIUWEN_LOG_LEVEL") or os.getenv("HUPII_LOG_LEVEL", "INFO").upper() == "DEBUG" or \
   os.getenv("JIUWEN_NAV_DEBUG_BACKEND") or os.getenv("HUPII_NAV_DEBUG_BACKEND"):
    print(f"[jiuwen_nav._core] backend={AGENT_CORE_BACKEND} ns={_NS}", file=sys.stderr)
