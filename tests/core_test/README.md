# agent_core_rust

Black-box contract/component tests for the Rust `openjiuwen-core` crate,
migrated from the two Java suites:

- `agent-core-contract` (25 classes, 121 tests)
- `extension-contract` (31 test classes + `SessionTestPorts` support, 135 tests)

The Java split existed because the Java product had two jars
(`agent-core-java` and `agent-core-java-cockpit`). Rust core has no separate
`extension` layer; both suites are migrated into this single Cargo test
package.

Run:

```bash
cargo test -p openjiuwen-agent-core-tests
```

## Current status

### Migrated and passing (106 tests; 0 ignored)

| Rust test target | Java source | Tests |
|---|---|---|
| `tests/core_rail_contract.rs` | `contract/rail/RailContractTest` | 10 |
| `tests/core_session_contract.rs` | `contract/session/AgentSessionApiContractTest` | 5 |
| `tests/core_context_contract.rs` | `contract/context/ContextEngineContractTest` | 9 |
| `tests/core_schema_contract.rs` | `contract/schema/LlmSchemaContractTest` | 6 |
| `tests/core_controller_contract.rs` | `contract/controller/ControllerSchemaContractTest` | 6 |
| `tests/core_mcp_contract.rs` | `contract/mcp/McpConfigContractTest` | 3 |
| `tests/core_runner_contract.rs` | `contract/runner/RunnerContractTest` | 4 |
| `tests/ext_controller_converter.rs` | `extension/.../ControllerOutputConverterFunctionalTest` | 6 |
| `tests/ext_model_call_id.rs` | `extension/.../ModelCallIdScenarioTest` | 1 |
| `tests/ext_kv_store.rs` | `extension/.../InMemoryKvStoreFunctionalTest` | 4 |
| `tests/ext_concurrent_context.rs` | `extension/.../ConcurrentContextEngineFunctionalTest` | 3 |
| `tests/core_scenario_agent_execution.rs` | `contract/scenario/AgentExecutionFunctionalTest` | 7 pass（分片工具名按 Rust 当前行为断言） |
| `tests/core_scenario_exception_cancel.rs` | `contract/scenario/ExceptionAndCancelFunctionalTest` | 2 pass (stream-close case not portable) |
| `tests/core_scenario_context_rail.rs` | `contract/scenario/ContextAndRailFunctionalTest` | 5 pass（offloader 校验按 Rust 当前行为断言） |
| `tests/core_scenario_rail_lifecycle.rs` | `contract/scenario/RailLifecycleFunctionalTest` | 6 pass（工具异常不重试按 Rust 当前行为断言） |
| `tests/core_scenario_llm_protocol.rs` | `contract/scenario/LlmProtocolFunctionalTest` | 4 pass |
| `tests/core_scenario_schema_streaming.rs` | `contract/scenario/SchemaStreamingFunctionalTest` | 3 pass（无 index 分片按 slot 0 行为断言） |
| `tests/core_scenario_context_compression.rs` | `contract/scenario/ContextCompressionFunctionalTest` | 2 pass (reloader tool case not portable) |
| `tests/core_scenario_session_controller_mcp.rs` | `contract/scenario/SessionControllerAndMcpFunctionalTest` | 5 pass（MCP server 名按 tool-not-found 行为断言） |
| `tests/core_scenario_llm_compression.rs` | `contract/scenario/LlmCompressionFunctionalTest` | 1 pass |
| `tests/core_scenario_ability_routing.rs` | `contract/scenario/AbilityManagerRoutingFunctionalTest` | 1 pass (MCP branch only) |
| `tests/core_scenario_interrupt_session.rs` | `contract/scenario/InterruptAndSessionFunctionalTest` | 1 pass (AC-FS-09; interrupt cases need Java harness rails) |
| `tests/core_scenario_workflow_execution.rs` | `contract/scenario/WorkflowExecutionFunctionalTest` | 2 pass (loop case needs crate-internal loop components) |
| `tests/core_scenario_runner_workflow.rs` | `contract/scenario/RunnerAndWorkflowFunctionalTest` | 2 pass (group case needs non-facade team types; skip-validate API absent) |
| `tests/ext_model_factory.rs` | `extension/.../ExtensionModelFactoryScenarioTest` | 2 pass |
| `tests/ext_model_sse.rs` | `extension/.../ModelSseScenarioTest` | 2 pass (idle-timeout case not portable) |
| `tests/ext_model_http_parsing.rs` | `extension/.../ModelHttpParsingScenarioTest` | 3 pass（UTF-8 有损解码 / 畸形 SSE 忽略按 Rust 当前行为断言） |
| `tests/ext_mcp_task_scenario.rs` | `extension/.../McpTaskScenarioTest` | 1 pass (metadata/cards; RPC steps internal) |

### Pending functional/scenario migration

These Java classes need the Rust fake-model/fake-tool fixtures (and, for the
extension scenarios, the duplex/session/awareness/MCP harness) before their
tests can be ported 1:1:

- **Core scenarios (5 classes)**: `McpLifecycleFunctionalTest`,
  `ControllerRoutingFunctionalTest`, `TaskSchedulerFunctionalTest`,
  `McpTransportFunctionalTest`, `ControllerIntentExtendedFunctionalTest`.
- **Extension integration (2 remaining classes)**:
  `ModelHttpFunctionalTest`, `ModelHttpCancellationAndTimeoutTest`.
- **Extension session/adapter core (2 classes)**:
  `DuplexSessionLoopFunctionalTest`, `A2aIngressAndProtocolFunctionalTest`.
- **Extension scenarios (16 remaining classes)**: the 16 remaining files under
  `extension/contract/scenario/`.
- **Extension MCP scenarios (3 remaining classes)**: the three remaining
  `core/foundation/tool/mcp/**` scenario tests.

## Java → Rust contract differences

The Rust core is not a line-by-line clone of the Java API. When a Java method
has no Rust public counterpart, the test covers the closest public contract and
the difference is documented in the test file:

- Java `Task` defaults to `TaskStatus.UNKNOWN`; Rust defaults to `SUBMITTED`.
  Rust `Task::new` only trims and leaves required-field checks to `validate()`.
- Java `AgentSessionApi.updateState` deep-merges nested maps and removes
  entries mapped to `null`; Rust `SessionState::update_global` replaces
  top-level keys.
- Java `ContextEngine` keys contexts by `(contextId, sessionId)`; Rust keys by
  `sessionId`, with `ModelContext::context_id` as informational metadata.
- Java `SteeringQueue` is not re-exported by `openjiuwen_core::agents::rail`,
  so the steering binding case cannot be black-box tested from this crate.
- Java `McpServerConfigUtils` (`normalizeIdentity`, `sameConnectionConfig`) is
  crate-internal in Rust and is therefore not reachable from a black-box
  integration test. The same-behavior unit tests remain in
  `crates/core/src/tools/mcp/mcp_server_config_utils.rs`.
- Java `ModelCallIdContext` stores its id in a `ThreadLocal`; Rust stores it in
  a tokio task-local scope, so `get()` outside a bound round scope is empty.
- Java `ControllerOutput` accepts heterogeneous `List<Object>` (chunks and
  bare `OutputSchema`); Rust types it as `OutputData::{Chunks, Map}` and wraps
  non-controller frames as chunks.
- Java `JdkModelHttpEngine`/`EngineBackedOpenAiCompatibleModelClient` have no
  same-named classes in Rust; HTTP/SSE coverage lives in the Rust model client
  tests and is being migrated separately.
