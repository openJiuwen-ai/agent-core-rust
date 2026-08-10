"""Shared core import facade for all agents — picks `openjiuwen` or `openjiuwenrust`.

This is the single shared switch-point for the kernel backend across
jiuwen_sa / jiuwen_nav / jiuwen_pc. Each agent's `src/jiuwen_X/_core.py`
is now a thin re-export shell over this module (it keeps only its own
`__all__` subset + per-agent diagnostic print), so the ~44 existing
`from src.jiuwen_X._core import ...` call sites need no change.

    JIUWEN_AGENT_CORE_BACKEND=python  (default) → import openjiuwen.*       (pure-Python core)
    JIUWEN_AGENT_CORE_BACKEND=rust                → import openjiuwenrust.*  (Rust core via PyO3)

(HUPII_AGENT_CORE_BACKEND is accepted as a backward-compat alias.)

The symbol names are identical in both namespaces — that parity is enforced
by the openjiuwenrust pure-Python shell tree (the mirrored `.py` forwarders)
+ the PyO3 bridges (`A2aServer`, `A2aClient`, `McpClient`, ...). So agent
business logic is untouched; only the import source switches.

Backend resolution order:
  1. ModelConfig.agent_core_backend (set from env/config.yaml by src.config)
  2. env var JIUWEN_AGENT_CORE_BACKEND directly (HUPII_ alias as fallback)
  3. "python" (zero-regression default)

This module exports the UNION of all symbols any agent uses (31 symbols).
Under the rust backend that means each agent's _core ends up importing some
submodules it doesn't strictly need (e.g. sa pulls A2AServer/McpServerConfig,
nav/pc pull SysOperation) — accepted trade-off for a single facade. The
a2a-sdk / mcp lazy-decoupling (function-scope imports in a2a_tool.py /
mcp_tools.py) is independent of this and unaffected.
"""
import importlib
import os
import sys

__all__ = [
    # core.runner (Runner always; RunnerConfig/CheckpointerConfig resolved
    # per-backend below — see the conditional block)
    "Runner", "RunnerConfig", "CheckpointerConfig",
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
    # core.single_agent.schema.agent_result (nav/pc)
    "AgentResult", "Artifact", "Part",
    # core.foundation.tool(.base / .function.function) — tool builders MUST
    # import these from here, not `openjiuwen.core.foundation.tool.base`, so the
    # card/local-function resolve to the rust pyclasses under the rust backend
    # (else `ability_manager.add(tool.card)` rejects the pure-python card with
    # `TypeError: 'ToolCard' object cannot be converted to 'ToolCard'`).
    "Tool", "ToolCard", "LocalFunction",
    # core.foundation.tool.mcp.client.sse_client (nav/pc)
    "McpServerConfig",
    # core.common.exception.codes / core.common.exception.errors
    "StatusCode", "build_error",
    # core.sys_operation (sa)
    "SysOperation", "SysOperationCard", "OperationMode", "LocalWorkConfig",
    # core.sys_operation.cwd (sa)
    "get_cwd",
    # extensions.a2a.a2a_server (nav/pc)
    "A2AServer",
    # extensions.a2a.a2a_transformer (sa)
    "A2ATransformer",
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


# ── Re-export the union of symbols any agent uses ──
_runner = _import("core.runner")
Runner = _runner.Runner

# RunnerConfig + CheckpointerConfig: under the rust backend
# `openjiuwenrust.core.runner` is a facade that re-exports both alongside Runner;
# under the python backend `openjiuwen.core.runner` is just a package with no
# re-exports — RunnerConfig lives in core.runner.runner_config and
# CheckpointerConfig in core.session.checkpointer.checkpointer. Resolve
# per-backend so both backends work.
if AGENT_CORE_BACKEND == "rust":
    RunnerConfig = _runner.RunnerConfig
    CheckpointerConfig = _runner.CheckpointerConfig
else:
    _runner_cfg_mod = _import("core.runner.runner_config")
    RunnerConfig = _runner_cfg_mod.RunnerConfig
    _checkpointer_mod = _import("core.session.checkpointer.checkpointer")
    CheckpointerConfig = _checkpointer_mod.CheckpointerConfig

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
# same names; bind from .base for identity stability.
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

# sa-only: SysOperation family + get_cwd (core.sys_operation.*). Under rust
# these resolve to the openjiuwenrust mirror; under python to openjiuwen's.
_sysop_mod = _import("core.sys_operation")
SysOperation = _sysop_mod.SysOperation
SysOperationCard = _sysop_mod.SysOperationCard
OperationMode = _sysop_mod.OperationMode
LocalWorkConfig = _sysop_mod.LocalWorkConfig

_cwd_mod = _import("core.sys_operation.cwd")
get_cwd = _cwd_mod.get_cwd

# A2A server (nav/pc): under the rust backend this resolves to the Rust-backed
# PyO3 A2aServer shim (openjiuwenrust/extensions/a2a/a2a_server.py) that drives
# the axum server + calls back into the python invoke/stream handlers; under
# python it is the pure-python uvicorn A2AServer. Same ctor signature.
_a2a_server_mod = _import("extensions.a2a.a2a_server")
A2AServer = _a2a_server_mod.A2AServer

# A2A transformer (sa): under the rust backend this resolves to the
# self-contained Rust-core-backed A2ATransformer
# (openjiuwenrust/extensions/a2a/a2a_transformer.py) — no forward to the
# pure-Python openjiuwen A2A stack (a2a-sdk/protobuf) anymore; the Rust core's
# built-in A2A client (openjiuwenrust._rust.A2aClient) backs it. Under python it
# still resolves to openjiuwen's A2ATransformer. On rust the hot path
# (rust_a2a_tool) builds request JSON / consumes events directly; this symbol is
# imported for parity.
_a2a_mod = _import("extensions.a2a.a2a_transformer")
A2ATransformer = _a2a_mod.A2ATransformer
