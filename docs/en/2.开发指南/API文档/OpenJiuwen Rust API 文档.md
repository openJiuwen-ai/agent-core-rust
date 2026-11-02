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
| Duplex Agents and remote access | [duplexagent](core/duplexagent.README.md), [remote_agent_access](core/remote_agent_access.README.md), [a2a](core/a2a.README.md) |
| Memory and storage | [memory](core/memory.README.md), [store](core/store.README.md), [LongTermMemory](core/memory/long_term_memory.md) |
| Multi-Agent, Workflow, and other modules | [Full module navigation](core.README.md#module-index) |

These names apply to native Rust. Java/JNI class names and lifecycle rules follow the [Java/JNI API (Chinese)](../../../zh/2.开发指南/API文档/OpenJiuwen%20Rust%20API%20%28JNI%29%20文档.md); do not rename them based on Rust type changes.

See the [core overview](core.README.md#prerequisites) for dependency configuration, Rustdoc validation commands, and feature conditions.
