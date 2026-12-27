# core Rust module API

This index follows the public top-level modules of the `openjiuwen-core` crate. API names, visibility, and feature conditions are based on the current crate facade in `crates/core/src/lib.rs` and each module facade. Internal `pub(crate)` paths are not external Rust entry points.

Documentation follows the Python API layout: `core.README.md` is the package overview; `core/<module>.README.md` is the module overview beside its namesake directory; type, trait, and method references live inside `core/<module>/`. Larger areas repeat the same overview-and-directory structure. Overviews provide scope, feature requirements, and navigation; reference pages describe public paths, signatures, parameters, returns, errors, and examples.

Directory names follow the public Rust modules, including `agents`, `context`, and `models`. `core` names the documentation group; Rust imports remain `openjiuwen_core::...`. Directories such as `models/prompt/` and `workflow/components/` group documentation topics; their types are imported through the `models` and `workflow` root facades as specified on each reference page.

```text
API文档/
├── core.README.md
└── core/
    ├── runner.README.md
    ├── runner/
    │   ├── runner.md
    │   └── resource_manager/resource_manager.md
    ├── context.README.md
    └── context/
        ├── config.md
        ├── context_engine.md
        ├── base.md
        ├── processors.README.md
        └── processors/base.md
```

## Prerequisites

```toml
[dependencies]
openjiuwen-core = { version = "0.1", default-features = false, features = ["full", "max_level_off"] }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
serde_json = "1"
```

For device or reduced builds, select the required `l0`, `l1`, or `l2` feature set instead of enabling `full` solely to obtain one type. From the repository root, use PowerShell or Bash with Rust 1.86+ to inspect the public surface:

```text
cargo doc --locked -p openjiuwen-core --no-deps --no-default-features --features full,max_level_off
cargo tree --locked -p openjiuwen-core -e features
```

## Module index

| Module | Scope | Feature / entry |
| --- | --- | --- |
| [`a2a`](core/a2a.README.md) | Agent2Agent client, server, and protocol conversion | `a2a` is always present; wire client requires `a2a_client`, server requires `a2a_server` |
| [`agents`](core/agents.README.md) | Agent, ReAct, abilities, rails, registries, and runtime facade | Shared contracts, config, and skills are always present; see module feature details for implementations, runtime, registry entries, and memory rails |
| [`common`](core/common.README.md) | Errors, logging, schemas, and runtime configuration | Always present |
| [`context`](core/context.README.md) | Context engine, windows, processors, and token counting | Always present |
| [`controller`](core/controller.README.md) | Tasks, events, executors, and scheduling | Shared data and configuration are always available; execution, scheduling, task management, and event queues require `controller` |
| [`duplexagent`](core/duplexagent.README.md) | Session engine, local text and voice turns, MCP and A2A adapters | `duplex_core` / `duplex_local` / `duplex_agent` |
| [`graph`](core/graph.README.md) | Public routing and node-ability types for graph execution | `workflow` |
| [`memory`](core/memory.README.md) | Long-term, graph, lite, and external memory | Root contracts are always present; engines follow `memory-*` features |
| [`models`](core/models.README.md) | Messages, model clients, providers, prompts, and parsers | Core types are always present; providers follow feature gates |
| [`multi_agent`](core/multi_agent.README.md) | Team configuration, sessions, and implementations | `multi_agent` |
| [`plugin`](core/plugin.README.md) | Dynamic-library plugin manager and plugin C ABI types | `plugin` |
| [`remote_agent_access`](core/remote_agent_access.README.md) | A2A / MQ remote Agent access abstractions | `runner` or `a2a_remote` |
| [`runner`](core/runner.README.md) | Runner, AgentRef, and ResourceMgr entry points | Always present; team and MCP surfaces follow feature gates |
| [`session`](core/session.README.md) | Agent, Workflow, and Team sessions and stream output | Always present |
| [`store`](core/store.README.md) | KV, DB, message, vector, index, embedding, and checkpoint storage | Core interfaces are always present; backends follow feature gates |
| [`sys_operation`](core/sys_operation.README.md) | Local code, command, and filesystem operations | Always present |
| [`tools`](core/tools.README.md) | Tool contracts, local functions, and MCP | Core types are always present; local functions and MCP follow feature gates |
| [`workflow`](core/workflow.README.md) | Workflow, nodes, components, and validation | `workflow` |

## Paths and compatibility

- Core surfaces in `context`, `session`, `store`, `models`, and `tools` remain available. Cargo features select optional engines, backends, and providers. `duplexagent`, `graph`, `multi_agent`, `plugin`, and `workflow` are controlled at the crate root.
- Prefer facade paths such as `openjiuwen_core::models::BaseMessage` and `openjiuwen_core::tools::Tool`.
- `single_agent` has been split into the private `agent_base`, `react_agent`, and `controller_agent` modules; skill implementations live in private `skills`. Access these capabilities through `agents`. Historical `foundation` and `context_engine` paths are also unsupported in new external code.
- `pub(crate)` submodules, test fixtures, and FFI-only adapters are excluded from this API index. Use Rustdoc as the source for exact signatures, lifetimes, `Send` bounds, and error types.

## Related references

- [API documentation entry](Readme.md)
- [Previous Rust API entry and path migration](OpenJiuwen%20Rust%20API%20文档.md)
- [LongTermMemory reference](core/memory/long_term_memory.md)
- [Core architecture constraints](../../../architecture/ARCHITECTURE.zh.md)
