# 计划：拆分 jni 侧 delegation JVM 副本逻辑,rust core 成为唯一权威

## 背景

`core/duplexagent/delegation` 的 rust 文件全部是**内部逻辑,非对外接口**——按原则不该有 JNI 文件。但 `openjiuwen-jni/java/.../delegation/` 下现在有一批 JVM 副本 java 文件,其中 9 个**不是 JNI binding(无 native 声明)**,是"逻辑孪生复印件"或"POJO 孪生"或"镜像接收方"。它们的存在是为了给 JVM 上还没下沉的 Rails / 门脸提供 JVM 本子读取。

**真实 JVM 消费方只有两条链**(已用 grep 全量核实):
1. `DuplexDelegationSession.java` → 被 `AbilityManager.java` L150-159 当 sticky 子会话 id 门脸(唯一真实外部调用)
2. `AbandonedCallHistoryFilterRail.java` → 读 `SupersededHostTaskStore.abandonedCallIds`——**gold(BBP)和 rust core 都没有这个 rail**,`DuplexReActAgent.java:410` 注释明说 "AbandonedCall is not — extension gold does not scrub",而且 jni 里 **无 `new AbandonedCallHistoryFilterRail` 注册点**——死壳

**rust core 已是唯一权威**(逐一核实):
- `in_flight_delegation.rs` / `in_flight_delegation_live_store.rs` / `in_flight_delegation_registry.rs` / `superseded_host_task_store.rs` / `pending_remote_delegation(_store).rs` / `background_delegation_event_publisher.rs` / `background_delegation_result_publisher.rs` 全部存在且被 react_loop 消费
- `duplex_delegation_session.rs` 门脸方法面已 100% 齐全(`pending` / `has_pending` / `upsert_pending` / `clear_pending` / `child_conversation_id` / `has_live_open` / `other_live_remote_agent_ids` / `register_live_open_for_tests` / `clear_live_open_for_tests` / `publish_background_completion` / `handoff_force_finish_result` + `is_delegate_session_id` / `park_gated_tool` / `host_task_ref_from_metadata`)
- abandoned 语义已内嵌 react_loop(`should_cooperative_finish_after_tools` / `react_loop_stages` / `react_force_finish_support`)——不是 history 过滤,是 force-finish / staging 分流

**JVM 读 rust 的现成通道已存在**:`JniAgentSessionApi.nativeGetStateBySessionId(sessionId, key)` 已实现(`jni_agent_session.rs:149`),rust session 全局 state 键 `openjiuwen.pending_remote_delegation` 已定(`keys.rs:55`)。JVM 侧 `DuplexDelegationSession.pending` 可改为**纯 JNI 薄转发**读该 native,不再依赖 JVM 副本账。

## 方案(按依赖序,7 步)

### 第 1 步:rust core 侧确认无残留 mirror 消费(纯读,不改)

核验 `barge_jvm_mirror.rs` 的钩子调用方(`in_flight_placeholder_service::flush_jvm_mirrors`、`remote_agent_delegation_rail::mirror_rail`、`react_loop.rs:882`、`routing_event_handler.rs:432`)是否**纯回拨**(unset 钩子时 no-op)。确认后标记为"可安全移除的旁路",为第 5 步铺路。不回拨路径不删除任何 rust 主逻辑。

### 第 2 步:删除 JVM 死壳 rails

删除 `openjiuwen-jni/java/com/openjiuwen/core/duplexagent/react/AbandonedCallHistoryFilterRail.java`。

依据:
- gold(BBP)无此 rail;rust core 无此 rail(`task_scoped_model_filter_rail.rs` 是另一回事,属于 parallel 隔离)
- jni 内无 `new AbandonedCallHistoryFilterRail` 注册点(子代理全仓 grep 确认)
- `DuplexReActAgent.java:410` 注释明文表明不 scrub history
- 它读的 `SupersededHostTaskStore.abandonedCallIds` 的语义,rust core 用 `ReactForceFinishSupport` 处理 staging 晚到结果,路径不同

### 第 3 步:把 `DuplexDelegationSession`(JVM 门脸)改成纯 rust 透传薄壳

`openjiuwen-jni/java/.../duplexagent/DuplexDelegationSession.java`:
- 保留 `childConversationId(String,String)`(纯静态合成,直接保留,不走 JVM 副本)——它只有 `PendingRemoteDelegation.buildChildConversationId` 依赖
- `pending(Session)` 改为:**直接读 `JniAgentSessionApi.nativeGetStateBySessionId(sessionId, "openjiuwen.pending_remote_delegation")`**,JSON→`PendingRemoteView`,不再经 `PendingRemoteDelegationStore`
- 移除对 `PendingRemoteDelegation` / `InFlightDelegation` / `InFlightDelegationRegistry` / `BackgroundDelegationEventPublisher` 的全部 import 和转发方法(`upsertPending` / `clearPending` / `hasLiveOpen` / `otherLiveRemoteAgentIds` / `registerLiveOpenForTests` / `clearLiveOpenForTests` / `publishBackgroundCompletion` / `handoffForceFinishResult` 在 JVM 侧**无外部调用方**,直接从门脸删)
- 保留 `isDelegateSessionId` / `parkGatedTool`(gated registry 在 rust `schema/gated.rs` 已实现,若 Java wrapper 仍在 JVM 用则走 JniAgentSessionApi,否则可留注释)

这样 JVM 侧 `AbilityManager` 唯一的 pending 读取(PendingRemoteView)就指向 rust 权威账,副本账失去"门脸转发"这一消费者。

### 第 4 步:删除不再被引用的 JVM 副本 java 文件(9 个)

删除(副本账失去全部 JVM 消费者后):
- `duplexagent/delegation/InFlightDelegation.java`(POJO 孪生)
- `duplexagent/delegation/InFlightDelegationLiveStore.java`(仅被 registry / mirror 用)
- `duplexagent/delegation/InFlightDelegationRegistry.java`(仅被门脸 / mirror 用)
- `duplexagent/delegation/SupersededHostTaskStore.java`(仅被 Abandoned rail / mirror / registry 用)
- `duplexagent/delegation/PendingRemoteDelegation.java`(仅被 its store 用)
- `duplexagent/delegation/PendingRemoteDelegationStore.java`(仅被门脸用)
- `duplexagent/delegation/BackgroundDelegationEventPublisher.java`(仅被门脸用)
- `duplexagent/delegation/BackgroundDelegationResultPublisher.java`(JVM 无调用,只有 javadoc)
- `duplexagent/delegation/JniBargeMirrorBridge.java`(唯一调用方是 rust 回拨,第 5 步拆)

> 删前逐一 `grep -rln` 复核无 jni java / java-test 残留引用。若有先改调用方。

### 第 5 步:拆 rust→JVM 回拨桥(完整下沉)

rust 侧:
- `barge_jvm_mirror.rs`:删除 `set_placeholder_mirror` / `set_rail_mirror` / `mirror_placeholder_committed` / `mirror_rail` 及 `PlaceholderMirrorFn` / `RailMirrorFn`(整个文件可留 `//!` 说明性注释,或文件删除并在 mod.rs 移除 pub use)
- `in_flight_placeholder_service.rs`:`JvmPlaceholderMirror` struct + `jvm_mirrors` 字段 + `flush_jvm_mirrors` **删除**;构造处加字段处同步删
- `remote_agent_delegation_rail.rs`:`mirror_rail(...)` 内部调用(`delegation_registered` / `delegation_completed` / `pending_saved` / `pending_cleared` 共 8 处)+ 局部 `mirror_rail` fn 删除
- `react_loop.rs:882` / `routing_event_handler.rs:432` 的 `commit_result.flush_jvm_mirrors(...)` 删除
- `delegation/mod.rs` 的 `pub use barge_jvm_mirror::*` 移除

JNI 侧:
- `openjiuwen-jni/src/jni_barge_mirror.rs`:`mirror_to_java` / `mirror_to_java_inner` / `rail_mirror_to_java` / `rail_mirror_to_java_inner` 删除;`register_barge_mirror` 里的 `set_placeholder_mirror` / `set_rail_mirror` 调用删除;**保留** `native_had_placeholder` / `native_is_abandoned_call` / `native_is_host_superseded` 三个查询 native**(它们是 repo 现在唯一从 JVM 读 rust 的查询触点,rust react_loop 依赖)**,以及它们挂到 `JniAgentSessionApi` 的注册

### 第 6 步:编译验证 + 单测

- `cargo build -p openjiuwen-jni -p openjiuwen-core`
- `cargo test -p openjiuwen-core --test-threads=1`(修正删除后 rust 测试引用,如 `barge_jvm_mirror` / `flush_jvm_mirrors` 相关断言)
- 确认 rust `remote_agent_delegation_rail.rs`/`react_loop.rs`/`routing_event_handler.rs` 删除点编译通过

### 第 7 步:回归验证(用户跑 demo)

按记忆约定:`openjiuwen_demo` 必须与 java 跑出相同效果,以 `openjiuwen_src/extension` 为唯一基准。
跑 陆家嘴打断链(导航去陆家嘴→算了去北大→晚到结果走后台 U*)、多轮 navi resume(第一个→北门 sticky conversation_id continuation)。
重点确认:placeholder 提交后 supersede 标记只在 rust 权威账,**无 JVM 副本账可抄**;react_loop 的 force-finish 仍正确;`AbandonedCallHistoryFilterRail` 删除后无遗漏。

## 不做 / 延后

- **JniAgentSessionApi 上已有的 native**(`nativeGetStateBySessionId` / `nativeUpdateStateBySessionId` / `nativeMarkSuperseded` / 三个 barge 查询)全部保留——它们是 JVM↔rust 跨语言数据通道,不属于"副本逻辑"。
- BBP(`openjiuwen_extension/.../delegation/` 下那 19 个文件)是纯 Java 金标的完整实现,与 openjiuwen-jni 是完全独立编译单元,不在本任务范围。
- `schema/InFlightDelegationKeys.java` / `InFlightSyntheticTaFormatter.java` / `PendingRemoteView.java`(jni)的注释引用不构成编译依赖,不强制清理(可顺手留)。
- jni 测试目录 java-test 已确认无 delegation 副本引用,不涉及。

## 验证清单(逐条)

| # | 检查 | 通过标准 |
|---|---|---|
| 1 | `grep -rln "core.duplexagent.delegation"` jni/java | 删除后仅剩注释引用(javadoc),无 import 调用 |
| 2 | `grep -rln "JniBargeMirrorBridge"` jni/java | 0 命中(jni java),rust `jni_barge_mirror.rs` 无回拨 fn |
| 3 | `cargo build -p openjiuwen-jni -p openjiuwen-core` | 通过 |
| 4 | `cargo test -p openjiuwen-core --test-threads=1` | 通过(修正测试引用) |
| 5 | `openjiuwen_demo` 陆家嘴打断链 + navi 多轮 resume | 与 gold 相同效果 |
| 6 | jni 副本文件计数 | `delegation/` 下无逻辑副本残留 |

## 风险与缓解

- **风险**:删除副本后 JVM demo 在某条路径还想读 JVM 账 → 编译失败会立刻暴露(import 残留),grep 复核兜底。
- **风险**:`flush_jvm_mirrors` 删除可能影响 react_loop 的 commit 后处理 → 它本来就是 no-op 钩子(fn 指针 None),删除不改变 rust 主路径行为,只删 JVM 抄写。
- **风险**:jni_barge_mirror 的三个查询 native 若被误删,`JniAgentSessionApi` 对 `nativeIsAbandonedCall` 等声明会变成 UnsatisfiedLinkError → 保留这三个,不删。

## 已确认决策

- 用户选定:**完整下沉**——真正删除 9 个副本 + 拆 JniBargeMirror 回拨桥,全量下沉 rust。
- 用户选定:**一起拆干净**——JniBargeMirror 回拨桥一起拆,不留镜像写路径。前提是 demo 无回归(第 7 步验证)。

## 实现完成记录(2026-09-01)

已在 agent-core-rust 落地,全部验证通过:

**删除:**
- JVM 死壳:`AbandonedCallHistoryFilterRail.java`(gold/rust 均无此 rail,无注册点)
- 9 个 JVM 副本:`InFlightDelegation.java` / `InFlightDelegationLiveStore.java` / `InFlightDelegationRegistry.java` / `SupersededHostTaskStore.java` / `PendingRemoteDelegation.java` / `PendingRemoteDelegationStore.java` / `BackgroundDelegationEventPublisher.java` / `BackgroundDelegationResultPublisher.java` / `JniBargeMirrorBridge.java`
- rust 回拨钩子:`barge_jvm_mirror.rs` 整个文件;`in_flight_placeholder_service.rs` 的 `JvmPlaceholderMirror` / `jvm_mirrors` / `flush_jvm_mirrors`;`remote_agent_delegation_rail.rs` 的 8 处 `mirror_rail` + 局部 fn;`react_loop.rs:882` / `routing_event_handler.rs:432` 的 `flush_jvm_mirrors` 调用

**改动:**
- `DuplexDelegationSession.java` → 纯 JVM 透传薄壳:`pending()` 读 `JniAgentSessionApi.nativeGetStateBySessionId`,删对副本类转发;保留 `childConversationId` / `isDelegateSessionId`
- `jni_barge_mirror.rs` → 删 mirror_to_java/rail_mirror_to_java 回拨,保留 3 个查询 native(nativeHadPlaceholder / nativeIsAbandonedCall / nativeIsHostSuperseded)
- `BackgroundCompletionPolicy.java` / `DuplexHostAgent.java` 清掉对已删副本的 javadoc 引用

**验证:**
- `cargo build`(全 workspace)通过;`cargo test -p openjiuwen-core -- --test-threads=1` 2719 passed;`cargo test -p openjiuwen-jni` 31 passed
- `mvn clean compile` + `mvn test-compile` 通过(Java 干净编译,无残留 import)
- 扫描确认 target/classes 无副本残留;`delegation/` 目录 clean 后已不生成

**待用户验证(demo 回归):** openjiuwen_demo 陆家嘴打断链 + navi 多轮 resume(plan 第 7 步)。