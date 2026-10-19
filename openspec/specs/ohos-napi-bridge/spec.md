## ADDED Requirements

### Requirement: A new crates/openjiuwen-napi cdylib SHALL expose Rust core to HarmonyOS ArkTS via NAPI

A new crate `crates/openjiuwen-napi` (`crate-type = ["cdylib"]`, lib name `jiuwenrust_napi`) SHALL be added to the workspace. It SHALL depend on `openjiuwen-core` (path, `default-features = false`) and forward the `max_level_*` log-ceiling features (mirroring `crates/openjiuwen-jni/Cargo.toml`). It SHALL NOT depend on `napi-rs` or `napi-sys`; NAPI symbols (`napi_env` / `napi_value` / `napi_callback_info` / `napi_threadsafe_function` / etc.) SHALL be declared via hand-written `extern "C"` FFI and linked against `libace_napi.z.so`. The crate SHALL register its module via the OHOS `napi_module` + `napi_module_register` constructor, exposing methods on the ArkTS surface `import jiuwen from 'libjiuwenrust_napi.so'`. The workspace `Cargo.toml` members list SHALL include `crates/openjiuwen-napi`.

#### Scenario: cdylib builds for aarch64-unknown-linux-ohos

- **WHEN** `cargo build --target aarch64-unknown-linux-ohos` is run with the OHOS NDK clang/sysroot configured in `.cargo/config.toml`
- **THEN** `libjiuwenrust_napi.so` SHALL be produced and SHALL export the NAPI module registration symbols

#### Scenario: no napi-rs dependency

- **WHEN** the crate's `Cargo.toml` and `Cargo.lock` are inspected
- **THEN** neither `napi-rs` nor `napi-sys` SHALL appear as a dependency

### Requirement: The NAPI bridge SHALL mirror the jni crate architecture (global tokio runtime + agent registry + JSON boundary)

The crate SHALL provide a global `lazy_static! TOKIO_RUNTIME` (`tokio::runtime::Runtime`) used via `block_on` for synchronous return to ArkTS callers (mirroring `crates/openjiuwen-jni/src/lib.rs`). It SHALL maintain an agent registry keyed by agent id (`Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<ReActAgent>>>>>` with `register_` / `get_` / `remove_` helpers, mirroring `crates/openjiuwen-jni/src/registry.rs`). It SHALL provide JSON-over-boundary helpers (`extract_string` / `new_string` / `result_or_error` / `error_json`) mirroring `crates/openjiuwen-jni/src/helpers.rs`, including the error protocol where `BaseError::to_dict()` is serialized to a JSON string with `result_type: "error"`.

#### Scenario: synchronous invoke blocks on the global runtime

- **WHEN** ArkTS calls `invoke(id, inputsJson, conversationId)`
- **THEN** the call SHALL be serviced on `TOKIO_RUNTIME.block_on` invoking `react_loop_invoke` and SHALL return a JSON string before returning to ArkTS

#### Scenario: JSON boundary protocol matches jni

- **WHEN** a core call returns `Result<serde_json::Value, BaseError>`
- **THEN** `Ok` SHALL serialize the `serde_json::Value` to a JSON string and `Err` SHALL serialize `BaseError::to_dict()` (including `result_type: "error"`), matching the jni `jni_result_or_error` / `jni_error_json` behavior

### Requirement: The synchronous ReAct agent surface SHALL be exposed via NAPI

The ArkTS surface SHALL expose `createReActAgent` / `configure` / `invoke` / `getCard` / `destroy` / `addTool` / `addCallbackTool` (mirroring the `JniReActAgent` NativeMethod set in `crates/openjiuwen-jni/src/react_agent.rs`). `createReActAgent` SHALL build an `AgentCard` + `ReActAgent` and register it, returning the agent id; `invoke` SHALL create an agent session and call `react_loop_invoke`; `getCard` SHALL return the card JSON. Method names and JSON argument shapes SHALL align field-for-field with the jni bridge so the ArkTS usage mirrors the Java usage.

#### Scenario: createReActAgent + invoke round-trip

- **WHEN** ArkTS calls `createReActAgent(id, name, description)` then `configure(id, configJson)` then `invoke(id, inputsJson, conversationId)`
- **THEN** the agent SHALL be created and registered, configured, and the invoke SHALL return the ReAct loop result as a JSON string (or a `result_type: "error"` JSON on failure), matching the jni `native_create` / `native_configure` / `native_invoke` contract

### Requirement: Streaming output SHALL be delivered to ArkTS via napi_threadsafe_function

The ArkTS surface SHALL expose `stream(id, queryJson, conversationId, onChunk)` where `onChunk` is an ArkTS function `(type: string, payload: string) => void`. The Rust side SHALL wrap `onChunk` in a `napi_threadsafe_function`, spawn the `react_loop_stream` worker on the global tokio runtime, drain the session's `OutputSchema` channel, and for each chunk push a `{"type", "payload"}` JSON string back to the ArkTS main thread via `napi_call_threadsafe_function`. The main-thread `CallJsCB` SHALL construct the two `napi_value` args and call the ArkTS `onChunk`. The Rust side SHALL call `napi_release_threadsafe_function` when the stream completes (to avoid leaks on the strictly-lifecycle-managed OHOS native module). The chunk JSON shape SHALL match the jni `native_stream_cb` (`{"type":..,"payload":..}`) so the wire protocol is identical across bindings.

#### Scenario: stream delivers chunks incrementally then releases the tsfn

- **WHEN** ArkTS calls `stream(id, query, convId, onChunk)`
- **THEN** `onChunk` SHALL be invoked one or more times with incremental `OutputSchema` chunks (not only a final aggregated result), and after the stream ends the threadsafe function SHALL be released (no leak)

#### Scenario: chunk wire shape matches jni

- **WHEN** a chunk is delivered to `onChunk`
- **THEN** the `payload` argument SHALL be the JSON serialization of `{"type": schema.type_, "payload": schema.payload}`, identical to the jni `native_stream_cb` chunk shape

### Requirement: Callback tools SHALL be re-bridged via threadsafe_function without holding the agent lock

A `NapiCallbackTool` SHALL implement `openjiuwen_core::foundation::tool::Tool`, holding a persistent `napi_ref` to the ArkTS tool function (mirroring the jni `JniCallbackTool`'s `GlobalRef`). Its `invoke` SHALL route the call back to the ArkTS main thread via a `napi_threadsafe_function` and return the ArkTS result to the tokio future via a `tokio::sync::oneshot`. The `invoke` SHALL NOT await the ArkTS callback while holding the agent's `tokio::sync::Mutex` lock (to avoid a cross-thread deadlock where the ArkTS main thread is simultaneously blocked waiting on a synchronous return that holds that lock).

#### Scenario: callback tool invoke returns the ArkTS result

- **WHEN** the ReAct loop executes a callback tool whose ArkTS function returns `{"result": 42}`
- **THEN** `NapiCallbackTool::invoke_inner` SHALL resolve to that JSON value, routed via the threadsafe function + oneshot round-trip; the provided `Tool::invoke` wrapper enforces the tool timeout (default 600s, `timeout_ms` configurable)

#### Scenario: no agent lock held across the callback round-trip

- **WHEN** a callback tool `invoke` is in flight (awaiting the ArkTS round-trip)
- **THEN** the agent's `tokio::sync::Mutex` lock SHALL NOT be held by the same task that is awaiting the oneshot

### Requirement: OHOS cross-compilation SHALL be configured for aarch64-unknown-linux-ohos

A `.cargo/config.toml` SHALL configure the `aarch64-unknown-linux-ohos` target with the OHOS NDK clang as linker, NDK llvm-ar as `ar`, and the NDK sysroot via `rustflags` (`--target` + `--sysroot`). The produced `libjiuwenrust_napi.so` SHALL be packaged per OHOS native-module convention (into the hap `libs/arm64-v8a/`) with an `oh-package.json5` and `Index.ets` so ArkTS can consume it via `import jiuwen from 'libjiuwenrust_napi.so'`.

#### Scenario: cross-compile produces a loadable .so

- **WHEN** the crate is built for `aarch64-unknown-linux-ohos` and the resulting `.so` is placed in a DevEco project's `libs/arm64-v8a/`
- **THEN** `import jiuwen from 'libjiuwenrust_napi.so'` SHALL load the module and the exposed methods SHALL be callable from ArkTS
