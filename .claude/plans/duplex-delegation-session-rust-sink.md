# 计划：sink DuplexDelegationSession 门脸到 rust core

## 背景

Java 金标 `openjiuwen_extension/.../core/duplexagent/DuplexDelegationSession.java`（246 行）是一个**纯静态门脸类**（final class，私有构造），零自有状态，四簇转发到底层 store/registry + 两个组合 helper。rust core **无同名模块**（`mod.rs` 无 `duplex_delegation_session`）。报告卡片 `file-core-duplexagent-DuplexDelegationSession` 状态 rustTODO。

```
demo / SystemAgent / McpInputRespRail
        │
        ▼
DuplexDelegationSession          <- 本任务：rust core 补同名门脸
        ├── PendingRemoteDelegationStore (+ View)
        ├── GatedToolCallRegistry
        ├── InFlightDelegationRegistry
        └── BackgroundDelegationEventPublisher / Handoff
        └── Runner → DuplexHostAgent → McpAsyncTaskResultSink
```

**关键事实（探索确认）**：
- rust core 底层部件**全部已存在**：`pending_remote_delegation(_store)`、`in_flight_delegation_registry`、`schema/gated.rs`（GatedToolCallRegistry）、`background_delegation_event_publisher`、`schema/background_completion.rs`（BackgroundDelegationHandoff::force_finish_result）、`schema/pending_remote_view.rs`（PendingRemoteView）。
- rust core 已有 `agent_registry::get_duplex_react_agent(agent_id) -> Option<Arc<DuplexReActAgent>>`（JNI 注册活实例）——这正是 Java `Runner.resourceMgr().getAgent(id)` 的 core 等价物，`resolve_mcp_async_result_sink` 可完整下沉。且 `DuplexReActAgent::get_mcp_async_task_result_sink()` 已 override。**无需 JNI 新增桥**。
- `is_live_dispatch`（public）已提供 Java 包私有 `isLiveDispatch` 语义；`is_remote_agent_tool` 已对齐 Java `isRemoteAgentTool`。
- JNI 薄壳 `openjiuwen-jni/java/.../DuplexDelegationSession.java` 是**纯 Java 逐字副本**（无 native），仍在 Java 侧直接用底层 store——本次只新增 rust core 门脸，**不动薄壳**（薄壳存疑点单独记）。

## 方案

在 `crates/openjiuwen-core/src/duplexagent/` 下**新建 `duplex_delegation_session.rs`**，镜像 Java 门脸全部 17 个静态方法（4 簇 + 2 组合 helper + 常量），转发到既有部件。不做移植外，只在必要处做语言适配（`Arc<TaskScopedAgentSessionApi>` vs `&AgentSessionApi`、`Option` vs null）。

### 1. 四簇转发（全部转发，无新逻辑）

| Java | Rust | 底层 |
|---|---|---|
| `REMOTE_BASE_URL` 常量 | `pub const REMOTE_BASE_URL` | `PendingRemoteDelegationKeys::REMOTE_BASE_URL` |
| `pending(Session)` | `pending(session: &AgentSessionApi) -> Option<PendingRemoteView>` | `PendingRemoteDelegationStore::get` + `PendingRemoteView` |
| `hasPending(Session,String)` | `has_pending(session, agent_id) -> bool` | `PendingRemoteDelegationStore::has_pending_for_agent` |
| `upsertPending(...)` | `upsert_pending(session, remote_agent_id, child_conversation_id, a2a_task_id, mcp_task_id, pending_prompt, remote_base_url, async_mcp_in_flight)` | `PendingRemoteDelegation` builder + `save`（blank guard 同 Java） |
| `clearPending(Session)` | `clear_pending(session)` | `PendingRemoteDelegationStore::clear` |
| `childConversationId` | `child_conversation_id(host_session_id, agent_id) -> String` | `PendingRemoteDelegation::build_child_conversation_id` |
| `isDelegateSessionId` | `is_delegate_session_id(session_id) -> bool` | `contains(DELEGATE_SESSION_INFIX)` |
| `parkGatedTool` | `park_gated_tool(session, call_id, tool_name, arguments_json, host_task_id, original_user_query)` | `GatedToolCallRegistry::default_registry().park(session_id, GatedToolCall {...})`（arguments default `"{}"`、query default `""`，align Java builder） |
| `hostTaskRefFromMetadata` | `host_task_ref_from_metadata(assistant_metadata: Option<&Map<String,Value>>) -> Option<String>` | `MessageMetadataKeys::TASK_REF_KEY` 读取（blank→None） |
| `hasLiveOpen(Session,String)` | `has_live_open(session, agent_id) -> bool` | `!InFlightDelegationRegistry::list_live_open_for_agent(...).is_empty()` |
| `registerLiveOpenForTests` | `register_live_open_for_tests(session, call_id, tool_name, user_query, host_task_id, ua_turn_seq)` | `InFlightDelegationRegistry::register` |
| `clearLiveOpenForTests(String)` | `clear_live_open_for_tests(session_id)` | `InFlightDelegationRegistry::clear_live_session` |
| `publishBackgroundCompletion` | `publish_background_completion(agent: Option<&dyn DuplexHostAgent>, session: &Arc<TaskScopedAgentSessionApi>, payload: Option<&BackgroundDelegationCompletionPayload>)` | `BackgroundDelegationEventPublisher::publish` |
| `handoffForceFinishResult()` | `handoff_force_finish_result() -> Map<String,Value>` | `BackgroundDelegationHandoff::force_finish_result()` |

### 2. 组合 helper（有真实逻辑，抽到门脸）

**`otherLiveRemoteAgentIds(Session, excludeAgentId)`** — 完全照搬 Java（581 行为）：
```rust
pub fn other_live_remote_agent_ids(
    session: &AgentSessionApi,
    exclude_agent_id: Option<&str>,
) -> Vec<String>
```
- 遍历 `InFlightDelegationRegistry::list_open(session)`
- 过滤：`InFlightDelegation::is_usable_host_task_id`（host_task_id non-blank；注意是 Java `isUsableHostTaskId` 语义 = **非空即可**，非 is_live_dispatch）→ `is_remote_agent_tool(tool_name)` → exclude case-insensitive → 去重（case-insensitive）
- **注意**：Java gold 此方法过滤 `hostTaskId == null || isBlank`（不查 placeholder），JNI 薄壳多加了 `"in-flight-placeholder".equals(hostTaskId)` 分支——**以 gold 为准，Rust 不加**（见"行为对齐"）。

**`resolveMcpAsyncResultSink(hostAgentId)`** — 完整下沉到 core（无 JNI 新桥）：
```rust
pub fn resolve_mcp_async_result_sink(
    host_agent_id: &str,
) -> Option<Arc<dyn McpAsyncTaskResultSink>>
```
- blank → None
- `agent_registry::get_duplex_react_agent(host_agent_id)` → `agent.get_mcp_async_task_result_sink()`
- (Java 的 `system-agent` 特判 + `Runner.resourceMgr().getAgent` 在 core 归一到同一 registry lookup——`get_duplex_react_agent` 对 system-agent 同样命中。若 demo 注册名非 exact match 则 None，行为同 Java best-effort)

### 3. mod.rs 注册

`duplexagent/mod.rs` 加 `pub mod duplex_delegation_session;` + `pub use duplex_delegation_session::DuplexDelegationSession;`（对照 `DuplexGatedToolKeys` 模式）。

## 行为对齐 / 语言适配说明

- Java `pending` 返回 record（null 字段）；rust `PendingRemoteView` 字段已是 `Option`，`to_view` 逻辑即 `PendingRemoteDelegation::to_view` 的复制——两个 PendingRemoteView 类型都在 `schema/pending_remote_view.rs`，由门脸从 delegation 组装。
- Java `upsertPending` 的 `remoteAgentId.isBlank()` guard 保留。
- Java `hostTaskRefFromMetadata(Map)` null 安全：rust 用 `Option<&Map>` + `TASK_REF_KEY.get()` + blank→None。
- `registerLiveOpenForTests` / `clearLiveOpenForTests` 是测试夹具 helper，照搬（Java 标注 test-only）。
- `publishBackgroundCompletion` 的 `agent` 参数在 Java 是 `Object` + instanceof；rust 用 `Option<&dyn DuplexHostAgent>`（调用方已 downcast），与现有 `BackgroundDelegationEventPublisher::publish` 签名一致。

## 测试

在 `duplex_delegation_session.rs` 底部加 `#[cfg(test)]`：
1. `pending` / `has_pending` / `upsert_pending` / `clear_pending` 往返（fresh `AgentSessionApi::with_id`）
2. `park_gated_tool` → registry 反射确认 WAITING + 默认 arguments/query；`host_task_ref_from_metadata` blank→None、有值→读取
3. `has_live_open` / `other_live_remote_agent_ids`：注册多行（含 placeholder host、非 `-agent` tool、exclude、大小写去重）
4. `handoff_force_finish_result` 单 key 对
5. `resolve_mcp_async_result_sink`：无注册 agent → None；（如已有注册则验证 populates，不强依赖）
6. `publish_background_completion`：payload None → no-op（不 panic）

`cargo test -p openjiuwen-core --test-threads=1`（沿用既有并行 flaky 约束）。

## 不做 / 延后

- **JNI 薄壳 DuplexDelegationSession.java 不改**——它仍是 Java 侧用到 rust 之前的纯转发；若需要它走 rust 门脸另开（"薄壳存疑点"：`endsWith("-agent")` vs 金标 `isRemoteAgentTool`、`system-agent` 特判、`in-flight-placeholder` 分支——均非本任务范围）。 → **已确认：此文件不可删**（demo 10 个模块 import 依赖，见「JNI 薄壳」章节）。后续若要动它，只做「消偏差」，不做删除。

---

## 后续项：JNI 薄壳「消偏差」逐条（approved，进 backlog）

用户确认：JNI 薄壳 `openjiuwen-jni/java/.../DuplexDelegationSession.java` **不能删**（demo 10 个模块 import 依赖，是运行时类），但需消掉与 gold / rust facade 的行为偏差。逐条如下，每条行为等价（不改变真实运行期语义，因为哨兵值在 JNI 树无写入方）：

**性质判断（已核实）**：
- `in-flight-placeholder` 哨兵在 JNI 树 **无任何写入方**（4 处均为 guard 读取方）。真实 placeholder 行在 `InFlightPlaceholderService` 里 hostTaskId 被置 null/blank，`isUsableHostTaskId`（非空）已天然排除。gold 同样只按 `isUsableHostTaskId` 过滤，无哨兵特判。
- demo `SaCrossDaToolGateRail` 真实调用 `hasLiveOpen` + `otherLiveRemoteAgentIds`——这两个方法有实际消费者，削哨兵守卫是行为等价，不影响 demo。

| # | 位置 | 现状 | 目标（对齐 gold + rust facade） |
|---|---|---|---|
| 1 | `otherLiveRemoteAgentIds` | 过滤含 `\| "in-flight-placeholder".equals(hostTaskId)`（3 个条件） | 去掉哨兵分支，只留 `hostTaskId == null \|\| isBlank()`（对齐 gold `isUsableHostTaskId`，与 rust `other_live_remote_agent_ids` 一致） |
| 2 | `resolveMcpAsyncResultSink(String)` | 有 `"system-agent"` 特判（额外走 no-arg 重载） | 对齐 gold / rust facade——core 的 `agent_registry::get_duplex_react_agent` 已统一命中 system-agent，无需特判（如 demo 注册名非 exact，行为同 best-effort） |
| 3 | `otherLiveRemoteAgentIds` 的 `endsWith("-agent")` | 手写后缀判断 | 对齐 gold `DelegationToolArgsUtil.isRemoteAgentTool`（语义等价，风格对齐） |
| 4 | 三个测试夹具方法 `registerLiveOpenForTests` / `clearLiveOpenForTests` | JNI 树无调用方 | 保持不动或标 `@Deprecated`（demo 不依赖，删了无影响；留作镜像） |

**验证**：demo `SaCrossDaToolGateRail` 语义不变（哨兵无写入方 ⇒ 削守卫不影响任何真实行）；gold + rust facade 三边行为一致。

**注意**：此系列改的是 JNI 树 Java 文件，**不是**本任务新建的 `duplex_delegation_session.rs`（rust 侧已在创建时按 gold 对齐，无需改）。改动涉及 demo 依赖的类，改后需重构 demo（编译验证），因此归入 backlog 而非本任务。 → **已确认：此文件不可删**（demo 10 个模块 import 依赖，见「JNI 薄壳」章节）。后续若要动它，只做「消偏差」，不做删除。
- **`maybeClearAgentObservations`**：报告提过 `otherLiveRemoteAgentIds` 被它用，但该符号在 extension 金标 `DuplexDelegationSession` 里不存在（只有 `hasLiveOpen`/`otherLiveRemoteAgentIds`），core 也没有——不引入新面。
- **GatedToolCallRegistry 新 API（`listResumableBySessionId` / `completeBySessionId`）**：Java 金标 `DuplexDelegationSession` 并不调用这俩（它们在金标 registry 里，被 `GatedToolBargeCancelSupport` 用）。本任务不引入；如 barge-cancel 卡需要再单独对齐。
- 双跑（FD T32/T33 + sticky resume）留到门脸 merged 后由用户跑。