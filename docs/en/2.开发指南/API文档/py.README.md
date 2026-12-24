# Python binding API (openjiuwen_py)

[Back to the API documentation index](Readme.md)

Source: `crates/ffi/py` (PyO3 0.22, `extension-module`). The Python package is `openjiuwen_py` and the native module is `openjiuwen_py._rust`; the Python layer lives in `crates/ffi/py/python/openjiuwen_py/`, the Rust bindings in `crates/ffi/py/src/`.

## Build and test

```bash
cd crates/ffi/py
maturin develop                 # add PYO3_USE_ABI3_FORWARD_COMPATIBILITY=1 on Python 3.14
python -m pytest -q             # tests live in crates/ffi/py/tests/
```

PyO3 is built with `extension-module`, so `cargo test -p openjiuwen-py` fails to link; use `maturin develop` plus pytest.

## Import paths

| Path | Contents |
| --- | --- |
| `openjiuwen_py.tool` | Authoritative tool path: `Tool` / `ToolCard` / `LocalFunction` / `ToolOutput` / `ToolExposure` |
| `openjiuwen_py.model` | `Model` / `BaseModelClient` / message and config types / model client registration |
| `openjiuwen_py.single_agent` | `ReActAgent` / `ReActAgentConfig` / `AbilityManager` / `AgentRail` / `AgentCallbackManager` / `AgentCallbackContext` / `AbortError` / the `rail` decorator / `AgentCard` / event and payload types |
| `openjiuwen_py.session` | [`Session` / `create_agent_session` / `CheckpointerFactory` / `Checkpointer` / `OutputSchema` / `StreamMode`](py/single_agent.README.md) |
| `openjiuwen_py.common` | `LogManager` / `Logger` / `llm_logger` / `configure_log_config` / `get_log_config_snapshot` / `get_client_registry` / `BaseError` |
| `openjiuwen_py.context` | `ContextEngine` / `ModelContext` / `ContextProcessor` / `ContextWindow` |
| `openjiuwen_py.runner` | Compatibility re-exports of the tool types plus `LegacyTool` / `LegacyToolCard` / `LegacyLocalFunction` |

`openjiuwen_py.single_agent.rail` is a **decorator function**, not a submodule (the implementation lives in `single_agent/callbacks.py`).

## Async and threading conventions

- Tokio runs model invocations, stream pulls, `ModelContext.add_messages` and `CoreCallbackManager.execute_async`. Each call binds the running Python loop when awaited and delivers results via `call_soon_threadsafe`.
- Rust → Python coroutines are scheduled on the caller loop (`asyncio.run_coroutine_threadsafe` + `add_done_callback`); no temporary loop is created, and timeouts / cancellation cancel the Python future.
- `tokio::spawn` inside core loses the caller loop; the binding then **explicitly falls back** to a dedicated loop and emits a one-time `RuntimeWarning` (never a silent downgrade).
- When a tool or model stream on a dedicated loop ends or chunk processing fails, the bridge waits for `aclose()` and loop shutdown before reporting completion or failure. Cleanup continues in the background on timeout or cancellation. On a caller-owned loop, the bridge schedules cleanup and leaves loop management to the caller.
- During normal Python interpreter shutdown the binding waits up to two seconds for dedicated loop workers to finish. Cleanup beyond that deadline is not guaranteed.
- Synchronous entry points remain available as `*_sync` methods or `openjiuwen_py._rust.*`.

## Module index

| Module | Capabilities | Entry |
| --- | --- | --- |
| tool | Tool subclassing, ToolCard, LocalFunction, ToolOutput | [tool](py/tool.README.md) |
| model | Model invoke / stream, custom model clients, messages and configs | [model](py/model.README.md) |
| single_agent | rail registration and dispatch, callback context, rail decorator, AbortError | [single_agent](py/single_agent.README.md) |
| common | Logging (LogManager / Logger / llm_logger), client registry | [common](py/common.README.md) |
| context | ContextEngine, ModelContext (async message read/write) | [context](py/context.README.md) |

## Current boundaries

- Not implemented: DeepAgent / harness (`create_deep_agent`, `SubAgentConfig`, `SkillUseRail` are intentionally not exposed by `openjiuwen_py`).
- Wired end-to-end with core: `ReActAgent`, `ReActAgentConfig`, `AbilityManager`, async `Session` / `create_agent_session`, log configuration snapshots (`configure_log_config` / `get_log_config_snapshot`), `Model._client`, `Model.invoke(output_parser=...)`, `ToolCard.parallel_safe`, and `ModelClientConfig` (`use_shared_llm_http_client`, `stream_first_chunk_timeout`, `stream_idle_timeout`).
- No new production third-party dependencies; `crates/core/src/common/logging.rs` remains untouched.

## Compatibility notes

- `openjiuwen_py.tool` is the authoritative tool path; `openjiuwen_py.runner` re-exports the same objects and keeps the old Rust classes as `Legacy*`.
- `openjiuwen_py.model.Model` is the Python facade; the old Rust class is `model.RustModel` (`_rust.Model` is unchanged).
- Use `await agent.invoke(...)` or `async for frame in agent.stream(...)` with a stateful `single_agent.ReActAgent` to retain the model, tools and rails attached to the instance. The synchronous `Runner.run_agent` and `Runner.resource_mgr.add_agent` interfaces accept legacy `runner.ReActAgent` handles. They cannot take a stateful instance directly.
