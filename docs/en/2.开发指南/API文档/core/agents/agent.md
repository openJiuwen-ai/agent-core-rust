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
- `agents::runtime`: resumable ReAct runtime, Tool decisions, interaction requests, execution snapshots, session storage, budget types, and the context compression chain; requires `react_agent`.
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

## Context compression chain (Compression Chain)

`agents::runtime::compression_chain` provides a pluggable pre-compaction chain: after the offloader and before the terminal `FullCompactProcessor`, it runs enabled layers in configuration order and compresses messages down to a target budget. It throttles before terminal compaction and does not replace `FullCompactProcessor`; it is compiled with `react_agent`.

**Disabled by default**: `CompressionChainConfig::default()` has `enabled = false`, so `CompressionChain::run` returns `Ok(None)` without constructing any processor and the existing context pipeline stays byte-for-byte identical. Hosts enable it by injecting a configuration through `ReactRuntimeConfig::compression_chain`; the `FullCompactProcessor` retry, fallback, and overflow-ladder settings are also disabled by default and must be enabled explicitly through the same configuration.

**Public types**:

| Type | Description |
| --- | --- |
| `CompressionChain` | Stateless executor. `run` executes enabled layers in configuration order; returns `Ok(None)` when disabled, and otherwise returns `Option<ChainOutcome>` while writing chain telemetry into `ExecutionSnapshot::compression["chain"]` |
| `CompressionChainConfig` | Whole-chain configuration. `enabled` is the master switch (default `false`); `layers` is the ordered layer list (defaults to Dialogue, CurrentRound, and RoundLevel, all disabled); `target_ratio` is the stop threshold ratio (default 0.7); `max_llm_calls_per_prepare` caps LLM-backed layers per prepare (default 1) |
| `CompressionLayerConfig` | One layer: `kind`, `enabled` (default `false`), optional `trigger_ratio`, `keep_recent`, and layer-specific `options` |
| `CompressionLayerKind` | `Dialogue`, `CurrentRound`, `RoundLevel`, `SessionMemory`, and `MicroCompact`; the first three execute, while the last two are parsed but reported as skipped |
| `RuleCompressionConfig` | Rule-compression switch; currently only the `enabled` field (default `false`) and not executed |
| `ChainStopReason` | Stop reason: `TargetReached`, `LlmBudgetExhausted`, or `LayersExhausted` |
| `ChainLayerOutcome` | Per-layer telemetry: executed/triggered/changed flags, token counts before and after, removed messages, elapsed time, skip or reject reason, failure flag, and first error |
| `ChainOutcome` | Whole-chain result: `changed`, per-layer `layers`, and `stop_reason` |
| `OverflowLadderConfig` | Context-overflow ladder: `enabled` (default `false`), `ratios` (default `[0.85, 0.65, 0.5]`), and `max_attempts` (default 3); when a summary call fails with context-window overflow, the input is shrunk by ratio and retried |

Remaining `CompressionChainConfig` fields and defaults: `rule_compression.enabled=false`, `overflow_ladder.enabled=false`, `transient_retries=0` (transient retries for the summary call; 0 disables), `retry_base_delay_ms=1000`, `fallback=Legacy` (the pre-existing byte-for-byte rollback; other fallback policies are opt-in), and `reject_fallback_over_budget=false`. These FullCompact-related settings are also disabled by default; hosts enable the behaviour explicitly.

```rust
use openjiuwen_core::agents::runtime::{CompressionChainConfig, CompressionLayerKind};

let mut config = CompressionChainConfig::default();
assert!(!config.enabled);
config.enabled = true;
// The default order is Dialogue → CurrentRound → RoundLevel, all disabled.
config.layers[0].enabled = true;
assert_eq!(config.layers[0].kind, CompressionLayerKind::Dialogue);
```

The same configuration can be deserialized from its serde shape (every field has a default), for example `{"enabled": true, "layers": [{"kind": "Dialogue", "enabled": true}]}`.

## Budget counter EstimateTokenCounter

`agents::runtime::budget::EstimateTokenCounter` implements `context::TokenCounter` and estimates tokens as `max(len/3, 1)`, sharing the crate's single ÷3 formula definition point. Its measurement scope matches `ByteTokenCounter` (full JSON serialization of messages and tool schemas); only the divisor changes from 1 to 3. `ReactRuntimeConfig::default()` and `ContextEngine` use it by default. The estimate is for window budgeting only and must not be treated as provider-billed usage.

## Lifecycle

Agents are commonly held by `runner::ResourceMgr` and created through a factory. Keep an `AgentCard` identity stable after registration. Async callbacks must meet the trait's `Send + Sync` bounds. Use `InvocationContext` for data within one invocation, and Session or runtime state providers for data shared across turns.

Historical paths such as `openjiuwen_core::single_agent::*` and `foundation` are not current external facades. `agent_base`, `react_agent`, `controller_agent`, and `skills` are also private root modules; use the `agents` paths listed above.

## Related references

- [rail](rail.README.md): Lifecycle callbacks
- [agent_registry](agent_registry.md): Process-local Agent registration and removal
