# JNI Compilation Features and Capability Trimming

[Core feature guide](Readme.md) · [简体中文](../../../zh/2.开发指南/编译特性与功能裁剪/JNI编译特性与功能裁剪.md)

This guide explains how Java / Android builds trim Rust Core, JNI bridges, and the Java API in an AAR together. Core presets are defined in [`crates/core/Cargo.toml`](../../../../crates/core/Cargo.toml); JNI forwarding and the device combination are defined in [`crates/ffi/jni/Cargo.toml`](../../../../crates/ffi/jni/Cargo.toml).

## 1. Standard profiles and the device profile

JNI `l0`, `l1`, `l2`, and `full` directly forward the matching Core presets. **`cockipt_device` and `device_multi_agent` exist only in JNI** and do not add or change a Core preset. Core currently defines `l2 = ["full"]`, so JNI L2 and Full have the same capabilities and Java API.

`device_multi_agent` is a **non-linear** profile: it adds L2 Multi-Agent and the local Duplex execution surface on top of `cockipt_device`, but excludes standard-L1 A2A and embedding / reranker, as well as Workflow and ControllerAgent.

| Capability / module | L0 | cockipt_device | device_multi_agent | Standard L1 | L2 / Full |
| --- | :---: | :---: | :---: | :---: | :---: |
| OpenAI-compatible models, ReAct, local tools | ✓ | ✓ | ✓ | ✓ | ✓ |
| Context, basic Session / Runner, SysOperation | ✓ | ✓ | ✓ | ✓ | ✓ |
| Custom models: Core `models-custom` | — | ✓ | ✓ | ✓ | ✓ |
| Basic MCP client and tool registration | — | — | ✓ | ✓ | ✓ |
| SQLite, long-term memory, ReAct memory Rail | — | ✓ | ✓ | ✓ | ✓ |
| Host Embedding callback `JniEmbeddingProvider` / `hostEmbedding(...)` | — | ✓ | ✓ | ✓ | ✓ |
| External-memory framework: Core `memory-external` | — | — | ✓ | ✓ | ✓ |
| DashScope multimodal and Inference Affinity Core features / Java client classes | — | — | — | ✓ | ✓ |
| REST / OpenAPI tools: Core `tools-rest` | — | — | — | ✓ | ✓ |
| Redis backend: Core `store-redis` | — | — | — | ✓ | ✓ |
| HTTP embedding / reranker: Core `store-net` | — | — | — | ✓ | ✓ |
| `LongTermMemory.Builder.embedding(...)` (built-in HTTP) | — | — | — | ✓ | ✓ |
| Basic A2A client: discovery, card conversion, task cancellation | — | — | — | ✓ | ✓ |
| Multi-Agent, local Duplex execution surface, Controller runtime | — | — | ✓ | — | ✓ |
| Workflow, ControllerAgent | — | — | — | — | ✓ |
| A2A server and remote Agent hosting / streaming | — | — | — | — | ✓ |
| Graph, Lite / Dreaming memory, dynamic plugins and other full Core features | — | — | — | — | ✓ |

`device_multi_agent` still retains the `WorkflowCard` schema type required by `Ability` routing, but excludes the Workflow execution API / JNI bridge, ControllerAgent and A2A. A Core feature does not imply a complete corresponding Java wrapper. External-memory providers, REST tools and the network Redis backend must be assessed against the actual Java / JNI implementation. See the [JNI API reference](../../../zh/2.开发指南/API文档/OpenJiuwen%20Rust%20API%20%28JNI%29%20文档.md). Java model clients on Android remain subject to `java.net.http` limitations; model calls should use the existing JNI path described in the [JNI README](../../../../crates/ffi/jni/README.md#known-limitation-javanethttp).

Despite their names, `RedisStore` / `JniRedisStore` currently bridge to `InProcessRedisClient`, an in-process KV implementation. They remain in L0 and the device profile and do not enable the network `store-redis` backend. SysOperation remains in every profile for shared context and tool operations.

The device combination is exactly:

```toml
# [features] in crates/ffi/jni/Cargo.toml
cockipt_device = [
    "openjiuwen-core/l0",
    "openjiuwen-core/models-custom",
    "openjiuwen-core/store-sqlite",
    "openjiuwen-core/memory-longterm",
]

device_multi_agent = [
    "openjiuwen-core/l0",
    "openjiuwen-core/models-custom",
    "openjiuwen-core/tools-mcp",
    "openjiuwen-core/store-sqlite",
    "openjiuwen-core/memory-longterm",
    "openjiuwen-core/memory-external",
    "multi_agent",
    "duplex_local",
]
```

`duplex_local` carries only the local Duplex execution surface (DuplexReActAgent, controller, duplex turns, in-process P2P); `duplex_agent` is `duplex_local + a2a_remote`. The `device_multi_agent` `.so` therefore does not link `a2a_client` and does not register the JNI A2A bridges.

`cockipt_device` excludes `tools-mcp`, `memory-external`, `store-redis` and `store-net`, and does not enable them indirectly through `core/l1`. SQLite variables, messages, scope configuration and management operations that do not need vectors remain available. Vector searches without any embedding return empty lists. The device Java Builder has no network `embedding(...)` (that path needs `store-net`); supplying that HTTP embedding through `fromJson(...)` or Agent JSON returns a configuration error. Host-callback vectors are available via `JniEmbeddingProvider.register` plus `Builder.hostEmbedding(providerId)`. `device_multi_agent` additionally enables MCP and the external-memory framework. Model calls may still need networking: removing `store-net` does not remove all HTTP / TLS dependencies.

## 2. Building an AAR from configuration

Run Bash from the repository root; use Git Bash on Windows. Requirements: Rust 1.86+, the `aarch64-linux-android` target, NDK r28+, JDK 21, Maven, and `file`, `readelf`, `nm` for ELF checks. Artifacts target arm64-v8a, minSdk 26 and Java 17 bytecode. The first build needs access to dependency repositories.

Edit [`android-build.conf`](../../../../crates/ffi/jni/scripts/android/android-build.conf):

```ini
core_profile=cockipt_device
cargo_profile=release
log_feature=max_level_debug
```

| Key | Values | Purpose |
| --- | --- | --- |
| `core_profile` | `l0`, `l1`, `l2`, `cockipt_device`, `device_multi_agent`, `full` | Select Core, JNI and Java API boundaries together |
| `cargo_profile` | `release`, `size` | Select optimization and native output directory; `size` uses `opt-level = "z"` |
| `log_feature` | One complete name from `max_level_off`, `max_level_error`, `max_level_warn`, `max_level_info`, `max_level_debug`, `max_level_trace` | Select an independent compile-time logging ceiling |

Use `key=value` without extra spaces. All three keys must appear exactly once. Unknown keys, invalid profiles and duplicates fail the build. `build-config.sh` is a shared parser loaded by build / packaging scripts, not a separate build entry point.

```sh
# Repository root, Bash. Replace the placeholder with the installed NDK root.
export ANDROID_NDK_HOME="<Android NDK root>"
rustup target add aarch64-linux-android
sh crates/ffi/jni/scripts/android/assemble-aar.sh

# Build only the native library with the same configuration.
sh crates/ffi/jni/build-android.sh
```

Set `ANDROID_BUILD_CONFIG="<configuration path>"` to use another configuration file. Android passes `--no-default-features --features <core_profile>,<log_feature>`. Cargo features are additive; leaving defaults enabled retains Full. Desktop Cargo / Maven builds still default to Full and use the complete Java source tree.

Each profile has its own `crates/ffi/jni/target/android-dist/<core_profile>/` directory:

- `agent-core-rust-<version>-<core_profile>.aar` contains `classes.jar`, the arm64-v8a `.so`, consumer ProGuard rules and `build-info.properties`.
- `agent-core-rust-android-<version>-<core_profile>-jniLibs.zip` contains the same profile's native library.

The default native intermediate path is `target/aarch64-linux-android/<cargo_profile>/libjiuwenrust_jni.so`. Different capability profiles share this path for the same optimization profile. The build records configuration and SHA-256 metadata; `--skip-native` requires both to match. `--skip-java` still checks Java artifacts. Rebuild and distribute a complete AAR when switching profiles; do not replace its `.so` manually.

## 3. Keeping Java and JNI boundaries aligned

Android generates `crates/ffi/jni/target/android/<profile>/sources` without overwriting the full desktop sources under `java/`.

1. `scripts/android/java-api-tiers.tsv` assigns a minimum capability profile to every Java file. Adding or removing a source requires updating the inventory.
2. Shared files use paired `ANDROID_PROFILE_BEGIN:cockipt_device`, `:l1`, `:l2`, `:workflow`, `:a2a_remote` or `:controller_agent` and `ANDROID_PROFILE_END` regions for methods, fields and related code. Standard profiles are ordered `l0 ⊆ cockipt_device ⊆ l1 ⊆ l2 = full`; `device_multi_agent` is a non-linear branch (`cockipt_device ⊂ device_multi_agent`, with some L2 but without L1 A2A / embedding). Its exact Java membership is maintained in `java-api-device-multi-agent.tsv`.
3. Rust module declarations, references and `JNI_OnLoad` registrations follow the same capability boundaries. Long-term memory and the host Embedding callback start at `cockipt_device`; MCP starts at `device_multi_agent` / standard L1; basic A2A clients at standard L1; Workflow / Duplex / A2A server at L2 / Full.
4. `JavaApiProfiles.java` verifies the final `classes.jar` inventory, Java 17 bytecode and constant-pool type references. External consumer compilation checks ensure supported calls compile and excluded calls fail to compile.

For example, `cockipt_device` includes `LongTermMemory` and `hostEmbedding(...)`, but MCP, network `embedding(...)`, A2A client classes and `Runner.runWorkflow(...)` fail Java compilation. `device_multi_agent` includes MCP but still excludes standard-L1 HTTP embedding / A2A. Standard L1 includes A2A discovery / card / cancellation APIs, but excludes remote Agent hosting and streaming factories in `A2aCapableRemoteAgent`.

These guarantees cover typed Java calls. Strings, reflection, Map and JSON configuration must still respect the selected capabilities at runtime. An application must depend on exactly one profile and recompile when switching.

## 4. Verification and migration

Run the following from the repository root in Bash:

```sh
# JDK 21 / Maven only: generate and verify all six Java API profiles.
sh crates/ffi/jni/scripts/android/profile-matrix.sh --java-only

# Full Android toolchain: cross-build, inspect ELF and package all six profiles.
sh crates/ffi/jni/scripts/android/profile-matrix.sh

# Inspect resolved Core features; device must exclude store-redis / store-net / l1 / full.
cargo tree --locked -p openjiuwen-jni --target aarch64-linux-android \
  --no-default-features --features cockipt_device,max_level_debug \
  --depth 1 --prefix none --format '{p}|{f}'
```

The full matrix also asserts standard L1's expected capabilities and the device exclusions, AArch64 ELF, LOAD alignment of at least 16 KB and the exported `JNI_OnLoad`. These build / package checks do not replace device validation of models, MCP and persistence.

Consumers of the earlier trimmed JNI L1 should choose `cockipt_device`. Use `device_multi_agent` when MCP / external memory / local Multi-Agent Duplex are required. Use standard `l1` for built-in HTTP embedding, Redis or the basic A2A client. `cockipt_device` no longer includes MCP; replace network `Builder.embedding(...)` with the host Embedding callback when staying on the device profile. Existing Core presets, other language bindings and the default desktop Full build are unaffected by this device combination.
