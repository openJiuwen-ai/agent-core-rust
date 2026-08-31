# 对齐 Java 重构:把 Rust duplex_ability_manager 拆出能力模块 + 补齐行为

## 目标

Java 侧 `DuplexAbilityManager` 已把 JSON / A2A / MCP 能力逻辑拆到
`core/duplexagent/ability/` 的 4 个类。Rust 侧 `duplex_ability_manager.rs`(1483 行)
仍是单体,且行为与 Java 有 gap。本计划把它拆成 Java 对应的能力模块,并补齐缺失行为。
**约束:所有逻辑落在 Rust,JNI 只过数据(本文件全在 `openjiuwen-core`,本就满足)。

## 现状对照(子代理逐项比对结论)

| Java 能力文件 | Rust 现状 | 结论 |
|---|---|---|
| `ToolCallJsonSupport` | 分散在 `duplex_ability_manager.rs`:`unwrap_tool_result`(:875)/`format_tool_result_content`(:896)/`build_tool_message_content`(:910)/`error_entry`(:976) | **partial**,缺双编码参数展开、`normalizeToolCallsForHistory`、`stringifyRemoteResult`、独立 `buildErrorToolMessage` |
| `ToolInfoListSupport` | `dedupe_tool_infos_by_name`(:756)+`tool_info_schema_richness`(:1020) | **align**,但 Rust 最后 `sort_by(name)`(:773)而 Java 保留插入序 |
| `DuplexMcpToolAdapter` | `dispatch_with_kwargs`(:501)/`assemble_tool_kwargs`(:624)/`resolve_duplex_mcp_tool`(:677)/`invoke_resolved_tool`(:585)/`invoke_tool_direct`(:1001)/`get_tool_from_resource_mgr`(:986) | **align**,但缺 `resolve_task_client_capabilities`(Java `DuplexAbilityManager.java:435`) |
| `RemoteA2aToolExecutor` | `Ability::Agent` 走**非流式** `execute_single_tool_call`(:526);streaming A2A 被 defer 到 Java shell(`JniCallbackTool`),Rust 无生产调用点 | **missing**,需把流式 A2A 分支下沉 |

## 重构:抽模块(组织性,先做)

以 `crates/openjiuwen-core/src/duplexagent/ability/` 新建,`mod.rs` 导出:

1. **`tool_call_json_support.rs`** — 从当前 helper 迁移:
   - `unwrap_tool_result` / `format_tool_result_content` / `build_tool_message_content` / `value_to_str`
   - 新增:`unwrap_tool_args_json`(Java 3 层下落解码 `"\"{...}\""`)、
     `parse_tool_args_to_mutable_map`(基于它)、`normalize_tool_call_arguments_json`、
     `normalize_tool_calls_for_history`、`stringify_remote_result`、
     `build_error_tool_message(tool_call, msg) -> ToolMessage`
2. **`tool_info_list_support.rs`** — `dedupe_tool_infos_by_name` + `tool_info_schema_richness`。
   **行为:**去掉 `sort_by(name)`(改回插入序,对齐 Java `LinkedHashMap`);LLM tool 顺序需与 Java 一致。
   (当前有测试 `list_tool_info_sorted_distinct_names` 断言排序,需同步改断言为插入序。这是有意 deviance,已在计划中标记。)
3. **`duplex_mcp_tool_adapter.rs`** — 迁 `assemble_tool_kwargs` / `resolve_duplex_mcp_tool` /
   `resolve_mcp_tool_by_name` / `invoke_registered_tool` / `invoke_resolved_tool` /
   `invoke_tool_direct` / `get_tool_from_resource_mgr`。
   新增:`resolve_task_client_capabilities(tool_name, tag) -> Option<McpTaskClientCapabilities>`
   (走 `resolve_mcp_tool_by_name` → `resolve_duplex_mcp_tool` → `AsyncMcpClients.requireCapabilities` 等价物,
   接 Rust `McpTaskClientCapabilities`,不在 Java shell 实现)。
4. **`remote_a2a_tool_executor.rs`** — 新增:流式 A2A 分支。把 Java `RemoteA2aToolExecutor.execute` 下沉:
   - ability 解析出 `AgentCard` → 取 `A2aCapableRemoteAgent`(已存在于 `runner/remoteclient.rs:529` trait,
     但无生产调用点)→ `is_streaming_enabled()` → 走 `invoke_streaming`。
   - 参数:用 `tool_call_json_support::parse_tool_args_to_mutable_map`,
     `putIfAbsent("conversation_id", format!("{}:{}", session_id, tool_call_id))`(注意:这是 **Java 这个分支用的值**;
     现有 `apply_remote_agent_arg_defaults` 用 `build_child_conversation_id` 是另一种值,保留在非流式路径)。
   - 事件转发:`remote_tool_column_bridge::forward_host_event`(:163)+ `flush_final_output`(:267)
     (均已存在),配合 `RemoteToolStreamTracker`。
   - 结果:`stringify_remote_result` → `format_tool_result_content` → `ToolMessage`。
   - 错误:`build_error_tool_message` + `AgentToolExecutionError`。
   - **风险标记**:这是最大的一块,因为 streaming 在 Rust 无生产调用点,需确认 `invoke_streaming`
     的 trait/结构能在 manager 上下文驱动(跨引用 `AgentCard` → `A2aCapableRemoteAgent`)。若该 trait
     不能直接调用,需在 Rust 补一个 remoteclient 流式驱动(如同 Java 的 `invokeStreaming` + callback)。
     若实现在本计划范围内不可行,则保留 `Ability::Agent` 非流式 fallback 并把 streaming 作为独立后续(会在结果中注明)。

## 5. 收拢 `duplex_ability_manager.rs`

`dispatch_with_kwargs` 改为委托:Tool→`mcp_tool_adapter`,Agent→`remote_a2a_tool_executor`(流式),
其余回退到 `AbilityManager::execute_single_tool_call`。

## 验证

1. `cargo test -p openjiuwen-core` 相关(`duplex_ability_manager` 测试 + new modules),修复
   `list_tool_info_sorted_distinct_names` 变为插入序断言。
2. `cargo build -p openjiuwen-jni`(native 通过)。
3. `mvn install` rust jar → `~/.m2`。
4. `openjiuwen_demo -pl openjiuwen_demo -am compile`(rust 模式)通过。
5. 若做了 streaming 分支,demo 双跑对比 A2A tool 的 SSE 流式。

## 关键取舍(在计划中显式声明)

- **插入序 vs 排序**:改成插入序(Java 金标)。若 LLM 工具顺序在 demo 有影响,需要重跑验证。
- **streaming A2A 风险最高**:Port 或保留 fallback,取决于 `invoke_streaming` 能否在 Rust 上下文直接驱动;
  计划按「能就完整下沉,不能就显式保留非流式 + 标记后续」执行。
- **`resolve_task_client_capabilities`**:纯逻辑,补齐,不在 Java shell 实现。
