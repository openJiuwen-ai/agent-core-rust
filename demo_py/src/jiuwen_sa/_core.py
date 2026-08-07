"""Unified core import facade for jiuwen_sa — picks `openjiuwen` or `openjiuwenrust`.

This is the single switch-point for the jiuwen_sa kernel backend:

    JIUWEN_AGENT_CORE_BACKEND=python  (default) → import openjiuwen.*       (pure-Python core)
    JIUWEN_AGENT_CORE_BACKEND=rust                → import openjiuwenrust.*  (Rust core via PyO3)

(HUPII_AGENT_CORE_BACKEND is accepted as a backward-compat alias.)

Every jiuwen_sa module that previously did `from openjiuwen.X.Y import Z`
instead does `from .._core import Z` (or `from src.jiuwen_sa._core import Z`).
The symbol names are identical in both namespaces — that parity is enforced by
the openjiuwenrust pure-Python shell tree (block 1) + PyO3 class bridging
(blocks 2-3). So jiuwen_sa's business logic is untouched; only the import
source switches.

Backend resolution order:
  1. ModelConfig.agent_core_backend (set from env/config.yaml by src.config)
  2. env var JIUWEN_AGENT_CORE_BACKEND directly (HUPII_ alias as fallback)
  3. "python" (zero-regression default)

We import ModelConfig lazily (only to read the resolved backend) and cache it,
so importing jiuwen_sa._core doesn't trigger a full config load on every import
(it's read once, the first time _core is imported). If config load fails (e.g.
missing .env), we fall back to the raw env var / "python".

The symbols re-exported below are exactly those jiuwen_sa imports (top-level +
in-function lazy imports) — see the inventory in
.claude/plans/openjiuwenrust_backend_switch.md (block 4). Adding a new
openjiuwen import in jiuwen_sa means adding it here too.
"""
import importlib
import os
import sys

__all__ = [
    # core.runner (RunnerConfig + CheckpointerConfig live in the same
    # openjiuwenrust.core.runner facade module; the python openjiuwen layout
    # splits them across core.runner.runner_config / core.session.checkpointer,
    # but both resolve to the same facade under the rust backend)
    "Runner", "RunnerConfig", "CheckpointerConfig",
    # core.single_agent.schema.agent_card
    "AgentCard",
    # core.single_agent.agents.react_agent
    "ReActAgent", "ReActAgentConfig",
    # core.sys_operation
    "SysOperation", "SysOperationCard", "OperationMode", "LocalWorkConfig",
    # core.session.stream (and core.session.stream.base)
    "OutputSchema",
    # core.foundation.llm
    "UserMessage", "AssistantMessage",
    # core.session.agent
    "create_agent_session",
    # core.single_agent.rail.base
    "AgentRail",
    # core.controller.schema.task
    "TaskStatus",
    # core.foundation.tool(.base)
    "Tool", "ToolCard",
    # core.foundation.tool.function.function
    "LocalFunction",
    # core.common.exception.codes
    "StatusCode",
    # core.common.exception.errors
    "build_error",
    # core.sys_operation.cwd
    "get_cwd",
    # extensions.a2a.a2a_transformer
    "A2ATransformer",
    # the resolved backend itself (handy for diagnostics)
    "AGENT_CORE_BACKEND",
]


def _resolve_backend() -> str:
    """Determine the kernel backend: 'python' or 'rust'.

    Prefer ModelConfig's resolved value (honors config.yaml + env + validation);
    fall back to the raw env var; finally 'python'.
    """
    # 1. Try ModelConfig (validates + normalizes). Wrapped in try/except so a
    #    broken config.yaml/.env never blocks jiuwen_sa import.
    #
    #    Try BOTH import paths so config.yaml's agent_core_backend is honored
    #    regardless of how jiuwen_sa is launched:
    #      - `src.config` - web-app launch (`python -m src.web.app`, cwd on
    #        sys.path, `src` is a namespace package).
    #      - `config` - standalone use / PYTHONPATH=src.
    #    Both resolve the same config.yaml, so the result is consistent.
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
    # 2. Raw env var: JIUWEN_AGENT_CORE_BACKEND preferred, HUPII_ alias fallback.
    raw = (os.getenv("JIUWEN_AGENT_CORE_BACKEND")
           or os.getenv("HUPII_AGENT_CORE_BACKEND", "python")).strip().lower()
    if raw in ("python", "rust"):
        return raw
    # 3. Default
    return "python"


AGENT_CORE_BACKEND = _resolve_backend()
_NS = "openjiuwenrust" if AGENT_CORE_BACKEND == "rust" else "openjiuwen"


def _import(subpath: str):
    """Import `<_NS>.<subpath>` and return the module object."""
    return importlib.import_module(f"{_NS}.{subpath}")


# ── Re-export every symbol jiuwen_sa uses ──
# Each line: import the submodule, bind its names into this module's namespace.
_runner = _import("core.runner")
Runner = _runner.Runner
RunnerConfig = _runner.RunnerConfig
CheckpointerConfig = _runner.CheckpointerConfig

_agent_card_mod = _import("core.single_agent.schema.agent_card")
AgentCard = _agent_card_mod.AgentCard

_react_mod = _import("core.single_agent.agents.react_agent")
ReActAgent = _react_mod.ReActAgent
ReActAgentConfig = _react_mod.ReActAgentConfig

_sysop_mod = _import("core.sys_operation")
SysOperation = _sysop_mod.SysOperation
SysOperationCard = _sysop_mod.SysOperationCard
OperationMode = _sysop_mod.OperationMode
LocalWorkConfig = _sysop_mod.LocalWorkConfig

# rails.py imports OutputSchema from core.session.stream.base; agent.py from
# core.session.stream. Both expose the same class (the stream package re-exports
# base.OutputSchema). Import from .base (the canonical definition) so the
# identity is stable regardless of which path a caller used.
_stream_base = _import("core.session.stream.base")
OutputSchema = _stream_base.OutputSchema

_llm_mod = _import("core.foundation.llm")
UserMessage = _llm_mod.UserMessage
AssistantMessage = _llm_mod.AssistantMessage

_session_agent = _import("core.session.agent")
create_agent_session = _session_agent.create_agent_session

_rail_base = _import("core.single_agent.rail.base")
AgentRail = _rail_base.AgentRail

_task_mod = _import("core.controller.schema.task")
TaskStatus = _task_mod.TaskStatus

# mcp_tools.py imports from core.foundation.tool (the package __init__, which
# re-exports Tool/ToolCard from .base); others import from .base directly. Both
# resolve to the same classes. Bind from .base for identity stability.
_tool_base = _import("core.foundation.tool.base")
Tool = _tool_base.Tool
ToolCard = _tool_base.ToolCard

_func_mod = _import("core.foundation.tool.function.function")
LocalFunction = _func_mod.LocalFunction

_codes_mod = _import("core.common.exception.codes")
StatusCode = _codes_mod.StatusCode

# build_error lives in core.common.exception.errors. Under the rust backend
# this resolves to openjiuwenrust.core.common.exception.errors.build_error
# (pure-Python mirror); under python to openjiuwen's. Exposed so the
# ephemeral_stdio_mcp_tool can `from src.jiuwen_sa._core import build_error`
# instead of importing openjiuwen directly (keeps the openjiuwen package
# removable).
_errors_mod = _import("core.common.exception.errors")
build_error = _errors_mod.build_error

_cwd_mod = _import("core.sys_operation.cwd")
get_cwd = _cwd_mod.get_cwd

# A2A transformer: under the rust backend this resolves to the self-contained
# Rust-core-backed A2ATransformer (see
# openjiuwenrust/extensions/a2a/a2a_transformer.py) — no forward to the
# pure-Python openjiuwen A2A stack (a2a-sdk/protobuf) anymore; the Rust core's
# built-in A2A client (openjiuwenrust._rust.A2aClient) backs it. Under python it
# still resolves to openjiuwen's A2ATransformer. Note: on rust the hot path
# (rust_a2a_tool) builds request JSON / consumes events directly; this symbol is
# imported for parity.
_a2a_mod = _import("extensions.a2a.a2a_transformer")
A2ATransformer = _a2a_mod.A2ATransformer


# Diagnostics: print once on import which backend is active (debug logs stay in
# code; toggled by log level, never deleted — see dev-debug-logging-principle).
if os.getenv("JIUWEN_LOG_LEVEL") or os.getenv("HUPII_LOG_LEVEL", "INFO").upper() == "DEBUG" or \
   os.getenv("JIUWEN_SA_DEBUG_BACKEND") or os.getenv("HUPII_SA_DEBUG_BACKEND"):
    print(f"[jiuwen_sa._core] backend={AGENT_CORE_BACKEND} ns={_NS}", file=sys.stderr)
