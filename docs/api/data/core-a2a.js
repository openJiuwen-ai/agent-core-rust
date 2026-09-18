// core 体系数据 · 收尾分片：任务与回调 / 常量族 / 主调用链 / A2A 与 rails
// 条目字段说明见 index.html 顶部数据模型注释。
const DOC_CORE_A2A = [
  {
    id: 'type-model-context-ref',
    module: '内部类',
    name: 'ModelContextRef（模型上下文引用协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:252',
    summary: '模型上下文引用 trait：rail 上下文里统一访问模型上下文的协议。',
    detail: '模型上下文引用协议（AgentCallbackContext.context 的元素）：\n'
      + 'rail 经它触达模型上下文面（消息 / 工具等）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-task',
    module: '内部数据结构',
    name: 'Task（任务）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/task.rs:83',
    summary: '任务：会话 / 类型 / 优先级 / 输入帧 / 输出 / 状态 / 父子关系。',
    detail: '任务（TaskManager.tasks 的元素）：\n'
      + '1. session_id / task_id / task_type / description：身份与类型；\n'
      + '2. priority：优先级；inputs / outputs：输入帧与输出；\n'
      + '3. status：任务状态；parent_task_id / context_id：父子与上下文。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'session_id / task_id / task_type', type: 'String', desc: '会话 / 任务 / 类型' },
      { name: 'description / priority', type: 'Option<String> / i32', desc: '描述与优先级' },
      { name: 'inputs / outputs', type: 'Vec<DataFrame> / Vec<OutputSchema>', desc: '输入帧与输出', typeLinks: { DataFrame: 'type-data-frame' } },
      { name: 'status', type: 'TaskStatus', typeLinks: { TaskStatus: 'type-task-status' }, desc: '任务状态' },
      { name: 'parent_task_id / context_id', type: 'Option<String>', desc: '父子与上下文' },
    ],
  },

  {
    id: 'type-running-tasks-map',
    module: '内部数据结构',
    name: 'RunningTasksMap（运行任务表）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/scheduler/background_completion_pin_policy.rs:25',
    summary: '类型别名：Arc<Mutex<HashMap<String, RunningTaskEntry>>>——运行中任务快照表。',
    detail: '类型别名：运行中任务快照表（BackgroundCompletionPinPolicy.running_tasks）。\n\n'
      + 'RunningTaskEntry 为私有类型（task_scheduler.rs 内部），本别名是共享访问入口。',
    fresh: true,
    request: [],
    response: [],
    defs: [
      {
        name: 'RunningTasksMap（类型别名）',
        path: 'duplexagent/scheduler/background_completion_pin_policy.rs:25',
        desc: 'taskId → 运行条目，互斥 + Arc 共享。',
        code: 'pub type RunningTasksMap = Arc<Mutex<HashMap<String, RunningTaskEntry>>>;',
      },
    ],
  },

  {
    id: 'type-react-agent',
    module: '内部类',
    name: 'ReActAgent（单 agent ReAct 执行体）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/react_agent.rs:45',
    summary: '单 agent ReAct 执行体（singleagent 侧；duplex 用 ReactLoop）。',
    detail: '单 agent ReAct 执行体（singleagent 侧）：\n'
      + 'callback_manager + 能力注册表 + ReAct 循环（duplex 侧对应 ReactLoop）。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'type-task-status',
    module: '内部数据结构',
    name: 'TaskStatus（任务状态）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/task.rs:17',
    summary: '任务状态枚举：Submitted / Working / Paused / InputRequired / Completed / Canceled / Failed / Waiting / Unknown。',
    detail: '任务状态枚举（Task.status / AgentResult.status 的取值）：\n'
      + '九个状态：Submitted / Working / Paused / InputRequired / Completed / Canceled / Failed / Waiting / Unknown。\n\n'
      + 'as_str()：线缆值（kebab-case，AgentResult.status 的 serde 匹配）。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'as_str()', params: '无', returns: "&'static str", desc: '线缆值（kebab-case）' },
    ],
  },

  {
    id: 'type-task-manager-state',
    module: '内部数据结构',
    name: 'TaskManagerState（任务管理器状态）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/modules/task_manager.rs:537',
    summary: '任务管理器状态（enable_task_persistence 时的持久化载荷）。',
    detail: '任务管理器状态（TaskManager 的持久化载荷）：\n'
      + 'ControllerConfig.enable_task_persistence 开启时，任务状态跨会话存 / 取。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-hook-type',
    module: '内部数据结构',
    name: 'HookType（钩子类型）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/callback/types.rs:64',
    summary: '回调钩子类型枚举（CallbackFramework.hooks 的键）。',
    detail: '回调钩子类型枚举（CallbackFramework.hooks 的键）：\n'
      + '事件生命周期各阶段的钩子分类。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-circuit-breaker-filter',
    module: '内部类',
    name: 'CircuitBreakerFilter（熔断过滤器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/callback/filter.rs:374',
    summary: '熔断过滤器（EventFilter 实现）：连续失败后熔断回调触发。',
    detail: '熔断过滤器（EventFilter 实现，CallbackFramework.circuit_breakers 的元素）：\n'
      + '连续失败达到阈值后熔断，阻止后续回调触发（保护下游）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-simple-agent-interaction',
    module: '内部数据结构',
    name: 'SimpleAgentInteraction（简单交互上下文）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/interaction.rs:208',
    summary: '简单交互上下文（AgentSessionApi.interaction 的元素）。',
    detail: '简单交互上下文（AgentSessionApi.interaction 的元素）：\n'
      + '会话交互的简单上下文（交互轮次等）。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'type-tracer',
    module: '内部类',
    name: 'Tracer（追踪器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/tracer/tracer.rs:27',
    summary: '会话追踪器（AgentSession.tracer）：trace 流的 span 管理。',
    detail: '会话追踪器（AgentSession.tracer）：\n'
      + 'trace 流的 span 管理（TraceAgentSpan 等）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-trace-agent-span',
    module: '内部数据结构',
    name: 'TraceAgentSpan（agent trace span）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/tracer/span.rs:205',
    summary: 'agent 的 trace span（AgentSession.agent_span）。',
    detail: 'agent 的 trace span（AgentSession.agent_span）：\n'
      + 'trace 流里 agent 级的 span（起止与属性）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-callback-metrics',
    module: '内部数据结构',
    name: 'CallbackMetrics（回调指标）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/callback/types.rs:330',
    summary: '回调指标（CallbackFramework.metrics 的元素；Builder 构造）。',
    detail: '回调指标（CallbackFramework.metrics 的元素）：\n'
      + '回调触发次数 / 耗时等指标（CallbackMetricsBuilder 构造）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-react-runtime-config-builder',
    module: '内部类',
    name: 'ReactRuntimeConfigBuilder（ReAct 运行配置构造器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/react/react_runtime_config.rs:165',
    summary: 'ReactRuntimeConfig 的 Builder（链式构造）。',
    detail: 'ReactRuntimeConfig 的 Builder（链式构造）：\n'
      + '逐项设置 react_config / prompt / 策略 / 处理器等后 build 出 ReactRuntimeConfig。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'fn-model-client-factory',
    module: '内部类',
    name: 'create_model_client()（模型 client 工厂）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/foundation/llm/model_clients/client.rs:391',
    summary: '按 ModelClientConfig 构建 BaseModelClient（register_factory 注册的工厂优先）。',
    detail: '模型 client 工厂函数（Model::new 内部调用）：\n'
      + '1. 按 ModelClientConfig 的 provider 查已注册工厂（register_factory）；\n'
      + '2. 命中 → 工厂构建；未命中 → 内置实现（错误）。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'create_model_client(config, request_config)', params: '&ModelClientConfig, &ModelRequestConfig', returns: 'Result<Box<dyn BaseModelClient>, BaseError>', desc: '构建模型 client', paramsLinks: { ModelClientConfig: 'type-model-client-config', ModelRequestConfig: 'type-model-request-config' }, returnsLinks: { BaseModelClient: 'type-base-model-client' } },
      { name: 'register_factory(factory)', params: 'Arc<dyn ModelClientFactory>', paramsLinks: { ModelClientFactory: 'type-model-client-factory' }, returns: '无', desc: '注册自定义工厂（provider 覆盖）' },
    ],
  },
{
    id: 'type-model-client-factory',
    module: '内部类',
    name: 'ModelClientFactory（模型 client 工厂协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/llm/model_clients/client.rs:335',
    summary: '模型 client 工厂 trait：register_factory 注册、create_model_client 按配置构建。',
    detail: '模型 client 工厂协议（register_factory / create_model_client 的 SPI）：\n'
      + '按 ModelClientConfig 的 provider 分发构建 BaseModelClient；宿主可注册自定义工厂覆盖内置实现。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-callback-manager',
    module: '内部类',
    name: 'CallbackManager（会话回调管理器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/callback.rs:41',
    summary: '会话回调管理器（AgentSession.callback_manager）。',
    detail: '会话回调管理器（AgentSession.callback_manager）：\n'
      + '会话级的回调注册与触发（区别于 rail 层的 AgentCallbackManager）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-config',
    module: '内部数据结构',
    name: 'Config（会话配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/config.rs:160',
    summary: '会话配置（AgentSession.config，Arc 共享）。',
    detail: '会话配置（AgentSession.config，Arc 共享）：\n'
      + '会话级配置（envs 等）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-in-flight-delegation-keys',
    module: '内部类',
    name: 'InFlightDelegationKeys（in-flight 委派键常量族）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/schema/in_flight_delegation_keys.rs:9',
    highlight: true,
    summary: 'in-flight / 后台委派的状态与 metadata 键常量族（24 个 &str 常量，单元结构体关联常量）：状态键 + background 事件族 + remote/mcp 进度事件族。',
    detail: 'in-flight / 后台委派的状态与 metadata 键常量族（单元结构体 + 关联 &str 常量，调用处写法 InFlightDelegationKeys::STATE_KEY）。\n\n'
      + '三大用途：\n'
      + '1. 会话状态键（STATE_KEY / SUPERSEDED_HOST_STATE_KEY / STATE_HOST_A2A_TASK_MAP）：pending remote delegation store 与宿主→A2A 映射的状态存取；\n'
      + '2. 事件身份与字段 metadata：合成 InputEvent 按这些键打标（mcp_async_task_progress / remote_delegation_progress / background_delegation_complete 三族），执行器与 rail 按同键读标路由；\n'
      + '3. 载荷随行键（*_PAYLOAD）：to_notify_map 完整载荷随事件走。\n\n'
      + '消费方：react_task_executor（读标路由 / settle）、McpAsyncTaskProgressPayload / RemoteDelegationProgressPayload / BackgroundDelegationCompletionPayload（to_input_event* 打标）、消息 metadata 一致性（METADATA_BACKGROUND_COMPLETION 与 MessageMetadataKeys 对齐）。',
    detailLinks: { McpAsyncTaskProgressPayload: 'type-mcp-async-task-progress-payload' },
    request: [],
    response: [],
    fieldsTitle: '常量清单（24 个，按用途分组）',
    fields: [
      { name: 'STATE_KEY', type: '"in_flight_delegations"', desc: 'in-flight 委派状态键（会话 state）' },
      { name: 'SUPERSEDED_HOST_STATE_KEY', type: '"superseded_host_tasks"', desc: '被取代的宿主任务状态键' },
      { name: 'STATE_HOST_A2A_TASK_MAP', type: '"host_a2a_task_map"', desc: '宿主 → A2A 任务映射状态键' },
      { name: 'METADATA_SYNTHETIC / METADATA_IN_FLIGHT', type: '"synthetic" / "in_flight"', desc: '合成 / 在途标记' },
      { name: 'METADATA_DELEGATION_STATUS / _EXECUTING', type: '"delegation_status" / "executing"', desc: '委派状态与执行中标记' },
      { name: 'METADATA_TOOL_NAME', type: '"tool_name"', desc: '工具名 metadata 键' },
      { name: 'SUPPRESS_TOOL_RESULT', type: '"_background_delegation_suppress_tool_result"', desc: '抑制工具结果回显的 metadata 键' },
      { name: 'METADATA_BACKGROUND_COMPLETION', type: '"background_completion"', desc: '后台完成标记（与 MessageMetadataKeys 对齐）' },
      { name: 'METADATA_EVENT_BACKGROUND_COMPLETION / CALL_ID / HOST_TASK_ID / TOOL_NAME / DEFERRED_A2A_TASK_ID', type: '"background_delegation_complete" / "background_delegation_call_id" / "background_delegation_host_task_id" / "background_delegation_tool_name" / "background_delegation_a2a_task_id"', desc: 'background 完成事件族：身份 + call / host task / tool / 延迟 A2A 任务号' },
      { name: 'METADATA_EVENT_REMOTE_DELEGATION_PROGRESS', type: '"remote_delegation_progress"', desc: 'remote 委派进度事件身份' },
      { name: 'METADATA_EVENT_PROGRESS_STAGE / MCP_TASK_ID / CORRELATION_ID / A2A_TASK_ID', type: '"remote_delegation_progress_stage" / "remote_delegation_mcp_task_id" / "remote_delegation_correlation_id" / "remote_delegation_a2a_task_id"', desc: 'remote 进度事件字段族（阶段 / 任务号 / 相关标识 / A2A 任务号）' },
      { name: 'METADATA_EVENT_REMOTE_DELEGATION_PAYLOAD', type: '"remote_delegation_payload"', desc: 'remote 载荷随行键' },
      { name: 'METADATA_EVENT_MCP_ASYNC_TASK_PROGRESS', type: '"mcp_async_task_progress"', desc: 'MCP 异步任务进度事件身份' },
      { name: 'METADATA_EVENT_SA_SESSION_ID', type: '"mcp_async_task_sa_session_id"', desc: '宿主会话随行键（MCP 进度事件）' },
      { name: 'METADATA_EVENT_MCP_ASYNC_TASK_PAYLOAD', type: '"mcp_async_task_payload"', desc: 'MCP 载荷随行键（to_notify_map 全量）' },
    ],
  },

  {
    id: 'type-query-formatters',
    module: '内部类',
    name: '查询格式化器族（合集）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/schema/',
    summary: 'ReactRuntimeConfig 的四个查询格式化器 trait：后台完成 / in-flight 占位 / 远端委派进度 / MCP 异步任务进度。',
    detail: 'ReactRuntimeConfig 的四个查询格式化器 trait：\n'
      + '1. BackgroundCompletionQueryFormatter：后台完成查询格式化；\n'
      + '2. InFlightPlaceholderFormatter：in-flight 委派占位格式化；\n'
      + '3. RemoteDelegationProgressQueryFormatter：远端委派进度查询格式化；\n'
      + '4. McpAsyncTaskProgressQueryFormatter：MCP 异步任务进度查询格式化。\n\n'
      + '各自把场景数据格式化成模型查询（U* 文案定制点）。',
    fresh: true,
    request: [],
    response: [],
    defs: [
      { name: 'BackgroundCompletionQueryFormatter', path: 'duplexagent/schema/background_completion_query_formatter.rs:14', desc: '后台完成查询格式化 trait。', code: 'pub trait BackgroundCompletionQueryFormatter: Send + Sync { /* ... */ }' },
      { name: 'InFlightPlaceholderFormatter', path: 'duplexagent/schema/in_flight_synthetic_ta_formatter.rs:20', desc: 'in-flight 委派占位格式化 trait。', code: 'pub trait InFlightPlaceholderFormatter: Send + Sync { /* ... */ }' },
      { name: 'RemoteDelegationProgressQueryFormatter', path: 'duplexagent/schema/remote_delegation_progress_query_formatter.rs:14', desc: '远端委派进度查询格式化 trait。', code: 'pub trait RemoteDelegationProgressQueryFormatter: Send + Sync { /* ... */ }' },
      { name: 'McpAsyncTaskProgressQueryFormatter', path: 'duplexagent/async_tasks/api/mcp_async_task_progress_query_formatter.rs:15', desc: 'MCP 异步任务进度查询格式化 trait。', code: 'pub trait McpAsyncTaskProgressQueryFormatter: Send + Sync { /* ... */ }' },
    ],
  },
{
    id: 'type-output-schema',
    module: '外部数据结构',
    name: 'OutputSchema（流输出 schema）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/stream.rs:79',
    summary: '流输出 schema（Runner.run_agent_streaming / 流通道的元素，jiuwen-va 使用）。',
    highlight: true,
    top: 3,
    detail: '流输出 schema（Runner.run_agent_streaming 的流元素、StreamWriter 的输出帧类型）：\n'
      + 'LLM token / 工具调用与结果 / 推理 / 用量 / 最终答案等输出块的统一 schema。\n\n'
      + '线上键约定：type 字段 serde rename 为 "type"（wire key 是 type 而非 type_）——否则 JNI StreamFrame::Raw 路径会发出 {"type_":...}，java Jackson hydrateControllerChunk 会按未知字段拒绝该帧。块类型值：llm_output / llm_reasoning / tool_call / tool_result / answer / error / llm_usage / trace（TraceSchema 在通道边界折叠成 type_="trace" 的 OutputSchema 帧）。\n\n'
      + '实现 StreamSchema 与 WorkflowChunk 两个 marker trait（无方法），使流通道与 workflow 路径能统一消费。',
    fields: [
      { name: 'type_', type: 'String', desc: '块类型（wire key 为 "type"）：llm_output / llm_reasoning / tool_call / tool_result / answer / error / llm_usage / trace' },
      { name: 'index', type: 'u32', desc: '块序号' },
      { name: 'payload', type: 'serde_json::Value', desc: '块载荷（各类型字段各异：answer/error 带 output+result_type，tool_call/tool_result 带 tool_name+tool_args+tool_call_id 等）' },
    ],
    methods: [
      { name: 'new(type_, index, payload)', params: '&str, u32, serde_json::Value', returns: 'Self', desc: '基础构造' },
      { name: 'llm_output(content)', params: '&str', returns: 'Self', desc: '构造 llm_output 块（payload: content + result_type=answer）' },
      { name: 'llm_reasoning(content)', params: '&str', returns: 'Self', desc: '构造 llm_reasoning 块（payload 同 llm_output 形态）' },
      { name: 'tool_call(tool_name, tool_args, tool_call_id)', params: '&str, serde_json::Value, Option<&str>', returns: 'Self', desc: '构造 tool_call 块（payload: tool_name / tool_args / tool_call_id）' },
      { name: 'tool_result(tool_name, tool_result, tool_args, tool_call_id)', params: '&str, &str, serde_json::Value, Option<&str>', returns: 'Self', desc: '构造 tool_result 块（payload 比 tool_call 多 tool_result 文本）' },
      { name: 'answer(output)', params: '&str', returns: 'Self', desc: '构造 answer 块（payload: output + result_type=answer）' },
      { name: 'error(message)', params: '&str', returns: 'Self', desc: '构造 error 块（payload: output + result_type=error）' },
      { name: 'llm_usage(usage)', params: '&UsageMetadata', paramsLinks: { UsageMetadata: 'type-usage-metadata' }, returns: 'Self', desc: '构造 llm_usage 块（payload = UsageMetadata.to_json()）', descLinks: { UsageMetadata: 'type-usage-metadata', 'to_json()': { id: 'type-usage-metadata', method: 'to_json()' } } },
      { name: 'from_map(data)', params: '&Map<String, Value>', returns: 'Self', desc: '从 map 反序列化（镜像 Java fromMap）：type/index/payload 缺失或不可转时分别默认空串/0/null——宽松容错（Rust 惯用法，替代 Java ClassCastException）' },
      { name: 'to_map()', params: '无', returns: 'Map<String, Value>', desc: 'from_map 的逆：转回 {type, index, payload} map' },
    ],
    detailLinks: { TraceSchema: { id: 'type-output-schema', def: 'TraceSchema' }, StreamSchema: { id: 'type-output-schema', def: 'StreamSchema' }, WorkflowChunk: { id: 'type-output-schema', def: 'WorkflowChunk' }, hydrateControllerChunk: { id: 'type-output-schema', def: 'hydrateControllerChunk' }, StreamWriter: 'type-stream-writer', StreamMode: 'type-stream-mode', OutputSchema: { id: 'type-output-schema', def: 'OutputSchema' } },
    defsTitle: '相关定义',
    examplesTitle: '调用点示例',
    examples: [
      {
        text: '分类依据：模型流式响应的每个 chunk 自带字段——content（正文增量）/ reasoning_content（推理增量，带推理能力的模型 API 单独吐这个字段）/ usage / 错误。chunk 的类型是 AssistantMessageChunk（llm.stream 的流元素，foundation/llm/chunk.rs:8）：content / reasoning_content / tool_calls / usage_metadata / finish_reason（最后一个 SSE chunk 携带，stop / tool_calls / length / content_filter）等 Option 字段。消费循环按「字段非空」决定发哪类 OutputSchema，不是本地猜测。llm_usage 每轮 LLM 调用只在流关闭后统一发一次（逐 chunk 发会重复计数 MODEL_CALL_END）。',
        links: { AssistantMessageChunk: 'type-assistant-message-chunk' },
        code: '// single_agent/react_agent.rs:440-500（模型流消费循环节选）\nwhile let Some(chunk_result) = stream.next().await {\n    match chunk_result {\n        Ok(chunk) => {\n            if let Some(content) = &chunk.content {\n                session.write_stream(OutputSchema::llm_output(content)).await;\n            }\n            if let Some(rc) = &chunk.reasoning_content {\n                session.write_stream(OutputSchema::llm_reasoning(rc)).await;\n            }\n            accumulated.add(&chunk);\n        }\n        Err(e) => {\n            session.write_stream(OutputSchema::error(e.message())).await;\n            break;\n        }\n    }\n}\n// 流关闭后：usage 聚合统一发一次\nif let Some(usage) = &accumulated.usage_metadata {\n    session.write_stream(OutputSchema::llm_usage(usage)).await;\n}',
      },
      {
        text: '其余构造器的调用点：\n**tool_call / tool_result**：react 循环执行工具时（react_agent.rs:750/771 与 :1020/1041）——模型决定调工具 → 发 tool_call；工具返回 → 发 tool_result；\n**answer**：轮次最终回答（react_agent.rs:960）；echo 演示（runner.rs:498）、测试（agent_session.rs:1125）；\n**new**：基础构造（各构造器内部）；\n**from_map**：跨语言/持久化帧还原（JNI StreamFrame 路径）。',
        code: '// tool 阶段（react_agent.rs:750/771 节选）\nlet schema = OutputSchema::tool_call(name, args.clone(), tc_id);\nsession.write_stream(schema).await;\n// …工具执行…\nlet schema = OutputSchema::tool_result(tool_name, &result_str, args.clone(), tc_id);\n\n// 轮次终答（react_agent.rs:960）\nsession.write_stream(OutputSchema::answer(&output)).await;\n\n// 循环上限兜底（react_agent.rs:1134）\n.write_stream(OutputSchema::error("Max iterations reached"))',
      },
    ],
    defs: [
      {
        name: 'StreamSchema',
        path: 'crates/openjiuwen-core/src/session/stream.rs:13',
        desc: '流通道 marker trait（无方法）：pub trait StreamSchema: Send + Sync {}。OutputSchema 实现它，使流通道可以统一消费各类输出帧。',
        code: 'pub trait StreamSchema: Send + Sync {}',
      },
      {
        name: 'WorkflowChunk',
        path: 'crates/openjiuwen-core/src/workflow/mod.rs:28',
        desc: 'workflow 路径 marker trait：pub trait WorkflowChunk: StreamSchema {}。OutputSchema 同时实现它，让流通道与 workflow 路径能统一消费同一份输出帧。',
        code: 'pub trait WorkflowChunk: StreamSchema {}',
      },
      {
        name: 'TraceSchema',
        path: 'crates/openjiuwen-core/src/session/stream.rs:212',
        desc: 'trace 流 schema（通道内形态，Java TraceSchema implements WorkflowChunk 镜像）：type_ + payload 可变；在通道边界折叠成 type_=\"trace\" 的 OutputSchema 帧（折叠注记见 stream_emitter.rs）。另有 agent_session.rs:772 的序列化版 TraceSchema（serde rename type），在通道边界归一成 OutputSchema 并把 (type, payload) 装进 payload。',
        code: 'pub struct TraceSchema {\n    type_: String,\n    payload: Value,\n}',
      },
      {
        name: 'hydrateControllerChunk',
        path: 'Java 侧概念（rust 注释引用；当前 Jiuwen-BBP 树未 grep 到该方法）',
        desc: 'Java 侧的 Jackson 严格字段模式水合：OutputSchema 的线上键必须是 \"type\"（serde rename），否则 JNI StreamFrame::Raw 会发出 {\"type_\":...}，Java hydrateControllerChunk 会按未知字段拒绝该帧——这正是 type_ 字段 rename 的约束来源。',
      },
    ],
  },

  {
    id: 'type-session-state',
    module: '内部数据结构',
    name: 'SessionState（会话状态）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/state.rs:15',
    summary: '会话状态：全局 KV（Mutex 保护的 global map）。',
    detail: '会话状态（AgentSession.state，Arc 共享）：\n'
      + 'global：全局 KV map（Mutex 保护）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'global', type: 'Mutex<HashMap<String, serde_json::Value>>', desc: '全局 KV' },
    ],
  },

  {
    id: 'type-base-agent',
    module: '外部接口',
    name: 'BaseAgent（基础 agent 协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/base.rs:36',
    summary: '所有 Agent 的对象安全统一协议：身份、能力、rail、配置以及批量/流式执行入口。',
    detail: 'BaseAgent 是 Runner 与具体 Agent 实现之间的多态边界。AgentFactory 每次产出 Box<dyn BaseAgent>，Runner 因而只依赖本 trait，不需要知道实际拿到的是 ReActAgent、ControllerAgent 还是其他实现。虽然模块路径位于 single_agent，DuplexReActAgent 同样实现了该协议。\n\n'
      + '必需实现分为三组：\n'
      + '1. 组件访问：card、ability_manager / ability_manager_mut、prompt_builder / prompt_builder_mut；\n'
      + '2. 扩展安装：register_rail；实现方应初始化 AgentRail、把 rail 声明的工具加入 BaseAbilityManager，再交给 AgentCallbackManager 保存；\n'
      + '3. 运行入口：invoke(inputs, session) 是等待最终 JSON 的批量入口；stream(inputs, session) 返回 OutputSchema 流，并消费 Box<Self>，使具体实现可以把拥有所有权的 Agent 移入异步 worker。\n\n'
      + '默认实现用于保持 trait object 与测试桩兼容：configure 是 no-op，get_config 返回 null，skill / callback / unregister_rail / fire_callback_event 默认不产生行为；但 agent_callback_manager 两个默认访问器会 panic。具体 Agent 若要支持配置、skill 或 rail 回调，必须覆盖相应方法。\n\n'
      + '调用链：Runner::run_agent 从 ResourceMgr 解析 AgentFactory，创建或复用 Session 后调用 invoke；Runner::run_agent_streaming 则取得 Box<dyn BaseAgent> 后调用会消费该 Box 的 stream。Runner 不额外调用 AgentSessionApi.pre_run / post_run，ReAct 实现由自己的 ContextEngine 负责恢复与保存，避免重复 checkpoint。\n\n'
      + '实现差异很重要：ReActAgent 提供完整的 prompt、rail、invoke 与 stream；DuplexReActAgent 的 trait invoke 适配到 DuplexController，但 trait stream 当前返回空流，实时 duplex 调用必须使用其固有 stream；ControllerAgent 也要求通过 Controller 的固有流式面。调用抽象方法前仍应确认具体实现是否支持该能力。',
    detailLinks: {
      Runner: 'runner-instantiate',
      AgentFactory: 'type-agent-factory',
      ReActAgent: 'type-react-agent',
      DuplexReActAgent: 'type-duplex-react-agent',
      AgentRail: 'type-agent-rail',
      BaseAbilityManager: 'type-base-ability-manager',
      AgentCallbackManager: 'type-agent-callback-manager',
      'invoke(inputs, session)': { id: 'type-base-agent', method: 'invoke(inputs, session)' },
      'stream(inputs, session)': { id: 'type-base-agent', method: 'stream(inputs, session)' },
      OutputSchema: 'type-output-schema',
      ResourceMgr: 'type-resource-mgr',
      AgentSessionApi: 'type-agent-session-api',
      ContextEngine: 'type-context-engine',
      checkpoint: 'type-shared-checkpointer',
      Session: 'type-session',
    },
    reviewed: true,
    fresh: true,
    request: [],
    response: [],
    methodsTitle: '必需方法与默认方法',
    methods: [
      { name: 'card()', params: '无', returns: '&AgentCard', desc: '【必需】返回稳定的 Agent 身份卡', returnsLinks: { AgentCard: 'type-agent-card' } },
      { name: 'ability_manager() / ability_manager_mut()', params: '无', returns: '&BaseAbilityManager / &mut BaseAbilityManager', returnsLinks: { BaseAbilityManager: 'type-base-ability-manager' }, desc: '【必需】读取或修改能力注册表；部分 Controller 型实现会 panic 并要求走其固有访问器' },
      { name: 'prompt_builder() / prompt_builder_mut()', params: '无', returns: '&SystemPromptBuilder / &mut SystemPromptBuilder', desc: '【必需】prompt 构建器访问器；不使用该组件的 Controller/Duplex 实现会 panic' },
      { name: 'register_rail(rail)', params: 'Box<dyn AgentRail>', paramsLinks: { AgentRail: 'type-agent-rail' }, returns: 'Result<(), BaseError>', desc: '【必需】初始化并注册 rail，同时安装 rail 提供的工具；具体副作用由实现负责', descLinks: { BaseAbilityManager: 'type-base-ability-manager', AgentCallbackManager: 'type-agent-callback-manager' } },
      { name: 'invoke(inputs, session)', params: 'serde_json::Value, Option<Session>', paramsLinks: { Session: 'type-session' }, returns: 'Result<Value, BaseError>', desc: '【必需】非流式批量执行；&mut self 允许具体 Agent 更新自身运行状态' },
      { name: 'stream(inputs, session)', params: 'serde_json::Value, Option<Session>', paramsLinks: { Session: 'type-session' }, returns: 'Pin<Box<dyn Stream<Item = OutputSchema> + Send>>', desc: '【必需】流式执行；消费 Box<Self> 以便把 Agent 移入异步任务', returnsLinks: { OutputSchema: 'type-output-schema' } },
      { name: 'agent_callback_manager() / agent_callback_manager_mut()', params: '无', returns: '&AgentCallbackManager / &mut AgentCallbackManager', returnsLinks: { AgentCallbackManager: 'type-agent-callback-manager' }, desc: '【默认 panic】只有实际持有回调管理器的 Agent 才应覆盖并调用' },
      { name: 'configure(config) / get_config()', params: 'serde_json::Value / 无', returns: 'Result<(), BaseError> / serde_json::Value', desc: '【默认 no-op / null】对象安全的配置写入与读取；具体实现负责反序列化和重建依赖' },
      { name: 'register_skill(skill_path)', params: '&serde_json::Value', returns: '()', desc: '【默认 no-op】注册本地 skill；当前由 ReActAgent 覆盖', descLinks: { ReActAgent: 'type-react-agent' } },
      { name: 'register_remote_skills(skills_dir, github_tree, token)', params: '&str, &GitHubTree, Option<&str>', returns: 'Result<(), BaseError>', desc: '【默认 no-op】注册远端 GitHub skills；当前由 ReActAgent 覆盖', descLinks: { ReActAgent: 'type-react-agent' } },
      { name: 'register_callback(event, callback, priority)', params: 'AgentCallbackEvent, Arc<dyn AgentCallback>, i32', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event' }, returns: '()', desc: '【默认 no-op】注册独立回调；支持者转发给 AgentCallbackManager', descLinks: { AgentCallbackManager: 'type-agent-callback-manager' } },
      { name: 'unregister_rail(rail)', params: '&dyn AgentRail', paramsLinks: { AgentRail: 'type-agent-rail' }, returns: 'Result<(), BaseError>', desc: '【默认 no-op】支持者应注销 rail、调用 uninit，并移除 rail 带入的工具' },
      { name: 'fire_callback_event(event, ctx)', params: 'AgentCallbackEvent, &mut AgentCallbackContext', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event', AgentCallbackContext: 'type-agent-callback-context' }, returns: 'Future<Output = ()>', desc: '【默认 no-op】向已注册 rail / callback 分发事件；dyn BaseAgent 的 AgentCallbackFirer 实现转发到这里' },
    ],
    methodsNote: '“trait 中存在方法”不等于“每个实现都完整支持该特性”。尤其是 prompt_builder、ability_manager 和 trait stream，Controller 型 Agent 可能以 panic 或空流占位，并提供不同返回类型的固有入口。',
    examples: [
      {
        text: '调用方只依赖 BaseAgent，并传入基础 Session，就可以对任意具体 Agent 发起非流式调用；动态分发会进入该具体类型的 invoke 实现。',
        links: { BaseAgent: 'type-base-agent', Session: 'type-session' },
        code: 'use openjiuwen_core::common::exception::BaseError;\nuse openjiuwen_core::session::session::Session;\nuse openjiuwen_core::single_agent::base::BaseAgent;\nuse serde_json::{json, Value};\n\nasync fn invoke_any(\n    agent: &mut dyn BaseAgent,\n    session: Session,\n) -> Result<Value, BaseError> {\n    agent\n        .invoke(json!({"query": "总结当前任务"}), Some(session))\n        .await\n}',
      },
      {
        text: 'trait stream 会连同 Session 一起消费 Box<dyn BaseAgent>；调用方持续拉取 OutputSchema，直到实现方关闭流。DuplexReActAgent 的 trait stream 是空流，不能套用此示例。',
        links: { BaseAgent: 'type-base-agent', Session: 'type-session', OutputSchema: 'type-output-schema', DuplexReActAgent: 'type-duplex-react-agent' },
        code: 'use futures::StreamExt;\nuse openjiuwen_core::session::session::Session;\nuse openjiuwen_core::single_agent::base::BaseAgent;\nuse serde_json::json;\n\nasync fn drain_agent(\n    agent: Box<dyn BaseAgent>,\n    session: Session,\n) {\n    let mut output = agent.stream(\n        json!({"query": "逐步回答"}),\n        Some(session),\n    );\n\n    while let Some(chunk) = output.next().await {\n        println!("{chunk:?}");\n    }\n}',
      },
    ],
    java: {
      name: 'BaseAgent（abstract class）',
      location: 'Java singleagent 公共 Agent 基类',
      def: 'crates/openjiuwen-jni/java/com/openjiuwen/core/singleagent/BaseAgent.java:32',
      note: 'Java 用抽象类同时承载字段和默认行为；Rust 用 object-safe trait + 各实现自有字段表达同一多态边界。',
    },
  },

  {
    id: 'fn-chain-build-agent-card',
    module: '外部接口',
    name: '构造 AgentCard（AgentCard::new + set_input_params）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/single_agent/agent_card.rs:48',
    summary: '先建立 agent 的稳定身份卡，再附加输入参数 JSON Schema，供宿主构造、能力暴露和 A2A 注册复用。',
    detail: '这一步构造的是 AgentCard 元数据，不是会执行模型的 Agent 实例。卡片把“它是谁、能接收什么输入”与后续的运行时对象分开。\n\n'
      + 'AgentCard::new(id, name, description) 内部调用 BaseCard::with_id：原样保存调用方指定的 id、name、description，并把 input_params / output_params 初始化为 None。id 应在同一资源域内保持稳定，因为 Runner 查找、Controller 身份和 A2A 暴露都以它标识 agent。\n\n'
      + 'set_input_params(Some(value)) 随后替换 input_params；传 None 则清除它。该 setter 只保存 serde_json::Value，不检查它是不是合法 JSON Schema，也不会据此自动校验一次 invoke 的业务输入。通常应传 JSON object 形式的 schema。若保存的是字符串、数组等非 object 值，get_input_params_as_map() 与 tool_info() 会把它解析为空 object，LLM / A2A 侧也就看不到有效参数定义。\n\n'
      + '卡片会被移入 DuplexReActAgent::new；构造期间又 clone 给 DuplexController，因此两者使用同一份身份和 schema 快照。AgentCard::tool_info() 还会用 name、description 和 input_params 生成 ToolInfo，使 agent 能以“可调用能力”的形式对外描述。',
    detailLinks: {
      AgentCard: 'type-agent-card',
      'AgentCard::new': { id: 'type-agent-card', method: 'new(id, name, description)' },
      'BaseCard::with_id': { id: 'type-base-card', method: 'with_id(id, name, description)' },
      Runner: 'runner-instantiate',
      Controller: 'type-duplex-controller',
      A2A: 'type-a2a-capable-remote-agent',
      set_input_params: { id: 'type-agent-card', method: 'set_input_params(params) / set_output_params(params)' },
      'get_input_params_as_map()': { id: 'type-agent-card', method: 'get_input_params_as_map() / get_output_params_as_map()' },
      'tool_info()': { id: 'type-agent-card', method: 'tool_info()' },
      'DuplexReActAgent::new': 'fn-chain-build-agent',
      DuplexController: 'type-duplex-controller',
      ToolInfo: 'type-tool-info',
    },
    fresh: true,
    reviewed: true,
    request: [
      { name: 'id', type: '&str', required: true, desc: 'agent 的稳定唯一标识；由 AgentCard::new 原样写入 BaseCard', descLinks: { 'AgentCard::new': { id: 'type-agent-card', method: 'new(id, name, description)' }, BaseCard: 'type-base-card' } },
      { name: 'name', type: '&str', required: true, desc: '面向调用方和模型展示的 agent 名称' },
      { name: 'description', type: '&str', required: true, desc: '能力说明；也会进入 tool_info() 生成的工具描述', descLinks: { 'tool_info()': { id: 'type-agent-card', method: 'tool_info()' } } },
      { name: 'params', type: 'Option<serde_json::Value>', required: false, desc: '传给 set_input_params；Some(object) 写入输入 schema，None 清除。setter 不执行 schema 校验', descLinks: { set_input_params: { id: 'type-agent-card', method: 'set_input_params(params) / set_output_params(params)' } } },
    ],
    response: [
      { name: 'card', type: 'AgentCard', link: 'type-agent-card', desc: '带稳定身份及可选输入 schema 的可序列化 agent 身份卡' },
    ],
    examples: [
      {
        text: '先用 AgentCard::new 建立身份，再以可变借用设置输入 schema。这里的 schema 会被 tool_info() 原样用于 parameters；它只是能力描述，不替代业务代码中的输入校验。',
        links: {
          'AgentCard::new': { id: 'type-agent-card', method: 'new(id, name, description)' },
          'tool_info()': { id: 'type-agent-card', method: 'tool_info()' },
        },
        code: 'use openjiuwen_core::single_agent::agent_card::AgentCard;\nuse serde_json::json;\n\nlet mut card = AgentCard::new(\n    "travel-agent",\n    "Travel Agent",\n    "查询目的地信息并生成行程建议",\n);\n\ncard.set_input_params(Some(json!({\n    "type": "object",\n    "properties": {\n        "destination": {\n            "type": "string",\n            "description": "目的地城市"\n        },\n        "days": {\n            "type": "integer",\n            "minimum": 1\n        }\n    },\n    "required": ["destination"],\n    "additionalProperties": false\n})));\n\nassert_eq!(card.id(), "travel-agent");\nlet tool_info = card.tool_info();',
      },
    ],
  },

  {
    id: 'fn-chain-build-agent',
    module: '外部接口',
    name: '构造 Agent（DuplexReActAgent::new）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:205',
    summary: '以身份卡、ReAct 运行配置和上下文配置装配完整的 duplex Agent，并完成 Controller / Executor / Handler 的宿主回引接线。',
    detail: 'DuplexReActAgent::new(card, runtime_config, context_engine_config).await 是异步关联函数，直接返回已完成内部接线的 Arc<DuplexReActAgent>；没有额外公开的 build 步骤。它只完成运行时装配，不会在构造时开始某个会话、调用模型或执行 ReAct 循环。\n\n'
      + '第一阶段 build：\n'
      + '1. 先采用 DuplexControllerConfig::default()；自定义 controller 配置要在构造成功后通过 configure_with_config 应用；\n'
      + '2. Some(ContextEngineConfig) 用指定配置创建 ContextEngine，None 则使用 ContextEngineConfig::default()，并不是禁用上下文引擎；\n'
      + '3. 创建唯一的 Arc<DuplexAbilityManager>，由 Agent 与 DuplexController 共享同一个能力注册表；\n'
      + '4. 创建 DuplexController、ReactLoop 和 AgentCallbackManager。ReactLoop::new 若不能按 ReactRuntimeConfig 初始化模型运行面，new 返回 BaseError。\n\n'
      + '第二阶段 init：先把 Self 放入 Arc，再把 Weak<dyn DuplexHostAgent> 宿主回引交给 DuplexController，避免形成 Arc 强引用环；然后注册默认 react task 的 ReActTaskExecutor，安装 RoutingEventHandler，并把 ReactLoop 接到 SessionUaGate 的 UA 提交监听链。\n\n'
      + '返回的 Arc 允许 Controller、Executor、Handler 和外部调用方安全共享同一 Agent。此时组件已经“接好线”，但真正的输入处理仍从 invoke_controller / stream 等运行入口开始。',
    detailLinks: {
      'DuplexReActAgent::new': { id: 'type-duplex-react-agent', method: 'new(card, runtime_config, context_engine_config)' },
      DuplexReActAgent: 'type-duplex-react-agent',
      'Arc<DuplexReActAgent>': 'type-duplex-react-agent',
      DuplexControllerConfig: 'type-duplex-controller-config',
      'configure_with_config': 'fn-chain-configure-controller',
      ContextEngineConfig: 'type-context-engine-config',
      ContextEngine: 'type-context-engine',
      DuplexAbilityManager: 'type-duplex-ability-manager',
      DuplexController: 'type-duplex-controller',
      ReactLoop: 'type-react-loop',
      AgentCallbackManager: 'type-agent-callback-manager',
      ReactRuntimeConfig: 'type-react-runtime-config',
      DuplexHostAgent: 'type-duplex-host-agent',
      ReActTaskExecutor: 'type-react-task-executor',
      RoutingEventHandler: 'type-routing-event-handler',
      SessionUaGate: 'type-session-ua-gate',
      BaseError: 'type-base-error',
      invoke_controller: 'fn-duplex-react-agent-invoke-controller',
      stream: 'fn-duplex-react-agent-stream',
    },
    fresh: true,
    reviewed: true,
    request: [
      { name: 'card', type: 'AgentCard', required: true, link: 'type-agent-card', desc: 'agent 身份、说明和输入/输出 schema；所有权移入新 Agent' },
      { name: 'runtime_config', type: 'ReactRuntimeConfig', required: true, link: 'type-react-runtime-config', desc: 'ReAct 模型、system prompt、轮次、处理器、历史、工具暴露和流式策略' },
      { name: 'context_engine_config', type: 'Option<ContextEngineConfig>', required: true, typeLinks: { ContextEngineConfig: 'type-context-engine-config' }, desc: 'Some 使用指定上下文配置；None 使用 ContextEngineConfig::default()，上下文引擎仍会创建', descLinks: { ContextEngine: 'type-context-engine' } },
    ],
    response: [
      { name: 'agent', type: 'Result<Arc<DuplexReActAgent>, BaseError>', desc: '成功时为已经完成 Controller / Executor / Handler 接线的共享 Agent；初始化失败时返回 BaseError', typeLinks: { DuplexReActAgent: 'type-duplex-react-agent', BaseError: 'type-base-error' }, descLinks: { Controller: 'type-duplex-controller', Executor: 'type-react-task-executor', Handler: 'type-routing-event-handler' } },
    ],
    examples: [
      {
        text: '下面展示最小装配顺序。ReactRuntimeConfig 决定 ReactLoop 如何调用模型；ContextEngineConfig 决定每个模型上下文的默认窗口。new 返回 Arc，因此不需要也不能再调用一个公开 build。',
        links: {
          ReactRuntimeConfig: 'type-react-runtime-config',
          ReactLoop: 'type-react-loop',
          ContextEngineConfig: 'type-context-engine-config',
        },
        code: 'use openjiuwen_core::context_engine::context_engine_config::ContextEngineConfig;\nuse openjiuwen_core::duplexagent::duplex_react_agent::DuplexReActAgent;\nuse openjiuwen_core::duplexagent::react::ReactRuntimeConfig;\nuse openjiuwen_core::single_agent::react_agent_config::ReActAgentConfig;\n\n// card 已由前一步 AgentCard::new + set_input_params 构造。\nlet mut react_config = ReActAgentConfig::new();\nreact_config.configure_model_client(\n    "openai",\n    "${API_KEY}",\n    "https://api.example.com/v1",\n    "your-model",\n    true,\n);\n\nlet runtime_config = ReactRuntimeConfig::new(\n    react_config,\n    "你是一个严谨的出行助手。",\n);\n\nlet mut context_config = ContextEngineConfig::default();\ncontext_config.default_window_round_num = Some(10);\n\nlet agent = DuplexReActAgent::new(\n    card,\n    runtime_config,\n    Some(context_config),\n).await?;\n\n// agent: Arc<DuplexReActAgent>；构造完成，但尚未处理任何会话输入。',
      },
    ],
  },

  {
    id: 'fn-chain-configure-controller',
    module: '外部接口',
    name: '配置 DuplexController（configure_with_config）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:653',
    summary: '用完整的 DuplexControllerConfig 替换 Agent / Controller 当前配置，重接 UA 原子性，并按配置重建内置 delegation rails。',
    detail: 'configure_with_config(config) 是 Arc<DuplexReActAgent> 构造完成后的类型化配置入口。方法接收 &self，因此 Agent 已被 Arc 共享后仍可调用。它配置的是 Agent 持有的 DuplexController 及其配套 rails，不是创建一个新 Controller。\n\n'
      + '这是“整份替换”而不是增量更新：传入的 DuplexControllerConfig 会覆盖 Agent 的上一份快照，并写入 DuplexController 与 RoutingEventHandler 共享的实时配置。若希望保留其他默认值，常见做法是从 DuplexControllerConfig::default() 开始，只修改关心的字段；再次调用时也不会自动保留上次对象里未复制过来的值。JSON object 的字段级合并是 configure_shared 的另一套语义。\n\n'
      + '应用顺序：\n'
      + '1. 先注销上一次配置自动安装的 rails，防止重复配置后同一回调触发多次；手工注册的业务 rail 不在这个自动清理列表中；\n'
      + '2. 替换 Agent 配置快照并调用 DuplexController::set_config，使 RoutingEventHandler 看到新的 matcher / 并行协调等实时开关；\n'
      + '3. 重新执行 wire_ua_atomicity：enable_session_ua_atomicity=true 时接入真实 UaCommitListener，否则接入 no-op listener；\n'
      + '4. DuplexDelegationRails::apply_to 按 RailRole 和开关安装标准 rail：Host 安装宿主委派 rail；Worker + UA 原子性安装 worker 中断与后台历史 rail；enable_mcp_input_resp 安装 MCP 输入恢复 rail；allow_parallel_session_queries 安装 task-scope 模型过滤 rail。\n\n'
      + '边界：DuplexController、ParallelEventQueue、DuplexTaskScheduler 和 matcher 注册表已经在 DuplexReActAgent::new 中创建，本方法不会重建这些对象。当前实现中 Controller / RoutingEventHandler 读取共享的实时配置，而 event queue / scheduler 内部仍保留构造时建立的部分配置快照；因此不要把 configure_with_config 理解为重新初始化整个调度子系统。',
    detailLinks: {
      'configure_with_config(config)': { id: 'type-duplex-react-agent', method: 'configure_with_config(config)' },
      DuplexReActAgent: 'type-duplex-react-agent',
      DuplexControllerConfig: 'type-duplex-controller-config',
      DuplexController: 'type-duplex-controller',
      RoutingEventHandler: 'type-routing-event-handler',
      'configure_shared': { id: 'type-duplex-react-agent', method: 'configure_shared(config)' },
      rails: 'type-agent-rail',
      'DuplexController::set_config': { id: 'type-duplex-controller', method: 'config() / set_config(config)' },
      'wire_ua_atomicity': { id: 'type-duplex-controller', method: 'wire_ua_atomicity(react_loop)' },
      UaCommitListener: 'type-ua-commit-listener',
      'DuplexDelegationRails::apply_to': 'type-duplex-delegation-rails',
      RailRole: 'type-rail-role',
      ParallelEventQueue: 'type-parallel-event-queue',
      DuplexTaskScheduler: 'type-duplex-task-scheduler',
      'DuplexReActAgent::new': 'fn-chain-build-agent',
    },
    fresh: true,
    reviewed: true,
    request: [
      { name: 'config', type: 'DuplexControllerConfig', required: true, desc: '完整的 duplex 控制器配置；按值移入并整体替换当前快照', link: 'type-duplex-controller-config' },
    ],
    response: [
      { name: '—', type: 'Result<(), BaseError>', desc: '配置、UA 接线和内置 rail 安装全部成功时返回 Ok(())；任一步失败时返回 BaseError', typeLinks: { BaseError: 'type-base-error' }, descLinks: { rail: 'type-agent-rail' } },
    ],
    examples: [
      {
        text: '这是 Host 角色的一份完整配置。因为 configure_with_config 是整份替换，先从 default() 建立完整基线，再修改需要的字段。allow_parallel_session_queries 默认就是 true，此处显式设置是为了说明它会安装 task-scope 模型过滤 rail。',
        links: {
          'configure_with_config': { id: 'type-duplex-react-agent', method: 'configure_with_config(config)' },
          DuplexControllerConfig: 'type-duplex-controller-config',
          rail: 'type-agent-rail',
        },
        code: 'use openjiuwen_core::duplexagent::base::{\n    DuplexControllerConfig,\n    RailRole,\n};\n\nlet mut controller_config = DuplexControllerConfig::default();\ncontroller_config.set_rail_role(RailRole::Host);\ncontroller_config.set_allow_parallel_session_queries(true);\ncontroller_config.set_enable_session_ua_atomicity(true);\ncontroller_config.set_enable_background_completion_event(true);\ncontroller_config.set_enable_mcp_input_resp(true);\n\nagent\n    .configure_with_config(controller_config)\n    .await?;\n\n// 同一个 Arc<DuplexReActAgent> 现在使用新配置；Controller 本身没有被重建。',
      },
    ],
  },


  {
    id: 'fn-chain-register-rails',
    module: '外部接口',
    name: '注册业务 Rail（register_rail_shared）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:558',
    summary: '主调用链第 8 步：把 Demo 业务 Rail 逐个挂入 agent 的 model / tool 生命周期。',
    detail: '主调用链第 8 步（bbp_demo.rs:810-845/952-959）：\n'
      + 'register_rail_shared(Box::new(XxxRail))：\n'
      + '1. rail 注册进 AgentCallbackManager（注册顺序触发）；\n'
      + '2. rail.tools() 声明的工具自动挂到 agent；\n'
      + '3. hook 经 AgentCallbackContext 读写 inputs / extra 或 force-finish。\n\n'
      + 'Media / System 各自注册的 Rail 清单见 bbp_demo_rails.rs。',
    fresh: true,
    request: [
      { name: 'rail', type: 'Box<dyn AgentRail>', required: true, desc: '业务 rail 实例', link: 'type-agent-rail' },
    ],
    response: [
      { name: '—', type: 'Result<(), BaseError>', desc: '注册结果' },
    ],
  },

  {
    id: 'fn-chain-publish-a2a',
    module: '外部接口',
    name: '发布 Media A2A（register_duplex_react_agent + serve_with_listener）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/registry/agent_registry.rs:72',
    summary: '主调用链第 9 步：把 agent 注册进 A2A registry 并以 Axum 服务发布（Tokio/Axum 替代 Spring 宿主）。',
    detail: '主调用链第 9 步（bbp_demo.rs:864/885）：\n'
      + '1. register_duplex_react_agent(id, Arc<DuplexReActAgent>)：登记 A2A agent；\n'
      + '2. OpenJiuwenA2aAgentExecutor 包装执行；\n'
      + '3. serve_with_listener(card, executor, listener, ...)（lf_axum_server.rs:109）：以 Axum 起 HTTP 服务（JSON-RPC 端点 + 健康检查）。',
    fresh: true,
    request: [
      { name: 'id / agent', type: '&str, Arc<DuplexReActAgent>', required: true, desc: 'A2A 注册 id 与 agent' },
    ],
    response: [
      { name: 'server', type: 'Result<..., BaseError>', desc: '服务启动结果' },
    ],
  },

  {
    id: 'fn-chain-register-remote-da',
    module: '外部接口',
    name: '发现并注册远端 DA（resolver → A2aRemoteClient → register_remote_agent）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/runner/drunner/remoteclient/remote_agent_registry.rs:23',
    summary: '主调用链第 10 步：WellKnownAgentCardResolver 发现远端 → A2aRemoteClient 建连 → StreamingRemoteAgent 包装并注册。',
    detail: '主调用链第 10 步（bbp_demo.rs:698/655/658/904/974）：\n'
      + '1. WellKnownAgentCardResolver 解析远端 agent 卡；\n'
      + '2. A2aRemoteClient::new（drunner/remoteclient/mod.rs:420）建连；\n'
      + '3. StreamingRemoteAgent::new（streaming_remote_agent.rs:59）包装；\n'
      + '4. register_remote_agent（remote_agent_registry.rs:23）+ agent.add_agent_shared(card) 挂入。',
    fresh: true,
    request: [
      { name: 'url / id / config / card', type: '远端端点与 agent 卡', required: true, desc: '远端 DA 的发现信息' },
    ],
    response: [
      { name: 'agent', type: 'Arc<dyn A2aCapableRemoteAgent>', desc: '注册完成的远端 agent' },
    ],
  },

  {
    id: 'fn-chain-create-session',
    module: '外部接口',
    name: '创建请求 Session（TaskScopedAgentSessionApi::new）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/session/task_scoped_agent_session_api.rs:154',
    summary: '主调用链第 11 步：为一次请求创建 task 级 session 门面（稳定 session id + 身份卡 + task scope）。',
    detail: '主调用链第 11 步（bbp_demo.rs:1275）：\n'
      + 'TaskScopedAgentSessionApi::new(...)：稳定 session id、身份卡、task scope 的 session 门面（流路由 / attrs / preRun hooks）。\n\n'
      + '后续 stream 调用与 AsyncMcpTool kwargs.session 都使用本门面。',
    fresh: true,
    request: [
      { name: 'session_id / card / ...', type: '稳定 session id + AgentCard + task scope', required: true, desc: '会话构造参数' },
    ],
    response: [
      { name: 'session', type: 'TaskScopedAgentSessionApi', link: 'type-task-scoped-agent-session-api', desc: 'task 级 session 门面' },
    ],
  },

  {
    id: 'fn-chain-run-stream',
    module: '外部接口',
    name: '运行流（system_agent.stream）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:280',
    summary: '主调用链第 12 步：提交 query 与 session 启动并行流式执行（ParallelControllerStream）。',
    detail: '主调用链第 12 步（bbp_demo.rs:1284）：\n'
      + 'system_agent.stream(inputs, session, None)：\n'
      + '1. 校验流模式并分流（parallel_session_queries 开 → 并行，关 → 非并行）；\n'
      + '2. 返回 ParallelControllerStream 供前端逐块消费。',
    fresh: true,
    request: [
      { name: 'inputs / session / stream_modes', type: 'Value / Arc<TaskScopedAgentSessionApi> / Option<Vec<StreamMode>>', required: true, desc: '查询 + 会话 + 流模式' },
    ],
    response: [
      { name: 'stream', type: 'ParallelControllerStream', link: 'type-parallel-controller-stream', desc: '流式输出' },
    ],
  },

  {
    id: 'fn-chain-execute-remote-a2a',
    module: '外部接口',
    name: '执行远端 A2A（HostDelegationRail + execute_remote_a2a_streaming）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/ability/remote_a2a_tool_executor.rs:169',
    summary: '主调用链第 13 步：Host 委派 rail 捕获 media-agent ToolCall，走 A2A 流式执行并产出 ToolMessage。',
    detail: '主调用链第 13 步：\n'
      + '1. HostDelegationRail（remote_agent_delegation_rail.rs）捕获远端 ToolCall，写 in-flight / delegation 状态；\n'
      + '2. execute_remote_a2a_streaming（remote_a2a_tool_executor.rs:169）：A2A 流式调用远端，产出 ToolMessage / A2A progress。',
    fresh: true,
    request: [
      { name: 'tool_call / session', type: 'ToolCall 与会话上下文', required: true, desc: '远端工具调用' },
    ],
    response: [
      { name: '—', type: 'ToolMessage / A2A progress', desc: '远端执行结果', typeLinks: { ToolMessage: 'type-tool-message' } },
    ],
  },

{
    id: 'type-a2a-capable-remote-agent',
    module: '外部接口',
    name: 'A2aCapableRemoteAgent（A2A 远端 agent 协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/drunner/remoteclient/a2a_capable_remote_agent.rs:33',
    summary: 'A2A 远端 agent trait（register_remote_agent 的元素，jiuwen-va 使用）。',
    detail: 'A2A 远端 agent 协议（remote_agent_registry 的元素，StreamingRemoteAgent 实现）：\n'
      + '远端 DA 的统一协议面（流式调用 / 取消等）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-agent-card-resolver',
    module: '外部接口',
    name: 'AgentCardResolver（agent 卡解析协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/client/discovery/card/agent_card_resolver.rs:19',
    summary: 'agent 卡解析 trait：按 agent 名解析 AgentCard（jiuwen-va 使用）。',
    detail: 'agent 卡解析协议（WellKnownAgentCardResolver 实现）：\n'
      + 'get_agent_card(agent_name)：按名解析远端 agent 卡（JSON 字符串）。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'get_agent_card(agent_name)', params: '&str', returns: 'Result<String, BaseError>', desc: '解析 agent 卡（async）' },
    ],
  },

  {
    id: 'type-well-known-agent-card-resolver',
    module: '外部接口',
    name: 'WellKnownAgentCardResolver（Well-Known 卡解析器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/client/discovery/card/well_known_agent_card_resolver.rs:33',
    summary: 'A2A Well-Known URI 卡解析器：base_url + 卡路径 + 认证 + TLS（jiuwen-va 使用）。',
    detail: 'A2A Well-Known URI 卡解析器（AgentCardResolver 实现，jiuwen-va 发现远端用）：\n'
      + '1. base_url：远端 Well-Known 基地址；agent_card_path：卡路径（可选）；\n'
      + '2. auth_headers：认证头；verify_ssl / ssl_cert：TLS 校验与 CA。\n\n'
      + '构造：well_known(base_url) / builder()。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'base_url', type: 'String', desc: 'Well-Known 基地址' },
      { name: 'agent_card_path', type: 'Option<String>', desc: '卡路径（可选）' },
      { name: 'auth_headers', type: 'Option<serde_json::Value>', desc: '认证头' },
      { name: 'verify_ssl / ssl_cert', type: 'bool / Option<String>', desc: 'TLS 校验与 CA' },
    ],
    methods: [
      { name: 'well_known(base_url)', params: 'impl Into<String>', returns: 'Self', desc: 'Well-Known 解析器构造' },
    ],
  },

  {
    id: 'type-rust-a2a-executor',
    module: '内部类',
    name: 'RustA2aExecutor（A2A 执行器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/openjiuwen_a2a_agent_executor.rs:78',
    summary: 'A2A server 侧执行器：JSON-RPC 分发 + 每请求上下文 + settle 规则。',
    detail: 'A2A server 侧执行器（serve_with_listener 的执行面）：\n'
      + '1. JSON-RPC 方法分发（message/send 与 task 族）；\n'
      + '2. 每请求上下文（buildRequestContext）；\n'
      + '3. settle 规则（answer / input_required / progress 等终态判定）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-host-delegation-rail',
    module: '内部类',
    name: 'HostDelegationRail（Host 委派 rail）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/delegation/remote_agent_delegation_rail.rs:105',
    summary: 'Host 侧标准 rail（priority 22）：捕获远端 ToolCall，写 in-flight / delegation 状态。',
    detail: 'Host 侧标准 rail（单元结构体，AgentRail 实现，configure 时由 DuplexDelegationRails 自动注册）：\n'
      + 'before_tool_call：解析远端工具调用，写入 in-flight / delegation 状态（供进度发布与 place-holder 判定）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-streaming-remote-agent',
    module: '外部接口',
    name: 'StreamingRemoteAgent（流式远端 agent）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/drunner/remoteclient/streaming_remote_agent.rs:59',
    summary: '流式远端 agent（A2aCapableRemoteAgent 实现）：A2aRemoteClient 的流式包装。',
    detail: '流式远端 agent（A2aCapableRemoteAgent 实现，主调用链第 10 步包装产物）：\n'
      + '包装 A2aRemoteClient 提供流式远端调用面（register_remote_agent 注册的类型）。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'type-a2a-remote-client',
    module: '外部接口',
    name: 'A2aRemoteClient（A2A 远端 client）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/drunner/remoteclient/mod.rs:420',
    summary: 'A2A 远端 client（jiuwen-va 使用）：远端 DA 的建连与调用面。',
    detail: 'A2A 远端 client（StreamingRemoteAgent 的底层，jiuwen-va 直接使用）：\n'
      + '远端 DA 的建连与调用面（A2A JSON-RPC / 流式）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'fn-a2a-register-duplex-agent',
    module: '外部接口',
    name: 'register_duplex_react_agent()（A2A agent 注册）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/registry/agent_registry.rs:72',
    summary: '把 DuplexReActAgent 登记进 A2A server registry（发布 Media A2A 的第一步）。',
    detail: 'A2A agent 注册函数（主调用链第 9 步，jiuwen-va 直接调用）：\n'
      + '按 id 把 Arc<DuplexReActAgent> 登记进 A2A registry；remove_duplex_react_agent 对应注销。',
    fresh: true,
    request: [
      { name: 'id / agent', type: '&str, Arc<DuplexReActAgent>', required: true, desc: 'A2A 注册 id 与 agent' },
    ],
    response: [],
  },

  {
    id: 'fn-a2a-serve-with-listener',
    module: '外部接口',
    name: 'serve_with_listener()（A2A 服务发布）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/lf_axum_server.rs:109',
    summary: '以 Axum 起 A2A HTTP 服务（JSON-RPC 端点 + 可选健康检查，jiuwen-va 直接调用）。',
    detail: 'A2A 服务发布函数（主调用链第 9 步，jiuwen-va 直接调用）：\n'
      + 'serve_with_listener(card, executor, listener, shutdown, health_json)：\n'
      + '1. 挂载 A2A JSON-RPC 端点（message/send 与 task 族）；\n'
      + '2. health_json 为 Some 时挂健康检查路由；\n'
      + '3. Tokio/Axum 替代 Spring 宿主。',
    fresh: true,
    request: [
      { name: 'card / executor / listener / shutdown / health_json', type: 'AgentCard, AgentExecutor, Listener, Shutdown, Option<Value>', required: true, desc: '服务配置' },
    ],
    response: [
      { name: '—', type: 'Result<..., BaseError>', desc: '服务启动结果' },
    ],
  },

  {
    id: 'type-duplex-delegation-rails',
    module: '内部类',
    name: 'DuplexDelegationRails（标准委派 rail 捆绑）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_delegation_rails.rs:51',
    summary: '内置标准 rail 捆绑：HostDelegationRail / InFlightLocalToolInterruptRail / BackgroundHistoryRail / McpInputRespRail / TaskScopedModelFilterRail。',
    detail: '内置标准 rail 捆绑（单元结构体，configure_with_config 时按 RailRole 自动应用）：\n'
      + '1. HostDelegationRail：Host 远端委派；\n'
      + '2. InFlightLocalToolInterruptRail：Worker 旧本地工具中断 / supersede；\n'
      + '3. BackgroundHistoryRail：Worker 后台完成轮历史合并（WorkerBgHistory 模式）；\n'
      + '4. McpInputRespRail：MCP input response / resume（System 开启，Media 关闭）；\n'
      + '5. TaskScopedModelFilterRail：并发 task scope 模型上下文隔离。',
    fresh: true,
    detailLinks: { InFlightLocalToolInterruptRail: 'type-in-flight-local-tool-interrupt-rail', BackgroundHistoryRail: 'type-background-history-rail', McpInputRespRail: 'type-mcp-input-resp-rail', TaskScopedModelFilterRail: 'type-task-scoped-model-filter-rail',  },
    request: [],
    response: [],
    defs: [
      {
        name: 'WorkerBgHistory',
        path: 'duplexagent/duplex_delegation_rails.rs',
        desc: '后台历史合并模式枚举：Isolated（不合并）/ FullSession（合并完整共享会话历史）等。',
        code: 'pub enum WorkerBgHistory { Isolated, /* FullSession, ... */ }',
      },
    ],
  },
{
    id: 'type-in-flight-local-tool-interrupt-rail',
    module: '内部类',
    name: 'InFlightLocalToolInterruptRail（in-flight 本地工具中断 rail）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/delegation/in_flight_local_tool_interrupt_rail.rs:32',
    summary: 'Worker 侧标准 rail：新请求对旧本地工具的中断 / supersede。',
    detail: 'Worker 侧标准 rail（单元结构体，AgentRail 实现，DuplexDelegationRails 自动注册）：\n'
      + '新请求到达时中断 / supersede 旧的本地工具调用。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-background-history-rail',
    module: '内部类',
    name: 'BackgroundHistoryRail（后台历史合并 rail）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/react/background_history_rail.rs:47',
    summary: 'Worker 侧标准 rail：后台完成轮历史合并（BackgroundHistoryMode + 上下文引擎）。',
    detail: 'Worker 侧标准 rail（DuplexDelegationRails 自动注册）：\n'
      + '1. mode：历史合并模式；\n'
      + '2. context_engine：上下文引擎（合并共享会话历史）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'mode', type: 'BackgroundHistoryMode', desc: '历史合并模式' },
      { name: 'context_engine', type: 'Arc<Mutex<ContextEngine>>', desc: '上下文引擎', typeLinks: { ContextEngine: 'type-context-engine' } },
    ],
  },

  {
    id: 'type-mcp-input-resp-rail',
    module: '内部类',
    name: 'McpInputRespRail（MCP input response rail）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/async_tasks/rails/mcp_input_resp_rail.rs:40',
    summary: 'MCP input response / resume 处理 rail（System 开启，Media 关闭；Path C）。',
    highlight: true,
    top: 2,
    detail: 'MCP input response / resume 处理 rail（单元结构体，DuplexDelegationRails 按配置注册）——route submit_mcp_input_resp（Java 保留的唯一 MCP input_resp 路径）回到等待中的 MCP 任务。三个钩子：\n'
      + '1. before_model_call：resume 链每轮首次（llm_iteration==1 且未注入）注入 resume hint system 消息——含 schema 示例 JSON（build_example_content_json）与任务 message，教 LLM 怎么填 submit_mcp_input_resp；\n'
      + '2. before_tool_call：拦截 submit_mcp_input_resp——无挂起条目则拒绝（"本 session 没有等待续答的 MCP 任务"）；单条目时 parse_content_object 规整 content、missing_required_keys 对照 schema 查缺必填键（缺则拒绝让 LLM 重试），通过后组装 {mcp_task_id, correlation_id, content} → try_complete_pending 完成 registry；\n'
      + '3. after_tool_call：续答成功后注册 deferred A2A settle、重指 MCP↔A2A bridge 与活任务上下文到当前 A2A task id、force-finish 宿主回合——插话/多窗口路由继续跟随续答流。\n\n'
      + 'rail 内无 LLM：只做纯代码校验与路由，LLM 在 rail 上游按 hint 生成答复。',
    detailLinks: { McpPendingInputRegistry: 'type-mcp-pending-input-registry', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', McpInputRespJsonUtil: 'type-mcp-input-resp-json-util', DuplexDelegationRails: 'type-duplex-delegation-rails' },
    request: [],
    response: [],
    methods: [
      { name: 'before_model_call(ctx)', params: '&AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '无', desc: '注入 resume hint（每轮一次，MCP_RESUME_HINT_INJECTED flag + llm_iteration==1 双守卫）' },
      { name: 'before_tool_call(ctx)', params: '&AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '无', desc: '拦截 submit_mcp_input_resp：校验 pending / content 必填键，组装 input_resp 并 try_complete_pending；失败拒绝（skip 虚拟工具）' },
      { name: 'after_tool_call(ctx)', params: '&AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '无', desc: '续答成功后：注册 deferred A2A settle、重指 bridge 与活任务上下文、force-finish 宿主回合' },
      { name: 'priority()', params: '无', returns: 'i32', desc: 'AgentRail trait 实现：12（匹配 Java setPriority(12)）', descLinks: { AgentRail: 'type-agent-rail' } },
      { name: 'default()', params: '无', returns: 'Self', desc: 'Default 实现：单元结构体（无字段）默认构造' },
    ],
    privateMethodsTitle: '内部辅助（4）',
    privateMethods: [
      { name: 'is_delegate_session(session_id)', params: '&str', returns: 'bool', desc: 'session id 是否含 delegate 中缀（DELEGATE_SESSION_INFIX）' },
      { name: 'as_agent_session(ctx)', params: '&AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: 'Option<&AgentSessionApi>', returnsLinks: { AgentSessionApi: 'type-agent-session-api' }, desc: '取 ctx.session 的 AgentSessionApi 视图', descLinks: { AgentSessionApi: 'type-agent-session-api' } },
      { name: 'resolve_task_client(ctx, tool_name)', params: '&AgentCallbackContext, &str', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: 'Option<Arc<dyn McpTaskClientCapabilities>>', returnsLinks: { McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' }, desc: '（async）镜像 Java resolveTaskClient：宿主 agent → DuplexAbilityManager → resolve_task_client_capabilities；工具名空/空白回退 "uiagent_action"', descLinks: { DuplexAbilityManager: 'type-duplex-ability-manager' } },
      { name: 'submit_mcp_input_resp_tool_card()', params: '无', returns: 'ToolCard', returnsLinks: { ToolCard: 'type-tool-card' }, desc: '虚拟工具卡：submit_mcp_input_resp——properties.content（object + additionalProperties，描述注明 content 须匹配 resume hint 的 requestedSchema），required=["content"]' },
    ],
    java: {
      name: 'McpInputRespRail（final class extends AgentRail）',
      location: 'Rails 管道（duplex 会话）',
      def: 'openjiuwen_extension/.../core/duplexagent/async/rails/McpInputRespRail.java:58',
      note: 'rust AgentRail 钩子不可变：效果经 rail_writeback（stash_inputs / stash_extra）暂存，AgentCallbackManager 在每个 rail 后应用。',
    },
  },

  {
    id: 'type-task-scoped-model-filter-rail',
    module: '内部类',
    name: 'TaskScopedModelFilterRail（task scope 模型过滤 rail）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/react/task_scoped_model_filter_rail.rs:31',
    summary: '并发 task scope 模型上下文隔离 rail。',
    detail: '并发 task scope 模型上下文隔离 rail（单元结构体，DuplexDelegationRails 自动注册）：\n'
      + '隔离并发 task scope 的模型上下文（各任务互不串扰）。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'fn-a2a-build-card-from-json',
    module: '外部接口',
    name: 'build_card_from_json()（A2A 卡构建）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/a2a_agent_card_builder.rs:29',
    summary: '把 JSON 解析为 AgentCard（A2A server 侧的卡构建入口）。',
    detail: 'A2A server 侧卡构建函数：\n'
      + '把远端 / 配置 JSON 解析为 AgentCard（serve_with_listener 的卡参数来源之一）。',
    fresh: true,
    request: [
      { name: 'json', type: '&serde_json::Value', required: true, desc: 'agent 卡 JSON' },
    ],
    response: [
      { name: 'card', type: 'Result<AgentCard, BaseError>', desc: '解析出的身份卡', typeLinks: { AgentCard: 'type-agent-card' } },
    ],
  },

  {
    id: 'type-a2a-request-context',
    module: '外部数据结构',
    name: 'A2aRequestContext（A2A 请求上下文）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/a2a_request_context.rs:24',
    summary: 'A2A 每请求上下文：task_id + session_id + metadata + HTTP 头。',
    detail: 'A2A 每请求上下文（RustA2aExecutor 的 buildRequestContext 产物）：\n'
      + '1. task_id / session_id：任务与会话标识；\n'
      + '2. metadata：请求元数据；http_headers：HTTP 头。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'task_id / session_id', type: 'String', desc: '任务 / 会话标识' },
      { name: 'metadata', type: 'Map<String, Value>', desc: '请求元数据' },
      { name: 'http_headers', type: 'HashMap<String, String>', desc: 'HTTP 头' },
    ],
  },

  {
    id: 'type-a2a-task-execution-registry',
    module: '内部类',
    name: 'A2aTaskExecutionRegistry（A2A 任务执行注册表）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/a2a_task_execution_registry.rs:21',
    summary: 'A2A 任务执行注册表：task_id → AbortHandle（register / unregister / cancel）。',
    detail: 'A2A 任务执行注册表（cancel → abort 已真实接线）：\n'
      + '1. register(task_id, abort)：登记任务中止句柄（RegisteredExecution）；\n'
      + '2. unregister：注销；cancel：按 task_id 中止。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'register(task_id, abort)', params: '&str, AbortHandle', returns: 'Option<Arc<RegisteredExecution>>', desc: '登记执行句柄' },
      { name: 'unregister(task_id, execution)', params: '&str, &Arc<RegisteredExecution>', returns: 'bool', desc: '注销' },
      { name: 'cancel(task_id)', params: '&str', returns: 'bool', desc: '中止任务执行' },
    ],
  },
{
    id: 'type-a2a-agent-handler',
    module: '内部类',
    name: 'A2aAgentHandler（A2A agent 处理器协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/a2a_agent_handler.rs:31',
    summary: 'A2A 处理器协议：agent 名 / 描述 + invoke / stream（RunnerA2aAgentHandler 实现）。',
    detail: 'A2A 处理器协议（RustA2aExecutor 的底层执行面）：\n'
      + '1. get_agent_name / get_agent_description：发布卡的身份信息；\n'
      + '2. invoke：阻塞式调用（rust 侧驱动流至完成返回终态）；\n'
      + '3. stream：流式调用。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'get_agent_name() / get_agent_description()', params: '无', returns: 'String', desc: '发布卡身份' },
      { name: 'invoke(inputs, context)', params: 'Value, &A2aRequestContext', returns: 'Result<Value, BaseError>', desc: '阻塞式调用', paramsLinks: { A2aRequestContext: 'type-a2a-request-context' } },
      { name: 'stream(...)', params: 'Value, &A2aRequestContext', returns: '流', desc: '流式调用' },
    ],
  },

  {
    id: 'type-runner-a2a-agent-handler',
    module: '内部类',
    name: 'RunnerA2aAgentHandler（Runner 驱动的 A2A 处理器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/runner_a2a_agent_handler.rs:36',
    summary: 'A2aAgentHandler 实现：经 Runner 调度 agent 执行（invoke / stream）。',
    detail: 'A2aAgentHandler 的 Runner 驱动实现：\n'
      + '把 A2A 请求转为 Runner 调度（run_agent / run_agent_streaming），上下文透传 A2aRequestContext。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'fn-a2a-stream-mapper',
    module: '内部类',
    name: 'A2A 流事件映射（openjiuwen_a2a_agent_executor_mapper）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/stream/openjiuwen_a2a_agent_executor_mapper.rs:40',
    summary: 'ControllerOutputPayload → A2A 流事件的映射函数族（chunk / 事件解析 / llm delta / artifact）。',
    detail: 'A2A 流事件映射函数族：\n'
      + '1. map_controller_chunk：控制器输出块 → A2A 块；\n'
      + '2. parse_agent_stream_event：payload 解析为 AgentStreamEvent；\n'
      + '3. map_agent_stream_event_payload / llm_delta_text：事件载荷映射与 LLM 增量文本；\n'
      + '4. ui_stream_metadata_from_payload / map_react_schema / artifact_update：UI 元数据、schema 与 artifact 更新。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'type-controller-output-payload',
    module: '外部数据结构',
    name: 'ControllerOutputPayload（控制器输出载荷）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/schema/controller_output.rs:7',
    summary: '控制器输出载荷（A2A 流事件映射的输入，jiuwen-va 流处理使用）。',
    detail: '控制器输出载荷（A2A 流事件映射族的输入）：\n'
      + '控制器产出的统一输出载荷（文本 / 工具调用 / 元数据等），map_controller_chunk / parse_agent_stream_event 消费。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-controller-output-chunk',
    module: '外部数据结构',
    name: 'ControllerOutputChunk（控制器输出 chunk）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/schema/controller_output.rs:73',
    summary: '控制器输出 chunk：index + type（controller_output）+ ControllerOutputPayload + last_chunk，经 OutputSchema 流给会话。',
    detail: '控制器输出 chunk（controller_output 流的单块）：\n'
      + '1. index：块序号；type_：线上 key 为 type（恒 controller_output）；controller_payload：强类型载荷（gold 字段名 controllerPayload）；last_chunk：末块标记。\n'
      + '2. 经 to_output_schema 转 OutputSchema 写入会话流；drain_stream_for_answer（McpAsyncTaskContext LLM 续轮）消费。',
    detailLinks: { ControllerOutputPayload: 'type-controller-output-payload', McpAsyncTaskContext: 'type-mcp-async-task-context', drain_stream_for_answer: { id: 'type-mcp-async-task-context', method: 'drain_stream_for_answer(stream)' } },
    request: [],
    response: [],
    fields: [
      { name: 'index', type: 'u32', desc: '块序号' },
      { name: 'type_', type: 'String', desc: '线上 key "type"（恒 controller_output）' },
      { name: 'controller_payload', type: 'ControllerOutputPayload', link: 'type-controller-output-payload', desc: '强类型载荷' },
      { name: 'last_chunk', type: 'bool', desc: '末块标记（默认 false）' },
    ],
    methods: [
      { name: 'new(index, payload)', params: 'u32, ControllerOutputPayload', paramsLinks: { ControllerOutputPayload: 'type-controller-output-payload' }, returns: 'Self', desc: '构造（type_ 填 CONTROLLER_OUTPUT_TYPE，last_chunk 默认 false）' },
      { name: 'with_last_chunk()', params: '无', returns: 'Self', desc: '标记末块（builder 式，消耗 self）' },
      { name: 'to_output_schema()', params: '无', returns: 'OutputSchema', desc: '转 OutputSchema 写入会话流' },
    ],
  },

  {
    id: 'type-agent-stream-event',
    module: '外部数据结构',
    name: 'AgentStreamEvent（agent 流事件）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/stream/agent_stream_event.rs:19',
    summary: 'agent 流事件（前端流入口的配对事件，llm_output 兜底）。',
    detail: 'agent 流事件（前端流入口的配对事件）：\n'
      + 'duplex 流的前端事件形态（llm_output 兜底之外的结构化事件）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'fn-a2a-message-convert',
    module: '内部类',
    name: 'A2A 消息转换工具（server_message_convert_util）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/server_message_convert_util.rs:18',
    summary: 'A2A 消息 → wire map / 输入 / 文本提取的转换函数族。',
    detail: 'A2A server 侧消息转换函数族：\n'
      + '1. message_to_wire_map：消息转 wire map；\n'
      + '2. message_to_inputs：消息 + task_id / context_id 转输入；\n'
      + '3. first_non_blank_text：首个非空文本；is_internal_agent_stream_event_text：内部流事件文本判定。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-a2a-client-config',
    module: '外部数据结构',
    name: 'A2aClientConfig（A2A client 配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/mod.rs:142',
    summary: 'A2A client 配置（远端发现与建连的配置面）。',
    detail: 'A2A client 配置（A2aRemoteClient 建连的配置面）。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'type-agent-stream-event-emitter',
    module: '内部类',
    name: 'AgentStreamEventEmitter（agent 流事件发射器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/stream/agent_stream_event_emitter.rs:47',
    summary: 'agent 流事件发射器：会话 + reply 绑定 + 文本块 / 工具调用开启状态机。',
    detail: 'agent 流事件发射器（JNI 流回调用绑定）：\n'
      + '1. reply_id → 活动 JNI streamCb 绑定（live drain 不回退）；\n'
      + '2. agent_started / model_call_open / text_block_open：开启状态原子标志；\n'
      + '3. open_tool_calls / open_tool_results / streamed_tool_result_ids：工具调用与结果簿记。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'session / reply_id', type: 'Arc<AgentSession> / String', desc: '会话与回复绑定' },
      { name: 'agent_started / model_call_open / text_block_open', type: 'AtomicBool', desc: '开启状态标志' },
      { name: 'open_tool_calls / open_tool_results / streamed_tool_result_ids', type: 'Mutex<HashSet<String>>', desc: '工具调用 / 结果簿记' },
    ],
  },

  {
    id: 'type-a2a-task-store',
    module: '内部类',
    name: 'A2aTaskStore（A2A 任务存储）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/tasks/a2a_task_store.rs:26',
    summary: 'A2A 任务存储工厂：redis(redis_url) 构造 RedisA2aTaskStore。',
    detail: 'A2A 任务存储（tasks 模块）：\n'
      + 'redis(redis_url)：构造 RedisA2aTaskStore（A2A task 持久化）。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'redis(redis_url)', params: '&str', returns: 'Result<RedisA2aTaskStore, BaseError>', desc: 'Redis 任务存储构造' },
    ],
  },

  {
    id: 'type-redis-a2a-task-store',
    module: '内部类',
    name: 'RedisA2aTaskStore（Redis A2A 任务存储）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/tasks/redis_a2a_task_store.rs:117',
    summary: 'Redis 后端的 A2A 任务存储实现。',
    detail: 'Redis 后端的 A2A 任务存储（RedisBackend 抽象 + RealRedisBackend 实现）：\n'
      + 'A2A task 的 Redis 持久化。',
    fresh: true,
    request: [],
    response: [],
  },
];
