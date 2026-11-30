# openjiuwen_core::agents

[Module overview](../agents.README.md)

Facade: `crates/core/src/agents.rs`. Shared contracts, ReAct, and Controller Agent implementations live in the private `agent_base/`, `react_agent/`, and `controller_agent/` directories. External Rust applications use `openjiuwen_core::agents`.

## Core types

| API | Purpose |
| --- | --- |
| `BaseAgent` | Invoke, stream, and resource-release contract for Agents |
| `ReActConfig` | Model, prompt, context, and iteration configuration; always exported |
| `ReActAgent` | Built-in ReAct Agent; requires `react_agent` |
| `ReactTaskExecutor` | Adapts ReAct calls to the Controller `TaskExecutor`; requires both `react_agent` and `controller` |
| `AgentCard` | Agent id, name, description, and input/output declarations |
| `AbilityManager` / `BaseAbilityManager` / `Ability` | Register, resolve, and execute Tool or Agent abilities |
| `AgentResult`, `Artifact`, `Part` | Agent results and multimodal or structured content |
| `ControllerAgent` | Wrap Controller task execution as an Agent; requires `controller_agent` |
| `AgentCallback` / `AgentCallbackManager` | Manage callbacks and lifecycle events |
| `PromptMode`, `PromptSection`, `SystemPromptBuilder` | Compose a system prompt |
| `InterruptRequest`, `ToolCallInterruptRequest`, and related types | Represent Tool or Agent interruption requests |

## Grouped facades

- `agents::rail`: `AgentRail`, callback context/events, `RailExecutor`, `RailOutcome`, retry and force-finish requests.
- `agents::skills`: `Skill`, `SkillManager`, `SkillUtil`, and `GitHubTree`; always exported.
- `agents::runtime`: resumable ReAct runtime, Tool decisions, interaction requests, execution snapshots, session storage, and budget types; requires `react_agent`.
- `agents::agent_registry`: process-local ReAct / Controller Agent registries; entries require `react_agent` / `controller_agent` respectively. See [registry APIs](agent_registry.md).

`MemoryRail` requires `memory-external`; `ReActAgentMemoryRail` requires `memory-longterm`. These types are absent when their features are disabled.

```rust
use openjiuwen_core::agents::{AgentCard, ReActConfig};
use openjiuwen_core::agents::rail::AgentRail;

fn describe(card: &AgentCard, _config: &ReActConfig) {
    println!("agent={:?}", card);
}

fn install_rail<T: AgentRail + 'static>(_rail: T) {}
```

## ReActConfig

`ReActConfig::new()` and `Default::default()` use the same defaults: `model_provider="openai"`, `max_iterations=5`, and `prompt_mode="full"`. Model name, credentials, endpoint, and prompt template name are empty; template and processor lists are empty; optional settings are `None`; context settings use `ContextEngineConfig::default()`. Configure a valid model connection and request before invoking a model.

Fields have serde defaults, allowing partial JSON configurations. `ReActAgentConfig` remains a type alias marked `#[deprecated]`; the Rust type rename does not change JSON keys. Use `ReActConfig` in new code. The Java/JNI `ReActAgentConfig` class name follows the Java binding.

## ReactTaskExecutor

Requires both `react_agent` and `controller`. Standalone ReActAgent calls do not need this adapter. Enabling only `react_agent` excludes it and does not enable the Controller runtime. Consumers using the adapter must explicitly add `controller` to their existing `react_agent` selection; the default `full` configuration already includes both.

The public path is `openjiuwen_core::agents::ReactTaskExecutor`. Its constructor is `new(card: AgentCard, react_config: ReActConfig, task_manager: Arc<AsyncTaskManager>) -> Self`; import `AsyncTaskManager` from `openjiuwen_core::controller`. It creates a ReAct Agent and a separate session for each task, then emits a completion or failure chunk. Pause and cancellation are currently unsupported. The old `controller::ReactTaskExecutor` path has been removed.

## Lifecycle

Agents are commonly held by `runner::ResourceMgr` and created through a factory. Keep an `AgentCard` identity stable after registration. Async callbacks must meet the trait's `Send + Sync` bounds. Use `InvocationContext` for data within one invocation, and Session or runtime state providers for data shared across turns.

Historical paths such as `openjiuwen_core::single_agent::*` and `foundation` are not current external facades. `agent_base`, `react_agent`, `controller_agent`, and `skills` are also private root modules; use the `agents` paths listed above.

## Related references

- [rail](rail.README.md): Lifecycle callbacks
- [agent_registry](agent_registry.md): Process-local Agent registration and removal
