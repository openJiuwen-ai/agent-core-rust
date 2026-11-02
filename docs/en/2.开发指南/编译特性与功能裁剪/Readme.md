# Compilation Features and Capability Trimming

This guide explains Cargo features in `openjiuwen-core`, preset tiers, actual compilation boundaries, and feature selection for language bindings. [中文](../../../zh/2.开发指南/编译特性与功能裁剪/Readme.md)

## 1. First-level and second-level features

### 1.1 Organization

| Category | Count | Purpose | Examples |
| --- | ---: | --- | --- |
| First-level features | 16 | Organize capabilities by module; `models`, `tools`, `store`, and `memory` each aggregate all their second-level features | `models`, `workflow`, `react_agent` |
| Second-level features | 21 | Select model providers, tool types, storage backends, or memory engines | `models-openai`, `tools-mcp`, `store-sqlite` |
| Internal support features | 4 | Express shared Agent implementation dependencies, enabled by higher-level features | `controller`, `multi_agent_bridge` |
| Tier features | 4 | Provide preset capability combinations that can be extended | `l0`, `l1`, `l2`, `full` |
| Default entry | 1 | Enable all capabilities and the default logging ceiling | `default = ["max_level_debug", "full"]` |
| Logging features | 6 | Independently control the compile-time logging ceiling; select at most one | `max_level_info` |

There are currently 52 declared features. First-level and second-level describe feature organization, independently of `l0/l1/l2` tiers and architectural layers. Only `models`, `tools`, `store`, and `memory` currently have second-level features.

### 1.2 Feature and tier matrix

This table applies to **Rust core built on its own with default features disabled**. `Yes` means the feature on that row is enabled directly or transitively by the tier. When a second-level feature is listed, that is the feature being checked; the first-level column only identifies its group. `—` means the feature is not enabled, which does not necessarily remove its entire module; see chapter 3 for compilation boundaries.

| Layer / module | First-level feature | Second-level feature | Capability | L0 | L1 | L2 | FULL (default capabilities) |
| --- | --- | --- | --- | :---: | :---: | :---: | :---: |
| models | `models` | `models-core` | Model interfaces, messages, configuration, and registration | Yes | Yes | Yes | Yes |
| models | `models` | `models-openai` | OpenAI-compatible model client | Yes | Yes | Yes | Yes |
| models | `models` | `models-dashscope` | DashScope multimodal client | — | Yes | Yes | Yes |
| models | `models` | `models-inference-affinity` | Inference Affinity client | — | Yes | Yes | Yes |
| models | `models` | `models-custom` | Function-based custom model client | — | Yes | Yes | Yes |
| tools | `tools` | `tools-core` | Tool interfaces, metadata, and execution context | Yes | Yes | Yes | Yes |
| tools | `tools` | `tools-local` | Local function tools through `LocalFunction` | Yes | Yes | Yes | Yes |
| tools | `tools` | `tools-mcp` | MCP clients, transports, and tool integration | — | Yes | Yes | Yes |
| tools | `tools` | `tools-rest` | REST / OpenAPI tool adapters | — | Yes | Yes | Yes |
| store | `store` | `store-core` | Storage interfaces and checkpoint foundations | Yes | Yes | Yes | Yes |
| store | `store` | `store-inmemory` | In-process storage backends | Yes | Yes | Yes | Yes |
| store | `store` | `store-sqlite` | SQLite storage backends | — | Yes | Yes | Yes |
| store | `store` | `store-redis` | Redis storage backends | — | Yes | Yes | Yes |
| store | `store` | `store-net` | HTTP embedding / reranker backends | — | Yes | Yes | Yes |
| plugin | `plugin` | — | Dynamic library plugin loading | — | — | Yes | Yes |
| session | `session` | — | Session, state, and checkpoint management | Yes | Yes | Yes | Yes |
| context | `context` | — | Context management | Yes | Yes | Yes | Yes |
| memory | `memory` | `memory-core` | Shared memory contracts, errors, and events | — | Yes | Yes | Yes |
| memory | `memory` | `memory-longterm` | Long-term memory engine | — | Yes | Yes | Yes |
| memory | `memory` | `memory-graph` | Knowledge graph memory engine | — | — | Yes | Yes |
| memory | `memory` | `memory-lite` | File-based coding memory and SQLite indexes | — | — | Yes | Yes |
| memory | `memory` | `memory-external` | External memory provider framework | — | Yes | Yes | Yes |
| memory | `memory` | `memory-external-openjiuwen` | `OpenJiuwenMemoryProvider` adapter | — | — | Yes | Yes |
| memory | `memory` | `memory-dreaming` | Idle-time background memory scheduling | — | — | Yes | Yes |
| workflow | `workflow` | — | Workflows and their graph execution engine | — | — | Yes | Yes |
| react_agent | `react_agent` | — | ReAct Agent | Yes | Yes | Yes | Yes |
| controller_agent | `controller_agent` | — | Controller Agent | — | — | Yes | Yes |
| duplex_agent | `duplex_agent` | — | Duplex Agent | — | — | Yes | Yes |
| runner | `runner` | — | Runner MQ / server adapter extensions | Yes | Yes | Yes | Yes |
| A2A Server | `a2a_server` | — | A2A server and hosted Agent execution | — | — | Yes | Yes |
| A2A Client | `a2a_client` | — | A2A SDK client | — | Yes | Yes | Yes |
| A2A Remote | `a2a_remote` | — | A2A remote Agent attachment, registration, and stream wrappers | — | — | Yes | Yes |
| multi_agent | `multi_agent` | — | Multi-Agent orchestration | — | — | Yes | Yes |

| Common source of confusion | Current definition |
| --- | --- |
| Aggregates versus individual selections | `models`, `tools`, `store`, and `memory` each enable all second-level features in their group. Select second-level names directly for narrower combinations; `tools-local` does not enable the entire `tools` aggregate. |
| `*-core` | These feature names are declared, but their foundational interfaces are currently always compiled. L0 does not enable `memory-core`, yet memory contracts, errors, and events remain available. |
| `models-dashscope` | Controls the multimodal client. The text-chat `DashScope` registration is provided by `models-openai`. |
| `tools-skill` | This feature does not exist. Skill assets live in the always-compiled `skills` module and are exposed through `agents::skills`. |
| `memory-longterm` | This is the valid feature name; `memory-long-term` is not. |
| `memory-external-openjiuwen` | L1 does not include this adapter. Enabling both `memory-longterm` and `memory-external` does not automatically enable it. |

### 1.3 Internal support features

| Feature | Enabled by | L0 | L1 | L2 | FULL |
| --- | --- | :---: | :---: | :---: | :---: |
| `controller` | `controller_agent`, `duplex_agent` | — | — | Yes | Yes |
| `operator` | `react_agent` | Yes | Yes | Yes | Yes |
| `global_resource_registry` | `react_agent`, `multi_agent` | Yes | Yes | Yes | Yes |
| `multi_agent_bridge` | `multi_agent` | — | — | Yes | Yes |

These names express internal dependencies and are normally enabled by application-facing features. `controller` gates its runtime while retaining shared data; modules associated with the other three support features are currently always compiled.

## 2. Capability combinations in `l0/l1/l2/full`

| Tier | Composition | Main capabilities | Selection criteria |
| --- | --- | --- | --- |
| `l0` | Foundational model / tool / storage features, plus sessions, context, ReAct, and Runner | OpenAI-compatible calls, local function tools, in-process storage, single-Agent execution | Use the basic ReAct path while avoiding MCP, SQLite, Redis, and A2A SDK dependencies |
| `l1` | `l0` plus model providers, MCP / REST, SQLite / Redis / HTTP storage backends, long-term / external memory, and the A2A client | Extended models, tools, persistence, and client integrations | Integrations without requiring Workflow, Duplex, Multi-Agent, or the A2A server |
| `l2` | Currently `l2 = ["full"]` | All core capabilities | Select full capabilities through a preset tier |
| `full` | Aggregates all 16 first-level features | All core capabilities | Use every capability; also the default build's capability set |

Core currently satisfies `l0 ⊆ l1 ⊆ l2 = full`. None of `l0/l1/l2/full` selects a logging ceiling. Only the default entry also enables `max_level_debug`, so `--no-default-features --features full` has a different logging configuration from a default build.

Cargo features are additive: enabling `l0` cannot disable an already-enabled `full`. Disable default features when trimming and check whether other consumers still request full capabilities. For example, building Python / JNI bindings that explicitly depend on core `full` can expand the effective core feature set.

## 3. Dependencies and actual compilation boundaries

### 3.1 Main automatic dependencies

Beyond the four aggregates, the following dependencies affect combined capabilities and dependency graphs. The table lists direct dependencies, which are expanded transitively. Entries prefixed with `dep:` enable optional third-party dependencies.

| Enabled feature | Automatically enabled features / dependencies | Effect |
| --- | --- | --- |
| `context` | `session` | Context selection includes sessions |
| `react_agent` | `operator`, `global_resource_registry` | Includes execution and resource management foundations without enabling the Controller runtime |
| `controller_agent` | `controller` | Includes the shared Controller |
| `workflow` | `react_agent`, `dep:pest`, `dep:pest_derive` | Includes ReAct component dependencies; graph execution is compiled with Workflow |
| `duplex_agent` | `react_agent`, `controller`, `tools-mcp`, `a2a_remote` | Includes MCP, A2A remote access, and the SDK client |
| `multi_agent` | `react_agent`, `multi_agent_bridge`, `global_resource_registry` | Includes ReAct and team bridging |
| `a2a_server` | `duplex_agent`, `controller_agent`, `store-redis`, `dep:a2a-server-lf`, `dep:axum`, `dep:a2a-pb` | Includes Duplex, the client, and Redis |
| `a2a_client` | `dep:a2a-client-lf`, `dep:reqwest-sdk` | Adds the A2A SDK client and its HTTP dependency |
| `a2a_remote` | `a2a_client` | Enables A2A remote access; can be combined with `react_agent` without Duplex or the Controller runtime |
| `plugin` | `dep:libloading` | Adds dynamic library loading |
| `models-dashscope` | `models-core`, `models-openai` | Multimodal implementation reuses OpenAI-compatible chat |
| `tools-mcp` | `tools-core`, `dep:rmcp`, `dep:reqwest-sdk` | Adds the MCP SDK and HTTP dependency |
| `store-sqlite` / `store-redis` | `store-core`, plus `dep:rusqlite` / `dep:redis` respectively | Adds the corresponding database dependency |
| `memory-lite` | `memory-core`, `memory-longterm`, `dep:rusqlite` | Adds long-term memory and its own SQLite index; does not enable `store-sqlite` |
| `memory-external-openjiuwen` | `memory-external`, `memory-longterm` | Adds the two engine surfaces needed by the OpenJiuwen memory adapter |

### 3.2 What disabling a feature removes

| Module / capability | Current compilation boundary | Result when disabled |
| --- | --- | --- |
| ReAct / Controller Agent / Duplex / Multi-Agent / Plugin | Implementation modules are gated by their corresponding features | Implementation is excluded; shared Agent foundations remain |
| Workflow / graph execution | Both are gated by `workflow`; there is no separate `graph` feature | Workflow and graph execution modules are excluded together |
| `models` / `tools` / `store` / `memory` | Facades are always compiled; providers, tools, backends, and engines use second-level gates | Foundational interfaces remain; unselected implementations are excluded |
| `session` / `context` | Modules are currently always compiled | Disabling the corresponding feature does not remove the entire module |
| `controller` | `task` / `schema` / `config` and their public data APIs are always compiled; `base` / `controller_access` / `modules` and their public runtime APIs require `controller` | Disabling it removes task execution, scheduling, task management, and event queues. Shared types such as `TaskStatus` remain available for base contracts such as `AgentResult`. `controller_agent` and `duplex_agent` automatically enable `controller`; standalone `react_agent` does not |
| `ReactTaskExecutor` | Both its implementation and the `agents::ReactTaskExecutor` export require `react_agent` and `controller` together | Available when integrating with Controller task scheduling; direct ReActAgent calls do not require the adapter |
| `operator` / resource registry / team bridge | Internal foundation modules are currently always compiled | Modules remain compiled when support feature names are not enabled |
| `store-inmemory` / `*-core` | Foundational implementations and interfaces are currently always compiled | Foundational code remains even without these feature names |
| Runner | Main entry is always compiled; MQ / server adapter uses `runner`, MCP uses `tools-mcp`, teams use `multi_agent` | Disabling `runner` does not remove the `Runner` type |
| A2A | Common types are always compiled; SDK client uses `a2a_client`, server uses `a2a_server` | Disabling client / server features does not remove all common A2A code |
| Remote Agent access | Shared client abstractions require `runner` or `a2a_remote`; A2A attachment and wrappers require `a2a_remote`, MQ uses `runner` | Selecting `a2a_client` alone provides the SDK client without remote Agent attachment |
| Skills and Agent contracts | `skills` and `agent_base` are always compiled | There is no `tools-skill` or separate `agent_base` feature to disable |

The external memory `PluginMemoryProvider` requires both `memory-external` and `plugin`. Compiled capabilities still require runtime configuration for models, databases, remote services, or plugins; features do not perform initialization.

When migrating consumers that selected only `react_agent` or `l0/l1` but used `ReactTaskExecutor` or Controller runtime APIs, explicitly add `controller`. Default builds and `full` already include it; shared data APIs remain available.

L0 retains non-optional core dependencies such as `reqwest` 0.12 and the A2A common-type dependency `a2a-lf`. Even an empty selection with `--no-default-features` retains foundational modules. Measure dependency counts, artifact size, and RSS on the same platform with matching toolchains and build options; they cannot be inferred directly from the matrix.

## 4. Selecting features and building

Run the following commands from the repository root in PowerShell / Bash with Rust 1.86+. They use the existing `Cargo.lock`; initial dependency downloads may require network access. Compilation checks do not require model keys or running databases.

| Goal | Command |
| --- | --- |
| Default full build with a debug logging ceiling | `cargo build -p openjiuwen-core --locked --release` |
| L0 with an info logging ceiling | `cargo build -p openjiuwen-core --locked --release --no-default-features --features l0,max_level_info` |
| L1 with an info logging ceiling | `cargo build -p openjiuwen-core --locked --release --no-default-features --features l1,max_level_info` |
| L2 with an info logging ceiling | `cargo build -p openjiuwen-core --locked --release --no-default-features --features l2,max_level_info` |
| Full capabilities with an info logging ceiling | `cargo build -p openjiuwen-core --locked --release --no-default-features --features full,max_level_info` |
| Standalone ReAct with the OpenAI client and local tools, without the Controller runtime | `cargo build -p openjiuwen-core --locked --release --no-default-features --features react_agent,models-openai,tools-local,max_level_info` |
| ReAct with the Controller task adapter | `cargo build -p openjiuwen-core --locked --release --no-default-features --features react_agent,controller,models-openai,tools-local,max_level_info` |
| L0 plus MCP | `cargo check -p openjiuwen-core --lib --locked --no-default-features --features l0,tools-mcp,max_level_info` |
| L1 plus the OpenJiuwen memory adapter | `cargo check -p openjiuwen-core --lib --locked --no-default-features --features l1,memory-external-openjiuwen,max_level_info` |
| Check only the always-compiled foundations | `cargo check -p openjiuwen-core --lib --locked --no-default-features` |
| Inspect normal L0 dependencies | `cargo tree -p openjiuwen-core --locked --no-default-features --features l0 -e normal` |

A Rust consumer can use this dependency fragment in its `Cargo.toml`. This example assumes the consumer is located at `crates/<consumer>/`:

```toml
[dependencies]
openjiuwen-core = { path = "../core", default-features = false, features = ["l0", "tools-mcp", "max_level_info"] }
```

| Logging feature | Compile-time ceiling |
| --- | --- |
| `max_level_off` | Disable all logging |
| `max_level_error` | error |
| `max_level_warn` | warn |
| `max_level_info` | info |
| `max_level_debug` | debug; selected by the default entry |
| `max_level_trace` | trace |

Logging is independent of capability tiers. Select at most one `max_level_*` feature. Selecting none applies no ceiling through these features. `RUST_LOG` can adjust runtime filtering within the compile-time ceiling. Use `full` for all capabilities; `--all-features` would enable all six mutually exclusive logging options.

## 5. Language binding differences

### 5.1 Supported selections

| Entry | Tier selection | Binding capability features | Current limits |
| --- | --- | --- | --- |
| Rust `openjiuwen-core` | `l0/l1/l2/full` | 16 first-level and 21 second-level features | Direct combinations follow dependency expansion and always-compiled boundaries |
| C / C++ `openjiuwen-capi` | `l0/l1/l2/full` | `react_agent`, `tools`, `workflow`, `duplex_agent` | Defaults to `full`; switches cover existing C ABI capabilities |
| HarmonyOS / ArkTS `openjiuwen-napi` | `l0/l1/l2/full` | `react_agent`, `controller_agent`, `models`, `tools`, `store`, `plugin`, `memory`, `workflow`, `runner`, `a2a_client`, `a2a_server`, `duplex_agent`, `multi_agent` | Defaults to `full`; binding interfaces and core capabilities have separate gates |
| Python `openjiuwen-py` | Fixed core `full` | Logging features only | `--no-default-features` cannot remove core `full` explicitly requested by the dependency declaration |
| Java / JNI `openjiuwen-jni` | Fixed core `full` | Logging features only | No binding-level `l0/l1/l2` selection currently exists |

### 5.2 Binding tiers versus core tiers

The table lists binding capability features; foundational interfaces are always compiled. Matching tier names do not imply identical APIs across languages.

| Entry / tier | Enabled binding capability features | Effect on core |
| --- | --- | --- |
| C ABI `l0` | `react_agent` | core `l0` |
| C ABI `l1` | `l0` set + `tools` | core `l1`, plus the `tools` aggregate |
| C ABI `l2` | `l1` set + `workflow` | core `l2`, meaning full capabilities |
| C ABI `full` | `react_agent`, `tools`, `workflow`, `duplex_agent` | core `full`; adds the binding-level `duplex_agent` interface compared with C ABI `l2` |
| NAPI `l0` | No additional capability features; foundational binding interfaces remain | core `l0`; core ReAct support does not automatically enable the NAPI `react_agent` interface |
| NAPI `l1` | `react_agent`, `controller_agent`, `models`, `tools`, `store` | core `l1` plus `controller_agent` and three aggregates; broader than selecting core `l1` alone |
| NAPI `l2` | `l1` set + `a2a_server`, `duplex_agent`, `memory`, `workflow`, `multi_agent` | core `l2`; binding features `plugin`, `runner`, and `a2a_client` are not enabled |
| NAPI `full` | All 13 binding capability features | core `full`; includes those three additional binding switches compared with NAPI `l2` |

NAPI `tools` and `duplex_agent` enable the binding's `react_agent`; `runner` enables `react_agent` and `controller_agent`. NAPI `controller_agent` also enables core `react_agent` for its built-in ReAct task executor without enabling the binding's ReAct interface. Selecting only NAPI `react_agent` does not enable the Controller runtime. Use `l0,<capability>` as the starting combination when extending NAPI with one capability.

| Check | Repository-root command (PowerShell / Bash) |
| --- | --- |
| C ABI L0 | `cargo check -p openjiuwen-capi --lib --locked --no-default-features --features l0,max_level_info` |
| NAPI L1 | `cargo check -p openjiuwen-napi --lib --locked --no-default-features --features l1,max_level_info` |

NAPI host checks validate Rust feature combinations. Building actual OHOS libraries, checking registration, and running on devices require the HarmonyOS SDK and target toolchain; see the [HarmonyOS integration and build guide (Chinese)](../../../zh/2.开发指南/基础功能/鸿蒙版本/集成与构建.md).

## 6. Definition, maintenance, and verification

This guide is maintained manually. Cargo does not read configuration from it, and it is not automatically generated from source. Executable definitions live in manifests; actual compilation boundaries live in Rust conditional compilation.

| Content | Maintenance location / evidence |
| --- | --- |
| Core names, defaults, dependencies, and tiers | `[features]` in [`crates/core/Cargo.toml`](../../../../crates/core/Cargo.toml) |
| Whole-module gates | `#[cfg(feature = "...")]` in [`crates/core/src/lib.rs`](../../../../crates/core/src/lib.rs) |
| Second-level implementations and exports | [`models.rs`](../../../../crates/core/src/models.rs), [`tools.rs`](../../../../crates/core/src/tools.rs), [`store.rs`](../../../../crates/core/src/store.rs), [`memory.rs`](../../../../crates/core/src/memory.rs), and their submodules |
| Binding capabilities and tiers | [`capi/Cargo.toml`](../../../../crates/ffi/capi/Cargo.toml), [`napi/Cargo.toml`](../../../../crates/ffi/napi/Cargo.toml), [`py/Cargo.toml`](../../../../crates/ffi/py/Cargo.toml), [`jni/Cargo.toml`](../../../../crates/ffi/jni/Cargo.toml) |
| Architectural dependency constraints | [`docs/architecture/ARCHITECTURE.zh.md`](../../../architecture/ARCHITECTURE.zh.md) |
| Core combination checks | [`feature-matrix.sh`](../../../../scripts/ci/feature-matrix.sh): `full` coverage, tiers, individual features, and FFI checks |
| L0 dependency and resource checks | [`feature-gate-l0.sh`](../../../../scripts/ci/feature-gate-l0.sh): dependencies, size, and RSS; [`feature-gate-size.sh`](../../../../scripts/ci/feature-gate-size.sh): binding artifact size |
| NAPI combinations and interface sets | [`napi-tiers.sh`](../../../../scripts/ci/napi-tiers.sh), [`surfaces.toml`](../../../../crates/ffi/napi/surfaces.toml) |

Changes to feature names, defaults, dependencies, tiers, or actual `cfg` boundaries require corresponding Chinese / English documentation, binding, and example updates. Verify trimming with a package-specific `cargo check --lib --locked --no-default-features --features <combination>`. Tests and combined workspace builds can merge features requested by other consumers, so inspect the effective dependency graph separately. Full tests verify behavior and compatibility.
