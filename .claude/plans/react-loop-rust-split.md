# ReactLoop 对齐 Java 重构：拆分 Rust 单体 react_loop.rs

## 任务

Java 侧把单体 `core/duplexagent/react/ReactLoop.java`（旧 1991 行重构前）拆成
**1 个编排壳 + 9 个 Support**，落在 `react/reactloop/`（9 文件 · 2147 行）：

| # | Java 类 | 行数 | 职责 |
|---|---|---|---|
| 1 | `ReactRoundPolicy` | 155 | 每轮策略：FG/BG/remote-progress 工具表、system prompt、迭代上限、deferred U 判定 |
| 2 | `ReactModelInvoke` | 423 | 模型调用助手（持有 `Model`）；流式副作用由 Loop 回调传入 |
| 3 | `ReactContextWriteSupport` | 327 | `ModelContext` prepare/commit/staging 助手 |
| 4 | `ReactLoopStages` | 375 | `executeLoop` 三阶段：`obtainAssistant`/`persistAssistantTurn`/`executeToolPhase` + `Carry` |
| 5 | `ReactLoopStreamSupport` | 178 | 流式 / agent-event emitter 助手 |
| 6 | `ReactForceFinishSupport` | 249 | supersede / handoff / force-finish 助手 |
| 7 | `ReactGatedToolSupport` | 265 | gated park / resume 助手 |
| 8 | `ReactToolInvoke` | 120 | 工具列表与 invoke 助手 |
| 9 | `ReactLoopUtils` | 95 | 无状态小工具方法 |
| — | `ReactLoop.java`（壳） | 568 | 编排：`run`/`runFromPending`/`executeLoop` + 构造/UA 原子性 |

Rust 侧 `crates/openjiuwen-core/src/duplexagent/react/react_loop.rs`（4940 行）
**仍是单体**，180 个方法（≈102 功能方法 + 私有 helper + 62 测试）全部挂在
`impl ReactLoop` 上。这是已知 rustTODO（review 报告逐卡标注 `rustTODO/missing`）。

**本计划**：按 Java 同边界把 Rust 单体拆成 `react/reactloop/` 子包。逻辑只搬不动语义（"搬家不变语义"），
修行为差异（见 §行为差异）。

## 关键约束（报告明确）

- Java 金标已冻结（`Review A 范围内无需再改 Java`）——只改 Rust。
- `ReactRoundContext` 的 19 个 forwarder 已在 Rust 侧 `duplexagent/schema/react_round_context.rs`，
  本轮**不搬**（报告第 9 档：Loop 不再挂 forwarder，Rust 已直接用 `rrc::`）。
- 唯一外部消费者是 `react_controller_agent.rs` + `react_task_executor.rs`，只调
  `run`/`run_from_pending`/`invoke_plan_model_only`/`fire_after_invoke`/构造。
  其余方法搬走后是 `pub(crate)` 自由函数，不破坏外部面。

## 拆分方案（react_loop.rs → react/reactloop/ 子模块）

新建目录 `crates/openjiuwen-core/src/duplexagent/react/reactloop/`，`mod.rs` 导出。
原 `react_loop.rs` 只留**壳**：`ReactLoop` struct + 构造/`configure_ua_atomicity` +
`run`/`run_from_pending`/`invoke_plan_model_only`/`fire_before_invoke`/`fire_after_invoke`
+ `execute_loop` + `finish_forced`。

以下方法按报告 10 档从 `impl ReactLoop` **搬出**（保留为 `pub(crate)` 自由函数或
`pub(crate)` 无状态 struct，接收原先 `&self` 依赖的 `&ReactRuntimeConfig`/`&Model` 等）：

### `react_round_policy.rs`（♻ RoundPolicy · 11）
`background_completion_policy` / `is_remote_delegation_progress_round` /
`is_true_background_completion_round` / `resolve_background_context_id_for_round` /
`resolve_iteration_limit` / `resolve_tools_for_round` / `exclude_background_only_tools` /
`should_defer_user_query` / `resolve_processor_specs` / `resolve_history_messages` /
`build_system_messages`。形态：`pub struct RoundPolicy<'r> { cfg: &'r ReactRuntimeConfig }`。

### `react_loop_utils.rs`（♻ Utils · 5 + Shell 部分）
`preview` / `format_tool_calls` / `build_result` / `require_query` /
`is_name_in_set_ignore_case` / `filter_valid_tool_calls` / `ensure_tool_call_ids` /
`has_persisted_context` / `tool_call_ids_of` / `build_callback_context` /
`build_deferred_user_message` / `build_preview_messages`。纯自由函数。

### `react_tool_invoke.rs`（♻ Tool · 4）
`invoke_tools` / `log_tools` / `filter_valid_tool_calls` / `refine_tool_calls_before_execution`
+ `tool_message_to_base`。

### `react_model_invoke.rs`（♻ Model · 16）
`railed_call_model` / `call_model_speculative` / `invoke_model_body` /
`prepare_model_call_inputs` / `prepare_model_call_inputs_query` /
`read_model_call_response` / `bind_model_call_id` / `stamp_model_call_iteration` /
`log_llm_output` / `build_usage_payload` / `normalize_chunk_text` /
`resolve_ta_closing_assistant`。形态：`pub(crate) struct ModelInvoke { model: &'r Model }`。

### `react_context_write_support.rs`（♻ ContextWrite · 15）
`resolve_shared_model_context` / `prepare_model_context` / `prepare_model_context_query` /
`prepare_model_context_for_inference` / `commit_loop_context_with` /
`commit_ta_pair` / `add_messages_to_context` / `flush_staging_ta_pair` /
`resolve_ua_commit_target` / `resolve_background_commit_target` / 相关。

### `react_loop_stages.rs`（♻ Stages · 3 阶段 + Carry）
`pub struct Carry { query, ai_message, pending_model_rails_fired, ua_pair_committed,
  skip_assistant_persist, staging_t, gated_resume_call_ids, forced_after_model }`
+ `obtain_assistant` / `persist_assistant_turn` / `execute_tool_phase`（从 `execute_loop`
内联体抽成独立方法）。

### `react_loop_stream_support.rs`（♻ Stream · 10）
`prepare_llm_streaming_session` / `should_stream_model` / `write_stream_chunk` /
`register_stream_event_emitter` / `resolve_stream_event_emitter` /
`resolve_background_async_event_emitter` / `resolve_async_task_sink` /
`emit_terminal_outcome`。

### `react_force_finish_support.rs`（♻ ForceFinish · 9）
`try_consume_force_finish` / `force_finish_if_host_superseded` /
`is_current_host_superseded` / `publish_staging_as_background_completion` /
`background_staging_handoff_finish` / `resolve_deferred_a2a_task_id` /
`resolve_tool_name_for_call` / `maybe_commit_background_progress_before_force_finish` /
`resolve_force_finish_assistant`。

### `react_gated_tool_support.rs`（♻ Gated · 5）
`try_prepare_gated_tool_resume` / `resolve_gated_resume_user_query` /
`complete_gated_tool_calls` / `await_or_background_remaining_gated_tools` /
`copy_gate_meta_from_inputs`。

`react_loop.rs` 保留：`should_cooperative_finish_after_tools` /
`preregister_planned_remote_delegations` / `commit_placeholders_if_barge_waiting` /
`sync_engine_after_commit` / `hydrate_model_context_from_shared_checkpoint` /
`publish_rail_context` / `apply_rail_context`（这些是 Rust 特意为 clone-based engine
写的偏移，Java 无对等物）。

## 行为差异补齐（报告 ReactLoop 卡 TODO · Rust 标红项）

1. **BG async emitter 弱**：`resolve_background_async_event_emitter` / 
   `register_stream_event_emitter` 在 true-BG round 常为 `None`（JNI 未接）。对照
   `ReactLoopStreamSupport.resolveBackgroundAsyncEventEmitter`。
2. **`fire_after_invoke` 与 Java 终态一致性**：Java `run` 主路径无对等显式调用；
   评估是否保留 Rust 加的 `fire_after_invoke`。
3. **remote-progress `resolve_ua_commit_target`**：对照 Java `resolveBackgroundCommitTarget`
   （shared buffer）。
4. **`resolve_context_engine`** stub 依赖 Java `ctx.extra` 塞引擎——Rust extra 是 JSON-only。
   保持现有"引擎显式传参"方案（Java 金标明确），不动。

## 验证

1. `cargo build -p openjiuwen-core` — 编译通过。
2. `cargo test -p openjiuwen-core -- --test-threads=1`（react_loop 模块 62 个测试 + 相关）。
   Note：`core` 并行测试 flaky（既有静态状态隔离缺陷），用 `--test-threads=1`。
3. `cargo clippy -p openjiuwen-core` — 无新告警。
4. 若 JNI 依赖 `react_loop` 改名/可见性：`cargo build -p openjiuwen-jni`。

## 风险 / 取舍

- **纯搬家不涉语义**：所有方法体原样搬，仅把 `Self::xxx` 调用改为
  `round_policy::xxx` / `model_invoke::xxx` 等模块路径，不重写逻辑。
- **`execute_loop` 抽三阶段**是最有风险的一步：`Carry` 需要承载现在内联在
  循环体内的 6 个可变局部变量。抽完立即跑 react 相关测试（navi/finance）。
- **`&self` → 显式参数**：搬走的方法原靠 `&self` 拿 `runtime_config` / `model` /
  `session_ua_atomicity_enabled`；改为接收这些作为参数（`&Arc<…>` 引用）。
- 若 `run`/`run_from_pending`/`invoke_plan_model_only` 在 java 属 Orchestrator 壳，
  保留在 `react_loop.rs`，不动签名。
