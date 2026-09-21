# openjiuwen-capi

`openjiuwen-capi` exposes `openjiuwen-core` through a stable C ABI and a
header-only C++17 wrapper. All C and C++ binding code lives in this crate.

The exported names follow the Rust surface where practical:
`runtime_new/start/stop`, `react_agent_new/configure/invoke/stream/card/add_tool`,
and `agent_stream_poll/cancel`.

## Build

```sh
cargo build -p openjiuwen-capi
cmake -S crates/openjiuwen-capi -B target/openjiuwen-capi-cmake \
  -DOPENJIUWEN_CAPI_LIBRARY="$PWD/target/debug/libopenjiuwen_capi.dylib"
cmake --build target/openjiuwen-capi-cmake
```

Use `.so` on Linux and `.dll`/the import library on Windows.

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
