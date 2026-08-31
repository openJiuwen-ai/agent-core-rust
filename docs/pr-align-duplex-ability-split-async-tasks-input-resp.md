# 对齐 Java 内核:duplex ability 拆分 + async_tasks input_resp (Path C) rail

## 概述

本 PR 在 barge-cancel/后台委派主路径(见 `pr-align-java-kernel-barge-cancel.md`)之上,继续对齐 Rust `agent-core`(`crates/openjiuwen-core`)与 Java 内核(`openjiuwen_src`):把 `DuplexAbilityManager` 里混杂的 MCP 能力拆成独立的 `ability/` 模块,并补上 MCP 异步任务的 **input_resp (Path C)** 续答 rail,随后镜像到 JNI 的 Java 侧与 Rust 过桥层。全部 rebase 在 `origin/main` 之上,拆 3 个 commit。

| Commit | 范围 | 体量 |
|---|---|---|
| `91c5a27` | `crates/openjiuwen-core/src/**`(duplexagent + single_agent) | +1221 / -943(25 文件) |
| `a988dc4` | `crates/openjiuwen-jni/java/**`(duplexagent) | +51 / -7(3 文件) |
| `a3d2a83` | `crates/openjiuwen-jni/src/**` | 2 文件(过桥字段对齐) |

三个 commit 是一件事的三层:内核(91c5a27)先落地能力拆分与 rail;JNI Java 侧(a988dc4)做 API 形状镜像并移除占位告警;JNI Rust 过桥(a3d2a83)把会话/发布路径对齐成 delegation rails 需要的 `TaskScopedAgentSessionApi`。

---

## 核心:crates/openjiuwen-core/src(91c5a27)

### 1. `ability/` —— 把 MCP 能力从 manager 拆出来(4 新增 + 1 大幅改写)

对齐 Java 的 `DuplexAbilityManager` → `DuplexMcpToolAdapter` 组合关系(Java 侧由 manager 构建 adapter 并调用其 `executeSingleToolCall` / `resolveTaskClientCapabilities`)。

- **`ability/duplex_mcp_tool_adapter.rs`(新增,364 行)**:真正 MCP 适配器。持有 MCP 专属可变状态——`duplex_mcp_tool_cache`(按 tool card id 缓存 `AsyncMcpTool`,对应 Java `ConcurrentHashMap<String, AsyncMcpTool>`)、`mcp_async_task_result_sink`、`mcp_async_task_prompt_config`;并承载工具分发的整条 MCP 分支。能力注册表以 `&base` 按调用传入、不在结构体里存持有,避免自引用结构,也解开 adapter 对 manager 生命周期的依赖。
- **`ability/tool_info_list_support.rs`(新增)**:tool_info 去重。
- **`ability/tool_call_json_support.rs`(新增)**:tool_call JSON 与历史 replay 的构建,防止重复编码(双编码)。
- **`duplex_ability_manager.rs`(506 行 → 精简)**:manager 退化为组合 + 委派,不再内联 MCP 分支,MCP 逻辑全部下沉到 adapter。

### 2. `async_tasks/rails/` —— MCP input_resp (Path C) rail(新增 2 文件)

**`async_tasks/rails/mcp_input_resp_rail.rs`(新增,310 行)**:`McpInputRespRail`,priority 12(对齐 Java `setPriority(12)`)。这是 Java 内核唯一保留的 MCP input_resp 续答路径。两个 hook:

- **`before_model_call`**:仅在 delegate session(`session_id` 含 `PendingRemoteDelegationKeys::DELEGATE_SESSION_INFIX`)、该 session 有待续答任务(`McpPendingInputRegistry::has_waiting_for_session`)时触发。幂等地把 ephemeral 工具 `submit_mcp_input_resp` 塞进 tools;首次迭代(`llm_iteration == 1`)且恰好一条 open 时,按 `requested_schema` 生成 resume hint(`build_delegate_resume_hint`)以 system message 注入。
- **`before_tool_call`**:当模型真的调用了 `submit_mcp_input_resp`,按 `list_open_by_session_id` 的 open 数分流——`0`(无等待任务)、`1`(正常路由)、`>1`(多 open 拒接)。`1` 分支里:用 `parse_content_object` 解析 `content`,用 `missing_required_keys` 校验请求 schema 必填项,缺字段则拒;否则组 input_resp 调 `try_complete_pending` 把回复送回等待中的 MCP 任务。
- 所有收尾(成功结果 / 拒绝原因)都通过 `_skip_tool` + 合成的 tool result/message **staged 回 `rail_writeback`**,而不是真的走工具分发。

**`async_tasks/rails/mod.rs`(新增)** + `async_tasks/mod.rs` 挂出模块。

### 3. input_resp util / registry / rail 短路配套

- **`input/mcp_input_resp_json_util.rs`** 新增两个镜像 Java 的工具函数:`parse_content_object`(content 既可为 object 也可为 JSON string)、`missing_required_keys`(按 schema 的 `required` 列表求缺失键;schema 无 `required` 时回退取第一个 property 键)。
- **`input/mcp_pending_input_registry.rs`** 新增 `list_open_by_session_id`(镜像 Java `listOpenBySessionId`):取该 session 所有未完成 pending 条目,供 rail 判断 0 / 1 / >1。
- **`single_agent/rail.rs`** 的 `RailExecutor` 在跑工具体之前检查 `ctx.extra["_skip_tool"]`,为真则 fire after rail 并返回 `Skipped`(镜像 Java `railedExecuteSingleToolCall` 读 `ctx.getExtra().get("_skip_tool")`)。这是 Path C 短路的基础——before rail 存下短路标记,工具体被合成结果替换,返回由调用方的 `Skipped` 处理承接。
- **`input/mcp_pending_input_registry.rs` / `mcp_input_resp_json_util.rs`** 恢复 input_resp short-circuit 及 util 解析,对齐上游 A2A 侧改动。

### 4. async_tasks / react / scheduler / delegation 对齐 java 内核(多处修改)

`api/mcp_async_task_prompt_config.rs`、`progress/mcp_async_task_progress_event_publisher.rs`、`runner/*`(`mcp_async_task_context.rs` 128 行删减、`mcp_async_task_prompt_builder.rs` 230 行删减、`mcp_async_task_runner.rs`)、`base/duplex_controller_api.rs`、`duplex_controller.rs`、`delegation/background_delegation_event_publisher.rs`、`react/*`、`scheduler/duplex_task_scheduler.rs`、`schema/react_round_context.rs` 等按 Java 内核收紧字段/时序。`react_controller_agent.rs` 的 `configure_shared` 在 `enable_mcp_input_resp` 为真时安装 `McpInputRespRail`(逻辑在 rust core,JNI 仅转发 flag)。

---

## JNI Java 侧镜像(91c5a27 之后,a988dc4)

> 注意:本 commit 的 message 提到「新增 async/api/*」,但**实际 diff 只改了 3 个文件**——Java 的 `async/api/*`(`McpAsyncTaskContracts/Operations/ProgressPayload/…`)与 `JniMcpAsyncTaskResultSinkBridge` 在此前的 commit 里已存在于树中,本次并未新增。下面按真实 diff 记录。

- **`async/rails/McpInputRespRail.java`(新增,40 行)**:thin-shell 占位。构造器 `setPriority(12)`,三个 hook 均 no-op,注释写明「行为在 rust core,本类仅让 `DuplexDelegationRails.forMcpInputResp()` 保持 gold kernel 的公开 API 形状」。
- **`DuplexDelegationRails.java`**:新增 `forMcpInputResp()` 返回 `new McpInputRespRail()`(由 rust core 在 `enableMcpInputResp` 为真时安装)。
- **`DuplexReActAgent.java`**:删除 bootstrap 处的告警——「enableMcpInputResp=true but McpInputRespRail is not available on the rust/JNI path」。此前 rail 未过桥,该告警防止配置被静默忽略;现在 rail 已接入,不再需要。

---

## JNI Rust 过桥对齐(91c5a27 之后,a3d2a83)

- **`src/duplex_react_agent.rs`**:
  - 引入 `TaskScopedAgentSessionApi`;
  - `duplex_native_execute_tools` 构造 `AgentCallbackContext` 时,`session` 字段由 `s as &dyn SessionRef` 改为 `s.get_inner() as &dyn SessionRef`;
  - `duplex_session_for_publish` 返回类型由 `AgentSessionApi` 改为 `Arc<TaskScopedAgentSessionApi>`(用 `from_inner` 包住新建会话)。
- **`src/jni_callback_rail.rs`**:把 `mcp_progress` 字段从直接插入原始值改为 `mcp.to_notify_map()`,与 Java 内核(Java 侧 `RemoteDelegationProgressPayload` 的 notify map 结构)逐字段对齐。

这两处让过桥侧的「发布/session」与 delegation rails / rail_writeback 期望的会话类型一致。

---

## 说明

- 基准仍是 `Jiuwen-BBP/openjiuwen_src` + `openjiuwen_extension` 为唯一参照。
- Path C rail 的行为(注入 `submit_mcp_input_resp`、路由回等待中的 MCP 任务、校验 requestedSchema、缺失/多 open 拒接)全部在 rust core;Java thin-shell 只保留 API 形状,不承载逻辑。
- Rust 侧测试需 `cargo test --test-threads=1`(既有静态状态隔离缺陷,非本次改动引入)。
- 会话产物(`.claude/`、`.cursor/`)不在提交范围。
