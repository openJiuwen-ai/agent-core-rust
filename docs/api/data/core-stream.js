// core 体系数据 · 流式分片：并行控制器流 / 消息与事件 / model client / 任务执行器
// 条目字段说明见 index.html 顶部数据模型注释。
const DOC_CORE_STREAM = [
  {
    id: 'type-parallel-controller-stream',
    module: '内部数据结构',
    name: 'ParallelControllerStream（并行控制器流）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/duplex_controller.rs:1245',
    summary: 'DuplexController.stream 的返回流类型（并行/非并行统一出口）。',
    detail: 'DuplexController.stream 的返回流类型（并行 / 非并行分支的统一出口）：\n'
      + '并行路径产出多会话并行合并的事件流；非并行路径单流直出。调用方按 OutputSchema 消费。\n\n'
      + '并行/非并行的语义差异（parallel 标志）：并行路径抑制 ALL_TASKS_PROCESSED 块，以 task_completion / task_interaction / task_failed（task_id 匹配 stream_task_id）为终结信号；非并行路径以 ALL_TASKS_PROCESSED 为终结信号且不 pin 流引用。\n\n'
      + '消费方式：next()（hasNext+next 合并的异步拉取，非控制器帧包成合成 wrapper chunk）或 next_frame()（保帧拉取，raw llm_output 增量原样透传——demo 边界 SSE 区分依赖帧身份）。',
    detailLinks: { OutputSchema: 'type-output-schema', DuplexController: 'type-duplex-controller', next: { id: 'type-parallel-controller-stream', method: 'next()' }, next_frame: { id: 'type-parallel-controller-stream', method: 'next_frame()' } },
    fresh: true,
    fields: [
      { name: 'rx', type: 'ReceiverStream<OutputSchema>', typeLinks: { OutputSchema: 'type-output-schema' }, desc: '会话流接收器（从 writer manager 取出，单消费者）' },
      { name: 'controller', type: 'Arc<DuplexController>', typeLinks: { DuplexController: 'type-duplex-controller' }, desc: '所属控制器' },
      { name: 'agent_id', type: 'String', desc: '所属 agent' },
      { name: 'session_id', type: 'String', desc: '会话 id' },
      { name: 'stream_task_id', type: 'String', desc: '并行模式的流任务 id（终结信号按此匹配；非并行路径为空串）' },
      { name: 'parallel', type: 'bool', desc: '是否并行模式（决定 ALL_TASKS_PROCESSED 抑制与终结信号语义）' },
      { name: 'next_item', type: 'Option<ControllerOutputChunk>', typeLinks: { ControllerOutputChunk: 'type-controller-output-chunk' }, desc: '缓冲的下一项（None = 尚未拉取）' },
      { name: 'done', type: 'bool', desc: '流是否已结束' },
      { name: 'finish_after_next', type: 'bool', desc: '缓冲项是否为终结块——先产出一次再结束' },
    ],
    methods: [
      { name: 'new(rx, controller, agent_id, session_id, stream_task_id)', params: 'mpsc::Receiver<OutputSchema>, Arc<DuplexController>, String, String, String', paramsLinks: { OutputSchema: 'type-output-schema', DuplexController: 'type-duplex-controller' }, returns: 'Self', desc: '（crate 内）并行模式构造' },
      { name: 'new_non_parallel(rx, controller, agent_id, session_id)', params: 'mpsc::Receiver<OutputSchema>, Arc<DuplexController>, String, String', paramsLinks: { OutputSchema: 'type-output-schema', DuplexController: 'type-duplex-controller' }, returns: 'Self', desc: '（crate 内）非并行模式构造：stream_task_id 为空串，终结信号 ALL_TASKS_PROCESSED，不 pin 流引用' },
      { name: 'with_mode(...)', params: 'rx, controller, agent_id, session_id, stream_task_id, parallel', returns: 'Self', desc: '【私有】统一构造入口：包装 ReceiverStream、初始化 next_item=None / done=false / finish_after_next=false' },
      { name: 'next()', params: '无', returns: 'Result<Option<ControllerOutputChunk>, BaseError>', returnsLinks: { ControllerOutputChunk: 'type-controller-output-chunk' }, desc: '（pub async）合并 hasNext+next 的异步拉取：返回下一块，流结束返回 Ok(None)；suppress 块跳过；终结块产出一次后结束；非控制器帧包成合成 wrapper chunk——需要帧身份契约用 next_frame' },
      { name: 'next_frame()', params: '无', returns: 'Result<Option<StreamFrame>, BaseError>', returnsLinks: { StreamFrame: { id: 'type-parallel-controller-stream', def: 'StreamFrame' } }, desc: '（pub async）保帧拉取：仅 ControllerOutputChunk 重建，其他项原样透传（StreamFrame::Raw）——raw llm_output 增量不变成合成块，demo 边界按帧身份过滤依赖此语义', descLinks: { StreamFrame: { id: 'type-parallel-controller-stream', def: 'StreamFrame' }, ControllerOutputChunk: 'type-controller-output-chunk' } },
      { name: 'finish_stream()', params: '无', returns: '()', desc: '【私有】终结流：done 置位（幂等，重复调用 no-op）→ spawn run_finish_cleanup 后台清理' },
      { name: 'run_finish_cleanup(controller, agent_id, session_id, stream_task_id, parallel)', params: '&Arc<DuplexController>, &str, &str, &str, bool', paramsLinks: { DuplexController: 'type-duplex-controller' }, returns: '()', desc: '【私有】共享清理体（finish_stream 与 Drop 共用）：并行路径从调度器解析 task-scoped session → release_stream_ref（解绑+注销+cleanup_session/cleanup_task），会话已消失时降级为引用释放+退订防计数泄漏；非并行路径无引用可释放，直接 cleanup_session（移除任务+保存 task-manager 状态+退订+丢调度器会话）' },
      { name: 'drop()', params: '无', returns: '无', desc: 'Drop 实现：流未结束（done=false）时 done 置位并 spawn run_finish_cleanup（Drop 不能 await，故清理体 spawn）；已结束则 no-op——消费方提前丢弃流也能触发与 finish_stream 相同的清理' },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'StreamFrame',
        path: 'crates/openjiuwen-core/src/duplexagent/duplex_controller.rs:1217',
        desc: '流帧的两种形态（next_frame 的返回项）：Chunk = 真实 controller_output 帧解析出的类型化块；Raw = 其他帧（llm_output / agent_stream_event 等）原样保留。into_chunk() 展平：Chunk 原样返回；Raw 包成合成 wrapper chunk（index=0、type_ 取原帧 type_、data=[DataFrame::json(payload)]、metadata=None）——next() 历史上就是这样包装非控制器帧的。需要区分帧身份的调用方（demo 边界 SSE 过滤）用 next_frame 直接 match 枚举。',
        descLinks: { ControllerOutputChunk: 'type-controller-output-chunk', OutputSchema: 'type-output-schema', next_frame: { id: 'type-parallel-controller-stream', method: 'next_frame()' }, next: { id: 'type-parallel-controller-stream', method: 'next()' } },
        code: 'pub enum StreamFrame {\n    /// 真实 controller_output 帧，解析成类型化 chunk\n    Chunk(ControllerOutputChunk),\n    /// 其他帧（llm_output、agent_stream_event…）原样保留\n    Raw(OutputSchema),\n}',
        codeLinks: { ControllerOutputChunk: 'type-controller-output-chunk', OutputSchema: 'type-output-schema' },
      },
    ],
  },
{
    id: 'type-agent-session',
    module: '内部类',
    name: 'AgentSession（agent 会话）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/agent_session.rs:123',
    summary: '高级会话体系的内部资源容器：统一持有配置、状态、流、回调、追踪、checkpointer 和 Agent 身份。',
    detail: 'AgentSession 是 AgentSessionApi.inner 持有的内部运行资源容器，不是用户侧生命周期门面，也不负责执行模型、工具或 ReAct 循环。Rust 通过 Arc<AgentSession>，再经 AgentSessionApi / TaskScopedAgentSessionApi 让 DuplexController、ReactLoop、流事件发射器和 ContextEngine 相关保存路径间接共享同一套会话基础设施。\n\n'
      + '层级关系：TaskScopedAgentSessionApi 负责 task 级 writer 路由、attrs 和 hooks；其内嵌 AgentSessionApi 负责 pre_run / post_run / interact 及幂等运行状态；AgentSession 位于最底层，真正拥有 Config、SessionState、StreamWriterManager、CallbackManager、Tracer、SharedCheckpointer、根 TraceAgentSpan 和会话层 AgentCard。\n\n'
      + '构造过程：new 根据 stream_modes 创建 StreamWriterManager；创建空 SessionState 和 CallbackManager；用二者初始化 Tracer；建立无父节点的根 Agent span；采用显式 checkpointer 或进程默认 checkpointer。None 流模式会预注册 Output / Trace / Custom，Some(modes) 只按给定集合建立默认 writer。\n\n'
      + '身份与状态：agent_id 优先读取 Config.agent_config 元数据，缺失时回退到 AgentCard.id；name / description 来自 AgentCard。current_operator_id 用于 tracing 和执行归因。Config 与 SessionState 采用 Arc 加内部锁，可由多个运行组件共享修改。\n\n'
      + '流与观测：AgentSession 自身公开 StreamWriterManager，而标准、trace、custom 的便捷写入位于 AgentSessionApi。Tracer 在构造时绑定 StreamWriterManager 和 CallbackManager，根 TraceAgentSpan 是后续 workflow / component span 的父节点。缺少某种模式 writer 时，对应门面写入通常是无输出的 Ok；Custom 还会回退到 Output writer。\n\n'
      + '持久化边界：AgentSession 实现 CheckpointSession 和 BaseSession，使 checkpointer、workflow、tracer 等内部模块能取得 session id、state、config、writer 和根 span；但模型消息由 ModelContext / ContextEngine 管理，所以 pre_run、post_run 和 snapshot_builder 都属于外层 AgentSessionApi。ContextEngine.save_contexts_for_agent_session 会从门面取出本对象，再读取 session id 与 checkpointer。\n\n'
      + '派生 workflow：create_workflow_session 会复制当前全局状态作为 WorkflowSession 的初始状态，并让新 workflow 以当前 Arc<AgentSession> 为 parent，从父会话继承 session id、Config 和 checkpointer。它不同于 AgentSessionApi.create_workflow_session 返回的轻量 WorkflowSessionApi holder。\n\n'
      + '它也不同于基础 Session：Session 是 Runner / BaseAgent 普通调用链使用的独立具体结构体；AgentSession 是 duplex/高级会话链中由 AgentSessionApi 包装的内部对象，两者是兄弟模型，不是继承关系。',
    detailLinks: {
      AgentSessionApi: 'type-agent-session-api',
      TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api',
      DuplexController: 'type-duplex-controller',
      ReactLoop: 'type-react-loop',
      '流事件发射器': 'type-stream-emitter',
      Config: 'type-config',
      SessionState: 'type-session-state',
      StreamWriterManager: 'type-stream-writer-manager',
      CallbackManager: 'type-callback-manager',
      Tracer: 'type-tracer',
      SharedCheckpointer: 'type-shared-checkpointer',
      TraceAgentSpan: 'type-trace-agent-span',
      AgentCard: { id: 'type-agent-session-api', def: 'AgentCard（会话层枚举）' },
      ModelContext: 'type-model-context',
      ContextEngine: 'type-context-engine',
      'ContextEngine.save_contexts_for_agent_session': { id: 'type-context-engine', method: 'save_contexts_for_agent_session(session)' },
      Session: 'type-session',
      BaseAgent: 'type-base-agent',
      CheckpointSession: { id: 'type-agent-session', def: 'CheckpointSession（持久化最小会话视图 trait）' },
      BaseSession: { id: 'type-agent-session', def: 'BaseSession（内部基础会话 trait）' },
    },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'session_id', type: 'String', desc: '会话 id' },
      { name: 'config', type: 'Arc<Config>', typeLinks: { Config: 'type-config' }, desc: '共享会话配置：envs、Agent 元数据、callback/workflow 配置' },
      { name: 'state', type: 'Arc<SessionState>', typeLinks: { SessionState: 'type-session-state' }, desc: '线程安全的会话全局 KV' },
      { name: 'stream_writer_manager', type: 'Arc<StreamWriterManager>', typeLinks: { StreamWriterManager: 'type-stream-writer-manager' }, desc: '共享 emitter、receiver 及按 StreamMode 注册的 writer', descLinks: { StreamMode: 'type-stream-mode' } },
      { name: 'callback_manager', type: 'Arc<CallbackManager>', typeLinks: { CallbackManager: 'type-callback-manager' }, desc: '会话级回调注册与触发' },
      { name: 'tracer', type: 'Arc<Tracer>', typeLinks: { Tracer: 'type-tracer' }, desc: '已接入 writer manager 与 callback manager 的追踪器' },
      { name: 'checkpointer', type: 'SharedCheckpointer', desc: '会话状态/消息快照的共享持久化后端', typeLinks: { SharedCheckpointer: 'type-shared-checkpointer' } },
      { name: 'agent_span', type: 'TraceAgentSpan', typeLinks: { TraceAgentSpan: 'type-trace-agent-span' }, desc: '无父节点的 Agent 根 span' },
      { name: 'current_operator_id', type: 'Mutex<Option<String>>', desc: '当前 operator id；供 tracing 和归因使用' },
      { name: 'card', type: 'AgentCard', desc: '会话层身份卡兼容枚举', typeLinks: { AgentCard: { id: 'type-agent-session-api', def: 'AgentCard（会话层枚举）' } } },
    ],
    methods: [
      { name: 'new(session_id, config, checkpointer, card, stream_modes)', params: 'String, Arc<Config>, Option<SharedCheckpointer>, AgentCard, Option<Vec<StreamMode>>', paramsLinks: { Config: 'type-config', SharedCheckpointer: 'type-shared-checkpointer', AgentCard: { id: 'type-agent-session-api', def: 'AgentCard（会话层枚举）' }, StreamMode: 'type-stream-mode' }, returns: 'Self', desc: '完整构造并接好流、回调、tracer、根 span 和默认 checkpointer' },
      { name: 'with_id(session_id)', params: '&str', returns: 'Self', desc: '兼容构造：空 Config、无 card、默认 checkpointer 和全部默认流模式', descLinks: { Config: 'type-config' } },
      { name: 'session_id() / config() / state()', params: '无', returns: '&str / &Config / &SessionState', returnsLinks: { Config: 'type-config', SessionState: 'type-session-state' }, desc: '读取核心身份、配置和状态' },
      { name: 'stream_writer_manager()', params: '无', returns: '&StreamWriterManager', returnsLinks: { StreamWriterManager: 'type-stream-writer-manager' }, desc: '取得底层流管理器；直接使用 AgentSession 时由调用方选择 writer' },
      { name: 'checkpointer_typed() / checkpointer_handle()', params: '无', returns: 'SharedCheckpointer', returnsLinks: { SharedCheckpointer: 'type-shared-checkpointer' }, desc: '克隆共享 checkpointer 句柄；两个方法当前返回同一类型' },
      { name: 'card() / agent_id() / agent_name() / agent_description()', params: '无', returns: '&AgentCard / Option<String>', returnsLinks: { AgentCard: { id: 'type-agent-session-api', def: 'AgentCard（会话层枚举）' } }, desc: '读取会话卡片与解析后的 Agent 身份；id 优先配置元数据' },
      { name: 'callback_manager() / tracer() / span()', params: '无', returns: '&CallbackManager / &Tracer / &TraceAgentSpan', returnsLinks: { CallbackManager: 'type-callback-manager', Tracer: 'type-tracer', TraceAgentSpan: 'type-trace-agent-span' }, desc: '访问会话回调、追踪器和 Agent 根 span' },
      { name: 'current_operator_id() / set_current_operator_id(id)', params: '无 / Option<&str>', returns: 'Option<String> / ()', desc: '读取、设置或清除当前 operator id' },
      { name: 'create_workflow_session()', params: 'self: Arc<Self>', returns: 'WorkflowSession', desc: '以本会话为 parent，复制当前全局状态并创建内部 workflow 会话' },
    ],
    methodsNote: 'CheckpointSession trait 中需要返回借用形式的 agent_id；由于本类型的真实 agent_id 是从配置/card 动态计算出的 Option<String>，trait 视图沿用缺省 session_id，而固有 agent_id() 才返回解析后的真实 Agent id。',
    methodsNoteLinks: {
      CheckpointSession: { id: 'type-agent-session', def: 'CheckpointSession（持久化最小会话视图 trait）' },
      AgentCard: { id: 'type-agent-session-api', def: 'AgentCard（会话层枚举）' },
    },
    defsTitle: '实现的会话 trait',
    defs: [
      {
        name: 'CheckpointSession（持久化最小会话视图 trait）',
        path: 'crates/openjiuwen-core/src/store/checkpoint/mod.rs:109',
        desc: '向 checkpointer 暴露 session_id、state 和 config；workflow_id 与 agent_id 默认回退为 session_id。AgentSession 的实现只提供三个必需访问器，因此沿用这两个默认回退。',
        descLinks: { checkpointer: 'type-checkpointer', AgentSession: 'type-agent-session' },
        code: 'pub trait CheckpointSession: Send + Sync {\n    fn session_id(&self) -> &str;\n    fn state(&self) -> &dyn State;\n    fn config(&self) -> &Config;\n    fn workflow_id(&self) -> &str { self.session_id() }\n    fn agent_id(&self) -> &str { self.session_id() }\n}',
        codeLinks: { Config: 'type-config' },
      },
      {
        name: 'BaseSession（内部基础会话 trait）',
        path: 'crates/openjiuwen-core/src/session/internal.rs:59',
        desc: '继承 CheckpointSession，并补充 tracer、StreamWriterManager、CallbackManager、checkpointer、共享 state 与当前 span 等运行期能力。AgentSession 实现它后，可被 workflow、节点会话和 tracing 基础设施统一当作内部基础会话使用。',
        descLinks: { CheckpointSession: { id: 'type-agent-session', def: 'CheckpointSession（持久化最小会话视图 trait）' }, StreamWriterManager: 'type-stream-writer-manager', CallbackManager: 'type-callback-manager', AgentSession: 'type-agent-session' },
        code: 'pub trait BaseSession: CheckpointSession {\n    fn tracer(&self) -> Option<&Tracer>;\n    fn stream_writer_manager(&self) -> Option<&StreamWriterManager>;\n    fn callback_manager(&self) -> &CallbackManager;\n    fn checkpointer(&self) -> Option<&SharedCheckpointer>;\n    fn shared_state(&self) -> Arc<dyn State>;\n    // 另有 workflow / node / tracing 默认方法\n}',
        codeLinks: { CheckpointSession: { id: 'type-agent-session', def: 'CheckpointSession（持久化最小会话视图 trait）' }, Tracer: 'type-tracer', StreamWriterManager: 'type-stream-writer-manager', CallbackManager: 'type-callback-manager', SharedCheckpointer: 'type-shared-checkpointer' },
      },
    ],
    java: {
      name: 'AgentSession（extends BaseSession）',
      location: 'crates/openjiuwen-jni/java/com/openjiuwen/core/session/internal/AgentSession.java',
      def: 'crates/openjiuwen-jni/java/com/openjiuwen/core/session/internal/AgentSession.java:32',
      note: 'Java 使用抽象类继承承载 BaseSession 能力；Rust AgentSession 分别实现 BaseSession 与 CheckpointSession trait，并由 Arc 共享。',
      noteLinks: { BaseSession: { id: 'type-agent-session', def: 'BaseSession（内部基础会话 trait）' }, CheckpointSession: { id: 'type-agent-session', def: 'CheckpointSession（持久化最小会话视图 trait）' } },
    },
  },

  {
    id: 'type-data-frame',
    module: '外部数据结构',
    name: 'DataFrame（数据帧）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/schema/data_frame.rs:6',
    summary: '输入数据帧枚举：Text / File（bytes 或 uri）/ Json。',
    highlight: true,
    top: 5,
    detail: '输入数据帧（InputEvent.input_data 的元素）：\n'
      + '1. Text：文本帧；\n'
      + '2. File：文件帧（name + mime_type + bytes 或 uri）；\n'
      + '3. Json：JSON 帧。',
    detailLinks: { InputEvent: 'type-input-event' },
    request: [],
    response: [],
    fields: [
      { name: 'Text', type: '{ text: String }', desc: '文本帧' },
      { name: 'File', type: '{ name, mime_type, bytes?, uri? }', desc: '文件帧' },
      { name: 'Json', type: '{ data: Value }', desc: 'JSON 帧' },
    ],
    methods: [
      { name: 'text(text)', params: '&str', returns: 'Self', desc: '文本帧构造' },
      { name: 'json(data)', params: 'serde_json::Value', returns: 'Self', desc: 'JSON 帧构造' },
      { name: 'file(name, mime)', params: '&str, &str', returns: 'Self', desc: '文件帧构造（bytes/uri 均空——占位形态）' },
      { name: 'file_with_bytes(name, mime, bytes)', params: '&str, &str, Vec<u8>', returns: 'Self', desc: '内存字节文件帧（镜像 java FileDataFrame(name, mimeType, bytes, null)）' },
      { name: 'file_with_uri(name, mime, uri)', params: '&str, &str, &str', returns: 'Self', desc: 'URI 文件帧（镜像 java FileDataFrame(name, mimeType, null, uri)）' },
      { name: 'type_name()', params: '无', returns: '&\'static str', desc: '帧类型名："text" / "file" / "json"（镜像 java getType，与 serde tag 值一致）' },
      { name: 'as_text()', params: '无', returns: 'Option<&str>', desc: 'Text 帧取文本；其他帧 None' },
    ],
  },

  {
    id: 'type-invoke-inputs',
    module: '内部数据结构',
    name: 'InvokeInputs（invoke 事件输入）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:97',
    summary: 'invoke 事件输入（EventInputs 实现）：query / query_payload / conversation_id / result。',
    detail: 'invoke 事件输入（BeforeInvoke / AfterInvoke hook 的 inputs）：\n'
      + '1. query：查询文本；query_payload：原始查询 payload（JSON 透明）；\n'
      + '2. conversation_id：会话 id；result：invoke 结果（before 阶段无）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'query', type: 'Option<String>', desc: '查询文本' },
      { name: 'query_payload', type: 'Option<serde_json::Value>', desc: '原始查询 payload' },
      { name: 'conversation_id', type: 'Option<String>', desc: '会话 id' },
      { name: 'result', type: 'Option<serde_json::Value>', desc: 'invoke 结果' },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'EventInputs',
        path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:93',
        desc: '事件输入载荷的 marker trait（Java EventInputs 空接口镜像）：InvokeInputs / ModelCallInputs / ToolCallInputs 三类事件输入都实现它；跨 rail / JNI 边界统一序列化为 serde_json::Value，三个类型化结构体是 serde (de)serializable 辅助。',
        code: 'pub trait EventInputs: Serialize {}',
      },
    ],
  },

  {
    id: 'type-model-call-inputs',
    module: '外部数据结构',
    name: 'ModelCallInputs（model 调用输入）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:110',
    summary: 'model 调用事件输入：messages + tools + model_context + response。',
    detail: 'model 调用事件输入（BeforeModelCall / AfterModelCall hook 的 inputs，jiuwen-va rails 使用）：\n'
      + '1. messages：消息列表（JSON）；tools：工具列表（可选）；\n'
      + '2. model_context：模型上下文（可选）；response：模型响应（before 阶段无）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'messages', type: 'Vec<serde_json::Value>', desc: '消息列表' },
      { name: 'tools', type: 'Option<Vec<serde_json::Value>>', desc: '工具列表' },
      { name: 'model_context', type: 'Option<serde_json::Value>', desc: '模型上下文' },
      { name: 'response', type: 'Option<serde_json::Value>', desc: '模型响应（after 阶段）' },
    ],
  },

  {
    id: 'type-checkpointer',
    module: '内部类',
    name: 'Checkpointer（checkpointer 协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/store/checkpoint/mod.rs:275',
    summary: 'checkpointer trait：会话快照 save / recover / clear + workflow 快照（缺省 no-op）。',
    detail: 'checkpointer 协议 trait（SharedCheckpointer 的 trait object）：\n'
      + '1. save / recover / clear：会话快照存 / 取 / 清（中断 / 执行前后调用）；\n'
      + '2. save_workflow：workflow 快照（缺省 no-op）；\n'
      + '3. 实现：InMemoryCheckpointer / PersistenceCheckpointer（Runner::start 注册的 provider 产出）。',
    fresh: true,
    request: [],
    response: [],
    methods: [
      { name: 'save(session_id, snapshot)', params: '&str, &SessionSnapshot', paramsLinks: { SessionSnapshot: 'type-session-snapshot' }, returns: 'Result<(), BaseError>', desc: '存会话快照' },
      { name: 'recover(session_id)', params: '&str', returns: 'Result<Option<SessionSnapshot>, BaseError>', returnsLinks: { SessionSnapshot: 'type-session-snapshot' }, desc: '取会话快照（无则 None）' },
      { name: 'clear(session_id)', params: '&str', returns: 'Result<(), BaseError>', desc: '清会话快照' },
      { name: 'save_workflow(...)', params: '—', returns: 'Result<(), BaseError>', desc: 'workflow 快照（缺省 no-op；载荷为 WorkflowSnapshot）' },
    ],
  },

  {
    id: 'type-duplex-controller-api',
    module: '内部类',
    name: 'DuplexControllerApi（duplex 控制器窄接口）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/base/duplex_controller_api.rs:34',
    summary: 'duplex 控制器的窄 trait 面（delegation / mcp 能力包依赖）：宿主反向引用 + 配置 + 三个合成进度 InputEvent 发布口（同步 fire-and-forget 入队）。',
    detail: '面向 delegation / mcp 能力包的窄控制器接口（不依赖根装配类型）。\n\n'
      + '1. host_agent()：宿主 agent 反向引用（DuplexReActAgent::init 绑定一次；embeddings / mock 为 None）——发布面靠它解析 ProgressQueryFormatterSource 定制 U* 文案；\n'
      + '2. config()：duplex 配置（值克隆——配置在 sync RwLock 后，晚 set_config 可见）；\n'
      + '3. 三个发布方法：publish_background_delegation_complete / publish_remote_delegation_progress / publish_mcp_async_task_progress——都是把合成 InputEvent 入队（fire-and-forget，handler 稍后在调度线程跑），故 trait 方法同步；query_formatter 为 None 时控制器回退各自 Default 格式化器。\n\n'
      + 'publish_mcp_async_task_progress 的实现与完整展开见 DuplexController 页详解（①-②）。',
    detailLinks: { DuplexReActAgent: 'type-duplex-react-agent', ProgressQueryFormatterSource: { id: 'type-duplex-controller-api', def: 'ProgressQueryFormatterSource' }, DuplexHostAgent: 'type-duplex-host-agent', DuplexControllerConfig: 'type-duplex-controller-config', DuplexController: 'type-duplex-controller', to_input_event_with_formatter: 'type-mcp-async-task-progress-payload', build_synthetic_user_query: 'type-mcp-async-task-progress-payload', SYNTHETIC_USER_QUERY_PREFIX: 'type-mcp-async-task-progress-payload', InFlightDelegationKeys: 'type-in-flight-delegation-keys' },
    request: [],
    response: [],
    methods: [
      { name: 'host_agent()', params: '无', returns: 'Option<Arc<dyn DuplexHostAgent>>', returnsLinks: { DuplexHostAgent: 'type-duplex-host-agent' }, desc: '宿主 agent 反向引用（默认 None，:40）' },
      { name: 'config()', params: '无', returns: 'DuplexControllerConfig', returnsLinks: { DuplexControllerConfig: 'type-duplex-controller-config' }, desc: 'duplex 配置（值克隆，:49）' },
      { name: 'publish_background_delegation_complete(session, payload, query_formatter)', params: '&Arc<TaskScopedAgentSessionApi>, &BackgroundDelegationCompletionPayload, Option<&dyn BackgroundCompletionQueryFormatter>', paramsLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', BackgroundDelegationCompletionPayload: { id: 'type-duplex-controller-api', def: 'BackgroundDelegationCompletionPayload' }, BackgroundCompletionQueryFormatter: { id: 'type-query-formatters', def: 'BackgroundCompletionQueryFormatter' } }, returns: '()', desc: '后台委派完成合成事件入队（:56）' },
      { name: 'publish_remote_delegation_progress(session, payload, query_formatter)', params: '&Arc<TaskScopedAgentSessionApi>, &RemoteDelegationProgressPayload, Option<&dyn RemoteDelegationProgressQueryFormatter>', paramsLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', RemoteDelegationProgressPayload: { id: 'type-duplex-controller-api', def: 'RemoteDelegationProgressPayload' }, RemoteDelegationProgressQueryFormatter: { id: 'type-query-formatters', def: 'RemoteDelegationProgressQueryFormatter' } }, returns: '()', desc: '远程委派增量进度合成事件入队（:67）' },
      { name: 'publish_mcp_async_task_progress(session, payload, query_formatter)', nameLinks: { 'publish_mcp_async_task_progress(session, payload, query_formatter)': { id: 'type-duplex-controller', ex: 'pmp-1' } }, params: '&Arc<TaskScopedAgentSessionApi>, &McpAsyncTaskProgressPayload, Option<&dyn McpAsyncTaskProgressQueryFormatter>', paramsLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api', McpAsyncTaskProgressPayload: 'type-mcp-async-task-progress-payload', McpAsyncTaskProgressQueryFormatter: { id: 'type-query-formatters', def: 'McpAsyncTaskProgressQueryFormatter' } }, returns: '()', desc: 'MCP 异步任务进度合成事件入队（发布器末步调用，:78）——方法名可点跳 DuplexController 页详解', descLinks: { 发布器: 'type-mcp-progress-event-publisher' } },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'BackgroundDelegationCompletionPayload',
        path: 'crates/openjiuwen-core/src/duplexagent/schema/background_delegation_completion_payload.rs:23',
        desc: '后台委派完成载荷（publish_background_delegation_complete 的入参）：完成事件经控制器折叠回宿主 ReAct 循环的合成 InputEvent 载荷。',
      },
      {
        name: 'RemoteDelegationProgressPayload',
        path: 'crates/openjiuwen-core/src/duplexagent/schema/remote_delegation_progress_payload.rs:22',
        desc: '远程委派增量进度载荷（publish_remote_delegation_progress 的入参）；其 STAGE_* 常量族（WORKING / INPUT_REQUIRED / COMPLETED / CANCELLED / FAILED）被 McpAsyncTaskProgressPayload 的阶段判定复用。',
        descLinks: { McpAsyncTaskProgressPayload: 'type-mcp-async-task-progress-payload' },
      },
      {
        name: 'ProgressQueryFormatterSource',
        path: 'crates/openjiuwen-core/src/duplexagent/schema/progress_query_formatter_source.rs:14',
        desc: 'U* 文案格式化器的窄 SPI（不依赖 react::ReactRuntimeConfig）：由 ReactRuntimeConfig 实现，发布面经它解析 remote / mcp 两种进度格式化器（无宿主时 resolver 回退 Default）。',
        code: 'pub trait ProgressQueryFormatterSource {\n    fn remote_delegation_progress_query_formatter(&self) -> &dyn RemoteDelegationProgressQueryFormatter;\n    fn mcp_async_task_progress_query_formatter(&self) -> &dyn McpAsyncTaskProgressQueryFormatter;\n}',
      },
    ],
  },

  {
    id: 'type-duplex-mcp-tool-adapter',
    module: '内部类',
    name: 'DuplexMcpToolAdapter（MCP duplex 适配器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/ability/duplex_mcp_tool_adapter.rs:48',
    summary: 'MCP duplex 适配器：AsyncMcpTool 缓存 + 结果 sink + 提示词配置（MCP 工具分发分支）。',
    highlight: true,
    top: 7,
    detail: 'MCP duplex 适配器（DuplexAbilityManager.mcp_tool_adapter）：\n'
      + '1. duplex_mcp_tool_cache：AsyncMcpTool 包装缓存（按工具卡 id）；\n'
      + '2. mcp_async_task_result_sink / mcp_async_task_prompt_config：异步任务结果 sink 与提示词配置；\n'
      + '3. 整个 MCP 工具分发分支：invoke_registered_tool / resolve_duplex_mcp_tool / resolve_task_client_capabilities 等。\n\n'
      + 'task 视图来源：resolve_duplex_mcp_tool / resolve_task_client_capabilities 优先取 McpTool 注册点携带的 task 视图（sse / streamable_http 门面自身的 McpTaskClientCapabilities impl，带 lock / 超时 / 重连 + 读重放）；携带视图为 None 时（stdio / openapi / playwright / 自定义 provider）才 McpTaskClient::new(client) 现包 fallback。',
    detailLinks: { DuplexAbilityManager: 'type-duplex-ability-manager', McpTaskClient: 'type-mcp-task-client', AsyncMcpTool: 'type-async-mcp-tool', McpTaskClientCapabilities: 'type-mcp-task-client-capabilities', McpTool: 'type-mcp-tool', McpServerConfig: 'type-mcp-server-config' },
    request: [],
    response: [],
    fields: [
      { name: 'duplex_mcp_tool_cache', type: 'Mutex<HashMap<String, Arc<AsyncMcpTool>>>', desc: 'AsyncMcpTool 包装缓存', typeLinks: { AsyncMcpTool: 'type-async-mcp-tool' } },
      { name: 'mcp_async_task_result_sink', type: 'Mutex<Option<Arc<dyn McpAsyncTaskResultSink>>>', desc: '异步任务结果 sink', typeLinks: { McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink' } },
      { name: 'mcp_async_task_prompt_config', type: 'Mutex<McpAsyncTaskPromptConfig>', desc: '提示词配置', typeLinks: { McpAsyncTaskPromptConfig: 'type-mcp-async-task-prompt-config' } },
    ],
    methodsTitle: '主要方法',
    methods: [
      { name: 'new()', params: '无', returns: 'Self', desc: '默认构造（空缓存 + 空 sink + 默认提示词配置）' },
      { name: 'set_mcp_async_task_result_sink(sink) / get_mcp_async_task_result_sink()', params: 'Option<Arc<dyn McpAsyncTaskResultSink>> / 无', paramsLinks: { McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink' }, returns: '() / Option<Arc<dyn McpAsyncTaskResultSink>>', returnsLinks: { McpAsyncTaskResultSink: 'type-mcp-async-task-result-sink' }, desc: '安装/清除或读取异步任务结果 sink' },
      { name: 'set_mcp_async_task_prompt_config(config) / get_mcp_async_task_prompt_config()', params: 'McpAsyncTaskPromptConfig / 无', paramsLinks: { McpAsyncTaskPromptConfig: 'type-mcp-async-task-prompt-config' }, returns: '() / McpAsyncTaskPromptConfig', returnsLinks: { McpAsyncTaskPromptConfig: 'type-mcp-async-task-prompt-config' }, desc: '设置/读取提示词配置' },
      { name: 'assemble_tool_kwargs(session, ctx)', params: 'Option<&Session>, Option<&AgentCallbackContext>', paramsLinks: { Session: 'type-session', AgentCallbackContext: 'type-agent-callback-context' }, returns: 'AsyncTaskKwargs', returnsLinks: { AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' } }, desc: '（async）组装 AsyncTaskKwargs：response_meta_sink 新建共享 map、session 非空才填 kwargs.session（mcp.task 直连链要求 session）' },
      { name: 'invoke_resolved_tool(tool_call, tool_args, session, invoke_kwargs, tool)', params: '&ToolCall, &Value, Option<&Session>, &AsyncTaskKwargs, Arc<dyn Tool>', paramsLinks: { ToolCall: 'type-tool-call', Session: 'type-session', AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' }, Tool: 'type-tool-trait' }, returns: 'ToolExecutionEntry', returnsLinks: { ToolExecutionEntry: { id: 'type-duplex-mcp-tool-adapter', def: 'ToolExecutionEntry' } }, desc: '（async）对已解析的工具执行：先 resolve_duplex_mcp_tool 升级再 invoke_tool_direct', descLinks: { resolve_duplex_mcp_tool: { id: 'type-duplex-mcp-tool-adapter', method: 'resolve_duplex_mcp_tool(tool)' } } },
      { name: 'invoke_registered_tool(tool_call, tool_args, session, invoke_kwargs, tag)', params: '&ToolCall, &Value, Option<&Session>, &AsyncTaskKwargs, Option<&str>', paramsLinks: { ToolCall: 'type-tool-call', Session: 'type-session', AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' } }, returns: 'ToolExecutionEntry', returnsLinks: { ToolExecutionEntry: { id: 'type-duplex-mcp-tool-adapter', def: 'ToolExecutionEntry' } }, desc: '（async）注册表工具执行入口：resolve_mcp_tool_by_name 查找 → invoke_resolved_tool；找不到返回错误条目', descLinks: { resolve_mcp_tool_by_name: { id: 'type-duplex-mcp-tool-adapter', method: 'resolve_mcp_tool_by_name(base, tool_name, tag)' } } },
      { name: 'resolve_duplex_mcp_tool(tool)', params: '&Arc<dyn Tool>', paramsLinks: { Tool: 'type-tool-trait' }, returns: 'Arc<dyn Tool>', returnsLinks: { Tool: 'type-tool-trait' }, desc: '升级 McpTool → AsyncMcpTool（缓存按工具卡 id）：优先 McpTool 注册点携带的 task 视图（门面自身 impl），None 时 McpTaskClient::new 现包 fallback', descLinks: { AsyncMcpTool: 'type-async-mcp-tool', McpTaskClient: 'type-mcp-task-client' } },
      { name: 'resolve_mcp_tool_by_name(base, tool_name, tag)', params: '&BaseAbilityManager, &str, Option<&str>', paramsLinks: { BaseAbilityManager: 'type-base-ability-manager' }, returns: 'Option<Arc<dyn Tool>>', returnsLinks: { Tool: 'type-tool-trait' }, desc: '（async）按工具名解析 MCP 工具：遍历 ability 的 McpServerConfig → 复合 tool_id 查注册表（tag 命中优先），再退 get_mcp_tool', descLinks: { McpServerConfig: 'type-mcp-server-config' } },
      { name: 'resolve_task_client_capabilities(base, tool_name, agent_tag)', params: '&BaseAbilityManager, &str, Option<&str>', paramsLinks: { BaseAbilityManager: 'type-base-ability-manager' }, returns: 'Option<Arc<dyn McpTaskClientCapabilities>>', returnsLinks: { McpTaskClientCapabilities: 'type-mcp-task-client-capabilities' }, desc: '（async）resume 时 getTask 探测的 task 客户端解析：resolve_mcp_tool_by_name → McpTool 携带视图优先、fallback 现包' },
      { name: 'execute_single_tool_call(base, tool_call, tool_args, session, tag, invoke_kwargs, ability)', params: '&BaseAbilityManager, &ToolCall, &Value, Option<&Session>, Option<&str>, &AsyncTaskKwargs, Option<&Ability>', paramsLinks: { BaseAbilityManager: 'type-base-ability-manager', ToolCall: 'type-tool-call', Session: 'type-session', AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' }, Ability: { id: 'type-duplex-mcp-tool-adapter', def: 'Ability' } }, returns: 'ToolExecutionEntry', returnsLinks: { ToolExecutionEntry: { id: 'type-duplex-mcp-tool-adapter', def: 'ToolExecutionEntry' } }, desc: '（async）单工具调用分发主入口：能力匹配 + MCP 分支（invoke_registered_tool）', descLinks: { invoke_registered_tool: { id: 'type-duplex-mcp-tool-adapter', method: 'invoke_registered_tool(tool_call, tool_args, session, invoke_kwargs, tag)' } } },
    ],
    privateMethodsTitle: '模块函数（2）',
    privateMethods: [
      { name: 'invoke_tool_direct(executable, tool_call, tool_args, session, invoke_kwargs)', params: '&Arc<dyn Tool>, &ToolCall, &Value, Option<&Session>, &AsyncTaskKwargs', paramsLinks: { Tool: 'type-tool-trait', ToolCall: 'type-tool-call', Session: 'type-session', AsyncTaskKwargs: { id: 'type-async-mcp-tool', def: 'AsyncTaskKwargs' } }, returns: 'ToolExecutionEntry', returnsLinks: { ToolExecutionEntry: { id: 'type-duplex-mcp-tool-adapter', def: 'ToolExecutionEntry' } }, desc: '（async，模块级自由函数）直接执行工具并收集 ToolExecutionEntry；整体按 tool.invoke_timeout() 包超时（MCP-task 分支同样）', descLinks: { ToolExecutionEntry: { id: 'type-duplex-mcp-tool-adapter', def: 'ToolExecutionEntry' } } },
      { name: 'get_tool_from_resource_mgr(tool_id, tag)', params: '&str, Option<&str>', returns: 'Option<Arc<dyn Tool>>', returnsLinks: { Tool: 'type-tool-trait' }, desc: '（async，模块级）从 Runner::global() ResourceMgr 按 id 查工具', descLinks: { ResourceMgr: 'type-resource-mgr' } },
    ],
    defsTitle: '相关定义',
    defs: [
      {
        name: 'Ability',
        path: 'crates/openjiuwen-core/src/single_agent/ability.rs:27',
        desc: '能力条目枚举（BaseAbilityManager 注册表元素）：Tool(ToolCard) / Workflow(JSON) / Agent(AgentCard) / Mcp(McpServerConfig JSON)。MCP 分支的分发以 Mcp 变体里的 server 配置为解析依据。',
        code: 'pub enum Ability {\n    Tool(ToolCard),\n    Workflow(serde_json::Value),\n    Agent(AgentCard),\n    Mcp(serde_json::Value),\n}',
      },
      {
        name: 'ToolExecutionEntry',
        path: 'crates/openjiuwen-core/src/single_agent/ability.rs:640',
        desc: '单工具执行结果条目（invoke_resolved_tool / invoke_registered_tool / execute_single_tool_call 的返回）：result = 工具结果 JSON；tool_message = 可选的 ToolMessage（供上下文回填）。',
        descLinks: { ToolMessage: 'type-tool-message' },
        code: 'pub struct ToolExecutionEntry {\n    pub result: serde_json::Value,\n    pub tool_message: Option<ToolMessage>,\n}',
        codeLinks: { ToolMessage: 'type-tool-message' },
      },
    ],
  },

  {
    id: 'type-agent-callback-manager',
    module: '内部类',
    name: 'AgentCallbackManager（rail 回调管理器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/agent_callback_manager.rs:97',
    summary: 'Agent 生命周期 hook 的注册和分发中心：统一管理 AgentRail、单事件 callback 与运行后迟注册 rail。',
    detail: 'AgentCallbackManager 是 DuplexReActAgent / BaseAgent 的进程内 rail 回调注册表。ReactLoop 和 DuplexAbilityManager 在 invoke、model、tool 的前后及异常节点触发 AgentCallbackEvent，最终由 execute(event, ctx) 将事件分发给已注册扩展。它只负责存储和分发；rail.init/uninit 以及 rail.tools() 对 BaseAbilityManager / DuplexAbilityManager 的安装或清理由 Agent 层注册/注销入口按各自实现处理。\n\n'
      + '三类存储：\n'
      + '1. rails：构造阶段通过 &mut self 注册的 Box<dyn AgentRail>；一个 rail 可实现多个 hook，未覆盖的方法是 no-op；\n'
      + '2. callbacks：绑定单个 AgentCallbackEvent 的独立 AgentCallback，优先级在注册时指定；\n'
      + '3. shared_rails：DuplexReActAgent 已放入 Arc、无法再取得 &mut self 后，通过 Mutex + &self 迟注册的 Arc<dyn AgentRail>。\n\n'
      + '触发时，Manager 先把 event 写入 AgentCallbackContext，再合并普通 rail、shared rail 和当前事件的 callback 快照，按 priority 从高到低稳定排序并逐个 await；相同优先级保持注册顺序。每个 hook 后都会应用跨 JNI rail_writeback 的 inputs / extra 等变更，使后续低优先级 hook 看见前面的处理结果。执行 shared rail 时只在克隆 Arc 快照期间持锁，不会跨 hook 的 await 持有 Mutex。\n\n'
      + '实现边界：has_hooks 对构造期 rail 只能做保守判断——只要 rails 非空，就认为每个事件可能有 hook；它当前不检查 shared_rails。clear(Some(event)) 只能移除该事件的独立 callback，无法选择性关闭某个 rail 的单一方法；clear(None) 清空 callbacks 和构造期 rails，但 shared_rails 需按注册返回的 identity key 单独注销。',
    detailLinks: {
      DuplexReActAgent: 'type-duplex-react-agent',
      BaseAgent: 'type-base-agent',
      ReactLoop: 'type-react-loop',
      DuplexAbilityManager: 'type-duplex-ability-manager',
      AgentCallbackEvent: 'type-agent-callback-event',
      AgentCallbackContext: 'type-agent-callback-context',
      BaseAbilityManager: 'type-base-ability-manager',
      AgentRail: 'type-agent-rail',
    },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'agent_id', type: 'String', desc: '所属 Agent id；Rust 进程内分发无命名冲突，当前主要用于诊断和 Java API 对齐' },
      { name: 'rails', type: 'Vec<Box<dyn AgentRail>>', typeLinks: { AgentRail: 'type-agent-rail' }, desc: '需要 &mut self 的构造期 rail，保留注册顺序' },
      { name: 'callbacks', type: 'Vec<RegisteredCallback>', desc: '单事件 callback、事件类型和优先级的注册记录' },
      { name: 'shared_rails', type: 'Mutex<Vec<Arc<dyn AgentRail>>>', typeLinks: { AgentRail: 'type-agent-rail' }, desc: 'Agent 已 Arc 共享后的迟注册 rail；执行时克隆快照后立即释放锁' },
    ],
    methods: [
      { name: 'new(agent_id)', params: 'impl Into<String>', returns: 'Self', desc: '创建空的 rail、callback 和 shared rail 注册表' },
      { name: 'register_rail(rail)', params: 'Box<dyn AgentRail>', paramsLinks: { AgentRail: 'type-agent-rail' }, returns: '&dyn AgentRail', returnsLinks: { AgentRail: 'type-agent-rail' }, desc: '使用 &mut self 保存构造期 rail；不负责 init 或附带工具注册' },
      { name: 'unregister_rail(rail) / unregister_rail_by_key(key)', params: '&dyn AgentRail / usize', paramsLinks: { AgentRail: 'type-agent-rail' }, returns: 'Option<Box<dyn AgentRail>>', returnsLinks: { AgentRail: 'type-agent-rail' }, desc: '按对象数据指针身份移除构造期 rail，返回所有权供 Agent 执行 uninit 和工具清理' },
      { name: 'register_rail_shared(rail)', params: 'Box<dyn AgentRail>', paramsLinks: { AgentRail: 'type-agent-rail' }, returns: 'usize', desc: '通过内部 Mutex 迟注册 rail，返回存储后 Arc 的身份 key' },
      { name: 'unregister_rail_shared(...) / unregister_rail_shared_by_key(key)', params: '&dyn AgentRail / usize', paramsLinks: { AgentRail: 'type-agent-rail' }, returns: 'Option<Arc<dyn AgentRail>>', returnsLinks: { AgentRail: 'type-agent-rail' }, desc: '按身份移除迟注册 rail；自动 delegation rail 重配时用 key 保证先卸载旧实例' },
      { name: 'register_callback(event, callback, priority)', params: 'AgentCallbackEvent, Arc<dyn AgentCallback>, i32', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event' }, returns: '()', desc: '注册只响应一个事件的独立 callback；数值越大越先执行' },
      { name: 'register_callback_default(event, callback)', params: 'AgentCallbackEvent, Arc<dyn AgentCallback>', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event' }, returns: '()', desc: '用缺省优先级 100 注册独立 callback' },
      { name: 'unregister_callback(event, callback)', params: 'AgentCallbackEvent, &Arc<dyn AgentCallback>', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event' }, returns: '()', desc: '通过 Arc::ptr_eq 的对象身份移除指定事件 callback' },
      { name: 'has_hooks(event)', params: 'AgentCallbackEvent', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event' }, returns: 'bool', desc: '检查是否可能有 hook；任意普通 rail 存在时对所有事件保守返回 true' },
      { name: 'clear(event)', params: 'Option<AgentCallbackEvent>', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event' }, returns: '()', desc: 'Some 仅清指定事件 callback；None 清 callbacks 与构造期 rails，均不清 shared_rails' },
      { name: 'execute(event, ctx)', params: 'AgentCallbackEvent, &mut AgentCallbackContext', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event', AgentCallbackContext: 'type-agent-callback-context' }, returns: '()', desc: '合并三类 hook，按优先级降序、同级注册顺序逐个异步触发，并在每项后应用 writeback' },
      { name: 'fire_callback_event(event, ctx)', params: 'AgentCallbackEvent, &mut AgentCallbackContext', paramsLinks: { AgentCallbackEvent: 'type-agent-callback-event', AgentCallbackContext: 'type-agent-callback-context' }, returns: 'Future<Output = ()>', desc: 'AgentCallbackFirer 实现；装箱 future 并转发到 execute' },
    ],
    methodsNote: 'Manager 不等同于 RailExecutor：Manager 决定“哪些 hook 按什么顺序运行”；RailExecutor 用 before / after / on_exception 包围一次模型或工具调用，并处理 retry、force-finish 和错误传播。',
    methodsNoteLinks: { RetryRequest: 'type-retry-request', ForceFinishRequest: 'type-force-finish-request' },
  },

  {
    id: 'type-duplex-host-agent',
    module: '内部类',
    name: 'DuplexHostAgent（duplex 宿主 agent 协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/base/duplex_host_agent.rs:23',
    summary: 'duplex 宿主 agent trait：取控制器（借用视图 + 持有 Arc 两种形态）。',
    detail: 'duplex 宿主 agent 协议（DuplexController.host_agent 的 Weak 回引目标）：\n'
      + '1. get_duplex_controller：借用视图（后台完成发布用）；\n'
      + '2. 持有 Arc<DuplexController> 的具体形态（mcp.task 直连链路需要 owned 控制器——AsyncTaskKwargs.controller / McpAsyncTaskContext.controller 持有 Arc，后台任务须超出借用生命周期）。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'type-stream-writer',
    module: '内部类',
    name: 'StreamWriter（流写入器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/stream_emitter.rs:298',
    summary: '流写入器：按流模式绑定 emitter + 可选 validator 强转帧（Clone）。',
    detail: '流写入器（TaskScopedAgentSessionApi.task_writers 的元素）：\n'
      + '1. mode：流模式（StreamMode）；emitter：共享的流发射器；\n'
      + '2. validator：可选校验器（Map → OutputSchema 强转）；\n'
      + '3. Clone（emitter / validator Arc 共享）——task 级流路由按 task_id 绑定本类型。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'mode', type: 'StreamMode', desc: '流模式', typeLinks: { StreamMode: 'type-stream-mode' } },
      { name: 'emitter', type: 'Arc<StreamEmitter>', desc: '共享流发射器' },
      { name: 'validator', type: 'Option<Arc<dyn Fn(...)>>', desc: '可选帧强转校验器' },
    ],
  },

  {
    id: 'type-stream-writer-manager',
    module: '内部类',
    name: 'StreamWriterManager（流写入器管理）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/stream_emitter.rs:458',
    summary: '流写入器管理：emitter + 默认模式集 + 按模式的写入器表 + 接收端。',
    detail: '流写入器管理（AgentSession.stream_writer_manager）：\n'
      + '1. writers：模式 → StreamWriter 表；default_modes：缺省模式集（None 用 Output / Trace / Custom）；\n'
      + '2. receiver：暂存的 OutputSchema 接收端（供后续取流）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'stream_emitter', type: 'Arc<StreamEmitter>', desc: '共享发射器' },
      { name: 'default_modes', type: 'Vec<StreamMode>', desc: '缺省模式集', typeLinks: { StreamMode: 'type-stream-mode' } },
      { name: 'writers', type: 'Mutex<HashMap<StreamMode, StreamWriter>>', desc: '模式 → 写入器', typeLinks: { StreamWriter: 'type-stream-writer' } },
      { name: 'receiver', type: 'Mutex<Option<mpsc::Receiver<OutputSchema>>>', desc: '暂存接收端' },
    ],
  },

  {
    id: 'type-task-execute-pipeline',
    module: '内部类',
    name: 'TaskExecutePipeline（任务执行管线）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/scheduler/task_execute_pipeline.rs:50',
    summary: '任务执行管线：配置 + 任务管理 + 执行器注册表 + 能力管理器 + 上下文引擎 + 生命周期发布。',
    detail: '任务执行管线（DuplexTaskScheduler.execute_pipeline）：\n'
      + '1. executor_registry：任务执行器注册表；\n'
      + '2. ability_manager：与控制器侧 agent 共享的能力管理器（异步任务结果 sink 所在）；\n'
      + '3. context_engine：与 react 循环共享（后台 checkpoint 轮持久化消息快照——消息在引擎而非会话上）；\n'
      + '4. lifecycle_publisher：生命周期发布。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'config', type: 'Arc<RwLock<DuplexControllerConfig>>', desc: '配置', typeLinks: { DuplexControllerConfig: 'type-duplex-controller-config' } },
      { name: 'task_manager', type: 'Arc<AsyncTaskManager>', desc: '任务管理器', typeLinks: { AsyncTaskManager: 'type-async-task-manager' } },
      { name: 'executor_registry', type: 'Arc<DuplexTaskExecutorRegistry>', desc: '执行器注册表' },
      { name: 'ability_manager', type: 'Arc<DuplexAbilityManager>', desc: '能力管理器（共享）', typeLinks: { DuplexAbilityManager: 'type-duplex-ability-manager' } },
      { name: 'context_engine', type: 'Arc<Mutex<ContextEngine>>', desc: '上下文引擎（共享）', typeLinks: { ContextEngine: 'type-context-engine' } },
      { name: 'lifecycle_publisher', type: 'Arc<TaskLifecyclePublisher>', desc: '生命周期发布', typeLinks: { TaskLifecyclePublisher: 'type-task-lifecycle-publisher' } },
    ],
  },

  {
    id: 'type-task-lifecycle-publisher',
    module: '内部类',
    name: 'TaskLifecyclePublisher（任务生命周期发布）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/scheduler/task_lifecycle_publisher.rs:29',
    summary: '任务生命周期发布：配置 + 任务管理 + 事件队列 + 身份卡 + 会话注册表。',
    detail: '任务生命周期发布（DuplexTaskScheduler.lifecycle_publisher）：\n'
      + '任务生命周期事件（提交 / 完成 / 失败等）经 event_queue 发布；session_registry 与会话注册表协作。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'config', type: 'Arc<RwLock<DuplexControllerConfig>>', desc: '配置', typeLinks: { DuplexControllerConfig: 'type-duplex-controller-config' } },
      { name: 'task_manager', type: 'Arc<AsyncTaskManager>', desc: '任务管理器', typeLinks: { AsyncTaskManager: 'type-async-task-manager' } },
      { name: 'event_queue', type: 'Arc<ParallelEventQueue>', desc: '事件队列', typeLinks: { ParallelEventQueue: 'type-parallel-event-queue' } },
      { name: 'card', type: 'AgentCard', desc: '身份卡', typeLinks: { AgentCard: 'type-agent-card' } },
      { name: 'session_registry', type: 'Arc<SchedulerSessionRegistry>', desc: '会话注册表' },
    ],
  },

  {
    id: 'type-routing-event-handler',
    module: '内部类',
    name: 'RoutingEventHandler（路由事件处理器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/scheduler/routing_event_handler.rs:80',
    summary: '路由事件处理器（EventHandler 实现）：react 循环 + 宿主 Weak 回引 + 可替换配置。',
    detail: '路由事件处理器（EventHandler 实现，set_event_handler 挂载的类型）：\n'
      + '1. react_loop：ReAct 循环（事件驱动的执行体）；\n'
      + '2. owner_agent：宿主 Weak 回引（每次分发 upgrade_owner 升级，打破环）；\n'
      + '3. 共享可替换配置（外层 tokio RwLock 让 set_event_handler 换入控制器自己的 config Arc，迟到 set_config 可见）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'react_loop', type: 'Arc<ReactLoop>', desc: 'ReAct 循环', typeLinks: { ReactLoop: 'type-react-loop' } },
      { name: 'owner_agent', type: 'Weak<dyn DuplexHostAgent>', desc: '宿主 Weak 回引', typeLinks: { DuplexHostAgent: 'type-duplex-host-agent' } },
      { name: 'config', type: '共享可替换配置', desc: 'set_config 可见性' },
    ],
  },

  {
    id: 'type-message-queue-in-memory',
    module: '内部数据结构',
    name: 'MessageQueueInMemory（内存消息队列）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/common/message_queue/queue.rs:104',
    summary: '内存消息队列（MessageQueueBase 实现）：rust core 的 pub-sub 实现。',
    detail: '内存消息队列（MessageQueueBase 实现）：\n'
      + 'rust core 暴露的内存 pub-sub 实现（LocalMessageQueue 是 no-op 桩；分布式变体由宿主按 RunnerConfig.distributed_config 接线）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-no-op-ua-commit-listener',
    module: '内部类',
    name: 'NoOpUaCommitListener（空 UA 提交监听器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/ua/no_op_ua_commit_listener.rs:7',
    summary: 'UaCommitListener 的空实现（单元结构体，缺省值）。',
    detail: 'UaCommitListener 的空实现（单元结构体）：on_ua_pair_committed 不做事。\n\n'
      + 'ReactLoop / DuplexController 的缺省监听器。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'type-react-agent-config',
    module: '外部数据结构',
    name: 'ReActAgentConfig（ReAct agent 配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/react_agent_config.rs:15',
    summary: 'ReAct 的基础配置载体：组合模型连接与请求参数、prompt 模板、迭代上限、上下文策略、处理器及 skill/memory 兼容字段。',
    detail: 'ReActAgentConfig 是可序列化的基础 ReAct 配置，同时供单 agent ReActAgent 和 duplex ReactRuntimeConfig 持有。它只保存配置，不会自行创建模型、上下文或 prompt；字段何时生效取决于消费它的执行体。ReActAgent 直接读取本类型，DuplexReActAgent 则把它作为 ReactRuntimeConfig.react_config 交给 ReactLoop。\n\n'
      + '模型配置分成三层：顶层 model_name 是每次 Model::invoke / stream 实际传入的模型名；model_client_config 决定创建哪个 provider client 以及连接参数；model_config_obj 保存 temperature、top_p、max_tokens 等请求参数。model_client_config 是实际运行必需项：单 agent 在首次模型调用时缺少它会返回 ModelServiceConfigError，duplex ReactLoop::new 会立即返回 "model_client_config is required"。仅填写顶层 model_provider、api_key、api_base 并不会自动生成嵌套 client 配置，推荐使用 configure_model_client 或 configure_model_client_full 保持这些字段同步。\n\n'
      + 'prompt_template 是 Vec<JSON>。ReActAgent::configure 只提取 role="system" 且 content 为字符串的条目，按原顺序用空行拼接成 SystemPromptBuilder 的 identity section；其他角色、缺失字段或非字符串 content 会被忽略。prompt_mode 在应用时规范化为 full、minimal 或 none：full 保留全部 section，minimal 只保留 identity/safety/skills/tools/runtime/memory，none 只保留 identity，空值及未知值按 full。prompt_template_name 当前不会触发模板查找，只作为兼容元数据保存。ReActAgent::with_config 不会重建 prompt builder，若希望模板立即生效，应对 Agent 调用 configure。\n\n'
      + '上下文配置也因执行体而异：ReActAgent 用 context_engine_config 创建 ContextEngine，并把 context_processors 安装到随后 fresh 的 ModelContext；duplex ReactLoop 只把 context_processors 当作 ReactRuntimeConfig.context_processors 为空时的后备来源，而 DuplexReActAgent 的 ContextEngineConfig 来自 new 的第三个独立参数。因此在 duplex 场景修改本类型的 context_engine_config 不会改变 Controller 所持的 ContextEngine。\n\n'
      + 'max_iterations 控制单 agent 的 invoke/stream 循环和 duplex 的前台轮；duplex 后台完成轮改用 BackgroundCompletionPolicy.max_iterations。该字段没有正数或上限校验：0 会直接得到“达到最大迭代数”错误；duplex 会把 u32 转为 i32，因而配置值应保持在 1..=i32::MAX。\n\n'
      + 'mem_scope_id 仅在宿主为 ReActAgent 注入 LongTermMemoryPort 后用于初始化长期记忆作用域；默认没有 port，因此是 no-op。sys_operation_id 用于 ReActAgent 懒初始化 SkillUtil。workspace 当前没有运行时消费者。上述字段在 duplex ReactLoop 中都不参与模型循环。\n\n'
      + 'serde 与安全边界：所有字段都有 serde default，因此缺失字段使用默认值；非 Option 字段显式传 null 仍会反序列化失败，未知顶层字段会被忽略。线缆字段名是 snake_case。类型派生 Debug、Clone、Serialize、Deserialize，api_key 以及嵌套连接凭据不会自动脱敏，避免直接记录 Debug 输出或把 get_config 结果写入日志。',
    detailLinks: {
      ReActAgent: 'type-react-agent',
      ReactRuntimeConfig: 'type-react-runtime-config',
      DuplexReActAgent: 'type-duplex-react-agent',
      ReactLoop: 'type-react-loop',
      Model: 'type-model',
      'Model::invoke': { id: 'type-model', method: 'invoke(model, messages, tools)' },
      'model_client_config': 'type-model-client-config',
      'model_config_obj': 'type-model-request-config',
      SystemPromptBuilder: { id: 'type-react-agent-config', def: 'Prompt 应用规则' },
      ContextEngine: 'type-context-engine',
      ProcessorSpec: 'type-processor-spec',
      ModelContext: 'type-model-context',
      ContextEngineConfig: 'type-context-engine-config',
      BackgroundCompletionPolicy: 'type-background-completion-policy',
      configure_model_client: { id: 'type-react-agent-config', method: 'configure_model_client(provider, api_key, api_base, model_name, verify_ssl)' },
      configure_model_client_full: { id: 'type-react-agent-config', method: 'configure_model_client_full(provider, api_key, api_base, model_name, verify_ssl, ssl_cert, headers)' },
      'ReActAgent::configure': { id: 'type-react-agent-config', def: '两条消费路径' },
      get_config: { id: 'type-base-agent', method: 'configure(config) / get_config()' },
    },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'mem_scope_id', type: 'String', desc: '长期记忆作用域 id，默认空串；仅 ReActAgent 接有 LongTermMemoryPort 且值非空时生效，duplex 不读取' },
      { name: 'model_name', type: 'String', desc: '每次模型调用显式传入的模型名，默认空串；configure_model_client 会与 ModelRequestConfig.model_name 同步', descLinks: { ModelRequestConfig: 'type-model-request-config' } },
      { name: 'model_provider', type: 'String', desc: '顶层 provider 标识，默认 "openai"；兼容字段，实际 client 类型由 model_client_config.client_provider 决定', descLinks: { model_client_config: 'type-model-client-config' } },
      { name: 'api_key', type: 'String', desc: '顶层 provider 凭据，默认空串；不会脱敏，也不会仅凭该字段自动创建 client' },
      { name: 'api_base', type: 'String', desc: '顶层 provider endpoint，默认空串；实际 client 连接地址保存在 model_client_config.api_base' },
      { name: 'custom_headers', type: 'Option<serde_json::Value>', desc: '顶层自定义 header 来源，默认 None；建议使用 JSON object。configure_model_client_full 会把它作为基础 header，再用方法参数 headers 覆盖同名键' },
      { name: 'prompt_template_name', type: 'String', desc: '模板名称兼容字段，默认空串；当前 Rust ReActAgent 不按名称加载模板，duplex 也不读取' },
      { name: 'prompt_template', type: 'Vec<serde_json::Value>', desc: 'prompt 消息列表，默认空；ReActAgent::configure 只消费 role=system 且 content 为字符串的条目', descLinks: { ReActAgent: 'type-react-agent' } },
      { name: 'prompt_mode', type: 'String', desc: 'prompt section 组装模式，默认 "full"；应用时仅识别 minimal / none，其余值规范化为 full' },
      { name: 'max_iterations', type: 'u32', desc: '前台 ReAct 最大迭代数，默认 5；不做校验，建议 1..=i32::MAX。duplex 后台轮由 BackgroundCompletionPolicy 覆盖', descLinks: { BackgroundCompletionPolicy: 'type-background-completion-policy' } },
      { name: 'model_client_config', type: 'Option<ModelClientConfig>', typeLinks: { ModelClientConfig: 'type-model-client-config' }, desc: '实际创建 ModelClient 的连接配置，默认 None；单 agent 首次调模型及 duplex ReactLoop 构造都要求 Some' },
      { name: 'model_config_obj', type: 'Option<ModelRequestConfig>', typeLinks: { ModelRequestConfig: 'type-model-request-config' }, desc: '模型请求采样参数，默认 None；Model 创建时 None 回退 ModelRequestConfig::default()' },
      { name: 'sys_operation_id', type: 'Option<String>', desc: 'ReActAgent 的 SkillUtil 所使用的系统操作 id，默认 None；空字符串同样不会创建 SkillUtil，duplex 不读取' },
      { name: 'context_engine_config', type: 'ContextEngineConfig', typeLinks: { ContextEngineConfig: 'type-context-engine-config' }, desc: '单 agent 的 ContextEngine 配置，默认 ContextEngineConfig::default()；duplex Agent 使用构造器第三参，而不是本字段' },
      { name: 'context_processors', type: 'Vec<ProcessorSpec>', typeLinks: { ProcessorSpec: 'type-processor-spec' }, desc: '新上下文的处理器声明，默认空；单 agent 直接安装，duplex 仅在 ReactRuntimeConfig.context_processors 为空时后备使用', descLinks: { ReactRuntimeConfig: 'type-react-runtime-config' } },
      { name: 'workspace', type: 'Option<serde_json::Value>', desc: 'workspace 兼容载荷，默认 None；当前 openjiuwen-core 运行路径没有消费者' },
    ],
    methodsTitle: '构造与配置方法',
    methods: [
      { name: 'new() / default()', params: '无', returns: 'Self', desc: '生成相同的默认配置；不创建 ModelClient，因此所得配置不能直接完成一次模型调用' },
      { name: 'configure_model_client(provider, api_key, api_base, model_name, verify_ssl)', params: '&str ×4, bool', returns: '&mut Self', desc: '推荐的模型配置入口；同步顶层 provider/key/base/name，创建 ModelClientConfig，并创建或更新 ModelRequestConfig.model_name', descLinks: { ModelClientConfig: 'type-model-client-config', ModelRequestConfig: 'type-model-request-config' } },
      { name: 'configure_model_client_full(provider, api_key, api_base, model_name, verify_ssl, ssl_cert, headers)', params: '&str ×4, bool, Option<&str>, Option<Value>', returns: '&mut Self', desc: '完整模型入口；除上述同步外设置证书，并合并 custom_headers 与参数 headers，后者同名键优先。合并结果为空 object 时归一化为 client.headers=None' },
      { name: 'configure_model(model_name)', params: '&str', returns: '&mut Self', desc: '只更新顶层 model_name；不会创建 client，也不会更新现有 ModelRequestConfig。适合 client 已配置后切换调用模型' },
      { name: 'configure_model_provider(provider, api_key, api_base)', params: '&str ×3', returns: '&mut Self', desc: '只更新三个顶层兼容字段；不会创建或更新 model_client_config，不能单独作为可运行的模型连接配置' },
      { name: 'configure_prompt(prompt_name)', params: '&str', returns: '&mut Self', desc: '只设置 prompt_template_name；当前不会查找或加载同名模板' },
      { name: 'configure_prompt_template(template)', params: 'Vec<serde_json::Value>', returns: '&mut Self', desc: '整体替换 prompt_template；不验证消息结构，应用时仅筛选有效 system/string 条目' },
      { name: 'configure_prompt_mode(mode)', params: '&str', returns: '&mut Self', desc: '原样保存模式字符串；不在 setter 中校验，ReActAgent 重建 prompt 时再规范化' },
      { name: 'configure_max_iterations(max)', params: 'u32', returns: '&mut Self', desc: '原样设置迭代上限；不要求大于 0，也不限制到 i32::MAX' },
      { name: 'configure_context_engine(max_messages, default_rounds, enable_reload)', params: 'Option<u32>, Option<u32>, bool', returns: '&mut Self', desc: '先新建完整 ContextEngineConfig::default()，再写入三项；None 分别回退 200 / 10。该方法会覆盖并重置原有 message budget、KV/tiktoken、model token map 等其他上下文字段', descLinks: { ContextEngineConfig: 'type-context-engine-config' } },
      { name: 'configure_context_processors(processors)', params: 'Vec<ProcessorSpec>', paramsLinks: { ProcessorSpec: 'type-processor-spec' }, returns: '&mut Self', desc: '整体替换处理器声明列表，不立即实例化；新建 ModelContext 时才由 ContextEngine 解析', descLinks: { ContextEngine: 'type-context-engine', ModelContext: 'type-model-context' } },
      { name: 'configure_custom_headers(custom_headers)', params: 'serde_json::Value', returns: '&mut Self', desc: '替换顶层 custom_headers；若 model_client_config 已存在，还把 object 键合并进其 headers，新值覆盖同名键。非 object 不会被 schema 校验' },
      { name: 'configure_mem_scope(mem_scope_id)', params: '&str', returns: '&mut Self', desc: '设置长期记忆作用域 id；真正副作用发生在 ReActAgent 初始化记忆作用域时' },
    ],
    methodsNote: '所有 configure_* 都返回 &mut Self，支持链式调用，但它们不是统一的校验 Builder：部分方法只写顶层兼容字段，部分会同时创建嵌套配置。需要可运行模型时，以 configure_model_client(_full) 为准，并在交给 Agent 前单独调用 context_engine_config.validate()。',
    methodsNoteLinks: { 'configure_model_client(_full)': { id: 'type-react-agent-config', method: 'configure_model_client(provider, api_key, api_base, model_name, verify_ssl)' }, 'context_engine_config.validate()': { id: 'type-context-engine-config', method: 'validate()' } },
    defsTitle: '默认值与消费关系',
    defs: [
      {
        name: '默认配置',
        path: 'crates/openjiuwen-core/src/single_agent/react_agent_config.rs:68',
        desc: '默认值便于部分 JSON 反序列化，但缺少 model_client_config，尚不能执行模型调用。',
        code: 'mem_scope_id / model_name       = ""\nmodel_provider                   = "openai"\napi_key / api_base               = ""\ncustom_headers                   = None\nprompt_template_name             = ""\nprompt_template                  = []\nprompt_mode                      = "full"\nmax_iterations                   = 5\nmodel_client_config              = None\nmodel_config_obj                 = None\nsys_operation_id                = None\ncontext_engine_config            = ContextEngineConfig::default()\ncontext_processors               = []\nworkspace                        = None',
      },
      {
        name: '两条消费路径',
        path: 'crates/openjiuwen-core/src/single_agent/react_agent.rs:92',
        desc: '同一字段在单 agent 与 duplex 中不一定具有相同作用。',
        descLinks: { Agent: 'type-react-agent', duplex: 'type-duplex-react-agent' },
        code: '字段                         ReActAgent                 Duplex ReactLoop\n────────────────────────────────────────────────────────────────────\nmodel_client_config            必需，首次调用建 Model     必需，ReactLoop::new 建 Model\nmodel_config_obj / model_name  模型请求                   模型请求\nmax_iterations                 invoke/stream 上限         仅前台轮上限\nprompt_template / mode         configure 时建 system      不读取；用 runtime.system_prompt\ncontext_engine_config          创建 ContextEngine         不读取；用 Agent::new 第三参\ncontext_processors             直接安装                   runtime 列表为空时后备\nmem_scope_id / sys_operation  memory / skill             不读取\nworkspace                      当前不读取                 当前不读取',
      },
      {
        name: 'Prompt 应用规则',
        path: 'crates/openjiuwen-core/src/single_agent/react_agent.rs:159',
        desc: 'ReActAgent::configure 才执行这一转换；配置对象本身以及 with_config 构造不会主动构建 prompt。',
        code: 'prompt_template\n  → 只保留 {"role":"system", "content":"字符串"}\n  → content 按原顺序以 "\\n\\n" 拼接\n  → 建立名为 identity、priority=10 的 PromptSection\n  → SystemPromptBuilder 按 prompt_mode 过滤 section\n  → 构造最终 system BaseMessage',
      },
      {
        name: '模型字段同步关系',
        path: 'crates/openjiuwen-core/src/single_agent/react_agent_config.rs:94',
        desc: '推荐入口会同步三组字段；两个轻量 setter 只修改顶层值。',
        code: 'configure_model_client(_full)\n  → model_provider / api_key / api_base / model_name\n  → model_client_config\n  → model_config_obj.model_name（保留既有采样参数）\n\nconfigure_model               → 仅 model_name\nconfigure_model_provider      → 仅 model_provider / api_key / api_base',
      },
    ],
    examples: [
      {
        text: '推荐从 new 开始，用完整模型方法建立可运行 client，再配置 prompt、迭代数与处理器。ContextEngineConfig 是公开嵌套字段，扩展设置后应显式校验。',
        links: { ModelClientConfig: 'type-model-client-config', ModelRequestConfig: 'type-model-request-config', ContextEngineConfig: 'type-context-engine-config', ProcessorSpec: 'type-processor-spec' },
        code: 'use openjiuwen_core::context::ProcessorSpec;\nuse openjiuwen_core::agents::ReActAgentConfig;\nuse serde_json::json;\n\nlet mut config = ReActAgentConfig::new();\nconfig\n    .configure_model_client_full(\n        "openai",\n        "${API_KEY}",\n        "https://api.example.com/v1",\n        "your-model",\n        true,\n        None,\n        Some(json!({"X-Trace-Source": "travel-agent"})),\n    )\n    .configure_prompt_template(vec![json!({\n        "role": "system",\n        "content": "你是一个严谨的出行助手。"\n    })])\n    .configure_prompt_mode("minimal")\n    .configure_max_iterations(8)\n    .configure_context_processors(vec![ProcessorSpec::new(\n        "ToolResultBudgetProcessor",\n        json!({}),\n    )]);\n\nconfig.context_engine_config.max_context_message_num = 300;\nconfig.context_engine_config.default_window_round_num = Some(8);\nconfig.context_engine_config.validate()?;',
      },
      {
        text: '单 agent 若要让 prompt_template 立即进入 SystemPromptBuilder，应调用 ReActAgent::configure。duplex 则把本配置放入 ReactRuntimeConfig，并单独提供 system prompt 与 ContextEngineConfig。',
        links: { ReActAgent: 'type-react-agent', AgentCard: 'type-agent-card', ReactRuntimeConfig: 'type-react-runtime-config', DuplexReActAgent: 'type-duplex-react-agent', ContextEngineConfig: 'type-context-engine-config' },
        code: '// 单 agent\nlet mut single = ReActAgent::new(card.clone());\nsingle.configure(config.clone());\n\n// duplex：prompt 与 ContextEngineConfig 使用独立参数\nlet runtime = ReactRuntimeConfig::new(\n    config,\n    "你是 duplex 场景的系统助手。",\n);\nlet duplex = DuplexReActAgent::new(\n    card,\n    runtime,\n    Some(ContextEngineConfig::default()),\n).await?;',
      },
    ],
  },

  {
    id: 'type-base-message',
    module: '外部数据结构',
    name: 'BaseMessage（基础消息）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/models/message.rs:12',
    summary: '模型输入与上下文持久化使用的统一消息结构：承载四类角色、JSON 内容、工具调用关联及内部元数据。',
    detail: 'BaseMessage 是 Rust 侧模型调用、ModelContext 消息缓冲和 SessionSnapshot 持久化共同使用的标准消息载体。Model 的 invoke/stream 接收 &[BaseMessage]；ReAct 循环把用户输入、AssistantMessage 响应和 ToolMessage 结果投影为本类型后写入上下文。\n\n'
      + '角色与字段约定：\n'
      + '1. system / user 通常只需要 role + content；\n'
      + '2. assistant 发起工具调用时必须保留 tool_calls；\n'
      + '3. tool 返回结果时用 tool_call_id 指向前一条 assistant 消息中对应 ToolCall.id；\n'
      + '4. name、reasoning_content 和 metadata 是可选扩展，其中 metadata 可携带 task_ref、model_call_ephemeral 等内部控制标记。\n\n'
      + 'role 的 Rust 类型只是 String，并不是枚举，也没有构造时校验；调用方应遵守 system/user/assistant/tool 约定。content 是 serde_json::Value，可保存文本、对象、数组或 null；缺少 content 反序列化为 null，而 role 缺失会反序列化失败。\n\n'
      + '线内与线外字段：通用 OpenAI-compatible 请求转换器始终发送 role/content，仅在有值时发送 tool_calls/tool_call_id，并把内部扁平 ToolCall 转成 OpenAI 的 function 嵌套结构；name、reasoning_content、metadata 不由该通用转换器发送。metadata 仍会保存在 ModelContext 和 SessionSnapshot 中，供 TaskScopedModelFilterRail、其他 rail、并发隔离和恢复逻辑使用。\n\n'
      + 'BaseMessage 只提供 content_str()，没有 new 构造器，也没有从 AssistantMessage/ToolMessage 到 BaseMessage 的统一 From 实现；各执行路径按需要显式复制字段。尤其不能在持久化 assistant 工具调用时只复制 content，否则下一条 tool 消息会失去其前置 tool_calls 关联。',
    detailLinks: {
      ModelContext: 'type-model-context',
      SessionSnapshot: 'type-session-snapshot',
      Model: 'type-model',
      AssistantMessage: 'type-assistant-message',
      ToolMessage: 'type-tool-message',
      ToolCall: 'type-tool-call',
      TaskScopedModelFilterRail: 'type-task-scoped-model-filter-rail',
    },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'role', type: 'String', desc: '消息角色；惯例为 system/user/assistant/tool。必填但不做枚举校验' },
      { name: 'content', type: 'serde_json::Value', desc: '消息正文；支持字符串、结构化 JSON 和多模态数组，反序列化缺省为 Null' },
      { name: 'name', type: 'Option<String>', desc: '可选发送者或工具名称；保存在上下文中，通用模型请求转换器当前不发送该字段' },
      { name: 'tool_call_id', type: 'Option<String>', desc: 'tool 结果关联的调用 id，应匹配前置 assistant.tool_calls 中某个 ToolCall.id', descLinks: { ToolCall: 'type-tool-call' } },
      { name: 'tool_calls', type: 'Option<Vec<ToolCall>>', typeLinks: { ToolCall: 'type-tool-call' }, desc: 'assistant 请求执行的工具调用；模型请求时转换为 OpenAI function 嵌套格式' },
      { name: 'reasoning_content', type: 'Option<String>', desc: '可选推理内容；可随 assistant 响应写入上下文，但通用模型请求转换器当前不发送' },
      { name: 'metadata', type: 'Option<serde_json::Value>', desc: '内部附加元数据；用于 task_ref、临时模型消息标记和 rail 过滤等，不由通用模型请求转换器发送', descLinks: { rail: 'type-agent-rail' } },
    ],
    methods: [
      { name: 'content_str()', params: '无', returns: 'String', desc: 'content 为 JSON String 时返回内部文本的 clone；对象/数组/数字/bool/null 使用 serde_json::Value::to_string，因而 null 返回字符串 "null"，对象和数组返回紧凑 JSON' },
    ],
    methodsNote: '该方法不会修改消息，也不会做自然语言格式化。若业务需要保留 content 的结构或多模态部分，应直接读取 content，而不是先调用 content_str()。',
    defsTitle: '角色字段组合',
    defs: [
      {
        name: '常用角色与专属字段',
        path: 'crates/openjiuwen-core/src/models/message.rs:12',
        desc: '这些是协议语义约定，不是 Rust 类型系统强制的组合；BaseMessage 本身允许任意 role 和任意可选字段组合。',
        code: 'system    → role + content\nuser      → role + content (+ name/metadata)\nassistant → role + content (+ tool_calls/reasoning_content)\ntool      → role + content + tool_call_id (+ name/metadata)',
      },
      {
        name: '工具调用消息序列',
        path: 'crates/openjiuwen-core/src/duplexagent/react/react_loop.rs:1514',
        desc: 'assistant 的 ToolCall.id 与随后 tool 消息的 tool_call_id 必须对应。ReAct 持久化路径会保留 tool_calls，避免模型服务拒绝孤立的 tool 消息。',
        descLinks: { ToolCall: 'type-tool-call', ReAct: 'type-react-loop' },
        code: 'assistant(tool_calls: [{ id: "call-1", name: "search", ... }])\n    ↓ 执行工具\ntool(tool_call_id: "call-1", content: "...")',
      },
    ],
    examples: [
      {
        text: '普通用户文本消息。Rust 目前没有 BaseMessage::new，需要显式填写全部字段。',
        code: 'let user = BaseMessage {\n    role: "user".to_string(),\n    content: serde_json::Value::String("北京天气如何？".to_string()),\n    name: None,\n    tool_call_id: None,\n    tool_calls: None,\n    reasoning_content: None,\n    metadata: None,\n};\n\nassert_eq!(user.content_str(), "北京天气如何？");',
      },
      {
        text: '完整工具调用对。两条消息通过相同的 call-1 关联；保存 assistant 消息时不能丢弃 tool_calls。',
        links: { tool_calls: 'type-tool-call' },
        code: 'let assistant = BaseMessage {\n    role: "assistant".into(),\n    content: serde_json::Value::String(String::new()),\n    name: None,\n    tool_call_id: None,\n    tool_calls: Some(vec![ToolCall::new(\n        "call-1",\n        "search",\n        r#"{"query":"Rust"}"#,\n    )]),\n    reasoning_content: None,\n    metadata: None,\n};\n\nlet tool_result = BaseMessage {\n    role: "tool".into(),\n    content: serde_json::json!({"result": "..."}),\n    name: Some("search".into()),\n    tool_call_id: Some("call-1".into()),\n    tool_calls: None,\n    reasoning_content: None,\n    metadata: None,\n};\n\nlet messages = vec![assistant, tool_result];',
      },
    ],
    java: {
      name: 'BaseMessage（class implements Serializable）',
      location: 'Java LLM schema；JNI 往返时按 role 恢复 User/Assistant/System/Tool 子类',
      def: 'crates/openjiuwen-jni/java/com/openjiuwen/core/foundation/llm/schema/BaseMessage.java:24',
      note: 'Java BaseMessage 基类只有 role/content/name/metadata，tool_calls 与 tool_call_id 位于具体子类；Rust 为统一存储把它们平铺到同一个 BaseMessage。Java 提供构造器与 Builder，Rust 只有 struct literal。两侧非字符串 content 都会字符串化，但 Java null 返回空串，Rust serde_json::Value::Null 返回 "null"。',
    },
  },

  {
    id: 'type-assistant-message',
    module: '外部数据结构',
    name: 'AssistantMessage（助手消息）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/models/message.rs:40',
    summary: 'LLM 响应消息：role（"assistant"）+ content + tool_calls + usage + finish_reason。',
    highlight: true,
    top: 2,
    detail: 'LLM 响应消息（Model.invoke 的返回类型）：\n'
      + '1. tool_calls：模型产出的工具调用；\n'
      + '2. usage_metadata / finish_reason：用量与结束原因；\n'
      + '3. reasoning_content / prompt_token_ids / completion_token_ids / logprobs：推理与 token 级信息。',
    request: [],
    response: [],
    fields: [
      { name: 'role', type: 'String', desc: '角色（缺省 "assistant"）' },
      { name: 'content', type: 'serde_json::Value', desc: '内容' },
      { name: 'tool_calls', type: 'Option<Vec<ToolCall>>', desc: '工具调用', typeLinks: { ToolCall: 'type-tool-call' } },
      { name: 'usage_metadata / finish_reason', type: 'Option<UsageMetadata> / Option<String>', typeLinks: { UsageMetadata: 'type-usage-metadata' }, desc: '用量 / 结束原因' },
      { name: 'reasoning_content', type: 'Option<String>', desc: '推理内容' },
      { name: 'prompt_token_ids / completion_token_ids / logprobs', type: 'Option<...>', desc: 'token 级信息' },
      { name: 'name', type: 'Option<String>', desc: '可选名字（serde default + skip_serializing_if None）' },
      { name: 'metadata', type: 'Option<serde_json::Value>', desc: '附加元数据（透传）' },
      { name: 'parser_content', type: 'Option<serde_json::Value>', desc: '输出解析器回填槽（镜像 java AssistantMessage.parserContent）——rust 仅 JSON 透传、java 输出解析层填充；没有它解析结果会在 serde 边界被静默丢弃' },
    ],
    methodsTitle: '主要方法',
    methods: [
      { name: 'new(content)', params: '&str', returns: 'Self', desc: '构造：role=assistant、content 为字符串、finish_reason=Some("stop")' },
      { name: 'with_tool_calls(content, tool_calls)', params: '&str, Vec<ToolCall>', paramsLinks: { ToolCall: 'type-tool-call' }, returns: 'Self', desc: '带工具调用的构造：tool_calls 填上、finish_reason=None' },
      { name: 'content_str()', params: '无', returns: 'String', desc: 'content 取字符串（非 String 形态 to_string）' },
      { name: 'has_tool_calls()', params: '无', returns: 'bool', desc: 'tool_calls 非空判定' },
      { name: 'to_api_dict()', params: '无', returns: 'Value', desc: '转 OpenAI API 形态 dict：role/content + name（有则带）+ tool_calls（转 id/type/function 嵌套）+ usage_metadata（to_json）' },
    ],
  },

  {
    id: 'type-context-message-buffer',
    module: '内部类',
    name: 'ContextMessageBuffer（上下文消息缓冲）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/context/context_message_buffer.rs:31',
    summary: '上下文消息缓冲：max 上限 + 消息列表 + 历史尺寸（ModelContext.message_buffer）。',
    detail: '上下文消息缓冲（ModelContext.message_buffer）：\n'
      + '1. new：无上限空缓冲（plain Vec 语义）；\n'
      + '2. add_message / add_messages：执行 max_context_message_num 前截断；\n'
      + '3. from_history：历史跟踪（opt-in）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'max_buffer_size', type: 'Option<usize>', desc: '缓冲上限' },
      { name: 'context_messages', type: 'Vec<BaseMessage>', desc: '消息列表', typeLinks: { BaseMessage: 'type-base-message' } },
      { name: 'history_messages_size', type: 'usize', desc: '历史尺寸' },
    ],
  },

  {
    id: 'type-duplex-task-executor-registry',
    module: '内部类',
    name: 'DuplexTaskExecutorRegistry（任务执行器注册表）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/scheduler/duplex_task_executor.rs:73',
    summary: '任务执行器注册表：task_type → DuplexTaskExecutor。',
    detail: '任务执行器注册表（DuplexTaskScheduler.executor_registry）：\n'
      + '按 task_type 注册 / 查找任务执行器（register_executor 写入，执行管线按任务类型解析执行器）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'executors', type: 'RwLock<HashMap<String, Arc<dyn DuplexTaskExecutor>>>', desc: 'task_type → 执行器' },
    ],
  },

  {
    id: 'type-scheduler-session-registry',
    module: '内部类',
    name: 'SchedulerSessionRegistry（调度会话注册表）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/scheduler/scheduler_session_registry.rs:20',
    summary: '调度会话注册表：会话 id → 主会话 + 任务 id → task 级会话。',
    detail: '调度会话注册表（DuplexTaskScheduler.session_registry）：\n'
      + '1. sessions：会话 id → 主会话；\n'
      + '2. task_sessions：任务 id → task 级会话。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'sessions', type: 'RwLock<HashMap<String, Arc<TaskScopedAgentSessionApi>>>', desc: '主会话表', typeLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api' } },
      { name: 'task_sessions', type: 'RwLock<HashMap<String, Arc<TaskScopedAgentSessionApi>>>', desc: 'task 级会话表' },
    ],
  },

  {
    id: 'type-background-completion-pin-policy',
    module: '内部类',
    name: 'BackgroundCompletionPinPolicy（后台完成 pin 策略）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/scheduler/background_completion_pin_policy.rs:28',
    summary: '后台完成 pin 策略：运行任务快照 + 延迟释放 + 释放回调。',
    detail: '后台完成 pin 策略（DuplexTaskScheduler.pin_policy）：\n'
      + '1. running_tasks：运行中 taskId → 条目快照；\n'
      + '2. deferred_background_pin_releases：延迟释放表；\n'
      + '3. background_completion_pin_releaser：释放回调（按会话执行）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'task_manager', type: 'Arc<AsyncTaskManager>', desc: '任务管理器', typeLinks: { AsyncTaskManager: 'type-async-task-manager' } },
      { name: 'running_tasks', type: 'RunningTasksMap', typeLinks: { RunningTasksMap: 'type-running-tasks-map' }, desc: '运行中任务快照' },
      { name: 'deferred_background_pin_releases', type: 'RwLock<HashMap<String, u32>>', desc: '延迟释放表' },
      { name: 'background_completion_pin_releaser', type: 'RwLock<Option<Arc<dyn Fn(&TaskScopedAgentSessionApi) + Send + Sync>>>', desc: '释放回调' },
    ],
  },
  {
    id: 'type-agent-rail',
    module: '外部接口',
    name: 'AgentRail（agent rail trait）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:460',
    summary: 'Agent 执行轨道的可插拔拦截器协议：在 invoke、model、tool 的前后与异常节点运行成套 hook。',
    detail: 'AgentRail 定义一组可选的 Agent 生命周期 hook。它不替代 ReactLoop、模型或工具，也不会自行运行；注册到 BaseAgent / DuplexReActAgent 后，由 AgentCallbackManager 在对应 AgentCallbackEvent 到达时调用。Rust 通过 trait 默认空方法表达 Java 反射扫描“只注册被子类覆盖的方法”的语义。\n\n'
      + '八个有效 hook 分为三族：\n'
      + '1. invoke：before_invoke / after_invoke，inputs 通常为 InvokeInputs；\n'
      + '2. model：before_model_call / after_model_call / on_model_exception，inputs 通常为 ModelCallInputs；\n'
      + '3. tool：before_tool_call / after_tool_call / on_tool_exception，inputs 通常为 ToolCallInputs 或 ToolCallInputsWithMeta。\n'
      + 'AgentCallbackEvent 另有 BeforeTaskIteration / AfterTaskIteration，但 AgentRail 没有对应方法，fire_rail_event 对它们为 no-op。\n\n'
      + 'priority 缺省 50，数值越大越先运行；相同优先级保持注册顺序。tools() 可声明随 rail 一起安装的 ToolCard；init(agent) / uninit(agent) 分别处理注册与注销生命周期。注册顺序由 Agent 入口负责：init → 注册 tools → 存入 AgentCallbackManager。标准 ReActAgent 注销路径会从 Manager 移除 → uninit → 清理 tools；Duplex 的 shared rail 自动重配当前只按 key 移除回调记录，不调用 uninit，也不删除已迟注册的工具卡。Manager 自身只做存储和事件分发。\n\n'
      + '每个 hook 收到 AgentCallbackContext，可观察当前 Agent、事件、序列化 inputs、session、ModelContext、extra、异常、重试、force-finish 与 steering 状态。原生 trait 方法收到共享上下文；跨 JNI rail 对 inputs / extra / force-finish 的改动通过 rail_writeback 回到活动上下文。RailExecutor 在模型或工具正文外组织 before / after / on_exception，并消费 RetryRequest 或 ForceFinishRequest 来决定重试、跳过或结束。',
    detailLinks: {
      ReactLoop: 'type-react-loop',
      BaseAgent: 'type-base-agent',
      DuplexReActAgent: 'type-duplex-react-agent',
      AgentCallbackManager: 'type-agent-callback-manager',
      AgentCallbackEvent: 'type-agent-callback-event',
      InvokeInputs: 'type-invoke-inputs',
      ModelCallInputs: 'type-model-call-inputs',
      ToolCallInputs: 'type-tool-call-inputs',
      ToolCallInputsWithMeta: 'type-tool-call-inputs-with-meta',
      ToolCard: 'type-tool-card',
      AgentCallbackContext: 'type-agent-callback-context',
      ModelContext: 'type-model-context',
      RetryRequest: 'type-retry-request',
      ForceFinishRequest: 'type-force-finish-request',
    },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    methods: [
      { name: 'priority()', params: '无', returns: 'i32', desc: '执行优先级；缺省 50，数值越大越先触发' },
      { name: 'tools()', params: '无', returns: 'Vec<ToolCard>', desc: '声明随 rail 注册到 Agent 能力管理器的工具卡；缺省空列表', returnsLinks: { ToolCard: 'type-tool-card' } },
      { name: 'init(agent) / uninit(agent)', params: '&dyn AgentRef', paramsLinks: { AgentRef: 'type-agent-ref' }, returns: '()', desc: 'rail 注册和注销生命周期；缺省不执行操作' },
      { name: 'before_invoke(ctx) / after_invoke(ctx)', params: '&AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '()', desc: 'Agent 调用开始前与最终结果产生后的异步 hook；缺省空实现', descLinks: { InvokeInputs: 'type-invoke-inputs' } },
      { name: 'before_model_call(ctx) / after_model_call(ctx)', params: '&AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '()', desc: '每次模型调用前后的异步 hook；缺省空实现', descLinks: { ModelCallInputs: 'type-model-call-inputs' } },
      { name: 'on_model_exception(ctx)', params: '&AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '()', desc: '模型调用失败后的异步 hook；RailExecutor 随后检查是否存在 RetryRequest', descLinks: { RetryRequest: 'type-retry-request' } },
      { name: 'before_tool_call(ctx) / after_tool_call(ctx)', params: '&AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '()', desc: '单个工具调用前后的异步 hook；缺省空实现', descLinks: { ToolCallInputs: 'type-tool-call-inputs', ToolCallInputsWithMeta: 'type-tool-call-inputs-with-meta' } },
      { name: 'on_tool_exception(ctx)', params: '&AgentCallbackContext', paramsLinks: { AgentCallbackContext: 'type-agent-callback-context' }, returns: '()', desc: '工具调用失败后的异步 hook；可通过回写请求重试或终止', descLinks: { RetryRequest: 'type-retry-request', ForceFinishRequest: 'type-force-finish-request' } },
    ],
    methodsNote: 'AgentRail 与独立 AgentCallback 不同：rail 把多个语义化 hook、priority、tools 和 init/uninit 封装为一个整体；callback 注册时只绑定一个 AgentCallbackEvent。',
    methodsNoteLinks: { AgentCallbackEvent: 'type-agent-callback-event' },
    examples: [
      {
        text: 'AgentRail 是 trait，不能直接 new；调用方需要定义具体结构体及自己的构造函数，只覆盖关心的 hook，然后装箱为 Box<dyn AgentRail>。下面构造一个带业务标签和优先级的工具审计 Rail，并在已经由 Arc 共享的 DuplexReActAgent 上迟注册。注册会转移 rail 的所有权，此后每次工具调用前由 AgentCallbackManager 触发 before_tool_call。',
        links: {
          AgentRail: 'type-agent-rail',
          AgentCallbackContext: 'type-agent-callback-context',
          DuplexReActAgent: 'type-duplex-react-agent',
          register_rail_shared: 'fn-chain-register-rails',
          AgentCallbackManager: 'type-agent-callback-manager',
        },
        code: 'use async_trait::async_trait;\nuse openjiuwen_core::agents::rail::{\n    AgentCallbackContext, AgentRail,\n};\n\nstruct ToolAuditRail {\n    label: String,\n    order: i32,\n}\n\nimpl ToolAuditRail {\n    fn new(label: impl Into<String>, order: i32) -> Self {\n        Self {\n            label: label.into(),\n            order,\n        }\n    }\n}\n\n#[async_trait]\nimpl AgentRail for ToolAuditRail {\n    fn priority(&self) -> i32 {\n        self.order\n    }\n\n    async fn before_tool_call(\n        &self,\n        ctx: &AgentCallbackContext<\'_>,\n    ) {\n        println!("[{}] tool inputs = {}", self.label, ctx.inputs);\n    }\n}\n\nlet rail: Box<dyn AgentRail> = Box::new(\n    ToolAuditRail::new("business-audit", 80),\n);\n\nagent.register_rail_shared(rail).await?;',
      },
    ],
  },

  {
    id: 'type-event-inputs',
    module: '内部类',
    name: 'EventInputs（事件输入协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/single_agent/rail/mod.rs:93',
    summary: '事件输入标记 trait（Serialize）：InvokeInputs / ModelCallInputs / ToolCallInputs 三种实现。',
    detail: '事件输入标记 trait（Serialize）：\n'
      + '实现者：InvokeInputs / ModelCallInputs / ToolCallInputs（WithMeta 变体）。\n\n'
      + 'AgentCallbackContext.inputs 以 serde Value 序列化承载（跨边界保留 EventInputs 多态）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-tool-exposure-policy',
    module: '外部数据结构',
    name: 'ToolExposurePolicy（工具暴露策略）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/react/tool_exposure_policy.rs:25',
    summary: '前台工具暴露策略（ReactRuntimeConfig.foreground_tool_policy）。',
    detail: '前台工具暴露策略（ReactRuntimeConfig.foreground_tool_policy）：控制哪些工具在哪个阶段暴露给模型（前台 / 后台完成 / 委派进度等阶段维度）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-background-completion-policy',
    module: '内部数据结构',
    name: 'BackgroundCompletionPolicy（后台完成策略）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/react/background_completion_policy.rs:51',
    summary: '后台完成策略（ReactRuntimeConfig.background_completion_policy；Builder 构造）。',
    detail: '后台完成策略（ReactRuntimeConfig.background_completion_policy）：\n'
      + '后台任务完成时的行为策略（何时触发后台完成轮、占位符处理等），由 BackgroundCompletionPolicyBuilder 构造。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-stream-emitter',
    module: '内部类',
    name: 'StreamEmitter（流发射器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/stream_emitter.rs:184',
    summary: '流发射器：OutputSchema 的发送端（StreamWriter / StreamWriterManager 共享）。',
    detail: '流发射器（StreamWriter / StreamWriterManager 共享的发送端）：\n'
      + '把 OutputSchema 帧发往流的统一出口；写入器持有 Arc 共享。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-session-snapshot',
    module: '外部数据结构',
    name: 'SessionSnapshot（会话快照）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/store/checkpoint/mod.rs:200',
    summary: '会话快照：schema 版本 + 顺序消息列表（Checkpointer.save / recover 的载荷）。',
    detail: '会话快照（Checkpointer.save / recover 的载荷，jiuwen-va 使用）：\n'
      + '1. version：schema 版本（字段变更时递增，recover 拒绝不匹配版本；当前 VERSION=1）；\n'
      + '2. messages：顺序会话消息（user / assistant / tool）。\n\n'
      + 'from_messages：从消息构建快照。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'version', type: 'u32', desc: 'schema 版本（当前 1）' },
      { name: 'messages', type: 'Vec<BaseMessage>', desc: '顺序会话消息', typeLinks: { BaseMessage: 'type-base-message' } },
    ],
    methods: [
      { name: 'from_messages(messages)', params: '&[BaseMessage]', returns: 'Self', desc: '从消息构建快照' },
    ],
  },

  {
    id: 'type-assistant-message-chunk',
    module: '内部数据结构',
    name: 'AssistantMessageChunk（助手消息流块）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/models/chunk.rs:8',
    summary: '助手消息流式增量块（Model.stream 的元素）。',
    highlight: true,
    top: true,
    detail: '助手消息流式增量块（Model.stream 的流元素）：\n'
      + '流式输出按 chunk 增量产出，调用方经 add()/merge_chunks 汇总为 AssistantMessage。每个 SSE 增量一个 chunk，字段全为 Option——消费方按「字段非空」判断这一增量是什么（content 正文 / reasoning_content 推理 / tool_calls 工具调用 / usage_metadata 用量 / finish_reason 结束原因）。\n\n'
      + '合并契约（add，镜像 java merge）：content / reasoning_content 拼接；tool_calls 按 index 合并 delta（LLM 流把一次工具调用的 name/id/arguments 拆成多片带 index 的 delta，必须按槽合并而不是追加）；usage_metadata / finish_reason / parser_content / role / name / metadata 后者胜（finish_reason 与 usage 通常只在最后一个 chunk 上）。',
    detailLinks: { AssistantMessage: 'type-assistant-message', ToolCall: 'type-tool-call', UsageMetadata: 'type-usage-metadata', add: { id: 'type-assistant-message-chunk', method: 'add(other)' } },
    request: [],
    response: [],
    fields: [
      { name: 'content', type: 'Option<String>', desc: '正文增量（→ llm_output 帧）' },
      { name: 'reasoning_content', type: 'Option<String>', desc: '推理增量（→ llm_reasoning 帧；仅带推理能力的模型吐）' },
      { name: 'tool_calls', type: 'Option<Vec<ToolCall>>', typeLinks: { ToolCall: 'type-tool-call' }, desc: '工具调用增量（带 index 的 delta 片，按槽合并）' },
      { name: 'usage_metadata', type: 'Option<UsageMetadata>', typeLinks: { UsageMetadata: 'type-usage-metadata' }, desc: '用量（通常只在最后一个 chunk——add 聚合时后者覆盖前者、不累加；对照 content 的拼接与 tool_calls 的按 index 并槽）' },
      { name: 'finish_reason', type: 'Option<String>', desc: '结束原因（"stop" / "tool_calls" / "length" / "content_filter"，最后一个 SSE chunk 携带——没有它宿主无法判断流如何结束）——点跳下方四个值的下游含义', descLinks: { '下方四个值的下游含义': { id: 'type-assistant-message-chunk', ex: 'finish-reason-detail' } } },
      { name: 'prompt_token_ids / completion_token_ids', type: 'Option<Vec<u32>>', desc: '提示/补全 token id（透传字段）——点跳下方详解', descLinks: { '下方详解': { id: 'type-assistant-message-chunk', ex: 'token-ids-detail' } } },
      { name: 'logprobs', type: 'Option<Value>', desc: '对数概率（透传）' },
      { name: 'role / name / metadata', type: 'Option<String> / Option<String> / Option<Value>', desc: '继承自 AssistantMessage 的透传字段（流式 chunk 通常缺省；serde skip_serializing_if None）', descLinks: { AssistantMessage: 'type-assistant-message' } },
      { name: 'parser_content', type: 'Option<Value>', desc: '输出解析器回填槽（java 输出解析层填充；add 后者胜）' },
    ],
    methodsTitle: '主要方法',
    methods: [
      { name: 'empty()', params: '无', returns: 'Self', desc: '全 None 空块（聚合起点）' },
      { name: 'add(other)', params: '&AssistantMessageChunk', returns: '()', desc: '聚合另一个 chunk 进自身：content/reasoning 拼接；tool_calls 按 index 合并 delta（不足的槽位补空 ToolCall 再按字段填）；usage/finish_reason/parser_content/role/name/metadata 后者胜' },
      { name: 'merge_chunks(chunks)', params: '&[AssistantMessageChunk]', returns: 'Self', desc: '（自由函数，:176）批量聚合——支持 chunk + chunk 语法，内部循环 add' },
    ],
    examplesTitle: '详解',
    examples: [
      {
        exId: 'finish-reason-detail',
        text: 'finish_reason 四个值的下游含义（OpenAI 兼容流式 API 的标准枚举——描述「模型为什么停止生成」）：\n**stop**：自然说完（命中 stop token）→ 回合正常收尾、结果完整；\n**tool_calls**：模型决定调用工具、文本生成到此为止 → react 循环进入工具执行阶段（关键分叉）；\n**length**：达到 max_tokens 上限被截断 → 内容不完整，需截断提示/继续策略，不能当完整回答；\n**content_filter**：被安全过滤器拦截 → 走拦截处理，不能正常呈现。\n\n没有这个字段，消费方只能看到文本流结束、不知道为什么结束。rust 兜底：inference_affinity_client.resolve_finish_reason——供应商没吐 finish_reason 但带了 tool_calls 时推断为 "tool_calls"，保证工具分叉永远可识别。',
        code: '// 四个值 → 下游处理\n// stop           → 自然收尾（结果完整）\n// tool_calls     → 进入工具执行阶段\n// length         → max_tokens 截断（内容不完整）\n// content_filter → 安全拦截（中止呈现）\n\n// rust 兜底（inference_affinity_client.rs:129-132）\nfn resolve_finish_reason(finish_reason: Option<&str>, tool_calls: &[ToolCall]) -> String {\n    if let Some(fr) = finish_reason { return fr.to_string(); }\n    if !tool_calls.is_empty() { return "tool_calls".to_string(); }  // 推断\n    String::new()\n}',
      },
      {
        exId: 'token-ids-detail',
        text: 'prompt_token_ids / completion_token_ids（及 logprobs）——纯透传字段：\n**用途**：① 与 logprobs 对齐——每个对数概率条目对应一个 token，token id 是条目的对齐键；② 精确计费/审计——token id 能精确还原分词，比事后按文本重新切词准；③ 调试/研究——直接观察模型吐出的 token 序列。\n**本仓处理**：serde #[serde(default)] 透传——供应商吐了就过境（JNI/JSON）不丢、不吐就是 None；add() 聚合时不碰这三个字段（不合并、不覆盖），它们只活在原始 chunk 上，供下游（Java 宿主 / 监控层）精确对账使用。',
        code: '// 透传约定：原始 chunk 上存在、聚合结果不保留\n#[serde(default)]\npub prompt_token_ids: Option<Vec<u32>>,\n#[serde(default)]\npub completion_token_ids: Option<Vec<u32>>,\n#[serde(default)]\npub logprobs: Option<serde_json::Value>,\n\n// add() 合并清单：content/reasoning 拼接、tool_calls 按 index 并槽、\n//   usage/finish_reason/parser_content/role/name/metadata 后者覆盖——\n//   唯独不碰 prompt_token_ids / completion_token_ids / logprobs',
      },
    ],
  },
{
    id: 'type-event',
    module: '外部数据结构',
    name: 'Event（事件基座）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/schema/event.rs:16',
    summary: '控制器事件基座：event_type + event_id + metadata（InputEvent 等 flatten 内嵌）。',
    highlight: true,
    top: 4,
    detail: '控制器事件基座（jiuwen-va 22 文件引用）：\n'
      + '1. event_type：事件类型；event_id：事件 id（Uuid 生成）；\n'
      + '2. metadata：附加元数据（可选）。\n\n'
      + 'InputEvent 等具体事件 flatten 内嵌本基座。',
    detailLinks: { InputEvent: 'type-input-event', EventType: 'type-event-type' },
    request: [],
    response: [],
    fields: [
      { name: 'event_type', type: 'EventType', typeLinks: { EventType: 'type-event-type' }, desc: '事件类型' },
      { name: 'event_id', type: 'String', desc: '事件 id（Uuid）' },
      { name: 'metadata', type: 'Option<serde_json::Value>', desc: '附加元数据' },
    ],
    methods: [
      { name: 'new(event_type)', params: 'EventType', returns: 'Self', desc: '构造（event_id 自动生成）' },
    ],
  },

  {
    id: 'type-controller-event',
    module: '内部数据结构',
    name: 'ControllerEvent（控制器事件）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/schema/event.rs:201',
    summary: '控制器事件枚举：Input / TaskInteraction / TaskCompletion / TaskFailed / FollowUp。',
    detail: '控制器事件枚举（EventHandlerInput.event）：\n'
      + '五个变体：Input(InputEvent) / TaskInteraction / TaskCompletion / TaskFailed / FollowUp。\n\n'
      + 'event_type()：取具体变体的事件类型。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'Input', type: 'InputEvent', desc: '输入事件', typeLinks: { InputEvent: 'type-input-event' } },
      { name: 'TaskInteraction / TaskCompletion / TaskFailed / FollowUp', type: '对应事件类型', typeLinks: { TaskInteractionEvent: { id: 'type-task-events', def: 'TaskInteractionEvent' }, TaskCompletionEvent: { id: 'type-task-events', def: 'TaskCompletionEvent' }, TaskFailedEvent: { id: 'type-task-events', def: 'TaskFailedEvent' }, FollowUpEvent: { id: 'type-task-events', def: 'FollowUpEvent' } }, desc: '任务交互 / 完成 / 失败 / 追问' },
    ],
  },

  {
    id: 'type-model-request-config',
    module: '外部数据结构',
    name: 'ModelRequestConfig（模型请求配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/models/model_request_config.rs:147',
    summary: '模型请求配置：model + temperature / top_p / max_tokens / stop / user / seed + 扩展字段。',
    detail: '模型请求配置（Model 的请求参数，jiuwen-va 直接构造）：\n'
      + '1. model_name（serde alias "model"）：模型名；\n'
      + '2. temperature / top_p / max_tokens / stop：采样参数；\n'
      + '3. user / seed：OpenAI 用户标识与采样种子；\n'
      + '4. 额外 provider 专属参数（flatten 捕获未命名 JSON key）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'model_name', type: 'String', desc: '模型名（alias "model"）' },
      { name: 'temperature / top_p', type: 'f64', desc: '采样参数（缺省值）' },
      { name: 'max_tokens / stop', type: 'Option<u32> / Option<String>', desc: '长度与停止词' },
      { name: 'user / seed', type: 'Option<String> / Option<u32>', desc: '用户标识 / 采样种子' },
    ],
  },

  {
    id: 'type-model-client-config',
    module: '外部数据结构',
    name: 'ModelClientConfig（模型 client 配置）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/models/model_request_config.rs:41',
    summary: '模型连接层配置：用 provider 选择 ModelClientFactory，并携带 endpoint、凭据、超时、TLS、HTTP headers 与连接扩展字段。',
    detail: 'ModelClientConfig 描述“怎样连接模型服务”，是 Model::new 与 create_model_client 的连接层入参；它不描述 temperature、top_p、max_tokens 或模型名，这些请求级参数属于 ModelRequestConfig。Model::new 保存两份配置，并根据 client_provider 从进程级 ModelClientFactory 注册表创建 BaseModelClient。构造 client 通常只建立 HTTP client，不会立即向模型服务发请求。\n\n'
      + 'provider 分发以工厂注册表为准：先精确匹配 client_provider，再做不区分大小写匹配。默认注册 OpenAI、OpenRouter、SiliconFlow、DeepSeek、DashScope、intelli_router、InferenceAffinity / inference_affinity 和 DashScopeMultimodal；前六个使用 OpenAI-compatible chat client，InferenceAffinity 使用 vLLM 风格 client，DashScopeMultimodal 使用多模态 client。宿主还可用 register_factory 注册新 provider 或以相同 canonical 名称覆盖内置工厂。找不到工厂时 create_model_client 返回 ModelProviderInvalid。\n\n'
      + 'validate_provider() 与工厂查找不是同一件事。它只把七个 ProviderType 名称按大小写不敏感方式解析成枚举：OpenAI、OpenRouter、SiliconFlow、DashScope、DeepSeek、InferenceAffinity、intelli_router。它不会查询动态注册表，因此对自定义 provider、inference_affinity 别名或 DashScopeMultimodal 可能返回错误，即使 create_model_client 实际能够创建。判断可创建性应以 has_factory / create_model_client 为准。\n\n'
      + '连接校验由具体工厂执行，而不是 ModelClientConfig::new：OpenAI-compatible 与 DashScope 要求 api_key 和 api_base 非空；InferenceAffinity 只要求 api_base，允许无鉴权；Custom/宿主工厂可以定义自己的约束。new 本身接受空字符串，也不解析 URL，所以错误通常在 Model::new 创建具体 client 时暴露。\n\n'
      + 'TLS 行为：verify_ssl=false 是当前默认值，对 HTTPS 会启用 accept-invalid-certs；生产环境应显式设为 true。verify_ssl=true 时使用系统根证书，并在 ssl_cert 指向通过 SAFE_CERT_DIR 校验且可读取的 PEM 时追加自定义根证书；非 HTTPS endpoint 不应用 TLS 配置。ssl_cert 不是证书正文，而是本地文件路径。\n\n'
      + 'headers 建议是 JSON object。内置 HTTP client 只发送其中 value 为字符串的键值；非 object 或非字符串值会被忽略。OpenAI-compatible client 还会自行添加 Authorization: Bearer <api_key> 与 Content-Type。extra_fields 通过 serde flatten 把未知连接字段保留在 JSON 顶层，方便跨边界和自定义工厂读取；当前内置 HTTP client 不解释 proxy_url、region 等任意 extra_fields。\n\n'
      + 'timeout 默认 60 秒，不同 client 的细节略有差异：OpenAI-compatible 转为整数秒，InferenceAffinity 至少使用 1 秒，Custom function client 转为毫秒，DashScope 多模态 client 使用不低于 30 秒的 client timeout。max_retries 默认 3，但当前内置 client 没有读取它，也没有通用自动重试循环；它目前主要是协议兼容/自定义工厂可用字段。\n\n'
      + 'serde 与安全边界：client_id、client_provider、api_key、api_base 在直接反序列化时必填；其余字段缺失时使用默认值。字段名均为 snake_case，unknown keys 进入 extra_fields。该类型派生 Debug、Clone、Serialize、Deserialize，api_key、Authorization header 及 extra_fields 中的密钥不会自动脱敏，禁止直接记录完整配置。',
    detailLinks: {
      Model: 'type-model',
      'Model::new': { id: 'type-model', method: 'new(model_client_config, model_config)' },
      create_model_client: 'fn-model-client-factory',
      ModelRequestConfig: 'type-model-request-config',
      ModelClientFactory: 'type-model-client-factory',
      BaseModelClient: 'type-base-model-client',
      register_factory: { id: 'fn-model-client-factory', method: 'register_factory(factory)' },
      ProviderType: { id: 'type-model-client-config', def: 'ProviderType（内置 provider 枚举）' },
      has_factory: { id: 'type-model-client-config', def: '工厂解析与具体 client' },
      ModelProviderInvalid: 'type-base-error',
      ReActAgentConfig: 'type-react-agent-config',
    },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'client_id', type: 'String', desc: 'client 实例标识；new() 生成带连字符的 UUID v4。普通内置 HTTP client 不依赖它；provider="Custom" 时必须匹配 register_custom_model 登记的 handler id' },
      { name: 'client_provider', type: 'String', desc: 'ModelClientFactory 查找键；精确匹配优先，再大小写不敏感匹配。new 原样保存，不校验或规范化', descLinks: { ModelClientFactory: 'type-model-client-factory' } },
      { name: 'api_key', type: 'String', desc: '服务鉴权密钥。OpenAI-compatible / DashScope 构造时要求非空并用于 Bearer header；InferenceAffinity 可为空。序列化与 Debug 不脱敏' },
      { name: 'api_base', type: 'String', desc: '服务基础 endpoint。内置网络 client 均要求非空；OpenAI-compatible 会追加 /chat/completions，建议不要以 / 结尾以免形成双斜杠' },
      { name: 'timeout', type: 'f64', desc: '请求/client timeout 秒数，缺失时默认 60.0；没有统一正数校验，各 client 的取整和下限行为不同' },
      { name: 'max_retries', type: 'u32', desc: '重试次数兼容字段，缺失时默认 3；当前内置 ModelClient 未消费，不会自动产生三次重试' },
      { name: 'verify_ssl', type: 'bool', desc: 'HTTPS 证书是否严格校验，缺失时默认 false；false 会接受无效证书，生产配置应显式设为 true' },
      { name: 'ssl_cert', type: 'Option<String>', desc: '额外 CA PEM 文件路径，默认 None；仅 HTTPS + verify_ssl=true 时尝试使用，并受 SAFE_CERT_DIR 路径约束' },
      { name: 'headers', type: 'Option<serde_json::Value>', desc: '自定义 HTTP headers，默认 None；建议 object<string,string>。内置 HTTP client 忽略非 object 及非字符串 value' },
      { name: 'extra_fields', type: 'Option<serde_json::Value>', desc: 'flatten 的未知连接字段集合，new 时为 None；序列化不会出现 extra_fields 包装层。内置 client 当前不解释，自定义工厂可读取' },
    ],
    methods: [
      { name: 'new(provider, api_key, api_base)', params: '&str, &str, &str', returns: 'Self', desc: '生成随机 client_id，原样保存三个参数，并采用 timeout=60、max_retries=3、verify_ssl=false，其余可选字段 None；不校验 provider、凭据或 URL' },
      { name: 'with_verify_ssl(verify)', params: 'bool', returns: 'Self', desc: '消费并返回 Self 的链式 setter；只更新 verify_ssl，不检查 api_base scheme 或证书路径' },
      { name: 'with_headers(headers)', params: 'serde_json::Value', returns: 'Self', desc: '消费并返回 Self 的链式 setter；原样设置 Some(headers)，不要求 object<string,string>' },
      { name: 'validate_provider()', params: '无', returns: 'Result<ProviderType, BaseError>', returnsLinks: { ProviderType: { id: 'type-model-client-config', def: 'ProviderType（内置 provider 枚举）' }, BaseError: 'type-base-error' }, desc: '按大小写不敏感方式解析七个内置枚举名；不查询 ModelClientFactory 注册表，也不校验 api_key、api_base、TLS 或 timeout' },
    ],
    methodsNote: 'ModelClientConfig 没有 Default 和统一 validate()。需要完整验证时，应把它连同 ModelRequestConfig 交给 Model::new / create_model_client，让选中的具体工厂执行校验；只调用 validate_provider() 不足以证明配置可用。',
    methodsNoteLinks: { ModelRequestConfig: 'type-model-request-config', 'Model::new': { id: 'type-model', method: 'new(model_client_config, model_config)' }, create_model_client: 'fn-model-client-factory' },
    defsTitle: 'Provider、工厂与连接行为',
    defs: [
      {
        name: 'ProviderType（内置 provider 枚举）',
        path: 'crates/openjiuwen-core/src/models/model_request_config.rs:9',
        desc: 'validate_provider 的返回类型。serde 名称通常为 PascalCase；IntelliRouter 的 Display / as_str 特例为 intelli_router。工厂注册表还支持该枚举以外的别名和自定义名称。',
        code: 'OpenAI\nOpenRouter\nSiliconFlow\nDashScope\nDeepSeek\nInferenceAffinity\nIntelliRouter  → as_str() = "intelli_router"',
      },
      {
        name: '工厂解析与具体 client',
        path: 'crates/openjiuwen-core/src/models/model_clients/client.rs:388',
        desc: 'provider 名称决定实现类型；配置内容随后由选中的 factory clone 给具体 client。',
        descLinks: { provider: 'type-model-client-factory', factory: 'type-model-client-factory', client: 'type-base-model-client' },
        code: 'client_provider\n  → 精确查 ModelClientFactory\n  → 未命中则大小写不敏感查找\n  → factory.create(ModelRequestConfig, ModelClientConfig)\n  → Box<dyn BaseModelClient>\n\nOpenAI / OpenRouter / SiliconFlow / DeepSeek / DashScope / intelli_router\n  → OpenAI-compatible chat client\nInferenceAffinity / inference_affinity\n  → InferenceAffinity client\nDashScopeMultimodal\n  → DashScope multimodal client\nCustom（调用 register_custom_model 后）\n  → 已注册的 FunctionModelClient handler',
      },
      {
        name: '默认值与必填字段',
        path: 'crates/openjiuwen-core/src/models/model_request_config.rs:74',
        desc: 'new 会生成四个直接反序列化必填字段中的 client_id；从 JSON 构造时调用方必须自己提供这四项。',
        code: '直接 JSON 必填：\n  client_id / client_provider / api_key / api_base\n\n缺失时默认：\n  timeout      = 60.0\n  max_retries  = 3\n  verify_ssl   = false\n  ssl_cert     = None\n  headers      = None\n  extra_fields = None（new 路径）',
      },
      {
        name: 'TLS 应用规则',
        path: 'crates/openjiuwen-core/src/common/security.rs:129',
        desc: 'ssl_cert 只在严格校验分支尝试追加；路径无效、越出 SAFE_CERT_DIR、读取失败或 PEM 无效时不会加入自定义根证书。',
        code: 'api_base 不是 https → 不修改 HTTP client TLS\nhttps + verify_ssl=false → 接受无效证书\nhttps + verify_ssl=true + ssl_cert=None → 系统根证书\nhttps + verify_ssl=true + 有效 ssl_cert → 系统根 + 自定义根证书',
      },
      {
        name: 'headers 与 extra_fields 的 JSON 形态',
        path: 'crates/openjiuwen-core/src/models/model_request_config.rs:54',
        desc: 'headers 是有名字段；其他未知键由 extra_fields 捕获并在再次序列化时保持顶层形态。',
        code: '{\n  "client_id": "...",\n  "client_provider": "OpenAI",\n  "api_key": "...",\n  "api_base": "https://api.example.com/v1",\n  "headers": {"X-Trace": "agent-1"},\n  "proxy_url": "http://proxy:8080",  // extra_fields\n  "region": "cn-east-1"              // extra_fields\n}\n\n// 不会序列化为："extra_fields": {...}',
      },
    ],
    examples: [
      {
        text: '推荐通过链式方法显式开启 TLS 校验，并使用 object<string,string> 设置 header；再与 ModelRequestConfig 一起交给 Model::new 完成 provider 查找及具体校验。Model::new 不会在这里发起模型请求。',
        links: { Model: 'type-model', ModelRequestConfig: 'type-model-request-config', BaseModelClient: 'type-base-model-client' },
        code: 'use openjiuwen_core::models::{\n    Model, ModelClientConfig, ModelRequestConfig,\n};\nuse serde_json::json;\n\nlet client_config = ModelClientConfig::new(\n    "OpenAI",\n    "${API_KEY}",\n    "https://api.example.com/v1",\n)\n.with_verify_ssl(true)\n.with_headers(json!({\n    "X-Trace-Source": "travel-agent"\n}));\n\nlet request_config = ModelRequestConfig::new("your-model");\nlet model = Model::new(client_config, Some(request_config))?;',
      },
      {
        text: '反序列化 provider 专属连接字段时，headers 进入专用字段，未声明的 proxy_url / region 进入 flatten 的 extra_fields；这只保证配置不丢失，不表示内置 client 会自动启用代理。',
        links: { ModelClientConfig: 'type-model-client-config' },
        code: 'use openjiuwen_core::models::ModelClientConfig;\nuse serde_json::json;\n\nlet config: ModelClientConfig = serde_json::from_value(json!({\n    "client_id": "client-1",\n    "client_provider": "OpenAI",\n    "api_key": "${API_KEY}",\n    "api_base": "https://api.example.com/v1",\n    "timeout": 90.0,\n    "verify_ssl": true,\n    "headers": {"X-Tenant": "tenant-a"},\n    "proxy_url": "http://proxy.internal:8080",\n    "region": "cn-east-1"\n}))?;\n\nassert!(config.headers.is_some());\nassert_eq!(config.extra_fields.as_ref().unwrap()["region"], "cn-east-1");',
      },
    ],
  },

  {
    id: 'type-base-model-client',
    module: '内部类',
    name: 'BaseModelClient（模型 client 协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/models/model_clients/client.rs:146',
    summary: '模型 client trait：invoke / stream 的底层实现协议（Model 代理目标）。',
    detail: '模型 client 协议（Model.client 的 trait object）：\n'
      + 'invoke / stream 的底层实现（按 provider 有不同的实现；Model 统一代理）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-duplex-task-executor',
    module: '内部类',
    name: 'DuplexTaskExecutor（任务执行器协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/scheduler/duplex_task_executor.rs:40',
    summary: '任务执行器 trait：DuplexTaskExecutorRegistry 的元素。',
    detail: '任务执行器协议（DuplexTaskExecutorRegistry 的元素）：\n'
      + '按 task_type 注册、按任务执行（ReActTaskExecutor 是主要实现）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-react-task-executor',
    module: '内部类',
    name: 'ReActTaskExecutor（ReAct 任务执行器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/duplexagent/react/react_task_executor.rs:80',
    summary: 'task_type="react" 的 DuplexTaskExecutor：把调度器 Task 转换成带 task scope 的 ReactLoop 执行，并消费 MCP 异步进度与完成回流。',
    detail: 'ReActTaskExecutor 是 DuplexTaskScheduler 为 task_type="react" 选择的执行器。它不实现模型—工具算法，也不直接管理 Task 生命周期；它负责在 TaskExecutePipeline 与 ReactLoop 之间适配 Task、session 和运行上下文。\n\n'
      + 'execute_ability(task_id, session) 的流程：\n'
      + '1. 从 AsyncTaskManager 查询 Task，提取 inputs 中包含 query 的用户输入；Task 不存在或输入结构非法时返回错误；\n'
      + '2. 从 llm_pending_task_registry 取出 matcher/LLM 并行协调阶段保存的 pending 结果；\n'
      + '3. 绑定 task-local 的 task_id、TaskScopedAgentSessionApi、ua_turn_seq、后台完成轮标记、远程 delegation/MCP 进度和 deferred A2A 信息；\n'
      + '4. 将 owner_agent 的 Weak 回引升级为 DuplexHostAgent，从宿主取得共享 AbilityManager、AgentRef 和 agent tag；宿主已释放时任务失败；\n'
      + '5. 无 pending 时调用 ReactLoop.run；有 pending 时调用 ReactLoop.run_from_pending，复用已经完成的第一次模型规划；\n'
      + '6. 对后台 delegation、远程进度和 MCP 异步进度执行各自的完成/失败 settle 与生命周期处理，并在 finally 清除 deferred A2A task id；\n'
      + '7. 把最终 Value 包装为 last_chunk=true 的 task_completion ControllerOutputChunk。若正文已经通过 llm_output 流式发送，完成块通常省略重复 output；input_required、错误、force finish 或未流式发送时仍保留正文。\n\n'
      + '外层 TaskExecutePipeline 才负责把 Task 标记为 Working / Completed / Failed、给 chunk 盖上 task_id、写入 task 级 stream、发布生命周期事件以及执行后台 checkpoint。\n\n'
      + 'MCP 异步进度专项链路：合成进度 InputEvent 入队后，由本执行器执行身份判定（is_mcp_async_task_progress_task）、阶段绑定（read_progress_stage → rrc）、载荷读取（read_progress_payload；缺失时按 mcp_task_id 从 McpAsyncTaskProgressHolder::peek 兜底回捞）、MCP handoff 后台轮判定、终态标记，以及按 a2a_task_id 把 react 结果 settle 回 deferred 槽。完整步骤见下方详解。',
    detailLinks: {
      DuplexTaskScheduler: 'type-duplex-task-scheduler',
      TaskExecutePipeline: 'type-task-execute-pipeline',
      ReactLoop: 'type-react-loop',
      AsyncTaskManager: 'type-async-task-manager',
      Task: 'type-task',
      TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api',
      DuplexHostAgent: 'type-duplex-host-agent',
      AgentRef: 'type-agent-ref',
      DuplexTaskExecutor: 'type-duplex-task-executor',
      InputEvent: 'type-input-event',
      McpAsyncTaskProgressPayload: 'type-mcp-async-task-progress-payload',
      McpAsyncTaskProgressHolder: 'type-mcp-async-task-progress-holder',
    },
    fresh: true,
    reviewed: true,
    request: [],
    response: [],
    fields: [
      { name: 'react_loop', type: 'Arc<ReactLoop>', typeLinks: { ReactLoop: 'type-react-loop' }, desc: 'react 循环（任务执行主体，:82）' },
      { name: 'owner_agent', type: 'Weak<dyn DuplexHostAgent>', typeLinks: { DuplexHostAgent: 'type-duplex-host-agent' }, desc: '宿主 agent 弱回引（Arc 环打破；执行时 upgrade，宿主已亡则任务报错，:90）' },
      { name: 'task_manager', type: 'Arc<AsyncTaskManager>', typeLinks: { AsyncTaskManager: 'type-async-task-manager' }, desc: '异步任务管理器（按 task_id 查任务，:92）' },
      { name: 'context_engine', type: 'Arc<Mutex<ContextEngine>>', typeLinks: { ContextEngine: 'type-context-engine' }, desc: '上下文引擎（:93）' },
      { name: 'TASK_TYPE', type: '"react"', desc: '关联常量：本执行器处理的任务类型（Java TASK_TYPE 镜像）' },
    ],
    methodsTitle: '主要方法',
    methods: [
      { name: 'new(deps, react_loop, owner_agent)', params: 'TaskExecutorDependencies, Arc<ReactLoop>, Arc<dyn DuplexHostAgent>', paramsLinks: { ReactLoop: 'type-react-loop', DuplexHostAgent: 'type-duplex-host-agent' }, returns: 'Self', desc: '构造：只取 deps 的 task_manager / context_engine（ability_manager 由宿主 agent 提供，遮蔽 deps 同 Java）；强引用 downgrade 成 Weak（:105）' },
      { name: 'execute_ability(task_id, session)', params: '&str, Arc<TaskScopedAgentSessionApi>', paramsLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api' }, returns: 'Result<Vec<ControllerOutputChunk>, String>', returnsLinks: { ControllerOutputChunk: 'type-controller-output-chunk' }, desc: '执行入口（固有方法）：查任务 → extract_task_inputs → llm_pending_task_registry::take → 宿主解析 ability_manager → 跑 react 循环（MCP 进度消费链见下方详解，:121）' },
    ],
    methodsGroups: [
      {
        title: 'DuplexTaskExecutor trait 实现（5）',
        rows: [
          { name: 'execute_ability(task_id, session)', params: '&str, Arc<TaskScopedAgentSessionApi>', paramsLinks: { TaskScopedAgentSessionApi: 'type-task-scoped-agent-session-api' }, returns: 'Result<Vec<ControllerOutputChunk>, String>', returnsLinks: { ControllerOutputChunk: 'type-controller-output-chunk' }, desc: '委托固有方法（非递归——固有方法优先于 trait 方法，:796）' },
          { name: 'can_pause(task_id, session_id)', params: '&str, &str', returns: 'PauseCheckResult', desc: 'PauseCheckResult(false, "react task cannot be paused")（:806）' },
          { name: 'pause(task_id, session_id)', params: '&str, &str', returns: 'bool', desc: 'false——react 任务不可暂停（:812）' },
          { name: 'can_cancel(task_id, session_id)', params: '&str, &str', returns: 'CancelCheckResult', desc: 'CancelCheckResult(true, "")——react 任务恒可取消（:817）' },
          { name: 'cancel(task_id, session_id)', params: '&str, &str', returns: 'bool', desc: 'true（:820）' },
        ],
      },
    ],
    examplesTitle: '详解',
    examples: [
      {
        exId: 'rte-mcp-consume',
        text: 'MCP 进度消费链详解（字段作用见 McpAsyncTaskProgressPayload 页「字段下游作用」）：\n**① 身份与阶段**：is_mcp_async_task_progress_task 判定事件身份 → read_progress_stage 绑定阶段进 rrc（input_required 走输入回填、终态走 settle 收口）；\n**② 载荷读取 + holder 兜底**：read_progress_payload 取 metadata 精简载荷，取不到时按 mcp_task_id 从 McpAsyncTaskProgressHolder::peek 回捞完整 payload；\n**③ MCP handoff 后台轮判定**（is_mcp_async_handoff_background_task，:732）：任务 metadata 带 mcp_task_id 即 MCP handoff 派生——本轮只发 UI，settle 槽由 MCP 进度完成；\n**④ 终态标记**（mark_mcp_progress_terminal_if_needed，:746）：终态 continue_react 轮后标任务生命周期终态；\n**⑤ settle 回流**（read_deferred_a2a_task_id :600 + settle_deferred_a2a_handoff :619）：读 a2a_task_id，按当前 A2A 任务号把 react 结果 settle 回 deferred 槽——完成沿正确流回 SA。',
        links: { McpAsyncTaskProgressHolder: 'type-mcp-async-task-progress-holder', McpAsyncTaskProgressPayload: 'type-mcp-async-task-progress-payload', InFlightDelegationKeys: 'type-in-flight-delegation-keys', settle_deferred_a2a_handoff: { id: 'type-react-task-executor', ex: 'rte-settle' } },
        code: '// ① 身份与阶段\nlet mcp_async_progress = McpAsyncTaskProgressPayload::is_mcp_async_task_progress_task(&task);\nrrc::bind_remote_delegation_progress_stage(Some(\n    &McpAsyncTaskProgressPayload::read_progress_stage(&task),\n));\n// ② 载荷读取 + holder 兜底\nlet mut mcp_progress_payload = McpAsyncTaskProgressPayload::read_progress_payload(&task);\nif mcp_progress_payload.is_none() {\n    if let Some(mcp_task_id) = McpAsyncTaskProgressPayload::read_mcp_task_id(&task) {\n        mcp_progress_payload = McpAsyncTaskProgressHolder::peek(&mcp_task_id);\n    }\n}\nrrc::bind_mcp_async_task_progress_payload(mcp_progress_payload.clone());\n\n// ③ MCP handoff 后台轮判定（:732）\nfn is_mcp_async_handoff_background_task(task: &Task) -> bool {\n    task.metadata.as_ref().and_then(Value::as_object)\n        .and_then(|m| m.get(InFlightDelegationKeys::METADATA_EVENT_MCP_TASK_ID))\n        .and_then(value_to_string)\n        .map(|s| !s.trim().is_empty()).unwrap_or(false)\n}\n\n// ④ 终态标记（:746）\nfn mark_mcp_progress_terminal_if_needed(payload: Option<&McpAsyncTaskProgressPayload>) {\n    let Some(payload) = payload else { return };\n    // …按 mcp_task_id 标任务生命周期终态\n}\n\n// ⑤ settle 回流（:600 / :619）\nfn read_deferred_a2a_task_id(task: &Task) -> Option<String> {\n    let metadata = task.metadata.as_ref().and_then(Value::as_object)?;\n    if let Some(v) = metadata.get(InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID) {\n        if let Some(s) = value_to_string(v).filter(|s| !s.trim().is_empty()) { return Some(s); }\n    }\n    if let Some(v) = metadata.get(InFlightDelegationKeys::METADATA_EVENT_A2A_TASK_ID) {\n        if let Some(s) = value_to_string(v).filter(|s| !s.trim().is_empty()) { return Some(s); }\n    }\n    None\n}\n// settle_deferred_a2a_handoff(task, result)：按 a2a 任务号把 react 结果 settle 回 deferred 槽（展开见下一框）',
      },
      {
        exId: 'rte-settle',
        links: { deferred_a2a_settle: 'type-deferred-a2a-handoff-settle', METADATA_EVENT_DEFERRED_A2A_TASK_ID: 'type-in-flight-delegation-keys' },
        text: 'settle_deferred_a2a_handoff 详解（:619-718）\n**① 取槽**：metadata 的 METADATA_EVENT_DEFERRED_A2A_TASK_ID（非空才继续——只有登记了 deferred 槽的任务才 settle；注意 read_deferred_a2a_task_id 有 DEFERRED → A2A 两级回退，而 settle 入口只认 DEFERRED 键）；\n**② 组装 settle map**：result 为对象则逐键复制；\n**③ MCP 长挂跳过判定**（should_skip_mcp_long_hang_background_settle）：任务带 mcp_task_id（MCP handoff 派生）且槽仍开且结果不是 mid-flight delegation_progress → 跳过（MCP 进度自己 settle、本轮只发 UI）；若是 delegation_progress 仍需 settle 并 rearm 槽（barge 取代的 notify 要送达 SA）；\n**④ result_type 兜底**：空 → "answer"；background_delegation_handoff → "answer" 归一；\n**⑤ output 选择**：优先非空 output → 回退 response → 兜底文案 "后台委派结果已同步"（绝不从原始 search tool JSON 现造）；\n**⑥ deferred_a2a_settle::complete(a2a_task_id, settle)**：完成 deferred 槽，等待方（宿主流的 deferred settle）收到结果。',
        code: 'fn settle_deferred_a2a_handoff(task: &Task, result: &Value) {\n    let Some(metadata) = task.metadata.as_ref().and_then(Value::as_object) else { return };\n    let Some(a2a_task_id) = metadata.get(METADATA_EVENT_DEFERRED_A2A_TASK_ID) else { return };\n    let Some(a2a_task_id_str) = value_to_string(a2a_task_id).filter(|s| !s.trim().is_empty()) else { return };\n\n    let mut settle = Map::new();\n    if let Value::Object(map) = result {\n        for (k, v) in map { settle.insert(k.clone(), v.clone()); }\n    }\n    // ③ MCP 长挂跳过：MCP handoff 派生 + 槽开 + 非 delegation_progress → 本轮只发 UI\n    if should_skip_mcp_long_hang_background_settle(task, &a2a_task_id_str, settle.get("result_type")) {\n        log::info!("[DEFERRED-SETTLE] skip background complete; MCP long-hang owns a2aTaskId={}", a2a_task_id_str);\n        return;\n    }\n    // ④ result_type 兜底\n    if settle.get("result_type").and_then(|v| value_to_string(v).map(|s| s.trim().is_empty())).unwrap_or(true) {\n        settle.insert("result_type".to_string(), Value::String("answer".to_string()));\n    }\n    if "background_delegation_handoff".eq_ignore_ascii_case(settle.get("result_type").and_then(Value::as_str).unwrap_or("")) {\n        settle.insert("result_type".to_string(), Value::String("answer".to_string()));\n    }\n    // ⑤ output：output → response → 兜底文案\n    let output_val = settle.get("output").cloned()\n        .filter(|v| value_to_string(v).map(|s| !s.trim().is_empty()).unwrap_or(false))\n        .or_else(|| settle.get("response").cloned()\n            .filter(|v| value_to_string(v).map(|s| !s.trim().is_empty()).unwrap_or(false)));\n    match output_val.as_ref().and_then(value_to_string).filter(|s| !s.trim().is_empty()) {\n        Some(s) => { settle.insert("output".to_string(), Value::String(s)); }\n        None => { settle.insert("output".to_string(), Value::String("后台委派结果已同步".to_string())); }\n    }\n    // ⑥ 完成 deferred 槽\n    deferred_a2a_settle::complete(&a2a_task_id_str, Some(Value::Object(settle)));\n}',
      },
    ],
  },

  {
    id: 'type-workflow-snapshot',
    module: '内部数据结构',
    name: 'WorkflowSnapshot（workflow 快照）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/store/checkpoint/mod.rs:231',
    summary: 'workflow 快照：schema 版本 + 组装状态（分区 JSON）+ 待提交更新。',
    detail: 'workflow 快照（Checkpointer.save_workflow 的载荷）：\n'
      + '1. version：schema 版本（当前 1）；\n'
      + '2. state：组装的工作流状态（io / global / comp / workflow / trace 分区）；\n'
      + '3. updates：待提交更新（非 commit 状态为 None）。',
    fresh: true,
    request: [],
    response: [],
    fields: [
      { name: 'version', type: 'u32', desc: 'schema 版本（当前 1）' },
      { name: 'state', type: 'serde_json::Value', desc: '组装状态（分区 JSON）' },
      { name: 'updates', type: 'Option<serde_json::Value>', desc: '待提交更新' },
    ],
  },
{
    id: 'type-task-events',
    module: '内部数据结构',
    name: '任务事件族（合集）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/schema/event.rs',
    summary: 'ControllerEvent 的任务事件四个载荷类型：完成 / 交互 / 失败 / 追问。',
    detail: 'ControllerEvent 的任务事件载荷（ControllerEvent 除 Input 外的四个变体）：\n'
      + '1. TaskCompletionEvent：任务完成事件（事件基座 + 任务结果）；\n'
      + '2. TaskInteractionEvent：任务交互事件；\n'
      + '3. TaskFailedEvent：任务失败事件；\n'
      + '4. FollowUpEvent：追问事件。\n\n'
      + 'EventHandler 各入口（handle_task_completion 等）经 EventHandlerInput.event 收到。',
    fresh: true,
    request: [],
    response: [],
    defs: [
      {
        name: 'TaskCompletionEvent',
        path: 'crates/openjiuwen-core/src/controller/schema/event.rs:84',
        desc: '任务完成事件载荷。',
        code: 'pub struct TaskCompletionEvent { /* 事件基座 + 任务结果 */ }',
      },
      {
        name: 'TaskInteractionEvent',
        path: 'crates/openjiuwen-core/src/controller/schema/event.rs:111',
        desc: '任务交互事件载荷。',
        code: 'pub struct TaskInteractionEvent { /* 事件基座 + 交互数据 */ }',
      },
      {
        name: 'TaskFailedEvent',
        path: 'crates/openjiuwen-core/src/controller/schema/event.rs:146',
        desc: '任务失败事件载荷。',
        code: 'pub struct TaskFailedEvent { /* 事件基座 + 失败原因 */ }',
      },
      {
        name: 'FollowUpEvent',
        path: 'crates/openjiuwen-core/src/controller/schema/event.rs:174',
        desc: '追问事件载荷。',
        code: 'pub struct FollowUpEvent { /* 事件基座 + 追问数据 */ }',
      },
    ],
  },

  {
    id: 'type-event-type',
    module: '内部数据结构',
    name: 'EventType（事件类型）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/controller/schema/event_type.rs:12',
    summary: '事件类型枚举：Input / TaskInteraction / TaskCompletion / TaskFailed / FollowUp 等。',
    highlight: true,
    top: 6,
    detail: '事件类型枚举（Event.event_type 的取值）：\n'
      + 'Input / TaskInteraction / TaskCompletion / TaskFailed / FollowUp（对应 ControllerEvent 五个变体）。注意 java EventType 只有 4 个变体（无 FollowUp）——follow_up 是 rust 独有扩展，用于控制器的追问循环，java 侧不会产出。',
    detailLinks: { Event: 'type-event' },
    noIo: true,
    request: [],
    response: [],
    fieldsTitle: '变体（5 个）',
    fields: [
      { name: 'Input', type: '"input"', desc: '输入事件（用户/合成输入进控制器）' },
      { name: 'TaskInteraction', type: '"task_interaction"', desc: '任务交互事件' },
      { name: 'TaskCompletion', type: '"task_completion"', desc: '任务完成事件' },
      { name: 'TaskFailed', type: '"task_failed"', desc: '任务失败事件' },
      { name: 'FollowUp', type: '"follow_up"', desc: '追问事件（rust 独有扩展，java 无此变体）' },
    ],
    methods: [
      { name: 'as_str()', params: '无', returns: '&\'static str', desc: '变体 → 线缆字符串（"input" / "task_interaction" / "task_completion" / "task_failed" / "follow_up"）' },
      { name: 'from_str(value)', params: '&str', returns: 'Option<Self>', desc: '线缆字符串 → 变体；未知值返回 None（rust 惯例，调用方自决处理；镜像 java fromValue——java 是 IllegalArgumentException）' },
    ],
    examplesTitle: '示例',
    examples: [
      {
        text: '五个变体分两类：Input 是「钥匙」（驱动 react），其余四个是「任务结算流帧」（不跑模型）。\n\n**Input**：一切进入控制器的输入——用户输入（InputEvent::from_user_input / from_text / from_json，event.rs:44/51）与合成进度事件（McpAsyncTaskProgressEventPublisher 造的合成 InputEvent）；事件队列路由到 handle_input——唯一会发起一轮 react 的入口。\n\n**TaskCompletion**：任务跑完的终态——Controller.invoke 收尾把整批 chunk 包装成 TaskCompletion 输出（base.rs:358）；调度器按 chunk payload type="task_completion" 转 TaskCompletionEvent（task_scheduler.rs:762）→ handle_task_completion → 往会话流写 {"result": 结果} 帧。\n\n**TaskInteraction**：任务执行中的中间态——调度器按 chunk payload type="task_interaction" 转 TaskInteractionEvent（task_scheduler.rs:768，interaction = 数据帧列表）→ handle_task_interaction → write_interaction 往会话流写 {"interaction": 数据帧} 帧（如 {"stage": "正在规划路线", "progress": 40}，供前端/观察者读中间态）；不跑模型。\n\n**TaskFailed**：任务失败——调度器按 chunk payload type="task_failed" 转 TaskFailedEvent（task_scheduler.rs:780，error_message 取第一个文本帧）→ handle_task_failed → 往会话流写 {"error_message": ...} 帧。\n\n**FollowUp**：rust 独有的追问事件（预留钩子）——事件队列（event_queue.rs:140）路由到 handle_follow_up，参考 handler 默认 no-op（java 无对应、未接线）。',
        links: { InputEvent: 'type-input-event', McpAsyncTaskProgressEventPublisher: 'type-mcp-progress-event-publisher' },
        code: '// 调度器按 chunk 的 payload type 转事件（task_scheduler.rs:755-790 简化）\nlet event: ControllerEvent = match payload_type {\n    "task_completion" => TaskCompletionEvent::new(payload_data).with_task(task),\n    "task_interaction" => TaskInteractionEvent::new(payload_data).with_task(task),\n    "task_failed" => {\n        let error_msg = payload_data.first().and_then(|df| df.as_text())\n            .unwrap_or("Unknown error").to_string();\n        TaskFailedEvent::new(&error_msg).with_task(task)\n    }\n    other => { log::error!("unsupported payload type: {}", other); return; }\n};\n\n// handler 侧：只写流、不跑模型（event_handler_with_intent_recognition.rs:412）\nasync fn write_interaction(scheduler, session_id, event) {\n    let value = serde_json::to_value(&event.interaction).unwrap_or(Value::Null);\n    let schema = stream_schema_from_kv("interaction", value);\n    scheduler.write_stream(session_id, schema).await;   // 写 {"interaction": 数据帧} 流帧\n}\n// write_completion → {"result": ...}；write_failed → {"error_message": ...}',
      },
    ],
  },

  {
    id: 'type-usage-metadata',
    module: '内部数据结构',
    name: 'UsageMetadata（用量元数据）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/models/usage.rs:17',
    summary: 'LLM 用量元数据（AssistantMessage.usage_metadata）。',
    highlight: true,
    top: true,
    detail: 'LLM 用量元数据（AssistantMessage.usage_metadata）：\n'
      + '前 5 个字段（input_tokens / output_tokens / total_tokens / cache_tokens / model_name）是 OpenAI 用量计数器，由 rust client 解析响应时填充；其余 7 个（code / err_msg / prompt / task_id / total_latency / first_token_time / request_start_time）是遥测/监控字段，由 java 业务层填充（延迟、首 token 时间、任务关联、错误状态）——rust 仅为 JSON 透传携带、不自行填充。skip_serializing_if = Option::is_none 镜像 java @JsonInclude(NON_NULL)。',
    detailLinks: { AssistantMessage: 'type-assistant-message' },
    request: [],
    response: [],
    fields: [
      { name: 'input_tokens / output_tokens / total_tokens / cache_tokens', type: 'u64', desc: 'OpenAI 用量计数器（total = input + output）' },
      { name: 'model_name', type: 'String', desc: '模型名' },
      { name: 'code / err_msg', type: 'Option<i32> / Option<String>', desc: '遥测：错误码与错误消息（java 业务层填充）' },
      { name: 'prompt / task_id', type: 'Option<String>', desc: '遥测：提示词与任务关联（java 业务层填充）' },
      { name: 'total_latency / first_token_time / request_start_time', type: 'Option<f64> / Option<String> / Option<String>', desc: '遥测：总延迟 / 首 token 时间 / 请求开始时间（java 业务层填充）' },
    ],
    methodsTitle: '主要方法',
    methods: [
      { name: 'new(input, output)', params: 'u64, u64', returns: 'Self', desc: '构造：total_tokens = input + output，cache 置 0，其余 None/空串' },
      { name: 'to_json()', params: '无', returns: 'Value', desc: '序列化为 JSON map（Option 字段有值才插入，镜像 NON_NULL）——llm_usage 帧的 payload 用' },
    ],
  },

  {
    id: 'type-callback-chain',
    module: '内部类',
    name: 'CallbackChain（回调链）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/callback/chain.rs:27',
    summary: '回调链（CallbackFramework.chains 的元素）：按序编排的一组回调。',
    detail: '回调链（CallbackFramework.chains 的元素）：\n'
      + '把多个回调按序编排成链执行（register 的链条形态）。',
    fresh: true,
    request: [],
    response: [],
  },

  {
    id: 'type-event-filter',
    module: '内部类',
    name: 'EventFilter（事件过滤器）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/runner/callback/filter.rs:36',
    summary: '事件过滤器 trait（CallbackFramework.filters / global_filters 的元素）。',
    detail: '事件过滤器协议（CallbackFramework.filters / global_filters 的元素）：\n'
      + '按事件 / 全局过滤回调触发（熔断器 CircuitBreakerFilter 是其实现之一）。',
    fresh: true,
    request: [],
    response: [],
  },
{
    id: 'type-session-ref',
    module: '内部类',
    name: 'SessionRef（会话引用协议）',
    method: '类型',
    path: 'crates/openjiuwen-core/src/session/session_ref.rs:19',
    summary: '会话引用 trait（受控下转）：rail 上下文里统一访问会话的协议。',
    detail: '会话引用协议（AgentCallbackContext.session 的元素）：\n'
      + '受控下转（as_agent_session_api 返回 Some(self) 等模式），rail / parser 经它触达会话状态面。',
    fresh: true,
    request: [],
    response: [],
  },

];
