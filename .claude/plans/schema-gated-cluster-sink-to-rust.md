# 计划：schema 非对外 gated 簇中间层下沉（激进下沉）

## 背景

用户要求：`core/duplexagent/schema` 下很多非对外接口有 JNI java 文件，希望激进下沉——JVM 不保留逻辑中间层，能走 rust core 的走 rust。

## 调查结论（已核实）

### jni schema 目录 24 个文件分成三类

**A. 对外（必须留，不动）**
- 5 个数据41：`BackgroundDelegationCompletionPayload` / `BackgroundCompletionQueryFormatter` / `InFlightSyntheticTaFormatter` / `PendingRemoteView` / `SyntheticTaContent`
- 2 个刚补对外76：`GatedToolBargeCancelSupport` / `RemoteDelegationProgressQueryFormatter`

**B. JVM 活性主类引用的跨语言类型面（本次不能删，主类未沉）**
被 ReactLoop / JniDuplexReActAgent / DuplexAsyncDelegationHandoff / A2ARemoteClient / TaskScopedModelFilterRail / DuplexAbilityManager / ReactRuntimeConfig 等活引用：
- `ReactRoundContext`(JniDuplexReActAgent/DuplexRoundContext/ReactLoop)
- `RemoteDelegationProgressPayload`(ReactLoop/JniDuplexReActAgent 等 6 处)
- `DeferredA2aHandoffSettle`(A2ARemoteClient/DuplexAsyncDelegationHandoff)
- `AsyncDelegationBridge`/`AsyncDelegationBridgeRegistry`(DuplexAsyncDelegationHandoff)
- `MessageStamper`/`MessageMetadataKeys`(TaskScopedModelFilterRail)
- `InFlightDelegationKeys`(8 处活跃)、`PendingRemoteDelegationKeys`(DuplexDelegationSession)
- `BackgroundCompletionQueryFormatterSource`(ReactRuntimeConfig)
- `GatedToolCallKeys`(DuplexGatedToolKeys)、`MessageStamper`
- `RemoteDelegationProgressQueryFormatter`(已对外76)
- `AsyncDelegationBridge(Registry)`(DuplexAsyncDelegationHandoff)

> 这 10+ 个被 JVM 主类直接 import，删他们 = 必须同时改主类走 rust。这些主类(routing/react/async)大多是本期还没下沉的大件，剥开这里收益低、范围炸。

**C. gated 簇中间 DTO（本次真正可下沉的 7 个）**
schema 目录外**零使用者**，纯簇内共享 DTO，rust `gated.rs` 有完整实现：

| jni 文件 | schema 外使用者 | rust 对应 |
|---|---|---|
| `GatedToolCall.java` | 0 | `gated.rs::GatedToolCall` |
| `GatedToolCallStatus.java` | 0 | `gated.rs::GatedToolCallStatus` |
| `GatedCancelSide.java` | 0 | `gated_tool_barge_cancel.rs`(Side 语义) |
| `BargeGatedCancelHook.java` | 0 | `gated_tool_barge_cancel.rs::GatedBargeCancelHandler` |
| `GatedToolCancelTaFormatter.java` | 0 | `gated_tool_barge_cancel.rs::CancelTaFormatter` |
| `GatedToolCallKeys.java` | `DuplexGatedToolKeys.java`(仅1处) | `gated.rs::GatedToolCallKeys` |
| `GatedToolCallRegistry.java` | `JniGatedBargeCancel`(javadoc 注释) | `gated.rs::GatedToolCallRegistry` |

**demo 编程面仅一个**：`GatedToolBargeCancelSupport.Handler`(SPI 扩展点，`DemoGatedBargeCancelHandler implements` 之，经 ReactRuntimeConfig 注册)。

**关键判断**：真正激活"非对外无 JNI"原则的部位 = gated 簇 C 组。它们的实现 rust 全有，JVM 侧只是 `GatedToolBargeCancelSupport` 内部使用的 DTO/枚举/记录。下沉它们 = 让 `GatedToolBargeCancelSupport`(保留的 SPI)不再依赖这些中间 DTO，直接走 `JniGatedBargeCancel.*` native 收口到 rust。

## 方案（激进下沉 gated 簇 C 组）

### 改造目标
删除 jni 侧 gated 簇 7 个非对外 DTO，`GatedToolBargeCancelSupport` 成为 gated 簇唯一 JVM 出口（SPI + 数据桥），内部不再持有簇 DTO 类型。

### 具体步骤（依赖序）

**第 1 步：`GatedToolBargeCancelSupport` 内部解耦**
- `Side` enum 改为本地自足（不再 `fromLegacy/toLegacy` 依赖 `GatedCancelSide` —— 删除 `GatedCancelSide` import 与两个方法）
- `CancelTaFormatter` DEFAULT 实现从 `JniGatedBargeCancel.nativeGatedDefaultCancelText(...)` 直接产出 `"t|a"` 解析（不再经 `GatedToolCancelTaFormatter`）
- `handlerFromLegacy(BargeGatedCancelHook, GatedToolCancelTaFormatter)` —— 删除（legacy 兼容包装，jni 无调用方），或改为只接 `Handler`
- `closeCallWithCancelMock` 里 `GatedToolCallRegistry.completeBySessionId(sessionId, callId)` 改为直接 `JniGatedBargeCancel.nativeGatedComplete(sessionId, callId)`

**第 2 步：`closeAllResumableCalls` 不再依赖 `GatedToolCall` / `GatedToolCallRegistry`**
- 现实现：`GatedToolCallRegistry.listResumableBySessionId(sessionId)` 回 `List<GatedToolCall>`
- 改为：`JniGatedBargeCancel.nativeGatedListResumable(sessionId)` 返回 JSON → 本地轻量 record 解析(`callId/toolName/hostTaskId/originalUserQuery`)
- 删除 `GatedToolCall` / `GatedToolCallRegistry` 引用

**第 3 步：删除 7 个文件**
- 删 `GatedToolCall.java` / `GatedToolCallStatus.java` / `GatedToolCallRegistry.java` / `GatedToolCallKeys.java` / `GatedCancelSide.java` / `BargeGatedCancelHook.java` / `GatedToolCancelTaFormatter.java`
- 同步处理 `DuplexGatedToolKeys.java`(唯一引用 GatedToolCallKeys)：其常量/逻辑已由 rust `gated.rs::GatedToolCallKeys` 承接，JVM 版改为 `public final class DuplexGatedToolKeys { private DuplexGatedToolKeys(){} }` 空壳或删除（若 jni 无其他引用）

**第 4 步：清理 javadoc / 注释引用**
- `GatedToolBargeCancelSupport` javadoc 提到 `Side`/`CancelTaFormatter`/`Handler`/`ExplicitCancelCall`（嵌套，保留）；去掉对已删顶层类型的引用
- 同步扫 `duplexagent/**` 有无其他残留引用（grep GatedToolCall/GatedCancelSide/BargeGatedCancelHook/GatedToolCancelTaFormatter/GatedToolCallKeys/GatedToolCallStatus）

**第 5 步：编译验证**
- `mvn clean compile` + `mvn test-compile`
- `cargo build`（rust 未动应过）
- demo 侧 `DemoGatedBargeCancelHandler` 仍 `implements GatedToolBargeCancelSupport.Handler` —— Handler API 不变，应编译通过

**第 6 步：回归（用户跑 demo）**
- 陆家嘴打断链里 gated 驳回路径：新 user turn → `routing_event_handler.cancel_stale_gated_sticky_if_needed` → rust GatedBargeCancelHandler → Java `DemoGatedBargeCancelHandler.onNewUserTurn` → `closeCallWithCancelMock`(改后走 native) → SA/DA buffer 写取消 T*A*
- 验证 gated park/approve/complete 仍正常

## 不做 / 延后

- **B 组 10+ 个被 JVM 主类引用的类型面不动**（ReactRoundContext/DeferredA2aHandoffSettle/AsyncDelegationBridge/MessageStamper/InFlightDelegationKeys 等）——它们被 ReactLoop/JniDuplexReActAgent/DuplexAsyncDelegationHandoff/A2ARemoteClient 等大主类 import，主类未沉之前删它们会断编译。属另一批大下沉。
- **rust core 的 `gated.rs` / `gated_tool_barge_cancel.rs` 不动**（已活跃）。
- **`GatedToolBargeCancelSupport`(SPI)+ `SyntheticTaContent`(数据41)不动**。
- **BBP gold 的 schema 目录不动**（金标独立编译单元）。

## 风险与缓解

- **风险**：`closeAllResumableCalls` 从 `nativeGatedListResumable` 改成解析 JSON，若 rust native 返回形状不一致会错 — 缓解：native 签名 `(String sessionId) → String JSON array of gated map`，与 `GatedToolCallRegistry.listResumableBySessionId` 的序列化键对齐（`call_id`/`tool_name`/`host_task_id`/`original_user_query`），改动后核对。
- **风险**：`handlerFromLegacy` 删除若 demo/测试用 — 已核实 jni + demo 零调用，删除安全。
- **风险**：`ExplicitCancelCall` record 与 `closeExplicitCalls` 保留（demo 未用但为兼容保留）——不删，仅解耦。

## 已验证前提

- gated 簇 C 组 7 个 jni 文件 schema 目录外零使用者（grep 证实）
- `GatedToolBargeCancelSupport` 是 demo 唯一编程面（SPI Handler）
- rust `gated.rs` 完整实现 → 下沉后 JVM 全走 `JniGatedBargeCancel.*` native
- jni 全仓 grep 确认 `GatedCancelSide`/`BargeGatedCancelHook`/`GatedToolCancelTaFormatter`/`GatedToolCallStatus`/`GatedToolCall` 在 schema 外 0 使用