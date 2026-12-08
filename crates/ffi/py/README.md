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
│   ├── a2a/__init__.py      ↔ src/a2a.rs
│   ├── common/__init__.py   ↔ src/common.rs
│   ├── context/__init__.py  ↔ src/context.rs
│   ├── graph/__init__.py    ↔ src/graph.rs
│   ├── memory/__init__.py   ↔ src/memory.rs
│   ├── model/__init__.py    ↔ src/model.rs
│   ├── multi_agent/__init__.py ↔ src/multi_agent.rs
│   ├── react/__init__.py    ↔ src/react.rs
│   ├── runner/__init__.py   ↔ src/runner.rs
│   ├── session/__init__.py  ↔ src/session.rs
│   ├── store/__init__.py    ↔ src/store.rs
│   ├── sysop/__init__.py    ↔ src/sysop.rs
│   ├── tool/__init__.py     ↔ src/tool.rs
│   └── workflow/__init__.py ↔ src/workflow.rs
└── src/
    ├── lib.rs        # module registration
    ├── runtime.rs    # process-wide tokio runtime
    ├── a2a.rs        # A2A client + server adapter
    ├── common.rs     # logging context, task manager, build_error
    ├── context.rs    # request_usage_from_metadata
    ├── graph.rs      # create_state / create_serializer
    ├── memory.rs     # memory graph prompt helpers
    ├── model.rs      # Model handle, provider normalization / settings JSON
    ├── multi_agent.rs# extract_handoff_signal / make_team_session
    ├── react.rs      # interrupt answer helpers
    ├── runner.rs     # remote-client registry
    ├── session.rs    # session creation / checkpoint keys / current session
    ├── store.rs      # query DSL AST + checkpoint access
    ├── sysop.rs      # isolation key template
    ├── tool.rs       # client tool detection / output normalization
    └── workflow.rs   # workflow key
```

## Build

```bash
cd crates/ffi/py
PYO3_USE_ABI3_FORWARD_COMPATIBILITY=1 maturin develop
```

`PYO3_USE_ABI3_FORWARD_COMPATIBILITY=1` is required on Python 3.13+ because the
workspace pins PyO3 0.20 (max supported 3.12). The extension is built against
the stable ABI, which Python 3.13/3.14 can load. If the workspace moves to a
newer PyO3, this flag can be dropped.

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

- all 12 subpackages import (`common` … `workflow`)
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
| common | `get/set_member_id`, `get/set_session_id`, `get/set_task_group`, `get_current_task_id`, `print_task_tree`, `build_error`, `create_task`, `get_task`, `list_tasks`, `get_task_manager`, `get_client_registry`, `get_connector_pool_manager`, `get_http_session_manager`, `create_log_event`, `sanitize_event_for_logging`, `validate_event`, `invocation_log_scope`, `normalize_run_context` |
| store | `eq`, `ne`, `gt`, `gte`, `lt`, `lte`, `in_list`, `is_null`, `is_not_null`, `json_key`, `array_index`, `filter_user`, `wildcard_match`, `chain_filters`, `checkpoint_get_default`, `create_vector_store`, `register_vector_store`, `register_milvus_support`, `register_database_query_language` |
| memory | `ensure_valid_language`, `format_relation_definitions`, `get_formatting_kwargs` |
| multi-agent | `extract_handoff_signal`, `make_team_session` |
| workflow | `generate_workflow_key` |
| model | `Model`, `init_model`, `create_model_client`, `normalize_provider`, `is_openai_account_provider`, `load_settings_json`, `save_settings_json`, `normalize_model_client_config`, `format_provider_exception`, `summarize_provider_error_text`, `build_headers`, `build_request_body`, `convert_messages`, `convert_tools`, `iter_sse_events`, `message_from_stream_chunk`, `parse_response`, `parse_sse_block`, `raise_for_http_error` |
| react-agent | `is_approval_kind`, `interrupt_answer`, `interrupt_kind_of`, `pending_interrupts`, `match_answers`, `current_termination_reason`, `termination_reason_of` |
| tool | `is_client_tool`, `default_client_output` |
| graph | `create_state`, `create_serializer` |
| context | `request_usage_from_metadata`, `mark/clear/resolve_cancellation_cause`, `build_single_reinjected_state_message`, and the 7 individual reinjection builders |
| sys-operation | `generate_isolation_key_template`, `kill_shell_processes_for_session`, `build_adx_shared_scope_key` |
| runner | `create_remote_client`, `register_remote_client`, `remote_client_start`, `remote_client_invoke`, `remote_client_stop`, `serialize_message_to_stream`, `deserialize_message_from_stream` |
| a2a | `A2aClient`, `A2aServerAdapter`, `create_a2a_remote_client`, `create_a2a_server_adapter` |

Notes on the handle-style bindings:

- `create_model_client` returns a `Model` handle (the Python function returns a
  `BaseModelClient`); `Model.invoke(model_name, messages_json)` is the callable
  surface.
- `register_remote_client` records a protocol config used by
  `create_remote_client`; registering a *new provider type* still requires a
  Rust `RemoteClientProvider`.
- `A2aServerAdapter.start()` serves via `RustA2aExecutor`, which resolves agent
  ids from the core registry.

The Python layer additionally provides:

- `QueryExpr` with `&`, `|`, `~`, `to_expr()` over the Rust JSON AST.
- `with_session` / `with_session_for_class` context/decorator forms.
- `standalone_invoke_context` / `standalone_stream_context` async context managers.
- `tool`, `rail`, `workflow_provider` decorators (metadata parity).
- `VersioningManager` (in-memory snapshot backend), the cancellation-cause
  registry, the reinjection builders, the log-event helpers, and the
  vector/query-language registries.

### Phase 1 simplifications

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
(empty relation set), `model.create_model_client` (returns a `Model` handle),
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

### Parity tiers

Counting 164 comparable Python interfaces (170 minus the 6 not applicable):

- **Functional parity**: 80 / 164 = 48.8% (core 56 + 24 full FFI bindings).
- **Simplified but usable**: 44 / 164 = 26.8%.
- **Usable total**: 124 / 164 = 75.6%.
- **Not implemented**: 40 / 164 = 24.4% (Phase 2, core-first).
- **Not applicable**: 6 (excluded).

## Deferred

### Phase 0 — needs additive core re-exports (14)

- session tracer decorators 3 + session utils 4
- runner callback 2 + server adapter 2 + dmq serializer 2
- workflow `execute_single_component` 1

### Phase 2 — needs core implementation first (40)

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
