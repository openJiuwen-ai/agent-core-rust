# JNI Compilation Features and Capability Trimming

[Core feature guide](Readme.md) · [简体中文](../../../zh/2.开发指南/编译特性与功能裁剪/JNI编译特性与功能裁剪.md)

This guide explains how Java / Android builds trim Rust Core, JNI bridges, and the Java API in an AAR together. Core presets are defined in [`crates/core/Cargo.toml`](../../../../crates/core/Cargo.toml); JNI forwarding and the device combination are defined in [`crates/ffi/jni/Cargo.toml`](../../../../crates/ffi/jni/Cargo.toml).

## 1. Standard profiles and the device profile

JNI `l0`, `l1`, `l2`, and `full` directly forward the matching Core presets. **`cockipt_device` exists only in JNI** and does not add or change a Core preset. Core currently defines `l2 = ["full"]`, so JNI L2 and Full have the same capabilities and Java API.

### 1.1 Module matrix aligned with Core

The layer, first-level feature, second-level feature, and capability text match section 1.2 of the [Core matrix](Readme.md). `L0`, `L1`, and `L2 / Full` forward the same presets, so those columns match the Core table. Core lists L2 and Full separately; this table merges them because they are the same. `cockipt_device` is the JNI-only column. `Yes` means the profile enables that row's feature directly or transitively. `—` means the feature is not enabled, which does not necessarily remove its entire module.

| Layer / module | First-level feature | Second-level feature | Capability | L0 | cockipt_device | L1 | L2 / Full |
| --- | --- | --- | --- | :---: | :---: | :---: | :---: |
| models | `models` | `models-core` | Model interfaces, messages, configuration, and registration | Yes | Yes | Yes | Yes |
| models | `models` | `models-openai` | OpenAI-compatible model client | Yes | Yes | Yes | Yes |
| models | `models` | `models-dashscope` | DashScope multimodal client | — | — | Yes | Yes |
| models | `models` | `models-inference-affinity` | Inference Affinity client | — | — | Yes | Yes |
| models | `models` | `models-custom` | Function-based custom model client | — | Yes | Yes | Yes |
| tools | `tools` | `tools-core` | Tool interfaces, metadata, and execution context | Yes | Yes | Yes | Yes |
| tools | `tools` | `tools-local` | Local function tools through `LocalFunction` | Yes | Yes | Yes | Yes |
| tools | `tools` | `tools-mcp` | MCP clients, transports, and tool integration | — | — | Yes | Yes |
| tools | `tools` | `tools-rest` | REST / OpenAPI tool adapters | — | — | Yes | Yes |
| store | `store` | `store-core` | Storage interfaces and checkpoint foundations | Yes | Yes | Yes | Yes |
| store | `store` | `store-inmemory` | In-process storage backends | Yes | Yes | Yes | Yes |
| store | `store` | `store-sqlite` | SQLite storage backends | — | Yes | Yes | Yes |
| store | `store` | `store-redis` | Redis storage backends | — | — | Yes | Yes |
| store | `store` | `store-net` | HTTP embedding / reranker backends | — | — | Yes | Yes |
| plugin | `plugin` | — | Dynamic library plugin loading | — | — | — | Yes |
| session | `session` | — | Session, state, and checkpoint management | Yes | Yes | Yes | Yes |
| context | `context` | — | Context management | Yes | Yes | Yes | Yes |
| skills | `skills` | — | `SKILL.md` skill assets, GitHub fetch, and skill prompt text | — | — | — | Yes |
| memory | `memory` | `memory-core` | Shared memory contracts, errors, and events | — | Yes | Yes | Yes |
| memory | `memory` | `memory-longterm` | Long-term memory engine | — | Yes | Yes | Yes |
| memory | `memory` | `memory-graph` | Knowledge graph memory engine | — | — | — | Yes |
| memory | `memory` | `memory-lite` | File-based coding memory and SQLite indexes | — | — | — | Yes |
| memory | `memory` | `memory-external` | External memory provider framework | — | — | Yes | Yes |
| memory | `memory` | `memory-external-openjiuwen` | `OpenJiuwenMemoryProvider` adapter | — | — | — | Yes |
| memory | `memory` | `memory-dreaming` | Idle-time background memory scheduling | — | — | — | Yes |
| workflow | `workflow` | — | Workflows and their graph execution engine | — | — | — | Yes |
| react_agent | `react_agent` | — | ReAct Agent | Yes | Yes | Yes | Yes |
| controller_agent | `controller_agent` | — | Controller Agent | — | — | — | Yes |
| duplex_agent | `duplex_agent` | — | Duplex Agent | — | — | — | Yes |
| runner | `runner` | — | Runner MQ / server adapter extensions | Yes | Yes | Yes | Yes |
| A2A Server | `a2a_server` | — | A2A server and hosted Agent execution | — | — | — | Yes |
| A2A Client | `a2a_client` | — | A2A SDK client | — | — | Yes | Yes |
| A2A Remote | `a2a_remote` | — | A2A remote Agent attachment, registration, and stream wrappers | — | — | — | Yes |
| multi_agent | `multi_agent` | — | Multi-Agent orchestration | — | — | — | Yes |

Aggregates, `*-core`, `models-dashscope`, `memory-longterm`, and `memory-external-openjiuwen` are read the same way as the notes in Core section 1.2. `memory-core` is `Yes` on the device profile because `memory-longterm` enables it. L0 remains `—`. Every feature enabled by the device profile is also in standard L1, so the device profile is a subset of standard L1.

Internal support features follow [Core section 1.3](Readme.md). The device profile matches L0 on all four: `react_agent` enables `operator` and `global_resource_registry`.

| feature | Enabled by | L0 | cockipt_device | L1 | L2 / Full |
| --- | --- | :---: | :---: | :---: | :---: |
| `controller` | `controller_agent`, `duplex_agent` | — | — | — | Yes |
| `operator` | `react_agent` | Yes | Yes | Yes | Yes |
| `global_resource_registry` | `react_agent`, `multi_agent` | Yes | Yes | Yes | Yes |
| `multi_agent_bridge` | `multi_agent` | — | — | — | Yes |

### 1.2 Device combination

The device profile adds `models-custom`, `store-sqlite`, and `memory-longterm` on top of `l0`. Standard L1 additionally includes `models-dashscope`, `models-inference-affinity`, `tools-mcp`, `tools-rest`, `store-redis`, `store-net`, `memory-external`, and `a2a_client`. The combination is exactly:

```toml
# [features] in crates/ffi/jni/Cargo.toml
cockipt_device = [
    "openjiuwen-core/l0",
    "openjiuwen-core/models-custom",
    "openjiuwen-core/store-sqlite",
    "openjiuwen-core/memory-longterm",
]
```

The device profile enables capabilities through the explicit list above and does not reference `core/l1`. SQLite variables, messages, scope configuration, and management operations that do not need vectors remain available. Vector searches without any embedding return empty lists. The device Java Builder has no network `embedding(...)` method (that path needs `store-net`); supplying that HTTP embedding through `fromJson(...)` or Agent JSON returns a configuration error. The device profile can inject a host callback with `JniEmbeddingProvider.register` plus `Builder.hostEmbedding(providerId)` (app-owned HTTP or on-device model) without compiling `store-net`. Model calls and MCP still need networking. `store-net` controls only the built-in HTTP embedding / reranker backends.

### 1.3 Where the Java surface differs from Core features

The matrix above records whether a Rust feature is compiled into that profile's `.so`. `Yes` means the Core capability is in the native library. Java classes and methods still follow `java-api-tiers.tsv` and the profile markers in source. See the [JNI API reference](../../../zh/2.开发指南/API文档/OpenJiuwen%20Rust%20API%20%28JNI%29%20文档.md). Java model clients on Android remain subject to `java.net.http` limitations; model calls should use the existing JNI path described in the [JNI README](../../../../crates/ffi/jni/README.md#known-limitation-javanethttp).

| Java surface | Minimum profile | Relation to the Core row |
| --- | --- | --- |
| `SysOperation` | Every profile | Shared JNI API. The Core matrix has no feature with this name |
| `RedisStore` / `JniRedisStore` | L0 | Bridges the in-process KV `InProcessRedisClient`. Core `store-redis` is `Yes` only from standard L1 upward |
| `LongTermMemory`, `ReActAgentMemoryRail` | cockipt_device | Follows `memory-longterm`. The Rail is not its own feature |
| Multi-Agent Java classes such as `MultiAgentTeam` | L2 | Same tier as Core `multi_agent`. The JNI bridge also depends on `duplex_agent`, so enabling only `multi_agent` does not compile these classes |
| `LongTermMemory.Builder.embedding(...)` | L1 | The Java method depends on `store-net`. The device profile includes long-term memory, and its Builder has no such method |
| `JniEmbeddingProvider` / `Builder.hostEmbedding(...)` | cockipt_device | Host-callback `Embedding` injection without `store-net`; mutually exclusive with network `embedding(...)` |
| `Skill` / `SkillManager` / `SkillTool` | L0 | Local skill registration on the Java side. Core `skills` (`SKILL.md` and GitHub fetch) is `Yes` only on L2 / Full |
| `tools-rest`, network Redis, `memory-external` providers, graph / Lite / Dreaming memory, `OpenJiuwenMemoryProvider`, `plugin` | As in section 1.1 | The Core features follow the matrix. There is no complete Java wrapper named after these features; usable configuration follows the actual classes and JNI implementation |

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
| `core_profile` | `l0`, `l1`, `l2`, `cockipt_device`, `full` | Select Core, JNI and Java API boundaries together |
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
2. Shared files use paired `ANDROID_PROFILE_BEGIN:cockipt_device`, `:l1` or `:l2` and `ANDROID_PROFILE_END` regions for methods, fields and related code. Each marker is a minimum tier, compared as `l0 < cockipt_device < l1 < l2 = full`. Core features also satisfy `l0 ⊆ cockipt_device ⊆ l1 ⊆ l2 = full`. Standard L1 adds capabilities such as `memory-external` beyond the device profile.
3. Rust module declarations, references, and `JNI_OnLoad` registrations follow the same module boundaries as section 1.1. The device profile and above register long-term memory and custom models. Standard L1 and above register MCP and the A2A client. L2 / Full register Workflow, Controller, Duplex, Multi-Agent, and the A2A server plus remote Agent attachment.
4. `JavaApiProfiles.java` verifies the final `classes.jar` inventory, Java 17 bytecode and constant-pool type references. External consumer compilation checks ensure supported calls compile and excluded calls fail to compile.

For example, the device AAR includes `LongTermMemory`, but `LongTermMemory.builder().embedding(...)`, MCP classes, A2A client classes and `Runner.runWorkflow(...)` fail Java compilation. Standard L1 includes MCP and A2A discovery / card / cancellation APIs, but excludes remote Agent hosting and streaming factories in `A2aCapableRemoteAgent`.

These guarantees cover typed Java calls. Strings, reflection, Map and JSON configuration must still respect the selected capabilities at runtime. An application must depend on exactly one profile and recompile when switching.

## 4. Verification and migration

Run the following from the repository root in Bash:

```sh
# JDK 21 / Maven only: generate and verify all five Java API profiles.
sh crates/ffi/jni/scripts/android/profile-matrix.sh --java-only

# Full Android toolchain: cross-build, inspect ELF and package all five profiles.
sh crates/ffi/jni/scripts/android/profile-matrix.sh

# Inspect resolved Core features; device must exclude multi_agent / memory-external / store-redis / store-net / l1 / full.
cargo tree --locked -p openjiuwen-jni --target aarch64-linux-android \
  --no-default-features --features cockipt_device,max_level_debug \
  --depth 1 --prefix none --format '{p}|{f}'
```

The full matrix also asserts standard L1's expected capabilities and the device exclusions, AArch64 ELF, LOAD alignment of at least 16 KB and the exported `JNI_OnLoad`. These build / package checks do not replace device validation of models, MCP and persistence.

Consumers of the earlier trimmed JNI L1 should choose `cockipt_device`. Use standard `l1` if network embedding / Redis or the basic A2A client is required. The device profile additionally removes `store-redis` and `store-net` from that earlier combination: existing calls to `Builder.embedding(...)` need source changes even if they occur in a disabled runtime branch. Existing Core presets, other language bindings and the default desktop Full build are unaffected by this device combination.
