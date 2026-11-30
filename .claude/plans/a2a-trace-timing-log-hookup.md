# 收 rustTODO：给 rust A2A 热路径接入 A2aJsonTraceLog `log_*` + A2aTimingLog `Span`

## 背景

`review-extension-a2a-async.html` 报告里两个文件行仍挂 **rustTODO** 状态（对应「Rust · 已关闭」下尚无「机制等价」注记的两张卡）：

1. **A2aJsonTraceLog**（`extensions/a2a/common/A2aJsonTraceLog.java` → rust `extension/a2a/common/a2a_json_trace_log.rs`）
   - 模块已镜像（`[A2A-MSG]` / `[A2A-JSON]` 前缀、截断上限、assembled/wire API），**调用点未接入 client/server 链路**。
   - 卡片「下一步」：在 `json_rpc_dispatch` / `a2a_remote_client` 热路径挂 `log_*`。
2. **A2aTimingLog**（`extensions/a2a/common/A2aTimingLog.java` → rust `extension/a2a/common/a2a_timing_log.rs`）
   - 模块已镜像（`[A2A-TIMING]`、client/server Span、mark/complete、extra、messageCorrelation），**未接入 rust 执行流**。
   - 卡片「下一步」：在 dispatch / remote client invoke 夹 `Span.mark/complete`。

第三张挂 rustTODO badge 的 **DuplexHostAgent** 已在 51973fc 以注释记录 deprecated getter 处理（复评 partial 非阻断），本计划不动它。

**验证铺垫**：rust `[A2A-` 标签已在 JNI JUL 白名单（`jni_jul_log.rs:61` → `openjiuwen.common`），打点接入后日志可正确流向 demo `run*.log` / HTML A2A tab。

## 金标（Java）打点位置

### Client 侧 — `A2ARemoteClient.invokeStreaming`（BBP gold）
- `timing.mark("invoke_start", messageCorrelation(...))`
- `timing.mark("client_connected", outboundIds)`（sdkClient build 后）
- `timing.mark("message_sent", outboundIds)` + `logAssembledSaToDaOutbound(agentName, taskId, ctxId, msgId, message)`
- 每事件 `handleSdkEvent`：非终态、非 input_required 时 `maybeLogSaReceivedDelta` → `logAssembledDaToSaDelta(agentName, taskId, transformed)`；首事件 `timing.mark("first_event", eventFields)`；终态 `timing.mark("terminal_event", ...)`
- 循环后 `logMergeInput(agentName, taskId, eventsForMerge)` → merge → `logAssembledDaToSa(agentName, mergedTaskId, merged)`
- `timing.complete("invoke_complete", eventCountFields(...))`

### Server 侧 — 两个面
- `JsonRpcTransportWrapper.handleRequest`（传输层）：
  - `logServerRequest(body)`；parse 后 `request_received` timing phase
  - 流式：每事件 `logServerResponse(true, eventIndex, resp)` + `stream_first_event` / `stream_complete` phase
  - 非流式：`logServerResponse(false, 0, resp)` + `request_complete` phase
  - 错误：`logServerError(errResp)`
- `OpenJiuwenA2aAgentExecutor`（executor 层）：`logAssembledSaToDa(taskId, ctxId, wireMsg, inputs)` + `timing.mark("executor_start" / "handler_invoke_start" / "handler_stream_start" / "handler_first_chunk" / "handler_stream_complete" ...)`

## rust 侧对应热路径（接入点）

| Java | rust 接入点 | 打点内容 |
|---|---|---|
| `A2ARemoteClient.invoke` / `stream`（`impl RemoteClient`） | `runner/remoteclient/mod.rs` `A2aRemoteClient::invoke` `::stream` | client timing Span + `log_assembled_sa_to_da_outbound` + delta + `log_merge_input` + `log_assembled_da_to_sa` |
| `JsonRpcTransportWrapper` | `extension/a2a/server/json_rpc_dispatch.rs` `handle_jsonrpc_request`（JNI server 主路径） | `log_server_request` / `log_server_response` / `log_server_error` + server timing phase |
| `OpenJiuwenA2aAgentExecutor` | `extension/a2a/server/a2a_agent_executor.rs` `RustA2aExecutor::execute` | `log_assembled_sa_to_da` + server timing `handler_*` |

`LfA2aClient`（`a2a_remote_client.rs`）是 wire 封装，Java 无直接对应，**不加打点**（避免与 `A2aRemoteClient` 重复）。

## 实施步骤

### 1. Client 侧接入（`runner/remoteclient/mod.rs`）
- `A2aRemoteClient::invoke`：
  - resolve `agent_name`（config.id / url 末段，对齐 Java `resolveAgentName`）
  - 调 `client_stream::send_streaming` 前 `log_assembled_sa_to_da_outbound`（需 outbound taskId/ctxId/messageId；从 request 取 or 留空串——Java outbound 在 buildOutboundMessage 后，rust request 已含 message_id/task_id/context_id 平铺字段）
  - 建 `a2a_timing_log::client_span(agent_name)`，`mark("invoke_start")`，stream 返回后 `mark("message_sent")`，collect 完成后 `complete("invoke_complete")`
  - 每事件若非 input_required/terminal 且 host 变换后有非空 output → `log_assembled_da_to_sa_delta`
  - collect 后 `log_merge_input(agent_name, task_id, &raw_events)`
  - merge 后 `log_assembled_da_to_sa(agent_name, merged_task_id, &merged)`
- `A2aRemoteClient::stream`：同 invoke 做法（Java `stream()` 也是同一 invokeStreaming 复用打点）。

> 注：client 打点的 merge 入口即 invoke 末尾 merge + stream 调用方在 `StreamingRemoteAgent` 里自己 merge。两个消费路径各自 merge。`stream` 返回 frames 后由 `StreamingRemoteAgent.invoke_streaming` merge——故 `log_assembled_da_to_sa`/`log_merge_input` 只在 `stream` 的收集端打（在 frames 收集点），`invoke` 打自己的 merge。保持一致画面即可，不追求"恰好一次"（对标 Java 单方法 vs rust 分两层 consumer 的映射差异，属合理适配）。

### 2. Server 传输层接入（`extension/a2a/server/json_rpc_dispatch.rs`）
- `handle_jsonrpc_request` 入口：`log_server_request(body)`。
- 解析后：`a2a_timing_log::log_server_phase(task_id-candidate, "request_received", 0, None, extra{method, streaming})`。
- unary 成功路径：`log_server_response(false, 0, &value)` + `log_server_phase(..., "request_complete", elapsed, elapsed, extra)`。
- streaming：每 event 经 `protojson_stream` 流 map 处（`.map(move |item| ...)`）`log_server_response(true, idx, &v)`；首事件/结束时 `log_server_phase("stream_first_event"/"stream_complete", ...)`（在 `handle_streaming_request` 返回的 stream 上包一层 index 计数，参考 Java Flux.index() + eventCounter）。需把 `requestStartNanos`/`id`/`extras` 闭包捕获进 stream map。
- error：`error_value` 产出的 `log_server_error`（在 `handle_unary_request` 的 error 分支 + streaming error 分支）。

### 3. Server executor 接入（`extension/a2a/server/a2a_agent_executor.rs`）
- `RustA2aExecutor::execute`：
  - `a2a_timing_log::server_span(task_id)`，`mark("executor_start", messageCorrelation(task_id, ctx_id, msg_id))`
  - `log_assembled_sa_to_da(task_id, ctx_id, wire message, inputs)`（`message_to_agent_inputs` 已有 wire→Map 集合；再补 message 的 wire map）
  - `drive_agent` 流内部：`handler_stream_start` → 首 chunk `handler_first_chunk` → 终态 `handler_stream_complete` / 非结算 `handler_stream_non_settling`（参照 Java processStreaming 的 mark 点，落在 `drive_agent`/`drive_duplex_react_agent` 里 chunk 循环处）

### 4. 验证
- `cargo build -p openjiuwen-core` + `cargo clippy -p openjiuwen-core`
- 单测 `cargo test -p openjiuwen-core --test-threads=1`（core 既有并行 flaky 静态态：`--test-threads=1`；内存教训）
- 模块自带测试已覆盖 truncate/delta/span；新增少量断言保证模块接入后编译引用正确（不加新逻辑测试，接入点是日志，靠编译+现有运行）

## 风险与边界

- 不打点 `LfA2aClient`（wire 封装）/ `lf_axum_server`（SDK jsonrpc_router 内部，动 SDK 成本高；demo 主路径是 JNI 薄壳 + `json_rpc_dispatch`）。
- `A2aEventStream` 是 `BoxStream<'static, Result<A2aEvent, BaseError>>`——delta 打点只能在 consumer 侧（invoke/stream 收集循环里），包一层 stream 也要持有计数状态（可用 async_stream 生成器）。
- 打点为 `log::info!`/`warn!` 纯旁路，无返回值、不改行为；失败路径不额外吞错误。