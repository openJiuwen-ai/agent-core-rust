# openjiuwen-py (`crates/ffi/py`)

Python (PyO3) bindings for `openjiuwen-core`. This is the `ffi/py` layer from
the API comparison: it exposes Rust-core capabilities that the Python package
`openjiuwen.core` provides as module-level functions.

## Layout

```text
crates/ffi/py/
├── Cargo.toml
├── pyproject.toml
├── python/openjiuwen_py/
│   ├── __init__.py          # re-exports every subpackage
│   ├── _bridge.py           # asyncio helpers for Tokio tasks and fallback loops
│   ├── _types.py            # shared JSON normalization helpers
│   ├── a2a/__init__.py      ↔ src/a2a.rs
│   ├── common/__init__.py   ↔ src/common.rs
│   ├── context/__init__.py  ↔ src/context.rs
│   ├── graph/__init__.py    ↔ src/graph.rs
│   ├── memory/__init__.py   ↔ src/memory.rs
│   ├── model/__init__.py    ↔ src/model.rs
│   ├── model/base.py        # Model facade + BaseModelClient
│   ├── model/types.py       # messages / configs / usage
│   ├── multi_agent/__init__.py ↔ src/multi_agent.rs
│   ├── react/__init__.py    ↔ src/react.rs
│   ├── runner/__init__.py   ↔ src/runner.rs
│   ├── session/__init__.py  ↔ src/session.rs
│   ├── single_agent/callbacks.py # AgentRail / AgentCallbackManager / rail()
│   ├── single_agent/react_agent.py # ReActAgent, ReActAgentConfig and AbilityManager
│   ├── single_agent/types.py     # AgentCallbackEvent / AgentCard / event inputs
│   ├── store/__init__.py    ↔ src/store.rs
│   ├── sysop/__init__.py    ↔ src/sysop.rs
│   ├── tool/base.py         # Tool / ToolCard / LocalFunction (pure Python)
│   ├── tool/types.py        # ToolOutput
│   ├── tool/__init__.py     ↔ src/tool.rs (plus the pure-Python tool layer)
│   └── workflow/__init__.py ↔ src/workflow.rs
├── tests/                   # pytest suites grouped by behavior
└── src/
    ├── lib.rs        # module registration
    ├── runtime.rs    # process-wide tokio runtime
    ├── agent.rs      # stateful ReActAgent and session-backed streams
    ├── a2a.rs        # A2A client + server adapter
    ├── bridge.rs     # caller-loop binding, Rust → Python coroutine bridge
    ├── errors.rs     # Python exceptions and per-call ownership
    ├── common.rs     # logging context, task manager, build_error
    ├── context.rs    # ModelContext / ContextEngine, usage metadata
    ├── graph.rs      # create_state / create_serializer
    ├── memory.rs     # memory graph prompt helpers
    ├── model.rs      # Model handle, invoke/stream, provider normalization
    ├── model_bridge.rs # custom model client → core models-custom SPI
    ├── multi_agent.rs# extract_handoff_signal / make_team_session
    ├── rail_bridge.rs# Python AgentRail → core AgentRail (+ CoreCallbackManager)
    ├── react.rs      # interrupt answer helpers
    ├── runner.rs     # remote-client registry, resource manager, Python tools
    ├── session.rs    # session creation / checkpoint keys / current session
    ├── store.rs      # query DSL AST + checkpoint access
    ├── sysop.rs      # isolation key template
    ├── tool.rs       # client tool detection / output normalization
    ├── tool_bridge.rs# Python Tool / LocalFunction → core Tool
    └── workflow.rs   # workflow key
```

## Build

```bash
cd crates/ffi/py
PYO3_USE_ABI3_FORWARD_COMPATIBILITY=1 maturin develop
```

`PYO3_USE_ABI3_FORWARD_COMPATIBILITY=1` is required on Python 3.14 because the
workspace pins PyO3 0.22 (max supported 3.13). The extension is built against
the stable ABI, which Python 3.14 can load. PyO3 0.24+ supports 3.14 natively;
upgrade before dropping the flag.

### Windows runtime note (verified locally)

`maturin develop` built a `cp314` wheel and installed it into `.venv`. The
extension was linked with the gnullvm toolchain, so the Windows loader needs:

- `python3.dll` — the stable-ABI forwarder from the CPython install
- `libunwind.dll` — from the llvm-mingw `bin` directory

For the local venv both were copied next to `_rust*.pyd` (they are
gitignored). For distribution, choose one:

1. add the llvm-mingw `bin` directory to `PATH` before starting Python, or
2. build with the MSVC toolchain (no `libunwind.dll` dependency), or
3. bundle the two DLLs into the wheel.

Without one of these, `import openjiuwen_py` fails with
`ImportError: DLL load failed while importing _rust`.

### Runtime smoke test

Verified with `cp314` on Windows:

- all 16 subpackages import (`a2a` … `workflow`)
- session create/bind/clear, checkpoint keys
- query DSL `&`, `|`, `~` and `to_json`
- interrupt answer/kind/pending/match
- graph state, sysop isolation key, client-tool detection
- provider normalization, memory language validation
- context usage metadata, workflow key, handoff extraction


## Implemented

| Area | Functions |
| --- | --- |
| session | `create_agent_session`, `create_workflow_session`, `create_agent_team_session`, `get_current_session`, `with_session`, `clear_current_session`, `build_key`, `build_key_with_namespace`, `VersioningConfig`, `VersioningManager`, `for_session`, `build_backend` |
| common | `Logger` (`%` formatting / `exc_info` / `exception()`), `LogManager` (same-name cache + `reset`), `llm_logger`, `ClientRegistry` (`register` / `unregister` / `register_class` / `list_clients`), `get/set_member_id`, `get/set_session_id`, `get/set_task_group`, `get_current_task_id`, `print_task_tree`, `build_error`, `create_task`, `get_task`, `list_tasks`, `get_task_manager`, `get_client_registry`, `get_connector_pool_manager`, `get_http_session_manager`, `create_log_event`, `sanitize_event_for_logging`, `validate_event`, `invocation_log_scope`, `normalize_run_context` |
| store | `eq`, `ne`, `gt`, `gte`, `lt`, `lte`, `in_list`, `is_null`, `is_not_null`, `json_key`, `array_index`, `filter_user`, `wildcard_match`, `chain_filters`, `checkpoint_get_default`, `create_vector_store`, `register_vector_store`, `register_milvus_support`, `register_database_query_language` |
| memory | `ensure_valid_language`, `format_relation_definitions`, `get_formatting_kwargs` |
| multi-agent | `extract_handoff_signal`, `make_team_session` |
| workflow | `generate_workflow_key` |
| model | async `Model` facade (`invoke` / `stream`), `RustModel` (synchronous legacy handle), `BaseModelClient` + `register_model_client` / `unregister_model_client` / `clear_model_clients` / `list_model_clients` / `resolve_model_client`, `ModelClientConfig`, `ModelRequestConfig`, message types, `init_model`, `create_model_client`, `normalize_provider`, `is_openai_account_provider`, `load_settings_json`, `save_settings_json`, `normalize_model_client_config`, `format_provider_exception`, `summarize_provider_error_text`, `build_headers`, `build_request_body`, `convert_messages`, `convert_tools`, `iter_sse_events`, `message_from_stream_chunk`, `parse_response`, `parse_sse_block`, `raise_for_http_error` |
| react-agent | `is_approval_kind`, `interrupt_answer`, `interrupt_kind_of`, `pending_interrupts`, `match_answers`, `current_termination_reason`, `termination_reason_of` |
| tool | `Tool`, `ToolCard`, `LocalFunction`, `ToolOutput`, `ToolExposure`, `tool`, `is_client_tool`, `default_client_output` |
| graph | `create_state`, `create_serializer` |
| context | `ModelContext` facade (`await add_messages` / `get_messages` returning message objects, `*_sync` entries), `ContextEngine` facade, `RustModelContext` / `RustContextEngine`, `request_usage_from_metadata`, `mark/clear/resolve_cancellation_cause`, `build_single_reinjected_state_message`, and the 7 individual reinjection builders |
| sys-operation | `generate_isolation_key_template`, `kill_shell_processes_for_session`, `build_adx_shared_scope_key` |
| runner | `create_remote_client`, `register_remote_client`, `remote_client_start`, `remote_client_invoke`, `remote_client_stop`, `serialize_message_to_stream`, `deserialize_message_from_stream` |
| single_agent | `ReActAgent`, `ReActAgentConfig`, `AbilityManager`, `AgentRail`, `AgentCallbackManager`, `AgentCallbackContext`, `AgentCallbackEvent`, `AgentCard`, `InvokeInputs` / `ModelCallInputs` / `ToolCallInputs`, `AbortError`, `rail()`; core-driven dispatch via `openjiuwen_py._rust.CoreCallbackManager` (`register_rail` / `execute` / `execute_async` / `clear` / `has_hooks` / `unregister_rail`) |
| a2a | `A2aClient`, `A2aServerAdapter`, `create_a2a_remote_client`, `create_a2a_server_adapter` |

Notes on the handle-style bindings:

- `openjiuwen_py.model.Model` is the openjiuwen-shaped facade: `async invoke` /
  `async stream`, with requests and stream pulls scheduled on Tokio.
  `init_model` and `create_model_client` return the synchronous
  `openjiuwen_py.model.RustModel` handle. Call its
  `invoke(model_name, messages_json)` method without `await`.
- `register_model_client` stores Python clients in an FFI routing table and
  maps them onto the core `models-custom` SPI; the core handler is registered
  per-`Model` `client_id` and unregistered as soon as the model is built, so
  instances stay isolated without leaking global references.
- `register_remote_client` records a protocol config used by
  `create_remote_client`; registering a *new provider type* still requires a
  Rust `RemoteClientProvider`.
- `A2aServerAdapter.start()` serves via `RustA2aExecutor`, which resolves agent
  ids from the core registry.

The Python layer additionally provides:

- `openjiuwen_py.tool.Tool` / `ToolCard` / `LocalFunction` / `ToolOutput` (pure
  Python base classes; the Rust `PyToolBridge` adapts them to core `Tool` only
  when they are registered).
- `openjiuwen_py.single_agent`: `AgentRail`, `AgentCallbackManager`,
  `AgentCallbackContext`, `AgentCallbackEvent`, `AbortError` and the `rail()`
  decorator. Hooks are dispatched either by the pure-Python manager or, on the
  core-driven path, by `openjiuwen_py._rust.CoreCallbackManager` (use
  `execute_async` there — see "Async protocol" below).
- `QueryExpr` with `&`, `|`, `~`, `to_expr()` over the Rust JSON AST.
- `with_session` / `with_session_for_class` context/decorator forms.
- `standalone_invoke_context` / `standalone_stream_context` async context managers.
- `tool`, `rail`, `workflow_provider` decorators (metadata parity).
- `VersioningManager` (in-memory snapshot backend), the cancellation-cause
  registry, the reinjection builders, the log-event helpers, and the
  vector/query-language registries.

### Python-side implementations

These interfaces are implemented in the FFI Python layer with Python-native
semantics; the Rust core has no equivalent yet:

- `VersioningManager` / `build_backend` — in-memory backend, not the jsonl/kv
  persistence used by the Python package.
- HTTP helpers (`get_client_registry`, connector pools, session manager) —
  `urllib` based, not the httpx connection pool.
- Reinjection builders — simplified content extraction (tool messages and
  session-state fields), not the full round/compression parser.
- Model request helpers — the Responses-shaped mapping is implemented, but the
  Python request sanitizer/fingerprint hooks are not duplicated.

Earlier bindings with simplified semantics: `common.build_error` (JSON error
document, not the full StatusCode mapping), `memory.format_relation_definitions`
(empty relation set), `model.create_model_client` (returns a synchronous `RustModel` handle),
`runner.register_remote_client` (config registry, not a provider type), and
`tool.default_client_output` (content/data mapping only).

### Not implemented by design

These Python APIs are deprecated or have no meaningful FFI-side implementation,
so they are deliberately **not** bound (no raising stubs):

- `application.create_llm_agent` / `create_llm_agent_config` — deprecated legacy
  application layer; core intentionally does not port it.
- `react_agent.create_react_agent_config` — deprecated legacy config builder.
- `context.activate` / `deactivate` — needs the Python processor registry; an
  FFI-side set would have no effect.
- `sys_operation.delete_adx_sandbox` — needs a real ADX provider; an FFI-only
  registry would be a no-op.

For the historical parity counts, see the 2026-12-09 interface-alignment
workbook. The [deferred interfaces](#deferred) are grouped by the Core changes
they require.

## Async protocol

`ReActAgent.invoke`, `Model.invoke`, stream pulls, `ModelContext.add_messages` and
`CoreCallbackManager.execute_async` run on Tokio. Each call captures the
running Python loop when awaited. Tokio delivers the result through
`call_soon_threadsafe`, so hooks can use the default Python executor while
the outer call waits. Ordinary async conversions abort the Tokio task on
Python cancellation. ReAct uses a cancellation token and runs invocation
cleanup before releasing the session. Closing a stream also signals its
producer.

Rust submits Python coroutines with `_bridge.schedule_on_loop`, preserving
the caller's event loop and context variables. A completion callback sends
the result through a Tokio oneshot channel. Dropping the Rust future requests
cancellation of the coroutine. Blocking code may continue running, and
cancellation cannot undo external effects.

Each agent invocation and standalone model request owns its Python exceptions.
A model stream keeps its own exception until the consumer reads it or closes
the stream. Other calls without an owner use a bounded fallback queue.
The diagnostic `pending_python_exceptions()` counts active and queued exceptions.

When there is no caller loop, the bridge emits a one-time `RuntimeWarning`
and uses a dedicated loop. Objects bound to another loop cannot be used there.

Consequences worth knowing when consuming the binding:

- **Async hooks only call async entries.** Hook coroutines run on the caller
  loop; the synchronous `*_sync` / `execute` / `RustModel.invoke` entries
  `block_on` there and deadlock when nested.
- **Each generator stays on one loop.** When a tool or model stream finishes
  or chunk processing fails on a dedicated loop, the bridge waits for
  `aclose()` and loop shutdown before reporting the outcome. On timeout or
  cancellation, cleanup continues in the background. On a caller-owned loop,
  `GeneratorGuard` schedules cleanup and leaves the loop running. At normal
  interpreter shutdown the binding waits up to two seconds for dedicated
  loop workers to finish.
- **Rust logging is opt-in.** Importing the package installs no backend; set
  `RUST_LOG` or call `openjiuwen_py.common.LogManager.initialize()`.

## Deferred

### Requires additional Core exports (14)

- session tracer decorators 3 + session utils 4
- runner callback 2 + server adapter 2 + dmq serializer 2
- workflow `execute_single_component` 1

### Requires Core implementation (40)

- **kv_cache 8** — implement `crates/core/src/kv_cache` (types/config/metadata,
  then runtime) and bind it; do not fake it in FFI.
- **context compression archive/recall 3** — needs core archive + retrieval.
- **model reasoning/routing 7** — needs a core model catalog/routing layer.
- **runner spawn 11** — subprocess protocol, health check, stdin/stdout loop.
- **retrieval 6** — ARCHITECTURE currently forbids the port; needs a decision.
- **security guardrails 2** — framework + built-in backends.
- **task-manager cancel 2** — `AsyncTaskManager` has no cancel API.
- **OTEL 1** — requires a telemetry dependency decision.

## Core change

`crates/core/src/session/mod.rs` now re-exports
`context_holder::{get_current_session, set_current_session, clear_current_session}`
so the FFI can bind the "current session" concept. This is additive and does
not change existing behavior.
