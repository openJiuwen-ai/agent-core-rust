# 41 数据结构路径对照：Java 内核 vs Rust JNI vs Rust core

> 快照：2026-08-06 · 与 `scripts/check_41_data_contract.py` 的 41 类型清单一致  
> V1 公开符号：`python3 scripts/check_41_data_contract.py` → **41/41 OK**  
> 本表列的是**文件路径**；「同名 twin」指 core 中存在同名 `struct`/`enum`/`trait`/`type`。

## 路径根

| 列 | 根目录 |
|----|--------|
| Java 内核 (gold) | `Jiuwen-BBP/openjiuwen_extension` 或 `openjiuwen_src` 下 `.../com/openjiuwen/` |
| Rust JNI (.java) | `agent-core-rust/crates/openjiuwen-jni/java/com/openjiuwen/` |
| Rust core (.rs) | `agent-core-rust/crates/openjiuwen-core/src/` |

## 汇总

| 指标 | 现状 |
|------|------|
| FQCN / 三侧文件齐 | 41/41 |
| 公开符号齐 (V1) | 41/41 |
| core 同名 twin | 41/41 |
| 类型自身声明 `native` | **0/41**（均为 Java 孪生信封；Agent 等经 `Jni*` 门面进 Rust不计入） |
| `.rs` 文件名 ↔ Java 驼峰 | 能对齐的已改；共文件与逻辑漂移项仍见备注 |

## 对照表

| # | 类型 | 桶 | Java 内核 (.java) | Rust JNI (.java) | Rust core (.rs) | 备注 |
|---|------|----|-------------------|------------------|-----------------|------|
| 1 | `DuplexGatedToolKeys` | ext | `openjiuwen_extension/src/main/java/com/openjiuwen/core/duplexagent/DuplexGatedToolKeys.java` | `java/com/openjiuwen/core/duplexagent/DuplexGatedToolKeys.java` | `duplexagent/duplex_gated_tool_keys.rs` | Java facade→GatedToolCallKeys；core twin 转发；无类型级 native |
| 2 | `McpAsyncTaskProgressPayload` | ext | `openjiuwen_extension/src/main/java/com/openjiuwen/core/duplexagent/async/api/McpAsyncTaskProgressPayload.java` | `java/com/openjiuwen/core/duplexagent/async/api/McpAsyncTaskProgressPayload.java` | `duplexagent/async_tasks/api/mcp_async_task_progress_payload.rs` |  |
| 3 | `DuplexControllerConfig` | ext | `openjiuwen_extension/src/main/java/com/openjiuwen/core/duplexagent/base/DuplexControllerConfig.java` | `java/com/openjiuwen/core/duplexagent/base/DuplexControllerConfig.java` | `duplexagent/base/duplex_controller_config.rs` |  |
| 4 | `MatchContext` | ext | `openjiuwen_extension/src/main/java/com/openjiuwen/core/duplexagent/matcher/MatchContext.java` | `java/com/openjiuwen/core/duplexagent/matcher/MatchContext.java` | `duplexagent/matcher/match_context.rs` |  |
| 5 | `MatchResult` | ext | `openjiuwen_extension/src/main/java/com/openjiuwen/core/duplexagent/matcher/MatchResult.java` | `java/com/openjiuwen/core/duplexagent/matcher/MatchResult.java` | `duplexagent/matcher/match_result.rs` |  |
| 6 | `ReactRuntimeConfig` | ext | `openjiuwen_extension/src/main/java/com/openjiuwen/core/duplexagent/react/ReactRuntimeConfig.java` | `java/com/openjiuwen/core/duplexagent/react/ReactRuntimeConfig.java` | `duplexagent/react/react_runtime_config.rs` |  |
| 7 | `BackgroundDelegationCompletionPayload` | ext | `openjiuwen_extension/src/main/java/com/openjiuwen/core/duplexagent/schema/BackgroundDelegationCompletionPayload.java` | `java/com/openjiuwen/core/duplexagent/schema/BackgroundDelegationCompletionPayload.java` | `duplexagent/schema/background_delegation_completion_payload.rs` | 已从 `background_completion.rs` 抽出；`from_map` 对齐 Java 只读 `had_placeholder`；formatter/`to_input_event*` 仍在伴生模块并 re-export |
| 8 | `PendingRemoteView` | ext | `openjiuwen_extension/src/main/java/com/openjiuwen/core/duplexagent/schema/PendingRemoteView.java` | `java/com/openjiuwen/core/duplexagent/schema/PendingRemoteView.java` | `duplexagent/schema/pending_remote_view.rs` |  |
| 9 | `SyntheticTaContent` | ext | `openjiuwen_extension/src/main/java/com/openjiuwen/core/duplexagent/schema/SyntheticTaContent.java` | `java/com/openjiuwen/core/duplexagent/schema/SyntheticTaContent.java` | `duplexagent/schema/synthetic_ta_content.rs` | 已由 `in_flight_placeholder.rs` 改名；`type` alias → `InFlightPlaceholderContent` |
| 10 | `AgentStreamEvent` | ext | `openjiuwen_extension/src/main/java/com/openjiuwen/core/duplexagent/stream/AgentStreamEvent.java` | `java/com/openjiuwen/core/duplexagent/stream/AgentStreamEvent.java` | `duplexagent/stream/agent_stream_event.rs` |  |
| 11 | `AgentStreamEventType` | ext | `openjiuwen_extension/src/main/java/com/openjiuwen/core/duplexagent/stream/AgentStreamEventType.java` | `java/com/openjiuwen/core/duplexagent/stream/AgentStreamEventType.java` | `duplexagent/stream/agent_stream_event_type.rs` |  |
| 12 | `McpTaskStatusMessages` | ext | `openjiuwen_extension/src/main/java/com/openjiuwen/core/foundation/tool/mcp/task/McpTaskStatusMessages.java` | `java/com/openjiuwen/core/foundation/tool/mcp/task/McpTaskStatusMessages.java` | `foundation/tool/mcp/task/mcp_task_status_messages.rs` | core 为 unit struct + 关联方法 |
| 13 | `McpTaskToolCard` | ext | `openjiuwen_extension/src/main/java/com/openjiuwen/core/foundation/tool/mcp/task/McpTaskToolCard.java` | `java/com/openjiuwen/core/foundation/tool/mcp/task/McpTaskToolCard.java` | `foundation/tool/mcp/task/mcp_task_tool_card.rs` | 已由 `tool_card.rs` 改名对齐 |
| 14 | `ToolCallInputsWithMeta` | ext | `openjiuwen_extension/src/main/java/com/openjiuwen/core/singleagent/rail/ToolCallInputsWithMeta.java` | `java/com/openjiuwen/core/singleagent/rail/ToolCallInputsWithMeta.java` | `single_agent/rail.rs` | 定义在 single_agent/rail.rs |
| 15 | `ContextEngineConfig` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/context/schema/ContextEngineConfig.java` | `java/com/openjiuwen/core/context/schema/ContextEngineConfig.java` | `context_engine/context_engine_config.rs` | 已由 `config.rs` 改名对齐 |
| 16 | `ControllerOutput` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/controller/schema/ControllerOutput.java` | `java/com/openjiuwen/core/controller/schema/ControllerOutput.java` | `controller/schema/controller_output.rs` |  |
| 17 | `ControllerOutputChunk` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/controller/schema/ControllerOutputChunk.java` | `java/com/openjiuwen/core/controller/schema/ControllerOutputChunk.java` | `controller/schema/controller_output.rs` | 与 ControllerOutput 同文件 |
| 18 | `ControllerOutputPayload` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/controller/schema/ControllerOutputPayload.java` | `java/com/openjiuwen/core/controller/schema/ControllerOutputPayload.java` | `controller/schema/controller_output.rs` | 与 ControllerOutput 同文件 |
| 19 | `DataFrame` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/controller/schema/DataFrame.java` | `java/com/openjiuwen/core/controller/schema/DataFrame.java` | `controller/schema/data_frame.rs` | 已由 `dataframe.rs` 改名对齐 |
| 20 | `EventType` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/controller/schema/EventType.java` | `java/com/openjiuwen/core/controller/schema/EventType.java` | `controller/schema/event_type.rs` | 已从 `event.rs` 抽出；仍多 Rust-only `FollowUp`（未从枚举拆出） |
| 21 | `Task` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/controller/schema/Task.java` | `java/com/openjiuwen/core/controller/schema/Task.java` | `controller/task.rs` |  |
| 22 | `AssistantMessage` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/foundation/llm/schema/AssistantMessage.java` | `java/com/openjiuwen/core/foundation/llm/schema/AssistantMessage.java` | `foundation/llm/message.rs` | 与多消息类型同文件 message.rs |
| 23 | `BaseMessage` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/foundation/llm/schema/BaseMessage.java` | `java/com/openjiuwen/core/foundation/llm/schema/BaseMessage.java` | `foundation/llm/message.rs` | 与多消息类型同文件 message.rs |
| 24 | `ModelRequestConfig` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/foundation/llm/schema/ModelRequestConfig.java` | `java/com/openjiuwen/core/foundation/llm/schema/ModelRequestConfig.java` | `foundation/llm/model_request_config.rs` | 已由 `config.rs` 改名；同文件还有 ModelClientConfig |
| 25 | `SystemMessage` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/foundation/llm/schema/SystemMessage.java` | `java/com/openjiuwen/core/foundation/llm/schema/SystemMessage.java` | `foundation/llm/message.rs` | 与多消息类型同文件 message.rs |
| 26 | `ToolCall` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/foundation/llm/schema/ToolCall.java` | `java/com/openjiuwen/core/foundation/llm/schema/ToolCall.java` | `foundation/llm/tool_call.rs` |  |
| 27 | `ToolMessage` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/foundation/llm/schema/ToolMessage.java` | `java/com/openjiuwen/core/foundation/llm/schema/ToolMessage.java` | `foundation/llm/message.rs` | 与多消息类型同文件 message.rs |
| 28 | `UserMessage` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/foundation/llm/schema/UserMessage.java` | `java/com/openjiuwen/core/foundation/llm/schema/UserMessage.java` | `foundation/llm/message.rs` | 与多消息类型同文件 message.rs |
| 29 | `ToolCard` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/foundation/tool/ToolCard.java` | `java/com/openjiuwen/core/foundation/tool/ToolCard.java` | `foundation/tool/tool_card.rs` | 已由 `base.rs` 改名；同文件还有 `Tool` trait |
| 30 | `McpServerConfig` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/foundation/tool/mcp/McpServerConfig.java` | `java/com/openjiuwen/core/foundation/tool/mcp/McpServerConfig.java` | `foundation/tool/mcp/mcp_server_config.rs` | 已从 `mcp/mod.rs` 抽出 |
| 31 | `McpToolCard` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/foundation/tool/mcp/McpToolCard.java` | `java/com/openjiuwen/core/foundation/tool/mcp/McpToolCard.java` | `foundation/tool/mcp/mcp_tool_card.rs` | 已从 `mcp/mod.rs` 抽出 |
| 32 | `ToolInfo` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/foundation/tool/schema/ToolInfo.java` | `java/com/openjiuwen/core/foundation/tool/schema/ToolInfo.java` | `foundation/tool/tool_info.rs` | 已由 `schema.rs` 改名；同文件还有 McpToolInfo |
| 33 | `RunnerConfig` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/runner/RunnerConfig.java` | `java/com/openjiuwen/core/runner/RunnerConfig.java` | `runner/runner_config.rs` | 已由 `config.rs` 改名；同文件还有 Distributed/MQ 配置 |
| 34 | `Result` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/runner/base/Result.java` | `java/com/openjiuwen/core/runner/base/Result.java` | `runner/base/result.rs` | core 为 `trait Result` + `Ok`/`Error` struct（贴 Java sealed） |
| 35 | `TagMatchStrategy` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/runner/base/TagMatchStrategy.java` | `java/com/openjiuwen/core/runner/base/TagMatchStrategy.java` | `runner/base/tag_match_strategy.rs` | 已由 `tag.rs` 改名；同文件还有 TagUpdateStrategy |
| 36 | `OutputSchema` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/session/stream/OutputSchema.java` | `java/com/openjiuwen/core/session/stream/OutputSchema.java` | `session/stream.rs` | 与 StreamMode 同文件 session/stream.rs |
| 37 | `StreamMode` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/session/stream/StreamMode.java` | `java/com/openjiuwen/core/session/stream/StreamMode.java` | `session/stream.rs` | 与 OutputSchema 同文件 session/stream.rs |
| 38 | `ReActAgentConfig` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/singleagent/agents/ReActAgentConfig.java` | `java/com/openjiuwen/core/singleagent/agents/ReActAgentConfig.java` | `single_agent/react_agent_config.rs` | 字段/`configure*` 对齐 gold；保留手写 Builder + `toConfigMap` 过桥 |
| 39 | `ModelCallInputs` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/singleagent/rail/ModelCallInputs.java` | `java/com/openjiuwen/core/singleagent/rail/ModelCallInputs.java` | `single_agent/rail.rs` | 与 ToolCallInputs* 同文件 rail.rs |
| 40 | `ToolCallInputs` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/singleagent/rail/ToolCallInputs.java` | `java/com/openjiuwen/core/singleagent/rail/ToolCallInputs.java` | `single_agent/rail.rs` | 与 ModelCallInputs 同文件 rail.rs |
| 41 | `AgentCard` | src | `openjiuwen_src/src/main/java/com/openjiuwen/core/singleagent/schema/AgentCard.java` | `java/com/openjiuwen/core/singleagent/schema/AgentCard.java` | `single_agent/agent_card.rs` | 已由 `card.rs` 改名；同文件还有 AgentResult/Artifact/Part |

## 读法

- **Java 内核**：gold 真源（BBP 树）；路径相对于 `Jiuwen-BBP/`。
- **Rust JNI**：同 FQCN 的 Java 孪生（当前无类型级 native）；路径相对于 `openjiuwen-jni/`。
- **Rust core**：同名 twin 所在 `.rs`；多个类型可共文件（见备注）。
- **桶**：`ext` = `openjiuwen_extension`，`src` = `openjiuwen_src`。

