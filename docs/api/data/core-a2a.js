// core 体系数据 · 收尾分片：任务与回调 / 常量族 / 主调用链 / A2A 与 rails
// 条目字段说明见 index.html 顶部数据模型注释。
const DOC_CORE_A2A = [
  {
    id: 'type-model-context-ref',
    module: '内部类',
    name: 'ModelContextRef（模型上下文引用协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:253',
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
        path: 'crates/openjiuwen-core/src/duplexagent/scheduler/background_completion_pin_policy.rs:25',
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
    path: 'crates/openjiuwen-core/src/single_agent/react_agent.rs:81',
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
    path: 'crates/openjiuwen-core/src/session/interaction.rs:241',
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
    path: 'crates/openjiuwen-core/src/models/model_clients/client.rs:403',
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
    path: 'crates/openjiuwen-core/src/models/model_clients/client.rs:347',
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
    path: 'crates/openjiuwen-core/src/common/in_flight_delegation_keys.rs:17',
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
      { name: 'BackgroundCompletionQueryFormatter', path: 'crates/openjiuwen-core/src/duplexagent/schema/background_completion_query_formatter.rs:14', desc: '后台完成查询格式化 trait。', code: 'pub trait BackgroundCompletionQueryFormatter: Send + Sync { /* ... */ }' },
      { name: 'InFlightPlaceholderFormatter', path: 'crates/openjiuwen-core/src/duplexagent/schema/in_flight_synthetic_ta_formatter.rs:20', desc: 'in-flight 委派占位格式化 trait。', code: 'pub trait InFlightPlaceholderFormatter: Send + Sync { /* ... */ }' },
      { name: 'RemoteDelegationProgressQueryFormatter', path: 'crates/openjiuwen-core/src/duplexagent/schema/remote_delegation_progress_query_formatter.rs:14', desc: '远端委派进度查询格式化 trait。', code: 'pub trait RemoteDelegationProgressQueryFormatter: Send + Sync { /* ... */ }' },
      { name: 'McpAsyncTaskProgressQueryFormatter', path: 'crates/openjiuwen-core/src/duplexagent/async_tasks/api/mcp_async_task_progress_query_formatter.rs:15', desc: 'MCP 异步任务进度查询格式化 trait。', code: 'pub trait McpAsyncTaskProgressQueryFormatter: Send + Sync { /* ... */ }' },
    ],
  },
{
    id: 'type-output-schema',
    module: '外部数据结构',
    name: 'OutputSchema（流输出 schema）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/stream.rs:93',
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
        text: '分类依据：模型流式响应的每个 chunk 自带字段——content（正文增量）/ reasoning_content（推理增量，带推理能力的模型 API 单独吐这个字段）/ usage / 错误。chunk 的类型是 AssistantMessageChunk（llm.stream 的流元素，models/chunk.rs:8）：content / reasoning_content / tool_calls / usage_metadata / finish_reason（最后一个 SSE chunk 携带，stop / tool_calls / length / content_filter）等 Option 字段。消费循环按「字段非空」决定发哪类 OutputSchema，不是本地猜测。llm_usage 每轮 LLM 调用只在流关闭后统一发一次（逐 chunk 发会重复计数 MODEL_CALL_END）。',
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
        path: 'crates/openjiuwen-core/src/session/stream.rs:12',
        desc: '流通道 marker trait（无方法）：pub trait StreamSchema: Send + Sync {}。OutputSchema 实现它，使流通道可以统一消费各类输出帧。',
        code: 'pub trait StreamSchema: Send + Sync {}',
      },
      {
        name: 'WorkflowChunk',
        path: 'crates/openjiuwen-core/src/session/stream.rs:27',
        desc: 'workflow 路径 marker trait：pub trait WorkflowChunk: StreamSchema {}。OutputSchema 同时实现它，让流通道与 workflow 路径能统一消费同一份输出帧。',
        code: 'pub trait WorkflowChunk: StreamSchema {}',
      },
      {
        name: 'TraceSchema',
        path: 'crates/openjiuwen-core/src/session/stream.rs:300',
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
    path: 'crates/openjiuwen-core/src/single_agent/base.rs:46',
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
        code: 'use openjiuwen_core::common::exception::BaseError;\nuse openjiuwen_core::session::Session;\nuse openjiuwen_core::agents::BaseAgent;\nuse serde_json::{json, Value};\n\nasync fn invoke_any(\n    agent: &mut dyn BaseAgent,\n    session: Session,\n) -> Result<Value, BaseError> {\n    agent\n        .invoke(json!({"query": "总结当前任务"}), Some(session))\n        .await\n}',
      },
      {
        text: 'trait stream 会连同 Session 一起消费 Box<dyn BaseAgent>；调用方持续拉取 OutputSchema，直到实现方关闭流。DuplexReActAgent 的 trait stream 是空流，不能套用此示例。',
        links: { BaseAgent: 'type-base-agent', Session: 'type-session', OutputSchema: 'type-output-schema', DuplexReActAgent: 'type-duplex-react-agent' },
        code: 'use futures::StreamExt;\nuse openjiuwen_core::session::Session;\nuse openjiuwen_core::agents::BaseAgent;\nuse serde_json::json;\n\nasync fn drain_agent(\n    agent: Box<dyn BaseAgent>,\n    session: Session,\n) {\n    let mut output = agent.stream(\n        json!({"query": "逐步回答"}),\n        Some(session),\n    );\n\n    while let Some(chunk) = output.next().await {\n        println!("{chunk:?}");\n    }\n}',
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
    path: 'crates/openjiuwen-core/src/single_agent/agent_card.rs:34',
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
        code: 'use openjiuwen_core::agents::AgentCard;\nuse serde_json::json;\n\nlet mut card = AgentCard::new(\n    "travel-agent",\n    "Travel Agent",\n    "查询目的地信息并生成行程建议",\n);\n\ncard.set_input_params(Some(json!({\n    "type": "object",\n    "properties": {\n        "destination": {\n            "type": "string",\n            "description": "目的地城市"\n        },\n        "days": {\n            "type": "integer",\n            "minimum": 1\n        }\n    },\n    "required": ["destination"],\n    "additionalProperties": false\n})));\n\nassert_eq!(card.id(), "travel-agent");\nlet tool_info = card.tool_info();',
      },
    ],
  },

  {
    id: 'fn-chain-build-agent',
    module: '外部接口',
    name: '构造 Agent（DuplexReActAgent::new）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:74',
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
        code: 'use openjiuwen_core::context::ContextEngineConfig;\nuse openjiuwen_core::duplexagent::DuplexReActAgent;\nuse openjiuwen_core::duplexagent::react::ReactRuntimeConfig;\nuse openjiuwen_core::agents::ReActAgentConfig;\n\n// card 已由前一步 AgentCard::new + set_input_params 构造。\nlet mut react_config = ReActAgentConfig::new();\nreact_config.configure_model_client(\n    "openai",\n    "${API_KEY}",\n    "https://api.example.com/v1",\n    "your-model",\n    true,\n);\n\nlet runtime_config = ReactRuntimeConfig::new(\n    react_config,\n    "你是一个严谨的出行助手。",\n);\n\nlet mut context_config = ContextEngineConfig::default();\ncontext_config.default_window_round_num = Some(10);\n\nlet agent = DuplexReActAgent::new(\n    card,\n    runtime_config,\n    Some(context_config),\n).await?;\n\n// agent: Arc<DuplexReActAgent>；构造完成，但尚未处理任何会话输入。',
      },
    ],
  },

  {
    id: 'fn-chain-configure-controller',
    module: '外部接口',
    name: '配置 DuplexController（configure_with_config）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:671',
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
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:567',
    summary: '在 DuplexReActAgent 已由 Arc 共享后迟注册业务 AgentRail，使其参与 invoke、model 和 tool 生命周期，并合入 rail 声明的工具 schema。',
    detail: 'register_rail_shared 是 DuplexReActAgent 的业务 rail 迟注册入口。DuplexReActAgent::new 返回 Arc<DuplexReActAgent>，并在初始化时把 Weak 宿主回引交给 Controller / Executor / Handler；此后通常无法再通过 Arc::get_mut 获得 &mut DuplexReActAgent。该方法通过 &self 和 AgentCallbackManager 内部的 Mutex 完成注册，因此 Agent 已被多个组件共享后仍可挂入 rail。\n\n'
      + '注册顺序：\n'
      + '1. 取得 Box<dyn AgentRail> 的所有权，以 &mut rail 调用 init(agent)，让 rail 完成宿主绑定；\n'
      + '2. 调用 rail.tools()，把返回的每个 ToolCard 写入 DuplexAbilityManager 的 shared_tool_cards；ReactLoop 后续列举工具时会把这些迟注册 schema 与基础能力表合并；\n'
      + '3. 把 rail 转成 Arc<dyn AgentRail>，存入 AgentCallbackManager.shared_rails。执行回调时 Manager 只在短锁内克隆 Arc 快照，不会持有 Mutex 跨越 await。\n\n'
      + '运行时：AgentCallbackManager 在 Before/AfterInvoke、Before/AfterModelCall、OnModelException、Before/AfterToolCall、OnToolException 等事件到达时，把构造期 rails、shared rails 和独立 callbacks 放入同一序列，按 priority 从高到低逐个执行；相同优先级保持注册顺序。AgentRail 没有 BeforeTaskIteration / AfterTaskIteration hook，因此这两个事件不会触发 rail 方法。每个 hook 以共享借用 &AgentCallbackContext 读取当前 inputs、session、ModelContext、extra、exception 和 retry 状态；不能直接改写上下文字段。duplex 内置 rail 需要修改 inputs / extra 时通过 rail_writeback 暂存，Manager 在下一项执行前应用回写；steering 则可通过上下文的内部队列接口提交。\n\n'
      + '工具边界：rail.tools() 在 shared 注册路径中加入的是 ToolCard schema，使模型能够看到工具描述；它不会凭空创建 Tool 实例。工具真正可执行仍要求宿主已经把实例登记到相应能力/资源注册表，否则模型可能生成调用，但执行阶段找不到实现。\n\n'
      + '生命周期边界：本方法注册的是业务 rail，不会写入 auto_delegation_rails。configure_with_config 只清除并重建框架自动安装的 delegation rails，不会移除业务 rail；重复调用 register_rail_shared 会保留多个实例，并导致 hook 多次触发。DuplexReActAgent 当前也没有公开的业务 shared rail 注销方法，因此应由调用方控制为每个业务 rail 只注册一次。注册过程目前没有可恢复失败点，成功返回 Ok(())。',
    detailLinks: {
      register_rail_shared: { id: 'type-duplex-react-agent', method: 'register_rail_shared(rail)' },
      DuplexReActAgent: 'type-duplex-react-agent',
      AgentRail: 'type-agent-rail',
      'DuplexReActAgent::new': 'fn-chain-build-agent',
      Controller: 'type-duplex-controller',
      Executor: 'type-react-task-executor',
      Handler: 'type-routing-event-handler',
      AgentCallbackManager: 'type-agent-callback-manager',
      DuplexAbilityManager: 'type-duplex-ability-manager',
      ToolCard: 'type-tool-card',
      ReactLoop: 'type-react-loop',
      AgentCallbackContext: 'type-agent-callback-context',
      ModelContext: 'type-model-context',
      configure_with_config: 'fn-chain-configure-controller',
      delegation: 'type-duplex-delegation-rails',
    },
    fresh: true,
    reviewed: true,
    request: [
      { name: 'rail', type: 'Box<dyn AgentRail>', required: true, desc: '转移所有权的业务 rail；必须满足 Send + Sync，可只覆盖关心的 hook', link: 'type-agent-rail' },
    ],
    response: [
      { name: '—', type: 'Result<(), BaseError>', desc: '注册完成返回 Ok(())；所有权已移入 AgentCallbackManager，调用方不再持有该实例', typeLinks: { BaseError: 'type-base-error' }, descLinks: { AgentCallbackManager: 'type-agent-callback-manager' } },
    ],
    defsTitle: '注册与触发关系',
    defs: [
      {
        name: '迟注册链路',
        path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:558',
        desc: '这是业务 rail 的完整注册顺序；Manager 自身只负责存储和事件分发。',
        descLinks: { rail: 'type-agent-rail', Manager: 'type-agent-callback-manager' },
        code: 'Box<dyn AgentRail>\n  → rail.init(agent)\n  → rail.tools() → DuplexAbilityManager.shared_tool_cards\n  → Arc<dyn AgentRail> → AgentCallbackManager.shared_rails\n  → 生命周期事件到达时按 priority 执行 hook',
        codeLinks: { AgentRail: 'type-agent-rail', DuplexAbilityManager: 'type-duplex-ability-manager', AgentCallbackManager: 'type-agent-callback-manager' },
      },
      {
        name: '业务 rail 与自动 rail',
        path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:580',
        desc: 'auto_register_rail_shared 会额外记录身份 key，供重新配置时移除；register_rail_shared 不记录，因此业务 rail 跨 configure 保留。',
        descLinks: { configure: 'fn-chain-configure-controller' },
        code: 'register_rail_shared       → 业务 rail；持续保留\nauto_register_rail_shared  → 框架 rail；configure 时可清理重建',
      },
    ],
    examples: [
      {
        text: '下面的业务 rail 在每次工具调用前观察输入。AgentRail 的默认 hook 都是 no-op，因此只需实现关心的方法；priority=80 会让它先于默认优先级 50 的 rail 执行。',
        links: { AgentRail: 'type-agent-rail', priority: 'type-agent-callback-manager', AgentCallbackContext: 'type-agent-callback-context' },
        code: 'use async_trait::async_trait;\nuse openjiuwen_core::agents::rail::{\n    AgentCallbackContext,\n    AgentRail,\n};\n\nstruct ToolAuditRail;\n\n#[async_trait]\nimpl AgentRail for ToolAuditRail {\n    fn priority(&self) -> i32 {\n        80\n    }\n\n    async fn before_tool_call(\n        &self,\n        ctx: &AgentCallbackContext<\'_>,\n    ) {\n        println!("tool inputs = {}", ctx.inputs);\n    }\n}\n\nagent\n    .register_rail_shared(Box::new(ToolAuditRail))\n    .await?;',
      },
    ],
  },

  {
    id: 'fn-chain-publish-a2a',
    module: '外部接口',
    name: 'A2A注册机制',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/agent_registry.rs:72',
    summary: '主调用链第 9 步：agent 按 id 登记进 registry，再包装执行器、以 Axum 起 HTTP 服务发布（发布 Media A2A 走此机制）。',
    detail: '主调用链第 9 步（bbp_demo.rs:1692/1693）：A2A 注册机制——agent 先按 id 登记进 registry（agent_registry.rs 三张表：react_registry / controller_registry / duplex_registry），再包装执行器、以 Axum 起 HTTP 服务发布（Tokio/Axum 替代 Spring 宿主）。\n\n'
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
          { name: 'register_duplex_react_agent(id, agent)', nameLinks: { 'register_duplex_react_agent(id, agent)': 'fn-a2a-register-duplex-agent' }, params: '&str, Arc<DuplexReActAgent>', paramsLinks: { DuplexReActAgent: 'type-duplex-react-agent' }, returns: '()', desc: '登记进 A2A registry；入参已是 Arc 直接存放（发布 Media A2A 第一步，A2A 执行器经此解析 agent）。不包 tokio Mutex——duplex 热路径全共享引用，原因见功能介绍；函数级深析（id 替换语义 / 查找顺序 / 四种操作）见 register_duplex_react_agent 独立页', descLinks: { DuplexReActAgent: 'type-duplex-react-agent', register_duplex_react_agent: 'fn-a2a-register-duplex-agent' } },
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
        text: '真实调用点：jiuwen-va/src-tauri/src/bbp_demo.rs:1453（build_runtime 内，Media agent 分支）。此前 media_agent 已完成 configure_with_config（RailRole::Worker 等）与业务 rail 注册，此处按 local_media_id 登记进 duplex 表——A2A server 执行器随后按此 id 解析 agent。',
        links: { DuplexReActAgent: 'type-duplex-react-agent' },
        code: '// 1. Media agent 按 id 登记进 registry\nagent_registry::register_duplex_react_agent(&local_media_id, Arc::clone(&media_agent));',
      },
      {
        text: '真实调用点：jiuwen-va/src-tauri/src/bbp_demo.rs:1694。绑 127.0.0.1:0 随机端口，build_card_from_json 构造 Media AgentCard（endpoint 指向 /a2a/jsonrpc/），spawn serve_with_listener 起服务：RustA2aExecutor 包装执行、oneshot 作 shutdown 信号、health_json 挂健康检查。',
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
    path: 'crates/openjiuwen-core/src/remote_agent_access/remoteclient/remote_agent_registry.rs:23',
    highlight: true,
    top: 24,
    summary: '主调用链第 10 步：WellKnownAgentCardResolver 发现远端 → A2aRemoteClient 建连 → StreamingRemoteAgent 包装并注册。',
    detail: '主调用链第 10 步（bbp_demo.rs:1764/1797 与 remote_agent :978-1015（辅助函数，含建连与包装））：\n'
      + '1. discover_card（:1123）发现远端 agent 卡，remote_target_from_discovered_card 取 endpoint / base_url；\n'
      + '2. A2aRemoteClient::new（remote_agent_access/remoteclient/mod.rs:455）+ with_base_url 建连（:994）；\n'
      + '3. StreamingRemoteAgent::new（streaming_remote_agent.rs:59）包装（:1010）；\n'
      + '4. register_remote_agent（remote_agent_registry.rs:23，:1775）挂入；模型暴露侧 demo 经 JiuwenVA 兼容适配器（core 尚未暴露 Java 同款 add_agent_shared API，:1017 注释）。\n\n'
      + '注册表本体（remote_agent_registry.rs 全文件 4 函数）：进程级 agentId → Arc<dyn A2aCapableRemoteAgent> map——镜像 Java Runner.resourceMgr() 的 RemoteAgentRegistry（demo 把 A2aCapableRemoteAgent.streaming(...) 注册进去）；JNI 宿主在每个 facade 构造处镜像注册（nativeCreate 注册 / nativeDestroy 注销），rust 直驱分发（remote_a2a_tool_executor）按 card id 查表即可，无需 JniCallbackTool 往返；查表未命中回退 Java 分发路径（物化 lazy supplier 后重新注册）。\n\n'
      + '注册的是「可执行的远端 Agent facade」（常见为包装 RemoteClient 的 StreamingRemoteAgent），不是 A2aRemoteClient 本身、也不是发现器或 Agent Card；注册只修改内存，不发网络请求。',
    detailLinks: { register_remote_agent: { id: 'fn-chain-register-remote-da', method: 'register_remote_agent' }, A2aCapableRemoteAgent: 'type-a2a-capable-remote-agent', StreamingRemoteAgent: 'type-streaming-remote-agent', RemoteClient: 'type-remote-client', A2aRemoteClient: 'type-a2a-remote-client', 'Agent Card': 'fn-a2a-build-card-from-json' },
    fresh: true,
    request: [
      { name: 'url / id / config / card', type: '远端端点与 agent 卡', required: true, desc: '远端 DA 的发现信息' },
    ],
    response: [
      { name: 'agent', type: 'Arc<dyn A2aCapableRemoteAgent>', typeLinks: { A2aCapableRemoteAgent: 'type-a2a-capable-remote-agent' }, desc: '注册完成的远端 agent' },
    ],
    methodsTitle: '注册表函数（4）',
    methods: [
      { name: 'registry()', params: '无', returns: '&\'static Mutex<HashMap<String, Arc<dyn A2aCapableRemoteAgent>>>', returnsLinks: { A2aCapableRemoteAgent: 'type-a2a-capable-remote-agent' }, desc: '【私有】进程级存储后端（:16）：OnceLock 惰性初始化 + Mutex 互斥——三个公开函数共用的单例 map' },
      { name: 'register_remote_agent(agent_id, agent)', params: '&str, Arc<dyn A2aCapableRemoteAgent>', paramsLinks: { A2aCapableRemoteAgent: 'type-a2a-capable-remote-agent' }, returns: '()', desc: '注册 / 替换（:23）：agent_id trim 后为空白静默跳过（镜像 Java getAgent(null) → null）、区分大小写；同 id 重复注册覆盖替换，不返回旧对象或替换结果；registry 持强引用（仅当 registry 与其他持有者都释放后才析构）；Mutex poisoned 时静默放弃不报错', descLinks: { A2aCapableRemoteAgent: 'type-a2a-capable-remote-agent' } },
      { name: 'get_remote_agent(agent_id)', params: '&str', returns: 'Option<Arc<dyn A2aCapableRemoteAgent>>', returnsLinks: { A2aCapableRemoteAgent: 'type-a2a-capable-remote-agent' }, desc: '按 id 查表（:34）：同一 trim 规则、空白 → None；命中克隆 Arc（共享同一 facade）；直连路径（remote_a2a_tool_executor）按 AgentCard id 查询——未命中或 is_streaming_enabled()=false 都返回 None 回退宿主分发，命中且允许流式才 invoke_streaming', descLinks: { AgentCard: 'type-agent-card' } },
      { name: 'unregister_remote_agent(agent_id)', params: '&str', returns: '()', desc: '移除（:43）：trim 后空白跳过；无该 id 静默 no-op；只删 registry 引用不调 facade.stop()——需停固定 transport 应先 get_remote_agent → await stop() → 再 unregister' },
    ],
    defsTitle: 'Registry 操作与能力边界',
    defs: [
      {
        name: '执行注册与模型暴露',
        path: 'crates/openjiuwen-core/src/duplexagent/ability/remote_a2a_tool_executor.rs:158',
        desc: '两类注册不可互相替代，只有 id 对齐时，模型生成的 Agent 工具调用才能命中对应远端 transport。',
        code: 'BaseAbilityManager::add_agent(openjiuwen AgentCard)\n  → 模型知道"可以调用谁"\n\nregister_remote_agent(id, facade)\n  → 执行器知道"怎样调用远端"',
        codeLinks: { BaseAbilityManager: 'type-base-ability-manager', AgentCard: 'type-agent-card' },
      },
    ],
    examples: [
      {
        exId: 'drda-chain',
        text: '**发现 → 建连 → 包装 → 注册全链示例**（bbp_demo.rs:1764/1797 + remote_agent :978-1015（辅助函数，含建连与包装））：discover_card 拿到卡 → remote_target_from_discovered_card 取 endpoint / base_url → remote_agent 三步构造 facade → register_remote_agent 挂入进程级 registry；模型暴露侧（AgentCard + 能力挂载）与执行注册的 id 必须一致。\n\n'
          + '注意：discover_card / remote_target_from_discovered_card 是 **jiuwen-va demo 侧辅助函数**（非 core）：discover_card 内部用 WellKnownAgentCardResolver 轮询（20 次 × 25ms，应对本地服务启动竞态）；remote_target_from_discovered_card 优先取卡内 url、回退 supportedInterfaces[0].url，并保证 LF Axum 的 /a2a/jsonrpc/ 路径不被去尾斜杠（去尾会 404）。',
        links: { register_remote_agent: { id: 'fn-chain-register-remote-da', method: 'register_remote_agent' }, A2aRemoteClient: 'type-a2a-remote-client', StreamingRemoteAgent: 'type-streaming-remote-agent', WellKnownAgentCardResolver: 'type-well-known-agent-card-resolver' },
        code: '// ① 发现远端卡（bbp_demo.rs:1764，fn 见 :1123）\nlet discovered = discover_card(&base_url).await?;\nlet (discovered_endpoint, discovered_base_url) =\n    remote_target_from_discovered_card(&discovered)?;\n\n// ② 建连 + 包装（remote_agent，:919-936）\nlet mut config = RemoteClientConfig::default();\nconfig.id = id.into();\nconfig.protocol = ProtocolEnum::A2a;\nconfig.url = endpoint.into();\nlet client = A2aRemoteClient::new(config)\n    .map_err(|e| format!("创建 A2A RemoteClient 失败：{e}"))?\n    .with_base_url(base_url.to_string());\nlet remote: Arc<dyn A2aCapableRemoteAgent> = Arc::new(StreamingRemoteAgent::new(\n    id.into(), true, Arc::new(client),\n));\n\n// ③ 注册进进程级 registry（:1265）——执行侧\nregister_remote_agent(&remote_media_id, Arc::clone(&remote));\n\n// ④ 模型暴露侧（demo 经 JiuwenVA 兼容适配器）——与执行注册 id 必须一致\nlet mut remote_card = AgentCard::new(\n    &remote_media_id, &media_spec.agent_id, &media_spec.description,\n);\nremote_card.set_input_params(Some(json!({ "type": "object", "properties": {\n    "query": {"type": "string", "description": "要咨询 media-agent 的问题"}\n}, "required": [] })));',
      },
      {
        text: '假设 client 已经是 Arc<dyn RemoteClient>。先用 StreamingRemoteAgent 包装成统一 facade，再注册；清理时先 stop，随后删除 registry 引用。',
        links: { RemoteClient: 'type-remote-client', StreamingRemoteAgent: 'type-streaming-remote-agent', A2aCapableRemoteAgent: 'type-a2a-capable-remote-agent' },
        code: 'use std::sync::Arc;\nuse openjiuwen_core::remote_agent_access::remoteclient::{\n    get_remote_agent,\n    register_remote_agent,\n    unregister_remote_agent,\n    A2aCapableRemoteAgent,\n    StreamingRemoteAgent,\n};\n\nlet agent_id = "navigation-agent";\nlet remote: Arc<dyn A2aCapableRemoteAgent> = Arc::new(\n    StreamingRemoteAgent::new(\n        agent_id.to_string(),\n        true,\n        client,\n    ),\n);\nregister_remote_agent(agent_id, remote);\n\nassert!(get_remote_agent(agent_id).is_some());\nif let Some(remote) = get_remote_agent(agent_id) {\n    remote.stop().await?;\n}\nunregister_remote_agent(agent_id);',
      },
    ],
    java: {
      name: 'RemoteAgentRegistry（Runner.resourceMgr()）',
      location: 'A2A 远端发现与直驱分发',
      def: 'openjiuwen_extension/.../runner/RemoteAgentRegistry.java',
      note: 'Java demo 侧注册 A2aCapableRemoteAgent.streaming(...)；rust 侧三函数 1:1 镜像其 register / get / unregister 语义；差异：Java 懒加载 supplier 未命中时物化并注册，rust 未命中回退 Java 路径后再注册。',
    },
  },

  {
    id: 'fn-chain-create-session',
    module: '外部接口',
    name: '创建请求 Session（TaskScopedAgentSessionApi::new）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/session/task_scoped_agent_session_api.rs:25',
    summary: '主调用链第 11 步：为一次请求创建 task 级 session 门面（稳定 session id + 身份卡 + task scope）。',
    detail: '主调用链第 11 步（bbp_demo.rs:2364）：\n'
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
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:289',
    summary: '主调用链第 12 步：提交 query 与 session 启动并行流式执行（ParallelControllerStream）。',
    detail: '主调用链第 12 步（bbp_demo.rs:2373）：\n'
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
    name: '远端 A2A 执行（remote_a2a_tool_executor 四函数）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/ability/remote_a2a_tool_executor.rs:56',
    highlight: true,
    top: 28,
    summary: '主调用链第 13 步：远端 A2A 执行的四个函数——默认参数补齐 / 错误构造 / 流式执行 / 结果字符串化。',
    detail: '主调用链第 13 步（HostDelegationRail 捕获 media-agent ToolCall → execute_remote_a2a_streaming 直驱流式执行 → ToolMessage）。本页为 remote_a2a_tool_executor.rs 全文件四函数总览：\n'
      + '1. apply_remote_agent_arg_defaults：JNI rail 不写回 Rust 侧参数时的补齐面（subtask→query / conversation_id / deviceId）；\n'
      + '2. build_remote_execution_error：AbilityExecutionError(AgentToolExecutionError, message, buildErrorToolMessage) 构造；\n'
      + '3. execute_remote_a2a_streaming：查 registry → invokeStreaming → drain 进度 → flush → ToolMessage（函数级深析见 execute_remote_a2a_streaming() 页）；\n'
      + '4. stringify_remote_result：结果 map 无 output/response 时的整 map 字符串化。\n\n'
      + '注意：HostDelegationRail 与 execute_remote_a2a_streaming 不是同一接口——rail 在工具调用前后维护委派状态，本函数负责真正调用远端，rail 不直接调用本函数。',
    detailLinks: { HostDelegationRail: 'type-host-delegation-rail', execute_remote_a2a_streaming: 'fn-execute-remote-a2a-streaming', ToolMessage: 'type-tool-message', AbilityExecutionError: 'type-ability-execution-error', AgentToolExecutionError: 'type-status-code', ToolCall: 'type-tool-call' },
    fresh: true,
    request: [],
    response: [],
    methodsTitle: '四函数',
    methods: [
      { name: 'apply_remote_agent_arg_defaults(tool_call, session)', params: '&mut ToolCall, Option<&dyn SessionRef>', paramsLinks: { ToolCall: 'type-tool-call', SessionRef: 'type-session-ref' }, returns: '()', desc: '补齐 rail 未注入的默认参数（:56，副作用函数——返回值 () 无意义，作用在 &mut ToolCall：末尾 tool_call.arguments = to_json(&args) 写回调用方）：非 *-agent 工具直接返回；query 空白时取 subtask（trim 非空）；conversation_id 空白时兜底 "sessionId:callId"（call id 空则字面 "null"——仅当 delegation rails 未跑时触发，非 sticky delegate 格式）；deviceId 空白时从 session env 取——镜像 Java DemoRemoteAgentArgsRail + RemoteA2aToolExecutor 的 putIfAbsent', descLinks: { ToolCall: 'type-tool-call' } },
      { name: 'build_remote_execution_error(tool_call, message)', params: '&ToolCall, &str', paramsLinks: { ToolCall: 'type-tool-call' }, returns: 'AbilityExecutionError', returnsLinks: { AbilityExecutionError: 'type-ability-execution-error' }, desc: '远端执行错误构造（:153，模块内便捷函数——唯一调用方 :270 的 invoke 错误分支）：与 AbilityExecutionError::new 的唯一差别是固定注入 AgentToolExecutionError 状态码 + buildErrorToolMessage(toolCall, message) 构造伴随 ToolMessage——镜像 Java buildRemoteExecutionError', descLinks: { AbilityExecutionError: 'type-ability-execution-error', AgentToolExecutionError: 'type-status-code', ToolMessage: 'type-tool-message' } },
      { name: 'execute_remote_a2a_streaming(tool_call, session, agent_id, invoke_kwargs)', params: '&ToolCall, Option<&Session>, &str, &AsyncTaskKwargs', paramsLinks: { ToolCall: 'type-tool-call', Session: 'type-session', AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' } }, returns: 'Result<Option<ToolExecutionEntry>, AbilityExecutionError>', returnsLinks: { ToolExecutionEntry: { id: 'type-duplex-mcp-tool-adapter', def: 'ToolExecutionEntry' }, AbilityExecutionError: 'type-ability-execution-error' }, desc: '（async）直驱流式执行（:172）：get_remote_agent 未命中或 is_streaming_enabled()=false → Ok(None)（调用方回退 Java 分发）；否则 parse + conversation_id 兜底 + _ojw_host_tool_call_id 注入 → 64 容量 mpsc + invoke_streaming，tokio::join! 同任务内 drain 进度帧（remote_a2a_progress_speak_bridge::forward 发布 UI 事件）→ flush_final_output_for_call → stringify_remote_result + format_tool_result_content → ToolMessage——函数级深析见 execute_remote_a2a_streaming() 页', descLinks: { execute_remote_a2a_streaming: 'fn-execute-remote-a2a-streaming', get_remote_agent: { id: 'fn-chain-register-remote-da', method: 'get_remote_agent' }, ToolMessage: 'type-tool-message', remote_a2a_progress_speak_bridge: 'fn-remote-a2a-progress-speak-bridge' } },
      { name: 'stringify_remote_result(map)', params: '&Map<String, Value>', returns: 'Value', desc: '结果 map 字符串化（:297）：镜像 Java ToolExecutionEntry 助手——结果 map 无 output/response 时整 map 字符串化' },
    ],
    defsTitle: '相关 Error 状态码',
    defs: [
      {
        name: '保留键 _ojw_host_tool_call_id',
        path: 'crates/openjiuwen-core/src/a2a/client/a2a_client_task_support.rs:56',
        desc: '保留请求键（常量 HOST_TOOL_CALL_ID_KEY），值 = SA 侧 tool_call_id——barge 多槽转发时让 mid-flight 进度帧精确落在宿主 UI 的对应工具卡槽位。注入 / 剥离规则：JVM AbilityManager 加到扁平宿主 inputs；rust 直驱路径在 execute_remote_a2a_streaming 防御性补注入（or_insert_with 不覆盖）；发送前 a2a_client_task_support 剥离——绝不泄漏到 A2A wire 的 message.metadata（测试 :609/624 背书）。_ojw_ 前缀 = openJiuwen 内部保留键约定。',
        code: 'pub const HOST_TOOL_CALL_ID_KEY: &str = "_ojw_host_tool_call_id";\n\n// 注入（remote_a2a_tool_executor.rs:216，防御性）\nobj.entry("_ojw_host_tool_call_id".to_string())\n    .or_insert_with(|| Value::String(id.to_string()));\n\n// 剥离（a2a_client_task_support.rs:114，发送前）\nstripped.remove(HOST_TOOL_CALL_ID_KEY);',
      },
      {
        name: '相关 Error 枚举值',
        path: 'crates/openjiuwen-core/src/common/exception.rs:71/90/91',
        desc: '远端 / Agent 执行相关的三个变体（约 270 变体全览见 StatusCode 页）：',
        descLinks: { StatusCode: 'type-status-code' },
        codeLinks: { AgentToolExecutionError: 'type-status-code', RemoteAgentExecutionTimeout: 'type-status-code', RemoteAgentExecutionError: 'type-status-code' },
        code: 'AgentToolExecutionError      → 120001 / "AGENT_TOOL_EXECUTION_ERROR"\n    文案模板："agent tool execution error, reason: {error_msg}"\n\nRemoteAgentExecutionTimeout  → 110100 / "REMOTE_AGENT_EXECUTION_TIMEOUT"\n    文案模板："remote agent \'{agent_id}\' execute exceed {timeout} seconds"\n\nRemoteAgentExecutionError    → 130300 / "REMOTE_AGENT_EXECUTION_ERROR"\n    文案模板："remote agent \'{agent_id}\' execute error, error=\'{reason}\'"',
      },
    ],
  },

  {
    id: 'type-ability-execution-error',
    module: '外部数据结构',
    name: 'AbilityExecutionError（能力执行统一错误）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/ability_execution_error.rs:32',
    highlight: true,
    top: 8,
    summary: '能力执行失败的统一错误：BaseError + 伴随 ToolMessage（镜像 Java AbilityExecutionError extends AgentError）。',
    detail: '能力执行失败的统一错误（镜像 Java com.openjiuwen.core.singleagent.AbilityExecutionError extends AgentError）：\n'
      + '1. 携带起源 ToolMessage，ReAct 循环可以在错误旁同时浮出工具响应；\n'
      + '2. 与 Java 的差异：rust 无 AgentError 基类（BaseError 是非穷尽 thiserror 枚举，加变体会逼改全库 match）——本类型是独立结构体包 BaseError + ToolMessage，Display / source 委托内层；\n'
      + '3. 边界桥：From<AbilityExecutionError> for BaseError（agent Result<_, BaseError> 边界可用 ?）；From<BaseError> for AbilityExecutionError（railed 工具执行器把泛化错误包上工具消息）。',
    detailLinks: { BaseError: 'type-base-error', ToolMessage: 'type-tool-message' },
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'inner', type: 'BaseError', typeLinks: { BaseError: 'type-base-error' }, desc: '包装的底层错误（java super(status, msg, null, cause, {...})）' },
      { name: 'tool_message', type: 'ToolMessage', typeLinks: { ToolMessage: 'type-tool-message' }, desc: '伴随失败发出的工具消息（java toolMessage）' },
    ],
    methods: [
      { name: 'new(status, msg, tool_message)', params: 'StatusCode, impl Into<String>, ToolMessage', paramsLinks: { StatusCode: 'type-status-code', ToolMessage: 'type-tool-message' }, returns: 'Self', desc: '状态 + 消息 + 工具消息构造（java 3 参 ctor，:42）' },
      { name: 'with_cause(status, msg, cause_msg, tool_message)', params: 'StatusCode, impl Into<String>, impl Into<String>, ToolMessage', paramsLinks: { StatusCode: 'type-status-code', ToolMessage: 'type-tool-message' }, returns: 'Self', desc: 'java 4 参 ctor（:53）：rust 无独立 cause 字段——cause_msg 折进 message（"msg: cause"），需结构化 cause 的直接构造内层 BaseError' },
      { name: 'from_base_error(error, tool_message)', params: 'BaseError, ToolMessage', paramsLinks: { BaseError: 'type-base-error', ToolMessage: 'type-tool-message' }, returns: 'Self', desc: '既有 BaseError 包上工具消息（:64）' },
      { name: 'tool_message()', params: '无', returns: '&ToolMessage', returnsLinks: { ToolMessage: 'type-tool-message' }, desc: '工具消息访问器（:74）——镜像 java getToolMessage()' },
      { name: 'inner()', params: '无', returns: '&BaseError', returnsLinks: { BaseError: 'type-base-error' }, desc: '内层错误借用（:80）' },
    ],
    java: {
      name: 'AbilityExecutionError（extends AgentError）',
      location: '能力执行失败路径（工具调用 / 远端 A2A）',
      def: 'openjiuwen_src/.../core/singleagent/AbilityExecutionError.java',
      note: 'rust 无 AgentError 基类，独立结构体包 BaseError + ToolMessage 并委托 Display/source；From 双向桥让 ? 与包装两种用法都与 Java 运行时异常面平齐。',
    },
  },

{
    id: 'type-a2a-capable-remote-agent',
    module: '外部接口',
    name: 'A2aCapableRemoteAgent（A2A 远端 agent 协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/remote_agent_access/remoteclient/a2a_capable_remote_agent.rs:33',
    summary: 'A2A 远端 agent trait：6 个方法全部无默认实现（register_remote_agent 的元素，StreamingRemoteAgent 实现）。',
    detail: 'A2A 远端 agent 协议（remote_agent_registry 的元素，StreamingRemoteAgent 实现）：\n'
      + '远端 DA 的统一协议面（调用 / 流式 / 取消 / 停止）。trait 声明 `A2aCapableRemoteAgent: Send + Sync`，6 个方法**全部无默认实现**——实现者必须逐个提供。',
    detailLinks: { StreamingRemoteAgent: 'type-streaming-remote-agent' },
    fresh: true,
    highlight: true,
    top: 21,
    request: [],
    response: [],
    methods: [
      { name: 'agent_id()', params: '无', returns: '&str', desc: '【无默认实现，必须提供】远端 agent 标识' },
      { name: 'is_streaming_enabled()', params: '无', returns: 'bool', desc: '【无默认实现，必须提供】是否流式能力' },
      { name: 'invoke(inputs, timeout_seconds)', params: 'HashMap<String, Value>, f64', returns: 'Result<RemoteInvokeResult, BaseError>', returnsLinks: { RemoteInvokeResult: { id: 'type-a2a-remote-client', def: 'RemoteInvokeResult' } }, desc: '【无默认实现，必须提供】（async）调用远端 agent；timeout_seconds 镜像 Java invoke(Map, Double timeoutSeconds)——0.0（Java null）选 client 默认超时' },
      { name: 'invoke_streaming(inputs, sink)', params: 'HashMap<String, Value>, futures::channel::mpsc::Sender<RemoteStreamFrame>', paramsLinks: { RemoteStreamFrame: { id: 'type-a2a-remote-client', def: 'RemoteStreamFrame' } }, returns: 'Result<RemoteInvokeResult, BaseError>', returnsLinks: { RemoteInvokeResult: { id: 'type-a2a-remote-client', def: 'RemoteInvokeResult' } }, desc: '【无默认实现，必须提供】（async）把帧流式送入 sink 直到完成/出错；返回终态结果 map' },
      { name: 'cancel_remote_task(task_id)', params: '&str', returns: 'Result<bool, BaseError>', desc: '【无默认实现，必须提供】（async）按 task id 取消远端任务——镜像 Java cancelRemoteTask(String taskId)：Ok(true) 取消被接受、Ok(false) 空白/未知 id' },
      { name: 'stop()', params: '无', returns: 'Result<(), BaseError>', desc: '【无默认实现，必须提供】（async）拆除传输/停止' },
    ],
    methodsNote: 'async fn 签名注意：-> Result<RemoteInvokeResult, BaseError> 标注的是 future 的 Output——调用表达式（如 agent.invoke_streaming(inputs, tx)）返回惰性 future（函数体未执行、tx 被 move 入内），await / join! 轮询完成后才得到 Result。',
    methodsNoteLinks: { RemoteInvokeResult: { id: 'type-a2a-remote-client', def: 'RemoteInvokeResult' } },
  },

  {
    id: 'type-agent-card-resolver',
    module: '外部接口',
    name: 'AgentCardResolver（agent 卡解析协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/a2a/client/discovery/card/agent_card_resolver.rs:19',
    highlight: true,
    top: 25,
    summary: '远端 A2A Agent Card 发现协议：异步接收逻辑 agent 名，返回未经反序列化的卡 JSON 字符串。',
    detail: 'AgentCardResolver 是发现层的最小异步 trait。调用方只依赖 get_agent_card(agent_name)，具体实现自行决定从 Well-Known HTTP、注册中心、配置文件或其他来源取得卡。trait 要求 Send + Sync，可作为共享 trait object 使用。\n\n'
      + '返回值是原始 JSON String，而不是 a2a SDK AgentCard 或 openjiuwen AgentCard；resolver 只负责“取得描述”，不会选择 JSONRPC endpoint、构造 A2aRemoteClient 或注册远端 Agent。调用方需要自行反序列化，并根据 supportedInterfaces 选择需要的 protocolBinding。\n\n'
      + 'agent_name 是给实现者的逻辑查找键，不保证每个实现都会使用。当前 WellKnownAgentCardResolver 根据 base_url 与路径定位唯一资源，因此明确忽略 agent_name；依赖 agent_name 做多 Agent 查询时应提供其他实现。错误统一为 BaseError，但具体状态码由实现决定。',
    detailLinks: {
      WellKnownAgentCardResolver: 'type-well-known-agent-card-resolver',
      'a2a SDK AgentCard': 'fn-a2a-build-card-from-json',
      'openjiuwen AgentCard': 'type-agent-card',
      A2aRemoteClient: 'type-a2a-remote-client',
      BaseError: 'type-base-error',
    },
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'get_agent_card(agent_name)', params: '&str', returns: 'Result<String, BaseError>', returnsLinks: { BaseError: 'type-base-error' }, desc: '异步取得原始 Agent Card JSON；agent_name 是否参与定位由具体 resolver 决定' },
    ],
    methodsNote: 'trait 本身没有 well_known() 工厂；对象安全要求下，Well-Known 快捷构造定义在具体类型 WellKnownAgentCardResolver 上。',
    methodsNoteLinks: { WellKnownAgentCardResolver: 'type-well-known-agent-card-resolver' },
    examples: [
      {
        text: '业务函数可以只接收 &dyn AgentCardResolver，而不绑定具体发现机制。取得的是原始 JSON，后续解析和 endpoint 选择不属于该 trait。',
        links: { AgentCardResolver: 'type-agent-card-resolver', WellKnownAgentCardResolver: 'type-well-known-agent-card-resolver' },
        code: 'use openjiuwen_core::a2a::client::discovery::card::AgentCardResolver;\n\nasync fn load_card(\n    resolver: &dyn AgentCardResolver,\n    agent_name: &str,\n) -> Result<String, openjiuwen_core::common::exception::BaseError> {\n    resolver.get_agent_card(agent_name).await\n}',
      },
    ],
  },

  {
    id: 'type-well-known-agent-card-resolver',
    module: '外部接口',
    name: 'WellKnownAgentCardResolver（Well-Known 卡解析器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/a2a/client/discovery/card/well_known_agent_card_resolver.rs:33',
    highlight: true,
    top: 26,
    summary: 'AgentCardResolver 的 HTTP Well-Known 实现：按 base URL 与相对路径 GET 原始 Agent Card JSON，并支持认证 header、TLS 校验及自定义 CA。',
    detail: 'WellKnownAgentCardResolver 通过 HTTP GET 发现远端 A2A Agent Card。well_known(base_url) 是快捷构造：只设置 base_url，其余使用默认值；builder() 允许覆盖相对路径、认证 headers、TLS 校验和 CA 文件。两种构造都不会发网络请求，真正请求发生在 get_agent_card()。\n\n'
      + 'URL 规则：base_url 末尾有一个 / 时先去掉；relative_card_path 为 None、空白时使用 /.well-known/agent-card.json，非空路径没有前导 / 时自动补上。Builder::build 不验证 base_url；get_agent_card 时才拒绝空白地址。当前 Well-Known 实现按 URL 定位资源，传入的 agent_name 被忽略。\n\n'
      + '请求固定使用 30 秒 timeout，并要求 HTTP 状态恰好为 200 OK；成功后原样返回 response body，不验证它是不是合法 JSON，也不解析 Agent Card schema。非 200、reqwest client 构造失败、请求失败或正文读取失败返回 SysOperationError；空 base_url 返回 ParamError。底层 fetch_well_known_agent_card(_with_tls) 函数另有 timeout_secs 参数，但 resolver 的 get_agent_card 固定传 0，从而选择 30 秒默认值。\n\n'
      + 'auth_headers 应为 JSON object<string,string>；不是 object、value 非字符串、header name/value 非法的项会被忽略。HTTPS 下 verify_ssl=true 使用系统根，并可从通过 SAFE_CERT_DIR 校验的 ssl_cert PEM 追加根证书；false 接受无效证书。HTTP 地址不应用 TLS 配置。',
    detailLinks: {
      AgentCardResolver: 'type-agent-card-resolver',
      'A2A Agent Card': 'fn-a2a-build-card-from-json',
      BaseError: 'type-base-error',
    },
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'base_url', type: 'String', desc: '远端服务基地址；build 时可为空，发起请求时空白值报 ParamError' },
      { name: 'agent_card_path', type: 'Option<String>', desc: '相对卡路径；None 或空白回退 /.well-known/agent-card.json' },
      { name: 'auth_headers', type: 'Option<serde_json::Value>', desc: '发现请求的可选 headers；只采用 object 中合法的字符串键值' },
      { name: 'verify_ssl', type: 'bool', desc: 'HTTPS 证书校验开关；builder 默认 true' },
      { name: 'ssl_cert', type: 'Option<String>', desc: '额外 CA PEM 文件路径；仅 HTTPS 且 verify_ssl=true 时尝试加载' },
    ],
    methodsGroups: [
      {
        title: 'impl AgentCardResolver for WellKnownAgentCardResolver（trait 实现）',
        rows: [
          { name: 'get_agent_card(agent_name)', params: '&str', returns: 'Result<String, BaseError>', returnsLinks: { BaseError: 'type-base-error' }, desc: '（async）AgentCardResolver trait 实现，执行 GET 并返回原始正文（:58）：忽略 agent_name——Well-Known 按 URL 定位（镜像 SDK A2ACardResolver 无名字）；固定 30s 超时（传 0 → 默认值）；不校验返回体是否为合法 JSON', descLinks: { AgentCardResolver: 'type-agent-card-resolver' } },
        ],
      },
      {
        title: 'impl WellKnownAgentCardResolver（固有方法）',
        rows: [
          { name: 'well_known(base_url)', params: 'impl Into<String>', returns: 'Self', desc: '快捷构造（:44）：等价于 builder().base_url(base_url).build()——默认路径、无 header、verify_ssl=true、无自定义 CA；镜像 Java AgentCardResolver.wellKnown（工厂放具体实现上以保持 trait object-safe）' },
          { name: 'builder()', params: '无', returns: 'Builder', desc: 'Builder 构造入口（:51）：Builder::default()——镜像 Java builder()' },
        ],
      },
      {
        title: 'impl Builder',
        rows: [
          { name: 'default()', params: '无', returns: 'Builder', desc: 'Default 实现（:83）：base_url 空、agent_card_path / auth_headers / ssl_cert 为 None、verify_ssl=true（Java 无 remoteClientConfig 默认校验 TLS）' },
          { name: 'base_url(base_url)', params: 'impl Into<String>', returns: 'Builder', desc: 'setter（:97）：服务基地址' },
          { name: 'relative_card_path(agent_card_path)', params: 'Option<String>', returns: 'Builder', desc: 'setter（:104）：相对卡路径，None / 空白在 fetch 时回退默认路径——镜像 Java relativeCardPath' },
          { name: 'auth_headers(auth_headers)', params: 'Option<serde_json::Value>', returns: 'Builder', desc: 'setter（:111）：认证 headers（wire 上为 JSON object）——镜像 Java authHeaders' },
          { name: 'verify_ssl(verify_ssl)', params: 'bool', returns: 'Builder', desc: 'setter（:117）：HTTPS 证书校验开关——rust twin of Java remoteClientConfig TLS 分支' },
          { name: 'ssl_cert(ssl_cert)', params: 'Option<String>', returns: 'Builder', desc: 'setter（:122）：自定义 CA PEM 文件路径' },
          { name: 'build()', params: 'builder self', returns: 'WellKnownAgentCardResolver', desc: '组 resolver（:127）：不校验 URL、不读证书、不发请求' },
        ],
      },
      {
        title: '其他辅助函数',
        rows: [
          { name: 'DEFAULT_AGENT_CARD_PATH / DEFAULT_TIMEOUT_SECS', params: '常量', returns: '&str / u64', desc: '"/.well-known/agent-card.json" / 30（镜像 Java 同名常量，:23 / :26）' },
          { name: 'fetch_well_known_agent_card(base_url, path, auth_headers, timeout_secs)', params: '&str, Option<&str>, Option<&Value>, u64', returns: 'Result<String, BaseError>', returnsLinks: { BaseError: 'type-base-error' }, desc: '（async）历史无 TLS 参数签名（:155）→ 转 _with_tls(base_url, path, auth_headers, timeout_secs, true, None)' },
          { name: 'fetch_well_known_agent_card_with_tls(base_url, path, auth_headers, timeout_secs, verify_ssl, ssl_cert)', params: '&str, Option<&str>, Option<&Value>, u64, bool, Option<&str>', returns: 'Result<String, BaseError>', returnsLinks: { BaseError: 'type-base-error' }, desc: '（async）全参数 fetch（:170）：空白 base_url → ParamError；path 空白回退默认路径；timeout 0 → 30s；configure_http_client_ssl 应用 TLS（HTTP 地址 no-op）；auth headers 只采 object 内合法字符串键值（非法项跳过）；非 200 → SysOperationError；返回原始 body 文本（不校验 JSON）' },
          { name: 'build_url(base_url, path)', params: '&str, &str', returns: 'String', desc: '【私有】拼 URL（:246）：base 去一个尾斜杠 + path 强制前导 /（Java base + (startsWith("/") ? path : "/" + path)）' },
        ],
      },
    ],
    defsTitle: '默认值与请求规则',
    defs: [
      {
        name: '默认构造',
        path: 'crates/openjiuwen-core/src/a2a/client/discovery/card/well_known_agent_card_resolver.rs:83',
        desc: 'well_known 只覆盖 base_url，其他值来自 Builder::default。',
        code: 'base_url       = 调用方传入\nagent_card_path = None → /.well-known/agent-card.json\nauth_headers    = None\nverify_ssl      = true\nssl_cert        = None\ntimeout          = 30 秒（get_agent_card 固定）',
      },
      {
        name: 'URL 拼接',
        path: 'crates/openjiuwen-core/src/a2a/client/discovery/card/well_known_agent_card_resolver.rs:244',
        desc: '实现只去掉 base_url 最末的一个斜杠，并保证 path 以斜杠开头。',
        code: 'https://host/ + /.well-known/agent-card.json\n  → https://host/.well-known/agent-card.json\n\nhttps://host + custom/card.json\n  → https://host/custom/card.json',
      },
    ],
    examples: [
      {
        text: '默认 Well-Known 发现只需要 base URL。返回的是原始 JSON；示例随后自行反序列化，resolver 不负责选择 JSONRPC endpoint。',
        links: { AgentCardResolver: 'type-agent-card-resolver', A2aRemoteClient: 'type-a2a-remote-client' },
        code: 'use openjiuwen_core::a2a::client::discovery::card::{\n    AgentCardResolver,\n    well_known_agent_card_resolver::WellKnownAgentCardResolver,\n};\n\nlet resolver = WellKnownAgentCardResolver::well_known(\n    "https://navigation.example.com",\n);\nlet raw = resolver\n    .get_agent_card("navigation-agent")\n    .await?;\nlet card_json: serde_json::Value = serde_json::from_str(&raw)?;',
      },
      {
        text: '需要认证或私有 CA 时使用 builder。headers 中只有字符串 value 会实际发送；ssl_cert 是受安全目录约束的本地 PEM 路径。',
        links: { Builder: 'type-well-known-agent-card-resolver' },
        code: 'use openjiuwen_core::a2a::client::discovery::card::well_known_agent_card_resolver::WellKnownAgentCardResolver;\nuse serde_json::json;\n\nlet resolver = WellKnownAgentCardResolver::builder()\n    .base_url("https://navigation.internal")\n    .relative_card_path(Some("a2a/card.json".to_string()))\n    .auth_headers(Some(json!({\n        "Authorization": "Bearer ${TOKEN}"\n    })))\n    .verify_ssl(true)\n    .ssl_cert(Some("/safe/certs/internal-ca.pem".to_string()))\n    .build();',
      },
    ],
  },

  {
    id: 'type-rust-a2a-executor',
    module: '内部类',
    name: 'RustA2aExecutor（A2A 执行器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/a2a/server/openjiuwen_a2a_agent_executor.rs:71',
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
      settle_duplex_stream_end: { id: 'type-runner-a2a-agent-handler', method: 'settle_duplex_stream_end' },
    },
    fresh: true,
    highlight: true,
    top: 16,
    request: [],
    response: [],
    fields: [
      { name: 'agent_id', type: 'String', desc: '注册表解析键（controller → duplex → react 三表顺序查找）' },
    ],
    methods: [
      { name: 'new(agent_id)', params: 'impl Into<String>', returns: 'Self', desc: '构造：仅持 agent_id，解析在 execute 时按注册表查找' },
      { name: 'execute(ctx)', nameLinks: { 'execute(ctx)': { id: 'type-rust-a2a-executor', ex: 'exec-step1' } }, params: 'ExecutorContext', paramsLinks: { ExecutorContext: { id: 'type-a2a-lf-sdk', def: 'ExecutorContext' } }, returns: "BoxStream<'static, Result<StreamResponse, A2AError>>", returnsLinks: { StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' }, A2AError: { id: 'type-a2a-lf-sdk', def: 'A2AError' } }, desc: 'AgentExecutor 实现：A2aRequestContext::from_executor_context 建上下文 → message_to_inputs → log_assembled_sa_to_da + timing span → emit Working status_update → 登记 worker 到 A2aTaskExecutionRegistry（cancel 可 abort）→ spawn drive_agent 经 mpsc 流回——方法名可点跳下方详解', descLinks: { AgentExecutor: { id: 'type-a2a-lf-sdk', def: 'AgentExecutor' }, A2aRequestContext: 'type-a2a-request-context', A2aTaskExecutionRegistry: 'type-a2a-task-execution-registry' } },
      { name: 'cancel(ctx)', params: 'ExecutorContext', paramsLinks: { ExecutorContext: { id: 'type-a2a-lf-sdk', def: 'ExecutorContext' } }, returns: "BoxStream<'static, Result<StreamResponse, A2AError>>", returnsLinks: { StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' }, A2AError: { id: 'type-a2a-lf-sdk', def: 'A2AError' } }, desc: 'AgentExecutor 实现：A2aTaskExecutionRegistry.cancel abort in-flight worker，回报 Task(Canceled)', descLinks: { AgentExecutor: { id: 'type-a2a-lf-sdk', def: 'AgentExecutor' }, A2aTaskExecutionRegistry: 'type-a2a-task-execution-registry', Task: { id: 'type-a2a-lf-sdk', def: 'Task' } } },
      { name: 'drive_agent(agent_id, inputs, request_ctx, tx)', params: '&str, Value, &A2aRequestContext, mpsc::Sender<...>', paramsLinks: { A2aRequestContext: 'type-a2a-request-context' }, returns: 'Result<(), BaseError>', desc: '【私有】三注册表顺序解析：controller（InputEvent + controller().stream + map_controller_chunk）→ duplex（drive_duplex_react_agent）→ react（react_loop_stream + map_react_schema）；全未命中报 SysOperationError "Agent {} not found in any registry"', descLinks: { drive_duplex_react_agent: { id: 'type-runner-a2a-agent-handler', method: 'drive_duplex_react_agent' }, map_controller_chunk: { id: 'fn-a2a-stream-mapper', method: 'map_controller_chunk' }, map_react_schema: { id: 'fn-a2a-stream-mapper', method: 'map_react_schema' } } },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'try_send',
        path: 'tokio::sync::mpsc::Sender（tokio 三方类型方法，非本仓）',
        desc: '非阻塞投递：channel 未满必成、满则返回 TrySendError 丢弃——④ 用它发 Working 首事件，execute 自身永不 await（背压只约束 worker 侧 drive_agent 的 send().await）。\n\n通道类型：mpsc::channel::<Result<StreamResponse, A2AError>>(64) → tx 为 Sender<Result<StreamResponse, A2AError>>（move 进 drive_agent spawn）、rx 为 Receiver<Result<StreamResponse, A2AError>>（经 ReceiverStream 折成 BoxStream 返回）；每帧 = Ok(StreamResponse) / Err(A2AError)。',
        descLinks: { StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' }, A2AError: { id: 'type-a2a-lf-sdk', def: 'A2AError' }, ReceiverStream: { id: 'type-rust-a2a-executor', def: 'ReceiverStream' }, BoxStream: { id: 'type-rust-a2a-executor', def: 'BoxStream' } },
        code: 'let (tx, rx) = mpsc::channel::<Result<StreamResponse, A2AError>>(64);\nlet _ = tx.try_send(Ok(status_update(TaskState::Working, &task_id, &context_id))); // 满则丢弃',
      },
      {
        name: 'ReceiverStream',
        path: 'tokio_stream::wrappers::ReceiverStream（tokio-stream 三方类型，非本仓）',
        desc: '把 tokio mpsc::Receiver 折成 Stream 的包装——execute 末尾 ReceiverStream::new(rx) 把 A2A 事件接收端变成可拉取的流，再 Box::pin 折成 BoxStream 返回给 LF server。',
        code: 'let rx: mpsc::Receiver<Result<StreamResponse, A2AError>> = ...;\nBox::pin(ReceiverStream::new(rx))  // → BoxStream，AgentExecutor::execute 返回',
      },
      {
        name: 'BoxStream',
        path: 'futures::stream::BoxStream（futures 三方类型，非本仓）',
        desc: 'Pin<Box<dyn Stream<Item = T> + Send>> 别名——AgentExecutor::execute / cancel 的返回流把手（BoxStream<\'static, Result<StreamResponse, A2AError>>）。execute 用 Box::pin 包装 ReceiverStream 得到，LF server 以 BoxStream 拉事件。',
        code: "pub type BoxStream<'a, T> = Pin<Box<dyn Stream<Item = T> + Send + 'a>>;\n// 本页用法：BoxStream<'static, Result<StreamResponse, A2AError>>",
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
        text: '**⑤ 后台驱动 + registry 登记（:144-156）**：spawn drive_agent 后台驱动（三注册表解析——controller / duplex（drive_duplex_react_agent）/ react，结果经 mpsc 流回）。worker 拿的是 JoinHandle<Result<(), BaseError>>——spawn 返回的任务把手，不是 drive_agent 的返回值；worker.abort_handle() 仅摘取 AbortHandle 句柄交给 A2aTaskExecutionRegistry（纯取值、零副作用），真正 abort 发生在 registry.cancel 里按句柄执行（镜像 Java worker 线程 interrupt）；worker.await 得到双层 Result，外层 JoinError::is_cancelled 即"被取消"信号。',
        links: { A2aTaskExecutionRegistry: 'type-a2a-task-execution-registry', drive_agent: { id: 'type-rust-a2a-executor', method: 'drive_agent' }, drive_duplex_react_agent: { id: 'type-runner-a2a-agent-handler', method: 'drive_duplex_react_agent' } },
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
    id: 'type-runner-a2a-agent-handler',
    module: '内部类',
    name: 'RunnerA2aAgentHandler（duplex A2A handler）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/a2a/server/runner_a2a_agent_handler.rs:35',
    summary: 'A2aAgentHandler 的 duplex 实现：invoke / stream 都归结为 drive_duplex_react_agent 驱动同一条 duplex 流。',
    detail: 'A2aAgentHandler 的 duplex 实现（runner_a2a_agent_handler.rs:34）：\n'
      + '1. invoke（阻塞式）与 stream 两条入口都归结为 drive_duplex_react_agent 驱动同一条 duplex 流；\n'
      + '2. cancel 经 A2aTaskExecutionRegistry.cancel abort 登记的 drive 任务（镜像 Java worker 线程 interrupt）；\n'
      + '3. deferred handoff 三件套透传 DeferredA2aHandoffSettle（has_pending / await / rearm）。\n\n'
      + '同文件 5 个自由函数（drive_duplex_react_agent / settle_duplex_stream_end / is_settling_complete_type / is_deferred_input_required_type / meta_message_of）见下方"相关函数"表，drive 与 settle 的分步详解见示例。',
    detailLinks: { A2aAgentHandler: 'type-a2a-agent-handler', A2aTaskExecutionRegistry: 'type-a2a-task-execution-registry', DeferredA2aHandoffSettle: 'type-deferred-a2a-handoff-settle', drive_duplex_react_agent: { id: 'type-runner-a2a-agent-handler', method: 'drive_duplex_react_agent' }, settle_duplex_stream_end: { id: 'type-runner-a2a-agent-handler', method: 'settle_duplex_stream_end' }, meta_message_of: { id: 'type-runner-a2a-agent-handler', method: 'meta_message_of' } },
    fresh: true,
    highlight: true,
    top: 15,
    request: [],
    response: [],
    fields: [
      { name: 'agent_id', type: 'String', desc: '注册表解析键（duplex 表）' },
      { name: 'agent_name', type: 'String', desc: 'agent 名（new 默认取 agent_id；new_with_card 的 None 回退 agent_id）' },
      { name: 'agent_description', type: 'String', desc: 'agent 描述（默认空）' },
    ],
    methods: [
      { name: 'new(agent_id)', params: 'impl Into<String>', returns: 'Self', desc: '构造（:43）：name 默认取 agent_id、description 空——镜像 Java 单参构造' },
      { name: 'new_with_card(agent_id, agent_name, agent_description)', params: 'impl Into<String>, Option<String>, Option<String>', returns: 'Self', desc: '构造（:54）：name None 回退 agent_id；description None 取空' },
      { name: 'get_agent_name()', params: '无', returns: 'String', desc: 'A2aAgentHandler 实现（:71）：agent_name 克隆', descLinks: { A2aAgentHandler: 'type-a2a-agent-handler' } },
      { name: 'get_agent_description()', params: '无', returns: 'String', desc: 'A2aAgentHandler 实现（:75）：agent_description 克隆', descLinks: { A2aAgentHandler: 'type-a2a-agent-handler' } },
      { name: 'invoke(inputs, context)', params: 'Value, &A2aRequestContext', paramsLinks: { A2aRequestContext: 'type-a2a-request-context' }, returns: 'Result<Value, BaseError>', desc: 'A2aAgentHandler 实现（:79）：阻塞式——mpsc(8) 驱动同一条 duplex 流到完成，收集终态 Task message parts 文本，返回 {"response": terminal}（Java 非 map fallback key；Java 的 Runner.runAgent 阻塞调用无 rust 双生，本仓以流收口）', descLinks: { A2aAgentHandler: 'type-a2a-agent-handler' } },
      { name: 'stream(inputs, context, tx)', params: 'Value, &A2aRequestContext, mpsc::Sender<Result<StreamResponse, A2AError>>', paramsLinks: { A2aRequestContext: 'type-a2a-request-context', StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' }, A2AError: { id: 'type-a2a-lf-sdk', def: 'A2AError' } }, returns: 'Result<(), BaseError>', desc: 'A2aAgentHandler 实现（:100）：get_duplex_react_agent 查表 → drive_duplex_react_agent；未注册报 SysOperationError "Agent {} not found in duplex registry"', descLinks: { A2aAgentHandler: 'type-a2a-agent-handler', get_duplex_react_agent: { id: 'fn-chain-publish-a2a', method: 'get_duplex_react_agent' }, drive_duplex_react_agent: { id: 'type-runner-a2a-agent-handler', method: 'drive_duplex_react_agent' } } },
      { name: 'cancel(task_id)', params: '&str', returns: '()', desc: 'A2aAgentHandler 实现（:115）：A2aTaskExecutionRegistry.cancel(task_id)——abort 登记的 drive 任务', descLinks: { A2aAgentHandler: 'type-a2a-agent-handler', A2aTaskExecutionRegistry: 'type-a2a-task-execution-registry' } },
      { name: 'has_pending_deferred_handoff(a2a_task_id)', params: '&str', returns: 'bool', desc: 'A2aAgentHandler 实现（:122）：deferred_a2a_settle::has_pending 透传', descLinks: { A2aAgentHandler: 'type-a2a-agent-handler' } },
      { name: 'await_deferred_handoff(a2a_task_id, timeout)', params: '&str, Duration', returns: 'Option<Value>', desc: 'A2aAgentHandler 实现（:126）：await_result 透传', descLinks: { A2aAgentHandler: 'type-a2a-agent-handler' } },
      { name: 'rearm_deferred_handoff(a2a_task_id)', params: '&str', returns: '()', desc: 'A2aAgentHandler 实现（:134）：镜像 Java rearmDeferredHandoff → register；返回 receiver 丢弃（await_result 每次新订阅）', descLinks: { A2aAgentHandler: 'type-a2a-agent-handler' } },
    ],
    methodsGroups: [
      {
        title: '相关函数（同文件自由函数）',
        rows: [
          { name: 'drive_duplex_react_agent(arc, inputs, agent_id, request_ctx, tx)', nameLinks: { 'drive_duplex_react_agent(arc, inputs, agent_id, request_ctx, tx)': { id: 'type-runner-a2a-agent-handler', ex: 'duplex-drive-steps' } }, params: 'Arc<DuplexReActAgent>, Value, &str, &A2aRequestContext, mpsc::Sender<...>', paramsLinks: { DuplexReActAgent: 'type-duplex-react-agent', A2aRequestContext: 'type-a2a-request-context' }, returns: 'Result<(), BaseError>', desc: '【核心】duplex A2A 驱动（:141）：分步详解见示例 ①-⑦' },
          { name: 'settle_duplex_stream_end(tx, task_id, context_id, accumulated)', nameLinks: { 'settle_duplex_stream_end(tx, task_id, context_id, accumulated)': { id: 'type-runner-a2a-agent-handler', ex: 'duplex-settle-steps' } }, params: '&mpsc::Sender<...>, &str, &str, &str', returns: '()', desc: '流结束收尾（:268）：无 pending 槽 → da skip await 直接合成 COMPLETE；有槽 → while has_pending await_result（delegation_progress → rearm 继续等；input_required → meta_message_of 取 _meta.message 优先 → requiresInput；answer/error/interrupted → settle body（output/response/accumulated 优先级）+ error 判定 → 终态 Task；tx 断则停）；分步详解见示例', descLinks: { meta_message_of: { id: 'type-runner-a2a-agent-handler', method: 'meta_message_of' } } },
          { name: 'is_settling_complete_type(result_type)', params: '&Value', returns: 'bool', desc: '结算类型判定（:437）：answer / error / interrupted（trim + 忽略大小写）——镜像 Java isSettlingCompleteType' },
          { name: 'is_deferred_input_required_type(result_type)', params: '&Value', returns: 'bool', desc: '挂起类型判定（:451）：input_required / tool_call_gated——镜像 Java isInputRequiredType（含 gated）' },
          { name: 'meta_message_of(settled)', params: '&Value', returns: 'Option<String>', desc: '【私有】取结算载荷 _meta.message（trim 非空）——deferred handoff 把原始 input_required prompt 放在 _meta.message，选呈现文本时优先于 output/response' },
        ],
      },
    ],
    examples: [
      {
        exId: 'duplex-drive-steps',
        text: '**drive_duplex_react_agent 详解（:141）**\n'
          + '① llm_streaming 检查（:152）：runtime_config().is_llm_streaming() 决定 mid-flight llm_output 是否逐 token 成 artifact——false 时 answer/POI 块在流尾扎堆（warn 提示）；\n'
          + '② with_deferred_a2a_task_id（:163）：把 a2a task_id 打进 inputs 元数据（METADATA_EVENT_DEFERRED_A2A_TASK_ID），react 轮据此绑定 U*d 结算；\n'
          + '③ deviceId 检查（:164-179）：inputs 带 deviceId 时 Context Hub 按 scope 工作；缺失仅 warn（Context Hub 可能 fail-closed，但不阻断执行）；\n'
          + '④ 刻意不 register settle 槽（:185-202）：Java gold handleStream 只 bindA2aTaskId + withDeferredA2aTaskId、从不开槽——pending 槽是"将来会 complete"的承诺，只有三条路径有权开（publishStagingAsBackgroundCompletion 真发了 U*d / InFlightLocalToolInterruptRail hadPlaceholder=true / MCP async-task rails）。无条件注册曾造成幻影槽：本地工具早于 barge 扫描完成时（hadPlaceholder=false），Java 走 da skip await 立即结算、POI 直达 SA；rust 却进 da await begin 干等 600s 超时，中断结果回不到 navi 栏、placeholder 扫描反复复活重复盒子；\n'
          + '⑤ 会话与流（:203-207）：create_agent_session(context_id, agent_id) + stream_via_controller(inputs, session, Some([Output]))——远程 DA 路径 agent-events 关（Java 明文禁止：开则 AgentStreamEvent 泄进 A2A artifact）；\n'
          + '⑥ bind_a2a_task_id 驱动循环（:209 起）：llm_output 帧累积 answer；map_controller_chunk 逐帧映射；结算文本以 settle chunk 自身 output/response 优先（accumulated 仅 fallback——accumulated 曾把 superseded 旧轮 token 流混进真结算正文）；终态 Task 出现即 break；\n'
          + '⑦ 流结束收尾：循环 Ok(None) 退出（轮终 TASK_COMPLETION chunk 结束并行流，见 RustA2aExecutor 页功能介绍第 6 条）→ settle_duplex_stream_end——无 pending 槽则直接合成 COMPLETE（completeFromNonSettlingStreamEnd 镜像），有槽则 await U*d 结算（delegation_progress 循环 rearm，仅 answer / error / interrupted / InputRequired 才 Complete）。',
        links: { DuplexReActAgent: 'type-duplex-react-agent', RustA2aExecutor: 'type-rust-a2a-executor', settle_duplex_stream_end: { id: 'type-runner-a2a-agent-handler', method: 'settle_duplex_stream_end' }, create_agent_session: { id: 'type-session', method: 'create_agent_session' }, stream_via_controller: 'fn-duplex-react-agent-stream', AgentStreamEvent: 'type-agent-stream-event', map_controller_chunk: { id: 'fn-a2a-stream-mapper', method: 'map_controller_chunk' } },
        code: '// runner_a2a_agent_handler.rs:141\npub(crate) async fn drive_duplex_react_agent(\n    arc: Arc<DuplexReActAgent>, inputs: Value, agent_id: &str,\n    request_ctx: &A2aRequestContext, tx: mpsc::Sender<...>,\n) -> Result<(), BaseError> {\n    let inputs = with_deferred_a2a_task_id(inputs, task_id);   // ② 打 deferred 标记\n    // ④ 刻意不 register settle 槽——Java gold 只 bind，不开槽\n    let session = create_agent_session(Some(context_id), Some(agent_id));\n    let mut stream = arc\n        .stream_via_controller(inputs, &session, Some(vec![StreamMode::Output]))  // ⑤ agent-events off\n        .await?;\n    deferred_a2a_settle::bind_a2a_task_id(Some(task_id), async {\n        loop {\n            let chunk = stream.next().await?;                    // ⑥ 逐帧映射\n            if chunk.type_ == "llm_output" { answer.push_str(delta); }\n            let mapped = map_controller_chunk(&chunk, task_id, context_id);\n            attach_terminal_message(...);                        // output/response 优先\n            for resp in mapped { tx.send(Ok(resp)).await; }      // 终态 Task → break\n        }\n        if !sent_terminal { settle_duplex_stream_end(...).await; }  // ⑦ 收尾：U*d 槽 / 合成 COMPLETE\n        Ok(())\n    }).await\n}',
      },
      {
        exId: 'duplex-settle-steps',
        text: '**settle_duplex_stream_end 详解（:268）**\n'
          + '① 无 pending 槽：da skip await（no pending slot）——直接走合成 COMPLETE（Java completeFromNonSettlingStreamEnd 镜像，accumulated 文本 + lastMetadata 收口）；\n'
          + '② 有槽：resolve_deferred_handoff_timeout_seconds 取超时（默认 600s）→ da await begin；\n'
          + '③ 循环体：while has_pending → await_result(timeout)——delegation_progress 到达：非空文本经 artifact_update 推送后 rearm 槽继续等（Java 同款 progress rearm）；\n'
          + '④ input_required（含 tool_call_gated）：meta_message_of 取 _meta.message 优先（原始 prompt），回退 output/response，空则 INPUT_REQUIRED_FALLBACK_PROMPT——emit requiresInput 后 return（Java emitter.requiresInput）；\n'
          + '⑤ answer / error / interrupted：settle body = 文本优先 output/response、空则 accumulated；error 判定走 settled.get("error")（Java settleCompleteMetadata 同款）——emit 终态 Task 后 return；\n'
          + '⑥ 全程 tx.send().is_err() 即停（接收端弃流，不再灌死信 channel）。',
        links: { DeferredA2aHandoffSettle: 'type-deferred-a2a-handoff-settle', meta_message_of: { id: 'type-runner-a2a-agent-handler', method: 'meta_message_of' } },
        code: '// runner_a2a_agent_handler.rs:268\npub(crate) async fn settle_duplex_stream_end(\n    tx: &mpsc::Sender<...>, task_id: &str, context_id: &str, accumulated: &str,\n) {\n    if !deferred_a2a_settle::has_pending(task_id) { /* ① skip await → 合成 COMPLETE */ }\n    let timeout = Duration::from_secs(deferred_a2a_settle::resolve_deferred_handoff_timeout_seconds());\n    while deferred_a2a_settle::has_pending(task_id) {\n        let Some(settled) = deferred_a2a_settle::await_result(task_id, timeout).await else { /* 超时/空 */ };\n        let result_type = settled.get("result_type");\n        if is_delegation_progress_type(Some(&result_type)) {\n            /* ③ 推 progress + rearm 继续等 */\n        }\n        if is_deferred_input_required_type(&result_type) {\n            let prompt = meta_message_of(&settled).or(output).or(response)\n                .unwrap_or(INPUT_REQUIRED_FALLBACK_PROMPT);\n            /* ④ emit requiresInput → return */\n        }\n        if !is_settling_complete_type(&result_type) { /* 忽略非结算 */ }\n        /* ⑤ output/response 优先、accumulated fallback、error 判定 → 终态 Task */\n    }\n}',
      },
    ],
  },

  {
    id: 'type-host-delegation-rail',
    module: '内部类',
    name: 'HostDelegationRail（Host 委派 rail）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/delegation/remote_agent_delegation_rail.rs:105',
    summary: 'Host 侧远端委派生命周期 rail：在工具正文前后维护 sticky conversation、in-flight/pending 状态与后台完成交接。',
    detail: 'HostDelegationRail 是零字段单元结构体，实现 AgentRail，priority 固定为 22。它通常由 DuplexDelegationRails 在 DuplexReActAgent 配置阶段自动安装，不是 A2A transport，也不负责发起网络请求。真正的 Rust A2A 直连由 execute_remote_a2a_streaming 完成。\n\n'
      + 'before_tool_call 只处理远端 agent 工具：从 AgentCallbackContext 反序列化 ToolCallInputsWithMeta，并把 SessionRef 受控下转为 AgentSessionApi。正常轮次会移除 resume 参数、生成或复用稳定的子 conversation_id、处理同 agent 与跨 agent 的 pending 委派、登记 InFlightDelegation；如果参数被改写，通过 rail_writeback 同时回写 tool_args 与嵌套 tool_call.arguments。后台完成轮次则只注入稳定的子 conversation_id，避免再次建立普通委派。\n\n'
      + 'after_tool_call 会同时检查 registry 标志和模型上下文中的合成 placeholder，再根据工具结果计算 AfterToolCallOutcome：普通完成、保存 input_required pending、清除 pending、placeholder 后发布后台完成、只做 handoff，或提交 MCP cancelled 进度。副作用包括完成 in-flight 条目、抑制原工具结果、请求当前 ReAct 轮 force-finish，以及把完成事件发布回宿主。\n\n'
      + '重要边界：HostDelegationRail 包围工具执行并维护状态，但不会调用 execute_remote_a2a_streaming。二者由 DuplexMcpToolAdapter / rail 执行框架串在同一个工具调用生命周期中。',
    detailLinks: {
      AgentRail: 'type-agent-rail',
      DuplexDelegationRails: 'type-duplex-delegation-rails',
      DuplexReActAgent: 'type-duplex-react-agent',
      execute_remote_a2a_streaming: 'fn-execute-remote-a2a-streaming',
      AgentCallbackContext: 'type-agent-callback-context',
      ToolCallInputsWithMeta: 'type-tool-call-inputs-with-meta',
      SessionRef: 'type-session',
      AgentSessionApi: 'type-agent-session-api',
      DuplexMcpToolAdapter: 'type-duplex-mcp-tool-adapter',
      ReAct: 'type-react-loop',
    },
    fresh: true,
    request: [],
    response: [],
    methodsTitle: 'AgentRail 实现',
    methods: [
      { name: 'priority()', params: '无', returns: 'i32', desc: '固定返回 22；AgentCallbackManager 按数值从高到低调度 rail hook', descLinks: { AgentCallbackManager: 'type-agent-callback-manager' } },
      { name: 'before_tool_call(ctx)', params: '&AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '()', desc: '识别远端 agent 工具，改写 sticky conversation_id，协调旧 pending 委派，并注册本次 in-flight 条目；非远端工具、无法解析输入或无法取得 AgentSessionApi 时直接 no-op', descLinks: { AgentSessionApi: 'type-agent-session-api' } },
      { name: 'after_tool_call(ctx)', params: '&AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '()', desc: '结合工具结果、placeholder、pending 与后台完成开关结算委派；必要时发布后台事件、抑制原结果并请求 force-finish' },
    ],
    defsTitle: '关键状态',
    defs: [
      {
        name: 'conversation_id 与 pending',
        path: 'crates/openjiuwen-core/src/duplexagent/delegation/remote_agent_delegation_rail.rs:153',
        desc: '同一远端 agent 的后续调用复用 pending 记录里的 child conversation_id，以延续远端对话；切换到另一个远端 agent 时取消并清除旧 pending。这里不会把旧 a2a task_id 注入新调用。',
        code: '同 agent pending  → 复用 child conversation_id\n跨 agent pending  → 尝试取消旧远端 task + 清除 pending\n无 pending          → 按 session_id + tool_name 生成 child id',
      },
      {
        name: 'AfterToolCallOutcome',
        path: 'crates/openjiuwen-core/src/duplexagent/delegation/remote_agent_delegation_rail.rs:62',
        desc: 'RemoteAgentDelegationRail::after_tool_call 先返回纯决策枚举，再由 Host rail 的 apply_outcome 执行副作用，使判定逻辑可独立测试。',
        code: 'Settled / Completed\nPendingSaved / PendingCleared\nDispatchBackgroundCompletion\nHandoffWithoutBackgroundEvent\nMcpCancelledProgress',
      },
      {
        name: '与远端执行函数的时序',
        path: 'crates/openjiuwen-core/src/duplexagent/ability/duplex_mcp_tool_adapter.rs:375',
        desc: 'rail hook 与工具正文由回调执行框架组合；execute_remote_a2a_streaming 只出现在 Ability::Agent 的工具正文分支。',
        code: 'before_tool_call\n  → execute_remote_a2a_streaming（或宿主 fallback）\n  → after_tool_call',
        codeLinks: { execute_remote_a2a_streaming: 'fn-execute-remote-a2a-streaming' },
      },
    ],
    examples: [
      {
        text: '通常不手工重复注册。以下展示一次 input_required 后的同 agent 续问如何被 rail 改写；业务只提交新 query，rail 保留 child conversation_id，远端因此继续原对话。',
        links: { AgentRail: 'type-agent-rail' },
        code: '第一轮：navigation-agent({ query: "去机场" })\n  → conversation_id = "<host-session>:delegate:navigation-agent"\n  → result_type = "input_required"\n  → 保存 pending delegation\n\n第二轮：navigation-agent({ query: "从公司出发" })\n  → before_tool_call 复用同一 conversation_id\n  → 登记新的 in-flight call\n  → 工具正文执行远端 A2A\n  → after_tool_call 结算或继续保存 pending',
      },
    ],
  },

  {
    id: 'type-streaming-remote-agent',
    module: '外部接口',
    name: 'StreamingRemoteAgent（流式远端 agent）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/remote_agent_access/remoteclient/streaming_remote_agent.rs:59',
    summary: '流式远端 agent（A2aCapableRemoteAgent 实现）：对 RemoteClient 的流式门面——invoke / invokeStreaming / cancelRemoteTask / stop + 错误翻译（镜像 Java StreamingRemoteAgent）。',
    detail: '流式远端 agent（A2aCapableRemoteAgent 实现，主调用链第 10 步包装产物，镜像 Java StreamingRemoteAgent）：\n'
      + '1. 传输两形态：静态 client（new，固定 RemoteClient）或 transport_provider（new_with_transport_provider，JNI 桥用——每次 invoke 动态解析 endpoint，镜像 Java 每调 agentCardResolver 发现，热路径无 Java client 对象）；\n'
      + '2. invoke_streaming 把 host-transformed 帧（镜像 Java A2ATransformer.fromA2aResponse）推入 sink，返回合并结果（merge + task_id / remote_base_url 注入，镜像 A2aEventResultMerger）；\n'
      + '3. cancel_remote_task 镜像 Java prefer-Java-then-native 顺序（facade 先调自己的 client，失败才回退 native 桥）；\n'
      + '4. 错误统一经 translate_remote_runtime 翻译为携带 agent_id 的 BaseError（镜像 Java translateRuntime）。',
    detailLinks: { A2aCapableRemoteAgent: 'type-a2a-capable-remote-agent', RemoteClient: 'type-remote-client' },
    fresh: true,
    highlight: true,
    top: 22,
    request: [],
    response: [],
    fields: [
      { name: 'agent_id', type: 'String', desc: '远端 agent 标识（错误翻译与结果注入用）' },
      { name: 'streaming_enabled', type: 'bool', desc: '流式标志（镜像 Java kwargs["streaming"] 解析）' },
      { name: 'client', type: 'Option<Arc<dyn RemoteClient>>', typeLinks: { RemoteClient: 'type-remote-client' }, desc: '静态传输；provider 模式为 None（JNI 桥的每次调用传输全由 provider 解析）' },
      { name: 'transport_provider', type: 'Option<A2aTransportProvider>', typeLinks: { A2aTransportProvider: { id: 'type-streaming-remote-agent', def: 'A2aTransportProvider' } }, desc: '每调用传输解析器（动态 endpoint 发现）；静态模式为 None' },
    ],
    methods: [
      { name: 'new(agent_id, streaming_enabled, client)', params: 'String, bool, Arc<dyn RemoteClient>', paramsLinks: { RemoteClient: 'type-remote-client' }, returns: 'Self', desc: '固定 client 构造（静态传输）' },
      { name: 'new_with_transport_provider(agent_id, streaming_enabled, transport_provider)', params: 'String, bool, A2aTransportProvider', paramsLinks: { A2aTransportProvider: { id: 'type-streaming-remote-agent', def: 'A2aTransportProvider' } }, returns: 'Self', desc: 'provider 构造：无静态 client，invoke / invoke_streaming / cancel_remote_task 一律走 provider（Java 每调 agentCardResolver 发现）' },
      { name: 'resolve_transport()', params: '无', returns: 'Result<Option<ResolvedTransport>, BaseError>', returnsLinks: { ResolvedTransport: { id: 'type-streaming-remote-agent', def: 'ResolvedTransport' } }, desc: '【私有】解析本次调用传输：provider 存在则调用它（错误经 translate_remote_runtime 翻译），否则取静态 client；None = 无可解析 endpoint' },
    ],
    methodsGroups: [
      {
        title: 'A2aCapableRemoteAgent 实现（trait 无默认实现，全部提供）',
        rows: [
          { name: 'agent_id()', params: '无', returns: '&str', desc: 'agent_id 字段引用' },
          { name: 'is_streaming_enabled()', params: '无', returns: 'bool', desc: 'streaming_enabled 字段' },
          { name: 'invoke(inputs, timeout_seconds)', params: 'HashMap<String, Value>, f64', returns: 'Result<RemoteInvokeResult, BaseError>', returnsLinks: { RemoteInvokeResult: { id: 'type-a2a-remote-client', def: 'RemoteInvokeResult' } }, desc: '（async）resolve_transport → client.invoke；无 endpoint 时 merge_empty（镜像 Java merge(List.of()) 的 hasResolvableUrl=false 结果）；错误翻译带 agent_id' },
          { name: 'invoke_streaming(inputs, sink)', params: 'HashMap<String, Value>, mpsc::Sender<RemoteStreamFrame>', paramsLinks: { RemoteStreamFrame: { id: 'type-a2a-remote-client', def: 'RemoteStreamFrame' } }, returns: 'Result<RemoteInvokeResult, BaseError>', returnsLinks: { RemoteInvokeResult: { id: 'type-a2a-remote-client', def: 'RemoteInvokeResult' } }, desc: '（async）host-transformed 帧推 sink（镜像 Java A2ATransformer.fromA2aResponse）+ 合并结果（task_id / remote_base_url 注入）' },
          { name: 'cancel_remote_task(task_id)', params: '&str', returns: 'Result<bool, BaseError>', desc: '（async）镜像 Java prefer-Java-then-native：facade 先 client 再 native 桥回退' },
          { name: 'stop()', params: '无', returns: 'Result<(), BaseError>', desc: '（async）停止：静态 client 走 client.stop()，provider 模式无操作' },
        ],
      },
    ],
    privateMethods: [
      { name: 'merge_empty()', params: '无', returns: 'RemoteInvokeResult', returnsLinks: { RemoteInvokeResult: { id: 'type-a2a-remote-client', def: 'RemoteInvokeResult' } }, desc: '【模块级】零事件合并——镜像 Java A2aEventResultMerger.merge(List.of())' },
      { name: 'translate_remote_runtime(agent_id, error, timeout)', params: '&str, BaseError, Option<f64>', returns: 'BaseError', desc: '【模块级】客户端错误翻译为携带 agent_id 的 BaseError（镜像 Java translateRuntime）；timeout 附超时信息' },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'ResolvedTransport',
        path: 'crates/openjiuwen-core/src/remote_agent_access/remoteclient/streaming_remote_agent.rs:20',
        desc: '一次调用解析出的传输：client（Arc<dyn RemoteClient>）+ base_url（可选，sticky-url / 恢复链路的远端基地址）。',
        descLinks: { RemoteClient: 'type-remote-client' },
        code: 'pub struct ResolvedTransport {\n    pub client: Arc<dyn RemoteClient>,\n    pub base_url: Option<String>,\n}',
      },
      {
        name: 'A2aTransportProvider',
        path: 'crates/openjiuwen-core/src/remote_agent_access/remoteclient/streaming_remote_agent.rs:35',
        desc: '宿主注入的每调用传输解析器（类型别名，闭包）：镜像 Java 每调 agentCardResolver 发现——endpoint 可跨调用变化（如集群 sticky-url 恢复）；Ok(None) = 无可解析 url（Java hasResolvableUrl==false → 空合并）。闭包在 invoke future 内、调用线程上执行——JNI resolver 读 thread-local Java session 状态，不能 spawn 到其他任务。\n\n'
          + '调用方式：resolve_transport 里 `Some(provider) => provider()` 中的 provider() 不是声明的方法，而是**调用闭包本身**——`Arc<dyn Fn() -> ...>` 是可调用类型（Fn trait 对象），函数调用语法 () 即执行它（Arc 经 Deref 强制到 &dyn Fn，等价 Fn::call(&*provider, ())）；返回的 Result 再 map_err 翻译错误。',
        code: 'pub type A2aTransportProvider =\n    Arc<dyn Fn() -> Result<Option<ResolvedTransport>, BaseError> + Send + Sync>;\n// 调用：provider() = Fn::call(&*provider, ())——零参闭包加 () 执行',
      },
    ],
    examples: [
      {
        text: '真实调用点：openjiuwen-jni/src/jni_streaming_remote_agent.rs:145（nativeCreate，JNI 桥模式）。每调用经 Java agentCardResolver 解析 {jsonRpcUrl, baseUrl}（当前线程上执行——Java session 线程经 block_on 驱动 react loop、resolver 读 thread-local session 状态，不能 spawn 到 tokio worker），再构建纯 Rust A2aRemoteClient；解析不到返回 Ok(None)（Java hasResolvableUrl==false → 空合并）。构建后经 register_remote_agent 注册进 core registry。\n\n'
          + '闭包逐行干什么：① resolve_endpoint_pair 问 Java"现在该连哪个 url / base url"（? 失败直接 Err）；② url 空 → Ok(None)（这次没得连，上层空合并）；③ 拿 template 的连接配置（auth_headers / TLS / card）填上刚解析的地址；④ A2aRemoteClient::new(cfg) 造纯 Rust client（new 只存配置不联网，真正联网在 invoke）；⑤ 打包 ResolvedTransport{client, base_url} 交回。\n\n'
          + '类比：A2aTransportProvider = 每次出门前现查的导航 App（现查现规划）；闭包执行一次 = 查一次路线；ResolvedTransport = 一次规划结果（client = 这次开的车，base_url = 家的地址）；Ok(None) = 查不到路线，上层按"没得连"处理。endpoint 可跨调用变化（集群 sticky-url 恢复），所以不能启动时固定 client——每次 invoke 都 provider() 现查现造。',
        links: { A2aTransportProvider: { id: 'type-streaming-remote-agent', def: 'A2aTransportProvider' }, ResolvedTransport: { id: 'type-streaming-remote-agent', def: 'ResolvedTransport' }, RemoteClient: 'type-remote-client', A2aRemoteClient: 'type-a2a-remote-client', register_remote_agent: 'fn-chain-register-remote-da' },
        code: '// 构造 provider：每调用解析 endpoint 并建纯 Rust client\nfn build_transport_provider(client_ref, template, agent_id) -> A2aTransportProvider {\n    Arc::new(move || {\n        // Java agentCardResolver → 当前线程解析 {jsonRpcUrl, baseUrl}\n        let (json_rpc_url, base_url) = resolve_endpoint_pair(&client_ref)?;\n        if json_rpc_url.trim().is_empty() {\n            return Ok(None);   // hasResolvableUrl == false → 空合并\n        }\n        let cfg = RemoteClientConfig::default()\n            /* auth_headers / verify_ssl / ssl_cert / kwargs["card"] 来自 template */\n            .url(json_rpc_url);\n        let client = A2aRemoteClient::new(cfg)?;\n        Ok(Some(ResolvedTransport {\n            client: Arc::new(client),\n            base_url: Some(base_url),\n        }))\n    })\n}\n\n// 组装 facade + 注册进 remote-agent registry\nlet provider = build_transport_provider(client_ref, template, agent_id.clone());\nlet agent: Arc<dyn A2aCapableRemoteAgent> =\n    Arc::new(StreamingRemoteAgent::new_with_transport_provider(\n        agent_id.clone(),\n        streaming_enabled,\n        provider,\n    ));\nregister_remote_agent(&agent_id, agent.clone());',
      },
    ],
  },

  {
    id: 'type-remote-client',
    module: '外部接口',
    name: 'RemoteClient（远端 client 协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/remote_agent_access/remoteclient/mod.rs:322',
    summary: '远端传输协议 trait（Send + Sync）：protocol / start / stop / invoke / stream + cancel_task 默认实现。',
    detail: '远端传输协议（镜像 Java RemoteClient interface）：\n'
      + '1. 实现：MqRemoteClient 与 A2aRemoteClient（纯 rust A2A 传输——JNI 桥把 Java 收窄为数据管道：per-invoke endpoint 解析 + config，其余全在 rust 跑）；\n'
      + '2. Java 的同步 invoke/stream + 响应式异步变体在 rust 合并为 async fn invoke/stream；\n'
      + '3. cancel_task 是唯一有默认实现的方法（Ok(false)）——只有 A2A 背书的 client 实现它，MQ 等非 A2A 实现不受影响（镜像 Java A2ARemoteClient.cancelTask）。',
    detailLinks: { A2aRemoteClient: 'type-a2a-remote-client', RemoteInvokeResult: { id: 'type-a2a-remote-client', def: 'RemoteInvokeResult' }, RemoteStreamFrame: { id: 'type-a2a-remote-client', def: 'RemoteStreamFrame' } },
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'protocol()', params: '无', returns: 'ProtocolEnum', returnsLinks: { ProtocolEnum: { id: 'type-a2a-remote-client', def: 'ProtocolEnum' } }, desc: '【无默认实现】传输协议枚举（A2aRemoteClient 固定 A2a、MqRemoteClient 固定 Mq）' },
      { name: 'start() / stop()', params: '无', returns: 'Result<(), BaseError>', desc: '【无默认实现】（async）传输启停' },
      { name: 'is_started() / is_stopped()', params: '无', returns: 'bool', desc: '【无默认实现】启停状态' },
      { name: 'invoke(inputs, timeout)', params: 'HashMap<String, Value>, f64', returns: 'Result<RemoteInvokeResult, BaseError>', returnsLinks: { RemoteInvokeResult: { id: 'type-a2a-remote-client', def: 'RemoteInvokeResult' } }, desc: '【无默认实现】（async）调用远端 agent（timeout 秒）' },
      { name: 'stream(inputs, timeout)', params: 'HashMap<String, Value>, f64', returns: 'Result<Vec<RemoteStreamFrame>, BaseError>', returnsLinks: { RemoteStreamFrame: { id: 'type-a2a-remote-client', def: 'RemoteStreamFrame' } }, desc: '【无默认实现】（async）流式取帧直到 done/error 帧——当前返回收集后的 Vec，非惰性 Stream' },
      { name: 'cancel_task(task_id)', params: '&str', returns: 'Result<bool, BaseError>', desc: '【有默认实现 Ok(false)】（async）按 id 取消远端任务：Ok(true) 取消被接受、Ok(false) 客户端不支持或 id 未知——非 A2A 实现（MQ）走默认' },
    ],
    java: {
      name: 'RemoteClient（interface）',
      location: '远端传输抽象（MQ / A2A 两实现）',
      def: 'openjiuwen_extension/.../runner/RemoteClient.java',
      note: 'Java 同步 invoke/stream + 响应式变体 → rust 合并为 async fn；cancel_task 默认 Ok(false) 对齐 Java 只有 A2A 实现它。',
    },
  },

  {
    id: 'type-remote-client-config',
    module: '外部数据结构',
    name: 'RemoteClientConfig（远端 client 配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/remote_agent_access/remoteclient/mod.rs:142',
    summary: '远端 client 配置（镜像 Java @Data @Builder）：id / version / name / description / protocol / type / topic / url / kwargs + 认证与 TLS。',
    detail: '远端 client 配置（镜像 Java RemoteClientConfig @Data @Builder）：\n'
      + '1. 默认值：version "v1"、verify_ssl true（缺省安全）、protocol ProtocolEnum::default；\n'
      + '2. type_ wire 键为 "type"（java RemoteClientConfig.type，MQ 后端类型如 "pulsar"/"fake"，仅 protocol==Mq 时用）；\n'
      + '3. auth_headers 每次出站请求重读——轮换 token 无需重建传输；ssl_cert 是 CA PEM 的**文件路径**（非证书正文，镜像 Java sslCert）；\n'
      + '4. A2aRemoteClient 主要消费：id（诊断与 agent_name 回退）、name（trace agent_name，空回退 id）、url（必需，A2A JSON-RPC endpoint）、auth_headers / verify_ssl / ssl_cert、kwargs["card"]（可选本地卡 JSON）。',
    detailLinks: { A2aRemoteClient: 'type-a2a-remote-client', ProtocolEnum: { id: 'type-a2a-remote-client', def: 'ProtocolEnum' } },
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'id / name / description', type: 'String', desc: '标识 / 显示名 / 描述' },
      { name: 'version', type: 'String', desc: '版本（默认 "v1"）' },
      { name: 'protocol', type: 'ProtocolEnum', typeLinks: { ProtocolEnum: { id: 'type-a2a-remote-client', def: 'ProtocolEnum' } }, desc: '传输协议（Mq / A2a）' },
      { name: 'type_', type: 'String', desc: 'MQ 后端类型（wire 键 "type"，如 "pulsar" / "fake"）' },
      { name: 'topic', type: 'String', desc: 'MQ 主题' },
      { name: 'url', type: 'String', desc: '远端端点（A2A 时为必需）' },
      { name: 'auth_headers', type: 'HashMap<String, String>', desc: '每次出站请求注入的 headers（每请求重读，token 轮换免重建）' },
      { name: 'verify_ssl', type: 'bool', desc: '证书链校验（默认 true）' },
      { name: 'ssl_cert', type: 'Option<String>', desc: '额外 CA PEM 文件路径（非证书正文）' },
      { name: 'kwargs', type: 'HashMap<String, Value>', desc: '扩展参数（如 kwargs["card"] 本地卡 JSON）' },
    ],
    methods: [
      { name: 'builder()', params: '无', returns: 'RemoteClientConfigBuilder', returnsLinks: { RemoteClientConfigBuilder: { id: 'type-remote-client-config', def: 'RemoteClientConfigBuilder' } }, desc: 'Builder 构造入口（:158）' },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'RemoteClientConfigBuilder',
        path: 'crates/openjiuwen-core/src/remote_agent_access/remoteclient/mod.rs:212',
        desc: 'Builder（Default 派生）：12 个 setter + build——缺省字段回退 config 默认（version "v1"、verify_ssl true）。',
        code: 'RemoteClientConfig::builder()\n    .id("navigation-agent")\n    .name("Navigation Agent")\n    .protocol(ProtocolEnum::A2a)\n    .url("https://navigation.example.com/a2a/jsonrpc/")\n    .verify_ssl(true)\n    .build()',
        codeLinks: { ProtocolEnum: { id: 'type-a2a-remote-client', def: 'ProtocolEnum' } },
      },
    ],
    java: {
      name: 'RemoteClientConfig（@Data @Builder）',
      location: '远端 client 建连配置',
      def: 'openjiuwen_extension/.../runner/RemoteClientConfig.java',
      note: '字段 1:1；type wire 键为 "type"（java type 字段）；ssl_cert 是路径不是证书正文。',
    },
  },

  {
    id: 'fn-a2a-http-clients',
    module: '内部类',
    name: 'A2A HTTP 客户端构造（a2a_http_clients）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/a2a/client/http/a2a_http_clients.rs:141',
    summary: 'A2A client 的 HTTP 层构造：build_http_client（TLS/超时 reqwest client）+ build_client_factory（注册 JsonRpc transport + auth 拦截器）。',
    detail: 'A2A client HTTP 层构造（镜像 Java A2aHttpClients）：\n'
      + '1. build_client_factory 注册 JsonRpcTransportFactory（由 build_http_client 构造的 reqwest client）**覆盖 SDK 默认**（default_reqwest_client(None)——只有系统根、无 per-agent TLS、无超时）；\n'
      + '2. auth 拦截器只在 config.auth_headers 非空时挂（AuthHeaderInterceptor），无 auth 路径零每调用开销；\n'
      + '3. TLS：verify_ssl=true 用系统根 + ssl_cert PEM 追加（COMMON_SSL_CONTEXT_INIT_FAILED 包裹失败——抛错而非静默降级）；HTTP 地址跳过 TLS 设置；timeout 作用于整个请求（Java 每调用超时语义）。',
    detailLinks: { AuthHeaderInterceptor: { id: 'fn-a2a-http-clients', def: 'AuthHeaderInterceptor' } },
    fresh: true,
    highlight: true,
    top: 18,
    request: [],
    response: [],
    methods: [
      { name: 'build_http_client(config, timeout)', params: '&Arc<A2aClientConfig>, Duration', paramsLinks: { A2aClientConfig: 'type-a2a-client-config' }, returns: 'Result<Client, BaseError>', returnsLinks: { Client: { id: 'fn-a2a-http-clients', def: 'Client' } }, desc: '（:56）构造 reqwest client：timeout 全请求生效；HTTPS 按 verify_ssl / ssl_cert 配 TLS（HTTP 跳过）' },
      { name: 'build_client_factory(config, timeout)', params: '&Arc<A2aClientConfig>, Duration', paramsLinks: { A2aClientConfig: 'type-a2a-client-config' }, returns: 'Result<A2AClientFactory, BaseError>', returnsLinks: { A2AClientFactory: { id: 'fn-a2a-http-clients', def: 'A2AClientFactory' } }, desc: '（:141）build_http_client + register JsonRpcTransportFactory（覆盖 SDK 裸默认）+ auth_headers 非空时挂 AuthHeaderInterceptor → A2AClientFactory——LfA2aClient.build_client 的传输工厂来源', descLinks: { AuthHeaderInterceptor: { id: 'fn-a2a-http-clients', def: 'AuthHeaderInterceptor' } } },
    ],
    methodsGroups: [
      {
        title: 'AuthHeaderInterceptor（字段 + 方法）',
        rows: [
          { name: 'config（字段）', params: 'Arc<A2aClientConfig>', paramsLinks: { A2aClientConfig: 'type-a2a-client-config' }, returns: '—', desc: '共享配置引用（:110）：Arc 后每次 before() 现读 auth_headers——调用方原地改 config（token 轮换）即生效，无需重建 client' },
          { name: 'new(config)', params: 'Arc<A2aClientConfig>', paramsLinks: { A2aClientConfig: 'type-a2a-client-config' }, returns: 'Self', desc: '构造（:113）：持 Arc 共享配置——调用方可原地改 config（token 轮换），拦截器下次 before 即读到新值，无需重建 client' },
          { name: 'before(_method, params)', params: '&str, &mut ServiceParams', paramsLinks: { ServiceParams: { id: 'type-a2a-lf-sdk', def: 'ServiceParams' } }, returns: 'Result<(), A2AError>', returnsLinks: { A2AError: { id: 'type-a2a-lf-sdk', def: 'A2AError' } }, desc: 'CallInterceptor trait 实现（:119，每出站调用前执行）：把 config.auth_headers 逐条注入 params（空名跳过；append 到多值条目而非替换，与 SDK 自带 AuthInterceptor 同形状）——镜像 Java A2aDynamicAuthHttpClient.applyAuthHeaders 的每请求读 config.getAuthHeaders() 契约', descLinks: { CallInterceptor: { id: 'type-a2a-lf-sdk', def: 'CallInterceptor' }, AuthInterceptor: { id: 'type-a2a-lf-sdk', def: 'AuthInterceptor' } } },
        ],
      },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'A2AClientFactory',
        path: 'a2a-client-lf-0.2.4/src/factory.rs:53（三方 crate）',
        desc: 'SDK 的客户端工厂：TransportFactory 注册表（TransportKey → Arc<dyn TransportFactory>）+ preferred_bindings + CallInterceptor 拦截器链——create_from_card(card) 按卡建 A2AClient。',
        code: 'A2AClientFactory::builder()\n    .register(JsonRpcTransportFactory::new(Some(http)))\n    .with_interceptor(AuthHeaderInterceptor)  // 仅 auth_headers 非空\n    .build()\n// create_from_card(&card).await → A2AClient<Box<dyn Transport>>',
      },
      {
        name: 'AuthHeaderInterceptor',
        path: 'crates/openjiuwen-core/src/a2a/client/http/a2a_http_clients.rs:109',
        desc: 'auth 拦截器（CallInterceptor 实现，镜像 Java A2aDynamicAuthHttpClient.applyAuthHeaders）：把 A2aClientConfig.auth_headers 注入每次出站 A2A 调用。config 在 Arc 后每 before() 现读——调用方原地改共享 config（token 轮换）即可生效，无需重建 client（Java 包装器每请求 config.getAuthHeaders() 的同一"动态"契约）。',
        descLinks: { A2aClientConfig: 'type-a2a-client-config' },
        code: 'pub struct AuthHeaderInterceptor {\n    config: Arc<A2aClientConfig>,\n}\n// new(config: Arc<A2aClientConfig>) -> Self\n// impl CallInterceptor：before() 把 auth_headers 注入 ServiceParams',
      },
      {
        name: 'Client',
        path: 'reqwest_sdk::Client（reqwest 0.13 三方类型，非本仓）',
        desc: 'A2A JSON-RPC 传输用的 reqwest HTTP client（build_http_client 的返回类型）：timeout 全请求生效（Java 每调用超时语义）；TLS 分支——非 https 跳过 / verify_ssl=false trust-all / +ssl_cert 追加 PEM 根 / 默认系统根。',
        code: '// reqwest_sdk = a2a SDK re-export 的 reqwest 0.13\npub fn build_http_client(config: &A2aClientConfig, timeout: Duration)\n    -> Result<reqwest_sdk::Client, BaseError>',
      },
    ],
  },

  {
    id: 'type-lf-a2a-client',
    module: '内部类',
    name: 'LfA2aClient（LF A2A client）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/a2a/client/a2a_remote_client.rs:64',
    summary: '基于 a2a_client_lf 的 A2A client 包装（A2aClient 生产唯一实现，A2aRemoteClient 的字段类型）。',
    detail: '基于 a2a_client_lf 的 A2A client 包装：\n'
      + '1. A2aClient 的生产唯一实现（impl 在 :216）；A2aRemoteClient 持有 Arc<LfA2aClient> 作更高层门面；\n'
      + '2. inner 惰性构造：首次使用才建 LF client（传输工厂经 build_client_factory 装配，见 A2A HTTP 客户端构造 页），destroy 后回 None；\n'
      + '3. discovery：Some(DiscoveryRequest) = 发现模式——按 agent 名每次建 SDK client 时经 resolver 解析远端卡（agent_name + resolver）；None = 固定卡直连模式。',
    detailLinks: { A2aClient: 'type-a2a-client', A2aRemoteClient: 'type-a2a-remote-client', DiscoveryRequest: { id: 'type-lf-a2a-client', def: 'DiscoveryRequest' }, 'A2A HTTP 客户端构造': 'fn-a2a-http-clients' },
    fresh: true,
    highlight: true,
    top: 19,
    request: [],
    response: [],
    fields: [
      { name: 'config', type: 'Arc<A2aClientConfig>', typeLinks: { A2aClientConfig: 'type-a2a-client-config' }, desc: 'A2A client 配置（Arc 共享）' },
      { name: 'inner', type: 'Mutex<Option<A2AClient<Box<dyn Transport>>>>', typeLinks: { A2AClient: { id: 'type-a2a-lf-sdk', def: 'A2AClient' }, Transport: { id: 'type-a2a-lf-sdk', def: 'Transport' } }, desc: '惰性 LF client：首次使用才建、destroy 后回 None' },
      { name: 'discovery', type: 'Option<DiscoveryRequest>', typeLinks: { DiscoveryRequest: { id: 'type-lf-a2a-client', def: 'DiscoveryRequest' } }, desc: '发现模式（agent_name + resolver）；None = 固定卡直连' },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'DiscoveryRequest',
        path: 'crates/openjiuwen-core/src/a2a/client/a2a_remote_client.rs:58',
        desc: '【私有】镜像 Java A2ARemoteClient.DiscoveryRequest——per-invoke 卡发现模式：每次构建 SDK client 时按 agent 名经 resolver 解析远端卡（well-known URI 或宿主 resolver），替代固定卡直连。',
        descLinks: { AgentCardResolver: 'type-agent-card-resolver' },
        code: 'struct DiscoveryRequest {\n    agent_name: String,\n    resolver: Arc<dyn AgentCardResolver>,\n}',
      },
    ],
    methodsGroups: [
      {
        title: 'impl LfA2aClient（自身方法）',
        rows: [
          { name: 'new(config)', params: 'A2aClientConfig', paramsLinks: { A2aClientConfig: 'type-a2a-client-config' }, returns: 'Self', desc: '固定卡直连模式构造（:74，discovery=None）' },
          { name: 'new_with_agent_card_resolver(config, agent_name, resolver)', params: 'A2aClientConfig, String, Arc<dyn AgentCardResolver>', paramsLinks: { A2aClientConfig: 'type-a2a-client-config', AgentCardResolver: 'type-agent-card-resolver' }, returns: 'Self', desc: '发现模式构造（:92）——每次建 SDK client 经 resolver 解析远端卡' },
          { name: 'is_discovery_mode()', params: '无', returns: 'bool', desc: '是否发现模式（:115）' },
        ],
      },
      {
        title: 'impl A2aClient for LfA2aClient（trait 实现）',
        rows: [
          { name: 'send_streaming(request, timeout)', params: '&Value, f32', returns: 'Result<A2aEventStream, BaseError>', returnsLinks: { A2aEventStream: { id: 'type-a2a-event', def: 'A2aEventStream' } }, desc: '（:218）build_send_message_request 组 req → 锁内惰性建 client（discovery 模式每次调用先 take 丢缓存、fresh 解析卡——镜像 Java 每 invoke 新建 SDK client）→ send_streaming_message + timeout 超时（ToolExecutionError）→ BoxStream<StreamResponse> map 为 A2aEventStream（stream_response_to_event 逐变体序列化）——锁只在发流调用期间持有，流是 \'static 不借 guard', descLinks: { A2aClient: 'type-a2a-client', StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' }, A2aEventStream: { id: 'type-a2a-event', def: 'A2aEventStream' }, ToolExecutionError: 'type-status-code' } },
          { name: 'send_message(request, timeout)', params: '&Value, f32', returns: 'Result<String, BaseError>', desc: '（:263）跑完 send_streaming 收集全部事件 → collect_final_text 取最终文本（*_chunk 过滤）——中途错误直接 Err', descLinks: { A2aClient: 'type-a2a-client' } },
          { name: 'get_task(task_id, timeout)', params: '&str, f32', returns: 'Result<Value, BaseError>', desc: '（:274）空白 id → ParamError "taskId is required"（镜像 Java 抛 IllegalArgumentException）；GetTaskRequest + 锁内短请求（惰性建 client + 超时 ToolExecutionError）+ serde 序列化', descLinks: { A2aClient: 'type-a2a-client', ToolExecutionError: 'type-status-code' } },
          { name: 'cancel_task(task_id, timeout)', params: '&str, f32', returns: 'Result<Value, BaseError>', desc: '（:317）空白 id → Ok(JSON false)（镜像 Java warn + 返回 false——宿主读"未取消"）；CancelTaskRequest + 锁内短请求 + 超时 + 序列化', descLinks: { A2aClient: 'type-a2a-client' } },
          { name: 'destroy()', params: '无', returns: 'Result<(), BaseError>', desc: '（:355）锁内 drop inner——LF client 持有传输（reqwest 连接池），drop 即关池（A2AClient 无显式 close，destroy 需 &mut 故直接 drop）；debug 日志后 Ok', descLinks: { A2aClient: 'type-a2a-client' } },
          { name: 'endpoint()', params: '无', returns: '&str', desc: '（:362）config.endpoint 直读', descLinks: { A2aClient: 'type-a2a-client' } },
        ],
      },
      {
        title: '相关函数（模块级辅助）',
        rows: [
          { name: 'stream_response_to_event(ev)', params: 'StreamResponse', paramsLinks: { StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' } }, returns: 'Result<A2aEvent, BaseError>', returnsLinks: { A2aEvent: 'type-a2a-event' }, desc: '【模块级 :379】四变体（Task / Message / StatusUpdate / ArtifactUpdate）serde 序列化为 A2aEvent tagged enum——失败 ToolExecutionError（"ser {kind}: …"）' },
          { name: 'a2a_error_to_base(e, context)', params: 'A2AError, &str', paramsLinks: { A2AError: { id: 'type-a2a-lf-sdk', def: 'A2AError' } }, returns: 'BaseError', desc: '【模块级 :412】debug 日志（code + message）后包成 ToolExecutionError："a2a {context} failed: code=… message=…"' },
          { name: 'timeout_secs(secs)', params: 'f32', returns: 'Option<Duration>', desc: '【模块级 :426】<=0 无超时（None）；否则 from_secs_f32——send_streaming 等用它与 tokio::time::timeout 配合' },
        ],
      },
    ],
    privateMethodsTitle: '私有辅助（1）',
    privateMethods: [
      { name: 'build_client()', params: '无', returns: 'Result<A2AClient<Box<dyn Transport>>, BaseError>', returnsLinks: { A2AClient: { id: 'type-a2a-lf-sdk', def: 'A2AClient' }, Transport: { id: 'type-a2a-lf-sdk', def: 'Transport' } }, desc: '（async，:122）惰性构建 LF SDK client：discovery 模式经 resolver 按 agent 名取卡（失败 RemoteAgentExecutionError）；固定卡模式优先 config.card（openjiuwen_agent_card_to_a2a 转换，无则 placeholder 卡——镜像 Java 把本地 agent 描述/参数折进广告卡）；然后 build_client_factory(&self.config, Duration::from_secs_f32(DEFAULT_TIMEOUT))?（TLS + auth-header 拦截器——不用 SDK 裸客户端）→ factory.create_from_card(&card).await', descLinks: { RemoteAgentExecutionError: 'type-status-code', build_client_factory: { id: 'fn-a2a-http-clients', method: 'build_client_factory' } } },
    ],
    java: {
      name: 'LfA2aClient（对应 a2a_client_lf 包装）',
      location: 'A2A 传输底层（build_client 产物）',
      def: 'a2a-client-lf（三方 crate）',
      note: 'A2aClient 生产唯一实现；A2aRemoteClient 持有它做更高层门面（发现 / base_url 注入 / 启停）。',
    },
    examples: [
      {
        text: 'send_streaming 用法骨架：build_send_message_request 组请求 → 锁内惰性建 client（discovery 模式每次先 take 丢缓存、fresh 解析卡）→ send_streaming_message + timeout（超时 ToolExecutionError）→ BoxStream map 为 A2aEventStream。锁只在发流调用期间持有——返回的流是 \'static 不借 guard（与 MCP client 的锁模式一致）；真实逐事件消费在 a2a_client_task_support 的 send_streaming_with_poll_interval。\n\n'
          + '为什么 discovery 模式每次要 take 旧的：集群多 pod + sticky-url 漂移——同一 agent 名背后多个 pod（demo 里 navi 起两个实例：8083 cluster-mock / 8084 cluster-mock,cluster-mock-b），每次 invoke 现解析到"当前应连的 pod"（pod 重启/漂移/恢复链路会换 endpoint）。旧 client 连的是旧 pod、必须重建；直连模式 endpoint 写死在 config.url 不变，is_none() 恒 false 复用同一 client。旧 client 被 take 后 drop——它持有的 reqwest 连接池随之释放。类比：直连 = 会议室固定；发现 = 每次出门问前台换到哪间，旧通行证当场作废换新证。',
        links: { A2aEventStream: { id: 'type-a2a-event', def: 'A2aEventStream' }, StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' }, build_send_message_request: { id: 'fn-a2a-transformer', method: 'build_send_message_request' }, send_streaming_with_poll_interval: { id: 'fn-a2a-client-stream-support', method: 'send_streaming_with_poll_interval' } },
        code: '// impl A2aClient for LfA2aClient::send_streaming（:218）\nasync fn send_streaming(&self, request: &Value, timeout: f32) -> Result<A2aEventStream, BaseError> {\n    let req = transformer::build_send_message_request(request)?;   // 组 SendMessageRequest\n    let stream = {\n        let mut guard = self.inner.lock().await;                    // 锁内惰性建 client\n        if self.discovery.is_some() { guard.take(); }               // 发现模式：每次 fresh 解析卡\n        if guard.is_none() { *guard = Some(self.build_client().await?); }\n        let client = guard.as_ref().expect("client initialized");\n        let fut = client.send_streaming_message(&req);\n        match timeout_secs(timeout) {\n            Some(secs) => tokio::time::timeout(secs, fut).await.map_err(|_| build_error(\n                StatusCode::ToolExecutionError,\n                format!("a2a send_streaming timed out after {timeout}s")))??,\n            None => fut.await,\n        }.map_err(|e| a2a_error_to_base(e, "send_streaming_message"))?\n        // BoxStream<\'static>——不借 guard，锁在此释放\n    };\n    let mapped = stream.map(move |item| match item {\n        Ok(ev) => stream_response_to_event(ev),\n        Err(e) => Err(a2a_error_to_base(e, "stream item")),\n    });\n    Ok(Box::pin(mapped))\n}',
      },
    ],
  },

  {
    id: 'type-a2a-remote-client',
    module: '外部接口',
    name: 'A2aRemoteClient（A2A 远端 client）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/remote_agent_access/remoteclient/mod.rs:477',
    summary: 'RemoteClient 的纯 Rust A2A 实现：把 RemoteClientConfig 转为 LF JSON-RPC/SSE client，完成调用、事件收集、结果合并和远端任务取消。',
    detail: 'A2aRemoteClient 是传输层 client，不是远端 Agent registry，也不是模型可见的 Agent 能力。new(config) 要求 config.url 的字符串长度非零，然后把 url、auth_headers、verify_ssl、ssl_cert 与 kwargs["card"] 转为 A2aClientConfig/LfA2aClient；构造阶段不访问远端。注意校验使用 is_empty 而不是 trim，空白 URL 可能构造成功并在真正请求时失败。\n\n'
      + '生命周期标志 started 只是本地 Mutex<bool>：start/stop 分别设为 true/false，不建立或销毁长连接。invoke、stream 和 cancel_task 都会先自动标记 started，因此正常调用并不强制要求提前 start。is_started/is_stopped 只反映该本地标志，不代表远端服务健康。\n\n'
      + 'invoke(inputs, timeout) 实际仍走 A2A streaming 发送：把输入 map 序列化为请求，消费完整事件流，提取 task_id，合并 A2A events，并在结果中写入 task_id 与 remote_base_url。timeout>0 使用调用值，非正数回退 A2A 默认 180 秒。流中任一错误会直接返回 BaseError；完成后还会执行最终 tool-column output flush。\n\n'
      + 'stream(inputs, timeout) 的名字容易误解：RemoteClient trait 的当前签名返回 Result<Vec<RemoteStreamFrame>, BaseError>，所以本方法会先收集远端事件，再一次性返回 Vec，并不是调用方逐项 poll 的 Rust Stream。每个 frame 携带原始 wire event，最后一帧 done=true；远端没有任何事件时会合成一个 payload=None、done=true 的结束帧。StreamingRemoteAgent 会再把这些 frame 转成宿主事件并合并最终结果。\n\n'
      + 'with_base_url(base_url) 设置的是结果附带的远端服务基地址，用于 sticky-url/恢复链路；它不会修改真正请求使用的 config.url。cancel_task(task_id) 使用固定 A2A 默认 timeout，底层取消请求成功就返回 true。A2aRemoteClient 不执行 Agent Card 发现；调用方应先通过 resolver 取得并选择 endpoint，再写入 RemoteClientConfig.url。',
    detailLinks: {
      RemoteClient: 'type-remote-client',
      StreamingRemoteAgent: 'type-streaming-remote-agent',
      Agent: 'type-agent-card',
      A2aClientConfig: 'type-a2a-client-config',
      resolver: 'type-agent-card-resolver',
      WellKnownAgentCardResolver: 'type-well-known-agent-card-resolver',
      BaseError: 'type-base-error',
      registry: { id: 'fn-chain-register-remote-da', method: 'registry' },
      RemoteClientConfig: 'type-remote-client-config',
      LfA2aClient: 'type-lf-a2a-client',
      RemoteInvokeResult: { id: 'type-a2a-remote-client', def: 'RemoteInvokeResult' },
      RemoteStreamFrame: { id: 'type-a2a-remote-client', def: 'RemoteStreamFrame' },
    },
    fresh: true,
    highlight: true,
    top: 23,
    request: [],
    response: [],
    fields: [
      { name: 'config', type: 'RemoteClientConfig', typeLinks: { RemoteClientConfig: 'type-remote-client-config' }, desc: '构造时绑定的远端配置；包含 endpoint、标识、认证、TLS 和 kwargs，之后可通过 config() 借用读取' },
      { name: 'client', type: 'Arc<LfA2aClient>', typeLinks: { LfA2aClient: 'type-lf-a2a-client' }, desc: '实际执行 A2A JSON-RPC/SSE 的共享 LF client，由 new 根据 config 构造' },
      { name: 'base_url', type: 'Option<String>', desc: '写入合并结果的 remote_base_url；默认 None，只有 with_base_url 会设置，不会由 url 自动推导' },
      { name: 'started', type: 'Mutex<bool>', desc: '本地生命周期标志；默认 false，调用 invoke/stream/cancel_task 时自动变为 true' },
    ],
    methodsGroups: [
      {
        title: '固有方法（impl A2aRemoteClient）',
        rows: [
          { name: 'new(config)', params: 'RemoteClientConfig', paramsLinks: { RemoteClientConfig: 'type-remote-client-config' }, returns: 'Result<Self, BaseError>', returnsLinks: { BaseError: 'type-base-error' }, desc: '校验 url 非空并构造 LF client；不发网络请求，也不验证远端是否可达' },
          { name: 'with_base_url(base_url)', params: 'String', returns: 'Self', desc: '链式设置结果中的 remote_base_url；不改变请求 endpoint' },
          { name: 'config()', params: '无', returns: '&RemoteClientConfig', returnsLinks: { RemoteClientConfig: 'type-remote-client-config' }, desc: '借用读取构造时绑定的配置' },
        ],
      },
      {
        title: 'RemoteClient trait 实现（impl RemoteClient for A2aRemoteClient）',
        rows: [
          { name: 'protocol()', params: '无', returns: 'ProtocolEnum', returnsLinks: { ProtocolEnum: { id: 'type-a2a-remote-client', def: 'ProtocolEnum' } }, desc: '固定返回 ProtocolEnum::A2a' },
          { name: 'start() / stop()', params: '无', returns: 'Result<(), BaseError>', returnsLinks: { BaseError: 'type-base-error' }, desc: '只切换本地 started 标志；当前不会发握手、关闭 socket 或取消远端任务' },
          { name: 'is_started() / is_stopped()', params: '无', returns: 'bool', desc: '读取本地生命周期标志；不能用作远端健康检查' },
          { name: 'invoke(inputs, timeout)', nameLinks: { 'invoke(inputs, timeout)': { id: 'type-a2a-remote-client', ex: 'invoke-steps' } }, params: 'HashMap<String, Value>, f64', returns: 'Result<RemoteInvokeResult, BaseError>', returnsLinks: { RemoteInvokeResult: { id: 'type-a2a-remote-client', def: 'RemoteInvokeResult' }, BaseError: 'type-base-error' }, desc: '消费并合并完整 A2A 事件流；补充 task_id / remote_base_url，timeout<=0 使用默认 180 秒——方法名可点跳下方详解' },
          { name: 'stream(inputs, timeout)', nameLinks: { 'stream(inputs, timeout)': { id: 'type-a2a-remote-client', ex: 'stream-steps' } }, params: 'HashMap<String, Value>, f64', returns: 'Result<Vec<RemoteStreamFrame>, BaseError>', returnsLinks: { RemoteStreamFrame: { id: 'type-a2a-remote-client', def: 'RemoteStreamFrame' }, BaseError: 'type-base-error' }, desc: '收集原始 wire events 后返回 frame 向量；最后帧 done=true，并非惰性 Stream——方法名可点跳下方详解' },
          { name: 'cancel_task(task_id)', params: '&str', returns: 'Result<bool, BaseError>', returnsLinks: { BaseError: 'type-base-error' }, desc: '用默认 180 秒 timeout 发送远端 tasks/cancel；底层请求成功映射为 true' },
        ],
      },
    ],
    privateMethods: [
      { name: 'ensure_started()', params: '无', returns: '()', desc: '【私有 :474】Mutex 锁内把 started 置 true——invoke / stream / cancel_task 调用前自动走，正常调用不强制提前 start' },
      { name: 'agent_name()', params: '无', returns: 'String', desc: '【私有 :488】A2A trace 日志用 agent 名（镜像 Java resolveAgentName(effectiveCard)）：config.name 优先 → 回退 config.id → 再回退 "a2a-remote-agent"' },
    ],
    defsTitle: '配置与返回形态',
    defs: [
      {
        name: 'invoke 与 stream 的差异',
        path: 'crates/openjiuwen-core/src/remote_agent_access/remoteclient/mod.rs:331',
        desc: '两者都使用流式 A2A transport 并等待远端事件结束；差别是返回前在哪里完成合并。',
        code: 'invoke\n  → 收集 events → client 内合并 → RemoteInvokeResult\n\nstream\n  → 收集 events → Vec<RemoteStreamFrame>\n  → 上层 StreamingRemoteAgent 转换并合并',
        codeLinks: { StreamingRemoteAgent: 'type-streaming-remote-agent' },
      },
      {
        name: 'RemoteInvokeResult',
        path: 'crates/openjiuwen-core/src/remote_agent_access/remoteclient/mod.rs:300',
        desc: '远端调用结果——类型别名 HashMap<String, serde_json::Value>（镜像 Java Map<String,Object>，不透明 map）。A2aCapableRemoteAgent.invoke / invoke_streaming 的返回类型。',
        descLinks: { A2aCapableRemoteAgent: 'type-a2a-capable-remote-agent' },
        code: 'pub type RemoteInvokeResult = HashMap<String, serde_json::Value>;',
      },
      {
        name: 'RemoteStreamFrame',
        path: 'crates/openjiuwen-core/src/remote_agent_access/remoteclient/mod.rs:304',
        desc: 'RemoteClient::stream / stream_async 发出的流帧（serde 缺省跳过）：payload（原始 wire event）/ done（最后帧 true）/ error。A2aCapableRemoteAgent.invoke_streaming 经 sink 发送此类型。',
        descLinks: { A2aCapableRemoteAgent: 'type-a2a-capable-remote-agent' },
        code: 'pub struct RemoteStreamFrame {\n    pub payload: Option<serde_json::Value>,\n    pub done: Option<bool>,\n    pub error: Option<String>,\n}',
      },
      {
        name: 'ProtocolEnum',
        path: 'crates/openjiuwen-core/src/remote_agent_access/remoteclient/mod.rs:105',
        desc: '远端传输协议枚举：Mq / A2a——as_str() / from_str(s) 小写互转（"mq" / "a2a"）。A2aRemoteClient.protocol() 固定返回 A2a。\n\n'
          + 'Mq = Message Queue（消息队列）——另一种远端调用传输：经 DistributedRunner 静态持有者（messageQueue() 发、replySubscription() 收，ensureStarted() 懒启动），实现是 MqRemoteClient + MqRemoteClientProvider（镜像 Java 同名类）；A2a = HTTP+JSON-RPC（LF SDK，SSE 流式）。MQ 语义（镜像 Java）：invoke 响应包在 "result" 键下；stream 的 chunk → payload 帧、最后块 → done 帧、错误 → error+done 帧；取消/队列满发 STOP 消息，超时（RemoteAgentExecutionTimeout）不发。当前 demo / jiuwen-va 走 A2a，MQ 线有镜像实现但未接进 demo 链路。',
        code: 'pub enum ProtocolEnum {\n    Mq,   // Message Queue：DistributedRunner 消息队列（MqRemoteClient）\n    A2a,  // HTTP + JSON-RPC（A2aRemoteClient，demo 实际使用）\n}\n// as_str() → "mq" / "a2a"；from_str(s) 小写匹配',
      },
    ],
    examples: [
      {
        text: '固定 endpoint 的直接调用示例。调用 RemoteClient trait 方法时需要把 trait 引入作用域；new 只创建 client，真正网络访问发生在 invoke。',
        links: { RemoteClient: 'type-remote-client', WellKnownAgentCardResolver: 'type-well-known-agent-card-resolver' },
        code: 'use std::collections::HashMap;\nuse openjiuwen_core::remote_agent_access::remoteclient::{\n    A2aRemoteClient,\n    ProtocolEnum,\n    RemoteClient,\n    RemoteClientConfig,\n};\n\nlet config = RemoteClientConfig::builder()\n    .id("navigation-agent")\n    .name("Navigation Agent")\n    .protocol(ProtocolEnum::A2a)\n    .url("https://navigation.example.com/a2a/jsonrpc/")\n    .verify_ssl(true)\n    .build();\n\nlet client = A2aRemoteClient::new(config)?\n    .with_base_url("https://navigation.example.com".to_string());\n\nlet mut inputs = HashMap::new();\ninputs.insert(\n    "query".to_string(),\n    serde_json::json!("导航到机场"),\n);\nlet result = client.invoke(inputs, 60.0).await?;\nclient.stop().await?;',
      },
      {
        exId: 'invoke-steps',
        text: '**invoke 详解（:578）**\n'
          + '① ensure_started + inputs 序列化（失败退空对象）；\n'
          + '② prepare_outbound_message 组装出站 SendMessageRequest；\n'
          + '③ timeout：>0 用调用值，否则 A2A_DEFAULT_TIMEOUT（180s）；\n'
          + '④ client_span timing + send_streaming（真实网络发生在此）→ message_sent 打点 + A2A-MSG outbound 日志；\n'
          + '⑤ 事件循环：client_event_to_map 逐事件转 map → extract_task_id 抓 task_id → input_required / terminal 事件跳过 delta 日志（其余经 from_a2a_response 打 SA-delta 日志）→ terminal 打点 → 收集 raw_events；中途错误直接 Err（镜像 Java poll loop）；\n'
          + '⑥ merge_raw_events 合并 → enrich_assembled_result 注入 task_id + remote_base_url → log_assembled_da_to_sa；\n'
          + '⑦ 收尾 flush_final_output_for_call（镜像 Java JniRemoteToolColumn.flushFinalOutput 的 no-onEvent 路径）→ 返回合并 map。',
        links: { RemoteInvokeResult: { id: 'type-a2a-remote-client', def: 'RemoteInvokeResult' }, send_streaming: { id: 'fn-a2a-client-stream-support', method: 'send_streaming' }, SendMessageRequest: { id: 'type-a2a-lf-sdk', def: 'SendMessageRequest' } },
        code: '// invoke = Java invokeStreaming(inputs, null) 镜像：流式收集 → 合并 → 注入 → flush\nself.ensure_started();\nlet mut request = serde_json::to_value(&inputs).unwrap_or_else(|_| Value::Object(Map::new()));\nlet outbound_message = transformer::prepare_outbound_message(&mut request)?;\nlet to = if timeout > 0.0 { timeout as f32 } else { A2A_DEFAULT_TIMEOUT };\nlet mut event_stream = client_stream::send_streaming(self.client.clone(), &request, to).await?;\n\nwhile let Some(item) = event_stream.next().await {\n    let event = item?;                       // 中途错误直接 Err\n    let value = event_merger::client_event_to_map(&event);\n    if let Some(t) = spec_mapper::extract_task_id_from_map(&value) { task_id = Some(t); }\n    raw_events.push(value);\n}\nlet merged = event_merger::merge_raw_events(&raw_events);\nlet map = enrich_assembled_result(merged, task_id.as_deref(), self.base_url.as_deref());\nremote_a2a_stream_bridge::flush_final_output_for_call(&merged_value, "", host_tool_call_id);\nOk(map)',
      },
      {
        exId: 'stream-steps',
        text: '**stream 详解（:690）**\n'
          + '①-④ 与 invoke 相同（ensure_started / prepare_outbound_message / timeout 解析 / send_streaming + 打点）；\n'
          + '⑤ 事件循环：每个事件转 map 后**原样**包成 RemoteStreamFrame{payload, done:false, error:None} 推入 Vec——不合并、不宿主转换（合并与 host-transform 由调用方 StreamingRemoteAgent 做）；\n'
          + '⑥ 结束后 log_merge_input + 合并快照只为 trace（帧本身保持原样给调用方）；\n'
          + '⑦ 末帧标记 done=true；远端零事件时合成单帧 {payload:None, done:true}（调用方据此结束）。',
        links: { RemoteStreamFrame: { id: 'type-a2a-remote-client', def: 'RemoteStreamFrame' }, StreamingRemoteAgent: 'type-streaming-remote-agent', send_streaming: { id: 'fn-a2a-client-stream-support', method: 'send_streaming' } },
        code: '// stream：原始 wire events 逐帧收集，合并留给调用方（StreamingRemoteAgent）\nwhile let Some(item) = event_stream.next().await {\n    let event = item?;                       // 中途错误直接 Err（镜像 Java poll loop）\n    let value = event_merger::client_event_to_map(&event);\n    frames.push(RemoteStreamFrame { payload: Some(value), done: Some(false), error: None });\n}\n// 末帧 done=true；空流合成单 done 帧\nif let Some(last) = frames.last_mut() { last.done = Some(true); }\nelse { frames.push(RemoteStreamFrame { payload: None, done: Some(true), error: None }); }\nOk(frames)',
      },
    ],
  },

  {
    id: 'type-a2a-client',
    module: '外部接口',
    name: 'A2aClient（A2A client 协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/a2a/client/mod.rs:167',
    highlight: true,
    top: 29,
    summary: 'A2A client trait（Send + Sync）：send_streaming / send_message / get_task / cancel_task / destroy / endpoint 六个抽象面。',
    detail: 'A2A client 协议（a2a/mod.rs:225，生产唯一实现是 LfA2aClient——注意 A2aRemoteClient 并不实现本 trait，它持有 Arc<LfA2aClient> 作更高层门面）：\n'
      + '1. 方法名对齐 a2a_client_lf::A2AClient——具体实现是薄包装，后端可整体替换而不动 trait；6 个方法**全部无默认实现**，实现者必须逐个提供；\n'
      + '2. send_streaming(request, timeout_seconds) 发消息并流回事件（SSE），每帧一个 A2aEvent；request 是宿主 inputs（{"query", "conversation_id"}），实际 SendMessageRequest 由 transformer 构建；\n'
      + '3. build_client(config)（mod.rs:270）是构造入口：A2aClientConfig → Arc<dyn A2aClient>（当前恒为 LfA2aClient，保留函数形态以镜像 mcp create_client 并留传输分发余地）。\n\n'
      + '为什么自建 trait 而不是直接用 a2a_client_lf::A2AClient：SDK 的 A2AClient 是泛型 struct（A2AClient<T: Transport>），方法暴露 SDK wire 类型（StreamResponse / A2AError / Task）；本仓对上 JNI / PyO3 需要统一 A2aEvent + BaseError——trait 充当类型墙与后端可替换面（方法名对齐只为薄包装），LfA2aClient 内部做映射（stream_response_to_event）。',
    detailLinks: { A2aRemoteClient: 'type-a2a-remote-client', A2aEvent: 'type-a2a-event', LfA2aClient: 'type-lf-a2a-client', SendMessageRequest: { id: 'type-a2a-lf-sdk', def: 'SendMessageRequest' }, A2aClientConfig: 'type-a2a-client-config' },
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'send_streaming(request, timeout_seconds)', params: '&Value, f32', returns: 'Result<A2aEventStream, BaseError>', returnsLinks: { A2aEventStream: { id: 'type-a2a-event', def: 'A2aEventStream' } }, desc: '【无默认实现】（async）发消息并流回事件（SSE）；每帧一个 A2aEvent', descLinks: { A2aEvent: 'type-a2a-event' } },
      { name: 'send_message(request, timeout_seconds)', params: '&Value, f32', returns: 'Result<String, BaseError>', desc: '【无默认实现】（async）非流式发送：跑完 send_streaming 取最终文本（*_chunk artifact 已过滤——镜像 Python A2ASSECallTool.invoke 的 last_text 逻辑）' },
      { name: 'get_task(task_id, timeout)', params: '&str, f32', returns: 'Result<serde_json::Value, BaseError>', desc: '【无默认实现】（async）tasks/get 查询任务，返回原始 Task JSON' },
      { name: 'cancel_task(task_id, timeout)', params: '&str, f32', returns: 'Result<serde_json::Value, BaseError>', desc: '【无默认实现】（async）tasks/cancel 取消任务，返回 cancelled Task JSON' },
      { name: 'destroy()', params: '无', returns: 'Result<(), BaseError>', desc: '【无默认实现】（async）拆除传输（镜像 Python client.close()）' },
      { name: 'endpoint()', params: '无', returns: '&str', desc: '【无默认实现】已配置的端点 URL' },
    ],
    java: {
      name: 'A2aClient（对应 a2a_client_lf::A2AClient）',
      location: 'A2A client 建连面（build_client 构造）',
      def: 'a2a-client-lf（三方 crate，方法名对齐源）',
      note: 'rust trait 方法名对齐 a2a_client_lf::A2AClient——LfA2aClient 薄包装即可，后端可替换。',
    },
  },

  {
    id: 'fn-remote-a2a-stream-bridge',
    module: '内部类',
    name: 'RemoteA2aStreamBridge（远端 A2A 流桥）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/remote_a2a_stream_bridge.rs:78',
    summary: 'A2A 帧 → SA 工具列的转发桥：按 tool_call_id 槽位绑定 emitter，宿主形状事件转 text_delta、终态输出 flush。',
    detail: 'A2A 帧 → SA 工具列的转发桥：\n'
      + '1. 槽位制：bind 按 tool_call_id 绑定「一次工具调用 + emitter」，barge 重叠轮各自持槽互不干扰（任意 OS 线程可 bind）；clear 按 call 清理（finally / RAII drop 语义）、clear_all 供测试与进程拆除；\n'
      + '2. 转发：forward_host_event 把宿主形状 A2A 事件（A2ATransformer.fromA2aResponse map）以 tool_result_text_delta 转发进工具列；_for_call 变体路由到显式 tool_call_id 槽；\n'
      + '3. flush：flush_final_output / _for_call 把终态输出作为增量推出（tracker.applySnapshot 语义——快照 chunk 每流只发一次，同文本已流式过则为空）。',
    detailLinks: { A2ATransformer: 'fn-a2a-transformer' },
    fresh: true,
    highlight: true,
    top: 21,
    request: [],
    response: [],
    methods: [
      { name: 'set_live_push_handler(handler)', params: 'Option<LivePushHandler>', paramsLinks: { LivePushHandler: { id: 'fn-remote-a2a-stream-bridge', def: 'LivePushHandler' } }, returns: '()', desc: '安装进程级 live SSE push 处理器（宿主桥 OnLoad 调用，:72）' },
      { name: 'bind(...)', params: '一次工具调用 + emitter', returns: '()', desc: '绑定一个 tool_call_id 槽 + emitter 供 A2A 帧转发（:78，任意 OS 线程）；barge 重叠轮各自持槽' },
      { name: 'clear(tool_call_id)', params: '&str', returns: '()', desc: '清理单槽（:101）——始终在 finally / RAII drop 中按 call 调' },
      { name: 'clear_all()', params: '无', returns: '()', desc: '清全部槽（:115，测试 / 进程拆除；日常优先按 call clear）' },
      { name: 'has_emitter()', params: '无', returns: 'bool', desc: '是否任一槽持有 emitter（:120）' },
      { name: 'forward_host_event(event, fallback_tool_name)', params: '&Value, &str', returns: '()', desc: '宿主形状事件 → tool_result_text_delta 进工具列（:169）' },
      { name: 'forward_host_event_for_call(...)', params: '事件 + 显式 tool_call_id', returns: '()', desc: 'forward_host_event 的显式槽位路由版（:174）' },
      { name: 'flush_final_output(result, fallback_tool_name)', params: '&Value, &str', returns: '()', desc: '终态输出以增量推出（:281）——tracker.applySnapshot 语义（每流一次快照 chunk，同文本已流式为空白）' },
      { name: 'flush_final_output_for_call(...)', params: '结果 + 显式 tool_call_id', returns: '()', desc: 'flush_final_output 的显式槽位路由版（:286）——execute_remote_a2a_streaming 结算时按 call flush' },
    ],
    privateMethods: [
      { name: 'slot_key(tool_call_id)', params: '&str', returns: 'String', desc: '槽键（:128）：空 call id 折叠为 "_anon"（legacy 单工具路径）' },
      { name: 'resolve_slot_key(map, preferred_call_id, fallback_tool_name)', params: '&HashMap<String, BridgeState>, Option<&str>, &str', paramsLinks: { BridgeState: { id: 'fn-remote-a2a-stream-bridge', def: 'BridgeState' } }, returns: 'Option<String>', desc: '选槽（:139）：显式 call_id 命中优先 → 唯一槽 → 工具名唯一匹配；绝不跨 barge 重叠槽猜测' },
      { name: 'invoke_live_push(session_id, tool_call_id, tool_name, delta, display_style)', params: '&str, &str, &str, &str, Option<&str>', returns: 'bool', desc: '调 live SSE push 处理器（:381）；空 session / 空 delta 直接 false' },
      { name: 'should_forward_to_tool_column(event)', params: '&Value', returns: 'bool', desc: '转发过滤（:401）：无 result_type 转发；delegation_progress 仅 working/cancelled 阶段；answer/complete/completed 转发；display_style=result 兜底' },
      { name: 'is_answer_complete_type(result_type)', params: '&str', returns: 'bool', desc: 'answer / complete / completed 判定（:451，忽略大小写）' },
      { name: 'collect_metadata(event)', params: '&Value', returns: 'HashMap<String, String>', desc: '合并 metadata / _meta / artifact metadata（:457，putIfAbsent 序）' },
      { name: 'extract_artifact_text(event)', params: '&Value', returns: 'Option<String>', desc: '取文本（:493）：output → response → artifacts parts 拼接' },
      { name: 'extract_text_from_parts(parts)', params: '&Value', returns: 'Option<String>', desc: 'parts 提取（:528）：委托 a2a_map_utils::extract_text_from_parts' },
      { name: 'resolve_display_style(event)', params: '&Value', returns: 'Option<String>', desc: 'display_style（:532）：metadata → artifact metadata' },
      { name: 'scalar_non_blank_string(v)', params: '&Value', returns: 'Option<String>', desc: '任意标量非空白字符串化（:554，String.valueOf 语义）' },
      { name: 'resolve_artifact_status(event)', params: '&Value', returns: 'Option<i64>', desc: 'status 解析（:573）：Number 截断 intValue / 字符串 Integer.parseInt' },
      { name: 'first_status_raw(event)', params: '&Value', returns: 'Option<&Value>', desc: 'status 原始值读取（:582）：metadata → _meta → artifact metadata' },
      { name: 'bridges()', params: '无', returns: '&\'static Mutex<HashMap<String, BridgeState>>', returnsLinks: { BridgeState: { id: 'fn-remote-a2a-stream-bridge', def: 'BridgeState' } }, desc: '进程级槽表访问器（:61）：函数内 static CELL + OnceLock 惰性初始化——bind 写、clear/clear_all 删、forward/flush/has_emitter 读；进程内跨线程共享（Mutex 而非 thread_local）' },
      { name: 'live_push_slot()', params: '无', returns: '&\'static Mutex<Option<LivePushHandler>>', returnsLinks: { LivePushHandler: { id: 'fn-remote-a2a-stream-bridge', def: 'LivePushHandler' } }, desc: '进程级 live push 单槽位访问器（:66）：函数内 static CELL + OnceLock——set_live_push_handler 写、invoke_live_push 读' },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'LivePushHandler',
        path: 'crates/openjiuwen-core/src/duplexagent/remote_a2a_stream_bridge.rs:33',
        desc: '进程级 live SSE push 处理器类型别名：(session_id, tool_call_id, tool_name, delta, display_style) -> 是否接受——demo 侧（LiveChatToolColumnHub）安装；命中时 delta 直达客户端，避免写 emitter 后又被 streamAgentToClient 排干造成双发。',
        code: 'pub type LivePushHandler =\n    Arc<dyn Fn(&str, &str, &str, &str, Option<&str>) -> bool + Send + Sync + \'static>;',
      },
      {
        name: 'BridgeState',
        path: 'crates/openjiuwen-core/src/duplexagent/remote_a2a_stream_bridge.rs:36',
        desc: '单槽状态：emitter（会话流发射器，可 None）+ session_id / tool_call_id / tool_name + tracker（RemoteToolStreamTracker 流身份与去重）——bind 时创建、clear 时移除。',
        code: 'struct BridgeState {\n    emitter: Option<Arc<AgentStreamEventEmitter>>,\n    session_id: String,\n    tool_call_id: String,\n    tool_name: String,\n    tracker: RemoteToolStreamTracker,\n}',
      },
    ],
  },

  {
    id: 'fn-a2a-client-stream-support',
    module: '内部类',
    name: 'A2A client 流生命周期（a2a_client_task_support）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/a2a/client/a2a_client_task_support.rs:63',
    summary: 'wire SSE 之上的框架级生命周期：tasks/get 轮询兜底 + WORKING 快照 artifact 回放 + input_required 富化 + 超时恢复（client_stream 别名指向本模块）。',
    detail: 'A2A client 流生命周期协调层（a2a/mod.rs:70 `pub use client::a2a_client_task_support as client_stream` 的别名源——A2aRemoteClient.invoke / stream 里 client_stream::send_streaming 即本模块）：\n'
      + '1. wire client 只暴露 SSE 事件，本层补框架级生命周期——精确可释放态判定、周期 tasks/get 兜底（WORKING 快照中未见过的 artifact 回放为流中增量，镜像 Java forwardNewWorkingArtifactsFromTask）、超时/错误恢复、薄 input_required 事件富化（从远端 TaskStore 补全）；\n'
      + '2. 路由键剥离：HOST_TOOL_CALL_ID_KEY（_ojw_host_tool_call_id，JVM AbilityManager 加的工具栏槽位路由键）在请求上 wire 前剥离，绝不作为 A2A 元数据泄露到远端；\n'
      + '3. 轮询间隔：DEFAULT_GET_TASK_POLL_INTERVAL 500ms、下限 100ms（镜像 Java MIN_GET_TASK_POLL_INTERVAL_MILLIS）；env OPENJIUWEN_A2A_GET_TASK_POLL_INTERVAL_SECONDS 可调（core 无 JVM property，读 upper-snake env）。',
    detailLinks: { A2aEvent: 'type-a2a-event', A2aRemoteClient: 'type-a2a-remote-client', TaskStore: { id: 'type-a2a-lf-sdk', def: 'TaskStore' } },
    fresh: true,
    highlight: true,
    top: 20,
    request: [],
    response: [],
    methods: [
      { name: 'resolve_get_task_poll_interval()', params: '无', returns: 'Duration', desc: '解析 tasks/get 轮询间隔（:40）：env 秒数（小数）→ 毫秒，缺省 500ms、下限 100ms——镜像 Java resolveGetTaskPollIntervalMillis' },
      { name: 'send_streaming(client, request, timeout_seconds)', params: 'Arc<dyn A2aClient>, &serde_json::Value, f32', paramsLinks: { A2aClient: 'type-a2a-client' }, returns: 'Result<A2aEventStream, BaseError>', returnsLinks: { A2aEventStream: { id: 'type-a2a-event', def: 'A2aEventStream' } }, desc: '包装 wire 流 + 框架级生命周期（:63，client_stream 别名调用面）：返回流保持原事件形状，可释放快照以 A2aEvent::Task 呈现（JNI/Python 宿主无需第二套恢复协议）' },
    ],
    privateMethods: [
      { name: 'send_streaming_with_poll_interval(client, request, timeout_seconds, poll_interval)', params: 'Arc<dyn A2aClient>, &Value, f32, Duration', paramsLinks: { A2aClient: 'type-a2a-client' }, returns: 'Result<A2aEventStream, BaseError>', returnsLinks: { A2aEventStream: { id: 'type-a2a-event', def: 'A2aEventStream' } }, desc: '【主驱动 :98】剥离路由键 → client.send_streaming → deadline 超时 → 事件循环（forward_to_tool_column 转发、已见 artifact 维护、terminal 判定）→ tasks/get 轮询兜底（Releasable 产出 / Working 回放增量）→ input_required 富化' },
      { name: 'forward_to_tool_column(item, host_tool_call_id)', params: '&Result<A2aEvent, BaseError>, Option<&str>', paramsLinks: { A2aEvent: 'type-a2a-event' }, returns: '()', desc: 'wire 事件转宿主形状后经 remote_a2a_stream_bridge 转发工具列（:249）；host_tool_call_id 在 barge 多槽时钉精确槽位，None 回退唯一槽解析', descLinks: { remote_a2a_stream_bridge: 'fn-remote-a2a-stream-bridge' } },
      { name: 'needs_input_required_enrichment(events)', params: '&[serde_json::Value]', returns: 'bool', desc: '合并结果 result_type=input_required 且非 gated 时判定需要富化（:264）' },
      { name: 'fetch_releasable_task(client, task_id, timeout_seconds)', params: '&dyn A2aClient, Option<&str>, f32', paramsLinks: { A2aClient: 'type-a2a-client' }, returns: 'Option<serde_json::Value>', desc: '一次性 tasks/get 兜底（:276）：返回可释放快照（终态 / input-required），否则 None' },
      { name: 'poll_task_snapshot(client, task_id, timeout_seconds)', params: '&dyn A2aClient, Option<&str>, f32', paramsLinks: { A2aClient: 'type-a2a-client' }, returns: 'TaskSnapshot', desc: '单轮 tasks/get 轮询（:312）：三态 Releasable（终态/挂起，等待结束）/ Working（继续干活，看有无新 artifact）/ Miss（无 task_id 或调用失败）' },
      { name: 'working_artifact_update_events(task, seen_artifact_ids)', params: '&serde_json::Value, &HashSet<String>', returns: 'Vec<A2aEvent>', returnsLinks: { A2aEvent: 'type-a2a-event' }, desc: 'WORKING 快照中未见过的 artifact → artifact_update 事件回放（:338，final=false）——镜像 Java workingArtifactUpdatesFromTask + artifactToMappedUpdateEvent' },
      { name: 'extend_seen_artifact_ids(wire, seen)', params: '&serde_json::Value, &mut HashSet<String>', returns: '()', desc: '从 wire 事件（artifact / artifacts / artifact_update / task.artifacts）扩展已见 artifact id 集合（:395）' },
      { name: 'collect_artifact_ids(value, seen)', params: 'Option<&serde_json::Value>, &mut HashSet<String>', returns: '()', desc: '递归收集 artifactId / artifact_id（:410）' },
      { name: 'timeout_duration(timeout_seconds)', params: 'f32', returns: 'Option<Duration>', desc: '超时秒转 Duration（:431）；<=0 无超时' },
      { name: 'wait_for_deadline(deadline)', params: 'Option<Instant>', returns: '()', desc: 'sleep_until 到截止点；None 永久 pending（:435）' },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'DEFAULT_GET_TASK_POLL_INTERVAL',
        path: 'crates/openjiuwen-core/src/a2a/client/a2a_client_task_support.rs:49',
        desc: 'tasks/get 轮询默认间隔 500ms——镜像 Java A2A client 等 SSE 期间每 500ms 查 TaskStore。',
        descLinks: { TaskStore: { id: 'type-a2a-lf-sdk', def: 'TaskStore' } },
        code: 'pub const DEFAULT_GET_TASK_POLL_INTERVAL: Duration = Duration::from_millis(500);',
      },
      {
        name: 'MIN_GET_TASK_POLL_INTERVAL',
        path: 'crates/openjiuwen-core/src/a2a/client/a2a_client_task_support.rs:52',
        desc: '轮询间隔下限 100ms——镜像 Java MIN_GET_TASK_POLL_INTERVAL_MILLIS = 100。',
        code: 'pub const MIN_GET_TASK_POLL_INTERVAL: Duration = Duration::from_millis(100);',
      },
      {
        name: 'HOST_TOOL_CALL_ID_KEY',
        path: 'crates/openjiuwen-core/src/a2a/client/a2a_client_task_support.rs:75',
        desc: '保留请求键 "_ojw_host_tool_call_id"——JVM AbilityManager 注入的 SA tool_call_id 工具栏路由键；上 wire 前剥离，绝不作为 A2A 元数据泄露。',
        code: 'pub const HOST_TOOL_CALL_ID_KEY: &str = "_ojw_host_tool_call_id";',
      },
      {
        name: 'TaskSnapshot',
        path: 'crates/openjiuwen-core/src/a2a/client/a2a_client_task_support.rs:322',
        desc: '单轮 tasks/get 轮询的三态结果：Releasable（终态/input-required，等待结束，产出 Task 事件）/ Working（仍在干活，交 working_artifact_update_events 判定增量）/ Miss（无 task_id 或调用失败，本轮无事）。',
        code: 'enum TaskSnapshot {\n    Releasable(serde_json::Value),\n    Working(serde_json::Value),\n    Miss,\n}',
      },
    ],
    examples: [
      {
        exId: 'poll-steps',
        text: '**send_streaming_with_poll_interval 详解（:98，主驱动）**\n'
          + '① 前置：剥离 HOST_TOOL_CALL_ID_KEY 路由键（绝不进 wire）→ client.send_streaming 拿真实 SSE 流 → deadline（timeout 秒后）→ interval_at(poll_interval) 起轮询钟（MissedTickBehavior::Skip 防积压）；\n'
          + '② 三分支 select 循环：SSE 事件到达——extract_task_id 抓 id、extend_seen_artifact_ids 记账、yield 原事件；releasable 时若 input_required 且 needs_input_required_enrichment 判富化 → fetch_releasable_task 拉完整快照 yield Task 后 break；Err 时先 fetch_releasable_task 兜底（拉到就 yield Task 收尾）否则 yield Err；流尽置 source_ended；\n'
          + '③ poll.tick（有 task_id 时）——poll_task_snapshot 单轮 tasks/get 兜底：Releasable → yield Task break；Working → working_artifact_update_events 把未见过的 artifact 回放为增量（镜像 Java forwardNewWorkingArtifactsFromTask，delegation_progress 不用憋到终态帧）；Miss 无事；\n'
          + '④ wait_for_deadline——超时前的最后一次 poll_task_snapshot（同 Java 报超时前的 final poll）：可释放快照正常结算（不失败），Working 增量照转，最后 yield RemoteAgentExecutionTimeout 收尾；\n'
          + '⑤ 外层 forwarded 流：逐事件 forward_to_tool_column 转发 SA 工具列（host_tool_call_id 钉 barge 精确槽位，None 回退唯一槽解析）后原样 yield。\n\n'
          + '两层 stream! 的关系（洋葱式）：coordinated 是芯——把 SSE 源流 + tasks/get 轮询 + 超时三分支合成一条"协调后"的事件流；forwarded 是壳——逐事件先 forward_to_tool_column 旁路转发再原样 yield，事件本身一字不改。stream! 宏是惰性的：里面的代码只有被 next().await poll 时才执行，所以 coordinated 从未被直接消费，是 forwarded 的循环在逐个拉它。分两层是单一职责：芯管"事件从哪来、怎么兜底"，壳管"事件去哪展示"（旁路是纯 side effect，且 host_tool_call_id 是 ① 从 request 剥下的外层上下文，不属于流内部状态）。Box::pin 的作用：select! 与被 while let 拉取的流都要满足 Unpin，async 流默认不 Unpin——Box::pin 钉在堆上固定地址才能被安全拉取。',
        links: { A2aEvent: 'type-a2a-event', HOST_TOOL_CALL_ID_KEY: { id: 'fn-a2a-client-stream-support', def: 'HOST_TOOL_CALL_ID_KEY' }, extend_seen_artifact_ids: { id: 'fn-a2a-client-stream-support', method: 'extend_seen_artifact_ids' }, needs_input_required_enrichment: { id: 'fn-a2a-client-stream-support', method: 'needs_input_required_enrichment' }, fetch_releasable_task: { id: 'fn-a2a-client-stream-support', method: 'fetch_releasable_task' }, poll_task_snapshot: { id: 'fn-a2a-client-stream-support', method: 'poll_task_snapshot' }, working_artifact_update_events: { id: 'fn-a2a-client-stream-support', method: 'working_artifact_update_events' }, wait_for_deadline: { id: 'fn-a2a-client-stream-support', method: 'wait_for_deadline' }, forward_to_tool_column: { id: 'fn-a2a-client-stream-support', method: 'forward_to_tool_column' } },
        code: '// :98 主驱动（完整版）\nasync fn send_streaming_with_poll_interval(\n    client: Arc<dyn A2aClient>,\n    request: &Value,\n    timeout_seconds: f32,\n    poll_interval: Duration,\n) -> Result<A2aEventStream, BaseError> {\n    // ① 剥 JVM 工具栏路由键——绝不进 wire\n    let host_tool_call_id = request\n        .as_object()\n        .and_then(|obj| obj.get(HOST_TOOL_CALL_ID_KEY))\n        .and_then(Value::as_str)\n        .map(str::to_string);\n    let wire_request = match request.as_object() {\n        Some(obj) if host_tool_call_id.is_some() => {\n            let mut stripped = obj.clone();\n            stripped.remove(HOST_TOOL_CALL_ID_KEY);\n            Value::Object(stripped)\n        }\n        _ => request.clone(),\n    };\n\n    // 真实 SSE 流 + 超时截止点 + 轮询钟\n    let source = client.send_streaming(&wire_request, timeout_seconds).await?;\n    let deadline = timeout_duration(timeout_seconds).map(|d| Instant::now() + d);\n    let get_task_timeout = timeout_seconds;\n\n    let coordinated = stream! {\n        let mut source = source;\n        let mut task_id: Option<String> = None;\n        let mut observed_events = Vec::new();\n        let mut seen_artifact_ids: HashSet<String> = HashSet::new();\n        let mut source_ended = false;\n        let mut poll = time::interval_at(Instant::now() + poll_interval, poll_interval);\n        poll.set_missed_tick_behavior(MissedTickBehavior::Skip);\n\n        loop {\n            tokio::select! {\n                // ② SSE 事件分支\n                item = source.next(), if !source_ended => {\n                    match item {\n                        Some(Ok(event)) => {\n                            if let Some(id) = extract_task_id(&event) {\n                                task_id = Some(id);\n                            }\n                            let input_required = is_input_required_client_event(&event);\n                            let releasable = is_releasable_client_event(&event);\n                            let wire = client_event_to_map(&event);\n                            extend_seen_artifact_ids(&wire, &mut seen_artifact_ids);\n                            observed_events.push(wire);\n                            yield Ok(event);\n                            if releasable {\n                                // 薄 input_required 事件：拉完整快照富化\n                                if input_required && needs_input_required_enrichment(&observed_events) {\n                                    if let Some(task) = fetch_releasable_task(\n                                        client.as_ref(), task_id.as_deref(), get_task_timeout).await {\n                                        yield Ok(A2aEvent::Task { task });\n                                    }\n                                }\n                                break;\n                            }\n                        }\n                        Some(Err(error)) => {\n                            // 出错先兜底：还能拉到可释放快照就以 Task 正常收尾\n                            if let Some(task) = fetch_releasable_task(\n                                client.as_ref(), task_id.as_deref(), get_task_timeout).await {\n                                yield Ok(A2aEvent::Task { task });\n                                break;\n                            }\n                            yield Err(error);\n                            break;\n                        }\n                        None => source_ended = true,\n                    }\n                }\n                // ③ 周期 tasks/get 兜底（有 task_id 才轮询）\n                _ = poll.tick(), if task_id.is_some() => {\n                    match poll_task_snapshot(client.as_ref(), task_id.as_deref(), get_task_timeout).await {\n                        TaskSnapshot::Releasable(task) => {\n                            yield Ok(A2aEvent::Task { task });\n                            break;\n                        }\n                        TaskSnapshot::Working(task) => {\n                            // 未见过的 artifact 回放为流中增量（delegation_progress 不用憋到终态帧）\n                            let updates = working_artifact_update_events(&task, &seen_artifact_ids);\n                            for event in updates {\n                                let wire = client_event_to_map(&event);\n                                extend_seen_artifact_ids(&wire, &mut seen_artifact_ids);\n                                observed_events.push(wire);\n                                yield Ok(event);\n                            }\n                        }\n                        TaskSnapshot::Miss => {}\n                    }\n                }\n                // ④ 超时：报错前的最后一次轮询\n                _ = wait_for_deadline(deadline) => {\n                    match poll_task_snapshot(client.as_ref(), task_id.as_deref(), get_task_timeout).await {\n                        TaskSnapshot::Releasable(task) => {\n                            yield Ok(A2aEvent::Task { task });\n                            break;\n                        }\n                        TaskSnapshot::Working(task) => {\n                            let updates = working_artifact_update_events(&task, &seen_artifact_ids);\n                            for event in updates {\n                                let wire = client_event_to_map(&event);\n                                extend_seen_artifact_ids(&wire, &mut seen_artifact_ids);\n                                observed_events.push(wire);\n                                yield Ok(event);\n                            }\n                        }\n                        TaskSnapshot::Miss => {}\n                    }\n                    yield Err(build_error(\n                        StatusCode::RemoteAgentExecutionTimeout,\n                        format!("A2A stream timed out after {timeout_seconds}s"),\n                    ));\n                    break;\n                }\n            }\n        }\n    };\n\n    // ⑤ 逐事件转发 SA 工具列后原样产出\n    let forwarded = stream! {\n        let mut pinned = Box::pin(coordinated);\n        while let Some(item) = pinned.next().await {\n            forward_to_tool_column(&item, host_tool_call_id.as_deref());\n            yield item;\n        }\n    };\n    Ok(Box::pin(forwarded))\n}',
      },
    ],
  },

  {
    id: 'fn-a2a-serve-with-listener',
    module: '外部接口',
    name: 'A2A 服务化（serve / serve_with_shutdown / serve_with_listener）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/a2a/server/lf_axum_server.rs:63',
    summary: 'A2A 服务发布三入口（三层委托）：serve → serve_with_shutdown → serve_with_listener，Tokio/Axum 替代 Spring 宿主。',
    detail: 'serve_with_listener(card, executor, listener, shutdown, health_json) 是实际启动网络服务的异步入口。调用方先 bind TcpListener，再把 listener 所有权交给函数；这允许先读取 OS 分配的端口、规避测试端口冲突，或复用宿主已经协调好的监听地址。若希望函数根据 SocketAddr 自行 bind，可使用 serve_with_shutdown；不需要 shutdown 和健康检查时还可使用 serve。\n\n'
      + '函数用 executor 和新的 InMemoryTaskStore 创建 DefaultRequestHandler，再组合三类 Axum 路由：POST /a2a/jsonrpc/ 由 A2A JSON-RPC router 处理 message/send、message/stream、tasks/get、tasks/cancel 等协议方法；GET /.well-known/agent-card.json 返回传入的协议 AgentCard；health_json=Some(value) 时额外挂载 GET /health 并返回该 JSON，None 时路由不存在。InMemoryTaskStore 属于本次 server 实例，不是外部持久化存储。\n\n'
      + 'card 是 a2a SDK 的协议 AgentCard，不是 openjiuwen single_agent::AgentCard。可以用 build_card_from_json 从简化 JSON 构造；card.supported_interfaces 中公布的 JSONRPC URL 应与 listener 的对外地址及 /a2a/jsonrpc/ 路径一致，否则客户端会从 Well-Known 卡发现到错误 endpoint。executor 是泛型 AgentExecutor；使用 RustA2aExecutor 时，应提前用相同 agent_id 完成本地 Agent 注册。\n\n'
      + '该 async 函数是长期运行任务，不返回 server handle：await 会一直持续到 shutdown future 完成或 Axum server 出错。shutdown 完成后 with_graceful_shutdown 停止服务并使正常路径返回 Ok(())；服务错误转换成 StatusCode::SysOperationError 对应的 BaseError。常见做法是 tokio::spawn 运行它，并用 oneshot receiver 作为 shutdown。\n\n'
      + '边界：函数不会替调用方注册 Agent，也不会自动注销 registry；它也没有在此层安装 TLS、鉴权或 CORS 中间件。直接绑定公网地址前，宿主需要自行提供相应的网络安全边界。',
    detailLinks: {
      TcpListener: { id: 'fn-a2a-serve-with-listener', def: 'TcpListener' },
      AgentCard: 'fn-a2a-build-card-from-json',
      build_card_from_json: 'fn-a2a-build-card-from-json',
      RustA2aExecutor: 'type-rust-a2a-executor',
      Agent: 'type-duplex-react-agent',
      register: 'fn-a2a-register-duplex-agent',
      BaseError: 'type-base-error',
      serve_with_listener: { id: 'fn-a2a-serve-with-listener', method: 'serve_with_listener' },
      AgentExecutor: { id: 'type-a2a-lf-sdk', def: 'AgentExecutor' },
      DefaultRequestHandler: { id: 'type-a2a-lf-sdk', def: 'DefaultRequestHandler' },
      InMemoryTaskStore: { id: 'type-a2a-lf-sdk', def: 'InMemoryTaskStore' },
    },

    fresh: true,
    highlight: true,
    top: 3,
    methods: [
      { name: 'serve(card, executor, addr)', params: 'AgentCard, E, SocketAddr', paramsLinks: { AgentCard: 'fn-a2a-build-card-from-json', SocketAddr: { id: 'fn-a2a-serve-with-listener', def: 'SocketAddr' } }, returns: 'Result<(), BaseError>', desc: '最简入口（:63）：无优雅停机（shutdown = pending()）、无 /health；服务停止（监听错误/进程退出）才返回；需要停机把手的调用方（JNI nativeShutdown）改用 serve_with_shutdown', descLinks: { serve_with_shutdown: { id: 'fn-a2a-serve-with-listener', method: 'serve_with_shutdown' } } },
      { name: 'serve_with_shutdown(card, executor, addr, shutdown, health_json)', params: 'AgentCard, E, SocketAddr, F, Option<Value>', paramsLinks: { AgentCard: 'fn-a2a-build-card-from-json', SocketAddr: { id: 'fn-a2a-serve-with-listener', def: 'SocketAddr' } }, returns: 'Result<(), BaseError>', desc: '优雅停机版（:82）：shutdown（Future<Output=()> + Send + \'static）完成 → with_graceful_shutdown 停止接新连接并排空；JNI nativeServe 以 oneshot receiver 作 shutdown、nativeShutdown 发送触发；health_json 可选；bind 后委托 serve_with_listener', descLinks: { serve_with_listener: { id: 'fn-a2a-serve-with-listener', method: 'serve_with_listener' } } },
      { name: 'serve_with_listener(card, executor, listener, shutdown, health_json)', nameLinks: { 'serve_with_listener(card, executor, listener, shutdown, health_json)': { id: 'fn-a2a-serve-with-listener', ex: 'serve-steps' } }, params: 'AgentCard, E, TcpListener, F, Option<Value>', paramsLinks: { AgentCard: 'fn-a2a-build-card-from-json', TcpListener: { id: 'fn-a2a-serve-with-listener', def: 'TcpListener' } }, returns: 'Result<(), BaseError>', desc: '预绑定监听器版（:109，实际实现）：DefaultRequestHandler + InMemoryTaskStore → /a2a/jsonrpc/ JSON-RPC + agent-card 路由 + 可选 GET /health；jiuwen-va bbp_demo 直用（发布 Media A2A 的第三步）——方法名可点跳下方详解', descLinks: { DefaultRequestHandler: { id: 'type-a2a-lf-sdk', def: 'DefaultRequestHandler' }, InMemoryTaskStore: { id: 'type-a2a-lf-sdk', def: 'InMemoryTaskStore' } } },
    ],
    request: [
      { name: 'card', type: 'a2a::AgentCard', link: 'fn-a2a-build-card-from-json', required: true, desc: '对外发布的协议卡；Well-Known 端点原样返回该卡。可由 build_card_from_json 构造，不是 openjiuwen AgentCard', descLinks: { build_card_from_json: 'fn-a2a-build-card-from-json', 'openjiuwen AgentCard': 'type-agent-card' } },
      { name: 'executor', type: 'E: AgentExecutor', typeLinks: { AgentExecutor: { id: 'type-a2a-lf-sdk', def: 'AgentExecutor' } }, required: true, desc: '每个 A2A 请求的执行实现；常用 RustA2aExecutor，它按 agent_id 从本地 registry 查找 Agent', descLinks: { RustA2aExecutor: 'type-rust-a2a-executor', Agent: 'type-duplex-react-agent' } },
      { name: 'listener', type: 'tokio::net::TcpListener', typeLinks: { TcpListener: { id: 'fn-a2a-serve-with-listener', def: 'TcpListener' } }, required: true, desc: '已经 bind 的监听器，按值移入 server；可先通过 local_addr() 得到 OS 分配端口并据此生成 Agent Card endpoint' },
      { name: 'shutdown', type: 'F: Future<Output = ()> + Send + \'static', required: true, desc: '完成时触发 Axum graceful shutdown；std::future::pending() 表示不主动停止' },
      { name: 'health_json', type: 'Option<serde_json::Value>', required: true, desc: 'Some(value) 挂载 GET /health 并返回 value；None 不创建健康检查路由' },
    ],
    response: [
      { name: '—', type: 'Result<(), BaseError>', desc: 'shutdown 后正常结束返回 Ok(())；Axum serve 失败返回 SysOperationError', typeLinks: { BaseError: 'type-base-error' } },
    ],
    defsTitle: '路由与生命周期 · 相关定义',
    defs: [
      {
        name: '发布端点',
        path: 'crates/openjiuwen-core/src/a2a/server/lf_axum_server.rs:125',
        desc: 'JSON-RPC 与 Agent Card 始终挂载；健康检查由 health_json 控制。',
        code: 'POST /a2a/jsonrpc/               → A2A JSON-RPC\nGET  /.well-known/agent-card.json → 协议 AgentCard\nGET  /health                      → 仅 health_json=Some 时存在',
        codeLinks: { AgentCard: 'fn-a2a-build-card-from-json' },
      },
      {
        name: '三个 server 入口',
        path: 'crates/openjiuwen-core/src/a2a/server/lf_axum_server.rs:53',
        desc: '三者使用同一套 handler/router；区别在 listener 由谁 bind、是否支持 shutdown 和健康检查。',
        code: 'serve(card, executor, addr)\n  → 内部 bind；无主动 shutdown；无 /health\n\nserve_with_shutdown(card, executor, addr, shutdown, health_json)\n  → 内部 bind；支持 shutdown 和 /health\n\nserve_with_listener(card, executor, listener, shutdown, health_json)\n  → 使用预绑定 listener；支持 shutdown 和 /health',
      },
      {
        name: 'Server 组装',
        path: 'crates/openjiuwen-core/src/a2a/server/lf_axum_server.rs:121',
        desc: '每次调用创建独立的内存 task store，并把调用方 executor 放进默认请求处理器。',
        descLinks: { executor: 'type-rust-a2a-executor' },
        code: 'executor + InMemoryTaskStore\n  → DefaultRequestHandler\n  → jsonrpc_router + agent_card_router + optional /health\n  → axum::serve(listener)\n  → with_graceful_shutdown(shutdown)',
      },
      {
        name: 'SocketAddr',
        path: 'std::net::SocketAddr（标准库类型）',
        desc: 'IP 地址 + 端口。serve / serve_with_shutdown 用它在 bind 前表示监听地址（"127.0.0.1:0" 让 OS 分配端口）；serve_with_listener 则跳过了它——调用方自己 bind 好 TcpListener。',
      },
      {
        name: 'TcpListener',
        path: 'tokio::net::TcpListener（tokio 类型）',
        desc: '预绑定的 TCP 监听器。serve_with_listener 接受它而不是 SocketAddr：测试绑 127.0.0.1:0 免端口冲突；与 Java sidecar 共端口的场景由调用方持 listener 直入。',
      },
      {
        name: 'EchoExecutor',
        path: 'crates/openjiuwen-core/src/a2a/server/a2a_agent_card_builder.rs:253',
        desc: 'pub(crate) 测试/演示用执行器（AgentExecutor 实现）：把用户 query 逐字回显成 chunk 事件 + result artifact + 终态 Task(Completed)。serve_with_listener_echo_round_trip 用它走完整 transport 栈；serve_echo 也用它起 echo 服务。',
      },
    ],
    examplesTitle: '示例与 serve_with_listener 详解',
    examples: [
      {
        text: '下面使用 127.0.0.1:0 让操作系统选择空闲端口，再用实际地址生成协议卡。示例假设 media-agent 已通过 register_duplex_react_agent 登记；server 在独立 Tokio task 中运行，oneshot 用于优雅关闭。',
        links: { build_card_from_json: 'fn-a2a-build-card-from-json', register_duplex_react_agent: 'fn-a2a-register-duplex-agent', RustA2aExecutor: 'type-rust-a2a-executor' },
        code: 'use openjiuwen_core::a2a::{\n    agent_card_builder::build_card_from_json,\n    executor::RustA2aExecutor,\n    server::serve_with_listener,\n};\nuse serde_json::json;\nuse tokio::net::TcpListener;\n\nlet listener = TcpListener::bind("127.0.0.1:0").await?;\nlet addr = listener.local_addr()?;\nlet endpoint = format!("http://{addr}/a2a/jsonrpc/");\nlet card = build_card_from_json(&json!({\n    "name": "media-agent",\n    "description": "处理媒体查询",\n    "endpoint": endpoint,\n    "capabilities": { "streaming": true }\n}))?;\n\n// media-agent 必须已经在对应 registry 中注册。\nlet executor = RustA2aExecutor::new("media-agent");\nlet (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();\n\nlet server_task = tokio::spawn(async move {\n    serve_with_listener(\n        card,\n        executor,\n        listener,\n        async move { let _ = shutdown_rx.await; },\n        Some(json!({"status": "ok"})),\n    )\n    .await\n});\n\n// 应用退出时触发 graceful shutdown。\nlet _ = shutdown_tx.send(());\nserver_task.await??;',
      },
      {
        exId: 'serve-steps',
        text: '**serve_with_listener 详解（:109-151）**\n'
          + '① 组装处理器（:121-124）：Arc::new(DefaultRequestHandler::new(executor, InMemoryTaskStore::default()))——executor 是 AgentExecutor 泛型（demo 传 RustA2aExecutor，执行经注册表解析 agent），任务存内存（A2aTaskStore 槽位，内容不跨重启；持久化场景换 RedisA2aTaskStore——JNI 跨实例续跑路径）；\n'
          + '② JSON-RPC 路由（:129）：jsonrpc_router 把路由挂在 "/"，nest 到 /a2a/jsonrpc/——POST 端点为 /a2a/jsonrpc/（尾斜杠，匹配 nav/pc 约定与 client endpoint URL）；axum nest 让 /a2a/jsonrpc 与 /a2a/jsonrpc/ 都能命中；\n'
          + '③ 卡发现路由（:130）：给服务挂"自我介绍"接口——A2A 协议规定客户端先 GET /.well-known/agent-card.json 拿 agent 卡（name / description / supportedInterfaces.url / capabilities），再按卡上的 url 发 JSON-RPC。实现三步：StaticAgentCard::new(card) 把发布卡包成静态 producer（只会回答"我的卡就是这张"）→ Arc 共享给多线程路由 → agent_card_router(producer) 生成一个只含"GET 固定路径 → 返回 producer 的卡"的子路由器；最后 merge 进 app，与 ② 的 JSON-RPC 路由并存（demo 里的 discover_card 就是请求这个地址）；\n'
          + '④ 可选 /health（:131-137）：health_json 为 Some(body) 时挂 GET /health 直接返回 body——axum::Json 包裹保证 Content-Type: application/json；镜像 jiuwen_sa /health 探测（core_backend + model），PyO3 nav/pc 侧 WebUI 据此判别 python/rust 内核；None 不挂此路由；\n'
          + '⑤ 起服务（:140-150）：listener.local_addr() 打 listening 日志 → axum::serve(listener, app.into_make_service()).with_graceful_shutdown(shutdown).await——shutdown 完成时停止接新连接并排空在途请求；axum 错误转 SysOperationError。\n'
          + '⑥ handler 怎么进 server：handler 不直接传给 axum::serve——① 组装 Arc<DefaultRequestHandler> → ② jsonrpc_router(handler) 把它包进 JsonRpcState{handler} 挂为路由 state（axum .with_state）→ merge 成总路由 app → ⑤ axum::serve(listener, app)。每个 JSON-RPC 请求进来时 handle_jsonrpc 用 State(state) 提取器从路由 state 取回 handler 处理（这也是 handler 必须包 Arc 的原因——state 被多线程克隆共享）；card_router 同套路（agent_card_router 把 StaticAgentCard 放进 state）。\n\n'
          + 'e2e 保障：serve_with_listener_echo_round_trip 测试用真实 LF client 走完整 transport 栈（axum router → jsonrpc_router → DefaultRequestHandler → EchoExecutor → SSE 回 client）。',
        links: { DefaultRequestHandler: { id: 'type-a2a-lf-sdk', def: 'DefaultRequestHandler' }, InMemoryTaskStore: { id: 'type-a2a-lf-sdk', def: 'InMemoryTaskStore' }, AgentExecutor: { id: 'type-a2a-lf-sdk', def: 'AgentExecutor' }, RustA2aExecutor: 'type-rust-a2a-executor', RedisA2aTaskStore: 'type-redis-a2a-task-store', A2aTaskStore: 'type-a2a-task-store', agent_card_router: { id: 'type-a2a-lf-sdk', def: 'agent_card_router' }, StaticAgentCard: { id: 'type-a2a-lf-sdk', def: 'StaticAgentCard' }, EchoExecutor: { id: 'fn-a2a-serve-with-listener', def: 'EchoExecutor' } },
        code: '// ① 处理器（executor + 内存任务存储）\nlet handler = Arc::new(DefaultRequestHandler::new(executor, InMemoryTaskStore::default()));\n\n// ② JSON-RPC 路由："/" 挂进 /a2a/jsonrpc/（尾斜杠，匹配 client endpoint）\nlet jsonrpc = axum::Router::new().nest("/a2a/jsonrpc/", jsonrpc_router(handler));\n\n// ③ agent-card 路由：/.well-known/agent-card.json\nlet card_router = agent_card_router(Arc::new(StaticAgentCard::new(card)));\nlet mut app = jsonrpc.merge(card_router);\n\n// ④ 可选 /health（axum::Json 保证 Content-Type）\nif let Some(body) = health_json {\n    app = app.route("/health", axum::routing::get(move || async move { axum::Json(body) }));\n}\n\n// ⑤ 起服务 + 优雅停机\nlet addr = listener.local_addr().map(|a| a.to_string()).unwrap_or_else(|_| "unknown".to_string());\nlog::info!("a2a server listening on {addr}");\naxum::serve(listener, app.into_make_service())\n    .with_graceful_shutdown(shutdown)\n    .await\n    .map_err(|e| build_error(StatusCode::SysOperationError, format!("axum serve: {e}")))?;\nOk(())',
      },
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
        path: 'crates/openjiuwen-core/src/duplexagent/duplex_delegation_rails.rs',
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
    name: 'agent卡片构建（build_card_from_json / echo_agent_card / serve_echo）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/a2a/server/a2a_agent_card_builder.rs:29',
    summary: 'A2A server 侧卡构建三函数：JSON → 协议 AgentCard、demo echo 卡、echo 起服务（自检）。',
    detail: 'A2A server 侧卡构建三函数（a2a_agent_card_builder.rs）：\n'
      + '1. build_card_from_json：把简化 JSON 解析为协议 AgentCard（serve_with_listener 的卡参数来源，demo 发布 Media A2A 用）；\n'
      + '2. echo_agent_card（pub(crate)）：demo 卡 "rust-echo"——单 JSON-RPC interface + streaming capability，测试/自检用；\n'
      + '3. serve_echo（async）：serve(echo_agent_card, EchoExecutor, addr) 便捷起 echo 服务（e2e 自检）。\n\n'
      + '注意：这里的 AgentCard 是 a2a SDK 的协议卡（a2a-lf agent_card.rs），不是 openjiuwen single_agent::AgentCard。',
    detailLinks: { serve_with_listener: { id: 'fn-a2a-serve-with-listener', method: 'serve_with_listener' }, EchoExecutor: { id: 'fn-a2a-serve-with-listener', def: 'EchoExecutor' }, 'openjiuwen single_agent::AgentCard': 'type-agent-card', AgentCard: { id: 'type-a2a-lf-sdk', def: 'AgentCard' } },
    fresh: true,
    highlight: true,
    top: 20,
    methods: [
      { name: 'build_card_from_json(json)', params: '&serde_json::Value', returns: 'Result<AgentCard, BaseError>', returnsLinks: { AgentCard: { id: 'type-a2a-lf-sdk', def: 'AgentCard' } }, desc: 'JSON → 协议卡（:29）：name / description / version / supported_interfaces / capabilities / default modes / skills / provider / documentation_url / icon_url；security 三件套（schemes / requirements / signatures）Stage B-1 留空——rust server 暂不在 JSON-RPC 路径强制鉴权' },
      { name: 'echo_agent_card(endpoint_url)', params: '&str', returns: 'AgentCard', returnsLinks: { AgentCard: { id: 'type-a2a-lf-sdk', def: 'AgentCard' } }, desc: '【pub(crate)】demo 卡（:221）："rust-echo"，单 JSON-RPC interface 指向 endpoint_url + streaming: true' },
      { name: 'serve_echo(endpoint_url, addr)', params: '&str, SocketAddr', returns: 'Result<(), BaseError>', desc: '【async :216】便捷起 echo 服务：serve(echo_agent_card(endpoint_url), EchoExecutor, addr)——demo/e2e 自检', descLinks: { serve: { id: 'fn-a2a-serve-with-listener', method: 'serve' }, EchoExecutor: { id: 'fn-a2a-serve-with-listener', def: 'EchoExecutor' } } },
    ],
    examples: [
      {
        text: '真实调用点：jiuwen-va/src-tauri/src/bbp_demo.rs:1694（发布 Media A2A 时构造发布卡）。输入是简化 JSON——endpoint 简写映射为 supportedInterfaces[0]（protocolBinding 取默认 HTTP+JSON）；name / version 缺省回退默认值；capabilities 缺失字段按 SDK 工厂默认补；defaultInputModes / defaultOutputModes 未给时取 DEFAULT_* 常量。',
        links: { AgentCard: { id: 'type-a2a-lf-sdk', def: 'AgentCard' } },
        code: '// 输入：build_card_from_json 的简化 JSON（demo Media A2A）\nlet a2a_card = build_card_from_json(&json!({\n    "name": "media-agent",\n    "description": "车载多媒体领域 Agent：媒体搜索、播放、应用与界面操作",\n    "version": "1.0.0",\n    "endpoint": "http://127.0.0.1:45373/a2a/jsonrpc/",\n    "capabilities": {"streaming": true, "pushNotifications": false, "extendedAgentCard": false},\n    "skills": [{"id": "media-automation", "name": "Media Automation",\n        "description": "搜索媒体并执行已配置的媒体 MCP 工具", "tags": ["media", "mcp", "a2a"]}]\n}))?;',
      },
      {
        text: '构建后的完整协议卡（demo 实际 discovered Media AgentCard 日志）：endpoint → supportedInterfaces[0]（protocolBinding=HTTP+JSON、protocolVersion 默认）；defaultInputModes / defaultOutputModes 自动补 DEFAULT_*；其余字段原样透传。',
        links: { AgentCard: { id: 'type-a2a-lf-sdk', def: 'AgentCard' } },
        code: '// 输出：构建后的协议 AgentCard\n{\n    "name": "media-agent",\n    "description": "车载多媒体领域 Agent：媒体搜索、播放、应用与界面操作",\n    "version": "1.0.0",\n    "supportedInterfaces": [{\n        "protocolBinding": "HTTP+JSON",\n        "protocolVersion": "1.0",\n        "url": "http://127.0.0.1:45373/a2a/jsonrpc/"\n    }],\n    "capabilities": {"streaming": true, "pushNotifications": false, "extendedAgentCard": false},\n    "defaultInputModes": ["text/plain", "application/json"],\n    "defaultOutputModes": ["text/plain", "application/json"],\n    "skills": [{"id": "media-automation", "name": "Media Automation",\n        "description": "搜索媒体并执行已配置的媒体 MCP 工具", "tags": ["media", "mcp", "a2a"]}]\n}',
      },
    ],
  },

  {
    id: 'type-a2a-request-context',
    module: '外部数据结构',
    name: 'A2aRequestContext（A2A 请求上下文）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/a2a/server/a2a_request_context.rs:24',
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
        path: 'crates/openjiuwen-core/src/a2a/server/a2a_request_context.rs:79',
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
    path: 'crates/openjiuwen-core/src/a2a/server/a2a_task_execution_registry.rs:3',
    summary: 'A2A 任务执行注册表：task_id → AbortHandle（register / unregister / cancel）。',
    detail: 'A2A 任务执行注册表（cancel → abort 已真实接线）：\n'
      + '1. register(task_id, abort)：登记任务中止句柄（RegisteredExecution 包装 AbortHandle）；\n'
      + '2. unregister：条件注销（Arc 同一性判定）；cancel：按 task_id 中止（镜像 Java Thread.interrupt()）。',
    detailLinks: { RegisteredExecution: { id: 'type-a2a-task-execution-registry', def: 'RegisteredExecution' }, AbortHandle: { id: 'type-a2a-task-execution-registry', def: 'AbortHandle' } },
    fresh: true,
    highlight: true,
    top: 13,
    request: [],
    response: [],
    methods: [
      { name: 'register(task_id, abort)', params: '&str, AbortHandle', paramsLinks: { AbortHandle: { id: 'type-a2a-task-execution-registry', def: 'AbortHandle' } }, returns: 'Option<Arc<RegisteredExecution>>', returnsLinks: { RegisteredExecution: { id: 'type-a2a-task-execution-registry', def: 'RegisteredExecution' } }, desc: '登记执行句柄（:33）：空白 task_id 直接 None 不登记——镜像 Java guard；返回 Arc 是 unregister 的凭据', descLinks: { RegisteredExecution: { id: 'type-a2a-task-execution-registry', def: 'RegisteredExecution' } } },
      { name: 'unregister(task_id, execution)', params: '&str, &Arc<RegisteredExecution>', paramsLinks: { RegisteredExecution: { id: 'type-a2a-task-execution-registry', def: 'RegisteredExecution' } }, returns: 'bool', desc: '条件注销（:49）：仅登记该槽的 Arc（ptr_eq 同一性）可移除——stale worker 不能挤掉同 task_id 的新执行' },
      { name: 'cancel(task_id)', params: '&str', returns: 'bool', desc: '中止任务执行（:69）：abort() 镜像 Java Thread.interrupt()；槽保留给 worker 自己 unregister（interrupt 不注销）' },
    ],
    privateMethods: [
      { name: 'active()', params: '无', returns: '&\'static Mutex<HashMap<String, Arc<RegisteredExecution>>>', returnsLinks: { RegisteredExecution: { id: 'type-a2a-task-execution-registry', def: 'RegisteredExecution' } }, desc: '私有访问器：返回全局表（:25）——register / unregister / cancel 都经它加锁访问' },
      { name: 'ACTIVE', params: 'static', returns: 'OnceLock<Mutex<HashMap<String, Arc<RegisteredExecution>>>>', returnsLinks: { RegisteredExecution: { id: 'type-a2a-task-execution-registry', def: 'RegisteredExecution' } }, desc: '全局表变量（:26）：task_id → 执行句柄；函数内 static + OnceLock 惰性初始化，首访建空表' },
    ],
    defs: [
      {
        name: 'RegisteredExecution',
        path: 'crates/openjiuwen-core/src/a2a/server/a2a_task_execution_registry.rs:21',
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
    path: 'crates/openjiuwen-core/src/a2a/server/a2a_agent_handler.rs:31',
    summary: 'A2A 处理器协议：9 个方法——5 个无默认实现必须提供，4 个有默认实现（镜像 Java no-op / runner）。',
    detail: 'A2A 处理器协议（RustA2aExecutor 的底层执行面，镜像 Java A2aAgentHandler 接口）：\n'
      + '1. 5 个无默认实现：get_agent_name / get_agent_description / invoke / stream / cancel——实现者（RunnerA2aAgentHandler）必须提供；\n'
      + '2. 4 个有默认实现：has_pending_deferred_handoff（false）/ await_deferred_handoff（None）/ rearm_deferred_handoff（空操作）——镜像 Java 同名 no-op；runner(agent_id) 默认构造 RunnerA2aAgentHandler（镜像 Java A2aAgentHandler.runner(agentId)）；\n'
      + '3. rust 相对 Java 的适配（trait doc）：invoke / stream 改 async（Java 阻塞 Runner.runAgent 无 rust 双生）；stream 把 A2A wire StreamResponse 写进 tx（Java 返回 Iterator<Map> 由 processStreaming 再映射，rust 在驱动循环里直接映射）；awaitDeferredHandoff 的 (taskId, timeout, unit) 变 Duration + Option<Value>（对应 Java null）。',
    detailLinks: { RunnerA2aAgentHandler: 'type-runner-a2a-agent-handler', RustA2aExecutor: 'type-rust-a2a-executor', StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' } },
    fresh: true,
    highlight: true,
    top: 14,
    request: [],
    response: [],
    methods: [
      { name: 'get_agent_name()', params: '无', returns: 'String', desc: '【无默认实现，必须提供】agent 名——构造发布 AgentCard 用' },
      { name: 'get_agent_description()', params: '无', returns: 'String', desc: '【无默认实现，必须提供】agent 描述——构造发布 AgentCard 用' },
      { name: 'invoke(inputs, context)', params: 'Value, &A2aRequestContext', paramsLinks: { A2aRequestContext: 'type-a2a-request-context' }, returns: 'Result<Value, BaseError>', desc: '【无默认实现，必须提供】阻塞式调用（Java 语义）——rust 驱动流至完成返回终态载荷（async）' },
      { name: 'stream(inputs, context, tx)', params: 'Value, &A2aRequestContext, mpsc::Sender<Result<StreamResponse, A2AError>>', paramsLinks: { A2aRequestContext: 'type-a2a-request-context', StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' }, A2AError: { id: 'type-a2a-lf-sdk', def: 'A2AError' } }, returns: 'Result<(), BaseError>', desc: '【无默认实现，必须提供】流式调用（async）：A2A wire StreamResponse 写进 tx', descLinks: { StreamResponse: { id: 'type-a2a-lf-sdk', def: 'StreamResponse' } } },
      { name: 'cancel(task_id)', params: '&str', returns: '()', desc: '【无默认实现，必须提供】取消 in-flight 任务（实现者：RunnerA2aAgentHandler 走 A2aTaskExecutionRegistry.cancel）', descLinks: { RunnerA2aAgentHandler: 'type-runner-a2a-agent-handler', A2aTaskExecutionRegistry: 'type-a2a-task-execution-registry' } },
      { name: 'has_pending_deferred_handoff(a2a_task_id)', params: '&str', returns: 'bool', desc: '【默认实现】返回 false——镜像 Java no-op；实现者覆写为 DeferredA2aHandoffSettle.has_pending 透传', descLinks: { DeferredA2aHandoffSettle: 'type-deferred-a2a-handoff-settle' } },
      { name: 'await_deferred_handoff(a2a_task_id, timeout)', params: '&str, Duration', returns: 'Option<Value>', desc: '【默认实现】返回 None——镜像 Java return null；实现者覆写为 await_result 透传（async）' },
      { name: 'rearm_deferred_handoff(a2a_task_id)', params: '&str', returns: '()', desc: '【默认实现】空操作——镜像 Java no-op；progress 发布后重新武装槽位让终态还能到达' },
      { name: 'runner(agent_id)', params: 'impl Into<String>', returns: 'RunnerA2aAgentHandler', returnsLinks: { RunnerA2aAgentHandler: 'type-runner-a2a-agent-handler' }, desc: '【默认实现】构造 RunnerA2aAgentHandler::new(agent_id)——镜像 Java A2aAgentHandler.runner(agentId) 静态工厂' },
    ],
  },

  {
    id: 'fn-a2a-stream-mapper',
    module: '内部类',
    name: 'A2A 流事件映射（openjiuwen_a2a_agent_executor_mapper）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/a2a/server/stream/openjiuwen_a2a_agent_executor_mapper.rs:40',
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
    path: 'crates/openjiuwen-core/src/a2a/server/server_message_convert_util.rs:18',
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
    path: 'crates/openjiuwen-core/src/a2a/common/a2a_transformer.rs:7',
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
    path: 'crates/openjiuwen-core/src/a2a/client/mod.rs:144',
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
    defsTitle: '相关定义',
    defs: [
      {
        name: 'A2aEventStream',
        path: 'crates/openjiuwen-core/src/a2a/client/mod.rs:161',
        desc: 'A2A 流事件的类型别名：Pin<Box<dyn Stream<Item = Result<A2aEvent, BaseError>> + Send>>——send_streaming / invoke 返回流的统一形状（每帧 = Ok(事件) / Err(错误)）。',
        descLinks: { A2aEvent: 'type-a2a-event' },
        code: 'pub type A2aEventStream = Pin<Box<dyn Stream<Item = Result<A2aEvent, BaseError>> + Send>>;',
        codeLinks: { A2aEvent: 'type-a2a-event' },
      },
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
    path: 'crates/openjiuwen-core/src/a2a/client/mod.rs:77',
    summary: 'A2A client 配置：endpoint + streaming / verify_ssl / ssl_cert / auth_headers / card（镜像 Java RemoteClientConfig）。',
    detail: 'A2A client 配置（A2aRemoteClient 建连的配置面，serde Deserialize 反序列化产物）：\n'
      + '1. endpoint 是远端 agent 的 JSON-RPC URL；streaming 默认 true（SSE）——false 时 send_streaming 仍可用（LF SDK 对非流式 message/send 合成单事件）；\n'
      + '2. TLS / auth 三字段镜像 Java RemoteClientConfig：verify_ssl（默认 true，false 走 trust-all 显式豁免）、ssl_cert（PEM CA 路径而非证书体，经 validate_cert_path 沙箱校验）、auth_headers（每请求注入，逐请求重读——轮换 token 无需重建 client）——应用点见 A2A HTTP 客户端构造 页（build_http_client 消费 TLS 字段、AuthHeaderInterceptor 注入 auth 头）；\n'
      + '3. card：本地 openjiuwen AgentCard JSON（config.kwargs.card），用于构造 A2A client 卡（镜像 Java A2AAgentCardAdapter.toA2aAgentCard）；None 时回退占位卡。',
    detailLinks: { A2aRemoteClient: 'type-a2a-remote-client', 'openjiuwen AgentCard': 'type-agent-card', 'A2A HTTP 客户端构造': 'fn-a2a-http-clients' },
    fresh: true,
    highlight: true,
    top: 8,
    request: [],
    response: [],
    fields: [
      { name: 'endpoint', type: 'String', desc: '远端 agent 的 JSON-RPC URL' },
      { name: 'streaming', type: 'bool', desc: '默认 true（SSE）；false 时 send_streaming 仍可用（LF SDK 合成单事件）' },
      { name: 'verify_ssl', type: 'bool', desc: '默认 true 校验证书链（镜像 Java verifySsl）；false = trust-all 显式豁免' },
      { name: 'ssl_cert', type: 'Option<String>', desc: 'PEM CA 路径（不是证书体），经 validate_cert_path 沙箱校验' },
      { name: 'auth_headers', type: 'HashMap<String, String>', desc: '每请求注入的头；逐请求重读——轮换 token 无需重建 client' },
      { name: 'card', type: 'Option<serde_json::Value>', desc: '本地 openjiuwen AgentCard JSON；None 回退占位卡', descLinks: { AgentCard: 'type-agent-card' } },
    ],
    methods: [
      { name: 'new(endpoint)', params: 'impl Into<String>', returns: 'Self', desc: '按 endpoint 构造，其余字段取文档默认（streaming on / TLS 校验 / 无额外 CA / 无 auth 头）' },
      { name: 'with_streaming(endpoint, streaming)', params: 'impl Into<String>, bool', returns: 'Self', desc: 'new + 显式 streaming 标志' },
    ],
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
      + '2. agent_started / model_call_open / text_block_open：开启状态原子标志（compare_exchange 守卫，重复调用只发一次）；\n'
      + '3. open_tool_calls / open_tool_results / streamed_tool_result_ids：工具调用与结果簿记（去重 / 兜底判定）。\n\n'
      + '持 Arc<AgentSession>（共享会话内层）而非 AgentSessionApi——后者不可 Clone；emitter 只需读 agent-events 标志与写折叠 OutputSchema 帧，两者内层都暴露。',
    detailLinks: { AgentSession: 'type-agent-session', AgentSessionApi: 'type-agent-session-api', OutputSchema: 'type-output-schema', ParallelControllerStream: 'type-parallel-controller-stream' },
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'session', type: 'Arc<AgentSession>', typeLinks: { AgentSession: 'type-agent-session' }, desc: '共享会话内层（读 agent-events 标志 + 写流帧；ParallelControllerStream 读的同一活句柄）', descLinks: { ParallelControllerStream: 'type-parallel-controller-stream' } },
      { name: 'reply_id', type: 'String', desc: '回复流标识（new 时绑定 JNI streamCb，reply_id() 读）' },
      { name: 'agent_started / model_call_open / text_block_open', type: 'AtomicBool', desc: '开启状态机标志' },
      { name: 'open_tool_calls / open_tool_results', type: 'Mutex<HashSet<String>>', desc: '工具调用 / 结果开启簿记（insert/remove 去重）' },
      { name: 'streamed_tool_result_ids', type: 'Mutex<HashSet<String>>', desc: '已流式过的工具结果 id（fallback 文本判定）' },
    ],
    methods: [
      { name: 'maybe_create(session)', params: '&AgentSessionApi', paramsLinks: { AgentSessionApi: 'type-agent-session-api' }, returns: 'Option<Self>', desc: '条件构造（:79）：session 开启 agent events 才建（否则 None——镜像 Java maybeCreate）；clone 共享内层 Arc，不占 AgentSessionApi 所有权', descLinks: { AgentSessionApi: 'type-agent-session-api' } },
      { name: 'reply_id()', params: '无', returns: '&str', desc: '回复标识访问器（:86）' },
      { name: 'agent_start()', params: '无', returns: '()', desc: 'AGENT_START（:96）：compare_exchange(false→true) 守卫，只发一次' },
      { name: 'agent_result(result)', params: 'Map<String, Value>', returns: '()', desc: 'AGENT_RESULT（:106）：无条件写（payload 带 apply=snapshot）' },
      { name: 'agent_end()', params: '无', returns: '()', desc: 'AGENT_END（:110）：先 close_open_blocks 关残余块，再发结束事件' },
      { name: 'model_call_start()', params: '无', returns: '()', desc: 'MODEL_CALL_START（:115）：agent_start + close_text_block + CE 守卫' },
      { name: 'model_call_end(usage)', params: 'Map<String, Value>', returns: '()', desc: 'MODEL_CALL_END（:127）：close_text_block + CE(true→false) 守卫（usage 非空才带）' },
      { name: 'text_delta(text)', params: '&str', returns: '()', desc: '文本增量 3 参便捷版（:139）→ _with_seq(None, APPLY_DELTA)——镜像 Java textDelta(String)' },
      { name: 'text_delta_with_seq(text, seq, apply)', params: '&str, Option<i64>, Option<&str>', returns: '()', desc: '全参文本增量（:147）：空白跳过；自动 model_call_start + text_block_start(CE)；seq/apply 落在 wire 载荷（仓库外契约，rust 无回读）——镜像 Java textDelta(String, Long, String)' },
      { name: 'tool_call_start(tool_call_id, tool_name)', params: '&str, &str', returns: '()', desc: 'TOOL_CALL_START（:171）：agent_start；空白 no-op；open_tool_calls insert 去重（重复调用不发）' },
      { name: 'tool_call_end(tool_call_id, tool_name)', params: '&str, &str', returns: '()', desc: 'TOOL_CALL_END（:190）：空白 no-op；remove 成功才写' },
      { name: 'tool_result_start(tool_call_id, tool_name)', params: '&str, &str', returns: '()', desc: 'TOOL_RESULT_START（:203）：agent_start；空白 no-op；open_tool_results insert 去重' },
      { name: 'tool_result_text_delta(tool_call_id, tool_name, text, display_style, status)', params: '&str, &str, &str, Option<&str>, Option<i64>', returns: '()', desc: '工具结果文本增量 6 参便捷版（:224）→ _with_seq(None, delta)' },
      { name: 'tool_result_text_delta_with_seq(tool_call_id, tool_name, text, display_style, status, seq, apply)', params: '&str, &str, &str, Option<&str>, Option<i64>, Option<i64>, Option<&str>', returns: '()', desc: '全参工具结果增量（:247）：空白跳过；tool_result_start + streamed_tool_result_ids 登记 + 写全参事件' },
      { name: 'tool_result_text_delta_simple(tool_call_id, tool_name, text)', params: '&str, &str, &str', returns: '()', desc: '便捷版（:280）：无 display_style / status' },
      { name: 'tool_result_end(tool_call_id, tool_name, state)', params: '&str, &str, &str', returns: '()', desc: 'TOOL_RESULT_END（:284）：空白 no-op；open_tool_results remove 失败不发' },
      { name: 'tool_result_fallback_text(tool_call_id, tool_name, text)', params: '&str, &str, &str', returns: '()', desc: '兜底文本（:301）：仅当该 tool result 未流式过才发（streamed_tool_result_ids 判定）——镜像 Java toolResultFallbackText' },
      { name: 'close()', params: '无', returns: '()', desc: '强制关块（:345，drop guard 语义）：close_open_blocks——镜像 Java finalizer 路径（调用方未 agent_end 直接拆除时用）' },
    ],
    privateMethodsTitle: '私有辅助（5）',
    privateMethods: [
      { name: 'new(session, reply_id)', params: 'Arc<AgentSession>, String', paramsLinks: { AgentSession: 'type-agent-session' }, returns: 'Self', desc: '构造（:59）：notify_reply_id_bound 绑定 reply_id → 活动 JNI streamCb（live drain 不回退到最新 barge 回调）' },
      { name: 'next_reply_id()', params: '无', returns: 'String', desc: '（:29）32 hex 无横线 UUID——镜像 Java UUID.randomUUID().toString().replace("-", "")（用 replace 而非 simple()，压缩行为与 Java 一致）' },
      { name: 'write(event)', params: 'AgentStreamEvent', paramsLinks: { AgentStreamEvent: 'type-agent-stream-event' }, returns: '()', desc: '（:90）折叠写 OutputSchema 帧（write_agent_stream_event_inner），失败 warn 不抛', descLinks: { OutputSchema: 'type-output-schema' } },
      { name: 'close_text_block()', params: '无', returns: '()', desc: '（:316）CE(true→false) 守卫发 text_block_end' },
      { name: 'close_open_blocks()', params: '无', returns: '()', desc: '（:329）关文本块 + 关 model_call（发空 usage 的 model_call_end）' },
    ],
  },

  {
    id: 'type-a2a-task-store',
    module: '外部接口',
    name: 'A2aTaskStore（A2A 任务存储）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/a2a/server/tasks/a2a_task_store.rs:18',
    summary: 'A2A 任务存储：SDK TaskStore trait 的 re-export + redis(redis_url) 工厂（镜像 Java A2aTaskStore SPI）。',
    detail: 'A2A 任务存储（tasks 模块，镜像 Java A2aTaskStore SPI）：\n'
      + '1. A2aTaskStore 不是本仓新类型——`pub use a2a_server::TaskStore as A2aTaskStore`，SDK 任务持久化契约的 re-export（Java 侧是继承 SDK TaskStore 的接口，rust 复用 SDK trait 直通）；\n'
      + '2. redis(redis_url) 工厂返回 RedisA2aTaskStore（Redis 后端，多实例 A2A 任务续跑）。\n\n'
      + '被谁调用：A2aTaskStore trait 本身由 DefaultRequestHandler 的 task_store 槽位消费——serve_with_listener 传 InMemoryTaskStore；JNI 宿主桥（openjiuwen-jni/src/jni_a2a.rs:346）按 redis_url 构造 RedisA2aTaskStore 并经 builder.taskStore(...) 注入（跨 pod 任务续跑）。',
    detailLinks: { DefaultRequestHandler: { id: 'type-a2a-lf-sdk', def: 'DefaultRequestHandler' }, InMemoryTaskStore: { id: 'type-a2a-lf-sdk', def: 'InMemoryTaskStore' }, RedisA2aTaskStore: 'type-redis-a2a-task-store', serve_with_listener: { id: 'fn-a2a-serve-with-listener', method: 'serve_with_listener' } },
    fresh: true,
    highlight: true,
    top: 17,
    request: [],
    response: [],
    methods: [
      { name: 'redis(redis_url)', params: '&str', returns: 'Result<RedisA2aTaskStore, BaseError>', returnsLinks: { RedisA2aTaskStore: 'type-redis-a2a-task-store' }, desc: 'Redis 任务存储构造（镜像 Java A2aTaskStore.redis(String)）' },
    ],
  },

  {
    id: 'type-redis-a2a-task-store',
    module: '外部接口',
    name: 'RedisA2aTaskStore（Redis A2A 任务存储）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/a2a/server/tasks/redis_a2a_task_store.rs:78',
    summary: 'Redis 后端 A2A 任务存储：TaskStore 实现 + 乐观并发（version）+ RedisBackend 抽象（RealRedisBackend / InMemoryBackend）。',
    detail: 'Redis 后端的 A2A 任务存储（A2aTaskStore.redis 工厂的产物，多实例任务续跑）：\n'
      + '1. 存储信封：StoredTask{task, version} 序列化为 {"task":{...},"version":N}，key 前缀 KEY_PREFIX（"openjiuwen:a2a:task:"，镜像 Java KEY_PREFIX）——version 是乐观并发标记，create 用 SET NX 防重复创建、update 覆盖并递增；\n'
      + '2. RedisBackend 抽象（最小 Redis SPI，5 个命令方法）：RealRedisBackend（redis::Client，每次命令池取连接，镜像 Java 每调用 Jedis）与测试用 InMemoryBackend；\n'
      + '3. TaskStore 实现（SDK trait）：create / update / get / list——list 走 SCAN MATCH prefix* 全量拉取后内存过滤排序（SDK ListTasksRequest 过滤条件 + 更新/创建时间倒序）。\n\n'
      + '构造路径：from_redis_url（真实 redis:// URL，JNI set_task_store 接线）或 new（自定义 backend，测试/宿主适配器）。BackendError → A2AError::internal（create/update）或 BaseError（JNI 接线）。',
    detailLinks: { A2aTaskStore: 'type-a2a-task-store', RedisA2aTaskStore: 'type-redis-a2a-task-store', RedisBackend: { id: 'type-redis-a2a-task-store', def: 'RedisBackend' }, RealRedisBackend: { id: 'type-redis-a2a-task-store', def: 'RealRedisBackend' }, InMemoryBackend: { id: 'type-redis-a2a-task-store', def: 'InMemoryBackend' }, TaskStore: { id: 'type-a2a-lf-sdk', def: 'TaskStore' }, BackendError: { id: 'type-redis-a2a-task-store', def: 'BackendError' }, A2AError: { id: 'type-a2a-lf-sdk', def: 'A2AError' }, Task: { id: 'type-a2a-lf-sdk', def: 'Task' } },
    fresh: true,
    highlight: true,
    top: 18,
    request: [],
    response: [],
    fields: [
      { name: 'backend', type: 'Box<dyn RedisBackend>', typeLinks: { RedisBackend: { id: 'type-redis-a2a-task-store', def: 'RedisBackend' } }, desc: '存储后端：真实 redis::Client（RealRedisBackend）或测试内存实现（InMemoryBackend）', descLinks: { RealRedisBackend: { id: 'type-redis-a2a-task-store', def: 'RealRedisBackend' }, InMemoryBackend: { id: 'type-redis-a2a-task-store', def: 'InMemoryBackend' } } },
    ],
    methods: [
      { name: 'new(backend)', params: 'Box<dyn RedisBackend>', paramsLinks: { RedisBackend: { id: 'type-redis-a2a-task-store', def: 'RedisBackend' } }, returns: 'Self', desc: '自定义后端构造（测试 / 宿主适配器）' },
      { name: 'from_redis_url(redis_url)', params: '&str', returns: 'Result<Self, BaseError>', desc: '按 redis:// URL 构造（:132）——镜像 Java RedisA2aTaskStore.fromRedisUrl；client 打开是惰性的，首个命令才建连' },
      { name: 'key(task_id)', params: '&str', returns: 'String', desc: '【私有】KEY_PREFIX + task_id 拼 key' },
    ],
    methodsGroups: [
      {
        title: 'TaskStore 实现（SDK trait）',
        rows: [
          { name: 'create(task)', params: 'Task', paramsLinks: { Task: { id: 'type-a2a-lf-sdk', def: 'Task' } }, returns: 'Result<u64, A2AError>', returnsLinks: { A2AError: { id: 'type-a2a-lf-sdk', def: 'A2AError' } }, desc: '新建任务（:149）：set_nx 防重复创建 + version 初始值——SDK 持久化契约方法' },
          { name: 'update(task)', params: 'Task', paramsLinks: { Task: { id: 'type-a2a-lf-sdk', def: 'Task' } }, returns: 'Result<u64, A2AError>', returnsLinks: { A2AError: { id: 'type-a2a-lf-sdk', def: 'A2AError' } }, desc: '覆盖更新（:165）：SET 无条件覆盖 + version 递增' },
          { name: 'get(task_id)', params: '&str', returns: 'Result<Option<Task>, A2AError>', returnsLinks: { Task: { id: 'type-a2a-lf-sdk', def: 'Task' }, A2AError: { id: 'type-a2a-lf-sdk', def: 'A2AError' } }, desc: '按 id 读取（:187）：无则 None' },
          { name: 'list(req)', params: '&ListTasksRequest', paramsLinks: { ListTasksRequest: { id: 'type-a2a-lf-sdk', def: 'ListTasksRequest' } }, returns: 'Result<ListTasksResponse, A2AError>', returnsLinks: { ListTasksResponse: { id: 'type-a2a-lf-sdk', def: 'ListTasksResponse' }, A2AError: { id: 'type-a2a-lf-sdk', def: 'A2AError' } }, desc: '列表查询（:202）：SCAN MATCH prefix* 全量拉取 → 内存过滤（状态/方向/分页/排序，更新或创建时间倒序）' },
        ],
      },
      {
        title: 'RedisBackend trait（最小 Redis SPI，5 命令）',
        rows: [
          { name: 'set(key, value)', params: '&str, &str', returns: 'Result<(), BackendError>', returnsLinks: { BackendError: { id: 'type-redis-a2a-task-store', def: 'BackendError' } }, desc: 'SET 无条件覆盖（update 用）' },
          { name: 'set_nx(key, value)', params: '&str, &str', returns: 'Result<bool, BackendError>', returnsLinks: { BackendError: { id: 'type-redis-a2a-task-store', def: 'BackendError' } }, desc: 'SET NX 仅不存在时写入，返回是否写入（create 用）' },
          { name: 'get(key)', params: '&str', returns: 'Result<Option<String>, BackendError>', returnsLinks: { BackendError: { id: 'type-redis-a2a-task-store', def: 'BackendError' } }, desc: 'GET，无则 None' },
          { name: 'del(key)', params: '&str', returns: 'Result<(), BackendError>', returnsLinks: { BackendError: { id: 'type-redis-a2a-task-store', def: 'BackendError' } }, desc: 'DEL' },
          { name: 'scan_prefix(prefix)', params: '&str', returns: 'Result<Vec<(String, String)>, BackendError>', returnsLinks: { BackendError: { id: 'type-redis-a2a-task-store', def: 'BackendError' } }, desc: 'SCAN MATCH prefix* 返回全部 (key, value) 对——镜像 Java RedisStore.getByPrefix' },
        ],
      },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'StoredTask',
        path: 'crates/openjiuwen-core/src/a2a/server/tasks/redis_a2a_task_store.rs:58',
        desc: '存储信封：SDK Task + 乐观并发 version；序列化为 {"task":{...},"version":N}。',
        descLinks: { Task: { id: 'type-a2a-lf-sdk', def: 'Task' } },
        code: 'struct StoredTask {\n    task: Task,\n    version: u64,\n}',
      },
      {
        name: 'KEY_PREFIX',
        path: 'crates/openjiuwen-core/src/a2a/server/tasks/redis_a2a_task_store.rs:53',
        desc: 'Redis key 前缀 "openjiuwen:a2a:task:"——镜像 Java RedisA2aTaskStore.KEY_PREFIX。',
        code: 'pub const KEY_PREFIX: &str = "openjiuwen:a2a:task:";',
      },
      {
        name: 'RealRedisBackend',
        path: 'crates/openjiuwen-core/src/store/kv/real_redis_backend.rs:77',
        desc: '真实 redis::Client 后端：每次命令从连接池取连接（get_async_connection），镜像 Java 每调用开 Jedis。new(client) 构造。',
        code: 'pub struct RealRedisBackend {\n    client: redis::Client,\n}',
      },
      {
        name: 'RedisBackend',
        path: 'crates/openjiuwen-core/src/store/kv/real_redis_backend.rs:26',
        desc: '最小 Redis SPI（async + String 值）：5 个命令方法 set / set_nx / get / del / scan_prefix——任务总是 JSON 字符串。真实实现 RealRedisBackend（redis::Client）；测试实现 InMemoryBackend（进程内 HashMap）。',
        descLinks: { RealRedisBackend: { id: 'type-redis-a2a-task-store', def: 'RealRedisBackend' }, InMemoryBackend: { id: 'type-redis-a2a-task-store', def: 'InMemoryBackend' } },
        code: 'pub trait RedisBackend: Send + Sync {\n    async fn set(&self, key: &str, value: &str) -> Result<(), BackendError>;\n    async fn set_nx(&self, key: &str, value: &str) -> Result<bool, BackendError>;\n    async fn get(&self, key: &str) -> Result<Option<String>, BackendError>;\n    async fn del(&self, key: &str) -> Result<(), BackendError>;\n    async fn scan_prefix(&self, prefix: &str) -> Result<Vec<(String, String)>, BackendError>;\n}',
      },
      {
        name: 'InMemoryBackend',
        path: 'crates/openjiuwen-core/src/a2a/server/tasks/redis_a2a_task_store.rs:325',
        desc: '测试用内存后端（cfg(test)，RedisBackend 实现）：进程内 HashMap 实现 5 个命令——单测无需真实 Redis。',
        code: 'pub struct InMemoryBackend {\n    map: Mutex<HashMap<String, String>>,\n}\n// impl RedisBackend for InMemoryBackend（cfg(test)）',
      },
      {
        name: 'BackendError',
        path: 'crates/openjiuwen-core/src/store/kv/real_redis_backend.rs:49',
        desc: '后端错误（thiserror 枚举）：Redis(String) / Serde(String)；From 映射到 A2AError::internal（create/update）与 BaseError（JNI set_task_store 接线）。',
        descLinks: { A2AError: { id: 'type-a2a-lf-sdk', def: 'A2AError' } },
        code: 'pub enum BackendError {\n    Redis(String),\n    Serde(String),\n}\n// From<BackendError> for A2AError  → A2AError::internal\n// From<BackendError> for BaseError → SysOperationError',
      },
    ],
    examples: [
      {
        text: '真实调用点：JNI 宿主桥 set_server_task_store（openjiuwen-jni/src/jni_a2a.rs:346）——Java OpenJiuwenA2aServer 薄壳经 builder.taskStore(...) 注入 Redis 存储时调用：from_redis_url 建 store，因 DefaultRequestHandler 的 task_store 字段私有不可变，用同一 RustA2aExecutor 重建 handler 并替换缓存条目（跨 pod 任务续跑）；失败时 Java 侧记日志并回退内存实现。',
        links: { DefaultRequestHandler: { id: 'type-a2a-lf-sdk', def: 'DefaultRequestHandler' }, RustA2aExecutor: 'type-rust-a2a-executor' },
        code: '// jni_a2a.rs:346（Java demo 注入 Redis taskStore 的 native 接线）\nlet store = RedisA2aTaskStore::from_redis_url(redis_url)\n    .map_err(|e| e.to_string())?;\nlet mut reg = SERVER_HANDLER_REGISTRY.lock().await;\nlet executor = RustA2aExecutor::new(agent_id);\nlet handler = Arc::new(DefaultRequestHandler::new(executor, store));\nreg.insert(agent_id.to_string(), handler);\n// 跨 pod 任务续跑生效；失败回退内存实现',
      },
      {
        text: '测试 / 自定义后端：cfg(test) 提供 in_memory()（InMemoryBackend 免真实 Redis），宿主适配器可用 new(Box::new(自定义 RedisBackend))；TaskStore 契约方法直接可用。',
        links: { InMemoryBackend: { id: 'type-redis-a2a-task-store', def: 'InMemoryBackend' }, RedisBackend: { id: 'type-redis-a2a-task-store', def: 'RedisBackend' } },
        code: '// 测试（redis_a2a_task_store.rs:575 create_and_get）\nlet store = RedisA2aTaskStore::in_memory();   // cfg(test)：InMemoryBackend\nlet task = make_task("t1", "c1", TaskState::Submitted);\nlet ver = store.create(task.clone()).await.unwrap();  // 乐观并发 version=1\nlet got = store.get("t1").await.unwrap().unwrap();   // 读回同 id/context_id\n\n// 宿主自定义后端\nlet store = RedisA2aTaskStore::new(Box::new(MyBackend::new()));',
      },
    ],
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
    detailLinks: { RustA2aExecutor: 'type-rust-a2a-executor', serve_with_listener: 'fn-a2a-serve-with-listener', AgentExecutor: { id: 'type-a2a-lf-sdk', def: 'AgentExecutor' } },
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
        name: 'A2AClient',
        path: 'a2a-client-lf（Cargo 包 a2a_client_lf，client 侧 SDK）',
        desc: 'client 侧 SDK 的客户端类型（泛型 T: Transport）：send_streaming_message / get_task / cancel_task 等。本仓 LfA2aClient.inner 以 A2AClient<Box<dyn Transport>> 惰性持有（首次使用构建、destroy 时 drop 关连接池）。',
        descLinks: { LfA2aClient: 'type-lf-a2a-client' },
        code: 'A2AClient<Box<dyn Transport>>\n// send_streaming_message(req) → BoxStream<Result<StreamResponse, A2AError>>\n// get_task(req) / cancel_task(req) → 请求/响应',
      },
      {
        name: 'Transport',
        path: 'a2a-client-lf（Cargo 包 a2a_client_lf，client 侧 SDK）',
        desc: 'a2a_client_lf 的底层传输 trait：A2AClient 的泛型参数（本仓以 Box<dyn Transport> 擦除）——LF client 持有传输（reqwest 连接池），drop 即关池。',
        code: 'pub trait Transport { /* 底层传输面，A2AClient 的泛型参数 */ }',
      },
      {
        name: 'SendMessageRequest',
        path: 'a2a-lf-0.3.1/src/types.rs:453',
        desc: 'message/send 请求信封（build_send_message_request 的产物）：message（role / parts / context_id / task_id / metadata）+ configuration / metadata / tenant 三个可选槽（serde 缺省跳过）。',
        descLinks: { build_send_message_request: { id: 'fn-a2a-transformer', method: 'build_send_message_request' } },
        code: 'pub struct SendMessageRequest {\n    pub message: Message,\n    pub configuration: Option<SendMessageConfiguration>,\n    pub metadata: Option<HashMap<String, Value>>,\n    pub tenant: Option<String>,\n}',
      },
      {
        name: 'DefaultRequestHandler',
        path: 'a2a-server-lf-0.4.0/src/handler.rs:420',
        desc: 'RequestHandler 的默认实现——编排 task 生命周期管理、存储与 executor 分发（serve_with_listener 组装服务时的处理器）。new(executor, task_store) 构造；内部挂 executor / task_store / ExecutionManager / push_config_store / push_sender / capabilities。',
        code: 'pub struct DefaultRequestHandler {\n    executor: Arc<dyn AgentExecutor>,\n    task_store: Arc<dyn TaskStore>,\n    execution_manager: Arc<ExecutionManager>,\n    push_config_store: Option<Arc<dyn PushConfigStore>>,\n    push_sender: Option<Arc<HttpPushSender>>,\n    capabilities: AgentCapabilities,\n}\n// new(executor: impl AgentExecutor, task_store: impl TaskStore) -> Self',
      },
      {
        name: 'InMemoryTaskStore',
        path: 'a2a-server-lf-0.4.0/src/task_store/inmemory.rs:16',
        desc: '内存任务存储（TaskStore 实现）：RwLock<HashMap<TaskId, StoredEntry>>，内容不跨重启。serve_with_listener 默认装配它（demo 单进程场景足够；持久化用 RedisA2aTaskStore）。',
        code: 'pub struct InMemoryTaskStore {\n    tasks: RwLock<HashMap<TaskId, StoredEntry>>,\n}\n// new() / Default；StoredEntry = { task: Task, version: TaskVersion }',
      },
      {
        name: 'TaskStore',
        path: 'a2a-server-lf-0.4.0/src/task_store/store.rs:18',
        desc: 'SDK 任务持久化契约 trait（Send + Sync + \'static）：create / update / get / list 等——A2aTaskStore 即它的 re-export；实现者：InMemoryTaskStore（SDK）与 RedisA2aTaskStore（本仓）。',
        code: 'pub trait TaskStore: Send + Sync + \'static {\n    async fn create(&self, task: Task) -> Result<u64, A2AError>;\n    async fn update(&self, task: Task) -> Result<u64, A2AError>;\n    async fn get(&self, task_id: &str) -> Result<Option<Task>, A2AError>;\n    async fn list(&self, req: &ListTasksRequest) -> Result<ListTasksResponse, A2AError>;\n}',
      },
      {
        name: 'ListTasksResponse',
        path: 'a2a-lf-0.3.1/src/types.rs:548',
        desc: 'tasks/list 响应（camelCase 线上命名）：tasks + next_page_token / page_size / total_size——RedisA2aTaskStore.list 的返回类型（SCAN 全量拉取后按 ListTasksRequest 过滤条件组装）。',
        descLinks: { RedisA2aTaskStore: 'type-redis-a2a-task-store' },
        code: 'pub struct ListTasksResponse {\n    pub tasks: Vec<Task>,\n    pub next_page_token: String,\n    pub page_size: i32,\n    pub total_size: i32,\n}',
      },
      {
        name: 'ListTasksRequest',
        path: 'a2a-lf-0.3.1/src/types.rs:519',
        desc: 'tasks/list 请求（camelCase 线上命名，全字段可选 serde 缺省跳过）：context_id / status / page_size / page_token / history_length / status_timestamp_after / include_artifacts / tenant——RedisA2aTaskStore.list 的内存过滤条件来源。',
        descLinks: { RedisA2aTaskStore: 'type-redis-a2a-task-store' },
        code: 'pub struct ListTasksRequest {\n    pub context_id: Option<String>,\n    pub status: Option<TaskState>,\n    pub page_size: Option<i32>,\n    pub page_token: Option<String>,\n    pub history_length: Option<i32>,\n    pub status_timestamp_after: Option<DateTime<Utc>>,\n    pub include_artifacts: Option<bool>,\n    pub tenant: Option<String>,\n}',
      },
      {
        name: 'ServiceParams',
        path: 'a2a-server-lf-0.4.0/src/middleware.rs:10',
        desc: '服务参数表——类型别名 HashMap<String, Vec<String>>（多值条目）：SDK 把请求头/服务参数展平为此形状；AuthHeaderInterceptor.before 往它注入 auth_headers。',
        code: 'pub type ServiceParams = HashMap<String, Vec<String>>;',
      },
      {
        name: 'CallInterceptor',
        path: 'a2a-client-lf-0.2.4/src/middleware.rs:12',
        desc: '客户端级请求/响应修改拦截器（SDK trait）：before 按注册顺序调用（可改 ServiceParams，如注入 auth 头）、after 逆序调用——两个方法都有默认空实现。本仓 AuthHeaderInterceptor 实现它（只覆写 before）。',
        code: 'pub trait CallInterceptor: Send + Sync {\n    async fn before(&self, method: &str, params: &mut ServiceParams) -> Result<(), A2AError>; // 有默认实现\n    async fn after(&self, method: &str, result: &Result<(), A2AError>) -> Result<(), A2AError>;  // 有默认实现\n}',
      },
      {
        name: 'AuthInterceptor',
        path: 'a2a-client-lf-0.2.4/src/auth.rs:52',
        desc: 'SDK 自带的鉴权注入拦截器（CallInterceptor 实现）：bearer(token) 注入 Authorization: Bearer …；custom(header_name, header_value) 自定义头——本仓 AuthHeaderInterceptor.before 与它同形状（append 到多值条目）。',
        code: 'pub struct AuthInterceptor {\n    header_name: String,\n    header_value: String,\n}\n// bearer(token) / custom(header_name, header_value)',
      },
      {
        name: 'AgentCard',
        path: 'a2a-lf-0.3.1/src/agent_card.rs:16',
        desc: '协议 agent 卡（A2A spec AgentCard 的 rust 建模）——注意与 openjiuwen single_agent::AgentCard 是两种卡。本仓 build_card_from_json / echo_agent_card 构造它；卡发现端点 /.well-known/agent-card.json 原样返回。',
        descLinks: { build_card_from_json: { id: 'fn-a2a-build-card-from-json', method: 'build_card_from_json' } },
        code: 'pub struct AgentCard {\n    pub name: String,\n    pub description: String,\n    pub version: String,\n    pub supported_interfaces: Vec<AgentInterface>,\n    pub capabilities: AgentCapabilities,\n    pub default_input_modes: Vec<String>,\n    pub default_output_modes: Vec<String>,\n    pub skills: Vec<AgentSkill>,\n    pub provider: Option<AgentProvider>,\n    pub documentation_url: Option<String>,\n    pub icon_url: Option<String>,\n    pub security_schemes: Option<HashMap<String, SecurityScheme>>,\n    pub security_requirements: Option<Vec<SecurityRequirement>>,\n}',
      },
      {
        name: 'agent_card_router',
        path: 'a2a-server-lf-0.4.0/src/agent_card.rs:40',
        desc: 'SDK 的 agent 卡发现路由构造：泛型 AgentCardProducer（Arc<P>），在 WELL_KNOWN_AGENT_CARD_PATH（/.well-known/agent-card.json）挂 GET 并注入 producer 为 state——serve_with_listener 传 StaticAgentCard（静态卡）进去。',
        code: 'pub fn agent_card_router<P: AgentCardProducer>(producer: Arc<P>) -> axum::Router {\n    axum::Router::new()\n        .route(WELL_KNOWN_AGENT_CARD_PATH, axum::routing::get(handle_agent_card::<P>))\n        .with_state(producer)\n}',
      },
      {
        name: 'StaticAgentCard',
        path: 'a2a-server-lf-0.4.0/src/agent_card.rs:22',
        desc: '静态卡 producer（AgentCardProducer 实现）：持一张固定 AgentCard，card() 每次克隆返回——serve_with_listener 用它把发布卡挂进 agent_card_router。',
        code: 'pub struct StaticAgentCard {\n    card: AgentCard,\n}\n// new(card: AgentCard) -> Self；impl AgentCardProducer：card() 克隆返回',
      },
    ],
  },
  {
    id: 'fn-remote-a2a-progress-speak-bridge',
    module: '内部类',
    name: 'RemoteA2aProgressSpeakBridge（远端 A2A 进度发言桥）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/delegation/remote_a2a_progress_speak_bridge.rs:299',
    highlight: true,
    top: 17,
    summary: 'mid-flight 远端委派进度的 speak / commit 桥：delegation_progress 事件转发到 SA 发言与共享历史提交。',
    detail: 'mid-flight 远端委派进度 speak / commit 桥（镜像 Java RemoteA2aProgressSpeakBridge）：\n'
      + '1. A2A 流事件携带 delegation_progress 元数据时，转发到 SA speak / context-commit 路径——mid-flight 进度 U* 到达用户与共享历史（Java 在 RemoteA2aToolExecutor.execute 的事件回调调用；rust 在 A2A 事件 seam 暴露同款入口）；\n'
      + '2. 事件解析 / 发布是独立模块（remote_a2a_progress_event_parser / remote_delegation_progress_event_publisher），保持一 rust 文件一 Java 类的树形对齐。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'forward(event, agent, session, emitter, tool_name, context_engine)', nameLinks: { 'forward(event, agent, session, emitter, tool_name, context_engine)': { id: 'fn-remote-a2a-progress-speak-bridge', ex: 'fw-filter' } }, params: '&Value, Option<&dyn DuplexHostAgent>, Option<&AgentSessionApi>, Option<&AgentStreamEventEmitter>, &str, Option<&Arc<Mutex<ContextEngine>>>', paramsLinks: { DuplexHostAgent: 'type-duplex-host-agent', AgentSessionApi: 'type-agent-session-api', AgentStreamEventEmitter: 'type-agent-stream-event-emitter', ContextEngine: 'type-context-engine' }, returns: '()', desc: '（async）主入口（:299）：过滤链五道门（非 *-agent 工具 / 解析失败 / stale working / 终态标记 / in-flight 过滤）+ 分发链两条路（MCP 任务进度 handle_mcp_task_commit、其余 handle_synthetic_speak）——方法名可点跳下方详解' },
      { name: 'handle_terminal_mcp_cancelled_from_tool_result(agent, session, tool_result, tool_name, call_id, context_engine)', params: 'Option<&dyn DuplexHostAgent>, &AgentSessionApi, &Value, &str, &str, Option<&Arc<Mutex<ContextEngine>>>', paramsLinks: { DuplexHostAgent: 'type-duplex-host-agent', AgentSessionApi: 'type-agent-session-api', ContextEngine: 'type-context-engine' }, returns: '()', desc: '（async，:216）superseded MCP 任务关闭原 deferred A2A（result_type=answer）：非 mcp_cancelled tool_result 直接返回；build_cancelled_payload_from_tool_result 组 payload；mark_terminal + handle_mcp_task_commit——镜像 Java handleTerminalMcpCancelledFromToolResult' },
    ],
    examplesTitle: '方法详解',
    examples: [
      {
        exId: 'fw-filter',
        text: '**forward 过滤链（:307-343）——五道门，任何一道不满足就静默返回**：\n'
          + '为什么会有这些帧：调用点（execute_remote_a2a_streaming 的 drain 循环）对每帧带 payload 的流事件无条件调 forward——远端流混着 answer 增量 / 普通 artifact / delegation_progress，分类知识在桥层（镜像 Java 事件回调同款 seam），两道门把无关帧廉价拦下。\n'
          + '**① 非远端工具**：tool_name 不是 *-agent 直接返回（防御性门——任何调用方误调都是 no-op）；\n'
          + '**② 解析**：parse_progress_payload(event, tool_name, sa_session_id) 解析失败返回（非 delegation_progress 事件在此拦下——delegation_progress = 远端委派任务的进行中进度：被插嘴转后台的 DA 与异步 MCP 任务执行中都会发）；\n'
          + '**③ stale（陈旧）working 跳过**：stage=working 且 lifecycle 已终态——终态之后迟到的 working 帧已过时，丢弃（否则 UI 状态倒退、pending 被重新按 working 保存）\n'
          + '**④ 终态标记**：payload.is_terminal() → lifecycle.mark_terminal（标记先于一切分发，即使后续门不通过也保留）；\n'
          + '**⑤ in-flight 过滤**：should_handle_in_flight_progress 不处理 completed / failed——它们经工具返回值回流（answer via tool return），不走进度路由。',
        links: { RemoteDelegationProgressPayload: { id: 'type-duplex-controller-api', def: 'RemoteDelegationProgressPayload' } },
        code: 'if !delegation_tool_args_util::is_remote_agent_tool(tool_name) {\n    return;                                         // ① 非远端工具\n}\nlet sa_session_id = session.map(|s| s.session_id().to_string());\nlet Some(payload) = parse_progress_payload(event, tool_name, sa_session_id.as_deref())\n    else { return; };                                // ② 解析失败\n\nif RemoteDelegationProgressPayload::STAGE_WORKING.eq_ignore_ascii_case(&payload.stage) {\n    if let Some(mcp_task_id) = payload.mcp_task_id.as_deref() {\n        if lifecycle::is_terminal(mcp_task_id) {\n            return;                                  // ③ stale working 跳过\n        }\n    }\n}\nif payload.is_terminal() {\n    if let Some(mcp_task_id) = payload.mcp_task_id.as_deref() {\n        lifecycle::mark_terminal(mcp_task_id, &payload.stage);  // ④ 终态标记\n    }\n}\nif !should_handle_in_flight_progress(&payload.stage) {\n    // completed / failed：answer via tool return，不走进度路由      // ⑤\n    return;\n}',
      },
      {
        exId: 'fw-dispatch',
        text: '**forward 分发链（:344-373）——过滤后的两条路**：\n'
          + '**⑥ session 门**：SA session 必须存在才 commit（lifecycle 标记在 ④ 已执行，不受此门影响）；\n'
          + '**⑦ MCP 任务进度**（is_mcp_task_progress()）：stage=working 且宿主 policy ignore_working_progress → 跳过（demo 配置源在两种模式都生效）；否则 handle_mcp_task_commit；\n'
          + '**⑧ 其他**：handle_synthetic_speak——publisher.publish 发布用户可见发言。',
        links: { RemoteDelegationProgressPayload: { id: 'type-duplex-controller-api', def: 'RemoteDelegationProgressPayload' } },
        code: '// Java forward：SA session 必须存在才 commit（lifecycle 标记上面已执行）\nlet Some(session) = session else {\n    return;                                          // ⑥ session 门\n};\nif payload.is_mcp_task_progress() {\n    // ⑦ MCP 任务进度：working 且 ignore_working_progress → 跳过\n    if STAGE_WORKING.eq_ignore_ascii_case(&payload.stage)\n        && agent.and_then(|h| h.background_completion_policy())\n            .map(|p| p.ignores_working_progress()).unwrap_or(false)\n    {\n        return;\n    }\n    handle_mcp_task_commit(agent, Some(session), &payload, emitter, context_engine).await;\n} else {\n    handle_synthetic_speak(agent, Some(session), &payload);  // ⑧ 合成发言\n}',
      },
      {
        exId: 'mcp-commit-detail',
        text: '**handle_mcp_task_commit 详解（:154-188，私有）——MCP 任务进度提交四步**：\n'
          + '**① emitter 增量**：payload.message 非空且 emitter 存在 → emitter.text_delta(text)（前端流上看到进度文本）；\n'
          + '**② 异步发布**：publish_async_progress(agent, payload)——sink 取自宿主 agent（host 角色）的 get_mcp_async_task_result_sink，按 sa_session_id 发布进度 map，UI 经宿主异步任务 sink 订阅收到（非流式进度通道，与 ① 的 emitter 流式帧是两条路）；注意 agent 是 DuplexHostAgent——宿主协议，system / media 均可扮演（本链即 progress_host = controller.host_agent()），类型本身不区分 SA/DA；\n'
          + '**③ 上下文提交**：commit_progress_context——formatter 合成用户问 + U/A 对入共享历史（context_engine 缺失则跳过 U/A commit）；注意进此步的 stage 只有 working / cancelled（completed/failed 已被 ⑤ 拦下走工具返回值），且 A 是合成的——role=assistant、content 直接取 payload.message 进度文本、无 tool_calls，不是 LLM 推理产物（后台完成 U/A 对，按 progress-{mcp_task_id} task_ref 挂到对应后台任务，不混入主线轮次）；\n'
          + '**④ pending 更新**：session 存在 → update_pending_delegation（working 保存 / cancelled 清理）。\n'
          + '四步完成后打 [REMOTE-A2A-PROGRESS] committed 日志（stage / mcpTaskId / a2aTaskId / toolName 四元组）。',
        links: { update_pending_delegation: { id: 'fn-remote-a2a-progress-speak-bridge', method: 'update_pending_delegation' }, commit_progress_context: { id: 'fn-remote-a2a-progress-speak-bridge', method: 'commit_progress_context' }, publish_async_progress: { id: 'fn-remote-delegation-progress-publisher', method: 'publish_async_progress' }, get_mcp_async_task_result_sink: 'type-duplex-host-agent' },
        code: 'let answer_text = payload.message.clone();\n// ① emitter 增量（message 非空且有 emitter）\nif let Some(emitter) = emitter {\n    if let Some(text) = answer_text.as_deref() {\n        if !text.trim().is_empty() {\n            emitter.text_delta(text);\n        }\n    }\n}\npublish_async_progress(agent, payload);              // ② 异步发布\ncommit_progress_context(                             // ③ U/A commit\n    agent, session, payload, answer_text.as_deref(), context_engine,\n).await;\nif let Some(session) = session {\n    update_pending_delegation(session, payload);      // ④ pending 更新\n}',
      },
      {
        exId: 'synth-speak-detail',
        text: '**handle_synthetic_speak 详解（:192-204，私有）——非 MCP 进度的合成发言**：\n'
          + '委托 RemoteDelegationProgressEventPublisher.publish（agent / session / payload 直传）——把进度 U* 以合成发言形式发布给用户；发布后打 [REMOTE-A2A-PROGRESS] published speak 日志。\n\n'
          + '与 handle_mcp_task_commit 的分工：MCP 任务进度 = 有 mcp_task_id 的完整提交链（emitter 增量 + 异步发布 + U/A commit + pending 更新四步）；合成发言 = 无 MCP 任务归属的进度只做发布（不写上下文、不动 pending）。',
        links: { RemoteDelegationProgressEventPublisher: 'fn-remote-delegation-progress-publisher' },
        code: 'fn handle_synthetic_speak(\n    agent: Option<&dyn DuplexHostAgent>,\n    session: Option<&AgentSessionApi>,\n    payload: &RemoteDelegationProgressPayload,\n) {\n    publish(agent, session, payload);   // RemoteDelegationProgressEventPublisher::publish\n    log::info!(\n        "[REMOTE-A2A-PROGRESS] published speak stage={}, mcpTaskId={}, toolName={}",\n        payload.stage,\n        payload.mcp_task_id.as_deref().unwrap_or("null"),\n        payload.tool_name.as_deref().unwrap_or("")\n    );\n}',
      },
    ],
    privateMethodsTitle: '私有辅助（7）',
    privateMethods: [
      { name: 'commit_progress_context(agent, session, payload, answer_text, context_engine)', params: 'Option<&dyn DuplexHostAgent>, Option<&AgentSessionApi>, &RemoteDelegationProgressPayload, Option<&str>, Option<&Arc<Mutex<ContextEngine>>>', paramsLinks: { DuplexHostAgent: 'type-duplex-host-agent', AgentSessionApi: 'type-agent-session-api', RemoteDelegationProgressPayload: { id: 'type-duplex-controller-api', def: 'RemoteDelegationProgressPayload' }, ContextEngine: 'type-context-engine' }, returns: '()', desc: '（async，:41）进度上下文提交：解析共享 buffer → formatter 合成用户问 → commit_background_completion_ua_pair 提交 U/A 对（engine/session 缺一直接返回；rust 显式 update_context 写回 clone——镜像 Java commitProgressContext 的就地变更）' },
      { name: 'update_pending_delegation(session, payload)', params: '&AgentSessionApi, &RemoteDelegationProgressPayload', paramsLinks: { AgentSessionApi: 'type-agent-session-api', RemoteDelegationProgressPayload: { id: 'type-duplex-controller-api', def: 'RemoteDelegationProgressPayload' } }, returns: '()', desc: '（:91）pending delegation 状态更新——镜像 Java updatePendingDelegation：cancelled → mcp 对齐则 clear；working → builder 组 PendingRemoteDelegation 保存（tool_name 为空直接返回——无远端身份登记无意义）。这是进度桥的增量更新面（rust 生产唯一 save 点；建行由发起侧 DuplexDelegationSession::upsert_pending 负责）：a2a/mcp 任务号与最新提示往往第一条进度消息才带回来（首帧通常即 working），payload 缺字段回退 existing 旧值——该委派后续进入 input-required（DA 反问用户）时宿主凭快照恢复路由与续答', descLinks: { PendingRemoteDelegation: 'type-pending-remote-delegation' } },
      { name: 'handle_mcp_task_commit(agent, session, payload, emitter, context_engine)', nameLinks: { 'handle_mcp_task_commit(agent, session, payload, emitter, context_engine)': { id: 'fn-remote-a2a-progress-speak-bridge', ex: 'mcp-commit-detail' } }, params: 'Option<&dyn DuplexHostAgent>, Option<&AgentSessionApi>, &RemoteDelegationProgressPayload, Option<&AgentStreamEventEmitter>, Option<&Arc<Mutex<ContextEngine>>>', paramsLinks: { DuplexHostAgent: 'type-duplex-host-agent', AgentSessionApi: 'type-agent-session-api', RemoteDelegationProgressPayload: { id: 'type-duplex-controller-api', def: 'RemoteDelegationProgressPayload' }, AgentStreamEventEmitter: 'type-agent-stream-event-emitter', ContextEngine: 'type-context-engine' }, returns: '()', desc: '（async，:154）MCP 任务进度提交——镜像 Java handleMcpTaskCommit：emitter 文本增量（message 非空时）+ publish_async_progress + commit_progress_context + update_pending_delegation 四步——方法名可点跳下方详解' },
      { name: 'handle_synthetic_speak(agent, session, payload)', nameLinks: { 'handle_synthetic_speak(agent, session, payload)': { id: 'fn-remote-a2a-progress-speak-bridge', ex: 'synth-speak-detail' } }, params: 'Option<&dyn DuplexHostAgent>, Option<&AgentSessionApi>, &RemoteDelegationProgressPayload', paramsLinks: { DuplexHostAgent: 'type-duplex-host-agent', AgentSessionApi: 'type-agent-session-api', RemoteDelegationProgressPayload: { id: 'type-duplex-controller-api', def: 'RemoteDelegationProgressPayload' } }, returns: '()', desc: '（:192）合成 speak：非 MCP 进度 → 委托 RemoteDelegationProgressEventPublisher.publish 发布用户可见发言——镜像 Java handleSyntheticSpeak——方法名可点跳下方详解', descLinks: { RemoteDelegationProgressEventPublisher: 'fn-remote-delegation-progress-publisher' } },
      { name: 'build_cancelled_payload_from_tool_result(session, tool_result, tool_name, call_id)', params: '&AgentSessionApi, &Value, &str, &str', paramsLinks: { AgentSessionApi: 'type-agent-session-api' }, returns: 'Option<RemoteDelegationProgressPayload>', returnsLinks: { RemoteDelegationProgressPayload: { id: 'type-duplex-controller-api', def: 'RemoteDelegationProgressPayload' } }, desc: '（:242）从合并 tool result 组 cancelled payload：output message + _meta.mcp_task_id 必填；a2a_task_id 取 _meta.a2a_task_id 或顶层 task_id' },
      { name: 'first_non_blank(a, b) / string_or_null(value)', params: 'Option<String>, Option<String> / Option<&Value>', returns: 'Option<String>', desc: '（:271 / :279）文本取值辅助' },
    ],
    java: {
      name: 'RemoteA2aProgressSpeakBridge',
      location: '远端 A2A 进度事件 seam（mid-flight progress）',
      def: 'openjiuwen_extension/.../core/duplexagent/delegation/RemoteA2aProgressSpeakBridge.java',
      note: 'Java 在 RemoteA2aToolExecutor.execute 的事件回调调 forward；rust 在 execute_remote_a2a_streaming 的 drain 帧循环调同款入口（live callback context 的 rust 版是 AsyncTaskKwargs + react_round_context emitter）。',
    },
  },

  {
    id: 'type-pending-remote-delegation',
    module: '内部数据结构',
    name: 'PendingRemoteDelegation（挂起远端委派）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/delegation/pending_remote_delegation.rs:15',
    highlight: true,
    top: 3,
    summary: '挂起在 input-required 态的远端 agent A2A 任务快照（镜像 Java PendingRemoteDelegation）。',
    detail: '挂起远端委派快照（镜像 Java PendingRemoteDelegation）：\n'
      + '1. 跟踪「悬置在 input-required 态」的远端 agent A2A 任务——框架持久化 DTO（应用 / demo 代码应经 DuplexDelegationSession 用 PendingRemoteView）；\n'
      + '2. working 进度事件 → 进度桥的 update_pending_delegation 持续更新快照（远端身份 / a2a·mcp 任务号 / 子会话 / 最新提示），cancelled → mcp 对齐则 clear——当该委派后续进入 input-required（DA 反问用户）时，宿主凭此快照恢复路由与续答；\n'
      + '3. 字段全私有经访问器读；to_map / from_map 序列化往返；builder 链式构造（created_at_ms 缺省为当前毫秒，build() 校验 remoteAgentId 非空白）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'remote_agent_id', type: 'String（私有）', desc: '远端 agent 标识（builder 必填，空白 build 报错）' },
      { name: 'a2a_task_id / mcp_task_id', type: 'Option<String>（私有）', desc: 'A2A 任务号 / MCP 任务号' },
      { name: 'child_conversation_id', type: 'Option<String>（私有）', desc: '子会话 id（宿主会话 + 远端 agent 的稳定拼接）' },
      { name: 'pending_prompt / remote_base_url', type: 'Option<String>（私有）', desc: '挂起提示文本 / 远端基地址' },
      { name: 'async_mcp_in_flight / created_at_ms', type: 'bool / i64（私有）', desc: '异步 MCP 进行中标记 / 创建毫秒时间戳' },
    ],
    methods: [
      { name: 'remote_agent_id() / a2a_task_id() / child_conversation_id() / pending_prompt() / remote_base_url() / mcp_task_id()', params: '无', returns: '&str / Option<&str>', desc: '访问器族（:27-44）' },
      { name: 'is_async_mcp_in_flight() / created_at_ms()', params: '无', returns: 'bool / i64', desc: '标记与时间戳访问器（:45 / :48）' },
      { name: 'build_child_conversation_id(parent_session_id, agent_id)', params: '&str, &str', returns: 'String', desc: '稳定子会话 id（:54）：宿主会话 + 远端 agent 拼接——镜像 Java buildChildConversationId' },
      { name: 'to_map()', params: '无', returns: 'Map<String, Value>', desc: '序列化（:69）' },
      { name: 'from_map(raw)', params: '&Value', returns: 'Option<Self>', desc: '反序列化（:123）：非法返回 None' },
      { name: 'builder()', params: '无', returns: 'PendingRemoteDelegationBuilder', returnsLinks: { PendingRemoteDelegationBuilder: { id: 'type-pending-remote-delegation', def: 'PendingRemoteDelegationBuilder' } }, desc: 'Builder 构造入口（:143）' },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'PendingRemoteDelegationBuilder',
        path: 'crates/openjiuwen-core/src/duplexagent/delegation/pending_remote_delegation.rs:148',
        desc: 'Builder（Default 派生）：created_at_ms 缺省为当前毫秒；8 个 setter；build() 校验 remoteAgentId 非空白（空白 → Error "remoteAgentId is required"）。',
        code: 'impl Default for PendingRemoteDelegationBuilder { /* created_at_ms: now_millis(), 其余 None/false */ }\n\nbuilder.remote_agent_id(id)\n    .a2a_task_id(a2a)\n    .mcp_task_id(mcp)\n    .child_conversation_id(Some(child))\n    .pending_prompt(Some(prompt))\n    .remote_base_url(base)\n    .async_mcp_in_flight(true)\n    .build()   // Result<PendingRemoteDelegation, BaseError>',
      },
    ],
    java: {
      name: 'PendingRemoteDelegation',
      location: '远端委派挂起注册（input-required 恢复）',
      def: 'openjiuwen_extension/.../core/duplexagent/delegation/PendingRemoteDelegation.java',
      note: 'java build() 抛异常（blank remoteAgentId），rust 以 Result 承载；访问语义 1:1。',
    },
  },

  {
    id: 'fn-remote-delegation-progress-publisher',
    module: '内部类',
    name: 'RemoteDelegationProgressEventPublisher（远端委派进度事件发布器）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/delegation/remote_delegation_progress_event_publisher.rs:27',
    summary: '远端委派进度发布：合成发言 publish / 异步任务 sink 发布 publish_async_progress 两条路。',
    detail: '远端委派进度发布（镜像 Java RemoteDelegationProgressEventPublisher）——两条发布路：\n'
      + '1. publish：合成发言——走宿主 controller 的 publish_remote_delegation_progress（合成 InputEvent 入队，fire-and-forget）；\n'
      + '2. publish_async_progress：异步任务 sink 按 sa_session_id 发布进度 map（UI 经宿主 McpAsyncTaskResultSink 订阅收到）。\n\n'
      + 'Java 把 ctx AgentSessionApi 直接传进 controller.publishRemoteDelegationProgress；rust controller 面收窄为 task-scoped 门面，发布时解析当前 task-scoped session（rust 适配——ctx session 在 JNI / 直驱 seam 不可跨界）。',
    detailLinks: { McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink' },
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'publish(agent, session, payload)', params: 'Option<&dyn DuplexHostAgent>, Option<&AgentSessionApi>, &RemoteDelegationProgressPayload', paramsLinks: { DuplexHostAgent: 'type-duplex-host-agent', AgentSessionApi: 'type-agent-session-api', RemoteDelegationProgressPayload: { id: 'type-duplex-controller-api', def: 'RemoteDelegationProgressPayload' } }, returns: '()', desc: '（:27）合成发言发布：session None 返回；host / controller 缺失 warn 返回；解析 current_task_scoped_session；formatter 经 host 的 progress_query_formatter_source 解析；controller.publish_remote_delegation_progress(&task_scoped, payload, Some(formatter))；打 [REMOTE-A2A-PROGRESS] routed 日志' },
      { name: 'resolve_async_task_sink(agent)', params: 'Option<&dyn DuplexHostAgent>', paramsLinks: { DuplexHostAgent: 'type-duplex-host-agent' }, returns: 'Option<Arc<dyn McpAsyncTaskResultSink>>', returnsLinks: { McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink' }, desc: '（:73）宿主 sink 解析：host.get_mcp_async_task_result_sink()——镜像 Java resolveAsyncTaskSink（Java 先 controller 再 sink；rust 经宿主面直取）' },
      { name: 'publish_async_progress(agent, payload)', params: 'Option<&dyn DuplexHostAgent>, &RemoteDelegationProgressPayload', paramsLinks: { DuplexHostAgent: 'type-duplex-host-agent', RemoteDelegationProgressPayload: { id: 'type-duplex-controller-api', def: 'RemoteDelegationProgressPayload' } }, returns: '()', desc: '（:81）异步进度发布：sink 缺失返回；sa_session_id 空白返回；sink.publish(&sa_session_id, to_progress_map())——UI 经宿主异步任务 sink 订阅收到' },
      { name: 'progress_task_ref(payload)', params: '&RemoteDelegationProgressPayload', paramsLinks: { RemoteDelegationProgressPayload: { id: 'type-duplex-controller-api', def: 'RemoteDelegationProgressPayload' } }, returns: 'String', desc: '（:94）任务引用键：mcp_task_id 非空 → "progress-{id}"；否则 "progress-{stage}"（U/A commit 的 task_ref 用）' },
    ],
    java: {
      name: 'RemoteDelegationProgressEventPublisher',
      location: '远端委派进度 seam（合成发言 / 异步进度）',
      def: 'openjiuwen_extension/.../core/duplexagent/delegation/RemoteDelegationProgressEventPublisher.java',
      note: 'Java publish 把 ctx session 直接传入 controller；rust 解析当前 task-scoped session（controller 面收窄的适配）。',
    },
  },

  {
    id: 'fn-execute-remote-a2a-streaming',
    module: '外部接口',
    name: 'execute_remote_a2a_streaming()（流式执行远端 A2A）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/ability/remote_a2a_tool_executor.rs:172',
    highlight: true,
    top: 27,
    summary: '按 agent_id 查找已注册的流式远端 agent，直接驱动 A2A 调用、转发进度并构造工具执行结果。',
    detail: '这是独立的公开异步函数，也是 Ability::Agent 的 Rust 直连执行面；调用点位于 DuplexMcpToolAdapter。它与 HostDelegationRail 不是同一个接口：HostDelegationRail 在工具调用前后维护委派状态，本函数负责真正调用远端，rail 不会直接调用本函数。\n\n'
      + '执行流程五步（逐段代码见下方"执行流程"示例框）：① registry 查表（未命中 / 非流式 → Ok(None) 回退）→ ② 克隆并补齐参数（conversation_id 兜底 + _ojw_host_tool_call_id 注入）→ ③ 64 容量通道 + tokio::join! 同任务直驱 → ④ 进度桥 best-effort 转发 → ⑤ flush + ToolMessage / AbilityExecutionError 结算。',
    detailLinks: {
      'Ability::Agent': 'type-base-ability-manager',
      DuplexMcpToolAdapter: 'type-duplex-mcp-tool-adapter',
      HostDelegationRail: 'type-host-delegation-rail',
      ToolCall: 'type-tool-call',
      Session: 'type-session',
      A2aCapableRemoteAgent: 'type-a2a-capable-remote-agent',
      'A2aCapableRemoteAgent::invoke_streaming': 'type-a2a-capable-remote-agent',
      ToolMessage: 'type-tool-message',
      AgentToolExecutionError: 'type-status-code',
      AbilityManager: 'type-base-ability-manager',
      ToolExecutionEntry: { id: 'type-duplex-mcp-tool-adapter', def: 'ToolExecutionEntry' },
      AbilityExecutionError: 'type-ability-execution-error',
    },
    fresh: true,
    request: [
      { name: 'tool_call', type: '&ToolCall', required: true, link: 'type-tool-call', desc: '模型生成的远端 agent 工具调用；函数会克隆后再补默认参数，不修改原值' },
      { name: 'session', type: 'Option<&Session>', required: false, link: 'type-session', desc: '可选基础会话；仅在 arguments 缺少 conversation_id 时用于生成回退值' },
      { name: 'agent_id', type: '&str', required: true, desc: 'remote-agent registry 查询键；通常取 AgentCard.id，id 为空时由调用方改用 name', descLinks: { AgentCard: 'type-agent-card' } },
      { name: 'invoke_kwargs', type: '&AsyncTaskKwargs', required: true, link: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' }, desc: '进度帧转发的类型化调用上下文：controller（→ host_agent / context_engine 活句柄）与 session——每个进度帧经 RemoteA2aProgressSpeakBridge::forward 用同一 live callback context 发布 UI 事件并提交合成 U/A 对（Java 侧传 live AgentCallbackContext 的同款语义）', descLinks: { RemoteA2aProgressSpeakBridge: 'fn-remote-a2a-progress-speak-bridge' } },
    ],
    response: [
      { name: '命中并完成', type: 'Ok(Some(ToolExecutionEntry))', desc: 'result 保存远端合并结果，tool_message 保存供 ReAct 上下文消费的 ToolMessage', typeLinks: { ToolExecutionEntry: { id: 'type-duplex-mcp-tool-adapter', def: 'ToolExecutionEntry' }, ToolMessage: 'type-tool-message' } },
      { name: '不能直连', type: 'Ok(None)', desc: 'registry 未命中或 streaming 关闭；这不是“远端返回空结果”，调用方必须执行回退路径' },
      { name: '远端失败', type: 'Err(AbilityExecutionError)', desc: '错误状态为 AgentToolExecutionError，并携带与本次 call id 对齐的错误 ToolMessage', typeLinks: { AbilityExecutionError: 'type-ability-execution-error', AgentToolExecutionError: 'type-status-code', ToolMessage: 'type-tool-message' } },
    ],
    defsTitle: '边界与协作关系',
    defs: [
      {
        name: '三态返回协议',
        path: 'crates/openjiuwen-core/src/duplexagent/ability/duplex_mcp_tool_adapter.rs:375',
        desc: 'Option 表示“Rust 直连路径是否接管”，Result 表示“已接管的执行是否成功”。上层不能把 Ok(None) 当作成功的空结果。',
        code: 'Ok(Some(entry)) → 直接采用远端执行结果\nOk(None)        → 回退 AbilityManager::execute_single_tool_call\nErr(error)      → 生成错误 ToolExecutionEntry',
        codeLinks: { AbilityManager: 'type-base-ability-manager' },
      },
      {
        name: '与 HostDelegationRail 的分工',
        path: 'crates/openjiuwen-core/src/duplexagent/delegation/remote_agent_delegation_rail.rs:105',
        desc: '两者围绕同一次远端工具调用协作，但没有互相调用关系。rail 包围工具正文并维护 sticky conversation / pending / in-flight / 后台完成状态；本函数只负责 registry 查找、A2A streaming、进度桥和最终 ToolMessage。',
        descLinks: { ToolMessage: 'type-tool-message' },
        code: 'HostDelegationRail::before_tool_call\n  → DuplexMcpToolAdapter\n    → execute_remote_a2a_streaming\n  → HostDelegationRail::after_tool_call',
        codeLinks: { HostDelegationRail: 'type-host-delegation-rail', DuplexMcpToolAdapter: 'type-duplex-mcp-tool-adapter' },
      },
    ],
    examplesTitle: '执行流程（逐段代码）',
    examples: [
      {
        exId: 'res-step1',
        text: '**① registry 查表（get_remote_agent）**：用 agent_id 查询进程级 remote-agent registry；未注册，或命中的 A2aCapableRemoteAgent 未启用 streaming 时返回 Ok(None)，由上层回退到基础 AbilityManager 的宿主分发路径。',
        links: { get_remote_agent: { id: 'fn-chain-register-remote-da', method: 'get_remote_agent' }, A2aCapableRemoteAgent: 'type-a2a-capable-remote-agent' },
        code: 'let Some(agent) = get_remote_agent(agent_id) else {\n    return Ok(None);\n};\nif !agent.is_streaming_enabled() {\n    return Ok(None);\n}',
      },
      {
        exId: 'res-step2',
        text: '**② 克隆并补齐参数**：克隆 ToolCall 并解析 arguments。conversation_id 缺失且传入 Session 时，补为 session_id:tool_call_id；存在非空 call id 时补 _ojw_host_tool_call_id，但不覆盖调用方已有值。',
        links: { ToolCall: 'type-tool-call', Session: 'type-session' },
        code: 'let mut tc = tool_call.clone();\nlet mut args = parse_tool_args(&tc.arguments);\nif let Some(obj) = args.as_object_mut() {\n    if !obj.get("conversation_id").and_then(|v| v.as_str())\n        .map(|s| !s.trim().is_empty()).unwrap_or(false)\n    {\n        if let Some(session_id) = session\n            .map(|s| s.get_session_id().to_string())\n            .filter(|s| !s.trim().is_empty())\n        {\n            let call_id = tc.id.as_deref().unwrap_or("null"); // 空 call id → 字面 "null"\n            obj.insert("conversation_id".to_string(),\n                Value::String(format!("{session_id}:{call_id}")));\n        }\n    }\n}\nif let Some(id) = tc.id.as_deref().filter(|s| !s.trim().is_empty()) {\n    if let Some(obj) = args.as_object_mut() {\n        // 防御性注入：or_insert_with 不覆盖调用方已有值\n        obj.entry("_ojw_host_tool_call_id".to_string())\n            .or_insert_with(|| Value::String(id.to_string()));\n    }\n}',
      },
      {
        exId: 'res-step3',
        text: '**③ 通道 + join! 直驱**：调用 A2aCapableRemoteAgent::invoke_streaming。函数建立容量 64 的有界通道，并用 tokio::join! 在同一 task 中同时驱动远端调用和消费 frame：既保留调用线程上的 session 解析上下文，也避免发送方因通道填满而死锁。',
        links: { 'A2aCapableRemoteAgent::invoke_streaming': 'type-a2a-capable-remote-agent' },
        code: 'let (tx, mut rx) = futures::channel::mpsc::channel::<RemoteStreamFrame>(64);\nlet invoke = agent.invoke_streaming(inputs, tx);\n\n// drain 与 invoke 在同一个 task 上 join!——transport provider 的\n// agentCardResolver 读 thread-local session 状态，帧处理不能跳去 worker；\n// 同时只有交替轮询才能防有界通道灌满死锁（invoke 边产 drain 边销）\nlet drain = async {\n    while let Some(frame) = rx.next().await {\n        if let Some(payload) = &frame.payload {\n            remote_a2a_progress_speak_bridge::forward(/* ... */).await;\n        }\n    }\n};\n// join! 返回 (invoke 输出, drain 输出) 的元组：\n//   invoke 本身是 future（async fn 惰性构造，此时尚未执行，tx 已被 move 入内）；\n//     join! 轮询完成后其 Output = Result<RemoteInvokeResult, BaseError> → merged\n//   drain → ()（块最后一项是 while 循环——语句非尾表达式，块值 = ()；\n//     tx drop 后 rx 取 None 退出循环）\nlet (merged, ()) = tokio::join!(invoke, drain);',
      },
      {
        exId: 'res-step4',
        text: '**④ 进度桥 best-effort**：每个带 payload 的 frame 都会 best-effort 转交 RemoteA2aProgressSpeakBridge::forward；进度转发失败不改变主调用结果。',
        links: { RemoteA2aProgressSpeakBridge: 'fn-remote-a2a-progress-speak-bridge' },
        code: 'if let Some(payload) = &frame.payload {\n    remote_a2a_progress_speak_bridge::forward(\n        payload,\n        progress_host.as_deref(),                        // invoke_kwargs.controller → host_agent()\n        progress_session.as_ref().map(|s| s.get_inner()), // invoke_kwargs.session（task-scoped）\n        progress_emitter.as_deref(),                     // react_round_context 流事件发射器\n        &tool_name,\n        progress_context_engine.as_ref(),                // controller.context_engine()\n    )\n    .await;\n}',
      },
      {
        exId: 'res-step5',
        text: '**⑤ 结算**：远端调用结束后刷新最终 tool-column output，把合并结果格式化为 ToolMessage，最终返回 ToolExecutionEntry。远端执行失败则返回携带 AgentToolExecutionError 和错误 ToolMessage 的 AbilityExecutionError。',
        links: { ToolMessage: 'type-tool-message', ToolExecutionEntry: { id: 'type-duplex-mcp-tool-adapter', def: 'ToolExecutionEntry' }, AgentToolExecutionError: 'type-status-code', AbilityExecutionError: 'type-ability-execution-error' },
        code: 'let merged = merged.map_err(|e| {\n    let detail = e.message();\n    build_remote_execution_error(tool_call,\n        &format!("Agent execution error: {detail}"))\n})?;\nlet merged_value = serde_json::to_value(&merged).unwrap_or(Value::Null);\n// 镜像 Java：invoke 返回后立刻 flush——barge 场景只有 merged map 的 COMPLETE 也到 SSE\nremote_a2a_stream_bridge::flush_final_output_for_call(\n    &merged_value, &tool_name, tc.id.as_deref());\nlet unwrapped = merged_value.as_object()\n    .map(|m| super::tool_call_json_support::stringify_remote_result(m))\n    .unwrap_or_else(|| merged_value.clone());\nlet content = super::tool_call_json_support::format_tool_result_content(&unwrapped);\nlet tool_message = ToolMessage::new(tc.id.as_deref().unwrap_or(""), &content);\nOk(Some(ToolExecutionEntry {\n    result: merged_value,\n    tool_message: Some(tool_message),\n}))',
      },
      {
        text: '通常不需要业务代码直接调用；DuplexMcpToolAdapter 在 Ability::Agent 分支自动执行下面的三态处理。直接调用前必须先用相同 agent_id 注册 A2aCapableRemoteAgent，否则只会得到 Ok(None)。',
        links: { DuplexMcpToolAdapter: 'type-duplex-mcp-tool-adapter', 'Ability::Agent': 'type-base-ability-manager', A2aCapableRemoteAgent: 'type-a2a-capable-remote-agent', register_remote_agent: { id: 'fn-chain-register-remote-da', method: 'register_remote_agent' } },
        code: 'let call = ToolCall::new(\n    "call-42",\n    "navigation-agent",\n    r#"{\"query\":\"带我去机场\"}"#,\n);\n\nmatch execute_remote_a2a_streaming(&call, Some(session), "navigation-agent").await? {\n    Some(entry) => use_remote_result(entry),\n    None => run_host_fallback(&call).await?,\n}',
        codeLinks: { ToolCall: 'type-tool-call', execute_remote_a2a_streaming: 'fn-execute-remote-a2a-streaming' },
      },
    ],
  },

  {
    id: 'fn-a2a-register-duplex-agent',
    module: '外部接口',
    name: 'register_duplex_react_agent()（A2A agent 注册）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/agent_registry.rs:72',
    summary: '把共享的 DuplexReActAgent 按 id 写入进程内 A2A server registry，供 RustA2aExecutor 在收到协议请求后解析执行目标。',
    detail: 'register_duplex_react_agent(id, agent) 只负责本地执行目标注册：它把 Arc<DuplexReActAgent> 移入进程级 OnceLock<Mutex<HashMap<String, Arc<DuplexReActAgent>>>>。函数不启动 HTTP 服务、不生成或发布 Agent Card，也不会向外部注册中心广播。对外监听属于 serve_with_listener 的职责。\n\n'
      + 'id 按传入字符串原样作为 HashMap key，当前不 trim、不拒绝空字符串、区分大小写。相同 id 再次注册会用 HashMap::insert 替换 registry 中的旧 Arc，函数不会报告是否发生替换；旧 Agent 只有在没有其他 Arc 持有者时才会被释放。registry 持有强引用，因此即使调用方丢弃自己的 Arc，已注册 Agent 仍会存活。\n\n'
      + 'RustA2aExecutor::new(agent_id) 只保存字符串，真正执行请求时依次查 controller-agent registry、duplex ReAct registry、普通 ReAct registry。若要命中本函数登记的对象，executor.agent_id 必须与注册 id 完全一致；命中后由 duplex driver 将 A2A Message 转为 inputs，并驱动 DuplexReActAgent 的流。全部 registry 都未命中时，请求以 SysOperationError 失败。\n\n'
      + 'registry 还提供 get、list、take、remove 四种读取/清理操作：get 克隆 Arc；list 返回当前所有 Arc，但 HashMap 不保证顺序；take 删除条目并把 Arc 所有权返回调用方；remove 删除条目并仅返回是否存在。HTTP server 退出不会自动注销 Agent，应由宿主在不再提供服务时显式 remove，避免进程级强引用长期保留。\n\n'
      + '本页是函数级深析；机制级总览（三张注册表 / 14 个方法 / 发布 Media A2A 流程 / 存储形态差异）见 A2A注册机制 页。',
    detailLinks: {
      DuplexReActAgent: 'type-duplex-react-agent',
      RustA2aExecutor: 'type-rust-a2a-executor',
      serve_with_listener: 'fn-a2a-serve-with-listener',
      'Agent Card': 'fn-a2a-build-card-from-json',
      'A2A Message': 'type-a2a-request-context',
      BaseError: 'type-base-error',
      A2A注册机制: 'fn-chain-publish-a2a',
    },
    fresh: true,
    highlight: true,
    top: 19,
    request: [
      { name: 'id', type: '&str', required: true, desc: '进程内 registry key；原样保存且区分大小写，必须与 RustA2aExecutor.agent_id 完全一致。重复 key 替换旧条目', descLinks: { RustA2aExecutor: 'type-rust-a2a-executor' } },
      { name: 'agent', type: 'Arc<DuplexReActAgent>', required: true, link: 'type-duplex-react-agent', desc: '要供 A2A server 调用的共享 Agent；Arc 按值移入 registry，通常在调用处传 Arc::clone(&agent)' },
    ],
    response: [
      { name: '—', type: '()', desc: '同步完成进程内登记；没有错误返回，也不返回被替换的旧 Agent' },
    ],
    defsTitle: 'Registry 行为',
    defs: [
      {
        name: '注册、查询与清理',
        path: 'crates/openjiuwen-core/src/duplexagent/agent_registry.rs:72',
        desc: '这些函数操作同一个 duplex registry。get/list 克隆强引用；take/remove 都删除 key，但返回形态不同。',
        code: 'register_duplex_react_agent(id, Arc<Agent>) → 写入或替换\nget_duplex_react_agent(id)                  → Option<Arc<Agent>>\nlist_duplex_react_agents()                  → Vec<Arc<Agent>>（无顺序保证）\ntake_duplex_react_agent(id)                 → 删除并返回 Option<Arc<Agent>>\nremove_duplex_react_agent(id)               → 删除并返回 bool',
        codeLinks: { Agent: 'type-duplex-react-agent' },
      },
      {
        name: 'Executor 查找顺序',
        path: 'crates/openjiuwen-core/src/a2a/server/openjiuwen_a2a_agent_executor.rs:245',
        desc: '相同 id 若同时出现在不同类型 registry 中，排在前面的类型优先；本函数写入的是第二个分支。',
        descLinks: { Executor: 'type-rust-a2a-executor' },
        code: 'RustA2aExecutor(agent_id)\n  → ControllerAgent registry\n  → DuplexReActAgent registry\n  → ReActAgent registry\n  → 都未命中：SysOperationError',
        codeLinks: { RustA2aExecutor: 'type-rust-a2a-executor', DuplexReActAgent: 'type-duplex-react-agent' },
      },
    ],
    examples: [
      {
        text: '假设 agent 已经是 Arc<DuplexReActAgent>。注册时显式 clone，让调用方和 registry 各持有一个强引用；RustA2aExecutor 使用同一 id。服务结束后显式 remove，返回 true 表示确实删除了条目。启动 HTTP 服务请见 serve_with_listener。',
        links: { DuplexReActAgent: 'type-duplex-react-agent', RustA2aExecutor: 'type-rust-a2a-executor', remove: 'fn-a2a-register-duplex-agent', serve_with_listener: 'fn-a2a-serve-with-listener' },
        code: 'use openjiuwen_core::a2a::{\n    agent_registry::{\n        get_duplex_react_agent,\n        register_duplex_react_agent,\n        remove_duplex_react_agent,\n    },\n    executor::RustA2aExecutor,\n};\nuse std::sync::Arc;\n\nlet agent_id = "media-agent";\nregister_duplex_react_agent(\n    agent_id,\n    Arc::clone(&agent),\n);\n\nassert!(get_duplex_react_agent(agent_id).is_some());\nlet executor = RustA2aExecutor::new(agent_id);\n\n// 把 executor 交给 A2A server；服务停止后清理 registry。\nassert!(remove_duplex_react_agent(agent_id));',
      },
    ],
  },

  {
    id: 'fn-react-round-context',
    module: '外部接口',
    name: 'react_round_context（React 轮上下文）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/schema/react_round_context.rs:105',
    summary: 'react 轮任务级上下文（task-local 作用域）：task id / UA 序号 / 后台轮标志 / MCP 进度 payload 绑定——demo rail 读写当前轮状态。',
    detail: 'react 轮任务级上下文（task-local 作用域，bbp_demo_rails 大量使用）：\n'
      + '1. bind_task_scope 把 task_id 绑定到当前异步任务；current_task_id / current_host_task_id / current_ua_turn_seq 读取轮状态；\n'
      + '2. 轮标记：set_stamp_round / stamp_round_or_null（模型轮序号）、bind_ua_turn_seq、bind_background_completion_round / is_background_completion_round（后台完成轮判定）、bind_merge_shared_session_history；\n'
      + '3. 模型与 rail 上下文：set_model_call_id / current_model_call_id、set_rail_context_messages、bind_remote_delegation_progress_stage / get_remote_delegation_progress_stage；\n'
      + '4. demo rail 经 get_mcp_async_task_progress_payload 读当前轮挂起的 MCP 进度 payload（JSON-only extra 不能放对象，故走 task-local）。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'bind_task_scope(task_id, future)', params: 'Option<String>, F', returns: 'R', desc: '把 task_id 绑定进当前异步任务作用域（:105）' },
      { name: 'current_task_id() / current_host_task_id()', params: '无', returns: 'Option<String>', desc: '当前轮任务 / 宿主任务 id（:126/:134）' },
      { name: 'current_ua_turn_seq() / current_host_ua_turn_seq()', params: '无', returns: 'i32', desc: '当前 UA 轮序号（:140/:148）' },
      { name: 'stamp_round_or_null() / set_stamp_round(i) / clear_stamp_round()', params: '无 / i32 / 无', returns: 'Option<i32> / () / ()', desc: '模型轮序号读写（:152/:159/:163）' },
      { name: 'bind_ua_turn_seq(ua_turn_seq)', params: 'i32', returns: '()', desc: '绑定 UA 轮序号（:168）' },
      { name: 'bind_merge_shared_session_history(enabled) / should_merge_shared_session_history()', params: 'bool / 无', returns: '() / bool', desc: '共享会话历史合并开关（:182/:191）' },
      { name: 'bind_background_completion_round(enabled) / is_background_completion_round()', params: 'bool / 无', returns: '() / bool', desc: '后台完成轮标记（:197/:203）——demo rail 判定当前是否后台轮' },
      { name: 'bind_remote_delegation_progress_stage(stage) / get_remote_delegation_progress_stage()', params: 'Option<&str> / 无', returns: '() / Option<String>', desc: '远端委派进度阶段绑定（:210/:217）' },
      { name: 'set_model_call_id(id) / current_model_call_id()', params: '&str / 无', returns: '() / Option<String>', desc: '模型调用 id 绑定（:226/:232）' },
      { name: 'set_rail_context_messages(messages_json)', params: '&str', returns: '()', desc: 'rail 上下文消息暂存（:245）' },
    ],
  },

  {
    id: 'fn-rail-writeback',
    module: '外部接口',
    name: 'rail_writeback（rail 回写暂存）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/single_agent/rail_writeback.rs:20',
    summary: 'rail 对 inputs / extra / force-finish 的暂存回写通道——hook 持 &AgentCallbackContext 不能直接改，先 stash、Manager 在下一项执行前 apply。',
    detail: 'rail 回写暂存（demo rail 修改 inputs / extra 的官方通道）：\n'
      + '1. 约束：rail hook 持 &AgentCallbackContext（不可直接改字段）——先 stash_inputs / stash_extra 暂存，AgentCallbackManager 在下一项执行前 apply_pending_inputs / apply_pending_extra；\n'
      + '2. 按 call 定向：stash_for_call(call_id, RailWriteback) + apply_to_tool_ctx 把回写钉到特定工具调用；\n'
      + '3. force-finish：take_parent_force_finish / apply_model_call_force_finish 传递模型调用级的强停；\n'
      + '4. 上下文消息：stash_context_messages / take_context_messages（rail 注入消息）；clear_scope 按 task 清理。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'stash_inputs(inputs) / apply_pending_inputs(ctx)', params: 'Value / &mut AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '() / ()', desc: '暂存 / 应用 pending inputs（:92/:173）' },
      { name: 'stash_extra(extra) / apply_pending_extra(ctx)', params: 'HashMap<String, Value> / &mut AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '() / ()', desc: '暂存 / 应用 pending extra（:132/:142）' },
      { name: 'stash_context_messages(messages) / take_context_messages()', params: 'Value / 无', returns: '() / Option<Value>', desc: '上下文消息暂存 / 取走（:156/:166）' },
      { name: 'stash_for_call(call_id, writeback)', params: 'impl Into<String>, RailWriteback', returns: '()', desc: '按工具调用 id 暂存回写（:187）' },
      { name: 'apply_to_tool_ctx(call_id, ctx)', params: '&str, &mut AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '()', desc: '把 call 定向回写应用到工具上下文（:241）' },
      { name: 'take_parent_force_finish() / apply_model_call_force_finish(ctx)', params: '无 / &mut AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: 'Option<Value> / ()', desc: '模型调用级 force-finish 传递（:289/:299）' },
      { name: 'clear_scope(task_id)', params: '&str', returns: '()', desc: '按 task 清理暂存（:318）' },
      { name: 'call_id_from_inputs(inputs)', params: '&Value', returns: 'String', desc: '从 inputs 提取 call id（:343）' },
    ],
  },

  {
    id: 'type-duplex-gated-tool-keys',
    module: '外部接口',
    name: 'DuplexGatedToolKeys（门控工具键常量族）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_gated_tool_keys.rs:13',
    summary: '门控工具键常量族（单元结构体）：resume 查询 / gated 结果类型 / 输出标记 / metadata 键——demo gated rail 判定用。',
    detail: '门控工具键常量族（镜像 GatedToolCallKeys 的 duplex 面，demo rail 直接引用）：\n'
      + '1. 常量：RESUME_QUERY / RESULT_TYPE_TOOL_CALL_GATED / OUTPUT_MARKER / META_PLANNED_TOOL_CALLS / META_GATE_KIND / GATE_KIND_TOOL_CALL / META_IS_TASK / META_PEER_TOOLS / META_PARK_TOOLS / RELEASE_TIMEOUT_MS_PROPERTY；\n'
      + '2. 辅助：resolve_release_timeout_ms（env 可调）、is_resume_query（resume 查询判定）、format_gated_output（gated 输出文案）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'RESUME_QUERY / RESULT_TYPE_TOOL_CALL_GATED / OUTPUT_MARKER', type: '&str', desc: 'resume 查询键 / gated 结果类型 / 输出标记' },
      { name: 'META_GATE_KIND / GATE_KIND_TOOL_CALL / META_IS_TASK / META_PLANNED_TOOL_CALLS / META_PEER_TOOLS / META_PARK_TOOLS', type: '&str', desc: 'gated metadata 键族' },
      { name: 'RELEASE_TIMEOUT_MS_PROPERTY', type: '&str', desc: '释放超时 env 键' },
    ],
    methods: [
      { name: 'resolve_release_timeout_ms()', params: '无', returns: 'u64', desc: '解析释放超时毫秒（:27，env 可调）' },
      { name: 'is_resume_query(query)', params: '&str', returns: 'bool', desc: '是否 resume 查询（:31）' },
      { name: 'format_gated_output(summary)', params: 'Option<&str>', returns: 'String', desc: 'gated 输出文案（:35）' },
    ],
  },

  {
    id: 'type-duplex-agent-stream',
    module: '外部接口',
    name: 'DuplexAgentStream（duplex 会话流工具）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_agent_stream.rs:47',
    summary: 'duplex 会话流工具（单元结构体）：流模式准备、写入、emitter 注册、AgentStreamEvent 判定——demo 会话准备与工具列渲染用。',
    detail: 'duplex 会话流工具（bbp_demo 会话准备用）：\n'
      + '1. 流准备：prepare_streaming_session（SA 前端 SSE 路径，开 agent-events）、has_output_stream / has_agent_events / should_stream_model 判定；\n'
      + '2. 写入：write / write_tool_result_text_delta（工具列增量）；\n'
      + '3. emitter：reply_id_from / emitter_from / register_emitter（react 轮 emitter 注册）；\n'
      + '4. 事件判定：is_agent_stream_event / as_event / is_agent_result。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'EMITTER_CONTEXT_KEY', type: '&str', desc: 'emitter 上下文键 "_agent_stream_event_emitter"（:44）' },
    ],
    methods: [
      { name: 'prepare_streaming_session(session)', params: '&AgentSessionApi', paramsLinks: { AgentSessionApi: 'type-agent-session-api' }, returns: '()', desc: '准备流会话（:50，开 agent-events）' },
      { name: 'has_output_stream(session) / has_agent_events(session)', params: '&AgentSessionApi', paramsLinks: { AgentSessionApi: 'type-agent-session-api' }, returns: 'bool', desc: '输出流 / agent-events 存在判定（:54/:58）' },
      { name: 'should_stream_model(session)', params: '&AgentSessionApi', paramsLinks: { AgentSessionApi: 'type-agent-session-api' }, returns: 'bool', desc: '是否应流式模型输出（:65）' },
      { name: 'write(...) / write_tool_result_text_delta(...)', params: '会话写入 / 工具列增量', returns: '()', desc: '会话流写入（:69/:78）' },
      { name: 'reply_id_from() / emitter_from()', params: '无', returns: 'Option<String> / Option<Arc<AgentStreamEventEmitter>>', returnsLinks: { AgentStreamEventEmitter: 'type-agent-stream-event-emitter' }, desc: '当前 reply id / emitter（:93/:99）' },
      { name: 'register_emitter(emitter)', params: 'Arc<AgentStreamEventEmitter>', paramsLinks: { AgentStreamEventEmitter: 'type-agent-stream-event-emitter' }, returns: '()', desc: '注册 react 轮 emitter（:105）' },
      { name: 'is_agent_stream_event(raw) / as_event(raw) / is_agent_result(event)', params: '&Value / &Value / Option<&AgentStreamEvent>', paramsLinks: { AgentStreamEvent: 'type-agent-stream-event' }, returns: 'bool / Option<AgentStreamEvent> / bool', desc: 'AgentStreamEvent 判定与解析（:111/:120/:125）' },
    ],
  },

  {
    id: 'type-duplex-delegation-session',
    module: '外部接口',
    name: 'DuplexDelegationSession（duplex 委派会话工具）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_delegation_session.rs:37',
    summary: 'duplex 委派会话工具（单元结构体）：pending 委派视图 upsert/clear、子会话 id、gated 工具停靠、live open 判定——demo 委派会话管理用。',
    detail: 'duplex 委派会话工具（bbp_demo 委派会话管理用）：\n'
      + '1. pending 委派：pending / has_pending / upsert_pending / clear_pending（会话上的挂起远端委派视图）；\n'
      + '2. 会话 id：child_conversation_id（host_session + agent 拼子会话）、is_delegate_session_id 判定；\n'
      + '3. gated：park_gated_tool（门控工具停靠）；host_task_ref_from_metadata；\n'
      + '4. live open：has_live_open / other_live_remote_agent_ids（重叠远端窗口判定）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'REMOTE_BASE_URL', type: '&str', desc: '远端基地址键（:41）' },
    ],
    methods: [
      { name: 'pending(session) / has_pending(session, agent_id)', params: '&AgentSessionApi / &AgentSessionApi, &str', paramsLinks: { AgentSessionApi: 'type-agent-session-api' }, returns: 'Option<PendingRemoteView> / bool', desc: '读挂起委派视图（:48/:52）' },
      { name: 'upsert_pending(...) / clear_pending(session)', params: '会话 + 委派信息 / &AgentSessionApi', paramsLinks: { AgentSessionApi: 'type-agent-session-api' }, returns: '()', desc: '写入 / 清除挂起委派（:59/:85）' },
      { name: 'child_conversation_id(host_session_id, agent_id)', params: '&str, &str', returns: 'String', desc: '子会话 id 拼接（:89）' },
      { name: 'is_delegate_session_id(session_id)', params: '&str', returns: 'bool', desc: '是否委派会话 id（:94）' },
      { name: 'park_gated_tool(...)', params: '会话 + gated 信息', returns: '()', desc: '门控工具停靠（:109）' },
      { name: 'host_task_ref_from_metadata(...)', params: 'metadata', returns: '—', desc: '从 metadata 取宿主任务引用（:135）' },
      { name: 'has_live_open(session, agent_id) / other_live_remote_agent_ids(...)', params: '&AgentSessionApi, &str', paramsLinks: { AgentSessionApi: 'type-agent-session-api' }, returns: 'bool / Vec<String>', desc: 'live open 判定（:156/:194，重叠远端窗口）' },
    ],
  },

  {
    id: 'fn-cockpit-xml-aligner',
    module: '外部接口',
    name: 'cockpit_xml_aligner（Cockpit XML 对齐器）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/react/cockpit_xml_aligner.rs:38',
    summary: 'Cockpit 式 XML 工具调用内容对齐：把模型混在文本里的 <tool_call> 解析为结构化 ToolCall、剥离可见文本、对齐既有调用。',
    detail: 'Cockpit XML 对齐器（demo rail 解析模型 XML 输出用）：\n'
      + '1. contains_cockpit_xml 判定内容是否含 Cockpit 式 XML；parse_tool_calls 解析 <tool_call> 为结构化 ToolCall；\n'
      + '2. align 把内容与既有调用对齐（AlignedOutput：对齐后的调用 + 可见文本）；extract_visible_content 剥离标签只留用户可见文字；\n'
      + '3. align_assistant_message 直接修正 AssistantMessage 的 content 与 tool_calls。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'contains_cockpit_xml(content)', params: '&str', returns: 'bool', desc: '是否含 Cockpit 式 XML（:38）' },
      { name: 'align(content, existing_calls)', params: '&str, &[ToolCall]', paramsLinks: { ToolCall: 'type-tool-call' }, returns: 'AlignedOutput', desc: '对齐内容与既有调用（:70）' },
      { name: 'parse_tool_calls(content)', params: '&str', returns: 'Vec<ToolCall>', returnsLinks: { ToolCall: 'type-tool-call' }, desc: '解析 <tool_call> 为结构化调用（:112）' },
      { name: 'extract_visible_content(content)', params: '&str', returns: 'String', desc: '剥离标签取可见文本（:156）' },
      { name: 'align_assistant_message(msg)', params: '&mut AssistantMessage', paramsLinks: { AssistantMessage: 'type-assistant-message' }, returns: '()', desc: '直接修正助手消息（:177）' },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'AlignedOutput',
        path: 'crates/openjiuwen-core/src/duplexagent/react/cockpit_xml_aligner.rs:51',
        desc: '对齐结果：calls（对齐后的工具调用）+ visible（剥离标签后的可见文本）。',
        code: 'pub struct AlignedOutput {\n    pub calls: Vec<ToolCall>,\n    pub visible: String,\n}',
      },
    ],
  },

  {
    id: 'fn-json-rpc-transport-wrapper',
    module: '外部接口',
    name: 'json_rpc_transport_wrapper（JSON-RPC 传输包装）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/a2a/server/transport/json_rpc_transport_wrapper.rs:93',
    summary: 'A2A JSON-RPC 原始信封分发：handle_jsonrpc_request 按 method 分派 Unary / Stream，A2A-Version 头与 service params 提取——demo 自定义 A2A 传输用。',
    detail: 'A2A JSON-RPC 传输包装（jiuwen-va 自定义 A2A server 传输用，替代 SDK axum 默认）：\n'
      + '1. handle_jsonrpc_request(body, headers, handler) 分发原始 JSON-RPC 信封：SendMessage / GetTask / CancelTask 等 unary → DispatchResult::Unary；SendStreamingMessage / SubscribeToTask → DispatchResult::Stream；解析失败 / 未知方法 → Unary 错误载荷（镜像 error_response）；\n'
      + '2. A2A-Version 头与协议版本（A2A_VERSION_HEADER / CURRENT_PROTOCOL_VERSION / resolve_requested_protocol_version）；extract_service_params 从 HeaderMap 提取 ServiceParams（auth/trace 上下文）。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'handle_jsonrpc_request(body, headers, handler)', params: '&str, &HeaderMap, Arc<H>', returns: 'DispatchResult', desc: '原始 JSON-RPC 信封分发（:114）：unary → Unary(Value)、流式 → Stream(BoxStream)、解析失败 → Unary 错误载荷' },
      { name: 'resolve_requested_protocol_version(headers)', params: '&HeaderMap', returns: 'String', desc: '解析 A2A-Version 头（:554）' },
      { name: 'extract_service_params(headers)', params: '&HeaderMap', returns: 'ServiceParams', returnsLinks: { ServiceParams: { id: 'type-a2a-lf-sdk', def: 'ServiceParams' } }, desc: 'HeaderMap → ServiceParams（:572，auth/trace 上下文）' },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'DispatchResult',
        path: 'crates/openjiuwen-core/src/a2a/server/transport/json_rpc_transport_wrapper.rs:93',
        desc: '分发结果二态：Unary（单 JSON-RPC 响应：SendMessage / GetTask / CancelTask / push-config CRUD / ListTasks / GetExtendedAgentCard + 全部错误路径）或 Stream（流式：SendStreamingMessage / SubscribeToTask，每事件一个 Value，与 SDK sse_jsonrpc_stream 同形状）。',
        code: 'pub enum DispatchResult {\n    Unary(serde_json::Value),\n    Stream(BoxStream<\'static, Result<serde_json::Value, A2AError>>),\n}',
      },
    ],
  },

  {
    id: 'fn-a2a-url-utils',
    module: '外部接口',
    name: 'a2a_url_utils（A2A URL 工具）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/a2a/common/a2a_url_utils.rs:9',
    summary: 'A2A URL 规范化工具：jsonrpc 路径拼接/剥离、服务基地址解析——demo 发现与端点组装用。',
    detail: 'A2A URL 工具（demo 发现与端点组装用）：\n'
      + '1. normalize_json_rpc_url 规范化 JSON-RPC 地址；\n'
      + '2. strip_json_rpc_path / append_json_rpc_path 剥离/拼接 jsonrpc 路径；\n'
      + '3. resolve_service_base_url 从卡解析服务基地址（失败 BaseError）。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'normalize_json_rpc_url(url)', params: '&str', returns: 'String', desc: '规范化 JSON-RPC 地址（:9）' },
      { name: 'strip_json_rpc_path(json_rpc_url)', params: '&str', returns: 'String', desc: '剥离 jsonrpc 路径（:25）' },
      { name: 'append_json_rpc_path(base_url)', params: '&str', returns: 'String', desc: '拼接 jsonrpc 路径（:34）' },
      { name: 'resolve_service_base_url(card)', params: '&Value', returns: 'Result<String, BaseError>', desc: '从卡解析服务基地址（:43）' },
    ],
  },

  {
    id: 'type-duplex-async-delegation-handoff',
    module: '外部接口',
    name: 'DuplexAsyncDelegationHandoff（duplex 异步委派 handoff）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_async_delegation_handoff.rs:40',
    summary: 'duplex 异步委派 handoff 工具（单元结构体）：deferred settle 槽、A2A↔MCP task 桥、进度 payload 解析、取消——demo 后台结算与取消用。',
    detail: 'duplex 异步委派 handoff 工具（bbp_demo 后台结算与取消用）：\n'
      + '1. 常量：RESULT_TYPE_DELEGATION_PROGRESS / ASYNC_TASK_ID_KEY / TASK_LOST_MESSAGE / STAGE_*（working / input_required / completed / cancelled / failed）；\n'
      + '2. deferred settle 槽：register_deferred_settle / has_pending_settle / complete_settle（U*d 后台结算 promise）；\n'
      + '3. A2A↔MCP 桥：current_a2a_task_id / refresh_bridge_a2a_task_id / a2a_task_id_for_mcp / mcp_task_id_for_delegate_session / live_a2a_task_id / remove_bridge；\n'
      + '4. 结算与取消：resolve_delegate_session_id / resolve_progress_payload / is_delegation_progress_type / cancel_task / after_progress_settled / has_live_mcp_task_for_a2a。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'RESULT_TYPE_DELEGATION_PROGRESS / ASYNC_TASK_ID_KEY / TASK_LOST_MESSAGE', type: '&str', desc: '进度结果类型 / 异步任务 id 键 / 任务丢失文案' },
      { name: 'STAGE_WORKING / STAGE_INPUT_REQUIRED / STAGE_COMPLETED / STAGE_CANCELLED / STAGE_FAILED', type: '&str', desc: '进度阶段常量' },
    ],
    methods: [
      { name: 'current_a2a_task_id()', params: '无', returns: 'Option<String>', desc: '当前 A2A task id（:59）' },
      { name: 'register_deferred_settle(a2a_task_id) / has_pending_settle(a2a_task_id) / complete_settle(a2a_task_id, result)', params: '&str / &str / &str, Option<Value>', returns: '() / bool / bool', desc: 'deferred settle 槽注册 / 查询 / 完成（:63/:67/:71）' },
      { name: 'is_delegation_progress_type(result_type)', params: 'Option<&Value>', returns: 'bool', desc: '是否 delegation_progress 类型（:75）' },
      { name: 'a2a_task_id_for_mcp(mcp_task_id) / mcp_task_id_for_delegate_session(session_id)', params: '&str / &str', returns: 'Option<String>', desc: 'MCP→A2A / 会话→MCP 桥查询（:108/:119）' },
      { name: 'live_a2a_task_id(...) / remove_bridge(mcp_task_id)', params: '— / &str', returns: 'Option<String> / ()', desc: 'live A2A id / 移除桥（:128/:135）' },
      { name: 'resolve_delegate_session_id(...) / resolve_progress_payload(...)', params: '—', returns: 'Option<String> / Option<...>', desc: '解析委派会话 id / 进度 payload（:143/:193）' },
      { name: 'cancel_task(mcp_task_id)', params: '&str', returns: 'bool', desc: '按 MCP task id 取消（:217，async）' },
      { name: 'after_progress_settled(mcp_task_id, stage)', params: '&str, &str', returns: '()', desc: '进度结算后清理（:228）' },
      { name: 'has_live_mcp_task_for_a2a(a2a_task_id)', params: '&str', returns: 'bool', desc: 'A2A task 是否仍有 live MCP 任务（:242，async）' },
    ],
  },

];
