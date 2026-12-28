from openpyxl import Workbook
from openpyxl.styles import Font, PatternFill, Alignment, Border, Side
from openpyxl.utils import get_column_letter

DOMAINS = [
    ("公共基础 / 消息 / Schema", "common, models(message/chunk/tool_call/usage)", "40-50", "15-20", "55-70", 9),
    ("Rail / Agent 回调 / 中断", "agents::rail, interrupt, ability", "30-40", "20-30", "50-70", 30),
    ("Session / Context", "AgentSessionApi, Session, ContextEngine, ModelContext, processor, token, 并发上下文", "45-60", "35-50", "80-110", 19),
    ("LLM / Model 协议与压缩", "ModelConfig, OpenAI client, SSE 解析, provider factory, DialogueCompressor", "35-45", "35-50", "70-95", 13),
    ("Controller", "Task/TaskStatus/Event/Output/Converter/TaskManager/Scheduler/Intent/EventHandler", "40-55", "45-65", "85-120", 17),
    ("Tool / MCP", "ToolCard, LocalFunction, McpServerConfig, McpClient/transport/task/reconnect/adapter", "45-60", "45-65", "90-125", 8),
    ("Workflow / Graph", "WorkflowCard, Workflow, components, conditions, loop, sub-workflow, streaming", "50-70", "55-80", "105-150", 2),
    ("A2A / Remote", "A2A client/server/card/task store/transformer/remote agent", "35-50", "35-50", "70-100", 0),
    ("DuplexAgent", "DuplexReActAgent/Controller/session loop, matcher, scheduler, delegation, async task, gated/cancel, stream/UA", "60-90", "70-100", "130-190", 7),
    ("Runner / Resource / Store / Checkpoint", "Runner, ResourceMgr, KV, Checkpoint", "30-45", "20-30", "50-75", 14),
]

ROWS = []

def add(domain, kind, point, api, status, existing, priority, note):
    ROWS.append([domain, kind, point, api, status, existing, priority, note])

# ---------------- 1. 公共基础 / 消息 / Schema ----------------
d = "公共基础 / 消息 / Schema"
add(d, "组件契约", "ToolCall 缺省值：type 默认 function，id 缺省为空", "ToolCall", "是",
    "core_schema_contract::tool_call_defaults_construction_and_json_round_trip", "P0", "已覆盖")
add(d, "组件契约", "ToolCall 字段 id/type/name/arguments/index 的构造与 JSON roundtrip", "ToolCall", "是",
    "core_schema_contract::tool_call_defaults_construction_and_json_round_trip", "P0", "已覆盖")
add(d, "组件契约", "ToolMessage role=tool、tool_call_id、name、content 的 JSON 字段", "ToolMessage", "是",
    "core_schema_contract::tool_message_and_assistant_message_use_expected_json_fields", "P0", "已覆盖")
add(d, "组件契约", "AssistantMessage tool_calls / finish_reason / reasoning_content / parser_content 序列化", "AssistantMessage", "是",
    "core_schema_contract::tool_message_and_assistant_message_use_expected_json_fields", "P0", "已覆盖")
add(d, "组件契约", "UserMessage role/name/content 字段与命名用户", "UserMessage", "是",
    "core_schema_contract::tool_message_and_assistant_message_use_expected_json_fields", "P0", "已覆盖")
add(d, "组件契约", "BaseMessage 通用字段 role/content/name/tool_call_id/tool_calls/reasoning_content/metadata", "BaseMessage", "部分",
    "core_scenario_llm_protocol::invoke_should_send_openai_request_and_parse_response_fields", "P1", "缺少专门的 serde 缺省/未知字段契约用例")
add(d, "组件契约", "AssistantMessageChunk content 合并与空 content 保持", "AssistantMessageChunk::add", "是",
    "core_schema_contract::chunk_merge_concatenates_content_and_reasoning_and_keeps_metadata_precedence", "P0", "已覆盖")
add(d, "组件契约", "AssistantMessageChunk reasoning_content 合并规则", "AssistantMessageChunk::add", "是",
    "core_schema_contract::chunk_merge_concatenates_content_and_reasoning_and_keeps_metadata_precedence", "P0", "已按 Rust 实际拼接语义覆盖")
add(d, "组件契约", "AssistantMessageChunk finish_reason/parser_content/usage_metadata 优先级", "AssistantMessageChunk::add", "是",
    "core_schema_contract::chunk_merge_concatenates_content_and_reasoning_and_keeps_metadata_precedence", "P1", "已覆盖")
add(d, "组件契约", "ToolCall 分片按 index 合并参数/id/name", "AssistantMessageChunk::add", "是",
    "core_schema_contract::chunk_merge_appends_tool_call_fragments_by_index", "P0", "已覆盖")
add(d, "组件契约", "多 ToolCall 槽位保持与按 index 更新", "AssistantMessageChunk::add", "是",
    "core_schema_contract::chunk_merge_keeps_distinct_tool_calls_and_merges_by_index", "P0", "已覆盖")
add(d, "组件契约", "纯 arguments 分片无 index 的 fallback 合并", "AssistantMessageChunk::add", "是",
    "core_schema_contract::chunk_merge_falls_back_for_pure_arguments_fragment", "P1", "已覆盖单槽位 fallback")
add(d, "功能场景", "多工具交错分片 + 无 index fallback 的完整合并（当前 slot 0 行为）", "AssistantMessageChunk::add", "是",
    "core_scenario_schema_streaming::multiple_interleaved_chunks_merge_no_index_fallback_into_slot_zero", "P1", "按当前 Rust slot0 行为断言")
add(d, "功能场景", "OpenAI 嵌套 tool_calls 响应解析为扁平 ToolCall + UsageMetadata/cached tokens", "OpenAIModelClient::invoke", "是",
    "core_scenario_llm_protocol::invoke_should_send_openai_request_and_parse_response_fields", "P0", "已覆盖")
add(d, "功能场景", "OpenAI SSE 解析 reasoning/content/tool_call arguments/usage/finish_reason", "OpenAIModelClient::stream", "是",
    "core_scenario_llm_protocol::stream_should_parse_sse_content_reasoning_tool_call_arguments_and_usage", "P0", "已覆盖")
add(d, "功能场景", "UTF-8 字符跨 transport chunk 拆分的解码行为", "OpenAIModelClient::stream", "是",
    "ext_model_http_parsing::utf8_character_split_across_chunks_is_lossy_decoded", "P2", "已按 Rust 有损解码行为断言，非期望契约")
add(d, "功能场景", "畸形 SSE data 行的处理行为", "OpenAIModelClient::stream", "是",
    "ext_model_http_parsing::malformed_sse_frame_is_silently_ignored", "P2", "已按 Rust 静默忽略行为断言")
add(d, "功能场景", "空 choices 响应报错 No choices", "OpenAIModelClient::invoke", "是",
    "ext_model_http_parsing::unary_response_without_choices_should_error", "P1", "已覆盖")
add(d, "功能场景", "Schema/Chunk 元数据字段扩展时 parser_content/usage 透传", "AssistantMessageChunk", "部分",
    "core_schema_contract::chunk_merge_concatenates_content_and_reasoning_and_keeps_metadata_precedence", "P2", "仅基本字段，缺少 null/非对象 parser_content 边界")

# ---------------- 2. Rail / Agent 回调 / 中断 ----------------
d = "Rail / Agent 回调 / 中断"
add(d, "组件契约", "RetryRequest 负数 delay clamp 到 0，consume 后清空", "AgentCallbackContext", "是",
    "core_rail_contract::retry_request_clamps_negative_delay_and_consume_clears", "P0", "已覆盖")
add(d, "组件契约", "ForceFinishRequest 保留 payload 且只能 consume 一次", "AgentCallbackContext", "是",
    "core_rail_contract::force_finish_request_preserves_payload_and_consumes_once", "P0", "已覆盖")
add(d, "组件契约", "SteeringQueue bind/push/drain/clear 与未绑定忽略", "SteeringQueue / AgentCallbackContext", "否",
    "", "P1", "SteeringQueue 未从 agents::rail 公开导出")
add(d, "组件契约", "lifecycle before/after 执行与 inputs 恢复", "AgentCallbackContext::lifecycle", "是",
    "core_rail_contract::lifecycle_fires_before_and_after_and_keeps_inputs", "P0", "已覆盖")
add(d, "组件契约", "lifecycle body 返回错误时 after 仍触发、inputs 恢复", "AgentCallbackContext::lifecycle", "是",
    "core_rail_contract::lifecycle_fires_after_and_keeps_inputs_when_body_returns_error_value", "P1", "已覆盖")
add(d, "组件契约", "fire 设置 event 并委托 firer；无 firer 仅更新 event", "AgentCallbackContext::fire", "是",
    "core_rail_contract::fire_sets_event_and_delegates_or_ignores_non_firer", "P0", "已覆盖")
add(d, "组件契约", "RailExecutor 正常执行 body 并触发 before/after", "RailExecutor::execute", "是",
    "core_rail_contract::rail_executor_runs_body_and_fires_before_after", "P0", "已覆盖")
add(d, "组件契约", "RailExecutor before 阶段 force-finish 时跳过 body 并触发 after", "RailExecutor::execute", "是",
    "core_rail_contract::rail_executor_force_finish_skips_body", "P0", "已覆盖")
add(d, "组件契约", "RailExecutor on_model_exception 请求 retry 时重试并成功", "RailExecutor::execute", "是",
    "core_rail_contract::rail_executor_retries_when_on_exception_requests_retry", "P0", "已覆盖")
add(d, "组件契约", "RailExecutor 无 retry 时错误向上传播且 after 仍触发", "RailExecutor::execute", "是",
    "core_rail_contract::rail_executor_propagates_error_when_no_retry", "P0", "已覆盖")
add(d, "组件契约", "RailExecutor invoke 阶段异常路径保留错误并触发 after", "RailExecutor::execute", "是",
    "core_rail_contract::rail_executor_preserves_invoke_error_before_firing_after", "P1", "已覆盖")
add(d, "功能场景", "多 Rail 按 priority 降序执行", "AgentRail::priority", "是",
    "core_scenario_rail_lifecycle::rail_priority_should_execute_higher_priority_first", "P0", "已覆盖")
add(d, "功能场景", "Rail 声明工具自动注册，unregister 后移除", "AgentRail::tools/tool_instances", "是",
    "core_scenario_rail_lifecycle::rail_tools_should_auto_register_on_register_and_remove_on_unregister", "P0", "已覆盖")
add(d, "功能场景", "模型异常 Rail 请求 retry，ReAct 重试模型调用并成功", "AgentRail::on_model_exception", "是",
    "core_scenario_rail_lifecycle::model_exception_rail_retry_should_retry_model_call_and_succeed", "P0", "已覆盖")
add(d, "功能场景", "工具异常 Rail 触发 on_tool_exception（当前不消费 retry）", "AgentRail::on_tool_exception", "是",
    "core_scenario_rail_lifecycle::tool_exception_rail_retry_is_not_consumed_by_react", "P1", "按 Rust 当前不重试行为断言")
add(d, "功能场景", "afterInvoke 可见 query/conversation_id/result", "AgentRail::after_invoke", "是",
    "core_scenario_rail_lifecycle::after_invoke_should_see_invoke_inputs_and_result", "P0", "已覆盖")
add(d, "功能场景", "beforeToolCall 写入 tool_result 跳过真实工具并回传合成结果", "AgentRail::before_tool_call", "是",
    "core_scenario_rail_lifecycle::before_tool_call_rail_should_skip_tool_execution_and_return_synthetic_result", "P0", "已覆盖")
add(d, "功能场景", "beforeInvoke force-finish 短路模型与工具执行", "AgentRail::before_invoke", "是",
    "core_scenario_context_rail::force_finish_should_bypass_model_and_tool_execution", "P0", "已覆盖")
add(d, "功能场景", "Rail 生命周期事件顺序 beforeInvoke→beforeModel→afterModel→afterInvoke", "AgentRail hooks", "是",
    "core_scenario_context_rail::rail_lifecycle_hooks_should_run_in_expected_order", "P0", "已覆盖")
add(d, "功能场景", "beforeToolCall 改写工具参数并被工具收到", "AgentRail::before_tool_call", "是",
    "core_scenario_context_rail::rail_before_tool_call_should_rewrite_tool_arguments", "P0", "已覆盖")
add(d, "功能场景", "工具 interrupt → interaction output → InteractiveInput resume", "AgentRail / InterruptRequest / Session", "否",
    "", "P1", "Rust 公开面缺少 Java harness 的 BaseInterruptRail/InterruptDecision 等价契约")
add(d, "功能场景", "多个工具同时 interrupt，各自独立 resume", "Interrupt/Interaction", "否",
    "", "P2", "同上，依赖内部中断 rail")
add(d, "功能场景", "interrupt 后字符串 shorthand 恢复", "Interrupt/Interaction", "否",
    "", "P2", "未迁移")
add(d, "组件契约", "AbilityManager 注册 ToolCard/AgentCard、list_tool_info、remove", "BaseAbilityManager", "是",
    "core_scenario_session_controller_mcp::ability_manager_should_register_abilities_and_return_entry_for_missing_tool", "P0", "已覆盖")
add(d, "功能场景", "AbilityManager 缺失工具返回错误 ToolMessage 而不 panic", "AbilityManager::execute", "是",
    "core_scenario_session_controller_mcp::ability_manager_should_register_abilities_and_return_entry_for_missing_tool", "P0", "已覆盖")
add(d, "功能场景", "AbilityManager 直接调用 MCP server 名返回 tool not found（当前行为）", "AbilityManager::execute", "是",
    "core_scenario_session_controller_mcp::ability_manager_returns_tool_not_found_for_mcp_server_name_and_prefers_tool_routing", "P1", "按 Rust 当前行为断言")
add(d, "功能场景", "AbilityManager 按名称优先路由到同名 ToolCard", "BaseAbilityManager", "是",
    "core_scenario_session_controller_mcp::ability_manager_returns_tool_not_found_for_mcp_server_name_and_prefers_tool_routing", "P1", "已覆盖")
add(d, "功能场景", "AbilityManager 子 AgentCard / WorkflowCard 路由到 Runner", "AbilityManager", "否",
    "", "P1", "Rust BaseAbilityManager 仅工具分支可用，Agent/Workflow 路由未实现/未公开")

# ---------------- 3. Session / Context ----------------
d = "Session / Context"
add(d, "组件契约", "AgentSessionApi 构造：自动 id、envs 读取、missing 默认值、get_inner 非空", "AgentSessionApi", "是",
    "core_session_contract::constructor_keeps_id_envs_and_uses_defaults", "P0", "已覆盖")
add(d, "组件契约", "AgentSessionApi 显式 id / StreamMode 构造 / create", "AgentSessionApi", "是",
    "core_session_contract::constructor_keeps_id_envs_and_uses_defaults", "P0", "已覆盖")
add(d, "组件契约", "Session state update 顶层覆盖、get_state、dump_state", "SessionState", "是",
    "core_session_contract::state_update_replaces_top_level_keys_and_dump_contains_result", "P1", "按 Rust 覆盖语义断言；未测深合并/null 删除")
add(d, "组件契约", "preRun/postRun CAS 幂等", "AgentSessionApi", "是",
    "core_session_contract::pre_run_post_run_are_idempotent_and_stream_yields_written_items", "P0", "已覆盖")
add(d, "组件契约", "writeCustomStream 默认输出为 custom OutputSchema", "AgentSessionApi", "是",
    "core_session_contract::write_custom_stream_produces_output_schema_when_no_custom_writer", "P0", "已覆盖")
add(d, "组件契约", "streamOutput/collect 读取已写帧 + createWorkflowSession", "AgentSessionApi", "是",
    "core_session_contract::stream_output_delivers_written_items_and_workflow_session_is_created", "P0", "已覆盖")
add(d, "组件契约", "resetRunState 清除 pre/post 标记", "AgentSessionApi", "是",
    "core_session_contract::pre_run_post_run_are_idempotent_and_stream_yields_written_items", "P1", "已覆盖")
add(d, "组件契约", "ContextEngine create_context 按 session 缓存/隔离", "ContextEngine", "是",
    "core_context_contract::create_context_caches_per_session_and_separates_sessions", "P0", "已覆盖")
add(d, "组件契约", "ModelContext 默认 context_id / set_context_id", "ModelContext", "是",
    "core_context_contract::model_context_uses_default_id_and_explicit_id_is_kept", "P1", "已覆盖")
add(d, "组件契约", "set_messages 历史消息初始化与 role 顺序", "ModelContext", "是",
    "core_context_contract::history_messages_seed_context", "P0", "已覆盖")
add(d, "组件契约", "addMessages/getMessages(size)/popMessages/setMessages/clearMessages", "ModelContext", "是",
    "core_context_contract::add_get_set_pop_and_clear_messages", "P0", "已覆盖")
add(d, "组件契约", "size=0 查询/pop 为空 no-op；负 size 不可表示", "ModelContext", "是",
    "core_context_contract::zero_message_sizes_are_empty_and_no_ops", "P1", "已覆盖")
add(d, "组件契约", "clear_context 只清目标 session，missing session no-op", "ContextEngine", "是",
    "core_context_contract::clear_context_removes_only_the_target_session", "P0", "已覆盖")
add(d, "组件契约", "get_context_window 系统消息+历史消息拼接与窗口统计", "ModelContext", "是",
    "core_context_contract::context_window_stats_and_metadata_are_available", "P0", "已覆盖")
add(d, "组件契约", "window_size=0 / dialogue_round=0 非法参数拒绝", "ModelContext", "是",
    "core_context_contract::context_window_rejects_zero_window_size; core_context_contract::context_window_rejects_zero_dialogue_round", "P1", "已覆盖 panic")
add(d, "功能场景", "ContextStats token 统计计数（total/user/assistant/tool）", "ContextWindow/statistic", "是",
    "core_scenario_session_controller_mcp::context_token_counter_should_fallback_and_window_should_include_system_and_user_messages", "P0", "已覆盖")
add(d, "组件契约", "TokenCounter 缺失/估算回退", "ModelContext::token_counter", "是",
    "core_scenario_session_controller_mcp::context_token_counter_should_fallback_and_window_should_include_system_and_user_messages", "P1", "已覆盖")
add(d, "功能场景", "并发创建同一 session 共享同一个缓存 context", "ContextEngine", "是",
    "ext_concurrent_context::concurrent_creators_for_same_session_share_one_context", "P1", "已覆盖")
add(d, "功能场景", "后台 context churn 不影响前台 context", "ContextEngine", "是",
    "ext_concurrent_context::background_context_churn_should_not_remove_foreground_context", "P1", "已覆盖")
add(d, "功能场景", "多 session context 消息隔离与清理", "ContextEngine/ModelContext", "是",
    "core_scenario_context_rail::context_messages_should_be_isolated_per_session_and_support_cleanup", "P0", "已覆盖")
add(d, "功能场景", "MessageOffloader 压缩大工具结果，下一次模型调用看到 offload 标记", "MessageOffloader", "是",
    "core_scenario_context_compression::message_offloader_should_shrink_tool_result_before_next_model_call", "P0", "已覆盖")
add(d, "功能场景", "ToolResultBudgetProcessor 将超大工具结果替换为 <persisted-output> + OFFLOAD marker", "ToolResultBudgetProcessor", "是",
    "core_scenario_context_compression::tool_result_budget_processor_should_replace_oversized_tool_result_in_context", "P0", "已覆盖")
add(d, "组件契约", "MessageSummaryOffloader config 校验 keep >= threshold（当前接受）", "MessageSummaryOffloader", "是",
    "core_scenario_context_rail::summary_offloader_currently_accepts_keep_greater_or_equal_threshold", "P2", "按 Rust 当前行为断言，非期望契约")
add(d, "功能场景", "Offloaded tool message 通过 reloaderTool 恢复原内容", "ModelContext reloader", "否",
    "", "P1", "Rust 无公开 reloaderTool，只有 get_offloaded_messages(handle)")
add(d, "功能场景", "DialogueCompressor 调用 HTTP model 摘要并替换为 [DIALOGUE_MEMORY_BLOCK]", "DialogueCompressor", "是",
    "core_scenario_llm_compression::dialogue_compressor_should_summarize_completed_round_through_http_model", "P0", "已覆盖")
add(d, "功能场景", "ContextEngine save_contexts/recover_context 显式持久化与恢复", "ContextEngine", "部分",
    "core_scenario_interrupt_session::checkpoint_restore_should_continue_same_session_and_isolate_other_sessions", "P1", "仅通过 ReAct 流式恢复间接覆盖，未测 state map/自定义 checkpointer")

# ---------------- 4. LLM / Model 协议与压缩 ----------------
d = "LLM / Model 协议与压缩"
add(d, "组件契约", "ModelClientConfig 默认值、provider 校验、api_key/api_base 必填", "ModelClientConfig/OpenAIModelClient::new", "否",
    "", "P0", "缺少直接配置校验用例")
add(d, "组件契约", "ModelRequestConfig 默认值、per-call override 合并", "ModelRequestConfig", "是",
    "core_scenario_llm_protocol::invoke_should_send_openai_request_and_parse_response_fields", "P0", "已覆盖 max_tokens/temperature/top_p 合并")
add(d, "功能场景", "OpenAI invoke 发送 POST /chat/completions、Authorization/Content-Type、model/messages/max_tokens", "OpenAIModelClient::invoke", "是",
    "core_scenario_llm_protocol::invoke_should_send_openai_request_and_parse_response_fields", "P0", "已覆盖")
add(d, "功能场景", "OpenAI invoke 解析 content/reasoning_content/finish_reason/tool_calls/usage/cache_tokens", "OpenAIModelClient::invoke", "是",
    "core_scenario_llm_protocol::invoke_should_send_openai_request_and_parse_response_fields", "P0", "已覆盖")
add(d, "功能场景", "SSE stream 解析 content/reasoning_content/tool_call 分片/arguments/usage/finish_reason", "OpenAIModelClient::stream", "是",
    "core_scenario_llm_protocol::stream_should_parse_sse_content_reasoning_tool_call_arguments_and_usage; core_scenario_llm_protocol::http_error_should_be_converted_to_error_with_status_code_and_body", "P0", "已覆盖")
add(d, "功能场景", "SSE 工具调用多段 arguments 合并、content 空白保留、usage 10/5/15", "OpenAIModelClient::stream", "是",
    "ext_model_sse::real_http_sse_should_merge_tool_call_fragments_preserve_whitespace_and_parse_usage", "P0", "已覆盖")
add(d, "组件契约", "自定义 HTTP headers 透传（X-Trace）与 Authorization", "ModelClientConfig.headers", "是",
    "ext_model_sse::real_http_sse_should_merge_tool_call_fragments_preserve_whitespace_and_parse_usage", "P1", "已覆盖")
add(d, "功能场景", "HTTP 500 invoke 错误映射 status/body", "OpenAIModelClient::invoke", "是",
    "core_scenario_llm_protocol::http_error_should_be_converted_to_error_with_status_code_and_body", "P0", "已覆盖")
add(d, "功能场景", "HTTP 503 stream 错误映射 status/body", "OpenAIModelClient::stream", "是",
    "core_scenario_llm_protocol::stream_http_error_should_be_converted_to_error; ext_model_sse::real_http_stream_http_error_should_raise_error_with_status", "P0", "已覆盖")
add(d, "功能场景", "自定义 ModelClientFactory 注册后 Model::new 走 provider HTTP invoke/stream", "ModelClientFactory/Model::new", "是",
    "ext_model_factory::framework_factory_should_wire_provider_client_through_model_invoke_and_stream", "P0", "已覆盖")
add(d, "功能场景", "自定义 Factory 路径 HTTP 503 错误传播", "ModelClientFactory/Model::new", "是",
    "ext_model_factory::framework_factory_should_propagate_http_error", "P1", "已覆盖")
add(d, "功能场景", "ModelCallIdContext bind/reuse/set/trim/blank clear/ensureBound", "ModelCallIdContext", "是",
    "ext_model_call_id::call_id_should_bind_reuse_generate_and_clear", "P1", "已覆盖")
add(d, "功能场景", "LlmTaskScope background_completion_round 绑定/清理", "react_round_context", "是",
    "ext_model_call_id::call_id_should_bind_reuse_generate_and_clear", "P2", "已覆盖")
add(d, "功能场景", "DialogueCompressor 通过 HTTP model 返回 blocks JSON 并替换历史", "DialogueCompressor", "是",
    "core_scenario_llm_compression::dialogue_compressor_should_summarize_completed_round_through_http_model", "P0", "已覆盖")
add(d, "功能场景", "未知 provider / provider 注册为空等错误校验", "ModelClientFactory", "否",
    "", "P2", "未覆盖 provider 异常注册")
add(d, "功能场景", "流式 idleTimeout 超时", "ModelHttpEngine idleTimeout", "否",
    "", "P2", "Rust OpenAIModelClient 无独立 idleTimeout API")
add(d, "功能场景", "流式取消/取消后迟到回调", "ModelHttpEngine cancellation", "否",
    "", "P2", "无 JdkModelHttpEngine cancellation API")
add(d, "功能场景", "UTF-8 跨 chunk、畸形 SSE、无 choices 响应解析边界", "OpenAIModelClient", "是",
    "ext_model_http_parsing::utf8_character_split_across_chunks_is_lossy_decoded; ext_model_http_parsing::malformed_sse_frame_is_silently_ignored; ext_model_http_parsing::unary_response_without_choices_should_error", "P1", "已按 Rust 当前行为覆盖")

# ---------------- 5. Controller ----------------
d = "Controller"
add(d, "组件契约", "Task 三参构造 trim、默认 priority=1、status=Submitted、outputs 空、validate 通过", "Task", "是",
    "core_controller_contract::task_constructor_trims_fields_and_uses_defaults", "P0", "已覆盖")
add(d, "组件契约", "Task validate 拒绝空白 session/task/type", "Task", "是",
    "core_controller_contract::task_validate_rejects_invalid_fields", "P0", "已覆盖")
add(d, "组件契约", "Task validate 校验 priority<0、parent 自引用、FAILED 需 error_message、INPUT_REQUIRED 需 input_required_fields", "Task", "是",
    "core_controller_contract::task_validate_rejects_invalid_fields", "P0", "已覆盖")
add(d, "组件契约", "Task clone 深拷贝 + serde JSON roundtrip 字段保持", "Task", "是",
    "core_controller_contract::task_clone_is_deep_and_json_round_trip_preserves_fields", "P1", "已覆盖")
add(d, "组件契约", "TaskStatus 全枚举 value 映射、未知值返回 None、serde kebab-case", "TaskStatus", "是",
    "core_controller_contract::task_status_and_event_type_value_mapping", "P0", "已覆盖")
add(d, "组件契约", "EventType 枚举 value 映射与未知值", "EventType", "是",
    "core_controller_contract::task_status_and_event_type_value_mapping", "P0", "已覆盖")
add(d, "组件契约", "InputEvent.from_user_input 支持 String / Map，拒绝数字", "InputEvent", "是",
    "core_controller_contract::input_event_from_user_input_handles_supported_types", "P0", "已覆盖")
add(d, "组件契约", "InputEvent DataFrame type=text/json 与数据保持", "InputEvent/DataFrame", "是",
    "core_controller_contract::input_event_from_user_input_handles_supported_types", "P0", "已覆盖")
add(d, "组件契约", "ControllerOutputChunk type/index/last_chunk/controller_payload 一致", "ControllerOutputChunk", "是",
    "core_controller_contract::controller_output_chunk_and_payload_stay_in_sync", "P0", "已覆盖")
add(d, "组件契约", "ControllerOutputChunk.to_output_schema/from_output_schema roundtrip", "ControllerOutputChunk", "是",
    "core_controller_contract::controller_output_chunk_and_payload_stay_in_sync", "P1", "已覆盖")
add(d, "组件契约", "ControllerOutputPayload task_completion/task_failed/task_interaction/all_tasks_processed 构造", "ControllerOutputPayload", "部分",
    "ext_controller_converter::task_completion_should_extract_json_and_text_frames; ext_controller_converter::task_failure_should_merge_json_fields_and_force_error_type", "P1", "payload 自身构造仅部分覆盖")
add(d, "组件契约", "ControllerOutputConverter.null output 拒绝", "ControllerOutputConverter", "是",
    "ext_controller_converter::null_output_should_be_rejected", "P0", "已覆盖")
add(d, "功能场景", "ControllerOutputConverter 直接 map output 默认 result_type=answer", "ControllerOutputConverter", "是",
    "ext_controller_converter::direct_map_should_default_result_type_and_normalize_keys", "P0", "已覆盖")
add(d, "功能场景", "ControllerOutputConverter task_completion 提取 json/text frame", "ControllerOutputConverter", "是",
    "ext_controller_converter::task_completion_should_extract_json_and_text_frames", "P0", "已覆盖")
add(d, "功能场景", "ControllerOutputConverter task_failed 合并字段并强制 result_type=error", "ControllerOutputConverter", "是",
    "ext_controller_converter::task_failure_should_merge_json_fields_and_force_error_type", "P0", "已覆盖")
add(d, "功能场景", "ControllerOutputConverter task_interaction 转 interrupt + interactions", "ControllerOutputConverter", "是",
    "ext_controller_converter::task_interaction_should_convert_to_interrupt_result_with_interactions", "P0", "已覆盖")
add(d, "功能场景", "ControllerOutputConverter llm_output chunk 拼接补全 output + 空输入回退", "ControllerOutputConverter", "是",
    "ext_controller_converter::llm_output_chunks_should_fill_stripped_completion_output_and_empty_input_falls_back", "P0", "已覆盖")
add(d, "功能场景", "ControllerOutputConverter workflow_final raw OutputSchema 优先", "ControllerOutputConverter", "否",
    "", "P1", "Rust OutputData 为 Chunks/Map 类型，无 raw schema 数据形状")
add(d, "功能场景", "TaskManager addTask/getTask/updateTaskStatus/removeTask 查询过滤", "TaskManager", "否",
    "", "P0", "TaskManager 未从 controller 公开门面导出")
add(d, "功能场景", "TaskManager copy/Task 校验/FAILED/INPUT_REQUIRED 生命周期", "TaskManager", "否",
    "", "P1", "同上，缺公开入口")
add(d, "功能场景", "TaskScheduler 并发调度已提交任务", "TaskScheduler/TaskExecutor", "否",
    "", "P0", "缺 TaskManager 及调度夹具")
add(d, "功能场景", "TaskScheduler pauseTask/cancelTask 运行中任务", "TaskScheduler/TaskExecutor", "否",
    "", "P0", "缺 TaskManager 公开入口")
add(d, "功能场景", "TaskExecutor 异常 → TaskStatus.FAILED", "TaskScheduler/TaskExecutor", "否",
    "", "P1", "未迁移")
add(d, "功能场景", "EventHandlerWithIntentRecognition create_task 路由到 TaskManager/Scheduler/Executor", "EventHandlerWithIntentRecognition", "否",
    "", "P0", "EventHandlerWithIntentRecognition/IntentRecognizer 未公开导出")
add(d, "功能场景", "EventHandlerIntent pause/resume/cancel 路由", "EventHandlerWithIntentRecognition", "否",
    "", "P1", "未公开导出")
add(d, "功能场景", "EventQueue 订阅/发布 TaskInteraction/Completion/Failed 写入 session stream", "EventQueue", "否",
    "", "P1", "EventQueue 公开但无对应用例；任务事件流未覆盖")
add(d, "功能场景", "错误事件类型/无订阅 event/不支持输入处理", "EventHandler/EventQueue", "否",
    "", "P2", "未覆盖")
add(d, "功能场景", "supplement/modify/create_dependent/unknown/multi-intent 扩展意图", "EventHandlerWithIntentRecognition", "否",
    "", "P1", "未公开导出")
add(d, "组件契约", "TaskManagerState toMap/fromMap 跨 manager 恢复", "TaskManagerState", "否",
    "", "P1", "未覆盖")

# ---------------- 6. Tool / MCP ----------------
d = "Tool / MCP"
add(d, "组件契约", "McpServerConfig 最小字段反序列化默认值与 NO_TIMEOUT=-1", "McpServerConfig", "是",
    "core_mcp_contract::deserialized_defaults_are_usable", "P0", "已覆盖")
add(d, "组件契约", "McpServerConfig clone/字段覆盖保持 connection 字段", "McpServerConfig", "是",
    "core_mcp_contract::clone_preserves_values_and_allows_field_override", "P1", "已覆盖")
add(d, "组件契约", "McpServerConfig serde roundtrip 保持 verify_ssl/auth/params/path/ssl_cert", "McpServerConfig", "是",
    "core_mcp_contract::serde_round_trip_preserves_connection_fields", "P1", "已覆盖")
add(d, "组件契约", "McpServerConfigUtils.normalize_identity 补全 id/name 与双空报错", "McpServerConfigUtils", "否",
    "", "P1", "crate 内部未从 tools 公开门面导出")
add(d, "组件契约", "McpServerConfigUtils.same_connection_config 忽略 server_id 比较连接字段", "McpServerConfigUtils", "否",
    "", "P1", "同上，内部不可达")
add(d, "组件契约", "McpToolCard id/name/description/server_id/server_name/input_params 序列化", "McpToolCard", "部分",
    "ext_mcp_task_scenario::task_metadata_and_tool_cards_should_expose_task_support", "P1", "已通过 task card 间接覆盖部分字段")
add(d, "组件契约", "McpTaskSupportMode 从 execution.taskSupport/task_support/_meta 解析，未知值 Forbidden", "McpTaskSupportMode", "是",
    "ext_mcp_task_scenario::task_metadata_and_tool_cards_should_expose_task_support", "P1", "已覆盖")
add(d, "组件契约", "McpTaskToolCards register_task_support + upgrade 保留字段与 task_support", "McpTaskToolCards", "是",
    "ext_mcp_task_scenario::task_metadata_and_tool_cards_should_expose_task_support", "P1", "已覆盖")
add(d, "功能场景", "ToolCard/LocalFunction 同步函数调用与返回 JSON", "LocalFunction/Tool", "部分",
    "core_scenario_agent_execution::react_agent_should_execute_tool_and_return_final_answer", "P1", "通过 ReAct 间接覆盖；缺独立契约用例")
add(d, "功能场景", "工具执行异常转为错误 ToolMessage，ReAct 继续", "Tool/AbilityManager", "是",
    "core_scenario_exception_cancel::tool_exception_without_retry_should_become_error_tool_message_and_continue", "P0", "已覆盖")
add(d, "功能场景", "Rail 自动注册工具并调用，unregister 移除", "Tool/AgentRail", "是",
    "core_scenario_rail_lifecycle::rail_tools_should_auto_register_on_register_and_remove_on_unregister", "P0", "已覆盖")
add(d, "功能场景", "AbilityManager 从 ResourceMgr 解析 MCP 工具并执行", "AbilityManager/ResourceMgr", "是",
    "core_scenario_ability_routing::ability_manager_should_resolve_and_execute_mcp_tool_from_resource_mgr", "P0", "已覆盖")
add(d, "功能场景", "MCP server 名直接调用返回 tool not found 提示", "AbilityManager", "是",
    "core_scenario_session_controller_mcp::ability_manager_returns_tool_not_found_for_mcp_server_name_and_prefers_tool_routing", "P1", "按当前行为覆盖")
add(d, "功能场景", "MCP 任务状态/状态机/RPC createTask/getTask/update/final result", "McpTaskState/McpTaskRpcSteps", "否",
    "", "P1", "RPC steps 为 crate 内部，公开面仅覆盖 metadata/card")
add(d, "功能场景", "McpTransport create_client(connect/listTools/callTool/resources/readResource/disconnect)", "create_client/McpClient", "否",
    "", "P0", "未迁移；需本地 MCP JSON-RPC/SSE 夹具")
add(d, "功能场景", "McpTransport streamable_http/sse 客户端重连与服务重启恢复", "McpClient", "否",
    "", "P1", "未迁移")
add(d, "功能场景", "MCP JSON-RPC error 响应传播为错误", "McpClient", "否",
    "", "P1", "未迁移")
add(d, "功能场景", "ResourceMgr.add_mcp_server 连接/发现工具/调用", "ResourceMgr", "否",
    "", "P0", "McpClientProvider/register_provider 未公开，无法注入 TrackingClient")
add(d, "功能场景", "同配置 MCP server 复用连接并刷新工具", "ResourceMgr", "否",
    "", "P1", "同上")
add(d, "功能场景", "配置变更 disconnect 旧连接、connect 新连接", "ResourceMgr", "否",
    "", "P1", "同上")
add(d, "功能场景", "removeMcpServer 断开并移除工具，再添加可重连", "ResourceMgr", "否",
    "", "P1", "同上")
add(d, "功能场景", "connect/listTools 失败回滚且不残留半注册工具", "ResourceMgr", "否",
    "", "P1", "同上")
add(d, "功能场景", "markMcpToolServerNeedsRefresh 延迟刷新/refreshMcpServer 强制刷新", "ResourceMgr", "否",
    "", "P2", "同上")
add(d, "功能场景", "SdkMcpClient 重连、动态鉴权、版本探测、transport failure 分类", "SdkMcpClient/McpTransportFailures", "否",
    "", "P1", "Rust 无同名测试注入/注册表公开 API")
add(d, "功能场景", "MCP real HTTP / adapter 状态矩阵（queue/working/input_required/failed/stateless）", "McpAdapter/McpRealHttp", "否",
    "", "P2", "未公开 adapter 测试夹具")

# ---------------- 7. Workflow / Graph ----------------
d = "Workflow / Graph"
add(d, "组件契约", "WorkflowCard 默认 id 非空、name/input_params 构造", "WorkflowCard", "是",
    "core_scenario_runner_workflow::workflow_without_card_id_should_keep_default_id_and_validate_inputs", "P0", "已覆盖默认 id")
add(d, "组件契约", "WorkflowCard.tool_info 空 input_params 回退 {}", "WorkflowCard", "否",
    "", "P2", "未覆盖")
add(d, "组件契约", "Workflow 输入 JSON schema 校验（类型错误拒绝、合法输入通过）", "Workflow::invoke", "是",
    "core_scenario_runner_workflow::workflow_without_card_id_should_keep_default_id_and_validate_inputs", "P0", "已覆盖")
add(d, "功能场景", "Start → End 基础 invoke 结果", "Workflow/Start/CallbackComponent", "是",
    "core_scenario_runner_workflow::workflow_without_card_id_should_keep_default_id_and_validate_inputs", "P0", "已覆盖")
add(d, "功能场景", "BranchComponent 条件表达式路由与目标节点结果", "BranchComponent/BranchCondition", "是",
    "core_scenario_workflow_execution::workflow_branch_should_route_by_condition_and_return_expected_result", "P0", "已覆盖")
add(d, "功能场景", "节点异常向 Workflow 调用方传播", "WorkflowNodeBody/Workflow::invoke", "是",
    "core_scenario_workflow_execution::workflow_node_exception_should_propagate_to_caller", "P0", "已覆盖")
add(d, "功能场景", "Workflow End 输入映射与输出结构", "End/Workflow", "部分",
    "core_scenario_workflow_execution::workflow_branch_should_route_by_condition_and_return_expected_result", "P1", "仅间接验证基础映射")
add(d, "功能场景", "LoopGroup/AdvancedLoopComponent 数字循环与 OutputCallback 收集", "LoopGroup/AdvancedLoopComponent", "否",
    "", "P1", "loop 组件为 crate 内部，未从 workflow 门面导出")
add(d, "功能场景", "LoopSetVariableComponent 中间变量写入", "LoopSetVariableComponent", "否",
    "", "P2", "同上")
add(d, "功能场景", "Workflow streaming / workflow_final 帧", "Workflow::stream", "否",
    "", "P1", "未迁移")
add(d, "功能场景", "SubWorkflowComponent 子流程调用与嵌套", "SubWorkflowComponent", "否",
    "", "P2", "未覆盖")
add(d, "功能场景", "条件分支多目标 / CNF 组合条件", "BranchRouter/BranchComponent", "否",
    "", "P2", "仅覆盖单表达式分支")
add(d, "功能场景", "Graph/Pregel 执行、channel、并行节点、错误恢复", "graph/workflow", "否",
    "", "P2", "未迁移到外部契约包；Rust 内部有 graph/workflow 单测")
add(d, "功能场景", "Workflow 检查点保存/恢复/中断", "Workflow/Checkpoint", "否",
    "", "P2", "未覆盖")
add(d, "功能场景", "Workflow 通过 Runner 执行/流式执行", "Runner/Pipeline", "否",
    "", "P1", "Runner workflow 路径为 stub，未迁移")

# ---------------- 8. A2A / Remote ----------------
d = "A2A / Remote"
for point, api, prio, note in [
    ("A2A AgentCard 与内部 AgentCard 转换/字段映射", "A2aAgentCardAdapter", "P1", "未迁移，外部黑盒无对应用例"),
    ("A2A JSON-RPC 请求/响应协议编码解析", "a2a client/server transport", "P0", "未迁移"),
    ("A2A client 远程调用 invoke/stream/cancel/task 查询", "A2aRemoteClient", "P0", "未迁移"),
    ("A2A server 请求处理、任务执行器注册与生命周期", "a2a server", "P0", "未迁移"),
    ("A2A ingress 幂等提交/冲突/回复/取消", "A2aIngressAdapter", "P1", "Rust 公开面无 A2a ingress adapter"),
    ("A2A ingress 并发提交场景", "A2aIngressAdapter", "P2", "未迁移"),
    ("A2A 真实 HTTP loopback 场景", "a2a real HTTP", "P1", "未迁移"),
    ("A2A adapter affinity pin / minRevision / 终态处理", "A2a adapter", "P2", "未迁移"),
    ("A2A task store 内存/Redis 持久化与恢复", "A2aTaskStore", "P1", "未迁移"),
    ("A2A task state 转换与时间戳/artifact 映射", "a2a transformer", "P2", "未迁移"),
    ("A2A well-known discovery / URL 解析", "a2a discovery", "P2", "未迁移"),
    ("RemoteAgentAccess 远程 agent 执行/超时/错误", "remote_agent_access", "P1", "未迁移"),
]:
    add(d, "功能场景", point, api, "否", "", prio, note)

# ---------------- 9. DuplexAgent ----------------
d = "DuplexAgent"
add(d, "功能场景", "ReActAgent 单轮 invoke/stream 返回同一最终回答", "ReActAgent::invoke/stream", "是",
    "core_scenario_agent_execution::react_agent_invoke_and_stream_should_return_same_final_answer", "P0", "已覆盖")
add(d, "功能场景", "ReActAgent 工具调用闭环（模型→工具→模型最终回答）", "ReActAgent/AbilityManager", "是",
    "core_scenario_agent_execution::react_agent_should_execute_tool_and_return_final_answer", "P0", "已覆盖")
add(d, "功能场景", "ReActAgent 多工具调用顺序与结果绑定", "ReActAgent", "是",
    "core_scenario_agent_execution::react_agent_should_preserve_multiple_tool_call_order_and_results", "P0", "已覆盖")
add(d, "功能场景", "ReActAgent maxIterations=1 / 2 边界", "ReActConfig::max_iterations", "是",
    "core_scenario_agent_execution::react_agent_should_execute_one_iteration_when_max_iterations_is_one; core_scenario_agent_execution::react_agent_should_execute_tool_then_final_when_max_iterations_is_two", "P0", "已覆盖")
add(d, "功能场景", "ReActAgent 流式 delta/answer 协议事件", "ReActAgent::stream", "是",
    "core_scenario_agent_execution::react_agent_stream_should_emit_delta_then_final_answer_with_expected_schema", "P0", "已覆盖")
add(d, "功能场景", "ReActAgent steering 注入（[STEERING]）", "LoopQueues/Steering", "否",
    "", "P1", "Java harness LoopQueues 未公开")
add(d, "功能场景", "ReActAgent 分片工具名合并/执行（当前最后分片覆盖行为）", "ReActAgent/stream chunk merge", "是",
    "core_scenario_agent_execution::react_agent_fragmented_tool_call_name_is_overwritten_by_last_fragment", "P1", "按当前 Rust 行为断言")
add(d, "功能场景", "DuplexReActAgent 多轮会话循环、历史携带", "DuplexReActAgent/SessionEngine", "否",
    "", "P0", "Java SessionEngine/SessionApi 公开面在 Rust 不存在")
add(d, "功能场景", "Duplex 持久化历史 reload 后从下一 revision 继续", "Duplex session loop", "否",
    "", "P1", "未迁移")
add(d, "功能场景", "Duplex 抢占 / WAIT_COMPLETE 保护", "DuplexController", "否",
    "", "P0", "未迁移；依赖内部 duplex 控制面")
add(d, "功能场景", "Duplex 长工具后台执行/complete 事件", "Duplex async task", "否",
    "", "P1", "未迁移")
add(d, "功能场景", "Duplex 取消工具 / tool release / gated cancel", "Duplex gated tool", "否",
    "", "P1", "未迁移")
add(d, "功能场景", "Duplex merge window 占位/迟到结果合并", "merge_window", "否",
    "", "P1", "未迁移")
add(d, "功能场景", "Duplex 模型容量排队/并发请求", "Duplex scheduler", "否",
    "", "P2", "未迁移")
add(d, "功能场景", "Duplex matcher pre/race/edge/stopOnError/DA idle", "matcher", "否",
    "", "P1", "未迁移")
add(d, "功能场景", "Duplex DA delegation progress/final/silent/needs_input/iteration limit", "delegation", "否",
    "", "P1", "未迁移")
add(d, "功能场景", "Duplex tool ATTEMPT_FAILED evidence/幂等重试矩阵", "async task/tool retry", "否",
    "", "P1", "未迁移")
add(d, "功能场景", "Duplex parallelExempt / 降级历史 / reloadDefinition", "Duplex session", "否",
    "", "P2", "未迁移")
add(d, "功能场景", "Duplex background completion 事件/UA 提交", "Duplex UA/stream", "否",
    "", "P2", "未迁移")
add(d, "功能场景", "Duplex 外部 A2A ingress / session adapter 集成", "A2a adapter / sessionadapter", "否",
    "", "P2", "未迁移")

# ---------------- 10. Runner / Resource / Store / Checkpoint ----------------
d = "Runner / Resource / Store / Checkpoint"
add(d, "功能场景", "Runner::run_agent 按 id 解析并调用 Agent 返回结果", "Runner::run_agent", "是",
    "core_runner_contract::run_agent_by_id_invokes_managed_agent_and_returns_result", "P0", "已覆盖")
add(d, "功能场景", "Runner::run_agent_streaming 返回 Agent chunk 流", "Runner::run_agent_streaming", "是",
    "core_runner_contract::run_agent_streaming_yields_agent_chunks", "P0", "已覆盖")
add(d, "功能场景", "ResourceMgr.add_agent + get_agent_by_id + factory build", "ResourceMgr", "是",
    "core_runner_contract::resource_mgr_adds_and_builds_agent_factory", "P0", "已覆盖")
add(d, "组件契约", "Runner::generate_workflow_key id+version / 空 version", "Runner", "是",
    "core_runner_contract::generate_workflow_key_matches_id_and_version", "P0", "已覆盖")
add(d, "功能场景", "ResourceMgr 重复注册同一 agent upsert + remove", "ResourceMgr", "是",
    "core_scenario_runner_workflow::resource_mgr_duplicate_agent_should_upsert_and_remove", "P1", "已覆盖")
add(d, "功能场景", "Runner::release 释放 session checkpoint", "Runner", "部分",
    "core_runner_contract::run_agent_by_id_invokes_managed_agent_and_returns_result", "P2", "仅调用未断言释放结果")
add(d, "功能场景", "Runner group invoke/stream via TeamCard/TeamFactory", "Runner group", "否",
    "", "P1", "TeamCard/TeamFactory 未从公开门面导出")
add(d, "功能场景", "ResourceMgr tag 匹配/查询/删除/upsert 边界", "ResourceMgr", "否",
    "", "P2", "未覆盖 tag 策略")
add(d, "功能场景", "ResourceMgr 工具注册/查询/移除", "ResourceMgr", "部分",
    "core_scenario_ability_routing::ability_manager_should_resolve_and_execute_mcp_tool_from_resource_mgr", "P1", "间接覆盖注册/清理，缺独立契约")
add(d, "组件契约", "InMemory/InProcess KV set/get/exists/delete/mget/scan/expire", "InProcessRedisClient", "是",
    "ext_kv_store::in_memory_client_should_support_set_nx_expiry_delete_mget_and_scan", "P0", "已覆盖")
add(d, "功能场景", "KV pipeline expire/execute 与 cluster 语义", "InProcessRedisClient/RedisPipeline", "是",
    "ext_kv_store::pipeline_should_run_expire_operations_once_and_cluster_client_should_share_semantics", "P1", "已覆盖")
add(d, "组件契约", "RedisClientFactory in-process/cluster/unsupported URL", "RedisClientFactory", "是",
    "ext_kv_store::factory_should_select_in_memory_clients_and_reject_unsupported_urls", "P1", "已覆盖")
add(d, "组件契约", "RedisKvTextUtil decodeUtf8Text bytes/string/int/bool/null", "RedisKvTextUtil", "是",
    "ext_kv_store::decode_utf8_text_should_handle_bytes_strings_numbers_booleans_and_null", "P1", "已覆盖")
add(d, "功能场景", "Session/checkpoint 跨轮保存与恢复（同 session 继续历史）", "Checkpointer/ReActAgent", "是",
    "core_scenario_interrupt_session::checkpoint_restore_should_continue_same_session_and_isolate_other_sessions", "P0", "已覆盖")
add(d, "功能场景", "多 session checkpoint 隔离（其他 session 不见历史）", "Checkpointer", "是",
    "core_scenario_interrupt_session::checkpoint_restore_should_continue_same_session_and_isolate_other_sessions", "P0", "已覆盖")
add(d, "功能场景", "Checkpoint 中断后工具 resume（interactive input）", "Checkpointer/Interaction", "否",
    "", "P1", "依赖中断 rail 夹具，未迁移")
add(d, "功能场景", "Persistence/Sqlite checkpointer 生命周期", "store::checkpoint", "否",
    "", "P2", "未覆盖")
add(d, "功能场景", "Store 默认栈（kv/db/message/vector/index）集成", "store", "否",
    "", "P2", "未迁移到外部黑盒包")

# ================= 修订：去重、修复原因、补齐漏登测试、补齐遗漏模块/接口 =================

# 1) 去掉与其它领域重复的语义行
DROP_POINTS = {
    "OpenAI 嵌套 tool_calls 响应解析为扁平 ToolCall + UsageMetadata/cached tokens",
    "OpenAI SSE 解析 reasoning/content/tool_call arguments/usage/finish_reason",
    "UTF-8 字符跨 transport chunk 拆分的解码行为",
    "畸形 SSE data 行的处理行为",
    "空 choices 响应报错 No choices",
    "DialogueCompressor 调用 HTTP model 摘要并替换为 [DIALOGUE_MEMORY_BLOCK]",
    "Rail 自动注册工具并调用，unregister 移除",
}
ROWS[:] = [r for r in ROWS if r[2] not in DROP_POINTS]

# 2) 修复“否”原因/阻塞类型（按测试点文本定位）
def fix_row(point_prefix, status=None, existing=None, priority=None, note=None):
    for r in ROWS:
        if r[2].startswith(point_prefix):
            if status is not None: r[4] = status
            if existing is not None: r[5] = existing
            if priority is not None: r[6] = priority
            if note is not None: r[7] = note

fix_row("Runner group invoke/stream via TeamCard/TeamFactory", "否",
        note="API 已公开：multi_agent::{TeamCard, TeamFactory, TeamConfig, BaseTeam, TeamCore} 与 Runner::run_agent_group/run_agent_group_streaming 均可调用；未写用例")
fix_row("TaskManager addTask/getTask/updateTaskStatus/removeTask 查询过滤", "否",
        note="公开 API 为 controller::AsyncTaskManager（TaskManagerState/TaskScheduler/TaskExecutor 亦公开）；可按 AsyncTaskManager 适配迁移，当前未写用例")
fix_row("TaskManager copy/Task 校验/FAILED/INPUT_REQUIRED 生命周期", "否",
        note="AsyncTaskManager 已公开，可在外部测试 crate 适配迁移；当前未写用例")
fix_row("TaskScheduler 并发调度已提交任务", "否",
        note="AsyncTaskManager + TaskScheduler + TaskExecutor 均公开；缺调度测试夹具，未写用例")
fix_row("TaskScheduler pauseTask/cancelTask 运行中任务", "否",
        note="AsyncTaskManager + TaskScheduler + TaskExecutor 均公开；未写用例")
fix_row("TaskExecutor 异常 → TaskStatus.FAILED", "否",
        note="AsyncTaskManager + TaskScheduler + TaskExecutor 均公开；未写用例")
fix_row("EventHandlerWithIntentRecognition create_task 路由到 TaskManager/Scheduler/Executor", "否",
        note="AsyncTaskManager/TaskScheduler/TaskExecutor 已公开，但 EventHandlerWithIntentRecognition/IntentRecognizer 未从 controller 门面导出")
fix_row("EventHandlerIntent pause/resume/cancel 路由", "否",
        note="Entry API 仍缺：EventHandlerWithIntentRecognition/IntentRecognizer 未公开导出")
fix_row("EventQueue 订阅/发布 TaskInteraction/Completion/Failed 写入 session stream", "否",
        note="EventQueue 已公开且可直接调用；当前迁移包未写用例")
fix_row("错误事件类型/无订阅 event/不支持输入处理", "否",
        note="EventQueue/EventHandlerInput 已公开；当前未写用例")
fix_row("supplement/modify/create_dependent/unknown/multi-intent 扩展意图", "否",
        note="EventHandlerWithIntentRecognition/IntentRecognizer 未公开导出；需开发暴露入口或下沉 core 内部测试")
fix_row("TaskManagerState toMap/fromMap 跨 manager 恢复", "否",
        note="TaskManagerState/AsyncTaskManager 已公开；可适配迁移，当前未写用例")
fix_row("工具 interrupt → interaction output → InteractiveInput resume", "否",
        note="InterruptRequest/ToolCallInterruptRequest/ToolInterruptError/ToolInterruptionState/AgentInterrupt 已公开；但 BaseInterruptRail/InterruptDecision harness 缺失，需重新评估部分黑盒场景")
fix_row("多个工具同时 interrupt，各自独立 resume", "否",
        note="基础 interrupt 类型公开，但多工具 interrupt rail harness 未迁移；需重新评估")
fix_row("interrupt 后字符串 shorthand 恢复", "否",
        note="AgentInterrupt/InteractiveInput 基础类型公开，但 interrupt rail 触发链未迁移；需重新评估")
fix_row("Workflow 通过 Runner 执行/流式执行", "否",
        note="Runner::run_workflow / run_workflow_streaming 公开，但源码确认均为 stub：直接返回 ConfigError（workflow engine retained in java per R-2/R-3）")

# 3) 补齐已有但未登记的 6 个测试 + 遗漏公开接口
add("LLM / Model 协议与压缩", "功能场景", "模型调用异常无重试透传调用方", "Model::invoke / ReActAgent", "是",
    "core_scenario_exception_cancel::model_exception_without_retry_should_propagate_to_caller", "P1", "补齐漏登记测试")
add("LLM / Model 协议与压缩", "功能场景", "ReAct 流式 reasoning/content/usage/answer 事件序列", "ReActAgent::stream / OutputSchema", "是",
    "core_scenario_schema_streaming::stream_should_emit_reasoning_content_usage_and_final_answer_events_in_order", "P0", "补齐漏登记测试")
add("LLM / Model 协议与压缩", "功能场景", "流式交错工具调用分片合并后实际执行", "ReActAgent::stream / AbilityManager", "是",
    "core_scenario_schema_streaming::streamed_interleaved_tool_calls_should_execute_with_merged_arguments", "P0", "补齐漏登记测试")
add("Session / Context", "功能场景", "Session 生命周期 state/stream/workflow session", "AgentSessionApi", "是",
    "core_scenario_session_controller_mcp::session_lifecycle_should_support_state_stream_and_workflow_session", "P0", "补齐漏登记测试")
add("Session / Context", "功能场景", "Context create/get/clear 按 session 作用域隔离", "ContextEngine", "是",
    "ext_concurrent_context::create_get_clear_should_be_scoped_by_session", "P1", "补齐漏登记测试")
add("Controller", "功能场景", "InputEvent + ControllerOutputChunk typed payload 一致性", "InputEvent/ControllerOutputChunk", "是",
    "core_scenario_session_controller_mcp::input_event_and_controller_output_chunk_should_keep_typed_payload_consistent", "P1", "补齐漏登记测试")

# 已有领域内遗漏的公开接口（全部按公开门面确认）
extra_interface_rows = [
    ("Workflow / Graph", "LLMComponent / LLMCompConfig 执行与输出解析", "workflow::LLMComponent", "API可用-未写用例", "P1"),
    ("Workflow / Graph", "IntentDetectionComponent 意图检测", "workflow::IntentDetectionComponent", "API可用-未写用例", "P1"),
    ("Workflow / Graph", "QuestionerComponent 提问与字段收集", "workflow::QuestionerComponent", "API可用-未写用例", "P2"),
    ("Workflow / Graph", "KnowledgeRetrievalComponent 检索组件", "workflow::KnowledgeRetrievalComponent", "API可用-未写用例", "P2"),
    ("Workflow / Graph", "HTTPRequestComponent 鉴权/重试/限流/响应处理", "workflow::HTTPRequestComponent", "API可用-未写用例", "P1"),
    ("Workflow / Graph", "ToolComponent 工具节点执行", "workflow::ToolComponent", "API可用-未写用例", "P1"),
    ("Workflow / Graph", "自定义组件契约 ComponentExecutable/ComponentComposable/CallbackComponent", "workflow::components", "部分覆盖", "P1"),
    ("Workflow / Graph", "validate_edge / validate_schemas / validate_comp_ability 校验函数", "workflow::engine", "API可用-未写用例", "P1"),
    ("Workflow / Graph", "ExceptionConfig / NodeSpec / WorkflowSpec 配置契约", "workflow::config", "API可用-未写用例", "P1"),
    ("Rail / Agent 回调 / 中断", "agent_registry register/get/remove/take ReAct/Controller agent", "agents::agent_registry", "API可用-未写用例", "P1"),
    ("Rail / Agent 回调 / 中断", "AgentResult / Artifact / Part 返回结构与序列化", "agents::{AgentResult, Artifact, Part}", "API可用-未写用例", "P1"),
    ("Rail / Agent 回调 / 中断", "SystemPromptBuilder / PromptSection / PromptMode", "agents::SystemPromptBuilder", "API可用-未写用例", "P1"),
    ("Rail / Agent 回调 / 中断", "AgentCallbackManager 注册/执行/去重/优先级", "agents::AgentCallbackManager", "API可用-未写用例", "P1"),
    ("Rail / Agent 回调 / 中断", "ReactTaskExecutor 任务执行适配", "agents::ReactTaskExecutor", "API可用-未写用例", "P2"),
    ("Rail / Agent 回调 / 中断", "rail 写回通道 stash_inputs/apply_pending_inputs/stash_extra/force-finish", "agents::{stash_inputs, apply_pending_inputs, stash_extra, ...}", "API可用-未写用例", "P1"),
    ("Rail / Agent 回调 / 中断", "parse_tool_args / normalize_python_like_json", "agents::{parse_tool_args, normalize_python_like_json}", "部分覆盖", "P2"),
    ("Rail / Agent 回调 / 中断", "ControllerAgent 公开导出与执行", "agents::ControllerAgent", "API可用-未写用例", "P1"),
    ("DuplexAgent", "ReActAgent 配置项：prompt_template / max_iterations / model config", "ReActConfig", "部分覆盖", "P1"),
    ("LLM / Model 协议与压缩", "PromptTemplate / MessagesPromptTemplate 渲染与变量替换", "models::PromptTemplate", "API可用-未写用例", "P1"),
    ("LLM / Model 协议与压缩", "JsonOutputParser / BaseOutputParser 解析", "models::{JsonOutputParser, BaseOutputParser}", "API可用-未写用例", "P1"),
    ("LLM / Model 协议与压缩", "ProviderType / ModelConfig / BaseModelInfo 配置契约", "models::{ProviderType, ModelConfig, BaseModelInfo}", "API可用-未写用例", "P1"),
    ("LLM / Model 协议与压缩", "custom/function-calling model client 注册与回调", "models::{register_custom_model, CustomModelHandler}", "API可用-未写用例", "P2"),
    ("Runner / Resource / Store / Checkpoint", "SqliteDbStore BaseDbStore 契约", "store::SqliteDbStore", "API可用-未写用例", "P2"),
    ("Runner / Resource / Store / Checkpoint", "BaseMemoryIndex / SimpleMemoryIndex", "store::{BaseMemoryIndex, SimpleMemoryIndex}", "API可用-未写用例", "P2"),
    ("Runner / Resource / Store / Checkpoint", "BaseMessageStore / InMemoryMessageStore", "store::{BaseMessageStore, InMemoryMessageStore}", "API可用-未写用例", "P2"),
    ("Runner / Resource / Store / Checkpoint", "InMemoryVectorStore / CollectionSchema / 检索", "store::InMemoryVectorStore", "API可用-未写用例", "P2"),
    ("Runner / Resource / Store / Checkpoint", "OpenAiCompatibleEmbedding 远程 embedding", "store::OpenAiCompatibleEmbedding", "API可用-未写用例", "P2"),
    ("Session / Context", "TaskScopedAgentSessionApi 任务作用域 session", "session::TaskScopedAgentSessionApi", "API可用-未写用例", "P1"),
    ("Session / Context", "SessionStreamRefRegistry 流引用注册表", "session::SessionStreamRefRegistry", "API可用-未写用例", "P2"),
    ("Session / Context", "Config / AgentConfigMeta 配置与 env 元数据", "session::{Config, AgentConfigMeta}", "部分覆盖", "P1"),
    ("Session / Context", "set/get_current_session 当前会话绑定", "session::{set_current_session, get_current_session, clear_current_session}", "API可用-未写用例", "P2"),
    ("Session / Context", "ContextEngineConfig 字段校验/默认值", "context::ContextEngineConfig", "部分覆盖", "P1"),
    ("Session / Context", "ProcessorSpec 注册/创建/未知类型处理", "context::{ProcessorSpec, create_processor, register_processor}", "部分覆盖", "P1"),
    ("Session / Context", "StatefulContext save_state/load_state 与 OffloadCapableContext", "context::{StatefulContext, OffloadCapableContext}", "API可用-未写用例", "P2"),
    ("Session / Context", "SessionHistoryLoader 历史消息加载", "context::SessionHistoryLoader", "API可用-未写用例", "P2"),
    ("Runner / Resource / Store / Checkpoint", "CallbackFramework 回调注册/触发/生命周期", "runner::CallbackFramework", "API可用-未写用例", "P1"),
    ("Runner / Resource / Store / Checkpoint", "Runner::global()/resource_mgr()/start/stop/config 生命周期", "runner::Runner", "部分覆盖", "P1"),
    ("Runner / Resource / Store / Checkpoint", "Runner::run_agent_group / run_agent_group_streaming Team 调度", "runner::Runner", "API可用-未写用例", "P1"),
    ("Runner / Resource / Store / Checkpoint", "Runner::run_workflow / run_workflow_streaming（当前 stub）", "runner::Runner", "API为stub", "P2"),
    ("Tool / MCP", "with_tool_timeout 超时包装与 ToolExecutionContext/Cancellation", "tools::{with_tool_timeout, ToolExecutionContext, Cancellation}", "API可用-未写用例", "P1"),
    ("Tool / MCP", "StdioMcpClient 启停/进程通信/错误", "tools::StdioMcpClient", "API可用-未写用例", "P2"),
]
for domain, point, api, blocker, priority in extra_interface_rows:
    add(domain, "组件契约" if "契约" in point or "配置" in point or "结构" in point or "管理" in point else "功能场景",
        point, api, "否", "", priority, blocker)

# 4) 新增 6 个此前整模块缺失的领域
# common
for point, api, prio, note in [
    ("BaseError / StatusCode 错误状态码分类、转换与展示", "common::exception", "P1", "公开 API 可用，当前未写用例"),
    ("logging::init / 日志级别与输出初始化", "common::logging", "P2", "当前未写用例"),
    ("common::schema BaseCard / ToolInfo 字段与序列化", "common::schema", "P1", "部分被其它测试间接使用，缺独立契约用例"),
    ("RunnerConfig 默认值、set/get 配置", "common::runner_config", "P1", "当前未写用例"),
    ("TagMatchStrategy / tags_match 标签匹配策略", "common::TagMatchStrategy", "P1", "部分被 ResourceMgr 间接使用，缺独立用例"),
]:
    add("Common", "组件契约", point, api, "否", "", prio, note)

# memory
for point, api, prio, note in [
    ("LongTermMemory 长期记忆 add/search/delete 生命周期", "memory::long_term", "P1", "公开 API 可用，当前未写用例"),
    ("LongTermMemory 召回失败/降级策略", "memory::long_term", "P1", "未写用例"),
    ("GraphMemory 抽取、节点/边写入与检索", "memory::graph", "P1", "未写用例"),
    ("LiteMemory 本地文件库读写/索引/检索", "memory::lite", "P1", "未写用例"),
    ("ExternalMemory provider 注入与调用", "memory::external", "P2", "未写用例"),
    ("MemoryEvents 钩子触发与订阅", "memory::memory_events", "P2", "未写用例"),
    ("Dreaming 后台整理/任务生命周期", "memory::dreaming", "P2", "未写用例"),
    ("MemoryRail / ReActAgentMemoryRail 注入、写回与生命周期", "agents::{MemoryRail, ReActAgentMemoryRail}", "P1", "未写用例"),
    ("长期记忆持久化/跨实例恢复", "memory::long_term", "P2", "未写用例"),
    ("memory external provider 失败降级", "memory::external", "P2", "未写用例"),
]:
    add("Memory", "功能场景", point, api, "否", "", prio, note)

# sys_operation
for point, api, prio, note in [
    ("SysOperationRuntime 读文件/写文件/列目录/搜索文件", "sys_operation::SysOperationRuntime", "P1", "公开 API 可用，当前未写用例"),
    ("work_dir 解析、父目录自动创建、相对/绝对路径", "sys_operation", "P1", "未写用例"),
    ("execute_code 多语言执行与结果返回", "sys_operation::execute_code", "P1", "未写用例"),
    ("execute_cmd 命令执行、stdout/stderr", "sys_operation::execute_cmd", "P1", "未写用例"),
    ("execute_cmd 非零退出码错误映射", "sys_operation", "P1", "未写用例"),
    ("execute_cmd/code 超时与取消", "sys_operation", "P1", "未写用例"),
    ("不支持语言/非法参数错误处理", "sys_operation", "P2", "未写用例"),
    ("文件读写失败/权限错误映射", "sys_operation", "P2", "未写用例"),
]:
    add("SysOperation", "功能场景", point, api, "否", "", prio, note)

# multi_agent
for point, api, prio, note in [
    ("TeamCard / EventDrivenTeamCard 字段与序列化契约", "multi_agent::{TeamCard, EventDrivenTeamCard}", "P1", "公开 API 可用，当前未写用例"),
    ("TeamFactory / BaseTeam invoke 与 stream 执行", "multi_agent::{TeamFactory, BaseTeam}", "P1", "未写用例"),
    ("TeamConfig 配置与初始化", "multi_agent::TeamConfig", "P1", "未写用例"),
    ("TeamSession 创建、成员消息路由、生命周期", "multi_agent::TeamSession", "P1", "未写用例"),
    ("TeamRunner 注册/查询/执行", "multi_agent::Runner", "P1", "未写用例"),
    ("Team 事件驱动模式与事件回调", "multi_agent::EventDrivenTeamCard", "P2", "未写用例"),
    ("Team 并行执行/结果汇总/错误传播", "multi_agent::BaseTeam", "P1", "未写用例"),
    ("Team 会话状态持久化与恢复", "TeamSession", "P2", "未写用例"),
    ("Runner::run_agent_group / run_agent_group_streaming 正常路径", "runner::{Runner, TeamRef}", "P1", "公开 API 已可用，未写用例"),
    ("Team 中移除/重注册与标签匹配", "multi_agent/ResourceMgr", "P2", "未写用例"),
]:
    add("Multi-Agent", "功能场景", point, api, "否", "", prio, note)

# 5) 领域汇总增加新模块（Plugin / Skills 按范围决策不在本次底层契约测试清单内）
DOMAINS.extend([
    ("Common", "common::{exception, logging, schema, runner_config, TagMatchStrategy}", "25-35", "10-15", "35-50", 0),
    ("Memory", "memory::{long_term, graph, lite, external, dreaming, memory_events}, MemoryRail", "40-60", "35-50", "75-110", 0),
    ("SysOperation", "sys_operation::{SysOperationRuntime, execute_code, execute_cmd}", "20-30", "15-25", "35-55", 0),
    ("Multi-Agent", "multi_agent::{TeamCard, TeamFactory, TeamConfig, TeamSession, BaseTeam, Runner}", "30-45", "35-55", "65-100", 0),
])

# 7) 第二轮核对修正：合并重复行、修正 API 路径/行为描述、补 Multi-Agent/runner::duplex_* 公开面
DROP_POINTS_2 = {
    "Runner group invoke/stream via TeamCard/TeamFactory",
    "Runner::run_agent_group / run_agent_group_streaming Team 调度",
    "Workflow 通过 Runner 执行/流式执行",
}
ROWS[:] = [r for r in ROWS if r[2] not in DROP_POINTS_2]

def rewrite_row(prefix, new_point=None, new_api=None, new_status=None, new_note=None, new_kind=None, new_priority=None):
    for r in ROWS:
        if r[2].startswith(prefix):
            if new_kind is not None: r[1] = new_kind
            if new_point is not None: r[2] = new_point
            if new_api is not None: r[3] = new_api
            if new_status is not None: r[4] = new_status
            if new_note is not None: r[7] = new_note
            if new_priority is not None: r[6] = new_priority

rewrite_row("Runner::run_agent_group / run_agent_group_streaming 正常路径",
            new_point="Runner::run_agent_group / run_agent_group_streaming 团队调度（TeamRef / TeamSessionRef 未导出）",
            new_api="runner::{Runner, TeamRef, TeamSessionRef}",
            new_note="方法签名要求 TeamRef/TeamSessionRef 入参，但 runner/mod.rs 只导出 AgentRef/Runner；两者位于 pub(crate) mod runner，外部测试 crate 无法构造入参（部分 API 未公开）")
rewrite_row("TeamRunner 注册/查询/执行",
            new_point="TeamExecutionService / TeamRunner：start/run_task/cancel/status/result/list_open/release_session/sweep、事件/观察者、TTL/容量",
            new_api="multi_agent::execution::{TeamExecutionService, TeamRunner, TeamEventSink, TeamExecutionEvent, TeamExecutionObserver, TeamStartRequest, LatePolicy}",
            new_note="公开 API 可用，当前未写用例")
rewrite_row("execute_cmd 非零退出码错误映射",
            new_point="execute_cmd 非零退出码保留 exit_code/stdout/stderr，不返回 Err",
            new_note="非零退出码返回 Ok(CmdOutcome)；空命令/spawn 失败/wait 失败/超时才返回 Err")
rewrite_row("execute_code 多语言执行与结果返回", new_api="sys_operation::SysOperationRuntime::execute_code")
rewrite_row("execute_cmd 命令执行、stdout/stderr", new_api="sys_operation::SysOperationRuntime::execute_cmd")
rewrite_row("execute_cmd/code 超时与取消", new_api="sys_operation::SysOperationRuntime")
rewrite_row("不支持语言/非法参数错误处理", new_api="sys_operation::SysOperationRuntime")
rewrite_row("文件读写失败/权限错误映射", new_api="sys_operation::SysOperationRuntime")
rewrite_row("TagMatchStrategy / tags_match 标签匹配策略",
            new_point="TagMatchStrategy 枚举与标签查询策略",
            new_api="common::TagMatchStrategy",
            new_note="仅 TagMatchStrategy 公开；tags_match / TagUpdateStrategy 为 pub(crate) 未公开")
rewrite_row("common::schema BaseCard / ToolInfo 字段与序列化",
            new_point="common::schema BaseCard / ParamType / Param 字段与序列化；tools::ToolInfo 独立契约",
            new_api="common::schema::{BaseCard, ParamType, Param}; tools::ToolInfo",
            new_note="公开 API 可用，当前未写用例；ToolInfo 不属于 common::schema")
rewrite_row("logging::init / 日志级别与输出初始化",
            new_point="common::logging Logger / LogManager / LogLevel 与 init 初始化",
            new_api="common::logging::{Logger, LogManager, LogLevel, init}",
            new_note="公开 API 可用，当前未写用例")
rewrite_row("工具 interrupt → interaction output → InteractiveInput resume",
            new_note="BaseInterruptRail / InterruptDecision 在 Rust core 中不存在（触发链未实现）；仅低层 InterruptRequest/ToolCallInterruptRequest/ToolInterruptionState/AgentInterrupt 公开")
rewrite_row("多个工具同时 interrupt，各自独立 resume",
            new_note="BaseInterruptRail / InterruptDecision 不存在，多工具 interrupt 触发链未实现；仅低层类型公开")
rewrite_row("interrupt 后字符串 shorthand 恢复",
            new_note="BaseInterruptRail / InterruptDecision 不存在，interrupt 触发/恢复链未实现；仅低层类型公开")
rewrite_row("Runner::run_workflow / run_workflow_streaming（当前 stub）",
            new_api="runner::Runner::run_workflow / run_workflow_streaming",
            new_note="公开函数但源码确认均为 stub：直接返回 ConfigError（workflow engine retained in java per R-2/R-3）")

# 新增 common::result 与 Multi-Agent / runner::duplex_* 公开面
add("Common", "组件契约", "common::result Result/Ok/Error 结果类型与转换", "common::result::{Result, Ok, Error}", "否", "", "P1", "公开 API 可用，当前未写用例")
for point, api, prio, note in [
    ("HandoffTeam / HandoffOrchestrator / HandoffTool 交接路由、信号解析、完成处理", "multi_agent::teams::handoff", "P1", "公开 API 可用，当前未写用例"),
    ("HierarchicalToolsTeam / HierarchicalMsgbusTeam / hierarchical_msgbus 层级团队与消息总线", "multi_agent::teams", "P1", "公开 API 可用，当前未写用例"),
    ("make_team_session / with_standalone_invoke_context / with_standalone_stream_context", "multi_agent::teams::utils", "P1", "公开 API 可用，当前未写用例"),
    ("TeamExecutionService 任务 start/run_task/cancel/status/result/list_open/release_session/sweep", "multi_agent::execution::TeamExecutionService", "P1", "公开 API 可用，当前未写用例"),
    ("TeamExecutionEvent / TeamEventSink / TeamExecutionObserver 事件与观察者", "multi_agent::execution", "P1", "公开 API 可用，当前未写用例"),
    ("TeamExecutionService TTL / 容量上限 / LatePolicy / 取消原因", "multi_agent::execution::{LatePolicy, TeamCancelReason, MAX_TEAM_TASKS}", "P2", "公开 API 可用，当前未写用例"),
    ("TeamRuntime 生命周期、运行时配置、取消与状态", "multi_agent::team_runtime::{TeamRuntime, RuntimeConfig}", "P1", "公开 API 可用，当前未写用例"),
    ("MessageBus / SubscriptionManager / MessageRouter / MessageEnvelope 消息路由", "multi_agent::team_runtime", "P1", "公开 API 可用，当前未写用例"),
    ("CommunicableAgent 团队通信契约", "multi_agent::team_runtime::CommunicableAgent", "P2", "公开 API 可用，当前未写用例"),
]:
    add("Multi-Agent", "功能场景", point, api, "否", "", prio, note)

for point, api, prio, note in [
    ("DuplexTurnRegistry 并发 turn 账本、send_input/cancel_turn、TURN_* 事件与迟到结果", "runner::duplex_turns::{DuplexTurnRegistry, LateAsyncRoute, LateResultRecord}", "P1", "公开 API 可用，当前未写用例"),
    ("DuplexTeamAgent new_supervisor/new_worker/attach_p2p_workers/invoke_shared/send_input", "runner::duplex_team::DuplexTeamAgent", "P1", "公开 API 可用，当前未写用例"),
    ("duplex team worker list/steer/cancel 与 supervisor_runtime_config", "runner::duplex_team", "P1", "公开 API 可用，当前未写用例"),
    ("SingleAgentTurnExecutor / prepare_single_agent_turn 单 Agent turn 执行", "runner::duplex_agent_turns", "P2", "公开 API 可用，当前未写用例"),
    ("supersede_duplex_turn 抢占/新 turn 替代旧 turn", "runner::duplex_turn_support::supersede_duplex_turn", "P1", "公开 API 可用，当前未写用例"),
]:
    add("DuplexAgent", "功能场景", point, api, "否", "", prio, note)

# 修正显式阻塞类型
EXTRA_BLOCKERS = {
    "Runner::run_agent_group / run_agent_group_streaming 团队调度（TeamRef / TeamSessionRef 未导出）": "部分API未公开",
    "TeamExecutionService / TeamRunner：start/run_task/cancel/status/result/list_open/release_session/sweep、事件/观察者、TTL/容量": "公开API可用-未写用例",
    "execute_cmd 非零退出码保留 exit_code/stdout/stderr，不返回 Err": "公开API可用-未写用例",
    "TagMatchStrategy 枚举与标签查询策略": "部分API未公开",
    "common::schema BaseCard / ParamType / Param 字段与序列化；tools::ToolInfo 独立契约": "公开API可用-未写用例",
    "common::logging Logger / LogManager / LogLevel 与 init 初始化": "公开API可用-未写用例",
    "工具 interrupt → interaction output → InteractiveInput resume": "API未公开/内部",
    "多个工具同时 interrupt，各自独立 resume": "API未公开/内部",
    "interrupt 后字符串 shorthand 恢复": "API未公开/内部",
    "Runner::run_workflow / run_workflow_streaming（当前 stub）": "API为stub",
}

# 8) 第三轮核对修正：API 路径/行为描述与阻塞分类统一
# workflow 组件/配置/校验路径
rewrite_row("LoopSetVariableComponent 中间变量写入",
            new_api="workflow::LoopSetVariableComponent（未导出）",
            new_note="workflow::components 为 pub(crate)，LoopSetVariableComponent 未从 workflow 根门面导出，外部不可达")
rewrite_row("SubWorkflowComponent 子流程调用与嵌套",
            new_api="workflow::SubWorkflowComponent（未导出）",
            new_note="workflow::components 为 pub(crate)，SubWorkflowComponent 未从 workflow 根门面导出，外部不可达")
rewrite_row("validate_edge / validate_schemas / validate_comp_ability 校验函数",
            new_api="workflow::{validate_edge, validate_edge_nodes, validate_schemas, validate_comp_ability, validate_comp_id}",
            new_note="公开 API 可用，当前未写用例")
rewrite_row("ExceptionConfig / NodeSpec / WorkflowSpec 配置契约",
            new_api="workflow::{ExceptionConfig, NodeSpec, WorkflowSpec, WorkflowConfig, CompIOConfig}",
            new_note="公开 API 可用，当前未写用例")
rewrite_row("自定义组件契约 ComponentExecutable/ComponentComposable/CallbackComponent",
            new_api="workflow::{ComponentExecutable, ComponentComposable, CallbackComponent, WorkflowNodeBody}",
            new_status="部分",
            new_note="部分覆盖：CallbackComponent 已用于场景测试；ComponentExecutable/ComponentComposable 公开契约未独立覆盖")
rewrite_row("流式 idleTimeout 超时",
            new_api="OpenAIModelClient / ModelRequestConfig",
            new_note="Rust 无 ModelHttpEngine 类型；ModelRequestConfig 无 idleTimeout 字段，公开客户端仅支持整体 timeout（部分 API 未公开）")
rewrite_row("流式取消/取消后迟到回调",
            new_api="OpenAIModelClient",
            new_note="Rust 无 ModelHttpEngine/cancellation API；ModelRequestConfig 无取消配置项（部分 API 未公开）")
EXTRA_BLOCKERS["流式 idleTimeout 超时"] = "部分API未公开"
EXTRA_BLOCKERS["流式取消/取消后迟到回调"] = "部分API未公开"
rewrite_row("Runner::global()/resource_mgr()/start/stop/config 生命周期",
            new_point="Runner::global()/resource_mgr()/start/stop/set_config/get_config 生命周期",
            new_api="runner::Runner",
            new_status="部分",
            new_note="部分覆盖：resource_mgr 等被间接使用；Runner 无 config() 方法，只有 set_config/get_config")
rewrite_row("HandoffTeam / HandoffOrchestrator / HandoffTool 交接路由、信号解析、完成处理",
            new_api="multi_agent::teams::{HandoffTeam, HandoffOrchestrator, HandoffTool, HandoffConfig, HandoffRequest, HandoffRoute, HandoffSignal}")
rewrite_row("make_team_session / with_standalone_invoke_context / with_standalone_stream_context",
            new_api="multi_agent::{make_team_session, with_standalone_invoke_context, with_standalone_stream_context}（亦从 multi_agent::teams 导出）")
rewrite_row("TaskManager addTask/getTask/updateTaskStatus/removeTask 查询过滤", new_api="controller::AsyncTaskManager")
rewrite_row("TaskManager copy/Task 校验/FAILED/INPUT_REQUIRED 生命周期", new_api="controller::AsyncTaskManager")
rewrite_row("LiteMemory 本地文件库读写/索引/检索",
            new_point="memory::lite MemoryIndexManager / MemoryManagerParams / SearchOptions 本地库读写/索引/检索",
            new_api="memory::lite::{MemoryIndexManager, MemoryManagerParams, SearchOptions, MemoryChunk}")
rewrite_row("execute_cmd/code 超时与取消",
            new_point="execute_cmd/execute_code 超时处理",
            new_note="公开 API 可用，当前未写用例；两个方法只有 timeout_secs 参数，没有取消入参")
rewrite_row("duplex team worker list/steer/cancel 与 supervisor_runtime_config",
            new_point="runner::duplex_team 模块级 list_duplex_workers/steer_worker/cancel_worker/supervisor_runtime_config",
            new_api="runner::duplex_team::{list_duplex_workers, steer_worker, cancel_worker, supervisor_runtime_config, DuplexWorkerSnapshot}")

# 删除无效路径/已由 ResourceMgr 覆盖的重复行
ROWS[:] = [r for r in ROWS if r[2] != "Team 中移除/重注册与标签匹配"]

# 修正 blocker/status/note 分类
def set_blocker_fields(prefix, status=None, note=None, blocker=None):
    for r in ROWS:
        if r[2].startswith(prefix):
            if status is not None: r[4] = status
            if note is not None: r[7] = note
            if blocker is not None: EXTRA_BLOCKERS[r[2]] = blocker

set_blocker_fields("parse_tool_args / normalize_python_like_json", status="否", note="公开 API 可用，当前未写用例（被 AbilityManager 间接使用，但无独立断言）", blocker="公开API可用-未写用例")
set_blocker_fields("Offloaded tool message 通过 reloaderTool 恢复原内容", status="否", note="Rust 无公开 reloaderTool API，只有 get_offloaded_messages(handle)", blocker="API未公开/内部")
set_blocker_fields("Config / AgentConfigMeta 配置与 env 元数据", status="否", note="公开 API 可用，当前未写用例（AgentSessionApi env 路径间接使用 Config，AgentConfigMeta 未独立断言）", blocker="公开API可用-未写用例")
set_blocker_fields("ContextEngineConfig 字段校验/默认值", status="否", note="公开 API 可用，当前未写用例（默认配置被测试间接使用，validate/字段边界未独立断言）", blocker="公开API可用-未写用例")
set_blocker_fields("ProcessorSpec 注册/创建/未知类型处理", status="否", note="公开 API 可用，当前未写用例（offload/compression 间接使用，未知类型错误未断言）", blocker="公开API可用-未写用例")
set_blocker_fields("ModelClientConfig 默认值、provider 校验、api_key/api_base 必填", note="公开 API 可用，当前未写用例", blocker="公开API可用-未写用例")
set_blocker_fields("未知 provider / provider 注册为空等错误校验", note="公开 API 可用，当前未写用例", blocker="公开API可用-未写用例")
set_blocker_fields("ControllerOutputConverter workflow_final raw OutputSchema 优先", note="Rust OutputData 为 Chunks/Map 类型，无 raw schema 数据形状（部分 API 形态不同）", blocker="部分API未公开")
set_blocker_fields("supplement/modify/create_dependent/unknown/multi-intent 扩展意图", note="EventHandlerWithIntentRecognition/IntentRecognizer 未公开导出；需开发暴露入口或下沉 core 内部测试", blocker="API未公开/内部")
for p in ["同配置 MCP server 复用连接并刷新工具", "配置变更 disconnect 旧连接、connect 新连接", "removeMcpServer 断开并移除工具，再添加可重连", "connect/listTools 失败回滚且不残留半注册工具", "markMcpToolServerNeedsRefresh 延迟刷新/refreshMcpServer 强制刷新"]:
    set_blocker_fields(p, note="ResourceMgr 已公开，但 McpClientProvider/register_provider 未公开，无法注入 TrackingClient 夹具（API未公开/内部）", blocker="API未公开/内部")
set_blocker_fields("WorkflowCard.tool_info 空 input_params 回退 {}", note="公开 API 可用，当前未写用例", blocker="公开API可用-未写用例")
set_blocker_fields("条件分支多目标 / CNF 组合条件", note="公开 API 可用，当前未写用例（仅覆盖单表达式分支）", blocker="公开API可用-未写用例")
set_blocker_fields("Workflow 检查点保存/恢复/中断", note="公开 API 可用，当前未写用例", blocker="公开API可用-未写用例")
set_blocker_fields("A2A ingress 幂等提交/冲突/回复/取消", note="Rust 公开面无 A2a ingress adapter（API未公开/内部）", blocker="API未公开/内部")
set_blocker_fields("A2A ingress 并发提交场景", note="Rust 公开面无 A2a ingress adapter（API未公开/内部）", blocker="API未公开/内部")
set_blocker_fields("ReActAgent 配置项：prompt_template / max_iterations / model config", status="部分", note="部分覆盖：max_iterations 有场景测试；prompt_template/model config 边界未独立覆盖", blocker="部分覆盖")
set_blocker_fields("ResourceMgr tag 匹配/查询/删除/upsert 边界", note="公开 API 可用，当前未写用例", blocker="公开API可用-未写用例")
set_blocker_fields("Persistence/Sqlite checkpointer 生命周期", note="公开 API 可用（store-sqlite 默认 full 启用），当前未写用例", blocker="公开API可用-未写用例")
set_blocker_fields("Runner::global()/resource_mgr()/start/stop/set_config/get_config 生命周期", status="部分", note="部分覆盖：resource_mgr 等被间接使用；Runner 无 config() 方法，只有 set_config/get_config", blocker="部分覆盖")
set_blocker_fields("Store 默认栈（kv/db/message/vector/index）集成", note="未迁移-公开面待评估", blocker="未迁移-公开面待评估")

# 统一分类名称
for k, v in list(EXTRA_BLOCKERS.items()):
    if v == "API未公开":
        EXTRA_BLOCKERS[k] = "API未公开/内部"

# 更新汇总范围和说明页
for i, d in enumerate(DOMAINS):
    if d[0] == "Multi-Agent":
        DOMAINS[i] = (d[0], "multi_agent::{TeamCard, TeamFactory, TeamConfig, TeamSession, BaseTeam, TeamRunner, TeamExecutionService, TeamRuntime}", *d[2:])
    if d[0] == "SysOperation":
        DOMAINS[i] = (d[0], "sys_operation::SysOperationRuntime 的读写/列目录/搜索、execute_code、execute_cmd 方法", *d[2:])

# 6) 计算阻塞类型（显式补充的 note 优先）
EXPLICIT_BLOCKERS = {
    "Runner group invoke/stream via TeamCard/TeamFactory": "公开API可用-未写用例",
    "TaskManager addTask/getTask/updateTaskStatus/removeTask 查询过滤": "公开API可用-需适配迁移",
    "TaskManager copy/Task 校验/FAILED/INPUT_REQUIRED 生命周期": "公开API可用-需适配迁移",
    "TaskScheduler 并发调度已提交任务": "公开API可用-需适配迁移",
    "TaskScheduler pauseTask/cancelTask 运行中任务": "公开API可用-需适配迁移",
    "TaskExecutor 异常 → TaskStatus.FAILED": "公开API可用-需适配迁移",
    "EventHandlerWithIntentRecognition create_task 路由到 TaskManager/Scheduler/Executor": "部分API未公开",
    "EventHandlerIntent pause/resume/cancel 路由": "部分API未公开",
    "EventQueue 订阅/发布 TaskInteraction/Completion/Failed 写入 session stream": "公开API可用-未写用例",
    "错误事件类型/无订阅 event/不支持输入处理": "公开API可用-未写用例",
    "supplement/modify/create_dependent/unknown/multi-intent 扩展意图": "API未公开",
    "TaskManagerState toMap/fromMap 跨 manager 恢复": "公开API可用-需适配迁移",
    "工具 interrupt → interaction output → InteractiveInput resume": "部分API可达-缺harness",
    "多个工具同时 interrupt，各自独立 resume": "部分API可达-缺harness",
    "interrupt 后字符串 shorthand 恢复": "部分API可达-缺harness",
    "Workflow 通过 Runner 执行/流式执行": "API为stub",
    "Runner::run_workflow / run_workflow_streaming（当前 stub）": "API为stub",
}
EXPLICIT_BLOCKERS.update(EXTRA_BLOCKERS)

def blocker_for(r):
    domain, kind, point, api, status, existing, priority, note = r
    if status == "是":
        return "已覆盖"
    if status == "部分":
        return "部分覆盖"
    if point in EXPLICIT_BLOCKERS:
        return EXPLICIT_BLOCKERS[point]
    n = note or ""
    if "stub" in n:
        return "API为stub"
    if "未公开" in n or "内部" in n or "未从" in n or "不存在" in n or "无同名" in n or "不可达" in n:
        return "API未公开/内部"
    if "夹具" in n or "harness" in n or "协议" in n or "需" in n or "适配" in n:
        return "公开API可用-需适配/夹具"
    if "公开 API 可用" in n or "已公开" in n or "未写用例" in n:
        return "公开API可用-未写用例"
    if "未迁移" in n:
        return "未迁移-公开面待评估"
    return "未编写用例"

# 9) 拆分部分API未公开：只保留公开可测子点；未公开子点及 API未公开/内部 行不进入 Excel
DROP_PARTIAL_POINTS = {
    "流式 idleTimeout 超时",
    "流式取消/取消后迟到回调",
    "ControllerOutputConverter workflow_final raw OutputSchema 优先",
    "EventHandlerWithIntentRecognition create_task 路由到 TaskManager/Scheduler/Executor",
    "EventHandlerIntent pause/resume/cancel 路由",
    "TagMatchStrategy 枚举与标签查询策略",
    "Runner::run_agent_group / run_agent_group_streaming 团队调度（TeamRef / TeamSessionRef 未导出）",
}
ROWS[:] = [r for r in ROWS if r[2] not in DROP_PARTIAL_POINTS]

# 公开可测子点（原未公开子点不写入 Excel）
add("LLM / Model 协议与压缩", "功能场景", "OpenAIModelClient 整体 HTTP timeout 行为", "OpenAIModelClient / ModelClientConfig", "否", "", "P1",
    "公开 API 可用，当前未写用例（原 idleTimeout 契约依赖受限配置项，不在此表体现）")
add("LLM / Model 协议与压缩", "功能场景", "OpenAIModelClient::stream 被 drop 后不再产出帧的公开流生命周期", "OpenAIModelClient::stream", "否", "", "P2",
    "公开 API 可用，当前未写用例（原取消/迟到回调依赖受限 engine API，不在此表体现）")
add("Controller", "功能场景", "EventHandler / EventHandlerInput 自定义处理器契约与 EventQueue 注册路由", "controller::{EventHandler, EventHandlerInput, EventQueue}", "否", "", "P1",
    "公开 API 可用，当前未写用例（原意图识别路由入口受限，不在此表体现）")
add("Common", "组件契约", "TagMatchStrategy 枚举与 ResourceMgr 标签匹配策略行为", "common::TagMatchStrategy / runner::ResourceMgr", "否", "", "P1",
    "公开 API 可用，当前未写用例（内部 tags_match/TagUpdateStrategy 不在本表）")

for p in [
    "OpenAIModelClient 整体 HTTP timeout 行为",
    "OpenAIModelClient::stream 被 drop 后不再产出帧的公开流生命周期",
    "EventHandler / EventHandlerInput 自定义处理器契约与 EventQueue 注册路由",
    "TagMatchStrategy 枚举与 ResourceMgr 标签匹配策略行为",
]:
    EXPLICIT_BLOCKERS[p] = "公开API可用-未写用例"

# 10) 第四轮核对修正：恢复 ResourceMgr MCP 生命周期、修正部分覆盖、具体化待评估项、统一 Rust 名称
# 恢复 6 个 ResourceMgr MCP 生命周期点
mcp_restore = [
    ("ResourceMgr.add_mcp_server 连接、发现工具并执行", "runner::ResourceMgr::add_mcp_server / get_mcp_tool / get_mcp_tools", "P0"),
    ("ResourceMgr 同配置 MCP server 复用连接并刷新工具", "runner::ResourceMgr::add_mcp_server / get_mcp_tools", "P1"),
    ("ResourceMgr 配置变更 disconnect 旧连接并 connect 新连接", "runner::ResourceMgr::add_mcp_server / remove_mcp_server", "P1"),
    ("ResourceMgr.remove_mcp_server 断开并移除工具，再添加可重连", "runner::ResourceMgr::remove_mcp_server / add_mcp_server", "P1"),
    ("ResourceMgr add_mcp_server connect/listTools 失败回滚且不残留工具", "runner::ResourceMgr::add_mcp_server", "P1"),
    ("ResourceMgr mark_mcp_tool_server_needs_refresh / refresh_mcp_server 刷新工具", "runner::ResourceMgr::{mark_mcp_tool_server_needs_refresh, refresh_mcp_server}", "P2"),
]
for point, api, prio in mcp_restore:
    add("Tool / MCP", "功能场景", point, api, "否", "", prio,
        "公开 API 可用，需要本地 MCP JSON-RPC/SSE 测试夹具")

# 7 行部分覆盖修正
def set_existing(prefix, existing):
    for r in ROWS:
        if r[2].startswith(prefix):
            r[5] = existing

rewrite_row("parse_tool_args / normalize_python_like_json",
            new_status="否", new_note="公开 API 可用，当前未写用例（被 AbilityManager 间接使用，但无独立断言）")
rewrite_row("Config / AgentConfigMeta 配置与 env 元数据",
            new_status="否", new_note="公开 API 可用，当前未写用例（AgentSessionApi env 路径间接使用 Config，AgentConfigMeta 未独立断言）")
rewrite_row("ContextEngineConfig 字段校验/默认值",
            new_status="否", new_note="公开 API 可用，当前未写用例（默认配置被测试间接使用，validate/字段边界未独立断言）")
rewrite_row("ProcessorSpec 注册/创建/未知类型处理",
            new_status="否", new_note="公开 API 可用，当前未写用例（offload/compression 间接使用，未知类型错误未断言）")
rewrite_row("自定义组件契约 ComponentExecutable/ComponentComposable/CallbackComponent",
            new_status="部分", new_note="部分覆盖：CallbackComponent 被 workflow 场景测试使用；ComponentExecutable/ComponentComposable 公开契约未独立覆盖")
set_existing("自定义组件契约", "core_scenario_workflow_execution::workflow_branch_should_route_by_condition_and_return_expected_result")
rewrite_row("ReActAgent 配置项：prompt_template / max_iterations / model config",
            new_status="部分", new_note="部分覆盖：max_iterations 被 agent execution 场景测试使用；prompt_template/model config 边界未独立覆盖")
set_existing("ReActAgent 配置项", "core_scenario_agent_execution::react_agent_should_execute_one_iteration_when_max_iterations_is_one")
rewrite_row("Runner::global()/resource_mgr()/start/stop/set_config/get_config 生命周期",
            new_status="部分", new_note="部分覆盖：Runner::resource_mgr/run_agent 被 runner_contract 测试使用；start/stop/set_config/get_config 未独立覆盖")
set_existing("Runner::global()", "core_runner_contract::run_agent_by_id_invokes_managed_agent_and_returns_result")

# 25 行未迁移-公开面待评估具体化
pending_rewrites = {
    "McpTransport streamable_http/sse 客户端重连与服务重启恢复": ("tools::{create_client, McpClient, McpServerConfig}", "公开 API 可用，需要本地 MCP JSON-RPC/SSE 测试夹具", "公开API可用-需适配/夹具"),
    "MCP JSON-RPC error 响应传播为错误": ("tools::{create_client, McpClient, McpServerConfig}", "公开 API 可用，需要本地 MCP JSON-RPC/SSE 测试夹具", "公开API可用-需适配/夹具"),
    "Workflow streaming / workflow_final 帧": ("workflow::Workflow::stream / session::OutputSchema", "公开 API 可用，当前未写用例", "公开API可用-未写用例"),
    "A2A AgentCard 与内部 AgentCard 转换/字段映射": ("remote_agent_access::remote_card_to_agent_card; a2a::server::build_json_rpc_card_from_json", "公开 API 可用，当前未写用例", "公开API可用-未写用例"),
    "A2A JSON-RPC 请求/响应协议编码解析": ("a2a::client::{A2aClientConfig, A2aEvent}; a2a::server::json_rpc_transport_wrapper", "公开 API 可用，需要本地 A2A HTTP/JSON-RPC 测试夹具", "公开API可用-需适配/夹具"),
    "A2A client 远程调用 invoke/stream/cancel/task 查询": ("a2a::client::{A2aClient, LfA2aClient, A2aEventStream}", "公开 API 可用，需要本地 A2A HTTP 测试夹具", "公开API可用-需适配/夹具"),
    "A2A server 请求处理、任务执行器注册与生命周期": ("a2a::server::{RustA2aExecutor, A2aAgentHandler, lf_axum_server}", "公开 API 可用，需要本地 A2A HTTP 测试夹具", "公开API可用-需适配/夹具"),
    "A2A 真实 HTTP loopback 场景": ("a2a::client::LfA2aClient / a2a::server::lf_axum_server", "公开 API 可用，需要本地 A2A HTTP 测试夹具", "公开API可用-需适配/夹具"),
    "A2A adapter affinity pin / minRevision / 终态处理": ("a2a::client::spec_mapper / adapter affinity（待确认）", "未迁移-公开面待评估（affinity pin/minRevision 的公开入口待确认）", "未迁移-公开面待评估"),
    "A2A task store 内存/Redis 持久化与恢复": ("a2a::server::tasks / RedisA2aTaskStore", "公开 API 可用，需要本地 A2A/Redis 测试夹具", "公开API可用-需适配/夹具"),
    "A2A task state 转换与时间戳/artifact 映射": ("a2a::transformer / a2a::client::spec_mapper", "公开 API 可用，当前未写用例", "公开API可用-未写用例"),
    "A2A well-known discovery / URL 解析": ("a2a::client::discovery", "公开 API 可用，当前未写用例", "公开API可用-未写用例"),
    "RemoteAgentAccess 远程 agent 执行/超时/错误": ("remote_agent_access::{register_remote_agent, get_remote_agent, A2aCapableRemoteAgent, A2aRemoteClient, StreamingRemoteAgent}", "公开 API 可用，需要本地远程 agent 测试夹具", "公开API可用-需适配/夹具"),
    "Duplex 持久化历史 reload 后从下一 revision 继续": ("duplexagent::DuplexReActAgent / session persistence", "未迁移-公开面待评估（session 持久化公开入口待确认）", "未迁移-公开面待评估"),
    "Duplex 长工具后台执行/complete 事件": ("duplexagent::async_tasks / duplexagent::schema::{BackgroundDelegationCompletionPayload, BackgroundCompletionQueryFormatter}", "公开 API 可用，需要本地长任务/事件测试夹具", "公开API可用-需适配/夹具"),
    "Duplex 取消工具 / tool release / gated cancel": ("duplexagent::schema::{GatedToolCall, GatedToolCallRegistry, GatedBargeCancelHandler, CancelTaFormatter}", "公开 API 可用，当前未写用例", "公开API可用-未写用例"),
    "Duplex merge window 占位/迟到结果合并": ("duplexagent::react / merge_window（待确认）", "未迁移-公开面待评估（merge window 公开入口待确认）", "未迁移-公开面待评估"),
    "Duplex 模型容量排队/并发请求": ("duplexagent::scheduler::{DuplexTaskExecutor, PendingFirstDuplexTaskExecutor}", "公开 API 可用，当前未写用例", "公开API可用-未写用例"),
    "Duplex matcher pre/race/edge/stopOnError/DA idle": ("duplexagent::matcher::{TaskMatcher, MatcherRegistry, MatcherRunner, MatchContext, MatchResult}", "公开 API 可用，当前未写用例", "公开API可用-未写用例"),
    "Duplex DA delegation progress/final/silent/needs_input/iteration limit": ("duplexagent::delegation::{InFlightDelegationRegistry, RemoteA2aCancelHandler}; duplexagent::schema::{RemoteDelegationProgressPayload, RemoteDelegationProgressQueryFormatter}", "公开 API 可用，当前未写用例", "公开API可用-未写用例"),
    "Duplex tool ATTEMPT_FAILED evidence/幂等重试矩阵": ("duplexagent::async_tasks / schema", "未迁移-公开面待评估（工具重试 evidence 公开入口待确认）", "未迁移-公开面待评估"),
    "Duplex parallelExempt / 降级历史 / reloadDefinition": ("duplexagent::DuplexReActAgent / duplexagent::base::DuplexControllerConfig", "未迁移-公开面待评估（parallelExempt 等公开入口待确认）", "未迁移-公开面待评估"),
    "Duplex background completion 事件/UA 提交": ("duplexagent::stream::AgentStreamEventEmitter; duplexagent::ua::commit_ta_pair", "公开 API 可用，当前未写用例", "公开API可用-未写用例"),
    "Duplex 外部 A2A ingress / session adapter 集成": ("无公开 A2a ingress adapter（API未公开/内部）", "Rust 公开面无 A2a ingress adapter，属于 API未公开/内部", "API未公开/内部"),
    "Store 默认栈（kv/db/message/vector/index）集成": ("store::{BaseKVStore, BaseDbStore, BaseMessageStore, BaseMemoryIndex, InMemoryVectorStore, OpenAiCompatibleEmbedding}", "公开 API 可用，当前未写用例", "公开API可用-未写用例"),
}
for point_prefix, (new_api, new_note, blocker) in pending_rewrites.items():
    for r in ROWS:
        if r[2].startswith(point_prefix):
            r[3] = new_api
            r[7] = new_note
            EXTRA_BLOCKERS[r[2]] = blocker

# Java 风格方法名 -> Rust 方法名
rewrite_row("TaskManager addTask/getTask/updateTaskStatus/removeTask 查询过滤",
            new_point="AsyncTaskManager add_task/get_task/update_task_status/remove_task 查询过滤")
rewrite_row("TaskManager copy/Task 校验/FAILED/INPUT_REQUIRED 生命周期",
            new_point="AsyncTaskManager 与 Task 校验/FAILED/INPUT_REQUIRED 生命周期")
rewrite_row("TaskScheduler pauseTask/cancelTask 运行中任务",
            new_point="TaskScheduler pause_task/cancel_task 运行中任务")
rewrite_row("TaskManagerState toMap/fromMap 跨 manager 恢复",
            new_point="TaskManagerState get_state/load_state 跨 manager 恢复")

# Memory 实际类型名
rewrite_row("ExternalMemory provider 注入与调用",
            new_point="memory::external MemoryProvider / MemoryRuntime provider 注入与调用",
            new_api="memory::external::{MemoryProvider, MemoryRuntime, ProviderCallContext}")
rewrite_row("MemoryEvents 钩子触发与订阅",
            new_point="memory_events MemoryEvent / MemoryEventPayload / MemoryEventSink 钩子触发与订阅",
            new_api="memory::{MemoryEvent, MemoryEventPayload, MemoryEventSink}")
rewrite_row("Dreaming 后台整理/任务生命周期",
            new_point="DreamingOrchestrator 后台整理/任务生命周期",
            new_api="memory::dreaming::DreamingOrchestrator")

for p in ["AsyncTaskManager add_task/get_task/update_task_status/remove_task 查询过滤",
          "AsyncTaskManager 与 Task 校验/FAILED/INPUT_REQUIRED 生命周期",
          "TaskScheduler pause_task/cancel_task 运行中任务",
          "TaskManagerState get_state/load_state 跨 manager 恢复"]:
    EXPLICIT_BLOCKERS[p] = "公开API可用-需适配迁移"

# 11) 新增 core_extra_contracts.rs 的 13 个测试，回填对应用例覆盖
def mark_extra(prefix, new_status, new_existing, new_note):
    for r in ROWS:
        if r[2].startswith(prefix):
            r[4] = new_status
            r[5] = new_existing
            r[7] = new_note

# 拆分 agent_registry 行：ReAct 已覆盖，Controller 注册表单独登记
for r in ROWS:
    if r[2].startswith("agent_registry register/get/remove/take"):
        r[2] = "agent_registry register/get/remove/take ReAct agent"
        r[4] = "是"
        r[5] = "core_extra_contracts::agent_registry_register_get_take_and_remove"
        r[7] = "已覆盖 ReActAgent 注册/查询/take/remove"
add("Rail / Agent 回调 / 中断", "组件契约", "Controller agent registry register/get/remove", "agents::agent_registry::{register_controller_agent, get_controller_agent, remove_controller_agent}", "否", "", "P1", "公开 API 可用，当前未写用例")

mark_extra("AgentResult / Artifact / Part", "是", "core_extra_contracts::agent_result_artifact_part_serde_contract", "已覆盖字段/JSON roundtrip")
mark_extra("SystemPromptBuilder / PromptSection / PromptMode", "是", "core_extra_contracts::system_prompt_builder_sections_modes_and_rendering", "已覆盖 section/mode/render")
mark_extra("AgentCallbackManager 注册/执行/去重/优先级", "是", "core_extra_contracts::agent_callback_manager_priority_unregister_and_clear", "已覆盖优先级/unregister/clear/has_hooks")
mark_extra("rail 写回通道", "是", "core_extra_contracts::rail_writeback_inputs_extra_force_finish_and_call_id", "已覆盖 inputs/extra/model force-finish/call_id")
mark_extra("parse_tool_args / normalize_python_like_json", "是", "core_extra_contracts::parse_tool_args_and_python_like_json_normalization", "已覆盖空串/JSON/Python-like/非法输入")
add("Rail / Agent 回调 / 中断", "组件契约", "InvocationContext 扩展槽与元数据", "agents::rail::InvocationContext", "是", "core_extra_contracts::invocation_context_extension_roundtrip", "P2", "已覆盖 query/insert/get 类型化扩展槽")
mark_extra("McpToolCard id/name/description", "是", "core_extra_contracts::mcp_tool_card_fields_and_json_contract", "已覆盖 card 字段与 JSON")
mark_extra("ToolCard/LocalFunction 同步函数调用与返回 JSON", "是", "core_extra_contracts::tool_card_and_local_function_contract", "已覆盖 ToolCard/LocalFunction invoke")
mark_extra("with_tool_timeout 超时包装与 ToolExecutionContext/Cancellation", "部分", "core_extra_contracts::tool_timeout_and_cancellation_contract", "部分覆盖：timeout + Cancellation 已覆盖，ToolExecutionContext 未覆盖")
mark_extra("ResourceMgr tag 匹配/查询/删除/upsert 边界", "是", "core_extra_contracts::resource_mgr_tag_matching_and_tool_registration_contract", "已覆盖 agent tag 查询/匹配/删除与 tool tag 注册")
mark_extra("ResourceMgr 工具注册/查询/移除", "是", "core_extra_contracts::resource_mgr_tag_matching_and_tool_registration_contract", "已覆盖带 tag 工具注册/查询/移除")
mark_extra("BaseMessageStore / InMemoryMessageStore", "是", "core_extra_contracts::in_memory_message_store_add_get_count_delete_contract", "已覆盖 add/get/count/delete")
mark_extra("InMemoryVectorStore / CollectionSchema / 检索", "是", "core_extra_contracts::in_memory_vector_store_collection_add_search_delete_contract", "已覆盖 collection 创建/写入/检索/删除")

# 12) 第四轮补全四个重点领域的公开 API 测试点
# fix merge window non-public
rewrite_row("Duplex merge window 占位/迟到结果合并",
            new_api="duplexagent::react::{merge_window, late_tool_result_merge_rail}（pub(crate) 未公开）",
            new_note="merge_window / late_tool_result_merge_rail 为 pub(crate) 且未 re-export，API未公开/内部")
EXTRA_BLOCKERS["Duplex merge window 占位/迟到结果合并"] = "API未公开/内部"

# Rail additions
rail_add = [
    ("AgentCard input_params/output_params 与 tool_info 契约", "agents::AgentCard", "P1"),
    ("AgentRail 默认契约：priority=50、tools/tool_instances/prompt_sections/init/uninit/drain/fire_mut", "agents::rail::AgentRail", "P1"),
    ("AgentCallbackEvent 全部枚举变体与 serde", "agents::rail::AgentCallbackEvent", "P1"),
    ("EventInputs 系列字段与序列化：InvokeInputs/ModelCallInputs/ToolCallInputs/ToolCallInputsWithMeta", "agents::rail::EventInputs", "P1"),
    ("AgentRef / SessionRef 抽象契约", "agents::rail::{AgentRef, SessionRef}", "P2"),
    ("InterruptRequest / ToolCallInterruptRequest / ToolInterruptEntry / ToolInterruptError / ToolInterruptionState 契约", "agents::{InterruptRequest, ToolCallInterruptRequest, ToolInterruptEntry, ToolInterruptError, ToolInterruptionState}", "P1"),
    ("session::AgentInterrupt 交互契约", "session::AgentInterrupt", "P2"),
    ("Ability 枚举与 AbilityExecutionError 类型契约", "agents::{Ability, AbilityExecutionError}", "P1"),
    ("AgentCallbackManager register_rail_shared / unregister_rail_shared", "agents::AgentCallbackManager", "P2"),
    ("BaseAgent trait 契约：invoke/stream/card/configure/register_rail/register_callback/fire_callback_event/prompt_builder", "agents::BaseAgent", "P0"),
]
for point, api, prio in rail_add:
    add("Rail / Agent 回调 / 中断", "组件契约", point, api, "否", "", prio, "公开 API 可用，当前未写用例")

# Tool / MCP additions
tool_add = [
    ("McpToolInfo 与 ToolCard::tool_info() 转换契约", "tools::{McpToolInfo, ToolInfo}; ToolCard::tool_info", "P1", "未写用例"),
    ("ToolSessionChannel trait：channel_session_id/channel_agent_id/emit_stream_chunk", "tools::ToolSessionChannel", "P1", "未写用例"),
    ("generate_mcp_tool_id 复合 key 契约", "tools::generate_mcp_tool_id", "P1", "未写用例"),
    ("McpClient 缺省方法：get_tool_info/send_custom_request/set_reconnect_hook", "tools::McpClient", "P1", "未写用例"),
    ("McpToolResult 枚举 Text/Other 与 into_string", "tools::McpToolResult", "P2", "未写用例"),
    ("ResourceMgr MCP 发现/资源方法：list_mcp_servers/list_mcp_resources/read_mcp_resource/get_mcp_tool_infos", "runner::ResourceMgr::{list_mcp_servers, list_mcp_resources, read_mcp_resource, get_mcp_tool_infos}", "P1", "夹具"),
    ("McpTaskState 字段/默认 pollIntervalMs/input_requests 校验", "tools::McpTaskState", "P1", "未写用例"),
    ("McpTaskClient / McpTaskClientCapabilities 契约", "tools::{McpTaskClient, McpTaskClientCapabilities}", "P1", "未写用例"),
    ("McpTaskToolHandle 契约", "tools::McpTaskToolHandle", "P2", "未写用例"),
    ("create_client_with_task_view task view 契约", "tools::create_client_with_task_view", "P2", "夹具"),
    ("set_request_timeout_override_seconds 公开配置入口", "tools::set_request_timeout_override_seconds", "P2", "未写用例"),
    ("McpServerConfig auth_headers/auth_query_params/verify_ssl/ssl_cert 连接侧行为", "tools::McpServerConfig", "P1", "夹具"),
    ("ToolExecutionContext 子类型：RunIdentity/WorkspaceBinding/EventSink/RuntimeEvent/ExecutionBackend", "tools::{ToolExecutionContext, RunIdentity, WorkspaceBinding, EventSink, RuntimeEvent, ExecutionBackend}", "P2", "未写用例"),
    ("Tool trait 契约与 ToolCard::with_params/with_timeout_ms/DEFAULT_TOOL_TIMEOUT", "tools::{Tool, ToolCard, DEFAULT_TOOL_TIMEOUT}", "P1", "未写用例"),
]
for point, api, prio, kind in tool_add:
    add("Tool / MCP", "组件契约" if "契约" in point or "类型" in point else "功能场景", point, api, "否", "", prio,
        "公开 API 可用，需要本地 MCP 测试夹具" if kind == "夹具" else "公开 API 可用，当前未写用例")

# Runner / Resource / Store / Checkpoint additions
runner_add = [
    ("ResourceMgr model 注册表 add_model/get_model/remove_model/list_models", "runner::ResourceMgr", "P1", "未写用例"),
    ("ResourceMgr prompt 注册表 add_prompt/get_prompt/remove_prompt/list_prompts", "runner::ResourceMgr", "P1", "未写用例"),
    ("ResourceMgr sys_operation/workflow 注册表 add/get/remove", "runner::ResourceMgr", "P1", "未写用例"),
    ("ResourceMgr agent_group 注册表 add_agent_group/get_agent_group/remove_agent_group", "runner::ResourceMgr", "P1", "未写用例"),
    ("ResourceMgr release() 与 list_agents/list_tools/list_models/list_prompts", "runner::ResourceMgr", "P1", "未写用例"),
    ("Runner::callback_framework() / is_started() / is_stopped()", "runner::Runner", "P1", "未写用例"),
    ("BaseKVStore get_by_prefix/delete_by_prefix/batch_delete/exclusive_set", "store::BaseKVStore", "P1", "未写用例"),
    ("KvOp / KvStorePipeline 各类操作契约", "store::{KvOp, KvStorePipeline}", "P1", "未写用例"),
    ("StoreError / RedisValue 类型转换与错误分类", "store::kv::{StoreError, RedisValue}", "P1", "未写用例"),
    ("CheckpointerFactory/default checkpointer/InMemoryCheckpointer/SessionSnapshot/namespace/build_key/TYPE_*", "store::checkpoint", "P1", "未写用例"),
    ("StorageCodec / MemoryDoc / MemoryIndexSearchRequest / MemoryIndexListRequest", "store::{StorageCodec, MemoryDoc, MemoryIndexSearchRequest, MemoryIndexListRequest}", "P1", "未写用例"),
    ("store 公开基础类型：BaseVectorStore/VectorSearchRequest/VectorSearchResult/VectorDataType/FieldSchema", "store::{BaseVectorStore, VectorSearchRequest, VectorSearchResult, VectorDataType, FieldSchema}", "P1", "未写用例"),
    ("store 公开消息/DB 类型：MessageAdd/MessageFilter/MessageMetadata/DbRow/DbStatement/DbValue", "store::{MessageAdd, MessageFilter, MessageMetadata, DbRow, DbStatement, DbValue}", "P1", "未写用例"),
    ("store 公开图/嵌入/运行时类型：GraphStore/Embedding/EmbeddingConfig/RuntimePinnedEmbedding/KVStoreProvider", "store::{GraphStore, Embedding, EmbeddingConfig, RuntimePinnedEmbedding, KVStoreProvider}", "P2", "未写用例"),
    ("store KV 运行时类型：Clock/ManualClock/SystemClock/RedisStore/RedisBackend/RealRedisBackend/BackendError/RedisClient/RedisStoreError/SqliteKVStore/SqliteKVStoreProvider", "store::kv", "P2", "未写用例"),
]
for point, api, prio, kind in runner_add:
    add("Runner / Resource / Store / Checkpoint", "组件契约", point, api, "否", "", prio,
        "公开 API 可用，需要夹具/集成环境" if kind == "夹具" else "公开 API 可用，当前未写用例")

# DuplexAgent additions
duplex_add = [
    ("DuplexReActAgent 基础链路：new/configure_shared/configure_from_json/configure_with_config/controller/context_engine/duplex_ability_manager/react_loop", "duplexagent::DuplexReActAgent", "P0", "未写用例"),
    ("DuplexReActAgent 执行链路：release_session/stream/stream_via_controller/invoke_controller/invoke/stream", "duplexagent::DuplexReActAgent", "P0", "夹具"),
    ("duplexagent::base：DuplexControllerApi/RailRole/WorkerBgHistoryMode/DuplexHostAgent", "duplexagent::base::{DuplexControllerApi, RailRole, WorkerBgHistoryMode, DuplexHostAgent}", "P1", "未写用例"),
    ("根导出类型：DuplexDelegationSession/DuplexAgentStream/StreamFrame/DuplexAsyncDelegationHandoff/DuplexGatedToolKeys", "duplexagent::{DuplexDelegationSession, DuplexAgentStream, StreamFrame, DuplexAsyncDelegationHandoff, DuplexGatedToolKeys}", "P1", "未写用例"),
    ("duplexagent::ability 四个公开子模块", "duplexagent::ability::{duplex_mcp_tool_adapter, remote_a2a_tool_executor, tool_call_json_support, tool_info_list_support}", "P2", "未写用例"),
    ("async_tasks：McpAsyncTaskProgressPayload/QueryFormatter/ResultSink/Context/after_progress_settled/resolve_progress_payload/AsyncTaskKwargs", "duplexagent::async_tasks", "P1", "未写用例"),
    ("delegation：SupersededHostTaskStore / set_remote_a2a_cancel_handler", "duplexagent::delegation::{SupersededHostTaskStore, set_remote_a2a_cancel_handler}", "P1", "未写用例"),
    ("local_async：LocalAsyncToolRegistry/LocalAsyncToolService/CompletionInfo/events/merge/task", "duplexagent::local_async", "P1", "未写用例"),
    ("matcher：MatcherRunResult / TimelineTracker 等契约", "duplexagent::matcher::{MatcherRunResult, TimelineTracker}", "P2", "未写用例"),
    ("react：BackgroundCompletionPolicy/ReactRuntimeConfig/ReActTaskExecutor/ToolExposureMode/ToolExposurePolicy", "duplexagent::react::{BackgroundCompletionPolicy, ReactRuntimeConfig, ReActTaskExecutor, ToolExposureMode, ToolExposurePolicy}", "P1", "未写用例"),
    ("schema：GatedToolCallKeys/InFlightDelegationKeys/GatedCancelSide/DefaultBackgroundCompletionQueryFormatter/DefaultInFlightPlaceholderFormatter/InFlightPlaceholderContent/InFlightPlaceholderFormatter/SyntheticTaContent/default_registry", "duplexagent::schema", "P1", "未写用例"),
    ("stream：AgentStreamEventType", "duplexagent::stream::AgentStreamEventType", "P2", "未写用例"),
    ("duplex_team：DuplexProgressMode/DuplexProgressSink/set_global_progress_sink/forward_progress_event_to_team_events", "runner::duplex_team", "P1", "夹具"),
    ("duplex_turns 其余导出：DuplexTurnConfig/Snapshot/StartRequest/Status/TurnKind/TurnCancelReason/SupersedeMode/Request/Ack/LateDelivery/LateWorkerResult/DuplexLateResultPolicy/DuplexTurnExecutor/DuplexTurnContext/DuplexTurnEventSink/forward_turn_event_to_team_events", "runner::duplex_turns", "P1", "未写用例"),
]
for point, api, prio, kind in duplex_add:
    add("DuplexAgent", "组件契约" if "契约" in point or "类型" in point else "功能场景", point, api, "否", "", prio,
        "公开 API 可用，需要夹具" if kind == "夹具" else "公开 API 可用，当前未写用例")

# 13) 补全其余 10 个领域的公开 API 测试点（名称级审计后筛选，不加入不公开项）
# 公共基础 / Schema
add("公共基础 / 消息 / Schema", "组件契约", "UserMessage::multimodal 多模态 parts 内容契约", "UserMessage::multimodal", "否", "", "P1", "公开 API 可用，当前未写用例")
add("公共基础 / 消息 / Schema", "组件契约", "AssistantMessage::to_api_dict 嵌套 tool_calls/usage/finish_reason 输出契约", "AssistantMessage::to_api_dict", "否", "", "P1", "公开 API 可用，当前未写用例")

# Session / Context
for point, api, prio, note in [
    ("ModelContext set_tools/get_tools 工具列表契约", "context::ModelContext::{set_tools, get_tools}", "P1", "公开 API 可用，当前未写用例"),
    ("ModelContext get_offloaded_messages 与 offload 缓冲读取", "context::ModelContext::get_offloaded_messages", "P1", "公开 API 可用，当前未写用例"),
    ("ModelContext compress_context 主动压缩与 processor 选择", "context::ModelContext::compress_context", "P1", "公开 API 可用，当前未写用例"),
    ("ContextProcessor 钩子契约：processor_type/trigger/on_add/on_get/save/load", "context::ContextProcessor", "P1", "公开 API 可用，当前未写用例"),
    ("OffloadType / ProcessResult 与 ProcessorContext 契约", "context::{OffloadType, ProcessResult, ProcessorContext}", "P1", "公开 API 可用，当前未写用例"),
    ("ProcessorFactory / register_processor / has_processor 注册契约", "context::{ProcessorFactory, register_processor, has_processor}", "P1", "公开 API 可用，当前未写用例"),
    ("create_agent_session / create_workflow_session / create_agent_team_session 会话工厂", "session::{create_agent_session, create_workflow_session, create_agent_team_session}", "P1", "公开 API 可用，当前未写用例"),
    ("TraceSchema 契约与 OutputSchema 转换", "session::{TraceSchema, OutputSchema}", "P2", "公开 API 可用，当前未写用例"),
    ("offload_messages 辅助函数契约", "context::offload_messages", "P2", "公开 API 可用，当前未写用例"),
]:
    add("Session / Context", "组件契约", point, api, "否", "", prio, note)

# LLM / Model
for point, api, prio, note in [
    ("Model::invoke_with_config / stream_with_config 每次调用配置覆盖", "models::Model::{invoke_with_config, stream_with_config}", "P1", "公开 API 可用，当前未写用例"),
    ("Model::with_client / request_config / supports_kv_cache_release 契约", "models::Model::{with_client, request_config, supports_kv_cache_release}", "P1", "公开 API 可用，当前未写用例"),
    ("PromptTemplate::from_messages / to_messages / with_name 模板转换", "models::PromptTemplate::{from_messages, to_messages, with_name}", "P1", "公开 API 可用，当前未写用例"),
    ("CustomModelEvent / CustomModelEventSink / CustomModelRequest / CancelOutcome 契约", "models::{CustomModelEvent, CustomModelEventSink, CustomModelRequest, CancelOutcome}", "P2", "公开 API 可用，当前未写用例"),
    ("clear_custom_models / unregister_custom_model / register_factory / get_factory / BaseModelClient 契约", "models::{clear_custom_models, unregister_custom_model, register_factory, get_factory, BaseModelClient}", "P1", "公开 API 可用，当前未写用例"),
    ("Model::generate_image/generate_speech/generate_video 能力占位契约", "models::Model::{generate_image, generate_speech, generate_video}", "P2", "公开 API 可用，但能力尚未实现，返回 not implemented 错误"),
]:
    add("LLM / Model 协议与压缩", "组件契约" if "契约" in point else "功能场景", point, api, "否", "", prio, note or "公开 API 可用，当前未写用例")
EXPLICIT_BLOCKERS["Model::generate_image/generate_speech/generate_video 能力占位契约"] = "公开API可用-能力未实现"

# Controller
for point, api, prio in [
    ("TaskFilter 构造与校验：by_task_id/by_task_ids/by_session_id/by_user_id/by_status/root_tasks/by_highest_priority", "controller::TaskFilter", "P1"),
    ("TaskCompletionEvent / TaskInteractionEvent / TaskFailedEvent / FollowUpEvent / ControllerEvent 契约", "controller::{TaskCompletionEvent, TaskInteractionEvent, TaskFailedEvent, FollowUpEvent, ControllerEvent}", "P1"),
    ("CancelCheckResult / PauseCheckResult / TaskExecutorDependencies 契约", "controller::{CancelCheckResult, PauseCheckResult, TaskExecutorDependencies}", "P1"),
]:
    add("Controller", "组件契约", point, api, "否", "", prio, "公开 API 可用，当前未写用例")

# Workflow / Graph
for point, api, prio in [
    ("Workflow::from_config / draw / invoke_sub / stream_sub / end_comp_id 公开方法", "workflow::Workflow", "P1"),
    ("EndConfig / WorkflowExecutionState / WorkflowOutput / WorkflowChunk 契约", "workflow::{EndConfig, WorkflowExecutionState, WorkflowOutput, WorkflowChunk}", "P1"),
    ("ExpressionCondition / NumberCondition 条件表达式契约", "workflow::{ExpressionCondition, NumberCondition, Condition}", "P1"),
    ("ComponentConfig / ComponentState / WorkflowComponent / with_callbacks 组件契约", "workflow::{ComponentConfig, ComponentState, WorkflowComponent, with_callbacks}", "P1"),
    ("HTTP 组件配置族：HttpAuthConfig/HttpRetryConfig/HttpRateLimitConfig/HttpResponseHandlingConfig", "workflow::{HttpAuthConfig, HttpRetryConfig, HttpRateLimitConfig, HttpResponseHandlingConfig}", "P2"),
    ("HTTP 请求配置：HttpRequestParamConfig/HttpRequestBodyConfig/HttpComponentConfig", "workflow::{HttpRequestParamConfig, HttpRequestBodyConfig, HttpComponentConfig}", "P2"),
    ("IntentDetectionCompConfig / QuestionerConfig / FieldInfo 契约", "workflow::{IntentDetectionCompConfig, QuestionerConfig, FieldInfo}", "P1"),
]:
    add("Workflow / Graph", "组件契约", point, api, "否", "", prio, "公开 API 可用，当前未写用例")

# A2A / Remote
for point, api, prio, kind in [
    ("A2A 客户端合并辅助：merge_events/merge_raw_events/client_event_to_map", "a2a::client::event_merger", "P1", "未写用例"),
    ("A2aRequestContext / RemoteA2aAttachConfig / RemoteAbilityLifecycle 契约", "a2a::server::A2aRequestContext; remote_agent_access::{RemoteA2aAttachConfig, RemoteAbilityLifecycle}", "P1", "未写用例"),
    ("远程 agent 描述/结果/流帧：RemoteAgentDescriptor/RemoteInvokeResult/RemoteStreamFrame/RemoteClientConfig/RemoteClientFactory/RemoteClientProvider", "remote_agent_access", "P1", "未写用例"),
    ("attach/detach/unregister remote agent 与 lifecycle hook 注册", "remote_agent_access::{attach_remote_a2a_agent, detach_remote_a2a_agent, unregister_remote_agent, set_remote_ability_lifecycle_hook}", "P1", "夹具"),
    ("MqRemoteClient 消息队列远程客户端契约", "remote_agent_access::remoteclient::MqRemoteClient", "P2", "夹具"),
]:
    add("A2A / Remote", "功能场景" if kind == "夹具" else "组件契约", point, api, "否", "", prio,
        "公开 API 可用，需要远程/消息队列测试夹具" if kind == "夹具" else "公开 API 可用，当前未写用例")

# Common
for point, api, prio in [
    ("build_error 系列 / StatusCodeTemplate / ExceptionClass / StatusCodeSpec 错误构造契约", "common::exception::{build_error, StatusCodeTemplate, ExceptionClass, StatusCodeSpec}", "P1"),
    ("错误分类方法 is_execution/is_fatal/is_recoverable/is_validation/resolve_exception", "common::exception", "P1"),
    ("Loggers 日志入口与 LogLevel 设置", "common::logging::{Loggers, LogLevel}", "P2"),
    ("MessageQueueConfig / PulsarConfig / DistributedConfig 契约", "common::runner_config", "P2"),
    ("get_runner_config / set_runner_config 与 BaseCard::with_id", "common::{get_runner_config, set_runner_config}; common::schema::BaseCard::with_id", "P1"),
]:
    add("Common", "组件契约", point, api, "否", "", prio, "公开 API 可用，当前未写用例")

# Memory
for point, api, prio, kind in [
    ("concrete external providers：Mem0MemoryProvider/HttpMemoryProvider/InMemoryMemoryProvider/PluginMemoryProvider/OpenJiuwenMemoryProvider", "memory::external", "P1", "未写用例"),
    ("LongTermMemoryBuilder / LongTermMemoryLite 构建与生命周期", "memory::long_term / memory::long_term_memory_lite", "P1", "未写用例"),
    ("LiteWriteRequest / LiteRecallRequest / WorkspaceView / MemoryChunk 契约", "memory::lite::{LiteWriteRequest, LiteRecallRequest, WorkspaceView, MemoryChunk}", "P1", "未写用例"),
    ("MemoryEvent 五个事件常量与 MemoryEventPayload/Sink 契约", "memory::memory_events", "P1", "未写用例"),
    ("DreamingHealth / DreamingOrchestrator 配置与健康状态", "memory::dreaming", "P2", "未写用例"),
    ("HostMemoryStorage / AesStorageCodec / DistributedLock 契约", "memory::long_term / memory::lite", "P2", "未写用例"),
    ("memory::lite memory_tools / coding_memory_tools 公开工具面", "memory::lite::{memory_tools, coding_memory_tools}", "P1", "夹具"),
]:
    add("Memory", "功能场景" if kind == "夹具" else "组件契约", point, api, "否", "", prio,
        "公开 API 可用，需要绑定/夹具" if kind == "夹具" else "公开 API 可用，当前未写用例")

# SysOperation
for point, api, prio in [
    ("SysOperationCard / OperationMode / LocalWorkConfig 契约", "sys_operation::{SysOperationCard, OperationMode, LocalWorkConfig}", "P1"),
    ("CodeOutcome / ReadFileOutcome / WriteFileOutcome / FileEntry 结果契约", "sys_operation::{CodeOutcome, ReadFileOutcome, WriteFileOutcome, FileEntry}", "P1"),
]:
    add("SysOperation", "组件契约", point, api, "否", "", prio, "公开 API 可用，当前未写用例")

# Multi-Agent
for point, api, prio, kind in [
    ("TeamCore / HandoffSignal / HandoffCompletion / HandoffOutcome / HandoffTeamConfig / TeamInterruptSignal", "multi_agent::teams / multi_agent::team::TeamCore", "P1", "未写用例"),
    ("extract_handoff_signal / extract_interrupt_signal / flush_team_session", "multi_agent::teams::{extract_handoff_signal, extract_interrupt_signal, flush_team_session}", "P1", "未写用例"),
    ("HierarchicalTeamConfig / HierarchicalMsgbusTeam / HierarchicalToolsTeam", "multi_agent::teams::HierarchicalTeamConfig", "P2", "未写用例"),
    ("TeamExecutionEventType / TeamExecutionStatus / TeamExecutionErrorCode / TeamExecutionHandle / TeamExecutionSnapshot / TeamStartRequest / LatePolicy / TeamCancelReason / MAX_TEAM_TASKS", "multi_agent::execution", "P1", "未写用例"),
    ("install_global_observer / TeamExecutionObserver / TeamEventSink 事件观察契约", "multi_agent::execution::{install_global_observer, TeamExecutionObserver, TeamEventSink}", "P2", "未写用例"),
    ("MessageBusConfig / TeamRuntime RuntimeConfig 契约", "multi_agent::team_runtime::{MessageBusConfig, RuntimeConfig}", "P1", "未写用例"),
]:
    add("Multi-Agent", "功能场景" if kind == "夹具" else "组件契约", point, api, "否", "", prio,
        "公开 API 可用，需要夹具" if kind == "夹具" else "公开 API 可用，当前未写用例")

# 移除所有阻塞为 API未公开/内部、部分API未公开、API为stub 的行
ROWS[:] = [r for r in ROWS if blocker_for(r) not in ("API未公开/内部", "部分API未公开", "API为stub")]

# 去重：保留已重写的 TeamExecutionService 汇总行，删除新增的重复任务列表行
ROWS[:] = [r for r in ROWS if r[2] != "TeamExecutionService 任务 start/run_task/cancel/status/result/list_open/release_session/sweep"]

# sort by domain order + stable original order for unlisted
domain_order = {d[0]: i for i, d in enumerate(DOMAINS)}
order_index = {id(r): i for i, r in enumerate(ROWS)}
ROWS.sort(key=lambda r: (domain_order.get(r[0], 999), order_index[id(r)]))

# 校验已登记的测试函数引用
import glob, re, os
test_dir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "tests")
all_tests = set()
for path in glob.glob(os.path.join(test_dir, "*.rs")):
    lines = open(path, encoding="utf-8").read().splitlines()
    for i, line in enumerate(lines):
        if "#[test]" in line or "#[tokio::test" in line:
            for j in range(i + 1, min(i + 4, len(lines))):
                m = re.search(r"\bfn\s+([A-Za-z0-9_]+)\s*\(", lines[j])
                if m:
                    all_tests.add(m.group(1))
                    break
mapped_tests = set()
for r in ROWS:
    if r[5]:
        for m in re.finditer(r"::([A-Za-z0-9_]+)", r[5]):
            mapped_tests.add(m.group(1))
print("unmapped tests:", sorted(all_tests - mapped_tests))

# ---------- Build workbook ----------
wb = Workbook()
ws = wb.active
ws.title = "测试点明细"

headers = ["序号", "领域 / 公开组件", "测试类型", "具体测试点", "关联公开 API / 组件", "是否有对应用例", "阻塞 / 缺口类型", "现有对应用例（文件::测试名）", "优先级", "备注 / 缺口建议"]
ws.append(headers)

header_fill = PatternFill("solid", fgColor="1F4E78")
header_font = Font(bold=True, color="FFFFFF", size=11)
thin = Side(style="thin", color="D9E2F3")
border = Border(left=thin, right=thin, top=thin, bottom=thin)
for c in range(1, len(headers) + 1):
    cell = ws.cell(row=1, column=c)
    cell.fill = header_fill
    cell.font = header_font
    cell.alignment = Alignment(horizontal="center", vertical="center", wrap_text=True)
    cell.border = border

status_fills = {
    "是": PatternFill("solid", fgColor="C6EFCE"),
    "部分": PatternFill("solid", fgColor="FFEB9C"),
    "否": PatternFill("solid", fgColor="FFC7CE"),
}

for idx, r in enumerate(ROWS, start=2):
    domain, kind, point, api, status, existing, priority, note = r
    blocker = blocker_for(r)
    values = [idx - 1, domain, kind, point, api, status, blocker, existing, priority, note]
    for j, v in enumerate(values, start=1):
        cell = ws.cell(row=idx, column=j, value=v)
        cell.alignment = Alignment(vertical="top", wrap_text=True)
        cell.border = border
    status_cell = ws.cell(row=idx, column=6)
    status_cell.fill = status_fills.get(status, PatternFill())
    status_cell.alignment = Alignment(horizontal="center", vertical="top")
    blocker_cell = ws.cell(row=idx, column=7)
    if blocker in ("已覆盖",):
        blocker_cell.fill = PatternFill("solid", fgColor="E2EFDA")
    elif blocker in ("公开API可用-未写用例", "公开API可用-需适配迁移", "公开API可用-需适配/夹具"):
        blocker_cell.fill = PatternFill("solid", fgColor="FFF2CC")
    elif blocker in ("API未公开/内部", "API为stub", "部分API未公开"):
        blocker_cell.fill = PatternFill("solid", fgColor="FCE4D6")
    ws.cell(row=idx, column=1).alignment = Alignment(horizontal="center", vertical="top")
    ws.cell(row=idx, column=9).alignment = Alignment(horizontal="center", vertical="top")

widths = [6, 30, 10, 58, 30, 12, 24, 48, 8, 42]
for i, w in enumerate(widths, start=1):
    ws.column_dimensions[get_column_letter(i)].width = w
ws.freeze_panes = "A2"
ws.auto_filter.ref = f"A1:J{ws.max_row}"
ws.row_dimensions[1].height = 32

# ---------- Summary sheet ----------
ws2 = wb.create_sheet("领域汇总")
summary_headers = ["领域 / 公开组件", "公开组件范围", "组件契约点（估）", "功能场景点（估）", "小计（估）", "现有用例条数（迁移包）", "明细点数", "明细-是", "明细-部分", "明细-否", "明细-唯一用例函数数"]
ws2.append(summary_headers)
for c in range(1, len(summary_headers) + 1):
    cell = ws2.cell(row=1, column=c)
    cell.fill = header_fill
    cell.font = header_font
    cell.alignment = Alignment(horizontal="center", vertical="center", wrap_text=True)
    cell.border = border

for domain, scope, c_est, f_est, total_est, existing_count in DOMAINS:
    subset = [r for r in ROWS if r[0] == domain]
    yes = sum(1 for r in subset if r[4] == "是")
    partial = sum(1 for r in subset if r[4] == "部分")
    no = sum(1 for r in subset if r[4] == "否")
    uniq = set()
    for r in subset:
        if r[5]:
            for m in re.finditer(r"::([A-Za-z0-9_]+)", r[5]):
                uniq.add(m.group(1))
    ws2.append([domain, scope, c_est, f_est, total_est, existing_count, len(subset), yes, partial, no, len(uniq)])

for row in ws2.iter_rows(min_row=2, max_row=ws2.max_row):
    for cell in row:
        cell.border = border
        cell.alignment = Alignment(vertical="top", wrap_text=True)
        if cell.column in (6, 7, 8, 9, 10, 11):
            cell.alignment = Alignment(horizontal="center", vertical="top")
ws2.freeze_panes = "A2"
ws2.auto_filter.ref = f"A1:K{ws2.max_row}"
for i, w in enumerate([34, 52, 14, 14, 14, 18, 10, 10, 10, 10, 18], start=1):
    ws2.column_dimensions[get_column_letter(i)].width = w

# ---------- Legend / notes sheet ----------
ws3 = wb.create_sheet("说明")
notes = [
    ["字段", "说明"],
    ["测试点粒度", "一个可观测行为、一个公开 API 契约或一个端到端场景断言组为 1 个测试点。"],
    ["是否有对应用例-是", "tests/agent_core_rust 中已有对应测试函数覆盖（按 Rust 当前行为断言）。"],
    ["是否有对应用例-部分", "已有间接/部分覆盖，但缺少独立断言或缺少关键边界。"],
    ["是否有对应用例-否", "当前迁移包没有对应用例；具体原因见「阻塞 / 缺口类型」列。"],
    ["阻塞 / 缺口类型说明", "已覆盖、部分覆盖、公开API可用-未写用例、公开API可用-需适配迁移、公开API可用-需适配/夹具、未迁移-公开面待评估。"],
    ["范围过滤说明", "本清单只保留公开 API 可测/待评估的测试点；原「API未公开/内部」行、「部分API未公开」中拆出的未公开子点以及已确认的 API stub 行（Runner::run_workflow*）不写入本 Excel。部分API未公开的公开子点已单独拆出保留。"],
    ["现有用例条数（迁移包）", "29 个测试文件共 119 个测试函数（当前 119 passed，0 ignored）。明细行中同一测试函数可能支撑多个测试点，覆盖广度以「明细-唯一用例函数数」为准。"],
    ["唯一用例函数数口径", "按领域分别统计，跨领域复用的测试函数会在多个领域各计一次；全部明细合并后的全局唯一测试函数数为 119。"],
    ["修订说明", "已补充 Common / Memory / SysOperation / Multi-Agent 四个模块，补齐 6 个漏登记测试、遗漏公开接口，并修正 TeamCard/AsyncTaskManager/interrupt/Runner workflow 等原因。Plugin / Skills 是公开模块，但本次不纳入框架底层契约测试范围。"],
    ["估算数量", "组件契约点/功能场景点为按公开门面和测试粒度给出的预算估算，不是源码统计值。"],
    ["注意", "Rust core 的 5720+ 内部单测属于开发单元测试，不计入此黑盒测试点清单。"],
]
for r in notes:
    ws3.append(r)
for c in range(1, 3):
    cell = ws3.cell(row=1, column=c)
    cell.fill = header_fill
    cell.font = header_font
    cell.border = border
for row in ws3.iter_rows(min_row=2, max_row=ws3.max_row):
    for cell in row:
        cell.border = border
        cell.alignment = Alignment(vertical="top", wrap_text=True)
ws3.column_dimensions["A"].width = 26
ws3.column_dimensions["B"].width = 100

out = r"E:\01_ADS\07_jenkins_artifacts\agent-core-rust\tests\agent_core_rust\rust_framework_test_points.xlsx"
wb.save(out)

print("rows", len(ROWS))
from collections import Counter
print("status", Counter(r[4] for r in ROWS))
print("by_domain")
for domain, *_ in DOMAINS:
    subset = [r for r in ROWS if r[0] == domain]
    print(domain, len(subset), Counter(r[4] for r in subset))
print("saved", out)
