# openjiuwen-capi

`openjiuwen-capi` exposes `openjiuwen-core` through a stable C ABI and a
header-only C++17 wrapper. All C and C++ binding code lives in this crate.

## Layout

- `capi_include/openjiuwen/` — this crate's own interface: the C ABI header
  and the header-only C++17 wrapper.
- `include/` — the vendored legacy `jiuwen::` public headers consumed by
  tvservice (flat, mirroring the consumer's own include layout). This is the
  deliverable interface of the C++ adapter below; its existing signatures and layout are preserved; additive extension methods are documented separately.
- `src/` — the Rust C ABI implementation.
- `cpp/` — the legacy-interface C++ adapter ("shim"): bridge sources,
  selftest, and the per-platform build scripts.
- `examples/c/`, `examples/cpp/` — C ABI consumers.

This crate also hosts the **legacy-interface C++ shim** (`cpp/`, Route B'):
it keeps the old `jiuwen::`/`common::` ABI that the tvservice OHOS product
links against and forwards every call to this crate's C ABI. The capi
**staticlib is merged into the shim at link time**, so the deliverable is a
single `libjiuwen_core.z.so` and the consumer migrates to the Rust kernel by
swapping one prebuilt library — no source or header changes on its side.
See `cpp/README.md`.

The exported names follow the Rust surface where practical:
`runtime_new/start/stop`, `react_agent_new/configure/invoke/stream/card/add_tool`,
`agent_stream_poll/cancel`, and the resource, workflow-config, trace, cancel,
and interaction-response facades described below.

## Additional core capability facades

- `openjiuwen_resource_*` registers callback tools in the process-global Rust
  `ResourceMgr`. `openjiuwen_react_agent_add_registered_tool` attaches one to
  an agent by name.
- `openjiuwen_workflow_*` builds and serializes the Rust `WorkflowConfig` /
  `WorkflowSpec` representation. It does not claim to execute workflows: the
  workflow engine is still retained outside the Rust core.
- `openjiuwen_trace_*` records external spans, pages task IDs, reads task spans,
  and installs one process-global sidecar callback. Times use Unix epoch
  milliseconds.
- `openjiuwen_react_agent_cancel` cancels matching active invocations. A blank
  task or session ID is a wildcard; task IDs are read from input JSON's
  `task_id` (or `taskId`) field.
- `openjiuwen_react_agent_submit_user_input_response` writes JSON interaction
  input through the session checkpointer so the next run of that session can
  recover it.

## Build

```sh
cargo build -p openjiuwen-capi
cmake -S crates/ffi/capi -B target/openjiuwen-capi-cmake \
  -DOPENJIUWEN_CAPI_LIBRARY="$PWD/target/debug/libopenjiuwen_capi.dylib"
cmake --build target/openjiuwen-capi-cmake
```

Use `.so` on Linux and `.dll`/the import library on Windows.

### Feature tiers

`openjiuwen-capi` is cut into the same feature tiers as `openjiuwen-core`
(`l0` / `l1` / `l2` / `full`), so a binary only carries the layers it needs:

```sh
cargo build -p openjiuwen-capi --release --no-default-features --features l0
cargo build -p openjiuwen-capi --release --no-default-features --features l1
cargo build -p openjiuwen-capi --release --no-default-features --features l2
cargo build -p openjiuwen-capi --release --no-default-features --features full
```

`default = ["max_level_debug", "full"]`, i.e. a plain build is unchanged.

| tier | capi surface |
|---|---|
| `l0` | `react_agent` + the base modules (ABI/error helpers, runtime, tool callbacks & interactions, trace, host model provider) |
| `l1` | `l0` + `tools` (`openjiuwen_resource_register_mcp_server`) |
| `l2` / `full` | `l1` + `workflow` (`workflow` / `component` / `registry` entries) |

Knife names are 1:1 with `openjiuwen-core` (`react_agent`, `tools`,
`workflow`) and each forwards `openjiuwen-core/<same name>`. The C header is
always the full declaration set; a given tier exports only its subset, so a
consumer must link against a tier that contains the entry points it calls.

### Size-profile `.so` builds

Build a tier with the workspace's size profile:

```sh
# from the workspace root
cargo build -p openjiuwen-capi --profile size --no-default-features --features l0
```

Repeat with `l1`, `l2`, or `full` to build another tier. Cargo writes the shared
library under `target/size/`. The current `size` profile inherits `release`, sets
`opt-level = "z"`, and leaves symbols available for diagnosis. It does not set
`panic`, so it retains the release profile's unwind behavior and `boundary()`'s
`catch_unwind` handling. LTO and a single codegen unit are also disabled.

Historical `l0` size experiment (x86_64-unknown-linux-gnu, stripped):
6,171,008 B with `panic = "unwind"` → **4,755,688 B** with the experimental
combination `panic = "abort"` + `force-unwind-tables=no` (−23%). That combination
is not active in the workspace profile and is not representative of the current
profile. The current profile leaves symbols unstripped (`strip = "none"`); strip
a copy separately when comparing final artifact sizes. If the experimental
combination is enabled, `catch_unwind` in
`boundary()` cannot catch Rust panics; they terminate the host process instead
of surfacing as `STATUS_INTERNAL_ERROR`. Alternative levers that are *not* enabled:
`-Wl,--pack-dyn-relocs=relr` (a further ≈0.5 MiB, but needs runtime RELR
support), and `-Z build-std` + `panic_immediate_abort` (nightly only).

## Boundary model

- Rust structs with stable fields map to C structs.
- `serde_json::Value` maps to `openjiuwen_json_view`/`openjiuwen_owned_json`.
- Rust-owned buffers must be released with the matching OpenJiuwen free function.
- C callers must zero-initialize owned output and error structs before first use.
- C++ tool callbacks transfer their callback object to the agent after
  `Agent::add_tool` succeeds; it is destroyed with the Rust tool instance.
- Streaming is pull based. `poll()` returns chunks and one terminal event.

The C++ examples that contact a model read `OPENJIUWEN_API_BASE`,
`OPENJIUWEN_API_KEY`, and `OPENJIUWEN_MODEL` from the environment.

## Optional Gateway Host

Enable gateway-wechat,gateway-sqlite for the embedded C/C++ Host facade. See [Gateway C API](../../../docs/en/2.开发指南/API文档/Gateway-C-API.md). The merged OHOS shim exposes GatewayHost.hpp through its optional Gateway build; legacy Agent headers remain frozen.

## Matcher Host composition

See [Matcher C API](../../../docs/en/2.开发指南/API文档/Matcher-C-API.md). Enable duplex_agent for TaskMatcher callbacks/registry/runner and react_agent for request-local few-shot and completed external tool-turn commits. The legacy Agent adds nonvirtual InvokeWithContext and CommitExternalTurn methods without changing existing signatures or object layout. Set JIUWEN_SHIM_MATCHER=ON (CMake) or SHIM_MATCHER=1 (OHOS script) for the exported C++ registry wrapper.
