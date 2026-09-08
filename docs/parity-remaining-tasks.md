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
| 951e71e | T5：JsonRpcTransportWrapper 三细节（correlation 三键 + 解析错误码 -32700/-32600 + A2A-Version 头解析） |
| 43ed387 | T4：AgentStreamEvent/双 emitter seq/apply 重载（textDelta(String,Long,String) + toolResultTextDelta 全参 + 简写默认 APPLY_DELTA），delta 帧落 seq/apply 键 |
| f3a8968 | T3：A2ARemoteClient 两项（discovery 模式接线 LfA2aClient::new_with_agent_card_resolver + WORKING 快照 artifact 转发） |
| db1002a | T1：A2A merge 三件整件移植（RouteHints/EventWalk/EventResultMerger 全链重写 + ToolGate 随迁），4 差异点各配单测 |
| 88cc94a | T2：invoke_plan_model_only 走 railedCallModel 全链（seed_initial_react_context + react_user_query + stamp iteration 1 + BEFORE/AFTER_MODEL rails + speculative 非流式 body） |
| e9c8630 | ignore_working_progress 链（BackgroundCompletionPolicy/McpAsyncTaskProgressEventPublisher/RemoteA2aProgressSpeakBridge）；merge-shared-history 链（ReactRoundContext/ReActTaskExecutor/BackgroundHistoryRail）；ReactRoundPolicy 4 判定；前台 UA force-finish commit；ReactLoop plannedAtStart 门；拒工具 !appliesBG |
| eba2327 | RemoteToolStreamTracker 重写为 Java seq/apply 身份跟踪（ApplyMode/AppliedChunk/apply/applyDelta/applySnapshot/seenSeq） |
| b938e1d | RedisA2aTaskStore id 升序 tie-break + create blank-id 校验 |
| 3eb37fe | A2ARemoteClient GetTask 轮询间隔 env 通道（默认 500ms，clamp ≥100ms） |
| （更早） | MessageStamper 前缀门禁 / UaCommitHelper commit_ta_pair 去 bg 误盖 / BackgroundDelegationCompletionPayload extract_mcp_async_task_id+盖章 / BackgroundDelegationResultPublisher output-only+internal-failure 过滤（均含在 e9c8630 前的批次或该 commit） |

---

# 剩余任务书

## T1（大）✅ db1002a：A2A merge 三件整件移植（EventResultMerger / EventWalk / RouteHints）

**java**（3 文件）：`extensions/a2a/client/merge/A2aEventResultMerger.java` / `A2aMergeEventWalk.java` / `A2aMergeRouteHints.java`（+ A2aMergeToolGate 随迁 typed）。

**rust 宿主**：`extension/a2a/client/merge/a2a_event_result_merger.rs` / `a2a_merge_event_walk.rs` / `a2a_merge_route_hints.rs` / `a2a_merge_tool_gate.rs`。

**状态（db1002a 已交）**：6 缺口全收——route_hints 全分类（枚举+kebab case-insensitive、UNRECOGNIZED/REJECTED→FAILED、state Map name/value、RouteFlags 汇聚）+ EventWalk.scan 状态机（素材累积、同帧顺序、final==true、逐 artifact status-display 非 gated 过滤、无分隔拼接）+ merger java pipeline（IR→COMPLETE→FAILED→CANCELED→in-progress → MergedA2aResult.toMap；buildUnsuccessful 路由 + applyFailure 双元数据源 + status=failed 改写 + 空事件→空 Map）；merge_events 收敛为 client_event_to_map→merge_raw_events 单一算法；删零消费 state_to_status。
**注意**：被替换行为有意的——message-only 帧不再产出 output 正文（java 只认 status.message/artifact parts）；gate 提升只在 IR 路由触发（java buildInputRequired 内 apply）。验证：4 差异点各 1+ 单测 + walk/hints/gate 单测；消费方 4 套件全绿；全 lib 2804 passed。

---

## T2（大）✅ 88cc94a：ReactLoop.invoke_plan_model_only 全链

**java**：`core/duplexagent/react/ReactLoop.java` `invokePlanModelOnly`（107-155 行）。

**rust 宿主**：`react/react_loop.rs` `invoke_plan_model_only` + `reactloop/react_context_write_support.rs::seed_initial_react_context`（新增）+ `react_model_invoke.rs`（railed 增 speculative body）。

**状态（88cc94a 已交）**：原 5 项缺口全收——
resolve → seed（history/loader，commit 路径复用同一 seed fn）→ build_callback_context（react_user_query extra）→ stamp iteration 1 → railed_call_model（agent 经 AgentRef::as_base_agent，speculative=true 走新 invoke_speculative_model_body 永不流式）→ engine 双次 update_context 回写（seed 后 + rail writeback 后，对齐 java 活对象）；删零消费 call_model_speculative。验证：新增 2 单测（seed/query-defer、rails 触发 + llm_iteration=1）+ 全 lib 2770 passed。
**后置（未做）**：log-only 项 `[LLM-WIRE-OUT]`（loop body 处，java invokeModelBody wrapper 内）`/`[DUPLEX-CONFIG]`（run/runFromPending，需 agentOwner 的 DuplexControllerConfig，rust run 尚无该配置线）。

---

## T3（中-大）✅ f3a8968：A2ARemoteClient 剩余两项

**java**：`extensions/a2a/client/A2ARemoteClient.java`（937 行）。
**rust 宿主**：`extension/a2a/client/a2a_remote_client.rs`（LfA2aClient 线级）+ `extension/a2a/client/a2a_client_task_support.rs`（协调流）+ remoteclient facade。

**已完成**：轮询间隔（3eb37fe）。cancelTask 终态吞错留观察（lf cancel 对终态不报错，两侧一致）。

**状态（f3a8968 已交）**：
1. discovery 接线——`LfA2aClient::new_with_agent_card_resolver`（DiscoveryRequest 等价：blank agentName 拒绝 + per-invoke 重解析卡片，send_streaming 前丢缓存 SDK client）；AgentCardResolver 去默认静态 well_known 保 dyn 兼容（工厂移至 WellKnownAgentCardResolver::well_known）；工厂镜像文档同步。JNI 壳侧 per-invoke 仍走 java resolver → resolveEndpointPair 数据路径，本项补齐 rust 原生创建链等价分支。
2. WORKING 快照转发——协调流轮询/截止前终扫改三态 poll_task_snapshot：Working 快照按 artifactId 去重后以 artifact_update delta 转发（镜像 forwardNewWorkingArtifactsFromTask + artifactToMappedUpdateEvent），SSE 错误分支保持 releasable-only。
验证：discovery 4 单测 + task support 3 单测；a2a 系 274 + remoteclient 28 全绿；全 lib 2811 passed。

---

## T4（中）✅ 43ed387：BackgroundCompletionAsyncEventEmitter textDelta seq/apply 重载

**java**：`core/duplexagent/react/BackgroundCompletionAsyncEventEmitter.java`（textDelta(String,Long,String) 3 参 + toolResultTextDelta 7 参 + 简写路径默认 apply=APPLY_DELTA）。
**rust 宿主**：`react/background_completion_async_event_emitter.rs` + `stream/agent_stream_event.rs` + `stream/agent_stream_event_emitter.rs`（FG 同步补全）。

**状态（43ed387 已交）**：AgentStreamEvent 增 APPLY_DELTA/PAYLOAD_SEQ/PAYLOAD_APPLY + put_stream_identity（seq 非空才写、apply 非空串才写），text_block_delta_with_seq/tool_result_text_delta_with_seq 全参，简写路径委托 seq=null+APPLY_DELTA（java 简写链）；BG emitter 增 text_delta_with_seq、FG emitter 增 text/text_delta_with_seq + tool_result_text_delta_with_seq（java 双 emitter 形状一致）。内部无 seq/apply 读取方（复核判定）——仅补 API + 写帧键供仓库外 wire 契约，行为不漂移。验证：新增 4 单测（事件层默认/全参/blank-apply 省略 + BG emitter 落帧键）；全 lib 2815 passed。

---

## T5（中）✅ 951e71e：JsonRpcTransportWrapper 细节

**java**：`extensions/a2a/server/transport/JsonRpcTransportWrapper.java`（283 行）。
**rust 宿主**：`extension/a2a/server/transport/json_rpc_transport_wrapper.rs`。

**状态（951e71e 已交）**：
1. A2A-Version 解析——`resolve_requested_protocol_version`（大小写不敏感、trim、blank 回落 CURRENT_PROTOCOL_VERSION="1.0"）；已核 SDK 承载边界：a2a-server-lf 0.4.0 无版本头处理、RequestHandler 无 ServerCallContext 载体 → server 恒答自身版本，解析函数供 wire 可见性不分支（doc 记录不移植）。
2. correlation 三键——request_phase_extras 对 params.message 请求（Send/StreamingMessage）带 taskId+contextId+messageId（java messageCorrelation）；无 message 的 unary 保留顶层 taskId 最佳努力；镜像重写为 request_correlation_ids（message 分支优先）。
3. 错误码——body 语法/截断 → JSONParseError(-32700)（java JsonSyntaxException 分支），结构失败 → InvalidRequestError(-32600)（java JsonMappingException 分支）；java IdJsonMapping 被 serde 吸收（缺失 id 默认 Null、畸形 id 走结构失败）、RuntimeException→InternalError 兜底无 rust 对应（dispatch 返错误不 unwind）——均模块 doc 记录。
验证：新增 4 单测（-32700/-32600 两分支、版本头解析含 blank 回落、message 三键、unary 顶层 taskId）；全 lib 2819 passed；jni/napi 0 error。

---

## 已消解/观察（无需再做，保留备注）

- **A2ATransformer "unknown 兜底"**：java 最新源码无 unknown 分支（completed 兜底两端并存）——复核后非差异。
- **A2ARemoteClient cancelTask 终态吞错**：lf cancel 对终态任务不报错，两侧语义一致。
- **AgentStreamEvent/AgentStreamEventEmitter seq/apply 帧键**（除 T4 的 emitter API 外）：rust 与 java 内部均无读取方，仅仓库外 wire 契约风险——如 demo/客户端读 seq/apply 键需另行对拍（见 T4）。
- **JNI 模式下 gated-barge Handler upcall 断链**（RoutingEventHandler 触发点无 java Handler 桥）——另立任务，不在本清单。
