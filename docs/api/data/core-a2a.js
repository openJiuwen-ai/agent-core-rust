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
    id: 'type-controller-agent',
    module: '内部类',
    name: 'ControllerAgent（单 agent Controller 执行体）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/controller_agent.rs:26',
    summary: '单 agent Controller 执行体（BaseAgent 实现）：包装 Controller 的事件驱动执行。',
    detail: '单 agent Controller 执行体（singleagent 侧，BaseAgent 实现，agent_registry 的 controller 表元素）：\n'
      + '包装 Controller（Arc 共享）处理复杂事件驱动任务（任务调度 + 事件处理），nav / pc 等 agent 的基础。\n\n'
      + '注意：BaseAgent 的 ability_manager / prompt_builder 四个方法在本类型上 panic 不支持（应走 controller().ability_manager()）；register_rail 为空实现；invoke 经 Controller 事件流执行。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'card', type: 'AgentCard', desc: '身份卡' },
      { name: 'controller', type: 'Arc<Controller>', desc: '事件驱动执行体（任务调度 + 事件处理）' },
      { name: 'config', type: 'ControllerConfig', desc: '最近一次应用的配置快照（controller 在 Arc 后不可 &mut 改，重建时才更新）' },
    ],
    methods: [
      { name: 'new(card, config)', params: 'AgentCard, ControllerConfig', returns: 'Self', desc: '构造：默认 BaseAbilityManager + ContextEngine 初始化 Controller' },
      { name: 'with_components(card, config, ability_manager, context_engine)', params: 'AgentCard, ControllerConfig, BaseAbilityManager, ContextEngine', returns: 'Self', desc: '构造：显式传入能力管理器与上下文引擎' },
      { name: 'controller()', params: '无', returns: '&Arc<Controller>', desc: '取内部 Controller（能力访问走 controller().ability_manager()）' },
      { name: 'config()', params: '无', returns: '&ControllerConfig', desc: '取配置快照（镜像 java getConfig()）' },
      { name: 'set_event_handler(handler)', params: 'Arc<dyn EventHandler>', returns: '()', desc: '设置事件处理器（async，转发 controller）' },
      { name: 'add_task_executor(task_type, builder)', params: '&str, Box<dyn Fn(TaskExecutorDependencies) -> Box<dyn TaskExecutor> + Send + Sync>', returns: '()', desc: '按任务类型注册 task executor（async，转发 controller）' },
      { name: 'release_session(session_id)', params: '&str', returns: '()', desc: '释放会话资源：退订 controller 事件队列 + Runner::release（async，镜像 java releaseSession）' },
      { name: 'to_agent_session(session)', params: '&Session', returns: 'Arc<AgentSessionApi>', desc: 'Session 转 AgentSessionApi 门面（rust 侧 Session 是具体结构体，永远新建；镜像 java toAgentSession）' },
      { name: 'apply_config(config)', params: 'serde_json::Value', returns: 'Result<(), BaseError>', desc: '应用新配置（async，镜像 java configure(Object config)）' },
    ],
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
    detailLinks: { TraceSchema: { id: 'type-output-schema', def: 'TraceSchema' }, StreamSchema: { id: 'type-output-schema', def: 'StreamSchema' }, WorkflowChunk: { id: 'type-output-schema', def: 'WorkflowChunk' }, hydrateControllerChunk: { id: 'type-output-schema', def: 'hydrateControllerChunk' }, StreamWriter: 'type-stream-writer', StreamMode: 'type-stream-mode', OutputSchema: 'type-output-schema' },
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
    name: 'A2A注册机制',
    method: '函数',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/registry/agent_registry.rs:72',
    summary: '主调用链第 9 步：agent 按 id 登记进 registry，再包装执行器、以 Axum 起 HTTP 服务发布（发布 Media A2A 走此机制）。',
    detail: '主调用链第 9 步（bbp_demo.rs:864/885）：A2A 注册机制——agent 先按 id 登记进 registry（agent_registry.rs 三张表：react_registry / controller_registry / duplex_registry），再包装执行器、以 Axum 起 HTTP 服务发布（Tokio/Axum 替代 Spring 宿主）。\n\n'
      + '以发布 Media A2A 为例：\n'
      + '1. register_duplex_react_agent(id, Arc<DuplexReActAgent>)：把 Media 的 DuplexReActAgent 登记进 duplex_registry；\n'
      + '2. RustA2aExecutor 包装执行（JSON-RPC 分发 / 每请求上下文 / settle 规则）；\n'
      + '3. serve_with_listener(card, executor, listener, ...)（lf_axum_server.rs:109）：起 HTTP 服务（JSON-RPC 端点 + 可选健康检查）。\n\n'
      + '三张表 react_registry / controller_registry / duplex_registry 分别服务 ReActAgent / ControllerAgent / DuplexReActAgent——本页主要方法按三组列出；A2A server 执行器只解析 duplex 表。\n\n'
      + '三张表是三个独立的函数内 static（各自 OnceLock 惰性初始化、各自独立的 Mutex + HashMap；源码里都叫 REGISTRY，但 Rust 项作用域使它们互不共享，value 类型也各不相同），键空间各自独立——同一 id 可同时出现在不同表。\n\n'
      + '存储形态差异：react/controller 表存 Arc<tokio::sync::Mutex<...>>，duplex 表直接存 Arc<DuplexReActAgent>。根因是并发模型不同——ReActAgent / ControllerAgent 的 BaseAgent 核心方法是 &mut self（invoke）甚至自消费（stream(self: Box<Self>)），Arc 给不出 &mut，包一层 tokio Mutex 让调用方 lock() 解出独占访问；DuplexReActAgent 热路径全是共享引用（stream(self: &Arc<Self>)、configure_* 全 &self，内部并发由 Arc<DuplexController> 自带锁承担），调用方 clone Arc 直接用，外层再加锁反而串行化并发会话。duplex 唯一需要 &mut 的 setup 期 reconfigure 由 take_duplex_react_agent + Arc::get_mut（摘出后强计数降 1）+ re-insert 解决。',
    detailLinks: {
      register_duplex_react_agent: { id: 'fn-chain-publish-a2a', method: 'register_duplex_react_agent(id, agent)' },
      serve_with_listener: 'fn-a2a-serve-with-listener',
      DuplexReActAgent: 'type-duplex-react-agent',
      ReActAgent: 'type-react-agent',
      ControllerAgent: 'type-controller-agent',
      DuplexController: 'type-duplex-controller',
      RustA2aExecutor: 'type-rust-a2a-executor',
    },
    fresh: true,
    highlight: true,
    top: true,
    methodsGroups: [
      {
        title: 'ReActAgent 组（单 agent 注册表）',
        rows: [
          { name: 'register_react_agent(id, agent)', params: '&str, ReActAgent', paramsLinks: { ReActAgent: 'type-react-agent' }, returns: '()', desc: '存入 registry，内层包 Arc<tokio::sync::Mutex<ReActAgent>>（invoke 需 &mut self，锁供调用方解出独占访问）', descLinks: { ReActAgent: 'type-react-agent' } },
          { name: 'get_react_agent(id)', params: '&str', returns: 'Option<Arc<tokio::sync::Mutex<ReActAgent>>>', returnsLinks: { ReActAgent: 'type-react-agent' }, desc: '按 id 查' },
          { name: 'remove_react_agent(id)', params: '&str', returns: 'bool', desc: '删除，返回是否存在过' },
        ],
      },
      {
        title: 'ControllerAgent 组（controller 注册表）',
        rows: [
          { name: 'register_controller_agent(id, agent)', params: '&str, ControllerAgent', paramsLinks: { ControllerAgent: 'type-controller-agent' }, returns: '()', desc: '存入 registry，内层包 Arc<tokio::sync::Mutex<ControllerAgent>>（invoke 需 &mut self，锁供调用方解出独占访问）', descLinks: { ControllerAgent: 'type-controller-agent' } },
          { name: 'get_controller_agent(id)', params: '&str', returns: 'Option<Arc<tokio::sync::Mutex<ControllerAgent>>>', returnsLinks: { ControllerAgent: 'type-controller-agent' }, desc: '按 id 查' },
          { name: 'remove_controller_agent(id)', params: '&str', returns: 'bool', desc: '删除，返回是否存在过' },
        ],
      },
      {
        title: 'DuplexReActAgent 组（A2A 发布直接使用）',
        rows: [
          { name: 'register_duplex_react_agent(id, agent)', params: '&str, Arc<DuplexReActAgent>', paramsLinks: { DuplexReActAgent: 'type-duplex-react-agent' }, returns: '()', desc: '登记进 A2A registry；入参已是 Arc 直接存放（发布 Media A2A 第一步，A2A 执行器经此解析 agent）。不包 tokio Mutex——duplex 热路径全共享引用，原因见功能介绍', descLinks: { DuplexReActAgent: 'type-duplex-react-agent' } },
          { name: 'get_duplex_react_agent(id)', params: '&str', returns: 'Option<Arc<DuplexReActAgent>>', returnsLinks: { DuplexReActAgent: 'type-duplex-react-agent' }, desc: '按 id 查（serve_with_listener 的执行器解析 agent 用）', descLinks: { serve_with_listener: 'fn-a2a-serve-with-listener' } },
          { name: 'list_duplex_react_agents()', params: '无', returns: 'Vec<Arc<DuplexReActAgent>>', returnsLinks: { DuplexReActAgent: 'type-duplex-react-agent' }, desc: '列出全部：只有 session_id 的兜底查找用（find_live_session 逐个问 controller.task_scheduler；react/controller 的入口都带 agent_id，无需枚举）' },
          { name: 'take_duplex_react_agent(id)', params: '&str', returns: 'Option<Arc<DuplexReActAgent>>', returnsLinks: { DuplexReActAgent: 'type-duplex-react-agent' }, desc: '取走：remove 并返回所有权——表直接存 Arc（无外层 tokio Mutex），setup 期 reconfigure 要 Arc::get_mut（强计数降 1）再 register 回；当前无调用方（configure_* 已全 &self）' },
          { name: 'remove_duplex_react_agent(id)', params: '&str', returns: 'bool', desc: '删除，返回是否存在过（注销）' },
        ],
      },
    ],
    privateMethods: [
      { name: 'react_registry()', params: '无', returns: '&\'static Mutex<HashMap<String, Arc<tokio::sync::Mutex<ReActAgent>>>>', returnsLinks: { ReActAgent: 'type-react-agent' }, desc: '函数内 static REGISTRY（与其他两表同名但独立，Rust 项作用域），OnceLock 惰性初始化' },
      { name: 'controller_registry()', params: '无', returns: '&\'static Mutex<HashMap<String, Arc<tokio::sync::Mutex<ControllerAgent>>>>', returnsLinks: { ControllerAgent: 'type-controller-agent' }, desc: '函数内 static REGISTRY（与其他两表同名但独立，Rust 项作用域），OnceLock 惰性初始化' },
      { name: 'duplex_registry()', params: '无', returns: '&\'static Mutex<HashMap<String, Arc<DuplexReActAgent>>>', returnsLinks: { DuplexReActAgent: 'type-duplex-react-agent' }, desc: '函数内 static REGISTRY（与其他两表同名但独立，Rust 项作用域）；存 Arc<DuplexReActAgent> 本身（不加外层 tokio Mutex，agent 内部自带锁）' },
    ],
    examples: [
      {
        text: '真实调用点：jiuwen-va/src-tauri/src/bbp_demo.rs:933（build_runtime 内，Media agent 分支）。此前 media_agent 已完成 configure_with_config（RailRole::Worker 等）与业务 rail 注册，此处按 local_media_id 登记进 duplex 表——A2A server 执行器随后按此 id 解析 agent。',
        links: { DuplexReActAgent: 'type-duplex-react-agent' },
        code: '// 1. Media agent 按 id 登记进 registry\nagent_registry::register_duplex_react_agent(&local_media_id, Arc::clone(&media_agent));',
      },
      {
        text: '真实调用点：jiuwen-va/src-tauri/src/bbp_demo.rs:954。绑 127.0.0.1:0 随机端口，build_card_from_json 构造 Media AgentCard（endpoint 指向 /a2a/jsonrpc/），spawn serve_with_listener 起服务：RustA2aExecutor 包装执行、oneshot 作 shutdown 信号、health_json 挂健康检查。',
        links: { serve_with_listener: 'fn-a2a-serve-with-listener', RustA2aExecutor: 'type-rust-a2a-executor', AgentCard: 'type-agent-card' },
        code: '// 2. 绑端口 + 构造 Media AgentCard\nlet listener = TcpListener::bind("127.0.0.1:0").await?;\nlet endpoint = format!("http://{}/a2a/jsonrpc/", listener.local_addr()?);\nlet a2a_card = build_card_from_json(&json!({\n    "name": "media-agent",\n    "description": "车载多媒体领域 Agent：媒体搜索、播放、应用与界面操作",\n    "version": "1.0.0", "endpoint": endpoint,\n    "capabilities": {"streaming": true, "pushNotifications": false, "extendedAgentCard": false},\n    "skills": [{"id": "media-automation", "name": "Media Automation",\n        "description": "搜索媒体并执行已配置的媒体 MCP 工具", "tags": ["media", "mcp", "a2a"]}]\n}))?;\n\n// 3. spawn 起 A2A 服务（shutdown 用 oneshot，health_json 挂健康检查）\nlet (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();\nlet server_id = local_media_id.clone();\ntauri::async_runtime::spawn(async move {\n    if let Err(e) = serve_with_listener(\n        a2a_card,\n        RustA2aExecutor::new(server_id),\n        listener,\n        async move { let _ = shutdown_rx.await; },\n        Some(json!({"core_backend": "rust", "agent": "media-agent"})),\n    ).await {\n        log::error!("[jiuwenva-duplex] Media A2A server stopped: {e}");\n    }\n});',
      },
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
    summary: 'A2A server 侧执行器：注册表解析 + 每请求上下文 + settle 规则。',
    detail: 'A2A server 侧执行器（serve_with_listener 的执行面，AgentExecutor 实现）：\n'
      + '1. execute 建每请求上下文（A2aRequestContext：task_id / session_id / metadata / headers），message → inputs（deviceId 全量透传）；\n'
      + '2. 按 agent_id 三注册表顺序解析（controller → duplex → react），drive_agent 后台任务驱动，映射结果经 mpsc 流回；\n'
      + '3. worker 登记 A2aTaskExecutionRegistry（cancel → abort）；\n'
      + '4. settle 规则：controller task_interaction → ArtifactUpdate + Task(InputRequired)；task_completion → ArtifactUpdate + Task(Completed)；task_failed → Task(Failed)；react answer → ArtifactUpdate + Task(Completed)；result_type=input_required → Task(InputRequired)；delegation_progress / llm_output / llm_reasoning → 非终态 ArtifactUpdate（token delta）；error → Task(Failed)。\n'
      + '5. 延迟 handoff settle：background_delegation_handoff 流结束后 settle_duplex_stream_end——await U*d 槽（delegation_progress 循环 rearm），仅 answer / error / interrupted / InputRequired 才 Complete。\n'
      + '6. 流结束保证：每轮 react 任务结束必发 TASK_COMPLETION 终态 chunk——handoff 轮亦然（载荷 result_type=background_delegation_handoff），经 pipeline 盖上 stream_task_id 后结束并行流，驱动循环在 Ok(None) 处退出，转 settle_duplex_stream_end 收尾（有 pending 槽等 U*d 结算，无则合成 COMPLETE）。早期实现曾因该 chunk 缺失/未盖章导致流挂起、靠 AGENT_END 2s 宽限兜底；对齐完成后兜底已删除（单测 + demo barge 实证，见底部"设计分析"）。',
    detailLinks: {
      AgentExecutor: { id: 'type-a2a-lf-sdk', def: 'AgentExecutor' },
      ArtifactUpdate: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' },
      InputRequired: { id: 'type-a2a-lf-sdk', def: 'TaskState' },
      Task: { id: 'type-a2a-lf-sdk', def: 'Task' },
      A2aRequestContext: 'type-a2a-request-context',
      A2aTaskExecutionRegistry: 'type-a2a-task-execution-registry',
    },
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'agent_id', type: 'String', desc: '注册表解析键（controller → duplex → react 三表顺序查找）' },
    ],
    methods: [
      { name: 'new(agent_id)', params: 'impl Into<String>', returns: 'Self', desc: '构造：仅持 agent_id，解析在 execute 时按注册表查找' },
      { name: 'execute(ctx)', nameLinks: { 'execute(ctx)': { id: 'type-rust-a2a-executor', ex: 'exec-step1' } }, params: 'ExecutorContext', paramsLinks: { ExecutorContext: { id: 'type-a2a-lf-sdk', def: 'ExecutorContext' } }, returns: "BoxStream<'static, Result<StreamResponse, A2AError>>", returnsLinks: { StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' }, A2AError: { id: 'type-a2a-lf-sdk', def: 'A2AError' } }, desc: 'AgentExecutor 实现：A2aRequestContext::from_executor_context 建上下文 → message_to_inputs → log_assembled_sa_to_da + timing span → emit Working status_update → 登记 worker 到 A2aTaskExecutionRegistry（cancel 可 abort）→ spawn drive_agent 经 mpsc 流回——方法名可点跳下方详解', descLinks: { AgentExecutor: { id: 'type-a2a-lf-sdk', def: 'AgentExecutor' }, A2aRequestContext: 'type-a2a-request-context', A2aTaskExecutionRegistry: 'type-a2a-task-execution-registry' } },
      { name: 'cancel(ctx)', params: 'ExecutorContext', paramsLinks: { ExecutorContext: { id: 'type-a2a-lf-sdk', def: 'ExecutorContext' } }, returns: "BoxStream<'static, Result<StreamResponse, A2AError>>", returnsLinks: { StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' }, A2AError: { id: 'type-a2a-lf-sdk', def: 'A2AError' } }, desc: 'AgentExecutor 实现：A2aTaskExecutionRegistry.cancel abort in-flight worker，回报 Task(Canceled)', descLinks: { AgentExecutor: { id: 'type-a2a-lf-sdk', def: 'AgentExecutor' }, A2aTaskExecutionRegistry: 'type-a2a-task-execution-registry', Task: { id: 'type-a2a-lf-sdk', def: 'Task' } } },
      { name: 'drive_agent(agent_id, inputs, request_ctx, tx)', params: '&str, Value, &A2aRequestContext, mpsc::Sender<...>', paramsLinks: { A2aRequestContext: 'type-a2a-request-context' }, returns: 'Result<(), BaseError>', desc: '【私有】三注册表顺序解析：controller（InputEvent + controller().stream + map_controller_chunk）→ duplex（drive_duplex_react_agent）→ react（react_loop_stream + map_react_schema）；全未命中报 SysOperationError "Agent {} not found in any registry"' },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'try_send',
        path: 'tokio::sync::mpsc::Sender（tokio 三方类型方法，非本仓）',
        desc: '非阻塞投递：channel 未满必成、满则返回 TrySendError 丢弃——④ 用它发 Working 首事件，execute 自身永不 await（背压只约束 worker 侧 drive_agent 的 send().await）。\n\n通道类型：mpsc::channel::<Result<StreamResponse, A2AError>>(64) → tx 为 Sender<Result<StreamResponse, A2AError>>（move 进 drive_agent spawn）、rx 为 Receiver<Result<StreamResponse, A2AError>>（经 ReceiverStream 折成 BoxStream 返回）；每帧 = Ok(StreamResponse) / Err(A2AError)。',
        code: 'let (tx, rx) = mpsc::channel::<Result<StreamResponse, A2AError>>(64);\nlet _ = tx.try_send(Ok(status_update(TaskState::Working, &task_id, &context_id))); // 满则丢弃',
      },
    ],
    examplesTitle: 'execute(ctx) 详解',
    examples: [
      {
        exId: 'exec-step1',
        text: '**① 建每请求上下文（:98-109）**：A2aRequestContext::from_executor_context 收拢 task_id / session_id / metadata / http_headers（service_params 展平取首值）——镜像 Java buildRequestContext；message_id 预取供 ③ 打点。库内调用方（sdk server tests）可能不带 message——有 message 才做后续转换。',
        links: { A2aRequestContext: 'type-a2a-request-context' },
        code: '// ① 每请求上下文（:98-109，镜像 Java buildRequestContext）\nlet request_ctx = A2aRequestContext::from_executor_context(&ctx);\nlet task_id: String = request_ctx.task_id().to_string();\nlet context_id: String = request_ctx.session_id().to_string();\n// 库内调用方（sdk server tests）可能不带 message——有 message 才做后续转换\nlet message = ctx.message.clone();\nlet message_id = message.as_ref().map(|m| m.message_id.clone()).unwrap_or_default();',
      },
      {
        exId: 'exec-step2',
        text: '**② 输入转换（:112-115）**：server_message_convert_util::message_to_inputs 把 A2A Message 转 openjiuwen inputs（query / conversation_id / sessionId / task_id + metadata 全量透传，deviceId 不丢）——镜像 Java messageToInputs；message 缺省时退化为空对象；详解见 A2A 消息转换工具页。',
        links: { 'A2A 消息转换工具': { id: 'fn-a2a-message-convert', ex: 'exec-message-inputs' } },
        code: '// ② message → inputs（:112-115，metadata 含 deviceId 全量透传）\nlet inputs = message\n    .as_ref()\n    .map(|m| server_message_convert_util::message_to_inputs(m, &task_id, &context_id))\n    .unwrap_or_else(|| Value::Object(Map::new()));',
      },
      {
        exId: 'exec-step3',
        text: '**③ 观测打点（:119-142）**：有 message 时先 [A2A-MSG] log_assembled_sa_to_da 记录 SA→DA 组装报文（HTML A2A tab 消费），再 server_span 起 timing span；inputs 非空打 executor_start（message_correlation 带 task / context / message 三号，message_id 空白则省略）。',
        code: '// ③ 观测打点（:119-142）：A2A-MSG 组装报文 + timing span\nif let Some(msg) = message.as_ref() {\n    if let Some(wire) = server_message_convert_util::message_to_wire_map(msg) {\n        a2a_json_trace_log::log_assembled_sa_to_da(\n            Some(&task_id), Some(&context_id), Some(&wire), inputs.as_object());\n    }\n}\nlet mut timing = a2a_timing_log::server_span(&task_id);\nlet executor_started = inputs.as_object().map(|o| !o.is_empty()).unwrap_or(false);\nif executor_started {\n    timing.mark_with("executor_start", &a2a_timing_log::message_correlation(\n        Some(&task_id), Some(&context_id),\n        if message_id.trim().is_empty() { None } else { Some(&message_id) },\n    ));\n}',
      },
      {
        exId: 'exec-step4',
        text: '**④ 首事件 Working（:146-149）**：mpsc(64) 开通道后 tx.try_send status_update(TaskState::Working) 先入队——SA first_event 拿到 eventKind=status_update，匹配 Java emitter.startWork() 形状；try_send 满则丢弃，execute 自身永不 await。',
        links: { TaskState: { id: 'type-a2a-lf-sdk', def: 'TaskState' }, status_update: 'fn-a2a-stream-mapper', try_send: { id: 'type-rust-a2a-executor', def: 'try_send' } },
        code: '// ④ 首事件 Working（:146-149，try_send：channel 满则丢弃，不阻塞）\nlet (tx, rx) = mpsc::channel::<Result<StreamResponse, A2AError>>(64);\nlet _ = tx.try_send(Ok(status_update(TaskState::Working, &task_id, &context_id)));',
      },
      {
        exId: 'exec-step5',
        text: '**⑤ 后台驱动 + registry 登记（:144-156）**：spawn drive_agent 后台驱动（三注册表解析，结果经 mpsc 流回），worker 登记 A2aTaskExecutionRegistry——cancel(ctx) 由此 abort（镜像 Java worker 线程 interrupt）。',
        links: { A2aTaskExecutionRegistry: 'type-a2a-task-execution-registry', drive_agent: { id: 'type-rust-a2a-executor', method: 'drive_agent' } },
        code: '// ⑤ 后台驱动 + 登记 registry（:144-156，cancel 可 abort）\nlet agent_id = self.agent_id.clone();\nlet worker_agent_id = agent_id.clone();\nlet worker = tokio::spawn(async move {\n    drive_agent(&agent_id, inputs, &request_ctx, tx).await\n});\nlet execution = a2a_task_execution_registry::register(&task_id, worker.abort_handle());',
      },
      {
        exId: 'exec-step6',
        text: '**⑥ watcher 收尾 + 返回 BoxStream（:157-195）**：另起 watcher 任务等 worker join 后按四分支收尾（完整代码见下方"流管道与取消联动"框），execute 自身直接 Box::pin(ReceiverStream::new(rx)) 返回（从不 await 自身 IO）。\n\n为什么后台任务 + channel 而不是 block_on：execute 在 axum handler 内被调（已在 tokio runtime 上），block_on 会 panic——spawn 后台任务让 LF server 以 BoxStream 拉事件。',
        code: '// ⑥ watcher + 返回 BoxStream（:157-195；watcher 四分支完整代码见下方"流管道与取消联动"框）\nlet worker_task_id = task_id.clone();\ntokio::spawn(async move {\n    let drive_result = worker.await;\n    if let Some(reg) = &execution {\n        a2a_task_execution_registry::unregister(&worker_task_id, reg);\n    }\n    match drive_result {\n        Err(join_err) if join_err.is_cancelled() => { /* aborted by cancel：info 日志 */ }\n        Err(join_err) => { /* join 失败：executor_failed */ }\n        Ok(Err(e)) => { /* drive 出错：executor_failed */ }\n        Ok(Ok(())) => { /* 正常结束：executor_complete */ }\n    }\n});\nBox::pin(ReceiverStream::new(rx))',
      },
      {
        exId: 'exec-stream',
        text: '**流管道与取消联动详解**\n'
          + '① mpsc(64)：容量 64 的有界通道——worker 灌满后 tx.send().await 背压（等接收方取走），不丢终态；\n'
          + '② Working 首事件走 try_send：channel 未满必成，满则丢弃（execute 自身永不 await）；\n'
          + '③ register(task_id, abort_handle)：cancel(ctx) 经 A2aTaskExecutionRegistry.cancel abort 该 worker（镜像 Java worker 线程 interrupt）——execute 侧 watcher 见到 JoinError::is_cancelled 只记 info，不再补 Task（cancel 方自己回报 Task(Canceled)）；\n'
          + '④ watcher 四分支（无论哪支都先 unregister 防 registry 残留）：被取消 → info 日志；join panic / drive Err(e) → error 日志 + timing executor_failed；Ok(()) → timing executor_complete；\n'
          + '⑤ 接收端弃流：drive_agent 内 tx.send().await.is_err() 即返回 Ok(()) 停排（客户端取消 / 流提前终止），不再向死信 channel 灌事件。\n\n'
          + 'cancel(ctx)（:198-216）：不建上下文、不碰 worker 内部状态——直接 registry.cancel 后返回单事件流 Task(Canceled)。',
        links: { A2aTaskExecutionRegistry: 'type-a2a-task-execution-registry', drive_agent: { id: 'type-rust-a2a-executor', method: 'drive_agent' }, 'cancel(ctx)': { id: 'type-rust-a2a-executor', method: 'cancel' } },
        code: '// watcher：等 worker join，四分支收尾（:158-194）\nlet worker_task_id = task_id.clone();\ntokio::spawn(async move {\n    let drive_result = worker.await;\n    if let Some(reg) = &execution {\n        a2a_task_execution_registry::unregister(&worker_task_id, reg);\n    }\n    match drive_result {\n        Err(join_err) if join_err.is_cancelled() => {\n            // worker 被 A2aTaskExecutionRegistry.cancel abort\n            log::info!("RustA2aExecutor: taskId={} drive aborted", worker_task_id);\n        }\n        Err(join_err) => {\n            log::error!("RustA2aExecutor: agent {} drive join failed: {}",\n                worker_agent_id, join_err);\n            if executor_started { timing.mark("executor_failed"); }\n        }\n        Ok(Err(e)) => {\n            log::error!("RustA2aExecutor: agent {} drive failed: {}",\n                worker_agent_id, e.message());\n            if executor_started { timing.mark("executor_failed"); }\n        }\n        Ok(Ok(())) => {\n            if executor_started { timing.complete("executor_complete"); }\n        }\n    }\n});',
      },
    ],
    java: {
      name: 'OpenJiuwenA2aAgentExecutor',
      location: 'A2A server 起服务时包装执行（nativeServe 路径由 rust 替代）',
      def: 'openjiuwen_extension/.../a2a/server/OpenJiuwenA2aAgentExecutor.java',
      note: 'settle 规则与 lookup 顺序 1:1 镜像；Java 的 worker 线程中断对应 rust 的 abort_handle；Java buildRequestContext 对应 rust A2aRequestContext。',
    },
    analysis: 'AGENT_END 2s 宽限（AGENT_END_SETTLE_GRACE）已删除（2026-09-19）——排查与实证全过程：\n'
      + '1. 起因：早期 rust 实现里，barge handoff_close 后 A2A 流可能保持打开不结束（轮终终态 chunk 缺失/未盖章 stream_task_id），SA invoke 等待方永久挂起——于是在 executor 加 2s 静默宽限兜底（e9416d7 下沉 core 时自 JNI 原样带入，Java 无此常量）。\n'
      + '2. 机制推演：Java 的流结束保证其实是 ReActTaskExecutor 每轮结束必发 TASK_COMPLETION 终态 chunk（handoff 轮载荷 result_type=background_delegation_handoff），经 task-scoped writer 盖章 stream_task_id → ParallelControllerStreamIterator 据此合法结束流 → processStreaming 循环退出 → tryCompleteFromDeferredHandoffSettle / completeFromNonSettlingStreamEnd 收尾。rust 侧同一机制齐全（routing_event_handler 轮任务 id = stream_task_id、task_execute_pipeline stamp_task_id、react_task_executor 无条件 task_completion）。\n'
      + '3. 单测实证：stream_parallel_ends_on_handoff_round_task_completion（duplex_controller 测试）——handoff 载荷的 TASK_COMPLETION chunk 盖章后，并行流 yield 一次即结束、ref 释放。\n'
      + '4. demo 实证（jiuwenva barge 复现）：T1「用 media 打开 qq 音乐」→ T2 插话「播放周杰伦」——「Controller stream completed」在轮终即出现，驱动循环 Ok(None) 退出转 U*d 槽等待，后台结算 12s 内 complete slot（resultType=input_required）回 SA；全程 AGENT_END grace 未触发。\n'
      + '5. 结论与动作：宽限是对齐完成前遗留的防御代码，正常路径轮终终态已保证流结束——已删除（常量 + deadline select 循环 + chunk_is_agent_end 检测），与 Java 完全同构：消费端只认流结束信号。',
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
    highlight: true,
    top: 4,
    summary: 'A2A 每请求上下文：task_id + session_id + metadata + HTTP 头。',
    detail: 'A2A 每请求上下文（RustA2aExecutor 的 buildRequestContext 产物，镜像 Java com.openjiuwen.extensions.a2a.server.A2aRequestContext）：\n'
      + '1. task_id / session_id：任务与会话标识；\n'
      + '2. metadata：请求元数据；http_headers：HTTP 头（service_params 展平）。\n\n'
      + '四字段均私有，统一经访问器读取；构造两入口：from_executor_context（execute 热路径）与 Builder（测试 / 手工构造，Default 派生 + 链式 set）。',
    detailLinks: { RustA2aExecutor: 'type-rust-a2a-executor' },
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'task_id', type: 'String（私有）', desc: 'A2A 任务号（ctx.task_id，task_id() 读）' },
      { name: 'session_id', type: 'String（私有）', desc: '会话号：message.contextId 优先、无 message 回退 SDK context_id（cancel 路径，session_id() 读）' },
      { name: 'metadata', type: 'Map<String, Value>（私有）', desc: '请求元数据（message.metadata，无则空 map，metadata() 读）' },
      { name: 'http_headers', type: 'HashMap<String, String>（私有）', desc: 'HTTP 头：service_params 展平取首值——镜像 JNI 喂 JSONRPCContextKeys.HEADERS_KEY 的 Map<String, String> 形状（http_headers() 读）' },
    ],
    methods: [
      { name: 'task_id() / session_id()', params: '无', returns: '&str', desc: '任务号 / 会话号访问器（:32 / :36）' },
      { name: 'metadata() / http_headers()', params: '无', returns: '&Map<String, Value> / &HashMap<String, String>', desc: '元数据 / HTTP 头访问器（:40 / :44）' },
      { name: 'from_executor_context(ctx)', nameLinks: { 'from_executor_context(ctx)': { id: 'type-a2a-request-context', ex: 'exec-ctx-inputs' } }, params: '&ExecutorContext', paramsLinks: { ExecutorContext: { id: 'type-a2a-lf-sdk', def: 'ExecutorContext' } }, returns: 'Self', desc: 'SDK 执行上下文构造（:53）——镜像 Java buildRequestContext：task_id = ctx.task_id；session_id = message.contextId 优先、无 message 回退 ctx.context_id（cancel 路径）；metadata = message.metadata（无则空）；http_headers = service_params 展平取首值（多值头坍缩为第一值）——方法名可点跳下方详解' },
      { name: 'builder()', params: '无', returns: 'Builder', returnsLinks: { Builder: { id: 'type-a2a-request-context', def: 'Builder' } }, desc: 'Builder 构造入口（:72），链式 set 见下方"结构定义"' },
    ],
    defs: [
      {
        name: 'Builder',
        path: 'a2a_request_context.rs:78',
        desc: '镜像 Java A2aRequestContext.Builder（Default 派生）：task_id / session_id / metadata / http_headers 四个链式 set + build 收口（:86-114）——测试与手工构造用（from_executor_context 是 execute 热路径的构造入口）。',
        code: 'pub struct Builder {\n    task_id: String,\n    session_id: String,\n    metadata: Map<String, Value>,\n    http_headers: HashMap<String, String>,\n}\n\nimpl Builder {\n    pub fn task_id(mut self, task_id: impl Into<String>) -> Self {\n        self.task_id = task_id.into();\n        self\n    }\n    pub fn session_id(mut self, session_id: impl Into<String>) -> Self {\n        self.session_id = session_id.into();\n        self\n    }\n    pub fn metadata(mut self, metadata: Map<String, Value>) -> Self {\n        self.metadata = metadata;\n        self\n    }\n    pub fn http_headers(mut self, http_headers: HashMap<String, String>) -> Self {\n        self.http_headers = http_headers;\n        self\n    }\n    pub fn build(self) -> A2aRequestContext {\n        A2aRequestContext {\n            task_id: self.task_id,\n            session_id: self.session_id,\n            metadata: self.metadata,\n            http_headers: self.http_headers,\n        }\n    }\n}',
      },
    ],
    examplesTitle: '详解',
    examples: [
      {
        exId: 'exec-ctx-inputs',
        text: '**每请求上下文：from_executor_context 详解**（a2a_request_context.rs:53-70，见上方方法表）\n'
          + 'task_id = ctx.task_id；session_id = message.contextId 优先、无 message 回退 ctx.context_id（cancel 路径）；metadata = message.metadata（无则空 map）；http_headers = service_params 展平（同名取首值——镜像 JNI 喂 JSONRPCContextKeys.HEADERS_KEY 的 Map<String, String> 形状）。',
        code: '// a2a_request_context.rs:53-70（镜像 Java buildRequestContext）\npub fn from_executor_context(ctx: &ExecutorContext) -> Self {\n    let message = ctx.message.as_ref();\n    Self {\n        task_id: ctx.task_id.clone(),\n        // sessionId = message.contextId()，无 message 回退 SDK context_id（cancel 路径）\n        session_id: message.and_then(|m| m.context_id.clone())\n            .unwrap_or_else(|| ctx.context_id.clone()),\n        metadata: message.and_then(|m| m.metadata.clone())\n            .map(|m| m.into_iter().collect()).unwrap_or_default(),\n        // service_params 展平：同名头取首值（Java Map<String, String> 形状）\n        http_headers: ctx.service_params.iter()\n            .filter_map(|(name, values)| values.first().map(|v| (name.clone(), v.clone())))\n            .collect(),\n    }\n}',
      },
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
      + '1. register(task_id, abort)：登记任务中止句柄（RegisteredExecution 包装 AbortHandle）；\n'
      + '2. unregister：条件注销（Arc 同一性判定）；cancel：按 task_id 中止（镜像 Java Thread.interrupt()）。',
    detailLinks: { RegisteredExecution: { id: 'type-a2a-task-execution-registry', def: 'RegisteredExecution' }, AbortHandle: { id: 'type-a2a-task-execution-registry', def: 'AbortHandle' } },
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'register(task_id, abort)', params: '&str, AbortHandle', paramsLinks: { AbortHandle: { id: 'type-a2a-task-execution-registry', def: 'AbortHandle' } }, returns: 'Option<Arc<RegisteredExecution>>', returnsLinks: { RegisteredExecution: { id: 'type-a2a-task-execution-registry', def: 'RegisteredExecution' } }, desc: '登记执行句柄（:33）：空白 task_id 直接 None 不登记——镜像 Java guard；返回 Arc 是 unregister 的凭据', descLinks: { RegisteredExecution: { id: 'type-a2a-task-execution-registry', def: 'RegisteredExecution' } } },
      { name: 'unregister(task_id, execution)', params: '&str, &Arc<RegisteredExecution>', paramsLinks: { RegisteredExecution: { id: 'type-a2a-task-execution-registry', def: 'RegisteredExecution' } }, returns: 'bool', desc: '条件注销（:49）：仅登记该槽的 Arc（ptr_eq 同一性）可移除——stale worker 不能挤掉同 task_id 的新执行' },
      { name: 'cancel(task_id)', params: '&str', returns: 'bool', desc: '中止任务执行（:69）：abort() 镜像 Java Thread.interrupt()；槽保留给 worker 自己 unregister（interrupt 不注销）' },
    ],
    defs: [
      {
        name: 'RegisteredExecution',
        path: 'a2a_task_execution_registry.rs:21',
        desc: '中止句柄包装：Arc 身份兼任"谁登记的槽"标记——条件注销按 Arc::ptr_eq 判定，镜像 Java 以 Thread.currentThread() 比较。',
        code: 'pub struct RegisteredExecution {\n    abort: AbortHandle,\n}',
      },
      {
        name: 'AbortHandle',
        path: 'tokio::task::AbortHandle（tokio 三方类型，非本仓）',
        desc: 'drive worker 的中止句柄：cancel 调 abort() 镜像 Java Thread.interrupt()；被 abort 的任务以 JoinError::is_cancelled 收场。',
        code: 'tokio::task::AbortHandle\n// cancel 侧：execution.abort.abort()\n// worker 侧：join 得 Err(JoinError)，is_cancelled() == true',
      },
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
    highlight: true,
    top: 5,
    summary: 'ControllerOutputPayload → A2A 流事件的映射函数族（chunk / 事件解析 / llm delta / artifact）。',
    detail: 'A2A 流事件映射函数族（纯映射模块——宿主绑定负责驱动循环、registry 与 deferred-settle 等待）：\n'
      + '1. map_controller_chunk / map_react_schema：controller 与 react 两条主映射入口（settle 规则见方法表）；\n'
      + '2. parse_agent_stream_event / map_agent_stream_event_payload：session-mpsc 兜底的 AgentStreamEvent 通道；\n'
      + '3. artifact_update / task_state / status_update：三类 StreamResponse 构造；\n'
      + '4. llm_delta_text / ui_stream_metadata_from_*：增量文本与 UI 元数据提取。',
    detailLinks: { StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' }, AgentStreamEvent: 'type-agent-stream-event' },
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'map_controller_chunk(chunk, task_id, context_id)', nameLinks: { 'map_controller_chunk(chunk, task_id, context_id)': { id: 'fn-a2a-stream-mapper', ex: 'mcc-example' } }, params: '&ControllerOutputChunk, &str, &str', paramsLinks: { ControllerOutputChunk: 'type-controller-output-chunk' }, returns: 'Vec<StreamResponse>', returnsLinks: { StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' } }, desc: 'controller 块 → 0..n 流事件（:40）：input_required 预检（含 force-finish 的 task_completion 携带 result_type=input_required）→ Artifact + Task(InputRequired)；task_interaction → 同上；task_completion → Artifact + Task(Completed)，但 background_delegation_handoff 直接返回空（留 deferred U*d 结算，不中途 Complete）；task_failed → Task(Failed)；llm_output / llm_reasoning → 非终态 token delta；processing / all_tasks_processed → 非终态 Artifact；agent_stream_event → map_agent_stream_event_payload——方法名可点跳下方示例', descLinks: { Artifact: { id: 'type-a2a-lf-sdk', def: 'Artifact' }, Task: { id: 'type-a2a-lf-sdk', def: 'Task' }, InputRequired: { id: 'type-a2a-lf-sdk', def: 'TaskState' }, Completed: { id: 'type-a2a-lf-sdk', def: 'TaskState' }, Failed: { id: 'type-a2a-lf-sdk', def: 'TaskState' } } },
      { name: 'llm_delta_text(payload)', nameLinks: { 'llm_delta_text(payload)': { id: 'fn-a2a-stream-mapper', ex: 'ldt-example' } }, params: '&ControllerOutputPayload', paramsLinks: { ControllerOutputPayload: 'type-controller-output-payload' }, returns: 'Option<String>', desc: 'llm_output / llm_reasoning 包装载荷的 content 增量文本（非空，:209）——方法名可点跳下方示例' },
      { name: 'map_react_schema(schema, task_id, context_id)', nameLinks: { 'map_react_schema(schema, task_id, context_id)': { id: 'fn-a2a-stream-mapper', ex: 'mrs-example' } }, params: '&OutputSchema, &str, &str', paramsLinks: { OutputSchema: 'type-output-schema' }, returns: 'Vec<StreamResponse>', returnsLinks: { StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' } }, desc: 'react OutputSchema → 0..n 流事件（:261）：input_required / tool_call_gated 预检（llm_output / llm_reasoning 豁免）→ Artifact + Task(InputRequired)；llm_output / llm_reasoning → 非终态 delta（即使 result_type=answer 也不 Complete——防截断）；answer → Artifact + Task(Completed)；error → Task(Failed)；无 type_ 时按 result_type：background_delegation_handoff 空 / delegation_progress 非终态 Artifact / answer Completed / error|interrupted Failed——方法名可点跳下方示例', descLinks: { Artifact: { id: 'type-a2a-lf-sdk', def: 'Artifact' }, Task: { id: 'type-a2a-lf-sdk', def: 'Task' }, InputRequired: { id: 'type-a2a-lf-sdk', def: 'TaskState' }, Completed: { id: 'type-a2a-lf-sdk', def: 'TaskState' }, Failed: { id: 'type-a2a-lf-sdk', def: 'TaskState' } } },
      { name: 'artifact_update(text, task_id, context_id, last_chunk)', nameLinks: { 'artifact_update(text, task_id, context_id, last_chunk)': { id: 'fn-a2a-stream-mapper', ex: 'au-example' } }, params: '&str, &str, &str, bool', returns: 'StreamResponse', returnsLinks: { StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' } }, desc: 'ArtifactUpdate 事件构造（:384，无 metadata 便捷版）：artifact_id 固定 "agent-response"——方法名可点跳下方示例', descLinks: { ArtifactUpdate: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' } } },
      { name: 'artifact_update_with_meta(text, task_id, context_id, last_chunk, metadata)', nameLinks: { 'artifact_update_with_meta(text, task_id, context_id, last_chunk, metadata)': { id: 'fn-a2a-stream-mapper', ex: 'auwm-example' } }, params: '&str, &str, &str, bool, Option<HashMap<String, Value>>', returns: 'StreamResponse', returnsLinks: { StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' } }, desc: 'ArtifactUpdate 事件构造（:393）：append=Some(true)、last_chunk 透传；metadata 同写 artifact.metadata 与事件 metadata——方法名可点跳下方示例', descLinks: { ArtifactUpdate: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' } } },
      { name: 'task_state(state, task_id, context_id)', nameLinks: { 'task_state(state, task_id, context_id)': { id: 'fn-a2a-stream-mapper', ex: 'ts-example' } }, params: 'TaskState, &str, &str', paramsLinks: { TaskState: { id: 'type-a2a-lf-sdk', def: 'TaskState' } }, returns: 'StreamResponse', returnsLinks: { StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' } }, desc: 'Task 事件构造（:437）：status.message 置 None——终态回复文本靠 attach_terminal_message 补（blocking send_message 原样回传终态 Task）——方法名可点跳下方示例', descLinks: { Task: { id: 'type-a2a-lf-sdk', def: 'Task' } } },
      { name: 'status_update(state, task_id, context_id)', nameLinks: { 'status_update(state, task_id, context_id)': { id: 'fn-a2a-stream-mapper', ex: 'su-example' } }, params: 'TaskState, &str, &str', paramsLinks: { TaskState: { id: 'type-a2a-lf-sdk', def: 'TaskState' } }, returns: 'StreamResponse', returnsLinks: { StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' } }, desc: 'StatusUpdate 事件构造（:452，TaskStatusUpdateEvent）——RustA2aExecutor.execute ④ 首事件 Working 即用此函数——方法名可点跳下方示例', descLinks: { RustA2aExecutor: 'type-rust-a2a-executor', StatusUpdate: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' } } },
    ],
    privateMethodsTitle: '私有辅助（4）',
    privateMethods: [
      { name: 'parse_agent_stream_event(payload)', params: '&ControllerOutputPayload', paramsLinks: { ControllerOutputPayload: 'type-controller-output-payload' }, returns: 'Option<AgentStreamEvent>', returnsLinks: { AgentStreamEvent: 'type-agent-stream-event' }, desc: 'payload 解析为 AgentStreamEvent（:135）：data 里找 DataFrame::Json，from_map 解析（wrapper 可能是事件 map 本身或 {type, reply_id, payload}）' },
      { name: 'map_agent_stream_event_payload(payload, task_id, context_id)', params: '&ControllerOutputPayload, &str, &str', paramsLinks: { ControllerOutputPayload: 'type-controller-output-payload' }, returns: 'Vec<StreamResponse>', returnsLinks: { StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' } }, desc: '文本型 AgentStreamEvent → 非终态 ArtifactUpdate（带 display_style / status UI 元数据，:148）：ToolResultTextDelta / TextBlockDelta 取文本、ToolCallStart 合成 "▶ 调用 {name}"（display_style 缺省补 status）；AgentStreamEvent{ 前缀内部 dump 跳过——仅 map_controller_chunk 的 agent_stream_event 分支调用', descLinks: { ArtifactUpdate: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' }, AgentStreamEvent: 'type-agent-stream-event' } },
      { name: 'ui_stream_metadata_from_payload(payload)', params: '&ControllerOutputPayload', paramsLinks: { ControllerOutputPayload: 'type-controller-output-payload' }, returns: 'Option<HashMap<String, Value>>', desc: 'llm_output Json 载荷里拷 display_style / status（:224）——镜像 Java RunnerA2aAgentHandler.copyUiStreamMetadata；仅 map_controller_chunk 的 llm_output 分支调用' },
      { name: 'ui_stream_metadata_from_value(payload)', params: '&Value', returns: 'Option<HashMap<String, Value>>', desc: 'Value 版 display_style / status 拷贝（:417）——仅 map_react_schema 的 llm_output 分支调用' },
    ],
    examplesTitle: '示例',
    examples: [
      {
        exId: 'mcc-example',
        text: '**map_controller_chunk 示例**（demo POI 选点 force-finish：task_completion 携带 result_type=input_required）——input_required 预检先于 type_ 分发，映射为 Artifact + Task(InputRequired)，提示文本经 attach_terminal_message 补进 status.message（Java 客户端 merger 读它设 result_type）。',
        links: { map_controller_chunk: { id: 'fn-a2a-stream-mapper', method: 'map_controller_chunk' }, Artifact: { id: 'type-a2a-lf-sdk', def: 'Artifact' }, Task: { id: 'type-a2a-lf-sdk', def: 'Task' }, InputRequired: { id: 'type-a2a-lf-sdk', def: 'TaskState' } },
        code: '// 入参（task_id="t1", context_id="c1"）\nchunk = ControllerOutputPayload {\n    type_: "task_completion",\n    data: [DataFrame::json({\n        "result_type": "input_required",\n        "output": "找到多个陆家嘴，你要去第几个呢？"\n    })]\n}\n\n// 出参（2 个 StreamResponse）\n① ArtifactUpdate {\n    task_id: "t1", context_id: "c1",\n    artifact: { artifact_id: "agent-response",\n        metadata: {"status": 6},   // A2A_ARTIFACT_STATUS_INPUT_REQUIRED\n        parts: [{"text": "找到多个陆家嘴，你要去第几个呢？"}] },\n    append: true, last_chunk: false }\n② Task { id: "t1", context_id: "c1",\n    status: { state: InputRequired,\n        message: <ROLE_AGENT，parts 携带同一提示文本> } }   // attach_terminal_message 补',
      },
      {
        exId: 'ldt-example',
        text: '**llm_delta_text 示例**：DataFrame::Json 里取 content 增量；空串 / 无 Json → None（map_controller_chunk 据此丢弃空 delta，不发事件）。',
        links: { llm_delta_text: { id: 'fn-a2a-stream-mapper', method: 'llm_delta_text' } },
        code: '// 入参\npayload = ControllerOutputPayload {\n    type_: "llm_output",\n    data: [DataFrame::json({"content": "为你找到"})]\n}\n\n// 出参\nSome("为你找到")\n\n// —— content 为空串 → None（上游丢弃，不发事件）\npayload2 = ... DataFrame::json({"content": ""})  → None',
      },
      {
        exId: 'mrs-example',
        text: '**map_react_schema 示例**（OutputSchema 终态 answer）：Artifact + Task(Completed)；对照防截断关键点——llm_output 即使携带 result_type=answer 也只出非终态 Artifact，不 Complete。',
        links: { map_react_schema: { id: 'fn-a2a-stream-mapper', method: 'map_react_schema' }, OutputSchema: 'type-output-schema', Artifact: { id: 'type-a2a-lf-sdk', def: 'Artifact' }, Task: { id: 'type-a2a-lf-sdk', def: 'Task' }, Completed: { id: 'type-a2a-lf-sdk', def: 'TaskState' } },
        code: '// 入参（task_id="t1", context_id="c1"）\nschema = OutputSchema::new("answer", 0,\n    {"output": "这就为您导航去陆家嘴", "result_type": "answer"})\n\n// 出参（2 个 StreamResponse）\n① ArtifactUpdate { artifact: { artifact_id: "agent-response",\n    parts: [{"text": "这就为您导航去陆家嘴"}] }, last_chunk: true }\n② Task { status: { state: Completed } }\n\n// —— 对照：llm_output 携带 result_type=answer 只出 1 个非终态 Artifact\nschema2 = OutputSchema::new("llm_output", 0,\n    {"content": "partial", "result_type": "answer"})\n→ [ ArtifactUpdate { last_chunk: false } ]   // 绝不 Complete（防截断）',
      },
      {
        exId: 'au-example',
        text: '**artifact_update 示例**：无 metadata 便捷版——artifact_id 固定 "agent-response"，artifact.metadata 与事件 metadata 均 None。',
        links: { artifact_update: { id: 'fn-a2a-stream-mapper', method: 'artifact_update' } },
        code: '// 入参\nartifact_update("为您找到多家咖啡店", "t1", "c1", true)\n\n// 出参\nStreamResponse::ArtifactUpdate {\n    task_id: "t1", context_id: "c1",\n    artifact: { artifact_id: "agent-response", name: null, description: null,\n        parts: [{"text": "为您找到多家咖啡店"}], metadata: null },\n    append: true, last_chunk: true, metadata: null }',
      },
      {
        exId: 'auwm-example',
        text: '**artifact_update_with_meta 示例**：metadata 同写 artifact.metadata 与事件 metadata（SA 工具栏的 display_style 走这条）。',
        links: { artifact_update_with_meta: { id: 'fn-a2a-stream-mapper', method: 'artifact_update_with_meta' } },
        code: '// 入参\nartifact_update_with_meta("陆家嘴地铁站", "t1", "c1", false,\n    Some({"display_style": "result"}))\n\n// 出参\nStreamResponse::ArtifactUpdate {\n    task_id: "t1", context_id: "c1",\n    artifact: { artifact_id: "agent-response",\n        parts: [{"text": "陆家嘴地铁站"}],\n        metadata: {"display_style": "result"} },   // ① artifact 内\n    append: true, last_chunk: false,\n    metadata: {"display_style": "result"} }        // ② 事件级，同写',
      },
      {
        exId: 'ts-example',
        text: '**task_state 示例**：终态 Task 事件——status.message 置 None（回复文本靠 attach_terminal_message 补；blocking send_message 原样回传该 Task）。',
        links: { task_state: { id: 'fn-a2a-stream-mapper', method: 'task_state' }, TaskState: { id: 'type-a2a-lf-sdk', def: 'TaskState' } },
        code: '// 入参\ntask_state(TaskState::Completed, "t1", "c1")\n\n// 出参\nStreamResponse::Task {\n    id: "t1", context_id: "c1",\n    status: { state: Completed, message: None, timestamp: None },\n    artifacts: None, history: None, metadata: None }',
      },
      {
        exId: 'su-example',
        text: '**status_update 示例**：StatusUpdate 事件——RustA2aExecutor.execute ④ 首事件 Working 即此产物，SA first_event 拿到 eventKind=status_update。',
        links: { status_update: { id: 'fn-a2a-stream-mapper', method: 'status_update' }, TaskState: { id: 'type-a2a-lf-sdk', def: 'TaskState' }, RustA2aExecutor: 'type-rust-a2a-executor' },
        code: '// 入参\nstatus_update(TaskState::Working, "t1", "c1")\n\n// 出参\nStreamResponse::StatusUpdate {\n    task_id: "t1", context_id: "c1",\n    status: { state: Working, message: None, timestamp: None },\n    metadata: None }',
      },
    ],
  },
{
    id: 'type-controller-output-payload',
    module: '外部数据结构',
    name: 'ControllerOutputPayload（控制器输出载荷）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/schema/controller_output.rs:7',
    highlight: true,
    top: 5,
    summary: '控制器输出载荷（A2A 流事件映射的输入，jiuwen-va 流处理使用）。',
    detail: '控制器输出载荷（A2A 流事件映射族的输入）：\n'
      + '控制器产出的统一输出载荷（文本 / 工具调用 / 元数据等），map_controller_chunk / parse_agent_stream_event 消费。\n\n'
      + 'wire 键注意：type_ 字段 serde rename 为 "type"（java ControllerOutputPayload.type）——前端 SSE 路径只认 type 键，误发 type_ 会退化成 opaque Map（"System Agent 未生成可展示内容"教训，见 controller_output.rs:249 测试）。',
    detailLinks: { map_controller_chunk: { id: 'fn-a2a-stream-mapper', method: 'map_controller_chunk' }, parse_agent_stream_event: { id: 'fn-a2a-stream-mapper', method: 'parse_agent_stream_event' } },
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'type_', type: 'String', desc: '类型标识（wire 键 "type"）：task_completion / task_interaction / task_failed / processing / all_tasks_processed / llm_output / llm_reasoning' },
      { name: 'data', type: 'Vec<DataFrame>', typeLinks: { DataFrame: 'type-data-frame' }, desc: '载荷数据帧（文本 / JSON 帧）' },
      { name: 'metadata', type: 'Option<Value>', desc: '元数据（None 时 skip_serializing 不发）' },
      { name: 'TASK_PROCESSING / ALL_TASKS_PROCESSED', type: '&\'static str 常量', desc: '"processing" / "all_tasks_processed"（镜像 java TASK_PROCESSING / ALL_TASKS_PROCESSED）' },
    ],
    methods: [
      { name: 'all_tasks_processed(message)', params: '&str', returns: 'Self', desc: 'all_tasks_processed 型载荷（:26，DataFrame::text 包装）——镜像 java allTasksProcessed(String)', descLinks: { DataFrame: 'type-data-frame' } },
      { name: 'task_completion(data)', params: 'Vec<DataFrame>', paramsLinks: { DataFrame: 'type-data-frame' }, returns: 'Self', desc: 'task_completion 型载荷（:34）' },
      { name: 'task_interaction(data)', params: 'Vec<DataFrame>', paramsLinks: { DataFrame: 'type-data-frame' }, returns: 'Self', desc: 'task_interaction 型载荷（:42）' },
      { name: 'task_failed(error)', params: '&str', returns: 'Self', desc: 'task_failed 型载荷（:50，error 文本帧）' },
      { name: 'processing(data)', params: 'Vec<DataFrame>', paramsLinks: { DataFrame: 'type-data-frame' }, returns: 'Self', desc: 'processing 型载荷（:58）' },
      { name: 'is_completion_signal()', params: '无', returns: 'bool', desc: 'type_ == all_tasks_processed（:66）' },
    ],
  },

  {
    id: 'type-controller-output-chunk',
    module: '外部数据结构',
    name: 'ControllerOutputChunk（控制器输出 chunk）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/schema/controller_output.rs:73',
    highlight: true,
    top: 6,
    summary: '控制器输出 chunk：index + type（controller_output）+ ControllerOutputPayload + last_chunk，经 OutputSchema 流给会话。',
    detail: '控制器输出 chunk（controller_output 流的单块）：\n'
      + '1. index：块序号；type_：线上 key 为 type（恒 controller_output）；controller_payload：强类型载荷（gold 字段名 controllerPayload）；last_chunk：末块标记。\n'
      + '2. 经 to_output_schema 转 OutputSchema 写入会话流（from_output_schema 逆向解析）；drain_stream_for_answer（McpAsyncTaskContext LLM 续轮）消费。',
    detailLinks: { ControllerOutputPayload: 'type-controller-output-payload', OutputSchema: 'type-output-schema', McpAsyncTaskContext: 'type-mcp-async-task-context', drain_stream_for_answer: { id: 'type-mcp-async-task-context', method: 'drain_stream_for_answer(stream)' } },
    request: [],
    response: [],
    fields: [
      { name: 'index', type: 'u32', desc: '块序号' },
      { name: 'type_', type: 'String', desc: '线上 key "type"（恒 controller_output）' },
      { name: 'controller_payload', type: 'ControllerOutputPayload', link: 'type-controller-output-payload', desc: '强类型载荷' },
      { name: 'last_chunk', type: 'bool', desc: '末块标记（默认 false）' },
      { name: 'CONTROLLER_OUTPUT_TYPE', type: '&\'static str 常量', desc: '"controller_output"（镜像 java CONTROLLER_OUTPUT_TYPE）' },
    ],
    methods: [
      { name: 'new(index, payload)', params: 'u32, ControllerOutputPayload', paramsLinks: { ControllerOutputPayload: 'type-controller-output-payload' }, returns: 'Self', desc: '构造（:91，type_ 填 CONTROLLER_OUTPUT_TYPE，last_chunk 默认 false）' },
      { name: 'with_last_chunk()', params: '无', returns: 'Self', desc: '标记末块（:100，builder 式，消耗 self）' },
      { name: 'to_output_schema()', nameLinks: { 'to_output_schema()': { id: 'type-controller-output-chunk', ex: 'cc-tos-example' } }, params: '无', returns: 'OutputSchema', returnsLinks: { OutputSchema: 'type-output-schema' }, desc: '转 OutputSchema 写入会话流（:106，OutputSchema::new(CONTROLLER_OUTPUT_TYPE, index, serde_json::to_value(self))）——方法名可点跳下方示例', descLinks: { OutputSchema: 'type-output-schema' } },
      { name: 'from_output_schema(schema)', nameLinks: { 'from_output_schema(schema)': { id: 'type-controller-output-chunk', ex: 'cc-fos-example' } }, params: '&OutputSchema', paramsLinks: { OutputSchema: 'type-output-schema' }, returns: 'Option<Self>', desc: '逆向解析（:115）：schema.type_ 非 controller_output → None；否则 serde_json::from_value 把 payload 反序列化回 ControllerOutputChunk 对象（泛型 T 由返回类型推断，不是返回裸 JSON；失败 .ok() → None）——to_output_schema 的 round-trip 逆操作——方法名可点跳下方示例' },
    ],
    examplesTitle: '示例',
    examples: [
      {
        exId: 'cc-tos-example',
        text: '**to_output_schema 示例**：chunk 序列化进 OutputSchema.payload（schema.type 与 payload 内层 type 同值 controller_output）——写入会话流的标准包装。',
        links: { to_output_schema: { id: 'type-controller-output-chunk', method: 'to_output_schema' }, OutputSchema: 'type-output-schema' },
        code: '// 入参\nchunk = ControllerOutputChunk::new(0,\n    ControllerOutputPayload::task_completion(vec![DataFrame::text("result")]))\n\n// 即\nControllerOutputChunk {\n    type_: "controller_output",   // new 填充 CONTROLLER_OUTPUT_TYPE\n    index: 0,\n    controller_payload: ControllerOutputPayload {\n        type_: "task_completion",\n        data: [DataFrame::Text { text: "result" }],\n        metadata: None\n    },\n    last_chunk: false             // new 默认 false\n}\n\n// 出参（OutputSchema 序列化形状）\n{\n  "type": "controller_output",    // CONTROLLER_OUTPUT_TYPE\n  "index": 0,\n  "payload": {                    // serde_json::to_value(self)\n    "type": "controller_output",\n    "index": 0,\n    "controller_payload": {\n      "type": "task_completion",\n      "data": [{"type": "text", "text": "result"}]\n    },\n    "last_chunk": false\n  }\n}',
      },
      {
        exId: 'cc-fos-example',
        text: '**from_output_schema 示例**：round-trip 逆向——同源 OutputSchema 反序列化回与原 chunk 完全相等的对象；type_ 不匹配 → None。',
        links: { from_output_schema: { id: 'type-controller-output-chunk', method: 'from_output_schema' }, OutputSchema: 'type-output-schema' },
        code: '// 入参 = 上一个示例产出的 OutputSchema\n\n// 出参\nSome(ControllerOutputChunk)   // 与原 chunk 完全相等（assert_eq!(chunk, back) round-trip 测试背书）\n\n// —— type_ 不是 controller_output → None（不尝试反序列化）\nOutputSchema::answer("test")  → None',
      },
    ],
  },

  {
    id: 'type-agent-stream-event',
    module: '外部数据结构',
    name: 'AgentStreamEvent（agent 流事件）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/stream/agent_stream_event.rs:19',
    highlight: true,
    top: 7,
    summary: 'agent 流事件（前端流入口的配对事件，llm_output 兜底）。',
    detail: 'agent 流事件（镜像 Java AgentStreamEvent，不可变值对象，实现 StreamSchema）：\n'
      + '1. duplex 流的前端结构化事件形态（llm_output 兜底之外）：13 种生命周期 / 文本 / 工具事件；\n'
      + '2. rust 折叠：本仓 StreamWriter 只写 OutputSchema 帧（不像 Java 泛型 StreamWriter<T>），事件经 to_output_schema 折进会话流（type_ = "agent_stream_event"）；\n'
      + '3. wire 形状 {type, reply_id?, payload}（type 为 SCREAMING_SNAKE_CASE，如 AGENT_START）；A2A 路径无 streamCb，map_agent_stream_event_payload 在 session-mpsc 兜底解析本事件。',
    detailLinks: { OutputSchema: 'type-output-schema', StreamWriter: 'type-stream-writer', StreamSchema: { id: 'type-output-schema', def: 'StreamSchema' }, map_agent_stream_event_payload: { id: 'fn-a2a-stream-mapper', method: 'map_agent_stream_event_payload' } },
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'event_type', type: 'AgentStreamEventType（私有）', typeLinks: { AgentStreamEventType: 'type-agent-stream-event-type' }, desc: '13 变体：AgentStart / AgentEnd / AgentResult / ModelCallStart / ModelCallEnd / TextBlockStart / TextBlockDelta / TextBlockEnd / ToolCallStart / ToolCallEnd / ToolResultStart / ToolResultTextDelta / ToolResultEnd' },
      { name: 'reply_id', type: 'Option<String>（私有）', desc: '回复流标识（reply_id() 读）' },
      { name: 'payload', type: 'Map<String, Value>（私有）', desc: '事件载荷（text / tool_call_id / tool_name / block_id / display_style / status / seq / apply…，payload() 读）' },
      { name: 'APPLY_DELTA / APPLY_SNAPSHOT / PAYLOAD_SEQ / PAYLOAD_APPLY', type: '&\'static str 常量', desc: '"delta" / "snapshot" / "seq" / "apply"（镜像 Java 同名常量）' },
    ],
    methods: [
      { name: 'new(event_type, reply_id, payload)', params: 'AgentStreamEventType, Option<String>, Map<String, Value>', paramsLinks: { AgentStreamEventType: 'type-agent-stream-event-type' }, returns: 'Self', desc: '构造（:39，字段私有不可变）' },
      { name: 'event_type() / reply_id() / payload()', params: '无', returns: 'AgentStreamEventType / Option<&str> / &Map<String, Value>', returnsLinks: { AgentStreamEventType: 'type-agent-stream-event-type' }, desc: '访问器（:63 / :67 / :71）' },
      { name: 'text()', params: '无', returns: 'Option<String>', desc: 'payload "text" 取值（:78）——镜像 Java getText：null → None、空串 → Some("")、非串 stringify' },
      { name: 'from_map(data)', params: '&Map<String, Value>', returns: 'Result<Self, BaseError>', desc: '反序列化（:295）——镜像 Java fromMap：type 必填、未知 type 报错；reply_id 非串 stringify（空串保留）' },
      { name: 'to_map()', params: '无', returns: 'Map<String, Value>', desc: '序列化 {type, reply_id?, payload}（:319）——镜像 Java toMap' },
      { name: 'agent_start(reply_id) / agent_end(reply_id)', params: '&str', returns: 'Self', desc: '生命周期事件（:86 / :94，空 payload）' },
      { name: 'agent_result(reply_id, result)', params: '&str, Map<String, Value>', returns: 'Self', desc: '结果事件（:102）：payload {result, apply: "snapshot"}（Java payload.put(PAYLOAD_APPLY, APPLY_SNAPSHOT)）' },
      { name: 'model_call_start(reply_id) / model_call_end(reply_id, usage)', params: '&str / &str, Map<String, Value>', returns: 'Self', desc: '模型调用事件（:114 / :122，usage 非空才写）' },
      { name: 'text_block_start(reply_id, block_id) / text_block_end(reply_id, block_id)', params: '&str, Option<&str>', returns: 'Self', desc: '文本块边界（:134 / :175，block_id 缺省 "text"）' },
      { name: 'text_block_delta(reply_id, block_id, text)', params: '&str, Option<&str>, &str', returns: 'Self', desc: '文本增量 3 参便捷版（:147）→ 委托 _with_seq（seq=None, apply="delta"）' },
      { name: 'text_block_delta_with_seq(reply_id, block_id, text, seq, apply)', params: '&str, Option<&str>, &str, Option<i64>, Option<&str>', returns: 'Self', desc: '全参文本增量（:154）：seq 非 None 写、apply 非空白写（镜像 Java putStreamIdentity）' },
      { name: 'tool_call_start / tool_call_end / tool_result_start(reply_id, tool_call_id, tool_name)', params: '&str, &str, &str', returns: 'Self', desc: '工具生命周期（:188 / :199 / :210，payload {tool_call_id, tool_name}）' },
      { name: 'tool_result_text_delta(reply_id, tool_call_id, tool_name, text, display_style, status)', params: '&str, &str, &str, &str, Option<&str>, Option<i64>', returns: 'Self', desc: '工具结果文本增量 6 参便捷版（:223）→ 委托 _with_seq（seq=None, apply="delta"）' },
      { name: 'tool_result_text_delta_with_seq(reply_id, tool_call_id, tool_name, text, display_style, status, seq, apply)', params: '&str, &str, &str, &str, Option<&str>, Option<i64>, Option<i64>, Option<&str>', returns: 'Self', desc: '全参工具结果文本增量（:247）：display_style 空白跳过、status 条件写、流标识键' },
      { name: 'tool_result_end(reply_id, tool_call_id, tool_name, state)', params: '&str, &str, &str, &str', returns: 'Self', desc: '工具结果结束（:275）：state null → "success"、空串保留（Java state != null ? state : "success"）' },
      { name: 'to_output_schema()', params: '无', returns: 'OutputSchema', returnsLinks: { OutputSchema: 'type-output-schema' }, desc: '折进会话流帧（:335）：OutputSchema::new("agent_stream_event", 0, to_map())——rust 统一帧（Java 直接经泛型 StreamWriter<T> 写事件）', descLinks: { OutputSchema: 'type-output-schema' } },
    ],
    privateMethodsTitle: '私有辅助（1）',
    privateMethods: [
      { name: 'put_stream_identity(payload, seq, apply)', params: '&mut Map<String, Value>, Option<i64>, Option<&str>', returns: '()', desc: '流标识键写入（:54）——镜像 Java putStreamIdentity：seq 仅非 None 写、apply 仅非空白写' },
    ],
  },

  {
    id: 'type-agent-stream-event-type',
    module: '内部数据结构',
    name: 'AgentStreamEventType（agent 流事件类型）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/stream/agent_stream_event_type.rs:8',
    highlight: true,
    top: 2,
    summary: 'agent 流事件类型枚举：13 变体（serde SCREAMING_SNAKE_CASE）。',
    detail: 'agent 流事件类型枚举（镜像 Java AgentStreamEventType，对齐 AgentScope AgentEvent 模型）：\n'
      + '1. 13 变体覆盖生命周期 / 文本 / 工具三族；serde rename_all = SCREAMING_SNAKE_CASE（wire 名如 AGENT_START / TOOL_RESULT_TEXT_DELTA）；\n'
      + '2. from_name 精确匹配（无 trim / 大小写折叠）——镜像 Java valueOf（非精确输入抛异常）；\n'
      + '3. AgentStreamEvent.event_type 字段与 from_map 解析的消费方。',
    detailLinks: { AgentStreamEvent: 'type-agent-stream-event' },
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'AgentStart / AgentEnd / AgentResult', type: '枚举变体', desc: 'wire 名 AGENT_START / AGENT_END / AGENT_RESULT——agent 生命周期' },
      { name: 'ModelCallStart / ModelCallEnd', type: '枚举变体', desc: 'wire 名 MODEL_CALL_START / MODEL_CALL_END——模型调用' },
      { name: 'TextBlockStart / TextBlockDelta / TextBlockEnd', type: '枚举变体', desc: 'wire 名 TEXT_BLOCK_START / TEXT_BLOCK_DELTA / TEXT_BLOCK_END——文本块' },
      { name: 'ToolCallStart / ToolCallEnd', type: '枚举变体', desc: 'wire 名 TOOL_CALL_START / TOOL_CALL_END——工具调用' },
      { name: 'ToolResultStart / ToolResultTextDelta / ToolResultEnd', type: '枚举变体', desc: 'wire 名 TOOL_RESULT_START / TOOL_RESULT_TEXT_DELTA / TOOL_RESULT_END——工具结果' },
    ],
    methods: [
      { name: 'from_name(s)', params: '&str', returns: 'Option<Self>', desc: 'wire 名 → 变体（:29）：精确匹配，未知返回 None——镜像 Java valueOf（非精确输入抛异常）' },
      { name: 'name()', params: '无', returns: '&\'static str', desc: '变体 → wire 名（:49，Java name()）' },
    ],
  },

  {
    id: 'fn-a2a-message-convert',
    module: '内部类',
    name: 'A2A 消息转换工具（server_message_convert_util）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/extension/a2a/server/server_message_convert_util.rs:18',
    highlight: true,
    top: 4,
    summary: 'A2A 消息 → wire map / 输入 / 文本提取的转换函数族。',
    detail: 'A2A server 侧消息转换函数族（镜像 Java com.openjiuwen.extensions.a2a.server.ServerMessageConvertUtil，:18-120）：\n'
      + '1. message_to_wire_map：消息转 wire map（message_id / context_id / task_id / metadata / parts），全空返回 None；\n'
      + '2. message_to_inputs：消息 + task_id / context_id 转 inputs——rust 扩展：SA 未回传 id 时用 executor 侧 id 兜底（Java gold 无此兜底）；from_a2a_message 失败回退 parts 首个文本 {query}；\n'
      + '3. first_non_blank_text：首个 trim 后非空文本；\n'
      + '4. is_internal_agent_stream_event_text：内部流事件文本判定（AgentStreamEvent{ 前缀 debug dump 不得露出）。\n\n'
      + '消费点：RustA2aExecutor.execute（message_to_inputs / message_to_wire_map）与 stream_settle（first_non_blank_text / is_internal_agent_stream_event_text）。',
    detailLinks: { RustA2aExecutor: 'type-rust-a2a-executor', from_a2a_message: { id: 'fn-a2a-transformer', method: 'from_a2a_message' } },
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'message_to_wire_map(message)', params: '&Message', returns: 'Option<Map<String, Value>>', desc: 'wire 形状（message_id / context_id / task_id / metadata / parts），无任何字段返回 None——[A2A-MSG] 组装报文追踪用（:18）' },
      { name: 'message_to_inputs(message, task_id, context_id)', nameLinks: { 'message_to_inputs(message, task_id, context_id)': { id: 'fn-a2a-message-convert', ex: 'exec-message-inputs' } }, params: '&Message, &str, &str', returns: 'Value', desc: 'wire map（task / context id 兜底）→ from_a2a_message 转 inputs；失败回退 parts 首个文本 {query}（:31）——方法名可点跳下方详解' },
      { name: 'first_non_blank_text(values)', params: '&[Option<&str>]', returns: 'Option<&str>', desc: '首个 trim 后非空文本——output / response 回退取值用（:56）' },
      { name: 'is_internal_agent_stream_event_text(text)', params: '&str', returns: 'bool', desc: '是否 AgentStreamEvent{ 前缀的 java 调试 dump——不得以用户可见文本露出（:67）' },
    ],
    privateMethods: [
      { name: 'wire_map_with_fallback(message, task_id, context_id)', params: '&Message, Option<&str>, Option<&str>', returns: 'Option<Map<String, Value>>', desc: '【私有】wire map 共用构造（:74）：message 自带 id 优先、缺省用传入 id 兜底；metadata 转 Object；parts 只取文本段；全空 None' },
    ],
    examplesTitle: '详解',
    examples: [
      {
        exId: 'exec-message-inputs',
        text: '**① message_to_inputs 详解**（:31-51，RustA2aExecutor 消费）\n'
          + 'wire_map_with_fallback 组 wire map（message_id / context_id / task_id / metadata / parts）→ from_a2a_message 转 inputs。\n'
          + 'from_a2a_message 返回 Result：Ok(inputs) 直接返回规整 inputs（{query, sessionId, conversation_id, task_id, metadata…}）；Err 分支防御性兜底——记 warn 后手工取 parts 首个文本段作 query、拼最小 inputs {query}（最坏 query 为空串，drive_agent 走空 InputEvent 不崩）。\n'
          + '注意：本函数里 &wire 恒为 Value::Object（wire_map_with_fallback 的 None 也包成空 Object），而 from_a2a_message 唯一 Err 是"非 map"——Err 分支生产路径实际打不到，纯防御（Java gold 无此兜底：messageToInputs 直接调 fromA2aMessage 无 try/catch）。\n'
          + 'rust 扩展：SA 未回传 context / task id 时用 executor 侧 id 兜底（Java gold 直接读 message.contextId）。',
        links: { RustA2aExecutor: 'type-rust-a2a-executor', drive_agent: { id: 'type-rust-a2a-executor', method: 'drive_agent' }, from_a2a_message: { id: 'fn-a2a-transformer', method: 'from_a2a_message' } },
        code: '// server_message_convert_util.rs:31-51\npub fn message_to_inputs(message: &Message, task_id: &str, context_id: &str) -> Value {\n    // SA 未回传 id 时用 executor 侧 id 兜底；None 也包成空 Object\n    let wire = match wire_map_with_fallback(message, Some(task_id), Some(context_id)) {\n        Some(w) => Value::Object(w),\n        None => Value::Object(Map::new()),\n    };\n    match from_a2a_message(&wire) {\n        // 转换成功：直接返回规整的 inputs 对象\n        // （{query, sessionId, conversation_id, task_id, metadata…}）\n        Ok(inputs) => inputs,\n        // 防御性兜底（&wire 恒为 Object，"非 map"错误实际打不到）：\n        // 不把错误抛给上层，手工提取 parts 首个文本段作 query，拼最小 inputs\n        Err(e) => {\n            log::warn!(\n                "A2aServerMessageConvertUtil: from_a2a_message failed ({}); falling back to parts text",\n                e.message()\n            );\n            // find_map：遍历 parts，第一个文本段转 String；一个都没有 → 空串 ""\n            let query = message\n                .parts\n                .iter()\n                .find_map(|p| p.as_text().map(|s| s.to_string()))\n                .unwrap_or_default();\n            json!({ "query": query })\n        }\n    }\n}',
      },
      {
        exId: 'exec-inputs-shape',
        text: '**② 产物形状：message_to_inputs 的产物（DA 侧 inputs 对象）**\n'
          + 'drive_agent 读 query 组 InputEvent；conversation_id 让多轮会话上下文跨轮存活（引擎按 session id 键控）；deviceId 等 metadata 键全量透传给 DA 会话 / CmsFactScope。\n'
          + '形状对照本文件测试断言（message_to_inputs_passes_ids_through / falls_back_to_ctx_ids / copies_metadata_device_id）。',
        links: { drive_agent: { id: 'type-rust-a2a-executor', method: 'drive_agent' } },
        code: '// DA 侧 inputs 对象示例（SA 回传 id 时）\n{\n  "query": "导航去陆家嘴",\n  "conversation_id": "ctx-1",\n  "sessionId": "ctx-1",\n  "task_id": "task-1",\n  "deviceId": "demo-device-001"\n}',
      },
    ],
    java: {
      name: 'ServerMessageConvertUtil',
      location: 'A2A server 执行链（message → inputs / wire map）',
      def: 'openjiuwen_extension/.../a2a/server/ServerMessageConvertUtil.java',
      note: 'messageToInputs / messageToWireMap / firstNonBlankText / isInternalAgentStreamEventText 四函数 1:1 镜像；rust 扩展两处 Java gold 无：task / context id 兜底 + from_a2a_message 失败时的 parts 文本兜底（Java messageToInputs 直接调用无 try/catch）。',
    },
  },

  {
    id: 'fn-a2a-transformer',
    module: '内部类',
    name: 'A2A 转换器（a2a_transformer）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/extension/a2a/common/a2a_transformer.rs:39',
    highlight: true,
    top: 3,
    summary: '宿主 dict ↔ A2A wire 协议的双向转换函数族（镜像 Java A2ATransformer）。',
    detail: '宿主 dict ↔ A2A wire 协议桥（镜像 Java com.openjiuwen.extensions.a2a.common.A2ATransformer，:39-560）：\n'
      + '1. 宿主层讲扁平 dict（{query, conversation_id, ...}），A2A wire 讲 Message{role, parts:[{text}], context_id} + SendMessageRequest——本模块双向转换；\n'
      + '2. _chunk 约定：nav / pc A2A server 的中间 token 块 artifact_id 以 _chunk 结尾（如 nav_chunk），终态 artifact 用 nav_result / pc_result / error；\n'
      + '3. 全量 20 函数 = 5 公开 + 15 私有：私有族含 resolve_outbound_context_id（出站 delegate 子会话优先）、collect_message_metadata / is_reserved_input_key（出站 metadata 收集）、normalize_* 三件套、build_agent_result 与 *_to_result 收口（均镜像 Java 同名方法，见下方"私有辅助（15）"）。',
    detailLinks: { SendMessageRequest: { id: 'type-a2a-lf-sdk', def: 'SendMessageRequest' }, Message: { id: 'type-a2a-lf-sdk', def: 'MessageRolePart' } },
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'build_send_message_request(inputs)', nameLinks: { 'build_send_message_request(inputs)': { id: 'fn-a2a-transformer', ex: 'bsr-example' } }, params: '&Value', returns: 'Result<SendMessageRequest, BaseError>', returnsLinks: { SendMessageRequest: { id: 'type-a2a-lf-sdk', def: 'SendMessageRequest' } }, desc: '宿主 inputs dict → 类型化 SendMessageRequest（:39）：text 取 query → message → subtask → question 首非空（全缺则空 parts，不报错——镜像 Java firstNonNull，保留 demo 的 subtask / question 别名）；context_id 经 resolve_outbound_context_id；metadata 经 collect_message_metadata 展平——方法名可点跳下方示例', descLinks: { SendMessageRequest: { id: 'type-a2a-lf-sdk', def: 'SendMessageRequest' } } },
      { name: 'collect_final_text(events)', nameLinks: { 'collect_final_text(events)': { id: 'fn-a2a-transformer', ex: 'cft-example' } }, params: '&[A2aEvent]', paramsLinks: { A2aEvent: 'type-a2a-event' }, returns: 'String', desc: '从事件批收集终态文本（:147，_chunk 约定消费点）：跳过 *_chunk 中间块、保留最后一个非 chunk artifact 文本；终态 Task（COMPLETED/FAILED/CANCELED）到达时重扫其 artifacts 抓伴随终态文本；独立 Message 取其文本——方法名可点跳下方示例', descLinks: { Message: { id: 'type-a2a-lf-sdk', def: 'MessageRolePart' } } },
      { name: 'build_send_message_request_map(inputs)', nameLinks: { 'build_send_message_request_map(inputs)': { id: 'fn-a2a-transformer', ex: 'bsrm-example' } }, params: '&Value', returns: 'Result<Value, BaseError>', desc: 'build_send_message_request + serde 序列化为 wire-map JSON（{"message": {...}}，LF SDK 序列化形状 = Java toA2aRequest 产物，:264）——方法名可点跳下方示例' },
      { name: 'from_a2a_message(message_map)', nameLinks: { 'from_a2a_message(message_map)': { id: 'fn-a2a-transformer', ex: 'fam-example' } }, params: '&Value', returns: 'Result<Value, BaseError>', desc: '入站 A2A 消息 wire map → openjiuwen inputs：query 三级回退（parts 文本 → metadata.query/question → 顶层 query/question）、context_id 双写 sessionId + conversation_id、task_id、metadata 全量拷贝；非 map 报 ParamError（:280）——方法名可点跳下方示例' },
      { name: 'from_a2a_response(response)', nameLinks: { 'from_a2a_response(response)': { id: 'fn-a2a-transformer', ex: 'far-example' } }, params: '&Value', returns: 'Value', desc: '原始 A2A 响应 → openjiuwen 结果（:519）：Object 走 from_a2a_response_obj；非空数组取 list[0]（streamResponse，fallbackPayload 语义）；其余 unknown——方法名可点跳下方示例' },
    ],
    privateMethodsTitle: '私有辅助（15）',
    privateMethods: [
      { name: 'resolve_outbound_context_id(obj)', params: '&Map<String, Value>', returns: 'Option<String>', desc: '出站 context id 选择（:97）：delegate 子会话（<parent>:delegate:<agent>）优先；双 delegate 时 sessionId（运行时子会话）胜' },
      { name: 'contains_delegate_infix(value)', params: 'Option<&str>', returns: 'bool', desc: '是否含 DELEGATE_SESSION_INFIX（:110）' },
      { name: 'scalar_to_string(value)', params: 'Option<&Value>', returns: 'Option<String>', desc: 'String.valueOf 镜像（:118）：String 原样（含空白）、null → None、其他标量 stringify' },
      { name: 'non_blank_value(value)', params: 'Option<&Value>', returns: 'Option<String>', desc: '标量转 String 且空白视为缺省（:128）' },
      { name: 'first_text_part(obj)', params: '&Value', returns: 'Option<String>', desc: 'message / artifact 对象里第一个 text part 的文本（:208，v1 spec {"kind":"text","text":...} / legacy {"text":...} 同读）' },
      { name: 'is_reserved_input_key(key)', params: '&str', returns: 'bool', desc: '保留输入键判定（:229）：query / question / sessionId / conversation_id / task_id / metadata 不拷入 A2A metadata——镜像 Java isReservedInputKey' },
      { name: 'collect_message_metadata(inputs)', params: '&Value', returns: 'Value', desc: '出站 message.metadata 收集（:240）：显式 inputs.metadata 先并（null 跳过）、其余非保留非 null 键随行——镜像 Java collectMessageMetadata' },
      { name: 'normalize_artifact(artifact)', params: '&Value', returns: 'Value', desc: '单 artifact 归一化为 {artifactId, name, description, parts, metadata}（:345）——镜像 Java normalizeArtifact' },
      { name: 'normalize_parts(raw_parts)', params: '&Value', returns: 'Value', desc: 'parts 归一化（:371）：数组里只留 object 元素——镜像 Java normalizeParts' },
      { name: 'normalize_artifacts(raw_artifacts)', params: '&Value', returns: 'Value', desc: 'artifact 列表逐项 normalize_artifact（:386）——镜像 Java normalizeArtifacts' },
      { name: 'build_agent_result(task_id, session_id, status, artifacts, metadata)', params: 'Option<String>, Option<String>, &str, Value, Value', returns: 'Value', desc: '组 openjiuwen 结果 map {task_id, sessionId, status, artifacts, metadata}（:401，artifacts/metadata 非对应类型时兜底空）——镜像 Java buildAgentResult' },
      { name: 'result_from_status_message(status)', params: '&Value', returns: 'Option<Value>', desc: 'status 带 message 且有文本（或有 gate metadata——gated 消息故意无显示文本，metadata 是 park 信号必须存活）→ message_to_result；否则 None（:427）' },
      { name: 'message_to_result(message)', params: '&Value', returns: 'Value', desc: 'A2A message map → 结果 map（:446，artifactId 用 MESSAGE_ARTIFACT_ID、status completed）——镜像 Java messageToResult' },
      { name: 'task_to_result(task)', params: '&Value', returns: 'Value', desc: 'A2A task map → 结果 map（:472）：id/task_id、状态经 to_ojw_status、artifacts 归一化；无 artifacts 时回退 status message 结果（合并 task_id/sessionId/status）；再回退空 artifacts 结果——镜像 Java taskToResult' },
      { name: 'from_a2a_response_obj(response)', params: '&Value', returns: 'Value', desc: 'Object 分支分发（:555）：artifact_update → working + agentEventKind=artifact_delta；status_update → 有 message 文本的合并结果 / 否则空 artifacts 状态结果；task / message 键与裸 task / message 形状分别走 task_to_result / message_to_result；全不匹配 → unknown 空结果' },
    ],
    examplesTitle: '示例',
    examples: [
      {
        exId: 'bsr-example',
        text: '**build_send_message_request 示例**：query 必取（message / subtask / question 别名兜底）；context_id 经 resolve_outbound_context_id（无 delegate 中缀时 conversation_id 兜底）；其余非保留键（deviceId）进 message.metadata。',
        links: { build_send_message_request: { id: 'fn-a2a-transformer', method: 'build_send_message_request' } },
        code: '// 入参（宿主 inputs dict）\n{\n  "query": "导航去陆家嘴",\n  "conversation_id": "ctx-1",\n  "task_id": "task-1",\n  "deviceId": "demo-device-001"\n}\n\n// 出参（SendMessageRequest 序列化形状）\n{\n  "message": {\n    "message_id": "<uuid4 每次新建>",\n    "role": "ROLE_USER",\n    "parts": [{"text": "导航去陆家嘴"}],\n    "context_id": "ctx-1",\n    "task_id": "task-1",\n    "metadata": {"deviceId": "demo-device-001"}\n  }\n}',
      },
      {
        exId: 'cft-example',
        text: '**collect_final_text 示例**：两个 nav_chunk 中间块被跳过；终态 Task（completed）重扫 artifacts，取 nav_result 的文本。',
        links: { collect_final_text: { id: 'fn-a2a-transformer', method: 'collect_final_text' }, A2aEvent: 'type-a2a-event' },
        code: '// 入参（A2aEvent 数组，tagged enum JSON）\n[\n  {"kind": "ArtifactUpdate", "event": {"artifact":\n    {"artifactId": "nav_chunk", "parts": [{"text": "为您"}]}}},\n  {"kind": "ArtifactUpdate", "event": {"artifact":\n    {"artifactId": "nav_chunk", "parts": [{"text": "找到"}]}}},\n  {"kind": "Task", "task": {"status": {"state": "completed"}, "artifacts": [\n    {"artifactId": "nav_result", "parts": [{"text": "为您找到 3 个地点"}]}\n  ]}}\n]\n\n// 出参\n"为您找到 3 个地点"',
      },
      {
        exId: 'bsrm-example',
        text: '**build_send_message_request_map 示例**：与 build_send_message_request 同输入，差别只在出参——wire-map JSON（{"message": ...}）而非类型化结构。',
        links: { build_send_message_request_map: { id: 'fn-a2a-transformer', method: 'build_send_message_request_map' }, build_send_message_request: { id: 'fn-a2a-transformer', method: 'build_send_message_request' } },
        code: '// 入参\n{"query": "hi", "conversation_id": "c-1"}\n\n// 出参（{"message": ...} wire-map）\n{\n  "message": {\n    "message_id": "<uuid4>",\n    "role": "ROLE_USER",\n    "parts": [{"text": "hi"}],\n    "context_id": "c-1"\n  }\n}',
      },
      {
        exId: 'fam-example',
        text: '**from_a2a_message 示例**：context_id 双写 sessionId + conversation_id；metadata 全量拷贝（deviceId 透传）。',
        links: { from_a2a_message: { id: 'fn-a2a-transformer', method: 'from_a2a_message' } },
        code: '// 入参（wire map）\n{\n  "message_id": "msg-1",\n  "context_id": "ctx-9",\n  "task_id": "task-9",\n  "parts": [{"text": "导航去陆家嘴"}],\n  "metadata": {"deviceId": "demo-device-001"}\n}\n\n// 出参（openjiuwen inputs）\n{\n  "query": "导航去陆家嘴",\n  "sessionId": "ctx-9",\n  "conversation_id": "ctx-9",\n  "task_id": "task-9",\n  "deviceId": "demo-device-001"\n}',
      },
      {
        exId: 'far-example',
        text: '**from_a2a_response 示例**（artifact_update 分支）：artifact 归一化为 openjiuwen 形状并打 event_kind=artifact_delta。',
        links: { from_a2a_response: { id: 'fn-a2a-transformer', method: 'from_a2a_response' } },
        code: '// 入参（wire 响应，artifact_update 键）\n{\n  "artifact_update": {\n    "task_id": "t1",\n    "context_id": "c1",\n    "artifact": {"artifact_id": "nav_result", "parts": [{"text": "已到达"}]}\n  }\n}\n\n// 出参（openjiuwen 结果 map）\n{\n  "task_id": "t1",\n  "sessionId": "c1",\n  "status": "working",\n  "artifacts": [\n    {"artifactId": "nav_result", "name": null, "description": null,\n     "parts": [{"text": "已到达"}], "metadata": {}}\n  ],\n  "metadata": {},\n  "event_kind": "artifact_delta"\n}',
      },
    ],
    java: {
      name: 'A2ATransformer',
      location: 'A2A 收发两端转换（client 打包 / server 解包）',
      def: 'openjiuwen_extension/.../a2a/common/A2ATransformer.java',
      note: 'toA2aRequest / fromA2aMessage / fromA2aResponse / extractTextFromParts + normalize 族镜像；rust 侧 Message 由 SendMessageRequest 类型化承载，Java 侧 wire map 直通。',
      noteLinks: { SendMessageRequest: { id: 'type-a2a-lf-sdk', def: 'SendMessageRequest' }, Message: { id: 'type-a2a-lf-sdk', def: 'MessageRolePart' } },
    },
  },

  {
    id: 'type-a2a-event',
    module: '内部数据结构',
    name: 'A2aEvent（A2A 流事件）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/extension/a2a/mod.rs:209',
    highlight: true,
    top: 1,
    summary: '单条 A2A 流事件：Task / Message / StatusUpdate / ArtifactUpdate 四变体。',
    detail: '单条 A2A 流事件（A2aClient.send_streaming 的事件单元，镜像 Python StreamResponse oneof）：\n'
      + '1. 序列化为 tagged enum（{"kind": "ArtifactUpdate", "event": {...}}），PyO3 / JNI 层拿到统一形状；\n'
      + '2. event / task / message 载荷是原始 LF SDK JSON（serde_json::Value），保留 server 原样；\n'
      + '3. ArtifactUpdate 的 artifact_id 以 _chunk 结尾为中间 token 块、_result / error 为终态（nav / pc 约定，collect_final_text 消费）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'Task { task }', type: 'Value', desc: '完整 Task 快照（submitted / working / completed…）' },
      { name: 'Message { message }', type: 'Value', desc: '独立消息（非 task 响应）' },
      { name: 'StatusUpdate { event }', type: 'Value', desc: '纯状态更新（无 artifact）' },
      { name: 'ArtifactUpdate { event }', type: 'Value', desc: 'artifact 更新（artifact_id / parts）' },
    ],
    examples: [
      {
        exId: 'a2aevent-shape',
        text: '**四变体序列化形状**（tagged enum：{"kind": 变体名, 载荷键}——PyO3 / JNI 层拿到的统一形状）：\n'
          + 'ArtifactUpdate 是 token 流的主力事件，_chunk 后缀为中间块（collect_final_text 跳过）、_result / error 为终态（A2A 转换器页的 nav / pc 约定）。',
        links: { collect_final_text: { id: 'fn-a2a-transformer', method: 'collect_final_text' }, 'A2A 转换器': 'fn-a2a-transformer' },
        code: '// Task：完整任务快照\n{"kind": "Task", "task": {"id": "t1", "status": {"state": "completed"}, "artifacts": []}}\n\n// Message：独立消息（非 task 响应）\n{"kind": "Message", "message": {"role": "ROLE_AGENT", "parts": [{"text": "好的"}]}}\n\n// StatusUpdate：纯状态更新（无 artifact）\n{"kind": "StatusUpdate", "event": {"taskId": "t1", "contextId": "c1", "status": {"state": "working"}}}\n\n// ArtifactUpdate：artifact 更新（token 流主力事件）\n{"kind": "ArtifactUpdate", "event": {"artifact":\n  {"artifactId": "nav_chunk", "parts": [{"text": "为您"}]}}}',
      },
    ],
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

  {
    id: 'type-a2a-lf-sdk',
    module: '三方库类型',
    name: 'a2a-server-lf / a2a-lf（A2A 协议 Rust SDK 三方库）',
    method: '类型',
    path: 'a2a-server-lf-0.4.0/src/executor.rs:42（~/.cargo/registry，三方 crate，非本仓代码）',
    highlight: true,
    summary: 'A2A 协议 Rust SDK 两层：a2a-server-lf 提供 server 宿主与执行器协议，wire 类型来自 a2a-lf（Cargo 包名 a2a）。',
    detail: '三方库两层结构（workspace Cargo.toml 锁 a2a-server-lf 0.4.0，default-features = false）：\n'
      + '1. a2a-server-lf：A2A server 宿主——AgentExecutor / ExecutorContext 执行器协议（execute / cancel 返回事件流），axum 传输、JSON-RPC 端点、push / sse、task_store 等；本仓 lf_axum_server 的 serve_with_listener 即在此之上起服务；\n'
      + '2. a2a-lf（Cargo 包名 a2a）：A2A 协议 wire 类型——StreamResponse / Task / TaskState / Message 等，是 A2A spec 的 Rust 建模，a2a-server-lf 直接 use a2a::* re-export。\n\n'
      + '本仓消费：RustA2aExecutor 实现 AgentExecutor；stream_mapper / stream_settle 构造与判定这些 wire 类型；不改动三方库本身。',
    detailLinks: { RustA2aExecutor: 'type-rust-a2a-executor', serve_with_listener: 'fn-a2a-serve-with-listener' },
    request: [],
    response: [],
    defsTitle: '三方库类型定义',
    defs: [
      {
        name: 'AgentExecutor',
        path: 'a2a-server-lf-0.4.0/src/executor.rs:42',
        desc: '业务逻辑入口 trait（Send + Sync + \'static）：execute(ctx) 执行消息、cancel(ctx) 取消进行中任务，均返回 BoxStream<Result<StreamResponse, A2AError>> 事件流（status / artifact / message / task 事件）。本仓唯一实现是 RustA2aExecutor。',
        descLinks: { StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' }, A2AError: { id: 'type-a2a-lf-sdk', def: 'A2AError' }, RustA2aExecutor: 'type-rust-a2a-executor' },
        code: 'pub trait AgentExecutor: Send + Sync + \'static {\n    fn execute(&self, ctx: ExecutorContext)\n        -> BoxStream<\'static, Result<StreamResponse, A2AError>>;\n    fn cancel(&self, ctx: ExecutorContext)\n        -> BoxStream<\'static, Result<StreamResponse, A2AError>>;\n}',
      },
      {
        name: 'ExecutorContext',
        path: 'a2a-server-lf-0.4.0/src/executor.rs:11',
        desc: '每次执行 / 取消的上下文：message（触发消息，取消时可 None）/ task_id / stored_task（续跑时既有 task）/ context_id / metadata / user / service_params（请求头与服务参数）/ tenant；辅助方法 task_info() → (TaskId, String)。',
        code: 'pub struct ExecutorContext {\n    pub message: Option<Message>,\n    pub task_id: TaskId,\n    pub stored_task: Option<Task>,\n    pub context_id: String,\n    pub metadata: Option<HashMap<String, Value>>,\n    pub user: Option<User>,\n    pub service_params: ServiceParams,\n    pub tenant: Option<String>,\n}',
      },
      {
        name: 'StreamResponse',
        path: 'a2a-lf-0.3.1/src/event.rs:15',
        desc: '流事件 4 变体枚举（field-presence 序列化保证 wire 兼容）：Task / Message / StatusUpdate / ArtifactUpdate(TaskArtifactUpdateEvent)。本仓文档语境里的 "ArtifactUpdate" 即 ArtifactUpdate 变体（携带 TaskArtifactUpdateEvent）。',
        descLinks: { TaskArtifactUpdateEvent: { id: 'type-a2a-lf-sdk', def: 'TaskArtifactUpdateEvent' } },
        code: 'pub enum StreamResponse {\n    Task(Task),\n    Message(Message),\n    StatusUpdate(TaskStatusUpdateEvent),\n    ArtifactUpdate(TaskArtifactUpdateEvent),\n}',
      },
      {
        name: 'TaskArtifactUpdateEvent',
        path: 'a2a-lf-0.3.1/src/event.rs:84',
        desc: 'artifactUpdate wire 事件（StreamResponse::ArtifactUpdate 载荷）：taskId / contextId / artifact（含 parts 与 metadata）。',
        code: 'pub struct TaskArtifactUpdateEvent {\n    pub task_id: TaskId,\n    pub context_id: String,\n    pub artifact: Artifact,\n    pub metadata: Option<HashMap<String, Value>>,\n}',
      },
      {
        name: 'A2AError',
        path: 'a2a-lf-0.3.1/src/errors.rs:79',
        desc: 'SDK 统一错误类型（executor 流 Result 的 Err 槽）：携带错误码与消息，本仓 drive 失败时以之回报。',
        code: 'pub struct A2AError { /* code + message + ... */ }',
      },
      {
        name: 'TaskState',
        path: 'a2a-lf-0.3.1/src/types.rs:85',
        desc: '任务状态枚举 10 态：Unspecified（默认）/ Submitted / Working / Completed / Failed / Canceled / InputRequired / Rejected / AuthRequired；is_terminal() 判定终态（Completed / Failed / Canceled / Rejected）。本仓 settle 规则里的 "InputRequired" 即本枚举的一态。',
        code: 'pub enum TaskState {\n    #[default] Unspecified,\n    Submitted, Working, Completed, Failed, Canceled,\n    InputRequired, Rejected, AuthRequired,\n}',
      },
      {
        name: 'Task',
        path: 'a2a-lf-0.3.1/src/types.rs:388',
        desc: '任务对象（TaskStatus 见 types.rs:371）：id / context_id / status(TaskStatus) / artifacts / history / metadata——cancel 回报 Task(Canceled) 与本仓终态判定都操作此结构。',
        code: 'pub struct Task {\n    pub id: TaskId,\n    pub context_id: String,\n    pub status: TaskStatus,\n    pub artifacts: Option<Vec<Artifact>>,\n    pub history: Option<Vec<Message>>,\n    pub metadata: Option<HashMap<String, Value>>,\n}',
      },
      {
        name: 'MessageRolePart',
        path: 'a2a-lf-0.3.1/src/types.rs:47/175/312',
        desc: '消息三件套：Role（user / agent）、PartContent（text 等 content 枚举）、Message（role + parts + context_id / task_id / metadata）。message → inputs 转换（server_message_convert_util）的源头。',
      },
      {
        name: 'Artifact',
        path: 'a2a-lf-0.3.1/src/types.rs:410',
        desc: 'artifact 对象：artifact_id + name / description / parts / metadata / extensions（可选槽 skip_serializing_if）。本仓流事件映射构造它（artifact_id 固定 "agent-response"），normalize_artifact 归一化它。',
        code: 'pub struct Artifact {\n    pub artifact_id: ArtifactId,\n    pub name: Option<String>,\n    pub description: Option<String>,\n    pub parts: Vec<Part>,\n    pub metadata: Option<HashMap<String, Value>>,\n    pub extensions: Option<Vec<ArtifactExtension>>,\n}',
      },
      {
        name: 'SendMessageRequest',
        path: 'a2a-lf-0.3.1/src/types.rs:453',
        desc: 'message/send 请求信封（build_send_message_request 的产物）：message（role / parts / context_id / task_id / metadata）+ configuration / metadata / tenant 三个可选槽（serde 缺省跳过）。',
        descLinks: { build_send_message_request: { id: 'fn-a2a-transformer', method: 'build_send_message_request' } },
        code: 'pub struct SendMessageRequest {\n    pub message: Message,\n    pub configuration: Option<SendMessageConfiguration>,\n    pub metadata: Option<HashMap<String, Value>>,\n    pub tenant: Option<String>,\n}',
      },
    ],
  },
];
