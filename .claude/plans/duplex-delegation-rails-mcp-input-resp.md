# 对齐 DuplexDelegationRails / MCP Path A/B/C → 只保留 Path C

## 背景

`DuplexDelegationRails.java` 是双工内置 delegation rail 的**工厂门脸**。真正逻辑在它创建的 rails。
用户确认:**Java 现已只保留一条 MCP input_resp 路径 —— Path C**(虚拟工具 `submit_mcp_input_resp`)。
Path A(模型吐纯文本 JSON `input_resp`)与 Path B(重调原工具带 `input_resp`)已在 Java 删除。
Rust 侧仍保留 **Path A → Path B fallback**,且 Path C 标记「not implemented」。

目标:让 Rust 与 Java 一致 —— **删除 A/B,实现唯一 Path C,并让 `enableMcpInputResp=true` 真正装轨**。

## 已核实的现状(子代理逐文件确认)

- **Java**:`McpInputRespRail.java` 只走 Path C;`McpAsyncTaskRunner` 无 `requestLlmRoundForInput*`;全库无 `path_a/path_b` 引用。
- **Rust**(要改):
  - `mcp_async_task_context.rs`: `request_llm_round_for_input`(:405), `request_llm_round_for_input_path_b`(:429), `build_input_required_template`(:455);`MCP_INPUT_PATH_A/B/C`(:74-78);`META_MCP_INPUT_PATH`(:72) 及 `request_llm_round_internal`(:482) 里的写入。`META_MCP_INPUT_PATH` 无消费者。
  - `mcp_async_task_runner.rs`: `handle_input_required` 的 `Path A→Path B` 块(:292-363);`INPUT_TIMEOUT_MS`(:79)。
  - `mcp_async_task_prompt_builder.rs`: `build_input_required_prompt`(:60)、`build_input_required_path_b_prompt`(:77) 及 A/B 专用 helper。`build_delegate_resume_hint`(:19) 是 Path C,保留。
  - `mcp_async_task_prompt_config.rs`: `input_required_template` / `input_required_path_b_template` 及默认模板;`delegate_resume_hint_template` 保留,默认文案里的「Path A 示例」去掉。
  - `async_mcp_tool.rs`: `maybe_invoke_async_task` 的「input_resp short-circuit」(:279-303) 是 Path B,删;`async_placeholder`(:515) 保留。
  - `mcp_input_resp_json_util.rs`: `parse_root_input_resp`(:31)、`parse_input_resp_from_tool_args`(:48) 无生产调用(Path A/B),删;`try_complete_pending`/`validate_and_extract_content`/`extract_content`/`build_example_content_json`/`string_field` 保留供 Path C。

## 关键架构约束(Path C 在 Rust 的真正难点)

Rust `AgentRail` hook 签名是 `&self, &AgentCallbackContext`(**不可变**),不能像 Java 那样在
`beforeModelCall` 里 `inputs.setTools(...)` / `inputs.setMessages(...)`。因此:

- **注入 hint + 临时 `submit_mcp_input_resp` ToolInfo** 需走「staged writeback」模式(`rail_writeback`),
  类似现有 `apply_model_call_force_finish`;扩一个「model-call 注入 tools/messages」的槽,host loop 在
  `BeforeModelCall` 后应用。
- **`_skip_tool` 在 Rust 未被 honored**。`run_single_tool_call` 在 `finally` 里清了
  `SKIP_TOOL_EXTRA_KEY` 却从不读。Java `DuplexAbilityManager.railedExecuteSingleToolCall` 在 rail 体内检查
  `_skip_tool` 短路为 `ToolExecutionEntry(inputs.getToolResult(), inputs.getToolMsg())`。Rust 必须补这个守卫。
- **`submit_mcp_input_resp` 当前不可调度**:不属于 Ability/Resource,`dispatch_with_kwargs` 落到 `error_entry`。装了 rail 后 `before_tool_call` 可拦截,但**拦截后仍需短路**,故 `_skip_tool` 守卫是前提。

## 实施步骤

### 1. 删除 Path A/B(Rust)
- `mcp_async_task_context.rs`:删 `request_llm_round_for_input` / `request_llm_round_for_input_path_b` /
  `build_input_required_template` / `MCP_INPUT_PATH_A|B|C` 常量 / `META_MCP_INPUT_PATH`;`request_llm_round_internal`
  去掉 `extra_frames` + `input_path` 参数与 `META_MCP_INPUT_PATH` 块(保留共享的
  `request_llm_round` 供 `complete/cancelled/failed`)。
- `mcp_async_task_runner.rs`:非委派 `handle_input_required` 块收敛为「register → `await_input_content` →
  `submit_task_result`」(对齐 Java `handleInputRequired` 与现委派分支);删 `INPUT_TIMEOUT_MS`。
- `mcp_async_task_prompt_builder.rs`:删 `build_input_required_prompt` / `build_input_required_path_b_prompt` /
  `build_input_resp_json_example` / `build_path_b_args_example` / `nested_args_example` / `resolve_schema`。
- `mcp_async_task_prompt_config.rs`:删 `input_required_template` / `input_required_path_b_template`;
  清默认里「Path A 示例」。
- `async_mcp_tool.rs`:删 `maybe_invoke_async_task` 的 input_resp short-circuit。
- `mcp_input_resp_json_util.rs`:删 `parse_root_input_resp` / `parse_input_resp_from_tool_args`。

### 2. 补齐 Path C 必备原语
- `mcp_pending_input_registry.rs`:加 `list_open_by_session_id(session_id) -> Vec<Arc<PendingMcpInput>>`
  (Java `listOpenBySessionId` + 0/多条 reject)。
- `mcp_input_resp_json_util.rs`:加 `parse_content_object(args) -> Option<Map>`、
  `missing_required_keys(schema, content) -> Vec<String>`。
- **Resume guard**:Java `tryCompletePending` 经 `McpPendingInputResumeGuard.validateResumeTarget(taskClient,
  mcpTaskId)` 拒绝不可达/terminal 任务。Rust `try_complete_pending` 现无 `taskClient` 参数,也没有 guard。
  补一个 `McpPendingInputResumeGuard`(或等价),把 `McpTaskClientCapabilities` 线程穿入 `try_complete_pending`。
- `task_client`:复用 `DuplexAbilityManager::resolve_task_client_capabilities`(:524) 取。

### 3. 新增 Rust `McpInputRespRail`(Path C)
在 `duplexagent/async_tasks/rails/`(或合适位置)新建对应 `McpInputRespRail`:
- `before_model_call`:仅委派 session;`McpPendingInputRegistry.has_waiting_for_session`;staged writeback
  注入 resume hint + 临时 `SUBMIT_MCP_INPUT_RESP_TOOL` ToolInfo(经新的 model-call writeback 槽)。
- `before_tool_call`:只处理 `submit_mcp_input_resp` 工具;`parse_content_object` / `missing_required_keys` /
  `list_open_by_session_id`(0/多条 reject);`try_complete_pending(session, client)`;成功则
  `_skip_tool=true` + toolResult + toolMsg(经 `rail_writeback`)。
- `after_tool_call`:校验 toolResult 的 `output` 含「已将用户回复送回 MCP 任务」;`DeferredA2aHandoffSettle::register`
  + `async_delegation_bridge` 刷新 + `McpAsyncTaskContext::refresh_delegation_a2a_task_id` +
  `ctx.request_force_finish`。

### 4. honor `_skip_tool` + 装轨
- `duplex_ability_manager.rs run_single_tool_call`:在 `BeforeToolCall` 后、dispatch 前读 `_skip_tool`,
  命中则短路返回 `ToolExecutionEntry(inputs.getToolResult(), inputs.getToolMsg())`(对齐 Java)。清理 `_skip_tool`
  的 `finally` 保留。
- `react_controller_agent.rs` / `DuplexControllerConfig`:当 `enable_mcp_input_resp` 为真时,**注册**
  `McpInputRespRail`(Rust 侧真正装轨)。
- JNI 薄壳 `DuplexReActAgent.applyStandardDelegationRails`(:412-418):删掉「只 warning」,改为真正
  `registerRail`;`DuplexDelegationRails.java`(JNI 树)加 `forMcpInputResp()` 返回
  `McpInputRespRail`(薄壳用)。

### 5. 验证
- `cargo test -p openjiuwen-core --no-run`(全测试可编译)。
- 相关单测:`mcp_async_task_runner` / `mcp_async_task_context` / `async_mcp_tool` /
  `mcp_pending_input_registry` / `mcp_input_resp_json_util` / `duplex_ability_manager`(单线程)。
- `cargo build -p openjiuwen-jni`。
- `mvn install` → `~/.m2`;`openjiuwen_demo -am compile`(rust 模式)。
- 运行回放:`enableMcpInputResp=true` 时确认 `submit_mcp_input_resp` 不再 `error_entry`,能完成 pending。

## 风险 / 取舍
- **rail 不可变**:the before_model_call 注入走 staged writeback,与现有模式一致,但需扩展 `rail_writeback`
  新增 model-call 槽(小但有结构影响)。
- **`submit_mcp_input_resp` 可调度性**:装了 rail 后该工具名仍不在 Ability;靠 `before_tool_call` 拦截 +
  `_skip_tool` 短路,不会落到 `error_entry`。这是与 Java 相同的「虚拟工具不注册 Ability,由 rail 拦截」语义。
- **删除 A/B 是行为收敛**:Rust 现有一条 A→B fallback 链会消失;若某调用方依赖 LLM 吐 JSON 的自动续答,
  该行为变更属预期(Java 已删)。
