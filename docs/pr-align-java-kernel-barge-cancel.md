# 对齐 Java 内核:Rust core barge-cancel/背景委派 主路径打通

## 概述

本 PR 将 Rust 端 `agent-core` 内核(`crates/openjiuwen-core`)与 Java 内核(`openjiuwen_src`)的 **barge-cancel / 后台委派 / gate 工具调用审批** 主路径对齐,并同步补齐 JNI 过桥与 Py 侧字段命名。所有代码已 rebase 在最新 `origin/main`(`8230ba9`)之上,按目录拆分 5 个 commit。

## 核心:crates/openjiuwen-core/src(271 文件,+10044 / -4759)

### 1. duplexagent —— gate 状态机 + barge-cancel + 后台委派(77 文件)

这是改动的主体,围绕"工具调用被宿主 park(挂起)等审批/打断"这一生命周期:

- **gate 状态机**:`GatedToolCallStatus`(`Waiting / Approved / Background`)及其 serde 表示(`#[serde(rename_all = "UPPERCASE")]`,序列化为 `WAITING/APPROVED/BACKGROUND`,与 Java 枚举逐字对齐);gated schema 新增 `is_waiting/is_approved`、`list_waiting_for_host / list_approved_for_host` 等按 session/host_task 查询的 registry API。
- **barge 打断取消**:被打断的工具调用进入 gate;`GatedToolBargeCancel` 支持审批后放行或超时转后台(`Background`),前台 loop(single agent)继续时同一 callId 仍可被后续 `__GATED_TOOL_APPROVE__` 恢复。
- **后台委派(background delegation)**:新增 `background_delegation_event_publisher`、`background_delegation_result_publisher`(含 `BackgroundCompletionQueryFormatter`、`BackgroundDelegationCompletionPayload`、`BackgroundDelegationHandoff`),把后台委派完成结果按 Java 内核的发布时序回传。
- **in-flight 占位 / 悬挂工具调用**:`in_flight_placeholder_service` 新增 `find_dangling_tool_calls`、`commit_placeholders_for_new_user_turn`,配合 `in_flight_delegation_registry`(`has_open_duplicate`、`mark_placeholder_committed`)和 `superseded_host_task_store`,处理"占位已提交"与"被上游 supersede"的工具调用。
- **调度 / 匹配器 / react loop**:`duplex_task_executor/scheduler`、`matcher/*`(含 `task_matcher`、`timeline_tracker`、`parallel_coordinator`)、`react_*`(`react_loop`、`react_task_executor`、`background_completion_policy`)对齐 Java 侧并行协调与草稿提交逻辑。

### 2. session / context_engine —— 共享上下文与会话恢复(24 + 19 文件)

- 新增 `duplexagent/ua/session_shared_context_buffer` 与 `ua_commit_helper`(`commit_ua_pair`,按 `sessionId/taskId/seq/stage` 打 `[CHECKPOINT-COMMIT]` 标记),让 rail/UA 的 seal/commit 信息随消息往返,修复"rail 每轮重复触发"。
- `session/checkpointer`(`inmemory` 等)增加 save/recover 的锁与 `SharedCheckpointer`/`SessionSnapshot`,实现跨轮会话快照恢复;`session/stream`、`session/tracer` 对齐 java 的 span/decorator 结构。
- `context_engine`(`context`、`engine`、`processor/*` 压缩器 `full_compact/micro_compact/round_level/dialogue`、`offloader` 消息汇总与 tool_result 预算)按 Java 内核收紧上下文裁剪与消息缓冲。

### 3. controller / runner / single_agent —— 调度回调路径(29 + 26 + 21 文件)

- `controller`:`modules/*`(`task_executor`、`react_task_executor`、`event_queue`、`intent_*`)、`schema/*`(`data_frame`、`event_type`、`controller_output_converter`)对齐 java 事件分发与意图识别;`legacy/*` 保留兼容路径。
- `runner`:`base/tag_match_strategy`、`callback/chain`、`drunner/`(分布式 runner、MQ 订阅、server_adapter)、`mq/*` 对齐回调链与 Runner 配置。
- `single_agent`:`ability`、`agent_callback_manager`、`rail`/`rail_writeback`、`react_agent_config`、`skills`(146 行改动)对齐告警/技能/回调管理。

### 4. foundation / extension / 基础 —— 字段与序列化契约(44 + 15 + 其余)

- `foundation/llm`:`inference_affinity_client`、`model_call_id`、`model_request_config`、`dash_scope_client` 等,工具/消息 JSON 转为 `serde_json::Map` 结构并归一到 `SNAKE_CASE` 命名,处理 `api_key/stream/verify_ssl` 字段重命名映射。
- `foundation/tool`:`mcp/*`(`openapi_client`、`normalizer`、`streamable_http_client`、`stdio_client`)与 `service_api/*`(OpenAPI 解析),对齐 Java 侧 MCP 归一化与工具卡;`tool_card`、`tool_info`。
- `extension`:`a2a/*`(`transformer`、`stream_mapper`、`dispatch`、`task_store`)、`store/kv/*`(`redis_store`、`sqlite`)对齐 A2A 流映射与 KV 存储。
- 其余:`common/*`(`schema`、`url_utils`、`logging`、`exception`)、`operator/*`、`sys_operation/*`、`graph/store`。

## 其他 commit

| commit | 范围 | 说明 |
|---|---|---|
| `e531c9b` | `crates/openjiuwen-core/examples` | **test**:`probe_a2a`、`probe_a2a_roundtrip`、`test_config_parse` 探针/配置解析样例 |
| `653c7a0` | `crates/openjiuwen-jni/src`(34) | JNI 过桥:新增 `jni_gated_barge_cancel`,barge/背景委派结果发布、JUL 日志白名单、runner/agent session 字段对齐 |
| `5959f61` | `crates/openjiuwen-jni/java`(13) | Java 侧:新增 `GatedToolBargeCancelSupport`、`BargeGatedCancelHook`、`GatedCancelSide`、`JniGatedBargeCancel` 等,与 Rust 过桥一一对应 |
| `3e50095` | `crates/openjiuwen-py/src`(5) | Py 侧:`ModelClientConfig` 字段访问与命名策略统一为 `SNAKE_CASE` |

## 说明

- `crates/openjiuwen-py/python` 目录本批无改动(改动均在 `src/`),故 py 合并为一个 commit。
- 会话产物(`.claude/`、`.cursor/`、`docs/` 下的整理笔记)不在提交范围,由本地文件保留。
- 首条主路径(barge-cancel)由 `cargo build` 验证;Rust 侧测试需 `cargo test --test-threads=1`(既有静态状态隔离缺陷,非本次改动引入)。
