# OpenJiuwen Rust API documentation

The native Rust API follows the Python API documentation layout in the [core module APIs](core.README.md): module overviews use `core/<module>.README.md`, and references live in matching directories. `core` is a documentation group; Rust imports remain `openjiuwen_core::...`.

This page preserves the previous entry and path migration index. Module references maintain current signatures, parameters, returns, errors, features, and compilable examples. The [source location index (Chinese)](../../../zh/2.开发指南/API文档/OpenJiuwen%20Rust%20API%20对外接口完整索引.md) locates implementations; implementation directories are not necessarily public.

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
| Duplex Agents and remote access | [duplexagent](core/duplexagent.README.md), [remote_agent_access](core/remote_agent_access.README.md), [a2a](core/a2a.README.md) |
| Memory and storage | [memory](core/memory.README.md), [store](core/store.README.md), [LongTermMemory](LongTermMemory.md) |
| Multi-Agent, Workflow, and other modules | [Full module navigation](core.README.md#module-index) |

## Path migration

| Former path or name | Current public entry | Compatibility and conditions |
| --- | --- | --- |
| `agents::ReActAgentConfig` | `agents::ReActConfig` | Deprecated alias remains; JSON fields are unchanged |
| `controller::ReactTaskExecutor` | `agents::ReactTaskExecutor` | Former path removed; requires both `react_agent` and `controller` |
| ReAct / Controller functions in `duplexagent::agent_registry` | `agents::agent_registry` | Entries require `react_agent` / `controller_agent` respectively; Duplex functions retain their path |
| `agents::rail::AgentRef::as_controller_agent()` | `is_controller_agent() -> bool` | Former method removed; update custom implementations |
| `single_agent::*` | `agents::*` | Contract and implementation directories are private; use facade exports |
| `foundation::llm::*` | `models::*` | Use selected exports from the models root facade |
| `foundation::tool::*` | `tools::*`, `tools::mcp::*` | MCP requires `tools-mcp` |
| `context_engine::*` | `context::*` | Use public context types and processor contracts |
| `runner::runner::{Runner, AgentRef}`, `runner::resource::ResourceMgr` | `runner::{Runner, AgentRef, ResourceMgr}` | Submodules are internal |
| `session::session::Session` | `session::Session` | Use the session root facade |
| `controller::modules::*` | `controller::*` | Use execution contracts exported by the Controller root facade |

These names apply to native Rust. Java/JNI class names and lifecycle rules follow the [Java/JNI API (Chinese)](../../../zh/2.开发指南/API文档/OpenJiuwen%20Rust%20API%20%28JNI%29%20文档.md); do not rename them based on Rust type changes.

See the [core overview](core.README.md#prerequisites) for dependency configuration, Rustdoc validation commands, and feature conditions.
