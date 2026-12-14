# Rust Compilation Features and Capability Trimming

This guide explains Cargo features in `openjiuwen-core`, preset tiers, and main dependencies. [中文](../Rust编译特性与功能裁剪.md)

## 1. First-level and second-level features

### 1.1 Organization

| Category | Count | Purpose | Examples |
| --- | ---: | --- | --- |
| First-level features | 19 | Organize capabilities by module; `models`, `tools`, `store`, and `memory` each aggregate all their second-level features | `models`, `workflow`, `react_agent`, `skills` |
| Second-level features | 21 | Select model providers, tool types, storage backends, or memory engines | `models-openai`, `tools-mcp`, `store-sqlite` |
| Internal support features | 5 | Express shared Agent implementation or cross-module capabilities, enabled by higher-level features; `net-http` additionally carries the external `reqwest` dependency | `controller`, `multi_agent_bridge`, `net-http` |
| Tier features | 4 | Provide preset capability combinations that can be extended | `l0`, `l1`, `l2`, `full` |
| Default entry | 1 | Enable all capabilities and the default logging ceiling | `default = ["max_level_debug", "full"]` |
| Logging features | 6 | Independently control the compile-time logging ceiling; select at most one | `max_level_info` |

There are currently 56 declared features. First-level and second-level describe feature organization, independently of `l0/l1/l2` tiers and architectural layers. Only `models`, `tools`, `store`, and `memory` currently have second-level features. `skills` is a first-level feature with no second-level features. `duplex_core` is the local Duplex core without MCP; `duplex_local = duplex_core + tools-mcp`; `duplex_agent = duplex_local + a2a_remote`. `net-http` is the cross-module outbound HTTP(S) client base (`dep:reqwest`); it is not sliced by directory and is enabled automatically by the ten network-consuming features (see §3.1).

### 1.2 Feature and tier matrix

This table applies to **Rust core built on its own with default features disabled**. `Yes` means the feature on that row is enabled directly or transitively by the tier. When a second-level feature is listed, that is the feature being checked; the first-level column only identifies its group. `—` means the feature is not enabled, which does not necessarily remove its entire module.

JNI/AAR `l0/l1/l2/full` directly forward the matching Core presets. The trimmed
device combinations are JNI-only `cockipt_device` (SQLite / long-term memory /
`multi_agent` + `duplex_local`, which brings MCP) and `cockipt_device_no_mcp`
(the same device basics with `duplex_core` instead, so no MCP); both exclude A2A
and `memory-external`, Redis and HTTP embedding/reranker backends. Host Embedding
callbacks are available on both device profiles.
See [JNI compilation features and capability trimming](JNI编译特性与功能裁剪.md)
for configuration, Java API boundaries and migration. Core presets remain unchanged.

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
| skills | `skills` | — | `SKILL.md` skill assets, GitHub fetch, and skill prompt text | — | — | Yes | Yes |
| memory | `memory` | `memory-core` | Shared memory contracts, errors, and events | — | Yes | Yes | Yes |
| memory | `memory` | `memory-longterm` | Long-term memory engine (model extraction + search + management surface) | — | Yes | Yes | Yes |
| memory | — | `memory-longterm-lite` | Standalone Lite long-term memory engine, enabled explicitly | — | — | — | — |
| memory | `memory` | `memory-graph` | Knowledge graph memory engine | — | — | Yes | Yes |
| memory | `memory` | `memory-lite` | File-based coding memory and SQLite indexes | — | — | Yes | Yes |
| memory | `memory` | `memory-external` | External memory provider framework | — | Yes | Yes | Yes |
| memory | `memory` | `memory-external-openjiuwen` | `OpenJiuwenMemoryProvider` adapter | — | — | Yes | Yes |
| memory | `memory` | `memory-dreaming` | Idle-time background memory scheduling | — | — | Yes | Yes |
| workflow | `workflow` | — | Workflows and their graph execution engine | — | — | Yes | Yes |
| react_agent | `react_agent` | — | ReAct Agent | Yes | Yes | Yes | Yes |
| controller_agent | `controller_agent` | — | Controller Agent | — | — | Yes | Yes |
| duplex_agent | `duplex_core` | — | Local Duplex core without MCP / A2A (DuplexReActAgent, controller, duplex turns, in-process P2P) | — | — | Yes | Yes |
| duplex_agent | `duplex_local` | — | Local Duplex surface = `duplex_core` + MCP (no A2A) | — | — | Yes | Yes |
| duplex_agent | `duplex_agent` | — | Full Duplex Agent (local surface + remote A2A) | — | — | Yes | Yes |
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
| `memory-longterm` | This is the valid feature name; `memory-long-term` is not. |
| `memory-longterm-lite` vs `memory-lite` | The former is the fast-path subset of the long-term memory engine (K-V triples, host-storage mode, the compile surface of memory AAR 0.2.0); the latter is the file-based coding memory engine (`memory::lite`, own SQLite index). The two are unrelated. |
| `memory-external-openjiuwen` | L1 does not include this adapter. Enabling both `memory-longterm` and `memory-external` does not automatically enable it. |

### 1.3 Internal support features

| Feature | Enabled by | L0 | L1 | L2 | FULL |
| --- | --- | :---: | :---: | :---: | :---: |
| `controller` | `controller_agent`, `duplex_agent` | — | — | Yes | Yes |
| `operator` | `react_agent` | Yes | Yes | Yes | Yes |
| `global_resource_registry` | `react_agent`, `multi_agent` | Yes | Yes | Yes | Yes |
| `multi_agent_bridge` | `multi_agent` | — | — | Yes | Yes |
| `net-http` | `models-openai`, `models-inference-affinity`, `tools-rest`, `tools-mcp`, `store-net`, `memory-external`, `memory-lite`, `skills`, `workflow`, `a2a_remote` (`models-dashscope` transitively through `models-openai`) | Yes | Yes | Yes | Yes |

`net-http` carries `dep:reqwest` (0.12 + rustls). The two always-compiled touch points are gated with the knives: the three TLS `ClientBuilder` helpers in `common::security` follow `net-http`, and the well-known card resolver in `a2a/client/discovery` is folded into `a2a_remote` (its only consumer). L0 brings it through `models-openai`, matching the previous unconditional dependency's behavior.

## 2. Capability combinations in `l0/l1/l2/full`

| Tier | Composition | Main capabilities | Selection criteria |
| --- | --- | --- | --- |
| `l0` | Foundational model / tool / storage features, plus sessions, context, ReAct, and Runner | OpenAI-compatible calls, local function tools, in-process storage, single-Agent execution | Use the basic ReAct path while avoiding MCP, SQLite, Redis, and A2A SDK dependencies |
| `l1` | `l0` plus model providers, MCP / REST, SQLite / Redis / HTTP storage backends, long-term / external memory, and the A2A client | Extended models, tools, persistence, and client integrations | Integrations without requiring Workflow, Duplex, Multi-Agent, or the A2A server |
| `l2` | Currently `l2 = ["full"]` | All core capabilities | Select full capabilities through a preset tier |
| `full` | Aggregates all 19 first-level features | All core capabilities | Use every capability; also the default build's capability set |

Core currently satisfies `l0 ⊆ l1 ⊆ l2 = full`. None of `l0/l1/l2/full` selects a logging ceiling. Only the default entry also enables `max_level_debug`, so `--no-default-features --features full` has a different logging configuration from a default build.

Cargo features are additive: enabling `l0` cannot disable an already-enabled `full`. Disable default features when trimming and check whether other consumers still request full capabilities. For example, building a Python binding with core `full` or the default Full JNI binding can expand the effective core feature set.

## 3. Dependencies

### 3.1 Main automatic dependencies

Beyond the four aggregates, the following dependencies affect combined capabilities and dependency graphs. The table lists direct dependencies, which are expanded transitively. Entries prefixed with `dep:` enable optional third-party dependencies.

| Enabled feature | Automatically enabled features / dependencies | Effect |
| --- | --- | --- |
| `context` | `session` | Context selection includes sessions |
| `skills` | `net-http` | GitHub fetch uses reqwest (`remote_skill_util.rs`) |
| `react_agent` | `operator`, `global_resource_registry` | Includes execution and resource management foundations without enabling the Controller runtime |
| `controller_agent` | `controller` | Includes the shared Controller |
| `workflow` | `react_agent`, `dep:pest`, `dep:pest_derive`, `dep:regex`, `net-http` | Includes ReAct component dependencies; regex for condition and llm component parsing; reqwest for the http tool component; graph execution is compiled with Workflow |
| `duplex_core` | `react_agent`, `controller`, `dep:regex` | Local Duplex core: controller, turns, P2P; no MCP / A2A; regex for XML alignment / closing / progress parsing |
| `duplex_local` | `duplex_core`, `tools-mcp` | Local Duplex surface: adds MCP tasks, no A2A |
| `duplex_agent` | `duplex_local`, `a2a_remote` | Adds A2A remote access and the SDK client |
| `multi_agent` | `react_agent`, `multi_agent_bridge`, `global_resource_registry` | Includes ReAct and team bridging |
| `a2a_server` | `duplex_agent`, `controller_agent`, `store-redis`, `dep:a2a-server-lf`, `dep:axum`, `dep:a2a-pb` | Includes Duplex, the client, and Redis |
| `a2a_client` | `dep:a2a-client-lf`, `dep:reqwest-sdk` | Adds the A2A SDK client and its HTTP dependency |
| `a2a_remote` | `a2a_client`, `net-http` | Enables A2A remote access; can be combined with `react_agent` without Duplex or the Controller runtime; well-known card fetch uses reqwest |
| `plugin` | `dep:libloading` | Adds dynamic library loading |
| `models-dashscope` | `models-core`, `models-openai` | Multimodal implementation reuses OpenAI-compatible chat |
| `models-openai` / `models-inference-affinity` | `models-core`, `net-http` | OpenAI-compatible and Inference Affinity clients use reqwest |
| `tools-mcp` | `tools-core`, `dep:rmcp`, `dep:reqwest-sdk`, `net-http` | Adds the MCP SDK and HTTP dependency |
| `tools-rest` | `tools-core`, `net-http` | HTTP calls for REST tools |
| `store-sqlite` / `store-redis` | `store-core`, plus `dep:rusqlite` / `dep:redis` respectively | Adds the corresponding database dependency |
| `store-net` | `store-core`, `net-http` | HTTP client for the embedding / reranker backends |
| `memory-lite` | `memory-core`, `memory-longterm`, `dep:rusqlite`, `dep:regex`, `net-http` | Adds long-term memory and its own SQLite index; regex for tokenization and file-name checks; reqwest for the HTTP embedding channel; does not enable `store-sqlite` |
| `memory-longterm-lite` | `memory-core` | The long-term memory lite engine (the fast-path subset split out of `memory::long_term` in 2026-12, **does not depend on `memory-longterm`**: the fastpath data files are copied and evolve independently); no model extraction, no SQL storage, no third-party dependencies |
| `memory-graph` | `memory-core`, `dep:regex` | Regex for LLM response parsing |
| `memory-external` | `memory-core`, `net-http` | mem0 / HTTP providers use reqwest |
| `memory-external-openjiuwen` | `memory-external`, `memory-longterm` | Adds the two engine surfaces needed by the OpenJiuwen memory adapter |
| `net-http` | `dep:reqwest` | Outbound HTTP(S) client base (reqwest 0.12 + rustls) plus the TLS helpers in `common::security`; drops out of narrow feature sets (~900 KB) |

Dependency narrowing notes (2026-11-26 AAR slimming):

- `regex` is now optional (attached to `duplex_core` / `memory-graph` / `memory-lite` / `workflow`); the fast-path dictionary matcher and the session / context base parsers were rewritten as deterministic hand-written scanners. The workspace `env_logger` disables the default `regex` feature (the `env_filter` transitive path): `/regex/`-style `RUST_LOG` filters are no longer available, while level / target filtering is unaffected.
- `reqwest` (0.12) is now optional behind the `net-http` knife; 0.13 (`reqwest-sdk`) still follows the `a2a_client` / `tools-mcp` knives, and the two versions remain independent.
