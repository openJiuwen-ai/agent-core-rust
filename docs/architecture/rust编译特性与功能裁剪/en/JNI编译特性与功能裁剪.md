# JNI Compilation Features and Capability Trimming

[Core feature guide](Rust编译特性与功能裁剪.md) · [简体中文](../JNI编译特性与功能裁剪.md)

This guide explains how Java / Android builds trim Rust Core, JNI bridges, and the Java API in an AAR together. Core presets are defined in [`crates/core/Cargo.toml`](../../../../crates/core/Cargo.toml); JNI forwarding and the device combination are defined in [`crates/ffi/jni/Cargo.toml`](../../../../crates/ffi/jni/Cargo.toml).

## 1. Standard profiles and the device profile

JNI `l0`, `l1`, `l2`, and `full` directly forward the matching Core presets and stay aligned with Rust. **`cockipt_device` exists only in JNI** and does not add or change a Core preset. Core currently defines `l2 = ["full"]`, so JNI L2 and Full have the same capabilities and Java API.

`cockipt_device` is a **non-linear** profile: it adds custom models, SQLite, long-term memory, and core `multi_agent` / `duplex_core` (the local Duplex core) on top of `l0`, but excludes standard-L1 A2A, `store-net` embedding / reranker, `memory-external`, Workflow / ControllerAgent, and full `duplex_agent` (with remote A2A). `duplex_core` does not include `tools-mcp`, so the profile **does not link `rmcp` / `reqwest-sdk` and registers or packages no MCP JNI method or MCP Java class**; it targets hosts that only register local-function tools but still need local async tools and merge/one-speak. JNI bridges and the Java API use profile names as the only switches; there are no JNI-local `multi_agent` / `duplex_core` features.

| Capability | cockipt_device |
| --- | :---: |
| Custom models / SQLite / long-term memory / host Embedding | ✓ |
| `multi_agent` + local Duplex core (`duplex_core`) | ✓ |
| MCP client/tool/async-task (`tools-mcp`) | — |
| A2A / Workflow / ControllerAgent / `memory-external` | — |

### 1.1 Module matrix aligned with Core

The layer / feature columns match section 1.2 of the [Core matrix](Rust编译特性与功能裁剪.md). `L0`, `L1`, and `L2 / Full` forward the same presets; `cockipt_device` is the JNI-only column.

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
| duplex_agent | `duplex_core` | — | Local Duplex sessions and per-input text and audio execution without MCP or A2A | — | Yes | — | Yes |
| duplex_agent | `duplex_local` | — | Local Duplex surface (no A2A) | — | — | — | Yes |
| duplex_agent | `duplex_agent` | — | Full Duplex Agent (local + remote A2A) | — | — | — | Yes |
| runner | `runner` | — | Runner MQ / server adapter extensions | Yes | Yes | Yes | Yes |
| A2A Server | `a2a_server` | — | A2A server and hosted Agent execution | — | — | — | Yes |
| A2A Client | `a2a_client` | — | A2A SDK client | — | — | Yes | Yes |
| A2A Remote | `a2a_remote` | — | A2A remote Agent attachment, registration, and stream wrappers | — | — | — | Yes |
| multi_agent | `multi_agent` | — | Multi-Agent orchestration | — | Yes | — | Yes |

`cockipt_device` is not a subset of standard L1: it adds `multi_agent` / `duplex_core` while omitting A2A client, `store-net`, `store-redis`, `memory-external`, DashScope / Inference Affinity, `tools-rest`, `tools-mcp`, and related capabilities.

| feature | Enabled by | L0 | cockipt_device | L1 | L2 / Full |
| --- | --- | :---: | :---: | :---: | :---: |
| `controller` | `controller_agent`, `duplex_agent` / `duplex_core` | — | Yes | — | Yes |
| `operator` | `react_agent` | Yes | Yes | Yes | Yes |
| `global_resource_registry` | `react_agent`, `multi_agent` | Yes | Yes | Yes | Yes |
| `multi_agent_bridge` | `multi_agent` | — | Yes | — | Yes |

### 1.2 Device combination

Exact combination (enable core features only; JNI `cfg` keys off profile names `cockipt_device` / `l2` / `full`):

```toml
# [features] in crates/ffi/jni/Cargo.toml
cockipt_device = [
    "openjiuwen-core/l0",
    "openjiuwen-core/models-custom",
    "openjiuwen-core/store-sqlite",
    "openjiuwen-core/memory-longterm",
    "openjiuwen-core/multi_agent",
    "openjiuwen-core/duplex_core",
]
```

`duplex_core` includes local models, tools and per-input text and audio execution. Android applications manage recording, interruptions and playback through the shared host. `duplex_local` adds `tools-mcp` and `duplex_agent` also includes `a2a_remote`. The `cockipt_device` `.so` therefore does not link `rmcp` / `reqwest-sdk` and registers no MCP or A2A bridges.

### 1.3 Where the Java surface differs from Core features

Java membership follows `java-api-tiers.tsv` / `java-api-cockipt-device.tsv` and profile markers. Multi-Agent / local Duplex Java types are present on the device profile; MCP client/tool/JNI classes are not. Network `Builder.embedding(...)` starts at standard L1; host Embedding is available on the device profile.

`cockipt_device`, `l2` and `full` share `JniSession`, `SessionApi.ObservedSession` and the local `SessionEngine` entry points. `DuplexReActAgent.forSessions()` reuses local bindings with `openSession`, `bind`, `submit` and `cancel`. `bind` can attach a voice matcher for the formal user round. `evaluate` remains a separate read-only operation. The Java `session` regions enable `forSessions(definition, bindings)`, `SessionEngine.start/context` and SDK protocol integration in `l2`, `full` and the desktop JAR. The device profile omits those remote ports. `JavaApiProfiles` verifies both inclusion and exclusion with compilation probes.

## 2. Building an AAR from configuration

```ini
core_profile=cockipt_device
cargo_profile=release
log_feature=max_level_debug
```

| Key | Values |
| --- | --- |
| `core_profile` | `l0`, `l1`, `l2`, `cockipt_device`, `full` |
| `cargo_profile` | `release`, `size` |
| `log_feature` | one `max_level_*` |

```sh
export ANDROID_NDK_HOME="<Android NDK root>"
sh crates/ffi/jni/scripts/android/assemble-aar.sh
```

## 3. How Java and JNI stay trimmed together

`cockipt_device` is non-linear; its exact Java set is maintained in `java-api-cockipt-device.tsv`. MCP-only source regions use `ANDROID_PROFILE_BEGIN:mcp`; only standard L1+ includes them. Standard profiles follow the tier ladder. Long-term memory, host Embedding, and local Multi-Agent / Duplex start at the device profile; MCP at standard L1+; basic A2A at standard L1 (well-known card discovery at L2 / Full); Workflow / full Duplex (with remote A2A) at L2 / Full.

## 4. Verification and migration

```sh
sh crates/ffi/jni/scripts/android/profile-matrix.sh --java-only

cargo tree --locked -p openjiuwen-jni --target aarch64-linux-android \
  --no-default-features --features cockipt_device,max_level_debug \
  --depth 1 --prefix none --format '{p}|{f}'
```

Use standard `l1` for built-in HTTP embedding, Redis, external memory, or the basic A2A client; use L2 / Full for Workflow and full Duplex. Prefer the host Embedding callback instead of network `Builder.embedding(...)` on the device profile.
