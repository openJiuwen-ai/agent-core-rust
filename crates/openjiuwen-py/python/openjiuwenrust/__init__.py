"""openjiuwenrust — Rust-backed openjiuwen core for jiuwen_sa.

This package mirrors the `openjiuwen.*` import tree so that jiuwen_sa can switch
backends by changing only the top-level namespace (`openjiuwen` ↔ `openjiuwenrust`).
The actual Rust core is exposed as the `_rust` extension module (built by maturin
via pyproject.toml `module-name = "openjiuwenrust._rust"`); submodules here just
re-export the Rust classes at the deep paths jiuwen_sa expects.

Status:
  - Block 1 (packaging): maturin + mirrored directory tree done.
  - Block 2 (non-subclass classes): Py prefix stripped via #[pyclass(name=...)]
    on all 19 classes; StatusCode has uppercase members + .code getter;
    UserMessage/AssistantMessage bridged (content kwarg ctor + getter/setter);
    Runner.resource_mgr is a #[classattr] (class-level instance, matches Python
    core's _ClassProperty so `Runner.resource_mgr.add_tool(...)` works without
    instantiation).
  - Block 3 (not yet done — route 3b): Tool/AgentRail ABC shells + Rust callback
    trampoline; LocalFunction (Tool subclass wrapping a sync Python func);
    SysOperation (contract differs from Rust SysOperationRuntime — needs a
    Python-shaped wrapper); create_agent_session + Session (inject_history path,
    deferred — not in main stream() flow); A2ATransformer (pure-Python fallback).
    These remain stubs raising NotImplementedError until block 3.
"""

__version__ = "0.1.0"
