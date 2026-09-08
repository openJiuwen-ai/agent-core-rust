# Java↔Rust 对齐：剩余任务交接文档（2026-09-08）

> 背景：对 openjiuwen_extension 231 个 java 文件与 rust core 做了两轮对齐审计（22 桶分扫 + 51 项二次复核），CONFIRMED 真缺口 22 项，已完成 14 项（见「已完成」）。本文档记录剩余项的**自包含任务书**，供新会话/新 agent 直接执行。
>
> 证据与分桶文件：`/tmp/parity-audit-2026-09/`（verify_result_g0..g5.md = 二次复核逐项证据；B00..B21.md = 首轮分桶；VERIFIED_SUMMARY.md = 汇总）。
>
> 基线 commit：`3eb37fe`（工作区应干净）。
>
> 审计原则：**rust 必须覆盖 java 全部逻辑；JNI 只做跨语言数据传递**。java 基准 = `/home/caoxiya/code/Jiuwen-BBP/openjiuwen_extension/src/main/java/com/openjiuwen/`（勿参考旧 review 结论，代码为准）。rust = `crates/openjiuwen-core/src/`。
>
> 验证：每项后 `cargo check -p openjiuwen-core --tests` + `cargo test -p openjiuwen-core --lib -- --test-threads=1`（core 并行 flaky，必须单线程）+ `cargo check -p openjiuwen-jni -p openjiuwen-napi`。改动按主题 commit。

## 已完成（勿重做）

| commit | 内容 |
|---|---|
| e9c8630 | ignore_working_progress 链（BackgroundCompletionPolicy/McpAsyncTaskProgressEventPublisher/RemoteA2aProgressSpeakBridge）；merge-shared-history 链（ReactRoundContext/ReActTaskExecutor/BackgroundHistoryRail）；ReactRoundPolicy 4 判定；前台 UA force-finish commit；ReactLoop plannedAtStart 门；拒工具 !appliesBG |
| eba2327 | RemoteToolStreamTracker 重写为 Java seq/apply 身份跟踪（ApplyMode/AppliedChunk/apply/applyDelta/applySnapshot/seenSeq） |
| b938e1d | RedisA2aTaskStore id 升序 tie-break + create blank-id 校验 |
| 3eb37fe | A2ARemoteClient GetTask 轮询间隔 env 通道（默认 500ms，clamp ≥100ms） |
| （更早） | MessageStamper 前缀门禁 / UaCommitHelper commit_ta_pair 去 bg 误盖 / BackgroundDelegationCompletionPayload extract_mcp_async_task_id+盖章 / BackgroundDelegationResultPublisher output-only+internal-failure 过滤（均含在 e9c8630 前的批次或该 commit） |

---

# 剩余任务书

## T1（大）：A2A merge 三件整件移植（EventResultMerger / EventWalk / RouteHints）

**java**（3 文件）：
- `extensions/a2a/client/merge/A2aEventResultMerger.java`（264 行）
- `extensions/a2a/client/merge/A2aMergeEventWalk.java`
- `extensions/a2a/client/merge/A2aMergeRouteHints.java`

**rust 宿主**：`extension/a2a/client/merge/a2a_event_result_merger.rs`（+ 同级 a2a_merge_event_walk.rs / a2a_merge_route_hints.rs 仅镜像部分 helper）+ `MergedA2aResult`。

**缺口（二次复核证据：verify_result_g2.md item 4、g4 item 5、g3 item 2）**：
1. EventResultMerger 路由缺：`hints.hasFailed/hasCanceled → buildUnsuccessful`（result_type=error / error=true / _meta.stage）；rust 纯 task/status_update 终态 failed/cancelled 落 generic 只出 answer。
2. applyFailure 缺 task 快照 artifacts 元数据第二源（java `terminalArtifactMetadataNewestFirst`，deferred-settle cancelled 场景）。
3. failed 元数据时 java 把 merged.status 改写 `"failed"`，rust 只写 error+_meta。
4. 空事件：java 返空 Map，rust 返 `{status:completed}` 壳（有测试钉住，需同步改）。
5. EventWalk 核心 `scan()` 状态机（latestEnvelope / inputRequiredStatus / completedMessageText 累积、同帧 artifact+status/task 顺序、final==true、firstNonBlank 优先级、status-display 逐 artifact 过滤）rust 无对应，rust merger 是不同规则的替代扫描（差异边界帧可达，remoteclient mod.rs:650/767 消费）。
6. RouteHints 缺 `classifyStatus` 全分类（UNRECOGNIZED→FAILED、kebab、state Map name/value 展开）+ build/RouteFlags 汇聚 + FAILED/CANCELED 路由。

**做法**：按 java 结构移植——`build(events)` 产 hints → `scan(events)` 产 walk → merge 按 hasInputRequired/hasCompleted/hasFailed/hasCanceled/in-progress 路由 → build* 系列 → toMap。rust 现有 merger 被 a2a_client_task_support / remoteclient facade 消费，替换时保持 `merge_events` 入口签名兼容或同步更新调用方。rust 侧 A2aEventResultMerger/MergedA2aResult 已有大部分 build 材料（tool gate 等），逐方法对照 java 后重写。

**验证**：新增/更新 merger 单测（4 个差异点各一：failed/cancelled 路由、artifact metadata 扫、status=failed 改写、空事件→空 Map）+ 消费方（a2a_client_task_support、remoteclient）测试回归。

---

## T2（大）：ReactLoop.invoke_plan_model_only 全链

**java**：`core/duplexagent/react/ReactLoop.java` `invokePlanModelOnly`（107-155 行）。

**rust 宿主**：`react/react_loop.rs` `invoke_plan_model_only`（400-427 行，当前直连 `call_model_speculative` 裸调）。

**缺口**：java 走 `railedCallModel` 全链：
1. `contextWrite.resolveSharedModelContext(engine, session, roundPolicy.resolveProcessorSpecs())`
2. `contextWrite.seedInitialReactContext(session, modelContext, roundPolicy.resolveHistoryMessages())`
3. `ReactLoopUtils.buildCallbackContext(agentOwner, config, session, modelContext)` → extra 设 react_user_query
4. `ReactModelInvoke.stampModelCallIteration(ctx, 1)`
5. `modelInvoke.railedCallModel(...)`（rails BEFORE_MODEL/AFTER + model body）
rust 现直接 `ModelInvoke::call_model_speculative`（无 rails/ctx seed/history/iteration stamp）。

**rust 已有材料**：`react_model_invoke.rs::railed_call_model`（308）、`build_callback_context`（react_loop_utils.rs:153）、`stamp_model_call_iteration`（react_model_invoke.rs:270）。缺：rust 的 seed-initial-context / history 组装与 railed 参数接线。参照 react_loop 其它 run 路径如何 seed。

**验证**：`invoke_plan_model_only` 单测（rails 被 fire、iteration=1 写入 extra、history seed 生效）。附带 log-only 项：`[LLM-WIRE-OUT]`/`[DUPLEX-CONFIG]` 日志标签缺失（可同批或后置）。

---

## T3（中-大）：A2ARemoteClient 剩余两项

**java**：`extensions/a2a/client/A2ARemoteClient.java`（937 行）。
**rust 宿主**：`extension/a2a/client/a2a_remote_client.rs`（LfA2aClient 线级）+ `extension/a2a/client/a2a_client_task_support.rs`（协调流）+ remoteclient facade。

**已完成**：轮询间隔（3eb37fe）。cancelTask 终态吞错留观察（lf cancel 对终态不报错，两侧一致）。

**剩余**：
1. **discovery 模式未接线**：java invoke 前 `resolveAgentCard`/DiscoveryRequest（agentName 校验、per-invoke 卡片获取、hasAgentCardResolver 分支）；rust 创建链只实现固定 card 直连（AgentCardResolver/well-known resolver 类型存在但悬空——`extension/a2a/client/discovery/` 现状先读）。
2. **WORKING 快照新 artifact 转发缺**：轮询得到 `tasks/get` WORKING 快照时，新 artifact 应走 onEvent 回调；rust 轮询只收 releasable 终态。

**做法**：读 java invokeStreamingViaSdk 编排（145-310 区间）+ rust 协调流，补两分支。证据：verify_result_g5.md item 6。

---

## T4（中）：BackgroundCompletionAsyncEventEmitter textDelta seq/apply 重载

**java**：`core/duplexagent/react/BackgroundCompletionAsyncEventEmitter.java`（textDelta(String,Long,String) 3 参 + toolResultTextDelta 7 参 + 简写路径默认 apply=APPLY_DELTA）。
**rust 宿主**：`react/background_completion_async_event_emitter.rs`（现仅 1 参 text_delta）。

**缺口**：java 侧调用点（ReactLoopStreamSupport.writeStreamChunk / RemoteA2aStreamBridge）带 seq+apply.wireName 进 emitter 并落 payload `seq`/`apply` 键；rust 事件模型无 seq/apply。注意联动：AgentStreamEvent（rust）无 seq/apply 键，但复核判定该差异"两侧均无读取方"→ 本项只需 emitter API 带 seq/apply 重载 + 写帧键（供仓库外 wire 契约）；rust 内部读取方仍无则行为不漂移。证据：verify_result_g0/g4/g5 中 AgentStreamEvent/emitter 段。

---

## T5（中）：JsonRpcTransportWrapper 细节

**java**：`extensions/a2a/server/transport/JsonRpcTransportWrapper.java`（283 行）。
**rust 宿主**：`extension/a2a/server/transport/json_rpc_transport_wrapper.rs`（702 行）。

**缺口（verify_result_g5.md item 8）**：
1. A2A_VERSION 头解析缺失（java resolveRequestedProtocolVersion；rust 头部由 a2a-server-lf SDK 承载——先确认 SDK 是否已处理，若承载受限则记录不移植）。
2. correlation extras 缺 contextId/messageId（java 208-217 把 message.taskId/contextId/messageId 写入 extras 供 SA↔DA 时序配对）；rust `request_phase_extras`（188-200）只落 taskId——可从 params.message 读 context_id/message_id 补两键（小改）。
3. 3 处错误码映射差异（java JSONParseError/InvalidRequestError/InternalError 码 vs rust 现映射，G4 给了行号 -32700→-32602 等）；逐对照 java catch 链修 rust error_value 映射。

**做法**：先做 2（小）；1/3 按 SDK 承载边界处理并 doc 记录。

---

## 已消解/观察（无需再做，保留备注）

- **A2ATransformer "unknown 兜底"**：java 最新源码无 unknown 分支（completed 兜底两端并存）——复核后非差异。
- **A2ARemoteClient cancelTask 终态吞错**：lf cancel 对终态任务不报错，两侧语义一致。
- **AgentStreamEvent/AgentStreamEventEmitter seq/apply 帧键**（除 T4 的 emitter API 外）：rust 与 java 内部均无读取方，仅仓库外 wire 契约风险——如 demo/客户端读 seq/apply 键需另行对拍（见 T4）。
- **JNI 模式下 gated-barge Handler upcall 断链**（RoutingEventHandler 触发点无 java Handler 桥）——另立任务，不在本清单。
