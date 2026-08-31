# A2aCapableRemoteAgent 删 Java 路径走 Rust

## 背景 / 现状

用户发现 `StreamingRemoteAgent.java` 直接调 `A2ARemoteClient` 不走（组织层）Rust，要求删 Java 路径、走 Rust。

审计结论：**底层通信已是 Rust**（`A2ARemoteClient.invokeStreamingViaNative` → `JniA2aClient.pollEvent` → Rust `LfA2aClient`），但**外层编排在 Java**（`StreamingRemoteAgent.invokeStreaming` / `A2ARemoteClient` poll loop / event merge / `executeSingleToolCallWithA2a` onEvent 回调 / tool-column flush）。而 Rust 侧已有完整原生栈却从未在生产 A2A 工具执行中使用。

## Rust 侧已有完整原生栈（无需新建）

| 组件 | 路径 | 状态 |
|---|---|---|
| `LfA2aClient`（A2A 协议客户端 send_streaming/cancel_task） | `extension/a2a/client/a2a_remote_client.rs` | ✅ 完整 |
| `a2a_client_task_support::send_streaming`（生命周期+input_required 富化+tool-column 转发） | `extension/a2a/client/a2a_client_task_support.rs` | ✅ 完整 + 已带 `forward_to_tool_column` |
| `A2aRemoteClient`（`RemoteClient` impl） | `runner/remoteclient/mod.rs:395` | ✅ 完整 |
| `StreamingRemoteAgent`（`A2aCapableRemoteAgent` impl） | `runner/remoteclient/streaming_remote_agent.rs` | ✅ 完整 + 测试 |
| `remote_a2a_stream_bridge`（Rust 版 bridge） | `duplexagent/remote_a2a_stream_bridge.rs` | ✅ 完整 |
| `remote_a2a_progress_speak_bridge`（进度 speak 桥） | `duplexagent/delegation/remote_a2a_progress_speak_bridge.rs` | ✅ 完整 |

**漏点**：Rust `DuplexAbilityManager` 的 `Ability::Agent` 分支（`duplex_mcp_tool_adapter.rs:330`）走 `AbilityManager::execute_single_tool_call`（base）→ `JniCallbackTool.invoke` → 回调 Java `AbilityManager.executeToolCall` → Java `executeSingleToolCallWithA2a`。Rust 从未在生产路径使用 `A2aCapableRemoteAgent`。

## 关键澄清（2026-08-30 探索）

- `client_stream` = `a2a_client_task_support` 的 crate 别名（`extension/a2a/mod.rs:67`）。
- **JNI 的 `jni_a2a.rs` 底层驱动就是 Rust core 的 `client_stream::send_streaming`**（`jni_a2a.rs:336`），即 Java `A2ARemoteClient.poll` 的流式实现已经是这个 Rust 栈、已验证。所以「删 Java 路径」不是从零造流式驱动，而是把消费这个流的外层编排从 Java 搬到 Rust。
- **关键差异**：Java 用 pull 模式（`JniA2aClient.pollEvent` 循环）驱动同一个流；Rust 直接 `async for` 消费即可，无需轮询。

## 目标架构（改后）

```
Rust ReactLoop → invoke_tools → DuplexAbilityManager.execute_one_tool_call
  → rail body → dispatch_with_kwargs → mcp_tool_adapter.execute_single_tool_call
    → Ability::Agent(card) 分支 → ⭐ 新增: Rust A2A 流式执行
        → 从 card 构造 LfA2aClient → client_stream::send_streaming
        → async for 逐帧:
            → remote_a2a_stream_bridge::forward_host_event（tool column，send_streaming 已内置）
            → remote_a2a_progress_speak_bridge::forward（progress speak）
        → 终帧 merge → format_tool_result_content → ToolMessage
```

## 变更清单

### A. Rust core —— DuplexAbilityManager 增加 remote-agent A2A 执行（核心）

**文件**：`duplexagent/duplex_ability_manager.rs` + `duplexagent/ability/duplex_mcp_tool_adapter.rs`

1. `duplex_mcp_tool_adapter::execute_single_tool_call` 的 `Ability::Agent(card)` 分支：
   - **先试 A2A**：从 card 解析出 streaming A2A remote client（复用 `RemoteClientFactory` / `LfA2aClient`）
   - 若可 A2A：走新增的 Rust A2A 执行路径
   - 否则：回退现有 `AbilityManager::execute_single_tool_call`（local agent）

2. 新增 `duplexagent/ability/remote_a2a_tool_executor.rs`（扩展现有文件）一个 `execute_remote_a2a_streaming(...)`：
   - 解析 `AgentCard` → `A2aClientConfig`（endpoint/card/auth）
   - `A2aClientTaskSupport::send_streaming` 驱动流（自带 tool-column 转发 + input_required 富化）
   - 每帧：`remote_a2a_stream_bridge::forward_host_event`（tool column）+ `remote_a2a_progress_speak_bridge::forward`（progress speak，若帧带 progress metadata）
   - 收尾：merge 终帧 → `format_tool_result_content` → `ToolMessage`

3. `remote_a2a_tool_executor.rs` 现有 `apply_remote_agent_arg_defaults` 已就位（subtask→query / conversation_id / deviceId），A2A 执行前调用（对齐 Java `executeSingleToolCallWithA2a` 的 args 处理）。

**关键依赖**：`A2aClientTaskSupport::send_streaming` 已带 `forward_to_tool_column`（静态），但 **progress speak 未接**（JNI 桥曾做 partial）。需在 Rust 侧 `forward_to_tool_column` 或 A2A 执行路径里补 `remote_a2a_progress_speak_bridge::forward` 调用。

### B. Rust core —— 清理不再使用的 bridge

- `remote_a2a_stream_bridge` 已 Rust 化，Java 版已删（注释说 "Java bridge deleted"），无需动。

### C. JNI Java 薄壳 —— 删除 A2A 编排（或被 Rust 取代）

删除/停用以下 Java A2A 执行路径代码：
1. `extensions/a2a/client/A2ARemoteClient.java` 的 `invokeStreamingViaNative` 编排（若 Rust 已接管可删主体；保留 `cancelTask` 等 if 仍被 Rust 经 `JniA2aRemoteClient` 调用）
2. `core/runner/drunner/remoteclient/StreamingRemoteAgent.java` 的 `invoke`/`invokeStreaming` 直接调 `a2aClient` 分支（JNI 薄壳）
3. `core/duplexagent/DuplexAbilityManager.java` 的 `executeSingleToolCallWithA2a` A2A 分支（`remoteAgent.invokeStreaming` + onEvent）

**注意**：`A2aCapableRemoteAgent` 接口（Java 薄壳镜像）仍被 demo 注册、被 `AbilityManager`（薄壳）类型引用，**接口保留**；只删 `StreamingRemoteAgent` 的编排体。

### D. JNI Rust 桥 —— 接通 native_invoke_streaming（如仍走 JniA2aRemoteClient 路径）

- `jni_streaming_remote_agent.rs` 现有 `native_invoke_streaming` 是 Rust `StreamingRemoteAgent` 的桥但**未注册**。若 Java 薄壳类保留服务 demo 注册场景，需注册它 + 让 Java `StreamingRemoteAgent.invokeStreaming` 调它。
- 但这与 A 冲突（A 是完全走 Rust，不经过 JniA2aRemoteClient）。**决策点**：如果 A 完成，Java `StreamingRemoteAgent` 薄壳可整体删除，demo 注册的 A2A 能力改为 Rust 侧注册。需要用户确认 demo 端如何注册。

## 关键决策点（需用户确认）

1. **remote agent 的 URL 发现（决定改动边界）**：
   - Java demo 用 `AgentCardResolver`（`RemoteAgentRegistry` / `ClusterMockNaviAgentCardResolver`）把 agentId → baseUrl。
   - Rust 侧 `A2aRemoteClient` 从 `AgentCard.url` 构造；demo 的动态 resolver 是 Java 组件。
   - **选项**：① Rust 从 `AgentCard`（已含 endpoint/url）现场构造，resolver 发现逻辑暂留在 Java，只把「执行」从 Java 挪到 Rust（改动小，URL 由 card 携带）；② 完全 Rust 化 resolver（大工程，需跨 JNI 造 resolver 桥）。
   - **建议①**（card 已携带 url 或 kwargs）。

2. **Java `StreamingRemoteAgent` / `A2ARemoteClient` / `executeSingleToolCallWithA2a` 的去留**：
   - 核心编排删掉（invoke/invokeStreaming 的 poll/merge/onEvent），换 Rust `execute_remote_a2a_streaming`。
   - `A2aCapableRemoteAgent` 接口保留（demo 仍引用）。
   - demo 的 `RemoteAgentRegistry` 注册面（addTool/addAgent）若仍需 Java 侧存在则保留兼容。

3. **progress speak 接线位置**：Rust `execute_remote_a2a_streaming` 逐帧调
   `remote_a2a_progress_speak_bridge::forward`（Java onEvent 的 `forwardRemoteProgress` 等价物已在 Rust core）。

4. **`executeSingleToolCallWithA2a` 的 onEvent** → Rust 侧 `client_stream::send_streaming` 已内置
   `forward_to_tool_column`；progress speak（`RemoteA2aProgressSpeakBridge`）需在 Rust 执行路径补接
   （桥已就绪，只差调用点）。

## 风险

- **行为对齐**：Java onEvent 每个事件转发 tool column + progress speak；Rust 侧必须逐帧等价（`forward_host_event` + `forward`），不能只在末尾 flush。
- **时序**：不用收集式 `StreamingRemoteAgent.invoke_streaming`；用真流式 `client_stream::send_streaming`（与 JNI 底层同驱动，已验证）。
- **JNI 移除连锁**：删 Java A2A 编排可能影响 JniA2aClient（若其 lifecycle 仍被 Java 路径用）；需评估 `jni_a2a.rs` 是否保留（它仍是 `JniA2aClient` native 方法，独立于 A2A 工具执行路径）。
- **不能破坏 navi 双跑**（T05/A2A-SMK）。

## 测试

- Rust：`remote_a2a_tool_executor` 单测（streaming 执行 + 终帧 merge + tool-column 转发 mock + progress speak 调用 mock）
- 全量 `cargo test -p openjiuwen-core -- --test-threads=1`
- JNI：`cargo build -p openjiuwen-jni` + Java 侧编译