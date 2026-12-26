# OpenJiuwen Rust API documentation

## Module entries

| Goal | API reference |
| --- | --- |
| Agents, configuration, executors, and registries | [agents](core/agents.README.md), [agent_registry](core/agents/agent_registry.md) |
| Execution and resource registration | [Runner](core/runner/runner.md), [ResourceMgr](core/runner/resource_manager/resource_manager.md) |
| Models, messages, and prompts | [models](core/models.README.md) |
| Context and sessions | [context](core/context.README.md), [session](core/session.README.md) |
| Tasks, events, and scheduling | [controller](core/controller.README.md) |
| Tools and MCP | [tools](core/tools.README.md) |
| Lifecycle callbacks and memory rails | [rail](core/agents/rail.README.md) |
| Duplex Agents and remote access | [duplexagent](core/duplexagent.README.md) · [SessionEngine / VoiceTurnRuntime / RPC](core/duplexagent/duplexagent.md), [remote_agent_access](core/remote_agent_access.README.md), [a2a](core/a2a.README.md) |
| Memory and storage | [memory](core/memory.README.md), [store](core/store.README.md), [LongTermMemory](core/memory/long_term_memory.md) |
| Multi-Agent, Workflow, and other modules | [Full module navigation](core.README.md#module-index) |

These names apply to native Rust. Java/JNI class names and lifecycle rules follow the [Java/JNI API (Chinese)](../../../zh/2.开发指南/API文档/OpenJiuwen%20Rust%20API%20%28JNI%29%20文档.md); do not rename them based on Rust type changes.

Android AARs select `l0`, `l1`, `l2`, or `full` through `android-build.conf` and
include only that profile's Java classes and members. L0 provides ReAct, models,
local tools, context, basic sessions/Runner and SysOperation. L1 adds long-term
memory, SQLite and MCP, retaining custom models, Redis, HTTP embedding / reranker
and the external-memory framework, plus the basic A2A client APIs for discovery,
card conversion and task cancellation. L2 and Full also provide DashScope
multimodal, Inference Affinity, REST / OpenAPI tools, A2A server, Controller,
Duplex, workflow and multi-agent; remote-agent hosting and the streaming factory
require L2/Full. SysOperation and its context APIs remain available in every JNI
profile. JNI `l0`, `l1`, `l2` and `full` directly forward the matching Rust Core
presets; `cockipt_device` is the JNI-only combination for the device demo. It enables
`duplex_core` and `multi_agent`, and excludes `tools-mcp`, `memory-external`, Redis
and network-store features. DashScope text chat through
an OpenAI-compatible endpoint remains supported.
Unsupported typed calls fail at Java compilation; shared methods such as
`Runner.runWorkflow` also require L2/Full. Desktop keeps its default Full API.
Use one profile per application and recompile consumers when switching. See the
[JNI build guide](../../../../crates/ffi/jni/README.md#building-the-artifacts).

Local text and voice adapters live under `crates/core/src/duplex_agent/duplex/runtime/` and `crates/core/src/duplex_agent/duplex/voice/`. Both use the public `openjiuwen_core::duplexagent` path. The [Java to Rust source map](../../../architecture/duplex-java-rust.csv) lists 132 file pairs, including the Rust implementations of Java's `foundation` components in their respective modules. See the [Duplex guide](core/duplexagent/duplexagent.md) for the session, protocol and voice APIs.

See the [core overview](core.README.md#prerequisites) for dependency configuration, Rustdoc validation commands, and feature conditions.
