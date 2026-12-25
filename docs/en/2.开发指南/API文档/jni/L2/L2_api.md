# L2 / Full profile Java/JNI API summary

[简体中文](../../../../../zh/2.开发指南/API文档/jni/L2/L2_api.md)

This page summarizes the public Java API for Android / JNI profile **`l2`**. Full method signatures: [OpenJiuwen Rust API (JNI) guide](<../../../../../zh/2.开发指南/API文档/OpenJiuwen Rust API (JNI) 文档.md>) (Chinese). Feature trimming: [JNI guide](../../../../../architecture/rust编译特性与功能裁剪/en/JNI编译特性与功能裁剪.md), [Rust guide](../../../../../architecture/rust编译特性与功能裁剪/en/Rust编译特性与功能裁剪.md).

## 1. Profile

Forwards Core `l2`/`full` (currently equivalent). On top of standard L1: Controller, full Duplex (incl. remote A2A), Workflow execution, multi-agent, A2A server, and remote Agent mounting.

Build config:

```ini
core_profile=l2
```

### 1.1 Layout rules

1. The **Module** column matches the Layer / module names in [JNI compilation features](../../../../../architecture/rust编译特性与功能裁剪/en/JNI编译特性与功能裁剪.md) `1.1 (`models`, `tools`, `runner`, `react_agent`, `duplex_agent`, `multi_agent`, `a2a_client`, …). Modules not enabled on this profile are omitted.
2. **`common (shared base)`** is not a Cargo-matrix row; it documents shared SysOperation / logging / error types present on every profile.
3. **Table 1 (functional APIs)**: the Interface column uses method / entry symbols; Description is English prose. Full signatures: [JNI API guide](<../../../../../zh/2.开发指南/API文档/OpenJiuwen Rust API (JNI) 文档.md>).
4. **Table 2 (data structures)**: type names only (schema / config / result / enum); Description is English prose.
5. **Device profile is non-linear**: do not assume L0 ⊂ L1 ⊂ L2 for `cockipt_device`; follow this page and the matrix column.

## 2. Functional APIs

| Module | Java class | Interface | Description |
| --- | --- | --- | --- |
| runner | `Runner` | `resourceMgr()` | Get process-level ResourceMgr singleton |
| runner | `Runner` | `start()` / `stop()` | Start or stop the Rust Runner |
| runner | `Runner` | `runAgent(...)` | Run an Agent synchronously |
| runner | `Runner` | `runAgentStreaming(...)` | Run an Agent with streaming output |
| runner | `Runner` | `release(sessionId)` | Release session checkpoint and stream resources |
| runner | `Runner` | `runWorkflow*` / `runAgentGroup*` | Placeholders; calls currently fail |
| runner | `ResourceMgr` | `addAgent` / `getAgent` / `removeAgent` | Register, look up, or remove Agent factories |
| runner | `ResourceMgr` | `addTool` / `getTool` / `listTools` | Register and look up local Tools |
| runner | `ResourceMgr` | `addMcpServer` / `getMcpTool` / `refreshMcpServer` | Register MCP servers and sync tools |
| runner | `ResourceMgr` | `addSysOperation` / `getSysOperation` | Register and get SysOperation capabilities |
| runner | `A2aCapableRemoteAgent` | `stream` / remote factory | A2A remote Agent contract (streaming factories need L2) |
| models | `Model` | `Model(config, requestConfig)` | Create the model facade |
| models | `Model` | `invoke(...)` | Invoke the model synchronously |
| models | `Model` | `stream(...)` | Invoke the model with streaming |
| models | `Model` | `registerFactory(factory)` | Register a ModelClientFactory (incl. custom models) |
| models | `OpenAiCompatibleModelClient` | `invoke` / `stream` | Default OpenAI-compatible client from L0 |
| models | `DashScopeModelClient` | `invoke` / `stream` / `generateImage` | DashScope multimodal client on standard L1+ |
| models | `InferenceAffinityModelClient` | `invoke` / `stream` | Inference Affinity client on standard L1+ |
| tools | `Tool` | `invoke(...)` / `getToolInfo()` | Tool top-level contract (extension point) |
| tools | `LocalFunction` | `invoke(...)` | Local function tool |
| tools | `McpClient` / `McpClientFactory` | `create` / `listTools` / `callTool` | MCP tool access (device profile via duplex_local) |
| store | `RedisStore` / `JniRedisStore` | `get` / `set` / `delete` | In-process KV wrapper on all profiles; not network Redis |
| store | `JniCheckpointer` / `JniInMemoryCheckpointer` | `save` / `load` / `delete` | Session checkpoint surface; durable backends follow the profile |
| session | `AgentSessionApi` | `create` / `get` / `update` / `setStreamMode` | Top-level session API |
| session | `TaskScopedAgentSessionApi` | `create` / `get` / `update` | Duplex task-scoped session |
| context | `ContextEngine` | `process` / `registerProcessor` | Message window and processor pipeline |
| context | `ModelContext` | `getMessages` / `addMessage` | Per-call model context view |
| context | `ContextProcessor` | `process(...)` | Context processor extension point |
| context | `SessionHistoryLoader` | `load(...)` | Load history across sessions / cold start |
| skills | `Skill` / `SkillManager` | `register` / `get` / `list` | Java-local skills surface; not Core `skills` feature |
| memory | `LongTermMemory` | `search` / `add` / `manage` / `getHistory` | Long-term memory engine entry |
| memory | `LongTermMemory.Builder` | `embedding(...)` | Network embedding (requires store-net) |
| memory | `LongTermMemory.Builder` | `hostEmbedding(providerId)` | Host Embedding callback (preferred on device) |
| memory | `JniEmbeddingProvider` | `register(...)` | Register a host Embedding callback |
| memory | `ReActAgentMemoryRail` | `onBeforeInvoke` / `onAfterInvoke` | Attach long-term memory to the ReAct rail |
| react_agent | `ReActAgent` | `invoke` / `stream` | Single-agent ReAct entry |
| react_agent | `BaseAgent` | `invoke` / `getCard` | Agent base contract (abstract extension point) |
| react_agent | `AgentRail` | `onModelCall` / `onToolCall` | Model/tool call interception extension point |
| controller_agent | `ControllerAgent` | `invoke` | Controller-style scheduled Agent |
| controller_agent | `TaskExecutor` | `execute(...)` | Task executor base (extension point) |
| duplex_agent | `DuplexReActAgent` | `invoke` / `stream` | Local Duplex surface; full remote A2A only on L2 |
| duplex_agent | `DuplexAgentStream` | `subscribe` / `iterator` | Subscribe to duplex stream events |
| duplex_agent | `DuplexDelegationSession` | `delegate` / `settle` | Local/remote delegation session |
| duplex_agent | `AbstractTaskMatcher` | `match(...)` | Matcher fast-path extension point |
| duplex_agent | `DuplexAsyncDelegationHandoff` | `handoff` / `settle` | Remote delegation settle (needs L2 remote surface) |
| duplex_agent | `DuplexAgentTurnRuntime` | `attach` / `startTurn` / `cancelTurn` / `status` / `listTurns` / `sweep` | Single-agent duplex turn runtime: supersede turns and merge late tool results |
| duplex_agent | `DuplexVoiceRuntime` | `attach` / `setListener` / `start` / `pushAudio` / `onAsrSpeechStarted` / `onAsrFinal` / `onVoiceState` / `state` / `stop` / `close` | Send PCM16 and ASR results. Receive tool, reply, rejection and playback events per instance. |
| duplex_agent | [SessionEngine](../duplexagent/session_engine.md) / `SessionApi.Agent` / `SessionApi.Session` | `start` / `context` / `openSession` / `submit` / `cancel` / `release` / `stop` | Session startup, context, receipts and release |
| duplex_agent | `McpCallAdapter` / `McpCatalog` / `A2aCallAdapter` / `A2aIngressAdapter` / `A2aRpcHandler` / `RpcTransport` | `execute` / `probe` / `list` / `submit` / `parse` / `exchange` | MCP catalogs, delegation and transport |
| workflow | `ExpressionEngine` | `evaluate` | Evaluate conditions against host variables |
| workflow | `Workflow` / `JniWorkflow` | `run` / `stream` | Graph execution and component orchestration |
| multi_agent | `JniMultiAgent` / `JniAgentTeamRuntime` | `run` / `addAgent` | Local multi-agent on device profile and L2 |
| a2a_client | `JniA2aClient` | `send` / `cancel` / `getCard` | Basic A2A client on standard L1+ |
| a2a_client | `AgentCardResolver` | `resolve(...)` | Remote Agent Card resolution SPI |
| a2a_server | `OpenJiuwenA2aServer` | `create` / `postEndpointReady` / `shutdown` | Use the `Endpoint` overload. The seven-argument overload remains available for compatibility. |
| a2a_remote | `A2aCapableRemoteAgent` | `stream` / remote factory | Full remote Agent mount surface |
| plugin | `Plugin` loader types | `load` / `register` | Core plugin feature; L2/Full only |
| common (shared base) | `SysOperation` | `executeCmd` / `readFile` / `writeFile` | SysOperation surface retained on all profiles |
| common (shared base) | `Loggers` | `getLogger(...)` | Unified logging entry |
| common (shared base) | `BaseError` / `ErrorHelper` | `of(...)` / `throwIf` | Error conversion and throw helpers |

## 3. Data structures

| Module | Java class / data structure | Description |
| --- | --- | --- |
| runner | `Result` | Result wrapper for Runner / ResourceMgr |
| runner | `TagMatchStrategy` | Resource tag match strategy |
| models | `ModelClientConfig` | Model connection-level config |
| models | `ModelRequestConfig` | Request-level inference parameters |
| models | `BaseMessage` / `UserMessage` / `SystemMessage` | Message base and user/system messages |
| models | `AssistantMessage` / `AssistantMessageChunk` | Assistant message and stream chunks |
| models | `ToolCall` / `ToolMessage` | Tool call description and tool result message |
| models | `UsageMetadata` | Token usage metadata |
| tools | `ToolCard` / `ToolInfo` | Tool card and metadata |
| tools | `McpServerConfig` / `McpToolCard` | MCP server config and tool card |
| session | `StreamMode` / `OutputSchema` | Stream mode and output schema |
| context | `ContextEngine.ProcessorSpec` | Context processor spec |
| react_agent | `AgentCard` | Agent capability card |
| react_agent | `ReActAgentConfig` | ReAct Agent config |
| react_agent | `AgentCallbackContext` / `ModelCallInputs` / `ToolCallInputs` | Rail callback context and call inputs |
| memory | LongTermMemory builder / scope config | Long-term memory build and scope config |
| controller_agent | `Task` / `TaskStatus` | Task data and status enum |
| controller_agent | `DataFrame` / `ControllerOutput*` | Controller streaming output structures |
| controller_agent | `Event` / `EventType` | Controller event structures |
| duplex_agent | `DuplexControllerConfig` / `ReactRuntimeConfig` | Duplex controller and ReAct runtime config |
| duplex_agent | `DuplexVoiceRuntime.Config` / `DuplexVoiceRuntime.Listener` | Audio model configuration and asynchronous JSON event callback |
| duplex_agent | `SessionApi` / `Bindings` / `RequestReceipt` / `Handle` | Session ports and immutable values |
| duplex_agent | `McpToolDescriptor` / `McpPayload` / `McpResult` / `RpcCallbacks` / `McpHttpWire` / `A2aRpcRequest` | Remote routes, tool parameters, results and callbacks |
| duplex_agent | `AgentStreamEvent` / `AgentStreamEventType` | Duplex stream event body and type |
| duplex_agent | `MatchContext` / `MatchResult` | Matcher input and result |
| duplex_agent | `PendingRemoteView` / completion payloads | Remote/background delegation views and payloads |
| a2a_client | A2A AgentCard / Skill specs | A2A protocol card and skill specs |
| a2a_server | `A2aTaskStore` contracts | Multi-instance A2A task store |
| workflow | `WorkflowCard` / `WorkflowChunk` | Workflow card/chunk; device may keep schema without run APIs |
| common (shared base) | `StatusCode` | Status code enum |

### 3.1 Voice sessions

Register the agent, call `DuplexVoiceRuntime.attach(agent, sessionId, config)` and install a listener before `start()`. Supply a full endpoint, model and system prompt in `Config`. `pushAudio` accepts mono PCM16 at 16 kHz by default. Submit each utterance with `onAsrFinal`. Use a distinct ID for each pending utterance. The successor waits up to `mergeWindowMs` milliseconds (4000 by default) and summarizes results together. JNI retains `mergeExtendMs` for compatibility and ignores its value. An ASR `reject` discards the new recording without stopping an existing reply. `textFallbackOnAudioReject` enables a transcript retry only on audio rejection. `fcAnswerAfterTools` enables result summaries. Both options default to false. The host owns audio capture and playback. Handle `TOOL_CALL`, `TOOL_RESULT`, `REPLY`, `REJECT` and `ERROR` asynchronously. `stop()` cancels pending turns and clears audio. `close()` releases the listener and handle. See [Rust voice APIs](../../core/duplexagent/duplexagent.md).

## 4. Related links

- [OpenJiuwen Rust API (JNI) guide](<../../../../../zh/2.开发指南/API文档/OpenJiuwen Rust API (JNI) 文档.md>)
- [JNI compilation features](../../../../../architecture/rust编译特性与功能裁剪/en/JNI编译特性与功能裁剪.md)
- [memory (Java/JNI)](../memory.README.md)
- Sibling profiles: [L0](../L0/L0_api.md) · [cockipt_device](../cokpit_device/cokpit_device_api.md) · [L1](../L1/L1_api.md) · [L2](../L2/L2_api.md)
