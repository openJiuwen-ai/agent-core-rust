// core 体系数据 · react 分片：ReAct 循环 / duplex-react-agent / ability 管理与匹配 / rail 工具调用输入
// 条目字段说明见 index.html 顶部数据模型注释。
const DOC_CORE_REACT = [
{
    id: 'type-tool-call',
    module: '外部数据结构',
    name: 'ToolCall（工具调用）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/llm/tool_call.rs:5',
    summary: '模型产出的工具调用：id + type（"function"）+ name + arguments（JSON 字符串）。',
    highlight: true,
    top: true,
    detail: '模型产出的工具调用（BaseMessage 批里的工具调用元素）：\n'
      + '1. type_：JSON key 为 "type"（OpenAI 约定），缺省 "function"；\n'
      + '2. name / arguments 缺省空（缺失 key 不使整批反序列化失败）；\n'
      + '3. index：批次内序号。\n\n'
      + 'matcher 产出的 tool_calls 与 rail 的 ToolCallInputs 都基于本类型。',
    request: [],
    response: [],
    fields: [
      { name: 'id', type: 'Option<String>', desc: '调用 id：模型/供应商为这次 tool_call 分配的唯一标识（call_xxx 形态）——跨消息对账键：tool_call 帧与 tool_result 帧携带同一个 tc_id（react_agent.rs:749/763），模型侧 ToolMessage 靠 tool_call_id 把结果对回对应调用；流式 delta 中 id 随 index 归槽；本地构造/部分 API 无 id 时为 None（按位置兜底）', descLinks: { ToolCall: 'type-tool-call' } },
      { name: 'type_', type: 'String', desc: '类型（JSON key "type"，缺省 "function"）' },
      { name: 'name', type: 'String', desc: '工具名' },
      { name: 'arguments', type: 'String', desc: '参数 JSON 字符串' },
      { name: 'index', type: 'Option<u32>', desc: '批次内序号：本次 LLM 输出里第几个 tool_call（0 起）——流式场景的归槽键：OpenAI 兼容流把同一个 tool_call 的 name/id/arguments 拆成多片 delta、每片带同一 index，AssistantMessageChunk.add 按 index 把碎片并进对应槽；非全局唯一 id（那个是 id 字段）', descLinks: { AssistantMessageChunk: 'type-assistant-message-chunk' } },
    ],
  },

  {
    id: 'type-agent-callback-context',
    module: '外部数据结构',
    name: 'AgentCallbackContext（rail 回调上下文）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:294',
    summary: 'rail hook 回调上下文：agent / event / inputs / session / extra / 重试与 force-finish 请求。',
    detailLinks: { AgentRail: 'type-agent-rail', ModelCall: 'type-model-call-inputs', ToolCall: 'type-tool-call', AgentCallbackEvent: 'type-agent-callback-event' },
    detail: 'rail hook 回调上下文（AgentRail hook 的入参）：\n'
      + '1. inputs：当前事件的输入数据（Invoke / ModelCall / ToolCall 输入，serde Value 序列化）；\n'
      + '2. session / context：会话与模型上下文引用；\n'
      + '3. extra：跨 rail 通信 map；\n'
      + '4. retry_request / force_finish_request：待处理的重试与 force-finish 请求（request_retry / request_force_finish 写入，consume_* 消费）；\n'
      + '5. steering：可绑定的转向队列。',
    request: [],
    response: [],
    fields: [
      { name: 'agent', type: 'Option<&AgentRef>', typeLinks: { AgentRef: 'type-agent-ref' }, desc: 'agent 引用' },
      { name: 'event', type: 'Option<AgentCallbackEvent>', typeLinks: { AgentCallbackEvent: 'type-agent-callback-event' }, desc: '回调事件' },
      { name: 'inputs', type: 'serde_json::Value', desc: '当前事件输入数据' },
      { name: 'session', type: 'Option<&dyn SessionRef>', typeLinks: { SessionRef: 'type-session-ref' }, desc: '会话引用' },
      { name: 'context', type: 'Option<&dyn ModelContextRef>', typeLinks: { ModelContextRef: 'type-model-context-ref' }, desc: '模型上下文引用' },
      { name: 'extra', type: 'HashMap<String, serde_json::Value>', desc: '跨 rail 通信 map' },
      { name: 'retry_request / force_finish_request', type: 'Option<RetryRequest> / Option<ForceFinishRequest>', typeLinks: { RetryRequest: 'type-retry-request', ForceFinishRequest: 'type-force-finish-request' }, desc: '待处理的重试 / force-finish 请求' },
      { name: 'steering', type: 'Option<&dyn SteeringQueue>', typeLinks: { SteeringQueue: 'type-steering-queue' }, desc: '转向队列（bind_steering_queue 绑定）' },
      { name: 'config', type: 'Option<serde_json::Value>', desc: '配置（JSON 透传）' },
      { name: 'exception', type: 'Option<String>', desc: '当前异常消息（模型异常路径写入）' },
      { name: 'retry_attempt', type: 'u32', desc: '重试次数（每次 BeforeModelCall 轮循环累加）' },
    ],
    methodsTitle: '主要方法',
    methods: [
      { name: 'new()', params: '无', returns: 'Self', desc: '默认构造（inputs 为 Value::Null，镜像 Java @Builder 默认）' },
      { name: 'set_event(event)', params: 'AgentCallbackEvent', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event' }, returns: '()', desc: '设置当前事件' },
      { name: 'fire(event, firer)', params: 'AgentCallbackEvent, Option<&dyn AgentCallbackFirer>', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event' }, returns: '()', desc: '（async）触发该事件的全部注册回调：先 set_event 再委托 agent 的 firer（逐 rail await）——镜像 Java fire' },
      { name: 'request_retry(delay_seconds)', params: 'f64', returns: '()', desc: '请求外层 rail 方法再重试一次（delay 截断到 ≥0）' },
      { name: 'consume_retry_request()', params: '无', returns: 'Option<RetryRequest>', returnsLinks: { RetryRequest: 'type-retry-request' }, desc: '读并清空待处理重试请求（take）' },
      { name: 'request_force_finish(result)', params: 'serde_json::Value', returns: '()', desc: '请求外层 agent 循环立即终止并返回该结果' },
      { name: 'consume_force_finish()', params: '无', returns: 'Option<ForceFinishRequest>', returnsLinks: { ForceFinishRequest: 'type-force-finish-request' }, desc: '读并清空 force-finish 请求' },
      { name: 'has_force_finish_request()', params: '无', returns: 'bool', desc: '是否有待处理 force-finish' },
      { name: 'bind_steering_queue(queue)', params: 'Option<&dyn SteeringQueue>', paramsLinks: { SteeringQueue: 'type-steering-queue' }, returns: '()', desc: '绑定转向队列（None 清除）' },
      { name: 'push_steering(message)', params: '&str', returns: '()', desc: '向绑定队列推一条转向指令（未绑定 no-op）' },
      { name: 'drain_steering()', params: '无', returns: 'Vec<String>', desc: '取走全部待处理转向指令（未绑定返回空）' },
      { name: 'has_steering_queue()', params: '无', returns: 'bool', desc: '是否绑定转向队列' },
      { name: 'lifecycle(before, after, firer, body)', params: 'AgentCallbackEvent, AgentCallbackEvent, Option<&dyn AgentCallbackFirer>, F', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event' }, returns: 'T', desc: '（async，泛型）before/after 生命周期包裹：进入发 before → 跑 body → finally 恒发 after；保存并恢复 inputs 使内部覆写不影响 after——镜像 Java lifecycle' },
    ],
  },

  {
    id: 'type-tool-message',
    module: '内部数据结构',
    name: 'ToolMessage（工具结果消息）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/llm/message.rs:232',
    summary: '工具执行结果消息：role（"tool"）+ content + tool_call_id + 可选 name / metadata。',
    highlight: true,
    top: 4,
    detail: '工具执行结果消息（role=\"tool\" 形态的独立结构体，与 BaseMessage 是兄弟类型、不是其元素）：\n'
      + '1. role 缺省 "tool"；tool_call_id 关联对应 ToolCall；\n'
      + '2. content 为任意 JSON（文本 / 结构化结果）；\n'
      + '3. name / metadata 可选（缺省不序列化）。\n\n'
      + '构造：new(tool_call_id, content)（文本结果）；duplex 适配器构建工具消息也用它。\n\n'
      + '与 BaseMessage 的关系（形状对应）：ToolMessage 序列化后等价于一条 role=\"tool\" 的 BaseMessage——tool_to_base（message_handler_utils.rs:310）显式做这个转换：tool_call_id 必填进 Some、tool_calls/reasoning_content 置 None。',
    detailLinks: { BaseMessage: 'type-base-message', ToolCall: 'type-tool-call' },
    request: [],
    response: [],
    fields: [
      { name: 'role', type: 'String', desc: '角色（缺省 "tool"）' },
      { name: 'content', type: 'serde_json::Value', desc: '工具结果内容' },
      { name: 'tool_call_id', type: 'String', desc: '关联的 ToolCall id', descLinks: { ToolCall: 'type-tool-call' } },
      { name: 'name', type: 'Option<String>', desc: '工具名（可选）' },
      { name: 'metadata', type: 'Option<serde_json::Value>', desc: '附加元数据（可选）' },
    ],
    methods: [
      { name: 'new(tool_call_id, content)', params: '&str, &str', returns: 'Self', desc: '文本结果构造' },
    ],
    examplesTitle: '示例',
    examples: [
      {
        text: '全字段示例：tool_call_id 关联模型产出的工具调用（与 AssistantMessage.tool_calls 里的 id 对账）；content 为结构化 JSON（不限于文本）；name 与 metadata 可选。与 tool_to_base 转换对照：序列化后等价于一条 role="tool" 的 BaseMessage。',
        links: { AssistantMessage: 'type-assistant-message', BaseMessage: 'type-base-message' },
        code: 'let tool_message = ToolMessage {\n    role: "tool".to_string(),\n    content: serde_json::json!({\n        "output": "任务已提交后台执行",\n        "result_type": "answer",\n        "_meta": { "mcp_task_id": "task-media-42" }\n    }),\n    tool_call_id: "call_abc123".to_string(),\n    name: Some("uiagent_action".to_string()),\n    metadata: Some(serde_json::json!({ "source": "mcp-async-task" })),\n};\n\n// 序列化（线缆形态）：\n// {"role":"tool","content":{...},"tool_call_id":"call_abc123",\n//  "name":"uiagent_action","metadata":{"source":"mcp-async-task"}}\n\n// 转 BaseMessage（tool_to_base 语义）：tool_call_id 进 Some、\n// tool_calls / reasoning_content 置 None',
      },
    ],
  },

  {
    id: 'type-stream-mode',
    module: '内部数据结构',
    name: 'StreamMode（流模式）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/stream.rs:24',
    summary: '流模式枚举：Output / Trace / Custom（mode() 输出线缆值）。',
    detail: '流模式枚举：\n'
      + '1. Output：常规输出流；\n'
      + '2. Trace：trace 流；\n'
      + '3. Custom：自定义流。\n\n'
      + 'mode() 输出线缆值（output / trace / custom），desc() 输出人类可读描述。TaskScopedAgentSessionApi / DuplexController.stream 的 stream_modes 参数即 Vec<StreamMode>。',
    request: [],
    response: [],
    methods: [
      { name: 'mode()', params: '无', returns: "&'static str", desc: '线缆值：output / trace / custom' },
      { name: 'desc()', params: '无', returns: "&'static str", desc: '人类可读描述' },
    ],
  },

  {
    id: 'type-task-manager',
    module: '内部类',
    name: 'TaskManager（任务管理器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/modules/task_manager.rs:13',
    summary: '任务管理器：任务表 + 优先级索引 + 父子关系索引 + 提交回调。',
    detail: '任务管理器（AsyncTaskManager 的内包类型）：\n'
      + '1. tasks：任务表；priority_index：优先级 → 任务 id 索引；\n'
      + '2. parent_to_children / child_to_parent / root_tasks：任务父子关系与根任务集合；\n'
      + '3. on_task_submitted：任务提交回调。\n\n'
      + 'AsyncTaskManager 以 Mutex 包装暴露，任务登记与状态推进都经它。',
    request: [],
    response: [],
    fields: [
      { name: 'config', type: 'ControllerConfig', desc: '基础配置' },
      { name: 'tasks', type: 'HashMap<String, Task>', typeLinks: { Task: 'type-task' }, desc: '任务表' },
      { name: 'priority_index', type: 'HashMap<i32, Vec<String>>', desc: '优先级索引' },
      { name: 'parent_to_children / child_to_parent / root_tasks', type: 'HashMap / HashSet', desc: '父子关系与根任务' },
      { name: 'on_task_submitted', type: 'Option<Box<dyn Fn() + Send + Sync>>', desc: '任务提交回调' },
    ],
    methods: [
      { name: 'new(config)', params: 'ControllerConfig', returns: 'Self', desc: '构造空任务管理器' },
    ],
  },

  {
    id: 'type-api-param-mapper',
    module: '内部类',
    name: 'ApiParamMapper（API 参数映射器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/foundation/tool/service_api/api_param.rs:65',
    summary: 'RestfulApi 的四路参数映射器：input_params / queries / headers / paths → 请求组装。',
    detail: 'RestfulApi 的四路参数映射器：\n'
      + '1. input_params：工具输入参数 schema（驱动参数取值）；\n'
      + '2. queries / headers：查询参数与请求头映射；\n'
      + '3. paths：URL 占位路径参数映射。\n\n'
      + 'RestfulApi::new 从 RestfulApiCard 构建，invoke 时按映射组装请求。',
    request: [],
    response: [],
    methods: [
      { name: 'new(input_params, queries, headers, paths)', params: 'Value, Value, Value, Value', returns: 'Self', desc: '按卡声明构建映射' },
    ],
  },

  {
    id: 'type-checkpointer-provider',
    module: '内部类',
    name: 'CheckpointerProvider（checkpointer provider）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/checkpointer/mod.rs:439',
    summary: 'checkpointer provider trait：按名称 + conf 构建 Checkpointer 的 SPI。',
    detail: 'checkpointer provider SPI（CheckpointerFactory 的注册表元素）：\n'
      + '提供类型名（"in_memory" / "persistence"）并按 conf 构建 Checkpointer。\n\n'
      + '内置两个 provider（InMemory / Persistence）由 Runner::start 注册（first-wins，宿主先注册的优先）。',
    request: [],
    response: [],
    methods: [
      { name: '类型名', params: '—', returns: '&str', desc: 'provider 注册键（in_memory / persistence）' },
      { name: 'create(conf)', params: '&HashMap<String, Value>', returns: 'SharedCheckpointer', desc: '按 conf 构建 checkpointer' },
    ],
  },

  {
    id: 'type-shared-checkpointer',
    module: '内部数据结构',
    name: 'SharedCheckpointer（checkpointer 共享句柄）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/checkpointer/mod.rs:308',
    summary: '类型别名：Arc<dyn Checkpointer>——checkpointer 的统一共享句柄。',
    detail: '类型别名：checkpointer 的统一共享句柄。\n\n'
      + 'CheckpointerFactory 的 create / get_checkpointer / get_default 与进程默认 checkpointer（get_default_checkpointer / set_default_checkpointer）都用本类型传递。',
    request: [],
    response: [],
    defs: [
      {
        name: 'SharedCheckpointer（类型别名）',
        path: 'session/checkpointer/mod.rs:308',
        desc: 'Arc 共享 + trait object。',
        code: 'pub type SharedCheckpointer = Arc<dyn Checkpointer>;',
      },
    ],
  },
  {
    id: 'type-controller-config',
    module: '外部数据结构',
    name: 'ControllerConfig（控制器基础配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/config.rs:14',
    summary: 'Controller 通用基础配置：控制任务并发与优先级、调度/执行超时、事件队列、持久化、完成信号和意图识别参数。',
    detail: 'ControllerConfig 是 Controller 调度基础设施的通用配置，不是运行中的 Controller，也不包含 duplex 委托、UA 原子性或模型推理参数。DuplexControllerConfig 通过 base 字段组合本类型；DuplexController 构造时再把快照交给 AsyncTaskManager、ParallelEventQueue 和 DuplexTaskScheduler。\n\n'
      + '任务调度：max_concurrent_tasks 是 Controller 全局运行 task 上限，0 表示无限制；schedule_interval 是调度循环检查待执行 task 的间隔；task_timeout 是单个 task 执行看门狗；default_task_priority 会写入没有显式优先级的新 task。它们与“同一 session 是否允许并行查询”不是同一层配置。\n\n'
      + '事件与流：event_queue_size 是事件 channel 容量；event_timeout 是事件/并行协调路径使用的超时预算。suppress_completion_signal 控制基础 TaskScheduler 是否发出 all_tasks_processed 完成信号；stream_first_frame_timeout 是基础 Controller 等待首个流式 chunk 的上限。后两项属于通用 Controller 路径，DuplexController 的独立流式实现不应被假定会读取它们。\n\n'
      + '持久化与意图：enable_task_persistence 允许任务管理状态参与 checkpoint 保存/恢复。启用意图识别时，intent_llm_id 选择模型，intent_type_list 限定暴露给识别模型的意图工具，低于 intent_confidence_threshold 的结果回退为 unknown_task。当前 Rust 中 enable_intent_recognition 仍保留为配置/API 对齐字段，但 duplex 路由代码没有直接读取该开关；不要仅设置它就假设意图识别链已经接通。\n\n'
      + '校验模型：字段公开且支持 serde，因此 struct literal、直接赋值和反序列化都能绕过 setter。default()/default_config() 产生合法默认值；五个 validating setter 会在写入前检查各自约束；validate() 可一次检查全部五项。反序列化不会自动调用 validate()，配置进入运行时前应显式校验。\n\n'
      + '动态更新边界：各组件持有自己的 Arc<RwLock<...>> 或构造期快照。DuplexReActAgent::configure_with_config 会更新 DuplexController 与 RoutingEventHandler 的共享配置，但不会重建或向已经存在的 AsyncTaskManager、ParallelEventQueue、DuplexTaskScheduler 全量传播 base，因此调度器尺寸/周期类配置最好在组件构造前确定。',
    detailLinks: {
      DuplexControllerConfig: 'type-duplex-controller-config',
      DuplexController: 'type-duplex-controller',
      AsyncTaskManager: 'type-async-task-manager',
      ParallelEventQueue: 'type-parallel-event-queue',
      DuplexTaskScheduler: 'type-duplex-task-scheduler',
      task: 'type-task',
      session: 'type-session',
      checkpoint: 'type-checkpointer',
      RoutingEventHandler: 'type-routing-event-handler',
      'DuplexReActAgent::configure_with_config': 'fn-chain-configure-controller',
    },
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'max_concurrent_tasks', type: 'u32', desc: 'Controller 全局最大并发 task 数；默认 5，0 表示不限制', descLinks: { task: 'type-task' } },
      { name: 'schedule_interval', type: 'f64', desc: '调度循环轮询间隔，单位秒；默认 1.0，要求 >= 0.1' },
      { name: 'task_timeout', type: 'Option<f64>', desc: '单个 task 执行超时，单位秒；默认 None，Some 时要求 >= 600.0', descLinks: { task: 'type-task' } },
      { name: 'default_task_priority', type: 'i32', desc: '新 task 未另行指定时的优先级；默认 1，由 RoutingEventHandler 和 matcher 任务创建路径读取', descLinks: { RoutingEventHandler: 'type-routing-event-handler', matcher: 'type-task-matcher' } },
      { name: 'enable_task_persistence', type: 'bool', desc: '是否保存/恢复 TaskManager 状态；默认 false', descLinks: { TaskManager: 'type-task-manager' } },
      { name: 'event_queue_size', type: 'u32', desc: '事件队列 channel 容量；默认 10000，要求 >= 1', descLinks: { ParallelEventQueue: 'type-parallel-event-queue' } },
      { name: 'event_timeout', type: 'f64', desc: '事件处理和并行协调超时预算，单位秒；默认 300.0，要求 >= 100.0' },
      { name: 'enable_intent_recognition', type: 'bool', desc: '意图识别总开关；默认 false。当前 duplex 路由没有直接读取该字段，需由集成路径实际接线' },
      { name: 'suppress_completion_signal', type: 'bool', desc: '是否抑制基础 TaskScheduler 的 all_tasks_processed 完成信号；默认 false' },
      { name: 'stream_first_frame_timeout', type: 'f64', desc: '基础 Controller 等待首个流式 chunk 的超时秒数；默认 30.0' },
      { name: 'intent_llm_id', type: 'Option<String>', desc: '意图识别模型 id；默认 None，由模型提供器选择默认模型' },
      { name: 'intent_confidence_threshold', type: 'f64', desc: '意图置信度阈值；默认 0.7，范围 [0.0, 1.0]，低于阈值回退 unknown_task' },
      { name: 'intent_type_list', type: 'Vec<String>', desc: '提供给识别模型的意图工具名；默认 create_task / pause_task / resume_task / cancel_task / unknown_task' },
    ],
    methods: [
      { name: 'default() / default_config()', params: '无', returns: 'Self', desc: '生成同一套合法默认配置；default_config 是与 Java API 对齐的便捷入口' },
      { name: 'validate()', params: '无', returns: 'Result<(), BaseError>', returnsLinks: { BaseError: 'type-base-error' }, desc: '一次检查 schedule_interval、task_timeout、event_queue_size、event_timeout 和 intent_confidence_threshold；不修改配置' },
      { name: 'set_schedule_interval(value)', params: 'f64', returns: 'Result<(), BaseError>', returnsLinks: { BaseError: 'type-base-error' }, desc: '要求 value >= 0.1，通过后写入' },
      { name: 'set_task_timeout(value)', params: 'Option<f64>', returns: 'Result<(), BaseError>', returnsLinks: { BaseError: 'type-base-error' }, desc: 'None 表示不设 task 超时；Some(value) 要求 value >= 600.0' },
      { name: 'set_event_queue_size(value)', params: 'u32', returns: 'Result<(), BaseError>', returnsLinks: { BaseError: 'type-base-error' }, desc: '要求 value >= 1，通过后写入' },
      { name: 'set_event_timeout(value)', params: 'f64', returns: 'Result<(), BaseError>', returnsLinks: { BaseError: 'type-base-error' }, desc: '要求 value >= 100.0，通过后写入' },
      { name: 'set_intent_confidence_threshold(value)', params: 'f64', returns: 'Result<(), BaseError>', returnsLinks: { BaseError: 'type-base-error' }, desc: '要求 value 位于闭区间 [0.0, 1.0]，通过后写入' },
    ],
    methodsNote: 'max_concurrent_tasks、default_task_priority、enable_task_persistence、enable_intent_recognition、suppress_completion_signal、stream_first_frame_timeout、intent_llm_id 和 intent_type_list 没有专用 setter，可直接修改公开字段；修改后仍建议调用 validate()。validate 不检查 max_concurrent_tasks=0，因为 0 是“无限制”的合法语义，也不对 intent_type_list 的名称或空列表做校验。',
    defsTitle: '默认值与约束',
    defs: [
      {
        name: '默认配置',
        path: 'crates/openjiuwen-core/src/controller/config.rs:103',
        desc: 'default() 与 default_config() 返回相同值。',
        code: 'max_concurrent_tasks = 5\nschedule_interval = 1.0\ntask_timeout = None\ndefault_task_priority = 1\nenable_task_persistence = false\nevent_queue_size = 10000\nevent_timeout = 300.0\nenable_intent_recognition = false\nsuppress_completion_signal = false\nstream_first_frame_timeout = 30.0\nintent_llm_id = None\nintent_confidence_threshold = 0.7\nintent_type_list = [create_task, pause_task, resume_task, cancel_task, unknown_task]',
      },
      {
        name: 'validate() 检查范围',
        path: 'crates/openjiuwen-core/src/controller/config.rs:129',
        desc: 'serde 和公开字段不会自动执行这些规则。',
        code: 'schedule_interval >= 0.1\ntask_timeout == None || task_timeout >= 600.0\nevent_queue_size >= 1\nevent_timeout >= 100.0\n0.0 <= intent_confidence_threshold <= 1.0',
      },
    ],
    examples: [
      {
        text: '先构造并校验基础配置，再包装为 DuplexControllerConfig。使用 validating setter 可以在错误值写入前得到 BaseError；最后调用 validate() 可覆盖直接修改的公开字段。',
        links: { DuplexControllerConfig: 'type-duplex-controller-config', BaseError: 'type-base-error' },
        code: 'use openjiuwen_core::controller::config::ControllerConfig;\nuse openjiuwen_core::duplexagent::base::DuplexControllerConfig;\n\nlet mut base = ControllerConfig::default();\nbase.max_concurrent_tasks = 8;\nbase.default_task_priority = 10;\nbase.set_schedule_interval(0.5)?;\nbase.set_task_timeout(Some(900.0))?;\nbase.set_event_queue_size(2_048)?;\nbase.set_event_timeout(120.0)?;\nbase.enable_intent_recognition = true;\nbase.intent_llm_id = Some("intent-model".to_string());\nbase.set_intent_confidence_threshold(0.8)?;\nbase.validate()?;\n\nlet controller_config = DuplexControllerConfig::new(base);',
      },
    ],
  },

  {
    id: 'type-context-engine-config',
    module: '外部数据结构',
    name: 'ContextEngineConfig（上下文引擎配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/context_engine/context_engine_config.rs:12',
    summary: '控制 ModelContext 的历史保留上限、默认模型窗口切片、reload 提示及兼容性开关；默认保留 200 条、取最近 10 轮。',
    detail: 'ContextEngineConfig 是 ContextEngine 的基础配置快照。ContextEngine 创建 fresh ModelContext 时会 clone 整份配置，因此它主要影响随后新建的上下文；直接修改调用方手中的原配置，不会反向改变已存在的 ContextEngine 或 ModelContext。DuplexReActAgent::new 传 None 时使用 default()，并不代表关闭上下文引擎。\n\n'
      + '有两类不同的“限制”：max_context_message_num 是持久消息缓冲的保留上限，add_message / add_messages 超过它时从最旧消息开始删除；default_window_round_num 与 default_window_message_num 是每次 get_context_window 的默认读取窗口，只决定本次送给模型的切片，不删除缓冲中的消息。切片顺序是先保留最近 N 个对话轮，再应用消息总预算；消息总预算包含 system messages。调用 get_context_window 时显式传入 Some 值会覆盖对应默认值。\n\n'
      + '默认值为 max_context_message_num=200、default_window_round_num=Some(10)、default_window_message_num=None，其余开关为 false、token/model 字段为 None。default_window_round_num 的 JSON 字段缺失表示使用 Some(10)，显式 null 才表示不按轮切片；max_context_message_num 无论字段缺失还是显式 null 都回退 200。\n\n'
      + 'enable_reload=true 会在模型窗口的 system messages 尾部追加 reload_original_context_messages 的使用说明，提示模型遇到 offload 标记时可主动恢复；它本身不创建 offload 数据，也不等同于 checkpoint 恢复。enable_kv_cache_release 对应的 KVCacheManager 仍未移植，当前窗口路径只是保留步骤，开关不会触发实际释放。enable_tiktoken_counter 目前也仅用于 serde 兼容：Rust 侧尚未接入 tiktoken。\n\n'
      + 'context_window_tokens、model_name、model_context_window_tokens 为 resolveContextMax / 遥测兼容字段；当前 ModelContext::get_context_window 尚未把它们接入实际窗口裁剪。不要把设置这些字段理解为已经启用 token 级硬截断。\n\n'
      + 'validate() 检查 max_context_message_num，以及非空的 default_window_message_num、default_window_round_num、context_window_tokens 都必须大于 0。字段是公开的，serde 反序列化、new/default 和 ContextEngine::new 都不会自动调用 validate；model_context_window_tokens 内各 map 值当前也不在校验范围内，调用方应在交给引擎前主动校验。',
    detailLinks: {
      ContextEngine: 'type-context-engine',
      ModelContext: 'type-model-context',
      'DuplexReActAgent::new': 'fn-chain-build-agent',
      'get_context_window': 'fn-model-context-get-context-window',
      'add_message': { id: 'type-model-context', method: 'add_message' },
      checkpoint: 'type-shared-checkpointer',
    },
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'max_context_message_num', type: 'u32', desc: '消息缓冲硬上限，默认 200；追加后超限会从最旧消息开始删除。JSON 缺失或 null 都回退 200，0 会被 validate 拒绝' },
      { name: 'default_window_round_num', type: 'Option<u32>', desc: 'get_context_window 未显式指定 dialogue_round 时的轮次上限；默认 Some(10)，JSON null 表示不按轮切片，Some(0) 非法', descLinks: { get_context_window: 'fn-model-context-get-context-window' } },
      { name: 'default_window_message_num', type: 'Option<u32>', desc: 'get_context_window 未显式指定 window_size 时的消息总预算；默认 None（不做这一级切片），system messages 也占预算，Some(0) 非法', descLinks: { get_context_window: 'fn-model-context-get-context-window' } },
      { name: 'enable_reload', type: 'bool', desc: '默认 false；true 时向 system messages 追加 reload 工具说明。只添加提示，不负责 offload 或 checkpoint 恢复', descLinks: { ModelContext: 'type-model-context', checkpoint: 'type-shared-checkpointer' } },
      { name: 'enable_kv_cache_release', type: 'bool', desc: '默认 false；为 KVCacheManager 兼容预留，当前 Rust get_context_window 路径尚无实际释放实现' },
      { name: 'enable_tiktoken_counter', type: 'bool', desc: '默认 false；当前仅保证配置 JSON 往返兼容，Rust 尚未接入 tiktoken，ModelContext fresh 路径的 token_counter 仍为 None' },
      { name: 'context_window_tokens', type: 'Option<u32>', desc: '预留的 token 窗口 fallback，默认 None；Some(0) 会被 validate 拒绝，当前不直接裁剪 ModelContext 窗口' },
      { name: 'model_name', type: 'Option<String>', desc: '预留的上下文窗口模型名，默认 None；用于与模型 token 上限映射对齐，当前未接入 ModelContext 窗口裁剪' },
      { name: 'model_context_window_tokens', type: 'Option<HashMap<String, u32>>', desc: '预留的“模型名→token 上限”覆盖表，默认 None；map 内数值当前不由 validate 校验，也未接入实际消息裁剪' },
    ],
    methods: [
      { name: 'new() / default()', params: '无', returns: 'Self', desc: '生成相同默认配置：200 条保留上限、最近 10 轮、无消息数预算，全部开关关闭，token/model 字段为空' },
      { name: 'validate()', params: '无', returns: 'Result<(), String>', desc: '依次检查 max_context_message_num 及三个可选正整数；遇到首个 0 返回 greater_than 风格错误。不会校验模型名或 map 内 token 值' },
    ],
    methodsNote: '校验不是构造过程的一部分。若跳过 validate，max_context_message_num=0 会使追加后的消息全部被移除，default_window_message_num=Some(0) 会得到空消息窗口，轮次 0 也没有有效业务语义；推荐在 ContextEngine::new 之前显式调用。',
    methodsNoteLinks: { 'ContextEngine::new': { id: 'type-context-engine', method: 'new(config)' } },
    defsTitle: '默认值与 JSON null 语义',
    defs: [
      {
        name: '默认配置',
        path: 'crates/openjiuwen-core/src/context_engine/context_engine_config.rs:68',
        desc: '“字段缺失”和“字段显式为 null”对 default_window_round_num 的含义不同。',
        code: 'max_context_message_num       = 200      // 缺失或 null → 200\ndefault_window_round_num     = Some(10) // 缺失 → Some(10)，null → None\ndefault_window_message_num   = None     // 缺失或 null → None\nenable_reload                = false\nenable_kv_cache_release      = false    // 当前预留\nenable_tiktoken_counter      = false    // 当前 serde 兼容\ncontext_window_tokens        = None\nmodel_name                    = None\nmodel_context_window_tokens  = None',
      },
      {
        name: '窗口处理顺序',
        path: 'crates/openjiuwen-core/src/context_engine/context.rs:305',
        desc: '配置影响的是缓冲保留和模型窗口两个不同阶段。',
        code: 'add_messages\n  → 处理器链\n  → 写入消息缓冲\n  → 按 max_context_message_num 删除最旧消息\n\nget_context_window\n  → 追加可选 reload system prompt\n  → 按 dialogue round 切片\n  → 按 message budget 切片\n  → 处理器链与窗口修正\n  → 返回 ContextWindow',
      },
    ],
    examples: [
      {
        text: '先配置并显式校验，再交给 ContextEngine。下面会长期保留最近 300 条消息，但每次模型调用默认只取最近 6 轮且最多 40 条（system 消息包含在 40 条内）。',
        links: { ContextEngine: 'type-context-engine', ModelContext: 'type-model-context', get_context_window: 'fn-model-context-get-context-window' },
        code: 'use openjiuwen_core::context_engine::{\n    context_engine_config::ContextEngineConfig,\n    engine::ContextEngine,\n};\n\nlet mut config = ContextEngineConfig::default();\nconfig.max_context_message_num = 300;\nconfig.default_window_round_num = Some(6);\nconfig.default_window_message_num = Some(40);\nconfig.enable_reload = true;\nconfig.validate()?;\n\nlet mut engine = ContextEngine::new(config);\nlet mut context = engine.create_context("session-1");\nlet window = context\n    .get_context_window(system_messages, tools, None, None, &mut kwargs)\n    .await;',
      },
    ],
  },

  {
    id: 'type-processor-spec',
    module: '外部数据结构',
    name: 'ProcessorSpec（上下文处理器 spec）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/context_engine/schema.rs:29',
    summary: '上下文处理器的可序列化安装声明：用类型名选择工厂，用 JSON 配置创建并附加运行时处理器实例。',
    detail: 'ProcessorSpec 是“处理器类型名 + 创建配置”的声明，不是 ContextProcessor 实例，也不会自行处理消息。它把可跨 JSON/JNI 边界传递的配置与 Rust 运行时 trait object 分开：ReActAgentConfig 或 ReactRuntimeConfig 保存 Vec<ProcessorSpec>，ContextEngine 在新建 ModelContext 时才把每个 spec 解析为具体处理器。\n\n'
      + '安装链路：\n'
      + '1. ContextEngine::new 幂等注册内置处理器工厂；也可用 register_processor(type, factory) 注册或覆盖自定义工厂；\n'
      + '2. set_processor_specs(specs) 按 Vec 顺序保存声明，不立即实例化；\n'
      + '3. fresh_context 调用 build_processors，根据 processor_type 从进程级工厂表找到 ProcessorFactory，并把 config 的 clone 交给它；\n'
      + '4. 工厂返回 Box<dyn ContextProcessor>，引擎包装成 Arc<tokio::sync::Mutex<_>> 后调用 ModelContext.set_processors；\n'
      + '5. 不同 fresh ModelContext 得到不同处理器实例；同一 ModelContext 的 clone 共享这些 Arc，因此共享处理器内部状态。\n\n'
      + '运行时影响点：add_message/add_messages 在真正追加前依次执行 trigger_add_messages → on_add_messages；get_context_window 在初始窗口切片后依次执行 trigger_get_context_window → on_get_context_window；compress_context 主动选择压缩类处理器，以空 batch 直接调用 on_add_messages。处理器顺序与 specs 顺序一致，后一个处理器看到前一个处理器返回的消息或窗口。\n\n'
      + 'fresh 限制：set_processor_specs 只影响随后 fresh 创建的上下文。create_context 命中已有 session key 时只返回原上下文 clone，不会重新安装；recover_context 命中内存上下文时也保留原处理器。新 session key、新 ContextEngine，或清除内存上下文后重建，才会按当前 specs 安装；若随后从 checkpoint 恢复消息，仍然是“新处理器实例 + 恢复的旧消息”。\n\n'
      + '容错与覆盖：processor_type 未注册时，该 spec 记录警告并被跳过，其他 spec 继续安装。register_processor 的同名注册覆盖旧工厂；内置注册只补齐尚未注册的类型，不覆盖宿主实现。内置工厂无法反序列化 config 时会静默采用对应 Config::default；若处理器构造校验仍失败，则记录警告并再次用默认配置构造。',
    detailLinks: {
      ReActAgentConfig: 'type-react-agent-config',
      ReactRuntimeConfig: 'type-react-runtime-config',
      ContextEngine: 'type-context-engine',
      ModelContext: 'type-model-context',
      ProcessorFactory: { id: 'type-processor-spec', def: 'ProcessorFactory（处理器工厂）' },
      '内置处理器': { id: 'type-context-engine', def: '内置处理器类型' },
      register_processor: { id: 'type-context-engine', method: 'register_processor(type, factory) / has_processor(type)' },
      set_processor_specs: { id: 'type-context-engine', method: 'set_processor_specs(specs)' },
      create_context: { id: 'type-context-engine', method: 'create_context(session_id)' },
      recover_context: { id: 'type-context-engine', method: 'recover_context(session)' },
      add_messages: { id: 'type-model-context', method: 'add_messages(messages)' },
      get_context_window: 'fn-model-context-get-context-window',
      compress_context: { id: 'type-model-context', method: 'compress_context(processor_types, kwargs)' },
      checkpoint: 'type-shared-checkpointer',
    },
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'processor_type', type: 'String', desc: '处理器工厂注册键，必须与 register_processor 使用的名称完全一致；反序列化兼容 processor_type 和 processorType，序列化输出 processor_type' },
      { name: 'config', type: 'serde_json::Value', desc: '交给对应 ProcessorFactory 的配置 JSON；字段缺失时默认为 Null，内置工厂再尝试反序列化为各自 Config 类型' },
    ],
    methods: [
      { name: 'new(processor_type, config)', params: 'impl Into<String>, serde_json::Value', returns: 'Self', desc: '按给定类型名和 JSON 原样构造声明，不检查类型是否已注册，也不校验具体配置' },
      { name: 'default()', params: '无', returns: 'Self', desc: '派生默认值：processor_type 为空字符串、config 为 Null；通常不能直接作为有效 spec 使用' },
    ],
    methodsNote: 'ProcessorSpec 的 Clone/PartialEq 只比较声明数据；处理器实例及其运行状态不在 spec 中。修改原 Vec 或原 JSON 不会改变已经由工厂创建并安装到 ModelContext 的实例。',
    methodsNoteLinks: { ModelContext: 'type-model-context' },
    defsTitle: '解析与执行关系',
    defs: [
      {
        name: 'ProcessorFactory（处理器工厂）',
        path: 'crates/openjiuwen-core/src/context_engine/engine.rs:33',
        desc: '进程级工厂表的值类型。工厂接收 spec.config 的所有权副本，返回一个新的 ContextProcessor trait object。',
        descLinks: { ProcessorSpec: 'type-processor-spec' },
        code: 'pub type ProcessorFactory = Arc<\n    dyn Fn(serde_json::Value)\n        -> Box<dyn ContextProcessor + Send>\n        + Send\n        + Sync\n>;',
      },
      {
        name: '从声明到运行时实例',
        path: 'crates/openjiuwen-core/src/context_engine/engine.rs:184',
        desc: '声明保存在 ContextEngine，只有 fresh_context 才解析；安装后的 SharedProcessor 由 ModelContext 的异步处理管线调用。',
        descLinks: { ContextEngine: 'type-context-engine', ModelContext: 'type-model-context' },
        code: 'Vec<ProcessorSpec>\n  → ContextEngine::set_processor_specs\n  → fresh_context / build_processors\n  → PROCESSOR_FACTORY_MAP[processor_type](config)\n  → Arc<Mutex<Box<dyn ContextProcessor>>>\n  → ModelContext.processors',
      },
      {
        name: '三个影响阶段',
        path: 'crates/openjiuwen-core/src/context_engine/context.rs:120',
        desc: '自动加入消息、自动构造窗口和主动压缩三条路径；是否介入及如何修改由具体 ContextProcessor 决定。',
        descLinks: { get_context_window: 'fn-model-context-get-context-window', ModelContext: 'type-model-context' },
        code: 'add_message(s)      → trigger_add_messages → on_add_messages\nget_context_window → trigger_get_context_window → on_get_context_window\ncompress_context    → 选压缩处理器 → on_add_messages(empty batch)',
      },
    ],
    examples: [
      {
        text: '纯 Rust 配置：空对象表示使用 MicroCompactProcessorConfig 的 serde/default 值。spec 必须在对应 session 第一次创建上下文之前设置。',
        links: { ContextEngine: 'type-context-engine', ModelContext: 'type-model-context' },
        code: 'use serde_json::json;\n\nlet specs = vec![ProcessorSpec::new(\n    "MicroCompactProcessor",\n    json!({}),\n)];\n\nlet mut engine = ContextEngine::new(ContextEngineConfig::default());\nengine.set_processor_specs(specs);\n\n// 第一次使用 session-1：创建处理器实例并安装到新 ModelContext。\nlet context = engine.create_context("session-1");\nassert_eq!(context.processors().len(), 1);',
      },
      {
        text: 'JSON/JNI 输入同时兼容 Java 风格 processorType 和 Rust 风格 processor_type；Rust 再序列化时使用 processor_type。',
        code: '// Java/JNI 常见输入\n{\n  "processorType": "ToolResultBudgetProcessor",\n  "config": {}\n}\n\n// Rust serde 输出\n{\n  "processor_type": "ToolResultBudgetProcessor",\n  "config": {}\n}',
      },
      {
        text: '已有上下文不会追溯更新。B 会安装新 specs，A 仍持有第一次创建时的处理器集合。',
        code: 'let a = engine.create_context("A");\nengine.set_processor_specs(new_specs);\n\nlet a_again = engine.create_context("A"); // 原处理器的 clone\nlet b = engine.create_context("B");       // 按 new_specs fresh 创建',
      },
    ],
    java: {
      name: 'ContextEngine.ProcessorSpec（record）',
      location: 'Java ContextEngine.createContext 的 processors 参数；经 JniContextEngine 序列化传给 Rust',
      def: 'crates/openjiuwen-jni/java/com/openjiuwen/core/context/ContextEngine.java:152',
      note: 'Java 字段名为 processorType/config；Rust 用 serde alias 接收 processorType，并以 processor_type 作为本地序列化字段名。两侧都把 config 作为开放结构，由对应处理器工厂解释。',
    },
  },

  {
    id: 'type-rail-role',
    module: '外部数据结构',
    name: 'RailRole（rail 捆绑角色）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/base/duplex_controller_config.rs:24',
    summary: '内置 duplex rail 捆绑角色枚举：None / Host（SA）/ Worker（DA）。',
    detail: '内置 duplex rail 捆绑角色（DuplexControllerConfig.rail_role）：\n'
      + '1. None：不自动安装 host/worker 委派 rails（缺省）；\n'
      + '2. Host：SA / host 侧（forHost 捆绑）；\n'
      + '3. Worker：DA / worker 侧（会话 UA 开启时为 forWorkerUaAtomicity 捆绑）。\n\n'
      + 'DuplexReActAgent.configure 时按角色应用 DuplexDelegationRails。',
    request: [],
    response: [],
    methods: [
      { name: 'default()', params: '无', returns: 'Self', desc: 'None' },
    ],
  },

  {
    id: 'type-worker-bg-history-mode',
    module: '外部数据结构',
    name: 'WorkerBgHistoryMode（worker 后台历史模式）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/base/duplex_controller_config.rs:44',
    summary: 'worker 后台历史模式枚举：Isolated / FullSession / SincePlaceholder（SCREAMING_SNAKE 序列化）。',
    detail: 'worker 后台历史模式（DuplexControllerConfig.worker_bg_history_mode）：\n'
      + '1. Isolated：隔离（缺省）；\n'
      + '2. FullSession：完整会话历史；\n'
      + '3. SincePlaceholder：自占位符以来的历史。\n\n'
      + 'serde 序列化为 SCREAMING_SNAKE_CASE（ISOLATED / FULL_SESSION / SINCE_PLACEHOLDER）。',
    request: [],
    response: [],
  },

  {
    id: 'type-model-context',
    module: '内部类',
    name: 'ModelContext（模型上下文）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/context_engine/context.rs:43',
    summary: '单个上下文 key 的模型工作记忆：保存消息/工具，运行处理器，并构造受轮次、消息数和压缩策略约束的 ContextWindow。',
    detail: 'ModelContext 是 ContextEngine.contexts 中的单个可变工作上下文。它保存 user / assistant / tool 消息、当前工具、处理器及 offload 数据；它不是模型客户端，也不负责 session 流、Task 调度或 checkpoint 生命周期。\n\n'
      + '加入消息：add_message / add_messages 先按注册顺序执行处理器的 on_add_messages，再追加处理后的 batch；超过 ContextEngineConfig.max_context_message_num 时从最旧消息开始删除。set_messages 则整批替换并绕过该上限，供快照恢复使用。\n\n'
      + '构造窗口：get_context_window 依次校验 window_size/dialogue_round、加入 system 消息和可选 reload 提示、先按最近对话轮次再按消息预算切片、执行 on_get_context_window 处理器、移除没有前置 assistant tool_call 的开头 tool 消息，最后生成 ContextStats。ContextWindow 才是本次实际交给 Model 的内容，不等于 message_buffer 中的全部历史。\n\n'
      + '压缩与卸载：compress_context 只选择压缩类处理器主动执行；offload 处理器可把原消息保存到 offload_buffer，并在上下文中留下 handle 标记。启用 reload 时窗口会附加 reload_original_context_messages 的调用提示；ModelContext 本身只提供按 handle 读取的方法，不负责注册该工具。\n\n'
      + '克隆语义：消息、工具及 offload_buffer 被复制，处理器使用 Arc<tokio::sync::Mutex<_>> 共享状态。ContextEngine 返回 clone 后，ReactLoop 可在不长期持有引擎锁的情况下调用模型/工具，但结束时必须 update_context 写回消息。context_id 缺省为 default_context_id；当前原生 ContextEngine 实际按一个字符串 key 管理上下文，多 context 注册维度主要位于 JNI 桥。',
    detailLinks: {
      ContextEngine: 'type-context-engine',
      ContextEngineConfig: 'type-context-engine-config',
      ContextWindow: { id: 'type-model-context', def: 'ContextWindow（模型调用窗口）' },
      ContextStats: { id: 'type-model-context', def: 'ContextStats（窗口统计）' },
      Model: 'type-model',
      ReactLoop: 'type-react-loop',
    },
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'session_id', type: 'String', desc: '会话 id' },
      { name: 'context_id', type: 'String', desc: '上下文标识；with_config 缺省为 default_context_id，在 Rust 原生引擎中主要用于身份信息' },
      { name: 'message_buffer', type: 'ContextMessageBuffer', typeLinks: { ContextMessageBuffer: 'type-context-message-buffer' }, desc: '按时间顺序保存 BaseMessage；当前用无内部 cap、无 history prefix 的缓冲，消息上限由 ModelContext 自己执行', descLinks: { BaseMessage: 'type-base-message' } },
      { name: 'tools', type: 'Vec<ToolInfo>', typeLinks: { ToolInfo: 'type-tool-info' }, desc: '上下文当前保存的工具描述；get_context_window 也接收本轮显式 tools 参数' },
      { name: 'processors', type: 'Vec<SharedProcessor>', desc: '异步上下文处理器；每项为 Arc<tokio::sync::Mutex<Box<dyn ContextProcessor>>>，clone 间共享处理器状态' },
      { name: 'workspace_dir', type: 'String', desc: '文件系统 offload 处理器解析输出位置时使用的工作目录' },
      { name: 'config', type: 'ContextEngineConfig', typeLinks: { ContextEngineConfig: 'type-context-engine-config' }, desc: '创建时绑定的消息上限、默认窗口和 reload 配置' },
      { name: 'token_counter', type: 'Option<Arc<dyn TokenCounter>>', desc: '可选 token 计数器；为空时 ContextStats 的 token 数按 0 退化' },
      { name: 'sys_operation', type: 'Option<Arc<SysOperationRuntime>>', typeLinks: { SysOperationRuntime: 'type-sys-operation-runtime' }, desc: '可选系统操作运行时；filesystem offload 优先通过它按工作目录写文件' },
      { name: 'offload_buffer', type: 'HashMap<String, Vec<BaseMessage>>', typeLinks: { BaseMessage: 'type-base-message' }, desc: 'in_memory offload handle → 被卸载消息；filesystem offload 不写入此 map' },
    ],
    methods: [
      { name: 'new(session_id, max_messages)', params: '&str, u32', returns: 'Self', desc: '兼容构造器：以默认 ContextEngineConfig 创建上下文，并覆盖 max_context_message_num', descLinks: { ContextEngineConfig: 'type-context-engine-config' } },
      { name: 'with_config(session_id, config, token_counter)', params: '&str, ContextEngineConfig, Option<Arc<dyn TokenCounter>>', paramsLinks: { ContextEngineConfig: 'type-context-engine-config' }, returns: 'Self', desc: '完整构造器；初始化空消息、工具、处理器和 offload 缓冲' },
      { name: 'with_sys_operation(sys_op)', params: 'Arc<SysOperationRuntime>', paramsLinks: { SysOperationRuntime: 'type-sys-operation-runtime' }, returns: '()', desc: '绑定 filesystem offload 使用的系统操作运行时' },
      { name: 'add_message(message)', params: 'BaseMessage', paramsLinks: { BaseMessage: 'type-base-message' }, returns: '()', desc: '异步加入单条消息：先过 on_add_messages 处理器链，再追加并按 max_context_message_num 删除最旧消息' },
      { name: 'add_messages(messages)', params: 'Vec<BaseMessage>', paramsLinks: { BaseMessage: 'type-base-message' }, returns: 'Vec<BaseMessage>', returnsLinks: { BaseMessage: 'type-base-message' }, desc: '异步加入一批消息，返回处理器转换后实际追加的 batch' },
      { name: 'get_messages() / get_messages_with(size, with_history)', params: '无 / Option<usize>, bool', returns: '&[BaseMessage] / Vec<BaseMessage>', returnsLinks: { BaseMessage: 'type-base-message' }, desc: '读取全部消息借用，或复制最近 N 条；with_history 在当前无 history prefix 的构造方式下没有实际差异' },
      { name: 'set_messages(messages) / clear_messages()', params: 'Vec<BaseMessage> / 无', paramsLinks: { BaseMessage: 'type-base-message' }, returns: '()', desc: '整批替换或清空缓冲；set_messages 不执行处理器，也不按 max_context_message_num 截断' },
      { name: 'pop_messages(size, with_history)', params: 'usize, bool', returns: 'Vec<BaseMessage>', returnsLinks: { BaseMessage: 'type-base-message' }, desc: '从缓冲尾部移除并返回最近 size 条消息；返回值仍保持原时间顺序' },
      { name: 'has_tool_response(call_id)', params: '&str', returns: 'bool', desc: '查找是否存在 role=tool 且 tool_call_id 匹配的响应；空 id 恒为 false' },
      { name: 'set_tools(tools) / get_tools()', params: 'Vec<ToolInfo> / 无', paramsLinks: { ToolInfo: 'type-tool-info' }, returns: '() / &[ToolInfo]', returnsLinks: { ToolInfo: 'type-tool-info' }, desc: '读写上下文保存的工具列表' },
      { name: 'set_processors(processors) / processors()', params: 'Vec<SharedProcessor> / 无', returns: '() / &[SharedProcessor]', desc: '安装或查看处理器；ContextEngine 创建 fresh context 时调用 set_processors', descLinks: { ContextEngine: 'type-context-engine' } },
      { name: 'set_workspace_dir(dir)', params: 'impl Into<String>', returns: '()', desc: '设置处理器可见的工作目录' },
      { name: 'session_id() / context_id() / set_context_id(id)', params: '无 / 无 / impl Into<String>', returns: '&str / &str / ()', desc: '读取会话 id、读取或设置上下文 id' },
      { name: 'get_context_window(system_messages, tools, window_size, dialogue_round, kwargs)', nameLinks: { 'get_context_window(system_messages, tools, window_size, dialogue_round, kwargs)': 'fn-model-context-get-context-window' }, params: 'Vec<BaseMessage>, Vec<ToolInfo>, Option<u32>, Option<u32>, &mut HashMap<String, Value>', paramsLinks: { BaseMessage: 'type-base-message', ToolInfo: 'type-tool-info' }, returns: 'ContextWindow', returnsLinks: { ContextWindow: { id: 'type-model-context', def: 'ContextWindow（模型调用窗口）' } }, desc: '异步构造本次模型输入；None 使用 config 默认值，Some(0) 会 panic，并向 kwargs 写入调用方传入的 window_size' },
      { name: 'compress_context(processor_types, kwargs)', params: 'Option<&[String]>, &mut HashMap<String, Value>', returns: 'String', desc: '主动运行全部或指定类型的压缩处理器；检测到消息修改返回 compressed，否则返回 noop' },
      { name: 'get_offloaded_messages(handle)', params: '&str', returns: 'Option<Vec<BaseMessage>>', returnsLinks: { BaseMessage: 'type-base-message' }, desc: '按 handle 复制读取 in_memory offload 消息；不存在或内容被卸载到文件时返回 None' },
      { name: 'config() / token_counter()', params: '无', returns: '&ContextEngineConfig / Option<&Arc<dyn TokenCounter>>', returnsLinks: { ContextEngineConfig: 'type-context-engine-config' }, desc: '读取创建时绑定的配置与可选 token 计数器' },
    ],
    methodsNote: '窗口的默认筛选顺序是“最近 N 轮”再“总消息预算”；总消息预算同时包含 system_messages，因此系统消息会占用窗口名额。ContextWindow 构造完后还会剔除开头孤立的 tool 消息，避免给模型发送无对应 tool_call 的非法序列。',
    methodsNoteLinks: { ContextWindow: { id: 'type-model-context', def: 'ContextWindow（模型调用窗口）' } },
    defsTitle: '相关返回结构',
    defs: [
      {
        name: 'ContextWindow（模型调用窗口）',
        path: 'crates/openjiuwen-core/src/context_engine/schema.rs:66',
        desc: 'get_context_window 的返回值；get_messages() 按 system_messages + context_messages 合并，作为模型调用的消息列表。',
        descLinks: { get_context_window: 'fn-model-context-get-context-window' },
        code: 'pub struct ContextWindow {\n    pub system_messages: Vec<BaseMessage>,\n    pub context_messages: Vec<BaseMessage>,\n    pub tools: Vec<ToolInfo>,\n    pub statistic: ContextStats,\n}',
        codeLinks: { BaseMessage: 'type-base-message', ToolInfo: 'type-tool-info', ContextStats: { id: 'type-model-context', def: 'ContextStats（窗口统计）' } },
      },
      {
        name: 'ContextStats（窗口统计）',
        path: 'crates/openjiuwen-core/src/context_engine/schema.rs:39',
        desc: '统计窗口内 system/user/assistant/tool 消息数、对话轮数、工具数及各类 token；没有 token_counter 时消息与工具 token 均为 0。',
        code: 'pub struct ContextStats {\n    pub total_messages: i32,\n    pub total_tokens: i32,\n    pub total_dialogues: i32,\n    pub system_messages: i32,\n    pub user_messages: i32,\n    pub assistant_messages: i32,\n    pub tool_messages: i32,\n    pub tools: i32,\n    // 另有各角色 message_tokens 与 tool_tokens\n}',
      },
    ],
    examples: [
      {
        text: '下面展示“完整缓冲”与“本轮窗口”的区别。add_messages 会改变上下文；get_context_window 只派生模型输入，不会把筛选后的窗口反写为完整历史。',
        links: { add_messages: { id: 'type-model-context', method: 'add_messages(messages)' }, get_context_window: 'fn-model-context-get-context-window' },
        code: 'let mut context = ModelContext::with_config(\n    "session-1",\n    ContextEngineConfig::default(),\n    None,\n);\n\nlet appended = context.add_messages(turn_messages).await;\nlet all_messages = context.get_messages();\n\n// 只保留最近 20 条、最近 5 个对话轮；system 消息也占 20 条预算。\nlet window = context\n    .get_context_window(system_messages, tools, Some(20), Some(5), &mut kwargs)\n    .await;\nlet model_messages = window.get_messages();',
      },
    ],
    java: {
      name: 'ModelContext（abstract class）/ JniModelContext / SessionModelContext',
      location: 'Java 调用抽象接口，JniModelContext 将操作经 JniContextEngine 委托给 Rust ModelContext',
      def: 'crates/openjiuwen-jni/java/com/openjiuwen/core/context/ModelContext.java:24',
      note: 'Java API 为同步方法；JNI 实现以 contextHandle 指向 Rust 侧共享上下文。Java 的 statistic/reloaderTool 等表面比当前原生 Rust struct 更宽，其中 reloaderTool 在 JNI 类中当前返回 null，而压缩、消息和窗口操作已下沉到 Rust。',
    },
  },

  {
    id: 'fn-model-context-get-context-window',
    module: '内部类',
    name: 'ModelContext::get_context_window（构造模型上下文窗口）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/context_engine/context.rs:305',
    summary: '从完整消息缓冲派生一次模型调用窗口：加入系统提示、按轮次和消息预算切片、执行处理器、修复消息序列并统计用量。',
    detail: '方法签名：async fn get_context_window(&mut self, system_messages: Vec<BaseMessage>, tools: Vec<ToolInfo>, window_size: Option<u32>, dialogue_round: Option<u32>, kwargs: &mut HashMap<String, Value>) -> ContextWindow。它负责“从完整 ModelContext 派生本次要交给 Model 的窗口”，不负责调用模型，也不会把普通切片结果覆盖回 message_buffer。\n\n'
      + '执行顺序：\n'
      + '1. 校验调用方显式传入的 window_size 和 dialogue_round；Some(0) 会 assert panic，None 不在此步报错；\n'
      + '2. 复制 system_messages。ContextEngineConfig.enable_reload 为 true 时，在尾部追加 reload_original_context_messages 使用说明；\n'
      + '3. 从完整 message_buffer 克隆上下文消息，先保留最近 N 个对话轮，再应用总消息预算；\n'
      + '4. 构造初始 ContextWindow，并把调用方原始 window_size 写入 kwargs["window_size"]：Some(n) 写数字，None 写 null；该值不是配置回退后的有效预算；\n'
      + '5. 按 ProcessorSpec 的注册顺序执行 ContextProcessor。每个处理器先用 trigger_get_context_window 判断是否介入，再可通过 on_get_context_window 返回替换后的窗口；后一个处理器看到前一个处理器的结果；\n'
      + '6. 删除 context_messages 开头连续的 tool 消息；若上下文全是 tool 消息则清空，避免向模型发送没有前置 assistant tool_calls 的非法开头；\n'
      + '7. 对最终 system/context 消息和 tools 计算 ContextStats，然后返回 ContextWindow。\n\n'
      + '两个筛选维度：dialogue_round 的 None 回退到 config.default_window_round_num；对话轮从一组连续 user 消息开始，到不含 tool_calls 的 assistant 消息结束，工具调用中的 assistant/tool 消息属于该轮。window_size 的 None 回退到 config.default_window_message_num；它是 system_messages + context_messages 的总条数预算，因此 system 消息会先占用名额，剩余名额才留给最新上下文消息。若调用值和配置值都为 None，对应维度不切片。\n\n'
      + '重要边界：tools 完全采用本次入参，不会自动读取 ModelContext.tools；返回窗口是拥有数据的快照，之后修改它不会反向修改消息缓冲。ContextProcessor 获得 &mut ProcessorContext，因而处理器自身仍可能改写 ModelContext 或执行摘要/offload。当前 KVCacheManager.release 与 ContextProcessorStateRecorder 遥测尚未实现，不影响返回值。',
    detailLinks: {
      ModelContext: 'type-model-context',
      Model: 'type-model',
      BaseMessage: 'type-base-message',
      ToolInfo: 'type-tool-info',
      ContextWindow: { id: 'type-model-context', def: 'ContextWindow（模型调用窗口）' },
      ContextStats: { id: 'type-model-context', def: 'ContextStats（窗口统计）' },
      ContextEngineConfig: 'type-context-engine-config',
      ProcessorSpec: 'type-processor-spec',
      ToolCall: 'type-tool-call',
    },
    reviewed: true,
    request: [
      { name: 'self', type: '&mut ModelContext', required: true, desc: '当前模型上下文；需要可变引用，因为异步处理器可通过 ProcessorContext 改写消息或 offload 状态', link: 'type-model-context' },
      { name: 'system_messages', type: 'Vec<BaseMessage>', required: true, desc: '本轮要置于窗口最前面的系统消息；enable_reload 开启时函数会再追加 reload 提示', typeLinks: { BaseMessage: 'type-base-message' } },
      { name: 'tools', type: 'Vec<ToolInfo>', required: true, desc: '本轮直接放入 ContextWindow 的工具描述；不会与 self.tools 自动合并', typeLinks: { ToolInfo: 'type-tool-info' } },
      { name: 'window_size', type: 'Option<u32>', required: true, desc: '总消息条数预算，包含 system 与 context；None 回退到 default_window_message_num，Some(0) panic' },
      { name: 'dialogue_round', type: 'Option<u32>', required: true, desc: '保留最近对话轮数；None 回退到 default_window_round_num，Some(0) panic' },
      { name: 'kwargs', type: '&mut HashMap<String, serde_json::Value>', required: true, desc: '扩展参数 map；当前函数写入原始 window_size，调用方可在返回后读取该副作用' },
    ],
    response: [
      {
        name: 'ContextWindow',
        type: 'ContextWindow',
        desc: '最终模型窗口；已经过处理器、开头 tool 消息修复和统计计算',
        link: { id: 'type-model-context', def: 'ContextWindow（模型调用窗口）' },
        children: [
          { name: 'system_messages', type: 'Vec<BaseMessage>', desc: '筛选后保留的系统消息及可选 reload 提示', typeLinks: { BaseMessage: 'type-base-message' } },
          { name: 'context_messages', type: 'Vec<BaseMessage>', desc: '从完整缓冲派生并经处理器修改后的上下文消息', typeLinks: { BaseMessage: 'type-base-message' } },
          { name: 'tools', type: 'Vec<ToolInfo>', desc: '调用方传入并可能被处理器替换的工具列表', typeLinks: { ToolInfo: 'type-tool-info' } },
          { name: 'statistic', type: 'ContextStats', desc: '最终窗口的消息数、对话轮数、工具数和 token 统计', link: { id: 'type-model-context', def: 'ContextStats（窗口统计）' } },
        ],
      },
    ],
    methodsTitle: '返回值访问',
    methods: [
      { name: 'window.get_messages()', params: '无', returns: 'Vec<BaseMessage>', returnsLinks: { BaseMessage: 'type-base-message' }, desc: '按 system_messages 在前、context_messages 在后的顺序复制合并，供 Model 调用' },
      { name: 'window.get_tool_list()', params: '无', returns: '&[ToolInfo]', returnsLinks: { ToolInfo: 'type-tool-info' }, desc: '借用窗口中的工具列表' },
    ],
    methodsNote: '本方法直接返回 ContextWindow，不返回 Result。无效的显式 0 值通过 assert 触发 panic；处理器接口本身返回 ProcessResult，也没有错误返回通道。',
    methodsNoteLinks: { ContextWindow: { id: 'type-model-context', def: 'ContextWindow（模型调用窗口）' } },
    defsTitle: '筛选规则',
    defs: [
      {
        name: '窗口切片顺序',
        path: 'crates/openjiuwen-core/src/context_engine/context.rs:365',
        desc: '轮次筛选先执行，消息预算后执行；预算优先保留最后的 system 消息，再用剩余容量保留最后的 context 消息。',
        code: '完整 message_buffer\n    ↓ 最近 dialogue_round 轮\n轮次筛选后的 context_messages\n    ↓ window_size - 保留的 system 消息数\n最后若干条 context_messages\n    ↓ ContextProcessor → 去除开头孤立 tool → 统计\nContextWindow',
      },
      {
        name: '对话轮边界',
        path: 'crates/openjiuwen-core/src/context_engine/context_utils.rs:96',
        desc: '一轮从 user 消息或连续 user 消息组开始，以第一条不含 tool_calls 的终态 assistant 消息结束；尚无终态 assistant 的尾部 user 输入也可形成未完成轮。',
        descLinks: { BaseMessage: 'type-base-message', ToolCall: 'type-tool-call' },
        code: 'user → assistant                         // 一轮\nuser → assistant(tool_calls) → tool → assistant // 一轮\nuser                                      // 未完成的一轮',
      },
    ],
    examples: [
      {
        text: '使用配置默认值构造窗口。None 并不总是“不限制”：它会先读取 ContextEngineConfig 中对应的默认值。',
        links: { ContextEngineConfig: 'type-context-engine-config' },
        code: 'let mut kwargs = HashMap::new();\nlet window = context\n    .get_context_window(\n        system_messages,\n        visible_tools,\n        None, // 使用 config.default_window_message_num\n        None, // 使用 config.default_window_round_num\n        &mut kwargs,\n    )\n    .await;\n\nlet messages = window.get_messages();\nmodel.invoke_default(&messages, Some(window.get_tool_list())).await?;\n\n// 写入的是调用方原始参数，所以这里仍是 JSON null。\nassert_eq!(kwargs["window_size"], serde_json::Value::Null);',
      },
      {
        text: '显式限制最近 5 轮、最多 20 条消息。20 条包含系统消息；若有 2 条系统消息且没有处理器进一步扩展窗口，最多留下 18 条上下文消息。',
        code: 'let window = context\n    .get_context_window(\n        vec![system_1, system_2],\n        tools,\n        Some(20),\n        Some(5),\n        &mut kwargs,\n    )\n    .await;\n\nassert!(window.system_messages.len() <= 2);\nassert!(window.system_messages.len() + window.context_messages.len() <= 20);',
      },
    ],
    java: {
      name: 'ModelContext#getContextWindow（抽象方法）',
      location: 'JniModelContext.getContextWindow 将参数序列化后调用 JniContextEngine.nativeContextGetContextWindow',
      def: 'crates/openjiuwen-jni/java/com/openjiuwen/core/context/ModelContext.java:133',
      note: 'Java 抽象声明实际位于 com.openjiuwen.core.context.ModelContext；JniModelContext 只负责 JSON 往返和按 role 恢复具体消息子类，窗口选择、处理器和统计行为由 Rust 本方法执行。',
    },
  },

  {
    id: 'type-react-loop',
    module: '内部类',
    name: 'ReactLoop（ReAct 循环）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/react/react_loop.rs:92',
    summary: 'duplex ReAct 的实际执行体：准备上下文，循环调用模型与能力，处理 rail、流输出、UA 提交和后台轮策略。',
    detail: 'ReactLoop 是 ReActTaskExecutor 委托的实际 ReAct 执行体；它不负责调度 Task，而负责把一次已开始的 react Task 跑出结果。\n\n'
      + '一次普通 run 的主流程：\n'
      + '1. 从 inputs 提取 query，按 ReactRuntimeConfig 创建或恢复 ModelContext，并准备历史消息、上下文处理器和流式 emitter；\n'
      + '2. 构造 AgentCallbackContext，触发 BeforeInvoke；rail 可以改写上下文或要求提前结束；\n'
      + '3. execute_loop 在迭代上限内调用 Model，取得 AssistantMessage；模型调用前后会触发对应 rail；\n'
      + '4. 若响应含 ToolCall，则从 AbilityManager 取得可见工具并执行，生成 ToolMessage 后写回上下文，再进入下一轮模型调用；\n'
      + '5. 若无有效工具调用、出现 input_required / force finish、达到迭代上限或被新一轮 barge 取代，则生成终态结果；\n'
      + '6. finally 阶段触发 AfterInvoke，把克隆的 ModelContext 写回 ContextEngine，并保存会话上下文。\n\n'
      + 'run_from_pending 用于复用 matcher 与 LLM 并行规划阶段已经得到的 AssistantMessage，从该响应继续工具阶段，避免重复进行第一次模型调用。invoke_plan_model_only 则只进行这次推测性模型规划，不提交用户消息，也不输出 token。\n\n'
      + '后台完成、远程委派进度和 MCP 异步进度轮会使用独立的 background-{taskId} 上下文，并由 BackgroundCompletionPolicy 决定迭代数、工具是否可用以及历史合并策略。DuplexController.wire_ua_atomicity(...) 会向本类型注入 SessionUaGate 与 UaCommitListener，以保证同一 session 的关键 U/A 提交顺序。',
    detailLinks: {
      ReActTaskExecutor: 'type-react-task-executor',
      ReactRuntimeConfig: 'type-react-runtime-config',
      ModelContext: 'type-model-context',
      AgentCallbackContext: 'type-agent-callback-context',
      AssistantMessage: 'type-assistant-message',
      ToolCall: 'type-tool-call',
      ContextEngine: 'type-context-engine',
      BackgroundCompletionPolicy: 'type-background-completion-policy',
      DuplexController: 'type-duplex-controller',
      SessionUaGate: 'type-session-ua-gate',
      UaCommitListener: 'type-ua-commit-listener',
    },
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'runtime_config', type: 'ReactRuntimeConfig', typeLinks: { ReactRuntimeConfig: 'type-react-runtime-config' }, desc: '模型、prompt、历史、上下文处理器、流式与后台轮策略' },
      { name: 'model', type: 'Model', desc: '统一 LLM 调用入口，由 runtime_config.react_config.model_client_config 构造', typeLinks: { Model: 'type-model' } },
      { name: 'session_ua_atomicity_enabled', type: 'AtomicBool', desc: '是否启用 session 级 UA 原子性' },
      { name: 'ua_commit_listener', type: 'Mutex<Arc<dyn UaCommitListener>>', desc: 'U/A 对提交后的监听器；缺省为 NoOpUaCommitListener', typeLinks: { UaCommitListener: 'type-ua-commit-listener' } },
      { name: 'session_ua_gate', type: 'Mutex<Option<Arc<SessionUaGate>>>', desc: '并发轮次的 UA 顺序闸门；仅启用原子性时保存', typeLinks: { SessionUaGate: 'type-session-ua-gate' } },
    ],
    methods: [
      { name: 'new(runtime_config)', params: 'ReactRuntimeConfig', paramsLinks: { ReactRuntimeConfig: 'type-react-runtime-config' }, returns: 'Result<Self, String>', desc: '校验 model_client_config 并构造 Model；缺少模型配置时返回错误', descLinks: { Model: 'type-model' } },
      { name: 'runtime_config() / model()', params: '无', returns: '&ReactRuntimeConfig / &Model', returnsLinks: { ReactRuntimeConfig: 'type-react-runtime-config', Model: 'type-model' }, desc: '读取运行配置和模型入口' },
      { name: 'configure_ua_atomicity(enabled, listener, gate)', params: 'bool, Option<Arc<dyn UaCommitListener>>, Option<Arc<SessionUaGate>>', paramsLinks: { UaCommitListener: 'type-ua-commit-listener', SessionUaGate: 'type-session-ua-gate' }, returns: '()', desc: '由 DuplexController 注入或清除 UA 原子性组件', descLinks: { DuplexController: 'type-duplex-controller' } },
      { name: 'invoke_plan_model_only(event, session, context_engine, ability_manager, agent_owner)', params: '&InputEvent, &AgentSessionApi, &mut ContextEngine, &dyn AbilityManager, Option<&dyn AgentRef>', paramsLinks: { InputEvent: 'type-input-event', AgentSessionApi: 'type-agent-session-api', ContextEngine: 'type-context-engine', AgentRef: 'type-agent-ref' }, returns: 'Result<LlmPendingResult, String>', desc: 'matcher 并行协调使用的推测性首次模型调用；不流式输出，也不提交用户消息' },
      { name: 'run(inputs, session, context_engine, ability_manager, agent_owner, agent_tag)', params: '&Value, &AgentSessionApi, Arc<Mutex<ContextEngine>>, &dyn AbilityManager, Option<&dyn AgentRef>, &str', paramsLinks: { AgentSessionApi: 'type-agent-session-api', ContextEngine: 'type-context-engine', AgentRef: 'type-agent-ref' }, returns: 'Result<Value, String>', desc: '从用户输入开始完整执行 ReAct，并在结束时写回、保存模型上下文' },
      { name: 'run_from_pending(response, model_context, query, ...)', params: 'AssistantMessage, ModelContext, String, &AgentSessionApi, Arc<Mutex<ContextEngine>>, &dyn AbilityManager, Option<&dyn AgentRef>, &str', paramsLinks: { AssistantMessage: 'type-assistant-message', ModelContext: 'type-model-context', AgentSessionApi: 'type-agent-session-api', ContextEngine: 'type-context-engine', AgentRef: 'type-agent-ref' }, returns: 'Result<Value, String>', desc: '复用推测性规划结果，从已有的第一次 AssistantMessage 继续循环' },
      { name: 'execute_loop(...)', params: 'AgentCallbackContext, ModelContext, query, AbilityManager, session, config, pending 等', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context', ModelContext: 'type-model-context' }, returns: 'Result<Value, String>', desc: '核心迭代循环：模型阶段、上下文提交、工具阶段、barge/force-finish 与终态判定' },
      { name: 'resolve_iteration_limit(config) / resolve_tools_for_round(all_tools)', params: '&ReActAgentConfig / &[ToolInfo]', paramsLinks: { ReActAgentConfig: 'type-react-agent-config', ToolInfo: 'type-tool-info' }, returns: 'i32 / Vec<ToolInfo>', returnsLinks: { ToolInfo: 'type-tool-info' }, desc: '按前台或后台轮策略选择迭代上限和本轮可见工具' },
    ],
    methodsNote: 'ReactLoop 会调用 AbilityManager，但具体能力注册和分发由 BaseAbilityManager / DuplexAbilityManager 负责；Task 状态更新、终止 chunk 发布与 stream 清理由外层 TaskExecutePipeline 负责。',
    methodsNoteLinks: { BaseAbilityManager: 'type-base-ability-manager', DuplexAbilityManager: 'type-duplex-ability-manager', TaskExecutePipeline: 'type-task-execute-pipeline' },
  },
{
    id: 'type-tool-call-inputs',
    module: '外部数据结构',
    name: 'ToolCallInputs（rail 工具调用输入）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:112',
    highlight: true,
    top: 6,
    summary: 'rail 工具调用事件输入（EventInputs 实现）：tool_call / tool_name / tool_args / tool_result / tool_msg。',
    detail: 'rail 工具调用事件输入（afterToolCall / beforeToolCall hook 的 inputs）：\n'
      + '1. tool_call：原始工具调用（可空）；tool_name / tool_args：工具名与参数；\n'
      + '2. tool_result / tool_msg：执行结果与工具消息（可空，before 阶段无）。\n\n'
      + '实现 EventInputs（InvokeInputs / ModelCallInputs / ToolCallInputs 三种事件输入之一）。',
    detailLinks: { EventInputs: { id: 'type-invoke-inputs', def: 'EventInputs' }, InvokeInputs: 'type-invoke-inputs', ModelCallInputs: 'type-model-call-inputs', ToolCallInputs: 'type-tool-call-inputs' },
    request: [],
    response: [],
    fields: [
      { name: 'tool_call', type: 'Option<serde_json::Value>', desc: '原始工具调用' },
      { name: 'tool_name', type: 'String', desc: '工具名' },
      { name: 'tool_args', type: 'serde_json::Value', desc: '工具参数' },
      { name: 'tool_result', type: 'Option<serde_json::Value>', desc: '执行结果（before 阶段无）' },
      { name: 'tool_msg', type: 'Option<serde_json::Value>', desc: '工具消息（before 阶段无）' },
    ],
    examplesTitle: '示例',
    examples: [
      {
        text: '真实调用点：McpInputRespRail.before_tool_call（mcp_input_resp_rail.rs:197-205）——从 ctx.inputs 反序列化出本类型，按 tool_name 路由：拦截 submit_mcp_input_resp 虚拟工具、其余工具直接放过。tool_args 可能以 JSON 字符串形态到达（Java parseToolArgsMap 语义）。',
        links: { McpInputRespRail: 'type-mcp-input-resp-rail' },
        code: '// rail 内（mcp_input_resp_rail.rs:197-205 简化）\nlet Ok(inputs) = serde_json::from_value::<ToolCallInputs>(ctx.inputs.clone()) else {\n    return;\n};\nif inputs.tool_name != McpAsyncTaskContracts::SUBMIT_MCP_INPUT_RESP_TOOL {\n    return;   // 非目标工具，放行\n}\n// tool_args 可能是 JSON 字符串（Java parseToolArgsMap 语义）\nlet tool_args = match &inputs.tool_args {\n    Value::Object(m) => m.clone(),\n    Value::String(raw) if !raw.trim().is_empty() => {\n        serde_json::from_str::<Value>(raw).ok()\n            .and_then(|v| v.as_object().cloned())\n            .unwrap_or_default()\n    }\n    _ => Map::new(),\n};',
      },
      {
        text: '结构体全字段示例（AfterToolCall 阶段形态：tool_call / tool_result / tool_msg 都已填）：tool_call 是模型产出的原始工具调用 JSON（含 id/type/function 嵌套）；tool_args 是参数对象；tool_result 是执行结果文本；tool_msg 是对应的 ToolMessage 序列化。',
        links: { ToolMessage: 'type-tool-message' },
        code: 'let inputs = ToolCallInputs {\n    tool_call: Some(json!({\n        "id": "call_abc123",\n        "type": "function",\n        "function": {\n            "name": "uiagent_action",\n            "arguments": "{\"query\": \"打开 qq 音乐\"}"\n        }\n    })),\n    tool_name: "uiagent_action".to_string(),\n    tool_args: json!({\n        "query": "打开 qq 音乐",\n        "mcp_task_id": "task-media-42"\n    }),\n    tool_result: Some(json!({\n        "output": "任务已提交后台执行",\n        "result_type": "answer"\n    })),\n    tool_msg: Some(json!({\n        "role": "tool",\n        "content": "任务已提交后台执行",\n        "tool_call_id": "call_abc123"\n    })),\n};\n\n// 序列化后经 ctx.inputs 传给 rail（跨 rail/JNI 统一 Value）\nlet value = serde_json::to_value(&inputs).unwrap();',
      },
    ],
  },

  {
    id: 'type-react-runtime-config',
    module: '外部数据结构',
    name: 'ReactRuntimeConfig（ReAct 运行配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/react/react_runtime_config.rs:30',
    summary: 'Duplex ReAct 循环的运行时快照：组合模型配置、场景 prompt、U* formatter、工具策略、上下文种子与模型流式开关。',
    detail: 'ReactRuntimeConfig 是 DuplexReActAgent 交给 ReactLoop 的运行时配置快照。ReActAgentConfig 负责模型 client、模型请求参数、max_iterations 等基础 ReAct 设置；本类型在其上增加 duplex 场景需要的 prompt 选择、进度查询格式化、后台完成与工具暴露策略、上下文处理器和历史种子。Controller 的事件队列、matcher、task 并发与 UA 原子性不归它管理，而由 DuplexControllerConfig 控制。\n\n'
      + 'system prompt 选择按轮次类型发生：普通前台轮使用 system_prompt；后台完成轮使用非空的 background_completion_system_prompt，未提供时不生成 system message；远端委派进度轮使用 remote_delegation_progress_system_prompt，未提供或空白时回退内置默认文案。这里只有两个可选场景 system prompt。MCP 异步任务进度通过 mcp_async_task_progress_query_formatter 生成 U* 查询；某些 MCP 终态续跑可适用后台完成策略，但不存在独立的 MCP system prompt 字段。\n\n'
      + '四个 formatter 都以 Arc<dyn Trait> 保存，负责把后台完成、in-flight 占位、远端委派进度或 MCP 异步任务进度转换为模型可读的合成查询。未配置时 build() 自动安装各自 Default*Formatter。ReactRuntimeConfig 同时实现 BackgroundCompletionQueryFormatterSource 和 ProgressQueryFormatterSource，Controller / 发布器可以只依赖这两个来源 trait 获取 formatter。\n\n'
      + 'context_processors 非空时优先于 react_config.context_processors；两者都为空则不安装处理器。history_messages 是静态种子，主要用于测试；生产环境通常配置 session_history_loader，并用 agent_id 参与加载。只有当前上下文尚无持久消息、且不是后台完成轮时才播种：先写静态历史，再写 loader 返回的历史，避免每轮重复插入。\n\n'
      + 'llm_streaming 只控制底层模型是否真正调用 Model::stream。实际模型调用还受 Session 的流形态控制：会话不要求流时直接 Model::invoke；会话要求流但 llm_streaming=false 时仍用 invoke，并合成一个 chunk 维持外层流结构；两者都允许时才逐块消费模型流。\n\n'
      + '构造可用 new、with_processors_and_history 或 builder。builder().build() 返回值不是 Result，但 react_config 是必填项，遗漏会 panic("reactConfig is required")。未显式设置的后台策略使用 BackgroundCompletionPolicyBuilder 默认值；前台工具策略会从后台策略派生兼容规则，默认隐藏后台 allow-list 中的工具。Clone 会 clone 值字段，并 Arc 共享 formatter、handler 与 history loader。',
    detailLinks: {
      DuplexReActAgent: 'type-duplex-react-agent',
      ReactLoop: 'type-react-loop',
      ReActAgentConfig: 'type-react-agent-config',
      DuplexControllerConfig: 'type-duplex-controller-config',
      BackgroundCompletionQueryFormatterSource: { id: 'type-react-runtime-config', def: 'Formatter 来源 trait' },
      ProgressQueryFormatterSource: { id: 'type-react-runtime-config', def: 'Formatter 来源 trait' },
      Controller: 'type-duplex-controller',
      'U*': 'type-query-formatters',
      ProcessorSpec: 'type-processor-spec',
      Session: 'type-session',
      Model: 'type-model',
      BackgroundCompletionPolicyBuilder: 'type-background-completion-policy',
    },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'react_config', type: 'ReActAgentConfig', typeLinks: { ReActAgentConfig: 'type-react-agent-config' }, desc: '必填的基础 ReAct 配置；ReactLoop 从中读取模型配置、请求配置、max_iterations 及 fallback context_processors' },
      { name: 'system_prompt', type: 'String', desc: '普通前台 ReAct 轮的 system prompt；空白字符串不会生成 system message' },
      { name: 'background_completion_system_prompt', type: 'Option<String>', desc: '后台完成轮的 system prompt；None 或空白表示该轮不增加 system message，不回退普通 system_prompt' },
      { name: 'remote_delegation_progress_system_prompt', type: 'Option<String>', desc: '远端委派进度轮的 system prompt；None 或空白时回退内置 DEFAULT_REMOTE_DELEGATION_PROGRESS_SYSTEM_PROMPT' },
      { name: 'background_completion_query_formatter', type: 'Arc<dyn BackgroundCompletionQueryFormatter>', typeLinks: { BackgroundCompletionQueryFormatter: { id: 'type-query-formatters', def: 'BackgroundCompletionQueryFormatter' } }, desc: '把后台完成载荷格式化成合成查询；默认 DefaultBackgroundCompletionQueryFormatter' },
      { name: 'in_flight_placeholder_formatter', type: 'Arc<dyn InFlightPlaceholderFormatter>', typeLinks: { InFlightPlaceholderFormatter: { id: 'type-query-formatters', def: 'InFlightPlaceholderFormatter' } }, desc: '格式化在途委派占位内容；默认 DefaultInFlightPlaceholderFormatter' },
      { name: 'remote_delegation_progress_query_formatter', type: 'Arc<dyn RemoteDelegationProgressQueryFormatter>', typeLinks: { RemoteDelegationProgressQueryFormatter: { id: 'type-query-formatters', def: 'RemoteDelegationProgressQueryFormatter' } }, desc: '把远端委派进度载荷格式化成 U*；默认 DefaultRemoteDelegationProgressQueryFormatter' },
      { name: 'mcp_async_task_progress_query_formatter', type: 'Arc<dyn McpAsyncTaskProgressQueryFormatter>', typeLinks: { McpAsyncTaskProgressQueryFormatter: { id: 'type-query-formatters', def: 'McpAsyncTaskProgressQueryFormatter' } }, desc: '把 MCP 异步任务进度格式化成 U*；默认 DefaultMcpAsyncTaskProgressQueryFormatter' },
      { name: 'gated_barge_cancel_handler', type: 'Option<Arc<dyn GatedBargeCancelHandler>>', typeLinks: { GatedBargeCancelHandler: { id: 'type-react-runtime-config', def: 'GatedBargeCancelHandler（抢话取消处理器）' } }, desc: '新用户轮到达时取消陈旧 gated park 的可选宿主 hook；默认 None' },
      { name: 'background_completion_policy', type: 'BackgroundCompletionPolicy', typeLinks: { BackgroundCompletionPolicy: 'type-background-completion-policy' }, desc: '后台完成轮的触发、迭代与工具暴露规则；缺省由 BackgroundCompletionPolicyBuilder::default().build() 生成' },
      { name: 'foreground_tool_policy', type: 'ToolExposurePolicy', typeLinks: { ToolExposurePolicy: 'type-tool-exposure-policy' }, desc: '普通前台轮独立的工具表过滤策略；未显式设置时，根据后台策略生成“隐藏后台 allow-list”兼容规则' },
      { name: 'context_processors', type: 'Vec<ProcessorSpec>', typeLinks: { ProcessorSpec: 'type-processor-spec' }, desc: '运行时上下文处理器声明；非空时覆盖 react_config.context_processors 的来源，默认空' },
      { name: 'history_messages', type: 'Vec<BaseMessage>', typeLinks: { BaseMessage: 'type-base-message' }, desc: '新且空的前台上下文的静态历史种子；先于 session_history_loader 结果写入，默认空，生产环境通常不使用' },
      { name: 'agent_id', type: 'Option<String>', desc: '传给 SessionHistoryLoader 的 agent 标识；未配置时传空字符串，默认 None' },
      { name: 'session_history_loader', type: 'Option<Arc<dyn SessionHistoryLoader>>', typeLinks: { SessionHistoryLoader: { id: 'type-react-runtime-config', def: 'SessionHistoryLoader（会话历史加载器）' } }, desc: '按 agent_id、session_id 和 AgentSessionApi 加载跨会话历史的可选策略；只在空的前台上下文初始化时调用', descLinks: { AgentSessionApi: 'type-agent-session-api' } },
      { name: 'llm_streaming', type: 'bool', desc: '是否在满足会话流形态时调用底层 Model::stream；默认 false。false 不等于外层无流，而是可由 invoke 结果合成单 chunk', descLinks: { Model: 'type-model' } },
    ],
    methodsTitle: '构造、读取与 Builder 方法',
    methods: [
      { name: 'new(react_config, system_prompt)', params: 'ReActAgentConfig, impl Into<String>', paramsLinks: { ReActAgentConfig: 'type-react-agent-config' }, returns: 'Self', desc: '常用二参构造器；内部经 builder 设置两个必需信息，其余字段采用 builder 默认值' },
      { name: 'with_processors_and_history(react_config, system_prompt, processors, history)', params: 'ReActAgentConfig, impl Into<String>, Vec<ProcessorSpec>, Vec<BaseMessage>', paramsLinks: { ReActAgentConfig: 'type-react-agent-config', ProcessorSpec: 'type-processor-spec', BaseMessage: 'type-base-message' }, returns: 'Self', desc: '兼容四参构造器；除基础配置与 prompt 外，同时设置运行时处理器和静态历史' },
      { name: 'builder()', params: '无', returns: 'ReactRuntimeConfigBuilder', desc: '创建默认 builder；react_config 尚未设置，system_prompt 为空，集合为空，llm_streaming=false' },
      { name: 'build()', params: 'builder self', returns: 'ReactRuntimeConfig', desc: '补齐默认 formatter 与策略后构造快照；缺少 react_config 时直接 panic，而不是返回 Result' },
      { name: 'react_config() / system_prompt()', params: '无', returns: '&ReActAgentConfig / &str', returnsLinks: { ReActAgentConfig: 'type-react-agent-config' }, desc: '借用读取基础 ReAct 配置与普通前台 system prompt' },
      { name: 'background_completion_system_prompt() / remote_delegation_progress_system_prompt()', params: '无', returns: 'Option<&str>', desc: '读取两个可选场景 system prompt；返回借用，不转移 String' },
      { name: '*_query_formatter() / in_flight_placeholder_formatter()', params: '无', returns: '&dyn 对应 formatter trait', desc: '从内部 Arc 借用各场景 formatter，供 ReactLoop、Controller 或进度发布器调用', descLinks: { ReactLoop: 'type-react-loop', Controller: 'type-duplex-controller' } },
      { name: 'background_completion_policy() / foreground_tool_policy()', params: '无', returns: '&BackgroundCompletionPolicy / &ToolExposurePolicy', returnsLinks: { BackgroundCompletionPolicy: 'type-background-completion-policy', ToolExposurePolicy: 'type-tool-exposure-policy' }, desc: '读取后台完成与前台工具暴露策略' },
      { name: 'context_processors() / history_messages()', params: '无', returns: '&[ProcessorSpec] / &[BaseMessage]', returnsLinks: { ProcessorSpec: 'type-processor-spec', BaseMessage: 'type-base-message' }, desc: '读取处理器声明及静态历史种子' },
      { name: 'agent_id() / session_history_loader()', params: '无', returns: 'Option<&str> / Option<&dyn SessionHistoryLoader>', desc: '读取生产历史加载所需的 agent id 与 loader' },
      { name: 'is_llm_streaming()', params: '无', returns: 'bool', desc: '返回底层模型流开关；是否真正 stream 还要结合 Session 流形态', descLinks: { Session: 'type-session' } },
      { name: 'foreground_tool_exposure(value) / background_completion(value)', params: '&serde_json::Value', returns: 'ReactRuntimeConfigBuilder', desc: '从 JSON map 尝试解析对应策略；解析失败时保留 builder 当前值，不用错误配置覆盖默认值' },
      { name: 'merge_from(other)', params: '&ReactRuntimeConfig', returns: 'ReactRuntimeConfigBuilder', desc: '把现有快照的全部字段复制到 builder；值字段 clone，trait 策略对象通过 Arc 共享，适合再覆盖少数字段' },
    ],
    methodsNote: '除表中专门说明的方法外，builder 还为每个字段提供同名 setter。ReactRuntimeConfig 字段私有，构造后通过 getter 读取；需要变更时通常使用 builder().merge_from(&old).<field>(...).build() 生成新快照。',
    defsTitle: '默认值与优先级',
    defs: [
      {
        name: 'Builder 缺省行为',
        path: 'crates/openjiuwen-core/src/duplexagent/react/react_runtime_config.rs:312',
        desc: 'react_config 是唯一必须显式设置的字段；其他缺省项在 build 时补齐。',
        code: 'react_config                  = 必填，缺失时 panic\nsystem_prompt                 = ""\n两个场景 system prompt        = None\n四个 formatter                = 各自 Default*Formatter\ngated_barge_cancel_handler    = None\nbackground_completion_policy  = BackgroundCompletionPolicyBuilder 默认值\nforeground_tool_policy        = 从后台 allow-list 派生兼容隐藏规则\ncontext_processors / history  = []\nagent_id / history_loader     = None\nllm_streaming                 = false',
      },
      {
        name: '上下文种子与处理器优先级',
        path: 'crates/openjiuwen-core/src/duplexagent/react/reactloop/react_round_policy.rs:203',
        desc: '运行时配置只在适用的初始化节点消费这些列表，不会每轮重复写入。',
        code: '处理器：\n  runtime.context_processors 非空 → 使用 runtime 列表\n  否则 react_config.context_processors 非空 → 使用基础配置列表\n  否则 → 不安装\n\n空的前台上下文历史：\n  history_messages\n  → session_history_loader.load_with_session(agent_id, session_id, session)\n  → 当前用户消息\n\n已有持久消息或后台完成轮 → 跳过历史播种',
      },
      {
        name: 'Formatter 来源 trait',
        path: 'crates/openjiuwen-core/src/duplexagent/react/react_runtime_config.rs:139',
        desc: 'ReactRuntimeConfig 实现两个窄接口，让发布器无需依赖完整配置类型。',
        code: 'BackgroundCompletionQueryFormatterSource\n  → background_completion_query_formatter()\n\nProgressQueryFormatterSource\n  → remote_delegation_progress_query_formatter()\n  → mcp_async_task_progress_query_formatter()',
      },
      {
        name: 'SessionHistoryLoader（会话历史加载器）',
        path: 'crates/openjiuwen-core/src/context_engine/session_history_loader.rs:16',
        desc: '同步历史种子 SPI。load(agent_id, session_id) 返回 BaseMessage 列表；load_with_session 还能读取 AgentSessionApi，默认委托给 load。约定只返回 user / assistant / tool 消息，不返回 system。',
        descLinks: { BaseMessage: 'type-base-message', AgentSessionApi: 'type-agent-session-api' },
        code: 'pub trait SessionHistoryLoader: Send + Sync {\n    fn load(&self, agent_id: &str, session_id: &str)\n        -> Vec<BaseMessage>;\n\n    fn load_with_session(\n        &self,\n        agent_id: &str,\n        session_id: &str,\n        session: &AgentSessionApi,\n    ) -> Vec<BaseMessage>;\n}',
      },
      {
        name: 'GatedBargeCancelHandler（抢话取消处理器）',
        path: 'crates/openjiuwen-core/src/duplexagent/schema/gated_tool_barge_cancel_support.rs:70',
        desc: '当新用户轮到来时，RoutingEventHandler 可调用 on_new_user_turn 取消旧的 gated/sticky park；返回 true 表示确有旧等待被关闭。cancel_ta_formatter 可覆盖取消时写入的合成 T*A* 文案。',
        descLinks: { RoutingEventHandler: 'type-routing-event-handler' },
        code: 'pub trait GatedBargeCancelHandler: Send + Sync {\n    fn on_new_user_turn(\n        &self,\n        context_engine: &mut ContextEngine,\n        host_session: &AgentSessionApi,\n        new_user_query: &str,\n    ) -> bool;\n\n    fn cancel_ta_formatter(&self) -> &dyn CancelTaFormatter;\n}',
        codeLinks: { ContextEngine: 'type-context-engine', AgentSessionApi: 'type-agent-session-api' },
      },
    ],
    examples: [
      {
        text: '最小构造：先把模型 client 写入 ReActAgentConfig，再生成运行时快照。new 使用默认 formatter、后台策略和非流式模型调用。',
        links: { ReActAgentConfig: 'type-react-agent-config', Model: 'type-model' },
        code: 'use openjiuwen_core::duplexagent::react::ReactRuntimeConfig;\nuse openjiuwen_core::single_agent::react_agent_config::ReActAgentConfig;\n\nlet mut react = ReActAgentConfig::new();\nreact.configure_model_client(\n    "openai",\n    "${API_KEY}",\n    "https://api.example.com/v1",\n    "your-model",\n    true,\n);\n\nlet runtime = ReactRuntimeConfig::new(\n    react,\n    "你是一个严谨的任务助手。",\n);\nassert!(!runtime.is_llm_streaming());',
      },
      {
        text: '按需使用 builder：启用真实 LLM token 流、配置两个场景 prompt，并让运行时 ProcessorSpec 覆盖 ReActAgentConfig 中的处理器来源。',
        links: { ProcessorSpec: 'type-processor-spec', BaseMessage: 'type-base-message', '构造 Agent': 'fn-chain-build-agent' },
        code: 'use openjiuwen_core::context_engine::schema::ProcessorSpec;\nuse openjiuwen_core::duplexagent::react::ReactRuntimeConfig;\nuse serde_json::json;\n\nlet runtime = ReactRuntimeConfig::builder()\n    .react_config(react)\n    .system_prompt("你是前台任务助手。")\n    .background_completion_system_prompt(Some(\n        "后台任务已经结束，请整合结果。".to_string(),\n    ))\n    .remote_delegation_progress_system_prompt(Some(\n        "根据远端进度更新当前结论。".to_string(),\n    ))\n    .context_processors(vec![ProcessorSpec::new(\n        "ToolResultBudgetProcessor",\n        json!({}),\n    )])\n    .agent_id("travel-agent")\n    .llm_streaming(true)\n    .build();',
      },
    ],
  },

  {
    id: 'type-duplex-react-agent',
    module: '外部接口',
    name: 'DuplexReActAgent（duplex ReAct agent）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:72',
    summary: 'duplex ReAct 宿主 Agent：组装事件路由、task 调度、ReAct 循环、能力执行与 rail 回调。',
    detail: 'DuplexReActAgent 是 duplex 子系统的对外 Agent 与宿主装配根，不是只封装一次模型调用的普通 ReActAgent。\n\n'
      + '它同时承担三种协议角色：BaseAgent 面向 Runner 和通用 Agent 调用方；DuplexHostAgent 向 duplex 内部组件暴露 DuplexController、DuplexAbilityManager、策略和 formatter；AgentRef 为 rail 提供受控下转入口。\n\n'
      + '职责分工：\n'
      + '1. DuplexController 接收 InputEvent，管理事件队列、matcher 路由、task 调度和并行流生命周期；\n'
      + '2. ReActTaskExecutor 把调度器中的 react task 交给 ReactLoop，ReactLoop 执行“调模型 → 执行工具 → 再调模型”循环；\n'
      + '3. DuplexAbilityManager 管理工具 / agent / workflow / MCP 能力及异步结果 sink，Agent 与 DuplexController 持有同一 Arc；\n'
      + '4. AgentCallbackManager 按优先级触发 rail，介入 invoke、model 和 tool 的前后与异常节点；\n'
      + '5. ContextEngine 保存共享模型上下文，TaskScopedAgentSessionApi 按 task_id 路由并发输出。\n\n'
      + '构造采用 build → Arc::new → init 两阶段：init 需要 Arc<Self> 才能把 Weak<dyn DuplexHostAgent> 宿主回引绑给 DuplexController、ReActTaskExecutor 和 RoutingEventHandler；Weak 避免 DuplexReActAgent → DuplexController → ReActTaskExecutor → DuplexReActAgent 形成 Arc 强引用环。\n\n'
      + '正常运行链路：Value 输入先转为 InputEvent；DuplexController 启动 ParallelEventQueue 与 DuplexTaskScheduler 并发布事件；RoutingEventHandler 运行 matcher 或创建 react task；ReActTaskExecutor 最终调用 ReactLoop；模型和工具结果再经 TaskScopedAgentSessionApi 写回对应 task 的输出流。\n\n'
      + '配置分为两层：ReactRuntimeConfig 控制模型、prompt、历史和后台轮策略；DuplexControllerConfig 控制 matcher、session 并行、SessionUaGate 的 UA 原子性及后台完成事件。配置应用时由 DuplexDelegationRails 按 Host / Worker 角色重建内置 rail。\n\n'
      + '执行入口：invoke(inputs, session) 是 BaseAgent trait 的非流式适配入口，内部调用 invoke_controller，并由 DuplexController::invoke 等待底层流结束、收集全部块；本类固有的 stream / stream_via_controller 是实时 duplex 入口，立即返回可逐块消费的 ParallelControllerStream。两类入口共用 DuplexController 的流式任务机制。BaseAgent trait 中的 stream 当前是为满足 trait 而保留的空流实现，不能作为 duplex 运行入口。',
    fresh: true,
    detailLinks: {
      DuplexController: 'type-duplex-controller',
      BaseAgent: 'type-base-agent',
      InputEvent: 'type-input-event',
      ReActTaskExecutor: 'type-react-task-executor',
      ReactLoop: 'type-react-loop',
      DuplexAbilityManager: 'type-duplex-ability-manager',
      AgentCallbackManager: 'type-agent-callback-manager',
      AgentRef: 'type-agent-ref',
      ContextEngine: 'type-context-engine',
      TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api',
      DuplexHostAgent: 'type-duplex-host-agent',
      ParallelEventQueue: 'type-parallel-event-queue',
      DuplexTaskScheduler: 'type-duplex-task-scheduler',
      RoutingEventHandler: 'type-routing-event-handler',
      ReactRuntimeConfig: 'type-react-runtime-config',
      DuplexControllerConfig: 'type-duplex-controller-config',
      SessionUaGate: 'type-session-ua-gate',
      DuplexDelegationRails: 'type-duplex-delegation-rails',
      'invoke(inputs, session)': { id: 'type-base-agent', method: 'invoke(inputs, session)' },
      invoke_controller: 'fn-duplex-react-agent-invoke-controller',
      'DuplexController::invoke': { id: 'type-duplex-controller', method: 'invoke(inputs, session)' },
      'stream / stream_via_controller': 'fn-duplex-react-agent-stream',
      ParallelControllerStream: 'type-parallel-controller-stream',
      'BaseAgent trait 中的 stream': { id: 'type-base-agent', method: 'stream(inputs, session)' },
    },
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'card', type: 'AgentCard', desc: '身份卡', typeLinks: { AgentCard: 'type-agent-card' } },
      { name: 'callback_manager', type: 'AgentCallbackManager', typeLinks: { AgentCallbackManager: 'type-agent-callback-manager' }, desc: 'rail 注册表与回调触发' },
      { name: 'duplex_ability_manager', type: 'Arc<DuplexAbilityManager>', desc: '能力注册表（与控制器共享）', typeLinks: { DuplexAbilityManager: 'type-duplex-ability-manager' } },
      { name: 'config', type: 'Arc<RwLock<DuplexControllerConfig>>', typeLinks: { DuplexControllerConfig: 'type-duplex-controller-config' }, desc: '最近应用的 Controller 配置快照；实时配置同步写入 controller' },
      { name: 'controller', type: 'Arc<DuplexController>', typeLinks: { DuplexController: 'type-duplex-controller' }, desc: '事件、matcher、task、UA 闸门与流生命周期的编排器' },
      { name: 'runtime_config', type: 'ReactRuntimeConfig', typeLinks: { ReactRuntimeConfig: 'type-react-runtime-config' }, desc: 'ReAct 运行配置：模型、prompt、轮次、历史、后台完成策略与 LLM 流式开关' },
      { name: 'react_loop', type: 'Arc<ReactLoop>', typeLinks: { ReactLoop: 'type-react-loop' }, desc: '真正执行模型 / 工具循环' },
      { name: 'auto_delegation_rails', type: 'Mutex<Vec<usize>>', desc: '自动安装的 delegation rail 标识；重新配置时先注销，避免重复触发', descLinks: { rail: 'type-agent-rail' } },
    ],
    methods: [
      { name: 'new(card, runtime_config, context_engine_config)', nameLinks: { 'new(card, runtime_config, context_engine_config)': 'fn-chain-build-agent' }, params: 'AgentCard, ReactRuntimeConfig, Option<ContextEngineConfig>', paramsLinks: { AgentCard: 'type-agent-card', ReactRuntimeConfig: 'type-react-runtime-config', ContextEngineConfig: 'type-context-engine-config' }, returns: 'Result<Arc<DuplexReActAgent>, BaseError>', returnsLinks: { DuplexReActAgent: 'type-duplex-react-agent' }, desc: '两阶段构造并完成 DuplexController、ReActTaskExecutor、RoutingEventHandler 和 UA 原子性接线', descLinks: { DuplexController: 'type-duplex-controller', ReActTaskExecutor: 'type-react-task-executor', RoutingEventHandler: 'type-routing-event-handler' } },
      { name: 'invoke(inputs, session)', nameLinks: { 'invoke(inputs, session)': { id: 'type-base-agent', method: 'invoke(inputs, session)' } }, params: 'Value, Option<Session>', paramsLinks: { Session: 'type-session' }, returns: 'Result<Value, BaseError>', desc: 'BaseAgent trait 的非流式实现：要求 session 为 Some；调用 invoke_controller 后把 ControllerOutput 转为 invoke 结果。trait 要求 &mut self，Arc 共享调用方实际应优先用 &self 的 invoke_controller', descLinks: { BaseAgent: 'type-base-agent', invoke_controller: 'fn-duplex-react-agent-invoke-controller' } },
      { name: 'invoke_controller(inputs, session)', nameLinks: { 'invoke_controller(inputs, session)': 'fn-duplex-react-agent-invoke-controller' }, params: 'Value, &Session', paramsLinks: { Session: 'type-session' }, returns: 'Result<ControllerOutput, BaseError>', desc: '批量入口：内部创建 TaskScopedAgentSessionApi，把输入转为 InputEvent 后交给 DuplexController::invoke，并收集全部 chunk', descLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', InputEvent: 'type-input-event', 'DuplexController::invoke': { id: 'type-duplex-controller', method: 'invoke(inputs, session)' } } },
      { name: 'stream(inputs, session, stream_modes)', nameLinks: { 'stream(inputs, session, stream_modes)': 'fn-duplex-react-agent-stream' }, params: 'Value, Arc<TaskScopedAgentSessionApi>, Option<Vec<StreamMode>>', paramsLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', StreamMode: 'type-stream-mode' }, returns: 'Result<ParallelControllerStream, BaseError>', returnsLinks: { ParallelControllerStream: 'type-parallel-controller-stream' }, desc: '主要 duplex 实时入口：把输入转为 InputEvent 后交给 DuplexController::stream，并立即返回可逐块消费的流', descLinks: { InputEvent: 'type-input-event', 'DuplexController::stream': { id: 'type-duplex-controller', method: 'stream(inputs, session, stream_modes)' } } },
      { name: 'stream_via_controller(inputs, session, stream_modes)', nameLinks: { 'stream_via_controller(inputs, session, stream_modes)': 'fn-duplex-react-agent-stream' }, params: 'Value, &Session, Option<Vec<StreamMode>>', paramsLinks: { Session: 'type-session', StreamMode: 'type-stream-mode' }, returns: 'Result<ParallelControllerStream, BaseError>', returnsLinks: { ParallelControllerStream: 'type-parallel-controller-stream' }, desc: 'JNI 友好实时入口：内部创建 TaskScopedAgentSessionApi，并按调用场景为底层 AgentSessionApi 准备 StreamWriter', descLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', AgentSessionApi: 'type-agent-session-api', StreamWriter: 'type-stream-writer' } },
      { name: 'configure_shared(config)', params: 'Value', returns: 'Result<(), BaseError>', desc: 'Arc 共享后的配置入口：JSON Object 按字段合并为 DuplexControllerConfig 并应用；非 Object 直接返回 Ok，不修改配置', descLinks: { DuplexControllerConfig: 'type-duplex-controller-config' } },
      { name: 'configure_with_config(config)', nameLinks: { 'configure_with_config(config)': 'fn-chain-configure-controller' }, params: 'DuplexControllerConfig', paramsLinks: { DuplexControllerConfig: 'type-duplex-controller-config' }, returns: 'Result<(), BaseError>', desc: '使用已构造的类型化配置全量替换当前快照' },
      { name: 'configure_from_json(config)', params: '&Value', returns: 'Result<(), BaseError>', desc: '先把完整 JSON 反序列化为 DuplexControllerConfig，再执行全量替换', descLinks: { DuplexControllerConfig: 'type-duplex-controller-config' } },
      { name: 'register_rail_shared(rail)', nameLinks: { 'register_rail_shared(rail)': 'fn-chain-register-rails' }, params: 'Box<dyn AgentRail>', paramsLinks: { AgentRail: 'type-agent-rail' }, returns: 'Result<(), BaseError>', desc: 'Arc 共享后的 rail 注册入口；调用 AgentRail.init、注册 rail 声明的工具并写入 AgentCallbackManager', descLinks: { AgentRail: 'type-agent-rail', AgentCallbackManager: 'type-agent-callback-manager' } },
      { name: 'add_tool_shared(card)', nameLinks: { 'add_tool_shared(card)': { id: 'type-duplex-react-agent', method: 'add_tool_shared(card)' } }, params: 'ToolCard', paramsLinks: { ToolCard: 'type-tool-card' }, returns: 'Result<(), BaseError>', desc: '宿主已被 Arc 共享后，把工具 schema 追加到 DuplexAbilityManager 的迟注册区', descLinks: { DuplexAbilityManager: 'type-duplex-ability-manager' } },
      { name: 'add_matcher(matcher)', params: 'Arc<dyn TaskMatcher>', paramsLinks: { TaskMatcher: 'type-task-matcher' }, returns: '&Self', desc: '按 matcher 自身优先级注册到 DuplexController 的 MatcherRegistry，支持链式调用', descLinks: { DuplexController: 'type-duplex-controller', MatcherRegistry: 'type-matcher-registry' } },
      { name: 'add_matcher_with_priority(matcher, priority)', params: 'Arc<dyn TaskMatcher>, i32', paramsLinks: { TaskMatcher: 'type-task-matcher' }, returns: '&Self', desc: '以显式优先级注册到 MatcherRegistry，支持链式调用', descLinks: { MatcherRegistry: 'type-matcher-registry' } },
      { name: 'add_task_executor(task_type, executor)', params: '&str, Arc<dyn DuplexTaskExecutor>', paramsLinks: { DuplexTaskExecutor: 'type-duplex-task-executor' }, returns: '()', desc: '把自定义 task_type 执行器注册到 DuplexTaskScheduler（async）', descLinks: { DuplexTaskScheduler: 'type-duplex-task-scheduler' } },
      { name: 'execute_tools(ctx, tool_calls, session, tag)', nameLinks: { 'execute_tools(ctx, tool_calls, session, tag)': { id: 'type-duplex-ability-manager', method: 'execute(ctx, tool_calls, session, tag)' } }, params: '&AgentCallbackContext, &[ToolCall], Option<&Session>, Option<&str>', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context', ToolCall: 'type-tool-call', Session: 'type-session' }, returns: 'Vec<ToolExecutionEntry>', desc: '绕过 DuplexController / ReactLoop，直接经 DuplexAbilityManager 批量执行工具；仍触发工具 rail，主要用于 JNI 兼容、demo 和 benchmark', descLinks: { DuplexController: 'type-duplex-controller', ReactLoop: 'type-react-loop', DuplexAbilityManager: 'type-duplex-ability-manager', rail: 'type-agent-rail' } },
      { name: 'set_mcp_async_task_result_sink_shared(sink)', nameLinks: { 'set_mcp_async_task_result_sink_shared(sink)': { id: 'type-duplex-ability-manager', method: 'set/get_mcp_async_task_result_sink(...)' } }, params: 'Option<Arc<dyn McpAsyncTaskResultSink>>', paramsLinks: { McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink' }, returns: '()', desc: '安装或清除 MCP 异步任务的会话级进度、结果与错误发布通道；不负责启动任务' },
      { name: 'set_parallel_tool_execution_enabled_shared(enabled)', nameLinks: { 'set_parallel_tool_execution_enabled_shared(enabled)': { id: 'type-duplex-ability-manager', method: 'set_parallel_tool_execution_enabled(enabled) / is_parallel_tool_execution_enabled()' } }, params: 'bool', returns: '()', desc: '动态开关工具并行执行；与 session 查询并行是两个独立开关' },
      { name: 'is_parallel_tool_execution_enabled_shared()', nameLinks: { 'is_parallel_tool_execution_enabled_shared()': { id: 'type-duplex-ability-manager', method: 'set_parallel_tool_execution_enabled(enabled) / is_parallel_tool_execution_enabled()' } }, params: '无', returns: 'bool', desc: '查询工具并行执行开关' },
      { name: 'set_delegate_resume_hint_template_shared(template)', params: 'impl Into<String>', returns: 'Result<(), String>', desc: '只更新 McpAsyncTaskPromptConfig 的挂起任务续答提示模板；空白模板返回 Err', descLinks: { McpAsyncTaskPromptConfig: 'type-mcp-async-task-prompt-config' } },
      { name: 'release_session(session_id)', params: '&str', returns: '()', desc: '取消 DuplexController 事件队列订阅，并通过 Runner::release 清理会话持久化资源', descLinks: { DuplexController: 'type-duplex-controller', Runner: 'runner-instantiate' } },
      { name: 'BaseAgent::stream(inputs, session)', nameLinks: { 'BaseAgent::stream(inputs, session)': { id: 'type-base-agent', method: 'stream(inputs, session)' } }, params: 'Value, Option<Session>', paramsLinks: { Session: 'type-session' }, returns: 'Pin<Box<dyn Stream<Item = OutputSchema> + Send>>', returnsLinks: { OutputSchema: 'type-output-schema' }, desc: '当前返回空流，仅用于满足 trait；请使用上述固有 stream 入口' },
    ],
    methodsNote: 'ReactRuntimeConfig 控制“模型如何思考和使用工具”；DuplexControllerConfig 控制“请求和 task 如何路由、并发和提交”。',
    methodsNoteLinks: { ReactRuntimeConfig: 'type-react-runtime-config', DuplexControllerConfig: 'type-duplex-controller-config' },
    examples: [
      {
        text: '假设 card、runtime_config 和 context_engine_config 已准备好。非流式调用使用 invoke_controller：它接受普通 Session，并在返回前等待 DuplexController 的输出流结束。',
        links: { invoke_controller: 'fn-duplex-react-agent-invoke-controller', Session: 'type-session', DuplexController: 'type-duplex-controller' },
        code: 'use openjiuwen_core::duplexagent::DuplexReActAgent;\nuse openjiuwen_core::session::session::Session;\nuse serde_json::json;\n\nlet agent = DuplexReActAgent::new(\n    card,\n    runtime_config,\n    Some(context_engine_config),\n).await?;\n\nlet session = Session::new(Some("conversation-001"));\nlet output = agent\n    .invoke_controller(\n        json!({"query": "总结今天的任务"}),\n        &session,\n    )\n    .await?;\nprintln!("{output:?}");',
      },
      {
        text: '直接调用固有 stream 时，调用方需要先准备 TaskScopedAgentSessionApi 并选择 StreamMode；它返回可逐块消费的 ParallelControllerStream。这才是 DuplexReActAgent 的实时流入口，不是 BaseAgent trait 中当前返回空流的同名方法。',
        links: { stream: 'fn-duplex-react-agent-stream', TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', StreamMode: 'type-stream-mode', ParallelControllerStream: 'type-parallel-controller-stream', DuplexReActAgent: 'type-duplex-react-agent', BaseAgent: 'type-base-agent' },
        code: 'use std::sync::Arc;\nuse openjiuwen_core::session::agent_session::AgentCard as SessionAgentCard;\nuse openjiuwen_core::session::{TaskScopedAgentSessionApi, stream::StreamMode};\nuse openjiuwen_core::single_agent::base::BaseAgent;\nuse serde_json::json;\n\n// 假设 agent 已由 DuplexReActAgent::new 构造完成。\nlet session_card = SessionAgentCard::Base(agent.card().base.clone());\nlet task_session = Arc::new(TaskScopedAgentSessionApi::create_with_stream_modes(\n    Some("conversation-stream-001"),\n    None,\n    session_card,\n    vec![StreamMode::Output, StreamMode::Trace],\n));\n\nlet mut output_stream = agent\n    .stream(\n        json!({"query": "实时说明执行进度"}),\n        Arc::clone(&task_session),\n        Some(vec![StreamMode::Output, StreamMode::Trace]),\n    )\n    .await?;\n\nwhile let Some(chunk) = output_stream.next().await? {\n    println!("{chunk:?}");\n}\n\nagent.release_session("conversation-stream-001").await;',
      },
      {
        text: '实时调用可使用 stream_via_controller：它内部创建 TaskScopedAgentSessionApi，返回后由调用方逐块拉取 ParallelControllerStream。',
        links: { stream_via_controller: 'fn-duplex-react-agent-stream', TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', ParallelControllerStream: 'type-parallel-controller-stream' },
        code: 'use openjiuwen_core::session::stream::StreamMode;\nuse serde_json::json;\n\nlet mut stream = agent\n    .stream_via_controller(\n        json!({"query": "实时说明执行进度"}),\n        &session,\n        Some(vec![StreamMode::Output]),\n    )\n    .await?;\n\nwhile let Some(chunk) = stream.next().await? {\n    println!("{chunk:?}");\n}',
      },
      {
        text: '假设 agent、session 与应用实现的 sink 已存在。Agent 由 Arc 共享后仍可动态配置工具并行、MCP 异步结果通道和挂起任务续答模板；execute_tools 可绕过完整 ReAct 流程直接测试一批 ToolCall。',
        links: { ToolCall: 'type-tool-call', execute_tools: { id: 'type-duplex-react-agent', method: 'execute_tools(ctx, tool_calls, session, tag)' }, 'MCP 异步结果通道': 'type-mcp-async-task-result-sink' },
        code: 'use openjiuwen_core::foundation::llm::tool_call::ToolCall;\nuse openjiuwen_core::single_agent::rail::AgentCallbackContext;\n\nagent.set_parallel_tool_execution_enabled_shared(true);\nagent.set_mcp_async_task_result_sink_shared(Some(sink));\nagent.set_delegate_resume_hint_template_shared(\n    "任务 {mcp_task_id} 等待输入：{message}\\n参数：{requested_schema_json}",\n)?;\n\nlet ctx = AgentCallbackContext {\n    agent: Some(agent.as_ref()),\n    ..Default::default()\n};\nlet calls = [ToolCall::new(\n    "call-1",\n    "search",\n    r#"{"keyword":"天气"}"#,\n)];\nlet entries = agent\n    .execute_tools(&ctx, &calls, Some(&session), Some("production"))\n    .await;',
      },
    ],
    java: {
      name: 'DuplexReActAgent（extends BaseAgent implements DuplexHostAgent）',
      location: 'crates/openjiuwen-jni/java/com/openjiuwen/core/duplexagent/DuplexReActAgent.java',
      def: 'DuplexReActAgent.java:68',
      note: 'Java 通过继承组合基类能力；Rust 通过持有 DuplexController / ReactLoop / DuplexAbilityManager 并实现 BaseAgent + DuplexHostAgent + AgentRef 表达同样的角色。',
      noteLinks: { DuplexController: 'type-duplex-controller', ReactLoop: 'type-react-loop', DuplexAbilityManager: 'type-duplex-ability-manager', BaseAgent: 'type-base-agent', DuplexHostAgent: 'type-duplex-host-agent', AgentRef: 'type-agent-ref' },
    },
  },

  {
    id: 'fn-duplex-react-agent-stream',
    module: '外部接口',
    name: 'DuplexReActAgent::stream（流式执行）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:280',
    summary: 'DuplexReActAgent 的主要实时入口：提交输入事件，返回可逐块消费的 ParallelControllerStream。',
    detail: '方法签名：stream(self: &Arc<Self>, inputs: Value, session: Arc<TaskScopedAgentSessionApi>, stream_modes: Option<Vec<StreamMode>>) -> Result<ParallelControllerStream, BaseError>。\n\n'
      + '执行步骤：\n'
      + '1. InputEvent::from_user_input 把 JSON 字符串或对象转成输入事件；数组、数字、bool 和 null 会返回 BaseError；\n'
      + '2. 若 inputs 带 deferred A2A task id，将其复制到事件 metadata；\n'
      + '3. 调用 DuplexController::stream；Controller 按 allow_parallel_session_queries 选择并行或非并行路径；\n'
      + '4. 并行路径为本次流生成 stream_task_id，绑定 task writer，注册 session，并把 InputEvent 发布到 ParallelEventQueue；\n'
      + '5. RoutingEventHandler 进行 UA 闸门、matcher / LLM fallback 路由并创建 task，Scheduler 再把 react task 交给 ReActTaskExecutor 和 ReactLoop；\n'
      + '6. 返回的 ParallelControllerStream 可用 next() 读取统一 ControllerOutputChunk，或用 next_frame() 保留原始 OutputSchema / ControllerOutputChunk 身份。读到终止块、END_FRAME、通道关闭或丢弃流时会触发订阅、task writer 和 stream ref 清理。\n\n'
      + '入口选择：已有 Arc<TaskScopedAgentSessionApi> 时使用 stream；JNI 等只有 &Session 的调用方使用 stream_via_controller，后者会内部构造 task-scoped session，并从 inputs 把 deviceId 写入会话 env / state。固有 stream 不做这一步，调用方应传入已准备好的 session。BaseAgent::stream 当前返回空流，不可替代这两个入口。\n\n'
      + 'stream_modes 细节：Some(非空 modes) 会确保 session 存在对应 writer；stream_via_controller 中，Some(非空 modes) 用于远端 DA 输出，None 或空 modes 用于 SA 前端 SSE 并开启 agent-event emitter，两种语义不应合并。',
    detailLinks: {
      DuplexReActAgent: 'type-duplex-react-agent',
      TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api',
      StreamMode: 'type-stream-mode',
      ParallelControllerStream: 'type-parallel-controller-stream',
      InputEvent: 'type-input-event',
      DuplexController: 'type-duplex-controller',
      ParallelEventQueue: 'type-parallel-event-queue',
      RoutingEventHandler: 'type-routing-event-handler',
      ReActTaskExecutor: 'type-react-task-executor',
      ReactLoop: 'type-react-loop',
      OutputSchema: 'type-output-schema',
      Session: 'type-session',
      'BaseAgent::stream': { id: 'type-base-agent', method: 'stream(inputs, session)' },
      Controller: 'type-duplex-controller',
      ControllerOutputChunk: 'type-controller-output-chunk',
      StreamFrame: { id: 'type-parallel-controller-stream', def: 'StreamFrame' },
    },
    highlight: true,
    top: 2,
    request: [
      { name: 'self', type: '&Arc<DuplexReActAgent>', required: true, desc: '必须在 Arc 共享的 agent 上调用，以便返回流持有 Controller 生命周期', typeLinks: { DuplexReActAgent: 'type-duplex-react-agent' } },
      { name: 'inputs', type: 'serde_json::Value', required: true, desc: '只接受 JSON String 或 Object；ReAct 常见形式是 {"query":"..."}，内部转为 InputEvent', descLinks: { InputEvent: 'type-input-event' } },
      { name: 'session', type: 'Arc<TaskScopedAgentSessionApi>', required: true, desc: '已创建的 task 级会话门面；并行路径使用它按 task_id 路由输出', link: 'type-task-scoped-agent-session-api' },
      { name: 'stream_modes', type: 'Option<Vec<StreamMode>>', required: true, desc: 'Some 显式指定 Output / Trace / Custom；None 保留 session 已有模式', typeLinks: { StreamMode: 'type-stream-mode' } },
    ],
    response: [
      { name: 'Ok(stream)', type: 'ParallelControllerStream', desc: '已打开的异步控制器流；调用 next().await 或 next_frame().await 消费', link: 'type-parallel-controller-stream' },
      { name: 'Err(error)', type: 'BaseError', link: 'type-base-error', desc: '输入类型错误、session receiver 已被取走、订阅 / 事件发布失败等' },
    ],
    methodsTitle: '输出消费方式',
    methods: [
      { name: 'stream.next()', params: '无', returns: 'Result<Option<ControllerOutputChunk>, BaseError>', returnsLinks: { ControllerOutputChunk: 'type-controller-output-chunk' }, desc: '把原始非 controller frame 也包装成 ControllerOutputChunk，适合只需统一 chunk 形状的消费方', descLinks: { ControllerOutputChunk: 'type-controller-output-chunk' } },
      { name: 'stream.next_frame()', params: '无', returns: 'Result<Option<StreamFrame>, BaseError>', returnsLinks: { StreamFrame: { id: 'type-parallel-controller-stream', def: 'StreamFrame' } }, desc: '保留 Raw(OutputSchema) 与 Chunk(ControllerOutputChunk) 的区别；前端 / JNI 边界需按原始 frame 类型过滤时使用', descLinks: { OutputSchema: 'type-output-schema', ControllerOutputChunk: 'type-controller-output-chunk' } },
    ],
    examples: [
      {
        text: '基本用法：显式创建包含 Output writer 的 TaskScopedAgentSessionApi，然后持续读取直到 None。',
        links: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', Output: 'type-stream-mode' },
        code: 'use std::sync::Arc;\n'
          + 'use serde_json::json;\n'
          + 'use openjiuwen_core::duplexagent::DuplexReActAgent;\n'
          + 'use openjiuwen_core::duplexagent::react::ReactRuntimeConfig;\n'
          + 'use openjiuwen_core::session::agent_session::AgentCard as SessionAgentCard;\n'
          + 'use openjiuwen_core::session::{TaskScopedAgentSessionApi, stream::StreamMode};\n'
          + 'use openjiuwen_core::single_agent::{agent_card::AgentCard, react_agent_config::ReActAgentConfig};\n\n'
          + 'let card = AgentCard::new("travel-agent", "Travel Agent", "出行助手");\n'
          + 'let session_card = SessionAgentCard::Base(card.base.clone());\n\n'
          + 'let mut react = ReActAgentConfig::new();\n'
          + 'react.configure_model_client("OpenAI", "${API_KEY}", "https://example.com/v1", "model-name", false);\n'
          + 'let runtime = ReactRuntimeConfig::new(react, "你是一名出行助手。");\n'
          + 'let agent = DuplexReActAgent::new(card, runtime, None).await?;\n\n'
          + 'let session = Arc::new(TaskScopedAgentSessionApi::create_with_stream_modes(\n'
          + '    Some("conversation-001"),\n'
          + '    None,\n'
          + '    session_card,\n'
          + '    vec![StreamMode::Output],\n'
          + '));\n\n'
          + 'let mut stream = agent\n'
          + '    .stream(\n'
          + '        json!({"query": "查询上海明天的天气"}),\n'
          + '        Arc::clone(&session),\n'
          + '        Some(vec![StreamMode::Output]),\n'
          + '    )\n'
          + '    .await?;\n\n'
          + 'while let Some(chunk) = stream.next().await? {\n'
          + '    println!("{chunk:?}");\n'
          + '}\n\n'
          + '// 不再使用会话时显式释放持久化与订阅资源。\n'
          + 'agent.release_session("conversation-001").await;',
      },
      {
        text: '如果边界层必须区分原始 LLM OutputSchema 与 ControllerOutputChunk，使用 next_frame() 而不是 next()。',
        links: { OutputSchema: 'type-output-schema' },
        code: 'use openjiuwen_core::duplexagent::duplex_controller::StreamFrame;\n\n'
          + 'while let Some(frame) = stream.next_frame().await? {\n'
          + '    match frame {\n'
          + '        StreamFrame::Raw(schema) => { /* llm_output / trace / custom */ }\n'
          + '        StreamFrame::Chunk(chunk) => { /* processing / task_completion / task_failed */ }\n'
          + '    }\n'
          + '}',
      },
      {
        exId: 'stream-vs-via-controller',
        text: '**stream vs stream_via_controller 对比**\n'
          + '① receiver：stream 收 self: &Arc<Self>——必须在 Arc 共享的 agent 上调用（宿主 back-ref / AgentRef 需要 Arc 身份）；stream_via_controller 收 &self——JNI 注册表存的是 Arc<tokio::sync::Mutex<DuplexReActAgent>>，MutexGuard 只能解出 &Self、给不出 &Arc<Self>，故需要 &self 版本。\n'
          + '② session：stream 要求调用方传入已备好的 Arc<TaskScopedAgentSessionApi>（writer 就绪）；stream_via_controller 收普通 &Session，内部经 to_agent_session 构造 TaskScopedAgentSessionApi，并 seed_session_scope_from_inputs 把 inputs 的 deviceId 写入新会话 env / state（固有 stream 不做这一步，调用方自担）。\n'
          + '③ stream_modes：stream 直接透传 controller.stream；stream_via_controller 内部按 modes 分派——Some(非空) → ensure_stream_modes（远端 DA 输出，agent-events 关，防 AgentStreamEvent 泄进 A2A artifact）；None / 空 → prepare_streaming_session（SA 前端 SSE，agent-events 开，供 remote_a2a_stream_bridge 绑定 emitter）。两种语义不能合并（合并曾杀死 SA 工具栏渲染）。\n'
          + '④ deferred A2A task id：两者一致——stamp_deferred_a2a_task_id 从原始 inputs Map 读 METADATA_EVENT_DEFERRED_A2A_TASK_ID 打进事件 metadata（镜像 Java stream 的分支）。\n'
          + '⑤ 生命周期：两者返回的 ParallelControllerStream 都持有自己的 Arc<DuplexController>——流 outlive &self 借用，JNI 调用方 drop 锁后仍可逐块 next().await。\n'
          + '⑥ 选择：已持 task-scoped session（demo SA 路径）→ stream；只有 &Session 的 JNI / 轻量调用方 → stream_via_controller；BaseAgent::stream 是空流 stub，两个入口都不可替代。',
        links: { DuplexReActAgent: 'type-duplex-react-agent', TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', Session: 'type-session', ParallelControllerStream: 'type-parallel-controller-stream', DuplexController: 'type-duplex-controller', AgentStreamEvent: 'type-agent-stream-event', remote_a2a_stream_bridge: 'fn-remote-a2a-stream-bridge' },
        code: '// stream：&Arc<Self> + 已备好的 task-scoped session（:280）\npub async fn stream(\n    self: &Arc<Self>,\n    inputs: Value,\n    session: Arc<TaskScopedAgentSessionApi>,\n    stream_modes: Option<Vec<StreamMode>>,\n) -> Result<ParallelControllerStream, BaseError> {\n    let mut input_event = InputEvent::from_user_input(inputs)?;\n    self.stamp_deferred_a2a_task_id(&mut input_event);   // ④ 两者一致\n    self.controller.clone().stream(input_event, session, stream_modes).await\n}\n\n// stream_via_controller：&self + 普通 &Session（:309）\npub async fn stream_via_controller(\n    &self,\n    inputs: Value,\n    session: &Session,\n    stream_modes: Option<Vec<StreamMode>>,\n) -> Result<ParallelControllerStream, BaseError> {\n    let mut input_event = InputEvent::from_user_input(inputs.clone())?;\n    self.stamp_deferred_a2a_task_id(&mut input_event);\n    let agent_session = self.to_agent_session(session);          // ② 内部构造\n    seed_session_scope_from_inputs(agent_session.get_inner(), &inputs);\n    // ③ modes 分派：Some(非空) → ensure_stream_modes（远端 DA，agent-events 关）\n    //              None / 空 → prepare_streaming_session（SA SSE，agent-events 开）\n    self.controller.clone().stream(input_event, agent_session, stream_modes).await\n}',
      },
    ],
  },

  {
    id: 'fn-duplex-react-agent-invoke-controller',
    module: '外部接口',
    name: 'DuplexReActAgent::invoke_controller（批量执行）',
    method: '函数',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_react_agent.rs:259',
    summary: '把一次输入交给 DuplexController，等待流结束并收集为 ControllerOutput。',
    detail: '方法签名：invoke_controller(&self, inputs: Value, session: &Session) -> Result<ControllerOutput, BaseError>。\n\n'
      + '该方法是 BaseAgent::invoke 的核心实现：先把 inputs 转成 InputEvent，再根据普通 Session 的 session_id 和 Agent 的 BaseCard 创建新的 TaskScopedAgentSessionApi，并从 inputs 把 deviceId 写入新会话的 env / state，最后调用 DuplexController::invoke。Controller::invoke 实际会打开并行流、读完全部 chunk，并构造 task_completion ControllerOutput。\n\n'
      + '与 stream 的区别：invoke_controller 在返回前等待整条流结束，适合 RPC / 批量调用；stream 立即返回 ParallelControllerStream，适合 SSE、UI 逐块展示和长时间异步任务。',
    detailLinks: {
      DuplexReActAgent: 'type-duplex-react-agent',
      'BaseAgent::invoke': { id: 'type-base-agent', method: 'invoke(inputs, session)' },
      InputEvent: 'type-input-event',
      TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api',
      DuplexController: 'type-duplex-controller',
      stream: 'fn-duplex-react-agent-stream',
      ParallelControllerStream: 'type-parallel-controller-stream',
      Session: 'type-session',
    },
    request: [
      { name: 'inputs', type: 'serde_json::Value', required: true, desc: 'JSON String 或 Object；其他 JSON 类型会在 InputEvent::from_user_input 报错', descLinks: { InputEvent: 'type-input-event' } },
      { name: 'session', type: '&Session', required: true, desc: '普通 session 引用；当前 Rust 路径只传递 session_id，内部总是新建 task-scoped agent session', typeLinks: { Session: 'type-session' } },
    ],
    response: [
      { name: 'Ok(output)', type: 'ControllerOutput', desc: 'type 为 task_completion，data 为本次流收集的 ControllerOutputChunk 列表；每个 chunk 内含 ControllerOutputPayload', descLinks: { ControllerOutputPayload: 'type-controller-output-payload' } },
      { name: 'Err(error)', type: 'BaseError', desc: '非法 inputs、Controller 启动、订阅、事件发布或执行错误' },
    ],
    examples: [
      {
        text: '假设 agent 已按 DuplexReActAgent::new 构造完成，批量调用只需传入普通 Session；该调用会等到所有块收集完成。',
        links: { 'DuplexReActAgent::new': 'fn-chain-build-agent', Session: 'type-session' },
        code: 'use openjiuwen_core::session::session::Session;\n'
          + 'use serde_json::json;\n\n'
          + 'let session = Session::new(Some("conversation-001"));\n'
          + 'let output = agent\n'
          + '    .invoke_controller(\n'
          + '        json!({"query": "总结今天的任务"}),\n'
          + '        &session,\n'
          + '    )\n'
          + '    .await?;\n\n'
          + 'println!("{output:?}");',
      },
    ],
  },

  {
    id: 'type-duplex-ability-manager',
    module: '内部类',
    name: 'DuplexAbilityManager（duplex 能力管理器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_ability_manager.rs:88',
    summary: 'duplex 的统一能力目录和执行入口：在基础注册表上增加 rail、并行工具调用、A2A 与 MCP 异步任务分发。',
    detail: 'DuplexAbilityManager 是 DuplexReActAgent 持有的真实 AbilityManager，也是 ReactLoop 执行模型 ToolCall 时使用的统一入口；Controller、执行器和循环共享同一实例。\n\n'
      + '能力管理：\n'
      + '1. base 保存工具卡、工具实例、workflow、子 Agent 卡和 MCP server 配置；add / add_tool / add_agent / add_workflow / add_mcp_server 是薄转发；\n'
      + '2. list_tool_info 合并 base 与 shared_tool_cards，并按名称去重后向模型暴露 ToolInfo；add_tool_shared 只迟注册 schema，工具实例仍需由资源管理器提供；\n'
      + '3. execute 接收一个或多个 ToolCall。缺省依次执行；启用 parallel_tool_execution_enabled 后用 join_all 并发执行，并保持返回结果与调用顺序一致。\n\n'
      + '单次调用流程：为 ToolCall 构造独立 AgentCallbackContext → 注入远程 Agent 缺省参数 → 触发 BeforeToolCall rail → 重新读取可能被 rail 改写的参数 → 按能力类型分发 → 写回 tool_result / ToolMessage / MCP response_meta → 触发 AfterToolCall；异常路径触发 OnToolException。rail 的 extra 最终合并回父 ReAct 上下文。\n\n'
      + '分发规则：本地 Tool 直接调用工具实例；Workflow 回退基础的同名 Tool 解析路径；子 Agent 优先走远程 A2A 流式执行、不可用时回退基础分发；MCP server 名本身不可执行，未直接命中能力时会按工具名解析具体 MCP Tool，再查询全局资源注册表。DuplexMcpToolAdapter 还负责 AsyncMcpTool 缓存、AsyncTaskKwargs、MCP 结果 sink、进度与提示词配置。工具中断会被保留为特殊结果，让 ReactLoop 进入挂起/恢复语义，而不是把整轮直接判为失败。',
    detailLinks: {
      DuplexReActAgent: 'type-duplex-react-agent',
      ReactLoop: 'type-react-loop',
      ToolCall: 'type-tool-call',
      AgentCallbackContext: 'type-agent-callback-context',
      BeforeToolCall: 'type-agent-callback-event',
      AfterToolCall: 'type-agent-callback-event',
      OnToolException: 'type-agent-callback-event',
      DuplexMcpToolAdapter: 'type-duplex-mcp-tool-adapter',
      AsyncMcpTool: 'type-async-mcp-tool',
      AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' },
    },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'base', type: 'BaseAbilityManager', typeLinks: { BaseAbilityManager: 'type-base-ability-manager' }, desc: '基础能力元数据与本地工具实例注册表' },
      { name: 'parallel_tool_execution_enabled', type: 'AtomicBool', desc: '同一模型响应中的多个 ToolCall 是否并行执行；缺省 false' },
      { name: 'mcp_tool_adapter', type: 'DuplexMcpToolAdapter', typeLinks: { DuplexMcpToolAdapter: 'type-duplex-mcp-tool-adapter' }, desc: 'MCP 工具解析、异步 task kwargs、缓存、结果 sink 与提示词配置' },
      { name: 'shared_tool_cards', type: 'Mutex<HashMap<String, ToolCard>>', typeLinks: { ToolCard: 'type-tool-card' }, desc: 'Agent 已被 Arc 共享后仍可迟注册的工具 schema；不保存可执行实例' },
    ],
    methods: [
      { name: 'new()', params: '无', returns: 'Self', desc: '创建空基础注册表、关闭并行工具执行，并初始化 MCP 适配器' },
      { name: 'base() / base_mut()', params: '无', returns: '&BaseAbilityManager / &mut BaseAbilityManager', returnsLinks: { BaseAbilityManager: 'type-base-ability-manager' }, desc: '访问内嵌基础注册表' },
      { name: 'add(card) / add_tool(tool)', params: 'ToolCard / Arc<dyn Tool>', paramsLinks: { ToolCard: 'type-tool-card', Tool: 'type-tool-trait' }, returns: 'AddAbilityResult', desc: '注册工具 schema，或同时注册 schema 与可执行工具实例' },
      { name: 'add_agent(card) / add_workflow(workflow) / add_mcp_server(config)', params: 'AgentCard / Value / McpServerConfig', paramsLinks: { AgentCard: 'type-agent-card', McpServerConfig: 'type-mcp-server-config' }, returns: 'AddAbilityResult', desc: '向基础注册表加入其他能力描述' },
      { name: 'add_tool_shared(card)', params: 'ToolCard', paramsLinks: { ToolCard: 'type-tool-card' }, returns: '()', desc: '使用 &self 迟注册工具卡；只让 LLM 看见 schema，不提供工具实例' },
      { name: 'get_ability(name) / list_all()', params: '&str / 无', returns: 'Option<Ability> / Vec<Ability>', desc: '按名称查询能力或列出全部注册项' },
      { name: 'list_tool_info()', params: '无', returns: 'Vec<ToolInfo>', returnsLinks: { ToolInfo: 'type-tool-info' }, desc: '合并基础工具与迟注册工具卡，按名称去重后提供给模型' },
      { name: 'set_parallel_tool_execution_enabled(enabled) / is_parallel_tool_execution_enabled()', params: 'bool / 无', returns: '() / bool', desc: '切换或读取多 ToolCall 并行执行开关' },
      { name: 'execute(ctx, tool_calls, session, tag)', params: '&AgentCallbackContext, &[ToolCall], Option<&Session>, Option<&str>', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context', ToolCall: 'type-tool-call', Session: 'type-session' }, returns: 'Vec<ToolExecutionEntry>', desc: '带 rail 的多工具执行入口；并行模式使用 join_all，但结果顺序不变' },
      { name: 'execute_single_tool_call(tool_call, session, tag)', params: '&ToolCall, Option<&Session>, Option<&str>', paramsLinks: { ToolCall: 'type-tool-call', Session: 'type-session' }, returns: 'Result<ToolExecutionEntry, AbilityExecutionError>', desc: '无父 callback context 的单工具入口；仍会构造 MCP kwargs 并按名称分发' },
      { name: 'set/get_mcp_async_task_result_sink(...)', params: 'Option<Arc<dyn McpAsyncTaskResultSink>>', paramsLinks: { McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink' }, returns: '() / Option<Arc<dyn McpAsyncTaskResultSink>>', returnsLinks: { McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink' }, desc: '设置或读取 MCP 异步任务结果接收方' },
      { name: 'set/get_mcp_async_task_prompt_config(...)', params: 'McpAsyncTaskPromptConfig', paramsLinks: { McpAsyncTaskPromptConfig: 'type-mcp-async-task-prompt-config' }, returns: '() / McpAsyncTaskPromptConfig', returnsLinks: { McpAsyncTaskPromptConfig: 'type-mcp-async-task-prompt-config' }, desc: '设置或读取 MCP 异步任务提示词配置' },
      { name: 'resolve_task_client_capabilities(tool_name, agent_tag)', params: '&str, Option<&str>', returns: 'Option<Arc<dyn McpTaskClientCapabilities>>', desc: '按 MCP 工具名解析恢复任务所需的 task client 能力' },
    ],
    methodsNote: 'add_tool_shared 只有 ToolCard，没有 Tool 实例；若资源注册表中也不存在同名实例，模型虽然能生成该 ToolCall，执行时仍会得到 not found。',
    methodsNoteLinks: { ToolCard: 'type-tool-card', ToolCall: 'type-tool-call' },
  },

  {
    id: 'type-match-context',
    module: '内部数据结构',
    name: 'MatchContext（匹配上下文）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/matcher/match_context.rs:23',
    summary: 'TaskMatcher 的匹配上下文：session + 模型上下文 + 历史查询/消息 + extra + UA 开关。',
    detail: 'TaskMatcher.match_query 的 context 参数：\n'
      + '1. session / model_context：会话与模型上下文；\n'
      + '2. history_queries / history_messages：历史查询与消息；\n'
      + '3. extra：附加数据；session_ua_atomicity_enabled：UA 原子性开关。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'session', type: 'Option<Arc<AgentSessionApi>>', desc: '会话', typeLinks: { AgentSessionApi: 'type-agent-session-api' } },
      { name: 'model_context', type: 'Option<ModelContext>', desc: '模型上下文', typeLinks: { ModelContext: 'type-model-context' } },
      { name: 'history_queries / history_messages', type: 'Vec<String> / Vec<BaseMessage>', desc: '历史查询与消息' },
      { name: 'extra', type: 'HashMap<String, Value>', desc: '附加数据' },
      { name: 'session_ua_atomicity_enabled', type: 'bool', desc: 'UA 原子性开关' },
    ],
  },

  {
    id: 'type-match-result',
    module: '内部数据结构',
    name: 'MatchResult（匹配结果）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/matcher/match_result.rs:13',
    summary: 'TaskMatcher 的匹配结果：matched + matcher_id + 优先级 + task_type + params + 预设答案。',
    detail: 'TaskMatcher.match_query 的返回：\n'
      + '1. matched：是否命中；matcher_id / priority：来源 matcher；\n'
      + '2. task_type：任务类型（可空）；params：参数（None = 无参数，空 map 仍为 Some）；\n'
      + '3. preset_answer：预设答案；complete_time_ms：完成耗时。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'matched', type: 'bool', desc: '是否命中' },
      { name: 'matcher_id / priority', type: 'String / i32', desc: '来源 matcher 标识与优先级' },
      { name: 'task_type', type: 'Option<String>', desc: '任务类型' },
      { name: 'params', type: 'Option<HashMap<String, Value>>', desc: '参数（None = 无）' },
      { name: 'preset_answer', type: 'Option<Value>', desc: '预设答案' },
      { name: 'complete_time_ms', type: 'i64', desc: '完成耗时' },
    ],
  },

  {
    id: 'type-event-handler-input',
    module: '内部数据结构',
    name: 'EventHandlerInput（事件处理器输入）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/modules/event_handler.rs:13',
    summary: 'EventHandler 五入口的统一入参：ControllerEvent + session_id。',
    detail: 'EventHandler 五个处理入口的统一入参：\n'
      + '1. event：控制器事件（ControllerEvent）；\n'
      + '2. session_id：会话 id。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'event', type: 'ControllerEvent', typeLinks: { ControllerEvent: 'type-controller-event' }, desc: '控制器事件' },
      { name: 'session_id', type: 'String', desc: '会话 id' },
    ],
  },

  {
    id: 'type-agent-ref',
    module: '内部类',
    name: 'AgentRef（agent 引用 trait）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:201',
    summary: 'agent 引用 trait：rail 上下文里统一访问 agent 的协议（受控下转）。',
    detail: 'agent 引用 trait（AgentCallbackContext.agent 的元素）：\n'
      + '提供 rail 上下文里统一访问 agent 的协议，含受控下转（as_agent_session_api / as_duplex_host_agent 等模式，无 Any 下转）。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'type-base-ability-manager',
    module: '外部接口',
    name: 'BaseAbilityManager（基础能力管理器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/ability.rs:144',
    summary: '基础能力注册表及 AbilityManager 默认实现：保存四类能力，向模型暴露工具 schema，并串行执行本地工具。',
    detail: 'BaseAbilityManager 同时承担“能力元数据目录”和 AbilityManager 的基础执行实现，也是 DuplexAbilityManager.base 的内嵌基础。\n\n'
      + '注册表分为五部分：tools 保存 ToolCard；tool_instances 保存当前 Agent 私有的可执行 Tool；workflows 保存 opaque workflow 描述；agents 保存子 AgentCard；mcp_servers 保存 opaque MCP server 配置。Ability 枚举统一表示 Tool / Workflow / Agent / Mcp 四类注册项，键名优先取 name，空时回退 id。\n\n'
      + 'add(card) 只注册 ToolCard，供 list_tool_info 向模型展示；add_tool(tool) 同时注册卡片和实例。execute 收到 ToolCall 后按名称先查 tool_instances，再查 Runner::global() 的全局工具注册表，逐个调用 Tool.invoke；参数 JSON 解析失败时回退空对象，并把 tool_call id 写入 _ojw_host_tool_call_id。成功和失败都会生成对应 ToolMessage。\n\n'
      + '边界说明：当前基础 Rust 实现虽然可以保存 Workflow、Agent 和 MCP 配置，但 execute / execute_single_tool_call 的实际执行主干仍是“按名称解析 Tool 实例”。DuplexAbilityManager 在此之上补充 rail、远程 Agent 与 MCP 分发，但其 Workflow 分支当前也只是回退到基础的同名 Tool 解析路径；因此“已注册能力元数据”不必然表示对应能力已经具有独立执行通路。',
    detailLinks: {
      DuplexAbilityManager: 'type-duplex-ability-manager',
      ToolCard: 'type-tool-card',
      Tool: 'type-tool-trait',
      AgentCard: 'type-agent-card',
      ToolCall: 'type-tool-call',
    },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'tools', type: 'HashMap<String, ToolCard>', desc: '供模型查看的工具卡；不保证对应实例存在', typeLinks: { ToolCard: 'type-tool-card' } },
      { name: 'tool_instances', type: 'HashMap<String, Arc<dyn Tool>>', desc: '当前 Agent 私有的可执行工具实例', typeLinks: { Tool: 'type-tool-trait' } },
      { name: 'workflows', type: 'HashMap<String, serde_json::Value>', desc: 'workflow 描述；Rust 当前以 opaque JSON 保存' },
      { name: 'agents', type: 'HashMap<String, AgentCard>', desc: '子 Agent 的身份卡和工具 schema', typeLinks: { AgentCard: 'type-agent-card' } },
      { name: 'mcp_servers', type: 'HashMap<String, serde_json::Value>', desc: 'MCP server 配置；Rust 当前以 opaque JSON 保存' },
    ],
    methods: [
      { name: 'new()', params: '无', returns: 'Self', desc: '创建五个空注册表' },
      { name: 'add(card)', params: 'ToolCard', paramsLinks: { ToolCard: 'type-tool-card' }, returns: 'AddAbilityResult', desc: '只注册工具卡；同名卡已存在时不覆盖并返回 added=false' },
      { name: 'add_tool(tool)', params: 'Arc<dyn Tool>', paramsLinks: { Tool: 'type-tool-trait' }, returns: 'AddAbilityResult', desc: '同时写入 ToolCard 和可执行工具实例；同名项会被替换' },
      { name: 'add_ability(ability)', params: 'Ability', returns: 'AddAbilityResult', desc: '按 Tool / Workflow / Agent / Mcp 变体写入对应注册表' },
      { name: 'add_workflow(workflow) / add_agent(card) / add_mcp_server(config)', params: 'Value / AgentCard / Value', paramsLinks: { AgentCard: 'type-agent-card' }, returns: 'AddAbilityResult', desc: '注册 workflow、子 Agent 或 MCP server 元数据' },
      { name: 'remove(name) / remove_ability(name)', params: '&str', returns: 'bool', desc: 'remove 仅删除工具；remove_ability 跨四类能力删除第一个命中项' },
      { name: 'get_ability(name)', params: '&str', returns: 'Option<Ability>', desc: '依次从工具、workflow、Agent、MCP 注册表查询并返回克隆值' },
      { name: 'list() / list_all()', params: '无', returns: 'Vec<&String> / Vec<Ability>', desc: '列出工具名称，或列出四类能力的完整快照' },
      { name: 'list_tool_info()', params: '无', returns: 'Vec<ToolInfo>', returnsLinks: { ToolInfo: 'type-tool-info' }, desc: 'AbilityManager 实现：当前只把 tools 中的 ToolCard 投影为模型可见 ToolInfo' },
      { name: 'execute(ctx, tool_calls, session, tag)', params: '&AgentCallbackContext, &[ToolCall], Option<&Session>, Option<&str>', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context', ToolCall: 'type-tool-call', Session: 'type-session' }, returns: 'Vec<ToolExecutionEntry>', desc: '串行执行工具调用；当前基础实现不使用 ctx、session 和 tag' },
      { name: 'execute_single_tool_call(tool_call, session, tag)', params: '&ToolCall, Option<&Session>, Option<&str>', paramsLinks: { ToolCall: 'type-tool-call', Session: 'type-session' }, returns: 'Result<ToolExecutionEntry, AbilityExecutionError>', desc: '单工具执行：先查私有实例，再查全局 Runner；找不到或调用失败时返回 AbilityExecutionError' },
      { name: 'set_tool_description(...) / set_context_engine(...)', params: '工具名与描述 / Option<ContextEngine>', paramsLinks: { ContextEngine: 'type-context-engine' }, returns: '()', desc: '当前 Rust 基础实现保留的兼容入口，函数体不修改状态' },
    ],
    methodsNote: '只调用 add(card) 时，模型能看到工具 schema，但执行阶段仍需要 tool_instances 或 Runner::global() 中存在同名 Tool。',
    methodsNoteLinks: { Tool: 'type-tool-trait' },
  },

  {
    id: 'type-tool-call-inputs-with-meta',
    module: '外部数据结构',
    name: 'ToolCallInputsWithMeta（带 _meta 的工具调用输入）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/tool_call_inputs_with_meta.rs:31',
    summary: '带 MCP _meta 的工具调用输入：flatten ToolCallInputs + tool_request_meta / tool_response_meta。',
    detail: '带 MCP _meta 的工具调用输入（EventInputs 实现）：\n'
      + '1. base：flatten 的 ToolCallInputs；\n'
      + '2. tool_request_meta：出站 MCP _meta；tool_response_meta：服务端响应的入站 _meta。\n\n'
      + 'DemoMcpSessionMetaRail 等需要读写 _meta 的 rail 使用本类型。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'base', type: 'ToolCallInputs', desc: '工具调用输入（flatten）', typeLinks: { ToolCallInputs: 'type-tool-call-inputs' } },
      { name: 'tool_request_meta', type: 'Option<Map<String, Value>>', desc: '出站 MCP _meta' },
      { name: 'tool_response_meta', type: 'Option<Map<String, Value>>', desc: '入站响应 _meta' },
    ],
  },

  {
    id: 'type-agent-callback-event',
    module: '内部数据结构',
    name: 'AgentCallbackEvent（rail 回调事件）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:58',
    summary: 'rail 回调事件枚举：invoke / model / tool 三族共 10 个事件点（其中 8 个有 AgentRail hook）。',
    detail: 'rail 回调事件枚举（AgentCallbackContext.event 的取值，fire 逐事件触发注册 rails）：\n'
      + '三族 10 个事件点：invoke 族（BeforeInvoke / AfterInvoke）、model 族（BeforeModelCall / AfterModelCall / OnModelException）、tool 族（BeforeToolCall / AfterToolCall / OnToolException）、附加 2 个无 AgentRail hook 的任务迭代事件（BeforeTaskIteration / AfterTaskIteration——只用于内部循环节奏，rail 收不到）。\n\n'
      + '每个事件的 payload（inputs）不同：invoke → InvokeInputs；model → ModelCallInputs；tool → ToolCallInputs（跨 rail/JNI 边界统一序列化为 serde_json::Value）。',
    detailLinks: { AgentCallbackContext: 'type-agent-callback-context', AgentRail: 'type-agent-rail', InvokeInputs: 'type-invoke-inputs', ModelCallInputs: 'type-model-call-inputs', ToolCallInputs: 'type-tool-call-inputs' },
    fresh: true,
    noIo: true,
    request: [],
    response: [],
    fieldsTitle: '事件点（10 个变体）',
    fields: [
      { name: 'BeforeInvoke / AfterInvoke', type: 'invoke 族', desc: 'invoke 前后（payload：InvokeInputs）' },
      { name: 'BeforeModelCall / AfterModelCall', type: 'model 族', desc: '模型调用前后（payload：ModelCallInputs；Before 阶段 response 无）' },
      { name: 'OnModelException', type: 'model 族', desc: '模型异常（rail 可 request_retry）' },
      { name: 'BeforeToolCall / AfterToolCall', type: 'tool 族', desc: '工具调用前后（payload：ToolCallInputs）' },
      { name: 'OnToolException', type: 'tool 族', desc: '工具异常（rail 可 request_retry）' },
      { name: 'BeforeTaskIteration / AfterTaskIteration', type: '附加（无 AgentRail hook）', desc: '任务迭代节奏事件——rail 收不到，仅内部循环使用' },
    ],
  },

  {
    id: 'type-retry-request',
    module: '内部数据结构',
    name: 'RetryRequest（重试请求）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:128',
    summary: 'rail 重试指令：下次尝试前睡眠秒数（负值钳为 0）。',
    detail: 'rail 重试指令（on_*_exception rail 产出，AgentCallbackContext.retry_request 承载）：\n'
      + 'delay_seconds：下次尝试前睡眠秒数（new 把负值钳为 0）。\n\n'
      + '写入方 request_retry，消费方 consume_retry_request。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'delay_seconds', type: 'f64', desc: '下次尝试前睡眠秒数（≥0）' },
    ],
    methods: [
      { name: 'new(delay_seconds)', params: 'f64', returns: 'Self', desc: '构造（负值钳 0）' },
    ],
  },

  {
    id: 'type-force-finish-request',
    module: '内部数据结构',
    name: 'ForceFinishRequest（force-finish 请求）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:148',
    summary: 'rail 强制结束指令：终结结果 payload（JSON map）。',
    detail: 'rail 强制结束指令（AgentCallbackContext.force_finish_request 承载）：\n'
      + 'result：终结结果 payload（JSON map）。\n\n'
      + '写入方 request_force_finish，消费方 consume_force_finish（ReAct 循环据此终结）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'result', type: 'serde_json::Value', desc: '终结结果 payload' },
    ],
    methods: [
      { name: 'new(result)', params: 'serde_json::Value', returns: 'Self', desc: '构造' },
    ],
  },

  {
    id: 'type-steering-queue',
    module: '内部类',
    name: 'SteeringQueue（转向队列）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:162',
    summary: 'rail 上下文运行时转向的队列契约 trait。',
    detail: 'rail 上下文运行时转向的队列契约 trait（AgentCallbackContext.steering 的元素）：\n'
      + 'bind_steering_queue 绑定 / 解绑，绑定后 rail 可向队列投递转向指令。',
    fresh: true,
    request: [],
    response: [],
  },

];
